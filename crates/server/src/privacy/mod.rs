//! Privacy: requests from people, finding, exporting and erasing what is held about them, restriction, retention,
//! holds, the processing register and the breach log. Admins only, apart from the public request page.
pub mod again; pub mod erase; pub mod export; pub mod files; pub mod keep; pub mod map; pub mod person; pub mod places; pub mod public; pub mod requests; pub mod restrict; pub mod retention; mod mirror; mod signers;

use crate::{ctx::{App, Ctx, Tx}, error::{Result, field}, platform};
use axum::{Json, Router, extract::Path, http::{StatusCode, header}, response::{IntoResponse, Response}, routing::{delete, get, post}};
use chrono::{DateTime, Utc};
use keystead_core::registry::Resource;
use person::Person;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new()
        .route("/privacy/find", post(find)).route("/privacy/export", post(export_h)).route("/privacy/erase-preview", post(preview)).route("/privacy/erase", post(erase_h))
        .route("/privacy/requests/{id}/carry-out", post(carry_out)).route("/privacy/requests/{id}/refuse", post(refuse))
        .route("/privacy/restrictions", get(restrictions).post(restrict_h)).route("/privacy/restrictions/{id}", delete(lift))
        .route("/privacy/retention/{id}/preview", post(retention_preview)).route("/privacy/breaches", get(breaches))
        .route("/privacy/options", get(options)).route("/privacy/register.csv", get(register)).route("/privacy/services", get(services))
        .route("/public/privacy/{slug}", get(public::page).post(public::ask))
        .route("/public/privacy/requests/{token}", get(public::status)).route("/public/privacy/requests/{token}/code", post(public::code))
        .route("/public/privacy/requests/{token}/confirm", post(public::confirm)).route("/public/privacy/requests/{token}/download", post(public::download))
}
pub fn spawn(app: &App) {
    let app = app.clone();
    tokio::spawn(async move { loop { if let Err(e) = run_due(&app).await { tracing::error!(error = ?e, "privacy jobs failed"); } tokio::time::sleep(std::time::Duration::from_secs(900)).await; } });
}
/// Retention for rules that are switched on, requests nobody confirmed, and stored bytes without a row.
pub async fn run_due(app: &App) -> Result<i64> {
    let mut c = Tx::all_orgs(&app.pool).await?;
    sqlx::query("delete from privacy_requests where status = 'unconfirmed' and created_at < now() - interval '7 days'").execute(&mut *c).await?;
    c.commit().await?;
    let n = retention::run_due(app).await?;
    files::sweep(app).await?;
    Ok(n)
}

// ── rules on the generic records ──
pub async fn before_write(tx: &mut Tx, r: &Resource, b: &mut Map<String, Value>, old: Option<&Value>) -> Result<()> {
    match r.key {
        "privacy_requests" => requests::before_write(tx, b, old).await,
        "retention_rules" => retention::before_write(b, old),
        "legal_holds" => keep::check(b, old),
        "suppressions" => match b.get("email").and_then(Value::as_str) { Some(e) if !crate::auth::valid_email(e.trim()) => field("email", "Enter a valid email address"), _ => Ok(()) },
        "breaches" => { for p in b.get("places").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) { places::known("places", p)?; } Ok(()) }
        _ => Ok(()),
    }
}

