//! The graph people and agents look at: records, and what really connects them. Every edge is a reference, a link, a cell, an
//! attachment or a mention that exists, and names the record and field it comes from. A far end the caller may not open is
//! dropped before anything is counted, so neither a name nor a number gives it away.
use super::{fields::{VISIBLE, humanise}, graph::{Kind, resolve, visible}, ontology::{SPECIAL_REFS, readable, singular, table}};
use crate::{boards::{model::sees, query::like}, crud, ctx::{App, Ctx, Tx}, error::{Result, bad, field, not_found}, platform::richtext};
use axum::{Json, Router, extract::{Path, Query}, routing::get};
use chrono::{DateTime, Utc};
use keystead_core::{caps::{Access, Module}, registry::{self, Kind as F, REGISTRY, SPECIAL}};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::QueryBuilder;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/graph", get(start_h)).route("/graph/search", get(search_h)).route("/graph/path", get(path_h)).route("/graph/{type}/{id}", get(around_h)) }

/// What is shown unless other kinds are asked for, most telling first. The rest is set-up (rates, stages, tax codes) that ties everything to everything.
const MAIN: &[&str] = &["companies", "projects", "deals", "contacts", "agreements", "documents", "boards", "items", "users", "docs", "activities", "goals", "retainers", "rooms", "obligations", "key_results", "project_phases", "risks", "files", "payments", "expenses", "bookings", "time_entries", "teams", "sprints", "dashboards", "products"];
/// Rows that only say that two records belong together: shown as one edge. (table, one end, other end, target, name)
const JOINS: &[(&str, &str, &str, &str, &str, &str)] = &[
    ("project_members", "project_id", "projects", "user_id", "users", "On the project"), ("agreement_recipients", "agreement_id", "agreements", "contact_id", "contacts", "Recipient"),
    ("agreement_recipients", "agreement_id", "agreements", "user_id", "users", "Recipient"), ("document_lines", "document_id", "documents", "product_id", "products", "Line for"),
];
const NEVER: &[&str] = &["favorites", "links", "custom_fields"];
const LIMIT: usize = 60;
const MOST: usize = 500;

