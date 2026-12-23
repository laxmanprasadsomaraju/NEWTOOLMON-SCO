//! Moving, copying, archiving and reordering items, one at a time or in bulk.
use super::{items::{self, Changes}, links, model::*};
use crate::{ctx::{Ctx, Tx}, error::{Error, Result, bad, field, not_found}};
use axum::{Json, extract::Path, http::StatusCode};
use keystead_core::columns::{self, ColumnType as T};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

/// Whether everyone who will see `t` could already see `f`. Restricted is not enough: a mover could restrict the target to themselves.
fn no_wider(f: &Column, t: &Column) -> bool {
    let Some(may) = f.restricted.as_ref().filter(|r| !r.is_empty()) else { return true };
    t.restricted.as_ref().is_some_and(|r| !r.is_empty() && r.iter().all(|u| may.contains(u)))
}
/// Fits cells to another set of columns: by `map` (from key → to key), else same key, else same name.
/// Options are matched by label, since two boards' ids for "Done" need not agree.
pub fn carry(from: &Board, fsub: bool, cells: &Map<String, Value>, to: &Board, tsub: bool, map: &Map<String, Value>, names: &HashMap<Uuid, String>) -> Map<String, Value> {
    let name = |s: &str| Uuid::parse_str(s).ok().and_then(|u| names.get(&u).cloned());
    let mut out = Map::new();
    for (k, v) in cells {
        let Some(f) = from.col(fsub, k) else { continue };
        let t = match map.get(k) { Some(Value::String(t)) => to.col(tsub, t), Some(_) => None, None => to.scope(tsub).find(|c| c.key == *k && c.ty == f.ty).or_else(|| to.scope(tsub).find(|c| c.name.eq_ignore_ascii_case(&f.name) && c.ty == f.ty)).or_else(|| to.scope(tsub).find(|c| c.name.eq_ignore_ascii_case(&f.name))) };
        // Dependencies stay within a board, and a restricted value must not surface in an open column.
        let Some(t) = t.filter(|t| !(t.ty == T::Dependency && from.id != to.id) && no_wider(f, t)) else { continue };
        let v = if f.ty.has_options() && t.ty.has_options() { let l = columns::labels(f.ty, v, &f.settings, &name); let l: Vec<String> = l.iter().filter_map(|l| columns::option_id(&t.settings, l)).collect(); if l.is_empty() { None } else if t.ty == T::Status || (t.ty == T::Dropdown && t.settings["multiple"] != true) { Some(l[0].clone().into()) } else { Some(json!(l)) } } else { columns::convert(f.ty, v, &f.settings, t.ty, &t.settings, &name) };
        if let Some(v) = v { out.insert(t.key.clone(), v); }
    }
    out
}

