//! What every API request passes on its way in and out: rate limits, repeated requests, the format of the body and of the
//! answer. Handlers keep speaking JSON; this layer translates, so a new route has all of it without doing anything.
pub mod accept; pub mod batch; pub mod body; pub mod format; pub mod memo; pub mod once;

use crate::{ctx::{App, Ctx}, error::{Error, Result}};
use axum::{body::{Body, to_bytes}, extract::{FromRequestParts, Request, State}, http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header}, middleware::Next, response::{IntoResponse, Response}};
use format::Format;
use keystead_core::infer::Reading;
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Requests one access token may make in a minute.
const PER_MINUTE: u32 = 1200;
/// The largest body this layer holds in memory: what the largest route that isn't streamed accepts.
const MAX_BODY: usize = 60 * 1024 * 1024;

/// How the caller wants values read.
#[derive(Debug, Clone, Copy, Default)]
pub struct Hints { pub reading: Reading, /** The body came from a form or a file, where everything is text and empty means nothing. */ pub flat: bool, pub format: Format }
tokio::task_local! { static HINTS: Hints; }
pub fn hints() -> Hints { HINTS.try_with(|h| *h).unwrap_or_default() }
/// Runs work outside a request (an import) with the reading its owner chose.
pub async fn reading<T>(h: Hints, f: impl Future<Output = T>) -> T { HINTS.scope(h, f).await }

pub fn param(query: &str, name: &str) -> Option<String> { url::form_urlencoded::parse(query.as_bytes()).find(|(k, _)| k == name).map(|(_, v)| v.into_owned()) }
/// `date_order` and `decimal`, which settle values that can be read two ways.
pub fn reading_of(order: Option<&str>, decimal: Option<&str>) -> Result<Reading> {
    Ok(Reading {
        month_first: match order.filter(|s| !s.is_empty()) { None => None, Some("dmy") => Some(false), Some("mdy") => Some(true), Some(_) => return crate::error::field("date_order", "`date_order` is dmy (day first) or mdy (month first)") },
        decimal: match decimal.filter(|s| !s.is_empty()) { None => None, Some("." | "point") => Some('.'), Some("," | "comma") => Some(','), Some(_) => return crate::error::field("decimal", "`decimal` is . or ,") },
    })
}

pub async fn layer(State(app): State<App>, req: Request, next: Next) -> Response {
    let token = req.headers().get(header::AUTHORIZATION).and_then(|h| h.to_str().ok()).and_then(|h| h.strip_prefix("Bearer ")).filter(|t| t.starts_with("ks_pat_") || t.starts_with("ks_agt_")).map(crate::ctx::hash_token);
    let Some(token) = token else { return serve(app, req, next).await.unwrap_or_else(IntoResponse::into_response) };
    let (left, reset) = app.limits.hit("api", &token, PER_MINUTE, 60);
    let mut res = match left { Some(_) => serve(app, req, next).await.unwrap_or_else(IntoResponse::into_response), None => Error::TooMany(reset).into_response() };
    let h = res.headers_mut();
    for (k, v) in [("ratelimit-limit", PER_MINUTE as u64), ("ratelimit-remaining", left.unwrap_or(0) as u64), ("ratelimit-reset", reset)] { h.insert(HeaderName::from_static(k), HeaderValue::from(v)); }
    res
}

/// Answers that stay as they are: protocols of their own and streams.
fn own_protocol(path: &str) -> bool { path == "/mcp" || path == "/events/stream" || path == "/openapi.json" || path.starts_with("/scim/") }

async fn serve(app: App, req: Request, next: Next) -> Result<Response> {
    let path = req.uri().path().strip_prefix("/api/v1").unwrap_or(req.uri().path()).to_string();
    if own_protocol(&path) { return Ok(next.run(req).await); }
    let query = req.uri().query().unwrap_or_default().to_string(); let method = req.method().clone();
    let asked = param(&query, "format"); let format = match &asked { Some(f) => Format::named(f), None => Some(Format::accepted(req.headers())) };
    // Routes with a format of their own (exports, backups) may know more than this layer does.
    let own = path == "/context/export"; // answers with the text of a file, whose `format` may be csv too
    let format = match format { Some(f) if !own => f, _ => Format::Json };
    let mut hints = Hints { reading: reading_of(param(&query, "date_order").as_deref(), param(&query, "decimal").as_deref())?, flat: false, format };
    let (mut parts, body) = req.into_parts();
    // Everything about an agent is settled at its own gate, further in: what it asks for in a file, and a request it repeats.
    let agent = parts.headers.get(header::AUTHORIZATION).and_then(|h| h.to_str().ok()).is_some_and(|h| h.starts_with("Bearer ks_agt_"));
    // A list as a file is an export, whichever way it is asked for.
    if !agent && format != Format::Json && !path.starts_with("/public/") && let Ok(ctx) = Ctx::from_request_parts(&mut parts, &app).await { ctx.may("exports")?; }
    let req = Request::from_parts(parts, body);
    let key = req.headers().get("idempotency-key").map(|k| k.to_str().unwrap_or_default().to_string()).filter(|_| !matches!(method, Method::GET | Method::HEAD | Method::OPTIONS));
    let stale = req.headers().get(header::IF_NONE_MATCH).and_then(|h| h.to_str().ok()).map(str::to_string);
    let (again, key) = if agent { (key.is_some(), None) } else { (false, key) };
    let (key, req) = match key { Some(k) => { let (k, r) = once::start(&app, k, req).await?; (Some(k), r) } None => (None, req) };
    if let Some(once::Start::Replay(r)) = key { return deliver(*r, &method, format, None).await; }
    let run = async move { match body::to_json(req).await { Ok((req, flat)) => { hints.flat = flat; HINTS.scope(hints, next.run(req)).await } Err(e) => e.into_response() } };
    // A caller who hangs up is the one who will ask again, so the work and its note are finished without them.
    let res = match key { Some(once::Start::Go(k)) => tokio::spawn(async move { let r = run.await; once::finish(&app, k, r).await }).await.map_err(anyhow::Error::from)?, _ if again => tokio::spawn(run).await.map_err(anyhow::Error::from)?, _ => run.await };
    // Said after the fact for reads only: a write that happened must not read as refused.
    if method == Method::GET && !own && res.status().is_success() && is_json(res.headers()) && !res.headers().contains_key(header::CONTENT_DISPOSITION) && let Some(f) = &asked && Format::named(f).is_none() {
        return crate::error::field("format", format!("`format` is json, csv, ndjson, xml or xlsx, not `{}`", f.chars().take(20).collect::<String>()));
    }
    deliver(res, &method, format, stale).await
}
pub fn is_json(h: &HeaderMap) -> bool { h.get(header::CONTENT_TYPE).is_some_and(|v| v.as_bytes().starts_with(b"application/json")) }

