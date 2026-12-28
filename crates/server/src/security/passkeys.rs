//! Passkeys: signing in with the device's own lock. One is two factors by itself, the device and what unlocks it, so it is asked for nothing else.
use super::{begin, finish, log};
use crate::{auth::{Method, sign_in}, ctx::{App, Ctx, Tx}, error::{Result, bad, field, not_found}, platform::{account::{confirm_password, own_account, recovery_codes}, limits::Client}};
use axum::{Json, Router, extract::{Path, State}, http::{StatusCode, header}, response::{AppendHeaders, IntoResponse}, routing::{get, patch, post}};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;
use webauthn_rs::prelude::{DiscoverableAuthentication, Passkey, PasskeyRegistration, PublicKeyCredential, RegisterPublicKeyCredential, Url, Webauthn, WebauthnBuilder};

pub fn routes() -> Router<App> {
    Router::new().route("/auth/passkeys", get(list).post(add)).route("/auth/passkeys/new", post(prepare)).route("/auth/passkeys/{id}", patch(rename).delete(remove))
        .route("/auth/passkey", get(challenge).post(enter))
}

/// Bound to the public address: a passkey made for one address never answers another, which is what makes it safe from look-alike sites.
fn webauthn(app: &App) -> Result<Webauthn> {
    let origin = Url::parse(&app.cfg.public_url).map_err(anyhow::Error::from)?;
    let Some(host) = origin.domain() else { return bad("Passkeys need a domain name; this server is reached by a bare address") };
    Ok(WebauthnBuilder::new(host, &origin).and_then(|b| b.rp_name("Keystead").build()).map_err(|e| anyhow::anyhow!("passkeys: {e}"))?)
}
async fn system(app: &App) -> Result<sqlx::Transaction<'static, sqlx::Postgres>> { Tx::all_orgs(&app.pool).await }

async fn list(ctx: Ctx) -> Result<Json<Value>> {
    let mut c = system(&ctx.app).await?;
    let rows: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', id, 'name', name, 'created_at', created_at, 'last_used_at', last_used_at) from passkeys where user_id = $1 order by created_at").bind(ctx.user).fetch_all(&mut *c).await?;
    Ok(Json(json!({"data": rows, "possible": webauthn(&ctx.app).is_ok()})))
}
#[derive(Deserialize)] struct Prepare { password: String }
async fn prepare(ctx: Ctx, Json(b): Json<Prepare>) -> Result<Json<Value>> {
    own_account(&ctx)?; let w = webauthn(&ctx.app)?; confirm_password(&ctx, b.password, "password").await?;
    let (email, name): (String, String) = sqlx::query_as("select email, name from users where id = $1").bind(ctx.user).fetch_one(&ctx.app.pool).await?;
    let mut c = system(&ctx.app).await?;
    let known: Vec<Value> = sqlx::query_scalar("select data from passkeys where user_id = $1").bind(ctx.user).fetch_all(&mut *c).await?; drop(c);
    if known.len() >= 20 { return bad("You can have up to 20 passkeys. Remove one you don't use."); }
    let known = known.into_iter().filter_map(|v| serde_json::from_value::<Passkey>(v).ok()).map(|p| p.cred_id().clone()).collect();
    let (ask, state) = w.start_passkey_registration(ctx.user, &email, &name, Some(known)).map_err(|e| anyhow::anyhow!("passkey: {e}"))?;
    let token = begin(&ctx.app, "passkey_new", None, Some(ctx.user), &serde_json::to_value(state).map_err(anyhow::Error::from)?).await?;
    // Kept on the device together with who it is for, so signing in needs no address first.
    let mut ask = serde_json::to_value(ask).map_err(anyhow::Error::from)?; let s = &mut ask["publicKey"]["authenticatorSelection"]; s["residentKey"] = "required".into(); s["requireResidentKey"] = true.into();
    Ok(Json(json!({"token": token, "options": ask})))
}
#[derive(Deserialize)] struct Add { token: String, name: String, credential: RegisterPublicKeyCredential }
async fn add(ctx: Ctx, Json(b): Json<Add>) -> Result<impl IntoResponse> {
    own_account(&ctx)?; let name = b.name.trim(); if name.is_empty() || name.chars().count() > 100 { return field("name", "Name it after the device, such as Work laptop"); }
    let Some(s) = finish(&ctx.app, &["passkey_new"], &b.token).await?.filter(|s| s.user == Some(ctx.user)) else { return bad("That took too long. Start again.") };
    let state: PasskeyRegistration = serde_json::from_value(s.data).map_err(anyhow::Error::from)?;
    let key = webauthn(&ctx.app)?.finish_passkey_registration(&b.credential, &state).or_else(|e| { tracing::info!(error = %e, "passkey refused"); bad("Your device's answer didn't pass the checks. Start again.") })?;
    let mut c = system(&ctx.app).await?;
    let id: Option<Uuid> = sqlx::query_scalar("insert into passkeys (user_id, credential_id, data, name) values ($1, $2, $3, $4) on conflict (credential_id) do nothing returning id").bind(ctx.user).bind(id_of(&key)).bind(serde_json::to_value(&key).map_err(anyhow::Error::from)?).bind(name).fetch_optional(&mut *c).await?;
    let Some(id) = id else { return bad("That passkey is already in use") };
    // The first second step comes with ways in for the day the device is gone.
    let first: bool = sqlx::query_scalar("select not mfa from users where id = $1 for no key update").bind(ctx.user).fetch_one(&mut *c).await?;
    let codes = first.then(recovery_codes);
    sqlx::query("update users set has_passkey = true, recovery_codes = coalesce($2, recovery_codes) where id = $1").bind(ctx.user).bind(codes.as_ref().map(|x| &x.1)).execute(&mut *c).await?; c.commit().await?;
    log::one(&ctx.app, ctx.who.org, Some(ctx.user), &ctx.client, "passkey_added", true, json!({"name": name})).await?;
    Ok((StatusCode::CREATED, Json(json!({"id": id, "name": name, "recovery_codes": codes.map(|x| x.0)}))))
}
fn id_of(k: &Passkey) -> String { hex::encode(k.cred_id().as_ref() as &[u8]) }
#[derive(Deserialize)] struct Rename { name: String }
async fn rename(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Rename>) -> Result<StatusCode> {
    own_account(&ctx)?; let name = b.name.trim(); if name.is_empty() || name.chars().count() > 100 { return field("name", "Enter a name"); }
    let mut c = system(&ctx.app).await?; let n = sqlx::query("update passkeys set name = $3 where id = $1 and user_id = $2").bind(id).bind(ctx.user).bind(name).execute(&mut *c).await?.rows_affected(); c.commit().await?;
    if n == 0 { Err(not_found("Passkey")) } else { Ok(StatusCode::NO_CONTENT) }
}
async fn remove(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Prepare>) -> Result<StatusCode> {
    own_account(&ctx)?; confirm_password(&ctx, b.password, "password").await?;
    let mut c = system(&ctx.app).await?;
    let name: Option<String> = sqlx::query_scalar("delete from passkeys where id = $1 and user_id = $2 returning name").bind(id).bind(ctx.user).fetch_optional(&mut *c).await?; let Some(name) = name else { return Err(not_found("Passkey")) };
    sqlx::query("update users u set has_passkey = x.left, recovery_codes = case when x.left or u.totp_enabled then recovery_codes else '{}' end from (select exists(select 1 from passkeys where user_id = $1) as left) x where u.id = $1").bind(ctx.user).execute(&mut *c).await?; c.commit().await?;
    log::one(&ctx.app, ctx.who.org, Some(ctx.user), &ctx.client, "passkey_removed", true, json!({"name": name})).await?; Ok(StatusCode::NO_CONTENT)
}

