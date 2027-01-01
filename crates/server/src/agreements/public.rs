//! What a signer sees and does through their personal link. Nobody here has an account; the link, and whatever the sender
//! asked for on top of it, is what lets them in. Payloads are built field by field.
use super::{access::{self, Agreement, Recipient, set_status}, content, evidence::{self, Entry}, fields::{self, Answers}, freeze, paper, plain::{self, Get}, send::{Person, replace, stop}, settings::{self, Settings}, texts};
use crate::{boards::files, business::documents, ctx::{App, Ctx, Tx, Who, hash_token, new_token}, error::{Error, Result, field, not_found}, platform::{account, limits::Client, mail::{self, Mail}}};
use axum::{Json, extract::{FromRef, FromRequestParts, Multipart, Path, Query, State}, http::{HeaderMap, HeaderValue, StatusCode, header, request::Parts}, response::{IntoResponse, Response}};
use base64::{Engine, engine::general_purpose::STANDARD};
use chrono::{DateTime, Utc};
use hmac::{Hmac, Mac};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::Sha256;
use uuid::Uuid;

/// The signed-in member, if there is one. Being signed in only matters for people who must sign with their account.
pub struct Maybe(pub Option<Ctx>);
impl<S> FromRequestParts<S> for Maybe where App: FromRef<S>, S: Send + Sync {
    type Rejection = std::convert::Infallible;
    async fn from_request_parts(p: &mut Parts, s: &S) -> std::result::Result<Self, Self::Rejection> { Ok(Maybe(Ctx::from_request_parts(p, s).await.ok().filter(|c| c.session.is_some()))) }
}

#[derive(sqlx::FromRow)]
pub struct Link { pub id: Uuid, pub org_id: Uuid, pub agreement_id: Uuid, pub recipient_id: Uuid, pub kind: String, pub host_id: Option<Uuid>, revoked_at: Option<DateTime<Utc>>, expires_at: Option<DateTime<Utc>>, code_hash: Option<String>, code_expires_at: Option<DateTime<Utc>>, attempts: i32, grant_hash: Option<String>, grant_expires_at: Option<DateTime<Utc>>, pub grant_method: Option<String> }
impl Link { fn cookie(&self) -> String { format!("ks_sign_{}", self.id.simple()) } }
const TRIES: i32 = 5;

