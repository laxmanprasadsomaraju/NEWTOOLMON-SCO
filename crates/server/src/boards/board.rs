//! Boards themselves: listing, creating from templates, copying, membership and lifecycle.
use super::{column::COLUMN, groups::GROUP, links, model::*, templates, views::{self, VIEW}};
use crate::{crud, ctx::{Ctx, Tx}, error::{Error, Result, bad, field, not_found}, events::{self, Ev}};
use axum::{Json, extract::{Path, Query}, http::StatusCode};
use keystead_core::{caps::{Access, Module}, columns::{self, ColumnType as T}, matching::relative_date};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

pub const MAX_COPY: usize = 20_000;
const BOARD: &str = "to_jsonb(b) - 'org_id' - 'custom' - 'deleted_at'";

async fn one(tx: &mut Tx, id: Uuid) -> Result<Value> { Ok(sqlx::query_scalar(&format!("select {BOARD} from boards b where id = $1")).bind(id).fetch_one(&mut *tx.c).await?) }
pub(super) async fn say(tx: &mut Tx, verb: &str, id: Uuid, name: &str, data: Value) -> Result<()> { events::emit(tx, Ev { verb, object_type: "board", object_id: id, board_id: Some(id), title: Some(name), data }).await?; Ok(()) }

#[derive(Deserialize)] pub struct ListQ { workspace_id: Option<Uuid>, #[serde(default)] archived: bool }
pub async fn list_h(ctx: Ctx, Query(q): Query<ListQ>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    let v: Vec<Value> = sqlx::query_scalar(&format!("select {BOARD} || jsonb_build_object('access', b.a, 'item_count', (select count(*) from items i where i.board_id = b.id and i.parent_id is null and i.deleted_at is null and i.archived_at is null)) - 'a'
        from (select x.*, board_access(x.id) as a from boards x where x.deleted_at is null and ($1::uuid is null or x.workspace_id = $1) and (x.archived_at is not null) = $2) b where b.a <> 'none' order by b.position, b.name, b.id")).bind(q.workspace_id).bind(q.archived).fetch_all(&mut *tx.c).await?;
    Ok(Json(json!({"total": v.len(), "data": v})))
}
async fn members(tx: &mut Tx, id: Uuid) -> Result<Vec<Value>> { Ok(sqlx::query_scalar("select jsonb_build_object('user_id', u.id, 'name', u.name, 'email', case when current_setting('app.role', true) = 'guest' then null else u.email end, 'color', u.color, 'avatar_url', u.avatar_url, 'access', case when b.created_by = u.id then 'owner' else bm.access end, 'scope', coalesce(bm.scope, 'all'), 'role', m.role) from boards b join memberships m on m.org_id = b.org_id and m.active join users u on u.id = m.user_id left join board_members bm on bm.board_id = b.id and bm.user_id = u.id where b.id = $1 and (bm.user_id is not null or b.created_by = u.id) order by u.name").bind(id).fetch_all(&mut *tx.c).await?) }
/// The board with everything needed to draw it.
pub async fn full(tx: &mut Tx, id: Uuid) -> Result<Value> {
    let b = Board::load(tx, id).await?; let board = one(tx, id).await?;
    let seen: Vec<Uuid> = b.cols.iter().filter(|c| c.visible).map(|c| c.id).collect();
    let groups: Vec<Value> = sqlx::query_scalar(&format!("select {GROUP} from groups g where board_id = $1 and deleted_at is null and archived_at is null order by position, created_at, id")).bind(id).fetch_all(&mut *tx.c).await?;
    let columns: Vec<Value> = sqlx::query_scalar(&format!("select {COLUMN} from columns c where id = any($1) order by position, created_at, id")).bind(&seen).fetch_all(&mut *tx.c).await?;
    let views: Vec<Value> = sqlx::query_scalar(&format!("select {VIEW} from views v where board_id = $1 and deleted_at is null and (not personal or created_by = cur_user()) order by position, created_at, id")).bind(id).fetch_all(&mut *tx.c).await?;
    Ok(json!({"board": board, "access": b.level.key(), "can": b.can(), "groups": groups, "columns": columns, "views": views, "members": members(tx, id).await?}))
}
pub async fn get_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; Ok(Json(full(&mut tx, id).await?)) }

async fn place(tx: &mut Tx, workspace: Uuid, folder: Option<Uuid>) -> Result<()> {
    // A closed workspace accepts boards only from its members.
    let ok: bool = sqlx::query_scalar("select exists(select 1 from workspaces w left join workspace_members m on m.workspace_id = w.id and m.user_id = cur_user() where w.id = $1 and w.deleted_at is null and ($2 or (coalesce(m.access, 'editor') <> 'viewer' and (w.visibility = 'open' or m.user_id is not null or w.created_by = cur_user() or current_setting('app.role', true) in ('owner','admin')))))").bind(workspace).bind(tx.who.system).fetch_one(&mut *tx.c).await?;
    if !ok { return field("workspace_id", "Choose a workspace you can add boards to"); }
    if let Some(f) = folder { let ok: bool = sqlx::query_scalar("select exists(select 1 from folders where id = $1 and workspace_id = $2 and deleted_at is null)").bind(f).bind(workspace).fetch_one(&mut *tx.c).await?; if !ok { return field("folder_id", "That folder isn't in this workspace"); } }
    Ok(())
}
fn visibility(b: &Map<String, Value>) -> Result<Option<&str>> { match b.get("visibility") { None | Some(Value::Null) => Ok(None), Some(v) => match v.as_str().filter(|s| ["main", "private", "shareable"].contains(s)) { Some(s) => Ok(Some(s)), None => field("visibility", "`visibility` must be main, private or shareable") } } }
fn prefix(b: &Map<String, Value>) -> Result<Option<String>> { match b.get("key_prefix") { None | Some(Value::Null) => Ok(None), Some(v) => { let s = v.as_str().unwrap_or("").trim().to_uppercase(); if (1..=10).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_alphanumeric()) { Ok(Some(s)) } else { field("key_prefix", "Use 1 to 10 letters or digits") } } } }

