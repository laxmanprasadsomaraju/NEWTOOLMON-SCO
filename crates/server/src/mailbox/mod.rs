//! People's own mailboxes at Google and Microsoft: mail with a client on the client's page, writing from there, and contacts.
//!
//! A mailbox is private. Only the person who connected it reads from it, signed in, never an agent or an access token.
//! Nothing read is kept: a mail becomes part of the client's history when its owner puts it there.
pub mod provider;
pub mod series;
use crate::{auth::valid_email, business::util::id as uuid_of, crud, ctx::{App, Ctx, Tx, Who, cookie, hash_token, new_token}, error::{Error, Result, bad, field, not_found}, platform, sealed, security::{begin, finish}};
use axum::{Json, Router, extract::{FromRequestParts, Path, Query, Request, State}, http::{StatusCode, header}, response::{AppendHeaders, IntoResponse, Response}, routing::{delete, get, post, put}};
use chrono::Utc;
use keystead_core::caps::{Access, Module};
use provider::{Draft, Keys, Letter, Provider};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::HashMap, sync::{LazyLock, Mutex}, time::{Duration, Instant}};
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new().route("/mail-apps", get(apps)).route("/mail-apps/{provider}", put(save_app).delete(drop_app)).route("/mailboxes", get(list)).route("/mailboxes/connect", post(connect)).route("/mailboxes/callback", get(callback)).route("/mailboxes/{id}", delete(disconnect))
        .route("/mail", get(letters)).route("/mailboxes/{id}/mail/{mail}", get(one)).route("/mailboxes/{id}/mail/{mail}/keep", post(keep)).route("/mailboxes/{id}/send", post(send)).route("/mailboxes/{id}/contacts", get(cards).post(bring)).merge(series::routes())
}
/// Somebody sitting here. What is in a mailbox can hold instructions somebody planted, so no agent reads it.
fn person(ctx: &Ctx) -> Result<()> { if ctx.session.is_none() || ctx.who.agent.is_some() { return Err(Error::Forbidden("Mailboxes are only for people who are signed in".into())); } ctx.who.need(Module::Crm, Access::Read) }

