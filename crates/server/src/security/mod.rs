//! What an organisation decides about signing in and handing things out: policy, sessions, tokens and links in one place.
pub mod device; pub mod directory; pub mod domains; pub mod log; pub mod oidc; pub mod passkeys; pub mod scim; pub mod sso; pub mod stops;

use crate::{ctx::{App, Ctx, Tx}, error::{Error, Result, field, not_found}, platform::{self, limits::Client, org::{may_manage, target_role}}, sealed};
use axum::{Json, Router, extract::{ConnectInfo, Path, Request}, http::StatusCode, middleware::Next, response::Response, routing::{delete, get, post}};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::{net::{IpAddr, SocketAddr}, sync::OnceLock, time::Duration};
use uuid::Uuid;

pub const NETWORK: &str = "Your organisation only allows access from its own networks";

pub fn routes() -> Router<App> {
    Router::new()
        .route("/org/security", get(show).patch(update))
        .route("/org/sessions", get(sessions)).route("/org/sessions/{id}", delete(end_session)).route("/org/members/{user_id}/sign-out", post(sign_out))
        .route("/org/tokens", get(tokens)).route("/org/tokens/{id}", delete(revoke_token))
        .route("/org/share-links", get(links)).route("/org/share-links/{id}", delete(revoke_link))
        .merge(domains::routes()).merge(sso::routes()).merge(directory::routes()).merge(scim::routes()).merge(passkeys::routes()).merge(log::routes()).merge(stops::routes())
}
pub fn spawn(app: &App) {
    let app = app.clone();
    tokio::spawn(async move { for tick in 0..=u64::MAX {
        // Clearing out can wait; the copy of the log shouldn't.
        let r = if tick.is_multiple_of(180) { run_due(&app).await } else { log::stream(&app).await };
        // Who was erased is written down outside the database within seconds, whichever way it happened.
        if let Err(e) = crate::privacy::again::flush(&app).await { tracing::error!(error = ?e, "the list of erased people can't be written"); }
        if let Err(e) = r { tracing::error!(error = ?e, "security jobs failed"); }
        tokio::time::sleep(Duration::from_secs(5)).await;
    } });
}
/// Everything due right now, once. Safe on several servers: each piece of work is claimed first.
pub async fn run_due(app: &App) -> Result<()> { log::stream(app).await?; log::prune(app).await?; crate::platform::server::run_due(app).await?; sweep(app).await }
/// Sign-ins nobody finished and sessions that ran out.
async fn sweep(app: &App) -> Result<()> {
    let mut c = Tx::all_orgs(&app.pool).await?;
    sqlx::query("delete from auth_ceremonies where expires_at < now()").execute(&mut *c).await?; crate::insight::export::sweep(&mut c).await?;
    sqlx::query("delete from sessions where expires_at < now()").execute(&mut *c).await?;
    Ok(c.commit().await?)
}

// ── where a request comes from ──
/// Kept beside the request, so the security log knows it wherever an entry is written.
#[derive(Debug, Clone)] pub struct Origin { pub ip: String, pub agent: Option<String>, pub token: Option<String> }
tokio::task_local! { static ORIGIN: OnceLock<Origin>; static PEER: Option<ConnectInfo<SocketAddr>>; static AGENT: bool; }
/// Whatever happens in here is done by an agent through the tool server.
pub async fn as_agent<F: Future>(f: F) -> F::Output { AGENT.scope(true, f).await }
pub async fn origin(r: Request, next: Next) -> Response {
    let peer = r.extensions().get::<ConnectInfo<SocketAddr>>().copied();
    let path = r.uri().path().to_string();
    ORIGIN.scope(OnceLock::new(), PEER.scope(peer, stops::marked(&path, next.run(r)))).await
}
pub fn peer() -> Option<ConnectInfo<SocketAddr>> { PEER.try_with(|p| *p).ok().flatten() }
pub fn remember(c: &Client, token: Option<&str>) { let _ = ORIGIN.try_with(|o| o.set(Origin { ip: c.ip.clone(), agent: c.agent.clone(), token: token.map(Into::into) })); }
/// The token a request came with, and whether an agent used it.
pub fn through() -> (Option<String>, bool) { (here().and_then(|o| o.token), AGENT.try_with(|a| *a).unwrap_or(false)) }
/// The same for whoever acts: an agent of its own goes by its name, whichever way it came in.
pub fn through_of(who: &crate::ctx::Who) -> (Option<String>, bool) { match &who.agent { Some(g) => (Some(g.name.clone()), true), None => through() } }
fn here() -> Option<Origin> { ORIGIN.try_with(|o| o.get().cloned()).ok().flatten() }