pub async fn create(tx: &mut Tx, body: Value) -> Result<Value> {
    tx.who.need(Module::Work, Access::Write)?;
    let (content, builtin) = match body.get("template").and_then(Value::as_str).filter(|t| !t.is_empty()) {
        None => (templates::default(), true),
        Some(t) => match templates::builtin(t) { Some(c) => (c, true), None => { let id = Uuid::parse_str(t).map_err(|_| Error::Field { field: "template".into(), message: "Unknown template".into() })?; (sqlx::query_scalar("select content from templates where id = $1 and kind = 'board' and deleted_at is null").bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| Error::Field { field: "template".into(), message: "Unknown template".into() })?, false) } },
    };
    let b = create_from(tx, body, content, builtin).await?; if let Some(id) = uid(&b["id"]).filter(|_| !b["object_type_id"].is_null()) { crate::insight::sync::bound(tx, id).await?; } Ok(b)
}
/// A board made of the given content. `ours` content must be right in every detail; other content keeps what fits.
pub async fn create_from(tx: &mut Tx, body: Value, content: Value, ours: bool) -> Result<Value> {
    tx.who.need(Module::Work, Access::Write)?;
    let body = object(body)?;
    let Some(name) = text_of(&body, "name", 200)? else { return field("name", "Enter a name") };
    let workspace = match id_of(&body, "workspace_id")?.flatten() { Some(w) => w, None => sqlx::query_scalar("select id from workspaces where deleted_at is null and visibility = 'open' order by position, created_at limit 1").fetch_optional(&mut *tx.c).await?.ok_or_else(|| Error::Field { field: "workspace_id".into(), message: "Choose a workspace".into() })? };
    let folder = id_of(&body, "folder_id")?.flatten(); place(tx, workspace, folder).await?;
    let mut head = content["board"].as_object().cloned().unwrap_or_default();
    for (k, v) in &body { if !v.is_null() { head.insert(k.clone(), v.clone()); } }
    let ot = id_of(&head, "object_type_id")?.flatten(); if let Some(o) = ot && !crud::check_ref(tx, "object_types", o).await? { return field("object_type_id", "That object type doesn't exist"); }
    let settings = head.get("settings").filter(|s| s.is_object()).cloned().unwrap_or_else(|| json!({})); check_settings(&settings)?;
    let id: Uuid = sqlx::query_scalar("insert into boards (name, description, workspace_id, folder_id, icon, color, visibility, item_name, key_prefix, object_type_id, settings, position) values ($1,$2,$3,$4,coalesce($5,'table'),coalesce($6,'#5b5bd6'),coalesce($7,'main'),coalesce($8,'Item'),coalesce($9,'T'),$10,$11,(select coalesce(max(position), 0) + 1 from boards)) returning id")
        .bind(&name).bind(head.get("description").and_then(Value::as_str)).bind(workspace).bind(folder).bind(text_of(&head, "icon", 60)?).bind(color_of(&head, "color")?).bind(visibility(&head)?).bind(text_of(&head, "item_name", 60)?).bind(prefix(&head)?).bind(ot).bind(settings).fetch_one(&mut *tx.c).await?;
    say(tx, "created", id, &name, json!({"template": body.get("template")})).await?;
    fill(tx, id, &content, if ours { Fill::Builtin } else { Fill::Saved }, body.get("with_items") != Some(&Value::Bool(false))).await?;
    one(tx, id).await
}
fn check_settings(s: &Value) -> Result<()> {
    if !s.is_object() || s.to_string().len() > 100_000 { return field("settings", "Board settings must be a reasonably small object"); }
    if !s["dependency_mode"].is_null() && !s["dependency_mode"].as_str().is_some_and(|m| ["none", "flexible", "strict"].contains(&m)) { return field("settings", "`dependency_mode` must be none, flexible or strict"); }
    Ok(())
}
pub async fn create_h(ctx: Ctx, Json(b): Json<Value>) -> Result<(StatusCode, Json<Value>)> { let mut tx = ctx.tx().await?; let v = create(&mut tx, b).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(v))) }

