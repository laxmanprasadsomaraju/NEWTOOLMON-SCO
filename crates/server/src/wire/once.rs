//! `Idempotency-Key`: a request sent twice happens once. The first answer is kept for a day and given again.
use super::MAX_BODY;
use crate::{ctx::{App, Ctx, Tx, Who}, error::{Error, Result, field}, sealed};
use axum::{body::{Body, to_bytes}, extract::{FromRequestParts, Request}, http::{HeaderValue, StatusCode, header}, response::Response};
use sha2::{Digest, Sha256};

pub struct Claim { who: Who, key: String }
pub enum Start { Go(Claim), Replay(Box<Response>) }

pub async fn start(app: &App, key: String, req: Request) -> Result<(Start, Request)> {
    if key.is_empty() || key.len() > 255 { return field("Idempotency-Key", "An Idempotency-Key has 1 to 255 characters, best a random UUID"); }
    // A stream can be larger than memory, and its offset already makes repeating it harmless.
    if req.uri().path().ends_with("/data") || req.uri().path().ends_with("/bulk/import") { return field("Idempotency-Key", "Files don't take an Idempotency-Key. Make a job with POST /bulk/jobs, which does, and send the file with an `offset`"); }
    let (mut parts, body) = req.into_parts();
    let ctx = Ctx::from_request_parts(&mut parts, app).await?;
    // An agent's keys are its own: they never lead to an answer given to its person or to another agent.
    let key = match &ctx.who.agent { Some(g) => format!("agent {}: {key}", g.id), None => key };
    let bytes = to_bytes(body, MAX_BODY).await.map_err(|_| Error::Bad("The request body is too large".into()))?;
    let mut h = Sha256::new(); for p in [parts.method.as_str().as_bytes(), parts.uri.to_string().as_bytes(), &bytes] { h.update((p.len() as u64).to_be_bytes()); h.update(p); }
    let hash = hex::encode(h.finalize()); let who = ctx.who.clone();
    let mut tx = Tx::begin(&app.pool, who.clone()).await?;
    sqlx::query("delete from idempotency_keys where created_at < now() - interval '24 hours'").execute(&mut *tx.c).await?;
    // Held while someone else with the same key is between these two statements, so only one of them goes ahead.
    let mine = sqlx::query("insert into idempotency_keys (key, request) values ($1, $2) on conflict do nothing").bind(&key).bind(&hash).execute(&mut *tx.c).await?.rows_affected() == 1;
    let had: Option<(String, Option<i32>, Option<String>)> = if mine { None } else { sqlx::query_as("select request, status, answer from idempotency_keys where user_id = cur_user() and key = $1").bind(&key).fetch_optional(&mut *tx.c).await? };
    tx.commit().await?;
    let req = Request::from_parts(parts, Body::from(bytes));
    if mine { return Ok((Start::Go(Claim { who, key }), req)); }
    let Some((request, status, answer)) = had else { return Err(Error::Busy) };
    if request != hash { return field("Idempotency-Key", "This Idempotency-Key was used for a different request. Use a new one"); }
    let (Some(status), Some(answer)) = (status, answer) else { return Err(Error::Busy) };
    let answer = sealed::open(app, &answer)?;
    let mut r = Response::new(if answer.is_empty() { Body::empty() } else { Body::from(answer.clone()) });
    *r.status_mut() = StatusCode::from_u16(status as u16).unwrap_or(StatusCode::OK);
    if !answer.is_empty() { r.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json")); }
    r.headers_mut().insert("idempotency-replayed", HeaderValue::from_static("true"));
    Ok((Start::Replay(Box::new(r)), req))
}

/// Keeps a successful answer, sealed because it can hold a new token. A refusal changed nothing, so the key is free again.
pub async fn finish(app: &App, c: Claim, res: Response) -> Response {
    let (parts, body) = res.into_parts();
    let Ok(bytes) = to_bytes(body, usize::MAX).await else { return Response::from_parts(parts, Body::empty()) };
    let text = std::str::from_utf8(&bytes).ok().filter(|_| parts.status.is_success() && (bytes.is_empty() || super::is_json(&parts.headers)));
    let kept: Result<()> = async {
        let mut tx = Tx::begin(&app.pool, c.who).await?;
        match text {
            Some(t) => { sqlx::query("update idempotency_keys set status = $2, answer = $3 where user_id = cur_user() and key = $1").bind(&c.key).bind(parts.status.as_u16() as i32).bind(sealed::seal(app, t)?).execute(&mut *tx.c).await?; }
            None => { sqlx::query("delete from idempotency_keys where user_id = cur_user() and key = $1").bind(&c.key).execute(&mut *tx.c).await?; }
        }
        tx.commit().await
    }.await;
    // The write itself went through; without the note, a repeat is told to wait instead of being run again.
    if let Err(e) = kept { tracing::error!(error = ?e, "idempotency key"); }
    Response::from_parts(parts, Body::from(bytes))
}
