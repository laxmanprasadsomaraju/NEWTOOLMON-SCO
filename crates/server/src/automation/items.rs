//! Item access for automations. Merge point: these four delegate to `crate::boards::items` with the same signatures.
use crate::{ctx::Tx, error::{Result, field, not_found}, events::{self, Ev}, platform};
use serde_json::{Map, Value, json};
use uuid::Uuid;

pub async fn fetch(tx: &mut Tx, id: Uuid) -> Result<Value> {
    sqlx::query_scalar("select to_jsonb(i) - 'org_id' - 'custom' - 'deleted_at' || jsonb_build_object('key', b.key_prefix || '-' || i.seq, 'computed', '{}'::jsonb) from items i join boards b on b.id = i.board_id where i.id = $1 and i.deleted_at is null and board_access(i.board_id) <> 'none'").bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Item"))
}
async fn cells(tx: &mut Tx, board: Uuid, sub: bool, body: &Value) -> Result<Map<String, Value>> {
    let Some(m) = body.get("cells").and_then(Value::as_object) else { return Ok(Map::new()) };
    let known: Vec<String> = sqlx::query_scalar("select key from columns where board_id = $1 and scope = $2 and deleted_at is null").bind(board).bind(if sub { "subitem" } else { "item" }).fetch_all(&mut *tx.c).await?;
    if let Some(k) = m.keys().find(|k| !known.contains(k)) { return field(k, format!("There is no column `{k}`")); }
    Ok(m.clone())
}
fn id_of(v: Option<&Value>) -> Option<Uuid> { v.and_then(Value::as_str).and_then(|s| s.parse().ok()) }

pub async fn create(tx: &mut Tx, board: Uuid, body: Value) -> Result<Value> {
    platform::need_board_editor(tx, board).await?;
    let Some(name) = body["name"].as_str().map(str::trim).filter(|s| !s.is_empty()) else { return field("name", "Enter a name") };
    let parent = id_of(body.get("parent_id"));
    let cells = cells(tx, board, parent.is_some(), &body).await?;
    let group: Option<Uuid> = match id_of(body.get("group_id")) {
        Some(g) => sqlx::query_scalar("select id from groups where id = $1 and board_id = $2 and deleted_at is null").bind(g).bind(board).fetch_optional(&mut *tx.c).await?,
        None => sqlx::query_scalar("select id from groups where board_id = $1 and deleted_at is null and archived_at is null order by position limit 1").bind(board).fetch_optional(&mut *tx.c).await?,
    };
    let seq: i64 = sqlx::query_scalar("insert into counters (key, value) values ($1, 1) on conflict (org_id, key) do update set value = counters.value + 1 returning value").bind(format!("board:{board}")).fetch_one(&mut *tx.c).await?;
    let id: Uuid = sqlx::query_scalar("insert into items (board_id, group_id, parent_id, name, seq, cells, position) values ($1,$2,$3,$4,$5, jsonb_strip_nulls($6), (select coalesce(max(position), 0) + 1 from items where board_id = $1)) returning id").bind(board).bind(group).bind(parent).bind(name).bind(seq).bind(Value::Object(cells)).fetch_one(&mut *tx.c).await?;
    let v = fetch(tx, id).await?;
    events::emit(tx, Ev { verb: "created", object_type: "item", object_id: id, board_id: Some(board), title: Some(name), data: json!({"after": v}) }).await?;
    Ok(v)
}

pub async fn update(tx: &mut Tx, id: Uuid, body: Value) -> Result<Value> {
    let old = fetch(tx, id).await?;
    let board = id_of(old.get("board_id")).ok_or_else(|| not_found("Item"))?;
    platform::need_board_editor(tx, board).await?;
    let cells = cells(tx, board, !old["parent_id"].is_null(), &body).await?;
    // The strip makes `null` clear a cell; stored cells never hold nulls.
    sqlx::query("update items set name = coalesce($2, name), group_id = coalesce($3, group_id), cells = jsonb_strip_nulls(cells || $4), version = version + 1 where id = $1").bind(id).bind(body["name"].as_str()).bind(id_of(body.get("group_id"))).bind(Value::Object(cells)).execute(&mut *tx.c).await?;
    let new = fetch(tx, id).await?;
    let mut changes = Map::new();
    for k in ["name", "group_id"] { if old[k] != new[k] { changes.insert(k.into(), json!({"from": old[k], "to": new[k]})); } }
    let keys: std::collections::BTreeSet<String> = [&old, &new].iter().filter_map(|v| v["cells"].as_object()).flat_map(|m| m.keys().cloned()).collect();
    for k in keys { let (a, b) = (&old["cells"][&k], &new["cells"][&k]); if a != b { changes.insert(format!("cells.{k}"), json!({"from": a, "to": b})); } }
    if !changes.is_empty() { events::emit(tx, Ev { verb: "updated", object_type: "item", object_id: id, board_id: Some(board), title: new["name"].as_str(), data: json!({"changes": changes, "after": new}) }).await?; }
    Ok(new)
}

pub async fn delete(tx: &mut Tx, id: Uuid) -> Result<()> {
    let old = fetch(tx, id).await?;
    let board = id_of(old.get("board_id")).ok_or_else(|| not_found("Item"))?;
    platform::need_board_editor(tx, board).await?;
    sqlx::query("update items set deleted_at = now() where id = $1 or parent_id = $1").bind(id).execute(&mut *tx.c).await?;
    events::emit(tx, Ev { verb: "deleted", object_type: "item", object_id: id, board_id: Some(board), title: old["name"].as_str(), data: json!({"before": old}) }).await?;
    Ok(())
}
