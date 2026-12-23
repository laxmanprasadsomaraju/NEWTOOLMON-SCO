//! Saved views. Anyone who can open a board may keep personal ones.
use super::model::*;
use crate::{ctx::{Ctx, Tx}, error::{Error, Result, field, not_found}, events::{self, Ev}};
use axum::{Json, extract::Path, http::StatusCode};
use keystead_core::filter::Filter;
use serde_json::{Value, json};
use uuid::Uuid;

pub const TYPES: &[&str] = &["table", "kanban", "calendar", "timeline", "gantt", "workload", "chart", "cards", "files", "form", "doc", "map", "list", "mindmap", "activity", "team", "embed"];
pub const VIEW: &str = "to_jsonb(v) - 'org_id' - 'custom' - 'deleted_at'";

pub fn check(settings: &Value) -> Result<()> {
    if !settings.is_object() { return field("settings", "`settings` must be an object"); }
    if settings.to_string().len() > 200_000 { return field("settings", "These view settings are too large"); }
    let rules = settings["color_rules"].as_array().into_iter().flatten().map(|r| &r["filter"]);
    for f in std::iter::once(&settings["filter"]).chain(rules) { Filter::parse(f).map_err(|m| Error::Field { field: "settings".into(), message: m })?; }
    Ok(())
}
async fn one(tx: &mut Tx, id: Uuid) -> Result<Value> { Ok(sqlx::query_scalar(&format!("select {VIEW} from views v where id = $1")).bind(id).fetch_one(&mut *tx.c).await?) }
/// Someone else's personal view doesn't exist as far as you're concerned.
async fn open(tx: &mut Tx, id: Uuid) -> Result<(Board, Value)> {
    let row: Option<(Uuid, bool, Option<Uuid>)> = sqlx::query_as("select board_id, personal, created_by from views where id = $1 and deleted_at is null").bind(id).fetch_optional(&mut *tx.c).await?;
    let (bid, personal, by) = row.ok_or_else(|| not_found("view"))?;
    let b = Board::load(tx, bid).await.map_err(|_| not_found("view"))?;
    let mine = by.is_some() && by == tx.who.user;
    if personal && !mine { return Err(not_found("view")); }
    if !personal { b.need_structure()?; }
    let v = one(tx, id).await?;
    if v["locked"] == true && !mine && b.level != Level::Owner { return Err(Error::Forbidden("This view is locked. Only its creator or a board owner can change it.".into())); }
    Ok((b, v))
}
async fn say(tx: &mut Tx, b: &Board, verb: &str, v: &Value) -> Result<()> { if v["personal"] == true { return Ok(()); } let Some(id) = uid(&v["id"]) else { return Ok(()) }; events::emit(tx, Ev { verb, object_type: "view", object_id: id, board_id: Some(b.id), title: v["name"].as_str(), data: json!({}) }).await?; Ok(()) }

pub async fn create(tx: &mut Tx, b: &Board, body: Value) -> Result<Value> {
    let body = object(body)?; let personal = bool_of(&body, "personal")?.unwrap_or(false);
    if !personal { b.need_structure()?; } else if tx.who.user.is_none() { return field("personal", "Personal views need a person"); }
    let Some(name) = text_of(&body, "name", 200)? else { return field("name", "Enter a name") };
    let ty = body.get("type").and_then(Value::as_str).unwrap_or("table"); if !TYPES.contains(&ty) { return field("type", format!("`type` must be one of {}", TYPES.join(", "))); }
    let settings = body.get("settings").filter(|s| !s.is_null()).cloned().unwrap_or_else(|| json!({})); check(&settings)?;
    let default = bool_of(&body, "is_default")?.unwrap_or(false) && !personal;
    if default { sqlx::query("update views set is_default = false where board_id = $1").bind(b.id).execute(&mut *tx.c).await?; }
    let position = match num_of(&body, "position")? { Some(p) => p, None => sqlx::query_scalar("select coalesce(max(position), 0) + 1 from views where board_id = $1").bind(b.id).fetch_one(&mut *tx.c).await? };
    let id: Uuid = sqlx::query_scalar("insert into views (board_id, name, type, settings, personal, locked, is_default, position) values ($1,$2,$3,$4,$5,$6,$7,$8) returning id").bind(b.id).bind(name).bind(ty).bind(settings).bind(personal).bind(bool_of(&body, "locked")?.unwrap_or(false)).bind(default).bind(position).fetch_one(&mut *tx.c).await?;
    let v = one(tx, id).await?; say(tx, b, "created", &v).await?; Ok(v)
}
pub async fn create_h(ctx: Ctx, Path(id): Path<Uuid>, Json(body): Json<Value>) -> Result<(StatusCode, Json<Value>)> { let mut tx = ctx.tx().await?; let b = Board::load(&mut tx, id).await?; let v = create(&mut tx, &b, body).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(v))) }
pub async fn update_h(ctx: Ctx, Path(id): Path<Uuid>, Json(body): Json<Value>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let (b, old) = open(&mut tx, id).await?; let body = object(body)?;
    let ty = match body.get("type") { None => None, Some(t) => match t.as_str().filter(|t| TYPES.contains(t)) { Some(t) => Some(t), None => return field("type", "Unknown view type") } };
    let settings = body.get("settings").filter(|s| !s.is_null()); if let Some(s) = settings { check(s)?; }
    let personal = bool_of(&body, "personal")?;
    // Sharing a personal view adds to the board for everyone.
    if personal == Some(false) { b.need_structure()?; }
    if personal == Some(true) && uid(&old["created_by"]) != tx.who.user { return Err(Error::Forbidden("Only its creator can make a view personal".into())); }
    let default = bool_of(&body, "is_default")?; if default == Some(true) { b.need_structure()?; sqlx::query("update views set is_default = false where board_id = $1 and id <> $2").bind(b.id).bind(id).execute(&mut *tx.c).await?; }
    sqlx::query("update views set name = coalesce($2, name), type = coalesce($3, type), settings = coalesce($4, settings), personal = coalesce($5, personal), locked = coalesce($6, locked), is_default = coalesce($7, is_default), position = coalesce($8, position) where id = $1")
        .bind(id).bind(text_of(&body, "name", 200)?).bind(ty).bind(settings).bind(personal).bind(bool_of(&body, "locked")?).bind(default).bind(num_of(&body, "position")?).execute(&mut *tx.c).await?;
    let v = one(&mut tx, id).await?; say(&mut tx, &b, "updated", &v).await?; tx.commit().await?; Ok(Json(v))
}
pub async fn delete_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> {
    let mut tx = ctx.tx().await?; let (b, v) = open(&mut tx, id).await?;
    sqlx::query("update views set deleted_at = now() where id = $1").bind(id).execute(&mut *tx.c).await?;
    say(&mut tx, &b, "deleted", &v).await?; tx.commit().await?; Ok(StatusCode::NO_CONTENT)
}
