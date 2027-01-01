//! Single sign-on through an organisation's own provider.
//!
//! The provider belongs to the organisation, and whoever runs it can make it say anything. So its word counts inside that
//! organisation only: it can never sign somebody in elsewhere, never pick an account by an address outside the
//! organisation's proven domains, and never take over an account whose owner hasn't shown that the address is theirs.
use super::{begin, directory, domains, finish, log, oidc, owner};
use crate::{auth::{Method, land, start_session}, ctx::{App, Ctx, Tx, Via, Who, cookie, hash_token, new_token}, error::{Error, Result, bad, field, not_found}, platform::{self, limits::Client}, sealed};
use axum::{Json, Router, extract::{FromRequestParts, Path, Query, Request, State}, http::{StatusCode, header}, response::{AppendHeaders, IntoResponse, Response}, routing::{delete, get, post}};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new()
        .route("/auth/sso/discover", post(discover)).route("/auth/sso/start", post(start)).route("/auth/sso/link", post(link)).route("/auth/sso/callback", get(callback))
        .route("/org/sso", get(show).put(save).delete(remove)).route("/org/sso/test", post(test)).route("/org/sso/people", get(people)).route("/org/sso/people/{user_id}", delete(unlink))
}

#[derive(sqlx::FromRow, Clone)]
struct Connection { org_id: Uuid, name: String, issuer: String, client_id: String, client_secret: String, scopes: String, groups_claim: String, enabled: bool, trust_email: bool, join_new: bool }
const COLS: &str = "org_id, name, issuer, client_id, client_secret, scopes, groups_claim, enabled, trust_email, join_new";
async fn connection(app: &App, org: Uuid) -> Result<Option<Connection>> {
    let mut tx = Tx::begin(&app.pool, Who::system(org, "sso")).await?;
    Ok(sqlx::query_as(&format!("select {COLS} from sso_connections")).fetch_optional(&mut *tx.c).await?)
}
fn redirect(app: &App) -> String { format!("{}/api/v1/auth/sso/callback", app.cfg.public_url.trim_end_matches('/')) }

