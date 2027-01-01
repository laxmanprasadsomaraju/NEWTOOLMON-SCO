//! Signing with a key that a provider keeps for a person. The signer goes to the provider twice: to say who they are, and
//! to approve this document's hash. What kind of signature it became is read from their certificate, not from a setting.
//!
//! Between the visits everything waits in `signing_sessions`: encrypted, for a quarter of an hour, found by the hash of a
//! random `state`. The browser has to bring the matching cookie back, so nobody can be sent through someone else's signing.
use super::{evidence, finish::{Signed, apply, record}, jobs, paper::{self, AuthorizeRequest, Authorization, Credential, Csc, Level, Prepared, SealInfo, Service}, public::{Door, cookie}, settings};
use crate::{boards::files, ctx::{App, Ctx, Tx, Who, hash_token, new_token}, error::{Error, Result, bad, field, not_found}, platform::limits::Client, sealed};
use axum::{Json, extract::{Path, Query, State}, http::{HeaderMap, HeaderValue, header}, response::{IntoResponse, Redirect, Response}};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

const COOKIE: &str = "ks_sign_provider";
const MINUTES: i32 = 15;
#[derive(sqlx::FromRow)] struct Provider { id: Uuid, name: String, base_url: String, client_id: Option<String> }
async fn find(tx: &mut Tx, id: Option<Uuid>) -> Result<Provider> { sqlx::query_as("select id, name, base_url, client_id from signing_providers where id = $1 and deleted_at is null").bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("signing provider")) }
async fn connect(tx: &mut Tx, app: &App, p: &Provider) -> Result<Csc> {
    let s: Option<String> = sqlx::query_scalar("select client_secret from signing_secrets where provider_id = $1").bind(p.id).fetch_optional(&mut *tx.c).await?;
    let secret = match s { Some(s) => sealed::open(app, &s)?, None => String::new() };
    Csc::new(&p.base_url, p.client_id.as_deref().unwrap_or(""), &secret, paper::http(app)).map_err(paper::wrong)
}
fn back_to(app: &App) -> String { format!("{}/api/v1/public/signing-callback", app.cfg.public_url.trim_end_matches('/')) }

// ── setting up ──

#[derive(Deserialize)] pub struct Secret { client_secret: String }
pub async fn secret_h(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Secret>) -> Result<Json<Value>> {
    ctx.who.admin()?; let mut tx = ctx.tx().await?; let p = find(&mut tx, Some(id)).await?;
    if b.client_secret.is_empty() { sqlx::query("delete from signing_secrets where provider_id = $1").bind(id).execute(&mut *tx.c).await?; }
    else { sqlx::query("insert into signing_secrets (provider_id, client_secret) values ($1, $2) on conflict (provider_id) do update set client_secret = excluded.client_secret").bind(id).bind(sealed::seal(&ctx.app, &b.client_secret)?).execute(&mut *tx.c).await?; }
    sqlx::query("update signing_providers set status = 'untested' where id = $1").bind(id).execute(&mut *tx.c).await?;
    crate::platform::audit(&mut tx, "updated", "signing_provider", id, &p.name, json!({"changed": ["client_secret"]})).await?; tx.commit().await?; Ok(Json(json!({"has_secret": !b.client_secret.is_empty()})))
}
/// Asks the provider about itself. Agreements can only use one that has answered.
pub async fn test_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    ctx.who.admin()?; let mut tx = ctx.tx().await?; let p = find(&mut tx, Some(id)).await?; let csc = connect(&mut tx, &ctx.app, &p).await?; tx.commit().await?;
    let r = csc.service().await; let ok = r.as_ref().is_ok_and(|s| s.authorize_url.is_some() && s.auth_types.iter().any(|t| t == "oauth2code"));
    let mut tx = ctx.tx().await?; sqlx::query("update signing_providers set status = $2 where id = $1").bind(id).bind(if ok { "ok" } else { "failed" }).execute(&mut *tx.c).await?; tx.commit().await?;
    Ok(Json(match r { Ok(s) if ok => json!({"ok": true, "service": {"name": s.name, "region": s.region, "description": s.description}}), Ok(_) => json!({"ok": false, "message": "This provider has no sign-in in the browser, which is needed here"}), Err(e) => json!({"ok": false, "message": e.to_string()}) }))
}

