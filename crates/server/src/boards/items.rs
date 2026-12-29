//! Items: the one place cells are checked, written, linked and announced.
use super::{compute::{self, Item}, links, model::*, schedule};
use crate::{ctx::{Ctx, Tx}, error::{Error, Result, bad, field, not_found}, events::{self, Ev}, wire::memo};
use axum::{Json, extract::Path, http::StatusCode};
use keystead_core::{columns::{self, ColumnType as T}, registry, schedule as plan};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

/// The `changes` of an event. Values of columns limited to some people never enter the event log.
#[derive(Default)]
pub struct Changes(Map<String, Value>);
impl Changes {
    pub fn field(&mut self, k: &str, from: impl serde::Serialize, to: impl serde::Serialize) { self.0.insert(k.into(), json!({"from": from, "to": to})); }
    pub fn cell(&mut self, b: &Board, sub: bool, key: &str, from: &Value, to: &Value) { self.0.insert(format!("cells.{key}"), if b.col(sub, key).is_none_or(Column::is_restricted) { json!({"restricted": true}) } else { json!({"from": from, "to": to}) }); }
    pub fn is_empty(&self) -> bool { self.0.is_empty() }
    pub fn json(self) -> Value { json!({"changes": self.0}) }
}
pub async fn emit(tx: &mut Tx, b: &Board, verb: &str, row: &Row, mut data: Value) -> Result<()> {
    data["after"] = row.public_json(b);
    events::emit(tx, Ev { verb, object_type: "item", object_id: row.id, board_id: Some(row.board_id), title: Some(&row.name), data }).await?; Ok(())
}

pub async fn next_seq(tx: &mut Tx, board: Uuid) -> Result<i64> { Ok(sqlx::query_scalar("insert into counters (key, value) values ($1, 1) on conflict (org_id, key) do update set value = counters.value + 1 returning value").bind(format!("board:{board}")).fetch_one(&mut *tx.c).await?) }
pub async fn group_in(tx: &mut Tx, board: Uuid, id: Uuid) -> Result<()> { memo::once(|| format!("group_in:{id}"), async { if sqlx::query_scalar("select exists(select 1 from groups where id = $1 and board_id = $2 and deleted_at is null)").bind(id).bind(board).fetch_one(&mut *tx.c).await? { Ok(()) } else { field("group_id", "That group isn't on this board") } }).await }
pub async fn first_group(tx: &mut Tx, board: Uuid) -> Result<Option<Uuid>> { Ok(sqlx::query_scalar("select id from groups where board_id = $1 and deleted_at is null and archived_at is null order by position, created_at limit 1").bind(board).fetch_optional(&mut *tx.c).await?) }