// ── one person ──
#[derive(Deserialize)] struct Subject { #[serde(default)] email: Option<String>, #[serde(default)] contact_id: Option<Uuid>, #[serde(default)] format: Option<String>, #[serde(default)] confirm: bool }
impl Subject {
    async fn person(&self, tx: &mut Tx) -> Result<Person> {
        tx.who.admin()?;
        match (&self.email, self.contact_id) { (Some(e), _) => Person::by_email(tx, e).await, (None, Some(c)) => Person::by_contact(tx, c).await, _ => field("email", "Enter an email address") }
    }
}
async fn find(ctx: Ctx, Json(b): Json<Subject>) -> Result<Json<Value>> { let mut tx = system(&ctx).await?; let p = b.person(&mut tx).await?; Ok(Json(person::find(&mut tx, &p).await?)) }
/// Admins only see what private boards let them see; what is held about a person has to be complete, so this looks as the organisation.
async fn system(ctx: &Ctx) -> Result<Tx> {
    ctx.who.admin()?;
    let mut who = ctx.who.clone(); who.system = true;
    Tx::begin(&ctx.app.pool, who).await
}
async fn export_h(ctx: Ctx, Json(b): Json<Subject>) -> Result<Response> {
    let mut tx = system(&ctx).await?; let p = b.person(&mut tx).await?;
    let data = export::export(&mut tx, &p).await?;
    platform::audit(&mut tx, "exported", "person", Uuid::new_v4(), "", json!({})).await?;
    tx.commit().await?;
    Ok(public::as_file(&data, b.format.as_deref()))
}
/// The real thing, rolled back.
async fn preview(ctx: Ctx, Json(b): Json<Subject>) -> Result<Json<Value>> { let mut tx = system(&ctx).await?; let p = b.person(&mut tx).await?; Ok(Json(json!(erase::erase(&mut tx, &p).await?))) }
async fn erase_h(ctx: Ctx, Json(b): Json<Subject>) -> Result<Json<Value>> {
    let mut tx = system(&ctx).await?;
    if !b.confirm { return field("confirm", "Erasing can't be undone. Look at the preview, then send confirm: true"); }
    let p = b.person(&mut tx).await?;
    let r = erase::erase(&mut tx, &p).await?;
    platform::audit(&mut tx, "erased", "person", Uuid::new_v4(), "", json!({"goes": r.goes, "stays": r.stays})).await?;
    tx.commit().await?; written(&ctx.app).await;
    Ok(Json(json!(r)))
}

#[derive(Deserialize)] struct CarryOut { #[serde(default)] confirm: bool, #[serde(default)] note: Option<String> }
async fn carry_out(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<CarryOut>) -> Result<Json<Value>> { let mut tx = system(&ctx).await?; let r = requests::carry_out(&mut tx, id, b.confirm, b.note.as_deref()).await?; tx.commit().await?; written(&ctx.app).await; Ok(Json(r)) }
/// Right away rather than with the next round. If it can't be, the round tries again and the owners see that something waits.
async fn written(app: &App) { if let Err(e) = again::flush(app).await { tracing::error!(error = ?e, "the list of erased people can't be written"); } }
#[derive(Deserialize)] struct Refuse { reason: String }
async fn refuse(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Refuse>) -> Result<StatusCode> { let mut tx = system(&ctx).await?; requests::refuse(&mut tx, id, &b.reason).await?; tx.commit().await?; Ok(StatusCode::NO_CONTENT) }

