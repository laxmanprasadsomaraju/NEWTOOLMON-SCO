//! `POST /import/bundle`: the format for writing your own importer. One request, one transaction, any record order.
use crate::boards;
use super::{ext, run::{same, uuid_of}, twins::{self, Existing, Verdict}, values::{self, People, text}};
use crate::{crud, ctx::{Ctx, Tx, Who}, duplicates, error::{Error, Result, bad, field}};
use axum::Json;
use keystead_core::{caps::{Access, Module}, infer::slug, registry::{self, Kind, Resource}};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use uuid::Uuid;

const MAX_RECORDS: usize = 5000;

#[derive(Deserialize)]
pub struct Bundle { source: String, records: Vec<Record>, /// Check everything, keep nothing.
    #[serde(default)] dry_run: bool,
    /// What to do with companies, contacts, products, deals and projects that are already here under another id.
    #[serde(default)] existing: Existing }
#[derive(Deserialize, Clone)]
pub struct Record { #[serde(rename = "type")] ty: String, external_id: Value, #[serde(default)] data: Map<String, Value>, #[serde(default)] refs: BTreeMap<String, Value>,
    /// Settles it for this record: `create`, `skip` or the id of the record it is.
    #[serde(default, rename = "match")] is: Option<String> }
/// Records the bundle wrote so far, and those a person should look at.
#[derive(Default)] struct Twins { existing: Existing, written: HashSet<Uuid>, unsure: Vec<Value>, rules: HashMap<&'static str, duplicates::Rules> }
#[derive(Clone, Copy, PartialEq)] enum Did { Created, Updated, Same, Left }
struct Failure { error: Error, /// Set when a linked record isn't there yet, so trying again later may work.
    waiting: bool }
impl<E: Into<Error>> From<E> for Failure { fn from(e: E) -> Self { Failure { error: e.into(), waiting: false } } }
type Outcome<T> = std::result::Result<T, Failure>;

pub async fn bundle_h(ctx: Ctx, Json(b): Json<Bundle>) -> Result<Json<Value>> {
    let source = b.source.trim().to_string();
    if source.is_empty() || source.len() > 100 { return field("source", "Name the system these records come from"); }
    if b.records.len() > MAX_RECORDS { return bad(format!("A bundle can have at most {MAX_RECORDS} records. Send several: links to records from earlier bundles work.")); }
    let mut tx = Tx::begin(&ctx.app.pool, Who { source: "import", ..ctx.who.clone() }).await?;
    let people = People::load(&mut tx).await?;
    let (mut ids, mut counts, mut errors) = (vec![Value::Null; b.records.len()], [0usize; 4], vec![]);
    // Linked records first. What still waits after that links in a circle or to nothing: write it without the
    // missing links where those are optional, then set them once everything exists.
    let mut twins = Twins { existing: b.existing, ..Default::default() };
    let mut todo = order(&b.records);
    let mut force = false; let mut patch: Vec<usize> = vec![];
    while !todo.is_empty() {
        let before = todo.len(); let mut rest = vec![];
        for i in todo {
            let r = &b.records[i]; sqlx::query("savepoint record").execute(&mut *tx.c).await?;
            match write(&mut tx, &source, &people, r, force, &mut twins).await {
                Ok((id, did, missing)) => { sqlx::query("release savepoint record").execute(&mut *tx.c).await?; if did == Did::Left { if let Some(u) = twins.unsure.last_mut().filter(|u| u["index"].is_null()) { u["index"] = i.into(); } counts[3] += 1; continue; }
                    if let Some(u) = twins.unsure.last_mut().filter(|u| u["index"].is_null()) { u["index"] = i.into(); }
                    twins.written.insert(id); ids[i] = json!({"type": r.ty, "external_id": r.external_id, "id": id}); counts[did as usize] += 1; if missing { patch.push(i); } }
                Err(f) => { sqlx::query("rollback to savepoint record").execute(&mut *tx.c).await?; if f.waiting { rest.push(i); } else { errors.push(problem(i, r, &f.error)); } }
            }
        }
        if rest.len() == before && force { for i in rest { if let Err(f) = write(&mut tx, &source, &people, &b.records[i], true, &mut twins).await { errors.push(problem(i, &b.records[i], &f.error)); } } break; }
        force = true; todo = rest;
    }
    for i in patch {
        let r = &b.records[i]; sqlx::query("savepoint record").execute(&mut *tx.c).await?;
        match write(&mut tx, &source, &people, r, false, &mut twins).await { Ok(_) => { sqlx::query("release savepoint record").execute(&mut *tx.c).await?; } Err(f) => { sqlx::query("rollback to savepoint record").execute(&mut *tx.c).await?; let mut p = problem(i, r, &f.error); p["severity"] = "warning".into(); errors.push(p); } }
    }
    if b.dry_run { tx.c.rollback().await?; for i in &mut ids { if let Some(m) = i.as_object_mut() { m.remove("id"); } }
        // Neither can a candidate be one that this trial made and dropped again.
        for u in &mut twins.unsure { if let Some(c) = u["candidates"].as_array_mut() { for c in c.iter_mut() { if c["id"].as_str().and_then(|i| i.parse().ok()).is_some_and(|i: Uuid| twins.written.contains(&i)) { c["id"] = Value::Null; } } } }
    } else { tx.commit().await?; }
    errors.sort_by_key(|e| e["index"].as_u64());
    let failed = errors.iter().filter(|e| e["severity"] == "error").count();
    Ok(Json(json!({"created": counts[0], "updated": counts[1], "unchanged": counts[2], "left_out": counts[3], "unsure": twins.unsure, "failed": failed, "errors": errors, "ids": ids.into_iter().filter(|v| !v.is_null()).collect::<Vec<_>>(), "dry_run": b.dry_run})))
}
/// Indexes with every record after the ones it links to, as far as circles allow.
fn order(rs: &[Record]) -> Vec<usize> {
    let at: HashMap<(String, String), usize> = rs.iter().enumerate().map(|(i, r)| ((canonical(&r.ty), text(&r.external_id)), i)).collect();
    let needs: Vec<Vec<usize>> = rs.iter().map(|r| r.refs.values().flat_map(|v| match v { Value::Array(a) => a.iter().collect(), v => vec![v] }).filter_map(|v| at.get(&(canonical(&text(&v["type"])), text(&v["external_id"]))).copied()).collect()).collect();
    let (mut out, mut seen) = (vec![], vec![false; rs.len()]);
    for start in 0..rs.len() {
        // Depth first with our own stack: a chain of 5000 parents would overflow the real one.
        if std::mem::replace(&mut seen[start], true) { continue; } let mut stack = vec![(start, 0)];
        while let Some((i, k)) = stack.pop() { match needs[i].get(k) { Some(&n) => { stack.push((i, k + 1)); if !std::mem::replace(&mut seen[n], true) { stack.push((n, 0)); } } None => out.push(i) } }
    }
    out
}
fn problem(i: usize, r: &Record, e: &Error) -> Value { let (st, _, m, f) = e.parts(); if st.is_server_error() { tracing::error!(error = ?e, "bundle record failed"); } json!({"index": i, "type": r.ty, "external_id": r.external_id, "field": f, "message": m, "severity": "error"}) }

/// Follows a ref `{type, external_id}`. `Err(waiting)` if it isn't there, unless `force`, which leaves it out.
async fn follow(tx: &mut Tx, source: &str, name: &str, v: &Value, to: Option<&str>) -> Outcome<Uuid> {
    let (ty, id) = (text(&v["type"]), text(&v["external_id"]));
    let Some(table) = ext::table(&ty) else { return Err(Error::Field { field: name.into(), message: format!("Unknown type `{ty}` in refs") }.into()) };
    if to.is_some_and(|t| t != table) { return Err(Error::Field { field: name.into(), message: format!("`{name}` can't link to a {ty}") }.into()); }
    // The same record may have been written under its singular or plural type name.
    let ty = canonical(&ty);
    ext::get(tx, source, &ty, &id).await?.ok_or_else(|| Failure { error: Error::Field { field: name.into(), message: format!("No {ty} with external id “{id}” in this bundle or an earlier one") }, waiting: true })
}
fn canonical(ty: &str) -> String { registry::REGISTRY.iter().find(|r| r.key == ty).map(|r| r.singular.to_string()).unwrap_or_else(|| match ty { "items" => "item", "boards" => "board", "groups" => "group", "columns" => "column", "comments" | "update" => "comment", o => o }.to_string()) }

async fn write(tx: &mut Tx, source: &str, people: &People, r: &Record, force: bool, twins: &mut Twins) -> Outcome<(Uuid, Did, bool)> {
    let ext_id = text(&r.external_id); if ext_id.is_empty() || ext_id.len() > 500 { return Err(Error::Field { field: "external_id".into(), message: "Give the record's id in the other system".into() }.into()); }
    let ty = canonical(&r.ty); let mut missing = false; let mut refs: Map<String, Value> = Map::new(); let mut cell_refs: Map<String, Value> = Map::new();
    let resource = registry::REGISTRY.iter().find(|x| x.singular == ty);
    if resource.is_none() && !matches!(ty.as_str(), "board" | "group" | "column" | "item" | "comment") { return Err(Error::Field { field: "type".into(), message: format!("Unknown record type `{}`", r.ty) }.into()); }
    for (name, v) in &r.refs {
        let to = match (resource, name.as_str()) { (Some(x), n) => match x.field(n).map(|f| &f.kind) { Some(Kind::Ref(t)) => Some(*t), Some(Kind::Uuid) => None, _ => return Err(Error::Field { field: n.into(), message: format!("`{n}` isn't a link field of {}", x.label.to_lowercase()) }.into()) },
            (None, "board_id") => Some("boards"), (None, "group_id") => Some("groups"), (None, "parent_id") if ty == "comment" => Some("updates"), (None, "parent_id") => Some("items"), (None, "workspace_id") => Some("workspaces"), _ => None };
        let list: Vec<&Value> = match v { Value::Array(a) => a.iter().collect(), v => vec![v] }; let mut ids = vec![];
        // An item without its board, or a subitem without its parent, would be something else entirely.
        let optional = resource.map_or(name == "group_id" || name.starts_with("cells."), |x| x.field(name).is_some_and(|f| !f.required));
        for x in list { match follow(tx, source, name, x, to).await { Ok(id) => ids.push(id), Err(f) if f.waiting && force && optional => missing = true, Err(f) => return Err(f) } }
        if ids.is_empty() { continue; }
        if let Some(c) = name.strip_prefix("cells.") { cell_refs.insert(c.into(), json!(ids)); } else { refs.insert(name.clone(), json!(ids[0])); }
    }
    let old = ext::get(tx, source, &ty, &ext_id).await?;
    let alias = old.is_some() && ext::alias(tx, source, &ty, &ext_id).await?;
    let mut twin = false;
    let (id, did) = match (resource, ty.as_str()) {
        (Some(x), _) => { let (id, did, t) = record(tx, people, x, r, refs, old, alias, twins).await?; twin = t; (id, did) },
        (_, "board") => match old { Some(id) => (id, Did::Same), None => {
            let mut b = Value::Object(r.data.clone()); for (k, v) in refs { b[k] = v; } b["template"] = "blank".into();
            if b["workspace_id"].is_null() { b["workspace_id"] = json!(sqlx::query_scalar::<_, Uuid>("select id from workspaces where deleted_at is null and (visibility = 'open' or created_by = cur_user()) order by position, created_at limit 1").fetch_optional(&mut *tx.c).await?); }
            (uuid_of(&boards::create_board(tx, b).await?)?, Did::Created) } },
        (_, "group" | "column") => match old { Some(id) => (id, Did::Same), None => {
            let board = the(&refs, &r.data, "board_id")?; let mut b = Value::Object(r.data.clone());
            let v = if ty == "group" { boards::create_group(tx, board, b).await? } else {
                // Options may be plain labels; ours need ids.
                if let Some(o) = b["settings"]["options"].as_array_mut() { for (i, o) in o.iter_mut().enumerate() { let mut x = if o.is_object() { o.clone() } else { json!({"label": text(o)}) }; if x["id"].is_null() { x["id"] = Uuid::new_v4().simple().to_string()[..8].into(); }
                if x["color"].is_null() { x["color"] = "#8b8d98".into(); } x["position"] = i.into(); *o = x; } }
                boards::create_column(tx, board, b).await? };
            (uuid_of(&v)?, Did::Created) } },
        (_, "comment") => match old { Some(id) => (id, Did::Same), None => comment(tx, people, r, &refs).await? },
        _ => item(tx, people, r, refs, cell_refs, old).await?,
    };
    if did == Did::Left { return Ok((id, did, false)); }
    if old != Some(id) && twin { ext::put_alias(tx, source, &ty, &ext_id, &ty, id).await?; } else if old != Some(id) { ext::put(tx, source, &ty, &ext_id, &ty, id, None).await?; }
    Ok((id, did, missing))
}
/// A parent named in `refs`, or given directly by our id in `data`.
fn the(refs: &Map<String, Value>, data: &Map<String, Value>, k: &str) -> Outcome<Uuid> { refs.get(k).or_else(|| data.get(k)).and_then(Value::as_str).and_then(|s| s.parse().ok()).ok_or_else(|| Error::Field { field: k.into(), message: format!("Say which one in refs.{k}") }.into()) }

/// Adds the definition of a custom field the bundle uses for the first time. People who may not add fields get the usual error on writing it.
async fn define(tx: &mut Tx, x: &Resource, key: &str, v: &Value) -> Outcome<()> {
    if v.is_null() || !tx.who.can(Module::Admin, Access::Write) { return Ok(()); }
    let known: bool = sqlx::query_scalar("select exists (select 1 from custom_fields where resource = $1 and key = $2 and deleted_at is null)").bind(x.key).bind(key).fetch_one(&mut *tx.c).await?;
    if known { return Ok(()); }
    let ty = match v { Value::Number(_) => "number", Value::Bool(_) => "checkbox", _ => "text" };
    let mut name = key.replace('_', " "); if let Some(c) = name.get(..1) { let c = c.to_uppercase(); name.replace_range(..1, &c); }
    crud::insert(tx, crud::resource("custom_fields")?, json!({"resource": x.key, "key": key, "name": name, "type": ty, "settings": {}})).await?;
    Ok(())
}

/// Returns the record, what was done, and whether this is only another id for one the bundle already wrote.
#[allow(clippy::too_many_arguments)]
async fn record(tx: &mut Tx, people: &People, x: &'static Resource, r: &Record, refs: Map<String, Value>, mut old: Option<Uuid>, mut alias: bool, twins: &mut Twins) -> Outcome<(Uuid, Did, bool)> {
    let mut body = r.data.clone(); body.extend(refs);
    // People are given by email.
    for (k, v) in body.iter_mut() { if x.field(k).is_some_and(|f| f.kind == Kind::Ref("users")) && let Some(e) = v.as_str().filter(|s| s.contains('@')) { *v = json!(people.find(e).ok_or_else(|| Error::Field { field: k.clone(), message: format!("{e} isn't a member of this organisation") })?); } }
    if let Some(m) = body.get("custom").and_then(Value::as_object) { for (k, v) in m.clone() { define(tx, x, &k, &v).await?; } }
    if old.is_none() && let Some(m) = &r.is {
        match m.as_str() { "create" => {} "skip" => return Ok((Uuid::nil(), Did::Left, false)), id => old = Some(id.parse().map_err(|_| Error::Field { field: "match".into(), message: "Say create, skip or the id of a record".into() })?) }
        alias = old.is_some_and(|i| twins.written.contains(&i));
    } else if old.is_none() && duplicates::covers(x.key) && twins.existing != Existing::Create {
        if !twins.rules.contains_key(x.key) { let rs = duplicates::rules(tx, x).await?; twins.rules.insert(x.key, rs); }
        let rs = &twins.rules[x.key];
        if rs.enabled {
            let f = duplicates::facts(tx, x, rs, &body).await?; let hits = duplicates::like(tx, x, rs, &f, None).await?; let hits = twins::visible(tx, x, hits).await?; let ask = twins.existing == Existing::Ask;
            let near = match twins::verdict(hits) { Verdict::New => vec![], Verdict::One(h) if !ask => { old = Some(h.id); alias = twins.written.contains(&h.id); vec![] } Verdict::One(h) => vec![h], Verdict::Unsure(h) => h };
            if !near.is_empty() {
                let mut c = vec![]; for h in near.iter().take(5) { c.extend(duplicates::brief(tx, x, h).await?); }
                twins.unsure.push(json!({"index": null, "type": r.ty, "external_id": r.external_id, "written": !ask, "candidates": c}));
                if ask { return Ok((Uuid::nil(), Did::Left, false)); }
            }
        }
    }
    match old {
        Some(id) if twins.existing == Existing::Skip && duplicates::covers(x.key) && !twins.written.contains(&id) => Ok((id, Did::Same, alias)),
        Some(id) => {
            let o = crud::fetch(tx, x, id).await?; body.retain(|k, v| if k == "custom" { v.as_object().is_some_and(|m| m.iter().any(|(k, v)| !same(&o["custom"][k.as_str()], v))) } else { !same(&o[k.as_str()], v) });
            if alias { let empty = duplicates::merge::blank; body.retain(|k, _| k == "custom" || empty(&o[k.as_str()])); if let Some(c) = body.get_mut("custom").and_then(Value::as_object_mut) { c.retain(|k, _| empty(&o["custom"][k.as_str()])); if c.is_empty() { body.remove("custom"); } } }
            if body.is_empty() { return Ok((id, Did::Same, alias)); } crud::update(tx, x, id, body.into()).await?; Ok((id, Did::Updated, alias))
        }
        None => {
            if x.key == "documents" && !body.contains_key("currency") { let c: String = sqlx::query_scalar("select base_currency from orgs where id = cur_org()").fetch_one(&mut *tx.c).await?; body.insert("currency".into(), c.into()); }
            Ok((uuid_of(&crud::insert(tx, x, body.into()).await?)?, Did::Created, false))
        }
    }
}

async fn item(tx: &mut Tx, people: &People, r: &Record, refs: Map<String, Value>, cell_refs: Map<String, Value>, old: Option<Uuid>) -> Outcome<(Uuid, Did)> {
    let was: Option<Value> = match old { Some(id) => sqlx::query_scalar("select to_jsonb(i) from items i where id = $1").bind(id).fetch_optional(&mut *tx.c).await?, None => None };
    let board = match &was { Some(o) => o["board_id"].as_str().and_then(|s| s.parse().ok()).unwrap_or_default(), None => the(&refs, &r.data, "board_id")? };
    let sub = was.as_ref().map_or(refs.contains_key("parent_id"), |o| !o["parent_id"].is_null());
    let cols: Vec<(String, String, String, Value)> = sqlx::query_as("select key, name, type, settings from columns where board_id = $1 and scope = $2 and deleted_at is null and board_access(board_id) <> 'none'").bind(board).bind(if sub { "subitem" } else { "item" }).fetch_all(&mut *tx.c).await?;
    let mut cells = Map::new(); let given = r.data.get("cells").and_then(Value::as_object).cloned().unwrap_or_default();
    for (name, v, linked) in given.iter().map(|(k, v)| (k, v, false)).chain(cell_refs.iter().map(|(k, v)| (k, v, true))) {
        let wrong = |m: String| Error::Field { field: name.clone(), message: m };
        let Some((key, _, ty, set)) = cols.iter().find(|c| c.0 == *name).or_else(|| cols.iter().find(|c| slug(&c.1) == slug(name))) else { return Err(wrong(format!("This board has no {}column “{name}”", if sub { "subitem " } else { "" })).into()) };
        if v.is_null() { cells.insert(key.clone(), Value::Null); continue; }
        let cell = match ty.as_str() {
            "dependency" if linked => json!(v.as_array().into_iter().flatten().map(|i| json!({"id": i, "type": "FS", "lag": 0})).collect::<Vec<_>>()),
            "relation" | "record" | "dependency" => v.clone(),
            "status" | "dropdown" | "tags" => {
                let many = ty == "tags" || set["multiple"] == true; let mut out = vec![];
                for l in values::labels(v, many) { let l = text(&l["label"]); let o = set["options"].as_array().into_iter().flatten().find(|o| o["id"] == l.as_str() || text(&o["label"]).eq_ignore_ascii_case(&l)).ok_or_else(|| wrong(format!("“{l}” isn't an option of this column")))?; out.push(o["id"].clone()); }
                if many { json!(out) } else { out.into_iter().next().unwrap_or_default() }
            }
            "people" => { let mut out = vec![]; for (n, id) in people.read(v) { let id = id.ok_or_else(|| wrong(format!("“{n}” isn't a member of this organisation")))?; out.push(json!({"id": id, "kind": "user"})); } json!(out) }
            t => values::cell(t, v, Default::default()).map_err(wrong)?,
        };
        cells.insert(key.clone(), cell);
    }
    let desc = r.data.get("description").filter(|d| !d.is_null()).map(|d| d.as_str().map_or(d.clone(), values::rich));
    if let (Some(id), Some(o)) = (old, was) {
        let mut patch = Map::new();
        if let Some(n) = r.data.get("name").filter(|n| o["name"] != **n) { patch.insert("name".into(), n.clone()); }
        if let Some(g) = refs.get("group_id").filter(|g| o["group_id"] != **g) { patch.insert("group_id".into(), g.clone()); }
        cells.retain(|k, v| !same(&o["cells"][k.as_str()], v)); if !cells.is_empty() { patch.insert("cells".into(), cells.into()); }
        if let Some(d) = desc.filter(|d| o["description"] != *d) { patch.insert("description".into(), d); }
        if patch.is_empty() { return Ok((id, Did::Same)); } boards::items::update(tx, id, patch.into()).await?; return Ok((id, Did::Updated));
    }
    cells.retain(|_, v| !v.is_null());
    let mut b = json!({"name": r.data.get("name"), "cells": cells}); for k in ["group_id", "parent_id"] { if let Some(v) = refs.get(k).or_else(|| r.data.get(k)) { b[k] = v.clone(); } }
    if !sub && b["group_id"].is_null() { b["group_id"] = json!(sqlx::query_scalar::<_, Uuid>("select id from groups where board_id = $1 and deleted_at is null order by position limit 1").bind(board).fetch_optional(&mut *tx.c).await?); }
    let id = uuid_of(&boards::items::create(tx, board, b).await?)?;
    if let Some(d) = desc { boards::items::update(tx, id, json!({"description": d})).await?; }
    Ok((id, Did::Created))
}

/// `refs.on` says what the comment is about; `author` is an email, `created_at` RFC 3339.
async fn comment(tx: &mut Tx, people: &People, r: &Record, refs: &Map<String, Value>) -> Outcome<(Uuid, Did)> {
    let on = the(refs, &r.data, "on")?; let table = r.refs.get("on").and_then(|v| ext::table(&text(&v["type"]))).unwrap_or("items");
    let kind = if table == "items" { if !crud::check_ref(tx, "items", on).await? { return Err(crate::error::not_found("Item").into()); } "item" } else { let x = crud::resource(table)?; crud::fetch(tx, x, on).await?; x.singular };
    let body = text(r.data.get("text").unwrap_or(&Value::Null)); if body.is_empty() { return Err(Error::Field { field: "text".into(), message: "The comment has no text".into() }.into()); }
    let raw = r.data["text"].as_str().map(str::trim).unwrap_or(&body).to_string(); let author = r.data.get("author").map(text).unwrap_or_default(); let by = people.find(&author);
    let raw = if by.is_none() && !author.is_empty() { format!("{author} wrote:\n{raw}") } else { raw };
    let at = match r.data.get("created_at").and_then(Value::as_str) { Some(s) => Some(chrono::DateTime::parse_from_rfc3339(s).map_err(|_| Error::Field { field: "created_at".into(), message: "Use an ISO 8601 date-time".into() })?.to_utc()), None => None };
    let id = sqlx::query_scalar("insert into updates (object_type, object_id, parent_id, body, body_text, created_by, created_at) values ($1,$2,$3,$4,$5,coalesce($6,cur_user()),coalesce($7,now())) returning id")
        .bind(kind).bind(on).bind(refs.get("parent_id").and_then(Value::as_str).and_then(|s| s.parse::<Uuid>().ok())).bind(values::rich(&raw)).bind(&raw).bind(by).bind(at).fetch_one(&mut *tx.c).await?;
    Ok((id, Did::Created))
}
