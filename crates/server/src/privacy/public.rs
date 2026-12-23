//! The public page: send a request, prove the address is yours, follow it and collect your copy. Known and unknown
//! addresses get the same answers, and nothing about a person leaves before a code from their mailbox was entered.
use super::{export, person::Person, places};
use crate::{auth::valid_email, ctx::{App, Tx, Who, hash_token, new_token}, error::{Error, Result, bad, field, not_found}, platform::{self, limits::Client, mail::{self, Mail, Purpose}, notify}};
use axum::{Json, extract::{Path, State}, http::{StatusCode, header}, response::{IntoResponse, Response}};
use chrono::{DateTime, NaiveDate, Utc};
use rand::Rng;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

const MINUTES: i32 = 15;
const ATTEMPTS: i32 = 5;
const KINDS: [&str; 8] = ["access", "export", "rectify", "erase", "restrict", "object", "portability", "withdraw"];

async fn org(app: &App, slug: &str) -> Result<(Tx, String, bool)> {
    let row: Option<(Uuid, String, bool)> = sqlx::query_as("select id, name, coalesce((settings#>>'{privacy,form}') <> 'false', true) from orgs where slug = $1").bind(slug).fetch_optional(&app.pool).await?;
    let (id, name, open) = row.ok_or_else(|| not_found("Page"))?;
    Ok((Tx::begin(&app.pool, Who::system(id, "form")).await?, name, open))
}
pub async fn page(State(app): State<App>, Path(slug): Path<String>) -> Result<Json<Value>> {
    let (_, name, open) = org(&app, &slug).await?;
    Ok(Json(json!({"organisation": name, "open": open, "places": places::PLACES.iter().map(|p| json!({"code": p.code, "name": p.name})).collect::<Vec<_>>()})))
}

#[derive(Deserialize)] pub struct Ask { email: String, kind: String, #[serde(default)] name: Option<String>, #[serde(default)] place: Option<String>, #[serde(default)] message: Option<String> }
pub async fn ask(State(app): State<App>, from: Client, Path(slug): Path<String>, Json(b): Json<Ask>) -> Result<(StatusCode, Json<Value>)> {
    app.limits.take("privacy-ip", &from.ip, 20, 3600)?;
    let (mut tx, name, open) = org(&app, &slug).await?;
    if !open { return Err(not_found("Page")); }
    let email = b.email.trim().to_lowercase();
    if !valid_email(&email) { return field("email", "Enter a valid email address"); }
    if !KINDS.contains(&b.kind.as_str()) { return field("kind", "Pick what you want to ask"); }
    let text = |v: Option<String>| v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let (who, place, message) = (text(b.name), text(b.place), text(b.message));
    if let Some(p) = &place { places::known("place", p)?; }
    if who.as_ref().is_some_and(|s| s.chars().count() > 200) { return field("name", "Use 200 characters or fewer"); }
    if message.as_ref().is_some_and(|s| s.chars().count() > 5000) { return field("message", "Use 5,000 characters or fewer"); }
    app.limits.take("privacy-email", &format!("{}:{email}", tx.who.org), 5, 3600)?;
    let today = platform::local_day(&mut tx).await?.1;
    let id: Uuid = sqlx::query_scalar("insert into privacy_requests (kind, subject_email, subject_name, place, message, received_on, due_date, status, source) values ($1,$2,$3,$4,$5,$6,$7,'unconfirmed','form') returning id")
        .bind(&b.kind).bind(&email).bind(who).bind(&place).bind(message).bind(today).bind(places::due(today, place.as_deref())).fetch_one(&mut *tx.c).await?;
    let token = new_token("");
    sqlx::query("insert into privacy_codes (request_id, email, email_hash, tokens) values ($1, $2, '', array[$3])").bind(id).bind(&email).bind(hash_token(&token)).execute(&mut *tx.c).await?;
    send_code(&mut tx, id, &email, &name).await?;
    tx.commit().await?;
    Ok((StatusCode::ACCEPTED, Json(json!({"token": token}))))
}
async fn send_code(tx: &mut Tx, id: Uuid, email: &str, org: &str) -> Result<()> {
    let code = format!("{:06}", rand::thread_rng().gen_range(0..1_000_000));
    sqlx::query("update privacy_codes set code_hash = $2, code_expires_at = now() + make_interval(mins => $3), attempts = 0 where request_id = $1").bind(id).bind(hash_token(&format!("{id}:{code}"))).bind(MINUTES).execute(&mut *tx.c).await?;
    mail::queue(tx, Mail { to: email, subject: &format!("Your code for {org}"), heading: &format!("Your code: {code}"), body: &format!("Enter it on the page where you sent your privacy request to {org}. It works for {MINUTES} minutes.\n\nIf you didn't ask for this, ignore this message and don't share the code."), sensitive: true, forget: true, purpose: Purpose::Essential, ..Default::default() }).await?;
    Ok(())
}

