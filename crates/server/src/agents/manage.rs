//! Setting agents up, looking at what they do, and stopping them.
use super::TODAY;
use crate::{ctx::{App, Ctx, Tx, Who, hash_token, new_token}, error::{Error, Result, bad, field, not_found}, platform::{self, account::session_only}};
use axum::{Json, Router, extract::{Path, Query}, http::StatusCode, routing::{get, post}};
use chrono::{DateTime, Utc};
use keystead_core::{agents::{self as core, ACTS, AREAS, BUNDLES, Level, Rules, TEMPLATES}, caps::{Access, Module}, tools::TOOLS};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new().route("/agents", get(list).post(create)).route("/agents/check", post(check_h)).route("/agents/{id}", get(one).patch(update).delete(end)).route("/agents/{id}/key", post(key)).route("/agents/{id}/calls", get(calls)).route("/agents/{id}/connect", get(connect)).route("/agents/{id}/sees", get(sees_h))
        .route("/agent-templates", get(templates)).route("/bundle-templates", get(bundle_templates))
}

// ── galleries ──
#[derive(Deserialize)] struct Find { #[serde(default)] q: String }
/// Every word has to be somewhere; the best matches come first.
fn rank<T>(all: impl Iterator<Item = (String, String, T)>, q: &str) -> Vec<T> {
    let words: Vec<String> = q.to_lowercase().split_whitespace().map(Into::into).collect();
    let mut hits: Vec<(usize, T)> = all.filter_map(|(name, rest, t)| { let (n, r) = (name.to_lowercase(), rest.to_lowercase()); let mut s = 0; for w in &words { s += if n.contains(w.as_str()) { 3 } else if r.contains(w.as_str()) { 1 } else { return None }; } Some((s, t)) }).collect();
    hits.sort_by_key(|h| std::cmp::Reverse(h.0)); hits.into_iter().map(|h| h.1).collect()
}
async fn templates(ctx: Ctx, Query(f): Query<Find>) -> Json<Value> {
    let data = rank(TEMPLATES.iter().map(|t| (t.name.to_string(), format!("{} {} {}", t.about, t.words, t.key), t)), &f.q).into_iter().map(|t| { let mut v = t.show(); v["lacks"] = lacks(&ctx.who, &t.rules()); v }).collect::<Vec<_>>();
    Json(json!({"total": data.len(), "data": data, "areas": AREAS.iter().map(|a| json!({"key": a.0, "name": a.1, "about": a.2})).collect::<Vec<_>>(), "acts": ACTS.iter().map(|a| json!({"key": a.0, "name": a.1, "about": a.2})).collect::<Vec<_>>()}))
}
async fn bundle_templates(ctx: Ctx, Query(f): Query<Find>) -> Result<Json<Value>> {
    ctx.who.admin()?;
    let data: Vec<Value> = rank(BUNDLES.iter().map(|b| (b.1.to_string(), format!("{} {}", b.2, b.3), b)), &f.q).into_iter().map(|b| json!({"key": b.0, "name": b.1, "about": b.2, "grants": b.4.split(' ').collect::<Vec<_>>(), "reach": b.5, "words": grant_words(b.4.split(' '))})).collect();
    Ok(Json(json!({"total": data.len(), "data": data})))
}
/// What a set of grants opens, by what one can do with it.
fn grant_words<'a>(grants: impl Iterator<Item = &'a str> + Clone) -> Value {
    let at = |min: Access| -> Vec<&str> { Module::ALL.iter().filter(|m| grants.clone().filter_map(|g| g.split_once(':')).any(|(k, l)| k == m.key() && Access::of(l) >= min)).map(|m| if *m == Module::Admin { "Settings" } else { core::area_label(m.key()) }).collect() };
    let only: Vec<&str> = { let read = at(Access::Read); at(Access::Analytics).into_iter().filter(|a| !read.contains(a)).collect() };
    json!({"reports_only": only, "view": at(Access::Read), "change": at(Access::Write), "delete": at(Access::Full)})
}