// ── policy ──
/// An organisation's rules as `org_gate()` returns them.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Policy {
    ip_ranges: Vec<String>, pub session_hours: Option<i64>, idle_minutes: Option<i64>, pub token_max_days: Option<i64>,
    tokens: String, links: String, guests: String, exports: String,
    /// What is switched off for now, apart from single projects.
    #[serde(default)] pub(crate) stops: Vec<String>,
    /// Single sign-on is on; this person may not sign in any other way.
    pub sso: bool, pub must_sso: bool,
}
impl Policy {
    /// People outside, who only see what is shared with them, aren't on the organisation's network and needn't be.
    pub fn admits(&self, ip: &str, role: &str) -> bool { role == "guest" || inside(&self.ip_ranges, ip) }
    /// Has a session of this age, unused for this long, run out? Both in seconds.
    pub fn over(&self, age: f64, idle: f64) -> bool { self.session_hours.is_some_and(|h| age > h as f64 * 3600.0) || self.idle_minutes.is_some_and(|m| idle > m as f64 * 60.0) }
    fn rule(&self, what: &str) -> &str { match what { "tokens" => &self.tokens, "links" => &self.links, "guests" => &self.guests, _ => &self.exports } }
    pub fn may(&self, what: &str, role: &str) -> Result<()> {
        let rule = self.rule(what); let ok = match rule { "nobody" => false, "admins" => matches!(role, "owner" | "admin"), _ => true };
        let what = match what { "tokens" => "access tokens", "links" => "public links", "guests" => "guest invitations", _ => "exports" };
        if ok { Ok(()) } else { Err(Error::Forbidden(if rule == "nobody" { format!("Your organisation has switched off {what}") } else { format!("Your organisation doesn't let you use {what}. Ask an admin.") })) }
    }
    /// What the web app needs to know to hide what won't work.
    pub fn allows(&self, role: &str) -> Value { json!({"tokens": self.may("tokens", role).is_ok(), "links": self.may("links", role).is_ok(), "guests": self.may("guests", role).is_ok(), "exports": self.may("exports", role).is_ok(), "token_max_days": self.token_max_days, "sso": self.sso}) }
}
pub async fn policy(c: &mut sqlx::PgConnection, org: Uuid, user: Option<Uuid>) -> Result<Policy> {
    Ok(sqlx::query_scalar::<_, sqlx::types::Json<Policy>>("select org_gate($1, $2)").bind(org).bind(user).fetch_one(c).await?.0)
}
fn net(s: &str) -> Option<ipnet::IpNet> { let s = s.trim(); s.parse::<ipnet::IpNet>().ok().or_else(|| s.parse::<IpAddr>().ok().map(|i| i.to_canonical().into())).map(|n| n.trunc()) }
pub fn inside(ranges: &[String], ip: &str) -> bool {
    if ranges.is_empty() { return true; }
    let Ok(ip) = ip.parse::<IpAddr>() else { return false }; let ip = ip.to_canonical();
    ranges.iter().filter_map(|r| net(r)).any(|n| n.contains(&ip))
}

/// Notes that a rule kept somebody out, at most once in ten minutes for each person, address and reason.
pub fn refused(app: &App, org: &Uuid, user: Uuid, client: &Client, why: &'static str, tried: Option<String>) {
    if app.limits.take("refused", &format!("{org}{user}{}{why}", client.ip), 1, 600).is_err() { return; }
    let (app, org, client) = (app.clone(), *org, client.clone());
    tokio::spawn(async move { if let Err(e) = log::one(&app, org, Some(user), &client, "refused", false, json!({"reason": why, "tried": tried})).await { tracing::error!(error = ?e, "security log"); } });
}

