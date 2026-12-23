//! Weekly submission and approval of time.
use super::{actions::Maybe, time::whose, util::*};
use crate::{ctx::{App, Ctx, Tx}, crud, error::{Error, Result, field}};
use axum::{Json, Router, extract::Path, routing::post};
use chrono::{NaiveDate, Utc};
use keystead_core::caps::{Access, Module};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/timesheets/submit", post(submit_h)).route("/timesheets/{id}/approve", post(approve_h)).route("/timesheets/{id}/reject", post(reject_h)) }

pub async fn before_write(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    if let Some(o) = old && (changes(b, old, "week_start") || changes(b, old, "user_id")) && o["status"] != "open" { return Err(Error::Conflict("Only open timesheets can move to another week or person".into())); }
    if let Some(d) = b.get("week_start").and_then(date) { let s = org(tx).await?.week_start; b.insert("week_start".into(), json!(week_of(d, s))); }
    Ok(())
}
pub fn before_delete(old: &Value) -> Result<()> { if old["status"] == "approved" { Err(Error::Conflict("An approved timesheet has to be sent back before it can be deleted".into())) } else { Ok(()) } }

#[derive(Deserialize)] struct Submit { week_start: NaiveDate, user_id: Option<Uuid> }
async fn submit_h(ctx: Ctx, Json(b): Json<Submit>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Time, Access::Write)?;
    let user = whose(&tx, b.user_id)?;
    if user != ctx.user && !tx.who.manages() { return Err(Error::Forbidden("You can only submit your own time".into())); }
    let week = week_of(b.week_start, org(&mut tx).await?.week_start);
    if !crud::check_ref(&mut tx, "users", user).await? { return field("user_id", "That person isn't in this organisation"); }
    let id: Uuid = sqlx::query_scalar("insert into timesheets (user_id, week_start) values ($1, $2) on conflict (org_id, user_id, week_start) where deleted_at is null do update set updated_at = now() returning id").bind(user).bind(week).fetch_one(&mut *tx.c).await?;
    let status: String = sqlx::query_scalar("select status from timesheets where id = $1 for update").bind(id).fetch_one(&mut *tx.c).await?;
    if status == "approved" { return Err(Error::Conflict("That week is already approved".into())); }
    timer_stopped(&mut tx, user, week).await?;
    system_update(&mut tx, "timesheets", id, json!({"status": "submitted", "submitted_at": Utc::now(), "reviewed_by": null, "reviewed_at": null})).await?;
    let who: String = sqlx::query_scalar("select name from users where id = $1").bind(user).fetch_one(&mut *tx.c).await?;
    let reviewer: Vec<Uuid> = sqlx::query_scalar("select coalesce(p.manager_id, m.user_id) from memberships m left join people_profiles p on p.user_id = $1 and p.deleted_at is null where m.org_id = cur_org() and m.active and m.role in ('owner','admin','manager') group by 1").bind(user).fetch_all(&mut *tx.c).await?;
    for r in reviewer { notify(&mut tx, r, "timesheet", &format!("{who} submitted the week of {week}"), None, ("timesheet", id), "/time?tab=approvals").await?; }
    let v = crud::fetch(&mut tx, crud::resource("timesheets")?, id).await?;
    tx.commit().await?; Ok(Json(v))
}
async fn timer_stopped(tx: &mut Tx, user: Uuid, week: NaiveDate) -> Result<()> {
    let running: bool = sqlx::query_scalar("select exists (select 1 from time_entries where user_id = $1 and running and deleted_at is null and date between $2 and $2 + 6)").bind(user).bind(week).fetch_one(&mut *tx.c).await?;
    if running { Err(Error::Conflict("A timer is still running in that week. Stop it first.".into())) } else { Ok(()) }
}

#[derive(Default, Deserialize)] #[serde(default)] struct Note { note: Option<String> }
async fn approve_h(ctx: Ctx, Path(id): Path<Uuid>, Maybe(n): Maybe<Note>) -> Result<Json<Value>> { review(ctx, id, "approved", n.note).await }
async fn reject_h(ctx: Ctx, Path(id): Path<Uuid>, Maybe(n): Maybe<Note>) -> Result<Json<Value>> { review(ctx, id, "rejected", n.note).await }
/// Approving locks the week's entries. Rejecting unlocks them again, including after an earlier approval.
async fn review(ctx: Ctx, id: Uuid, to: &str, note: Option<String>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    if !tx.who.manages() { return Err(Error::Forbidden("Only managers can review timesheets".into())); }
    let (user, week, from): (Uuid, NaiveDate, String) = sqlx::query_as("select user_id, week_start, status from timesheets where id = $1 and deleted_at is null for update").bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| crate::error::not_found("timesheet"))?;
    if !matches!((from.as_str(), to), ("submitted", _) | ("approved", "rejected")) { return Err(Error::Conflict(format!("This timesheet is {from}"))); }
    if to == "approved" { timer_stopped(&mut tx, user, week).await?; }
    let (was, now) = if to == "approved" { ("confirmed", "approved") } else { ("approved", "confirmed") };
    sqlx::query("update time_entries set status = $4 where user_id = $1 and date between $2 and $2 + 6 and status = $3 and deleted_at is null").bind(user).bind(week).bind(was).bind(now).execute(&mut *tx.c).await?;
    let mut set = json!({"status": to, "reviewed_by": ctx.user, "reviewed_at": Utc::now()});
    if note.is_some() { set["note"] = json!(note); }
    system_update(&mut tx, "timesheets", id, set).await?;
    notify(&mut tx, user, "timesheet", &format!("Your week of {week} was {}", if to == "approved" { "approved" } else { "sent back" }), note.as_deref(), ("timesheet", id), &format!("/time?start={week}")).await?;
    let v = crud::fetch(&mut tx, crud::resource("timesheets")?, id).await?;
    tx.commit().await?; Ok(Json(v))
}