// ── signing ──

#[derive(Serialize, Deserialize)] enum Step {
    Login,
    /// `base` is the hash of the file this signature goes on top of.
    Approve { credential: Box<Credential>, prepared: Box<Prepared>, base: String },
}
#[derive(Serialize, Deserialize)] struct Session { link: Uuid, signed: Signed, content_hash: Option<String>, service: Service, verifier: String, step: Step }

/// Keeps the session and answers with where to go. The cookie holds the signer's own link, which the browser has anyway.
async fn wait(tx: &mut Tx, app: &App, agreement: Uuid, recipient: Uuid, state: &str, s: &Session) -> Result<()> {
    let data = sealed::seal(app, &serde_json::to_string(s).map_err(|e| Error::Internal(e.into()))?)?;
    sqlx::query("delete from signing_sessions where expires_at < now() or recipient_id = $1").bind(recipient).execute(&mut *tx.c).await?;
    sqlx::query("insert into signing_sessions (agreement_id, recipient_id, state_hash, data, expires_at) values ($1, $2, $3, $4, now() + make_interval(mins => $5))").bind(agreement).bind(recipient).bind(hash_token(state)).bind(data).bind(MINUTES).execute(&mut *tx.c).await?; Ok(())
}
pub async fn begin(app: &App, mut d: Door, token: &str, signed: Signed) -> Result<Response> {
    let p = find(&mut d.tx, d.a.provider_id).await?; let csc = connect(&mut d.tx, app, &p).await?;
    let service = csc.service().await.map_err(paper::wrong)?; let (verifier, challenge) = paper::pkce().map_err(paper::wrong)?; let state = new_token("");
    let url = csc.login_url(&service, &AuthorizeRequest { redirect_uri: &back_to(app), state: &state, challenge: &challenge, language: Some(d.r.lang(&d.a)) }).map_err(paper::wrong)?;
    let s = Session { link: d.link.id, signed, content_hash: d.a.content_hash.clone(), service, verifier, step: Step::Login };
    wait(&mut d.tx, app, d.a.id, d.r.id, &state, &s).await?; d.log("provider_started", json!({"provider": p.name}), None).await?; d.tx.commit().await?;
    // Lax, because the browser arrives from the provider's site.
    let c = format!("{}={token}; Path=/api/v1/public/signing-callback; HttpOnly; SameSite=Lax; Max-Age={}{}", app.cfg.cookie(COOKIE, false), MINUTES * 60, if app.cfg.secure_cookies { "; Secure" } else { "" });
    let mut r = Json(json!({"state": "provider", "provider_url": url})).into_response(); r.headers_mut().insert(header::SET_COOKIE, HeaderValue::from_str(&c).map_err(|e| Error::Internal(e.into()))?); Ok(r)
}