/// Checks given cells against the board and returns those that change, in stored form.
pub(crate) async fn clean(tx: &mut Tx, b: &mut Board, sub: bool, given: &Map<String, Value>, old: &Map<String, Value>, item: Option<Uuid>) -> Result<Vec<(String, Value)>> {
    let mut out = vec![];
    for (k, v) in given {
        // Scripts often know a column by its name; keys win when both match.
        let Some(c) = b.col(sub, k).or_else(|| b.scope(sub).find(|c| c.name.eq_ignore_ascii_case(k))).or_else(|| { let mut m = b.scope(sub).filter(|c| crate::wire::accept::norm(&c.name) == crate::wire::accept::norm(k)); m.next().filter(|_| m.next().is_none()) }).filter(|c| c.visible).cloned() else { return field(k, format!("This board has no column `{}`", k.chars().take(60).collect::<String>())) };
        let was = old.get(&c.key).unwrap_or(&Value::Null);
        if v == was { continue; }
        // What a name leads to is the same for every row of a load.
        let looked = links::linked(c.ty) || matches!(c.ty, T::People | T::Doc);
        let read = if looked { memo::once(|| format!("cell:{}:{v}", c.id), crate::wire::accept::cell(tx, &c, v)).await? } else { crate::wire::accept::cell(tx, &c, v).await? }; let v = read.as_ref().unwrap_or(v);
        let mut settings = c.settings.clone();
        if c.ty == T::Tags && !v.is_null() {
            let labels: Vec<String> = match v { Value::Array(a) => a.iter().filter_map(|x| x.as_str().map(Into::into)).collect(), Value::String(s) => vec![s.clone()], _ => vec![] };
            let grown = columns::with_labels(&settings, &labels);
            if grown != settings {
                settings = columns::normalize_settings(T::Tags, &grown).map_err(|e| Error::Field { field: c.key.clone(), message: e })?;
                sqlx::query("update columns set settings = $2 where id = $1").bind(c.id).bind(&settings).execute(&mut *tx.c).await?;
                if let Some(x) = b.cols.iter_mut().find(|x| x.id == c.id) { x.settings = settings.clone(); }
            }
        }
        let mut v = v.clone();
        if c.ty == T::Vote && let (Value::Bool(on), Some(me)) = (&v, tx.who.user) { let mut l = ids(was); l.retain(|x| *x != me); if *on { l.push(me); } v = json!(l); }
        let v = columns::validate(c.ty, &v, &settings).map_err(|e| Error::Field { field: c.key.clone(), message: format!("{} {e}", c.name) })?;
        if v == *was { continue; }
        if c.locked && b.level != Level::Owner { return Err(Error::Forbidden(format!("{} is locked. Only board owners can change it.", c.name))); }
        if c.required && v.is_null() { return field(&c.key, format!("{} is required", c.name)); }
        if c.ty == T::Dependency { check_refs(tx, b, &c, was, &v, item).await?; } else { memo::once(|| format!("refs:{}:{v}:{was}", c.id), check_refs(tx, b, &c, was, &v, item)).await?; }
        // A load looks for its unique values all at once.
        if c.uniq && !memo::active() && !v.is_null() {
            sqlx::query("select pg_advisory_xact_lock(hashtextextended(coalesce((select object_type_id from boards where id = $1), $1)::text || $2, 0))").bind(b.id).bind(&c.key).execute(&mut *tx.c).await?;
            let taken: Option<String> = sqlx::query_scalar("select name from items where board_id = $1 and deleted_at is null and (parent_id is not null) = $2 and id is distinct from $3 and cells->$4 = $5 limit 1").bind(b.id).bind(sub).bind(item).bind(&c.key).bind(&v).fetch_optional(&mut *tx.c).await?;
            if let Some(n) = taken { return field(&c.key, format!("{} must be unique; “{n}” already uses this value", c.name)); }
            // Records of one type are unique wherever they are kept.
            let far: bool = !sub && sqlx::query_scalar("select exists(select 1 from boards me join boards b on b.object_type_id = me.object_type_id and b.id <> me.id and b.deleted_at is null join columns k on k.board_id = b.id and k.key = $3 and k.uniq and k.deleted_at is null and k.scope = 'item' join items i on i.board_id = b.id and i.deleted_at is null and i.parent_id is null and i.id is distinct from $2 and i.cells->$3 = $4 where me.id = $1)").bind(b.id).bind(item).bind(&c.key).bind(&v).fetch_one(&mut *tx.c).await?;
            if far { return field(&c.key, format!("{} must be unique; a record in another table already uses this value", c.name)); }
        }
        out.push((c.key, v));
    }
    Ok(out)
}
/// New links must point at things that exist and that the caller may see. Old ones are left alone.
async fn check_refs(tx: &mut Tx, b: &Board, c: &Column, was: &Value, v: &Value, item: Option<Uuid>) -> Result<()> {
    let old = ids(was); let new: Vec<Uuid> = ids(v).into_iter().filter(|i| !old.contains(i)).collect();
    let missing = || field(&c.key, format!("{} links to something that doesn't exist or that you can't open", c.name));
    match c.ty {
        T::Vote => {
            let gone = old.iter().filter(|i| !ids(v).contains(i));
            if !tx.who.system && new.iter().chain(gone).any(|i| Some(*i) != tx.who.user) { return Err(Error::Forbidden("You can only change your own vote".into())); }
        }
        T::People if !new.is_empty() => {
            let (mut users, mut teams) = (vec![], vec![]);
            for p in v.as_array().into_iter().flatten() { if let Some(i) = uid(&p["id"]).filter(|i| new.contains(i)) { if p["kind"] == "team" { teams.push(i) } else { users.push(i) } } }
            let n: i64 = sqlx::query_scalar("select (select count(*) from memberships where org_id = cur_org() and user_id = any($1)) + (select count(*) from teams where deleted_at is null and id = any($2))").bind(&users).bind(&teams).fetch_one(&mut *tx.c).await?;
            if n != new.len() as i64 { return field(&c.key, format!("{} includes someone who isn't in this organisation", c.name)); }
        }
        T::Relation if !new.is_empty() => {
            let boards: Vec<Uuid> = c.settings["board_ids"].as_array().into_iter().flatten().filter_map(uid).collect();
            let rows: Vec<(Uuid, Uuid)> = sqlx::query_as(&format!("select t.id, t.board_id from items t where t.id = any($1) and t.deleted_at is null and {}", sees(tx, "t.board_id"))).bind(&new).fetch_all(&mut *tx.c).await?;
            if rows.len() != new.len() { return missing(); }
            if !boards.is_empty() && rows.iter().any(|r| !boards.contains(&r.1)) { return field(&c.key, format!("{} only connects items from its chosen boards", c.name)); }
        }
        T::Record if !new.is_empty() => if compute::titles(tx, c.settings["resource"].as_str().unwrap_or(""), &new).await?.len() != new.len() { return missing(); },
        T::Doc if !new.is_empty() => if compute::titles(tx, "docs", &new).await?.len() != new.len() { return missing(); },
        T::Dependency if !new.is_empty() => {
            if item.is_some_and(|i| new.contains(&i)) { return field(&c.key, "An item can't depend on itself"); }
            let n: i64 = sqlx::query_scalar("select count(*) from items where id = any($1) and board_id = $2 and deleted_at is null").bind(&new).bind(b.id).fetch_one(&mut *tx.c).await?;
            if n != new.len() as i64 { return field(&c.key, "Dependencies must be items on this board"); }
            let Some(me) = item else { return Ok(()) };
            // Two people linking opposite ways at once would each see no loop, so take turns.
            sqlx::query("select pg_advisory_xact_lock(hashtextextended($1::text, 1))").bind(b.id).execute(&mut *tx.c).await?;
            let mut edges = schedule::edges(tx, b).await?; edges.extend(new.iter().map(|p| plan::Edge { from: *p, to: me, kind: plan::Dep::FS, lag: 0 }));
            let mut all: Vec<Uuid> = edges.iter().flat_map(|e| [e.from, e.to]).collect(); all.sort(); all.dedup();
            if plan::topo(&all, &edges).is_err() { return field(&c.key, "That would make items depend on each other in a loop"); }
        }
        _ => {}
    }
    Ok(())
}

