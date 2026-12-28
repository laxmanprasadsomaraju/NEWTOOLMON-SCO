//! Changing values where a report shows them: which fields of which records can be changed, what they hold now, and the change itself.
//! A change goes the way every change to that record goes, with the rights of whoever makes it. A report's own setting can only take away.
use super::{access, dashboards, fields::Source, linked, records};
use crate::{boards::{self, model::{Board, Level, Row, ids, uid}}, crud, ctx::{App, Ctx, Tx, Who}, error::{Error, Result, field, not_found}, wire::batch::To};
use axum::{Json, Router, extract::Path, routing::post};
use keystead_core::{caps::Access, registry::{Kind, Resource}};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/query/changeable", post(look_h)).route("/r/{resource}/values", post(records_h)).route("/boards/{id}/items/values", post(items_h)) }
const MOST: usize = 500;

/// The report values are changed in: a saved report, or a widget of a dashboard.
#[derive(Deserialize, Default, Clone)] #[serde(default, deny_unknown_fields)] pub struct In { pub report: Option<Uuid>, pub dashboard: Option<Uuid>, pub widget: Option<Uuid> }
/// `change` in the settings of a report: whether values can be changed there, and which. Left out, only those who may change the report itself can.
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Rule { on: bool, #[serde(default)] fields: Vec<String> }
pub fn read(at: &str, v: &Value) -> Result<()> {
    if v.is_null() { return Ok(()); } let r: Rule = serde_json::from_value(v.clone()).map_err(|e| Error::Field { field: at.into(), message: format!("Send {{on: true or false, fields: [names]}}: {e}") })?;
    if r.fields.len() > 100 || r.fields.iter().any(|f| f.len() > 200) { return field(at, "Name at most 100 fields"); } Ok(())
}
/// What the report lets the caller change: its table, and the names when it is only some. An error says why not.
struct Page { kind: &'static str, id: Uuid, source: String, only: Option<Vec<String>> }
async fn page(tx: &mut Tx, w: &In) -> Result<Option<Page>> {
    let (kind, id, settings, own) = match (w.report, w.dashboard, w.widget) {
        (None, None, None) => return Ok(None),
        (Some(id), None, None) => { access::need(tx, access::Of::Report, id, "view").await?; let s: Value = sqlx::query_scalar("select settings from saved_reports where id = $1 and deleted_at is null").bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Report"))?; ("saved_report", id, s, access::level(tx, access::Of::Report, id).await?) }
        (None, Some(d), Some(id)) => {
            dashboards::need(tx, d, "view").await?; let mut w = dashboards::load(tx, d).await?.1.into_iter().find(|x| uid(&x["id"]) == Some(id)).ok_or_else(|| not_found("Widget"))?; let report = linked::id_of(&w["settings"]); linked::real(tx, &mut w).await?; if linked::gone(&w) { return Err(not_found("Report")); }
            // A widget that follows a report has its rule there, and so whoever may change it.
            let level = match report { Some(r) => access::level(tx, access::Of::Report, r).await?, None => sqlx::query_scalar("select dashboard_access($1)").bind(d).fetch_one(&mut *tx.c).await? }; ("dashboard", d, w["settings"].take(), level)
        }
        _ => return field("in", "Name a saved report in `report`, or `dashboard` and `widget`"),
    };
    let no = |m: &str| Err(Error::Forbidden(m.into())); let rule: Option<Rule> = serde_json::from_value(settings["change"].clone()).unwrap_or(Some(Rule { on: false, fields: vec![] }));
    let only = match rule { None if matches!(own.as_str(), "edit" | "share") => None, Some(Rule { on: true, fields }) => Some(fields).filter(|f| !f.is_empty()), _ => return no("Values can't be changed in this report. Whoever made it can switch that on") };
    Ok(Some(Page { kind, id, source: records::table_of(&settings).unwrap_or_default(), only }))
}

/// Where a field of a report stands: the table that holds it, its name there, and the links that lead to it.
struct Place { table: String, name: String, via: Vec<String> }
async fn place(tx: &mut Tx, source: &str, key: &str) -> Result<Place> {
    let src = Source::whole(tx, source, &[key.to_string()]).await?; let (table, via, name) = src.place(tx, key).ok_or_else(|| Error::Field { field: "fields".into(), message: format!("Unknown field `{key}`") })?;
    // A stretch of time is one value, whichever end of it is shown.
    let name = if table.starts_with("board:") { let n = name.strip_prefix("cells.").unwrap_or(&name); n.strip_suffix(".start").or_else(|| n.strip_suffix(".end")).unwrap_or(n).to_string() } else { name }; Ok(Place { table, name, via })
}
enum Holds { Records(&'static Resource, /** Its own fields: key and type. */ HashMap<String, String>), Items(Box<Board>), Tasks }
async fn holds(tx: &mut Tx, table: &str) -> Result<Holds> {
    if table == "tasks" { return Ok(Holds::Tasks); }
    if let Some(b) = table.strip_prefix("board:") { return Ok(Holds::Items(Box::new(Board::load(tx, b.parse().map_err(|_| not_found("Board"))?).await?))); }
    let r = crud::resource(table)?; crud::may_read(&tx.who, r)?; let own = sqlx::query_as("select key, type from custom_fields where resource = $1 and deleted_at is null").bind(table).fetch_all(&mut *tx.c).await?.into_iter().collect(); Ok(Holds::Records(r, own))
}
/// Why nobody, or not this person, can change a field anywhere. What depends on the record is said when it is tried.
fn why(who: &Who, h: &Holds, name: &str) -> Option<String> {
    const OURS: &[&str] = &["id", "created_at", "updated_at", "created_by", "number", "position", "parent_id", "board_id"]; let ours = || Some("Keystead sets this itself".to_string()); let worked = || Some("It is worked out from other values".to_string());
    match h {
        Holds::Tasks => match name { "name" | "status" | "assignee" | "due" => None, "project_id" => Some("It follows from the board the task is on".into()), "done" | "overdue" => worked(), _ => ours() },
        Holds::Records(r, own) => {
            if !who.can_on(r, Access::Write) { return Some(format!("You can look at {} but not change them", r.label.to_lowercase())); }
            if let Some(k) = name.strip_prefix("custom.") { return match own.get(k).map(String::as_str) { None | Some("lookup") => worked(), _ => None }; }
            match r.field(name) { None if OURS.contains(&name) => ours(), None => worked(), Some(_) if crud::hides(who, r, name) => Some("You don't have access to this field".into()), Some(f) if f.readonly || name == "position" => if OURS.contains(&name) { ours() } else { worked() }, Some(f) if matches!(f.kind, Kind::Json | Kind::Uuid) => Some("Open the record to change this".into()), _ => None }
        }
        Holds::Items(b) => {
            if b.need_items().is_err() { return Some(if b.archived { "This board is archived" } else { "You can look at this board but not change it" }.into()); }
            if matches!(name, "name" | "group_id") { return None; }
            if OURS.contains(&name) { return ours(); }
            match b.seen(false).chain(b.seen(true)).find(|c| c.key == name) { None => worked(), Some(c) if c.ty.readonly() => worked(), Some(c) if c.locked && b.level != Level::Owner => Some(format!("{} is locked. Only the board's owners can change it", c.name)), Some(c) if matches!(c.ty, keystead_core::columns::ColumnType::File | keystead_core::columns::ColumnType::Button) => Some("Open the item to change this".into()), _ => None }
        }
    }
}

/// Records as they are kept, of those the caller may open.
async fn kept(tx: &mut Tx, h: &Holds, l: &[Uuid]) -> Result<HashMap<Uuid, Value>> {
    Ok(match h { Holds::Records(r, _) => crud::fetch_all(tx, r, l).await?.into_iter().filter_map(|v| Some((uid(&v["id"])?, v))).collect(), Holds::Items(b) => Row::find_many(tx, l).await?.into_iter().filter(|r| r.board_id == b.id).map(|r| (r.id, r.json(b, &|c| c.visible))).collect(), Holds::Tasks => HashMap::new() })
}
/// What a field of a record holds. A project's own status goes before the built-in one it counts as.
fn held(h: &Holds, v: &Value, name: &str) -> Value {
    match h {
        Holds::Records(r, _) if r.key == "projects" && name == "status" && !v["status_id"].is_null() => v["status_id"].clone(),
        Holds::Records(..) => match name.strip_prefix("custom.") { Some(k) => v["custom"][k].clone(), None => v[name].clone() }, _ if matches!(name, "name" | "group_id") => v[name].clone(), _ => v["cells"][name].clone(),
    }
}
/// The same as a change to the record.
fn written(h: &Holds, l: &Map<String, Value>) -> Value {
    let mut out = Map::new();
    for (k, v) in l { match h {
        Holds::Records(r, _) if r.key == "projects" && k == "status" => { if v.as_str().is_some_and(|s| s.parse::<Uuid>().is_ok()) { out.insert("status_id".into(), v.clone()); } else { out.insert("status".into(), v.clone()); out.insert("status_id".into(), Value::Null); } }
        Holds::Records(..) => match k.strip_prefix("custom.") { Some(c) => { out.entry("custom").or_insert_with(|| json!({}))[c] = v.clone(); } None => { out.insert(k.clone(), v.clone()); } },
        _ if matches!(k.as_str(), "name" | "group_id") => { out.insert(k.clone(), v.clone()); } _ => { out.entry("cells").or_insert_with(|| json!({}))[k.as_str()] = v.clone(); }
    } }
    out.into()
}
fn same(a: &Value, b: &Value) -> bool {
    let empty = |v: &Value| v.is_null() || v == "" || v.as_array().is_some_and(Vec::is_empty); let n = |v: &Value| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok()));
    a == b || empty(a) && empty(b) || (a.is_number() || b.is_number()) && n(a).is_some() && n(a) == n(b)
}

#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Look { source: String, /** Fields as the report names them, also through links. */ fields: Vec<String>, /** Rows of the report. */ #[serde(default)] ids: Vec<Uuid>, #[serde(default, rename = "in")] within: In }
/// Which fields can be changed and why others can't, and for these rows which record holds each value and what it is now.
async fn look_h(ctx: Ctx, Json(b): Json<Look>) -> Result<Json<Value>> {
    if b.fields.len() > 60 { return field("fields", "Name at most 60 fields"); }
    if b.ids.len() > MOST { return field("ids", format!("Ask for at most {MOST} records at once")); }
    let mut tx = ctx.tx().await?; let tx = &mut tx; let (page, shut) = match page(tx, &b.within).await { Ok(p) => (p, None), Err(Error::Forbidden(m)) => (None, Some(m)), Err(e) => return Err(e) };
    let mut tables: HashMap<String, Holds> = HashMap::new(); let mut fields = Map::new(); let mut rows: BTreeMap<Uuid, Map<String, Value>> = b.ids.iter().map(|i| (*i, Map::new())).collect(); let mut known: HashMap<(String, Uuid), Value> = HashMap::new();
    let roles: Vec<Value> = if b.source == "tasks" { serde_json::from_value(boards::roles(tx).await?).unwrap_or_default() } else { vec![] };
    for key in &b.fields {
        let p = match place(tx, &b.source, key).await { Err(Error::Field { .. }) => { fields.insert(key.clone(), json!({"can": false, "why": "It is worked out from the records in this report"})); continue; } p => p? }; if !tables.contains_key(&p.table) { let h = holds(tx, &p.table).await?; tables.insert(p.table.clone(), h); }
        let not = shut.clone().or_else(|| page.as_ref().filter(|p| p.only.as_ref().is_some_and(|l| !l.contains(key))).map(|_| "Whoever made this report keeps this field as it is".into())).or_else(|| why(&tx.who, &tables[&p.table], &p.name));
        fields.insert(key.clone(), json!({"can": not.is_none(), "why": not, "table": p.table, "field": p.name, "through": !p.via.is_empty()})); if not.is_some() || b.ids.is_empty() { continue; }
        // From the rows along the links to the records that hold the field.
        let mut at: Vec<(Uuid, Uuid)> = b.ids.iter().map(|i| (*i, *i)).collect(); let mut table = b.source.clone();
        for step in &p.via {
            let src = Source::whole(tx, &table, &[]).await?; let Some(next) = src.link(tx, step) else { at.clear(); break }; read_in(tx, &mut tables, &mut known, &table, &at).await?; let h = &tables[&table]; let name = step.strip_prefix("cells.").unwrap_or(step);
            at = at.into_iter().filter_map(|(row, id)| Some((row, ids(&held(h, known.get(&(table.clone(), id))?, name)).first().copied()?))).collect(); table = next.into();
        }
        if table == "tasks" {
            let of: Vec<(Uuid, Uuid)> = sqlx::query_as("select id, board_id from items where id = any($1) and deleted_at is null").bind(&b.ids).fetch_all(&mut *tx.c).await?; let part = match p.name.as_str() { "assignee" => "people", "due" => "date", n => n };
            for board in of.iter().map(|x| x.1).collect::<HashSet<_>>() {
                let Some(r) = roles.iter().find(|r| uid(&r["board"]) == Some(board)) else { continue }; let name = if part == "name" { "name" } else if let Some(k) = r[part].as_str() { k } else { continue }; let t = format!("board:{board}"); let these: Vec<(Uuid, Uuid)> = of.iter().filter(|x| x.1 == board).map(|x| (x.0, x.0)).collect();
                read_in(tx, &mut tables, &mut known, &t, &these).await?; if why(&tx.who, &tables[&t], name).is_some() { continue; }
                for (row, id) in these { if let Some(v) = known.get(&(t.clone(), id)) { rows.get_mut(&row).unwrap().insert(key.clone(), json!({"id": id, "table": t, "field": name, "value": held(&tables[&t], v, name)})); } }
            }
            continue;
        }
        read_in(tx, &mut tables, &mut known, &table, &at).await?;
        for (row, id) in at { if let Some(v) = known.get(&(table.clone(), id)) { let h = &tables[&table]; let mut one = json!({"id": id, "value": held(h, v, &p.name)}); if !p.via.is_empty() { one["of"] = match h { Holds::Records(r, _) => v[r.title].clone(), _ => v["name"].clone() }; }
        if let Some(l) = v["_labels"].get(&p.name).filter(|l| !l.is_null()) { one["label"] = l.clone(); } rows.get_mut(&row).unwrap().insert(key.clone(), one); } }
    }
    Ok(Json(json!({"source": b.source, "on": shut.is_none(), "why": shut, "fields": fields, "rows": rows})))
}
async fn read_in(tx: &mut Tx, tables: &mut HashMap<String, Holds>, known: &mut HashMap<(String, Uuid), Value>, table: &str, at: &[(Uuid, Uuid)]) -> Result<()> {
    if !tables.contains_key(table) { let h = holds(tx, table).await?; tables.insert(table.into(), h); }
    let mut l: Vec<Uuid> = at.iter().map(|x| x.1).filter(|i| !known.contains_key(&(table.to_string(), *i))).collect(); l.sort(); l.dedup(); if l.is_empty() { return Ok(()); }
    for (i, v) in kept(tx, &tables[table], &l).await? { known.insert((table.into(), i), v); } Ok(())
}

/// `{update: [{id, field: value}], was: [{id, field: value}], in, dry_run}`: each record on its own. `was` is what was seen: a value that is another one now stays, and the answer says what it is.
#[derive(Deserialize)] #[serde(deny_unknown_fields)] pub struct Put { update: Vec<Map<String, Value>>, #[serde(default)] was: Vec<Map<String, Value>>, #[serde(default, rename = "in")] within: In, #[serde(default)] dry_run: bool }
async fn put(tx: &mut Tx, table: &str, mut to: To, b: &Put) -> Result<Value> {
    if b.update.is_empty() { return field("update", "Say what to change: [{id, field: value}]"); }
    if b.update.len() > MOST { return field("update", format!("Change at most {MOST} records at once")); }
    let h = holds(tx, table).await?; let page = page(tx, &b.within).await?;
    let only: Option<HashSet<String>> = match &page { Some(Page { only: Some(l), source, .. }) => { let mut out = HashSet::new(); for k in l { let Ok(p) = place(tx, source, k).await else { continue }; if p.table == table { out.insert(p.name); } else if p.table == "tasks" && table.starts_with("board:") { let part = match p.name.as_str() { "assignee" => "people", "due" => "date", n => n }.to_string(); if part == "name" { out.insert(part); } else { let r = boards::roles(tx).await?; if let Some(k) = r.as_array().into_iter().flatten().find(|r| r["board"].as_str() == table.strip_prefix("board:")).and_then(|r| r[&part].as_str()) { out.insert(k.into()); } } } } Some(out) } _ => None };
    let id_of = |m: &Map<String, Value>| m.get("id").and_then(uid); let mut was: HashMap<Uuid, &Map<String, Value>> = HashMap::new(); for m in &b.was { was.insert(id_of(m).ok_or_else(|| Error::Field { field: "was".into(), message: "Each of `was` needs an id".into() })?, m); }
    tx.via = page.map(|p| json!({"type": p.kind, "id": p.id})); let (mut changed, mut left, mut unchanged, mut back, mut then) = (vec![], vec![], 0, vec![], vec![]); let mut seen = HashSet::new();
    for m in &b.update {
        let Some(id) = id_of(m) else { return field("update", "Each change needs the id of its record") }; if !seen.insert(id) { return field("update", "Each record comes once, with all its changes"); }
        let l: Map<String, Value> = m.iter().filter(|(k, _)| *k != "id").map(|(k, v)| (k.clone(), v.clone())).collect(); if l.is_empty() { return field("update", "Say which field to change"); }
        sqlx::query("savepoint one_value").execute(&mut *tx.c).await?; let (who, log, touched) = (tx.who.clone(), tx.log.len(), tx.touched.len());
        match one(tx, &mut to, &h, id, &l, was.get(&id).copied(), only.as_ref()).await {
            Ok(One::Same) => { unchanged += 1; sqlx::query("release savepoint one_value").execute(&mut *tx.c).await?; }
            Ok(One::Other(now)) => { sqlx::query("release savepoint one_value").execute(&mut *tx.c).await?; left.push(json!({"id": id, "code": "changed", "reason": "Somebody changed this in the meantime", "now": now})); }
            Ok(One::Done { old, new }) => {
                sqlx::query("release savepoint one_value").execute(&mut *tx.c).await?; let with = |v: &Map<String, Value>| { let mut m = Map::from_iter([("id".to_string(), json!(id))]); m.extend(v.clone()); Value::Object(m) };
                back.push(with(&old)); then.push(with(&new)); changed.push(json!({"id": id, "was": old, "now": new}));
            }
            Err(e) => { let (status, code, message, at) = e.parts(); if status.is_server_error() { return Err(e); } sqlx::query("rollback to savepoint one_value").execute(&mut *tx.c).await?; tx.who = who; tx.log.truncate(log); tx.touched.truncate(touched); left.push(json!({"id": id, "code": code, "reason": message, "field": at})); }
        }
    }
    Ok(json!({"dry_run": b.dry_run, "changed": changed, "unchanged": unchanged, "left": left, "undo": if back.is_empty() || b.dry_run { Value::Null } else { json!({"update": back, "was": then}) }}))
}
enum One { Same, Other(Map<String, Value>), Done { old: Map<String, Value>, new: Map<String, Value> } }
async fn one(tx: &mut Tx, to: &mut To, h: &Holds, id: Uuid, l: &Map<String, Value>, was: Option<&Map<String, Value>>, only: Option<&HashSet<String>>) -> Result<One> {
    for k in l.keys() { if only.is_some_and(|o| !o.contains(k)) { return Err(Error::Field { field: k.clone(), message: "Whoever made this report keeps this field as it is".into() }); }
    if let Some(m) = why(&tx.who, h, k) { return Err(Error::Field { field: k.clone(), message: m }); } }
    // Held from here on, so nobody changes it between looking and writing.
    let table = match h { Holds::Records(r, _) => r.key, _ => "items" }; sqlx::query(&format!("select 1 from {table} where id = $1 for update")).bind(id).execute(&mut *tx.c).await?;
    let gone = || not_found("Record"); let v = kept(tx, h, &[id]).await?.remove(&id).ok_or_else(gone)?; let now = |v: &Value| l.keys().map(|k| (k.clone(), held(h, v, k))).collect::<Map<_, _>>(); let old = now(&v);
    if let Some(w) = was && old.iter().any(|(k, x)| w.get(k).is_some_and(|w| !same(w, x))) { return Ok(One::Other(old)); }
    to.update(tx, id, written(h, l)).await?; let new = now(&kept(tx, h, &[id]).await?.remove(&id).ok_or_else(gone)?); if old.iter().all(|(k, x)| same(x, &new[k])) { return Ok(One::Same); } Ok(One::Done { old, new })
}
async fn records_h(ctx: Ctx, Path(res): Path<String>, Json(b): Json<Put>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let r = crud::resource(&res)?; crud::may_write(&tx.who, r)?; let v = put(&mut tx, r.key, To::Records(r), &b).await?; end(tx, &b, v).await }
async fn items_h(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Put>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let to = To::board(&mut tx, id).await?; let v = put(&mut tx, &format!("board:{id}"), to, &b).await?; end(tx, &b, v).await }
async fn end(tx: Tx, b: &Put, v: Value) -> Result<Json<Value>> { if b.dry_run { tx.c.rollback().await?; } else { tx.commit().await?; } Ok(Json(v)) }