/// Moves an item and its subitems to another board. They get that board's numbering.
pub async fn to_board(tx: &mut Tx, from: &Board, id: Uuid, to: &Board, group: Option<Uuid>, map: &Map<String, Value>) -> Result<()> {
    let row = Row::find(tx, id, true).await?; from.need_item(tx, &row).await?; to.need_items()?;
    let group = match group { Some(g) => { items::group_in(tx, to.id, g).await?; Some(g) } None => items::first_group(tx, to.id).await? };
    let (names, none) = (people(tx).await?, Map::new());
    let mut kids = super::query::descendants(tx, &[id]).await?;
    let archived: Vec<Row> = sqlx::query_as(&format!("with recursive d as (select id from items where parent_id = $1 union select i.id from items i join d on i.parent_id = d.id) select {ROW} from items t join d on d.id = t.id where t.archived_at is not null or t.deleted_at is not null")).bind(id).fetch_all(&mut *tx.c).await?;
    kids.extend(archived);
    let all: Vec<Uuid> = std::iter::once(id).chain(kids.iter().map(|k| k.id)).collect();
    // Files follow their column. Without one on the other side they stay on the item, unless that would show them to more people.
    let held: Vec<(Uuid, String, bool)> = sqlx::query_as("select f.id, f.column_key, i.parent_id is not null from files f join items i on i.id = f.object_id where f.object_type = 'item' and f.object_id = any($1) and f.column_key is not null").bind(&all).fetch_all(&mut *tx.c).await?;
    for (file, key, sub) in held {
        let (f, t) = (from.col(sub, &key), to.col(sub, &key).filter(|t| t.ty == T::File));
        if f.is_some_and(|f| f.is_restricted() && !t.is_some_and(|t| no_wider(f, t))) { return Err(Error::Conflict("This item holds files that only some people may see, and the other board has no matching column for them".into())); }
        if t.is_none() { sqlx::query("update files set column_key = null where id = $1").bind(file).execute(&mut *tx.c).await?; }
    }
    // Items left behind can't depend on ones that have gone.
    let stay: Vec<Row> = sqlx::query_as(&format!("select {ROW} from items t where t.board_id = $1 and t.deleted_at is null and t.id in (select from_id from links where to_id = any($2) and type_key = 'dependency') and not (t.id = any($2))")).bind(from.id).bind(&all).fetch_all(&mut *tx.c).await?;
    for r in stay { let cells = from.scope(r.parent_id.is_some()).filter(|c| c.ty == T::Dependency).filter_map(|c| { let l: Vec<&Value> = r.cell(&c.key).as_array()?.iter().filter(|d| !uid(&d["id"]).is_some_and(|i| all.contains(&i))).collect(); Some((c.key.clone(), if l.is_empty() { Value::Null } else { json!(l) })) }).collect(); links::set_cells(tx, from, &r, cells).await?; }
    let position: f64 = sqlx::query_scalar("select coalesce(max(position), 0) + 1 from items where board_id = $1 and group_id is not distinct from $2 and parent_id is null").bind(to.id).bind(group).fetch_one(&mut *tx.c).await?;
    for r in std::iter::once(&row).chain(&kids) {
        let top = r.id == id; let (fsub, tsub) = (r.parent_id.is_some(), !top);
        let cells = carry(from, fsub, &r.cells, to, tsub, if top { map } else { &none }, &names);
        for c in from.scope(fsub).filter(|c| links::linked(c.ty)) { links::write(tx, c, r.id, &Value::Null).await?; links::mirror(tx, from, c, r.id, r.cell(&c.key), &Value::Null).await?; }
        let seq = items::next_seq(tx, to.id).await?;
        sqlx::query("update items set board_id = $2, group_id = $3, parent_id = case when $4 then null else parent_id end, cells = $5, seq = $6, position = case when $4 then $7 else position end, version = version + 1 where id = $1").bind(r.id).bind(to.id).bind(group).bind(top).bind(Value::Object(cells.clone())).bind(seq).bind(position).execute(&mut *tx.c).await?;
        for c in to.scope(tsub).filter(|c| links::linked(c.ty)) { if let Some(v) = cells.get(&c.key) { links::write(tx, c, r.id, v).await?; links::mirror(tx, to, c, r.id, &Value::Null, v).await?; } }
    }
    sqlx::query("delete from sprint_items where item_id = any($1)").bind(&all).execute(&mut *tx.c).await?;
    let new = Row::find(tx, id, false).await?; let mut ch = Changes::default(); ch.field("board_id", from.id, to.id); ch.field("group_id", row.group_id, group);
    items::emit(tx, to, "moved", &new, ch.json()).await
}

/// Copies an item with its subitems and files. Votes and unique values belong to the original.
pub async fn copy(tx: &mut Tx, b: &Board, id: Uuid) -> Result<Uuid> {
    let row = Row::find(tx, id, false).await?; b.need_items()?;
    if row.board_id != b.id { return Err(not_found("item")); }
    let mut ids: HashMap<Uuid, Uuid> = HashMap::new(); let mut first = None;
    // Parents come before children, so each copy's new parent is already known.
    let mut queue = vec![row]; let mut rest = super::query::descendants(tx, &[id]).await?;
    while let Some(r) = queue.pop() {
        let sub = r.parent_id.is_some();
        let mut cells = r.cells.0.clone(); cells.retain(|k, _| b.col(sub, k).is_some_and(|c| c.ty != T::Vote && !c.uniq));
        let seq = items::next_seq(tx, b.id).await?; let top = first.is_none();
        let name = if top { format!("{} (copy)", r.name) } else { r.name.clone() };
        let parent = if top { r.parent_id } else { r.parent_id.and_then(|p| ids.get(&p).copied()) };
        let position: f64 = if top { sqlx::query_scalar("select ($3 + coalesce(min(position), $3 + 2)) / 2 from items where board_id = $1 and group_id is not distinct from $2 and parent_id is not distinct from $4 and position > $3 and deleted_at is null").bind(b.id).bind(r.group_id).bind(r.position).bind(r.parent_id).fetch_one(&mut *tx.c).await? } else { r.position };
        let new: Row = sqlx::query_as(&format!("insert into items as t (board_id, group_id, parent_id, name, seq, cells, position, description, updated_by) values ($1,$2,$3,$4,$5,$6,$7,(select description from items where id = $8),cur_user()) returning {ROW_FULL}"))
            .bind(b.id).bind(r.group_id).bind(parent).bind(name).bind(seq).bind(Value::Object(cells.clone())).bind(position).bind(r.id).fetch_one(&mut *tx.c).await?;
        for c in b.scope(sub).filter(|c| links::linked(c.ty)) { if let Some(v) = cells.get(&c.key) { links::write(tx, c, new.id, v).await?; links::mirror(tx, b, c, new.id, &Value::Null, v).await?; } }
        sqlx::query("insert into files (object_type, object_id, column_key, name, mime, size, storage_key, sha256, approved, annotations) select 'item', $2, column_key, name, mime, size, storage_key, sha256, approved, annotations from files f where object_type = 'item' and object_id = $1 and deleted_at is null and not exists (select 1 from files n where n.replaces_id = f.id and n.deleted_at is null)").bind(r.id).bind(new.id).execute(&mut *tx.c).await?;
        ids.insert(r.id, new.id); first.get_or_insert(new.id);
        let (kids, others) = rest.into_iter().partition(|k| k.parent_id == Some(r.id)); rest = others; let kids: Vec<Row> = kids; queue.extend(kids.into_iter().rev());
        items::emit(tx, b, "created", &new, json!({"duplicated_from": r.id})).await?;
    }
    first.ok_or_else(|| not_found("item"))
}

