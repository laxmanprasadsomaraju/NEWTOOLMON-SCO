//! Columns: making, changing, converting and copying them.
use super::{compute, links, lookup, model::*};
use crate::{ctx::{Ctx, Tx}, error::{Error, Result, bad, field, not_found}, events::{self, Ev}, insight::sync};
use axum::{Json, extract::Path, http::StatusCode};
use keystead_core::{columns::{self, ColumnType as T}, formula, value::AGGS};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use uuid::Uuid;

pub const COLUMN: &str = "to_jsonb(c) - 'org_id' - 'custom' - 'deleted_at'";
/// Names items already use for their own fields; a column can't take them as its key.
pub const RESERVED: &[&str] = &["id", "name", "group_id", "parent_id", "created_at", "updated_at", "created_by", "updated_by", "position", "seq", "sprint_id", "board_id"];

pub async fn one(tx: &mut Tx, id: Uuid) -> Result<Value> { Ok(sqlx::query_scalar(&format!("select {COLUMN} from columns c where id = $1")).bind(id).fetch_one(&mut *tx.c).await?) }
async fn home(tx: &mut Tx, id: Uuid) -> Result<(Board, Column)> {
    let b: Option<Uuid> = sqlx::query_scalar("select board_id from columns where id = $1 and deleted_at is null").bind(id).fetch_optional(&mut *tx.c).await?;
    let b = Board::load(tx, b.ok_or_else(|| not_found("column"))?).await.map_err(|_| not_found("column"))?;
    let c = b.cols.iter().find(|c| c.id == id && c.visible).cloned().ok_or_else(|| not_found("column"))?;
    b.need_structure()?; Ok((b, c))
}
async fn say(tx: &mut Tx, b: Uuid, verb: &str, id: Uuid, name: &str, data: Value) -> Result<()> { events::emit(tx, Ev { verb, object_type: "column", object_id: id, board_id: Some(b), title: Some(name), data }).await?; Ok(()) }
fn in_settings<X>(m: impl Into<String>) -> Result<X> { field("settings", m) }

/// A key unused on this board, even by deleted columns: their values are kept so they can be restored.
async fn free_key(tx: &mut Tx, board: Uuid, sub: bool, want: &str) -> Result<String> {
    let used: Vec<String> = sqlx::query_scalar("select key from columns where board_id = $1 and scope = $2").bind(board).bind(if sub { "subitem" } else { "item" }).fetch_all(&mut *tx.c).await?;
    let base = match columns::slug(want) { s if s.is_empty() => "column".to_string(), s if RESERVED.contains(&s.as_str()) => format!("{s}_value"), s => s };
    let mut k = base.clone(); let mut n = 2; while used.contains(&k) { k = format!("{base}_{n}"); n += 1; } Ok(k)
}
/// Checks settings that refer to other columns or boards.
async fn check_refs(tx: &mut Tx, b: &Board, sub: bool, key: &str, name: &str, ty: T, s: &Value) -> Result<()> {
    let importing = tx.who.source == "import"; // imports make columns in any order
    match ty {
        T::Formula => {
            let e = s["expression"].as_str().unwrap_or(""); if e.trim().is_empty() { return Ok(()); }
            let find = |n: &str| { let l = n.trim().to_lowercase(); if key == n || name.trim().to_lowercase() == l { return Some(key.to_string()); } b.scope(sub).find(|c| c.key == n).or_else(|| b.scope(sub).find(|c| c.name.trim().to_lowercase() == l)).map(|c| c.key.clone()) };
            let f = formula::Formula::parse(e).or_else(in_settings)?.bind(&find); let refs = f.refs();
            if let Some(r) = refs.iter().find(|r| find(r).is_none() && !["name", "item"].contains(&r.to_lowercase().as_str())) && !importing { return in_settings(format!("There's no column called {r}")); }
            let mut deps: HashMap<String, Vec<String>> = b.scope(sub).filter(|c| c.ty == T::Formula && c.key != key).filter_map(|c| Some((c.key.clone(), compute::compile(b, sub, c).ok()?.refs()))).collect();
            deps.insert(key.into(), refs);
            if let Some(p) = formula::cycle(&deps) { return in_settings(format!("These formulas depend on each other: {}", p.join(" → "))); }
        }
        T::Rollup => { let src = s["source_column"].as_str().unwrap_or(""); if !src.is_empty() && !importing && b.col(true, src).is_none() { return in_settings("Choose a subitem column to roll up"); } if !s["agg"].as_str().is_some_and(|a| AGGS.contains(&a)) { return in_settings("Unknown aggregate"); } }
        T::Relation => { let ids: Vec<Uuid> = ids(&s["board_ids"]); if Board::load_many(tx, &ids).await?.len() != ids.iter().collect::<std::collections::HashSet<_>>().len() { return in_settings("One of the connected boards doesn't exist or you can't open it"); } }
        _ => {}
    }
    // Loops across boards and links that lead nowhere show only when the whole path is walked.
    if matches!(ty, T::Mirror | T::Rollup | T::Formula) && !importing {
        lookup::check_column(tx, b, Column { id: Uuid::nil(), key: key.into(), name: name.into(), ty, settings: s.clone(), sub, required: false, uniq: false, locked: false, hidden: false, position: 0.0, width: 0, description: None, restricted: None, visible: true }).await?;
    }
    Ok(())
}
fn check_link(ty: T, s: &Value, required: bool) -> Result<()> { if required && matches!(ty, T::Relation | T::Record) && s["on_delete"] == "clear" { return in_settings("A required link can't be cleared when its record is deleted. Keep it, or refuse the deletion."); } Ok(()) }
/// `view_restricted_to` limits who sees a column's values. Everyone listed must belong here.
async fn restricted(tx: &mut Tx, b: &Board, body: &Map<String, Value>) -> Result<Option<Vec<Uuid>>> {
    let Some(v) = body.get("view_restricted_to") else { return Ok(None) }; b.need_owner()?;
    let l = ids(v); if !v.is_null() && v.as_array().is_none_or(|a| a.len() != l.len()) { return field("view_restricted_to", "Send a list of people"); }
    let n: i64 = sqlx::query_scalar("select count(*) from memberships where org_id = cur_org() and user_id = any($1)").bind(&l).fetch_one(&mut *tx.c).await?;
    if n != l.iter().collect::<std::collections::HashSet<_>>().len() as i64 { return field("view_restricted_to", "Someone listed isn't in this organisation"); }
    Ok(Some(l))
}

