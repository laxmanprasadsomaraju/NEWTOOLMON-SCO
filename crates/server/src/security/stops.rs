//! Emergency stop: an owner switches off a whole door, or a project, until further notice. Nothing is deleted, and what was paused one by one stays paused.
//!
//! Each door is kept in one place, asked anew on every request, so a stop counts at once on every server:
//! public pages and links in [`Who::enter`](crate::ctx::Who) through [`outside`]; guests, access tokens, agents and people when the caller is worked out and when somebody signs in
//! ([`Policy::halts`](super::Policy)); work agents left behind in `Agent::read`; automations and what goes out where workers claim it (`org_held`); a project in the database's row rules.
use super::{owner, rules};
use crate::{ctx::{App, Ctx, Tx, Via}, error::{Error, Result, field, not_found}, platform::{self, account}};
use axum::{Json, Router, routing::{get, post}};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/org/stops", get(show).post(start)).route("/org/stops/end", post(end)) }

pub const KINDS: &[&str] = &["outside", "agents", "sending", "people", "project"];
/// Who hears what when a door is shut.
pub fn closed(kind: &'static str) -> Error {
    Error::Stopped(kind, match kind { "outside" => "This page is switched off for now. Please try again later.", "agents" => "Agents and access tokens are switched off for now. An owner can switch them back on.",
        "sending" => "Automations and outgoing messages are switched off for now. An owner can switch them back on.", _ => "Your organisation is closed for now. Its owners can open it again." })
}

// ── the door for people without an account ──
tokio::task_local! { static OUTSIDE: bool; }
/// Pages anybody with the address can open. The rest here isn't a door: leaving a mailing list always works, notices of a signing service carry their own proof, and calls that start automations stop with those.
fn is_public(path: &str) -> bool { let p = path.strip_prefix("/api/v1").unwrap_or(path); p.starts_with("/public/") && !["/public/unsubscribe/", "/public/hooks/", "/public/signing-callback"].iter().any(|x| p.starts_with(x)) }
pub async fn marked<F: Future>(path: &str, f: F) -> F::Output { OUTSIDE.scope(is_public(path), f).await }
/// Whether this work is done for somebody at a public address. A new public page is covered without doing anything.
pub fn outside() -> bool { OUTSIDE.try_with(|o| *o).unwrap_or(false) }

const LIST: &str = "coalesce(jsonb_agg(jsonb_build_object('id', s.id, 'kind', s.kind, 'project_id', s.project_id, 'project', p.name, 'note', s.note, 'started_by', u.name, 'started_at', s.started_at) order by s.started_at, s.kind), '[]') from org_stops s left join projects p on p.id = s.project_id left join users u on u.id = s.started_by";
/// What is off, for everybody inside: a banner says so. Which projects are is for owners.
pub async fn on(tx: &mut Tx) -> Result<Value> {
    let owner = tx.who.role == "owner"; let v: Value = sqlx::query_scalar(&format!("select {LIST} where s.kind <> 'project' or $1")).bind(owner).fetch_one(&mut *tx.c).await?; Ok(v)
}
async fn show(ctx: Ctx) -> Result<Json<Value>> {
    ctx.who.admin()?; let mut tx = ctx.tx().await?; let by = rules(&mut tx).await?["stop_by"].clone(); let on: Value = sqlx::query_scalar(&format!("select {LIST}")).fetch_one(&mut *tx.c).await?;
    let counts: Value = sqlx::query_scalar("select jsonb_build_object(
        'outside', (select count(*) from share_links where deleted_at is null and coalesce(expires_at > now(), true)) + (select count(*) from room_links where coalesce(expires_at > now(), true)) + (select count(*) from forms where active and deleted_at is null) + (select count(*) from agreement_form_links)
            + (select count(*) from booking_links where enabled and deleted_at is null) + (select count(*) from calendar_feeds where deleted_at is null), 'guests', (select count(*) from memberships where org_id = cur_org() and active and role = 'guest'),
        'agents', (select count(*) from agents where status = 'active' and deleted_at is null), 'tokens', (select count(*) from api_tokens where org_id = cur_org() and agent_id is null and revoked_at is null and coalesce(expires_at > now(), true)),
        'automations', (select count(*) from automations where enabled and deleted_at is null), 'webhooks', (select count(*) from webhooks where active and deleted_at is null),
        'waiting', (select count(*) from email_outbox where status = 'queued' and purpose <> 'essential') + (select count(*) from webhook_deliveries where next_attempt_at is not null),
        'people', (select count(*) from memberships where org_id = cur_org() and active and role <> 'owner'))").fetch_one(&mut *tx.c).await?;
    let me = ctx.who.role == "owner"; let may: Vec<&str> = if ctx.session.is_none() { vec![] } else if me { KINDS.to_vec() } else if by == "admins" { KINDS.iter().copied().filter(|k| *k != "people").collect() } else { vec![] };
    let confirm = account::ways(&ctx).await?; tx.commit().await?;
    Ok(Json(json!({"on": on, "counts": counts, "may_stop": may, "may_end": me && ctx.session.is_some(), "stop_by": by, "confirm": confirm})))
}