/// Someone standing at the door with a working link.
pub struct Door { pub tx: Tx, pub link: Link, pub a: Agreement, pub rs: Vec<Recipient>, pub r: Recipient, pub settings: Settings, pub client: Client, unlocked: bool }
impl Door {
    pub async fn open(app: &App, token: &str, client: Client, headers: &HeaderMap) -> Result<Door> {
        app.limits.take("sign", &client.ip, 900, 900)?;
        let find = "select id, org_id, agreement_id, recipient_id, kind, host_id, revoked_at, expires_at, code_hash, code_expires_at, attempts, grant_hash, grant_expires_at, grant_method from agreement_links where token_hash = $1";
        let hash = hash_token(token);
        let mut all = Tx::all_orgs(&app.pool).await?; let link: Option<Link> = sqlx::query_as(find).bind(&hash).fetch_optional(&mut *all).await?; drop(all);
        let Some(link) = link else { app.limits.take("sign_unknown", &client.ip, 30, 900)?; return Err(not_found("link")) };
        let mut tx = Tx::begin(&app.pool, Who::system(link.org_id, "form")).await?;
        // Everything a signer does happens with the agreement locked, and the link is read again behind that lock: it may
        // have been revoked while waiting.
        let a = access::lock(&mut tx, link.agreement_id).await.map_err(|_| not_found("link"))?;
        let link: Link = sqlx::query_as(find).bind(&hash).fetch_one(&mut *tx.c).await?;
        if link.revoked_at.is_some() || link.expires_at.is_some_and(|t| t <= Utc::now()) { return Err(not_found("link")); }
        let rs = access::recipients(&mut tx, a.id).await?; let r = access::recipient(&rs, link.recipient_id)?.clone(); let settings = settings::load(&mut tx).await?;
        let given = headers.get("x-sign-grant").and_then(|h| h.to_str().ok()).map(str::to_string).or_else(|| cookie(headers, &app.cfg.cookie(&link.cookie(), false)));
        let unlocked = r.auth == "link" || (given.is_some_and(|g| link.grant_hash.as_deref() == Some(&hash_token(&g))) && link.grant_expires_at.is_some_and(|t| t > Utc::now()));
        Ok(Door { tx, link, a, rs, r, settings, client, unlocked })
    }
    /// Comes back from a signing provider. They were let in when they left, and the caller has checked that it's them.
    pub async fn back(app: &App, token: &str, client: Client, link: Uuid) -> Result<Door> { let mut d = Door::open(app, token, client, &HeaderMap::new()).await?; if d.link.id != link { return Err(not_found("link")); } d.unlocked = true; Ok(d) }
    pub fn state(&self) -> &'static str {
        let (a, r) = (&self.a, &self.r);
        match a.status.as_str() {
            "voided" => return "voided", "expired" => return "expired", "declined" => return if r.status == "withdrawn" { "withdrawn" } else { "declined" },
            "completed" => return if self.unlocked { "completed" } else { "locked" },
            _ if !a.out() => return "voided", _ if a.overdue() => return "expired", _ => {}
        }
        if r.must_finish() && !r.finished() && !access::active(a, &self.rs, r) { return "waiting"; }
        if !self.unlocked { return "locked"; }
        if r.finished() { "signed" } else { "open" }
    }
    /// Reading needs an unlocked door; what exactly is shown depends on the state.
    fn need_reading(&self) -> Result<()> { match self.state() { "open" | "signed" | "completed" => Ok(()), "locked" => Err(Error::Forbidden("Unlock this document first".into())), s => Err(closed(s)) } }
    pub fn need_open(&self) -> Result<()> { match self.state() { "open" => Ok(()), "locked" => Err(Error::Forbidden("Unlock this document first".into())), s => Err(closed(s)) } }
    pub fn ip(&self) -> Option<String> { settings::keep_ip(&self.settings.keep_ip, &self.client.ip) }
    pub async fn log(&mut self, kind: &str, data: Value, reason: Option<&str>) -> Result<String> {
        let ip = self.ip(); let agent = self.client.agent.clone();
        evidence::append(&mut self.tx, self.a.id, Entry { kind, recipient: Some(self.r.id), data, personal: &[("name", Some(&self.r.name)), ("email", self.r.email.as_deref()), ("ip", ip.as_deref()), ("agent", agent.as_deref()), ("reason", reason)] }).await
    }
    /// The first time someone really looks at it.
    async fn seen(&mut self) -> Result<()> {
        if self.r.viewed_at.is_some() || self.state() != "open" { return Ok(()); }
        sqlx::query("update agreement_recipients set viewed_at = now(), status = case when status in ('waiting','sent') then 'viewed' else status end where id = $1").bind(self.r.id).execute(&mut *self.tx.c).await?;
        self.r.viewed_at = Some(Utc::now());
        self.log("viewed", json!({"content_hash": self.a.content_hash, "version": self.a.version}), None).await?;
        if self.a.status == "sent" { set_status(&mut self.tx, &mut self.a, "viewed").await?; if let Some(d) = self.a.document_id { documents::mark_viewed(&mut self.tx, d).await?; } }
        Ok(())
    }
}
fn closed(state: &str) -> Error { Error::Conflict(match state { "voided" => "The sender has withdrawn this document", "expired" => "The time to sign this has passed. Ask the sender for a new link.", "waiting" => "Others sign first. You get a mail when it is your turn.", "declined" => "Signing was declined", "withdrawn" => "You withdrew your consent", "signed" => "You have already signed this", "completed" => "Everyone has signed this", _ => "This isn't open" }.into()) }
pub fn cookie(h: &HeaderMap, name: &str) -> Option<String> { h.get_all(header::COOKIE).iter().filter_map(|h| h.to_str().ok()).flat_map(|h| h.split(';')).filter_map(|kv| kv.trim().split_once('=')).find(|(k, _)| *k == name).map(|(_, v)| v.to_string()) }
fn mask(email: &str) -> String { match email.split_once('@') { Some((a, d)) => format!("{}…@{d}", a.chars().take(1).collect::<String>()), None => "…".into() } }

