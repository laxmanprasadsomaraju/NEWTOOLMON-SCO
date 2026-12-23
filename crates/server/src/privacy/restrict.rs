//! Restriction and objection: the record stays as it is, or the address gets no more mail it didn't ask for.
use super::{map::MAP, person::{Catalog, Person, about, linked, mentioned}};
use crate::{ctx::Tx, error::{Result, not_found}, platform};
use serde_json::{Value, json};
use uuid::Uuid;

/// Records that are frozen: those about the person, and companies and items that hold their details.
const FROZEN: &[&str] = &["contacts", "activities", "files", "updates", "companies", "items"];

/// Stops edits, automations and mail for this person. Repeating it also covers records added since.
pub async fn restrict(tx: &mut Tx, p: &Person, email: &str, request: Option<Uuid>, reason: Option<&str>) -> Result<Value> {
    let (cat, keys) = (Catalog::load(tx).await?, p.keys());
    let id: Uuid = sqlx::query_scalar("insert into restrictions (email, email_hash, request_id, reason) values ($1, '', $2, $3) on conflict (org_id, email_hash) do update set reason = coalesce(excluded.reason, restrictions.reason) returning id").bind(email).bind(request).bind(reason).fetch_one(&mut *tx.c).await?;
    let mut n = 0;
    for t in MAP.iter().filter(|t| FROZEN.contains(&t.name)) {
        // A comment or item that merely names a colleague isn't data to freeze; one naming a client is.
        let which = match t.name { "companies" => format!("({} or {})", linked(&cat, t).replace("t.owner_id = any($2)", "false").replace("t.created_by = any($2)", "false"), mentioned(&cat, t)), "items" => mentioned(&cat, t), _ => about(t) };
        n += keys.on(sqlx::query(&format!("insert into restricted_records (restriction_id, object_type, object_id) select $6, '{0}', t.id from {0} t where {1} on conflict do nothing", t.name, which))).bind(id).execute(&mut *tx.c).await?.rows_affected();
    }
    platform::audit(tx, "restricted", "restriction", id, "", json!({"records": n})).await?;
    Ok(json!({"id": id, "records": n}))
}
pub async fn lift(tx: &mut Tx, id: Uuid) -> Result<()> {
    if sqlx::query("delete from restrictions where id = $1").bind(id).execute(&mut *tx.c).await?.rows_affected() == 0 { return Err(not_found("Restriction")); }
    platform::audit(tx, "unrestricted", "restriction", id, "", json!({})).await?;
    Ok(())
}
pub async fn list(tx: &mut Tx) -> Result<Value> {
    let rows: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', r.id, 'email', r.email, 'reason', r.reason, 'created_at', r.created_at, 'records', (select count(*) from restricted_records x where x.restriction_id = r.id)) from restrictions r order by created_at desc").fetch_all(&mut *tx.c).await?;
    Ok(json!({"total": rows.len(), "data": rows}))
}
/// Whether processing this record is on hold. Automations and webhooks ask before they act.
pub async fn is_restricted(tx: &mut Tx, id: Uuid) -> Result<bool> { Ok(sqlx::query_scalar("select exists(select 1 from restricted_records where object_id = $1)").bind(id).fetch_one(&mut *tx.c).await?) }

/// Adds an address to the do-not-contact list. Withdrawing also takes back the consent on their contact record.
pub async fn suppress(tx: &mut Tx, email: &str, reason: &str) -> Result<()> {
    sqlx::query("insert into suppressions (email, email_hash, reason) values ($1, '', $2) on conflict (org_id, email_hash) where deleted_at is null do update set reason = excluded.reason").bind(email).bind(reason).execute(&mut *tx.c).await?;
    sqlx::query("update contacts set marketing_consent = false where lower(email) = lower($1) and marketing_consent and not exists (select 1 from restricted_records r where r.object_id = contacts.id)").bind(email).execute(&mut *tx.c).await?;
    Ok(())
}