/// Makes a column. On a board that holds an object type, the type gets it too, and with it the type's other boards.
pub async fn create(tx: &mut Tx, board: Uuid, body: Value) -> Result<Value> { let v = add(tx, board, body).await?; sync::column_added(tx, board, uid(&v["id"]).unwrap_or_default()).await?; one(tx, uid(&v["id"]).unwrap_or_default()).await }
/// Makes a column on this board alone.
pub async fn add(tx: &mut Tx, board: Uuid, body: Value) -> Result<Value> {
    let b = Board::load(tx, board).await?; b.need_structure()?; let body = object(body)?;
    if b.cols.len() >= 300 { return bad("A board can have at most 300 columns"); }
    let Some(name) = text_of(&body, "name", 200)? else { return field("name", "Enter a name") };
    if name.contains(['{', '}', '#']) { return field("name", "Column names can't contain { } or #"); }
    let Some(ty) = body.get("type").and_then(Value::as_str).and_then(T::parse) else { return field("type", "Unknown column type") };
    let sub = match body.get("scope").and_then(Value::as_str) { None | Some("item") => false, Some("subitem") => true, _ => return field("scope", "`scope` must be item or subitem") };
    let key = match body.get("key").and_then(Value::as_str) { Some(k) => { if !columns::valid_key(k) || RESERVED.contains(&k) { return field("key", "Keys use a–z, 0–9 and _"); } if free_key(tx, board, sub, k).await? != k { return field("key", "That key is already used on this board"); } k.to_string() } None => free_key(tx, board, sub, &name).await? };
    let given = body.get("settings").cloned().unwrap_or(Value::Null); let two_way = given["two_way"] == true;
    let mut s = columns::normalize_settings(ty, &given).or_else(in_settings)?; if let Some(m) = s.as_object_mut() { m.shift_remove("two_way"); m.shift_remove("two_way_column_id"); }
    check_refs(tx, &b, sub, &key, &name, ty, &s).await?; check_link(ty, &s, body.get("required") == Some(&Value::Bool(true)))?;
    let locked = bool_of(&body, "locked")?.unwrap_or(false); if locked { b.need_owner()?; }
    let only = restricted(tx, &b, &body).await?.filter(|l| !l.is_empty());
    let position: f64 = if let Some(a) = id_of(&body, "after")?.flatten() { sqlx::query_scalar("select (c.position + coalesce((select min(n.position) from columns n where n.board_id = c.board_id and n.scope = c.scope and n.position > c.position and n.deleted_at is null), c.position + 2)) / 2 from columns c where c.id = $1 and c.board_id = $2").bind(a).bind(board).fetch_optional(&mut *tx.c).await?.ok_or_else(|| Error::Field { field: "after".into(), message: "That column isn't on this board".into() })? }
        else if let Some(p) = num_of(&body, "position")? { p } else { sqlx::query_scalar("select coalesce(max(position), 0) + 1 from columns where board_id = $1").bind(board).fetch_one(&mut *tx.c).await? };
    let id: Uuid = sqlx::query_scalar("insert into columns (board_id, key, name, type, settings, scope, description, width, position, required, uniq, locked, hidden, view_restricted_to) values ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14) returning id")
        .bind(board).bind(&key).bind(&name).bind(ty.key()).bind(&s).bind(if sub { "subitem" } else { "item" }).bind(body.get("description").and_then(Value::as_str)).bind(num_of(&body, "width")?.unwrap_or(150.0).clamp(40.0, 1200.0) as i32).bind(position)
        .bind(bool_of(&body, "required")?.unwrap_or(false) && !ty.readonly()).bind(bool_of(&body, "uniq")?.unwrap_or(false) && !ty.readonly()).bind(locked).bind(bool_of(&body, "hidden")?.unwrap_or(false)).bind(only).fetch_one(&mut *tx.c).await?;
    if two_way && ty == T::Relation { pair(tx, &b, id, sub, &s).await?; }
    say(tx, board, "created", id, &name, json!({"type": ty.key(), "key": key})).await?;
    one(tx, id).await
}
/// Adds the matching column on the connected board and ties the two together.
async fn pair(tx: &mut Tx, b: &Board, id: Uuid, sub: bool, s: &Value) -> Result<()> {
    let targets = ids(&s["board_ids"]); let [far] = targets.as_slice() else { return in_settings("Two-way connections need exactly one board") };
    let f = Board::load(tx, *far).await?; f.need_structure().map_err(|_| Error::Forbidden("You can't add the matching column on the connected board".into()))?;
    if sub { return in_settings("Two-way connections work on main items, not subitems"); }
    let key = free_key(tx, *far, false, &b.name).await?;
    let back = columns::normalize_settings(T::Relation, &json!({"board_ids": [b.id], "multiple": true, "two_way_column_id": id})).or_else(in_settings)?;
    let other: Uuid = sqlx::query_scalar("insert into columns (board_id, key, name, type, settings, position) values ($1,$2,$3,'relation',$4,(select coalesce(max(position), 0) + 1 from columns where board_id = $1)) returning id").bind(far).bind(key).bind(b.name.replace(['{', '}', '#'], "")).bind(back).fetch_one(&mut *tx.c).await?;
    sqlx::query("update columns set settings = settings || jsonb_build_object('two_way_column_id', $2::uuid) where id = $1").bind(id).bind(other).execute(&mut *tx.c).await?;
    // Reflect links that already exist, e.g. when an existing column becomes two-way.
    let b = Board::load(tx, b.id).await?; let Some(c) = b.cols.iter().find(|c| c.id == id) else { return Ok(()) };
    let rows: Vec<Row> = sqlx::query_as(&format!("select {ROW} from items t where t.board_id = $1 and t.deleted_at is null and t.parent_id is null and jsonb_typeof(t.cells->$2) = 'array'")).bind(b.id).bind(&c.key).fetch_all(&mut *tx.c).await?;
    for r in rows { links::mirror(tx, &b, c, r.id, &Value::Null, r.cell(&c.key)).await?; }
    say(tx, *far, "created", other, &b.name, json!({"type": "relation"})).await
}
pub async fn create_h(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Value>) -> Result<(StatusCode, Json<Value>)> { let mut tx = ctx.tx().await?; let v = create(&mut tx, id, b).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(v))) }