// ───────────── content: the portable form behind templates and copies ─────────────
#[derive(Clone, Copy, PartialEq)] enum Fill { /** ours: any mistake is a bug */ Builtin, /** user-made: skip what no longer fits */ Saved, /** a copy in this organisation: links to other things survive */ Copy }

/// A board as data. Items keep their ids so links between them can be rebuilt on the other side.
async fn content(tx: &mut Tx, b: &Board, with_items: bool, copy: bool) -> Result<Value> {
    let head: Value = sqlx::query_scalar("select jsonb_build_object('description', description, 'icon', icon, 'color', color, 'item_name', item_name, 'key_prefix', key_prefix, 'settings', settings) from boards where id = $1").bind(b.id).fetch_one(&mut *tx.c).await?;
    let gs: Vec<(Uuid, String, String)> = sqlx::query_as("select id, name, color from groups where board_id = $1 and deleted_at is null and archived_at is null order by position, created_at").bind(b.id).fetch_all(&mut *tx.c).await?;
    let columns: Vec<Value> = b.cols.iter().filter(|c| c.visible).map(|c| { let mut s = c.settings.clone(); if let Some(m) = s.as_object_mut() { m.shift_remove("two_way_column_id"); } json!({"id": c.id, "key": c.key, "name": c.name, "type": c.ty.key(), "settings": s, "scope": if c.sub { "subitem" } else { "item" }, "width": c.width, "required": c.required, "uniq": c.uniq, "locked": c.locked, "hidden": c.hidden, "description": c.description, "view_restricted_to": if copy { json!(c.restricted) } else { Value::Null }}) }).collect();
    let views: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('name', name, 'type', type, 'settings', settings, 'is_default', is_default) from views where board_id = $1 and deleted_at is null and not personal order by position, created_at").bind(b.id).fetch_all(&mut *tx.c).await?;
    let mut items = vec![];
    if with_items {
        let rows: Vec<Row> = sqlx::query_as(&format!("select {ROW_FULL} from items t left join groups g on g.id = t.group_id where t.board_id = $1 and t.deleted_at is null and t.archived_at is null order by g.position, t.position, t.seq")).bind(b.id).fetch_all(&mut *tx.c).await?;
        if rows.len() > MAX_COPY { return bad(format!("Boards with more than {MAX_COPY} items can't be copied with their items")); }
        for r in rows { let sub = r.parent_id.is_some(); let cells: Map<String, Value> = b.seen(sub).filter(|c| c.ty != T::Vote && (copy || !matches!(c.ty, T::People | T::Relation | T::Record | T::Doc))).filter_map(|c| r.cells.get(&c.key).map(|v| (c.key.clone(), v.clone()))).collect(); items.push(json!({"id": r.id, "parent": r.parent_id, "group": gs.iter().position(|g| Some(g.0) == r.group_id), "name": r.name, "cells": cells, "description": r.description})); }
    }
    Ok(json!({"board": head, "groups": gs.iter().map(|g| json!({"id": g.0, "name": g.1, "color": g.2})).collect::<Vec<_>>(), "columns": columns, "views": views, "items": items, "source_board_id": b.id}))
}

