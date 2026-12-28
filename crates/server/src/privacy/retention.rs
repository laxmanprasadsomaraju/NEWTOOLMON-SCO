//! Retention: what is older than a rule says goes, once an admin has seen a preview and switched the rule on.
use super::{erase, keep, map::{MAP, Rows}, person::{Catalog, Person}};
use crate::{ctx::{App, Tx, Who}, error::{Error, Result, field, not_found}, platform};
use serde_json::{Map, Value, json};
use uuid::Uuid;

/// What a rule can cover, what it can count from (with the SQL for that moment), and whether rows can stay without the person.
struct Kind { table: &'static str, from: &'static [(&'static str, &'static str)], anonymise: bool, erase: bool }
const KINDS: &[Kind] = &[
    Kind { table: "contacts", from: &[("last_activity", "greatest(t.updated_at, (select max(coalesce(a.starts_at, a.created_at)) from activities a where a.contact_id = t.id), (select max(d.issue_date) from documents d where d.contact_id = t.id))"), ("created", "t.created_at")], anonymise: true, erase: true },
    Kind { table: "activities", from: &[("created", "coalesce(t.starts_at, t.created_at)")], anonymise: true, erase: true },
    Kind { table: "documents", from: &[("issued", "case when t.status <> 'draft' then t.issue_date end")], anonymise: true, erase: false },
    Kind { table: "agreements", from: &[("completed", keep::AGREEMENT_OVER)], anonymise: false, erase: true },
    Kind { table: "events", from: &[("created", "t.created_at")], anonymise: true, erase: true },
    Kind { table: "email_outbox", from: &[("created", "t.created_at")], anonymise: false, erase: true },
    Kind { table: "notifications", from: &[("created", "t.created_at")], anonymise: false, erase: true },
    Kind { table: "import_rows", from: &[("created", "(select j.created_at from import_jobs j where j.id = t.job_id)")], anonymise: false, erase: true },
    Kind { table: "privacy_requests", from: &[("completed", "t.completed_at")], anonymise: true, erase: true },
];
pub fn options() -> Value {
    KINDS.iter().map(|k| {
        let (from, actions): (Vec<&str>, Vec<&str>) = (k.from.iter().map(|f| f.0).collect(), [k.anonymise.then_some("anonymise"), k.erase.then_some("erase")].into_iter().flatten().collect());
        json!({"object_type": k.table, "label": label(k.table), "counts_from": from, "actions": actions})
    }).collect()
}
fn label(t: &str) -> &'static str { MAP.iter().find(|m| m.name == t).map_or("Records", |m| m.label) }

/// Changing what a rule does switches it off until someone has seen the new preview.
pub fn before_write(b: &mut Map<String, Value>, old: Option<&Value>) -> Result<()> {
    let now = |k: &str| b.get(k).or_else(|| old.and_then(|o| o.get(k))).cloned().unwrap_or(Value::Null);
    let table = now("object_type"); let Some(k) = KINDS.iter().find(|k| table == k.table) else { return field("object_type", "Pick what the rule is about") };
    if !k.from.iter().any(|f| now("counts_from") == f.0) { return field("counts_from", format!("Count from: {}", k.from.iter().map(|f| f.0).collect::<Vec<_>>().join(", "))); }
    let months = now("months").as_i64().unwrap_or(0); if !(1..=1200).contains(&months) { return field("months", "Enter 1 to 1200 months"); }
    let action = match now("action") { Value::String(a) => a, _ => if k.anonymise { "anonymise".into() } else { "erase".into() } };
    if (action == "erase" && !k.erase) || (action == "anonymise" && !k.anonymise) { return field("action", if k.erase { "These can only be erased as a whole" } else { "These can only be anonymised" }); }
    b.insert("action".into(), action.into());
    let changed = old.is_none_or(|o| ["object_type", "counts_from", "months", "action"].iter().any(|c| b.get(*c).is_some_and(|v| v != &o[*c])));
    let seen = !changed && old.is_some_and(|o| !o["previewed_at"].is_null());
    if b.get("active") == Some(&json!(true)) && !seen { return field("active", "Look at the preview first, then switch it on"); }
    if changed { b.insert("active".into(), false.into()); b.insert("previewed_at".into(), Value::Null); }
    Ok(())
}