// ── signing in ──
#[derive(Deserialize)] struct Email { email: String }
/// Does this address belong to an organisation that signs people in itself? Answers from the domain alone, so it says nothing about who has an account.
async fn discover(State(app): State<App>, client: Client, Json(b): Json<Email>) -> Result<Json<Value>> {
    app.limits.take("sso-find", &client.ip, 60, 300)?;
    let name = match domains::of(&b.email) { Some(d) => by_domain(&app, &d).await?.map(|(_, n)| n), None => None };
    Ok(Json(json!({"sso": name.is_some(), "name": name})))
}
async fn by_domain(app: &App, domain: &str) -> Result<Option<(Uuid, String)>> {
    let mut c = Tx::all_orgs(&app.pool).await?;
    Ok(sqlx::query_as("select c.org_id, c.name from org_domains d join sso_connections c on c.org_id = d.org_id and c.enabled where d.domain = $1 and d.verified_at is not null").bind(domain).fetch_optional(&mut *c).await?)
}
/// Where to go afterwards: a page of ours, never an address.
pub(crate) fn page(s: Option<String>) -> String { s.filter(|s| s.len() < 1000 && s.starts_with('/') && !s.starts_with("//") && !s.contains(['\\', '\r', '\n', '\t']) && !s.starts_with("/api/")).unwrap_or_else(|| "/".into()) }
#[derive(Deserialize)] struct Start { #[serde(default)] email: Option<String>, /** Short name of the organisation. */ #[serde(default)] org: Option<String>, #[serde(default)] next: Option<String> }
async fn start(State(app): State<App>, client: Client, Json(b): Json<Start>) -> Result<Response> {
    app.limits.take("sso-start", &client.ip, 30, 300)?;
    let email = b.email.map(|e| e.trim().to_lowercase()).filter(|e| crate::auth::valid_email(e));
    let org = match (&b.org, &email) {
        (Some(slug), _) => { let mut c = Tx::all_orgs(&app.pool).await?; sqlx::query_scalar("select o.id from orgs o join sso_connections c on c.org_id = o.id and c.enabled where o.slug = $1").bind(slug).fetch_optional(&mut *c).await? }
        (None, Some(e)) => match domains::of(e) { Some(d) => by_domain(&app, &d).await?.map(|x| x.0), None => None },
        _ => None,
    };
    let Some(c) = (match org { Some(o) => connection(&app, o).await?, None => None }).filter(|c| c.enabled) else { return field("email", "There is no single sign-on for this address. Sign in with your password.") };
    go(&app, &c, "sso", None, page(b.next), email.as_deref()).await
}
/// Connects a signed-in member's account to the provider, for addresses the provider knows under another name.
async fn link(ctx: Ctx, Json(b): Json<Next>) -> Result<Response> {
    if ctx.session.is_none() || ctx.via == Via::Sso { return Err(Error::Forbidden("Sign in with your password or a passkey to connect your account".into())); }
    let Some(c) = connection(&ctx.app, ctx.who.org).await?.filter(|c| c.enabled) else { return bad("Single sign-on isn't switched on here") };
    go(&ctx.app, &c, "sso_link", Some(ctx.user), page(b.next), None).await
}
#[derive(Deserialize)] struct Next { #[serde(default)] next: Option<String> }
async fn test(ctx: Ctx, Json(b): Json<Next>) -> Result<Response> {
    owner(&ctx)?; let Some(c) = connection(&ctx.app, ctx.who.org).await? else { return bad("Save the connection first") };
    oidc::discover(&ctx.app, &c.issuer, true).await?;
    go(&ctx.app, &c, "sso_test", Some(ctx.user), page(b.next), None).await
}
fn bound(state: &str) -> String { format!("ks_sso_{}", &hash_token(state)[..12]) }
fn slip(app: &App, name: &str, value: &str, secs: i64) -> String { format!("{}={value}; Path=/api/v1/auth/sso; HttpOnly; SameSite=Lax; Max-Age={secs}{}", app.cfg.cookie(name, false), if app.cfg.secure_cookies { "; Secure" } else { "" }) }
async fn go(app: &App, c: &Connection, kind: &str, user: Option<Uuid>, next: String, hint: Option<&str>) -> Result<Response> {
    let p = oidc::discover(app, &c.issuer, false).await?;
    let (nonce, verifier, browser) = (new_token(""), new_token(""), new_token(""));
    // Bound to this browser by a cookie, so nobody can be sent the end of somebody else's sign-in.
    let state = begin(app, kind, Some(c.org_id), user, &json!({"nonce": nonce, "verifier": verifier, "browser": hash_token(&browser), "next": next, "issuer": c.issuer, "client_id": c.client_id})).await?;
    let url = oidc::leave(&p, &oidc::Visit { client_id: &c.client_id, redirect: &redirect(app), scopes: &c.scopes, state: &state, nonce: &nonce, verifier: &verifier, hint, again: kind != "sso" })?;
    Ok((AppendHeaders([(header::SET_COOKIE, slip(app, &bound(&state), &browser, 600))]), Json(json!({"url": url}))).into_response())
}