/// Every item's value of a column, deleted and archived ones too, so a restore finds valid cells.
async fn values(tx: &mut Tx, b: &Board, c: &Column) -> Result<Vec<(Uuid, Value)>> { Ok(sqlx::query_as("select id, cells->$2 from items where board_id = $1 and (parent_id is not null) = $3 and cells ? $2 for update").bind(b.id).bind(&c.key).bind(c.sub).fetch_all(&mut *tx.c).await?) }
async fn store(tx: &mut Tx, key: &str, rows: Vec<(Uuid, Value)>) -> Result<()> {
    let (ids, vals): (Vec<Uuid>, Vec<Value>) = rows.into_iter().unzip();
    sqlx::query("update items t set cells = case when x.v = 'null'::jsonb then t.cells - $3 else t.cells || jsonb_build_object($3::text, x.v) end, version = version + 1 from unnest($1::uuid[], $2::jsonb[]) x(id, v) where t.id = x.id").bind(&ids).bind(&vals).bind(key).execute(&mut *tx.c).await?; Ok(())
}

/// What a change did, or would do, to the values already there.
#[derive(Debug, Default, Clone, Copy, serde::Serialize)]
pub struct Effect { /** Items whose value was turned into the new type. */ pub converted: i64, /** Items whose value doesn't fit and is lost. */ pub cleared: i64, /** Items without a value in a column that is now required. */ pub blank: i64, /** Items whose value breaks the new range or pattern. They keep it until somebody edits them. */ pub outside: i64 }
impl std::ops::AddAssign for Effect { fn add_assign(&mut self, o: Effect) { self.converted += o.converted; self.cleared += o.cleared; self.blank += o.blank; self.outside += o.outside; } }