pub async fn archive(tx: &mut Tx, b: &Board, id: Uuid) -> Result<()> {
    let mut row = Row::find(tx, id, true).await?; b.need_item(tx, &row).await?;
    if row.archived_at.is_some() { return Ok(()); }
    row.archived_at = sqlx::query_scalar("with recursive d as (select id from items where id = $1 union select i.id from items i join d on i.parent_id = d.id), u as (update items set archived_at = now() where id in (select id from d) and archived_at is null returning 1) select now()").bind(id).fetch_one(&mut *tx.c).await?;
    items::emit(tx, b, "archived", &row, json!({})).await
}
/// Undoes a delete or an archive, along with whatever went with it at the same moment.
pub async fn restore(tx: &mut Tx, b: &Board, id: Uuid) -> Result<()> {
    type R = (Option<chrono::DateTime<chrono::Utc>>, Option<chrono::DateTime<chrono::Utc>>, bool, bool);
    let (gone, arch, orphan, groupless): R = sqlx::query_as("select t.deleted_at, t.archived_at, exists(select 1 from items p where p.id = t.parent_id and p.deleted_at is not null), t.group_id is null or exists(select 1 from groups g where g.id = t.group_id and g.deleted_at is not null) from items t where t.id = $1 for update of t").bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("item"))?;
    if gone.is_none() && arch.is_none() { return Ok(()); }
    if orphan { return Err(Error::Conflict("Its parent item is deleted. Restore the parent first.".into())); }
    let group = if groupless { items::first_group(tx, b.id).await? } else { None };
    sqlx::query("with recursive d as (select id from items where id = $1 union select i.id from items i join d on i.parent_id = d.id) update items set deleted_at = null, archived_at = case when $2::timestamptz is null then null else archived_at end, group_id = coalesce($4, group_id) where id in (select id from d) and (($2::timestamptz is not null and deleted_at = $2) or ($2::timestamptz is null and archived_at = $3))").bind(id).bind(gone).bind(arch).bind(group).execute(&mut *tx.c).await?;
    let row = Row::find(tx, id, false).await?; b.need_item(tx, &row).await?;
    items::emit(tx, b, "restored", &row, json!({})).await
}

#[derive(Deserialize)] pub struct Move { board_id: Uuid, group_id: Option<Uuid>, #[serde(default)] map: Map<String, Value> }
pub async fn move_h(ctx: Ctx, Path(id): Path<Uuid>, Json(m): Json<Move>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let mut b = items::board_for(&mut tx, id).await?;
    relocate(&mut tx, &mut b, id, Some(m.board_id), m.group_id, &m.map).await?;
    let v = items::fetch(&mut tx, id).await?; tx.commit().await?; Ok(Json(v))
}
async fn relocate(tx: &mut Tx, b: &mut Board, id: Uuid, board: Option<Uuid>, group: Option<Uuid>, map: &Map<String, Value>) -> Result<()> {
    match board.filter(|x| *x != b.id) { Some(t) => { let to = Board::load(tx, t).await?; to_board(tx, b, id, &to, group, map).await } None => { let Some(g) = group else { return field("group_id", "Choose a group") }; items::apply(tx, b, id, json!({"group_id": g})).await?; Ok(()) } }
}
pub async fn duplicate_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<(StatusCode, Json<Value>)> { let mut tx = ctx.tx().await?; let b = items::board_for(&mut tx, id).await?; let n = copy(&mut tx, &b, id).await?; let v = items::fetch(&mut tx, n).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(v))) }
pub async fn archive_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let b = items::board_for(&mut tx, id).await?; archive(&mut tx, &b, id).await?; let v = items::fetch(&mut tx, id).await?; tx.commit().await?; Ok(Json(v)) }
pub async fn restore_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let b = items::board_for(&mut tx, id).await?; restore(&mut tx, &b, id).await?; let v = items::fetch(&mut tx, id).await?; tx.commit().await?; Ok(Json(v)) }