/// Rewrites ids from the original to the copy. Ids that weren't copied are kept or dropped by `keep`.
fn remap(v: &Value, map: &HashMap<String, Uuid>, keep: bool) -> Value {
    let one = |x: &Value| { let id = x.as_str().or_else(|| x["id"].as_str())?; let new = match map.get(id) { Some(n) => n.to_string(), None if keep => id.to_string(), None => return None }; Some(if x.is_object() { let mut o = x.clone(); o["id"] = new.into(); o } else { new.into() }) };
    match v { Value::Array(a) => a.iter().filter_map(one).collect(), o => o.clone() }
}
/// `@+3` in a template's dates means three days after the board is made.
fn redate(v: &mut Value, today: chrono::NaiveDate) { if let Some(m) = v.as_object_mut() { for k in ["date", "start", "end"] { if let Some(d) = m.get(k).and_then(Value::as_str).filter(|s| s.starts_with('@')).and_then(|s| relative_date(s, today)) { m.insert(k.into(), d.to_string().into()); } } } }

async fn fill(tx: &mut Tx, id: Uuid, c: &Value, how: Fill, with_items: bool) -> Result<()> {
    let list = |k: &str| c[k].as_array().map(Vec::as_slice).unwrap_or_default();
    let today = Clock::load(tx).await?.today();
    let mut gids = vec![];
    for (i, g) in list("groups").iter().enumerate() { gids.push(sqlx::query_scalar::<_, Uuid>("insert into groups (board_id, name, color, position) values ($1,$2,coalesce($3,'#5b5bd6'),$4) returning id").bind(id).bind(g["name"].as_str().unwrap_or("Group").chars().take(200).collect::<String>()).bind(g["color"].as_str()).bind(i as f64 + 1.0).fetch_one(&mut *tx.c).await?); }
    let source = c["source_board_id"].as_str().map(str::to_string);
    let mut swaps: Vec<(String, String)> = gids.iter().zip(list("groups")).filter_map(|(n, g)| Some((g["id"].as_str()?.to_string(), n.to_string()))).collect();
    for (i, x) in list("columns").iter().enumerate() {
        let (Some(ty), key) = (x["type"].as_str().and_then(T::parse), x["key"].as_str().unwrap_or("")) else { if how == Fill::Builtin { return bad(format!("template column type {}", x["type"])); } continue };
        if !columns::valid_key(key) { if how == Fill::Builtin { return bad(format!("template column key {key}")); } continue; }
        let mut s = match columns::normalize_settings(ty, &x["settings"]) { Ok(s) => s, Err(e) if how == Fill::Builtin => return bad(format!("template column {key}: {e}")), Err(_) => ty.default_settings() };
        if ty == T::Relation && let Some(l) = s["board_ids"].as_array_mut() { // a board linked to itself links to its copy
            for b in l.iter_mut() { if b.as_str() == source.as_deref() && source.is_some() { *b = id.to_string().into(); } }
            if how == Fill::Saved { l.retain(|b| *b == id.to_string()); }
        }
        let only: Option<Vec<Uuid>> = Some(ids(&x["view_restricted_to"])).filter(|l| how == Fill::Copy && !l.is_empty());
        let new: Uuid = sqlx::query_scalar("insert into columns (board_id, key, name, type, settings, scope, width, position, required, uniq, locked, hidden, description, view_restricted_to) values ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14) on conflict do nothing returning id").bind(id).bind(key).bind(x["name"].as_str().unwrap_or(ty.label()).chars().take(200).collect::<String>()).bind(ty.key()).bind(&s).bind(if x["scope"] == "subitem" { "subitem" } else { "item" }).bind(x["width"].as_i64().unwrap_or(150).clamp(40, 1200) as i32).bind(i as f64 + 1.0).bind(x["required"] == true).bind(x["uniq"] == true).bind(x["locked"] == true).bind(x["hidden"] == true).bind(x["description"].as_str()).bind(only).fetch_optional(&mut *tx.c).await?.ok_or_else(|| Error::Bad(format!("Template uses the column key {key} twice")))?;
        if let Some(o) = x["id"].as_str() { swaps.push((o.into(), new.to_string())); }
    }
    for (i, v) in list("views").iter().enumerate() {
        let ty = v["type"].as_str().filter(|t| views::TYPES.contains(t)).unwrap_or("table");
        let mut text = v["settings"].to_string(); for (a, b) in &swaps { text = text.replace(a, b); } // views name groups and columns by id in places
        let s: Value = serde_json::from_str(&text).ok().filter(Value::is_object).unwrap_or_else(|| json!({})); if views::check(&s).is_err() { if how == Fill::Builtin { return bad(format!("template view {}", v["name"])); } continue; }
        sqlx::query("insert into views (board_id, name, type, settings, is_default, position) values ($1,$2,$3,$4,$5,$6)").bind(id).bind(v["name"].as_str().unwrap_or("View").chars().take(200).collect::<String>()).bind(ty).bind(s).bind(v["is_default"].as_bool().unwrap_or(i == 0)).bind(i as f64 + 1.0).execute(&mut *tx.c).await?;
    }
    if with_items && !list("items").is_empty() { fill_items(tx, id, list("items"), &gids, how, today).await?; }
    Ok(())
}
async fn fill_items(tx: &mut Tx, id: Uuid, items: &[Value], gids: &[Uuid], how: Fill, today: chrono::NaiveDate) -> Result<()> {
    if items.len() > MAX_COPY { return bad("This template has too many items"); }
    // The board was just made by this caller, so load it as system: its creator owns it either way.
    let was = std::mem::replace(&mut tx.who.system, true); let b = Board::load(tx, id).await; tx.who.system = was; let b = b?;
    let map: HashMap<String, Uuid> = items.iter().filter_map(|i| Some((i["id"].as_str()?.to_string(), Uuid::new_v4()))).collect();
    let mut rows: Vec<Value> = vec![]; let mut group: HashMap<Uuid, Option<Uuid>> = HashMap::new();
    for (n, i) in items.iter().enumerate() {
        let new = i["id"].as_str().and_then(|k| map.get(k).copied()).unwrap_or_else(Uuid::new_v4);
        let parent = i["parent"].as_str().and_then(|p| map.get(p).copied()).filter(|p| *p != new); if i["parent"].is_string() && parent.is_none() { continue; }
        let g = i["group"].as_u64().and_then(|g| gids.get(g as usize)).or(gids.first()).copied(); group.insert(new, g);
        let mut cells = Map::new();
        for (k, v) in i["cells"].as_object().into_iter().flatten() {
            let Some(c) = b.col(parent.is_some(), k) else { if how == Fill::Builtin { return bad(format!("template item uses unknown column {k}")); } continue };
            let mut v = v.clone(); if how != Fill::Copy { redate(&mut v, today); }
            v = match c.ty { T::Dependency => remap(&v, &map, false), T::Relation => remap(&v, &map, how == Fill::Copy), T::People | T::Record | T::Doc if how != Fill::Copy => continue, _ => v };
            match columns::validate(c.ty, &v, &c.settings) { Ok(Value::Null) => {} Ok(v) => { cells.insert(k.clone(), v); } Err(e) if how == Fill::Builtin => return bad(format!("template item {}: {k} {e}", i["name"])), Err(_) => {} }
        }
        rows.push(json!({"id": new, "parent_id": parent, "group_id": g, "name": i["name"].as_str().filter(|n| !n.trim().is_empty()).unwrap_or("Untitled").chars().take(2000).collect::<String>(), "seq": n + 1, "cells": cells, "position": n + 1, "description": i["description"]}));
    }
    sqlx::query("insert into items (id, board_id, group_id, parent_id, name, seq, cells, position, description, updated_by) select x.id, $1, x.group_id, x.parent_id, x.name, x.seq, x.cells, x.position, case when x.description = 'null'::jsonb then null else x.description end, cur_user() from jsonb_to_recordset($2) x(id uuid, group_id uuid, parent_id uuid, name text, seq bigint, cells jsonb, position float8, description jsonb)").bind(id).bind(json!(rows)).execute(&mut *tx.c).await?;
    sqlx::query("insert into counters (key, value) values ($1, $2) on conflict (org_id, key) do update set value = excluded.value").bind(format!("board:{id}")).bind(items.len() as i64).execute(&mut *tx.c).await?;
    links::rebuild(tx, &b).await
}

