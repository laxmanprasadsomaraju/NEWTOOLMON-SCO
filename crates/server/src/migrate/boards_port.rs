//! The importer's only door to boards. Bodies follow docs/API.md; these are minimal SQL versions of `crate::boards`.
use crate::{ctx::Tx, error::{Error, Result, field, not_found}, events::{self, Ev}};
use serde_json::{Map, Value, json};
use uuid::Uuid;

fn uuid(b: &Value, k: &str) -> Option<Uuid> { b[k].as_str().and_then(|s| s.parse().ok()) }
async fn editable(tx: &mut Tx, board: Uuid) -> Result<()> {
    let a: String = sqlx::query_scalar("select board_access($1)").bind(board).fetch_one(&mut *tx.c).await?;
    match a.as_str() { "owner" | "editor" => Ok(()), "none" => Err(not_found("Board")), _ => Err(Error::Forbidden("You can only view this board".into())) }
}
async fn emit(tx: &mut Tx, verb: &str, ty: &str, id: Uuid, board: Uuid, title: Option<&str>, data: Value) -> Result<()> {
    events::emit(tx, Ev { verb, object_type: ty, object_id: id, board_id: Some(board), title, data }).await.map(|_| ())
}

pub async fn create_board(tx: &mut Tx, b: Value) -> Result<Value> {
    tx.who.need(keystead_core::caps::Module::Work, keystead_core::caps::Access::Write)?;
    let name = b["name"].as_str().map(str::trim).filter(|s| !s.is_empty()).ok_or_else(|| Error::Field { field: "name".into(), message: "Give the board a name".into() })?;
    let Some(ws) = uuid(&b, "workspace_id") else { return field("workspace_id", "Choose a workspace") };
    if !crate::crud::check_ref(tx, "workspaces", ws).await? { return field("workspace_id", "That workspace doesn't exist"); }
    let v: Value = sqlx::query_scalar("with x as (insert into boards (name, workspace_id, item_name, visibility) values ($1,$2,coalesce($3,'Item'),coalesce($4,'main')) returning *) select to_jsonb(x) - 'org_id' from x")
        .bind(name).bind(ws).bind(b["item_name"].as_str()).bind(b["visibility"].as_str()).fetch_one(&mut *tx.c).await?;
    let id = uuid(&v, "id").unwrap_or_default();
    emit(tx, "created", "board", id, id, Some(name), json!({})).await?;
    Ok(v)
}

pub async fn create_group(tx: &mut Tx, board: Uuid, b: Value) -> Result<Value> {
    editable(tx, board).await?;
    let v: Value = sqlx::query_scalar("with x as (insert into groups (board_id, name, color, position) values ($1,$2,coalesce($3,'#5b5bd6'),(select coalesce(max(position),0)+1 from groups where board_id=$1)) returning *) select to_jsonb(x) - 'org_id' from x")
        .bind(board).bind(b["name"].as_str().unwrap_or("Group")).bind(b["color"].as_str()).fetch_one(&mut *tx.c).await?;
    emit(tx, "created", "group", uuid(&v, "id").unwrap_or_default(), board, b["name"].as_str(), json!({})).await?;
    Ok(v)
}

pub async fn create_column(tx: &mut Tx, board: Uuid, b: Value) -> Result<Value> {
    editable(tx, board).await?;
    let name = b["name"].as_str().unwrap_or("Column"); let scope = b["scope"].as_str().unwrap_or("item");
    let base = keystead_core::infer::slug(name).chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').take(40).collect::<String>();
    let base = if base.is_empty() || base == "name" { format!("{}_col", b["type"].as_str().unwrap_or("text")) } else { base };
    let used: Vec<String> = sqlx::query_scalar("select key from columns where board_id = $1 and scope = $2 and deleted_at is null").bind(board).bind(scope).fetch_all(&mut *tx.c).await?;
    let key = std::iter::once(base.clone()).chain((2..).map(|n| format!("{base}_{n}"))).find(|k| !used.contains(k)).unwrap_or(base);
    let v: Value = sqlx::query_scalar("with x as (insert into columns (board_id, key, name, type, settings, scope, position) values ($1,$2,$3,$4,$5,$6,(select coalesce(max(position),0)+1 from columns where board_id=$1)) returning *) select to_jsonb(x) - 'org_id' from x")
        .bind(board).bind(key).bind(name).bind(b["type"].as_str().unwrap_or("text")).bind(if b["settings"].is_object() { b["settings"].clone() } else { json!({}) }).bind(scope).fetch_one(&mut *tx.c).await?;
    emit(tx, "created", "column", uuid(&v, "id").unwrap_or_default(), board, Some(name), json!({})).await?;
    Ok(v)
}