#[derive(Deserialize)] struct Back { state: Option<String>, code: Option<String>, iss: Option<String>, error: Option<String> }
/// Why it didn't work, as a word the sign-in page explains. What the provider wrote never gets shown: anyone can put anything in the address.
type Outcome<T> = std::result::Result<T, &'static str>;
async fn callback(State(app): State<App>, client: Client, Query(q): Query<Back>, req: Request) -> Result<Response> {
    app.limits.take("sso-back", &client.ip, 60, 300)?;
    let (mut parts, _) = req.into_parts();
    let state = q.state.clone().unwrap_or_default();
    let away = |url: String, cookies: Vec<String>| { let mut r = (StatusCode::SEE_OTHER, [(header::LOCATION, url), (header::CACHE_CONTROL, "no-store".into()), (header::REFERRER_POLICY, "no-referrer".into())]).into_response(); for c in cookies.into_iter().chain([slip(&app, &bound(&state), "", 0)]) { if let Ok(v) = c.parse() { r.headers_mut().append(header::SET_COOKIE, v); } } r };
    let failed = |why: &str| away(format!("/login?sso_error={why}"), vec![]);
    let Some(b) = finish(&app, &["sso", "sso_test", "sso_link"], &state).await? else { return Ok(failed("expired")) };
    let s = |k: &str| b.data[k].as_str().unwrap_or("").to_string();
    if !cookie(&parts, &app.cfg.cookie(&bound(&state), false)).is_some_and(|c| hash_token(&c) == s("browser")) { return Ok(failed("browser")); }
    let Some(org) = b.org else { return Ok(failed("expired")) };
    let next = s("next"); let onward = |k: &str, v: &str| format!("{next}{}{k}={v}", if next.contains('?') { '&' } else { '?' });
    // The connection may have been changed or removed while the person was away.
    let Some(c) = connection(&app, org).await?.filter(|c| c.issuer == s("issuer") && c.client_id == s("client_id") && (c.enabled || b.kind == "sso_test")) else { return Ok(failed("expired")) };
    let claims = match collect(&app, &c, &q, &s("verifier"), &s("nonce")).await { Ok(m) => Ok(m), Err((code, why)) => { tracing::info!(%org, why, "single sign-on refused"); Err((code, why)) } };
    match b.kind.as_str() {
        "sso_test" => {
            // Nobody is signed in by a test: it is undone, only what would have happened is kept.
            let (result, passed) = match &claims {
                Err((code, why)) => (json!({"ok": false, "problem": code, "detail": why}), false),
                Ok(m) => { let mut tx = Tx::begin(&app.pool, Who::system(org, "sso")).await?; let r = person(&mut tx, &c, m).await?; let new = r.as_ref().is_ok_and(|r| r.1);
                    (json!({"ok": r.is_ok(), "problem": r.err(), "new": new, "email": email(m), "email_verified": vouched(m), "name": m.get("name"), "groups": groups(&c, m)}), r.is_ok()) }
            };
            let mut tx = Tx::begin(&app.pool, Who { user: b.user, ..Who::system(org, "sso") }).await?;
            sqlx::query("update sso_connections set test = $1 || jsonb_build_object('at', now()), tested_at = case when $2 then now() end where issuer = $3 and client_id = $4").bind(&result).bind(passed).bind(&c.issuer).bind(&c.client_id).execute(&mut *tx.c).await?;
            log::add(&mut tx, "tested", "sso_connection", Some(org), &c.name, json!({"ok": passed})); tx.commit().await?;
            Ok(away(onward("sso_test", if passed { "ok" } else { "failed" }), vec![]))
        }
        "sso_link" => {
            let who = Ctx::from_request_parts(&mut parts, &app).await.ok().filter(|x| Some(x.user) == b.user && x.who.org == org);
            let (Some(ctx), Ok(m)) = (who, &claims) else { return Ok(away(onward("sso_error", claims.err().map_or("expired", |e| e.0)), vec![])) };
            let mut tx = ctx.tx().await?;
            let n = sqlx::query("insert into sso_identities (issuer, subject, user_id, email) values ($1, $2, $3, $4) on conflict do nothing").bind(&c.issuer).bind(sub(m)).bind(ctx.user).bind(email(m)).execute(&mut *tx.c).await?.rows_affected();
            if n == 0 { return Ok(away(onward("sso_error", "taken"), vec![])); }
            let name = super::name_of(&mut tx, ctx.user).await?; platform::audit(&mut tx, "connected", "member", ctx.user, &name, json!({"provider": c.name})).await?; tx.commit().await?;
            Ok(away(onward("sso", "connected"), vec![]))
        }
        _ => {
            let user = match claims { Err((code, _)) => Err(code), Ok(m) => enter(&app, &c, &m, &client).await? };
            match user {
                Ok(user) => Ok(away(next, vec![start_session(&app, user, org, &client, Method::Sso).await?])),
                Err(why) => { log::one(&app, org, None, &client, "sign_in_refused", false, json!({"method": "sso", "reason": why})).await?; Ok(failed(why)) }
            }
        }
    }
}
async fn collect(app: &App, c: &Connection, q: &Back, verifier: &str, nonce: &str) -> std::result::Result<Map<String, Value>, (&'static str, String)> {
    let provider = |e: Error| ("provider", e.parts().2);
    let p = oidc::discover(app, &c.issuer, false).await.map_err(provider)?;
    // An answer from another provider than the one asked.
    if match &q.iss { Some(i) => *i != p.issuer, None => p.authorization_response_iss_parameter_supported } { return Err(("provider", "The answer came from another provider".into())); }
    if let Some(e) = &q.error { return Err((if e == "access_denied" { "declined" } else { "provider" }, format!("The provider reported {}", e.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').take(60).collect::<String>()))); }
    let Some(code) = &q.code else { return Err(("provider", "The provider sent no code".into())) };
    let secret = sealed::open(app, &c.client_secret).map_err(&provider)?;
    oidc::collect(app, &p, &c.client_id, &secret, &redirect(app), code, verifier, nonce).await.map_err(provider)
}

fn text<'a>(m: &'a Map<String, Value>, k: &str) -> &'a str { m.get(k).and_then(Value::as_str).unwrap_or("") }
fn sub(m: &Map<String, Value>) -> &str { text(m, "sub") }
fn email(m: &Map<String, Value>) -> Option<String> { Some(text(m, "email").trim().to_lowercase()).filter(|e| crate::auth::valid_email(e)) }
/// Does the provider say it checked the address? Some send words instead of true, one has its own name for it.
fn vouched(m: &Map<String, Value>) -> bool { ["email_verified", "xms_edov"].iter().any(|k| match m.get(*k) { Some(Value::Bool(b)) => *b, Some(Value::String(s)) => s == "true" || s == "1", Some(Value::Number(n)) => n.as_i64() == Some(1), _ => false }) }
/// None when the provider said nothing about groups, which isn't the same as belonging to none.
fn groups(c: &Connection, m: &Map<String, Value>) -> Option<Vec<String>> {
    let mut v = m.get(&c.groups_claim); if v.is_none() { v = c.groups_claim.split('.').skip(1).fold(m.get(c.groups_claim.split('.').next()?), |v, k| v?.get(k)); }
    let list: Vec<String> = match v? { Value::Array(a) => a.iter().filter_map(Value::as_str).map(str::to_string).collect(), Value::String(s) => vec![s.clone()], _ => return None };
    Some(list.into_iter().map(|s| s.trim().chars().take(300).collect::<String>()).filter(|s| !s.is_empty()).take(500).collect())
}

/// Finds, connects or creates the account the provider means, and whether it is new here. Never one it has no say over.
async fn person(tx: &mut Tx, c: &Connection, m: &Map<String, Value>) -> Result<Outcome<(Uuid, bool)>> {
    // One at a time per organisation, so two first visits can't make two accounts.
    sqlx::query("select pg_advisory_xact_lock(7218, hashtext(cur_org()::text))").execute(&mut *tx.c).await?;
    let known: Option<(Uuid, Option<bool>)> = sqlx::query_as("update sso_identities i set last_used_at = now(), email = coalesce($3, i.email) where i.issuer = $1 and i.subject = $2 returning user_id, (select active from memberships m where m.org_id = cur_org() and m.user_id = i.user_id)").bind(&c.issuer).bind(sub(m)).bind(email(m)).fetch_optional(&mut *tx.c).await?;
    match known { Some((u, Some(true))) => return Ok(Ok((u, false))), Some((_, Some(false))) => return Ok(Err("inactive")), Some((_, None)) => return Ok(Err("not_invited")), None => {} }
    let Some(mail) = email(m) else { return Ok(Err("no_email")) };
    if !(vouched(m) || c.trust_email) { return Ok(Err("email_unverified")); }
    if !domains::ours(tx, &mail).await? { return Ok(Err("other_domain")); }
    let account: Option<(Uuid, bool, Option<bool>)> = sqlx::query_as("select u.id, u.email_verified_at is not null, m.active from users u left join memberships m on m.user_id = u.id and m.org_id = cur_org() where lower(u.email) = $1").bind(&mail).fetch_optional(&mut *tx.c).await?;
    let (user, new) = match account {
        Some((_, _, Some(false))) => return Ok(Err("inactive")),
        Some((u, _, Some(true))) => (u, false),
        // Anyone can register an address that isn't theirs and wait for its owner to turn up. Until somebody has read mail there, the account proves nothing.
        Some((_, false, None)) => return Ok(Err("prove_first")),
        other => {
            let invited: bool = sqlx::query_scalar("select exists(select 1 from invites where org_id = cur_org() and lower(email) = $1 and accepted_at is null and expires_at > now())").bind(&mail).fetch_one(&mut *tx.c).await?;
            if !c.join_new && !invited { return Ok(Err("not_invited")); }
            let u = match other { Some((u, ..)) => u, None => { let full = format!("{} {}", text(m, "given_name"), text(m, "family_name")); directory::new_account(tx, &mail, if text(m, "name").is_empty() { &full } else { text(m, "name") }).await? } };
            directory::join(tx, u, &mail, true, "sso").await?; (u, true)
        }
    };
    let ok = sqlx::query("insert into sso_identities (issuer, subject, user_id, email) values ($1, $2, $3, $4) on conflict do nothing").bind(&c.issuer).bind(sub(m)).bind(user).bind(&mail).execute(&mut *tx.c).await?.rows_affected();
    // The address now belongs to somebody else at the provider. An admin has to say that is right.
    Ok(if ok == 1 { Ok((user, new)) } else { Err("other_identity") })
}
async fn enter(app: &App, c: &Connection, m: &Map<String, Value>, client: &Client) -> Result<Outcome<Uuid>> {
    let mut tx = Tx::begin(&app.pool, Who::system(c.org_id, "sso")).await?;
    let (user, _) = match person(&mut tx, c, m).await? { Ok(u) => u, Err(e) => return Ok(Err(e)) };
    if let Some(g) = groups(c, m) { directory::signed_in_with(&mut tx, user, &g).await?; }
    sqlx::query("update users set last_seen_at = now() where id = $1").bind(user).execute(&mut *tx.c).await?;
    tx.commit().await?;
    Ok(match land(app, user, c.org_id, client, Method::Sso).await? { Ok(()) => Ok(user), Err(Error::Stopped(..)) => Err("stopped"), Err(_) => Err("network") })
}

// ── the connection ──
const SHOW: &str = "jsonb_build_object('name', name, 'issuer', issuer, 'client_id', client_id, 'has_secret', true, 'scopes', scopes, 'groups_claim', groups_claim, 'enabled', enabled, 'required', required, 'trust_email', trust_email, 'join_new', join_new, 'default_role', default_role, 'default_bundles', default_bundles, 'tested_at', tested_at, 'test', test)";
async fn show(ctx: Ctx) -> Result<Json<Value>> {
    ctx.who.admin()?; let mut tx = ctx.tx().await?;
    let v: Option<Value> = sqlx::query_scalar(&format!("select {SHOW} from sso_connections")).fetch_optional(&mut *tx.c).await?;
    let slug: String = sqlx::query_scalar("select slug from orgs where id = cur_org()").fetch_one(&mut *tx.c).await?;
    Ok(Json(json!({"connection": v, "redirect_uri": redirect(&ctx.app), "sign_in_url": format!("{}/login?org={slug}", ctx.app.cfg.public_url.trim_end_matches('/')), "can_change": ctx.who.role == "owner"})))
}
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Save { name: Option<String>, issuer: Option<String>, client_id: Option<String>, client_secret: Option<String>, scopes: Option<String>, groups_claim: Option<String>, enabled: Option<bool>, required: Option<String>, trust_email: Option<bool>, join_new: Option<bool>, default_role: Option<String>, default_bundles: Option<Vec<Uuid>> }
#[derive(sqlx::FromRow)] struct Old { name: String, issuer: String, client_id: String, client_secret: String, scopes: String, groups_claim: String, enabled: bool, required: String, trust_email: bool, join_new: bool, default_role: String, default_bundles: Vec<Uuid>, tested: bool }
async fn save(ctx: Ctx, Json(b): Json<Save>) -> Result<Json<Value>> {
    owner(&ctx)?; let app = &ctx.app;
    let issuer = b.issuer.as_deref().map(|s| oidc::issuer(app, s)).transpose()?;
    let old = { let mut tx = ctx.tx().await?; sqlx::query_as::<_, Old>("select *, tested_at is not null as tested from sso_connections").fetch_optional(&mut *tx.c).await? };
    let fresh = old.is_none();
    let mut c = old.unwrap_or(Old { name: "Single sign-on".into(), issuer: String::new(), client_id: String::new(), client_secret: String::new(), scopes: "openid email profile".into(), groups_claim: "groups".into(), enabled: false, required: "off".into(), trust_email: false, join_new: true, default_role: "member".into(), default_bundles: vec![], tested: false });
    let mut moved = false; let mut untested = false;
    let provider = issuer.filter(|i| *i != c.issuer);
    if let Some(i) = provider.or_else(|| fresh.then(String::new)) {
        if i.is_empty() { return field("issuer", "Enter the address of your provider"); }
        // The old secret must not travel to a new address.
        if b.client_secret.as_deref().unwrap_or("").is_empty() { return field("client_secret", "Enter the client secret this provider gave you"); }
        c.issuer = oidc::discover(app, &i, true).await?.issuer; moved = !fresh; untested = true;
    }
    if let Some(v) = b.client_id { let v = v.trim().to_string(); if v.is_empty() || v.len() > 500 { return field("client_id", "Enter the client ID your provider shows"); }
        if v != c.client_id { untested = true; moved |= !fresh; c.client_id = v; } }
    if c.client_id.is_empty() { return field("client_id", "Enter the client ID your provider shows"); }
    if let Some(v) = b.client_secret.filter(|s| !s.is_empty()) { if v.len() > 2000 { return field("client_secret", "That secret is too long"); } c.client_secret = sealed::seal(app, v.trim())?; untested = true; }
    if let Some(v) = b.name { let v = v.trim(); if v.is_empty() || v.chars().count() > 60 { return field("name", "Use a name of up to 60 characters, such as your organisation's"); } c.name = v.into(); }
    if let Some(v) = b.scopes { if v.len() > 500 || !v.split(' ').any(|s| s == "openid") || !v.chars().all(|c| c.is_ascii_graphic() || c == ' ') { return field("scopes", "The scopes must include openid"); } c.scopes = v; }
    if let Some(v) = b.groups_claim { let v = v.trim(); if v.is_empty() || v.len() > 200 { return field("groups_claim", "Enter the name of the claim, usually groups"); } c.groups_claim = v.into(); }
    if let Some(v) = b.trust_email { untested |= v != c.trust_email; c.trust_email = v; }
    if let Some(v) = b.join_new { c.join_new = v; }
    if let Some(v) = b.default_role { if !matches!(v.as_str(), "manager" | "member" | "viewer" | "custom") { return field("default_role", "New people can start as manager, member, viewer or custom"); } c.default_role = v; }
    if untested { c.tested = false; c.required = "off".into(); if moved { c.enabled = false; } }
    if let Some(v) = b.enabled { if v && !c.tested && !c.enabled { return field("enabled", "Test the connection first"); } c.enabled = v; if !v { c.required = "off".into(); } }
    let mut tx = ctx.tx().await?;
    if let Some(v) = b.required {
        if !matches!(v.as_str(), "off" | "domains" | "everyone") { return field("required", "Use off, domains or everyone"); }
        if v != "off" && v != c.required {
            if !c.enabled || !c.tested { return field("required", "Switch single sign-on on and pass a test first"); }
            let (mfa, proven): (bool, bool) = sqlx::query_as("select (select mfa from users where id = $1), exists(select 1 from org_domains where verified_at is not null)").bind(ctx.user).fetch_one(&mut *tx.c).await?;
            if !proven { return field("required", "Verify a domain first, or nobody could sign in"); }
            // Owners keep their password as the way in when the provider is down, so it has to be a strong one.
            if !mfa { return field("required", "Turn on two-factor authentication for yourself first. Owners can still sign in with their password when the provider is down, so it needs a second step."); }
        }
        c.required = v;
    }
    if let Some(mut v) = b.default_bundles { v.sort(); v.dedup(); platform::access::known(&mut tx, &v).await?; c.default_bundles = v; }
    let v: Value = sqlx::query_scalar(&format!("insert into sso_connections (name, issuer, client_id, client_secret, scopes, groups_claim, enabled, required, trust_email, join_new, default_role, default_bundles) values ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)
        on conflict (org_id) do update set name = excluded.name, issuer = excluded.issuer, client_id = excluded.client_id, client_secret = excluded.client_secret, scopes = excluded.scopes, groups_claim = excluded.groups_claim, enabled = excluded.enabled, required = excluded.required, trust_email = excluded.trust_email, join_new = excluded.join_new, default_role = excluded.default_role, default_bundles = excluded.default_bundles,
        tested_at = case when $13 then null else sso_connections.tested_at end, test = case when $13 then null else sso_connections.test end, updated_at = now() returning {SHOW}"))
        .bind(&c.name).bind(&c.issuer).bind(&c.client_id).bind(&c.client_secret).bind(&c.scopes).bind(&c.groups_claim).bind(c.enabled).bind(&c.required).bind(c.trust_email).bind(c.join_new).bind(&c.default_role).bind(&c.default_bundles).bind(untested).fetch_one(&mut *tx.c).await?;
    if moved || !c.enabled { end_sessions(&mut tx).await?; }
    let org = tx.who.org; let mut seen = v.clone(); if let Some(o) = seen.as_object_mut() { o.remove("test"); }
    platform::audit(&mut tx, if fresh { "created" } else { "updated" }, "sso_connection", org, &c.name, seen).await?; tx.commit().await?;
    Ok(Json(v))
}
/// Sessions the provider opened don't outlive our trust in it.
async fn end_sessions(tx: &mut Tx) -> Result<()> { sqlx::query("delete from sessions where sso_org = cur_org()").execute(&mut *tx.c).await?; Ok(()) }
async fn remove(ctx: Ctx) -> Result<StatusCode> {
    owner(&ctx)?; let mut tx = ctx.tx().await?;
    let name: Option<String> = sqlx::query_scalar("delete from sso_connections returning name").fetch_optional(&mut *tx.c).await?; let Some(name) = name else { return Err(not_found("Connection")) };
    sqlx::query("delete from sso_identities").execute(&mut *tx.c).await?; end_sessions(&mut tx).await?;
    let org = tx.who.org; platform::audit(&mut tx, "deleted", "sso_connection", org, &name, json!({})).await?; tx.commit().await?; Ok(StatusCode::NO_CONTENT)
}
async fn people(ctx: Ctx) -> Result<Json<Value>> {
    ctx.who.admin()?; let mut tx = ctx.tx().await?;
    let rows: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('user_id', i.user_id, 'name', u.name, 'email', u.email, 'provider_email', i.email, 'created_at', i.created_at, 'last_used_at', i.last_used_at) from sso_identities i join users u on u.id = i.user_id order by u.name limit 5000").fetch_all(&mut *tx.c).await?;
    Ok(Json(json!({"data": rows})))
}
/// Forgets whom the provider meant, so somebody can be connected afresh. Their sessions from the provider end.
async fn unlink(ctx: Ctx, Path(user): Path<Uuid>) -> Result<StatusCode> {
    owner(&ctx)?; let mut tx = ctx.tx().await?;
    let n = sqlx::query("delete from sso_identities where user_id = $1").bind(user).execute(&mut *tx.c).await?.rows_affected(); if n == 0 { return Err(not_found("Connection")); }
    sqlx::query("delete from sessions where user_id = $1 and sso_org = cur_org()").bind(user).execute(&mut *tx.c).await?;
    let name = super::name_of(&mut tx, user).await?; platform::audit(&mut tx, "disconnected", "member", user, &name, json!({})).await?; tx.commit().await?; Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_our_own_pages_come_after() {
        for (i, o) in [("/boards/1?x=1", "/boards/1?x=1"), ("//evil.com", "/"), ("https://evil.com", "/"), ("/\\evil.com", "/"), ("/\t/evil.com", "/"), ("/api/v1/auth/logout", "/"), ("", "/")] { assert_eq!(page(Some(i.into())), o, "{i}"); }
    }
    #[test]
    fn a_vouched_address_is_said_in_several_ways() {
        let m = |v: Value| v.as_object().unwrap().clone();
        for v in [json!({"email_verified": true}), json!({"email_verified": "true"}), json!({"xms_edov": 1}), json!({"xms_edov": "1"})] { assert!(vouched(&m(v))); }
        for v in [json!({}), json!({"email_verified": false}), json!({"email_verified": "false"}), json!({"email_verified": null})] { assert!(!vouched(&m(v))); }
    }
}
