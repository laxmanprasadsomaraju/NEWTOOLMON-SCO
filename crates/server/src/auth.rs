//! Registration and sign-in. Everything else about an account lives in [`crate::platform::account`].
use crate::{ctx::{App, Ctx, Tx, Who, hash_token, new_token}, error::{Error, Result, bad, field}, platform::{account::second_factor, limits::Client}, seed};
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::{SaltString, rand_core::OsRng}};
use axum::{Json, Router, extract::State, http::{StatusCode, header}, response::{AppendHeaders, IntoResponse}, routing::{get, post}};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::LazyLock;
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new().route("/auth/register", post(register)).route("/auth/login", post(login)).route("/auth/logout", post(logout)).route("/auth/me", get(me))
}

pub async fn hash_password(p: String) -> Result<String> {
    if p.chars().count() < 10 { return field("password", "Use at least 10 characters"); }
    if p.len() > 256 { return field("password", "That password is too long"); }
    hash_secret(p).await
}
/// Hashing without the length rules for account passwords.
pub async fn hash_secret(p: String) -> Result<String> {
    tokio::task::spawn_blocking(move || Argon2::default().hash_password(p.as_bytes(), &SaltString::generate(&mut OsRng)).map(|h| h.to_string()).map_err(|e| anyhow::anyhow!("hash: {e}")))
        .await.map_err(anyhow::Error::from)?.map_err(Error::Internal)
}
static DUMMY: LazyLock<String> = LazyLock::new(|| Argon2::default().hash_password(b"dummy", &SaltString::generate(&mut OsRng)).unwrap().to_string());
/// Always does the full hash work, so response time doesn't reveal whether an account exists.
pub async fn verify_password(p: String, hash: Option<String>) -> Result<bool> {
    let known = hash.is_some();
    let ok = tokio::task::spawn_blocking(move || { let h = hash.unwrap_or_else(|| DUMMY.clone()); PasswordHash::new(&h).is_ok_and(|h| Argon2::default().verify_password(p.as_bytes(), &h).is_ok()) }).await.map_err(anyhow::Error::from)?;
    Ok(ok && known)
}

pub fn session_cookie(app: &App, token: &str, max_age: i64) -> String {
    format!("ks_session={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}{}", if app.cfg.secure_cookies { "; Secure" } else { "" })
}
pub async fn start_session(app: &App, user: Uuid, org: Uuid, client: &Client) -> Result<String> {
    let t = new_token("");
    sqlx::query("insert into sessions (token_hash, user_id, org_id, user_agent, ip, expires_at) values ($1,$2,$3,$4,$5, now() + interval '30 days')")
        .bind(hash_token(&t)).bind(user).bind(org).bind(&client.agent).bind(&client.ip).execute(&app.pool).await?;
    Ok(session_cookie(app, &t, 30 * 86400))
}
pub fn valid_email(e: &str) -> bool { e.len() < 255 && !e.contains(char::is_whitespace) && e.split_once('@').is_some_and(|(a, b)| !a.is_empty() && b.contains('.') && !b.starts_with('.') && !b.ends_with('.')) }

#[derive(Deserialize)] struct Register { name: String, email: String, password: String, org_name: String, #[serde(default)] currency: Option<String>, #[serde(default)] timezone: Option<String> }
async fn register(State(app): State<App>, client: Client, Json(b): Json<Register>) -> Result<impl IntoResponse> {
    app.limits.take("register", &client.ip, 30, 600)?;
    if b.name.trim().is_empty() { return field("name", "Enter your name"); }
    if b.org_name.trim().is_empty() { return field("org_name", "Enter your organisation's name"); }
    let email = b.email.trim().to_lowercase();
    if !valid_email(&email) { return field("email", "Enter a valid email address"); }
    let currency = b.currency.unwrap_or_else(|| "USD".into()).to_uppercase();
    if currency.len() != 3 || !currency.chars().all(|c| c.is_ascii_uppercase()) { return field("currency", "Use a 3-letter currency code"); }
    let timezone = b.timezone.unwrap_or_else(|| "UTC".into());
    if timezone.parse::<chrono_tz::Tz>().is_err() { return field("timezone", "Use a time zone name such as Europe/Berlin"); }
    let hash = hash_password(b.password).await?;
    let mut c = app.pool.begin().await?;
    // Serialises first-run registration so two callers can't both become the first organisation.
    sqlx::query("select pg_advisory_xact_lock(7201)").execute(&mut *c).await?;
    let first: bool = sqlx::query_scalar("select not exists(select 1 from orgs)").fetch_one(&mut *c).await?;
    if !first && !app.cfg.open_signup { return Err(Error::Forbidden("Sign-up is by invitation. Ask an admin to invite you.".into())); }
    let user: Uuid = sqlx::query_scalar("insert into users (email, name, password_hash) values ($1,$2,$3) returning id").bind(&email).bind(b.name.trim()).bind(hash).fetch_one(&mut *c).await
        .map_err(|e| match &e { sqlx::Error::Database(d) if d.code().as_deref() == Some("23505") => Error::Field { field: "email".into(), message: "That email is already registered".into() }, _ => e.into() })?;
    let slug = format!("{}-{}", b.org_name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect::<String>().trim_matches('-'), &user.simple().to_string()[..6]);
    let org: Uuid = sqlx::query_scalar("insert into orgs (name, slug, base_currency, timezone) values ($1,$2,$3,$4) returning id").bind(b.org_name.trim()).bind(slug).bind(currency).bind(timezone).fetch_one(&mut *c).await?;
    sqlx::query("insert into memberships (org_id, user_id, role) values ($1,$2,'owner')").bind(org).bind(user).execute(&mut *c).await?;
    c.commit().await?;
    let mut tx = Tx::begin(&app.pool, Who { org, user: Some(user), role: "owner".into(), grants: vec![], source: "system", depth: 0, system: false, reach: Default::default() }).await?;
    seed::org_defaults(&mut tx).await?;
    tx.commit().await?;
    let cookie = start_session(&app, user, org, &client).await?;
    Ok((StatusCode::CREATED, AppendHeaders([(header::SET_COOKIE, cookie)]), Json(json!({"user_id": user, "org_id": org}))))
}

