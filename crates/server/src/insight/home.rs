//! Where the records of a user-defined type live: a board whose columns are the type's properties. It brings views,
//! permissions, forms, automations, import, reports and the API along. A property added later reaches every board of the type.
use super::links::ancestry;
use crate::{boards::{board, column, model::Board}, crud, ctx::{App, Ctx, Tx}, error::{Result, bad, not_found}};
use axum::{Json, Router, extract::Path, http::StatusCode, routing::post};
use keystead_core::{caps::{Access, Module}, columns};
use serde_json::{Map, Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/object-types/{id}/board", post(make)) }

/// Keys an item already uses for itself.
const TAKEN: &[&str] = crate::boards::column::RESERVED;
const HUES: &[&str] = &["#0091ff", "#30a46c", "#f5a524", "#8e4ec6", "#e5484d", "#12a594", "#e93d82", "#8b8d98"];

/// The type's properties, then those of the types it is a kind of.
async fn properties(tx: &mut Tx, key: &str) -> Result<Vec<Value>> {
    let mut out: Vec<Value> = vec![];
    for k in ancestry(tx, key).await? {
        let p: Value = sqlx::query_scalar("select properties from object_types where key = $1 and deleted_at is null").bind(&k).fetch_one(&mut *tx.c).await?;
        for x in p.as_array().into_iter().flatten() { if !out.iter().any(|o| o["key"] == x["key"]) { out.push(x.clone()); } }
    }
    Ok(out)
}
/// The column that holds a property. `None` for the name, which every item has.
async fn as_column(tx: &mut Tx, p: &Value) -> Result<Option<Value>> {
    let (key, name) = (p["key"].as_str().unwrap_or_default(), p["name"].as_str().unwrap_or_default().replace(['{', '}', '#'], ""));
    if key == "name" || name.trim().is_empty() { return Ok(None); }
    let key = if TAKEN.contains(&key) { format!("{key}_value") } else { key.to_string() };
    if !columns::valid_key(&key) { return Ok(None); }
    let many = p["multiple"] == true;
    let (ty, settings) = match p["type"].as_str().unwrap_or("text") {
        "long" => ("long_text", json!({})), "num" => ("number", json!({"footer": "sum"})), "pct" => ("number", json!({"unit": "%", "unit_position": "right", "footer": "avg"})),
        "money" => ("number", json!({"unit": currency(tx).await?, "unit_position": "left", "footer": "sum"})),
        "date" => ("date", json!({})), "datetime" => ("date", json!({"with_time": true})), "bool" => ("checkbox", json!({})), "tags" => ("tags", json!({})), "link" => ("link", json!({})),
        "email" => ("email", json!({})), "phone" => ("phone", json!({})), "location" => ("location", json!({})), "file" => ("file", json!({})), "people" => ("people", json!({"multiple": many})), "rating" => ("rating", json!({})),
        "enum" => {
            let mut seen = vec![];
            let options: Vec<Value> = p["of"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::trim).filter(|l| !l.is_empty()).filter_map(|l| { let id = Some(columns::slug(l)).filter(|s| !s.is_empty() && !seen.contains(s))?; seen.push(id.clone()); Some(json!({"id": id, "label": l, "color": HUES[(seen.len() - 1) % HUES.len()]})) }).collect();
            (if many { "dropdown" } else { "status" }, if many { json!({"options": options, "multiple": true}) } else { json!({"options": options}) })
        }
        "record" => ("record", json!({"resource": p["of"].as_str().unwrap_or("companies"), "multiple": many})),
        "object" => {
            let boards: Vec<Uuid> = sqlx::query_scalar("select b.id from boards b join object_types o on o.id = b.object_type_id where o.key = $1 and o.deleted_at is null and b.deleted_at is null and board_access(b.id) <> 'none'").bind(p["of"].as_str()).fetch_all(&mut *tx.c).await?;
            if boards.is_empty() { return Ok(None); } // it joins once the other type has a home
            ("relation", json!({"board_ids": boards, "multiple": many}))
        }
        _ => ("text", json!({})),
    };
    Ok(Some(json!({"key": key, "name": name, "type": ty, "settings": settings, "required": p["required"] == true && ty != "file"})))
}
async fn currency(tx: &mut Tx) -> Result<String> { Ok(sqlx::query_scalar("select base_currency from orgs where id = cur_org()").fetch_one(&mut *tx.c).await?) }

async fn make(ctx: Ctx, Path(id): Path<Uuid>, body: Option<Json<Map<String, Value>>>) -> Result<(StatusCode, Json<Value>)> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Ontology, Access::Read)?;
    if !crud::check_ref(&mut tx, "object_types", id).await? { return Err(not_found("object type")); }
    let (key, name, plural, icon, color): (String, String, Option<String>, Option<String>, Option<String>) = sqlx::query_as("select key, name, plural, icon, color from object_types where id = $1").bind(id).fetch_one(&mut *tx.c).await?;
    let plural = plural.filter(|p| !p.trim().is_empty()).unwrap_or_else(|| name.clone());
    let mut cols = vec![];
    for p in properties(&mut tx, &key).await? { if let Some(c) = as_column(&mut tx, &p).await? { cols.push(c); } }
    if cols.len() > 300 { return bad("A type with more than 300 properties can't have a board"); }
    let mut views = vec![json!({"name": plural, "type": "table", "settings": {"group_by": "group_id"}})];
    for (ty, name, view, set) in [("status", "By stage", "kanban", "kanban_column"), ("date", "Calendar", "calendar", "date_column")] { if let Some(c) = cols.iter().find(|c| c["type"] == ty) { views.push(json!({"name": name, "type": view, "settings": {set: c["key"]}})); } }
    let prefix: String = key.chars().filter(char::is_ascii_alphabetic).take(4).collect::<String>().to_uppercase();
    let content = json!({"board": {}, "groups": [{"name": format!("All {}", plural.to_lowercase()), "color": color}], "columns": cols, "views": views, "items": []});
    let mut head = body.map(|b| b.0).unwrap_or_default(); head.retain(|k, _| matches!(k.as_str(), "name" | "workspace_id" | "folder_id" | "visibility"));
    for (k, v) in [("name", json!(plural)), ("item_name", json!(name)), ("icon", json!(icon)), ("color", json!(color)), ("key_prefix", json!(prefix))] { if !v.is_null() { head.entry(k).or_insert(v); } }
    head.insert("object_type_id".into(), json!(id));
    let b = board::create_from(&mut tx, Value::Object(head), content, true).await?;
    // Types that point here were waiting for this board.
    let waiting: Vec<Uuid> = sqlx::query_scalar("select id from object_types where deleted_at is null and properties @> jsonb_build_array(jsonb_build_object('type', 'object', 'of', $1::text))").bind(&key).fetch_all(&mut *tx.c).await?;
    for w in waiting { spread(&mut tx, w).await?; }
    tx.commit().await?; Ok((StatusCode::CREATED, Json(b)))
}