#[derive(sqlx::FromRow, Clone)] pub struct Rule { id: Uuid, object_type: String, counts_from: String, months: i32, action: String }
const RULE: &str = "select id, object_type, counts_from, months, action from retention_rules where deleted_at is null";
/// Rows removed or cleared in one go; the rest follows on the next round.
const BATCH: i64 = 2000;

/// Which rows the rule reaches today, leaving out what is held, restricted or protected by a longer rule.
async fn due(tx: &mut Tx, r: &Rule) -> Result<(&'static Kind, String, Vec<Uuid>, Catalog)> {
    let k = KINDS.iter().find(|k| k.table == r.object_type).ok_or_else(|| Error::Bad("This rule is about something that no longer exists".into()))?;
    let when = k.from.iter().find(|f| f.0 == r.counts_from).map(|f| f.1).ok_or_else(|| Error::Bad("This rule can't be read".into()))?;
    let cat = Catalog::load(tx).await?;
    let mut skip = keep::held(tx, &cat).await?.ids;
    skip.extend(sqlx::query_scalar::<_, Uuid>("select object_id from restricted_records").fetch_all(&mut *tx.c).await?);
    if k.table == "documents" { skip.extend(keep::documents(tx).await?.into_iter().map(|k| k.id)); }
    let ties: Vec<String> = ["id", "object_id", "related_id", "contact_id", "company_id", "job_id"].iter().filter(|c| cat.ty(k.table, c) == Some("uuid")).map(|c| format!("coalesce(t.{c} <> all($1), true)")).collect();
    // Rows that were cleared before are done.
    let done = match (k.table, r.action.as_str()) { (_, "erase") => "true", ("contacts", _) => "t.name <> 'Removed person'", ("activities", _) => "t.subject <> 'Removed'", ("documents", _) => "(t.contact_id is not null or t.kept_contact is not null or t.accepted_by_name is not null)", ("events", _) => "(t.actor_id is not null or t.title is not null or t.data <> '{}')", ("privacy_requests", _) => "t.subject_email is not null", _ => "true" };
    Ok((k, format!("({when} + make_interval(months => $2))::date < org_today() and {done} and {}", ties.join(" and ")), skip, cat))
}

/// Counts what would go, with a few examples. Seeing this is what allows the rule to be switched on.
pub async fn preview(tx: &mut Tx, id: Uuid) -> Result<Value> {
    let r: Rule = sqlx::query_as(&format!("{RULE} and id = $1")).bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Rule"))?;
    let (k, cond, skip, cat) = due(tx, &r).await?;
    let count: i64 = sqlx::query_scalar(&format!("select count(*) from {} t where {cond}", k.table)).bind(&skip).bind(r.months).fetch_one(&mut *tx.c).await?;
    let sample: Vec<Option<String>> = match super::person::title(&cat, k.table) { Some(t) => sqlx::query_scalar(&format!("select t.{t}::text from {} t where {cond} limit 10", k.table)).bind(&skip).bind(r.months).fetch_all(&mut *tx.c).await?, None => vec![] };
    sqlx::query("update retention_rules set previewed_at = now() where id = $1").bind(id).execute(&mut *tx.c).await?;
    Ok(json!({"count": count, "action": r.action, "label": label(k.table), "sample": sample.into_iter().flatten().collect::<Vec<_>>(), "held": skip.len()}))
}