struct Mine { tx: Tx, id: Uuid, org: String }
/// Finds a request by its link. The hash is unique, so this reveals nothing about other organisations.
async fn mine(app: &App, token: &str) -> Result<Mine> {
    let mut c = Tx::all_orgs(&app.pool).await?;
    let row: Option<(Uuid, Uuid, String)> = sqlx::query_as("select c.request_id, c.org_id, o.name from privacy_codes c join orgs o on o.id = c.org_id join privacy_requests r on r.id = c.request_id and r.deleted_at is null where c.tokens @> array[$1]").bind(hash_token(token)).fetch_optional(&mut *c).await?;
    drop(c);
    let (id, org_id, org) = row.ok_or_else(|| not_found("Request"))?;
    Ok(Mine { tx: Tx::begin(&app.pool, Who::system(org_id, "form")).await?, id, org })
}
type Shown = (String, String, NaiveDate, NaiveDate, Option<DateTime<Utc>>, Option<String>, bool);
async fn show(m: &mut Mine) -> Result<Value> {
    let (kind, status, received, due, completed, decision, copy): Shown = sqlx::query_as("select kind, status, received_on, due_date, completed_at, decision, coalesce(copy_until > now(), false) and status = 'done' from privacy_requests where id = $1").bind(m.id).fetch_one(&mut *m.tx.c).await?;
    if status == "unconfirmed" { return Ok(json!({"organisation": m.org, "status": status})); }
    Ok(json!({"organisation": m.org, "status": status, "kind": kind, "received_on": received, "due_date": due, "completed_at": completed, "decision": decision, "copy_ready": copy}))
}
pub async fn status(State(app): State<App>, Path(token): Path<String>) -> Result<Json<Value>> { let mut m = mine(&app, &token).await?; Ok(Json(show(&mut m).await?)) }

/// Sends another code, to the address the request came from and nowhere else.
pub async fn code(State(app): State<App>, from: Client, Path(token): Path<String>) -> Result<StatusCode> {
    app.limits.take("privacy-ip", &from.ip, 20, 3600)?;
    let mut m = mine(&app, &token).await?;
    let email: Option<String> = sqlx::query_scalar("select email from privacy_codes where request_id = $1").bind(m.id).fetch_one(&mut *m.tx.c).await?;
    let Some(email) = email else { return Err(Error::Conflict("The address was erased, so no code can be sent".into())) };
    app.limits.take("privacy-email", &format!("{}:{email}", m.tx.who.org), 5, 3600)?;
    let org = m.org.clone();
    send_code(&mut m.tx, m.id, &email, &org).await?;
    m.tx.commit().await?;
    Ok(StatusCode::ACCEPTED)
}

#[derive(Deserialize)] pub struct Code { code: String, #[serde(default)] format: Option<String> }
/// Uses up one attempt, and the code itself when it is right.
async fn check(app: &App, token: &str, given: &str) -> Result<Mine> {
    let mut m = mine(app, token).await?;
    let hash: Option<Option<String>> = sqlx::query_scalar("update privacy_codes set attempts = attempts + 1 where request_id = $1 and attempts < $2 and code_expires_at > now() and code_hash is not null returning code_hash").bind(m.id).bind(ATTEMPTS).fetch_optional(&mut *m.tx.c).await?;
    let given: String = given.chars().filter(|c| !c.is_whitespace()).collect();
    match hash.flatten() {
        Some(h) if h == hash_token(&format!("{}:{given}", m.id)) => { sqlx::query("update privacy_codes set code_hash = null where request_id = $1").bind(m.id).execute(&mut *m.tx.c).await?; Ok(m) }
        // The attempt counts even though the answer is no.
        Some(_) => { m.tx.commit().await?; field("code", "That code isn't right") }
        None => field("code", "That code no longer works. Ask for a new one"),
    }
}
pub async fn confirm(State(app): State<App>, from: Client, Path(token): Path<String>, Json(b): Json<Code>) -> Result<Json<Value>> {
    app.limits.take("privacy-code", &from.ip, 60, 3600)?;
    let mut m = check(&app, &token, &b.code).await?;
    let kind: Option<String> = sqlx::query_scalar("update privacy_requests set status = 'open', confirmed_at = now() where id = $1 and status = 'unconfirmed' returning kind").bind(m.id).fetch_optional(&mut *m.tx.c).await?;
    if kind.is_some() {
        platform::audit(&mut m.tx, "confirmed", "privacy_request", m.id, "", json!({})).await?;
        let admins: Vec<Uuid> = sqlx::query_scalar("select user_id from memberships where org_id = cur_org() and active and role in ('owner','admin')").fetch_all(&mut *m.tx.c).await?;
        // The notice doesn't repeat who asked: it is copied into mailboxes.
        notify::notify_at(&mut m.tx, &admins, notify::Notice { kind: "privacy", title: "New privacy request", body: Some("Someone confirmed a request about their data. It has a due date."), object_type: "privacy_request", object_id: m.id }, Some("/settings/privacy")).await?;
    }
    let out = show(&mut m).await?;
    m.tx.commit().await?;
    Ok(Json(out))
}
pub async fn download(State(app): State<App>, from: Client, Path(token): Path<String>, Json(b): Json<Code>) -> Result<Response> {
    app.limits.take("privacy-code", &from.ip, 60, 3600)?;
    let mut m = check(&app, &token, &b.code).await?;
    let email: Option<Option<String>> = sqlx::query_scalar("select subject_email from privacy_requests where id = $1 and status = 'done' and copy_until > now()").bind(m.id).fetch_optional(&mut *m.tx.c).await?;
    let Some(Some(email)) = email else { return bad("There is no copy to download") };
    let p = Person::by_email(&mut m.tx, &email).await?;
    let data = export::export(&mut m.tx, &p).await?;
    platform::audit(&mut m.tx, "downloaded", "privacy_request", m.id, "", json!({})).await?;
    m.tx.commit().await?;
    Ok(as_file(&data, b.format.as_deref()))
}
pub fn as_file(data: &Value, format: Option<&str>) -> Response {
    if format == Some("html") {
        ([(header::CONTENT_TYPE, "text/html; charset=utf-8"), (header::CONTENT_DISPOSITION, "attachment; filename=\"my-data.html\"")], export::html(data)).into_response()
    } else { ([(header::CONTENT_DISPOSITION, "attachment; filename=\"my-data.json\"")], Json(data)).into_response() }
}