/// Adds properties that boards of this type, or of a kind of it, don't have yet. A column someone removed stays removed,
/// and nothing is ever taken away: a property dropped from the type leaves its column and values alone.
pub async fn spread(tx: &mut Tx, id: Uuid) -> Result<()> {
    let boards: Vec<(Uuid, String)> = sqlx::query_as("with recursive down(id, key, n) as (select id, key, 0 from object_types where id = $1 and deleted_at is null union all select o.id, o.key, n + 1 from down join object_types o on o.parent_key = down.key and o.deleted_at is null where n < 50) select b.id, d.key from boards b join down d on d.id = b.object_type_id where b.deleted_at is null and b.archived_at is null and board_access(b.id) <> 'none'").bind(id).fetch_all(&mut *tx.c).await?;
    for (b, key) in boards {
        if Board::load(tx, b).await?.need_structure().is_err() { continue; }
        for p in properties(tx, &key).await? {
            let Some(c) = as_column(tx, &p).await? else { continue };
            let had: bool = sqlx::query_scalar("select exists (select 1 from columns where board_id = $1 and scope = 'item' and (key = $2 or lower(name) = lower($3) and deleted_at is null))").bind(b).bind(c["key"].as_str()).bind(c["name"].as_str()).fetch_one(&mut *tx.c).await?;
            if !had { column::create(tx, b, c).await?; }
        }
    }
    Ok(())
}