// ── agents ──
const SHOW: &str = "select to_jsonb(a) - 'org_id' - 'custom' - 'deleted_at' || jsonb_build_object('user_name', u.name, 'approver_name', p.name, 'status', case when a.status <> 'ended' and a.expires_at <= now() then 'expired' else a.status end,
    'has_key', exists(select 1 from api_tokens t where t.agent_id = a.id and t.revoked_at is null), 'key_prefix', (select prefix from api_tokens t where t.agent_id = a.id and t.revoked_at is null limit 1),
    'today', (select jsonb_build_object('calls', d.calls, 'changes', d.changes) from agent_days d where d.agent_id = a.id and d.day = {TODAY}), 'waiting', (select count(*) from agent_requests r where r.agent_id = a.id and r.status = 'pending' and r.expires_at > now()),
    'companies', coalesce((select jsonb_agg(jsonb_build_object('id', c.id, 'name', c.name) order by c.name) from companies c where a.rules->'companies' ? c.id::text), '[]'), 'projects', coalesce((select jsonb_agg(jsonb_build_object('id', c.id, 'name', c.name) order by c.name) from projects c where a.rules->'projects' ? c.id::text), '[]'),
    'boards', coalesce((select jsonb_agg(jsonb_build_object('id', c.id, 'name', c.name) order by c.name) from boards c where a.rules->'boards' ? c.id::text and board_access(c.id) <> 'none'), '[]'))
    from agents a join users u on u.id = a.user_id left join users p on p.id = a.approver_id where a.deleted_at is null";
fn sql() -> String { SHOW.replace("{TODAY}", TODAY) }
/// People see their own agents; admins see everybody's. An agent sees itself and those of its person if it manages access.
fn mine(who: &Who) -> &'static str { if who.admin().is_ok() { "true" } else { "a.user_id = cur_user()" } }
fn dress(who: &Who, mut v: Value) -> Value {
    let rules: Rules = serde_json::from_value(v["rules"].clone()).unwrap_or_default(); v["words"] = rules.words();
    if v["user_id"] == json!(who.user) { v["lacks"] = lacks(who, &rules); } v
}
/// Areas where the person themselves may do less than the rules say, so the agent will get less.
fn lacks(who: &Who, r: &Rules) -> Value {
    let short: Vec<&str> = AREAS.iter().filter(|a| { let l = r.level(a.0); l > Level::None && !match a.0 { "reports" | "automation" => who.person_can(Module::Work, l.access()), "settings" | "access" | "privacy" => matches!(who.role.as_str(), "owner" | "admin"), k => Module::ALL.iter().find(|m| m.key() == k).is_none_or(|m| who.person_can(*m, l.access())) } }).map(|a| a.1).collect();
    json!(short)
}
async fn load(tx: &mut Tx, id: Uuid) -> Result<Value> { let q = format!("{} and a.id = $1 and {}", sql(), mine(&tx.who)); let v: Option<Value> = sqlx::query_scalar(&q).bind(id).fetch_optional(&mut *tx.c).await?; Ok(dress(&tx.who, v.ok_or_else(|| not_found("Agent"))?)) }

#[derive(Deserialize)] struct Q { #[serde(default)] all: bool, #[serde(default)] ended: bool }
async fn list(ctx: Ctx, Query(q): Query<Q>) -> Result<Json<Value>> {
    if q.all { ctx.who.admin()?; } let mut tx = ctx.tx().await?;
    let rows: Vec<Value> = sqlx::query_scalar(&format!("{} and {} {} order by a.status = 'ended', lower(a.name)", sql(), if q.all { "true" } else { "a.user_id = cur_user()" }, if q.ended { "" } else { "and a.status <> 'ended'" })).fetch_all(&mut *tx.c).await?;
    Ok(Json(json!({"total": rows.len(), "data": rows.into_iter().map(|v| dress(&ctx.who, v)).collect::<Vec<_>>()})))
}
async fn one(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; Ok(Json(load(&mut tx, id).await?)) }

