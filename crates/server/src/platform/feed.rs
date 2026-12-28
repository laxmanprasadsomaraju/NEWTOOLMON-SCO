//! Reading the event spine: activity feeds and the realtime stream, both filtered to what the caller may see.
use crate::{ctx::{App, Ctx, Tx}, error::Result};
use axum::{Json, Router, extract::{Query, State}, http::request::Parts, response::sse::{Event, KeepAlive, Sse}, routing::get};
use keystead_core::caps::{Access, Module};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::{HashMap, hash_map::Entry}, sync::Arc, time::Duration};
use tokio::{sync::broadcast::{Receiver, error::RecvError}, time::{Instant, timeout_at}};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/events", get(list)).route("/events/stream", get(stream)) }

fn uuid(v: &Value) -> Option<Uuid> { v.as_str().and_then(|s| s.parse().ok()) }

/// Removes what the caller may not see from event rows: whole events (`drop`), or just their content.
/// Restricted columns and cost figures go in either case.
pub async fn redact(tx: &mut Tx, rows: &mut Vec<Value>, drop: bool) -> Result<()> {
    let finance = tx.who.can(Module::Finance, Access::Read);
    let mut seen: HashMap<(String, Uuid), bool> = HashMap::new();
    let mut columns: HashMap<Uuid, Vec<String>> = HashMap::new();
    let mut keep = Vec::with_capacity(rows.len());
    for mut r in std::mem::take(rows) {
        let (kind, Some(id)) = (r["object_type"].as_str().unwrap_or("").to_string(), uuid(&r["object_id"])) else { continue };
        let board = uuid(&r["board_id"]);
        // All items of a board share its answer.
        let key = match board { Some(b) if kind == "item" => ("board".to_string(), b), _ => (kind, id) };
        let ok = match seen.get(&key) { Some(v) => *v, None => { let v = super::visible_in_history(tx, &key.0, key.1).await?; seen.insert(key, v); v } };
        if !ok {
            if drop { continue; }
            r["data"] = json!({}); r["title"] = Value::Null; r["redacted"] = true.into();
        } else {
            if !finance { strip(&mut r["data"], &["cost_rate", "unit_cost", "cost_total"]); }
            if let Some(b) = board {
                if let Entry::Vacant(e) = columns.entry(b) { e.insert(super::hidden_columns(tx, b).await?); }
                hide_cells(&mut r["data"], &columns[&b]);
            }
        }
        keep.push(r);
    }
    *rows = keep;
    Ok(())
}
fn strip(v: &mut Value, keys: &[&str]) {
    match v { Value::Object(m) => { m.retain(|k, _| !keys.contains(&k.as_str())); m.values_mut().for_each(|v| strip(v, keys)); } Value::Array(a) => a.iter_mut().for_each(|v| strip(v, keys)), _ => {} }
}
/// Drops restricted columns from an item event's payload, wherever the change is recorded.
pub fn hide_cells(data: &mut Value, hidden: &[String]) {
    if hidden.is_empty() { return; }
    if let Some(m) = data.get_mut("changes").and_then(Value::as_object_mut) { m.retain(|k, _| !hidden.iter().any(|h| k.strip_prefix("cells.") == Some(h))); }
    for part in ["after", "before"] { for c in ["cells", "computed"] { if let Some(m) = data.get_mut(part).and_then(|a| a.get_mut(c)).and_then(Value::as_object_mut) { m.retain(|k, _| !hidden.contains(k)); } } }
}