#[derive(Deserialize)] pub struct Batch { ids: Vec<Uuid>, action: String, #[serde(default)] patch: Value }
/// All or nothing. Returns the items as they are now (the copies, for `duplicate`).
pub async fn batch_h(ctx: Ctx, Json(b): Json<Batch>) -> Result<Json<Value>> {
    if b.ids.is_empty() || b.ids.len() > 1000 { return bad("Send 1 to 1000 ids"); }
    let mut seen = HashSet::new(); let ids: Vec<Uuid> = b.ids.into_iter().filter(|i| seen.insert(*i)).collect();
    let mut tx = ctx.tx().await?; let mut boards: HashMap<Uuid, Board> = HashMap::new(); let mut out = vec![];
    let patch = object(b.patch)?;
    for id in ids {
        let home = items::board_of(&mut tx, id).await?;
        if let std::collections::hash_map::Entry::Vacant(e) = boards.entry(home) { let x = items::board_for(&mut tx, id).await?; e.insert(x); }
        let Some(board) = boards.get_mut(&home) else { continue };
        let mut keep = id;
        match b.action.as_str() {
            "update" => { items::apply(&mut tx, board, id, Value::Object(patch.clone())).await?; }
            "delete" => items::remove(&mut tx, board, id).await?, "archive" => archive(&mut tx, board, id).await?, "restore" => restore(&mut tx, board, id).await?,
            "duplicate" => keep = copy(&mut tx, board, id).await?,
            "move" => { let map = patch.get("map").and_then(Value::as_object).cloned().unwrap_or_default(); relocate(&mut tx, board, id, id_of(&patch, "board_id")?.flatten(), id_of(&patch, "group_id")?.flatten(), &map).await? }
            o => return bad(format!("Unknown action `{}`", o.chars().take(40).collect::<String>())),
        }
        out.push(keep);
    }
    let data = if b.action == "delete" { vec![] } else { items::fetch_many(&mut tx, &out).await? };
    tx.commit().await?; Ok(Json(json!({"data": data, "count": out.len()})))
}

#[derive(Deserialize)] pub struct Place { id: Uuid, #[serde(default)] group_id: Option<Uuid>, position: f64 }
#[derive(Deserialize)] pub struct Reorder { items: Vec<Place> }
pub async fn reorder_h(ctx: Ctx, Path(id): Path<Uuid>, Json(r): Json<Reorder>) -> Result<Json<Value>> {
    if r.items.len() > 5000 { return bad("Reorder at most 5000 items at a time"); }
    let mut tx = ctx.tx().await?; let mut b = Board::load(&mut tx, id).await?; b.need_items()?;
    let rows: HashMap<Uuid, Row> = Row::find_many(&mut tx, &r.items.iter().map(|i| i.id).collect::<Vec<_>>()).await?.into_iter().map(|r| (r.id, r)).collect();
    let (mut ids, mut at) = (vec![], vec![]);
    for p in &r.items {
        let Some(row) = rows.get(&p.id).filter(|x| x.board_id == id) else { return Err(not_found("item")) };
        if !p.position.is_finite() { return field("position", "Positions must be numbers"); }
        b.need_item(&mut tx, row).await?;
        // A change of group is news; a change of order within one isn't worth an event per row.
        if p.group_id.is_some() && p.group_id != row.group_id && row.parent_id.is_none() { items::apply(&mut tx, &mut b, p.id, json!({"group_id": p.group_id, "position": p.position})).await?; } else { ids.push(p.id); at.push(p.position); }
    }
    sqlx::query("update items t set position = x.p from unnest($1::uuid[], $2::float8[]) x(id, p) where t.id = x.id").bind(&ids).bind(&at).execute(&mut *tx.c).await?;
    if !ids.is_empty() { crate::events::emit(&mut tx, crate::events::Ev { verb: "reordered", object_type: "board", object_id: id, board_id: Some(id), title: Some(&b.name), data: json!({}) }).await?; }
    tx.commit().await?; Ok(Json(json!({"ok": true})))
}
