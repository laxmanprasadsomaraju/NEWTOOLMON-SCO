//! What must not be erased: legal holds, and records a retention rule still protects.
use super::{map::MAP, person::{Catalog, Person, about}};
use crate::{ctx::Tx, error::{Result, field}, platform};
use chrono::NaiveDate;
use serde_json::{Map, Value};
use std::collections::BTreeSet;
use uuid::Uuid;

/// Everything under a legal hold right now.
#[derive(Default)]
pub struct Held { pub emails: Vec<String>, pub ids: Vec<Uuid> }

const ACTIVE: &str = "deleted_at is null and (ends_on is null or ends_on >= org_today())";
/// Following these from a held record leads to what belongs to it: a company's contacts, a deal's documents.
const PARENTS: &[&str] = &["company_id", "contact_id", "deal_id", "project_id", "document_id", "agreement_id", "object_id"];

pub async fn held(tx: &mut Tx, cat: &Catalog) -> Result<Held> {
    let holds: Vec<(Option<String>, Option<String>, Option<Uuid>)> = sqlx::query_as(&format!("select lower(person_email), object_type, object_id from legal_holds where {ACTIVE}")).fetch_all(&mut *tx.c).await?;
    if holds.is_empty() { return Ok(Held::default()); }
    let mut emails = vec![];
    let mut ids: BTreeSet<Uuid> = BTreeSet::new();
    for (email, table, id) in holds {
        if let Some(e) = email {
            let p = Person::by_email(tx, &e).await?;
            let keys = p.keys();
            for t in MAP.iter().filter(|t| cat.ty(t.name, "id") == Some("uuid") && cat.scope(t.name) != "false") {
                ids.extend(keys.on_scalar(sqlx::query_scalar::<_, Uuid>(&format!("select t.id from {} t where {} and {}", t.name, cat.scope(t.name), about(t)))).fetch_all(&mut *tx.c).await?);
            }
            ids.extend(p.contacts); emails.push(e);
        }
        match (table, id) {
            (_, Some(id)) => { ids.insert(id); }
            (Some(t), None) if cat.has(&t, "org_id") => ids.extend(sqlx::query_scalar::<_, Uuid>(&format!("select id from {t} where org_id = cur_org()")).fetch_all(&mut *tx.c).await?),
            _ => {}
        }
    }
    // An agreement can't lose one of its signers, so holding a signer holds it.
    let more: Vec<Uuid> = sqlx::query_scalar("select agreement_id from agreement_recipients where id = any($1)").bind(ids.iter().copied().collect::<Vec<_>>()).fetch_all(&mut *tx.c).await?;
    ids.extend(more);
    // Company → deal → document → line is as deep as ownership goes.
    let mut fresh: Vec<Uuid> = ids.iter().copied().collect();
    for _ in 0..4 {
        let mut next = vec![];
        for t in MAP.iter().filter(|t| cat.ty(t.name, "id") == Some("uuid") && cat.scope(t.name) != "false") {
            let cols: Vec<String> = PARENTS.iter().filter(|c| cat.ty(t.name, c) == Some("uuid")).map(|c| format!("t.{c} = any($1)")).collect();
            if cols.is_empty() { continue; }
            next.extend(sqlx::query_scalar::<_, Uuid>(&format!("select t.id from {} t where {} and ({})", t.name, cat.scope(t.name), cols.join(" or "))).bind(&fresh).fetch_all(&mut *tx.c).await?);
        }
        next.retain(|i| ids.insert(*i));
        if next.is_empty() { break; }
        fresh = next;
    }
    Ok(Held { emails, ids: ids.into_iter().collect() })
}

/// The hold that covers this person as such, by name.
pub async fn hold_on(tx: &mut Tx, p: &Person, held: &Held) -> Result<Option<String>> {
    if !p.emails.iter().any(|e| held.emails.contains(e)) && !p.contacts.iter().any(|c| held.ids.contains(c)) { return Ok(None); }
    let name: Option<String> = sqlx::query_scalar(&format!("select name from legal_holds where {ACTIVE} order by coalesce(lower(person_email) = any($1), false) or coalesce(object_id = any($2), false) desc, created_at limit 1")).bind(&p.emails).bind(&p.contacts).fetch_optional(&mut *tx.c).await?;
    Ok(Some(name.unwrap_or_default()))
}

/// A record that stays, why, and until when.
pub struct Kept { pub id: Uuid, pub why: String, pub until: Option<NaiveDate> }

/// Issued documents a rule still protects. A rule protects from the moment it exists; only running it needs switching on.
pub async fn documents(tx: &mut Tx) -> Result<Vec<Kept>> {
    let rows: Vec<(Uuid, String, NaiveDate)> = sqlx::query_as("select d.id, r.name, (d.issue_date + make_interval(months => r.months))::date from documents d
        join lateral (select name, months from retention_rules where object_type = 'documents' and deleted_at is null order by months desc limit 1) r on true
        where d.status <> 'draft' and d.issue_date + make_interval(months => r.months) >= org_today()").fetch_all(&mut *tx.c).await?;
    Ok(rows.into_iter().map(|(id, rule, until)| Kept { id, why: format!("Kept by the rule “{rule}”"), until: Some(until) }).collect())
}

/// When an agreement was over, and that it isn't running any more. A signed contract still in force is never too old.
pub const AGREEMENT_OVER: &str = "case when t.status in ('completed','declined','expired','voided') and not (t.status = 'completed' and (t.auto_renew or coalesce(t.end_date >= org_today(), false))) then coalesce(t.completed_at, t.updated_at) end";
/// Signed agreements a rule still protects.
pub async fn agreements(tx: &mut Tx) -> Result<Vec<Kept>> {
    let rows: Vec<(Uuid, String, Option<NaiveDate>)> = sqlx::query_as(&format!("select t.id, r.name, (({AGREEMENT_OVER}) + make_interval(months => r.months))::date from agreements t
        join lateral (select name, months from retention_rules where object_type = 'agreements' and deleted_at is null order by months desc limit 1) r on true
        where t.status = 'completed' and coalesce(({AGREEMENT_OVER}) + make_interval(months => r.months) >= org_today(), true)")).fetch_all(&mut *tx.c).await?;
    Ok(rows.into_iter().map(|(id, rule, until)| Kept { id, why: format!("Kept by the rule “{rule}”"), until }).collect())
}

/// A hold names a person, a record or a whole type of record.
pub fn check(body: &mut Map<String, Value>, old: Option<&Value>) -> Result<()> {
    let now = |k: &str| body.get(k).or_else(|| old.and_then(|o| o.get(k))).filter(|v| !v.is_null() && *v != "").cloned();
    if let Some(e) = now("person_email").as_ref().and_then(Value::as_str) && !crate::auth::valid_email(e.trim()) { return field("person_email", "Enter a valid email address"); }
    if now("person_email").is_none() && now("object_type").is_none() { return field("person_email", "Say whose data or which records must be kept"); }
    if now("object_id").is_some() && now("object_type").is_none() { return field("object_type", "Say what kind of record this is"); }
    if let Some(Value::String(t)) = body.get("object_type").cloned().filter(|t| t != "") {
        let table = platform::resource_for(&t).map(|r| r.key.to_string()).unwrap_or(match t.as_str() { "item" => "items".into(), "board" => "boards".into(), "file" => "files".into(), _ => t });
        if !MAP.iter().any(|m| m.name == table && !matches!(m.name, "users" | "orgs")) { return field("object_type", "That isn't a kind of record"); }
        body.insert("object_type".into(), table.into());
    }
    Ok(())
}