pub fn owner(ctx: &Ctx) -> Result<()> { if ctx.who.role == "owner" && ctx.session.is_some() { Ok(()) } else if ctx.who.role == "owner" { Err(Error::Forbidden("Sign in to change this; an access token can't".into())) } else { Err(Error::Forbidden("Only owners can change how people sign in".into())) } }

const RULES: &str = "jsonb_build_object('password_min', s.password_min, 'session_hours', s.session_hours, 'idle_minutes', s.idle_minutes, 'ip_ranges', s.ip_ranges, 'tokens', s.tokens, 'token_max_days', s.token_max_days, 'links', s.links, 'guests', s.guests, 'exports', s.exports, 'stop_by', s.stop_by, 'log_keep_days', s.log_keep_days, 'log_url', s.log_url)";
async fn rules(tx: &mut Tx) -> Result<Value> {
    sqlx::query("insert into org_security default values on conflict do nothing").execute(&mut *tx.c).await?;
    Ok(sqlx::query_scalar(&format!("select {RULES} from org_security s where org_id = cur_org()")).fetch_one(&mut *tx.c).await?)
}
/// True when this server can tell visitors apart: directly, or because our own proxy vouches for the address.
fn knows_addresses(client: &Client) -> bool { client.known && client.ip != "unknown" }

async fn show(ctx: Ctx) -> Result<Json<Value>> {
    ctx.who.admin()?;
    let mut tx = ctx.tx().await?; let policy = rules(&mut tx).await?;
    let counts: Value = sqlx::query_scalar("select jsonb_build_object(
        'members', (select count(*) from memberships where org_id = cur_org() and active and role <> 'guest'), 'without_2fa', (select count(*) from memberships m join users u on u.id = m.user_id where m.org_id = cur_org() and m.active and m.role <> 'guest' and not u.mfa),
        'owners', (select count(*) from memberships where org_id = cur_org() and active and role = 'owner'), 'owners_without_2fa', (select count(*) from memberships m join users u on u.id = m.user_id where m.org_id = cur_org() and m.active and m.role = 'owner' and not u.mfa),
        'guests', (select count(*) from memberships where org_id = cur_org() and active and role = 'guest'),
        'tokens', (select count(*) from api_tokens where org_id = cur_org() and revoked_at is null and coalesce(expires_at > now(), true)), 'tokens_forever', (select count(*) from api_tokens where org_id = cur_org() and revoked_at is null and expires_at is null),
        'links', (select count(*) from share_links where deleted_at is null and coalesce(expires_at > now(), true)), 'rooms', (select count(*) from room_links where coalesce(expires_at > now(), true)),
        'domains', (select count(*) from org_domains where verified_at is not null),
        -- Whom the rule 'everyone' would leave without a way in: their address isn't in a domain of ours and they never connected.
        'outside_domains', (select count(*) from memberships m join users u on u.id = m.user_id where m.org_id = cur_org() and m.active and m.role not in ('guest','owner') and not exists (select 1 from org_domains d where d.verified_at is not null and d.domain = lower(split_part(u.email, '@', 2))) and not exists (select 1 from sso_identities i where i.user_id = u.id)),
        'require_2fa', (select require_2fa from orgs where id = cur_org()), 'sso', (select jsonb_build_object('enabled', enabled, 'required', required, 'tested', tested_at is not null) from sso_connections),
        'scim', (select scim_hash is not null from org_security), 'log', (select jsonb_build_object('entries', seq, 'since', first_seq, 'error', (select log_error from org_security)) from security_log_heads))").fetch_one(&mut *tx.c).await?;
    let late = crate::platform::server::late(&mut tx, ctx.app.cfg.backup_every_hours).await?; tx.commit().await?;
    let n = |k: &str| counts[k].as_i64().unwrap_or(0); let is = |v: &Value| v.as_bool().unwrap_or(false);
    let item = |id: &str, ok: bool, count: i64| json!({"id": id, "ok": ok, "count": count});
    let checklist = json!([
        item("two_factor", is(&counts["require_2fa"]) || n("without_2fa") == 0, n("without_2fa")), item("owners_two_factor", n("owners_without_2fa") == 0, n("owners_without_2fa")), item("second_owner", n("owners") > 1, n("owners")),
        item("domains", n("domains") > 0, n("domains")), item("sso", is(&counts["sso"]["enabled"]), 0), item("sso_required", counts["sso"]["required"].as_str().is_some_and(|r| r != "off"), n("outside_domains")), item("provisioning", is(&counts["scim"]), 0),
        item("tokens", n("tokens_forever") == 0 || !policy["token_max_days"].is_null(), n("tokens_forever")), item("links", n("links") + n("rooms") == 0, n("links") + n("rooms")), item("guests", n("guests") == 0, n("guests")),
        item("sessions", !policy["idle_minutes"].is_null() || !policy["session_hours"].is_null(), 0), item("backups", !late, 0), item("viruses", crate::scan::works(&ctx.app).await, 0), item("log_copy", !policy["log_url"].is_null() && counts["log"]["error"].is_null(), 0)]);
    Ok(Json(json!({"policy": policy, "counts": counts, "checklist": checklist, "your_ip": ctx.client.ip, "knows_addresses": knows_addresses(&ctx.client), "can_change": ctx.who.role == "owner"})))
}

