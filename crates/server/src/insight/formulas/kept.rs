//! Formulas kept for a table, for every report on it. Whoever can't read all its fields doesn't see that it is there.
use super::{Def, WITHIN, check::{self, Ask}, names::shown, of_table, valid};
use crate::{crud, ctx::{App, Ctx, Tx}, error::{Error, Result, bad, field, not_found}, events::{self, Ev}, insight::fields::Source, platform};
use axum::{Json, Router, extract::{Path, Query}, http::StatusCode, routing::get};
use keystead_core::{caps::Access, formula::Formula};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::QueryBuilder;
use std::collections::HashMap;
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/formulas", get(list_h).post(add_h)).route("/formulas/{id}", get(show_h).patch(change_h).delete(remove_h)).route("/formulas/{id}/uses", get(uses_h)) }

#[derive(sqlx::FromRow)] struct Row { id: Uuid, source: String, key: String, name: String, description: Option<String>, formula: String, kind: Option<String>, editors: Option<Vec<Uuid>>, created_by: Option<Uuid>, updated_at: chrono::DateTime<chrono::Utc> }
const COLUMNS: &str = "id, source, key, name, description, formula, kind, editors, created_by, updated_at";
fn builder(tx: &Tx) -> Result<()> { tx.who.need_on(crud::resource("saved_reports")?, Access::Write) }
fn may_edit(tx: &Tx, r: &Row) -> bool { builder(tx).is_ok() && (tx.who.admin().is_ok() || tx.who.user.is_some() && r.created_by == tx.who.user || r.editors.as_ref().is_none_or(|l| tx.who.user.is_some_and(|u| l.contains(&u)))) }

/// How it looks to this reader, or nothing when they may not read everything in it.
async fn seen(tx: &mut Tx, rows: Vec<Row>) -> Result<Vec<Value>> {
    let mut out = vec![]; let mut open: HashMap<String, Option<(Source, Vec<String>)>> = HashMap::new();
    for r in rows {
        if !open.contains_key(&r.source) { let all: Vec<String> = of_table(tx, &r.source).await?.iter().filter_map(|d| Formula::parse(&d.formula).ok()).flat_map(|f| f.refs()).collect(); let s = match Source::whole(tx, &r.source, &all).await { Ok(s) => { let l = s.names(tx).await?.iter().filter_map(|n| s.field(tx, n)).map(|f| f.name).collect(); Some((s, l)) } Err(e) if !e.parts().0.is_server_error() => None, Err(e) => return Err(e) }; open.insert(r.source.clone(), s); }
        let Some((src, all)) = &open[&r.source] else { continue }; let name = format!("{WITHIN}{}", r.key); let total = src.worked.total(&name); if !total && src.field(tx, &name).is_none() { continue; }
        let refs = Formula::parse(&r.formula).map(|f| f.refs()).unwrap_or_default(); let names: HashMap<String, String> = refs.iter().filter_map(|k| Some((k.clone(), src.field(tx, k).map(|f| f.name).or_else(|| src.worked.names.get(k.strip_prefix(WITHIN)?).cloned())?))).collect();
        out.push(json!({"id": r.id, "source": r.source, "key": r.key, "field": name, "name": r.name, "description": r.description, "formula": r.formula, "shown": shown(&r.formula, &names, all), "kind": r.kind.as_deref().or(src.worked.guess.get(&r.key).copied()), "level": if total { "totals" } else { "record" }, "editors": r.editors, "created_by": r.created_by, "may_edit": may_edit(tx, &r), "updated_at": r.updated_at}));
    } Ok(out)
}
/// Everything about the kept formulas this reader may see, for the context.
pub async fn for_context(tx: &mut Tx) -> Result<Vec<Value>> {
    if tx.who.need_on(crud::resource("saved_reports")?, Access::Read).is_err() { return Ok(vec![]); }
    let rows: Vec<Row> = sqlx::query_as(&format!("select {COLUMNS} from formulas where deleted_at is null order by source, lower(name), key limit 5000")).fetch_all(&mut *tx.c).await?; if rows.is_empty() { return Ok(vec![]); }
    let kinds: HashMap<Uuid, Option<String>> = rows.iter().map(|r| (r.id, r.kind.clone())).collect(); let by: HashMap<Uuid, String> = sqlx::query_as::<_, (Uuid, String)>("select id, name from users where id = any($1)").bind(rows.iter().filter_map(|r| r.created_by).collect::<Vec<_>>()).fetch_all(&mut *tx.c).await?.into_iter().collect();
    let mut l = seen(tx, rows).await?; for v in &mut l { let id = |k: &str| v[k].as_str().and_then(|x| x.parse::<Uuid>().ok()); let (kind, who) = (id("id").and_then(|i| kinds[&i].clone()), id("created_by").and_then(|i| by.get(&i).cloned())); v["set_kind"] = json!(kind); v["made_by"] = json!(who); } Ok(l)
}
#[derive(Deserialize)] struct Of { #[serde(default)] source: Option<String> }
async fn list_h(ctx: Ctx, Query(q): Query<Of>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need_on(crud::resource("saved_reports")?, Access::Read)?; if let Some(s) = &q.source { Source::open(&mut tx, s, &[], &[]).await?; }
    let rows: Vec<Row> = sqlx::query_as(&format!("select {COLUMNS} from formulas where deleted_at is null and ($1::text is null or source = $1) order by source, lower(name), key limit 1000")).bind(&q.source).fetch_all(&mut *tx.c).await?; let l = seen(&mut tx, rows).await?; Ok(Json(json!({"data": l, "total": l.len()})))
}
async fn one(tx: &mut Tx, id: Uuid) -> Result<(Row, Value)> {
    tx.who.need_on(crud::resource("saved_reports")?, Access::Read)?; let get = format!("select {COLUMNS} from formulas where id = $1 and deleted_at is null");
    let r: Row = sqlx::query_as(&get).bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Formula"))?; let again: Row = sqlx::query_as(&get).bind(id).fetch_one(&mut *tx.c).await?; let v = seen(tx, vec![again]).await?.pop().ok_or_else(|| not_found("Formula"))?; Ok((r, v))
}
async fn show_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let (r, mut v) = one(&mut tx, id).await?; v["uses"] = uses(&mut tx, &r.source, &r.key).await?; Ok(Json(v)) }
async fn uses_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let (r, _) = one(&mut tx, id).await?; Ok(Json(uses(&mut tx, &r.source, &r.key).await?)) }

