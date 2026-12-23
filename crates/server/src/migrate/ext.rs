//! External ids: which of our rows came from which outside record. This table makes imports repeatable and reversible.
use crate::{ctx::Tx, error::Result};
use keystead_core::registry::{REGISTRY, SPECIAL};
use uuid::Uuid;

/// Table for an object type; `item` → `items`. Accepts the table name too.
pub fn table(ty: &str) -> Option<&'static str> {
    match ty { "group" | "groups" => Some("groups"), "column" | "columns" => Some("columns"), "comment" | "update" => Some("updates"), _ =>
        REGISTRY.iter().find(|r| r.singular == ty || r.key == ty).map(|r| r.key).or_else(|| SPECIAL.iter().find(|s| s.1 == ty || s.0 == ty).map(|s| s.0)) }
}

/// The live row for an outside id, if one was imported and hasn't been deleted since.
pub async fn get(tx: &mut Tx, source: &str, ty: &str, id: &str) -> Result<Option<Uuid>> {
    let hit: Option<(String, Uuid)> = sqlx::query_as("select object_type, object_id from external_ids where source = $1 and external_type = $2 and external_id = $3").bind(source).bind(ty).bind(id).fetch_optional(&mut *tx.c).await?;
    let Some((object, uuid)) = hit else { return Ok(None) };
    let Some(t) = table(&object) else { return Ok(None) };
    let live = if t == "users" { "true" } else { "deleted_at is null" };
    Ok(sqlx::query_scalar(&format!("select id from {t} where id = $1 and {live}")).bind(uuid).fetch_optional(&mut *tx.c).await?)
}

/// `job` marks the row as created by that import, which is what rollback removes. `None` = not part of a job.
pub async fn put(tx: &mut Tx, source: &str, ty: &str, id: &str, object: &str, uuid: Uuid, job: Option<Uuid>) -> Result<()> {
    sqlx::query("insert into external_ids (source, external_type, external_id, object_type, object_id, job_id) values ($1,$2,$3,$4,$5,$6)
        on conflict (org_id, source, external_type, external_id) do update set object_type = excluded.object_type, object_id = excluded.object_id, job_id = excluded.job_id")
        .bind(source).bind(ty).bind(id).bind(object).bind(uuid).bind(job).execute(&mut *tx.c).await?;
    Ok(())
}