/// The account-wide stop is high because anyone can trip it; `login` stops each address far sooner.
pub async fn record_failure(app: &App, user: Uuid) -> Result<()> {
    sqlx::query("update users set failed_logins = failed_logins + 1, locked_until = case when failed_logins + 1 >= 60 then now() + interval '15 minutes' end where id = $1").bind(user).execute(&app.pool).await?;
    Ok(())
}
#[derive(Deserialize)] struct Login { email: String, password: String, #[serde(default)] code: Option<String> }
async fn login(State(app): State<App>, client: Client, Json(b): Json<Login>) -> Result<impl IntoResponse> {
    // Spent up front and refunded on success, so parallel guesses can't slip past the counter.
    app.limits.take("login", &client.ip, 30, 300)?;
    let pair = format!("{} {}", client.ip, b.email.trim().to_lowercase()); app.limits.take("login-account", &pair, 8, 900)?;
    type Row = (Uuid, String, bool, bool);
    let row: Option<Row> = sqlx::query_as("select id, password_hash, totp_enabled, coalesce(locked_until > now(), false) from users where lower(email) = lower($1)").bind(b.email.trim()).fetch_optional(&app.pool).await?;
    let ok = verify_password(b.password, row.as_ref().map(|r| r.1.clone())).await?;
    let Some((id, _, totp, locked)) = row else { return field("password", "Email or password is incorrect") };
    if locked { return Err(Error::TooMany); }
    if !ok { record_failure(&app, id).await?; return field("password", "Email or password is incorrect"); }
    if totp {
        let Some(code) = b.code.filter(|c| !c.trim().is_empty()) else { app.limits.refund("login", &client.ip); app.limits.refund("login-account", &pair); return Err(Error::Field { field: "code".into(), message: "Enter the 6-digit code from your authenticator app".into() }) };
        if !second_factor(&app, id, &code).await? { record_failure(&app, id).await?; return field("code", "That code is incorrect or expired"); }
    }
    let org: Option<Uuid> = sqlx::query_scalar("select m.org_id from memberships m left join sessions s on s.org_id = m.org_id and s.user_id = m.user_id where m.user_id = $1 and m.active group by m.org_id, m.created_at order by max(s.created_at) desc nulls last, m.created_at limit 1").bind(id).fetch_optional(&app.pool).await?;
    let Some(org) = org else { return bad("Your account isn't part of an active organisation") };
    sqlx::query("update users set failed_logins = 0, locked_until = null, last_seen_at = now() where id = $1").bind(id).execute(&app.pool).await?;
    app.limits.refund("login", &client.ip); app.limits.refund("login-account", &pair);
    let cookie = start_session(&app, id, org, &client).await?;
    Ok((AppendHeaders([(header::SET_COOKIE, cookie)]), Json(json!({"user_id": id, "org_id": org}))))
}
async fn logout(ctx: Ctx) -> Result<impl IntoResponse> {
    if let Some(h) = &ctx.session { sqlx::query("delete from sessions where token_hash = $1").bind(h).execute(&ctx.app.pool).await?; }
    Ok((StatusCode::NO_CONTENT, AppendHeaders([(header::SET_COOKIE, session_cookie(&ctx.app, "", 0))])))
}
pub async fn me(ctx: Ctx) -> Result<Json<Value>> {
    let v: Value = sqlx::query_scalar("select jsonb_build_object(
        'user', to_jsonb(u) - 'password_hash' - 'totp_secret' - 'totp_last_step' - 'recovery_codes' - 'failed_logins' - 'locked_until', 'org', case when m.role = 'guest' then org_outside(o) else to_jsonb(o) end, 'role', m.role, 'grants', m.grants || m.bundle_grants, 'reach', m.reach, 'must_setup_2fa', o.require_2fa and not u.totp_enabled,
        'orgs', (select jsonb_agg(jsonb_build_object('id', o2.id, 'name', o2.name, 'role', m2.role)) from memberships m2 join orgs o2 on o2.id = m2.org_id where m2.user_id = u.id and m2.active))
        from users u, orgs o, memberships m where u.id = $1 and o.id = $2 and m.org_id = o.id and m.user_id = u.id").bind(ctx.user).bind(ctx.who.org).fetch_one(&ctx.app.pool).await?;
    let mut v = v; { let mut tx = ctx.tx().await?; v["portal"] = sqlx::query_scalar::<_, bool>("select exists(select 1 from portal_people where user_id = cur_user())").fetch_one(&mut *tx.c).await?.into(); }
    v["modules"] = crate::crud::schema_h(ctx).await.0["modules"].take();
    Ok(Json(v))
}
