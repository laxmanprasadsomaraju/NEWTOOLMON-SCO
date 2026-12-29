//! People, collaboration and everything objects have in common: visibility, comments, notifications, sharing.
pub mod access; pub mod account; pub mod calendar; pub mod takeaway; pub mod custom; pub mod delivery; pub mod docs; pub mod feed; mod guide; pub mod handover; pub mod leave; pub mod server; pub mod limits; pub mod mail; pub mod notify; pub mod openapi; pub mod ui_map; pub mod org; pub mod richtext; pub mod share; pub mod updates;

use crate::{crud, ctx::{App, Tx, Who}, error::{Error, Result, not_found}, events::{self, Ev}, security};
use axum::Router;
use chrono::{NaiveDate, Utc};
use chrono_tz::Tz;
use keystead_core::{caps::Access, registry::{REGISTRY, Resource}};
use serde_json::Value;
use sqlx::QueryBuilder;
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new().merge(account::routes()).merge(calendar::routes()).merge(access::routes()).merge(handover::routes()).merge(leave::routes()).merge(server::routes()).merge(org::routes()).merge(updates::routes()).merge(notify::routes()).merge(delivery::routes()).merge(feed::routes()).merge(docs::routes()).merge(share::routes()).merge(openapi::routes()).merge(ui_map::routes()).merge(guide::routes())
}
pub fn spawn(app: &App) { tokio::spawn(mail::run_loop(app.clone())); }

/// Records an administrative act, in the activity everyone's tools read and in the security log.
pub async fn audit(tx: &mut Tx, verb: &str, object_type: &str, id: Uuid, title: &str, data: Value) -> Result<i64> {
    security::log::add(tx, verb, object_type, Some(id), title, data.clone());
    events::emit(tx, Ev { verb, object_type, object_id: id, board_id: None, title: Some(title), data }).await
}

/// Registry resource by key (`companies`) or by the singular that events and comments use (`company`).
pub fn resource_for(object_type: &str) -> Option<&'static Resource> { REGISTRY.iter().find(|r| r.singular == object_type || r.key == object_type) }

/// Board-owned objects outside the registry, and the table each lives in.
fn board_table(object_type: &str) -> Option<&'static str> {
    Some(match object_type { "item" | "items" => "items", "group" | "groups" => "groups", "column" | "columns" => "columns", "view" | "views" => "views", "form" | "forms" => "forms", "baseline" => "baselines", "automation" => "automations", _ => return None })
}

/// What the caller may do with a board: none | viewer | editor | owner.
pub async fn board_access(tx: &mut Tx, board: Uuid) -> Result<String> { Ok(sqlx::query_scalar("select board_access($1)").bind(board).fetch_one(&mut *tx.c).await?) }
/// The board an item, group, view… sits on.
pub async fn board_of(tx: &mut Tx, object_type: &str, id: Uuid) -> Result<Option<Uuid>> {
    if matches!(object_type, "board" | "boards") { return Ok(Some(id)); }
    let Some(t) = board_table(object_type).or((object_type == "sprint").then_some("sprints")) else { return Ok(None) };
    Ok(sqlx::query_scalar(&format!("select board_id from {t} where id = $1")).bind(id).fetch_optional(&mut *tx.c).await?.flatten())
}

/// May the caller see this object? The one rule behind comments, files, notifications, sharing, activity and realtime.
pub async fn visible(tx: &mut Tx, object_type: &str, id: Uuid) -> Result<bool> { check(tx, object_type, id, false).await }
/// As [`visible`], but also answers for objects in the trash: history outlives the row.
pub async fn visible_in_history(tx: &mut Tx, object_type: &str, id: Uuid) -> Result<bool> { check(tx, object_type, id, true).await }