/// A stored picture as something a page can show without another request.
async fn picture(tx: &mut Tx, app: &App, id: Uuid) -> Result<Option<String>> {
    let mime: Option<String> = sqlx::query_scalar("select mime from files where id = $1 and mime in ('image/png','image/jpeg')").bind(id).fetch_optional(&mut *tx.c).await?;
    Ok(match mime { Some(m) => files::bytes(tx, app, id).await.ok().map(|b| format!("data:{m};base64,{}", STANDARD.encode(b))), None => None })
}
/// `value`, and for pictures and signatures how they look.
async fn shown(tx: &mut Tx, app: &App, v: &Value) -> Result<(Value, Value, Value)> {
    let file = v["file_id"].as_str().or(v.as_str()).and_then(|s| s.parse::<Uuid>().ok());
    let image = match file { Some(f) => json!(picture(tx, app, f).await?), None => Value::Null };
    Ok((v.clone(), image, v["text"].clone()))
}

/// Who this comes from, as a public page shows it.
pub async fn org(tx: &mut Tx) -> Result<Value> { Ok(sqlx::query_scalar("select jsonb_build_object('name', name, 'logo', settings->'branding'->'logo', 'color', settings->'branding'->'color') from orgs where id = cur_org()").fetch_one(&mut *tx.c).await?) }
pub async fn payload(app: &App, d: &mut Door, ctx: Option<&Ctx>) -> Result<Value> {
    let state = d.state(); let (a, r) = (d.a.clone(), d.r.clone());
    let org = org(&mut d.tx).await?;
    let sender: Option<Value> = sqlx::query_scalar("select jsonb_build_object('name', name, 'email', email) from users where id = $1").bind(a.owner_id.or(a.created_by)).fetch_optional(&mut *d.tx.c).await?;
    let me = json!({"id": r.id, "name": r.name, "email": if state == "locked" { r.email.as_deref().map(mask) } else { r.email.clone() }, "role": r.role, "meaning": r.meaning, "auth": r.auth, "language": r.lang(&a), "status": r.status, "in_person": d.link.kind == "in_person", "signed_in_as": (r.auth == "account").then(|| ctx.is_some_and(|c| r.user_id == Some(c.user)))});
    let mut out = json!({"state": state, "org": org, "sender": sender, "recipient": me, "agreement": {"title": a.title, "language": a.language, "expires_at": a.expires_at}, "tries_left": (state == "locked").then(|| (TRIES - d.link.attempts).max(0))});
    if !matches!(state, "open" | "signed" | "completed") { return Ok(out); }
    let v = freeze::version(&mut d.tx, a.id, a.version).await?; let fs = fields::of(&mut d.tx, a.id).await?;
    let saved: Value = sqlx::query_scalar("select field_values from agreement_progress where recipient_id = $1").bind(r.id).fetch_optional(&mut *d.tx.c).await?.unwrap_or_default();
    let saved = fields::answers(&saved); let company: Option<String> = sqlx::query_scalar("select name from companies where id = $1").bind(a.company_id).fetch_optional(&mut *d.tx.c).await?;
    let (_, today) = crate::platform::local_day(&mut d.tx).await?;
    let (mut mine, mut others) = (vec![], vec![]);
    for f in &fs {
        let own = f.recipient_id == Some(r.id);
        let by = d.rs.iter().find(|x| Some(x.id) == f.recipient_id);
        if own {
            let mut o = f.public(); let v = f.value.clone().filter(|_| r.finished()).or_else(|| saved.get(&f.id).cloned()).unwrap_or_else(|| fields::initial(f, &r, company.as_deref(), today));
            let (v, image, text) = shown(&mut d.tx, app, &v).await?; o["value"] = v; o["image"] = image; o["text"] = text; mine.push(o);
        } else if by.is_some_and(Recipient::finished) && let Some(v) = &f.value {
            let (v, image, text) = if f.is_file() { let (_, i, t) = shown(&mut d.tx, app, v).await?; (Value::Null, i, t) } else { (fields::shown(f, v).into(), Value::Null, Value::Null) };
            others.push(json!({"id": f.id, "kind": f.kind, "label": f.label, "page": f.page, "x": f.x, "y": f.y, "w": f.w, "h": f.h, "node_id": f.node_id, "by": by.map(|b| &b.name), "value": v, "signature_image": image, "text": text}));
        }
    }
    let mail = sender.as_ref().and_then(|s| s["email"].as_str()).unwrap_or(""); let (version, language, text) = texts::disclosure(&mut d.tx, r.lang(&a), org["name"].as_str().unwrap_or(""), mail).await?;
    let provider: Option<String> = if a.signature_level == "simple" { None } else { sqlx::query_scalar("select name from signing_providers where id = $1").bind(a.provider_id).fetch_optional(&mut *d.tx.c).await? };
    let s = &v.snapshot;
    out["agreement"] = json!({"title": a.title, "number": a.number, "message": a.message, "format": a.format, "content": s["content"], "language": a.language, "expires_at": a.expires_at, "signature_level": a.signature_level, "redirect_url": a.redirect_url, "content_hash": v.content_hash, "pdf_sha256": v.pdf_sha256, "document_type": a.document_type, "completed_at": a.completed_at, "signed_copy_ready": a.signed_file_id.is_some()});
    out["recipients"] = d.rs.iter().map(|x| json!({"name": x.name, "role": x.role, "status": x.status, "sign_order": x.sign_order, "me": x.id == r.id})).collect();
    out["fields"] = mine.into(); out["others"] = others.into(); out["document"] = s["document"].clone(); out["disclosure"] = json!({"version": version, "language": language, "text": text}); out["provider"] = json!(provider.map(|n| json!({"name": n})));
    Ok(out)
}