// ───────────── lifecycle ─────────────
pub async fn update_h(ctx: Ctx, Path(id): Path<Uuid>, Json(body): Json<Value>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let b = Board::load(&mut tx, id).await?; b.need_structure()?; let body = object(body)?;
    if body.contains_key("visibility") || body.contains_key("permissions") || body.contains_key("workspace_id") { b.need_owner()?; }
    let old = one(&mut tx, id).await?;
    let mode = match body.get("permissions") { None => None, Some(v) => match v.as_str().filter(|m| ["edit", "content", "assigned", "view"].contains(m)) { Some(m) => Some(m), None => return field("permissions", "`permissions` must be edit, content, assigned or view") } };
    let (ws, folder) = (id_of(&body, "workspace_id")?.flatten(), id_of(&body, "folder_id")?);
    let moved = ws.is_some_and(|w| Some(w) != uid(&old["workspace_id"]));
    if moved || matches!(folder, Some(Some(_))) { let w = ws.or_else(|| uid(&old["workspace_id"])).ok_or_else(|| not_found("workspace"))?; place(&mut tx, w, folder.flatten()).await?; }
    let folder = if moved && folder.is_none() { Some(None) } else { folder };
    let ot = id_of(&body, "object_type_id")?; if let Some(Some(o)) = ot && !crud::check_ref(&mut tx, "object_types", o).await? { return field("object_type_id", "That object type doesn't exist"); }
    let settings = match body.get("settings") { None | Some(Value::Null) => None, Some(s) => { let mut m = b.settings.clone(); let Some(o) = s.as_object() else { return field("settings", "`settings` must be an object") }; if !m.is_object() { m = json!({}); } for (k, v) in o { if v.is_null() { if let Some(x) = m.as_object_mut() { x.shift_remove(k); } } else { m[k] = v.clone(); } } check_settings(&m)?; Some(m) } };
    sqlx::query("update boards set name = coalesce($2, name), description = case when $3 then $4 else description end, workspace_id = coalesce($5, workspace_id), folder_id = case when $6 then $7 else folder_id end, icon = coalesce($8, icon), color = coalesce($9, color), visibility = coalesce($10, visibility), item_name = coalesce($11, item_name), key_prefix = coalesce($12, key_prefix), object_type_id = case when $13 then $14 else object_type_id end, permissions = coalesce($15, permissions), settings = coalesce($16, settings), position = coalesce($17, position) where id = $1")
        .bind(id).bind(text_of(&body, "name", 200)?).bind(body.contains_key("description")).bind(body.get("description").and_then(Value::as_str)).bind(ws).bind(folder.is_some()).bind(folder.flatten()).bind(text_of(&body, "icon", 60)?).bind(color_of(&body, "color")?).bind(visibility(&body)?).bind(text_of(&body, "item_name", 60)?).bind(prefix(&body)?).bind(ot.is_some()).bind(ot.flatten()).bind(mode).bind(settings).bind(num_of(&body, "position")?).execute(&mut *tx.c).await?;
    if ot.flatten().is_some_and(|o| Some(o) != uid(&old["object_type_id"])) { crate::insight::sync::bound(&mut tx, id).await?; }
    let new = one(&mut tx, id).await?; let ch = events::diff(&old, &new);
    if ch.as_object().is_some_and(|c| !c.is_empty()) { say(&mut tx, "updated", id, new["name"].as_str().unwrap_or(""), json!({"changes": ch})).await?; }
    tx.commit().await?; Ok(Json(new))
}
pub async fn delete_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> {
    let mut tx = ctx.tx().await?; let b = Board::load(&mut tx, id).await?; b.need_owner()?;
    sqlx::query("update boards set deleted_at = now() where id = $1").bind(id).execute(&mut *tx.c).await?;
    say(&mut tx, "deleted", id, &b.name, json!({})).await?; tx.commit().await?; Ok(StatusCode::NO_CONTENT)
}
async fn set_archived(ctx: Ctx, id: Uuid, on: bool) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let b = Board::load(&mut tx, id).await?; b.need_owner()?;
    sqlx::query("update boards set archived_at = case when $2 then coalesce(archived_at, now()) end where id = $1").bind(id).bind(on).execute(&mut *tx.c).await?;
    if b.archived != on { say(&mut tx, if on { "archived" } else { "restored" }, id, &b.name, json!({})).await?; }
    let v = one(&mut tx, id).await?; tx.commit().await?; Ok(Json(v))
}
pub async fn archive_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { set_archived(ctx, id, true).await }
pub async fn unarchive_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { set_archived(ctx, id, false).await }
pub async fn restore_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    let gone: Option<bool> = sqlx::query_scalar("select deleted_at is not null from boards where id = $1").bind(id).fetch_optional(&mut *tx.c).await?;
    match (gone, level(&mut tx, id).await?) { (None, _) | (_, Level::None) => return Err(not_found("board")), (_, Level::Owner) => {} _ => return Err(Error::Forbidden("Only a board owner can restore it".into())) }
    sqlx::query("update boards set deleted_at = null where id = $1").bind(id).execute(&mut *tx.c).await?;
    let v = one(&mut tx, id).await?; if gone == Some(true) { say(&mut tx, "restored", id, v["name"].as_str().unwrap_or(""), json!({})).await?; } tx.commit().await?; Ok(Json(v))
}