#[derive(Deserialize, Default)] #[serde(deny_unknown_fields, default)]
struct Body { name: Option<String>, description: Option<String>, color: Option<String>, template: Option<String>, rules: Option<Value>, status: Option<String>, #[serde(deserialize_with = "present")] expires_at: Option<Option<DateTime<Utc>>>, #[serde(deserialize_with = "present")] approver_id: Option<Option<Uuid>>, /** Only for trying limits out: also look through the agent's eyes. */ sees: bool }
fn present<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<Option<T>>, D::Error> { Option::deserialize(d).map(Some) }
pub(super) fn read(v: Value) -> Result<Rules> { let r: Rules = serde_json::from_value(v).map_err(|e| Error::Field { field: "rules".into(), message: format!("These limits can't be read: {e}") })?; r.check().map_err(|(f, m)| Error::Field { field: format!("rules.{f}"), message: m })?; Ok(r) }

/// Everything a limit points to has to be there for the person themselves.
pub(super) async fn there(tx: &mut Tx, r: &Rules) -> Result<()> {
    for (name, kind, ids) in [("companies", "company", &r.companies), ("projects", "project", &r.projects), ("boards", "board", &r.boards)] { for id in ids { if !platform::visible(tx, kind, *id).await? { return field(&format!("rules.{name}"), "Something on this list isn't there, or you can't open it"); } } } Ok(())
}
async fn check(tx: &mut Tx, b: &Body, rules: Option<&Rules>) -> Result<()> {
    if let Some(n) = &b.name && (n.trim().is_empty() || n.chars().count() > 80) { return field("name", "Enter a name of up to 80 characters"); }
    if b.description.as_ref().is_some_and(|d| d.chars().count() > 500) { return field("description", "Keep it under 500 characters"); }
    if let Some(c) = &b.color && (c.len() != 7 || !c.starts_with('#') || !c[1..].chars().all(|c| c.is_ascii_hexdigit())) { return field("color", "Use a colour such as #5b5bd6"); }
    if let Some(Some(e)) = b.expires_at && e <= Utc::now() { return field("expires_at", "Choose a day that is still to come"); }
    if let Some(Some(p)) = b.approver_id && Some(p) != tx.who.user {
        let ok: bool = sqlx::query_scalar("select exists(select 1 from memberships where org_id = cur_org() and user_id = $1 and active and role in ('owner','admin'))").bind(p).fetch_one(&mut *tx.c).await?;
        if !ok { return field("approver_id", "Choose yourself, an owner or an admin"); }
    }
    let Some(r) = rules else { return Ok(()) }; there(tx, r).await?;
    // An agent can hand on what it has, not more.
    if let Some(g) = &tx.who.agent && !r.within(&g.rules) { return Err(g.no("An agent can't give another agent more than it has itself.".into())); }
    Ok(())
}
fn chosen(b: &Body) -> Result<Rules> {
    let t = match b.template.as_deref() { Some(k) => Some(core::template(k).ok_or_else(|| Error::Field { field: "template".into(), message: format!("There is no template `{k}`") })?), None => None };
    match (&b.rules, t) { (Some(r), _) => read(r.clone()), (None, Some(t)) => Ok(t.rules()), (None, None) => field("template", "Choose a template or set the limits yourself") }
}
/// The limits in words, and what they add up to for the person asking. Changes nothing.
async fn check_h(ctx: Ctx, Json(b): Json<Body>) -> Result<Json<Value>> {
    let r = chosen(&b)?; let mut tx = ctx.tx().await?; check(&mut tx, &b, Some(&r)).await?; let mut who = ctx.who.clone(); let id = Uuid::nil();
    who.agent = Some(std::sync::Arc::new(super::Agent { id, name: b.name.unwrap_or_default(), person: String::new(), approver: ctx.user, rules: r.clone(), expires_at: None, approved: None, assistant: false }));
    let tools = super::tools_for(&who); let sees = if b.sees { Some(platform::access::sees(&mut tx, who.clone(), SEES).await?) } else { None };
    Ok(Json(json!({"sees": sees, "rules": r, "words": r.words(), "lacks": lacks(&ctx.who, &r), "tools": tools.iter().map(|t| json!({"name": t.name, "title": t.title})).collect::<Vec<_>>()})))
}
const SEES: &[&str] = &["companies", "contacts", "deals", "projects", "boards", "documents", "agreements", "time_entries"];
/// The product through an agent's eyes, as its limits and its person's rights are now.
async fn sees_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let v = load(&mut tx, id).await?; let user = v["user_id"].as_str().and_then(|s| s.parse().ok());
    let who = super::behind(&mut tx, user, Some(id)).await?.ok_or_else(|| Error::Conflict("The person this agent works for has left".into()))?; let tools = super::tools_for(&who).len();
    Ok(Json(json!({"sees": platform::access::sees(&mut tx, who, SEES).await?, "tools": tools})))
}
async fn create(ctx: Ctx, Json(b): Json<Body>) -> Result<(StatusCode, Json<Value>)> {
    ctx.may("tokens")?; if ctx.who.role == "guest" { return Err(Error::Forbidden("Guests can't have agents".into())); }
    if b.name.is_none() { return field("name", "Name this agent, so you recognise it in the history"); }
    if b.status.is_some() { return field("status", "A new agent starts active"); }
    let r = chosen(&b)?; let mut tx = ctx.tx().await?; check(&mut tx, &b, Some(&r)).await?;
    let own: i64 = sqlx::query_scalar("select count(*) from agents where user_id = cur_user() and status <> 'ended' and deleted_at is null").fetch_one(&mut *tx.c).await?; if own >= 50 { return bad("You have 50 agents. End one you no longer use first."); }
    let days = b.template.as_deref().and_then(core::template).and_then(|t| t.days);
    let ends = match b.expires_at { Some(e) => e, None => days.map(|d| Utc::now() + chrono::Duration::days(d)) }; let ends = earliest(ends, &ctx);
    let id: Uuid = sqlx::query_scalar("insert into agents (user_id, name, description, color, template, rules, expires_at, approver_id) values (cur_user(), trim($1), $2, coalesce($3, '#5b5bd6'), $4, $5, $6, $7) returning id")
        .bind(&b.name).bind(&b.description).bind(&b.color).bind(&b.template).bind(json!(r)).bind(ends).bind(b.approver_id.flatten()).fetch_one(&mut *tx.c).await?;
    let v = load(&mut tx, id).await?; platform::audit(&mut tx, "created", "agent", id, v["name"].as_str().unwrap_or(""), json!({"rules": r, "template": b.template})).await?; tx.commit().await?;
    Ok((StatusCode::CREATED, Json(v)))
}
/// The person's own assistant, made the first time they ask something: it reads and changes nothing until they say otherwise.
pub(crate) async fn assistant(tx: &mut Tx) -> Result<Uuid> {
    const FIND: &str = "select id from agents where user_id = cur_user() and assistant and status <> 'ended' and deleted_at is null";
    if let Some(id) = sqlx::query_scalar(FIND).fetch_optional(&mut *tx.c).await? { return Ok(id); }
    let r = core::template("look-only").map(|t| t.rules()).unwrap_or_default();
    let new: Option<Uuid> = sqlx::query_scalar("insert into agents (user_id, name, description, template, rules, assistant) values (cur_user(), 'Assistant', 'Answers questions inside Keystead', 'look-only', $1, true) on conflict (org_id, user_id) where assistant and status <> 'ended' and deleted_at is null do nothing returning id").bind(json!(r)).fetch_optional(&mut *tx.c).await?;
    match new { Some(id) => { platform::audit(tx, "created", "agent", id, "Assistant", json!({"rules": r, "template": "look-only"})).await?; Ok(id) } None => Ok(sqlx::query_scalar(FIND).fetch_one(&mut *tx.c).await?) }
}
/// An agent can't outlive what the organisation allows its key.
fn earliest(e: Option<DateTime<Utc>>, ctx: &Ctx) -> Option<DateTime<Utc>> { match (e, ctx.policy.token_max_days.map(|d| Utc::now() + chrono::Duration::days(d))) { (Some(a), Some(b)) => Some(a.min(b)), (a, b) => a.or(b) } }