/// Creates an item without loading it back. Bulk callers reuse `b`.
pub async fn insert(tx: &mut Tx, b: &mut Board, body: Value) -> Result<Row> {
    b.need_items()?;
    let mut body = object(body)?; crate::wire::accept::item(tx, b, &mut body).await?;
    let Some(name) = text_of(&body, "name", 2000)? else { return field("name", "Enter a name") };
    let parent = id_of(&body, "parent_id")?.flatten();
    let mut group = id_of(&body, "group_id")?.flatten();
    if let Some(p) = parent {
        let (pb, pg): (Uuid, Option<Uuid>) = sqlx::query_as("select board_id, group_id from items where id = $1 and deleted_at is null").bind(p).fetch_optional(&mut *tx.c).await?.ok_or_else(|| Error::Field { field: "parent_id".into(), message: "That parent item doesn't exist".into() })?;
        if pb != b.id { return field("parent_id", "The parent item is on another board"); }
        if depth(tx, p).await? >= 9 { return field("parent_id", "Subitems can be nested ten levels deep at most"); }
        group = pg;
    } else if let Some(g) = group { group_in(tx, b.id, g).await?; } else { group = first_group(tx, b.id).await?; }
    let sub = parent.is_some();
    let given = match body.get("cells") { None | Some(Value::Null) => Map::new(), Some(Value::Object(m)) => m.clone(), Some(_) => return field("cells", "`cells` must be an object") };
    let given: Map<String, Value> = given.into_iter().filter(|(_, v)| !v.is_null()).collect();
    let mut cells: Vec<(String, Value)> = clean(tx, b, sub, &given, &Map::new(), None).await?;
    for c in b.scope(sub) { if !c.settings["default"].is_null() && !c.ty.readonly() && !cells.iter().any(|x| x.0 == c.key) { cells.push((c.key.clone(), c.settings["default"].clone())); } }
    let seq = next_seq(tx, b.id).await?;
    let position = match num_of(&body, "position")? { Some(p) => p, None => sqlx::query_scalar("select coalesce(max(position), 0) + 1 from items where board_id = $1 and group_id is not distinct from $2 and parent_id is not distinct from $3").bind(b.id).bind(group).bind(parent).fetch_one(&mut *tx.c).await? };
    let row: Row = sqlx::query_as(&format!("insert into items as t (board_id, group_id, parent_id, name, seq, cells, position, description, updated_by, id) values ($1,$2,$3,$4,$5,$6,$7,$8,cur_user(),coalesce($9, gen_random_uuid())) returning {ROW_FULL}"))
        .bind(b.id).bind(group).bind(parent).bind(name).bind(seq).bind(Value::Object(cells.iter().cloned().collect())).bind(position).bind(body.get("description").filter(|d| !d.is_null())).bind(memo::next_id()).fetch_one(&mut *tx.c).await?;
    emit(tx, b, "created", &row, json!({})).await?;
    after_cells(tx, b, &row, &cells, &Map::new()).await?;
    Ok(row)
}
async fn depth(tx: &mut Tx, id: Uuid) -> Result<i64> { Ok(sqlx::query_scalar("with recursive up as (select parent_id, 1 as n from items where id = $1 union all select i.parent_id, n + 1 from items i join up on i.id = up.parent_id where n < 50) select max(n)::bigint from up").bind(id).fetch_one(&mut *tx.c).await?) }

