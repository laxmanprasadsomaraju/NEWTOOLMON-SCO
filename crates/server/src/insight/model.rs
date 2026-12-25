//! The whole data model as one document: read it, write it, see first what writing it would change, start from a
//! ready-made one, and look back at who changed what. A preview does the work and takes it back, so it can't be wrong
//! about what the real thing does.
#![allow(clippy::possible_missing_else)] // guards read best one per phrase, on one line
use super::{home, links::ancestry, props::{self, s}, sync};
use crate::{boards::{self, column, lookup}, business::util::Body, crud, ctx::{App, Ctx, Tx}, error::{Error, Result, bad, field, not_found}};
use axum::{Json, Router, extract::{Path, Query}, routing::{get, post}};
use keystead_core::{caps::{Access, Module}, registry};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::{collections::HashSet, sync::LazyLock};
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new().route("/model", get(export_h).post(apply_h)).route("/model/preview", post(preview_h)).route("/model/history", get(history_h))
        .route("/model/templates", get(templates_h)).route("/model/templates/{key}", get(template_h))
}

// ───────────── rules on single definitions ─────────────
/// A lookup among custom fields is held to the links that exist.
pub async fn record_field(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    let v = |k: &str| b.get(k).or(old.map(|o| &o[k])).cloned().unwrap_or_default(); if v("type") != "lookup" { return Ok(()); }
    if v("required") == true { return field("required", "A lookup is worked out, so it can't be required"); }
    lookup::check_record(tx, v("resource").as_str().unwrap_or(""), v("key").as_str().unwrap_or(""), v("name").as_str().unwrap_or(""), &v("settings")).await
}
const HEAD: &[(&str, &[&str])] = &[("object_types", &["key", "name", "plural", "description", "icon", "color", "parent_key", "synonyms", "certified"]), ("link_types", &["key", "name", "inverse_name", "from_type", "to_type", "cardinality", "description"]), ("custom_fields", &["resource", "key", "name", "type", "settings", "required"])];
fn head(table: &str, v: &Value) -> Value { let keys = HEAD.iter().find(|h| h.0 == table).map(|h| h.1).unwrap_or_default(); Value::Object(keys.iter().filter(|k| !v[**k].is_null() && v[**k] != json!([])).map(|k| (k.to_string(), v[*k].clone())).collect()) }
/// (key it is filed under, field, what it is called in the history)
fn place<'a>(table: &str, v: &'a Value) -> (&'a str, Option<&'a str>, &'static str) { match table { "object_types" => (s(v, "key"), None, "type"), "link_types" => (s(v, "key"), None, "link"), _ => (s(v, "resource"), Some(s(v, "key")), "record_field") } }

/// After a definition is written: the boards follow, and the history gets its rows.
pub async fn written(tx: &mut Tx, table: &str, id: Uuid, old: Option<&Value>) -> Result<()> {
    let now: Value = sqlx::query_scalar(&format!("select to_jsonb(t) from {table} t where id = $1")).bind(id).fetch_one(&mut *tx.c).await?; let (key, f, what) = place(table, &now); let (key, f) = (key.to_string(), f.map(str::to_string));
    let (a, z) = (old.map(|o| head(table, o)), head(table, &now)); if a.as_ref() != Some(&z) { sync::note(tx, &key, f.as_deref(), &format!("{what}_{}", if a.is_some() { "changed" } else { "added" }), a.as_ref(), Some(&z), json!({})).await?; }
    if table != "object_types" { return Ok(()); }
    let was: Vec<Value> = old.map(|o| sync::list(&o["properties"])).unwrap_or_default().into_iter().map(|p| props::normalize(&p, None).unwrap_or(p)).collect(); let next = sync::list(&now["properties"]);
    if was != next { sync::changed(tx, id, &key, &was, &next, None).await?; }
    // A new parent brings its own fields along.
    if old.is_none_or(|o| o["parent_key"] != now["parent_key"]) { sync::verify(tx, &key).await?; sync::spread(tx, id).await?; }
    Ok(())
}
pub async fn removed(tx: &mut Tx, table: &str, old: &Value) -> Result<()> {
    let (key, f, what) = place(table, old);
    if let Some(f) = f { let l = sync::readers(tx, key, &format!("custom.{f}")).await?; if !l.is_empty() { return Err(Error::Conflict(format!("{} read this field. Change them first.", l.join(", ")))); } }
    sync::note(tx, key, f, &format!("{what}_removed"), Some(&head(table, old)), None, json!({})).await
}

// ───────────── out ─────────────
#[derive(Deserialize, Default)] struct ExportQ { types: Option<String> }
async fn export_h(ctx: Ctx, Query(q): Query<ExportQ>) -> Result<Json<Value>> { ctx.may("exports")?; let mut tx = ctx.tx().await?; Ok(Json(export(&mut tx, q.types.as_deref()).await?)) }
/// The model as a document. With `types`, those types with what they are kinds of and what they link to each other.
pub async fn export(tx: &mut Tx, only: Option<&str>) -> Result<Value> {
    tx.who.need(Module::Ontology, Access::Read)?; let mut pick: Option<HashSet<String>> = None;
    if let Some(l) = only.filter(|l| !l.trim().is_empty()) { let mut set = HashSet::new(); for k in l.split(',').map(str::trim).filter(|k| !k.is_empty()) { let up = ancestry(tx, k).await?; if up.is_empty() { return field("types", format!("There is no type `{k}`")); } set.extend(up); } pick = Some(set); }
    let take = |k: &str| pick.as_ref().is_none_or(|p| p.contains(k));
    let rows: Vec<(Value, bool)> = sqlx::query_as("select to_jsonb(t), exists(select 1 from boards b where b.object_type_id = t.id and b.deleted_at is null) from object_types t where deleted_at is null order by created_at, key").fetch_all(&mut *tx.c).await?;
    let types: Vec<Value> = rows.into_iter().filter(|r| take(s(&r.0, "key"))).map(|(t, board)| { let mut v = json!({}); for k in ["key", "name", "plural", "description", "icon", "color", "synonyms"] { if !t[k].is_null() && t[k] != json!([]) { v[k] = t[k].clone(); } } if t["parent_key"].is_string() { v["parent"] = t["parent_key"].clone(); } if t["certified"] == true { v["certified"] = true.into(); } v["board"] = board.into(); v["fields"] = sync::list(&t["properties"]).into_iter().map(|p| props::normalize(&p, None).unwrap_or(p)).collect(); v }).collect();
    let links: Vec<Value> = sqlx::query_scalar("select jsonb_strip_nulls(jsonb_build_object('key', key, 'name', name, 'inverse_name', inverse_name, 'from', from_type, 'to', to_type, 'cardinality', cardinality, 'description', description)) from link_types where deleted_at is null and not builtin order by key").fetch_all(&mut *tx.c).await?;
    let custom: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('resource', resource, 'key', key, 'name', name, 'type', type, 'settings', settings, 'required', required) from custom_fields where deleted_at is null order by resource, position, key").fetch_all(&mut *tx.c).await?;
    let own = |k: &str| super::ontology::table(k).is_some();
    Ok(json!({"keystead_schema": 1, "types": types, "links": links.into_iter().filter(|l| pick.is_none() || [s(l, "from"), s(l, "to")].iter().all(|k| take(k) || own(k))).collect::<Vec<_>>(),
        "record_fields": custom.into_iter().filter(|f| pick.is_none() || s(&f["settings"], "through").rsplit_once('.').is_some_and(|(t, _)| !own(t) && take(t))).collect::<Vec<_>>()}))
}

// ───────────── in ─────────────
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Ask {
    document: Option<Value>, /** Key of a ready-made model. */ template: Option<String>, /** Single steps, in order. */ #[serde(default)] changes: Vec<Value>,
    /** Also make a board for each type that has none. */ #[serde(default = "yes")] boards: bool, workspace_id: Option<Uuid>, /** Name of the database, a folder, that new tables go into. A ready-made model uses its own name. */ folder: Option<String>, /** A table whose database the new tables join. */ beside: Option<Uuid>, /** Take away fields the document's types don't list. */ #[serde(default)] remove: bool,
}
fn yes() -> bool { true }
async fn apply_h(ctx: Ctx, Json(a): Json<Ask>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let v = apply(&mut tx, a).await?; tx.commit().await?; Ok(Json(v)) }
async fn preview_h(ctx: Ctx, Json(a): Json<Ask>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let v = apply(&mut tx, a).await?; Ok(Json(v)) } // nothing is committed

async fn apply(tx: &mut Tx, a: Ask) -> Result<Value> {
    tx.who.need(Module::Ontology, Access::Write)?;
    let mut run = Run { boards: a.boards, workspace: a.workspace_id, shelf: shelf(tx, &a).await?, remove: a.remove, made: vec![], types: vec![] }; let before: HashSet<String> = HashSet::from_iter(verified(tx).await?);
    if a.document.is_none() && a.template.is_none() && a.changes.is_empty() { return bad("Send a `document`, a `template` or `changes`"); }
    tx.deferred = true;
    if let Some(k) = &a.template { let t = TEMPLATES.iter().find(|t| s(t, "key") == k).ok_or_else(|| not_found("model"))?; run.document(tx, &t["document"], false).await?; }
    if let Some(d) = &a.document { run.document(tx, d, false).await?; }
    for c in &a.changes { run.step(tx, c).await?; }
    tx.deferred = false; let mut keys: Vec<String> = sqlx::query_scalar("select key from object_types where deleted_at is null").fetch_all(&mut *tx.c).await?; keys.retain(|k| before.contains(k) || run.types.contains(k)); sync::verify_all(tx, &keys).await?;
    let changes: Vec<Value> = sqlx::query_scalar(&format!("{HISTORY} where c.batch = txid_current() order by c.created_at, c.id")).fetch_all(&mut *tx.c).await?;
    Ok(json!({"changes": summed(changes), "boards": run.made, "waiting": waiting(tx, &run.types).await?}))
}
/// Types that hold up as they are. One that was broken before must not stop work on another.
async fn verified(tx: &mut Tx) -> Result<Vec<String>> { let mut out = vec![]; let keys: Vec<String> = sqlx::query_scalar("select key from object_types where deleted_at is null").fetch_all(&mut *tx.c).await?; for k in keys { if sync::verify(tx, &k).await.is_ok() { out.push(k); } } Ok(out) }
/// Two passes over one field are one change to whoever reads about it.
fn summed(l: Vec<Value>) -> Vec<Value> {
    let mut out: Vec<Value> = vec![];
    for c in l {
        let kind = |v: &Value| s(v, "action").rsplit_once('_').map(|x| x.0.to_string());
        match out.iter_mut().find(|o| o["type_key"] == c["type_key"] && o["field_key"] == c["field_key"] && kind(o) == kind(&c) && !s(o, "action").ends_with("removed") && s(&c, "action").ends_with("changed")) {
            Some(o) => { o["after"] = c["after"].clone(); for (k, n) in c["effect"].as_object().into_iter().flatten() { let n = n.as_i64().unwrap_or(0); let m = o["effect"][k].as_i64().unwrap_or(0); o["effect"][k] = if k == "boards" { n.max(m) } else { n + m }.into(); } }
            None => out.push(c),
        }
    }
    out
}
/// Fields that have no column yet on a board of their type, because what they need isn't there.
async fn waiting(tx: &mut Tx, types: &[String]) -> Result<Vec<Value>> {
    let mut out = vec![];
    for t in types {
        let on: Vec<Uuid> = sqlx::query_scalar("select b.id from boards b join object_types o on o.id = b.object_type_id where o.key = $1 and o.deleted_at is null and b.deleted_at is null").bind(t).fetch_all(&mut *tx.c).await?; if on.is_empty() { continue; }
        for (_, p) in sync::effective(tx, t).await? { let Some(k) = props::column_key(&p) else { continue }; let n: i64 = sqlx::query_scalar("select count(distinct board_id) from columns where board_id = any($1) and key = $2 and scope = 'item'").bind(&on).bind(k).fetch_one(&mut *tx.c).await?; if n < on.len() as i64 { out.push(json!({"type": t, "field": p["key"], "name": p["name"]})); } }
    }
    Ok(out)
}

/// Where new tables go: a folder there is, or the name of one that is made with the first table.
enum Shelf { Loose, In(Uuid), Named(String) }
async fn shelf(tx: &mut Tx, a: &Ask) -> Result<Shelf> {
    let Some(b) = a.beside else { return Ok(match a.folder.as_deref().map(str::trim).filter(|f| !f.is_empty()).or_else(|| a.template.as_ref().and_then(|k| TEMPLATES.iter().find(|t| s(t, "key") == k)).map(|t| s(t, "name"))) { Some(n) => Shelf::Named(n.into()), None => Shelf::Loose }) };
    boards::structure(tx, b).await?; let (name, w, f): (String, Uuid, Option<Uuid>) = sqlx::query_as("select b.name, b.workspace_id, (select f.id from folders f where f.id = b.folder_id and f.deleted_at is null) from boards b where b.id = $1").bind(b).fetch_one(&mut *tx.c).await?;
    if let Some(f) = f { return Ok(Shelf::In(f)); }
    // A table on its own becomes the first of a database named after it.
    let f = crud::insert(tx, row("folders"), json!({"name": name, "workspace_id": w})).await?["id"].as_str().and_then(|i| i.parse().ok()).unwrap_or_default(); sqlx::query("update boards set folder_id = $2 where id = $1").bind(b).bind(f).execute(&mut *tx.c).await?; Ok(Shelf::In(f))
}
struct Run { boards: bool, workspace: Option<Uuid>, shelf: Shelf, remove: bool, made: Vec<Value>, /** types touched */ types: Vec<String> }
fn row(k: &str) -> &'static registry::Resource { registry::get(k).expect("a registry table") }
async fn find(tx: &mut Tx, key: &str) -> Result<Option<(Uuid, Vec<Value>)>> { Ok(sqlx::query_as::<_, (Uuid, Value)>("select id, properties from object_types where key = $1 and deleted_at is null").bind(key).fetch_optional(&mut *tx.c).await?.map(|(i, p)| (i, sync::list(&p)))) }
fn at(place: &str, e: Error) -> Error { match e { Error::Field { message, .. } => Error::Field { field: place.into(), message: if message.starts_with(place) { message } else { format!("{place}: {message}") } }, e => e } }

impl Run {
    async fn place(&mut self, tx: &mut Tx) -> Result<Map<String, Value>> {
        let mut h = Map::new();
        if let Shelf::Named(n) = &self.shelf {
            let w: Uuid = match self.workspace { Some(w) => w, None => sqlx::query_scalar("select id from workspaces where deleted_at is null and visibility = 'open' order by position, created_at limit 1").fetch_optional(&mut *tx.c).await?.ok_or_else(|| Error::Field { field: "workspace_id".into(), message: "Choose a workspace".into() })? };
            let f: Option<Uuid> = sqlx::query_scalar("select id from folders where workspace_id = $1 and lower(name) = lower($2) and deleted_at is null order by created_at limit 1").bind(w).bind(n).fetch_optional(&mut *tx.c).await?;
            let f = match f { Some(f) => f, None => crud::insert(tx, row("folders"), json!({"name": n, "workspace_id": w})).await?["id"].as_str().and_then(|i| i.parse().ok()).unwrap_or_default() }; self.shelf = Shelf::In(f);
        }
        if let Shelf::In(f) = self.shelf { h.insert("folder_id".into(), json!(f)); self.workspace = sqlx::query_scalar("select workspace_id from folders where id = $1").bind(f).fetch_optional(&mut *tx.c).await?; }
        if let Some(w) = self.workspace { h.insert("workspace_id".into(), json!(w)); } Ok(h)
    }
    /// `patch`: fields are changed key by key; otherwise a field in the document stands as written.
    async fn document(&mut self, tx: &mut Tx, d: &Value, patch: bool) -> Result<()> {
        if !d.is_object() || d["keystead_schema"].as_i64().is_some_and(|v| v != 1) { return field("document", "This isn't a model this version can read"); }
        if let Some(k) = d.as_object().into_iter().flatten().map(|x| x.0).find(|k| !["keystead_schema", "name", "types", "links", "record_fields"].contains(&k.as_str())) { return field("document", format!("`{k}` is not a part of a model. It has types, links and record_fields.")); }
        let types = ordered(&sync::list(&d["types"]))?; let fields = sync::list(&d["record_fields"]);
        // First what stands on its own, then the boards, then links between types and what is worked out across them.
        for t in &types { self.set_type(tx, t, patch, false).await.map_err(|e| at(s(t, "key"), e))?; }
        for f in fields.iter().filter(|f| f["type"] != "lookup") { record(tx, f, patch).await?; }
        for t in &types {
            let key = s(t, "key"); let (id, _) = find(tx, key).await?.expect("just written");
            let has: bool = sqlx::query_scalar("select exists(select 1 from boards where object_type_id = $1 and deleted_at is null)").bind(id).fetch_one(&mut *tx.c).await?;
            if !has && self.boards && t["board"] != false { let h = self.place(tx).await?; let b = home::place(tx, id, h).await?; self.made.push(json!({"id": b["id"], "name": b["name"], "type": key})); }
        }
        // What a step reads may be written by a later one, so those that fail get another turn for as long as others succeed.
        let mut todo: Vec<(bool, &Value)> = types.iter().map(|t| (true, t)).chain(fields.iter().filter(|f| f["type"] == "lookup").map(|f| (false, f))).collect();
        while !todo.is_empty() {
            let (mut again, mut last) = (vec![], None); let n = todo.len();
            for (ty, v) in todo {
                sqlx::query("savepoint step").execute(&mut *tx.c).await?;
                let r = if ty { self.set_type(tx, v, patch, true).await.map_err(|e| at(s(v, "key"), e)) } else { record(tx, v, patch).await };
                match r { Ok(()) => { sqlx::query("release savepoint step").execute(&mut *tx.c).await?; } Err(e @ Error::Field { .. }) => { sqlx::query("rollback to savepoint step").execute(&mut *tx.c).await?; last = Some(e); again.push((ty, v)); } Err(e) => return Err(e) }
            }
            if let (Some(e), true) = (last, again.len() == n) { return Err(e); } todo = again;
        }
        // Columns that waited for another type's may have what they need now.
        for _ in 0..lookup::DEPTH { let was = waiting(tx, &self.types).await?.len(); if was == 0 { break; } for k in self.types.clone() { if let Some((id, _)) = find(tx, &k).await? { sync::spread(tx, id).await?; } } if waiting(tx, &self.types).await?.len() == was { break; } }
        for l in sync::list(&d["links"]) {
            let mut b = json!({}); for (from, to) in [("key", "key"), ("name", "name"), ("inverse_name", "inverse_name"), ("from", "from_type"), ("to", "to_type"), ("cardinality", "cardinality"), ("description", "description")] { if !l[from].is_null() { b[to] = l[from].clone(); } }
            let id: Option<Uuid> = sqlx::query_scalar("select id from link_types where key = $1 and deleted_at is null").bind(s(&l, "key")).fetch_optional(&mut *tx.c).await?;
            match id { Some(i) => crud::update(tx, row("link_types"), i, b).await, None => crud::insert(tx, row("link_types"), b).await }.map_err(|e| at(s(&l, "key"), e))?;
        }
        Ok(())
    }
    async fn set_type(&mut self, tx: &mut Tx, t: &Value, patch: bool, all: bool) -> Result<()> {
        let key = s(t, "key"); let have = find(tx, key).await?; let mut b = json!({});
        // A program that brings tables in leaves it to people to certify them.
        let by_program = tx.who.source == "api";
        for (from, to) in [("key", "key"), ("name", "name"), ("plural", "plural"), ("description", "description"), ("icon", "icon"), ("color", "color"), ("parent", "parent_key"), ("synonyms", "synonyms"), ("certified", "certified")] { if from == "certified" && by_program && t[from] == true { continue; } if t.as_object().is_some_and(|o| o.contains_key(from)) { b[to] = t[from].clone(); } }
        if have.is_none() && s(t, "name").is_empty() { return field(key, "Give this type a name"); }
        if let Some(l) = t.get("fields").filter(|l| !l.is_null()) {
            let Some(given) = l.as_array() else { return field(key, "`fields` must be a list") }; let mut out = have.as_ref().map(|h| h.1.clone()).unwrap_or_default();
            if let Some(x) = given.iter().find(|f| s(f, "key").is_empty()) { return field(key, format!("A field needs a key: {x}")); }
            for f in given {
                let had = out.iter().position(|o| o["key"] == f["key"]); let mut next = f.clone();
                if let (true, Some(i)) = (patch, had) {
                    let retyped = f["type"].is_string() && f["type"] != out[i]["type"]; let mut base = if retyped { json!({"key": out[i]["key"], "name": out[i]["name"], "description": out[i]["description"]}) } else { out[i].clone() };
                    // New labels or new choices: whichever is sent counts.
                    if f["options"].is_array() && f["of"].is_null() && let Some(m) = base.as_object_mut() { m.shift_remove("of"); }
                    for (k, v) in f.as_object().into_iter().flatten() { base[k] = v.clone(); } next = base;
                }
                if s(&next, "type") == "relation" { let l: Vec<Uuid> = boards::model::ids(&next["settings"]["board_ids"]); let l: Vec<Uuid> = sqlx::query_scalar("select id from boards where id = any($1) and deleted_at is null").bind(l).fetch_all(&mut *tx.c).await?; next["settings"]["board_ids"] = json!(l); }
                // Formulas and lookups come in the second round, when what they read is there.
                if !all && props::computed(&next) { continue; }
                match had { Some(i) => out[i] = next, None => out.push(next) }
            }
            if self.remove && all && !patch { out.retain(|o| given.iter().any(|f| f["key"] == o["key"])); }
            // The document's order, with fields it doesn't know at the end.
            if all && !patch { out.sort_by_key(|o| given.iter().position(|f| f["key"] == o["key"]).unwrap_or(usize::MAX)); }
            b["properties"] = out.into();
        }
        match have { Some((id, _)) => crud::update(tx, row("object_types"), id, b).await?, None => crud::insert(tx, row("object_types"), b).await? };
        if !self.types.iter().any(|k| k == key) { self.types.push(key.into()); } Ok(())
    }
    async fn step(&mut self, tx: &mut Tx, c: &Value) -> Result<()> {
        let one = async |tx: &mut Tx, table: &str, col: &str, k: &str| -> Result<Uuid> { sqlx::query_scalar(&format!("select id from {table} where {col} = $1 and deleted_at is null")).bind(k).fetch_optional(&mut *tx.c).await?.ok_or_else(|| Error::Field { field: "changes".into(), message: format!("There is no `{k}`") }) };
        match s(c, "op") {
            "set_type" => self.document(tx, &json!({"types": [c["type"]]}), true).await,
            "set_field" => { let k = s(c, "type").to_string(); if find(tx, &k).await?.is_none() { return field("changes", format!("There is no type `{k}`")); } self.document(tx, &json!({"types": [{"key": k, "board": false, "fields": [c["field"]]}]}), true).await }
            "set_link" => self.document(tx, &json!({"links": [c["link"]]}), true).await,
            "set_record_field" => self.document(tx, &json!({"record_fields": [c["field"]]}), true).await,
            "add_board" => { let k = s(c, "type").to_string(); self.boards = true; self.document(tx, &json!({"types": [{"key": k}]}), true).await }
            "remove_type" => {
                let id = one(tx, "object_types", "key", s(c, "type")).await?;
                // The boards keep their items and columns; they only stop being this type's.
                if c["unbind"] == true { let l: Vec<Uuid> = sqlx::query_scalar("select id from boards where object_type_id = $1 and deleted_at is null").bind(id).fetch_all(&mut *tx.c).await?; for b in l { boards::unbind(tx, b).await?; } }
                self.types.retain(|t| t != s(c, "type")); crud::delete(tx, row("object_types"), id).await
            }
            "remove_field" => {
                let (k, f) = (s(c, "type"), s(c, "field")); let Some((id, l)) = find(tx, k).await? else { return field("changes", format!("There is no type `{k}`")) }; let Some(p) = l.iter().find(|p| s(p, "key") == f).cloned() else { return field("changes", format!("{k} has no field `{f}`")) };
                let left: Vec<&Value> = l.iter().filter(|p| s(p, "key") != f).collect(); crud::update(tx, row("object_types"), id, json!({"properties": left})).await?;
                if c["columns"] == true && let Some(ck) = props::column_key(&p) { let cleared = sync::drop_columns(tx, id, &ck).await?; sqlx::query("update schema_changes set effect = effect || $1 where batch = txid_current() and type_key = $2 and field_key = $3 and action = 'field_removed'").bind(cleared).bind(k).bind(f).execute(&mut *tx.c).await?; }
                if !self.types.iter().any(|t| t == k) { self.types.push(k.into()); } Ok(())
            }
            "remove_link" => { let id = one(tx, "link_types", "key", s(c, "key")).await?; crud::delete(tx, row("link_types"), id).await }
            "remove_record_field" => { let id: Option<Uuid> = sqlx::query_scalar("select id from custom_fields where resource = $1 and key = $2 and deleted_at is null").bind(s(c, "resource")).bind(s(c, "key")).fetch_optional(&mut *tx.c).await?; let Some(id) = id else { return field("changes", "There is no such field") }; crud::delete(tx, row("custom_fields"), id).await }
            // A column that so far exists on one board becomes part of the type, and with it of the type's other boards.
            "adopt_column" => { let id = c["column_id"].as_str().and_then(|i| i.parse().ok()).ok_or_else(|| Error::Field { field: "changes".into(), message: "Which column? Send `column_id`.".into() })?; let v = column::one(tx, id).await?; let b = v["board_id"].as_str().and_then(|b| b.parse().ok()).unwrap_or_default(); boards::structure(tx, b).await?; sync::column_added(tx, b, id).await }
            o => field("changes", format!("Unknown step `{o}`. Use set_type, set_field, set_link, set_record_field, add_board, adopt_column, remove_type, remove_field, remove_link or remove_record_field.")),
        }
    }
}
async fn record(tx: &mut Tx, f: &Value, patch: bool) -> Result<()> {
    let id: Option<Uuid> = sqlx::query_scalar("select id from custom_fields where resource = $1 and key = $2 and deleted_at is null").bind(s(f, "resource")).bind(s(f, "key")).fetch_optional(&mut *tx.c).await?;
    let mut b = head("custom_fields", f); if !patch && b["settings"].is_null() { b["settings"] = json!({}); }
    match id { Some(i) => crud::update(tx, row("custom_fields"), i, b).await, None => crud::insert(tx, row("custom_fields"), b).await }.map_err(|e| at(&format!("{}.{}", s(f, "resource"), s(f, "key")), e))?; Ok(())
}
/// Parents before their kinds.
fn ordered(l: &[Value]) -> Result<Vec<Value>> {
    if l.len() > 200 { return field("document", "A model can have at most 200 types at a time"); } let (mut out, mut todo): (Vec<Value>, Vec<Value>) = (vec![], l.to_vec());
    let mut seen = HashSet::new(); for t in l { if s(t, "key").is_empty() { return field("document", "Every type needs a key"); } if !seen.insert(s(t, "key")) { return field("document", format!("`{}` is in the document twice", s(t, "key"))); } }
    while !todo.is_empty() { let (ready, wait): (Vec<Value>, Vec<Value>) = todo.iter().cloned().partition(|t| !todo.iter().any(|p| t["parent"].is_string() && p["key"] == t["parent"])); if ready.is_empty() { return field("document", "A type can't be its own parent"); } out.extend(ready); todo = wait; } Ok(out)
}

// ───────────── ready-made models ─────────────
static TEMPLATES: LazyLock<Vec<Value>> = LazyLock::new(|| serde_json::from_str(include_str!("models.json")).expect("the models we ship are valid JSON"));
#[derive(Deserialize)] struct TemplateQ { q: Option<String> }
async fn templates_h(ctx: Ctx, Query(q): Query<TemplateQ>) -> Result<Json<Value>> {
    ctx.who.need(Module::Ontology, Access::Read)?; let words: Vec<String> = q.q.unwrap_or_default().to_lowercase().split_whitespace().map(Into::into).collect();
    let l: Vec<Value> = TEMPLATES.iter().filter(|t| { let all = json!([t["name"], t["description"], t["words"], t["document"]["types"].as_array().into_iter().flatten().map(|x| x["name"].clone()).collect::<Vec<_>>()]).to_string().to_lowercase(); words.iter().all(|w| all.contains(w)) })
        .map(|t| json!({"key": t["key"], "name": t["name"], "description": t["description"], "category": t["category"], "icon": t["icon"], "types": t["document"]["types"].as_array().into_iter().flatten().map(|x| json!({"key": x["key"], "name": x["name"], "fields": x["fields"].as_array().map_or(0, Vec::len)})).collect::<Vec<_>>()})).collect();
    Ok(Json(json!({"total": l.len(), "data": l})))
}
async fn template_h(ctx: Ctx, Path(key): Path<String>) -> Result<Json<Value>> { ctx.who.need(Module::Ontology, Access::Read)?; TEMPLATES.iter().find(|t| s(t, "key") == key).cloned().map(Json).ok_or_else(|| not_found("model")) }

// ───────────── looking back ─────────────
const HISTORY: &str = "select jsonb_build_object('id', c.id, 'batch', c.batch::text, 'type_key', c.type_key, 'type_name', (select o.name from object_types o where o.key = c.type_key order by o.deleted_at desc nulls first limit 1), 'field_key', c.field_key, 'action', c.action, 'before', c.before, 'after', c.after, 'effect', c.effect, 'source', c.source, 'created_at', c.created_at, 'created_by', c.created_by, 'by', (select u.name from users u where u.id = c.created_by)) from schema_changes c";
#[derive(Deserialize)] struct HistoryQ { r#type: Option<String>, field: Option<String>, limit: Option<i64>, offset: Option<i64> }
async fn history_h(ctx: Ctx, Query(q): Query<HistoryQ>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Ontology, Access::Read)?; let (l, o) = (q.limit.unwrap_or(50).clamp(1, 500), q.offset.unwrap_or(0).max(0));
    let data: Vec<Value> = sqlx::query_scalar(&format!("{HISTORY} where ($1::text is null or c.type_key = $1) and ($2::text is null or c.field_key = $2) order by c.created_at desc, c.batch desc, c.id limit $3 offset $4")).bind(&q.r#type).bind(&q.field).bind(l).bind(o).fetch_all(&mut *tx.c).await?;
    let total: i64 = sqlx::query_scalar("select count(*) from schema_changes c where ($1::text is null or c.type_key = $1) and ($2::text is null or c.field_key = $2)").bind(&q.r#type).bind(&q.field).fetch_one(&mut *tx.c).await?;
    Ok(Json(json!({"total": total, "data": data})))
}
