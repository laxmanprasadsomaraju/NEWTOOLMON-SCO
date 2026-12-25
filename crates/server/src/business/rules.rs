//! Which rules hold for somebody's time: the organisation's, made stricter by their teams and by the project.
use super::util::*;
use crate::{ctx::{App, Ctx, Tx}, crud, error::{Error, Result, field}};
use axum::{Json, Router, extract::Query, routing::get};
use chrono::NaiveDate;
use chrono_tz::Tz;
use keystead_core::{caps::{Access, Module}, timesheet::{Period, Policy, Rules, period_of}};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/time/policy", get(show).put(set)) }

/// Everything that holds for one person.
#[derive(Clone)] pub struct Set { pub own: Policy, projects: HashMap<Uuid, Rules>, pub week_start: i32 }
impl Set {
    pub fn of(&self, project: Option<Uuid>) -> Policy { match project.and_then(|p| self.projects.get(&p)) { Some(r) => self.own.clone().stricter(r), None => self.own.clone() } }
    pub fn of_text(&self, project: Option<&str>) -> Policy { self.of(project.and_then(|p| p.parse().ok())) }
    pub fn period(&self, d: NaiveDate) -> (NaiveDate, NaiveDate) { period_of(d, self.own.period, self.week_start) }
}
fn read(v: Value) -> Rules { serde_json::from_value(v).unwrap_or_default() }
pub async fn org_policy(tx: &mut Tx) -> Result<Policy> {
    let v: Option<Value> = sqlx::query_scalar("select settings from time_policies where team_id is null and project_id is null and deleted_at is null").fetch_optional(&mut *tx.c).await?;
    Ok(Policy::new(&v.map(read).unwrap_or_default()))
}
pub async fn load(tx: &mut Tx, user: Uuid) -> Result<Set> { crate::wire::memo::once(|| format!("time-rules:{user}"), read_for(tx, user)).await }
async fn read_for(tx: &mut Tx, user: Uuid) -> Result<Set> {
    let rows: Vec<(Option<Uuid>, Value)> = sqlx::query_as("select project_id, settings from time_policies p where deleted_at is null and team_id is null and project_id is not null
        union all select null, settings from time_policies p where deleted_at is null and team_id in (select team_id from team_members where user_id = $1)").bind(user).fetch_all(&mut *tx.c).await?;
    let mut own = org_policy(tx).await?; let mut projects = HashMap::new();
    for (p, v) in rows { match p { Some(p) => { projects.insert(p, read(v)); } None => own = own.stricter(&read(v)) } }
    Ok(Set { own, projects, week_start: org(tx).await?.week_start })
}
/// The period a date falls in, for the whole organisation.
pub async fn period(tx: &mut Tx, d: NaiveDate) -> Result<(NaiveDate, NaiveDate, Period)> { let p = org_policy(tx).await?.period; let (a, b) = period_of(d, p, org(tx).await?.week_start); Ok((a, b, p)) }
/// Where somebody is: their own time zone, else the organisation's.
pub async fn zone(tx: &mut Tx, user: Uuid) -> Result<Tz> {
    let z: (Option<String>, String) = sqlx::query_as("select (select timezone from users where id = $1), timezone from orgs where id = cur_org()").bind(user).fetch_one(&mut *tx.c).await?;
    Ok(z.0.and_then(|z| z.parse().ok()).or_else(|| z.1.parse().ok()).unwrap_or(Tz::UTC))
}

/// Who may set the rules here: managers, and for a project also whoever runs it.
async fn may_set(tx: &mut Tx, project: Option<Uuid>) -> Result<()> {
    if tx.who.manages() { return Ok(()); }
    let runs: bool = sqlx::query_scalar("select exists (select 1 from projects where id = $1 and manager_id = cur_user() and deleted_at is null)").bind(project).fetch_one(&mut *tx.c).await?;
    if runs { Ok(()) } else { Err(Error::Forbidden("Only managers set the rules for time".into())) }
}
pub async fn before_write(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    let (team, project) = (id(after(b, old, "team_id")), id(after(b, old, "project_id")));
    may_set(tx, project).await?; if let Some(o) = old { may_set(tx, id(&o["project_id"])).await?; }
    if team.is_some() && project.is_some() { return field("project_id", "Rules are for a team or for a project, not both"); }
    let v = after(b, old, "settings"); let v = if v.is_null() { json!({}) } else { v.clone() };
    let r: Rules = match serde_json::from_value(v) { Ok(r) => r, Err(e) => return field("settings", format!("These rules can't be read: {e}")) };
    if let Err((f, m)) = r.check(team.is_none() && project.is_none()) { return field(f, m); }
    Ok(())
}
pub async fn before_delete(tx: &mut Tx, old: &Value) -> Result<()> { may_set(tx, id(&old["project_id"])).await }

#[derive(Deserialize)] struct Q { user_id: Option<Uuid>, project_id: Option<Uuid> }
/// What holds for somebody, after everything that applies is put together.
async fn show(ctx: Ctx, Query(q): Query<Q>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Time, Access::Read)?;
    let user = super::time::whose(&tx, q.user_id)?; let s = load(&mut tx, user).await?; let o = org(&mut tx).await?; let tz = zone(&mut tx, user).await?;
    let projects: serde_json::Map<String, Value> = s.projects.keys().map(|p| (p.to_string(), json!(s.of(Some(*p))))).collect();
    let mine: bool = sqlx::query_scalar("select exists (select 1 from projects where manager_id = cur_user() and deleted_at is null)").fetch_one(&mut *tx.c).await?;
    Ok(Json(json!({"policy": s.of(q.project_id), "projects": projects, "week_start": o.week_start, "locked_until": o.locked_until, "today": o.today, "timezone": tz.name(), "can_set": tx.who.manages(), "runs_projects": mine})))
}
#[derive(Deserialize)] struct Put { team_id: Option<Uuid>, project_id: Option<Uuid>, settings: Value }
/// Writes the rules of the organisation, a team or a project, whether or not there were any.
async fn set(ctx: Ctx, Json(b): Json<Put>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let r = crud::resource("time_policies")?;
    let row: Option<Uuid> = sqlx::query_scalar("select id from time_policies where team_id is not distinct from $1 and project_id is not distinct from $2").bind(b.team_id).bind(b.project_id).fetch_optional(&mut *tx.c).await?;
    let v = match row {
        Some(i) => { sqlx::query("update time_policies set deleted_at = null where id = $1").bind(i).execute(&mut *tx.c).await?; crud::update(&mut tx, r, i, json!({"settings": b.settings})).await? }
        None => crud::insert(&mut tx, r, json!({"team_id": b.team_id, "project_id": b.project_id, "settings": b.settings})).await?,
    };
    tx.commit().await?; Ok(Json(v))
}