// ── the company's app ──
fn redirect(app: &App) -> String { format!("{}/api/v1/mailboxes/callback", app.cfg.public_url.trim_end_matches('/')) }
async fn apps(ctx: Ctx) -> Result<Json<Value>> {
    ctx.who.admin()?; let mut tx = ctx.tx().await?;
    let v: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('provider', a.provider, 'client_id', a.client_id, 'tenant', a.tenant, 'mailboxes', (select count(*) from mailboxes m where m.provider = a.provider)) from mail_apps a order by 1").fetch_all(&mut *tx.c).await?;
    Ok(Json(json!({"data": v, "redirect_uri": redirect(&ctx.app)})))
}
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct AppIn { client_id: String, client_secret: Option<String>, tenant: Option<String> }
async fn save_app(ctx: Ctx, Path(p): Path<String>, Json(b): Json<AppIn>) -> Result<Json<Value>> {
    ctx.who.admin()?; if ctx.session.is_none() { return Err(Error::Forbidden("Sign in to change this".into())); } let p = Provider::parse(&p)?;
    let plain = |s: &str, n: usize| (1..=n).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_graphic()); let id = b.client_id.trim(); if !plain(id, 300) { return field("client_id", "Paste the client ID the provider shows"); }
    let secret = b.client_secret.as_deref().map(str::trim).filter(|s| !s.is_empty()); if secret.is_some_and(|s| !plain(s, 500)) { return field("client_secret", "Paste the client secret the provider shows"); }
    let tenant = b.tenant.as_deref().map(str::trim).filter(|t| !t.is_empty()).unwrap_or("common"); if tenant.len() > 200 || !tenant.bytes().all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b)) || tenant.starts_with('.') { return field("tenant", "The tenant is an ID such as 1b2c…, or your domain"); }
    let mut tx = ctx.tx().await?; let old: Option<String> = sqlx::query_scalar("select client_id from mail_apps where provider = $1").bind(p.key()).fetch_optional(&mut *tx.c).await?;
    // A secret belongs to one app: under another ID the old one would be sent to somebody else's.
    if secret.is_none() && old.as_deref() != Some(id) { return field("client_secret", "Enter the client secret"); }
    match secret { Some(s) => sqlx::query("insert into mail_apps (provider, client_id, client_secret, tenant) values ($1, $2, $3, $4) on conflict (org_id, provider) do update set client_id = excluded.client_id, client_secret = excluded.client_secret, tenant = excluded.tenant, updated_at = now()").bind(p.key()).bind(id).bind(sealed::seal(&ctx.app, s)?).bind(tenant), None => sqlx::query("update mail_apps set tenant = $2, updated_at = now() where provider = $1").bind(p.key()).bind(tenant) }.execute(&mut *tx.c).await?;
    platform::audit(&mut tx, "updated", "mail_app", ctx.who.org, p.name(), json!({"client_id": id})).await?; tx.commit().await?; apps(ctx).await
}
async fn drop_app(ctx: Ctx, Path(p): Path<String>) -> Result<StatusCode> {
    ctx.who.admin()?; let p = Provider::parse(&p)?; let mut tx = ctx.tx().await?; if sqlx::query("delete from mail_apps where provider = $1").bind(p.key()).execute(&mut *tx.c).await?.rows_affected() == 0 { return Err(not_found("App")); }
    // Without the app nobody can use these any more, so the keys to people's mail go too.
    let gone: Vec<(Uuid, String)> = sqlx::query_as("delete from mailboxes where provider = $1 returning id, secret").bind(p.key()).fetch_all(&mut *tx.c).await?; platform::audit(&mut tx, "deleted", "mail_app", ctx.who.org, p.name(), json!({"mailboxes": gone.len()})).await?; tx.commit().await?;
    for (id, s) in gone { forget(id); if let Ok(s) = sealed::open(&ctx.app, &s) { provider::give_back(&ctx.app, p, &s).await; } } Ok(StatusCode::NO_CONTENT)
}
async fn keys(app: &App, tx: &mut Tx, p: Provider) -> Result<Keys> {
    let r: Option<(String, String, String)> = sqlx::query_as("select client_id, client_secret, tenant from mail_apps where provider = $1").bind(p.key()).fetch_optional(&mut *tx.c).await?; let Some((client_id, s, tenant)) = r else { return bad(format!("An admin has to set up {} first, under Settings, Email accounts", p.name())) };
    Ok(Keys { provider: p, client_id, client_secret: sealed::open(app, &s)?, tenant })
}