pub async fn update_h(ctx: Ctx, Path(id): Path<Uuid>, Json(body): Json<Value>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; update(&mut tx, id, body).await?; let v = one(&mut tx, id).await?; tx.commit().await?; Ok(Json(v)) }
/// Does the change and takes it back, to say what it would touch. `{"delete": true}` asks about deleting the column.
pub async fn preview_h(ctx: Ctx, Path(id): Path<Uuid>, Json(body): Json<Value>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let (b, c) = home(&mut tx, id).await?; let used_by = uses(&mut tx, &b, &c).await?;
    let filled: i64 = sqlx::query_scalar("select count(*) from items where board_id = $1 and deleted_at is null and (parent_id is not null) = $3 and cells ? $2").bind(b.id).bind(&c.key).bind(c.sub).fetch_one(&mut *tx.c).await?;
    if body["delete"] == true { if c.locked { b.need_owner()?; } return Ok(Json(json!({"filled": filled, "effect": Effect { cleared: filled, ..Default::default() }, "used_by": used_by, "boards": 1, "restorable": true}))); }
    let (effect, boards) = update(&mut tx, id, body).await?;
    Ok(Json(json!({"filled": filled, "effect": effect, "used_by": used_by, "boards": boards, "restorable": false})))
}
/// What reads this column: formulas, lookups on any board, views and automations. Names only what the caller can open.
pub async fn uses(tx: &mut Tx, b: &Board, c: &Column) -> Result<Vec<Value>> {
    let mut out: Vec<Value> = b.scope(c.sub).filter(|f| f.ty == T::Formula && f.visible && compute::compile(b, c.sub, f).is_ok_and(|e| e.refs().contains(&c.key))).map(|f| json!({"kind": "formula", "name": f.name})).collect();
    if c.sub { out.extend(b.seen(false).filter(|r| r.ty == T::Rollup && r.settings["source_column"] == *c.key).map(|f| json!({"kind": "rollup", "name": f.name}))); }
    let quoted = format!("%{}%", serde_json::to_string(&c.key).unwrap_or_default().replace('_', "\\_"));
    let far: Vec<(String, String)> = sqlx::query_as(&format!("select m.name, x.name from columns m join boards x on x.id = m.board_id and x.deleted_at is null join columns r on r.board_id = m.board_id and r.key = m.settings->>'relation_column' and r.type = 'relation' and r.deleted_at is null
        where m.type = 'mirror' and m.deleted_at is null and (m.settings->>'source_column' = $1 or (m.settings->'filter')::text like $3) and r.settings->'board_ids' ? $2 and {}", sees(tx, "x.id"))).bind(&c.key).bind(b.id.to_string()).bind(&quoted).fetch_all(&mut *tx.c).await?;
    out.extend(far.into_iter().map(|(n, x)| json!({"kind": "lookup", "name": n, "board": x})));
    let near: Vec<(String, String)> = sqlx::query_as("select 'view', name from views where board_id = $1 and deleted_at is null and (not personal or created_by = cur_user()) and settings::text like $2 union all select 'automation', name from automations where board_id = $1 and deleted_at is null and (trigger::text like $2 or conditions::text like $2 or actions::text like $2) order by 1, 2").bind(b.id).bind(&quoted).fetch_all(&mut *tx.c).await?;
    out.extend(near.into_iter().map(|(k, n)| json!({"kind": k, "name": n}))); Ok(out)
}
/// Changes a column and, on a board that holds an object type, the type and its other boards with it. Says what that did and on how many boards.
pub async fn update(tx: &mut Tx, id: Uuid, body: Value) -> Result<(Effect, i64)> {
    let (b, old) = home(tx, id).await?; let mut e = change(tx, id, body).await?; let (far, n) = sync::column_changed(tx, &b, &old).await?; e += far; Ok((e, n + 1))
}
/// Changes a column on this board alone.
pub async fn change(tx: &mut Tx, id: Uuid, body: Value) -> Result<Effect> {
    let mut effect = Effect::default();
    let (b, c) = home(tx, id).await?; let body = object(body)?; let old = one(tx, id).await?;
    let name = text_of(&body, "name", 200)?; if name.as_ref().is_some_and(|n| n.contains(['{', '}', '#'])) { return field("name", "Column names can't contain { } or #"); }
    if c.locked && body.keys().any(|k| k != "width" && k != "position") { b.need_owner()?; }
    let ty = match body.get("type") { None => c.ty, Some(t) => match t.as_str().and_then(T::parse) { Some(t) => t, None => return field("type", "Unknown column type") } };
    let given = match body.get("settings") { None | Some(Value::Null) => Map::new(), Some(Value::Object(m)) => m.clone(), _ => return in_settings("Settings must be an object") };
    let mut settings = c.settings.clone(); let mut pairing = false;
    if ty != c.ty || !given.is_empty() {
        let mut s = if ty == c.ty { c.settings.clone() } else if ty.has_options() && c.ty.has_options() { json!({"options": c.settings["options"]}) } else { json!({}) };
        for (k, v) in &given { s[k] = v.clone(); }
        if ty == T::Relation { pairing = given.get("two_way") == Some(&Value::Bool(true)) && c.settings["two_way_column_id"].is_null(); if ty == c.ty && !c.settings["two_way_column_id"].is_null() && given.get("board_ids").is_some_and(|x| *x != c.settings["board_ids"]) { return in_settings("This connection is two-way. Its board can't be changed."); } s["two_way_column_id"] = if ty == c.ty { c.settings["two_way_column_id"].clone() } else { Value::Null }; if let Some(m) = s.as_object_mut() { m.shift_remove("two_way"); } }
        if ty != c.ty {
            let rows = values(tx, &b, &c).await?; let names = people(tx).await?; let name = |s: &str| Uuid::parse_str(s).ok().and_then(|u| names.get(&u).cloned());
            // Text turning into options brings its words along, unless the caller chose the options.
            if ty.has_options() && !c.ty.has_options() && !given.contains_key("options") {
                let mut l: Vec<String> = rows.iter().flat_map(|(_, v)| if ty == T::Tags || given.get("multiple") == Some(&Value::Bool(true)) { columns::labels(c.ty, v, &c.settings, &name) } else { vec![columns::to_text(c.ty, v, &c.settings, &name)] }).filter(|s| !s.trim().is_empty()).collect(); l.sort(); l.dedup();
                if l.len() > 200 { return field("type", "This column has too many different values to turn into options"); }
                if !l.is_empty() { s["options"] = json!([]); s = columns::with_labels(&s, &l); }
            }
            settings = columns::normalize_settings(ty, &s).or_else(in_settings)?;
            let next: Vec<(Uuid, Value)> = rows.into_iter().map(|(i, v)| { let n = columns::convert(c.ty, &v, &c.settings, ty, &settings, &name).unwrap_or(Value::Null); if n.is_null() && !v.is_null() { effect.cleared += 1; } else if !v.is_null() { effect.converted += 1; } (i, n) }).collect();
            store(tx, &c.key, next).await?;
            sqlx::query("delete from links where column_id = $1").bind(id).execute(&mut *tx.c).await?;
            if let Some(o) = uid(&c.settings["two_way_column_id"]) { untie(tx, o).await?; }
        } else {
            settings = columns::normalize_settings(ty, &s).or_else(in_settings)?;
            if ty.has_options() { // a removed option disappears from the items that used it
                let gone: Vec<&str> = columns::options(&c.settings).iter().filter_map(|o| o["id"].as_str()).filter(|i| columns::option(&settings, i).is_none()).collect();
                let reshape = ty == T::Dropdown && c.settings["multiple"] != settings["multiple"];
                if !gone.is_empty() || reshape { let rows = values(tx, &b, &c).await?; let fixed = rows.into_iter().filter_map(|(i, v)| { let l: Vec<String> = match &v { Value::Array(a) => a.iter().filter_map(|x| x.as_str().map(Into::into)).collect(), Value::String(s) => vec![s.clone()], _ => vec![] }; let keep: Vec<&String> = l.iter().filter(|x| !gone.contains(&x.as_str())).collect(); let n = if keep.is_empty() { Value::Null } else if ty.shape(&settings) == columns::Shape::List { json!(keep) } else { json!(keep[0]) }; (n != v).then_some((i, n)) }).collect::<Vec<_>>(); effect.cleared += if gone.is_empty() { 0 } else { fixed.len() as i64 }; store(tx, &c.key, fixed).await?; }
            }
        }
        if ["min", "max", "pattern"].iter().any(|k| settings[*k] != c.settings[*k]) { effect.outside = values(tx, &b, &c).await?.iter().filter(|(_, v)| columns::within_rules(ty, v, &settings).is_err()).count() as i64; }
        check_refs(tx, &b, c.sub, &c.key, name.as_deref().unwrap_or(&c.name), ty, &settings).await?;
    }
    if body.contains_key("locked") { b.need_owner()?; }
    let only = restricted(tx, &b, &body).await?; let ro = ty.readonly();
    let flag = |k: &str| bool_of(&body, k); let required = flag("required")?.unwrap_or(c.required) && !ro; check_link(ty, &settings, required)?;
    if required && !c.required { effect.blank = sqlx::query_scalar("select count(*) from items where board_id = $1 and deleted_at is null and archived_at is null and (parent_id is not null) = $3 and coalesce(cells->$2, 'null') = 'null'").bind(b.id).bind(&c.key).bind(c.sub).fetch_one(&mut *tx.c).await?; }
    sqlx::query("update columns set name = coalesce($2, name), type = $3, settings = $4, description = case when $5 then $6 else description end, width = coalesce($7, width), position = coalesce($8, position), required = coalesce($9, required) and not $14, uniq = coalesce($10, uniq) and not $14, locked = coalesce($11, locked), hidden = coalesce($12, hidden), view_restricted_to = case when $13::uuid[] is null then view_restricted_to when cardinality($13::uuid[]) = 0 then null else $13 end where id = $1")
        .bind(id).bind(&name).bind(ty.key()).bind(&settings).bind(body.contains_key("description")).bind(body.get("description").and_then(Value::as_str)).bind(num_of(&body, "width")?.map(|w| w.clamp(40.0, 1200.0) as i32)).bind(num_of(&body, "position")?).bind(flag("required")?).bind(flag("uniq")?).bind(flag("locked")?).bind(flag("hidden")?).bind(only).bind(ro).execute(&mut *tx.c).await?;
    if flag("uniq")? == Some(true) && !ro { let dup: bool = sqlx::query_scalar("select exists(select 1 from items where board_id = $1 and deleted_at is null and (parent_id is not null) = $3 and cells ? $2 group by cells->$2 having count(*) > 1)").bind(b.id).bind(&c.key).bind(c.sub).fetch_one(&mut *tx.c).await?; if dup { return Err(Error::Conflict("Some items already share a value in this column".into())); } }
    if let Some(n) = name.filter(|n| *n != c.name) {
        for f in b.scope(c.sub).filter(|f| f.ty == T::Formula && f.id != id) { let e = f.settings["expression"].as_str().unwrap_or(""); let new = formula::rename_ref(e, &c.name, &n); if new != e { sqlx::query("update columns set settings = settings || jsonb_build_object('expression', $2::text) where id = $1").bind(f.id).bind(new).execute(&mut *tx.c).await?; } }
    }
    if pairing { pair(tx, &b, id, c.sub, &settings).await?; }
    let v = one(tx, id).await?; let mut ch = events::diff(&old, &v); if let Some(m) = ch.as_object_mut() { m.shift_remove("width"); }
    if ch.as_object().is_some_and(|m| !m.is_empty()) { say(tx, b.id, "updated", id, v["name"].as_str().unwrap_or(""), json!({"changes": ch})).await?; }
    Ok(effect)
}
async fn untie(tx: &mut Tx, other: Uuid) -> Result<()> { sqlx::query("update columns set settings = settings - 'two_way_column_id' where id = $1").bind(other).execute(&mut *tx.c).await?; Ok(()) }

/// Values stay in the items, unseen, so the column can come back with them.
pub async fn delete_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> { let mut tx = ctx.tx().await?; remove(&mut tx, id).await?; tx.commit().await?; Ok(StatusCode::NO_CONTENT) }
pub async fn remove(tx: &mut Tx, id: Uuid) -> Result<()> {
    let (b, c) = home(tx, id).await?; if c.locked { b.need_owner()?; }
    if let Some(o) = uid(&c.settings["two_way_column_id"]) { untie(tx, o).await?; untie(tx, id).await?; }
    sqlx::query("update columns set deleted_at = now() where id = $1").bind(id).execute(&mut *tx.c).await?;
    say(tx, b.id, "deleted", id, &c.name, json!({})).await
}
pub async fn restore_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let board = restore(&mut tx, id).await?; sync::column_added(&mut tx, board, id).await?; let v = one(&mut tx, id).await?; tx.commit().await?; Ok(Json(v))
}
pub async fn restore(tx: &mut Tx, id: Uuid) -> Result<Uuid> {
    let row: Option<(Uuid, Option<Vec<Uuid>>)> = sqlx::query_as("select board_id, view_restricted_to from columns where id = $1 and deleted_at is not null").bind(id).fetch_optional(&mut *tx.c).await?;
    let (board, only) = row.ok_or_else(|| not_found("column"))?; let b = Board::load(tx, board).await.map_err(|_| not_found("column"))?; b.need_structure()?; if only.is_some_and(|l| !l.is_empty()) { b.need_owner()?; }
    sqlx::query("update columns set deleted_at = null where id = $1").bind(id).execute(&mut *tx.c).await?;
    let v = one(tx, id).await?; say(tx, board, "restored", id, v["name"].as_str().unwrap_or(""), json!({})).await?; Ok(board)
}
pub async fn duplicate_h(ctx: Ctx, Path(id): Path<Uuid>, body: Option<Json<Value>>) -> Result<(StatusCode, Json<Value>)> {
    let mut tx = ctx.tx().await?; let (b, c) = home(&mut tx, id).await?; if c.is_restricted() || c.locked { b.need_owner()?; }
    let name = format!("{} (copy)", c.name.chars().take(190).collect::<String>()); let key = free_key(&mut tx, b.id, c.sub, &c.key).await?;
    let new: Uuid = sqlx::query_scalar("insert into columns (board_id, key, name, type, settings, scope, description, width, required, locked, hidden, view_restricted_to, position)
        select board_id, $2, $3, type, settings - 'two_way_column_id', scope, description, width, required, locked, hidden, view_restricted_to, (position + coalesce((select min(n.position) from columns n where n.board_id = c.board_id and n.scope = c.scope and n.position > c.position and n.deleted_at is null), position + 2)) / 2 from columns c where id = $1 returning id").bind(id).bind(&key).bind(&name).fetch_one(&mut *tx.c).await?;
    if body.is_none_or(|b| b["with_values"] != false) && !c.ty.readonly() {
        sqlx::query("update items set cells = cells || jsonb_build_object($3::text, cells->$2) where board_id = $1 and (parent_id is not null) = $4 and cells ? $2").bind(b.id).bind(&c.key).bind(&key).bind(c.sub).execute(&mut *tx.c).await?;
        sqlx::query("insert into links (type_key, from_type, from_id, to_type, to_id, column_id, data) select type_key, from_type, from_id, to_type, to_id, $2, data from links where column_id = $1 and deleted_at is null").bind(id).bind(new).execute(&mut *tx.c).await?;
    }
    say(&mut tx, b.id, "created", new, &name, json!({"duplicated_from": id})).await?; sync::column_added(&mut tx, b.id, new).await?; let v = one(&mut tx, new).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(v)))
}
pub async fn types_h(_ctx: Ctx) -> Json<Value> { Json(T::ALL.iter().map(|t| json!({"type": t.key(), "label": t.label(), "category": t.category(), "icon": t.icon(), "default_settings": t.default_settings(), "readonly": t.readonly()})).collect()) }
