//! For whoever runs the server: is it ready, and how is it doing.
use crate::{ctx::{App, Tx}, error::{Error, Result}};
use axum::{Json, Router, extract::State, http::{HeaderMap, StatusCode, header}, response::IntoResponse, routing::get};
use serde_json::{Value, json};
use subtle::ConstantTimeEq;

pub fn routes() -> Router<App> { Router::new().route("/ready", get(ready)).route("/metrics", get(metrics)) }

/// `/health` says the process runs; this says it can serve: the database answers and files can be stored.
async fn ready(State(app): State<App>) -> (StatusCode, Json<Value>) {
    let db = tokio::time::timeout(std::time::Duration::from_secs(3), sqlx::query("select 1").execute(&app.pool)).await.is_ok_and(|r| r.is_ok());
    let files = tokio::fs::metadata(&app.cfg.data_dir).await.is_ok_and(|m| m.is_dir() && !m.permissions().readonly());
    (if db && files { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE }, Json(json!({"ok": db && files, "database": db, "files": files})))
}

/// Counts for a monitoring system, in Prometheus' text format. Off until `METRICS_TOKEN` is set. No names, no organisations.
async fn metrics(State(app): State<App>, h: HeaderMap) -> Result<impl IntoResponse> {
    let Some(want) = &app.cfg.metrics_token else { return Err(crate::error::not_found("Metrics")) };
    let got = h.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer ")).unwrap_or("");
    if !bool::from(got.as_bytes().ct_eq(want.as_bytes())) { return Err(Error::Unauthorized); }
    let mut c = Tx::all_orgs(&app.pool).await?;
    let rows: Vec<(String, String, f64)> = sqlx::query_as("select * from (values
        ('sessions_active', 'People signed in and seen in the last 15 minutes', (select count(distinct user_id) from sessions where expires_at > now() and last_seen_at > now() - interval '15 minutes')::float8),
        ('events_waiting', 'Activity automations have yet to look at', (select count(*) from events where processed_at is null)::float8),
        ('events_waiting_seconds', 'Age of the oldest of those', (select coalesce(extract(epoch from now() - min(created_at)), 0) from events where processed_at is null)::float8),
        ('mail_queued', 'Email waiting to be sent', (select count(*) from email_outbox where status = 'queued')::float8),
        ('mail_failed', 'Email that could not be sent', (select count(*) from email_outbox where status = 'failed')::float8),
        ('webhooks_waiting', 'Webhook calls due', (select count(*) from webhook_deliveries where next_attempt_at <= now())::float8),
        ('database_bytes', 'Size of the database', pg_database_size(current_database())::float8)) v(name, help, value)").fetch_all(&mut *c).await?;
    let mut out = String::new(); let mut one = |n: &str, help: &str, v: f64| out += &format!("# HELP keystead_{n} {help}\n# TYPE keystead_{n} gauge\nkeystead_{n} {v}\n");
    for (n, help, v) in &rows { one(n, help, *v); }
    one("database_connections", "Open database connections of this process", app.pool.size().into()); one("database_connections_idle", "Those not in use", app.pool.num_idle() as f64); one("live_listeners", "Open pages receiving live updates from this process", app.live.receiver_count() as f64);
    Ok(([(header::CONTENT_TYPE, "text/plain; version=0.0.4; charset=utf-8")], out))
}