#[derive(Deserialize)] pub struct Member { user_id: Uuid, #[serde(default = "editor")] access: String, #[serde(default)] scope: Option<String> }
fn editor() -> String { "editor".into() }
/// Replaces the member list. This is the only way guests reach a board.
pub async fn members_h(ctx: Ctx, Path(id): Path<Uuid>, Json(list): Json<Vec<Member>>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let b = Board::load(&mut tx, id).await?; b.need_owner()?;
    if list.len() > 2000 { return bad("Too many members"); }
    for m in &list { if Level::parse(&m.access) == Level::None { return field("access", "`access` must be owner, editor or viewer"); } }
    if list.iter().any(|m| m.scope.as_deref().is_some_and(|s| s != "all" && s != "assigned")) { return field("scope", "Use all or assigned"); }
    let ids: Vec<Uuid> = list.iter().map(|m| m.user_id).collect::<HashSet<_>>().into_iter().collect(); if ids.len() != list.len() { return field("user_id", "Someone is listed twice"); }
    let guests: Vec<(Uuid, String)> = sqlx::query_as("select user_id, role from memberships where org_id = cur_org() and user_id = any($1)").bind(&ids).fetch_all(&mut *tx.c).await?;
    if guests.len() != ids.len() { return field("user_id", "Someone listed isn't in this organisation"); }
    if list.iter().any(|m| m.access == "owner" && guests.iter().any(|g| g.0 == m.user_id && g.1 == "guest")) { return field("access", "Guests can't own boards"); }
    if list.iter().any(|m| m.scope.as_deref() == Some("assigned") && guests.iter().any(|g| g.0 == m.user_id && g.1 != "guest")) { return field("scope", "Only guests can be limited to what they are on"); }
    let before: Vec<Uuid> = sqlx::query_scalar("select user_id from board_members where board_id = $1").bind(id).fetch_all(&mut *tx.c).await?;
    let access: Vec<String> = list.iter().map(|m| m.access.clone()).collect(); let who: Vec<Uuid> = list.iter().map(|m| m.user_id).collect();
    let scope: Vec<Option<String>> = list.iter().map(|m| m.scope.clone()).collect(); let said: Vec<Uuid> = list.iter().filter(|m| m.scope.is_some()).map(|m| m.user_id).collect();
    sqlx::query("delete from item_guests where item_id in (select id from items where board_id = $1) and not (user_id = any($2))").bind(id).bind(&who).execute(&mut *tx.c).await?;
    sqlx::query("delete from board_members where board_id = $1 and not (user_id = any($2))").bind(id).bind(&who).execute(&mut *tx.c).await?;
    sqlx::query("insert into board_members (board_id, user_id, access, scope) select $1, x.u, x.a, coalesce(x.s, 'all') from unnest($2::uuid[], $3::text[], $4::text[]) x(u, a, s) on conflict (board_id, user_id) do update set access = excluded.access, scope = case when excluded.user_id = any($5) then excluded.scope else board_members.scope end").bind(id).bind(&who).bind(&access).bind(&scope).bind(&said).execute(&mut *tx.c).await?;
    let added: Vec<&Uuid> = who.iter().filter(|u| !before.contains(u)).collect(); let removed: Vec<&Uuid> = before.iter().filter(|u| !who.contains(u)).collect();
    say(&mut tx, "members_changed", id, &b.name, json!({"added": added, "removed": removed})).await?;
    let v = members(&mut tx, id).await?; tx.commit().await?; Ok(Json(json!(v)))
}