async fn update(ctx: Ctx, Json(mut b): Json<Map<String, Value>>) -> Result<Json<Value>> {
    owner(&ctx)?;
    let whole = |v: &Value, a: i64, z: i64| v.is_null() || v.as_i64().is_some_and(|n| (a..=z).contains(&n));
    let mut secret = None;
    for (k, v) in b.iter_mut() {
        match k.as_str() {
            "password_min" => if v.is_null() || !whole(v, 10, 64) { return field(k, "Ask for 10 to 64 characters"); },
            "session_hours" => if !whole(v, 1, 8760) { return field(k, "Use 1 hour to a year"); },
            "idle_minutes" => if !whole(v, 15, 43200) { return field(k, "Use 15 minutes to 30 days"); },
            "token_max_days" => if !whole(v, 1, 3650) { return field(k, "Use 1 to 3650 days"); },
            "log_keep_days" => if !whole(v, 90, 3650) { return field(k, "Keep entries for 90 to 3650 days"); },
            "tokens" | "links" | "guests" | "exports" => if !matches!(v.as_str(), Some("anyone" | "admins" | "nobody")) { return field(k, "Use anyone, admins or nobody"); },
            "stop_by" => if !matches!(v.as_str(), Some("owners" | "admins")) { return field(k, "Use owners or admins"); },
            "ip_ranges" => {
                let Some(list) = v.as_array().filter(|a| a.len() <= 200) else { return field(k, "Send a list of up to 200 ranges") };
                let mut out = vec![];
                for r in list { match r.as_str().and_then(net) { Some(n) => { let n = n.to_string(); if !out.contains(&n) { out.push(n); } } None => return field(k, format!("{r} isn't an address or a range such as 203.0.113.0/24")) } }
                if !out.is_empty() {
                    if !knows_addresses(&ctx.client) { return field(k, "This server can't tell visitors apart: PROXY_SECRET isn't set, so every address would look the same. Ask whoever runs it."); }
                    if !inside(&out, &ctx.client.ip) { return field(k, format!("Your own address, {}, isn't in these ranges, so you would lock yourself out. Add it first.", ctx.client.ip)); }
                }
                *v = json!(out);
            }
            "log_url" => match v.as_str().map(str::trim).filter(|u| !u.is_empty()) {
                None => *v = Value::Null,
                Some(u) => { let u = crate::egress::check_url(&ctx.app, u).map_err(|e| Error::Field { field: "log_url".into(), message: e.to_string() })?; secret = Some(crate::ctx::new_token("ks_log_")); *v = u.as_str().into(); }
            },
            _ => return field(k, format!("`{k}` can't be changed here")),
        }
    }
    let mut tx = ctx.tx().await?; let old = rules(&mut tx).await?;
    // The secret belongs to the address: a new address gets a new one, the same address keeps its own.
    if b.get("log_url").is_some_and(|u| *u == old["log_url"]) { secret = None; }
    let sealed = secret.as_deref().map(|s| sealed::seal(&ctx.app, s)).transpose()?;
    let new: Value = sqlx::query_scalar(&format!("update org_security s set password_min = p.password_min, session_hours = p.session_hours, idle_minutes = p.idle_minutes, ip_ranges = p.ip_ranges, tokens = p.tokens, token_max_days = p.token_max_days, links = p.links, guests = p.guests, exports = p.exports, stop_by = p.stop_by, log_keep_days = p.log_keep_days,
        log_url = p.log_url, log_secret = case when p.log_url is null then null else coalesce($2, s.log_secret) end, log_failures = 0, log_error = null, log_next_at = now(),
        -- A new receiver starts with today's entries, not with everything there ever was.
        log_sent = case when $2 is null then s.log_sent else coalesce((select seq from security_log_heads), 0) end
        from jsonb_populate_record((select x from org_security x where x.org_id = cur_org()), $1) p where s.org_id = cur_org() returning {RULES}")).bind(Value::Object(b)).bind(sealed).fetch_one(&mut *tx.c).await?;
    let org = tx.who.org;
    platform::audit(&mut tx, "updated", "security_policy", org, "", json!({"changes": crate::events::diff(&old, &new)})).await?;
    tx.commit().await?;
    Ok(Json(json!({"policy": new, "log_secret": secret})))
}

// ── sessions, tokens and links of everyone ──
async fn sessions(ctx: Ctx) -> Result<Json<Value>> {
    ctx.who.admin()?;
    let rows: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', s.id, 'user_id', s.user_id, 'name', u.name, 'role', m.role, 'method', s.method, 'user_agent', s.user_agent, 'ip', s.ip, 'created_at', s.created_at, 'last_seen_at', s.last_seen_at, 'current', s.token_hash is not distinct from $2)
        from sessions s join users u on u.id = s.user_id join memberships m on m.user_id = s.user_id and m.org_id = s.org_id where s.org_id = $1 and s.expires_at > now() and m.active order by s.last_seen_at desc limit 1000").bind(ctx.who.org).bind(&ctx.session).fetch_all(&ctx.app.pool).await?;
    Ok(Json(json!({"data": rows})))
}
async fn end_session(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> {
    ctx.who.admin()?; let mut tx = ctx.tx().await?;
    let who: Option<Uuid> = sqlx::query_scalar("select user_id from sessions where id = $1 and org_id = cur_org()").bind(id).fetch_optional(&mut *tx.c).await?;
    let user = who.ok_or_else(|| not_found("Session"))?; let (role, _) = target_role(&mut tx, user).await?; may_manage(&ctx.who.role, &role)?;
    sqlx::query("delete from sessions where id = $1").bind(id).execute(&mut *tx.c).await?;
    let name = name_of(&mut tx, user).await?; platform::audit(&mut tx, "signed_out", "member", user, &name, json!({"sessions": 1})).await?;
    tx.commit().await?; Ok(StatusCode::NO_CONTENT)
}
/// Ends every session somebody has open in this organisation. Those in other organisations aren't ours to end.
async fn sign_out(ctx: Ctx, Path(user): Path<Uuid>) -> Result<Json<Value>> {
    ctx.who.admin()?; let mut tx = ctx.tx().await?; let (role, _) = target_role(&mut tx, user).await?; may_manage(&ctx.who.role, &role)?;
    let n = sqlx::query("delete from sessions where user_id = $1 and org_id = cur_org() and token_hash is distinct from $2").bind(user).bind(&ctx.session).execute(&mut *tx.c).await?.rows_affected();
    let name = name_of(&mut tx, user).await?; platform::audit(&mut tx, "signed_out", "member", user, &name, json!({"sessions": n})).await?;
    tx.commit().await?; Ok(Json(json!({"sessions": n})))
}
pub(crate) async fn name_of(tx: &mut Tx, user: Uuid) -> Result<String> { Ok(sqlx::query_scalar("select name from users where id = $1").bind(user).fetch_one(&mut *tx.c).await?) }

async fn tokens(ctx: Ctx) -> Result<Json<Value>> {
    ctx.who.admin()?;
    let rows: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', t.id, 'name', t.name, 'prefix', t.prefix, 'scope', t.scope, 'user_id', t.user_id, 'user_name', u.name, 'created_at', t.created_at, 'expires_at', t.expires_at, 'last_used_at', t.last_used_at) from api_tokens t join users u on u.id = t.user_id
        where t.org_id = $1 and t.revoked_at is null and coalesce(t.expires_at > now(), true) order by t.expires_at desc nulls first, t.created_at limit 1000").bind(ctx.who.org).fetch_all(&ctx.app.pool).await?;
    Ok(Json(json!({"data": rows})))
}
async fn revoke_token(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> {
    ctx.who.admin()?; let mut tx = ctx.tx().await?;
    let row: Option<(Uuid, String)> = sqlx::query_as("select user_id, name from api_tokens where id = $1 and org_id = cur_org() and revoked_at is null").bind(id).fetch_optional(&mut *tx.c).await?;
    let (user, name) = row.ok_or_else(|| not_found("Token"))?; if let Ok((role, _)) = target_role(&mut tx, user).await { may_manage(&ctx.who.role, &role)?; }
    sqlx::query("update api_tokens set revoked_at = now() where id = $1").bind(id).execute(&mut *tx.c).await?;
    platform::audit(&mut tx, "deleted", "api_token", id, &name, json!({"user_id": user})).await?;
    tx.commit().await?; Ok(StatusCode::NO_CONTENT)
}
/// Every live public link. Admins learn that something private is shared, not what it is; the working address stays with those who may edit it.
async fn links(ctx: Ctx) -> Result<Json<Value>> {
    ctx.who.admin()?; let mut tx = ctx.tx().await?;
    let mut rows: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', s.id, 'object_type', s.object_type, 'object_id', s.object_id, 'access', s.access, 'has_password', s.password_hash is not null, 'views', s.views, 'created_at', s.created_at, 'expires_at', s.expires_at, 'created_by_name', u.name) from share_links s left join users u on u.id = s.created_by
        where s.deleted_at is null and coalesce(s.expires_at > now(), true) order by s.created_at desc limit 1000").fetch_all(&mut *tx.c).await?;
    for r in &mut rows {
        let (kind, id) = (r["object_type"].as_str().unwrap_or("").to_string(), r["object_id"].as_str().and_then(|s| s.parse().ok()).unwrap_or_default());
        r["title"] = if platform::visible(&mut tx, &kind, id).await? { platform::title_of(&mut tx, &kind, id).await?.into() } else { Value::Null };
    }
    Ok(Json(json!({"data": rows})))
}
async fn revoke_link(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> {
    ctx.who.admin()?; let mut tx = ctx.tx().await?;
    let row: Option<(String, Uuid)> = sqlx::query_as("update share_links set deleted_at = now() where id = $1 and deleted_at is null returning object_type, object_id").bind(id).fetch_optional(&mut *tx.c).await?;
    let (kind, object) = row.ok_or_else(|| not_found("Link"))?;
    platform::audit(&mut tx, "unshared", "share_link", id, "", json!({"object_type": kind, "object_id": object})).await?;
    tx.commit().await?; Ok(StatusCode::NO_CONTENT)
}

/// For whoever runs the server: opens an organisation whose owners locked themselves out. Needs the server's shell, not an account.
pub async fn unlock(app: &App, slug: &str) -> anyhow::Result<String> {
    let mut c = Tx::all_orgs(&app.pool).await?;
    let org: Option<Uuid> = sqlx::query_scalar("select id from orgs where slug = $1 or id::text = $1").bind(slug).fetch_optional(&mut *c).await?;
    let Some(org) = org else { let all: Vec<String> = sqlx::query_scalar("select slug || '  ' || name from orgs order by name limit 100").fetch_all(&mut *c).await?; anyhow::bail!("No organisation is called {slug}. There are:\n{}", all.join("\n")) };
    sqlx::query("update org_security set ip_ranges = '{}' where org_id = $1").bind(org).execute(&mut *c).await?;
    sqlx::query("update sso_connections set required = 'off' where org_id = $1").bind(org).execute(&mut *c).await?;
    sqlx::query("delete from org_stops where org_id = $1 and kind = 'people'").bind(org).execute(&mut *c).await?;
    log::write(&mut c, org, log::Line::new("unlocked", "security_policy", Some(org))).await?;
    c.commit().await?;
    Ok(format!("{slug}: network ranges removed, single sign-on is no longer required, and it is open to everybody again"))
}

/// The origin of the current request, for entries written on its behalf.
pub(crate) fn note(m: &mut Map<String, Value>, who: Option<&Client>) {
    let o = who.map(|c| Origin { ip: c.ip.clone(), agent: c.agent.clone(), token: None }).or_else(here);
    if let Some(o) = o { m.insert("ip".into(), o.ip.into()); if let Some(a) = o.agent { m.insert("agent".into(), a.into()); }
        if let Some(t) = o.token { m.insert("token".into(), t.into()); } }
}

// ── something started here that has to come back ──
/// Keeps `data`, sealed, until its token is brought back. In the database, so any server can finish what another began.
pub(crate) async fn begin(app: &App, kind: &str, org: Option<Uuid>, user: Option<Uuid>, data: &Value) -> Result<String> {
    let t = crate::ctx::new_token(""); let mut c = Tx::all_orgs(&app.pool).await?;
    sqlx::query("insert into auth_ceremonies (token_hash, kind, org_id, user_id, data, expires_at) values ($1, $2, $3, $4, $5, now() + interval '10 minutes')").bind(crate::ctx::hash_token(&t)).bind(kind).bind(org).bind(user).bind(sealed::seal(app, &data.to_string())?).execute(&mut *c).await?;
    c.commit().await?; Ok(t)
}
pub(crate) struct Begun { pub kind: String, pub org: Option<Uuid>, pub user: Option<Uuid>, pub data: Value }
/// Takes it, once.
pub(crate) async fn finish(app: &App, kinds: &[&str], token: &str) -> Result<Option<Begun>> {
    let mut c = Tx::all_orgs(&app.pool).await?;
    let row: Option<(String, Option<Uuid>, Option<Uuid>, String)> = sqlx::query_as("delete from auth_ceremonies where token_hash = $1 and kind = any($2) and expires_at > now() returning kind, org_id, user_id, data").bind(crate::ctx::hash_token(token)).bind(kinds).fetch_optional(&mut *c).await?;
    c.commit().await?;
    row.map(|(kind, org, user, d)| Ok(Begun { kind, org, user, data: serde_json::from_str(&sealed::open(app, &d)?).map_err(anyhow::Error::from)? })).transpose()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ranges_cover_both_kinds_of_address() {
        let r: Vec<String> = ["203.0.113.7/24", "2001:db8::/32", "198.51.100.9"].iter().map(|s| net(s).unwrap().to_string()).collect();
        assert_eq!(r[0], "203.0.113.0/24");
        for ip in ["203.0.113.200", "2001:db8:1::1", "198.51.100.9", "::ffff:203.0.113.4"] { assert!(inside(&r, ip), "{ip}"); }
        for ip in ["203.0.114.1", "2001:db9::1", "198.51.100.8", "unknown", ""] { assert!(!inside(&r, ip), "{ip}"); }
        assert!(inside(&[], "unknown") && net("300.1.1.1").is_none() && net("10.0.0.0/33").is_none());
    }
}
