//! How the organisation seals files, what it keeps about signers, and its text message gateway.
use super::paper::{self, Identity};
use crate::{ctx::{App, Ctx, Tx}, egress, error::{Error, Result, field}, sealed};
use axum::Json;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

#[derive(Default, sqlx::FromRow)]
pub struct Settings { pub identity: Option<String>, pub certificate: Option<Value>, pub timestamp_url: Option<String>, pub keep_ip: String, pub sms_url: Option<String>, pub sms_secret: Option<String> }
pub async fn load(tx: &mut Tx) -> Result<Settings> { Ok(sqlx::query_as("select identity, certificate, timestamp_url, keep_ip, sms_url, sms_secret from signing_settings").fetch_optional(&mut *tx.c).await?.unwrap_or(Settings { keep_ip: "full".into(), ..Default::default() })) }

/// The organisation's sealing key, made on first use. It never leaves the server.
pub async fn identity(tx: &mut Tx, app: &App) -> Result<Identity> {
    if let Some(s) = load(tx).await?.identity { return open(app, &s); }
    let org: String = sqlx::query_scalar("select name from orgs where id = cur_org()").fetch_one(&mut *tx.c).await?;
    save(tx, app, &paper::self_made(org).await?, false).await?;
    // Someone may have been faster; everyone uses the one that was stored.
    let s = load(tx).await?.identity.ok_or_else(|| Error::Internal(anyhow::anyhow!("no sealing key")))?; open(app, &s)
}
fn open(app: &App, s: &str) -> Result<Identity> { let b = STANDARD.decode(sealed::open(app, s)?).map_err(|e| Error::Internal(e.into()))?; paper::identity(&b) }
async fn save(tx: &mut Tx, app: &App, i: &Identity, replace: bool) -> Result<()> {
    let (key, about) = (sealed::seal(app, &STANDARD.encode(paper::identity_bytes(i)?))?, paper::about(i)?);
    sqlx::query(&format!("insert into signing_settings (identity, certificate) values ($1, $2) on conflict (org_id) do update set identity = {0}, certificate = case when {1} then excluded.certificate else signing_settings.certificate end", if replace { "excluded.identity" } else { "coalesce(signing_settings.identity, excluded.identity)" }, if replace { "true" } else { "signing_settings.identity is null" })).bind(key).bind(about).execute(&mut *tx.c).await?;
    Ok(())
}

/// Shortened addresses keep the network, not the person.
pub fn keep_ip(mode: &str, ip: &str) -> Option<String> {
    match (mode, ip.parse::<std::net::IpAddr>()) {
        ("none", _) => None, ("full", _) => Some(ip.into()),
        (_, Ok(std::net::IpAddr::V4(v))) => { let o = v.octets(); Some(format!("{}.{}.{}.0/24", o[0], o[1], o[2])) }
        (_, Ok(std::net::IpAddr::V6(v))) => { let s = v.segments(); Some(format!("{:x}:{:x}:{:x}::/48", s[0], s[1], s[2])) }
        _ => None,
    }
}

async fn view(tx: &mut Tx) -> Result<Value> { let s = load(tx).await?; Ok(json!({"certificate": s.certificate, "timestamp_url": s.timestamp_url, "keep_ip": s.keep_ip, "sms": {"url": s.sms_url, "has_secret": s.sms_secret.is_some()}})) }
pub async fn get_h(ctx: Ctx) -> Result<Json<Value>> { ctx.who.admin()?; let mut tx = ctx.tx().await?; identity(&mut tx, &ctx.app).await?; let v = view(&mut tx).await?; tx.commit().await?; Ok(Json(v)) }
pub async fn put_h(ctx: Ctx, Json(b): Json<Value>) -> Result<Json<Value>> {
    ctx.who.admin()?;
    if ctx.session.is_none() { return Err(Error::Forbidden("Sign in to change this; API tokens can't".into())); }
    let mut tx = ctx.tx().await?; identity(&mut tx, &ctx.app).await?; let mut changed = vec![];
    if let Some(f) = b["certificate_file"].as_str().filter(|f| !f.is_empty()) {
        let Ok(bytes) = STANDARD.decode(f.rsplit(',').next().unwrap_or(f)) else { return field("certificate_file", "Send the file as base64") };
        if bytes.len() > 1 << 20 { return field("certificate_file", "That file is too large for a certificate"); }
        let i = paper::from_pkcs12(bytes, b["certificate_password"].as_str().unwrap_or("").to_string()).await.map_err(|e| Error::Field { field: "certificate_file".into(), message: e.to_string() })?;
        save(&mut tx, &ctx.app, &i, true).await?; changed.push("certificate");
    }
    let address = |k: &str, v: &Value| -> Result<Option<String>> { match v.as_str().map(str::trim).filter(|s| !s.is_empty()) { Some(u) => { egress::check_url(&ctx.app, u).map_err(|e| Error::Field { field: k.into(), message: e.to_string() })?; Ok(Some(u.into())) } None => Ok(None) } };
    if let Some(v) = b.get("timestamp_url") { let u = address("timestamp_url", v)?; sqlx::query("update signing_settings set timestamp_url = $1").bind(u).execute(&mut *tx.c).await?; changed.push("timestamp_url"); }
    if let Some(v) = b.get("keep_ip") { let Some(k) = v.as_str().filter(|k| matches!(*k, "full" | "short" | "none")) else { return field("keep_ip", "Choose full, short or none") }; sqlx::query("update signing_settings set keep_ip = $1").bind(k).execute(&mut *tx.c).await?; changed.push("keep_ip"); }
    if let Some(v) = b["sms"].get("url") { let u = address("sms.url", v)?; sqlx::query("update signing_settings set sms_url = $1").bind(u).execute(&mut *tx.c).await?; changed.push("sms"); }
    if let Some(v) = b["sms"].get("secret") { let s = v.as_str().filter(|s| !s.is_empty()).map(|s| sealed::seal(&ctx.app, s)).transpose()?; sqlx::query("update signing_settings set sms_secret = $1").bind(s).execute(&mut *tx.c).await?; changed.push("sms_secret"); }
    let org = tx.who.org; crate::platform::audit(&mut tx, "updated", "org", org, "Signing settings", json!({"changed": changed})).await?;
    let v = view(&mut tx).await?; tx.commit().await?; Ok(Json(v))
}

/// Sends a code through the operator's own gateway: POST {to, text} with the secret as a bearer token.
pub async fn sms(app: &App, url: &str, secret: Option<&str>, to: &str, text: &str) -> Result<()> {
    let mut r = egress::Req::new(reqwest::Method::POST, url).json(&json!({"to": to, "text": text}));
    if let Some(s) = secret { r = r.header("authorization", format!("Bearer {}", sealed::open(app, s)?)); }
    let res = egress::send(app, r).await?;
    if (200..300).contains(&res.status) { Ok(()) } else { tracing::warn!(status = res.status, "text message gateway refused"); Err(Error::Conflict("The text message couldn't be sent. Ask the sender for another way.".into())) }
}
#[cfg(test)]
mod tests { use super::*; #[test] fn ips() { assert_eq!(keep_ip("short", "203.0.113.7").as_deref(), Some("203.0.113.0/24")); assert_eq!(keep_ip("short", "2001:db8:1:2::3").as_deref(), Some("2001:db8:1::/48")); assert_eq!(keep_ip("none", "1.2.3.4"), None); } }