pub async fn duplicate_h(ctx: Ctx, Path(id): Path<Uuid>, body: Option<Json<Value>>) -> Result<(StatusCode, Json<Value>)> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Work, Access::Write)?;
    let b = Board::load(&mut tx, id).await?; let body = body.map(|b| object(b.0)).transpose()?.unwrap_or_default();
    let with = bool_of(&body, "with_items")?.unwrap_or(false); let c = content(&mut tx, &b, with, true).await?;
    let name = text_of(&body, "name", 200)?.unwrap_or_else(|| format!("{} (copy)", b.name.chars().take(190).collect::<String>()));
    // The copy is no more open than the original; its creator owns it.
    let new: Uuid = sqlx::query_scalar("insert into boards (name, description, workspace_id, folder_id, icon, color, visibility, item_name, key_prefix, object_type_id, permissions, settings, position) select $2, description, workspace_id, folder_id, icon, color, visibility, item_name, key_prefix, object_type_id, permissions, settings, position + 0.5 from boards where id = $1 returning id").bind(id).bind(&name).fetch_one(&mut *tx.c).await?;
    say(&mut tx, "created", new, &name, json!({"duplicated_from": id})).await?;
    fill(&mut tx, new, &c, Fill::Copy, with).await?;
    let v = one(&mut tx, new).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(v)))
}
pub async fn save_template_h(ctx: Ctx, Path(id): Path<Uuid>, Json(body): Json<Value>) -> Result<(StatusCode, Json<Value>)> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Work, Access::Write)?; let b = Board::load(&mut tx, id).await?; b.need_structure()?;
    let body = object(body)?; let name = text_of(&body, "name", 200)?.unwrap_or_else(|| b.name.clone());
    // A template is open to everyone who can make boards, so values limited to some people stay out.
    let mut open = b.clone(); for c in &mut open.cols { c.visible &= !c.is_restricted(); }
    let c = content(&mut tx, &open, bool_of(&body, "with_items")?.unwrap_or(false), false).await?;
    let v: Value = sqlx::query_scalar("insert into templates (kind, name, description, category, icon, content) select 'board', $2, coalesce($3, description), coalesce($4, 'My templates'), icon, $5 from boards where id = $1 returning jsonb_build_object('id', id, 'key', id, 'name', name, 'description', description, 'category', category, 'icon', icon, 'builtin', false)").bind(id).bind(&name).bind(body.get("description").and_then(Value::as_str)).bind(body.get("category").and_then(Value::as_str)).bind(c).fetch_one(&mut *tx.c).await?;
    if let Some(t) = uid(&v["id"]) { events::emit(&mut tx, Ev { verb: "created", object_type: "template", object_id: t, board_id: None, title: Some(&name), data: json!({}) }).await?; }
    tx.commit().await?; Ok((StatusCode::CREATED, Json(v)))
}
pub async fn templates_h(ctx: Ctx) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Work, Access::Read)?;
    let mut v = templates::list();
    let own: Vec<(Uuid, String, Option<String>, Option<String>, Option<String>, Value)> = sqlx::query_as("select id, name, description, category, icon, content from templates where kind = 'board' and deleted_at is null order by name").fetch_all(&mut *tx.c).await?;
    v.extend(own.iter().map(|t| templates::card(&t.0.to_string(), &t.1, t.2.as_deref().unwrap_or(""), t.3.as_deref().unwrap_or("My templates"), t.4.as_deref().unwrap_or("table"), false, &t.5)));
    Ok(Json(json!({"total": v.len(), "data": v})))
}

/// Attached to generic CRUD: a sprint's rows follow its board's permissions.
pub async fn guard_row(tx: &mut Tx, resource: &str, body: &Map<String, Value>, old: Option<&Value>) -> Result<()> {
    if resource != "sprints" { return Ok(()); }
    for id in [body.get("board_id"), old.map(|o| &o["board_id"])].into_iter().flatten().filter_map(uid) { Board::load(tx, id).await?.need_items()?; }
    Ok(())
}
