//! Where the records of a user-defined type live: a board whose columns are the type's properties. It brings views,
//! permissions, forms, automations, import, reports and the API along. [`sync`] keeps the two the same from then on.
use super::{props, sync};
use crate::{boards::board, crud, ctx::{App, Ctx, Tx}, error::{Result, bad, not_found}};
use axum::{Json, Router, extract::Path, http::StatusCode, routing::post};
use keystead_core::caps::{Access, Module};
use serde_json::{Map, Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/object-types/{id}/board", post(make)) }

async fn make(ctx: Ctx, Path(id): Path<Uuid>, body: Option<Json<Map<String, Value>>>) -> Result<(StatusCode, Json<Value>)> {
    let mut tx = ctx.tx().await?; let b = place(&mut tx, id, body.map(|b| b.0).unwrap_or_default()).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(b)))
}
/// Makes a board for a type's records.
pub async fn place(tx: &mut Tx, id: Uuid, mut head: Map<String, Value>) -> Result<Value> {
    tx.who.need(Module::Ontology, Access::Read)?; if !crud::check_ref(tx, "object_types", id).await? { return Err(not_found("object type")); }
    let (key, name, plural, icon, color): (String, String, Option<String>, Option<String>, Option<String>) = sqlx::query_as("select key, name, plural, icon, color from object_types where id = $1").bind(id).fetch_one(&mut *tx.c).await?;
    let plural = plural.filter(|p| !p.trim().is_empty()).unwrap_or_else(|| name.clone());
    let mut cols = vec![];
    for (_, p) in sync::effective(tx, &key).await? { if !props::computed(&p) && let Some(c) = props::as_column(tx, &p).await? { cols.push(c); } }
    if cols.len() > 300 { return bad("A type with more than 300 properties can't have a board"); }
    let mut views = vec![json!({"name": plural, "type": "table", "settings": {"group_by": "group_id"}})];
    for (ty, name, view, set) in [("status", "By stage", "kanban", "kanban_column"), ("date", "Calendar", "calendar", "date_column")] { if let Some(c) = cols.iter().find(|c| c["type"] == ty) { views.push(json!({"name": name, "type": view, "settings": {set: c["key"]}})); } }
    let prefix: String = key.chars().filter(char::is_ascii_alphabetic).take(4).collect::<String>().to_uppercase();
    let content = json!({"board": {}, "groups": [{"name": format!("All {}", plural.to_lowercase()), "color": color}], "columns": cols, "views": views, "items": []});
    head.retain(|k, _| matches!(k.as_str(), "name" | "workspace_id" | "folder_id" | "visibility"));
    for (k, v) in [("name", json!(plural)), ("item_name", json!(name)), ("icon", json!(icon)), ("color", json!(color)), ("key_prefix", json!(prefix))] { if !v.is_null() { head.entry(k).or_insert(v); } }
    head.insert("object_type_id".into(), json!(id));
    let b = board::create_from(tx, Value::Object(head), content, true).await?;
    // Lookups and formulas follow now that the links they read are there, and so do fields elsewhere that waited for this board.
    let made = b["id"].as_str().and_then(|i| i.parse().ok()).unwrap_or_default(); sync::bound(tx, made).await?; Ok(b)
}
