//! Registration and sign-in. Everything else about an account lives in [`crate::platform::account`].
use crate::{ctx::{App, Ctx, Tx, Via, Who, hash_token, new_token}, error::{Error, Result, field}, platform::{account::second_factor, limits::Client, mail::{self, Mail}}, security::{self, log}, seed};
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
    good_password(&p, 10)?; hash_secret(p).await
}
/// Fingerprints of the 50,000 most used passwords that are long enough to pass, sorted. Made by tools/common-passwords.py.
static LEAKED: &[u8] = include_bytes!("common-passwords.bin");
fn leaked(low: &str) -> bool { use sha2::Digest; let f = &sha2::Sha256::digest(low.as_bytes())[..8]; LEAKED.as_chunks::<8>().0.binary_search_by(|x| x.as_slice().cmp(f)).is_ok() }
/// Newer habits than the list has.
const COMMON: &str = "1234567890 0123456789 12345678910 123456789012 0987654321 1q2w3e4r5t 1q2w3e4r5t6y qwertyuiop qwerty12345 qwerty123456 qwertyuiop123 asdfghjkl123 password12 password123 password1234 password12345 password123456 passwordpassword password2024 password2025 password2026 p@ssw0rd123 passw0rd123 welcome123 welcome1234 welcome2024 welcome2025 welcome2026 administrator admin12345 admin123456 letmein123 letmein1234 iloveyou123 iloveyou12 abcdefghij abcdefghijk abc1234567 abcd123456 changeme123 changemenow keystead123 football123 baseball123 sunshine123 princess123 superman123 michael123 trustno1trustno1 dragon12345 monkey12345 computer123 internet123 qazwsxedcrfv 1qaz2wsx3edc qwerasdfzxcv zxcvbnm123 aa12345678 a123456789 test123456 testtest123 secret12345 summer2024 summer2025 summer2026 winter2024 winter2025 winter2026 spring2025 spring2026 autumn2025 autumn2026";
pub fn good_password(p: &str, min: i32) -> Result<()> {
    if p.chars().count() < min as usize { return field("password", format!("Use at least {min} characters")); }
    if p.len() > 256 { return field("password", "That password is too long"); }
    let low = p.to_lowercase(); let first = low.chars().next(); let bare = low.trim_end_matches(['!', '.', '?']);
    if low.chars().all(|c| Some(c) == first) || COMMON.split(' ').any(|c| c == bare) || leaked(bare) { return field("password", "That password is one of the first anyone would guess. Choose another."); }
    Ok(())
}
/// The first thing somebody tries who knows the person: their name, address or company with a year behind it. What counts is how much is left without them, so a long sentence may hold a name.
pub fn not_about(p: &str, about: &[&str]) -> Result<()> {
    let mut left = p.to_lowercase(); let about = about.join(" ").to_lowercase(); let mut words: Vec<&str> = about.split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 2).chain(["keystead"]).collect();
    words.sort_by_key(|w| std::cmp::Reverse(w.len())); let all = left.len(); for w in words { left = left.replace(w, ""); }
    if left.len() < all && left.chars().count() < 6 { return field("password", "That password is mostly a name anyone who knows you would try. Choose another."); }
    Ok(())
}
/// Hashing without the length rules for account passwords.
pub async fn hash_secret(p: String) -> Result<String> {
    tokio::task::spawn_blocking(move || Argon2::default().hash_password(p.as_bytes(), &SaltString::generate(&mut OsRng)).map(|h| h.to_string()).map_err(|e| anyhow::anyhow!("hash: {e}")))
        .await.map_err(anyhow::Error::from)?.map_err(Error::Internal)
}
static DUMMY: LazyLock<String> = LazyLock::new(|| Argon2::default().hash_password(b"dummy", &SaltString::generate(&mut OsRng)).unwrap().to_string());
/// Always does the full hash work, so response time doesn't reveal whether an account exists.
pub async fn verify_password(p: String, hash: Option<String>) -> Result<bool> {
    // People who only sign in through their organisation have no password, which must look the same from outside.
    let hash = hash.filter(|h| h != "!"); let known = hash.is_some();
    let ok = tokio::task::spawn_blocking(move || { let h = hash.unwrap_or_else(|| DUMMY.clone()); PasswordHash::new(&h).is_ok_and(|h| Argon2::default().verify_password(p.as_bytes(), &h).is_ok()) }).await.map_err(anyhow::Error::from)?;
    Ok(ok && known)
}