#[derive(Deserialize)] struct ListQ { object_type: Option<String>, object_id: Option<Uuid>, board_id: Option<Uuid>, before: Option<i64>, limit: Option<i64> }
async fn list(ctx: Ctx, Query(q): Query<ListQ>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    let kind = q.object_type.as_deref().map(super::updates::canonical);
    if let Some(b) = q.board_id { super::need_visible(&mut tx, "board", b).await?; }
    if let (Some(k), Some(id)) = (&kind, q.object_id) && !super::visible_in_history(&mut tx, k, id).await? { return Err(crate::error::not_found("That")); }
    let limit = q.limit.unwrap_or(50).clamp(1, 200) as usize;
    let (mut out, mut before) = (vec![], q.before);
    // Hidden events leave gaps, so keep reading until the page is full; bounded in case nearly everything is hidden.
    for _ in 0..10 {
        let mut rows: Vec<Value> = sqlx::query_scalar("select to_jsonb(e) - 'org_id' - 'processed_at' - 'depth' - 'cause_id' - 'attempts' || jsonb_build_object('actor_name', u.name, 'actor_color', u.color, 'actor_avatar_url', u.avatar_url, 'agent_name', g.name) from events e left join users u on u.id = e.actor_id left join agents g on g.id = e.agent_id
            where ($1::text is null or e.object_type = $1) and ($2::uuid is null or e.object_id = any(with_merged($2))) and ($3::uuid is null or e.board_id = $3) and ($4::bigint is null or e.id < $4) order by e.id desc limit $5")
            .bind(&kind).bind(q.object_id).bind(q.board_id).bind(before).bind(limit as i64).fetch_all(&mut *tx.c).await?;
        let n = rows.len();
        before = rows.last().and_then(|r| r["id"].as_i64()).filter(|_| n == limit);
        redact(&mut tx, &mut rows, true).await?;
        out.append(&mut rows);
        if out.len() > limit { out.truncate(limit); before = out.last().and_then(|r: &Value| r["id"].as_i64()); }
        if before.is_none() || out.len() == limit { break; }
    }
    Ok(Json(json!({"data": out, "next_before": before})))
}

struct Live { app: App, ctx: Ctx, parts: Parts, rx: Receiver<Arc<Value>>, recheck: Instant }
const RECHECK: Duration = Duration::from_secs(30);

/// Server-sent events. Access is evaluated per event, and the caller is re-authenticated every 30 seconds so a revoked
/// session or changed role takes effect on connections that are already open.
async fn stream(State(app): State<App>, ctx: Ctx, parts: Parts) -> impl axum::response::IntoResponse {
    let live = Live { rx: app.live.subscribe(), app, ctx, parts, recheck: Instant::now() + RECHECK };
    let s = futures::stream::unfold(live, |mut l| async move {
        loop {
            if Instant::now() >= l.recheck {
                // Asked afresh, not from what was worked out when the stream began.
                match crate::ctx::resolve(&mut l.parts, &l.app).await { Ok(c) if c.who.org == l.ctx.who.org => l.ctx = c, _ => return None }
                l.recheck = Instant::now() + RECHECK;
            }
            let v = match timeout_at(l.recheck, l.rx.recv()).await {
                Err(_) => continue,
                Ok(Err(RecvError::Closed)) => return None,
                // We fell behind and events were lost: tell the client to reload rather than let it drift.
                Ok(Err(RecvError::Lagged(_))) => return Some((Ok::<_, std::convert::Infallible>(Event::default().event("resync").data("{}")), l)),
                Ok(Ok(v)) => v,
            };
            // A door was shut or opened, or this person's access ended: that counts now, not in half a minute, and the page asks for everything again.
            let (kind, ours) = (v["object_type"].as_str().unwrap_or(""), uuid(&v["org_id"]) == Some(l.ctx.who.org));
            if ours && (kind == "org_stop" || kind == "member" && uuid(&v["object_id"]) == Some(l.ctx.user)) {
                match crate::ctx::resolve(&mut l.parts, &l.app).await { Ok(c) if c.who.org == l.ctx.who.org => l.ctx = c, _ => return None }
                return Some((Ok(Event::default().event("resync").data("{}")), l));
            }
            match admit(&l.ctx, &v).await {
                Ok(Some(out)) => return Some((Ok(Event::default().data(out.to_string())), l)),
                Ok(None) => {}
                Err(e) => tracing::warn!(error = ?e, "event stream"),
            }
        }
    });
    // `no-transform` keeps proxies from compressing the stream, which would hold events back until a buffer fills.
    ([("cache-control", "no-cache, no-transform"), ("x-accel-buffering", "no")], Sse::new(s).keep_alive(KeepAlive::new().interval(Duration::from_secs(15)).text("ping")))
}
async fn admit(ctx: &Ctx, v: &Value) -> Result<Option<Value>> {
    if uuid(&v["org_id"]) != Some(ctx.who.org) { return Ok(None); }
    if let Some(u) = v.get("user_id") {
        if uuid(u) != Some(ctx.user) { return Ok(None); }
    } else {
        let (kind, Some(id)) = (v["object_type"].as_str().unwrap_or(""), uuid(&v["object_id"])) else { return Ok(None) };
        let mut tx = ctx.tx().await?;
        let ok = match uuid(&v["board_id"]) { Some(b) if kind == "item" => super::visible_in_history(&mut tx, "board", b).await?, _ => super::visible_in_history(&mut tx, kind, id).await? };
        if !ok { return Ok(None); }
    }
    let mut out = v.clone();
    if let Some(m) = out.as_object_mut() { m.remove("org_id"); m.remove("user_id"); }
    Ok(Some(out))
}