/// Reports, dashboards and other formulas that ask for it. Those the reader can't open are only counted.
async fn uses(tx: &mut Tx, source: &str, key: &str) -> Result<Value> {
    // `key` holds small letters, digits and _ only, so it can stand in a pattern. Through a link it has the link in front.
    let own = format!("(^|[^a-z0-9_.])formula\\.{key}([^a-z0-9_]|$)"); let linked = format!("[a-z0-9_]\\.formula\\.{key}([^a-z0-9_]|$)");
    let mut l: Vec<Value> = vec![]; let mut total: i64 = 0;
    let hit = |b: &mut QueryBuilder<'_, sqlx::Postgres>| { b.push(" and (coalesce(t.settings->'query'->>'source', t.settings->>'source') = ").push_bind(source.to_string()).push(" and t.settings::text ~ ").push_bind(own.clone()).push(" and not coalesce(t.settings->'query'->'formulas' @> ").push_bind(json!([{"key": key}])).push(", false) or t.settings::text ~ ").push_bind(linked.clone()).push(")"); };
    let reports = crud::resource("saved_reports")?; let mut b = QueryBuilder::new("select count(*) from saved_reports t where t.deleted_at is null"); hit(&mut b); total += b.build_query_scalar::<i64>().fetch_one(&mut *tx.c).await?;
    let mut b = QueryBuilder::new("select t.id, t.name from saved_reports t where t.deleted_at is null"); crud::push_visible(&mut b, tx, reports); hit(&mut b); b.push(" order by t.name limit 50"); for (id, name) in b.build_query_as::<(Uuid, String)>().fetch_all(&mut *tx.c).await? { l.push(json!({"type": "saved_report", "id": id, "name": name, "url": platform::path_of("saved_report", id, None)})); }
    let mut b = QueryBuilder::new("select t.dashboard_id, max(d.name) from widgets t join dashboards d on d.id = t.dashboard_id and d.deleted_at is null where t.deleted_at is null"); hit(&mut b); b.push(" group by t.dashboard_id order by 2 limit 200"); let boards: Vec<(Uuid, String)> = b.build_query_as().fetch_all(&mut *tx.c).await?; total += boards.len() as i64;
    for (id, name) in boards { if crate::insight::dashboards::need(tx, id, "view").await.is_ok() { l.push(json!({"type": "dashboard", "id": id, "name": name, "url": platform::path_of("dashboard", id, None)})); } }
    let others: Vec<Row> = sqlx::query_as(&format!("select {COLUMNS} from formulas where deleted_at is null and not (source = $1 and key = $2) and (source = $1 and formula ~ $3 or formula ~ $4) order by name limit 200")).bind(source).bind(key).bind(&own).bind(&linked).fetch_all(&mut *tx.c).await?; total += others.len() as i64;
    for f in seen(tx, others).await? { l.push(json!({"type": "formula", "id": f["id"], "name": f["name"]})); }
    let hidden = (total - l.len() as i64).max(0); Ok(json!({"total": total, "data": l, "hidden": hidden}))
}

