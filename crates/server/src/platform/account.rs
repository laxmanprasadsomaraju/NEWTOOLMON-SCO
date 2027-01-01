//! Your own account: profile, password, second factor, sessions, API tokens, accepting an invitation.
use super::{limits::Client, mail::{self, Mail}};
use crate::{auth::{Method, good_password, not_about, hash_secret, land, record_failure, start_session, valid_email, verify_password}, ctx::{App, Ctx, Tx, Via, Who, hash_token, new_token}, error::{Error, Result, bad, field, not_found}, sealed, security::{self, log}};
use axum::{Json, Router, extract::{Path, State}, http::{StatusCode, header}, response::{AppendHeaders, IntoResponse}, routing::{delete, get, patch, post}};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use subtle::ConstantTimeEq;
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new()
        .route("/auth/me", patch(profile))
        .route("/auth/password", post(password)).route("/auth/forgot", post(forgot)).route("/auth/reset", post(reset))
        .route("/auth/switch-org", post(switch_org))
        .route("/auth/2fa/setup", post(setup_2fa)).route("/auth/2fa/enable", post(enable_2fa)).route("/auth/2fa/disable", post(disable_2fa))
        .route("/auth/sessions", get(sessions)).route("/auth/sessions/{id}", delete(end_session))
        .route("/auth/tokens", get(tokens).post(create_token)).route("/auth/tokens/{id}", delete(revoke_token))
        .route("/auth/invite/{token}", get(invite).post(accept))
}

/// The only paths open to a member who still has to turn on two-factor authentication.
pub fn allowed_without_2fa(path: &str) -> bool {
    let p = path.strip_prefix("/api/v1").unwrap_or(path);
    p == "/auth/me" || p == "/auth/logout" || p == "/auth/switch-org" || p.starts_with("/auth/2fa/") || p == "/auth/passkeys" || p.starts_with("/auth/passkeys/")
}
/// Credentials may only be changed from a signed-in browser: a leaked API token must not become an account takeover.
pub(crate) fn session_only(ctx: &Ctx) -> Result<&str> { ctx.session.as_deref().ok_or_else(|| Error::Forbidden("Sign in with your password to change account security".into())) }