#[derive(Deserialize)] #[serde(deny_unknown_fields)]
struct Start { kinds: Vec<String>, #[serde(default)] project_id: Option<Uuid>, #[serde(default)] note: Option<String>, #[serde(default)] password: Option<String>, #[serde(default)] code: Option<String> }
async fn start(ctx: Ctx, Json(b): Json<Start>) -> Result<Json<Value>> {
    let kinds: Vec<&'static str> = KINDS.iter().copied().filter(|k| b.kinds.iter().any(|x| x == k)).collect();
    if kinds.is_empty() || kinds.len() != b.kinds.len() { return field("kinds", "Choose what to switch off: outside, agents, sending, people or project"); }
    if kinds.contains(&"project") != b.project_id.is_some() { return field("project_id", "Choose the project"); }
    if b.note.as_ref().is_some_and(|n| n.chars().count() > 500) { return field("note", "Use up to 500 characters"); }
    if ctx.who.role != "owner" || ctx.session.is_none() {
        ctx.who.admin()?; let mut tx = ctx.tx().await?;
        if ctx.session.is_none() { return Err(Error::Forbidden("Sign in to do this; an access token can't".into())); }
        if rules(&mut tx).await?["stop_by"] != "admins" { return Err(Error::Forbidden("Only owners can do this. They can let admins do it too.".into())); }
        if kinds.contains(&"people") { return Err(Error::Forbidden("Only an owner can shut everybody out".into())); }
        tx.commit().await?;
    }
    account::confirm(&ctx, b.password, b.code).await?;
    let mut tx = ctx.tx().await?; let mut name = String::new();
    if let Some(p) = b.project_id { platform::need_visible(&mut tx, "project", p).await.map_err(|_| Error::Field { field: "project_id".into(), message: "Choose the project".into() })?; name = platform::title_of(&mut tx, "project", p).await?; }
    let note = b.note.as_deref().map(str::trim).filter(|n| !n.is_empty());
    for k in kinds {
        let project = b.project_id.filter(|_| k == "project"); let org = tx.who.org;
        // Switching off twice is once: the first one stays, with who did it.
        let new = sqlx::query("insert into org_stops (kind, project_id, note) values ($1, $2, $3) on conflict do nothing").bind(k).bind(project).bind(note).execute(&mut *tx.c).await?.rows_affected();
        if new > 0 { platform::audit(&mut tx, "stopped", "org_stop", project.unwrap_or(org), if k == "project" { &name } else { "" }, json!({"what": k, "note": note})).await?; }
    }
    let v = on(&mut tx).await?; tx.commit().await?; Ok(Json(json!({"on": v})))
}

#[derive(Deserialize)] #[serde(deny_unknown_fields)]
struct End { ids: Vec<Uuid>, /** Mail and webhooks that waited: send or throw_away. */ #[serde(default)] waiting: Option<String>, #[serde(default)] password: Option<String>, #[serde(default)] code: Option<String> }
async fn end(ctx: Ctx, Json(b): Json<End>) -> Result<Json<Value>> {
    owner(&ctx).map_err(|_| Error::Forbidden("Only an owner can switch this back on, signed in".into()))?;
    if !matches!(b.waiting.as_deref(), None | Some("send" | "throw_away")) { return field("waiting", "Use send or throw_away"); }
    account::confirm(&ctx, b.password, b.code).await?; let mut tx = ctx.tx().await?;
    let rows: Vec<(String, Option<Uuid>, chrono::DateTime<chrono::Utc>)> = sqlx::query_as("delete from org_stops where id = any($1) returning kind, project_id, started_at").bind(&b.ids).fetch_all(&mut *tx.c).await?;
    if rows.is_empty() { return Err(not_found("Stop")); }
    for (k, project, since) in rows {
        let mut data = json!({"what": k, "since": since});
        if k == "sending" && b.waiting.as_deref() == Some("throw_away") {
            let mail = sqlx::query("update email_outbox set status = 'suppressed', body_text = '', body_html = null, error = 'Held back by an emergency stop and thrown away' where status = 'queued' and purpose <> 'essential' and created_at >= $1").bind(since).execute(&mut *tx.c).await?.rows_affected();
            let hooks = sqlx::query("update webhook_deliveries set next_attempt_at = null, error = 'Held back by an emergency stop and thrown away' where next_attempt_at is not null and created_at >= $1").bind(since).execute(&mut *tx.c).await?.rows_affected();
            data["thrown_away"] = json!({"mail": mail, "webhooks": hooks});
        }
        let name = match project { Some(p) => platform::title_of(&mut tx, "project", p).await?, None => String::new() }; let org = tx.who.org;
        platform::audit(&mut tx, "resumed", "org_stop", project.unwrap_or(org), &name, data).await?;
    }
    let v = on(&mut tx).await?; tx.commit().await?; Ok(Json(json!({"on": v})))
}
/// Whether automations and outgoing messages stand still, for this board or everywhere.
pub async fn held(tx: &mut Tx, board: Option<Uuid>) -> Result<bool> { Ok(sqlx::query_scalar("select org_held(cur_org(), $1)").bind(board).fetch_one(&mut *tx.c).await?) }
/// The same for a worker that has claimed something and is about to send it.
pub async fn sends(app: &App, org: Uuid) -> Result<bool> { let mut c = Tx::all_orgs(&app.pool).await?; Ok(sqlx::query_scalar("select not org_held($1)").bind(org).fetch_one(&mut *c).await?) }
impl super::Policy {
    /// Is this caller's door shut? Owners who sign in always come in.
    pub fn halts(&self, role: &str, via: Via) -> Result<()> {
        let off = |k: &str| self.stops.iter().any(|s| s == k);
        if via == Via::Token && off("agents") { return Err(closed("agents")); }
        if role == "guest" && off("outside") { return Err(closed("people")); }
        if role != "owner" && off("people") { return Err(closed("people")); }
        Ok(())
    }
}