/// Links, two-way partners and dependent dates that follow from changed cells.
pub(crate) async fn after_cells(tx: &mut Tx, b: &Board, row: &Row, cells: &[(String, Value)], old: &Map<String, Value>) -> Result<()> {
    let sub = row.parent_id.is_some();
    for (k, v) in cells { if let Some(c) = b.col(sub, k).filter(|c| links::linked(c.ty)) { links::write(tx, c, row.id, v).await?; links::mirror(tx, b, c, row.id, old.get(k).unwrap_or(&Value::Null), v).await?; } }
    schedule::follow(tx, b, row, cells).await
}

/// Applies a patch and returns the item as it now stands, or None when nothing changed.
pub async fn apply(tx: &mut Tx, b: &mut Board, id: Uuid, body: Value) -> Result<Option<Row>> {
    let mut body = object(body)?; crate::wire::accept::item(tx, b, &mut body).await?;
    let row = Row::find(tx, id, true).await?;
    if row.board_id != b.id { return Err(not_found("item")); }
    b.need_item(tx, &row).await?;
    if let Some(v) = body.get("version").filter(|v| !v.is_null()) && v.as_i64() != Some(row.version as i64) { return Err(Error::Conflict("Someone else changed this item. Reload to see their version.".into())); }
    let (mut new, mut ch) = (row.clone(), Changes::default());
    if let Some(n) = text_of(&body, "name", 2000)? && n != row.name { ch.field("name", &row.name, &n); new.name = n; }
    if let Some(p) = id_of(&body, "parent_id")? && p != row.parent_id {
        if let Some(p) = p {
            let up: Vec<(Uuid, Uuid, Option<Uuid>)> = sqlx::query_as("with recursive up as (select id, board_id, group_id, parent_id, 1 as n from items where id = $1 and deleted_at is null union all select i.id, i.board_id, i.group_id, i.parent_id, n + 1 from items i join up on i.id = up.parent_id where n < 50) select id, board_id, group_id from up order by n").bind(p).fetch_all(&mut *tx.c).await?;
            match up.first() { Some(x) if x.1 == b.id => new.group_id = x.2, _ => return field("parent_id", "That parent item isn't on this board") }
            if up.iter().any(|x| x.0 == id) { return field("parent_id", "An item can't be inside itself"); }
            if up.len() >= 10 { return field("parent_id", "Subitems can be nested ten levels deep at most"); }
        }
        ch.field("parent_id", row.parent_id, p); new.parent_id = p;
        if p.is_some() != row.parent_id.is_some() {
            let names = people(tx).await?;
            let next = super::transfer::carry(b, row.parent_id.is_some(), &row.cells, b, p.is_some(), &Map::new(), &names);
            for c in b.scope(row.parent_id.is_some()).filter(|c| links::linked(c.ty)) { links::write(tx, c, id, &Value::Null).await?; links::mirror(tx, b, c, id, row.cell(&c.key), &Value::Null).await?; }
            for c in b.scope(p.is_some()).filter(|c| links::linked(c.ty)) { let v = next.get(&c.key).unwrap_or(&Value::Null); links::write(tx, c, id, v).await?; links::mirror(tx, b, c, id, &Value::Null, v).await?; }
            new.cells.0 = next;
        }
    }
    if let Some(g) = id_of(&body, "group_id")? && g != new.group_id {
        if new.parent_id.is_some() { return field("group_id", "Subitems stay in their parent's group"); }
        let Some(g) = g else { return field("group_id", "Choose a group") };
        group_in(tx, b.id, g).await?; new.group_id = Some(g);
    }
    if new.group_id != row.group_id { ch.field("group_id", row.group_id, new.group_id); if !body.contains_key("position") { new.position = sqlx::query_scalar("select coalesce(max(position), 0) + 1 from items where board_id = $1 and group_id = $2 and parent_id is null").bind(b.id).bind(new.group_id).fetch_one(&mut *tx.c).await?; } }
    if let Some(p) = num_of(&body, "position")? && p != row.position { ch.field("position", row.position, p); new.position = p; }
    if let Some(d) = body.get("description") { let d = Some(d.clone()).filter(|d| !d.is_null()); if d != row.description { ch.0.insert("description".into(), json!({"changed": true})); new.description = d; } }
    let sub = new.parent_id.is_some(); let before = new.cells.0.clone();
    let cells = match body.get("cells") { None | Some(Value::Null) => vec![], Some(Value::Object(m)) => clean(tx, b, sub, m, &before, Some(id)).await?, Some(_) => return field("cells", "`cells` must be an object") };
    for (k, v) in &cells { ch.cell(b, sub, k, before.get(k).unwrap_or(&Value::Null), v); if v.is_null() { new.cells.shift_remove(k); } else { new.cells.insert(k.clone(), v.clone()); } }
    if ch.is_empty() { return Ok(None); }
    let finished = cells.iter().any(|(k, v)| b.col(sub, k).is_some_and(|c| c.ty == T::Status && v.as_str().is_some_and(|s| columns::is_done(&c.settings, s))));
    if finished && !tx.who.system && let Some(c) = b.seen(sub).find(|c| c.required && !c.ty.readonly() && columns::is_blank(new.cell(&c.key))) { return field(&c.key, format!("Fill in {} before finishing this", c.name)); }
    (new.version, new.updated_at, new.updated_by) = sqlx::query_as("update items set name = $2, group_id = $3, parent_id = $4, cells = $5, position = $6, description = $7, version = version + 1 where id = $1 returning version, updated_at, updated_by")
        .bind(id).bind(&new.name).bind(new.group_id).bind(new.parent_id).bind(&new.cells).bind(new.position).bind(&new.description).fetch_one(&mut *tx.c).await?;
    if new.group_id != row.group_id { sqlx::query("with recursive d as (select id from items where parent_id = $1 union select i.id from items i join d on i.parent_id = d.id) update items set group_id = $2 where id in (select id from d)").bind(id).bind(new.group_id).execute(&mut *tx.c).await?; }
    emit(tx, b, "updated", &new, ch.json()).await?;
    after_cells(tx, b, &new, &cells, &before).await?;
    Ok(Some(new))
}