type Key = (&'static str, Uuid);
#[derive(Clone)] struct Node { kind: String, title: String }
#[derive(Clone)] struct Hit { near: Key, from: Key, to: Key, key: String, name: String, src: (String, Uuid, String), total: Option<i64>, rank: i64 }
impl Hit { fn far(&self) -> Key { if self.near == self.from { self.to } else { self.from } } fn json(&self) -> Value { json!({"from": self.from.1, "to": self.to.1, "key": self.key, "name": self.name, "source": {"type": self.src.0, "id": self.src.1, "field": self.src.2}}) } }

/// Which kinds the answer may hold. Items on a board bound to an object type answer to that type's key and to `item`.
struct Want { tables: HashSet<&'static str>, custom: Option<Vec<String>>, asked: Option<Vec<String>> }
impl Want {
    async fn read(tx: &mut Tx, kinds: Option<&str>) -> Result<Want> {
        // Each record in it is weighed by itself. That the picture as a whole can be kept from somebody is this one right.
        tx.who.need(Module::Ontology, Access::Read)?;
        let given: Vec<&str> = kinds.unwrap_or("").split(',').map(str::trim).filter(|k| !k.is_empty()).collect();
        if given.is_empty() { return Ok(Want { tables: MAIN.iter().copied().collect(), custom: None, asked: None }); }
        if given == ["all"] { return Ok(Want { tables: REGISTRY.iter().map(|r| r.key).chain(SPECIAL.iter().map(|s| s.0)).filter(|k| !NEVER.contains(k)).collect(), custom: None, asked: Some(vec!["all".into()]) }); }
        let (mut tables, mut custom, mut all, mut asked) = (HashSet::new(), vec![], false, vec![]);
        for k in given {
            let k = match k { "client" | "clients" => "company", "person" | "people" => "user", "meeting" | "meetings" => "activity", "time" => "time_entry", "quote" | "invoice" => "document", k => k };
            match resolve(tx, k).await? { Some(Kind::Table(t)) => { all |= t == "items"; tables.insert(t); asked.push(singular(t).to_string()); } Some(Kind::Custom(_)) => { tables.insert("items"); custom.push(k.to_string()); asked.push(k.into()); } None => return field("kinds", format!("`{k}` is not a kind of record. GET /ontology lists them")) }
        }
        Ok(Want { tables, custom: (!all && !custom.is_empty()).then_some(custom), asked: Some(asked) })
    }
    fn node(&self, t: &str, kind: &str) -> bool { self.tables.contains(t) && (t != "items" || self.custom.as_ref().is_none_or(|c| c.iter().any(|x| x == kind))) }
}

/// The reference columns of a table that the caller may see: (column, target, holds several).
fn refs(tx: &Tx, t: &str) -> Vec<(&'static str, &'static str, bool)> {
    if let Some(r) = registry::get(t) { return r.fields.iter().filter(|f| !crud::hides(&tx.who, r, f.name)).filter_map(|f| match f.kind { F::Ref(to) => Some((f.name, to, false)), F::Refs(to) => Some((f.name, to, true)), _ => None }).collect(); }
    SPECIAL_REFS.iter().filter(|s| s.0 == t).map(|s| (s.1, s.2, false)).collect()
}
/// Narrows rows `t` of a table to those the caller's own lists would show.
fn push_seen(q: &mut QueryBuilder<'_, sqlx::Postgres>, tx: &Tx, t: &str) {
    match t { "items" => { q.push(" and ").push(sees(tx, "t.board_id")); } "boards" => { q.push(" and ").push(sees(tx, "t.id")); } _ => if let Some(r) = registry::get(t) { crud::push_visible(q, tx, r); } }
}
/// A file in a column the caller can't see is as hidden as the cell. Files made while signing belong to the agreement's own page.
pub fn file_seen(tx: &Tx) -> String {
    let money = if tx.who.can(keystead_core::caps::Module::Finance, keystead_core::caps::Access::Read) { "true" } else { "exists (select 1 from agreements a where a.id = t.object_id and a.document_id is null)" };
    format!(" and not exists (select 1 from files n where n.replaces_id = t.id and n.deleted_at is null) and case when t.object_type = 'item' then t.column_key is null or exists (select 1 from items i join columns c on c.board_id = i.board_id and c.key = t.column_key and (c.scope = 'subitem') = (i.parent_id is not null) and c.deleted_at is null where i.id = t.object_id and {VISIBLE}) when t.object_type = 'agreement' then t.column_key is null and {money} else t.column_key is null end")
}
/// Records a text points at: people it mentions and pages of ours it links to.
fn pointers(body: &Value) -> Vec<Key> {
    fn hrefs(v: &Value, out: &mut Vec<String>) { match v { Value::Array(a) => a.iter().for_each(|x| hrefs(x, out)), Value::Object(m) => for (k, x) in m { match x { Value::String(s) if k == "href" => out.push(s.clone()), x => hrefs(x, out) } }, _ => {} } }
    let mut out: Vec<Key> = richtext::mentions(body).into_iter().filter_map(|(k, id)| Some((table(&k)?, id.parse().ok()?))).collect();
    let mut found = vec![]; hrefs(body, &mut found);
    for h in found {
        let path = match h.split_once("://") { Some((_, rest)) => rest.find('/').map_or("", |i| &rest[i..]).to_string(), None => h }; let (path, query) = path.split_once('?').unwrap_or((&path, "")); let query = query.split('#').next().unwrap_or("");
        let arg = |k: &str| query.split('&').find_map(|p| p.split_once('=').filter(|x| x.0 == k)?.1.parse::<Uuid>().ok()); let s: Vec<&str> = path.split('#').next().unwrap_or("").trim_matches('/').split('/').collect();
        let hit = match s.as_slice() {
            ["boards", b] => arg("item").map(|i| ("items", i)).or_else(|| Some(("boards", b.parse().ok()?))), ["items", i] => i.parse().ok().map(|i| ("items", i)), ["canvas", i] => i.parse().ok().map(|i| ("docs", i)),
            ["contacts"] => arg("contact").map(|i| ("contacts", i)), ["deals"] => arg("deal").map(|i| ("deals", i)), ["goals"] => arg("goal").map(|i| ("goals", i)), ["retainers"] => arg("retainer").map(|i| ("retainers", i)),
            ["r", t, i] => registry::get(t).and_then(|r| Some((r.key, i.parse().ok()?))), [t @ ("companies" | "projects" | "documents" | "agreements" | "docs" | "dashboards" | "rooms"), i] => registry::get(t).and_then(|r| Some((r.key, i.parse().ok()?))), _ => None,
        };
        out.extend(hit);
    }
    out.sort(); out.dedup(); out
}

#[derive(Clone, Copy, PartialEq)] enum Way { /// Only what these records hold themselves.
    Out, Both, /// Also what mentions them, which means reading texts.
    Root }

/// Everything one step from `ids` in table `t`. Where `total` is set, only visible rows were counted; the rest still has to be checked.
async fn touch(tx: &mut Tx, want: &Want, t: &'static str, ids: &[Uuid], cap: i64, way: Way) -> Result<Vec<Hit>> {
    let one = singular(t).to_string(); let mut out: Vec<Hit> = vec![]; let set: HashSet<Uuid> = ids.iter().copied().collect();
    let hit = |near: Key, from: Key, to: Key, key: String, name: String, src: (String, Uuid, String)| Hit { near, from, to, key, name, src, total: None, rank: 0 };
    let values = |fs: &[(&'static str, &'static str, bool)]| fs.iter().filter(|f| !f.2).map(|f| format!("select '{0}', t.{0}", f.0)).chain(fs.iter().filter(|f| f.2).map(|f| format!("select '{0}', unnest(t.{0})", f.0))).collect::<Vec<_>>().join(" union all ");
    // What the record refers to.
    let own: Vec<_> = refs(tx, t).into_iter().filter(|f| want.tables.contains(f.1)).collect();
    if !own.is_empty() && registry::get(t).is_none_or(|_| readable(tx, t)) {
        let rows: Vec<(Uuid, String, Uuid)> = sqlx::query_as(&format!("select t.id, f.k, f.v from {t} t cross join lateral ({}) f(k, v) where t.id = any($1) and f.v is not null", values(&own))).bind(ids).fetch_all(&mut *tx.c).await?;
        for (id, k, v) in rows { if let Some(f) = own.iter().find(|f| f.0 == k) { out.push(hit((t, id), (t, id), (f.1, v), format!("{one}.{k}"), humanise(k.trim_end_matches("_ids")), (one.clone(), id, k.clone()))); } }
    }
    // What refers to it.
    if way != Way::Out {
        for other in REGISTRY.iter().map(|r| r.key).chain(["boards", "items"]).filter(|k| want.tables.contains(k) && !NEVER.contains(k)) {
            if !readable(tx, other) { continue; } let fs: Vec<_> = refs(tx, other).into_iter().filter(|f| f.1 == t).collect(); if fs.is_empty() { continue; }
            let mut q = QueryBuilder::new(format!("select id, k, v, n, r from (select t.id, f.k, f.v, count(*) over (partition by f.k, f.v) as n, row_number() over (partition by f.k, f.v order by t.created_at desc, t.id) as r from {other} t{} cross join lateral ({}) f(k, v) where t.deleted_at is null and (", if other == "items" { " join boards b on b.id = t.board_id left join object_types o on o.id = b.object_type_id and o.deleted_at is null" } else { "" }, values(&fs)));
            for (i, f) in fs.iter().enumerate() { if i > 0 { q.push(" or "); } q.push(format!("t.{} {} ", f.0, if f.2 { "&&" } else { "= any(" })).push_bind(ids.to_vec()); if !f.2 { q.push(")"); } }
            q.push(") and f.v = any(").push_bind(ids.to_vec()).push(")"); push_seen(&mut q, tx, other);
            if other == "items" { q.push(" and t.archived_at is null and (f.k <> 'board_id' or t.parent_id is null)"); if let Some(c) = &want.custom { q.push(" and o.key = any(").push_bind(c.clone()).push(")"); } }
            q.push(") x where r <= ").push_bind(cap).push(" order by r, k");
            let rows: Vec<(Uuid, String, Uuid, i64, i64)> = q.build_query_as().fetch_all(&mut *tx.c).await?; let s = singular(other);
            for (id, k, v, n, r) in rows { let mut h = hit((t, v), (other, id), (t, v), format!("{s}.{k}"), humanise(k.trim_end_matches("_ids")), (s.into(), id, k)); h.total = Some(n); h.rank = r; out.push(h); }
        }
    }
    // Rows that stand for a pair.
    for (j, a, ta, b, tb, name) in JOINS {
        if !readable(tx, j) { continue; } let Some(r) = registry::get(j) else { continue }; if crud::hides(&tx.who, r, a) || crud::hides(&tx.who, r, b) { continue; }
        for (mine, other, far) in [(a, b, tb), (b, a, ta)] {
            if (if mine == a { ta } else { tb }) != &t || !want.tables.contains(far) || (way == Way::Out && mine == b) { continue; }
            let mut q = QueryBuilder::new(format!("select t.id, t.{mine}, t.{other} from {j} t where t.deleted_at is null and t.{other} is not null and t.{mine} = any(")); q.push_bind(ids.to_vec()).push(")"); crud::push_visible(&mut q, tx, r); q.push(" order by t.created_at desc limit 5000");
            let rows: Vec<(Uuid, Uuid, Uuid)> = q.build_query_as().fetch_all(&mut *tx.c).await?;
            for (id, m, o) in rows { let (from, to) = if mine == a { ((t, m), (*far, o)) } else { ((*far, o), (t, m)) }; out.push(hit((t, m), from, to, format!("{}.{b}", singular(j)), (*name).into(), (singular(j).into(), id, (*b).into()))); }
        }
    }
    if matches!(t, "users" | "teams") && way != Way::Out && readable(tx, "teams") && want.tables.contains(if t == "users" { "teams" } else { "users" }) {
        let rows: Vec<(Uuid, Uuid)> = sqlx::query_as("select team_id, user_id from team_members where user_id = any($1) or team_id = any($1)").bind(ids).fetch_all(&mut *tx.c).await?;
        for (tm, u) in rows { out.push(hit(if t == "users" { (t, u) } else { (t, tm) }, ("teams", tm), ("users", u), "team.members".into(), "Member".into(), ("team".into(), tm, "members".into()))); }
    }
    if t == "rooms" && readable(tx, "room_entries") {
        let mut q = QueryBuilder::new("select t.id, t.room_id, t.kind, t.ref_id from room_entries t where t.deleted_at is null and t.ref_id is not null and t.room_id = any("); q.push_bind(ids.to_vec()).push(")"); if let Some(r) = registry::get("room_entries") { crud::push_visible(&mut q, tx, r); }
        let rows: Vec<(Uuid, Uuid, String, Uuid)> = q.build_query_as().fetch_all(&mut *tx.c).await?;
        for (id, room, kind, to) in rows { if let Some(k) = table(&kind).filter(|k| matches!(*k, "agreements" | "documents" | "files")) { out.push(hit((t, room), (t, room), (k, to), "room_entry.ref_id".into(), "In the room".into(), ("room_entry".into(), id, "ref_id".into()))); } }
    }
    // Links, made by hand or by a relation, dependency or record column.
    type L = (Uuid, String, String, Uuid, String, Uuid, Option<String>, Option<String>);
    let rows: Vec<L> = sqlx::query_as(&format!("select l.id, l.type_key, l.from_type, l.from_id, l.to_type, l.to_id, coalesce((select name from columns c where c.id = l.column_id), (select name from link_types x where x.key = l.type_key and x.deleted_at is null)), (select key from columns c where c.id = l.column_id) from links l
        where l.deleted_at is null and (l.from_id = any($1) or (not $2 and l.to_id = any($1))) and (l.column_id is null or exists (select 1 from columns c where c.id = l.column_id and c.deleted_at is null and {VISIBLE})) order by l.created_at desc limit 5000")).bind(ids).bind(way == Way::Out).fetch_all(&mut *tx.c).await?;
    for (id, key, ft, f, tt, to, name, column) in rows {
        // Anything that isn't a built-in type is a user type, and those live on boards.
        let (from, to) = ((table(&ft).unwrap_or("items"), f), (table(&tt).unwrap_or("items"), to)); let name = name.unwrap_or_else(|| humanise(&key));
        let src = match column { Some(c) => ("item".to_string(), from.1, c), None => ("link".to_string(), id, key.clone()) };
        for near in [from, to] { if near.0 == t && set.contains(&near.1) && (way != Way::Out || near == from) { out.push(hit(near, from, to, key.clone(), name.clone(), src.clone())); if from == to { break; } } }
    }
    // People, and docs, in an item's cells.
    if t == "items" {
        let rows: Vec<(Uuid, String, String, String, Value)> = sqlx::query_as(&format!("select t.id, c.key, c.name, c.type, t.cells->c.key from items t join columns c on c.board_id = t.board_id and c.deleted_at is null and (c.scope = 'subitem') = (t.parent_id is not null) and c.type in ('people', 'doc') and {VISIBLE} where t.id = any($1) and t.cells ? c.key")).bind(ids).fetch_all(&mut *tx.c).await?;
        for (id, key, name, ty, v) in rows {
            let cell: Vec<Key> = if ty == "doc" { v.as_str().and_then(|s| s.parse().ok()).map(|d| ("docs", d)).into_iter().collect() } else { v.as_array().into_iter().flatten().filter_map(|p| Some((if p["kind"] == "team" { "teams" } else { "users" }, p["id"].as_str().or(p.as_str())?.parse().ok()?))).collect() };
            for to in cell { out.push(hit((t, id), (t, id), to, format!("item.{key}"), name.clone(), ("item".into(), id, key.clone()))); }
        }
    }
    if way != Way::Out && matches!(t, "users" | "teams") && want.tables.contains("items") {
        let keys: Vec<String> = sqlx::query_scalar(&format!("select distinct c.key from columns c where c.type = 'people' and c.deleted_at is null and {VISIBLE} and {}", sees(tx, "c.board_id"))).fetch_all(&mut *tx.c).await?;
        for id in ids {
            let probes: Vec<Value> = keys.iter().map(|k| json!({k.as_str(): [{"id": id}]})).collect();
            let mut q = QueryBuilder::new(format!("select id, key, name, n, r from (select t.id, c.key, c.name, count(*) over () as n, row_number() over (order by t.updated_at desc, t.id) as r from items t join boards b on b.id = t.board_id left join object_types o on o.id = b.object_type_id and o.deleted_at is null join columns c on c.board_id = t.board_id and c.type = 'people' and c.deleted_at is null and (c.scope = 'subitem') = (t.parent_id is not null) and {VISIBLE} where t.deleted_at is null and t.archived_at is null and t.cells @> any("));
            q.push_bind(probes).push(") and t.cells->c.key @> ").push_bind(json!([{"id": id}])); push_seen(&mut q, tx, "items"); if let Some(c) = &want.custom { q.push(" and o.key = any(").push_bind(c.clone()).push(")"); } q.push(") x where r <= ").push_bind(cap).push(" order by r");
            let rows: Vec<(Uuid, String, String, i64, i64)> = q.build_query_as().fetch_all(&mut *tx.c).await?;
            for (i, key, name, n, r) in rows { let mut h = hit((t, *id), ("items", i), (t, *id), "item.people".into(), name, ("item".into(), i, key)); h.total = Some(n); h.rank = r; out.push(h); }
        }
    }
    // Files and docs kept with a record, and what a file or doc is kept with.
    if way != Way::Out && want.tables.contains("files") {
        let rows: Vec<(Uuid, Uuid, Option<String>, i64, i64)> = sqlx::query_as(&format!("select id, object_id, column_key, n, r from (select t.id, t.object_id, t.column_key, count(*) over (partition by t.object_id) as n, row_number() over (partition by t.object_id order by t.created_at desc, t.id) as r from files t where t.deleted_at is null and t.object_type = $1 and t.object_id = any($2){}) x where r <= $3 order by r", file_seen(tx))).bind(&one).bind(ids).bind(cap).fetch_all(&mut *tx.c).await?;
        for (id, on, col, n, r) in rows { let mut h = hit((t, on), ("files", id), (t, on), "file.object_id".into(), "Attached to".into(), ("file".into(), id, col.unwrap_or_else(|| "object_id".into()))); h.total = Some(n); h.rank = r; out.push(h); }
    }
    if way != Way::Out && want.tables.contains("docs") && readable(tx, "docs") {
        let mut q = QueryBuilder::new("select id, object_id, n, r from (select t.id, t.object_id, count(*) over (partition by t.object_id) as n, row_number() over (partition by t.object_id order by t.created_at desc, t.id) as r from docs t where t.deleted_at is null and t.object_type = "); q.push_bind(one.clone()).push(" and t.object_id = any(").push_bind(ids.to_vec()).push(")"); push_seen(&mut q, tx, "docs"); q.push(") x where r <= ").push_bind(cap).push(" order by r");
        let rows: Vec<(Uuid, Uuid, i64, i64)> = q.build_query_as().fetch_all(&mut *tx.c).await?;
        for (id, on, n, r) in rows { let mut h = hit((t, on), ("docs", id), (t, on), "doc.object_id".into(), "Written for".into(), ("doc".into(), id, "object_id".into())); h.total = Some(n); h.rank = r; out.push(h); }
    }
    if matches!(t, "files" | "docs") {
        let rows: Vec<(Uuid, String, Uuid)> = sqlx::query_as(&format!("select id, object_type, object_id from {t} where id = any($1) and object_type is not null and object_id is not null")).bind(ids).fetch_all(&mut *tx.c).await?;
        for (id, ty, on) in rows { if let Some(k) = table(&ty) { out.push(hit((t, id), (t, id), (k, on), format!("{one}.object_id"), if t == "files" { "Attached to" } else { "Written for" }.into(), (one.clone(), id, "object_id".into()))); } }
    }
    // Mentions and links to our own pages, in comments and in docs.
    let mut said: Vec<(Key, Key, (String, Uuid, String))> = vec![];
    let rows: Vec<(Uuid, Uuid, Value, Vec<Uuid>)> = sqlx::query_as("select id, object_id, body, mentions from updates where object_type = $1 and object_id = any($2) and deleted_at is null and (cardinality(mentions) > 0 or body::text like '%\"mention\"%' or body::text like '%\"href\"%') order by created_at desc limit 1000").bind(&one).bind(ids).fetch_all(&mut *tx.c).await?;
    for (id, on, body, people) in rows { for to in pointers(&body).into_iter().chain(people.into_iter().map(|p| ("users", p))) { said.push(((t, on), to, ("update".into(), id, "body".into()))); } }
    if t == "docs" {
        let rows: Vec<(Uuid, Value)> = sqlx::query_as("select id, content from docs where id = any($1) and (content::text like '%\"mention\"%' or content::text like '%\"href\"%')").bind(ids).fetch_all(&mut *tx.c).await?;
        for (id, body) in rows { for to in pointers(&body) { said.push(((t, id), to, ("doc".into(), id, "content".into()))); } }
    }
    if way == Way::Root {
        for id in ids {
            let like = format!("%{id}%");
            let rows: Vec<(Uuid, String, Uuid, Value, Vec<Uuid>)> = sqlx::query_as("select id, object_type, object_id, body, mentions from updates where deleted_at is null and (mentions @> array[$1] or body::text like $2) order by created_at desc limit 500").bind(id).bind(&like).fetch_all(&mut *tx.c).await?;
            for (u, ty, on, body, people) in rows { if let Some(k) = table(&ty) && (pointers(&body).contains(&(t, *id)) || (t == "users" && people.contains(id))) { said.push(((k, on), (t, *id), ("update".into(), u, "body".into()))); } }
            if readable(tx, "docs") { let rows: Vec<(Uuid, Value)> = sqlx::query_as("select id, content from docs where deleted_at is null and content::text like $1 order by updated_at desc limit 500").bind(&like).fetch_all(&mut *tx.c).await?; for (d, body) in rows { if pointers(&body).contains(&(t, *id)) { said.push((("docs", d), (t, *id), ("doc".into(), d, "content".into()))); } } }
        }
    }
    for (from, to, src) in said { if from == to { continue; } for near in [from, to] { if near.0 == t && set.contains(&near.1) { out.push(hit(near, from, to, "mention".into(), "Mentions".into(), src.clone())); } } }
    Ok(out)
}

/// The walk so far. `None` marks a record the caller may not open: remembered so it isn't asked for twice, never reported.
#[derive(Default)] struct Walk { known: HashMap<Key, Option<Node>> }
impl Walk {
    async fn meet(&mut self, tx: &mut Tx, keys: impl Iterator<Item = Key>) -> Result<()> {
        let mut by: HashMap<&'static str, Vec<Uuid>> = HashMap::new(); let mut asked = HashSet::new();
        for k in keys { if !self.known.contains_key(&k) && asked.insert(k) { by.entry(k.0).or_default().push(k.1); } }
        for (t, ids) in by { for n in visible(tx, &Kind::Table(t), &ids).await? { self.known.insert((t, n.id), Some(Node { kind: n.kind, title: n.title })); } for id in ids { self.known.entry((t, id)).or_insert(None); } }
        Ok(())
    }
    fn node(&self, k: &Key) -> Option<&Node> { self.known.get(k)?.as_ref() }
    /// One step from each of these, visible ends only, with how many there are in all per connection.
    async fn step(&mut self, tx: &mut Tx, want: &Want, from: &[Key], cap: i64, way: Way) -> Result<Vec<Hit>> {
        let mut by: Vec<(&'static str, Vec<Uuid>)> = vec![]; for (t, i) in from { match by.iter_mut().find(|b| b.0 == *t) { Some(b) => b.1.push(*i), None => by.push((t, vec![*i])) } }
        let mut hits = vec![]; for (t, ids) in &by { hits.extend(touch(tx, want, t, ids, cap, way).await?); }
        self.meet(tx, hits.iter().map(Hit::far)).await?;
        let mut seen = HashSet::new(); hits.retain(|h| self.node(&h.far()).is_some_and(|n| want.node(h.far().0, &n.kind)) && seen.insert((h.near, h.from, h.to, h.key.clone())));
        let mut n: HashMap<(Key, String), i64> = HashMap::new(); for h in hits.iter_mut().filter(|h| h.total.is_none()) { let c = n.entry((h.near, h.key.clone())).or_default(); *c += 1; h.rank = *c; }
        for h in hits.iter_mut().filter(|h| h.total.is_none()) { h.total = n.get(&(h.near, h.key.clone())).copied(); }
        hits.retain(|h| h.rank <= cap); Ok(hits)
    }
}
fn weight(t: &str) -> usize { MAIN.iter().position(|m| *m == t).unwrap_or(MAIN.len()) }

/// Records and edges of an answer, in the order they were met.
#[derive(Default)] struct Picture { order: Vec<Key>, has: HashSet<Key>, edges: Vec<Hit>, drawn: HashSet<(Key, Key, String)>, groups: Vec<(Key, String, String, &'static str, bool, i64)>, full: bool }
impl Picture {
    fn put(&mut self, k: Key) { if self.has.insert(k) { self.order.push(k); } }
    fn draw(&mut self, h: &Hit) { if self.drawn.insert((h.from, h.to, h.key.clone())) { self.edges.push(h.clone()); } }
    /// Takes in a step, a few of each connection at a time, so a limit cuts the long lists and not the last kinds.
    fn take(&mut self, mut hits: Vec<Hit>, limit: usize) -> Vec<Key> {
        hits.sort_by_key(|h| (h.rank, weight(h.far().0))); let mut fresh = vec![];
        for h in &hits {
            if !self.groups.iter().any(|g| g.0 == h.near && g.1 == h.key && g.4 == (h.near == h.from)) { self.groups.push((h.near, h.key.clone(), h.name.clone(), h.far().0, h.near == h.from, h.total.unwrap_or(0))); }
            let far = h.far(); if !self.has.contains(&far) { if self.order.len() >= limit { self.full = true; continue; } self.put(far); fresh.push(far); } self.draw(h);
        }
        fresh
    }
    async fn json(mut self, tx: &mut Tx, w: &mut Walk, want: &Want) -> Result<Value> {
        // How the records on show are connected among themselves, whichever way they were found.
        let out = w.step(tx, want, &self.order.clone(), MOST as i64, Way::Out).await?; for h in out { if self.has.contains(&h.from) && self.has.contains(&h.to) { self.draw(&h); } }
        let mut more: Vec<Value> = vec![];
        for (near, key, name, t, outward, total) in &self.groups {
            let shown = self.edges.iter().filter(|e| e.key == *key && if *outward { e.from == *near } else { e.to == *near }).count() as i64; if *total <= shown { continue; }
            more.push(json!({"id": near.1, "key": key, "name": name, "type": singular(t), "label": label(t), "count": total - shown, "total": total}));
        }
        more.sort_by_key(|m| -m["count"].as_i64().unwrap_or(0));
        let nodes = describe(tx, w, &self.order).await?; let edges: Vec<Value> = self.edges.iter().map(Hit::json).collect(); let cut = self.full || !more.is_empty();
        Ok(json!({"nodes": nodes, "edges": edges, "more": more, "truncated": cut}))
    }
}
fn label(t: &str) -> &'static str { registry::get(t).map(|r| r.label).or_else(|| SPECIAL.iter().find(|s| s.0 == t).map(|s| s.2)).unwrap_or("Records") }

/// Where a record opens in the web app. A person has no page, so they open as the middle of the graph.
pub fn web(t: &str, id: Uuid) -> String {
    match t {
        "items" | "boards" | "companies" | "projects" | "documents" | "docs" | "dashboards" | "rooms" | "agreements" => format!("/{t}/{id}"), "deals" => format!("/deals?deal={id}"), "contacts" => format!("/contacts?contact={id}"), "retainers" => format!("/retainers?retainer={id}"), "goals" => format!("/goals?goal={id}"),
        "users" => format!("/graph?at=user:{id}"), "files" => format!("/api/v1/files/{id}/content"), "agreement_templates" => format!("/agreements/templates/{id}"), t => format!("/r/{t}/{id}"),
    }
}
/// What is said about each record: enough to tell one from another, never a price or a private field.
async fn describe(tx: &mut Tx, w: &Walk, keys: &[Key]) -> Result<Vec<Value>> {
    let mut by: HashMap<&'static str, Vec<Uuid>> = HashMap::new(); for k in keys { by.entry(k.0).or_default().push(k.1); } let mut facts: HashMap<Key, (Option<DateTime<Utc>>, Option<String>)> = HashMap::new();
    for (t, ids) in by {
        let sql = match t {
            "users" => continue, "items" => "select t.id, t.updated_at, b.name from items t join boards b on b.id = t.board_id where t.id = any($1)".to_string(), "files" => "select t.id, t.created_at, null::text from files t where t.id = any($1)".into(), "boards" => "select t.id, t.updated_at, null::text from boards t where t.id = any($1)".into(),
            _ => {
                let Some(r) = registry::get(t) else { continue }; let has = |f: &str| r.field(f).is_some_and(|x| !crud::hides(&tx.who, r, x.name));
                let mut parts: Vec<String> = if t == "time_off" { vec![] } else { ["kind", "status", "state"].iter().filter(|f| has(f)).map(|f| format!("nullif(initcap(replace(t.{f}::text, '_', ' ')), '')")).collect() };
                parts.extend(["date", "issue_date", "starts_at", "start_date", "due_date"].iter().find(|f| has(f)).map(|f| format!("t.{f}::date::text"))); if t == "documents" { parts.push("nullif(t.title, t.number)".into()); }
                format!("select t.id, t.updated_at, {} from {t} t where t.id = any($1)", if parts.is_empty() { "null::text".into() } else { format!("nullif(concat_ws(' · ', {}), '')", parts.join(", ")) })
            }
        };
        let rows: Vec<(Uuid, Option<DateTime<Utc>>, Option<String>)> = sqlx::query_as(&sql).bind(&ids).fetch_all(&mut *tx.c).await?; for (id, at, d) in rows { facts.insert((t, id), (at, d)); }
    }
    Ok(keys.iter().filter_map(|k| { let n = w.node(k)?; let (at, detail) = facts.remove(k).unwrap_or_default(); Some(json!({"id": k.1, "type": n.kind, "title": n.title, "detail": detail, "url": web(k.0, k.1), "updated_at": at})) }).collect())
}
fn dress(ctx: &Ctx, mut v: Value, want: &Want) -> Json<Value> { v["kinds"] = json!(want.asked); v["web"] = ctx.app.cfg.public_url.trim_end_matches('/').into(); v["at"] = json!(Utc::now()); Json(v) }
async fn find(tx: &mut Tx, w: &mut Walk, ty: &str, id: Uuid) -> Result<Key> {
    let kind = resolve(tx, ty).await?.ok_or_else(|| not_found(&format!("Object type `{ty}`")))?; let n = visible(tx, &kind, &[id]).await?.pop().ok_or_else(|| not_found(ty))?;
    let k = (kind.table(), id); w.known.insert(k, Some(Node { kind: n.kind, title: n.title })); Ok(k)
}

#[derive(Deserialize)] struct Q { depth: Option<u8>, kinds: Option<String>, limit: Option<usize>, each: Option<i64> }
async fn around_h(ctx: Ctx, Path((ty, id)): Path<(String, Uuid)>, Query(q): Query<Q>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let mut w = Walk::default(); let start = find(&mut tx, &mut w, &ty, id).await?; let want = Want::read(&mut tx, q.kinds.as_deref()).await?;
    let limit = q.limit.unwrap_or(LIMIT).clamp(2, MOST); let each = q.each.unwrap_or(12).clamp(1, MOST as i64); let mut p = Picture::default(); p.put(start); let mut front = vec![start];
    for level in 0..q.depth.unwrap_or(1).clamp(1, 3) {
        // People and workspaces touch almost everything, so they are only opened up when asked about directly.
        if level > 0 { front.retain(|k| !matches!(k.0, "users" | "teams" | "workspaces")); }
                if front.is_empty() { break; }
        let hits = w.step(&mut tx, &want, &front, if level == 0 { each } else { each.min(5) }, if level == 0 { Way::Root } else { Way::Both }).await?; front = p.take(hits, limit);
    }
    let v = p.json(&mut tx, &mut w, &want).await?; Ok(dress(&ctx, v, &want))
}

/// Somewhere to begin: the records that changed last, with what ties them together, and how much there is of each kind.
async fn start_h(ctx: Ctx, Query(q): Query<Q>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let want = Want::read(&mut tx, q.kinds.as_deref()).await?; let limit = q.limit.unwrap_or(LIMIT).clamp(2, MOST); let mut w = Walk::default(); let mut p = Picture::default(); let mut counts: Vec<Value> = vec![];
    let mut list: Vec<&'static str> = want.tables.iter().copied().filter(|t| readable(&tx, t) && *t != "files").collect(); list.sort_by_key(|t| (weight(t), *t)); let mut seeds: Vec<Key> = vec![];
    for t in list {
        if t == "users" { let n: i64 = sqlx::query_scalar("select count(*) from memberships where org_id = cur_org() and active").fetch_one(&mut *tx.c).await?; counts.push(json!({"type": "user", "label": "People", "count": n})); continue; }
        let mut q = QueryBuilder::new(format!("select t.id, count(*) over () from {t} t where t.deleted_at is null")); push_seen(&mut q, &tx, t); if t == "items" { q.push(" and t.archived_at is null"); if let Some(c) = &want.custom { q.push(" and exists (select 1 from boards b join object_types o on o.id = b.object_type_id and o.deleted_at is null where b.id = t.board_id and o.key = any(").push_bind(c.clone()).push("))"); } }
        q.push(" order by t.updated_at desc, t.id limit 12"); let rows: Vec<(Uuid, i64)> = q.build_query_as().fetch_all(&mut *tx.c).await?;
        if let Some(n) = rows.first() { counts.push(json!({"type": singular(t), "label": label(t), "count": n.1})); }
        let few = match weight(t) { 0 | 1 => 12, 2..=6 => 5, _ if want.asked.is_some() => 12, _ => 0 }; seeds.extend(rows.into_iter().take(few).map(|r| (t, r.0)));
    }
    w.meet(&mut tx, seeds.iter().copied()).await?; seeds.retain(|k| w.node(k).is_some()); seeds.truncate(limit); for s in &seeds { p.put(*s); }
    let hits = w.step(&mut tx, &want, &seeds, 3, Way::Both).await?; p.take(hits, limit); p.groups.clear();
    let mut v = p.json(&mut tx, &mut w, &want).await?; v["counts"] = json!(counts); Ok(dress(&ctx, v, &want))
}

#[derive(Deserialize)] struct S { #[serde(default)] q: String, kinds: Option<String>, limit: Option<usize> }
async fn search_h(ctx: Ctx, Query(s): Query<S>) -> Result<Json<Value>> {
    let words: String = s.q.trim().chars().take(200).collect(); let mut tx = ctx.tx().await?; let want = Want::read(&mut tx, s.kinds.as_deref()).await?; let limit = s.limit.unwrap_or(20).clamp(1, 100); let low = words.to_lowercase();
    if words.chars().count() < 2 { return Ok(dress(&ctx, json!({"nodes": [], "truncated": false}), &want)); }
    let mut w = Walk::default(); let mut found: Vec<(u8, usize, String, Key)> = vec![]; let mut cut = false; let mut list: Vec<&'static str> = want.tables.iter().copied().filter(|t| readable(&tx, t)).collect(); list.sort_by_key(|t| (weight(t), *t));
    for t in list {
        let title = registry::title_of(t).unwrap_or("id"); let mut cols = vec![title]; if let Some(r) = registry::get(t) { cols.extend(["name", "title", "number", "email"].into_iter().filter(|c| *c != title && r.field(c).is_some())); }
        let mut q = QueryBuilder::new(if t == "users" { "select t.id from users t join memberships m on m.user_id = t.id and m.org_id = cur_org() where (".to_string() } else { format!("select t.id from {t} t where t.deleted_at is null and (") });
        for (i, c) in cols.iter().enumerate() { if i > 0 { q.push(" or "); } q.push(format!("t.{c}::text ilike ")).push_bind(like(&words)); }
        if t == "items" { q.push(" or exists (select 1 from boards b where b.id = t.board_id and lower(b.key_prefix || '-' || t.seq) = ").push_bind(low.clone()).push(")"); }
        q.push(")"); push_seen(&mut q, &tx, t); if t == "items" { q.push(" and t.archived_at is null"); }
                if t == "files" { q.push(file_seen(&tx)); }
        q.push(format!(" order by t.{title}::text ilike ")).push_bind(like(&words)).push(format!(" desc, length(t.{title}::text), t.id limit ")).push_bind(limit as i64 + 1);
        let ids: Vec<Uuid> = q.build_query_scalar().fetch_all(&mut *tx.c).await?; w.meet(&mut tx, ids.iter().map(|i| (t, *i))).await?;
        for id in ids { let k = (t, id); let Some(n) = w.node(&k).filter(|n| want.node(t, &n.kind)) else { continue }; let title = n.title.to_lowercase(); found.push((if title == low { 0 } else if title.starts_with(&low) { 1 } else if title.contains(&low) { 2 } else { 3 }, weight(t), title, k)); }
    }
    found.sort(); if found.len() > limit { cut = true; found.truncate(limit); } let keys: Vec<Key> = found.into_iter().map(|f| f.3).collect();
    let nodes = describe(&mut tx, &w, &keys).await?; Ok(dress(&ctx, json!({"nodes": nodes, "truncated": cut}), &want))
}

#[derive(Deserialize)] struct P { from: String, to: String, max: Option<usize>, kinds: Option<String> }
/// How two records are connected, by the fewest steps. Walks from both ends and meets in the middle. Tries without going through a person first: that two records share a manager is seldom the answer.
async fn path_h(ctx: Ctx, Query(p): Query<P>) -> Result<Json<Value>> {
    let end = |s: &str, f: &str| -> Result<(String, Uuid)> { match s.split_once(':').and_then(|(t, i)| Some((t.to_string(), i.trim().parse().ok()?))) { Some(e) => Ok(e), None => field(f, "Write this as type:id, for example company:0b6f…") } };
    let ((ft, fi), (tt, ti)) = (end(&p.from, "from")?, end(&p.to, "to")?); let max = p.max.unwrap_or(4); if !(1..=6).contains(&max) { return bad("`max` is between 1 and 6 steps"); }
    let mut tx = ctx.tx().await?; let want = Want::read(&mut tx, p.kinds.as_deref()).await?; let mut w = Walk::default(); let a = find(&mut tx, &mut w, &ft, fi).await?; let b = find(&mut tx, &mut w, &tt, ti).await?;
    let mut complete = true; let mut met: Option<Vec<Hit>> = (a == b).then(Vec::new); let mut people = false;
    for through in [false, true] { if met.is_some() { break; } complete = true; people = through; met = walk(&mut tx, &mut w, &want, a, b, max, through, &mut complete).await?; }
    let Some(steps) = met else { return Ok(dress(&ctx, json!({"found": false, "steps": null, "nodes": describe(&mut tx, &w, &[a, b]).await?, "edges": [], "complete": complete, "max": max}), &want)) };
    let mut keys = vec![a]; for h in &steps { let last = *keys.last().unwrap_or(&a); keys.push(if h.from == last { h.to } else { h.from }); }
    let nodes = describe(&mut tx, &w, &keys).await?; let edges: Vec<Value> = steps.iter().map(Hit::json).collect();
    Ok(dress(&ctx, json!({"found": true, "steps": steps.len(), "through_people": people && steps.len() > 1, "nodes": nodes, "edges": edges, "complete": true, "max": max}), &want))
}
#[allow(clippy::too_many_arguments)]
async fn walk(tx: &mut Tx, w: &mut Walk, want: &Want, a: Key, b: Key, max: usize, through: bool, complete: &mut bool) -> Result<Option<Vec<Hit>>> {
    let mut seen: [HashMap<Key, (usize, Option<Hit>)>; 2] = [HashMap::from([(a, (0, None))]), HashMap::from([(b, (0, None))])]; let mut front = [vec![a], vec![b]]; let mut deep = [0usize, 0];
    while deep[0] + deep[1] < max && !(front[0].is_empty() && front[1].is_empty()) {
        let s = if front[1].is_empty() || (!front[0].is_empty() && front[0].len() <= front[1].len()) { 0 } else { 1 }; deep[s] += 1;
        let hits = w.step(tx, want, &front[s], 200, if deep[s] == 1 { Way::Root } else { Way::Both }).await?; if hits.iter().any(|h| h.total.unwrap_or(0) > 200) { *complete = false; }
        let mut next = vec![]; let mut best: Option<(usize, Key)> = None;
        for h in hits {
            let far = h.far(); if seen[s].contains_key(&far) { continue; }
            let hub = !through && matches!(far.0, "users" | "teams" | "workspaces"); if hub && far != a && far != b { continue; }
            if let Some((d, _)) = seen[1 - s].get(&far) && best.is_none_or(|b| *d < b.0) { best = Some((*d, far)); }
            seen[s].insert(far, (deep[s], Some(h))); if !hub { next.push(far); }
        }
        if let Some((_, mid)) = best {
            let trail = |side: usize| { let mut out = vec![]; let mut at = mid; while let Some((_, Some(h))) = seen[side].get(&at) { at = h.near; out.push(h.clone()); } out };
            let mut path = trail(0); path.reverse(); path.extend(trail(1)); return Ok(Some(path));
        }
        if seen[0].len() + seen[1].len() > 5000 { *complete = false; return Ok(None); } front[s] = next;
        if front[s].is_empty() { return Ok(None); }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn text_points_at_records() {
        let (a, b, c) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        let link = |h: String| json!({"type": "text", "text": "x", "marks": [{"type": "link", "attrs": {"href": h}}]});
        let d = json!({"type": "doc", "content": [{"type": "mention", "attrs": {"id": a, "label": "Ada"}}, link(format!("https://app.example/companies/{b}#top")), link(format!("/boards/{a}?view=x&item={c}")), link("https://example.com/companies/none".into()), link(format!("/nowhere/{a}"))]});
        assert_eq!(pointers(&d), [("companies", b), ("items", c), ("users", a)]);
    }
}