pub async fn get_h(State(app): State<App>, client: Client, Maybe(ctx): Maybe, h: HeaderMap, Path(token): Path<String>) -> Result<Json<Value>> { let mut d = Door::open(&app, &token, client, &h).await?; Ok(Json(payload(&app, &mut d, ctx.as_ref()).await?)) }

// ── who are you ──

fn code_hash(app: &App, link: Uuid, code: &str) -> Result<String> { let mut m = <Hmac<Sha256> as Mac>::new_from_slice(&app.key).map_err(|e| Error::Internal(e.into()))?; m.update(link.as_bytes()); m.update(code.as_bytes()); Ok(hex::encode(m.finalize().into_bytes())) }
pub async fn send_code_h(State(app): State<App>, client: Client, h: HeaderMap, Path(token): Path<String>) -> Result<Json<Value>> {
    let mut d = Door::open(&app, &token, client, &h).await?;
    if d.state() != "locked" { return Err(Error::Conflict("No code is needed".into())); }
    if d.link.attempts >= TRIES { return Err(locked_out()); }
    app.limits.take("sign_code", &d.r.id.to_string(), 5, 3600)?;
    let code = format!("{:06}", rand::random::<u32>() % 1_000_000); let lang = d.r.lang(&d.a).to_string(); let vars = [("code", code.as_str()), ("title", d.a.title.as_str())];
    let to = match d.r.auth.as_str() {
        "email_code" => { let Some(to) = d.r.email.clone() else { return Err(Error::Conflict("There is no address to send a code to".into())) };
            let s = texts::text(&lang, "code_subject", &vars); mail::queue(&mut d.tx, Mail { to: &to, subject: &s, heading: &s, body: &texts::text(&lang, "code_body", &vars), sensitive: true, related: Some(("agreement", d.a.id)), purpose: mail::Purpose::Essential, ..Default::default() }).await?; mask(&to) }
        "sms_code" => { let (Some(to), Some(url)) = (d.r.phone.clone(), d.settings.sms_url.clone()) else { return Err(Error::Conflict("Text messages aren't set up. Ask the sender for another way.".into())) };
            settings::sms(&app, &url, d.settings.sms_secret.as_deref(), &to, &texts::text(&lang, "code_subject", &vars)).await?; format!("…{}", to.chars().rev().take(2).collect::<Vec<_>>().into_iter().rev().collect::<String>()) }
        _ => return Err(Error::Conflict("No code can be sent for this document".into())),
    };
    sqlx::query("update agreement_links set code_hash = $2, code_expires_at = now() + interval '10 minutes' where id = $1").bind(d.link.id).bind(code_hash(&app, d.link.id, &code)?).execute(&mut *d.tx.c).await?;
    d.log("code_sent", json!({"by": d.r.auth}), None).await?; d.tx.commit().await?; Ok(Json(json!({"state": "locked", "sent_to": to})))
}
fn locked_out() -> Error { Error::Conflict("Too many wrong codes. Ask the sender for a new link.".into()) }