async fn check(tx: &mut Tx, object_type: &str, id: Uuid, trashed: bool) -> Result<bool> {
    // Comments and files are as visible as what they hang on. They can't nest, so one hop is enough.
    let (kind, id) = match object_type {
        "update" | "updates" | "file" | "files" => {
            let t = if object_type.starts_with("update") { "updates" } else { "files" };
            let row: Option<(Option<String>, Option<Uuid>, Option<Uuid>)> = sqlx::query_as(&format!("select object_type, object_id, created_by from {t} where id = $1 and ($2 or deleted_at is null)")).bind(id).bind(trashed).fetch_optional(&mut *tx.c).await?;
            match row { None => return Ok(false), Some((Some(k), Some(o), _)) if !k.starts_with("update") && !k.starts_with("file") => (k, o), Some((_, _, by)) => return Ok(tx.who.system || (by.is_some() && by == tx.who.user)) }
        }
        k => (k.to_string(), id),
    };
    if let Some(ok) = crate::business::onboarding::sees(tx, &kind, id, trashed).await? { return Ok(ok); }
    if kind == "commission_statement" { return crate::business::commission::sees_one(tx, id).await; }
    if let Some(r) = resource_for(&kind) {
        if !tx.who.can_on(r, Access::Read) { return Ok(false); }
        let mut q = QueryBuilder::new(format!("select exists(select 1 from {} t where ", r.key));
        q.push(if trashed { "true" } else { "t.deleted_at is null" }).push(" and t.id = ").push_bind(id);
        crud::push_visible(&mut q, tx, r); q.push(")");
        return Ok(q.build_query_scalar().fetch_one(&mut *tx.c).await?);
    }
    let live = if trashed { "" } else { " and deleted_at is null" };
    let sql = match kind.as_str() {
        "board" | "boards" => format!("select exists(select 1 from boards where id = $1 and board_access(id) <> 'none'{live})"),
        "view" | "views" => format!("select exists(select 1 from views where id = $1 and board_access(board_id) <> 'none' and (not personal or created_by = cur_user()){live})"),
        "automation" if tx.who.manages() => format!("select exists(select 1 from automations where id = $1 and (board_id is null or board_access(board_id) <> 'none'){live})"),
        "workflow_approval" => format!("select exists(select 1 from workflow_approvals a where a.id = $1 and (exists (select 1 from workflow_approvers p where p.approval_id = a.id and p.user_id = cur_user()) or {}))", if tx.who.manages() { "exists (select 1 from automations w where w.id = a.automation_id and (w.board_id is null or board_access(w.board_id) <> 'none'))" } else { "false" }),
        "alert" => format!("select exists(select 1 from alerts where id = $1 and (owner_id = cur_user() or shared and ({} or exists (select 1 from jsonb_array_elements(recipients) p, memberships m where m.user_id = cur_user() and m.org_id = cur_org() and (coalesce(p->>'id', p #>> '{{}}') = cur_user()::text or p->>'kind' = 'role' and p->>'id' = m.role or p->>'kind' = 'team' and exists (select 1 from team_members t where t.team_id::text = p->>'id' and t.user_id = cur_user()))))){live})", tx.who.manages()),
        "cover_plan" => format!("select exists(select 1 from cover_plans l where l.id = $1 and ({} or l.user_id = cur_user() or l.created_by = cur_user() or exists (select 1 from cover_pieces c where c.plan_id = l.id and cur_user() = any(c.to_ids)) or exists (select 1 from people_profiles p where p.user_id = l.user_id and p.manager_id = cur_user() and p.deleted_at is null)){live})", tx.who.system || tx.who.manages()),
        "agent_request" => format!("select exists(select 1 from agent_requests where id = $1 and (user_id = cur_user() or approver_id = cur_user() or {}))", tx.who.admin().is_ok()),
        "agent" => format!("select exists(select 1 from agents where id = $1 and (user_id = cur_user() or {}))", tx.who.admin().is_ok()),
        "notification" => "select exists(select 1 from notifications where id = $1 and user_id = cur_user())".into(),
        "user" | "users" => "select exists(select 1 from memberships where user_id = $1 and org_id = cur_org())".into(),
        k => match board_table(k) {
            Some(t) => format!("select exists(select 1 from {t} where id = $1 and board_access(board_id) <> 'none'{live})"),
            // Members, invitations, tokens, settings: administration.
            None => return Ok(tx.who.admin().is_ok()),
        },
    };
    Ok(sqlx::query_scalar(&sql).bind(id).fetch_one(&mut *tx.c).await?)
}
pub async fn need_visible(tx: &mut Tx, object_type: &str, id: Uuid) -> Result<()> { if visible(tx, object_type, id).await? { Ok(()) } else { Err(not_found("That")) } }

/// May the caller take part in the conversation on this object?
pub async fn can_comment(tx: &mut Tx, object_type: &str, id: Uuid) -> Result<()> {
    need_visible(tx, object_type, id).await?;
    // Whoever goes through a plan asks questions on it, whatever else they may do here.
    if object_type == "onboarding_step" { return Ok(()); }
    let viewer = tx.who.views_only() || match board_of(tx, object_type, id).await? { Some(b) => board_access(tx, b).await? == "viewer", None => false };
    if viewer && !tx.who.system { Err(Error::Forbidden("You have view-only access here".into())) } else { Ok(()) }
}
/// May the caller change this object, and so hand out links to it?
pub async fn can_edit(tx: &mut Tx, object_type: &str, id: Uuid) -> Result<()> {
    need_visible(tx, object_type, id).await?;
    if let Some(b) = board_of(tx, object_type, id).await? { return need_board_editor(tx, b).await; }
    if matches!(object_type, "dashboard" | "dashboards") { crate::insight::dashboards::need(tx, id, "edit").await?; }
    if matches!(object_type, "saved_report" | "saved_reports") { crate::insight::access::need(tx, crate::insight::access::Of::Report, id, "edit").await?; }
    match resource_for(object_type) { Some(r) => tx.who.need_on(r, Access::Write), None => tx.who.admin() }
}
pub async fn need_board_editor(tx: &mut Tx, board: Uuid) -> Result<()> {
    match board_access(tx, board).await?.as_str() { "owner" | "editor" => Ok(()), "viewer" => Err(Error::Forbidden("You have view-only access to this board".into())), _ => Err(not_found("Board")) }
}

