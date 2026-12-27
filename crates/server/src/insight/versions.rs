//! What dashboards and saved reports were before: one version per change, who made it and through what, in words, to compare and to go back to.
use super::dashboards;
use crate::{ctx::{App, Ctx, Tx, Who}, error::{Error, Result, not_found}, platform, security};
use keystead_core::registry::REGISTRY;
use axum::{Json, Router, extract::{Path, Query}, routing::{get, post}};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/history/{kind}/{id}", get(list_h)).route("/history/{kind}/{id}/{n}", get(one_h)).route("/history/{kind}/{id}/{n}/restore", post(restore_h)) }

/// How many are kept of one page and for how long. The latest ten always stay.
const MOST: i64 = 200; const DAYS: i32 = 400;

/// Notes that something changed. The version itself is written when the transaction ends, so many small steps are one.
pub fn touch(tx: &mut Tx, kind: &'static str, id: Uuid) { if !tx.touched.contains(&(kind, id)) { tx.touched.push((kind, id)); } }
pub fn restored(tx: &mut Tx, kind: &'static str, id: Uuid, words: String) { touch(tx, kind, id); tx.restored = Some(words); }

/// Last step of a transaction: writes a version for whatever is different now.
pub async fn write(tx: &mut Tx) -> Result<()> {
    for (kind, id) in std::mem::take(&mut tx.touched) {
        // Two people at once take turns, so numbers and comparisons hold.
        sqlx::query("select pg_advisory_xact_lock(hashtextextended($1::text, 32))").bind(id).execute(&mut *tx.c).await?;
        let Some(new): Option<Value> = sqlx::query_scalar("select report_snapshot($1, $2)").bind(kind).bind(id).fetch_one(&mut *tx.c).await? else { continue };
        type Last = (Uuid, i32, String, Option<Uuid>, String, Option<String>, bool, Value); let last: Option<Last> = sqlx::query_as("select id, n, action, created_by, source, through, updated_at > now() - interval '10 minutes', snapshot from report_versions where object_type = $1 and object_id = $2 order by n desc limit 1").bind(kind).bind(id).fetch_optional(&mut *tx.c).await?;
        let back = tx.restored.take(); let (words, moved) = match &last { Some(l) => said(&l.7, &new), None => (vec!["Created".into()], false) }; if words.is_empty() { continue; }
        let (through, agent) = security::through_of(&tx.who); let source = match tx.who.source { "api" if agent => "agent", "api" => "token", s => s }.to_string(); let action = if back.is_some() { "restored" } else if last.is_none() { "created" } else if moved { "moved" } else { "changed" };
        // Pushing widgets around is one change until something else happens.
        if let Some((v, _, a, by, s, t, true, _)) = &last && moved && back.is_none() && a == "moved" && *by == tx.who.user && *s == source && *t == through { sqlx::query("update report_versions set snapshot = $2 where id = $1").bind(v).bind(&new).execute(&mut *tx.c).await?; continue; }
        sqlx::query("insert into report_versions (object_type, object_id, n, source, through, action, words, snapshot) values ($1, $2, $3, $4, $5, $6, $7, $8)").bind(kind).bind(id).bind(last.as_ref().map_or(1, |l| l.1 + 1)).bind(&source).bind(&through).bind(action).bind(back.map_or(words, |b| vec![b])).bind(&new).execute(&mut *tx.c).await?;
        if action != "moved" { super::stand::changed(tx, kind, id, last.as_ref().map_or(1, |l| l.1 + 1)).await?; }
        sqlx::query("delete from report_versions where object_type = $1 and object_id = $2 and n < $3 - 10 and (n <= $3 - $4 or created_at < now() - make_interval(days => $5))").bind(kind).bind(id).bind(last.as_ref().map_or(1, |l| l.1 as i64 + 1)).bind(MOST).bind(DAYS).execute(&mut *tx.c).await?;
    }
    Ok(())
}

fn title(w: &Value) -> String { match w["title"].as_str().map(str::trim).filter(|t| !t.is_empty()) { Some(t) => format!("“{t}”"), None => format!("a {}", dashboards::kind(w["type"].as_str().unwrap_or_default()).map_or("widget".into(), |k| k.label.to_lowercase())) } }
/// Settings that differ, by the name people know them under.
fn parts(a: &Value, b: &Value) -> Vec<&'static str> {
    let (none, mut out) = (Map::new(), vec![]); let (x, y) = (a.as_object().unwrap_or(&none), b.as_object().unwrap_or(&none));
    for k in x.keys().chain(y.keys()) { if x.get(k).unwrap_or(&Value::Null) != y.get(k).unwrap_or(&Value::Null) { let w = match k.as_str() { "look" => "look", "query" | "source" | "filter" | "metric" | "report" | "board_id" | "goal_id" | "second" | "third" | "metric_group" => "data", "filters" => "what it starts with", "controls" | "reach" => "filters", "table" | "columns" | "sort" => "table", "records" => "records behind it", "refresh" => "refresh", "content" | "text" => "text", "target" | "lines" | "notes" | "max" => "targets and lines", _ => "settings" }; if !out.contains(&w) { out.push(w); } } }
    out
}
/// What is different, in words, and whether it is only where things stand.
fn said(a: &Value, b: &Value) -> (Vec<String>, bool) {
    let mut out = vec![]; if a["name"] != b["name"] { out.push(format!("Renamed from “{}” to “{}”", a["name"].as_str().unwrap_or_default(), b["name"].as_str().unwrap_or_default())); }
    if a["description"].as_str().unwrap_or_default() != b["description"].as_str().unwrap_or_default() { out.push("Changed the description".into()); }
    if a["type"] != b["type"] { out.push(format!("Shown as {} instead of {}", b["type"].as_str().unwrap_or_default().replace('_', " "), a["type"].as_str().unwrap_or_default().replace('_', " "))); } let p = parts(&a["settings"], &b["settings"]); if !p.is_empty() { out.push(format!("Changed {}", p.join(", "))); }
    let by = |v: &Value| -> BTreeMap<String, Value> { v["widgets"].as_array().into_iter().flatten().map(|w| (w["id"].as_str().unwrap_or_default().to_string(), w.clone())).collect() }; let (old, new) = (by(a), by(b)); let mut moved = 0;
    for (k, w) in &new { match old.get(k) { None => out.push(format!("Added {}", title(w))), Some(o) => { let mut what = parts(&o["settings"], &w["settings"]); if o["type"] != w["type"] { what.insert(0, "kind"); }
    if o["title"] != w["title"] { what.insert(0, "title"); }
    if !what.is_empty() { out.push(format!("Changed {}: {}", title(w), what.join(", "))); }
    if ["x", "y", "w", "h"].iter().any(|k| o[k] != w[k]) { moved += 1; } } } }
    for (k, w) in &old { if !new.contains_key(k) { out.push(format!("Removed {}", title(w))); } }
    let only = out.is_empty() && moved > 0; if moved > 0 { out.push(if moved == 1 { "Moved or resized one widget".into() } else { format!("Moved or resized {moved} widgets") }); }
    if out.len() > 12 { let n = out.len() - 12; out.truncate(12); out.push(format!("and {n} more")); } (out, only)
}

/// History shows what was taken out again, so it is for people who may change the page. Someone who works with some clients only finds what they made
/// themselves and what it was right before: anything else may name clients they never see. For an agent with limits the words of a change count too,
/// so neither side of it may name anything outside them.
const OWN: &str = "(not $4 or created_by = cur_user() or exists (select 1 from report_versions y where y.object_type = v.object_type and y.object_id = v.object_id and y.n = v.n + 1 and y.created_by = cur_user())) and (not agent_scoped() or not exists (select 1 from report_versions y where y.object_type = v.object_type and y.object_id = v.object_id and y.n in (v.n, v.n - 1) and names_outside(y.snapshot::text)))";
fn ids(v: &Value, out: &mut HashSet<Uuid>) { match v { Value::String(s) => out.extend(s.split(|c: char| !c.is_ascii_hexdigit() && c != '-').filter_map(|p| p.parse::<Uuid>().ok())), Value::Array(l) => l.iter().for_each(|x| ids(x, out)), Value::Object(m) => for (k, x) in m { ids(&json!(k), out); ids(x, out); }, _ => {} } }
fn named(v: &Value) -> HashSet<Uuid> { let mut s = HashSet::new(); ids(&v["settings"], &mut s); for w in v["widgets"].as_array().into_iter().flatten() { ids(&w["settings"], &mut s); } s }
/// Does an old version lead to a record, board or list the caller may not open, that the page of today doesn't name?
async fn closed(tx: &mut Tx, old: &Value, now: &Value) -> Result<bool> {
    let there = named(now); let l: Vec<Uuid> = named(old).into_iter().filter(|i| !there.contains(i)).collect(); if l.is_empty() || tx.who.system { return Ok(false); }
    let tables = REGISTRY.iter().map(|r| r.key).chain(["boards", "items", "groups", "columns", "views"]).collect::<BTreeSet<_>>(); let sql = tables.iter().map(|t| format!("select '{t}'::text, id from {t} where id = any($1)")).collect::<Vec<_>>().join(" union all ");
    // Looked for with the organisation's eyes: a private board doesn't even exist for those outside it.
    let me = platform::become_who(tx, Who::system(tx.who.org, "system")).await?; let found: Vec<(String, Uuid)> = sqlx::query_as(&sql).bind(&l).fetch_all(&mut *tx.c).await?; platform::become_who(tx, me).await?; for (k, i) in found { if !platform::visible_in_history(tx, &k, i).await? { return Ok(true); } } Ok(false)
}
async fn may(tx: &mut Tx, kind: &str, id: Uuid) -> Result<&'static str> { let k = match kind { "dashboard" => "dashboard", "saved_report" => "saved_report", _ => return Err(not_found("History")) }; platform::can_edit(tx, k, id).await?; Ok(k) }
#[derive(Deserialize)] struct Page { #[serde(default)] before: Option<i32>, #[serde(default)] limit: Option<i64> }
async fn list_h(ctx: Ctx, Path((kind, id)): Path<(String, Uuid)>, Query(p): Query<Page>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let k = may(&mut tx, &kind, id).await?;
    let l: Vec<Value> = sqlx::query_scalar(&format!("select jsonb_build_object('n', n, 'at', updated_at, 'by', created_by, 'by_name', (select name from users u where u.id = v.created_by), 'source', source, 'through', through, 'action', action, 'words', words) from report_versions v where object_type = $1 and object_id = $2 and ($3::int is null or n < $3) and {OWN} order by n desc limit $5")).bind(k).bind(id).bind(p.before).bind(tx.who.limited()).bind(p.limit.unwrap_or(50).clamp(1, 200)).fetch_all(&mut *tx.c).await?;
    let now: Option<i32> = sqlx::query_scalar("select max(n) from report_versions where object_type = $1 and object_id = $2").bind(k).bind(id).fetch_one(&mut *tx.c).await?;
    Ok(Json(json!({"data": l, "now": now, "kept": {"versions": MOST, "days": DAYS}})))
}
async fn at(tx: &mut Tx, k: &str, id: Uuid, n: i32) -> Result<Value> { sqlx::query_scalar(&format!("select snapshot from report_versions v where object_type = $1 and object_id = $2 and n = $3 and {OWN}")).bind(k).bind(id).bind(n).bind(tx.who.limited()).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Version")) }
#[derive(Deserialize)] struct Against { /** Another version, or left out for how it is now. */ #[serde(default)] with: Option<i32> }
/// One version, and what is different from it to another one or to now.
async fn one_h(ctx: Ctx, Path((kind, id, n)): Path<(String, Uuid, i32)>, Query(a): Query<Against>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let k = may(&mut tx, &kind, id).await?; let v = at(&mut tx, k, id, n).await?;
    let now = today(&mut tx, k, id).await?; let other = match a.with { Some(m) => at(&mut tx, k, id, m).await?, None => now.clone() }; let changes = said(&v, &other).0;
    if closed(&mut tx, &v, &now).await? { return Ok(Json(json!({"n": n, "snapshot": null, "closed": CLOSED, "with": a.with, "changes": changes}))); }
    Ok(Json(json!({"n": n, "snapshot": v, "with": a.with, "changes": changes})))
}
const CLOSED: &str = "This version shows or filters by something you may not open. Somebody who may can go back to it.";
async fn today(tx: &mut Tx, k: &str, id: Uuid) -> Result<Value> { Ok(sqlx::query_scalar::<_, Option<Value>>("select report_snapshot($1, $2)").bind(k).bind(id).fetch_one(&mut *tx.c).await?.unwrap_or_default()) }
/// What going back would change, in words, for whoever has to say yes to it.
pub async fn would(tx: &mut Tx, kind: &str, id: Uuid, n: i32) -> Result<Vec<String>> { let k = may(tx, kind, id).await?; let v = at(tx, k, id, n).await?; let is = today(tx, k, id).await?; if closed(tx, &v, &is).await? { return Err(Error::Forbidden(CLOSED.into())); } Ok(said(&is, &v).0) }
/// Makes the page what it was. That is a new version itself, so it can be undone the same way.
async fn restore_h(ctx: Ctx, Path((kind, id, n)): Path<(String, Uuid, i32)>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let k = may(&mut tx, &kind, id).await?; let v = at(&mut tx, k, id, n).await?; let now: i32 = sqlx::query_scalar("select max(n) from report_versions where object_type = $1 and object_id = $2").bind(k).bind(id).fetch_one(&mut *tx.c).await?;
    let is = today(&mut tx, k, id).await?; if closed(&mut tx, &v, &is).await? { return Err(Error::Forbidden(CLOSED.into())); }
    if n == now && is == v { return Err(Error::Bad("It is like that already".into())); }
    if k == "dashboard" {
        sqlx::query("update dashboards set name = $2, description = $3, settings = $4 where id = $1").bind(id).bind(v["name"].as_str()).bind(v["description"].as_str()).bind(&v["settings"]).execute(&mut *tx.c).await?;
        let ids: Vec<Uuid> = v["widgets"].as_array().into_iter().flatten().filter_map(|w| w["id"].as_str()?.parse().ok()).collect(); sqlx::query("update widgets set deleted_at = now() where dashboard_id = $1 and deleted_at is null and id <> all($2)").bind(id).bind(&ids).execute(&mut *tx.c).await?;
        for w in v["widgets"].as_array().into_iter().flatten() {
            sqlx::query("insert into widgets as o (id, dashboard_id, type, title, settings, x, y, w, h) select ($2->>'id')::uuid, $1, $2->>'type', $2->>'title', $2->'settings', ($2->>'x')::int, ($2->>'y')::int, ($2->>'w')::int, ($2->>'h')::int on conflict (id) do update set type = excluded.type, title = excluded.title, settings = excluded.settings, x = excluded.x, y = excluded.y, w = excluded.w, h = excluded.h, deleted_at = null where o.dashboard_id = $1").bind(id).bind(w).execute(&mut *tx.c).await?;
        }
    } else { sqlx::query("update saved_reports set name = $2, description = $3, type = $4, settings = $5 where id = $1").bind(id).bind(v["name"].as_str()).bind(v["description"].as_str()).bind(v["type"].as_str()).bind(&v["settings"]).execute(&mut *tx.c).await?; }
    restored(&mut tx, k, id, format!("Went back to version {n}")); let name = v["name"].as_str().unwrap_or_default().to_string(); platform::audit(&mut tx, "went_back", k, id, &name, json!({"version": n})).await?; tx.commit().await?;
    Ok(Json(json!({"restored": n, "undo": now, "note": format!("To undo this, restore version {now}.")})))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn changes_in_words() {
        let a = json!({"name": "A", "description": null, "settings": {"look": {}}, "widgets": [{"id": "1", "type": "bar", "title": "One", "settings": {"look": {"top": 3}}, "x": 0}, {"id": "2", "type": "text", "title": "", "settings": {}, "x": 1}]}); let mut b = a.clone(); assert_eq!(said(&a, &b), (vec![], false));
        b["widgets"][0]["x"] = json!(4); assert_eq!(said(&a, &b), (vec!["Moved or resized one widget".to_string()], true));
        b["name"] = json!("B"); b["widgets"][0]["settings"]["look"]["top"] = json!(5); b["widgets"][1] = json!({"id": "3", "type": "pie", "title": "Three", "settings": {}, "x": 1}); assert_eq!(said(&a, &b).0, ["Renamed from “A” to “B”", "Changed “One”: look", "Added “Three”", "Removed a text", "Moved or resized one widget"]);
    }
}
