//! Time entries, timers and the weekly grid.
use super::{actions::Maybe, rates, util::*};
use crate::{ctx::{App, Ctx, Tx}, crud, error::{Error, Result, field}, events::{self, Ev}};
use axum::{Json, Router, extract::{Path, Query}, routing::{get, post}};
use chrono::{DateTime, Days, NaiveDate, Utc};
use keystead_core::{caps::{Access, Module}, registry::Resource};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new().route("/time/start", post(start_h)).route("/time/stop", post(stop_h)).route("/time/current", get(current_h)).route("/time/week", get(week_h))
        .route("/items/{id}/timer/start", post(item_start_h)).route("/items/{id}/timer/stop", post(item_stop_h))
}
fn entries() -> Result<&'static Resource> { crud::resource("time_entries") }

// ───────────── rules ─────────────

/// Refuses changes in closed periods. Editing a submitted week quietly reopens it, so nobody approves something they didn't see.
async fn open_period(tx: &mut Tx, user: Uuid, on: NaiveDate) -> Result<()> {
    if org(tx).await?.locked_until.is_some_and(|l| on <= l) { return Err(Error::Conflict(format!("Time up to {} is locked", org(tx).await?.locked_until.unwrap_or(on)))); }
    let sheet: Option<(Uuid, String)> = sqlx::query_as("select id, status from timesheets where user_id = $1 and deleted_at is null and $2 between week_start and week_start + 6 order by status = 'approved' desc limit 1 for update").bind(user).bind(on).fetch_optional(&mut *tx.c).await?;
    match sheet { Some((_, s)) if s == "approved" => Err(Error::Conflict("That week's timesheet is approved. Ask for it to be sent back first.".into())), Some((id, s)) if s == "submitted" => system_update(tx, "timesheets", id, json!({"status": "open", "submitted_at": null})).await, _ => Ok(()) }
}
pub async fn unlocked(tx: &mut Tx, row: &Value) -> Result<()> {
    match row["status"].as_str() { Some("invoiced") => return Err(Error::Conflict("This time has been invoiced".into())), Some("approved") => return Err(Error::Conflict("This time has been approved".into())), _ => {} }
    let (Some(u), Some(d)) = (id(&row["user_id"]), date(&row["date"])) else { return Ok(()) };
    open_period(tx, u, d).await
}
pub async fn restored(tx: &mut Tx, entry: Uuid) -> Result<()> {
    let row: Value = sqlx::query_scalar("select to_jsonb(t) from time_entries t where id = $1").bind(entry).fetch_one(&mut *tx.c).await?;
    if row["running"] == true { return Err(Error::Conflict("A discarded timer can't be restored".into())); }
    unlocked(tx, &row).await
}