#[derive(Default, Deserialize)] #[serde(default)] pub struct Back { code: Option<String>, state: Option<String>, error: Option<String> }
pub async fn callback_h(State(app): State<App>, client: Client, h: HeaderMap, Query(q): Query<Back>) -> Result<Response> {
    app.limits.take("sign_callback", &client.ip, 60, 900)?;
    let Some(token) = cookie(&h, &app.cfg.cookie(COOKIE, false)).filter(|t| t.len() < 200 && t.chars().all(|c| c.is_ascii_alphanumeric() || "_-".contains(c))) else { return bad("Open your signing link again and start over") };
    let home = format!("{}/sign/{token}", app.cfg.public_url.trim_end_matches('/'));
    Ok(match back(&app, &token, client, q).await {
        Ok(Some(next)) => Redirect::to(&next).into_response(), Ok(None) => Redirect::to(&format!("{home}?provider=done")).into_response(),
        Err(e) => { tracing::warn!(error = ?e, "signing with a provider failed"); let why = match e { Error::Internal(_) => "Something went wrong. Try again.".to_string(), e => e.to_string() }; let mut u = url::Url::parse(&home).map_err(|e| Error::Internal(e.into()))?; u.query_pairs_mut().append_pair("provider", "failed").append_pair("message", &why); Redirect::to(u.as_str()).into_response() }
    })
}
/// `Some(address)` when the person has to go to the provider once more.
async fn back(app: &App, token: &str, client: Client, q: Back) -> Result<Option<String>> {
    let Some(state) = q.state.filter(|s| !s.is_empty()) else { return bad("The provider's answer is incomplete") };
    // Taken once: a second visit with the same address finds nothing.
    let mut c = Tx::all_orgs(&app.pool).await?; let row: Option<(Uuid, String)> = sqlx::query_as("delete from signing_sessions where state_hash = $1 and expires_at > now() returning org_id, data").bind(hash_token(&state)).fetch_optional(&mut *c).await?; c.commit().await?;
    let Some((org, data)) = row else { return Err(Error::Conflict("This took too long or was used already. Sign again.".into())) };
    let mut s: Session = serde_json::from_str(&sealed::open(app, &data)?).map_err(|e| Error::Internal(e.into()))?;
    let mut d = Door::back(app, token, client.clone(), s.link).await?; let org_ok = d.link.org_id == org; if !org_ok { return Err(not_found("link")); }
    d.need_open()?; if d.a.content_hash != s.content_hash { return Err(Error::Conflict("The document changed. Read it and sign again.".into())); }
    let p = find(&mut d.tx, d.a.provider_id).await?; let csc = connect(&mut d.tx, app, &p).await?; let wanted = d.a.signature_level.clone(); let lang = d.r.lang(&d.a).to_string();
    let Some(code) = q.code.filter(|_| q.error.is_none()) else { d.log("provider_refused", json!({"provider": p.name}), None).await?; d.tx.commit().await?; return Err(Error::Conflict("You didn't approve at the provider. Nothing was signed.".into())) };
    drop(d); // Nobody else waits for the provider.
    let access = csc.token(&s.service, &code, &back_to(app), &s.verifier).await.map_err(paper::wrong)?.access_token;
    match s.step {
        Step::Login => {
            let good = |l: Option<Level>| match wanted.as_str() { "qualified" => l == Some(Level::Qualified), _ => l.is_some() };
            let all = csc.credentials(&access, None).await.map_err(paper::wrong)?;
            let Some(key) = all.into_iter().find(|k| k.usable && good(k.level) && k.auth_mode == "oauth2code") else { return Err(Error::Conflict(format!("This document asks for {} signature, and your account at {} has no certificate for that.", if wanted == "qualified" { "a qualified" } else { "an advanced" }, p.name))) };
            let mut d = Door::back(app, token, client, s.link).await?; d.need_open()?; let (aid, rid) = (d.a.id, d.r.id);
            // The answers are printed on the file before it is signed, and thrown away again: until the person has approved,
            // nothing of theirs is recorded.
            record(&mut d, &s.signed).await?; let base = base_file(&mut d.tx, app, &d.a).await?; let sha = evidence::sha(&base); let marks = jobs::marks(&mut d.tx, app, &d.a, Some(rid)).await?;
            let info = SealInfo { at: Utc::now(), name: Some(d.r.name.clone()), reason: Some(d.r.meaning.clone()), location: None }; let number = d.a.number.clone(); drop(d);
            let prepared = paper::prepare(if marks.is_empty() { base } else { paper::overlay(base, marks).await? }, &key, SealInfo { reason: info.reason.map(|r| format!("{} {r}", number.unwrap_or_default()).trim().to_string()), ..info }).await?;
            let (verifier, challenge) = paper::pkce().map_err(paper::wrong)?; let state = new_token("");
            let next = csc.authorize_url(&s.service, &key.id, &[prepared.hash()], &AuthorizeRequest { redirect_uri: &back_to(app), state: &state, challenge: &challenge, language: Some(&lang) }).map_err(paper::wrong)?;
            s.verifier = verifier; s.step = Step::Approve { credential: Box::new(key), prepared: Box::new(prepared), base: sha };
            let mut tx = Tx::begin(&app.pool, Who::system(org, "form")).await?; wait(&mut tx, app, aid, rid, &state, &s).await?; tx.commit().await?; Ok(Some(next))
        }
        Step::Approve { credential, prepared, base } => {
            let mut signature = csc.sign_hash(&credential, &[prepared.hash()], &Authorization::Token(access)).await.map_err(paper::wrong)?;
            let Some(signature) = signature.pop() else { return bad("The provider sent no signature") };
            let mut tx = Tx::begin(&app.pool, Who::system(org, "form")).await?; let set = settings::load(&mut tx).await?; drop(tx); let tsa = set.timestamp_url.as_deref().map(|u| paper::tsa(app, u));
            // Refuses a signature that doesn't belong to the certificate.
            let pdf = paper::finish(&prepared, &signature, tsa.as_ref()).await?; let report = paper::verify(pdf.clone()).await?;
            let Some(cert) = report.last().filter(|_| paper::intact(&report)).and_then(|r| r.certificate.clone()) else { return Err(Error::Conflict("The provider's signature doesn't match the document".into())) };
            let mut d = Door::back(app, token, client, s.link).await?; d.need_open()?;
            if evidence::sha(&base_file(&mut d.tx, app, &d.a).await?) != base { return Err(Error::Conflict("Someone else signed at the same moment. Please sign once more.".into())); }
            let on = files::On { object_type: Some("agreement"), object_id: Some(d.a.id), column_key: Some(&format!("provider_signed:{}", d.a.version)), replaces: None }; let name = format!("{} - signed.pdf", d.a.title);
            files::store(&mut d.tx, app, &pdf, &name, "application/pdf", on).await?;
            let level = match credential.level { Some(Level::Qualified) => "qualified", Some(Level::Advanced) => "advanced", None => return bad("That certificate doesn't allow this kind of signature") };
            // An agreement is only as strong as its weakest signature.
            let mut issuers: Vec<String> = d.a.level_declared_by.iter().flat_map(|s| s.split("; ")).map(str::to_string).collect(); if !issuers.contains(&cert.issuer) { issuers.push(cert.issuer.clone()); }
            sqlx::query("update agreements set level_achieved = case when level_achieved = 'advanced' then level_achieved else $2 end, level_declared_by = $3 where id = $1").bind(d.a.id).bind(level).bind(issuers.join("; ")).execute(&mut *d.tx.c).await?;
            // The certificate names the person, so only its fingerprint goes into the part of the evidence that stays.
            let proof = json!({"name": p.name, "level": level, "issuer": cert.issuer, "certificate_sha256": cert.sha256, "valid_until": cert.until, "file_sha256": evidence::sha(&pdf), "timestamped": tsa.is_some()});
            apply(&mut d, s.signed, proof).await?; d.tx.commit().await?; Ok(None)
        }
    }
}
/// What the next signature goes on: the frozen file, or the one the last person signed.
async fn base_file(tx: &mut Tx, app: &App, a: &super::access::Agreement) -> Result<Vec<u8>> {
    if let Some(f) = jobs::provided(tx, a).await? { return files::bytes(tx, app, f).await; }
    let v = super::freeze::version(tx, a.id, a.version).await?; let Some(f) = v.pdf_file_id else { return Err(not_found("file")) }; let b = files::bytes(tx, app, f).await?;
    if evidence::sha(&b) == v.pdf_sha256 { Ok(b) } else { field("file", "The file has changed since it was sent") }
}