pub async fn board_of(tx: &mut Tx, id: Uuid) -> Result<Uuid> { sqlx::query_scalar("select board_id from items where id = $1").bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("item")) }
/// Loads an item's board, answering "item not found" when the caller can't open it.
pub async fn board_for(tx: &mut Tx, id: Uuid) -> Result<Board> { let b = board_of(tx, id).await?; Board::load(tx, b).await.map_err(|e| if matches!(e, Error::NotFound(_)) { not_found("item") } else { e }) }

pub async fn create(tx: &mut Tx, board: Uuid, body: Value) -> Result<Value> { let mut b = Board::load(tx, board).await?; let r = insert(tx, &mut b, body).await?; fetch(tx, r.id).await }
pub async fn update(tx: &mut Tx, id: Uuid, body: Value) -> Result<Value> { let mut b = board_for(tx, id).await?; apply(tx, &mut b, id, body).await?; fetch(tx, id).await }
pub async fn delete(tx: &mut Tx, id: Uuid) -> Result<()> { let b = board_for(tx, id).await?; remove(tx, &b, id).await }
pub async fn remove(tx: &mut Tx, b: &Board, id: Uuid) -> Result<()> {
    let row = Row::find(tx, id, true).await?; b.need_item(tx, &row).await?;
    let all: Vec<Uuid> = sqlx::query_scalar("with recursive d as (select id from items where id = $1 union select i.id from items i join d on i.parent_id = d.id) select id from d").bind(id).fetch_all(&mut *tx.c).await?; links::leaving(tx, &all).await?;
    sqlx::query("with recursive d as (select id from items where id = $1 union select i.id from items i join d on i.parent_id = d.id) update items set deleted_at = now() where id in (select id from d) and deleted_at is null").bind(id).execute(&mut *tx.c).await?;
    events::emit(tx, Ev { verb: "deleted", object_type: "item", object_id: id, board_id: Some(b.id), title: Some(&row.name), data: json!({"before": row.public_json(b)}) }).await?;
    Ok(())
}
pub async fn fetch(tx: &mut Tx, id: Uuid) -> Result<Value> { fetch_many(tx, &[id]).await?.pop().ok_or_else(|| not_found("item")) }
/// Items in the order asked for, computed cells and labels included. Ones the caller can't open are left out.
pub async fn fetch_many(tx: &mut Tx, want: &[Uuid]) -> Result<Vec<Value>> {
    let rows: Vec<Row> = sqlx::query_as(&format!("select {ROW_FULL} from items t where t.id = any($1) and t.deleted_at is null")).bind(want).fetch_all(&mut *tx.c).await?;
    let mut bids: Vec<Uuid> = rows.iter().map(|r| r.board_id).collect(); bids.sort(); bids.dedup();
    let boards = Board::load_many(tx, &bids).await?; let clock = Clock::load(tx).await?;
    let mut out: HashMap<Uuid, Value> = HashMap::new();
    for (bid, b) in &boards {
        let mut items: Vec<Item> = rows.iter().filter(|r| r.board_id == *bid).cloned().map(Item::from).collect();
        compute::compute(tx, b, &mut items, None, &clock, super::lookup::DEPTH).await?; compute::counts(tx, &mut items, b).await?;
        let labels = compute::labels(tx, b, &items.iter().collect::<Vec<_>>()).await?;
        for it in &items {
            let mut v = it.json(b); v["description"] = it.row.description.clone().unwrap_or(Value::Null); v["board_name"] = b.name.clone().into();
            let mine: HashSet<Uuid> = b.seen(it.sub()).flat_map(|c| ids(it.row.cell(&c.key))).collect();
            v["labels"] = labels.iter().filter(|(k, _)| mine.contains(k)).map(|(k, n)| (k.to_string(), Value::from(n.clone()))).collect::<Map<_, _>>().into();
            out.insert(it.row.id, v);
        }
    }
    Ok(want.iter().filter_map(|i| out.remove(i)).collect())
}