pub mod items {
    use super::*;
    const RETURN: &str = "select to_jsonb(x) - 'org_id' from x";
    async fn known_cells(tx: &mut Tx, board: Uuid, sub: bool, b: &Value) -> Result<Map<String, Value>> {
        let keys: Vec<String> = sqlx::query_scalar("select key from columns where board_id = $1 and scope = $2 and deleted_at is null").bind(board).bind(if sub { "subitem" } else { "item" }).fetch_all(&mut *tx.c).await?;
        let m = b["cells"].as_object().cloned().unwrap_or_default();
        if let Some(k) = m.keys().find(|k| !keys.contains(k)) { return field(k, format!("This board has no column `{k}`")); }
        Ok(m)
    }
    async fn group_ok(tx: &mut Tx, board: Uuid, g: Option<Uuid>) -> Result<()> {
        let Some(g) = g else { return Ok(()) };
        let ok: bool = sqlx::query_scalar("select exists(select 1 from groups where id = $1 and board_id = $2 and deleted_at is null)").bind(g).bind(board).fetch_one(&mut *tx.c).await?;
        if ok { Ok(()) } else { field("group_id", "That group isn't on this board") }
    }
    pub async fn create(tx: &mut Tx, board: Uuid, b: Value) -> Result<Value> {
        editable(tx, board).await?;
        let Some(name) = b["name"].as_str().map(str::trim).filter(|s| !s.is_empty()) else { return field("name", "Give the item a name") };
        let (group, parent) = (uuid(&b, "group_id"), uuid(&b, "parent_id"));
        group_ok(tx, board, group).await?;
        if let Some(p) = parent && !sqlx::query_scalar::<_, bool>("select exists(select 1 from items where id = $1 and board_id = $2 and deleted_at is null)").bind(p).bind(board).fetch_one(&mut *tx.c).await? { return field("parent_id", "That parent isn't on this board"); }
        let cells = known_cells(tx, board, parent.is_some(), &b).await?;
        let seq: i64 = sqlx::query_scalar("insert into counters (key, value) values ('items:' || $1::text, 1) on conflict (org_id, key) do update set value = counters.value + 1 returning value").bind(board).fetch_one(&mut *tx.c).await?;
        let v: Value = sqlx::query_scalar(&format!("with x as (insert into items (board_id, group_id, parent_id, name, cells, seq, position) values ($1,$2,$3,$4,$5,$6,$6) returning *) {RETURN}"))
            .bind(board).bind(group).bind(parent).bind(name).bind(Value::Object(cells)).bind(seq).fetch_one(&mut *tx.c).await?;
        emit(tx, "created", "item", uuid(&v, "id").unwrap_or_default(), board, Some(name), json!({"after": v})).await?;
        Ok(v)
    }
    pub async fn update(tx: &mut Tx, id: Uuid, b: Value) -> Result<Value> {
        let row: Option<(Uuid, Option<Uuid>, Value)> = sqlx::query_as("select board_id, parent_id, to_jsonb(i) from items i where id = $1 and deleted_at is null and board_access(board_id) <> 'none' for update").bind(id).fetch_optional(&mut *tx.c).await?;
        let Some((board, parent, old)) = row else { return Err(not_found("Item")) };
        editable(tx, board).await?;
        let group = uuid(&b, "group_id"); group_ok(tx, board, group).await?;
        let cells = known_cells(tx, board, parent.is_some(), &b).await?;
        let v: Value = sqlx::query_scalar(&format!("with x as (update items set name = coalesce(nullif(trim($2),''), name), group_id = coalesce($3, group_id), cells = jsonb_strip_nulls(cells || $4), description = coalesce($5, description), version = version + 1 where id = $1 returning *) {RETURN}"))
            .bind(id).bind(b["name"].as_str()).bind(group).bind(Value::Object(cells)).bind(b.get("description").filter(|d| !d.is_null())).fetch_one(&mut *tx.c).await?;
        let mut changes = events::diff(&old, &v); if let Some(m) = changes.as_object_mut() { m.remove("version"); }
        if changes.as_object().is_some_and(|m| !m.is_empty()) { emit(tx, "updated", "item", id, board, v["name"].as_str(), json!({"changes": changes})).await?; }
        Ok(v)
    }
}