/// Changing the account itself. It belongs to the person, not to one organisation, so a session that one organisation's provider opened isn't enough.
pub(crate) fn own_account(ctx: &Ctx) -> Result<&str> {
    if ctx.via == Via::Sso { return Err(Error::Forbidden("You signed in through your organisation. To change your password or second step, sign in with your password; “Forgot password” sets one.".into())); }
    session_only(ctx)
}
/// For the security log of the organisation somebody is working in.
fn noted(ctx: &Ctx, what: &'static str) -> impl Future<Output = Result<()>> { let c = ctx.clone(); async move { log::one(&c.app, c.who.org, Some(c.user), &c.client, what, true, json!({})).await } }

/// Re-checks the password of a signed-in user, slowly enough that a stolen session can't be used to guess it.
pub(crate) async fn confirm_password(ctx: &Ctx, p: String, name: &str) -> Result<()> {
    let key = ctx.user.to_string();
    ctx.app.limits.take("confirm", &key, 10, 900)?;
    let hash: String = sqlx::query_scalar("select password_hash from users where id = $1").bind(ctx.user).fetch_one(&ctx.app.pool).await?;
    if !verify_password(p, Some(hash)).await? { return field(name, "That password is incorrect"); }
    ctx.app.limits.refund("confirm", &key);
    Ok(())
}

/// How this person can show again that it is them: `password`, `code`, or `recent` when a fresh sign-in through the company has to do.
pub(crate) async fn ways(ctx: &Ctx) -> Result<Value> {
    let (password, code, fresh): (bool, bool, bool) = sqlx::query_as("select password_hash <> '!', totp_enabled, exists(select 1 from sessions where token_hash = $2 and user_id = u.id and created_at > now() - interval '10 minutes') from users u where id = $1").bind(ctx.user).bind(&ctx.session).fetch_one(&ctx.app.pool).await?;
    Ok(json!({"password": password, "code": code, "recent": !password && !code, "fresh": fresh}))
}
/// Before something that touches everybody: the password or a code of the second step, or for people who have neither, a sign-in of the last ten minutes.
pub(crate) async fn confirm(ctx: &Ctx, password: Option<String>, code: Option<String>) -> Result<()> {
    if let Some(c) = code.filter(|c| !c.trim().is_empty()) {
        let key = ctx.user.to_string(); ctx.app.limits.take("confirm", &key, 10, 900)?;
        if !second_factor(&ctx.app, ctx.user, &c).await? { return field("code", "That code is incorrect or expired"); }
        ctx.app.limits.refund("confirm", &key); return Ok(());
    }
    if let Some(p) = password.filter(|p| !p.is_empty()) { return confirm_password(ctx, p, "password").await; }
    let w = ways(ctx).await?;
    if w["recent"] == true { return if w["fresh"] == true { Ok(()) } else { Err(Error::Forbidden("Sign out and in again, then do this within ten minutes".into())) }; }
    field("password", "Enter your password to confirm")
}

pub fn valid_color(s: &str) -> bool { s.strip_prefix('#').is_some_and(|h| h.len() == 6 && h.chars().all(|c| c.is_ascii_hexdigit())) }
/// A picture may come from our own origin or over https; nothing else belongs in an `img src`.
pub fn valid_image(s: &str) -> bool { s.len() < 2000 && ((s.starts_with('/') && !s.starts_with("//") && !s.contains('\\')) || s.starts_with("https://")) }

async fn profile(ctx: Ctx, Json(b): Json<Map<String, Value>>) -> Result<Json<Value>> {
    for (k, v) in &b {
        let s = v.as_str();
        match k.as_str() {
            "name" => if !s.is_some_and(|s| !s.trim().is_empty() && s.len() <= 200) { return field(k, "Enter your name"); },
            "title" | "phone" => if !(v.is_null() || s.is_some_and(|s| s.len() <= 200)) { return field(k, "Must be text of up to 200 characters"); },
            "locale" => if !s.is_some_and(|s| (2..=20).contains(&s.len()) && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')) { return field(k, "Use a language code such as en or de-CH"); },
            "timezone" => if !(v.is_null() || s.is_some_and(|s| s.parse::<chrono_tz::Tz>().is_ok())) { return field(k, "Use a time zone name such as Europe/Berlin"); },
            "color" => if !s.is_some_and(valid_color) { return field(k, "Use a colour like #5b5bd6"); },
            "avatar_url" => if !(v.is_null() || s.is_some_and(valid_image)) { return field(k, "Use an https address"); },
            "settings" => {
                if !v.is_object() || v.to_string().len() > 50_000 { return field(k, "Must be an object"); }
                // Colleagues are shown this one, so it has to be what it says.
                let st = &v["status"]; if !st.is_null() && !(matches!(st["kind"].as_str(), Some("available" | "busy" | "focus" | "away" | "remote")) && (st["note"].is_null() || st["note"].as_str().is_some_and(|n| n.chars().count() <= 80)) && (st["until"].is_null() || st["until"].as_str().is_some_and(|t| chrono::DateTime::parse_from_rfc3339(t).is_ok()))) { return field(k, "A status needs a kind, a note of up to 80 characters and a valid end"); }
            }
            _ => return field(k, format!("`{k}` can't be changed here")),
        }
    }
    if ctx.via == Via::Sso && b.keys().any(|k| matches!(k.as_str(), "name" | "title" | "phone" | "avatar_url")) {
        let elsewhere: bool = sqlx::query_scalar("select exists(select 1 from memberships where user_id = $1 and org_id <> $2)").bind(ctx.user).bind(ctx.who.org).fetch_one(&ctx.app.pool).await?;
        if elsewhere { return Err(Error::Forbidden("You also belong to other organisations. Sign in with your password to change how they see you.".into())); }
    }
    // Settings merge one level deep, so two open tabs don't erase each other's preferences.
    sqlx::query("update users u set name = trim(p.name), title = p.title, phone = p.phone, locale = p.locale, timezone = p.timezone, color = p.color, avatar_url = p.avatar_url, settings = u.settings || p.settings
        from jsonb_populate_record((select x from users x where x.id = $1), $2) p where u.id = $1").bind(ctx.user).bind(Value::Object(b)).execute(&ctx.app.pool).await?;
    crate::auth::me(ctx).await
}

#[derive(Deserialize)] struct Password { current: String, next: String }
async fn password(ctx: Ctx, Json(b): Json<Password>) -> Result<StatusCode> {
    let session = own_account(&ctx)?.to_string();
    confirm_password(&ctx, b.current, "current").await?;
    let hash = strong(&ctx.app, ctx.user, b.next).await.map_err(|e| match e { Error::Field { message, .. } => Error::Field { field: "next".into(), message }, e => e })?;
    let mut c = ctx.app.pool.begin().await?;
    sqlx::query("update users set password_hash = $2 where id = $1").bind(ctx.user).bind(hash).execute(&mut *c).await?;
    sqlx::query("delete from sessions where user_id = $1 and token_hash <> $2").bind(ctx.user).bind(session).execute(&mut *c).await?;
    sqlx::query("delete from password_resets where user_id = $1").bind(ctx.user).execute(&mut *c).await?;
    c.commit().await?; noted(&ctx, "password_changed").await?;
    Ok(StatusCode::NO_CONTENT)
}
/// A new password, good enough for every organisation the person belongs to.
async fn strong(app: &App, user: Uuid, p: String) -> Result<String> {
    let (min, about): (i32, String) = sqlx::query_as("select password_floor(u.id), concat_ws(' ', u.name, u.email, (select string_agg(o.name, ' ') from memberships m join orgs o on o.id = m.org_id where m.user_id = u.id and m.active)) from users u where u.id = $1").bind(user).fetch_one(&app.pool).await?;
    good_password(&p, min)?; not_about(&p, &[&about])?; hash_secret(p).await }

#[derive(Deserialize)] struct Forgot { email: String }
/// Always 204, and answers before doing the work, so neither the status nor the timing reveals who has an account.
async fn forgot(State(app): State<App>, client: Client, Json(b): Json<Forgot>) -> Result<StatusCode> {
    app.limits.take("forgot", &client.ip, 10, 900)?;
    let email = b.email.trim().to_lowercase();
    if valid_email(&email) && app.limits.take("forgot-email", &email, 3, 900).is_ok() {
        tokio::spawn(async move { if let Err(e) = send_reset(&app, &email).await { tracing::error!(error = ?e, "password reset mail"); } });
    }
    Ok(StatusCode::NO_CONTENT)
}
async fn send_reset(app: &App, email: &str) -> Result<()> {
    let row: Option<(Uuid, String, Uuid)> = sqlx::query_as("select u.id, u.name, m.org_id from users u join memberships m on m.user_id = u.id and m.active where lower(u.email) = $1 order by m.created_at limit 1").bind(email).fetch_optional(&app.pool).await?;
    let Some((user, name, org)) = row else { return Ok(()) };
    let token = new_token("");
    let mut tx = Tx::begin(&app.pool, Who::system(org, "system")).await?;
    // Only the newest link works.
    sqlx::query("delete from password_resets where user_id = $1").bind(user).execute(&mut *tx.c).await?;
    sqlx::query("insert into password_resets (token_hash, user_id, expires_at) values ($1, $2, now() + interval '1 hour')").bind(hash_token(&token)).bind(user).execute(&mut *tx.c).await?;
    let url = format!("{}/reset/{token}", app.cfg.public_url);
    mail::queue(&mut tx, Mail { to: email, subject: "Reset your password", heading: &format!("Hi {name}"), body: "Someone asked to reset the password for this account. The link works once and expires in an hour. If this wasn't you, ignore this email and nothing changes.", button: Some(("Choose a new password", &url)), table: None, sensitive: true, related: None, purpose: mail::Purpose::Essential, ..Default::default() }).await?;
    tx.commit().await
}

#[derive(Deserialize)] struct Reset { token: String, password: String }
async fn reset(State(app): State<App>, client: Client, Json(b): Json<Reset>) -> Result<StatusCode> {
    app.limits.take("reset", &client.ip, 20, 900)?;
    // Before the link is spent, so a password that is too short can be tried again.
    let whose: Option<Uuid> = sqlx::query_scalar("select user_id from password_resets where token_hash = $1 and used_at is null and expires_at > now()").bind(hash_token(&b.token)).fetch_optional(&app.pool).await?;
    let hash = match whose { Some(u) => strong(&app, u, b.password).await?, None => { good_password(&b.password, 10)?; String::new() } };
    let mut c = app.pool.begin().await?;
    let user: Option<Uuid> = sqlx::query_scalar("update password_resets set used_at = now() where token_hash = $1 and used_at is null and expires_at > now() returning user_id").bind(hash_token(&b.token)).fetch_optional(&mut *c).await?;
    let Some(user) = user else { return field("token", "This link has expired or was already used. Ask for a new one.") };
    sqlx::query("update users set password_hash = $2, failed_logins = 0, locked_until = null, email_read_at = now(), email_verified_at = case when mfa then email_verified_at else coalesce(email_verified_at, now()) end where id = $1").bind(user).bind(hash).execute(&mut *c).await?;
    // The link came by mail, so the address is theirs. With a second step on, whoever set that up could be somebody else; then it counts once they have signed in with both.
    // Whoever forgot a password may have lost it to someone else, who could have left a token behind.
    sqlx::query("delete from sessions where user_id = $1").bind(user).execute(&mut *c).await?;
    sqlx::query("update api_tokens set revoked_at = now() where user_id = $1 and revoked_at is null").bind(user).execute(&mut *c).await?;
    let orgs: Vec<Uuid> = sqlx::query_scalar("select org_id from memberships where user_id = $1 and active").bind(user).fetch_all(&mut *c).await?;
    c.commit().await?;
    for o in orgs { log::one(&app, o, Some(user), &client, "password_reset", true, json!({})).await?; }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)] struct SwitchOrg { org_id: Uuid }
async fn switch_org(ctx: Ctx, Json(b): Json<SwitchOrg>) -> Result<Json<Value>> {
    let session = session_only(&ctx)?; let here: bool = sqlx::query_scalar("select exists(select 1 from memberships where org_id = $1 and user_id = $2 and active)").bind(b.org_id).bind(ctx.user).fetch_one(&ctx.app.pool).await?;
    if !here { return Err(not_found("Organisation")); }
    let how = match ctx.via { Via::Sso if b.org_id != ctx.who.org => return Err(Error::Forbidden("You signed in through your organisation. Sign out and in with your password to open another one.".into())), Via::Sso => return Ok(Json(json!({"org_id": b.org_id}))), Via::Passkey => Method::Passkey, _ => Method::Password };
    land(&ctx.app, ctx.user, b.org_id, &ctx.client, how).await??;
    let n = sqlx::query("update sessions s set org_id = $2 from memberships m where s.token_hash = $1 and m.org_id = $2 and m.user_id = s.user_id and m.active").bind(session).bind(b.org_id).execute(&ctx.app.pool).await?.rows_affected();
    if n == 0 { return Err(not_found("Organisation")); }
    log::one(&ctx.app, b.org_id, Some(ctx.user), &ctx.client, "signed_in", true, json!({"method": how.key(), "switched": true})).await?;
    Ok(Json(json!({"org_id": b.org_id})))
}

// ── second factor ──
fn totp(secret: &str, account: &str) -> Option<totp_rs::TOTP> { totp_rs::TOTP::new(totp_rs::Algorithm::SHA1, 6, 1, 30, totp_rs::Secret::Encoded(secret.into()).to_bytes().ok()?, Some("Keystead".into()), account.into()).ok() }
/// The 30-second step a code belongs to, allowing one step of clock drift either way.
fn matching_step(secret: &str, code: &str) -> Option<i64> {
    let t = totp(secret, "account")?;
    let now = chrono::Utc::now().timestamp() / 30;
    (now - 1..=now + 1).find(|s| bool::from(t.generate(*s as u64 * 30).as_bytes().ct_eq(code.as_bytes())))
}
/// Accepts an authenticator code or a recovery code. Either works once: the update that spends it is the check.
pub async fn second_factor(app: &App, user: Uuid, code: &str) -> Result<bool> {
    let code: String = code.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_lowercase();
    let q = if code.len() == 6 {
        let secret: Option<String> = sqlx::query_scalar("select totp_secret from users where id = $1").bind(user).fetch_one(&app.pool).await?;
        let Some(step) = secret.map(|s| sealed::open(app, &s)).transpose()?.and_then(|s| matching_step(&s, &code)) else { return Ok(false) };
        sqlx::query("update users set totp_last_step = $2 where id = $1 and totp_last_step < $2").bind(user).bind(step)
    } else {
        sqlx::query("update users set recovery_codes = array_remove(recovery_codes, $2) where id = $1 and $2 = any(recovery_codes)").bind(user).bind(hash_token(&code))
    };
    Ok(q.execute(&app.pool).await?.rows_affected() == 1)
}

#[derive(Default, Deserialize)] #[serde(default)] struct Again { password: Option<String> }
/// Right after signing in nothing more is asked. Later the password is, or whoever finds an open computer could lock its owner out.
async fn setup_2fa(ctx: Ctx, b: Option<Json<Again>>) -> Result<Json<Value>> {
    own_account(&ctx)?;
    if ways(&ctx).await?["fresh"] != true { confirm(&ctx, b.and_then(|b| b.0.password), None).await?; }
    let secret = totp_rs::Secret::generate_secret().to_encoded().to_string();
    let email: Option<String> = sqlx::query_scalar("update users set totp_secret = $2 where id = $1 and not totp_enabled returning email").bind(ctx.user).bind(sealed::seal(&ctx.app, &secret)?).fetch_optional(&ctx.app.pool).await?;
    let Some(email) = email else { return bad("Two-factor authentication is already on") };
    let url = totp(&secret, &email).ok_or_else(|| anyhow::anyhow!("totp secret"))?.get_url();
    Ok(Json(json!({"secret": secret, "otpauth_url": url})))
}
#[derive(Deserialize)] struct Code { code: String }
async fn enable_2fa(ctx: Ctx, Json(b): Json<Code>) -> Result<Json<Value>> {
    let session = own_account(&ctx)?.to_string();
    ctx.app.limits.take("confirm", &ctx.user.to_string(), 10, 900)?;
    let (on, secret): (bool, Option<String>) = sqlx::query_as("select totp_enabled, totp_secret from users where id = $1").bind(ctx.user).fetch_one(&ctx.app.pool).await?;
    if on { return bad("Two-factor authentication is already on"); }
    if secret.is_none() { return bad("Start the setup first"); }
    if !second_factor(&ctx.app, ctx.user, &b.code).await? { return field("code", "That code is incorrect or expired"); }
    let (codes, hashes) = recovery_codes();
    sqlx::query("update users set totp_enabled = true, recovery_codes = $2 where id = $1").bind(ctx.user).bind(hashes).execute(&ctx.app.pool).await?;
    // The others came in without it. A provider looks after its own.
    sqlx::query("delete from sessions where user_id = $1 and token_hash <> $2 and method = 'password'").bind(ctx.user).bind(session).execute(&ctx.app.pool).await?;
    noted(&ctx, "two_factor_on").await?;
    Ok(Json(json!({"recovery_codes": codes})))
}
/// Ways in without the second step, each good once, and what is kept of them.
pub(crate) fn recovery_codes() -> (Vec<String>, Vec<String>) {
    let codes: Vec<String> = (0..8).map(|_| { let h = hex::encode(rand::random::<[u8; 10]>()); [&h[..5], &h[5..10], &h[10..15], &h[15..]].join("-") }).collect();
    let hashes: Vec<String> = codes.iter().map(|c| hash_token(&c.replace('-', ""))).collect();
    (codes, hashes)
}
#[derive(Deserialize)] struct PasswordOnly { password: String }
async fn disable_2fa(ctx: Ctx, Json(b): Json<PasswordOnly>) -> Result<StatusCode> {
    own_account(&ctx)?;
    confirm_password(&ctx, b.password, "password").await?;
    sqlx::query("update users set totp_enabled = false, totp_secret = null, recovery_codes = case when has_passkey then recovery_codes else '{}' end where id = $1").bind(ctx.user).execute(&ctx.app.pool).await?;
    noted(&ctx, "two_factor_off").await?;
    Ok(StatusCode::NO_CONTENT)
}

// ── sessions & tokens ──
async fn sessions(ctx: Ctx) -> Result<Json<Value>> {
    let v: Value = sqlx::query_scalar("select coalesce(jsonb_agg(jsonb_build_object('id', id, 'user_agent', user_agent, 'ip', ip, 'created_at', created_at, 'last_seen_at', last_seen_at, 'expires_at', expires_at, 'method', method, 'current', token_hash is not distinct from $2) order by last_seen_at desc), '[]') from sessions where user_id = $1 and expires_at > now() and ($3::uuid is null or org_id = $3)")
        .bind(ctx.user).bind(&ctx.session).bind((ctx.via == Via::Sso).then_some(ctx.who.org)).fetch_one(&ctx.app.pool).await?;
    Ok(Json(v))
}
async fn end_session(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> {
    session_only(&ctx)?;
    let n = sqlx::query("delete from sessions where id = $1 and user_id = $2 and ($3::uuid is null or org_id = $3)").bind(id).bind(ctx.user).bind((ctx.via == Via::Sso).then_some(ctx.who.org)).execute(&ctx.app.pool).await?.rows_affected();
    if n == 0 { Err(not_found("Session")) } else { Ok(StatusCode::NO_CONTENT) }
}
async fn tokens(ctx: Ctx) -> Result<Json<Value>> {
    let v: Value = sqlx::query_scalar("select coalesce(jsonb_agg(to_jsonb(t) - 'token_hash' - 'org_id' - 'user_id' order by created_at desc), '[]') from api_tokens t where user_id = $1 and org_id = $2 and revoked_at is null and agent_id is null").bind(ctx.user).bind(ctx.who.org).fetch_one(&ctx.app.pool).await?;
    Ok(Json(v))
}
#[derive(Deserialize)] struct NewToken { name: String, #[serde(default)] scope: Option<String>, #[serde(default)] expires_in_days: Option<i32> }
async fn create_token(ctx: Ctx, Json(mut b): Json<NewToken>) -> Result<impl IntoResponse> {
    session_only(&ctx)?; ctx.may("tokens")?;
    if b.name.trim().is_empty() || b.name.len() > 200 { return field("name", "Name this token, so you can recognise it later"); }
    let scope = b.scope.unwrap_or_else(|| "write".into());
    if !matches!(scope.as_str(), "read" | "write" | "backup") { return field("scope", "Scope must be read, write or backup"); }
    if scope == "backup" { if ctx.who.role != "owner" { return field("scope", "Only an owner can make a backup token"); } ctx.may("exports")?; }
    if b.expires_in_days.is_some_and(|d| !(1..=3650).contains(&d)) { return field("expires_in_days", "Choose between 1 and 3650 days"); }
    if let Some(max) = ctx.policy.token_max_days {
        if b.expires_in_days.is_some_and(|d| i64::from(d) > max) { return field("expires_in_days", format!("Your organisation lets tokens live for up to {max} days")); }
        b.expires_in_days = b.expires_in_days.or(Some(max as i32));
    }
    let token = new_token("ks_pat_");
    let mut tx = ctx.tx().await?;
    let id: Uuid = sqlx::query_scalar("insert into api_tokens (org_id, user_id, name, token_hash, prefix, scope, expires_at) values ($1,$2,$3,$4,$5,$6, now() + make_interval(days => $7)) returning id")
        .bind(ctx.who.org).bind(ctx.user).bind(b.name.trim()).bind(hash_token(&token)).bind(&token[..14]).bind(&scope).bind(b.expires_in_days).fetch_one(&mut *tx.c).await?;
    super::audit(&mut tx, "created", "api_token", id, b.name.trim(), json!({"scope": scope, "expires_in_days": b.expires_in_days})).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({"id": id, "token": token}))))
}
async fn revoke_token(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> {
    let mut tx = ctx.tx().await?;
    let name: Option<String> = sqlx::query_scalar("update api_tokens set revoked_at = now() where id = $1 and user_id = $2 and org_id = $3 and revoked_at is null returning name").bind(id).bind(ctx.user).bind(ctx.who.org).fetch_optional(&mut *tx.c).await?;
    let name = name.ok_or_else(|| not_found("Token"))?;
    super::audit(&mut tx, "deleted", "api_token", id, &name, json!({})).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

// ── accepting an invitation ──
type Invite = (Uuid, Uuid, String, String, String, Option<Uuid>);
async fn find_invite(app: &App, token: &str) -> Result<Invite> {
    sqlx::query_as("select i.id, i.org_id, i.email, i.role, o.name, u.id from invites i join orgs o on o.id = i.org_id left join users u on lower(u.email) = lower(i.email) where i.token_hash = $1 and i.accepted_at is null and i.expires_at > now()")
        .bind(hash_token(token)).fetch_optional(&app.pool).await?.ok_or_else(|| not_found("Invitation"))
}
async fn invite(State(app): State<App>, client: Client, Path(token): Path<String>) -> Result<Json<Value>> {
    app.limits.take("invite", &client.ip, 60, 900)?;
    let (_, _, email, role, org_name, user) = find_invite(&app, &token).await?;
    Ok(Json(json!({"email": email, "role": role, "org_name": org_name, "existing": user.is_some()})))
}
#[derive(Deserialize)] struct Accept { #[serde(default)] name: String, #[serde(default)] password: String, #[serde(default)] code: Option<String>, /** Instead of password and code, by somebody who has an account. */ #[serde(default)] passkey: Option<security::passkeys::Answer> }
/// A new person sets a password; someone who already has an account proves it is theirs. Holding the link is never
/// enough to act as an existing user.
async fn accept(State(app): State<App>, client: Client, Path(token): Path<String>, Json(b): Json<Accept>) -> Result<impl IntoResponse> {
    app.limits.take("login", &client.ip, 30, 300)?;
    let (id, org, email, role, company, existing) = find_invite(&app, &token).await?;
    let new_hash = match existing {
        Some(user) if b.passkey.is_some() => { if security::passkeys::whose(&app, b.passkey).await? != user { return field("password", "That passkey belongs to another account"); } None }
        Some(user) => {
            let (hash, totp, locked): (String, bool, bool) = sqlx::query_as("select password_hash, mfa, coalesce(locked_until > now(), false) from users where id = $1").bind(user).fetch_one(&app.pool).await?;
            if locked { return Err(Error::TooMany(900)); }
            if !verify_password(b.password, Some(hash)).await? { record_failure(&app, user, &client, "password").await?; return field("password", "You already have an account. Enter its password to join."); }
            if totp {
                let Some(code) = b.code.filter(|c| !c.trim().is_empty()) else { return field("code", "Enter the 6-digit code from your authenticator app") };
                if !second_factor(&app, user, &code).await? { record_failure(&app, user, &client, "code").await?; return field("code", "That code is incorrect or expired"); }
            }
            None
        }
        None => { if b.name.trim().is_empty() { return field("name", "Enter your name"); } let min: Option<i32> = { let mut tx = Tx::begin(&app.pool, Who::system(org, "system")).await?; sqlx::query_scalar("select password_min from org_security").fetch_optional(&mut *tx.c).await? }; good_password(&b.password, min.unwrap_or(10))?; not_about(&b.password, &[&b.name, &email, &company])?; Some(hash_secret(b.password).await?) }
    };
    let mut c = app.pool.begin().await?;
    let claimed = sqlx::query("update invites set accepted_at = now() where id = $1 and accepted_at is null").bind(id).execute(&mut *c).await?.rows_affected();
    if claimed == 0 { return Err(not_found("Invitation")); }
    let user: Uuid = match existing {
        Some(u) => u,
        None => sqlx::query_scalar("insert into users (email, name, password_hash) values (lower($1),$2,$3) returning id").bind(&email).bind(b.name.trim()).bind(new_hash).fetch_one(&mut *c).await?,
    };
    // This proves nothing about the address: whoever sent the invitation sees its link too.
    sqlx::query("insert into memberships (org_id, user_id, role) values ($1,$2,$3) on conflict (org_id, user_id) do update set role = excluded.role, active = true").bind(org).bind(user).bind(&role).execute(&mut *c).await?;
    c.commit().await?;
    let mut tx = Tx::begin(&app.pool, Who { org, user: Some(user), role: role.clone(), grants: vec![], source: "user", depth: 0, system: false, reach: Default::default(), agent: None }).await?;
    sqlx::query("insert into people_profiles (user_id) values ($1) on conflict do nothing").bind(user).execute(&mut *tx.c).await?;
    security::directory::use_invite(&mut tx, id, user).await?;
    super::audit(&mut tx, "joined", "member", user, &email, json!({"role": role})).await?;
    tx.commit().await?;
    app.limits.refund("login", &client.ip);
    // Joined; whether they may come in this way is up to the organisation.
    let cookie = match land(&app, user, org, &client, Method::Password).await? { Ok(()) => start_session(&app, user, org, &client, Method::Password).await?, Err(e) => return Err(e) };
    Ok((AppendHeaders([(header::SET_COOKIE, cookie)]), Json(json!({"user_id": user, "org_id": org}))))
}