// ── connecting one's own ──
async fn list(ctx: Ctx) -> Result<Json<Value>> {
    person(&ctx)?; let mut tx = ctx.tx().await?;
    let v: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', id, 'provider', provider, 'email', email, 'name', name, 'created_at', created_at, 'used_at', used_at, 'last_error', last_error) from mailboxes where user_id = cur_user() order by created_at, id").fetch_all(&mut *tx.c).await?;
    let can: Vec<String> = sqlx::query_scalar("select provider from mail_apps order by 1").fetch_all(&mut *tx.c).await?; Ok(Json(json!({"data": v, "available": can})))
}
fn jar(state: &str) -> String { format!("ks_mail_{}", &hash_token(state)[..12]) }
fn slip(app: &App, state: &str, value: &str, secs: i64) -> String { format!("{}={value}; Path=/api/v1/mailboxes; HttpOnly; SameSite=Lax; Max-Age={secs}{}", app.cfg.cookie(&jar(state), false), if app.cfg.secure_cookies { "; Secure" } else { "" }) }
#[derive(Deserialize)] struct Go { provider: String, /** Where to go on afterwards. */ next: Option<String> }
async fn connect(ctx: Ctx, Json(b): Json<Go>) -> Result<Response> {
    person(&ctx)?; ctx.app.limits.take("mail-connect", &ctx.user.to_string(), 20, 600)?; let p = Provider::parse(&b.provider)?; let k = keys(&ctx.app, &mut ctx.tx().await?, p).await?;
    let (verifier, browser) = (new_token(""), new_token("")); let state = begin(&ctx.app, "mailbox", Some(ctx.who.org), Some(ctx.user), &json!({"provider": p.key(), "client_id": k.client_id, "verifier": verifier, "browser": hash_token(&browser), "next": crate::security::sso::page(b.next)})).await?;
    Ok((AppendHeaders([(header::SET_COOKIE, slip(&ctx.app, &state, &browser, 600))]), Json(json!({"url": provider::leave(&ctx.app, &k, &redirect(&ctx.app), &state, &verifier)}))).into_response())
}
#[derive(Deserialize)] struct Return { state: Option<String>, code: Option<String> }
/// Ends on the settings page, with a word about how it went. What the provider wrote is never shown: anyone can put anything in the address.
async fn callback(State(app): State<App>, client: platform::limits::Client, Query(q): Query<Return>, req: Request) -> Result<Response> {
    app.limits.take("mail-back", &client.ip, 60, 300)?; let (mut parts, _) = req.into_parts(); let state = q.state.unwrap_or_default();
    let to = |how: &str| format!("/settings/mailboxes?mailbox={how}");
    let to = match arrive(&app, &mut parts, &state, q.code).await { Ok(next) if next == "/" => to("connected"), Ok(next) => next, Err(Why(w)) => to(w), Err(Broken(e)) => { tracing::info!(error = ?e, "mailbox not connected"); to("provider") } };
    Ok((StatusCode::SEE_OTHER, [(header::LOCATION, to), (header::CACHE_CONTROL, "no-store".into()), (header::REFERRER_POLICY, "no-referrer".into()), (header::SET_COOKIE, slip(&app, &state, "", 0))]).into_response())
}
enum No { Why(&'static str), Broken(Error) }
use No::*;
impl<E: Into<Error>> From<E> for No { fn from(e: E) -> Self { Broken(e.into()) } }
async fn arrive(app: &App, parts: &mut axum::http::request::Parts, state: &str, code: Option<String>) -> std::result::Result<String, No> {
    let Some(b) = finish(app, &["mailbox"], state).await? else { return Err(Why("expired")) }; let s = |k: &str| b.data[k].as_str().unwrap_or("").to_string();
    let same = cookie(parts, &app.cfg.cookie(&jar(state), false)).is_some_and(|c| hash_token(&c) == s("browser"));
    let ctx = Ctx::from_request_parts(parts, app).await.ok().filter(|c| same && Some(c.user) == b.user && Some(c.who.org) == b.org); let Some(ctx) = ctx else { return Err(Why("browser")) }; person(&ctx)?;
    let Some(code) = code.filter(|c| c.len() < 4000) else { return Err(Why("refused")) }; let p = Provider::parse(&s("provider"))?; let k = keys(app, &mut ctx.tx().await?, p).await?; if k.client_id != s("client_id") { return Err(Why("expired")); }
    let Some(t) = provider::trade(app, &k, &code, &redirect(app), &s("verifier")).await? else { return Err(Why("expired")) }; let Some(refresh) = &t.refresh_token else { return Err(Why("incomplete")) };
    if p == Provider::Google && !(t.scope.contains("gmail.readonly") && t.scope.contains("gmail.send")) { provider::give_back(app, p, refresh).await; return Err(Why("incomplete")); }
    let me = provider::whose(app, p, &t.access_token).await?; let mut tx = ctx.tx().await?;
    let id: Uuid = sqlx::query_scalar("insert into mailboxes (user_id, provider, email, name, secret, scopes) values (cur_user(), $1, $2, $3, $4, $5) on conflict (org_id, user_id, provider, email) do update set secret = excluded.secret, name = excluded.name, scopes = excluded.scopes, last_error = null, updated_at = now() returning id")
        .bind(p.key()).bind(&me.address).bind(&me.name).bind(sealed::seal(app, refresh)?).bind(t.scope.split_whitespace().map(String::from).collect::<Vec<_>>()).fetch_one(&mut *tx.c).await?;
    platform::audit(&mut tx, "connected", "mailbox", id, p.name(), json!({})).await?; tx.commit().await?; remember(id, &t); Ok(s("next"))
}
async fn disconnect(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> {
    person(&ctx)?; let mut tx = ctx.tx().await?; let r: Option<(String, String)> = sqlx::query_as("delete from mailboxes where id = $1 and user_id = cur_user() returning provider, secret").bind(id).fetch_optional(&mut *tx.c).await?; let Some((p, s)) = r else { return Err(not_found("Mailbox")) };
    let p = Provider::parse(&p)?; platform::audit(&mut tx, "disconnected", "mailbox", id, p.name(), json!({})).await?; tx.commit().await?; forget(id); if let Ok(s) = sealed::open(&ctx.app, &s) { provider::give_back(&ctx.app, p, &s).await; } Ok(StatusCode::NO_CONTENT)
}

/// Keys that open a mailbox for an hour. Only in memory; the lasting one is sealed in the database.
static FRESH: LazyLock<Mutex<HashMap<Uuid, (String, Instant)>>> = LazyLock::new(Default::default);
fn remember(id: Uuid, t: &provider::Tokens) { let mut f = FRESH.lock().unwrap(); f.retain(|_, v| v.1 > Instant::now()); f.insert(id, (t.access_token.clone(), Instant::now() + Duration::from_secs(t.expires_in.clamp(0, 3600).saturating_sub(120) as u64))); }
pub fn forget(id: Uuid) { FRESH.lock().unwrap().remove(&id); }
struct Mailbox { id: Uuid, provider: Provider, email: String, name: String, token: String }
async fn open(app: &App, who: &Who, id: Uuid) -> Result<Mailbox> {
    let mut tx = Tx::begin(&app.pool, who.clone()).await?; let r: Option<(String, String, String, String)> = sqlx::query_as("select provider, email, name, secret from mailboxes where id = $1 and user_id = cur_user()").bind(id).fetch_optional(&mut *tx.c).await?; let Some((p, email, name, secret)) = r else { return Err(not_found("Mailbox")) };
    let provider = Provider::parse(&p)?; let k = keys(app, &mut tx, provider).await?; tx.commit().await?;
    let kept = FRESH.lock().unwrap().get(&id).filter(|v| v.1 > Instant::now()).map(|v| v.0.clone()); if let Some(token) = kept { return Ok(Mailbox { id, provider, email, name, token }); }
    let got = provider::renew(app, &k, &sealed::open(app, &secret)?).await?; let mut tx = Tx::begin(&app.pool, who.clone()).await?;
    let Some(t) = got else { sqlx::query("update mailboxes set last_error = 'Connect it again' where id = $1").bind(id).execute(&mut *tx.c).await?; tx.commit().await?; return bad(format!("{} no longer accepts the connection to {email}. Connect it again in Settings, Email accounts.", provider.name())) };
    // Some providers hand out a new lasting key each time, and the old one ends some day.
    let next = t.refresh_token.as_deref().map(|r| sealed::seal(app, r)).transpose()?; sqlx::query("update mailboxes set secret = coalesce($2, secret), used_at = now(), last_error = null where id = $1").bind(id).bind(next).execute(&mut *tx.c).await?; tx.commit().await?;
    remember(id, &t); Ok(Mailbox { id, provider, email, name, token: t.access_token })
}

// ── mail with a client ──
#[derive(Deserialize, Default, Clone)] struct About { company_id: Option<Uuid>, contact_id: Option<Uuid>, deal_id: Option<Uuid> }
/// Everybody's addresses there, for a client the caller may see.
async fn addresses(tx: &mut Tx, a: &About) -> Result<Vec<String>> {
    let (mut company, mut contact) = (a.company_id, a.contact_id); if let Some(d) = a.deal_id { let d = crud::fetch(tx, crud::resource("deals")?, d).await?; company = uuid_of(&d["company_id"]); contact = uuid_of(&d["contact_id"]); }
    let mut out = vec![]; if let Some(c) = contact { out.extend(crud::fetch(tx, crud::resource("contacts")?, c).await?["email"].as_str().map(str::to_lowercase)); }
    if let Some(c) = company.filter(|_| a.contact_id.is_none()) { out.extend(crud::fetch(tx, crud::resource("companies")?, c).await?["email"].as_str().map(str::to_lowercase)); out.extend(sqlx::query_scalar::<_, String>("select lower(email) from contacts where company_id = $1 and deleted_at is null and email <> '' order by updated_at desc limit 25").bind(c).fetch_all(&mut *tx.c).await?); }
    if company.or(contact).is_none() { return field("company_id", "Say which company, contact or deal"); }
    out.retain(|e| valid_email(e)); out.sort(); out.dedup(); Ok(out)
}
#[derive(Deserialize)] struct Look { company_id: Option<Uuid>, contact_id: Option<Uuid>, deal_id: Option<Uuid>, mailbox: Option<Uuid>, page: Option<String> }
async fn letters(ctx: Ctx, Query(q): Query<Look>) -> Result<Json<Value>> {
    person(&ctx)?; ctx.app.limits.take("mail-read", &ctx.user.to_string(), 120, 60)?; let mut tx = ctx.tx().await?; let with = addresses(&mut tx, &About { company_id: q.company_id, contact_id: q.contact_id, deal_id: q.deal_id }).await?;
    let ids: Vec<Uuid> = sqlx::query_scalar("select id from mailboxes where user_id = cur_user() and ($1::uuid is null or id = $1) order by created_at").bind(q.mailbox).fetch_all(&mut *tx.c).await?; tx.commit().await?;
    // One mailbox that fails doesn't hide the others.
    let got = futures::future::join_all(ids.iter().map(|id| async { let b = open(&ctx.app, &ctx.who, *id).await?; let r = provider::letters(&ctx.app, b.provider, &b.token, &with, q.page.as_deref().filter(|_| q.mailbox.is_some())).await?; Ok::<_, Error>((b, r)) })).await;
    let (mut all, mut boxes): (Vec<(Uuid, String, Letter)>, Vec<Value>) = Default::default();
    for (id, g) in ids.iter().zip(got) { match g { Ok((b, (l, next))) => { boxes.push(json!({"id": id, "email": b.email, "next": next})); all.extend(l.into_iter().filter(|l| l.with(&with)).map(|l| (b.id, b.email.clone(), l))); } Err(e @ (Error::Internal(_) | Error::Db(_))) => return Err(e), Err(e) => boxes.push(json!({"id": id, "error": e.to_string()})) } }
    all.sort_by_key(|x| std::cmp::Reverse(x.2.at)); let marks: Vec<String> = all.iter().filter_map(|x| x.2.message_id.as_deref().map(provider::fingerprint)).collect(); let mut tx = ctx.tx().await?; let kept = kept(&mut tx, &marks).await?;
    Ok(Json(json!({"addresses": with, "mailboxes": boxes, "data": all.iter().map(|(b, email, l)| shown(*b, email, l, &kept)).collect::<Vec<_>>()})))
}
async fn kept(tx: &mut Tx, marks: &[String]) -> Result<HashMap<String, Uuid>> { Ok(sqlx::query_as("select l.fingerprint, a.id from logged_mails l join activities a on a.id = l.activity_id and a.deleted_at is null where l.fingerprint = any($1)").bind(marks).fetch_all(&mut *tx.c).await?.into_iter().collect()) }
fn shown(mailbox: Uuid, email: &str, l: &Letter, kept: &HashMap<String, Uuid>) -> Value { let mut v = json!(l); v["mailbox"] = json!(mailbox); v["sent"] = json!(l.from.address == email); v["activity_id"] = json!(l.message_id.as_deref().and_then(|m| kept.get(&provider::fingerprint(m)))); v }
async fn one(ctx: Ctx, Path((id, mail)): Path<(Uuid, String)>) -> Result<Json<Value>> {
    person(&ctx)?; ctx.app.limits.take("mail-read", &ctx.user.to_string(), 120, 60)?; let b = open(&ctx.app, &ctx.who, id).await?; let l = provider::letter(&ctx.app, b.provider, &b.token, &mail).await?; let mut tx = ctx.tx().await?;
    let k = kept(&mut tx, &l.message_id.as_deref().map(provider::fingerprint).into_iter().collect::<Vec<_>>()).await?; Ok(Json(shown(id, &b.email, &l, &k)))
}
/// Into the client's history, where colleagues who may see the client read it too.
async fn put_down(tx: &mut Tx, a: &About, l: &Letter) -> Result<Value> {
    tx.who.need(Module::Crm, Access::Write)?; addresses(tx, a).await?; // which also says whether the caller may see them
    let mark = l.message_id.as_deref().map(provider::fingerprint); if let Some(m) = &mark {
        sqlx::query("select pg_advisory_xact_lock(hashtextextended($1, 46))").bind(m).execute(&mut *tx.c).await?;
        if let Some(id) = kept(tx, std::slice::from_ref(m)).await?.get(m) { return crud::fetch(tx, crud::resource("activities")?, *id).await.map_err(|_| Error::Conflict("A colleague has added this mail elsewhere already".into())); }
        sqlx::query("delete from logged_mails where fingerprint = $1").bind(m).execute(&mut *tx.c).await?;
    }
    let who = |v: &[provider::Person]| v.iter().map(|p| if p.name.is_empty() { p.address.clone() } else { format!("{} <{}>", p.name, p.address) }).collect::<Vec<_>>().join(", "); let mut body = format!("From: {}\nTo: {}\n", who(std::slice::from_ref(&l.from)), who(&l.to)); if !l.cc.is_empty() { body.push_str(&format!("Cc: {}\n", who(&l.cc))); }
    if !l.attachments.is_empty() { body.push_str(&format!("Attached: {}\n", l.attachments.join(", "))); }
    body.push('\n'); body.extend(l.text.as_deref().unwrap_or("").chars().take(20_000)); let subject: String = if l.subject.trim().is_empty() { "Email".into() } else { l.subject.trim().chars().take(300).collect() };
    let (mut company, mut contact) = (a.company_id, a.contact_id); if let Some(d) = a.deal_id { let d = crud::fetch(tx, crud::resource("deals")?, d).await?; company = company.or(uuid_of(&d["company_id"])); contact = contact.or(uuid_of(&d["contact_id"])); }
    if let (None, Some(c)) = (company, contact) { company = uuid_of(&crud::fetch(tx, crud::resource("contacts")?, c).await?["company_id"]); }
    let v = crud::insert(tx, crud::resource("activities")?, json!({"kind": "email", "subject": subject, "body": body.replace('\0', ""), "starts_at": l.at.unwrap_or_else(Utc::now), "done": true, "company_id": company, "contact_id": contact, "deal_id": a.deal_id, "owner_id": tx.who.user})).await?;
    if let (Some(m), Some(id)) = (mark, uuid_of(&v["id"])) { sqlx::query("insert into logged_mails (activity_id, fingerprint) values ($1, $2)").bind(id).bind(m).execute(&mut *tx.c).await?; } Ok(v)
}
async fn keep(ctx: Ctx, Path((id, mail)): Path<(Uuid, String)>, Json(a): Json<About>) -> Result<(StatusCode, Json<Value>)> {
    person(&ctx)?; ctx.app.limits.take("mail-read", &ctx.user.to_string(), 120, 60)?; let b = open(&ctx.app, &ctx.who, id).await?; let l = provider::letter(&ctx.app, b.provider, &b.token, &mail).await?; let mut tx = ctx.tx().await?; let v = put_down(&mut tx, &a, &l).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(v)))
}
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Send { to: Vec<String>, #[serde(default)] cc: Vec<String>, #[serde(default)] subject: String, text: String, /** The mail this answers. */ answers: Option<String>, company_id: Option<Uuid>, contact_id: Option<Uuid>, deal_id: Option<Uuid>, /** Into the client's history too. */ #[serde(default)] keep: bool }
async fn send(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Send>) -> Result<(StatusCode, Json<Value>)> {
    person(&ctx)?; let clean = |v: &[String]| v.iter().map(|e| e.trim().to_lowercase()).filter(|e| !e.is_empty()).collect::<Vec<_>>(); let (to, cc) = (clean(&b.to), clean(&b.cc)); if to.is_empty() { return field("to", "Say who it goes to"); }
    if to.len() + cc.len() > 20 { return field("to", "Up to 20 people at a time"); }
    if let Some(x) = to.iter().find(|e| !valid_email(e)) { return field("to", format!("{x} isn't an address")); }
    if let Some(x) = cc.iter().find(|e| !valid_email(e)) { return field("cc", format!("{x} isn't an address")); }
    let subject = b.subject.split_whitespace().collect::<Vec<_>>().join(" "); if subject.is_empty() && b.answers.is_none() || subject.chars().count() > 300 { return field("subject", "Give it a subject of up to 300 letters"); }
    if b.text.trim().is_empty() || b.text.len() > 200_000 { return field("text", "Write something, up to 200,000 letters"); }
    let about = About { company_id: b.company_id, contact_id: b.contact_id, deal_id: b.deal_id };
    // Checked before anything leaves: a mail can't be taken back.
    if b.keep { let mut tx = ctx.tx().await?; tx.who.need(Module::Crm, Access::Write)?; addresses(&mut tx, &about).await?; }
    ctx.app.limits.take("mail-send", &ctx.user.to_string(), 60, 3600)?; let m = open(&ctx.app, &ctx.who, id).await?; let answers = match &b.answers { Some(a) => Some(provider::letter(&ctx.app, m.provider, &m.token, a).await?), None => None };
    let subject = match &answers { Some(a) => if a.subject.to_lowercase().starts_with("re:") { a.subject.clone() } else { format!("Re: {}", a.subject) }, None => subject };
    let new = provider::send(&ctx.app, m.provider, &m.token, &Draft { from: &m.email, name: &m.name, to: &to, cc: &cc, subject: &subject, text: &b.text, answers: answers.as_ref(), stop: None }).await?;
    let mut tx = ctx.tx().await?; platform::audit(&mut tx, "mailed", "mailbox", id, &m.email, json!({"to": to.len() + cc.len()})).await?; tx.commit().await?; if !b.keep { return Ok((StatusCode::CREATED, Json(json!({"sent": true, "kept": false})))); }
    // It has left. Whatever goes wrong from here on is said, and never looks like a mail that wasn't sent.
    let there = match &new { Some(n) => provider::letter(&ctx.app, m.provider, &m.token, n).await.ok(), None => None }; let p = |v: &[String]| v.iter().map(|a| provider::Person { name: String::new(), address: a.clone() }).collect::<Vec<_>>();
    let l = there.unwrap_or_else(|| Letter::written(provider::Person { name: m.name.clone(), address: m.email.clone() }, p(&to), p(&cc), subject, b.text));
    let mut tx = ctx.tx().await?; let v = match put_down(&mut tx, &about, &l).await { Ok(v) => { tx.commit().await?; Some(v) } Err(e) => { tracing::warn!(error = ?e, "a sent mail isn't in the history"); None } }; Ok((StatusCode::CREATED, Json(json!({"sent": true, "kept": v.is_some(), "activity_id": v.map(|v| v["id"].clone())}))))
}

// ── contacts ──
#[derive(Deserialize)] struct Page { page: Option<String> }
async fn cards(ctx: Ctx, Path(id): Path<Uuid>, Query(q): Query<Page>) -> Result<Json<Value>> {
    person(&ctx)?; ctx.app.limits.take("mail-read", &ctx.user.to_string(), 120, 60)?; let b = open(&ctx.app, &ctx.who, id).await?; let (l, next) = provider::cards(&ctx.app, b.provider, &b.token, q.page.as_deref()).await?; let mut tx = ctx.tx().await?; let known = known(&mut tx, l.iter().filter_map(|c| c.email.clone()).collect()).await?;
    Ok(Json(json!({"data": l.iter().map(|c| { let mut v = json!(c); v["contact_id"] = json!(c.email.as_ref().and_then(|e| known.get(e))); v }).collect::<Vec<_>>(), "next": next})))
}
async fn known(tx: &mut Tx, emails: Vec<String>) -> Result<HashMap<String, Uuid>> { Ok(sqlx::query_as("select lower(email), id from contacts where lower(email) = any($1) and deleted_at is null").bind(emails).fetch_all(&mut *tx.c).await?.into_iter().collect()) }
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct CardIn { first_name: String, #[serde(default)] last_name: String, email: Option<String>, phone: Option<String>, company: Option<String>, position: Option<String> }
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Bring { contacts: Vec<CardIn>, /** Makes companies that aren't here yet. Otherwise only those that are get linked. */ #[serde(default)] companies: bool }
/// Whoever is here already, by address, is left as they are.
async fn bring(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Bring>) -> Result<(StatusCode, Json<Value>)> {
    person(&ctx)?; ctx.who.need(Module::Crm, Access::Write)?; if b.contacts.is_empty() || b.contacts.len() > 500 { return field("contacts", "Between 1 and 500 at a time"); } let mut tx = ctx.tx().await?;
    if sqlx::query_scalar::<_, Uuid>("select id from mailboxes where id = $1 and user_id = cur_user()").bind(id).fetch_optional(&mut *tx.c).await?.is_none() { return Err(not_found("Mailbox")); }
    let mut have = known(&mut tx, b.contacts.iter().filter_map(|c| c.email.as_ref().map(|e| e.trim().to_lowercase())).collect()).await?; let (mut made, mut skipped, mut firms) = (vec![], 0, HashMap::<String, Option<Uuid>>::new());
    for c in b.contacts {
        let email = c.email.map(|e| e.trim().to_lowercase()).filter(|e| !e.is_empty()); if email.as_ref().is_some_and(|e| have.contains_key(e)) { skipped += 1; continue }
        let firm = match c.company.as_deref().map(str::trim).filter(|n| !n.is_empty()) { None => None, Some(n) => { let k = n.to_lowercase(); if let Some(f) = firms.get(&k) { *f } else {
            let mut f: Option<Uuid> = sqlx::query_scalar("select id from companies where lower(name) = $1 and deleted_at is null order by created_at limit 1").bind(&k).fetch_optional(&mut *tx.c).await?;
            if f.is_none() && b.companies { f = uuid_of(&crud::insert(&mut tx, crud::resource("companies")?, json!({"name": n, "kind": "lead"})).await?["id"]); } firms.insert(k, f); f } } };
        let v = crud::insert(&mut tx, crud::resource("contacts")?, json!({"first_name": c.first_name, "last_name": c.last_name, "email": email, "phone": c.phone, "position": c.position, "company_id": firm})).await?; if let (Some(e), Some(i)) = (email, uuid_of(&v["id"])) { have.insert(e, i); } made.push(v["id"].clone());
    }
    tx.commit().await?; Ok((StatusCode::CREATED, Json(json!({"created": made.len(), "skipped": skipped, "ids": made}))))
}