/// Another active member, with the rights they hold right now. `None` once they have left.
pub async fn member(tx: &mut Tx, user: Uuid) -> Result<Option<Who>> {
    type Seat = (String, Vec<String>, String, Vec<Uuid>, Vec<Uuid>);
    let row: Option<Seat> = sqlx::query_as("select role, grants || bundle_grants, reach, reach_companies, reach_projects from memberships where user_id = $1 and org_id = cur_org() and active").bind(user).fetch_optional(&mut *tx.c).await?;
    // Whoever acts for them now keeps their limits when the server looks at something as them.
    let agent = tx.who.agent.clone().filter(|_| tx.who.user == Some(user));
    Ok(row.map(|(role, grants, kind, companies, projects)| Who { org: tx.who.org, user: Some(user), role, grants, source: tx.who.source, depth: tx.who.depth, system: false, reach: crate::ctx::Reach { kind, companies, projects }, agent }))
}
/// As [`visible_in_history`], asked on behalf of someone else in the same organisation.
pub async fn visible_to(tx: &mut Tx, user: Uuid, object_type: &str, id: Uuid) -> Result<bool> {
    let Some(them) = member(tx, user).await? else { return Ok(false) };
    let me = become_who(tx, them).await?;
    let out = visible_in_history(tx, object_type, id).await;
    become_who(tx, me).await?;
    out
}
/// Swaps the transaction's identity and returns the previous one.
pub async fn become_who(tx: &mut Tx, who: Who) -> Result<Who> {
    if who.org != tx.who.org { return Err(anyhow::anyhow!("identity swap across organisations").into()); }
    who.enter(&mut tx.c).await?;
    Ok(std::mem::replace(&mut tx.who, who))
}

/// Columns of a board that were restricted to people other than the caller.
pub async fn hidden_columns(tx: &mut Tx, board: Uuid) -> Result<Vec<String>> {
    if tx.who.system { return Ok(vec![]); }
    Ok(sqlx::query_scalar("select key from columns where board_id = $1 and view_restricted_to is not null and not coalesce(cur_user() = any(view_restricted_to), false)").bind(board).fetch_all(&mut *tx.c).await?)
}

/// Where the web app shows an object.
pub fn path_of(object_type: &str, id: Uuid, board: Option<Uuid>) -> String {
    match (object_type, board) {
        ("board", _) => format!("/boards/{id}"), (_, Some(b)) => format!("/boards/{b}?item={id}"),
        ("doc", _) => format!("/docs/{id}"), ("dashboard", _) => format!("/dashboards/{id}"), ("cover_plan", _) => format!("/cover?plan={id}"), ("onboarding_plan", _) => format!("/onboarding/plans/{id}"), ("onboarding_journey", _) => format!("/onboarding/journeys/{id}"), ("onboarding_step", _) => format!("/onboarding/steps/{id}"), ("saved_report", _) => format!("/reports/saved/{id}"), ("project", _) => format!("/projects/{id}"), ("document", _) => format!("/documents/{id}"), ("company", _) => format!("/companies/{id}"), ("agreement", _) => format!("/agreements/{id}"), ("agent_request", _) => format!("/inbox?tab=approvals&request={id}"), ("agent", _) => format!("/settings/agents?agent={id}"), ("room", _) => format!("/rooms/{id}"),
        (t, _) => match resource_for(t) { Some(r) => format!("/r/{}/{id}", r.key), None => "/".into() },
    }
}
pub async fn title_of(tx: &mut Tx, object_type: &str, id: Uuid) -> Result<String> {
    let (table, col) = match resource_for(object_type) { Some(r) => (r.key, r.title), None => match object_type { "item" => ("items", "name"), "board" => ("boards", "name"), "file" => ("files", "name"), _ => return Ok(String::new()) } };
    let t: Option<Option<String>> = sqlx::query_scalar(&format!("select {col}::text from {table} where id = $1")).bind(id).fetch_optional(&mut *tx.c).await?;
    Ok(t.flatten().unwrap_or_default())
}

/// The organisation's time zone and what day it is there.
pub async fn local_day(tx: &mut Tx) -> Result<(Tz, NaiveDate)> {
    let tz: String = sqlx::query_scalar("select timezone from orgs where id = cur_org()").fetch_one(&mut *tx.c).await?;
    let tz = tz.parse().unwrap_or(Tz::UTC);
    Ok((tz, Utc::now().with_timezone(&tz).date_naive()))
}