/// Puts a JSON answer into the format asked for and gives reads a version to compare.
async fn deliver(res: Response, method: &Method, format: Format, stale: Option<String>) -> Result<Response> {
    let read = *method == Method::GET;
    if res.status() == axum::http::StatusCode::ACCEPTED || !res.status().is_success() || !is_json(res.headers()) || res.headers().contains_key(header::CONTENT_DISPOSITION) || (!read && format == Format::Json) { return Ok(res); }
    let (mut parts, body) = res.into_parts();
    let bytes = to_bytes(body, usize::MAX).await.map_err(anyhow::Error::from)?;
    let v: Value = if format == Format::Json && !read { Value::Null } else { serde_json::from_slice(&bytes).map_err(anyhow::Error::from)? };
    for (name, k) in [("x-total-count", "total"), ("x-next-cursor", "next_cursor"), ("x-synced-until", "synced_until")] {
        let t = match &v[k] { Value::Number(n) => n.to_string(), Value::String(s) => s.clone(), _ => continue };
        if let Ok(t) = HeaderValue::from_str(&t) { parts.headers.insert(HeaderName::from_static(name), t); }
    }
    let bytes = if format == Format::Json { bytes } else {
        let out = tokio::task::spawn_blocking(move || format::write(&v, format).map(|b| (b, v))).await.map_err(anyhow::Error::from)?;
        let (b, back) = out?; parts.headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(format.mime())); parts.headers.remove(header::CONTENT_LENGTH);
        if read { tag(&mut parts.headers, &back, &b); }
        b.into()
    };
    if read && format == Format::Json { tag(&mut parts.headers, &serde_json::from_slice(&bytes).unwrap_or_default(), &bytes); }
    parts.headers.append(header::VARY, HeaderValue::from_static("accept"));
    if let (Some(s), Some(now)) = (stale, parts.headers.get(header::ETAG).and_then(|h| h.to_str().ok())) && s.split(',').any(|t| t.trim() == "*" || t.trim().trim_start_matches("W/") == now) {
        parts.status = StatusCode::NOT_MODIFIED; parts.headers.remove(header::CONTENT_TYPE);
        return Ok(Response::from_parts(parts, Body::empty()));
    }
    Ok(Response::from_parts(parts, Body::from(bytes)))
}

/// The version of a record, as far as changing it goes: what `If-Match` compares.
pub fn version(row: &Value) -> Option<String> {
    row["id"].as_str()?;
    row["version"].as_i64().map(|v| v.to_string()).or_else(|| Some(chrono::DateTime::parse_from_rfc3339(row["updated_at"].as_str()?).ok()?.timestamp_micros().to_string()))
}
/// `"<version>.<hash>"`: the first part changes with the record, the second with anything in the answer, such as a colleague's name.
fn tag(h: &mut HeaderMap, v: &Value, body: &[u8]) {
    if h.contains_key(header::ETAG) { return; }
    let hash = &hex::encode(Sha256::digest(body))[..16];
    if let Ok(t) = HeaderValue::from_str(&match version(v) { Some(n) => format!("\"{n}.{hash}\""), None => format!("\"{hash}\"") }) { h.insert(header::ETAG, t); }
}
/// Refuses a write meant for another version of the record than `now`.
pub fn if_match(h: &HeaderMap, now: &str) -> Result<()> {
    let Some(want) = h.get(header::IF_MATCH).and_then(|h| h.to_str().ok()) else { return Ok(()) };
    let same = |t: &str| { let t = t.trim().trim_start_matches("W/").trim_matches('"'); t == "*" || t.split('.').next() == Some(now) };
    if want.split(',').any(same) { Ok(()) } else { Err(Error::Stale) }
}