async fn restrictions(ctx: Ctx) -> Result<Json<Value>> { let mut tx = system(&ctx).await?; Ok(Json(restrict::list(&mut tx).await?)) }
#[derive(Deserialize)] struct Restrict { email: String, #[serde(default)] reason: Option<String> }
async fn restrict_h(ctx: Ctx, Json(b): Json<Restrict>) -> Result<Json<Value>> { let mut tx = system(&ctx).await?; let p = Person::by_email(&mut tx, &b.email).await?; let r = restrict::restrict(&mut tx, &p, &b.email, None, b.reason.as_deref()).await?; tx.commit().await?; Ok(Json(r)) }
async fn lift(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> { let mut tx = system(&ctx).await?; restrict::lift(&mut tx, id).await?; tx.commit().await?; Ok(StatusCode::NO_CONTENT) }

// ── the organisation ──
async fn retention_preview(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = system(&ctx).await?; let r = retention::preview(&mut tx, id).await?; tx.commit().await?; Ok(Json(r)) }
async fn options(ctx: Ctx) -> Result<Json<Value>> { ctx.who.admin()?; Ok(Json(json!({"places": *places::PLACES, "retention": retention::options()}))) }
#[derive(sqlx::FromRow)] struct Breach { row: Value, places: Vec<String>, discovered_at: DateTime<Utc>, assessed_at: Option<DateTime<Utc>>, people_affected: Option<i32>, high_risk: bool, authority_told_at: Option<DateTime<Utc>>, people_told_at: Option<DateTime<Utc>> }
/// The breach log with each place's deadline.
async fn breaches(ctx: Ctx) -> Result<Json<Value>> {
    let mut tx = system(&ctx).await?;
    let rows: Vec<Breach> = sqlx::query_as("select to_jsonb(t) - 'org_id' - 'deleted_at' row, places, discovered_at, assessed_at, people_affected, high_risk, authority_told_at, people_told_at from breaches t where deleted_at is null order by status desc, discovered_at desc").fetch_all(&mut *tx.c).await?;
    let data: Vec<Value> = rows.into_iter().map(|b| {
        let f = places::Facts { discovered: b.discovered_at, assessed: b.assessed_at, affected: b.people_affected.map(i64::from), high_risk: b.high_risk, authority_told: b.authority_told_at, people_told: b.people_told_at };
        let mut row = b.row; row["clocks"] = json!(places::clocks(&b.places, &f, Utc::now())); row
    }).collect();
    Ok(Json(json!({"total": data.len(), "data": data})))
}
async fn register(ctx: Ctx) -> Result<Response> {
    let mut tx = system(&ctx).await?;
    const COLS: [&str; 9] = ["name", "purpose", "people", "data", "recipients", "kept_where", "keep_for", "legal_basis", "security"];
    let rows: Vec<Value> = sqlx::query_scalar("select to_jsonb(t) from processing_activities t where deleted_at is null order by name").fetch_all(&mut *tx.c).await?;
    // A leading sign would be run as a formula by a spreadsheet.
    let cell = |v: &Value| { let s = v.as_str().unwrap_or(""); format!("\"{}{}\"", if s.starts_with(['=', '+', '-', '@', '\t', '\r']) { "'" } else { "" }, s.replace('"', "\"\"")) };
    let mut csv = String::from("\u{feff}Name,Purpose,People,Data,Recipients,Kept where,Keep for,Legal basis,Security\r\n");
    for r in &rows { csv.push_str(&COLS.iter().map(|c| cell(&r[*c])).collect::<Vec<_>>().join(",")); csv.push_str("\r\n"); }
    Ok(([(header::CONTENT_TYPE, "text/csv; charset=utf-8"), (header::CONTENT_DISPOSITION, "attachment; filename=\"processing-register.csv\"")], csv).into_response())
}
/// Every outside service in use, and what it gets.
async fn services(ctx: Ctx) -> Result<Json<Value>> {
    let mut tx = system(&ctx).await?;
    let host = |u: &str| reqwest::Url::parse(u).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_else(|| "(not a fixed address)".into());
    let mut out = vec![];
    if let Some(u) = &ctx.app.cfg.smtp_url { out.push(json!({"name": "Mail server", "host": host(u), "gets": "Every email: address, subject and text", "where": "Server settings"})); }
    let hooks: Vec<(String, Vec<String>)> = sqlx::query_as("select url, events from webhooks where active and deleted_at is null order by created_at").fetch_all(&mut *tx.c).await?;
    for (u, events) in hooks { out.push(json!({"name": "Webhook", "host": host(&u), "gets": if events.iter().any(|e| e == "*") { "Every change, with its content".to_string() } else { format!("Changes with their content: {}", events.join(", ")) }, "where": "Settings → Webhooks"})); }
    let autos: Vec<(String, String)> = sqlx::query_as("select a.name, x->>'url' from automations a, jsonb_path_query(a.actions || a.flow, 'strict $.** ? (@.type == \"call_webhook\")') x where a.enabled and a.deleted_at is null and x->>'url' is not null order by a.name").fetch_all(&mut *tx.c).await?;
    for (n, u) in autos { out.push(json!({"name": format!("Automation “{n}”"), "host": host(&u), "gets": "The item or record that started it", "where": "The board's automations"})); }
    let signing: Vec<(String, String)> = sqlx::query_as("select name, base_url from signing_providers where deleted_at is null order by name").fetch_all(&mut *tx.c).await?;
    for (n, u) in signing { out.push(json!({"name": format!("Signing provider “{n}”"), "host": host(&u), "gets": "The hash of the document and who signs it, when a signature runs through it", "where": "Settings → Signing"})); }
    let more: Option<(Option<String>, Option<String>)> = sqlx::query_as("select nullif(timestamp_url, ''), nullif(sms_url, '') from signing_settings").fetch_optional(&mut *tx.c).await?;
    let (stamp, sms) = more.unwrap_or_default();
    if let Some(u) = stamp { out.push(json!({"name": "Timestamp service", "host": host(&u), "gets": "The hash of a signed file, nothing about people", "where": "Settings → Signing"})); }
    if let Some(u) = sms { out.push(json!({"name": "Text messages", "host": host(&u), "gets": "Phone numbers and signing codes", "where": "Settings → Signing"})); }
    Ok(Json(json!({"total": out.len(), "data": out, "mail_ready": ctx.app.cfg.smtp_url.is_some()})))
}
/// Whether an automation or webhook must leave this record alone.
pub async fn paused(tx: &mut Tx, id: Option<Uuid>) -> Result<bool> { match id { Some(id) => restrict::is_restricted(tx, id).await, None => Ok(false) } }