async fn update(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Body>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let old = load(&mut tx, id).await?; let before: Rules = serde_json::from_value(old["rules"].clone()).map_err(anyhow::Error::from)?;
    let owner = old["user_id"] == json!(ctx.user); let rules = b.rules.clone().map(read).transpose()?.map(|r| if old["assistant"] == true { r.careful() } else { r });
    if old["status"] == "ended" { return Err(Error::Conflict("This agent was ended. Set up a new one instead.".into())); }
    // An admin can rein in anybody's agent, but only the person can let it do more in their name.
    if !owner && (rules.as_ref().is_some_and(|r| !r.within(&before)) || b.approver_id.is_some() || b.expires_at.is_some_and(|e| old["expires_at"].as_str().and_then(|s| s.parse::<DateTime<Utc>>().ok()).is_some_and(|o| e.is_none_or(|e| e > o)))) { return Err(Error::Forbidden("Only the person it works for can let an agent do more".into())); }
    if let Some(s) = &b.status && !matches!(s.as_str(), "active" | "paused") { return field("status", "Use active or paused. To end it for good, delete it."); }
    if let Some(g) = &tx.who.agent && g.id == id && (rules.is_some() || b.approver_id.is_some() || b.expires_at.is_some()) { return Err(g.no("An agent can't change its own limits.".into())); }
    check(&mut tx, &b, rules.as_ref().filter(|_| owner)).await?;
    if let Some(r) = &rules && let Some(g) = &tx.who.agent && !r.within(&g.rules) { return Err(g.no("An agent can't give another agent more than it has itself.".into())); }
    let ends = b.expires_at.map(|e| earliest(e, &ctx));
    sqlx::query("update agents set name = coalesce(trim($2), name), description = coalesce($3, description), color = coalesce($4, color), rules = coalesce($5, rules), status = coalesce($6, status), expires_at = case when $7 then $8 else expires_at end, approver_id = case when $9 then $10 else approver_id end where id = $1")
        .bind(id).bind(&b.name).bind(&b.description).bind(&b.color).bind(rules.as_ref().map(|r| json!(r))).bind(&b.status).bind(ends.is_some()).bind(ends.flatten()).bind(b.approver_id.is_some()).bind(b.approver_id.flatten()).execute(&mut *tx.c).await?;
    // The key ends when the agent does.
    sqlx::query("update api_tokens t set expires_at = a.expires_at from agents a where a.id = $1 and t.agent_id = a.id and t.revoked_at is null").bind(id).execute(&mut *tx.c).await?;
    let v = load(&mut tx, id).await?; let mut d = crate::events::diff(&old, &v); if let Some(m) = d.as_object_mut() { m.retain(|k, _| matches!(k.as_str(), "name" | "description" | "rules" | "status" | "expires_at" | "approver_id")); }
    platform::audit(&mut tx, "updated", "agent", id, v["name"].as_str().unwrap_or(""), json!({"changes": d})).await?; tx.commit().await?;
    Ok(Json(v))
}
/// Ends it for good. What it did stays in the history under its name.
async fn end(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> {
    let mut tx = ctx.tx().await?; let v = load(&mut tx, id).await?;
    sqlx::query("update agents set status = 'ended' where id = $1").bind(id).execute(&mut *tx.c).await?;
    sqlx::query("update api_tokens set revoked_at = now() where agent_id = $1 and revoked_at is null").bind(id).execute(&mut *tx.c).await?;
    sqlx::query("update agent_requests set status = 'withdrawn', body = null, finished_at = now() where agent_id = $1 and status in ('pending','approved')").bind(id).execute(&mut *tx.c).await?;
    platform::audit(&mut tx, "ended", "agent", id, v["name"].as_str().unwrap_or(""), json!({})).await?; tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
/// Shown once. A new key replaces the one before.
async fn key(ctx: Ctx, Path(id): Path<Uuid>) -> Result<(StatusCode, Json<Value>)> {
    session_only(&ctx)?; ctx.may("tokens")?; let mut tx = ctx.tx().await?; let v = load(&mut tx, id).await?;
    if v["user_id"] != json!(ctx.user) { return Err(Error::Forbidden("Only the person it works for can make its key".into())); }
    if v["assistant"] == true { return Err(Error::Conflict("The assistant works inside Keystead and has no key. Set up another agent for a program of yours.".into())); }
    if v["status"] == "ended" || v["status"] == "expired" { return Err(Error::Conflict("This agent has ended".into())); }
    let token = new_token("ks_agt_"); let name = v["name"].as_str().unwrap_or("");
    sqlx::query("update api_tokens set revoked_at = now() where agent_id = $1 and revoked_at is null").bind(id).execute(&mut *tx.c).await?;
    sqlx::query("insert into api_tokens (org_id, user_id, name, token_hash, prefix, scope, expires_at, agent_id) select org_id, user_id, name, $2, $3, 'write', expires_at, id from agents where id = $1").bind(id).bind(hash_token(&token)).bind(&token[..14]).execute(&mut *tx.c).await?;
    platform::audit(&mut tx, "key_made", "agent", id, name, json!({})).await?; tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({"key": token, "connect": setups(&ctx.app.cfg.public_url, name, &token)}))))
}