#[derive(Deserialize)] #[serde(deny_unknown_fields)]
struct Body { #[serde(default)] source: Option<String>, #[serde(default)] key: Option<String>, #[serde(default)] name: Option<String>, #[serde(default)] description: Option<String>, #[serde(default)] formula: Option<String>, #[serde(default)] kind: Option<String>, #[serde(default, deserialize_with = "said")] editors: Option<Option<Vec<Uuid>>>, /** Other formulas of the report it comes from, so a mistake can be named. */ #[serde(default)] anyway: bool }
fn said<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<Option<Vec<Uuid>>>, D::Error> { Option::<Vec<Uuid>>::deserialize(d).map(Some) }
async fn known_people(tx: &mut Tx, l: &Option<Vec<Uuid>>) -> Result<()> { let Some(l) = l else { return Ok(()) }; if l.len() > 100 { return field("editors", "Name at most 100 people"); } let n: i64 = sqlx::query_scalar("select count(distinct user_id) from memberships where org_id = cur_org() and active and role <> 'guest' and user_id = any($1)").bind(l).fetch_one(&mut *tx.c).await?; let mut u = l.clone(); u.sort(); u.dedup(); if n != u.len() as i64 { return field("editors", "Everyone who may change it must be in your team"); } Ok(()) }
/// One at a time, so two formulas saved at the same moment can't close a circle.
async fn alone(tx: &mut Tx) -> Result<()> { sqlx::query("select pg_advisory_xact_lock(hashtext('formulas'), hashtext(cur_org()::text))").execute(&mut *tx.c).await?; Ok(()) }
async fn sound(tx: &mut Tx, source: &str, key: &str, name: &str, formula: &str, kind: Option<String>) -> Result<Def> {
    if name.trim().is_empty() { return field("name", "Give it a name"); }
    if name.trim().chars().count() > 120 { return field("name", "That name is too long"); }
    let a = Ask { source: source.into(), formula: formula.into(), key: Some(key.into()), name: Some(name.trim().into()), kind, formulas: vec![], filter: Value::Null, examples: false };
    match check::look(tx, &a, false).await? { Ok(f) => Ok(f.def), Err((m, _)) => field("formula", m) }
}
async fn add_h(ctx: Ctx, Json(b): Json<Body>) -> Result<(StatusCode, Json<Value>)> { let mut tx = ctx.tx().await?; let id = add(&mut tx, b).await?; let v = one(&mut tx, id).await?.1; tx.commit().await?; Ok((StatusCode::CREATED, Json(v))) }
async fn add(tx: &mut Tx, b: Body) -> Result<Uuid> {
    builder(tx)?; let source = b.source.unwrap_or_default(); if source.is_empty() { return field("source", "Which table is it for?"); } Source::open(tx, &source, &[], &[]).await?; alone(tx).await?;
    let name = b.name.unwrap_or_default(); let key = match b.key.filter(|k| !k.is_empty()) { Some(k) if valid(&k) => k, Some(_) => return field("key", "Use small letters, digits and _"), None => key_of(&name) };
    let l = of_table(tx, &source).await?; if l.len() as i64 >= super::KEPT { return bad("This table has as many formulas as it can hold"); }
    if l.iter().any(|d| d.key == key) { return Err(Error::Conflict(format!("This table already has a formula `{}`. Use another name", key))); }
    let editors = b.editors.flatten(); known_people(tx, &editors).await?; let d = sound(tx, &source, &key, &name, b.formula.as_deref().unwrap_or_default(), b.kind).await?;
    let id: Uuid = sqlx::query_scalar("insert into formulas (source, key, name, description, formula, kind, editors) values ($1, $2, $3, nullif($4, ''), $5, $6, $7) returning id").bind(&source).bind(&d.key).bind(&d.name).bind(b.description.unwrap_or_default().trim()).bind(&d.formula).bind(&d.kind).bind(editors).fetch_one(&mut *tx.c).await?; noted(tx, id, true).await?;
    events::emit(tx, Ev { verb: "created", object_type: "formula", object_id: id, board_id: None, title: Some(&d.name), data: json!({"source": source, "formula": d.formula}) }).await?; remember(tx, id, "added", None).await?; Ok(id)
}
/// One out of a file, by whoever may make one here.
pub async fn take(tx: &mut Tx, source: &str, k: &Value, name: &str, about: Option<&str>) -> Result<Uuid> { let s = |n: &str| k[n].as_str().map(String::from); add(tx, Body { source: Some(source.into()), key: s("key"), name: Some(name.into()), description: about.map(Into::into), formula: s("formula"), kind: s("kind"), editors: None, anyway: false }).await }
async fn row(tx: &mut Tx, id: Uuid) -> Result<Row> { sqlx::query_as(&format!("select {COLUMNS} from formulas where id = $1")).bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Formula")) }
fn state(r: &Row) -> Value { json!({"title": r.name, "body": r.description.clone().unwrap_or_default(), "formula": r.formula, "kind": r.kind}) }
/// Keeps every change in the history of the context, where it can be taken back.
async fn remember(tx: &mut Tx, id: Uuid, action: &str, before: Option<Value>) -> Result<()> {
    let r = row(tx, id).await?; let after = (action != "removed").then(|| state(&r)); if before.is_some() && before == after { return Ok(()); } let origin = match tx.who.source { "api" => "agent", "import" => "import", _ => "person" };
    sqlx::query("insert into context_history (about, kind, action, before, after, origin) values ($1, 'formula', $2, $3, $4, $5)").bind(format!("{}.{WITHIN}{}", r.source, r.key)).bind(action).bind(before).bind(after).bind(origin).execute(&mut *tx.c).await?; Ok(())
}
pub async fn need_edit(tx: &mut Tx, id: Uuid) -> Result<()> { let r = row(tx, id).await?; if may_edit(tx, &r) { Ok(()) } else { Err(Error::Forbidden("Only the people named for this formula can change it".into())) } }
/// Its description, written where the context shows it. The history of the note says what changed.
pub async fn describe(tx: &mut Tx, id: Uuid, text: &str) -> Result<()> {
    need_edit(tx, id).await?; let r = row(tx, id).await?; if r.description.as_deref().unwrap_or_default() == text { return Ok(()); }
    sqlx::query("update formulas set description = nullif($2, '') where id = $1").bind(id).bind(text).execute(&mut *tx.c).await?; events::emit(tx, Ev { verb: "updated", object_type: "formula", object_id: id, board_id: None, title: Some(&r.name), data: json!({"changes": {"description": {"from": r.description, "to": text}}}) }).await?; Ok(())
}
/// Back to how it was before a change, by the rules of any other change.
pub async fn back(tx: &mut Tx, id: Uuid, b: &Value, anyway: bool) -> Result<()> { let s = |k: &str| Some(b[k].as_str().unwrap_or_default().to_string()); change(tx, id, Body { source: None, key: None, name: s("title"), description: s("body"), formula: s("formula"), kind: s("kind"), editors: None, anyway }).await }
pub fn key_of(name: &str) -> String { let mut k: String = name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect(); while k.contains("__") { k = k.replace("__", "_"); } let k = k.trim_matches('_').chars().take(50).collect::<String>(); if k.is_empty() { "formula".into() } else if k.starts_with(|c: char| c.is_ascii_digit()) { format!("f_{k}") } else { k } }
/// Counts a change, or a formula that is new or gone, and notes whose it is: for links and mails that stand by the page of somebody else.
async fn noted(tx: &mut Tx, id: Uuid, new: bool) -> Result<()> {
    let n: i32 = sqlx::query_scalar("update formulas set version = version + $2 where id = $1 returning version").bind(id).bind(!new as i32).fetch_one(&mut *tx.c).await?; let agent = tx.who.agent.as_ref().map(|a| a.id);
    let done = sqlx::query("update formula_authors set n = $4 where formula_id = $1 and user_id is not distinct from $2 and agent_id is not distinct from $3").bind(id).bind(tx.who.user).bind(agent).bind(n).execute(&mut *tx.c).await?.rows_affected();
    if done == 0 { sqlx::query("insert into formula_authors (formula_id, user_id, agent_id, n) values ($1, $2, $3, $4)").bind(id).bind(tx.who.user).bind(agent).bind(n).execute(&mut *tx.c).await?; } Ok(())
}
/// Every kept formula behind a question, a report or a widget, with its version: named by it, read by another one, or reached through links. One that was deleted
/// counts until its key is taken again. Works with the rights of `tx`, so somebody who has to know all of them asks as the system.
pub async fn behind(tx: &mut Tx, source: &str, said: &Value) -> Result<Vec<(Uuid, i32)>> {
    let own = super::within(said); let mut found: Vec<(Uuid, i32)> = vec![]; let mut names = vec![]; named(said, &mut names); let mut open: HashMap<String, Option<Source>> = HashMap::new();
    let mut next: Vec<(String, String, bool)> = names.into_iter().map(|n| (source.to_string(), n, true)).collect(); let mut i = 0;
    while i < next.len() {
        let (at, name, top) = next[i].clone(); i += 1; let mut add = |s: &str, n: String, top: bool| if n.contains(WITHIN) && !next.iter().any(|x| x.0 == s && x.1 == n && x.2 == top) { next.push((s.into(), n, top)); };
        if let Some(k) = name.strip_prefix(WITHIN) {
            // What the question itself says about a key counts before what is kept, as when it is worked out.
            let refs = |f: &str| Formula::parse(f).map(|f| f.refs()).unwrap_or_default(); if let Some(d) = own.iter().find(|d| top && d.key == k) { for r in refs(&d.formula) { add(&at, r, true); } continue; }
            let row: Option<(Uuid, i32, String)> = sqlx::query_as("select id, version, formula from formulas where source = $1 and key = $2 order by deleted_at desc nulls first limit 1").bind(&at).bind(k).fetch_optional(&mut *tx.c).await?;
            if let Some((id, n, f)) = row { if !found.iter().any(|x| x.0 == id) { found.push((id, n)); } for r in refs(&f) { add(&at, r, top); } } continue;
        }
        if !open.contains_key(&at) { let s = match Source::open(tx, &at, &[], &[]).await { Ok(s) => Some(s), Err(e) if !e.parts().0.is_server_error() => None, Err(e) => return Err(e) }; open.insert(at.clone(), s); }
        let Some(src) = &open[&at] else { continue }; if let Some((to, rest)) = name.match_indices('.').find_map(|(p, _)| Some((src.link(tx, &name[..p])?, name[p + 1..].to_string()))) { add(to, rest, false); }
    }
    Ok(found)
}
/// Names of formulas anywhere in a setting: `sum:formula.a`, `-formula.a`, `{company_id.formula.a}`.
pub(super) fn named(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => for n in s.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.')).filter(|n| n.contains(WITHIN)) { if !out.iter().any(|o| o == n) { out.push(n.into()); } },
        Value::Array(l) => for x in l { named(x, out); }, Value::Object(m) => for (k, x) in m { named(&Value::String(k.clone()), out); named(x, out); }, _ => {}
    }
}
/// Nothing changes under a report without a word: what uses it is listed, and has to be accepted with `anyway`.
async fn unused(tx: &mut Tx, r: &Row, anyway: bool, act: &str) -> Result<()> {
    if anyway { return Ok(()); } let u = uses(tx, &r.source, &r.key).await?; if u["total"] == 0 { return Ok(()); }
    let l: Vec<&str> = u["data"].as_array().into_iter().flatten().filter_map(|x| x["name"].as_str()).take(5).collect(); let more = u["total"].as_i64().unwrap_or(0) - l.len() as i64;
    Err(Error::Conflict(format!("{} use{} it{}. Send `anyway` to {act} it all the same", if l.is_empty() { format!("{more} reports, dashboards or formulas") } else if more > 0 { format!("{} and {more} more", l.join(", ")) } else { l.join(", ") }, if l.len() == 1 && more == 0 { "s" } else { "" }, if act == "delete" { " and would stop working" } else { " and would show other figures" })))
}
async fn change_h(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Body>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; change(&mut tx, id, b).await?; let v = one(&mut tx, id).await?.1; tx.commit().await?; Ok(Json(v)) }
async fn change(tx: &mut Tx, id: Uuid, b: Body) -> Result<()> {
    alone(tx).await?; let (r, was) = one(tx, id).await?; if !may_edit(tx, &r) { return Err(Error::Forbidden("Only the people named for this formula can change it".into())); }
    if b.source.as_ref().is_some_and(|s| *s != r.source) || b.key.as_ref().is_some_and(|k| *k != r.key) { return bad("The table and the key of a formula stay as they are. Reports find it by them"); }
    if let Some(e) = &b.editors { if r.created_by != tx.who.user && tx.who.admin().is_err() { return Err(Error::Forbidden("Who may change it is up to the person who made it and to admins".into())); } known_people(tx, e).await?; }
    let d = sound(tx, &r.source, &r.key, b.name.as_deref().unwrap_or(&r.name), b.formula.as_deref().unwrap_or(&r.formula), match &b.kind { Some(k) if k.is_empty() => None, Some(k) => Some(k.clone()), None => r.kind.clone() }).await?;
    if d.formula != r.formula || d.kind != r.kind { unused(tx, &r, b.anyway, "change").await?; }
    sqlx::query("update formulas set name = $2, formula = $3, kind = $4, description = case when $5 then nullif($6, '') else description end, editors = case when $7 then $8 else editors end where id = $1").bind(id).bind(&d.name).bind(&d.formula).bind(&d.kind).bind(b.description.is_some()).bind(b.description.unwrap_or_default().trim()).bind(b.editors.is_some()).bind(b.editors.flatten()).execute(&mut *tx.c).await?; if d.formula != r.formula || d.kind != r.kind || d.name != r.name { noted(tx, id, false).await?; }
    remember(tx, id, "changed", Some(state(&r))).await?; let v = one(tx, id).await?.1; events::emit(tx, Ev { verb: "updated", object_type: "formula", object_id: id, board_id: None, title: Some(&d.name), data: json!({"changes": events::diff(&was, &v)}) }).await?; Ok(())
}
#[derive(Deserialize)] struct Sure { #[serde(default)] anyway: bool }
async fn remove_h(ctx: Ctx, Path(id): Path<Uuid>, Query(q): Query<Sure>) -> Result<StatusCode> {
    let mut tx = ctx.tx().await?; alone(&mut tx).await?; let (r, _) = one(&mut tx, id).await?; if !may_edit(&tx, &r) { return Err(Error::Forbidden("Only the people named for this formula can delete it".into())); } unused(&mut tx, &r, q.anyway, "delete").await?;
    noted(&mut tx, id, false).await?; remember(&mut tx, id, "removed", Some(state(&r))).await?; sqlx::query("update formulas set deleted_at = now() where id = $1").bind(id).execute(&mut *tx.c).await?; events::emit(&mut tx, Ev { verb: "deleted", object_type: "formula", object_id: id, board_id: None, title: Some(&r.name), data: json!({"source": r.source}) }).await?; tx.commit().await?; Ok(StatusCode::NO_CONTENT)
}