#[derive(Default, Deserialize)] #[serde(default)] pub struct Unlock { code: Option<String>, password: Option<String> }
pub async fn unlock_h(State(app): State<App>, client: Client, Maybe(ctx): Maybe, h: HeaderMap, Path(token): Path<String>, Json(b): Json<Unlock>) -> Result<Response> {
    let mut d = Door::open(&app, &token, client, &h).await?;
    if d.unlocked { return Ok(Json(payload(&app, &mut d, ctx.as_ref()).await?).into_response()); }
    if d.state() != "locked" { return Err(closed(d.state())); }
    // Someone who isn't signed in hasn't guessed anything yet.
    if d.r.auth == "account" { let Some(c) = &ctx else { return Err(Error::Unauthorized) }; if Some(c.user) != d.r.user_id { return Err(Error::Forbidden("This document is for someone else. Sign in with the account it was sent to.".into())); } }
    if let Some(c) = &ctx && d.r.auth == "account" { app.limits.take("confirm", &c.user.to_string(), 10, 900)?; }
    // Counted before checking and kept whatever happens next, so parallel guesses can't share a try.
    let tries: Option<i32> = sqlx::query_scalar("update agreement_links set attempts = attempts + 1 where id = $1 and attempts < $2 returning attempts").bind(d.link.id).bind(TRIES).fetch_optional(&mut *d.tx.c).await?;
    let Some(tries) = tries else { return Err(locked_out()) };
    let code = b.code.as_deref().unwrap_or("").trim().to_string();
    let ok = match d.r.auth.as_str() {
        "access_code" => { let hash: Option<String> = sqlx::query_scalar("select access_code_hash from agreement_codes where recipient_id = $1").bind(d.r.id).fetch_optional(&mut *d.tx.c).await?; crate::auth::verify_password(code, hash).await? }
        "email_code" | "sms_code" => { let given = code_hash(&app, d.link.id, &code)?; d.link.code_expires_at.is_some_and(|t| t > Utc::now()) && d.link.code_hash.as_deref().is_some_and(|c| subtle::ConstantTimeEq::ct_eq(c.as_bytes(), given.as_bytes()).into()) }
        "account" => {
            let (user, hash, two): (Uuid, String, bool) = sqlx::query_as("select id, password_hash, totp_enabled from users where id = $1").bind(d.r.user_id).fetch_one(&mut *d.tx.c).await?;
            crate::auth::verify_password(b.password.unwrap_or_default(), Some(hash)).await? && (!two || account::second_factor(&app, user, &code).await?)
        }
        _ => false,
    };
    if !ok {
        let method = d.r.auth.clone(); d.log("unlock_failed", json!({"by": method, "tries": tries}), None).await?; d.tx.commit().await?;
        if tries >= TRIES { return Err(locked_out()); }
        return field(if method == "account" { "password" } else { "code" }, format!("That isn't right. {} left.", if TRIES - tries == 1 { "1 try".into() } else { format!("{} tries", TRIES - tries) }));
    }
    // Signing with an account is meant to happen right after entering the password.
    let grant = new_token("gr_"); let minutes = if d.r.auth == "account" { 30 } else { 720 };
    sqlx::query("update agreement_links set attempts = 0, code_hash = null, code_expires_at = null, grant_hash = $2, grant_method = $3, grant_expires_at = now() + make_interval(mins => $4) where id = $1").bind(d.link.id).bind(hash_token(&grant)).bind(&d.r.auth).bind(minutes).execute(&mut *d.tx.c).await?;
    d.unlocked = true; let method = d.r.auth.clone(); d.log("unlocked", json!({"by": method}), None).await?;
    let mut v = payload(&app, &mut d, ctx.as_ref()).await?; v["grant"] = grant.clone().into();
    let set = format!("{}={grant}; Path=/api/v1/public/sign; HttpOnly; SameSite=Strict; Max-Age={}{}", app.cfg.cookie(&d.link.cookie(), false), minutes * 60, if app.cfg.secure_cookies { "; Secure" } else { "" });
    d.tx.commit().await?;
    let mut res = Json(v).into_response(); res.headers_mut().insert(header::SET_COOKIE, HeaderValue::from_str(&set).map_err(|e| Error::Internal(e.into()))?); Ok(res)
}

// ── reading ──