/// Carries out one rule. A contact goes the same way as when the person asked for it, one transaction each.
async fn run(app: &App, org: Uuid, r: &Rule) -> Result<i64> {
    let begin = async || Tx::begin(&app.pool, Who::system(org, "system")).await;
    let mut tx = begin().await?;
    // Read again under a lock: it may have been switched off or taken by another server since.
    if sqlx::query_scalar::<_, Uuid>("select id from retention_rules where id = $1 and active and deleted_at is null and (last_run_at is null or last_run_at < now() - interval '1 day') for update skip locked").bind(r.id).fetch_optional(&mut *tx.c).await?.is_none() { return Ok(0); }
    let (k, cond, skip, _) = due(&mut tx, r).await?;
    sqlx::query("select set_config('app.privacy', 'on', true), set_config('app.erase', 'on', true)").execute(&mut *tx.c).await?;
    let mut n = 0i64;
    if k.table == "contacts" {
        let ids: Vec<Uuid> = sqlx::query_scalar(&format!("select t.id from contacts t where {cond} limit 200")).bind(&skip).bind(r.months).fetch_all(&mut *tx.c).await?;
        for id in ids {
            let mut one = begin().await?;
            let p = Person::by_contact(&mut one, id).await?;
            match erase::erase(&mut one, &p).await {
                Ok(done) => { if r.action == "erase" { if let Some(x) = done.noted { super::again::dropped(&mut one, x).await?; } sqlx::query("select set_config('app.privacy', 'on', true)").execute(&mut *one.c).await?; sqlx::query("delete from contacts where id = $1").bind(id).execute(&mut *one.c).await?; } one.commit().await?; n += 1; }
                // Someone who is also a member, or is held under another address, stays.
                Err(Error::Conflict(_)) => {}
                Err(e) => return Err(e),
            }
        }
    } else {
        let set = match k.table {
            "documents" => "contact_id = null, kept_contact = null, accepted_by_name = null",
            "events" => "actor_id = null, title = null, data = '{}'",
            t => match MAP.iter().find(|m| m.name == t).map(|m| m.rows) { Some(Rows::Clear(s)) => s, _ => "" },
        };
        let which = format!("ctid = any(array(select t.ctid from {} t where {cond} limit {BATCH}))", k.table);
        let sql = if r.action == "erase" { format!("delete from {} where {which}", k.table) } else { format!("update {} set {set} where {which}", k.table) };
        // The files of an agreement hold the same names and signatures.
        if k.table == "agreements" { sqlx::query(&format!("delete from files where object_type like 'agreement%' and object_id in (select x.id from agreements x where x.{which} union all select r.id from agreement_recipients r join agreements x on x.id = r.agreement_id where x.{which})")).bind(&skip).bind(r.months).execute(&mut *tx.c).await?; }
        n = sqlx::query(&sql).bind(&skip).bind(r.months).execute(&mut *tx.c).await?.rows_affected() as i64;
    }
    // A full batch means there is more, so it stays due.
    sqlx::query("update retention_rules set last_run_at = case when $2 >= $3 then last_run_at else now() end, last_count = $2 where id = $1").bind(r.id).bind(n as i32).bind(BATCH as i32).execute(&mut *tx.c).await?;
    if n > 0 { platform::audit(&mut tx, "retention_ran", "retention_rule", r.id, "", json!({"count": n})).await?; }
    tx.commit().await?;
    Ok(n)
}
/// Runs every rule that is switched on, at most once a day each.
pub async fn run_due(app: &App) -> Result<i64> {
    let mut all = Tx::all_orgs(&app.pool).await?;
    let rules: Vec<(Uuid, Uuid)> = sqlx::query_as("select org_id, id from retention_rules where active and deleted_at is null and (last_run_at is null or last_run_at < now() - interval '1 day')").fetch_all(&mut *all).await?;
    drop(all);
    let mut n = 0;
    for (org, id) in rules {
        let r = async { let mut tx = Tx::begin(&app.pool, Who::system(org, "system")).await?; let r: Rule = sqlx::query_as(&format!("{RULE} and id = $1")).bind(id).fetch_one(&mut *tx.c).await?; drop(tx); run(app, org, &r).await }.await;
        match r { Ok(x) => n += x, Err(e) => tracing::error!(%org, rule = %id, error = ?e, "retention failed") }
    }
    Ok(n)
}