pub async fn before_write(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    if let Some(o) = old {
        if !b.keys().any(|k| changes(b, old, k)) { return Ok(()); }
        unlocked(tx, o).await?;
        if o["running"] == true && ["minutes", "started_at", "ended_at", "date", "user_id"].iter().any(|k| changes(b, old, k)) { return Err(Error::Conflict("Stop the timer first".into())); }
    }
    if changes(b, old, "status") && !matches!(text(b, "status"), Some("planned" | "confirmed")) { return Err(Error::Conflict("Time is approved through timesheets and invoiced through invoices".into())); }
    if old.is_none() && !b.contains_key("user_id") { b.insert("user_id".into(), json!(tx.who.uid()?)); }
    let at = |v: &Value| v.as_str().and_then(|s| DateTime::parse_from_rfc3339(s).ok());
    let (from, to) = (at(after(b, old, "started_at")), at(after(b, old, "ended_at")));
    if let (Some(f), Some(t)) = (from, to) {
        if t < f { return field("ended_at", "The end can't be before the start"); }
        if !changes(b, old, "minutes") && (old.is_none() || changes(b, old, "started_at") || changes(b, old, "ended_at")) { b.insert("minutes".into(), json!((t - f).num_minutes())); }
    }
    range(b, "minutes", 0, 100_000)?;
    if !b.contains_key("date") && (old.is_none() || (from.is_some() && changes(b, old, "started_at"))) { let d: NaiveDate = sqlx::query_scalar("select org_date(coalesce($1, now()))").bind(from.map(|f| f.with_timezone(&Utc))).fetch_one(&mut *tx.c).await?; b.insert("date".into(), json!(d)); }
    let (Some(user), Some(on)) = (id(after(b, old, "user_id")), date(after(b, old, "date"))) else { return field("date", "A person and a date are required") };
    if old.is_none() || changes(b, old, "user_id") || changes(b, old, "date") { open_period(tx, user, on).await?; }

    if changes(b, old, "item_id") && !changes(b, old, "project_id") && let Some(i) = b.get("item_id").and_then(id) {
        let p: Option<Uuid> = sqlx::query_scalar("select p.id from items i join projects p on p.board_id = i.board_id and p.deleted_at is null where i.id = $1 order by p.created_at limit 1").bind(i).fetch_optional(&mut *tx.c).await?;
        if let Some(p) = p { b.insert("project_id".into(), json!(p)); }
    }
    let project = id(after(b, old, "project_id"));
    let mut priced = old.is_none() || ["user_id", "project_id", "company_id", "work_type_id", "date"].iter().any(|k| changes(b, old, k));
    let mut non_billable = false;
    if let Some(p) = project && priced {
        let (company, billing): (Option<Uuid>, String) = sqlx::query_as("select company_id, billing from projects where id = $1").bind(p).fetch_one(&mut *tx.c).await?;
        b.insert("company_id".into(), json!(company)); non_billable = billing == "non_billable"; priced = true;
    }
    if let Some(ph) = id(after(b, old, "phase_id")) && (changes(b, old, "phase_id") || changes(b, old, "project_id")) {
        let ok: bool = sqlx::query_scalar("select exists (select 1 from project_phases where id = $1 and project_id is not distinct from $2)").bind(ph).bind(project).fetch_one(&mut *tx.c).await?;
        if !ok { if b.contains_key("phase_id") { return field("phase_id", "The phase belongs to another project"); } b.insert("phase_id".into(), Value::Null); }
    }
    let work_type = id(after(b, old, "work_type_id"));
    if old.is_none() && !b.contains_key("billable") {
        let billable: Option<bool> = sqlx::query_scalar("select billable from work_types where id = $1").bind(work_type).fetch_optional(&mut *tx.c).await?;
        b.insert("billable".into(), json!(!non_billable && billable.unwrap_or(true)));
    }
    if priced {
        let (bill, cost) = rates::resolve(tx, &rates::Work { user, project, company: id(after(b, old, "company_id")), work_type, on }).await?;
        b.insert("bill_rate".into(), json!(bill.to_string())); b.insert("cost_rate".into(), json!(cost.to_string()));
    }
    Ok(())
}

// ───────────── timers ─────────────

/// Starts a timer, stopping any other the person has running.
pub async fn start(tx: &mut Tx, user: Uuid, mut b: Body) -> Result<Value> {
    tx.who.need(Module::Time, Access::Write)?;
    sqlx::query("select pg_advisory_xact_lock(hashtextextended($1, 42))").bind(format!("{}{user}", tx.who.org)).execute(&mut *tx.c).await?;
    stop(tx, user, None).await?;
    b.retain(|k, _| matches!(k.as_str(), "item_id" | "project_id" | "phase_id" | "company_id" | "work_type_id" | "note" | "billable"));
    b.insert("user_id".into(), json!(user)); b.insert("started_at".into(), json!(Utc::now()));
    let row = crud::insert(tx, entries()?, Value::Object(b)).await?;
    let entry = super::convert::id_of(&row)?;
    crud::write_raw(tx, entries()?, Some(entry), &Map::from_iter([("running".to_string(), Value::Bool(true))])).await?;
    crud::fetch(tx, entries()?, entry).await
}
/// Stops the person's timer (only if it is on `item`, when given). `None` when there is nothing to stop.
/// Always allowed, even if the period was closed while the timer ran; otherwise it could never end.
pub async fn stop(tx: &mut Tx, user: Uuid, item: Option<Uuid>) -> Result<Option<Value>> {
    let row: Option<(Uuid, Option<Uuid>, i32)> = sqlx::query_as("select id, item_id, greatest(1, round(extract(epoch from clock_timestamp() - started_at) / 60))::int from time_entries where user_id = $1 and running and deleted_at is null and ($2::uuid is null or item_id = $2) for update").bind(user).bind(item).fetch_optional(&mut *tx.c).await?;
    let Some((entry, item, minutes)) = row else { return Ok(None) };
    system_update(tx, "time_entries", entry, json!({"running": false, "ended_at": Utc::now(), "minutes": minutes})).await?;
    if let Some(i) = item {
        let (board, name): (Uuid, String) = sqlx::query_as("select board_id, name from items where id = $1").bind(i).fetch_one(&mut *tx.c).await?;
        events::emit(tx, Ev { verb: "timer_stopped", object_type: "item", object_id: i, board_id: Some(board), title: Some(&name), data: json!({"entry_id": entry, "minutes": minutes}) }).await?;
    }
    Ok(Some(crud::fetch(tx, entries()?, entry).await?))
}
async fn start_h(ctx: Ctx, Maybe(b): Maybe<Body>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let v = start(&mut tx, ctx.user, b).await?; tx.commit().await?; Ok(Json(v)) }
async fn stop_h(ctx: Ctx) -> Result<Json<Value>> { stop_response(ctx, None).await }
async fn stop_response(ctx: Ctx, item: Option<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Time, Access::Write)?;
    let v = stop(&mut tx, ctx.user, item).await?.ok_or_else(|| Error::Conflict("No timer is running here".into()))?;
    tx.commit().await?; Ok(Json(v))
}
async fn item_start_h(ctx: Ctx, Path(item): Path<Uuid>, Maybe(mut b): Maybe<Body>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    if !crud::check_ref(&mut tx, "items", item).await? { return Err(crate::error::not_found("item")); }
    b.insert("item_id".into(), json!(item));
    let v = start(&mut tx, ctx.user, b).await?; tx.commit().await?; Ok(Json(v))
}
async fn item_stop_h(ctx: Ctx, Path(item): Path<Uuid>) -> Result<Json<Value>> { stop_response(ctx, Some(item)).await }
async fn current_h(ctx: Ctx) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Time, Access::Read)?;
    let id: Option<Uuid> = sqlx::query_scalar("select id from time_entries where user_id = cur_user() and running and deleted_at is null").fetch_optional(&mut *tx.c).await?;
    Ok(Json(match id { Some(id) => crud::fetch(&mut tx, entries()?, id).await?, None => Value::Null }))
}