#[derive(Default, Deserialize)] #[serde(default)] pub struct Seen { pages: std::collections::BTreeMap<String, i64> }
pub async fn view_h(State(app): State<App>, client: Client, h: HeaderMap, Path(token): Path<String>, Json(b): Json<Seen>) -> Result<Json<Value>> {
    let mut d = Door::open(&app, &token, client, &h).await?; d.need_reading()?; d.seen().await?;
    // Page numbers and milliseconds only; an hour per page is as much as anyone reads.
    let pages: Value = b.pages.iter().filter(|(k, _)| k.parse::<u16>().is_ok()).take(2000).map(|(k, v)| (k.clone(), json!((*v).clamp(0, 3_600_000)))).collect::<serde_json::Map<_, _>>().into();
    let n = sqlx::query("update agreement_views set pages = pages || $2 where id = (select id from agreement_views where recipient_id = $1 and at > now() - interval '30 minutes' order by at desc limit 1)").bind(d.r.id).bind(&pages).execute(&mut *d.tx.c).await?.rows_affected();
    if n == 0 { sqlx::query("insert into agreement_views (agreement_id, recipient_id, pages) values ($1, $2, $3)").bind(d.a.id).bind(d.r.id).bind(&pages).execute(&mut *d.tx.c).await?; }
    let s = d.state(); d.tx.commit().await?; Ok(Json(json!({"state": s})))
}
async fn file(app: App, token: String, client: Client, h: HeaderMap, q: Get, what: &str) -> Result<Response> {
    let mut d = Door::open(&app, &token, client, &h).await?; d.need_reading()?;
    let (id, name) = match what {
        "file" if d.a.signed_file_id.is_none() => { d.seen().await?; (freeze::version(&mut d.tx, d.a.id, d.a.version).await?.pdf_file_id, "") }
        "certificate" => (d.a.certificate_file_id, " - certificate"), _ => (d.a.signed_file_id, " - signed"),
    };
    let Some(id) = id else { return Err(Error::Conflict(if d.a.status == "completed" { "The signed copy is being made. Try again in a moment." } else { "Not everyone has signed yet" }.into())) };
    if q.yes() { d.log("downloaded", json!({"file": what}), None).await?; }
    let r = plain::pdf(files::bytes(&mut d.tx, &app, id).await?, &plain::file_name(&d.a, name), q.yes())?; d.tx.commit().await?; Ok(r)
}
/// A picture in the text, for the page where the text is read. Only those that the version being signed really shows.
pub async fn picture_h(State(app): State<App>, client: Client, h: HeaderMap, Path((token, id)): Path<(String, Uuid)>) -> Result<Response> {
    let mut d = Door::open(&app, &token, client, &h).await?; d.need_reading()?;
    let v = freeze::version(&mut d.tx, d.a.id, d.a.version).await?;
    let there = content::nodes(&v.snapshot["content"], "image").iter().any(|n| n["attrs"]["src"].as_str().and_then(content::picture) == Some(id));
    let mime: Option<String> = if there { sqlx::query_scalar("select mime from files where id = $1 and mime in ('image/png','image/jpeg')").bind(id).fetch_optional(&mut *d.tx.c).await? } else { None };
    let mime = mime.ok_or_else(|| Error::NotFound("There is no such picture in this document".into()))?; let b = files::bytes(&mut d.tx, &app, id).await?; d.tx.commit().await?;
    let mut r = Response::new(axum::body::Body::from(b));
    for (k, v) in [(header::CONTENT_TYPE, mime.as_str()), (header::CACHE_CONTROL, "private, max-age=3600"), (header::CONTENT_SECURITY_POLICY, "default-src 'none'; sandbox"), (header::REFERRER_POLICY, "no-referrer"), (header::X_CONTENT_TYPE_OPTIONS, "nosniff")] { r.headers_mut().insert(k, HeaderValue::from_str(v).map_err(|e| Error::Internal(e.into()))?); }
    Ok(r)
}
pub async fn file_h(State(app): State<App>, client: Client, h: HeaderMap, Path(token): Path<String>, Query(q): Query<Get>) -> Result<Response> { file(app, token, client, h, q, "file").await }
pub async fn signed_h(State(app): State<App>, client: Client, h: HeaderMap, Path(token): Path<String>, Query(q): Query<Get>) -> Result<Response> { file(app, token, client, h, q, "signed").await }
pub async fn certificate_h(State(app): State<App>, client: Client, h: HeaderMap, Path(token): Path<String>, Query(q): Query<Get>) -> Result<Response> { file(app, token, client, h, q, "certificate").await }

// ── filling in ──

