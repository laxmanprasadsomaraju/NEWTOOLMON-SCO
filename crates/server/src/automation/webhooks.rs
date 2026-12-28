//! Outgoing webhooks: subscriptions, signed deliveries, and a queue that retries. Calls made by automations share it.
use super::worker::{Event, payload};
use crate::agents::later;
use crate::{ctx::{App, Ctx, Tx, Who, new_token}, egress::{self, Req}, error::{Error, Result, field, not_found}, platform::{self, mail::backoff, notify::{self, Notice}}, sealed};
use axum::{Json, Router, extract::{Path, Query}, http::StatusCode, routing::{get, patch, post}};
use hmac::{Hmac, Mac};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sha2::Sha256;
use std::time::Duration;
use uuid::Uuid;

const MAX_ATTEMPTS: i32 = 8;
/// Failed deliveries in a row after which a webhook is switched off.
const GIVE_UP: i32 = 20;

pub fn routes() -> Router<App> {
    Router::new().route("/webhooks", get(list).post(create)).route("/webhooks/{id}", patch(update).delete(remove)).route("/webhooks/{id}/deliveries", get(deliveries)).route("/webhooks/{id}/test", post(test))
}
const PUBLIC: &str = "to_jsonb(w) - 'org_id' - 'custom' - 'secret' - 'deleted_at'";

/// A board's editors manage its webhooks; organisation-wide ones are for admins.
async fn allowed(tx: &mut Tx, board: Option<Uuid>) -> Result<()> { match board { Some(b) => platform::need_board_editor(tx, b).await, None => tx.who.admin() } }
async fn own(tx: &mut Tx, id: Uuid) -> Result<Value> {
    let v: Option<Value> = sqlx::query_scalar(&format!("select {PUBLIC} from webhooks w where id = $1 and deleted_at is null")).bind(id).fetch_optional(&mut *tx.c).await?;
    let v = v.ok_or_else(|| not_found("Webhook"))?;
    allowed(tx, v["board_id"].as_str().and_then(|s| s.parse().ok())).await.map_err(|_| not_found("Webhook"))?;
    Ok(v)
}
/// `*`, `item.*` or `item.updated`.
fn check_events(e: &[String]) -> Result<()> {
    let word = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_lowercase() || c == '_');
    let ok = |s: &String| s == "*" || s.split_once('.').is_some_and(|(o, v)| word(o) && (v == "*" || word(v)));
    if e.is_empty() || e.len() > 50 || !e.iter().all(ok) { return field("events", "Use names like item.updated, item.* or *"); }
    Ok(())
}

