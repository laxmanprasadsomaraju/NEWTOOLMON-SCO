//! Time entries, timers and the weekly grid.
use super::{actions::Maybe, checks, offers, rates, rules, suggest, util::*};
use crate::{wire::memo, ctx::{App, Ctx, Tx}, crud, error::{Error, Result, field}, events::{self, Ev}};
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
    if !tx.who.manages() && let Some(n) = rules::load(tx, user).await?.own.lock_after_days && on < org(tx).await?.today - Days::new(n as u64) { return Err(Error::Conflict(format!("Time older than {n} days is locked. A manager can still change it."))); }
    let sheet: Option<(Uuid, String)> = sqlx::query_as("select id, status from timesheets where user_id = $1 and deleted_at is null and $2 between week_start and period_end order by status = 'approved' desc limit 1 for update").bind(user).bind(on).fetch_optional(&mut *tx.c).await?;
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
    let Some(w) = check(tx, b, old).await? else { return Ok(()) };
    let (bill, cost) = rates::resolve(tx, &w).await?; price(b, bill, cost); Ok(())
}
pub fn price(b: &mut Body, bill: rust_decimal::Decimal, cost: rust_decimal::Decimal) { b.insert("bill_rate".into(), json!(bill.to_string())); b.insert("cost_rate".into(), json!(cost.to_string())); }
/// Every rule but the rates. What it returns is work whose rates have to be looked up: one by one here, all at once in a load.
pub async fn check(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<Option<rates::Work>> {
    if let Some(o) = old {
        if !b.keys().any(|k| changes(b, old, k)) { return Ok(None); }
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
    if !b.contains_key("date") && (old.is_none() || (from.is_some() && changes(b, old, "started_at"))) { let d: NaiveDate = sqlx::query_scalar("select person_date(coalesce($2, cur_user()), coalesce($1, now()))").bind(from.map(|f| f.with_timezone(&Utc))).bind(id(after(b, old, "user_id"))).fetch_one(&mut *tx.c).await?; b.insert("date".into(), json!(d)); }
    let (Some(user), Some(on)) = (id(after(b, old, "user_id")), date(after(b, old, "date"))) else { return field("date", "A person and a date are required") };
    if old.is_none() || changes(b, old, "user_id") || changes(b, old, "date") { memo::once(|| format!("open:{user}:{on}"), open_period(tx, user, on)).await?; }

    if changes(b, old, "item_id") && !changes(b, old, "project_id") && let Some(i) = b.get("item_id").and_then(id) {
        if let Some(p) = project_of(tx, i).await? { b.insert("project_id".into(), json!(p)); }
    }
    let project = id(after(b, old, "project_id"));
    let mut priced = old.is_none() || ["user_id", "project_id", "company_id", "work_type_id", "date"].iter().any(|k| changes(b, old, k));
    if let Some(p) = project && priced {
        b.insert("company_id".into(), json!(billing(tx, p).await?.0)); priced = true;
    }
    if let Some(ph) = id(after(b, old, "phase_id")) && (changes(b, old, "phase_id") || changes(b, old, "project_id")) {
        let ok: bool = memo::once(|| format!("phase:{ph}:{project:?}"), async { Ok(sqlx::query_scalar("select exists (select 1 from project_phases where id = $1 and project_id is not distinct from $2)").bind(ph).bind(project).fetch_one(&mut *tx.c).await?) }).await?;
        if !ok { if b.contains_key("phase_id") { return field("phase_id", "The phase belongs to another project"); } b.insert("phase_id".into(), Value::Null); }
    }
    if let Some(m) = b.get("minutes").and_then(Value::as_i64) && (old.is_none() || changes(b, old, "minutes")) && m > 0 {
        let p = rules::load(tx, user).await?.of(project); let m = p.rounded(m as i32); b.insert("minutes".into(), json!(m));
        if let Some(max) = p.max_day_minutes && !matches!(after(b, old, "status").as_str(), Some("planned")) {
            let rest: i64 = sqlx::query_scalar("select coalesce(sum(minutes), 0)::bigint from time_entries where user_id = $1 and date = $2 and deleted_at is null and status <> 'planned' and id is distinct from $3").bind(user).bind(on).bind(old.and_then(|o| id(&o["id"]))).fetch_one(&mut *tx.c).await?;
            let was = old.filter(|_| !changes(b, old, "date")).and_then(|o| o["minutes"].as_i64()).unwrap_or(0);
            if rest + m as i64 > max.into() && m as i64 > was { let h = keystead_core::timesheet::hours; return field("minutes", format!("That would make {} on {on}. The most for one day is {}.", h(rest + m as i64), h(max.into()))); }
        }
    }
    // Whoever changes an entry has dealt with the remark on it.
    if old.is_some_and(|o| !o["review_note"].is_null()) { b.insert("review_note".into(), Value::Null); }
    let work_type = id(after(b, old, "work_type_id"));
    if old.is_none() && !b.contains_key("billable") {
        b.insert("billable".into(), json!(billable(tx, project, work_type).await?.0));
    }
    Ok(priced.then(|| rates::Work { user: Some(user), role: None, project, company: id(after(b, old, "company_id")), work_type, on }))
}

/// The project a task's time goes to: the one its board belongs to.
pub async fn project_of(tx: &mut Tx, item: Uuid) -> Result<Option<Uuid>> { memo::once(|| format!("item-project:{item}"), async { Ok(sqlx::query_scalar("select p.id from items i join projects p on p.board_id = i.board_id and p.deleted_at is null where i.id = $1 order by p.created_at limit 1").bind(item).fetch_optional(&mut *tx.c).await?) }).await }
async fn billing(tx: &mut Tx, project: Uuid) -> Result<(Option<Uuid>, String)> { memo::once(|| format!("project-billing:{project}"), async { Ok(sqlx::query_as("select company_id, billing from projects where id = $1").bind(project).fetch_one(&mut *tx.c).await?) }).await }
/// Whether time on this counts as billable when nobody says so, and why. The project decides first, then the type of work.
pub async fn billable(tx: &mut Tx, project: Option<Uuid>, work_type: Option<Uuid>) -> Result<(bool, String)> {
    let kind = match project { Some(p) => billing(tx, p).await?.1, None => String::new() };
    if kind == "non_billable" { return Ok((false, "This project isn’t billed to anybody".into())); }
    let ty: Option<(String, bool)> = match work_type { Some(w) => memo::once(|| format!("work-type:{w}"), async { Ok(sqlx::query_as("select name, billable from work_types where id = $1").bind(w).fetch_optional(&mut *tx.c).await?) }).await?, None => None };
    if let Some((name, false)) = ty { return Ok((false, format!("{name} isn’t billed"))); }
    Ok((true, match kind.as_str() { "fixed" => "This project has an agreed price, and this counts towards it", "retainer" => "This counts against the client’s retainer", "" => "No project says otherwise", _ => "This project is billed by the hour" }.into()))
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
    let project: Option<Uuid> = sqlx::query_scalar("select project_id from time_entries where id = $1").bind(entry).fetch_one(&mut *tx.c).await?; let minutes = rules::load(tx, user).await?.of(project).rounded(minutes);
    system_update(tx, "time_entries", entry, json!({"running": false, "ended_at": Utc::now(), "minutes": minutes})).await?;
    suggest::past_midnight(tx, entry).await?;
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
#[derive(Deserialize)] struct WeekQ { user_id: Option<Uuid>, start: Option<NaiveDate>, /** `false` leaves out work without hours. */ #[serde(default = "yes")] open: bool, /** Every row, hidden ones too. */ #[serde(default)] all: bool }
fn yes() -> bool { true }
async fn week_h(ctx: Ctx, Query(q): Query<WeekQ>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Time, Access::Read)?;
    let user = whose(&tx, q.user_id)?;
    let o = org(&mut tx).await?;
    let set = rules::load(&mut tx, user).await?; let (start, end) = set.period(q.start.unwrap_or(o.today));
    let found: Vec<(Value, String, i64, Vec<Uuid>)> = sqlx::query_as("select jsonb_build_object(
            'item', case when i.id is not null then jsonb_build_object('id', i.id, 'name', case when board_access(i.board_id) <> 'none' then i.name end) end,
            'project', case when p.id is not null then jsonb_build_object('id', p.id, 'name', p.name) end, 'work_type', case when w.id is not null then jsonb_build_object('id', w.id, 'name', w.name) end),
            t.date::text, sum(t.minutes)::bigint, array_agg(t.id order by t.created_at)
        from time_entries t left join items i on i.id = t.item_id left join projects p on p.id = t.project_id left join work_types w on w.id = t.work_type_id
        where t.user_id = $1 and t.date between $2 and $3 and t.deleted_at is null and t.status <> 'planned'
        group by i.id, i.name, i.board_id, p.id, p.name, w.id, w.name, t.date order by p.name nulls last, i.name nulls last, w.name nulls last, i.id, p.id, w.id, t.date").bind(user).bind(start).bind(end).fetch_all(&mut *tx.c).await?;
    let (mut rows, mut totals): (Vec<Value>, Map<String, Value>) = Default::default();
    for (mut head, day, minutes, ids) in found {
        let sum = totals.get(&day).and_then(Value::as_i64).unwrap_or(0) + minutes; totals.insert(day.clone(), sum.into());
        let cell = json!({"minutes": minutes, "entry_ids": ids});
        match rows.last_mut() { Some(r) if ["item", "project", "work_type"].iter().all(|k| r[*k] == head[*k]) => r["days"][&day] = cell, _ => { head["days"] = json!({day: cell}); rows.push(head); } }
    }
    let open = if q.open { offers::add(&mut tx, user, (start, end), &set, q.all, &mut rows).await? } else { Value::Null };
    let sheet: Option<Uuid> = sqlx::query_scalar("select id from timesheets where user_id = $1 and week_start = $2 and deleted_at is null").bind(user).bind(start).fetch_optional(&mut *tx.c).await?;
    let sheet = match sheet { Some(s) => super::timesheets::sheet(&mut tx, s).await?, None => Value::Null };
    let c = checks::check(&mut tx, user, start, end).await?;
    let days: Vec<Value> = checks::days(&mut tx, user, start, end).await?.into_iter().map(|d| json!({"date": d.date, "contract": d.contract, "expected": d.expected, "holiday": d.holiday, "off": d.off, "blocked": d.blocked})).collect();
    let waiting = if user == ctx.user { let f = suggest::suggestions(&mut tx, user, start, end).await?; suggest::named(&mut tx, &f).await? } else { vec![] };
    let target = super::utilisation::of(&mut tx, user, start, end).await?;
    Ok(Json(json!({"target": target, "user_id": user, "start": start, "end": end, "rows": rows, "open": open, "totals": totals, "timesheet": sheet, "locked_until": o.locked_until, "days": days, "minutes": c.minutes, "expected_minutes": c.expected, "issues": c.open, "suggestions": waiting, "policy": set.own})))
}