/// Checks answers to the signer's own fields. Naming someone else's field is refused, not skipped.
pub async fn take_answers(d: &mut Door, given: &Value) -> Result<Answers> {
    let Some(m) = given.as_object() else { return Err(Error::Bad("Send {field id: value}".into())) };
    let fs = fields::of(&mut d.tx, d.a.id).await?; let mut out = Answers::new();
    for (k, v) in m {
        let Some(f) = k.parse::<Uuid>().ok().and_then(|k| fs.iter().find(|f| f.id == k && f.recipient_id == Some(d.r.id))) else { return Err(Error::Forbidden("That isn't your field".into())) };
        let v = match f.kind.as_str() {
            "signature" | "initials" => continue,
            _ if f.is_file() => match v.as_str().filter(|s| !s.is_empty()) {
                None => Value::Null,
                Some(s) => { let ok: bool = sqlx::query_scalar("select exists (select 1 from files where id::text = $1 and object_type = 'agreement_upload' and object_id = $2 and column_key = $3)").bind(s).bind(d.r.id).bind(k).fetch_one(&mut *d.tx.c).await?; if !ok { return field(&format!("fields.{k}"), "Upload the file again"); } s.into() }
            },
            _ => fields::check(f, v)?,
        };
        out.insert(f.id, v);
    }
    Ok(out)
}
pub async fn save(d: &mut Door, a: &Answers) -> Result<()> {
    let v: Value = a.iter().map(|(k, v)| (k.to_string(), v.clone())).collect::<serde_json::Map<_, _>>().into();
    sqlx::query("insert into agreement_progress (recipient_id, field_values) values ($1, $2) on conflict (recipient_id) do update set field_values = agreement_progress.field_values || excluded.field_values, updated_at = now()").bind(d.r.id).bind(v).execute(&mut *d.tx.c).await?; Ok(())
}
pub async fn fields_h(State(app): State<App>, client: Client, h: HeaderMap, Path(token): Path<String>, Json(b): Json<Value>) -> Result<Json<Value>> {
    let mut d = Door::open(&app, &token, client, &h).await?; d.need_open()?;
    let a = take_answers(&mut d, &b).await?; save(&mut d, &a).await?; d.tx.commit().await?; Ok(Json(json!({"state": "open", "saved": a.len()})))
}
/// Which of the allowed types this is, by content. Anything else is refused, whatever its name says.
pub async fn sniff(b: &[u8]) -> Result<&'static str> {
    let wrong = |e: Error| Error::Field { field: "file".into(), message: e.to_string() };
    if b.starts_with(b"%PDF-") { paper::inspect(b.to_vec()).await.map_err(wrong)?; return Ok("application/pdf"); }
    let mime = if b.starts_with(b"\x89PNG\r\n\x1a\n") { "image/png" } else if b.starts_with(&[0xff, 0xd8, 0xff]) { "image/jpeg" } else { return field("file", "Only PDF, PNG and JPEG files can be added") };
    paper::image_info(b.to_vec()).await.map_err(wrong)?; Ok(mime)
}
pub async fn files_h(State(app): State<App>, client: Client, h: HeaderMap, Path(token): Path<String>, mut form: Multipart) -> Result<(StatusCode, Json<Value>)> {
    let org = { let d = Door::open(&app, &token, client.clone(), &h).await?; d.need_open()?; app.limits.take("sign_files", &d.r.id.to_string(), 40, 3600)?; d.link.org_id };
    let (Some((name, bytes)), rest) = plain::one_file(&mut form, plain::MAX_FILE).await? else { return field("file", "Attach a file") };
    crate::scan::tell(&app, org, &client, crate::scan::look(&app, &bytes[..], &name).await).await?;
    let mime = sniff(&bytes).await?;
    let mut d = Door::open(&app, &token, client, &h).await?; d.need_open()?;
    let fs = fields::of(&mut d.tx, d.a.id).await?;
    let Some(f) = rest.get("field_id").and_then(|k| k.parse::<Uuid>().ok()).and_then(|k| fs.iter().find(|f| f.id == k && f.recipient_id == Some(d.r.id) && matches!(f.kind.as_str(), "image" | "stamp" | "file"))) else { return field("field_id", "Choose one of your own file fields") };
    if f.kind != "file" && mime == "application/pdf" { return field("file", "Choose a picture"); }
    // Not attached to the agreement yet: nobody else sees it before this person finishes.
    let on = files::On { object_type: Some("agreement_upload"), object_id: Some(d.r.id), column_key: Some(&f.id.to_string()), replaces: None };
    let id = files::store(&mut d.tx, &app, &bytes, &name, mime, on).await?;
    save(&mut d, &[(f.id, json!(id))].into()).await?; d.tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({"file_id": id, "field_id": f.id, "name": name}))))
}