// ───────────── week ─────────────

/// Whose time the caller asked about, if they may see it.
pub fn whose(tx: &Tx, user: Option<Uuid>) -> Result<Uuid> {
    let me = tx.who.uid()?;
    match user { Some(u) if u != me && !tx.who.manages() && !tx.who.can(Module::Finance, Access::Read) => Err(Error::Forbidden("You can only see your own time".into())), Some(u) => Ok(u), None => Ok(me) }
}
#[derive(Deserialize)] struct WeekQ { user_id: Option<Uuid>, start: Option<NaiveDate> }
async fn week_h(ctx: Ctx, Query(q): Query<WeekQ>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Time, Access::Read)?;
    let user = whose(&tx, q.user_id)?;
    let o = org(&mut tx).await?;
    let start = week_of(q.start.unwrap_or(o.today), o.week_start);
    let end = start.checked_add_days(Days::new(6)).unwrap_or(start);
    let found: Vec<(Value, String, i64, Vec<Uuid>)> = sqlx::query_as("select jsonb_build_object(
            'item', case when i.id is not null then jsonb_build_object('id', i.id, 'name', case when board_access(i.board_id) <> 'none' then i.name end) end,
            'project', case when p.id is not null then jsonb_build_object('id', p.id, 'name', p.name) end, 'work_type', case when w.id is not null then jsonb_build_object('id', w.id, 'name', w.name) end),
            t.date::text, sum(t.minutes)::bigint, array_agg(t.id order by t.created_at)
        from time_entries t left join items i on i.id = t.item_id left join projects p on p.id = t.project_id left join work_types w on w.id = t.work_type_id
        where t.user_id = $1 and t.date between $2 and $3 and t.deleted_at is null
        group by i.id, i.name, i.board_id, p.id, p.name, w.id, w.name, t.date order by p.name nulls last, i.name nulls last, w.name nulls last, i.id, p.id, w.id, t.date").bind(user).bind(start).bind(end).fetch_all(&mut *tx.c).await?;
    let (mut rows, mut totals): (Vec<Value>, Map<String, Value>) = Default::default();
    for (mut head, day, minutes, ids) in found {
        let sum = totals.get(&day).and_then(Value::as_i64).unwrap_or(0) + minutes; totals.insert(day.clone(), sum.into());
        let cell = json!({"minutes": minutes, "entry_ids": ids});
        match rows.last_mut() { Some(r) if ["item", "project", "work_type"].iter().all(|k| r[*k] == head[*k]) => r["days"][&day] = cell, _ => { head["days"] = json!({day: cell}); rows.push(head); } }
    }
    let sheet: Option<Uuid> = sqlx::query_scalar("select id from timesheets where user_id = $1 and week_start = $2 and deleted_at is null").bind(user).bind(start).fetch_optional(&mut *tx.c).await?;
    let sheet = match sheet { Some(s) => crud::fetch(&mut tx, crud::resource("timesheets")?, s).await?, None => Value::Null };
    Ok(Json(json!({"user_id": user, "start": start, "end": end, "rows": rows, "totals": totals, "timesheet": sheet, "locked_until": o.locked_until})))
}