pub fn session_cookie(app: &App, token: &str, max_age: i64) -> String {
    format!("{}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}{}", app.cfg.cookie("ks_session", true), if app.cfg.secure_cookies { "; Secure" } else { "" })
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum Method { Password, Passkey, Sso }
impl Method { pub fn key(self) -> &'static str { match self { Self::Password => "password", Self::Passkey => "passkey", Self::Sso => "sso" } } }

/// May this person come into this organisation, from here and in this way?
pub async fn land(app: &App, user: Uuid, org: Uuid, client: &Client, how: Method) -> Result<std::result::Result<(), Error>> {
    let (role, slug): (String, String) = sqlx::query_as("select m.role, o.slug from memberships m join orgs o on o.id = m.org_id where m.user_id = $1 and m.org_id = $2").bind(user).bind(org).fetch_one(&app.pool).await?;
    let p = security::policy(&mut *app.pool.acquire().await?, org, Some(user)).await?;
    if !p.admits(&client.ip, &role) { security::refused(app, &org, user, client, "network", None); return Ok(Err(Error::Forbidden(security::NETWORK.into()))); }
    if let Err(e) = p.halts(&role, Via::Password) { return Ok(Err(e)); }
    Ok(if p.must_sso && how != Method::Sso && role != "owner" { Err(Error::Sso(slug)) } else { Ok(()) })
}
/// Signs somebody in who has proven who they are, into the organisation they used last among those that let them in.
pub async fn sign_in(app: &App, user: Uuid, client: &Client, how: Method) -> Result<(Uuid, String)> {
    let orgs: Vec<Uuid> = sqlx::query_scalar("select m.org_id from memberships m left join sessions s on s.org_id = m.org_id and s.user_id = m.user_id where m.user_id = $1 and m.active group by m.org_id, m.created_at order by max(s.created_at) desc nulls last, m.created_at").bind(user).fetch_all(&app.pool).await?;
    let mut why = None;
    for org in orgs {
        match land(app, user, org, client, how).await? {
            Ok(()) => { sqlx::query("update users set failed_logins = 0, locked_until = null, last_seen_at = now() where id = $1").bind(user).execute(&app.pool).await?; return Ok((org, start_session(app, user, org, client, how).await?)); }
            Err(e) => { why.get_or_insert(e); }
        }
    }
    Err(why.unwrap_or_else(|| Error::Bad("Your account isn't part of an active organisation".into())))
}
pub async fn start_session(app: &App, user: Uuid, org: Uuid, client: &Client, how: Method) -> Result<String> {
    let t = new_token("");
    let p = security::policy(&mut *app.pool.acquire().await?, org, Some(user)).await?; let hours = p.session_hours.unwrap_or(720).min(720);
    sqlx::query("insert into sessions (token_hash, user_id, org_id, user_agent, ip, method, sso_org, expires_at) values ($1,$2,$3,$4,$5,$6, case when $6 = 'sso' then $3 end, now() + make_interval(hours => $7))")
        .bind(hash_token(&t)).bind(user).bind(org).bind(&client.agent).bind(&client.ip).bind(how.key()).bind(hours as i32).execute(&app.pool).await?;
    // An owner going around the provider is meant for emergencies, so the others hear of it.
    let around = p.must_sso && how != Method::Sso;
    // The provider tells of its own sign-ins. A notice that can't be written never keeps anybody out.
    if how != Method::Sso && let Err(e) = security::device::tell(app, user, org, client).await { tracing::warn!(error = ?e, "a notice about a new device could not be written"); }
    log::one(app, org, Some(user), client, "signed_in", true, if around { json!({"method": how.key(), "around_sso": true}) } else { json!({"method": how.key()}) }).await?;
    if around {
        let mut tx = Tx::begin(&app.pool, Who::system(org, "system")).await?;
        let name = security::name_of(&mut tx, user).await?;
        let others: Vec<String> = sqlx::query_scalar("select u.email from memberships m join users u on u.id = m.user_id where m.org_id = cur_org() and m.active and m.role = 'owner' and m.user_id <> $1").bind(user).fetch_all(&mut *tx.c).await?;
        for to in &others { mail::queue(&mut tx, Mail { to, subject: "An owner signed in without single sign-on", heading: "Sign-in without single sign-on", body: &format!("{name} signed in with a {} instead of single sign-on, from {}.\n\nOwners can do this when the provider is down. If nobody planned it, sign them out under Settings, Security, and change their password.", how.key(), client.ip), purpose: mail::Purpose::Essential, ..Default::default() }).await?; }
        tx.commit().await?;
    }
    Ok(session_cookie(app, &t, hours * 3600))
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
    not_about(&b.password, &[&b.name, &email, &b.org_name])?; let hash = hash_password(b.password).await?;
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
    let mut tx = Tx::begin(&app.pool, Who { org, user: Some(user), role: "owner".into(), grants: vec![], source: "system", depth: 0, system: false, reach: Default::default(), agent: None }).await?;
    seed::org_defaults(&mut tx).await?;
    tx.commit().await?;
    let cookie = start_session(&app, user, org, &client, Method::Password).await?;
    Ok((StatusCode::CREATED, AppendHeaders([(header::SET_COOKIE, cookie)]), Json(json!({"user_id": user, "org_id": org}))))
}

/// The account-wide stop is high because anyone can trip it; `login` stops each address far sooner.
pub async fn record_failure(app: &App, user: Uuid, client: &Client, why: &'static str) -> Result<()> {
    // Written on the side, so an account that exists doesn't take longer to refuse.
    let (a, c) = (app.clone(), client.clone());
    tokio::spawn(async move {
        let orgs: Vec<Uuid> = sqlx::query_scalar("select org_id from memberships where user_id = $1 and active").bind(user).fetch_all(&a.pool).await.unwrap_or_default();
        for o in orgs { if let Err(e) = log::one(&a, o, Some(user), &c, "sign_in_failed", false, json!({"reason": why})).await { tracing::error!(error = ?e, "security log"); } }
    });
    sqlx::query("update users set failed_logins = failed_logins + 1, locked_until = case when failed_logins + 1 >= 60 then now() + interval '15 minutes' end where id = $1").bind(user).execute(&app.pool).await?;
    Ok(())
}
#[derive(Deserialize)] struct Login { email: String, password: String, #[serde(default)] code: Option<String> }
async fn login(State(app): State<App>, client: Client, Json(b): Json<Login>) -> Result<impl IntoResponse> {
    // Spent up front and refunded on success, so parallel guesses can't slip past the counter.
    app.limits.take("login", &client.ip, 30, 300)?;
    let pair = format!("{} {}", client.ip, b.email.trim().to_lowercase()); app.limits.take("login-account", &pair, 8, 900)?;
    type Row = (Uuid, String, bool, bool);
    let row: Option<Row> = sqlx::query_as("select id, password_hash, mfa, coalesce(locked_until > now(), false) from users where lower(email) = lower($1)").bind(b.email.trim()).fetch_optional(&app.pool).await?;
    let ok = verify_password(b.password, row.as_ref().map(|r| r.1.clone())).await?;
    let Some((id, _, totp, locked)) = row else { return field("password", "Email or password is incorrect") };
    if locked { return Err(Error::TooMany(900)); }
    if !ok { record_failure(&app, id, &client, "password").await?; return field("password", "Email or password is incorrect"); }
    if totp {
        let Some(code) = b.code.filter(|c| !c.trim().is_empty()) else { app.limits.refund("login", &client.ip); app.limits.refund("login-account", &pair); return Err(Error::Field { field: "code".into(), message: "Enter the 6-digit code from your authenticator app, use your passkey, or enter a recovery code".into() }) };
        if !second_factor(&app, id, &code).await? { record_failure(&app, id, &client, "code").await?; return field("code", "That code is incorrect or expired"); }
    }
    app.limits.refund("login", &client.ip); app.limits.refund("login-account", &pair);
    sqlx::query("update users set email_verified_at = email_read_at where id = $1 and email_verified_at is null and email_read_at is not null").bind(id).execute(&app.pool).await?;
    let (org, cookie) = sign_in(&app, id, &client, Method::Password).await?;
    Ok((AppendHeaders([(header::SET_COOKIE, cookie)]), Json(json!({"user_id": id, "org_id": org}))))
}
async fn logout(ctx: Ctx) -> Result<impl IntoResponse> {
    if let Some(h) = &ctx.session { sqlx::query("delete from sessions where token_hash = $1").bind(h).execute(&ctx.app.pool).await?; log::one(&ctx.app, ctx.who.org, Some(ctx.user), &ctx.client, "signed_out", true, json!({})).await?; }
    Ok((StatusCode::NO_CONTENT, AppendHeaders([(header::SET_COOKIE, session_cookie(&ctx.app, "", 0))])))
}
pub async fn me(ctx: Ctx) -> Result<Json<Value>> {
    let v: Value = sqlx::query_scalar("select jsonb_build_object(
        'user', to_jsonb(u) - 'password_hash' - 'totp_secret' - 'totp_last_step' - 'recovery_codes' - 'failed_logins' - 'locked_until' - 'email_read_at' - 'mfa', 'org', case when m.role = 'guest' then org_outside(o) else to_jsonb(o) end, 'role', m.role, 'grants', m.grants || m.bundle_grants, 'reach', m.reach, 'must_setup_2fa', $3 and not u.mfa,
        'orgs', (select jsonb_agg(jsonb_build_object('id', o2.id, 'name', o2.name, 'role', m2.role)) from memberships m2 join orgs o2 on o2.id = m2.org_id where m2.user_id = u.id and m2.active and ($4 or o2.id = o.id)))
        from users u, orgs o, memberships m where u.id = $1 and o.id = $2 and m.org_id = o.id and m.user_id = u.id").bind(ctx.user).bind(ctx.who.org).bind(ctx.via != Via::Sso && (ctx.policy.must_sso || ctx.require_2fa)).bind(ctx.via != Via::Sso).fetch_one(&ctx.app.pool).await?;
    let mut v = v; v["policy"] = ctx.policy.allows(&ctx.who.role); v["signed_in_with"] = match ctx.via { Via::Token => "token", Via::Password => "password", Via::Passkey => "passkey", Via::Sso => "sso" }.into(); { let mut tx = ctx.tx().await?; v["portal"] = sqlx::query_scalar::<_, bool>("select exists(select 1 from portal_people where user_id = cur_user())").fetch_one(&mut *tx.c).await?.into(); }
    // An agent is told what it is and what it may do, in the same words its person chose from.
    if let Some(g) = &ctx.who.agent { v["agent"] = json!({"id": g.id, "name": g.name, "works_for": g.person, "limits": g.rules.words(), "only_some_records": g.rules.scoped(), "daily_calls": g.rules.daily_calls, "daily_changes": g.rules.daily_changes, "expires_at": g.expires_at}); }
    { let mut tx = ctx.tx().await?; v["stops"] = if ctx.who.role == "guest" { json!([]) } else { security::stops::on(&mut tx).await? }; }
    v["modules"] = crate::crud::schema_h(ctx).await.0["modules"].take();
    Ok(Json(v))
}