pub async fn create_h(ctx: Ctx, Path(board): Path<Uuid>, Json(b): Json<Value>) -> Result<(StatusCode, Json<Value>)> { let mut tx = ctx.tx().await?; let v = create(&mut tx, board, b).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(v))) }
pub async fn get_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; Ok(Json(fetch(&mut tx, id).await?)) }
pub async fn update_h(ctx: Ctx, Path(id): Path<Uuid>, h: axum::http::HeaderMap, Json(b): Json<Value>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; guard(&mut tx, id, &h).await?; let v = update(&mut tx, id, b).await?; tx.commit().await?; Ok(Json(v)) }
pub async fn delete_h(ctx: Ctx, Path(id): Path<Uuid>, h: axum::http::HeaderMap) -> Result<StatusCode> { let mut tx = ctx.tx().await?; guard(&mut tx, id, &h).await?; delete(&mut tx, id).await?; tx.commit().await?; Ok(StatusCode::NO_CONTENT) }
async fn guard(tx: &mut Tx, id: Uuid, h: &axum::http::HeaderMap) -> Result<()> {
    if !h.contains_key(axum::http::header::IF_MATCH) { return Ok(()); }
    board_for(tx, id).await?; let row = Row::find(tx, id, true).await?; crate::wire::if_match(h, &row.version.to_string())
}
pub async fn describe_h(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Value>) -> Result<Json<Value>> { let Some(c) = b.get("content") else { return bad("Send {content}") }; let mut tx = ctx.tx().await?;
    // Who says what they started from doesn't write over what somebody else saved meanwhile.
    if let Some(was) = b.get("was") {
        board_for(&mut tx, id).await?; let same: Option<bool> = sqlx::query_scalar("select coalesce(description, 'null') = $2 from items where id = $1 for update").bind(id).bind(was).fetch_optional(&mut *tx.c).await?;
        if same == Some(false) { return Err(Error::Conflict("Somebody else changed this description".into())); }
    }
    let v = update(&mut tx, id, json!({"description": c})).await?; tx.commit().await?; Ok(Json(v)) }

