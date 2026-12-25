//! Request context and tenant-scoped transactions.
//!
//! All tenant data is reached through [`Tx`], which pins `app.org_id` for the transaction so that
//! Postgres row-level security, not handler discipline, is what separates organisations.
use crate::{config::Config, error::{Error, Result}, platform::limits::Client, security::Policy};
use axum::{extract::{FromRef, FromRequestParts}, http::{Method, header, request::Parts}};
use keystead_core::caps::{self, Access, Module};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Postgres, Transaction};
use std::sync::Arc;
use uuid::Uuid;

#[derive(Clone)]
pub struct App {
    pub pool: PgPool, pub cfg: Arc<Config>, pub http: reqwest::Client,
    /// Seals stored secrets; see [`crate::sealed`].
    pub key: crate::sealed::Key,
    pub limits: Arc<crate::platform::limits::Limits>,
    /// Looks up the records that prove a domain is an organisation's own.
    pub dns: Arc<dyn crate::security::domains::Txt>,
    /// Raw JSON from Postgres NOTIFY `events`: {id,org_id,verb,object_type,object_id,board_id,actor_id}
    pub live: tokio::sync::broadcast::Sender<Arc<serde_json::Value>>,
}

#[derive(Debug, Clone)]
pub struct Who {
    pub org: Uuid, pub user: Option<Uuid>, pub role: String, pub grants: Vec<String>,
    /// user|api|automation|import|form|system — recorded on every event.
    pub source: &'static str, pub depth: i32, pub system: bool,
    pub reach: Reach,
}
/// Which clients' records someone works with. See migration 0010.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Reach { pub kind: String, pub companies: Vec<Uuid>, pub projects: Vec<Uuid> }
impl Who {
    pub fn system(org: Uuid, source: &'static str) -> Self { Self { org, user: None, role: "owner".into(), grants: vec![], source, depth: 0, system: true, reach: Reach::default() } }
    pub fn can(&self, m: Module, a: Access) -> bool { self.system || caps::access(&self.role, &self.grants, m) >= a }
    pub fn need(&self, m: Module, a: Access) -> Result<()> {
        if self.can(m, a) { Ok(()) } else { Err(Error::Forbidden(format!("You don't have {} access to {}", if a == Access::Write { "edit" } else { "view" }, m.key()))) }
    }
    /// The role row security goes by. Someone whose rights come only from bundles counts as whatever those add up to.
    pub fn sql_role(&self) -> &str { if self.role != "custom" { &self.role } else if self.can(Module::Work, Access::Write) { "member" } else if self.can(Module::Work, Access::Read) { "viewer" } else { "guest" } }
    pub fn views_only(&self) -> bool { self.sql_role() == "viewer" }
    pub fn limited(&self) -> bool { !self.system && matches!(self.reach.kind.as_str(), "assigned" | "team") }
    /// Tells Postgres who is asking. Every change of identity inside a transaction goes through here.
    pub(crate) async fn enter(&self, c: &mut sqlx::PgConnection) -> Result<()> {
        // Row security stays on for system work: it is scoped to one org like everything else. `app.trusted` only opens that org's private boards to it.
        sqlx::query("select set_config('app.system','',true), set_config('app.org_id',$1,true), set_config('app.user_id',$2,true), set_config('app.role',$3,true), set_config('app.trusted',$4,true), set_config('app.reach','',true), set_config('app.partial','',true)")
            .bind(self.org.to_string()).bind(self.user.map(|u| u.to_string()).unwrap_or_default()).bind(self.sql_role()).bind(if self.system { "on" } else { "" }).execute(&mut *c).await?;
        if self.role == "guest" && !self.system { sqlx::query("select enter_outside()").execute(&mut *c).await?; }
        if self.limited() { sqlx::query("select enter_reach($1, $2, $3)").bind(&self.reach.kind).bind(&self.reach.companies).bind(&self.reach.projects).execute(&mut *c).await?; }
        Ok(())
    }
    pub fn manages(&self) -> bool { self.system || matches!(self.role.as_str(), "owner" | "admin" | "manager") }
    pub fn admin(&self) -> Result<()> { if self.system || matches!(self.role.as_str(), "owner" | "admin") { Ok(()) } else { Err(Error::Forbidden("Only admins can do this".into())) } }
    pub fn uid(&self) -> Result<Uuid> { self.user.ok_or(Error::Unauthorized) }
}

/// A transaction bound to one organisation and actor. Run queries with `&mut *tx.c`.
pub struct Tx {
    pub c: Transaction<'static, Postgres>, pub who: Who,
    /// Entries for the security log, chained on at the very end: that takes a lock everyone in the organisation waits for.
    pub log: Vec<crate::security::log::Line>,
    /// A whole data model is being written: checks between its parts wait until all of it is there.
    pub deferred: bool,
    /// Dashboards and saved reports that changed: each gets a version at the end, and why, when it went back to an old one.
    pub touched: Vec<(&'static str, Uuid)>, pub restored: Option<String>,
}

impl Tx {
    pub async fn begin(pool: &PgPool, who: Who) -> Result<Tx> {
        let mut c = pool.begin().await?;
        who.enter(&mut c).await?;
        Ok(Tx::over(c, who))
    }
    pub fn over(c: Transaction<'static, Postgres>, who: Who) -> Tx { Tx { c, who, log: vec![], deferred: false, touched: vec![], restored: None } }
    /// Cross-tenant transaction for queue workers only. Never use it to serve a request.
    pub async fn all_orgs(pool: &PgPool) -> Result<Transaction<'static, Postgres>> {
        let mut c = pool.begin().await?;
        sqlx::query("select set_config('app.system','on',true)").execute(&mut *c).await?;
        Ok(c)
    }
    pub async fn commit(mut self) -> Result<()> {
        crate::insight::versions::write(&mut self).await?;
        let org = self.who.org;
        for l in std::mem::take(&mut self.log) { crate::security::log::write(&mut self.c, org, l).await?; }
        Ok(self.c.commit().await?)
    }
}

/// How the caller proved who they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Via { Token, Password, Passkey, /** The organisation's own provider. Good for that organisation only. */ Sso }

/// The authenticated caller. Extracting it is what makes a route private.
#[derive(Clone)]
pub struct Ctx { pub app: App, pub who: Who, pub user: Uuid, pub session: Option<String>, pub via: Via, pub client: Client, pub policy: Arc<Policy>, pub require_2fa: bool }
impl Ctx {
    pub async fn tx(&self) -> Result<Tx> { Tx::begin(&self.app.pool, self.who.clone()).await }
    /// Does the organisation's policy let this person make `tokens`, `links`, `guests` or `exports`?
    pub fn may(&self, what: &str) -> Result<()> { self.policy.may(what, &self.who.role) }
}

pub fn hash_token(t: &str) -> String { hex::encode(Sha256::digest(t.as_bytes())) }
pub fn new_token(prefix: &str) -> String { let b: [u8; 32] = rand::random(); format!("{prefix}{}", hex::encode(b)) }

pub fn cookie(parts: &Parts, name: &str) -> Option<String> {
    parts.headers.get_all(header::COOKIE).iter().filter_map(|h| h.to_str().ok()).flat_map(|h| h.split(';'))
        .filter_map(|kv| kv.trim().split_once('=')).find(|(k, _)| *k == name).map(|(_, v)| v.to_string())
}

/// What a session or token opens: a seat in one organisation, and that organisation's rules.
#[derive(sqlx::FromRow)]
struct Seat {
    user_id: Uuid, org_id: Uuid, role: String, grants: Vec<String>, require_2fa: bool, mfa: bool, reach: String, reach_companies: Vec<Uuid>, reach_projects: Vec<Uuid>, gate: sqlx::types::Json<Policy>,
    /// Token scope, or how the session was signed in.
    kind: String, name: String, age: f64, idle: f64,
}
const SEAT: &str = "m.user_id, m.org_id, m.role, m.grants || m.bundle_grants as grants, o.require_2fa, u.mfa, m.reach, m.reach_companies, m.reach_projects, org_gate(m.org_id, m.user_id) as gate";

impl<S> FromRequestParts<S> for Ctx where App: FromRef<S>, S: Send + Sync {
    type Rejection = Error;
    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self> {
        let app = App::from_ref(state);
        let Ok(client) = Client::from_request_parts(parts, state).await;
        let safe = matches!(parts.method, Method::GET | Method::HEAD | Method::OPTIONS);
        let path = parts.uri.path(); let path = path.strip_prefix("/api/v1").unwrap_or(path);
        let bearer = parts.headers.get(header::AUTHORIZATION).and_then(|h| h.to_str().ok()).and_then(|h| h.strip_prefix("Bearer ")).map(str::to_string);
        let (seat, session, via) = if let Some(t) = bearer {
            let seat: Option<Seat> = sqlx::query_as(&format!("update api_tokens t set last_used_at = now() from memberships m join orgs o on o.id = m.org_id join users u on u.id = m.user_id
                where t.token_hash = $1 and t.revoked_at is null and (t.expires_at is null or t.expires_at > now())
                  and m.org_id = t.org_id and m.user_id = t.user_id and m.active returning {SEAT}, t.scope as kind, t.name, extract(epoch from now() - t.created_at)::float8 as age, 0::float8 as idle"))
                .bind(hash_token(&t)).fetch_optional(&app.pool).await?;
            let s = seat.ok_or(Error::Unauthorized)?;
            s.gate.may("tokens", &s.role)?;
            // A limit on how long tokens live counts for those made before it was set, too.
            if s.gate.token_max_days.is_some_and(|d| s.age > d as f64 * 86400.0) { return Err(Error::Unauthorized); }
            // MCP is always POSTed; its tools re-enter the router with the real method, which is checked there.
            // The queries and the check for duplicates are reads that need a body.
            let reads = safe || (parts.method == Method::POST && (["/mcp", "/query", "/drill", "/items/query", "/dashboards/check", "/dashboards/preview", "/figures", "/duplicates/check", "/model/preview", "/charts/suggest", "/charts/findings", "/exports"].iter().any(|p| path.ends_with(p)) || path.starts_with("/columns/") && path.ends_with("/preview")));
            // Everything at once leaves only through a token made for that, and such a token opens nothing else.
            let backup = safe && path == "/org/export";
            if s.kind == "backup" && !backup { return Err(Error::Forbidden("This token can only download the full export".into())); }
            if s.kind != "backup" && backup { return Err(Error::Forbidden("The full export needs a backup token. An owner makes one under Settings → API.".into())); }
            if s.kind == "read" && !reads { return Err(Error::Forbidden("This token is read-only".into())); }
            (s, None, Via::Token)
        } else {
            let t = cookie(parts, "ks_session").ok_or(Error::Unauthorized)?;
            // CSRF: browsers cannot set this header cross-origin without a CORS preflight, which we never grant.
            if !safe && !parts.headers.contains_key("x-keystead") { return Err(Error::Forbidden("Missing x-keystead header".into())); }
            let h = hash_token(&t);
            let seat: Option<Seat> = sqlx::query_as(&format!("select {SEAT}, s.method as kind, '' as name, extract(epoch from now() - s.created_at)::float8 as age, extract(epoch from now() - s.last_seen_at)::float8 as idle
                from sessions s join memberships m on m.org_id = s.org_id and m.user_id = s.user_id and m.active join orgs o on o.id = s.org_id join users u on u.id = s.user_id
                where s.token_hash = $1 and s.expires_at > now()")).bind(&h).fetch_optional(&app.pool).await?;
            let s = seat.ok_or(Error::Unauthorized)?;
            if s.gate.over(s.age, s.idle) {
                sqlx::query("delete from sessions where token_hash = $1").bind(&h).execute(&app.pool).await?;
                return Err(Error::Unauthorized);
            }
            // A page left open keeps asking for news. That isn't somebody working, so it doesn't keep the session alive.
            let unattended = path == "/events/stream" || parts.headers.contains_key("x-keystead-idle");
            if !unattended && s.idle > 60.0 { sqlx::query("update sessions set last_seen_at = now() where token_hash = $1").bind(&h).execute(&app.pool).await?; }
            let via = match s.kind.as_str() { "sso" => Via::Sso, "passkey" => Via::Passkey, _ => Via::Password };
            (s, Some(h), via)
        };
        let leaving = path == "/auth/logout" || path == "/auth/switch-org";
        if !leaving && !seat.gate.admits(&client.ip, &seat.role) {
            crate::security::refused(&app, &seat.org_id, seat.user_id, &client, "network");
            return Err(Error::Forbidden(crate::security::NETWORK.into()));
        }
        // Once single sign-on is required, other sessions end. Owners keep a way in for the day the provider is down.
        let glass = seat.gate.must_sso && matches!(via, Via::Password | Via::Passkey);
        if glass && seat.role != "owner" && !leaving { return Err(Error::Unauthorized); }
        // The organisation insists on two-factor: until it is set up, only the screens that set it up work. Its provider sees to that itself.
        let needs_2fa = (seat.require_2fa || glass) && !seat.mfa && via != Via::Sso;
        if needs_2fa && !crate::platform::account::allowed_without_2fa(path) { return Err(Error::Forbidden("Your organisation requires two-factor authentication. Set it up to continue.".into())); }
        crate::security::remember(&client, (via == Via::Token).then_some(seat.name.as_str()));
        let source = if via == Via::Token { "api" } else { "user" };
        Ok(Ctx { app, user: seat.user_id, session, via, client, policy: Arc::new(seat.gate.0), require_2fa: seat.require_2fa, who: Who { org: seat.org_id, user: Some(seat.user_id), role: seat.role, grants: seat.grants, source, depth: 0, system: false, reach: Reach { kind: seat.reach, companies: seat.reach_companies, projects: seat.reach_projects } } })
    }
}
