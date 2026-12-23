//! People who were asked to sign. The wording and the file stay as they were sent; what identifies this person beside them goes.
use super::{erase::{Goes, Report, Stays}, map::MAP, person::{Keys, about}};
use crate::{agreements::evidence, ctx::Tx, error::Result};
use uuid::Uuid;

pub async fn erase(tx: &mut Tx, keys: &Keys, kept: &[Uuid], held: &[Uuid], out: &mut Report) -> Result<()> {
    let t = MAP.iter().find(|t| t.name == "agreement_recipients").expect("in the map");
    let rows: Vec<(Uuid, Uuid, bool, bool)> = keys.on_as(sqlx::query_as(&format!("select t.id, t.agreement_id, a.version > 0, a.status in ('sent','viewed','partially_signed') from agreement_recipients t join agreements a on a.id = t.agreement_id where {} and t.agreement_id <> all($6) and t.agreement_id <> all($7) and t.id <> all($7)", about(t)))).bind(kept).bind(held).fetch_all(&mut *tx.c).await?;
    if rows.is_empty() { return Ok(()); }
    let ids: Vec<Uuid> = rows.iter().map(|r| r.0).collect();
    // Evidence first: checking an agreement leaves out the answers of someone whose evidence was erased.
    for id in &ids { evidence::erase(tx, *id).await?; }
    // Drawn signatures and uploads are files of their own.
    sqlx::query("delete from files where (object_type = 'agreement_upload' and object_id = any($1)) or (object_type = 'agreement' and id::text in (
        select signature->>'file_id' from agreement_recipients where id = any($1) union all select case when jsonb_typeof(value) = 'object' then value->>'file_id' else value #>> '{}' end from agreement_fields where recipient_id = any($1)))").bind(&ids).execute(&mut *tx.c).await?;
    for sql in ["delete from agreement_progress where recipient_id = any($1)", "delete from agreement_links where recipient_id = any($1)", "delete from agreement_codes where recipient_id = any($1)", "delete from signing_sessions where recipient_id = any($1)", "delete from agreement_views where recipient_id = any($1)",
        "update agreement_fields set value = null, default_value = null where recipient_id = any($1)",
        "update agreement_recipients set name = 'Removed person', email = null, phone = null, signature = null, decline_reason = null, country = null, custom = '{}' where id = any($1)"] { sqlx::query(sql).bind(&ids).execute(&mut *tx.c).await?; }
    out.goes.push(Goes { what: t.label, how: "details cleared", count: ids.len() as u64 });
    let mut sent: Vec<Uuid> = rows.iter().filter(|r| r.2).map(|r| r.1).collect(); sent.sort(); sent.dedup();
    if !sent.is_empty() { out.stays.push(Stays { what: "Agreements".into(), count: sent.len(), why: "The wording and the signed file still name them. Changing those would break the proof; a retention rule removes them as a whole".into(), until: None }); }
    if rows.iter().any(|r| r.3) { out.notes.push("Someone here was still asked to sign. Their link no longer works, so void or change those agreements.".into()); }
    Ok(())
}