/// Everything linked to an item, in either direction, that the caller may open.
pub async fn links_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    board_for(&mut tx, id).await?; Row::find(&mut tx, id, false).await?;
    type L = (Uuid, String, String, Uuid, bool, Option<Uuid>, Option<String>, Value, Option<Uuid>);
    let rows: Vec<L> = sqlx::query_as("select l.id, l.type_key, case when l.from_id = $1 then l.to_type else l.from_type end, case when l.from_id = $1 then l.to_id else l.from_id end, l.from_id = $1, l.column_id, c.name, l.data, c.board_id
        from links l left join columns c on c.id = l.column_id where l.deleted_at is null and (l.from_id = $1 or l.to_id = $1) and (l.column_id is null or c.deleted_at is null) order by l.created_at, l.id limit 2000").bind(id).fetch_all(&mut *tx.c).await?;
    let mut bids: Vec<Uuid> = rows.iter().filter_map(|r| r.8).collect(); bids.sort(); bids.dedup();
    let seen: HashSet<Uuid> = Board::load_many(&mut tx, &bids).await?.into_values().flat_map(|b| b.cols.into_iter().filter(|c| c.visible).map(|c| c.id)).collect();
    let table = |s: &str| registry::REGISTRY.iter().find(|r| r.singular == s).map(|r| r.key).or_else(|| registry::SPECIAL.iter().find(|x| x.1 == s).map(|x| x.0));
    let mut by: HashMap<&str, Vec<Uuid>> = HashMap::new();
    for r in &rows { if let Some(t) = table(&r.2) { by.entry(t).or_default().push(r.3); } }
    let mut titles: HashMap<Uuid, String> = HashMap::new();
    for (t, ids) in by { titles.extend(compute::titles(&mut tx, t, &ids).await?); }
    let data: Vec<Value> = rows.iter().filter(|r| r.5.is_none_or(|c| seen.contains(&c))).filter_map(|r| titles.get(&r.3).map(|t| json!({"id": r.0, "type_key": r.1, "direction": if r.4 { "out" } else { "in" }, "object_type": r.2, "object_id": r.3, "title": t, "column_id": r.5, "column_name": r.6, "data": r.7}))).collect();
    Ok(Json(json!({"data": data, "total": data.len()})))
}