#[derive(Deserialize)] struct ListQ { board_id: Option<Uuid> }
async fn list(ctx: Ctx, Query(q): Query<ListQ>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    let rows: Vec<Value> = sqlx::query_scalar(&format!("select {PUBLIC} from webhooks w where deleted_at is null and ($1::uuid is null or board_id = $1) and case when board_id is null then $2 else board_access(board_id) in ('owner','editor') end order by created_at")).bind(q.board_id).bind(ctx.who.admin().is_ok()).fetch_all(&mut *tx.c).await?;
    Ok(Json(json!({"total": rows.len(), "data": rows})))
}
fn all() -> Vec<String> { vec!["*".into()] }
#[derive(Deserialize)] struct New { url: String, #[serde(default = "all")] events: Vec<String>, #[serde(default)] board_id: Option<Uuid> }
async fn create(ctx: Ctx, Json(b): Json<New>) -> Result<(StatusCode, Json<Value>)> {
    let url = egress::check_url(&ctx.app, &b.url)?;
    check_events(&b.events)?;
    let mut tx = ctx.tx().await?;
    allowed(&mut tx, b.board_id).await?;
    let secret = new_token("whsec_");
    let id: Uuid = sqlx::query_scalar("insert into webhooks (url, secret, events, board_id) values ($1,$2,$3,$4) returning id").bind(url.as_str()).bind(sealed::seal(&ctx.app, &secret)?).bind(&b.events).bind(b.board_id).fetch_one(&mut *tx.c).await?;
    later::mark(&mut tx, "webhook", id).await?;
    platform::audit(&mut tx, "created", "webhook", id, url.host_str().unwrap_or(""), json!({"events": b.events})).await?;
    let mut v = own(&mut tx, id).await?;
    v["secret"] = secret.into(); // shown this once
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(v)))
}
async fn update(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Map<String, Value>>) -> Result<Json<Value>> {
    if let Some(k) = b.keys().find(|k| !["url", "events", "active"].contains(&k.as_str())) { return field(k, format!("`{k}` can't be changed")); }
    let url = match b.get("url") { Some(u) => Some(egress::check_url(&ctx.app, u.as_str().unwrap_or(""))?.to_string()), None => None };
    let events: Option<Vec<String>> = match b.get("events") { Some(e) => Some(serde_json::from_value(e.clone()).map_err(|_| Error::Field { field: "events".into(), message: "Must be a list".into() })?), None => None };
    if let Some(e) = &events { check_events(e)?; }
    let active = match b.get("active") { None => None, Some(Value::Bool(a)) => Some(*a), Some(_) => return field("active", "Must be true or false") };
    let mut tx = ctx.tx().await?;
    own(&mut tx, id).await?;
    sqlx::query("update webhooks set url = coalesce($2, url), events = coalesce($3, events), active = coalesce($4, active), failures = case when $4 then 0 else failures end where id = $1").bind(id).bind(url).bind(events).bind(active).execute(&mut *tx.c).await?;
    if later::takes_over(&b) { later::mark(&mut tx, "webhook", id).await?; }
    platform::audit(&mut tx, "updated", "webhook", id, "", json!({"fields": b.keys().collect::<Vec<_>>()})).await?;
    let v = own(&mut tx, id).await?;
    tx.commit().await?;
    Ok(Json(v))
}
async fn remove(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> {
    let mut tx = ctx.tx().await?;
    own(&mut tx, id).await?;
    sqlx::query("update webhooks set deleted_at = now(), active = false where id = $1").bind(id).execute(&mut *tx.c).await?;
    platform::audit(&mut tx, "deleted", "webhook", id, "", json!({})).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
async fn deliveries(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    own(&mut tx, id).await?;
    let rows: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', id, 'event_id', event_id, 'type', payload->>'type', 'payload', payload, 'status', status, 'attempts', attempts, 'next_attempt_at', next_attempt_at, 'delivered_at', delivered_at, 'error', error, 'created_at', created_at) from webhook_deliveries where webhook_id = $1 order by id desc limit 100").bind(id).fetch_all(&mut *tx.c).await?;
    Ok(Json(json!({"data": rows})))
}
/// Sends a ping right away and reports how it went.
async fn test(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    ctx.app.limits.take("webhook-test", &id.to_string(), 10, 60)?;
    let mut tx = ctx.tx().await?;
    own(&mut tx, id).await?;
    let body = json!({"type": "ping", "org_id": ctx.who.org, "created_at": chrono::Utc::now(), "webhook_id": id});
    let delivery: i64 = sqlx::query_scalar("insert into webhook_deliveries (webhook_id, payload, next_attempt_at, attempts) values ($1,$2,null,1) returning id").bind(id).bind(&body).fetch_one(&mut *tx.c).await?;
    let (url, secret): (String, String) = sqlx::query_as("select url, secret from webhooks where id = $1").bind(id).fetch_one(&mut *tx.c).await?;
    tx.commit().await?;
    let out = call(&ctx.app, delivery, &url, "POST", Some(&secret), &body).await;
    let mut tx = ctx.tx().await?;
    let (status, error) = (out.as_ref().ok().copied().or(out.as_ref().err().and_then(|e| e.0)), out.as_ref().err().map(|e| e.1.clone()));
    sqlx::query("update webhook_deliveries set status = $2, error = $3, delivered_at = case when $3::text is null then now() end where id = $1").bind(delivery).bind(status).bind(&error).execute(&mut *tx.c).await?;
    tx.commit().await?;
    Ok(Json(json!({"ok": out.is_ok(), "status": status, "error": error})))
}

// ── queue ──
fn wants(events: &[String], ev: &Event) -> bool { events.iter().any(|e| e == "*" || e.split_once('.').is_some_and(|(o, v)| o == ev.object_type && (v == "*" || v == ev.verb))) }
/// Queues an event for everyone subscribed to it, as seen with the rights of whoever created the subscription.
pub async fn enqueue(tx: &mut Tx, ev: &Event) -> Result<()> {
    if crate::privacy::paused(tx, Some(ev.object_id)).await? { return Ok(()); }
    let hooks: Vec<(Uuid, Vec<String>, Option<Uuid>)> = sqlx::query_as("select id, events, created_by from webhooks where active and deleted_at is null and (board_id is null or board_id = $1)").bind(ev.board_id).fetch_all(&mut *tx.c).await?;
    for (id, events, by) in hooks {
        if !wants(&events, ev) { continue; }
        let Some(who) = later::behind_if_on(tx, by, "webhook", id).await? else { continue };
        let me = platform::become_who(tx, who).await?;
        let mut rows = vec![json!({"object_type": ev.object_type, "object_id": ev.object_id, "board_id": ev.board_id, "title": ev.title, "data": ev.data})];
        platform::feed::redact(tx, &mut rows, true).await?;
        platform::become_who(tx, me).await?;
        if let Some(r) = rows.first() { sqlx::query("insert into webhook_deliveries (webhook_id, event_id, payload) values ($1,$2,$3)").bind(id).bind(ev.id).bind(payload(ev, &r["title"], &r["data"])).execute(&mut *tx.c).await?; }
    }
    Ok(())
}

/// `t=<unix>,v1=<hmac-sha256 of "t.body">`. The time is signed too, so receivers can refuse replays.
pub fn sign(secret: &str, t: i64, body: &[u8]) -> Result<String> {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).map_err(anyhow::Error::from)?;
    mac.update(format!("{t}.").as_bytes()); mac.update(body);
    Ok(format!("t={t},v1={}", hex::encode(mac.finalize().into_bytes())))
}
/// One attempt. Err carries the status, if there was an answer, and why it doesn't count as delivered.
async fn call(app: &App, delivery: i64, url: &str, method: &str, secret: Option<&str>, body: &Value) -> std::result::Result<i32, (Option<i32>, String)> {
    let method = method.parse().map_err(|_| (None, "Bad method".to_string()))?;
    let mut r = Req::new(method, url).header("x-keystead-delivery", delivery.to_string());
    if r.method != reqwest::Method::GET { r = r.json(body); }
    if let (Some(s), Some(b)) = (secret, &r.body) { let v = sealed::open(app, s).and_then(|s| sign(&s, chrono::Utc::now().timestamp(), b)).map_err(|e| (None, e.to_string()))?; r = r.header("x-keystead-signature", v); }
    if let Some(e) = body["type"].as_str() { r = r.header("x-keystead-event", e); }
    match egress::send(app, r).await {
        Ok(res) if (200..300).contains(&res.status) => Ok(res.status.into()),
        Ok(res) => Err((Some(res.status.into()), format!("Answered {}", res.status))),
        Err(e) => Err((None, e.parts().2)),
    }
}

type Due = (i64, Uuid, Option<Uuid>, Option<Uuid>, Option<Uuid>, String, String, Option<String>, Value, i32);
pub async fn run_due(app: &App) -> Result<()> {
    loop {
        // The claim is a lease: if this process dies mid-call, the delivery comes up again.
        let mut c = Tx::all_orgs(&app.pool).await?;
        let batch: Vec<Due> = sqlx::query_as("with due as (select d.id from webhook_deliveries d left join webhooks w on w.id = d.webhook_id where d.next_attempt_at <= now() and not org_held(d.org_id, w.board_id) and (d.webhook_id is null or (w.active and w.deleted_at is null)) order by d.next_attempt_at limit 20 for update of d skip locked),
            claimed as (update webhook_deliveries d set attempts = d.attempts + 1, next_attempt_at = now() + interval '2 minutes' from due where d.id = due.id returning d.*)
            select d.id, d.org_id, d.webhook_id, d.automation_id, d.alert_id, coalesce(w.url, d.url, a.chat_url, ''), d.method, w.secret, d.payload, d.attempts from claimed d left join webhooks w on w.id = d.webhook_id left join alerts a on a.id = d.alert_id").fetch_all(&mut *c).await?;
        c.commit().await?;
        if batch.is_empty() { return Ok(()); }
        for r in futures::future::join_all(batch.into_iter().map(|d| deliver(app, d))).await { r?; }
    }
}
async fn deliver(app: &App, (id, org, hook, automation, alert, url, method, secret, body, attempts): Due) -> Result<()> {
    if !crate::security::stops::sends(app, org).await? { let mut tx = Tx::begin(&app.pool, Who::system(org, "system")).await?; sqlx::query("update webhook_deliveries set attempts = attempts - 1, next_attempt_at = now() where id = $1").bind(id).execute(&mut *tx.c).await?; return tx.commit().await; }
    let url = if alert.is_some() { sealed::open(app, &url).unwrap_or_default() } else { url };
    let out = call(app, id, &url, &method, secret.as_deref(), &body).await;
    let mut tx = Tx::begin(&app.pool, Who::system(org, "system")).await?;
    // Always the webhook before its deliveries: several finish at once, one may switch the webhook off with all that wait, and somebody may be leaving just then.
    if let Some(h) = hook { sqlx::query("select 1 from webhooks where id = $1 for update").bind(h).execute(&mut *tx.c).await?; }
    let (status, why) = match out {
        Ok(s) => {
            sqlx::query("update webhook_deliveries set status = $2, delivered_at = now(), next_attempt_at = null, error = null where id = $1").bind(id).bind(s).execute(&mut *tx.c).await?;
            sqlx::query("update webhooks set failures = 0 where id = $1 and failures > 0").bind(hook).execute(&mut *tx.c).await?;
            return tx.commit().await;
        }
        Err(e) => e,
    };
    let gone = status == Some(410); // the receiver says: stop
    let last = attempts >= MAX_ATTEMPTS || gone;
    sqlx::query("update webhook_deliveries set status = $2, error = $3, next_attempt_at = case when $4 then null else now() + make_interval(secs => $5) end where id = $1").bind(id).bind(status).bind(&why).bind(last).bind(backoff(attempts)).execute(&mut *tx.c).await?;
    if let (true, Some(a)) = (last, automation) { sqlx::query("update automations set last_error = $2 where id = $1").bind(a).bind(format!("Webhook call gave up: {why}")).execute(&mut *tx.c).await?; }
    if let (true, Some(a)) = (last, alert) { sqlx::query("update alerts set last_error = $2 where id = $1").bind(a).bind(format!("The chat didn't accept the message: {why}")).execute(&mut *tx.c).await?; }
    if let Some(h) = hook {
        let off: Option<(Option<Uuid>, Option<Uuid>)> = sqlx::query_as("with f as (update webhooks set failures = failures + 1, active = active and not ($2 or failures + 1 >= $3) where id = $1 and active returning active, created_by, board_id) select created_by, board_id from f where not active").bind(h).bind(gone).bind(GIVE_UP).fetch_optional(&mut *tx.c).await?;
        if let Some((by, board)) = off {
            sqlx::query("update webhook_deliveries set next_attempt_at = null where webhook_id = $1 and next_attempt_at is not null").bind(h).execute(&mut *tx.c).await?;
            let (kind, object) = board.map_or(("webhook", h), |b| ("board", b));
            if let Some(u) = by { notify::notify(&mut tx, &[u], Notice { kind: "automation", title: "A webhook was switched off", body: Some(&format!("{url} kept failing: {why}. Fix it, then switch the webhook back on.")), object_type: kind, object_id: object }).await?; }
        }
    }
    tx.commit().await
}
pub async fn run_loop(app: App) {
    loop {
        if let Err(e) = run_due(&app).await { tracing::error!(error = ?e, "webhook worker"); }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}