// ── saying no ──

#[derive(Default, Deserialize)] #[serde(default)] pub struct Why { reason: Option<String>, message: Option<String> }
impl Why { fn text(&self) -> Option<String> { self.reason.as_ref().or(self.message.as_ref()).map(|s| s.trim().chars().take(2000).collect::<String>()).filter(|s| !s.is_empty()) } }
async fn refuse(app: App, token: String, client: Client, h: HeaderMap, b: Why, status: &str) -> Result<Json<Value>> {
    let mut d = Door::open(&app, &token, client, &h).await?; d.need_open()?;
    if !d.r.must_finish() { return Err(Error::Conflict("There is nothing to sign here".into())); }
    let why = b.text(); if status == "declined" && why.is_none() { return field("reason", "Say why, so the sender can react"); }
    sqlx::query("update agreement_recipients set status = $2, declined_at = now(), decline_reason = $3 where id = $1").bind(d.r.id).bind(status).bind(&why).execute(&mut *d.tx.c).await?;
    sqlx::query("delete from agreement_progress where recipient_id = $1").bind(d.r.id).execute(&mut *d.tx.c).await?;
    d.log(if status == "declined" { "declined" } else { "consent_withdrawn" }, json!({}), why.as_deref()).await?;
    stop(&mut d.tx, &mut d.a, "declined").await?;
    let title = if status == "declined" { format!("{} declined to sign {}", d.r.name, d.a.name()) } else { format!("{} doesn't want to sign {} electronically", d.r.name, d.a.name()) };
    access::tell_owner(&mut d.tx, &d.a, &title, why.as_deref()).await?; d.tx.commit().await?; Ok(Json(json!({"state": status})))
}
pub async fn decline_h(State(app): State<App>, client: Client, h: HeaderMap, Path(token): Path<String>, Json(b): Json<Why>) -> Result<Json<Value>> { refuse(app, token, client, h, b, "declined").await }
pub async fn withdraw_h(State(app): State<App>, client: Client, h: HeaderMap, Path(token): Path<String>, crate::business::actions::Maybe(b): crate::business::actions::Maybe<Why>) -> Result<Json<Value>> { refuse(app, token, client, h, b, "withdrawn").await }
/// Paper or anything else: the sender is told, and the request stays open meanwhile.
pub async fn another_way_h(State(app): State<App>, client: Client, h: HeaderMap, Path(token): Path<String>, crate::business::actions::Maybe(b): crate::business::actions::Maybe<Why>) -> Result<Json<Value>> {
    let mut d = Door::open(&app, &token, client, &h).await?; if !matches!(d.state(), "open" | "locked") { return Err(closed(d.state())); }
    app.limits.take("sign_another", &d.r.id.to_string(), 3, 3600)?; let why = b.text();
    d.log("another_way_requested", json!({}), why.as_deref()).await?; let s = d.state();
    access::tell_owner(&mut d.tx, &d.a, &format!("{} asks to sign {} another way", d.r.name, d.a.name()), why.as_deref()).await?; d.tx.commit().await?; Ok(Json(json!({"state": s})))
}
pub async fn delegate_h(State(app): State<App>, client: Client, h: HeaderMap, Path(token): Path<String>, Json(b): Json<Person>) -> Result<Json<Value>> {
    let mut d = Door::open(&app, &token, client, &h).await?; d.need_open()?;
    if !d.r.must_finish() || matches!(d.r.auth.as_str(), "account" | "sms_code") { return Err(Error::Conflict("Only you can sign this. Ask the sender to name someone else.".into())); }
    if b.reason.as_deref().is_none_or(|r| r.trim().is_empty()) { return field("reason", "Say why someone else signs"); }
    let n: i64 = sqlx::query_scalar("select count(*) from agreement_events where recipient_id = $1 and kind = 'delegated'").bind(d.r.id).fetch_one(&mut *d.tx.c).await?; if n >= 3 { return Err(Error::Conflict("This was passed on too often. Ask the sender.".into())); }
    let r = d.r.clone(); replace(&mut d.tx, &d.a, &r, &b, "delegated").await?;
    access::tell_owner(&mut d.tx, &d.a, &format!("{} asked {} to sign {} instead", r.name, b.name.trim(), d.a.name()), b.reason.as_deref()).await?; d.tx.commit().await?;
    Ok(Json(json!({"state": "delegated"})))
}