#[derive(Deserialize)] struct CallQ { outcome: Option<String>, before: Option<i64>, after: Option<i64>, limit: Option<i64> }
/// What it did: calls and refusals, newest first, and what it changed.
async fn calls(ctx: Ctx, Path(id): Path<Uuid>, Query(q): Query<CallQ>) -> Result<Json<Value>> {
    if q.outcome.as_deref().is_some_and(|o| !matches!(o, "ok" | "failed" | "refused" | "asked")) { return field("outcome", "Use ok, failed, refused or asked"); }
    let mut tx = ctx.tx().await?; load(&mut tx, id).await?; let limit = q.limit.unwrap_or(50).clamp(1, 200);
    let rows: Vec<Value> = sqlx::query_scalar("select to_jsonb(c) - 'org_id' - 'agent_id' from agent_calls c where agent_id = $1 and ($2::text is null or outcome = $2) and ($3::bigint is null or id < $3) and ($4::bigint is null or id > $4) order by id desc limit $5").bind(id).bind(&q.outcome).bind(q.before).bind(q.after).bind(limit).fetch_all(&mut *tx.c).await?;
    let next = (rows.len() as i64 == limit).then(|| rows.last().map(|r| r["id"].clone())).flatten();
    let data: Vec<Value> = rows.into_iter().map(|mut r| { r["what"] = what(r["method"].as_str().unwrap_or(""), r["path"].as_str().unwrap_or("")).into(); r }).collect();
    let days: Value = sqlx::query_scalar(&format!("select coalesce(jsonb_agg(jsonb_build_object('day', day, 'calls', calls, 'changes', changes) order by day desc), '[]') from agent_days where agent_id = $1 and day > {TODAY} - 30")).bind(id).fetch_one(&mut *tx.c).await?;
    let mut changes: Vec<Value> = sqlx::query_scalar("select to_jsonb(e) - 'org_id' - 'processed_at' - 'depth' - 'cause_id' - 'attempts' from events e where agent_id = $1 order by id desc limit $2").bind(id).bind(limit).fetch_all(&mut *tx.c).await?;
    platform::feed::redact(&mut tx, &mut changes, false).await?;
    for c in &mut changes { let id = c["object_id"].as_str().and_then(|s| s.parse().ok()).unwrap_or_default(); c["url"] = platform::path_of(c["object_type"].as_str().unwrap_or(""), id, c["board_id"].as_str().and_then(|s| s.parse().ok())).into(); }
    Ok(Json(json!({"data": data, "next_before": next, "days": days, "changes": changes})))
}
/// A call by the name of the tool that makes it, which says more than a path.
fn what(method: &str, path: &str) -> String {
    let seg: Vec<&str> = path.split('/').collect();
    let t = TOOLS.iter().find(|t| { let p: Vec<&str> = t.path.split('/').collect(); t.name != "call_api" && t.method == method && p.len() == seg.len() && p.iter().zip(&seg).all(|(a, b)| a.starts_with('{') || a == b) });
    match t { Some(t) => match seg[..] { ["", "r", r, ..] => format!("{} · {}", t.title, platform::resource_for(r).map_or(r, |x| x.label)), _ => t.title.into() }, None => format!("{method} {path}") }
}
async fn connect(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let v = load(&mut tx, id).await?; Ok(Json(json!({"setups": setups(&ctx.app.cfg.public_url, v["name"].as_str().unwrap_or(""), "YOUR_KEY")}))) }
/// Settings to paste, by the kind of program they are for. No program is named: they share a few formats.
fn setups(public: &str, name: &str, key: &str) -> Value {
    let base = public.trim_end_matches('/'); let mcp = format!("{base}/api/v1/mcp"); let slug: String = name.to_lowercase().split(|c: char| !c.is_ascii_alphanumeric()).filter(|s| !s.is_empty()).collect::<Vec<_>>().join("-"); let slug = if slug.is_empty() { "keystead".to_string() } else { format!("keystead-{slug}") };
    let pretty = |v: Value| serde_json::to_string_pretty(&v).unwrap_or_default(); let auth = format!("Bearer {key}");
    json!([
        {"key": "http", "name": "Assistant with a settings file", "about": "Most assistants and editors read a list called mcpServers.", "language": "json", "text": pretty(json!({"mcpServers": {&slug: {"type": "http", "url": mcp, "headers": {"Authorization": auth}}}}))},
        {"key": "servers", "name": "Editor with a servers list", "about": "Some editors call the list servers.", "language": "json", "text": pretty(json!({"servers": {&slug: {"type": "http", "url": mcp, "headers": {"Authorization": auth}}}}))},
        {"key": "stdio", "name": "Assistant that starts a program", "about": "For assistants that can't reach a web address themselves. Needs the command-line tool.", "language": "json", "text": pretty(json!({"mcpServers": {&slug: {"command": "keystead", "args": ["mcp"], "env": {"KEYSTEAD_URL": base, "KEYSTEAD_TOKEN": key}}}}))},
        {"key": "address", "name": "Address and key", "about": "For assistants that ask for them in a form.", "language": "text", "text": format!("Address: {mcp}\nHeader:  Authorization: {auth}")},
        {"key": "cli", "name": "Command line", "about": "For scripts and terminals.", "language": "sh", "text": format!("export KEYSTEAD_URL={base}\nexport KEYSTEAD_TOKEN={key}\nkeystead whoami")},
        {"key": "rest", "name": "Any program", "about": "Plain requests, from any language.", "language": "sh", "text": format!("curl {base}/api/v1/auth/me -H \"Authorization: {auth}\"")}
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn templates_are_found_by_what_people_call_them() {
        let f = |q: &str| rank(TEMPLATES.iter().map(|t| (t.name.to_string(), format!("{} {}", t.about, t.words), t.key)), q);
        assert_eq!(f("invoice reminder")[0], "finance"); assert_eq!(f("").len(), TEMPLATES.len()); assert!(f("zebra").is_empty()); assert_eq!(f("project manager")[0], "project-manager");
    }
}