// ── signing in ──
async fn challenge(State(app): State<App>, client: Client) -> Result<Json<Value>> {
    app.limits.take("passkey-ask", &client.ip, 60, 300)?;
    let (ask, state) = webauthn(&app)?.start_discoverable_authentication().map_err(|e| anyhow::anyhow!("passkey: {e}"))?;
    let token = begin(&app, "passkey", None, None, &serde_json::to_value(state).map_err(anyhow::Error::from)?).await?;
    Ok(Json(json!({"token": token, "options": ask})))
}
#[derive(Deserialize)] pub struct Answer { token: String, credential: PublicKeyCredential }
/// The account a passkey opens, after every check. The same words for everything that can go wrong, so nothing is learned from them.
pub async fn whose(app: &App, a: Option<Answer>) -> Result<Uuid> {
    let no = || -> Result<Uuid> { field("passkey", "That passkey wasn't accepted. Try again, or sign in with your password.") };
    let Some(a) = a else { return no() };
    let Some(s) = finish(app, &["passkey"], &a.token).await? else { return no() };
    let state: DiscoverableAuthentication = serde_json::from_value(s.data).map_err(anyhow::Error::from)?; let w = webauthn(app)?;
    let Ok((user, cred)) = w.identify_discoverable_authentication(&a.credential) else { return no() };
    let mut c = system(app).await?;
    let row: Option<(Uuid, Value)> = sqlx::query_as("select p.id, p.data from passkeys p join users u on u.id = p.user_id where p.credential_id = $1 and p.user_id = $2 for update of p").bind(hex::encode(cred)).bind(user).fetch_optional(&mut *c).await?;
    let Some((id, data)) = row else { return no() }; let mut key: Passkey = serde_json::from_value(data).map_err(anyhow::Error::from)?;
    let Ok(done) = w.finish_discoverable_authentication_v2(&a.credential, state, &key) else { return no() };
    if !done.user_verified() { return no(); }
    key.update_credential(&done);
    sqlx::query("update passkeys set data = $2, last_used_at = now() where id = $1").bind(id).bind(serde_json::to_value(&key).map_err(anyhow::Error::from)?).execute(&mut *c).await?; c.commit().await?;
    Ok(user)
}
async fn enter(State(app): State<App>, client: Client, Json(a): Json<Answer>) -> Result<impl IntoResponse> {
    app.limits.take("login", &client.ip, 30, 300)?;
    let user = whose(&app, Some(a)).await?;
    app.limits.refund("login", &client.ip);
    let (org, cookie) = sign_in(&app, user, &client, Method::Passkey).await?;
    Ok((AppendHeaders([(header::SET_COOKIE, cookie)]), Json(json!({"user_id": user, "org_id": org}))))
}
