//! Request context and tenant-scoped transactions.
//!
//! All tenant data is reached through [`Tx`], which pins `app.org_id` for the transaction so that
//! Postgres row-level security, not handler discipline, is what separates organisations.
use crate::{config::Config, error::{Error, Result}};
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
        sqlx::query("select set_config('app.system','',true), set_config('app.org_id',$1,true), set_config('app.user_id',$2,true), set_config('app.role',$3,true), set_config('app.trusted',$4,true), set_config('app.reach','',true)")
            .bind(self.org.to_string()).bind(self.user.map(|u| u.to_string()).unwrap_or_default()).bind(self.sql_role()).bind(if self.system { "on" } else { "" }).execute(&mut *c).await?;
        if self.limited() { sqlx::query("select enter_reach($1, $2, $3)").bind(&self.reach.kind).bind(&self.reach.companies).bind(&self.reach.projects).execute(&mut *c).await?; }
        Ok(())
    }
    pub fn manages(&self) -> bool { self.system || matches!(self.role.as_str(), "owner" | "admin" | "manager") }
    pub fn admin(&self) -> Result<()> { if self.system || matches!(self.role.as_str(), "owner" | "admin") { Ok(()) } else { Err(Error::Forbidden("Only admins can do this".into())) } }
    pub fn uid(&self) -> Result<Uuid> { self.user.ok_or(Error::Unauthorized) }
}

/// A transaction bound to one organisation and actor. Run queries with `&mut *tx.c`.
pub struct Tx { pub c: Transaction<'static, Postgres>, pub who: Who }
impl Tx {
    pub async fn begin(pool: &PgPool, who: Who) -> Result<Tx> {
        let mut c = pool.begin().await?;
        who.enter(&mut c).await?;
        Ok(Tx { c, who })
    }
    /// Cross-tenant transaction for queue workers only. Never use it to serve a request.
    pub async fn all_orgs(pool: &PgPool) -> Result<Transaction<'static, Postgres>> {
        let mut c = pool.begin().await?;
        sqlx::query("select set_config('app.system','on',true)").execute(&mut *c).await?;
        Ok(c)
    }
    pub async fn commit(self) -> Result<()> { Ok(self.c.commit().await?) }
}

/// The authenticated caller. Extracting it is what makes a route private.
#[derive(Clone)]
pub struct Ctx { pub app: App, pub who: Who, pub user: Uuid, pub session: Option<String> }
impl Ctx {
    pub async fn tx(&self) -> Result<Tx> { Tx::begin(&self.app.pool, self.who.clone()).await }
}

pub fn hash_token(t: &str) -> String { hex::encode(Sha256::digest(t.as_bytes())) }
pub fn new_token(prefix: &str) -> String { let b: [u8; 32] = rand::random(); format!("{prefix}{}", hex::encode(b)) }

pub fn cookie(parts: &Parts, name: &str) -> Option<String> {
    parts.headers.get_all(header::COOKIE).iter().filter_map(|h| h.to_str().ok()).flat_map(|h| h.split(';'))
        .filter_map(|kv| kv.trim().split_once('=')).find(|(k, _)| *k == name).map(|(_, v)| v.to_string())
}

impl<S> FromRequestParts<S> for Ctx where App: FromRef<S>, S: Send + Sync {
    type Rejection = Error;
    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self> {
        let app = App::from_ref(state);
        let safe = matches!(parts.method, Method::GET | Method::HEAD | Method::OPTIONS);
        let bearer = parts.headers.get(header::AUTHORIZATION).and_then(|h| h.to_str().ok()).and_then(|h| h.strip_prefix("Bearer ")).map(str::to_string);
        type Row = (Uuid, Uuid, String, Vec<String>, String, bool, String, Vec<Uuid>, Vec<Uuid>);
        let (user, org, role, grants, source, session, needs_2fa, reach) = if let Some(t) = bearer {
            let row: Option<Row> = sqlx::query_as("update api_tokens t set last_used_at = now() from memberships m join orgs o on o.id = m.org_id join users u on u.id = m.user_id
                where t.token_hash = $1 and t.revoked_at is null and (t.expires_at is null or t.expires_at > now())
                  and m.org_id = t.org_id and m.user_id = t.user_id and m.active returning t.user_id, t.org_id, m.role, m.grants || m.bundle_grants, t.scope, o.require_2fa and not u.totp_enabled, m.reach, m.reach_companies, m.reach_projects")
                .bind(hash_token(&t)).fetch_optional(&app.pool).await?;
            let (u, o, r, g, scope, n, kind, companies, projects) = row.ok_or(Error::Unauthorized)?;
            // MCP is always POSTed; its tools re-enter the router with the real method, which is checked there.
            // The queries and the check for duplicates are reads that need a body.
            let reads = safe || (parts.method == Method::POST && ["/mcp", "/query", "/items/query", "/duplicates/check"].iter().any(|p| parts.uri.path().ends_with(p)));
            if scope == "read" && !reads { return Err(Error::Forbidden("This token is read-only".into())); }
            (u, o, r, g, "api", None, n, Reach { kind, companies, projects })
        } else {
            let t = cookie(parts, "ks_session").ok_or(Error::Unauthorized)?;
            // CSRF: browsers cannot set this header cross-origin without a CORS preflight, which we never grant.
            if !safe && !parts.headers.contains_key("x-keystead") { return Err(Error::Forbidden("Missing x-keystead header".into())); }
            let h = hash_token(&t);
            let row: Option<Row> = sqlx::query_as("with seen as (update sessions set last_seen_at = now() where token_hash = $1 and last_seen_at < now() - interval '5 minutes')
                select s.user_id, s.org_id, m.role, m.grants || m.bundle_grants, '', o.require_2fa and not u.totp_enabled, m.reach, m.reach_companies, m.reach_projects from sessions s join memberships m on m.org_id = s.org_id and m.user_id = s.user_id and m.active join orgs o on o.id = s.org_id join users u on u.id = s.user_id
                where s.token_hash = $1 and s.expires_at > now()").bind(&h).fetch_optional(&app.pool).await?;
            let (u, o, r, g, _, n, kind, companies, projects) = row.ok_or(Error::Unauthorized)?;
            (u, o, r, g, "user", Some(h), n, Reach { kind, companies, projects })
        };
        // The organisation insists on two-factor: until it is set up, only the screens that set it up work.
        if needs_2fa && !crate::platform::account::allowed_without_2fa(parts.uri.path()) { return Err(Error::Forbidden("Your organisation requires two-factor authentication. Set it up to continue.".into())); }
        Ok(Ctx { app, user, session, who: Who { org, user: Some(user), role, grants, source, depth: 0, system: false, reach } })
    }
}
