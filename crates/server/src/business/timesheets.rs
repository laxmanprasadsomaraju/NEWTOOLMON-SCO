//! Submitting and approving time, a week or a month at a time.
use super::{actions::Maybe, checks, rules, time::whose, util::*};
use crate::{ctx::{App, Ctx, Tx}, crud, error::{Error, Result, field, not_found}, platform::notify::{How, Notice, send}};
use axum::{Json, Router, extract::{Path, Query}, routing::{get, post}};
use chrono::{NaiveDate, Utc};
use keystead_core::{caps::{Access, Module}, timesheet::Approver};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new().route("/timesheets/submit", post(submit_h)).route("/timesheets/approve", post(approve_many)).route("/timesheets/overview", get(overview_h)).route("/timesheets/nudge", post(nudge_h))
        .route("/timesheets/{id}/approve", post(approve_h)).route("/timesheets/{id}/reject", post(reject_h)).route("/timesheets/{id}/review", get(review_h))
}

pub async fn before_write(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    if let Some(o) = old && (changes(b, old, "week_start") || changes(b, old, "user_id")) && o["status"] != "open" { return Err(Error::Conflict("Only open timesheets can move to another week or person".into())); }
    if let Some(d) = b.get("week_start").and_then(date) { let (a, z, _) = rules::period(tx, d).await?; b.insert("week_start".into(), json!(a)); b.insert("period_end".into(), json!(z)); }
    Ok(())
}
pub fn before_delete(old: &Value) -> Result<()> { if old["status"] == "approved" { Err(Error::Conflict("An approved timesheet has to be sent back before it can be deleted".into())) } else { Ok(()) } }

const SHEET: &str = "to_jsonb(s) - 'org_id' - 'custom' - 'deleted_at' || jsonb_build_object('steps', (select coalesce(jsonb_agg(jsonb_build_object('step', x.step, 'project_id', x.project_id, 'project_name', p.name, 'reviewer_id', x.reviewer_id, 'reviewer_name', u.name, 'status', x.status, 'decided_by', x.decided_by, 'decided_at', x.decided_at) order by x.step, p.name), '[]') from timesheet_steps x left join projects p on p.id = x.project_id left join users u on u.id = x.reviewer_id where x.timesheet_id = s.id))";
pub async fn sheet(tx: &mut Tx, id: Uuid) -> Result<Value> { sqlx::query_scalar(&format!("select {SHEET} from timesheets s where id = $1 and deleted_at is null")).bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("timesheet")) }

#[derive(Deserialize)] struct Submit { week_start: NaiveDate, user_id: Option<Uuid>, /** For whoever approves it, about what stays open. */ reason: Option<String>, #[serde(default)] reasons: Map<String, Value> }
/// Hands the period over. What doesn't add up either stops it or goes along with the reason, as the rules say.
async fn submit_h(ctx: Ctx, Json(b): Json<Submit>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Time, Access::Write)?;
    let user = whose(&tx, b.user_id)?;
    if user != ctx.user && !tx.who.manages() { return Err(Error::Forbidden("You can only submit your own time".into())); }
    if !crud::check_ref(&mut tx, "users", user).await? { return field("user_id", "That person isn't in this organisation"); }
    let set = rules::load(&mut tx, user).await?; let (from, to) = set.period(b.week_start);
    let other: Option<(NaiveDate, String)> = sqlx::query_as("select week_start, status from timesheets where user_id = $1 and deleted_at is null and week_start <> $2 and week_start <= $3 and period_end >= $2 and status in ('submitted','approved') limit 1").bind(user).bind(from).bind(to).fetch_optional(&mut *tx.c).await?;
    if let Some((d, s)) = other { return Err(Error::Conflict(format!("Part of this time is already on the sheet from {d}, which is {s}"))); }
    let id: Uuid = sqlx::query_scalar("insert into timesheets (user_id, week_start, period_end) values ($1, $2, $3) on conflict (org_id, user_id, week_start) where deleted_at is null do update set updated_at = now(), period_end = excluded.period_end returning id").bind(user).bind(from).bind(to).fetch_one(&mut *tx.c).await?;
    let status: String = sqlx::query_scalar("select status from timesheets where id = $1 for update").bind(id).fetch_one(&mut *tx.c).await?;
    if status == "approved" { return Err(Error::Conflict("That week is already approved".into())); }
    timer_stopped(&mut tx, user, from, to).await?;
    let mut c = checks::check(&mut tx, user, from, to).await?;
    if c.blocking() > 0 { return Err(Error::Unsettled(json!(c.open))); }
    for i in &mut c.open { let why = b.reasons.get(i["key"].as_str().unwrap_or_default()).and_then(Value::as_str).or(b.reason.as_deref()).map(str::trim).filter(|r| !r.is_empty()); i["reason"] = json!(why); }
    let issues: Vec<Value> = c.open.into_iter().chain(c.settled).map(|mut i| { if let Some(m) = i.as_object_mut() { m.shift_remove("options"); } i }).collect();
    system_update(&mut tx, "timesheets", id, json!({"status": "submitted", "submitted_at": Utc::now(), "reviewed_by": null, "reviewed_at": null})).await?;
    sqlx::query("update timesheets set issues = $2, reason = $3 where id = $1").bind(id).bind(hide(&mut tx, user, issues).await?).bind(b.reason).execute(&mut *tx.c).await?;
    if steps(&mut tx, id, user, from, to, &set).await? { finish(&mut tx, id, user, from, to, "approved", None).await?; }
    else { tell_reviewers(&mut tx, id, user, from).await?; }
    let v = sheet(&mut tx, id).await?; tx.commit().await?; Ok(Json(v))
}
/// Titles of private events stay with the person, also in what the approver reads.
async fn hide(tx: &mut Tx, user: Uuid, mut issues: Vec<Value>) -> Result<Value> {
    let (Some(a), Some(z)) = (issues.iter().filter_map(|i| date(&i["date"])).min(), issues.iter().filter_map(|i| date(&i["date"])).max()) else { return Ok(json!([])) };
    let private: BTreeSet<String> = super::suggest::meetings(tx, user, a, z).await?.into_iter().filter(|m| m.private).map(|m| m.origin).collect();
    for i in issues.iter_mut().filter(|i| i["kind"] == "meetings") {
        let mut any = false; for x in i["about"].as_array_mut().into_iter().flatten() { if x["origin"].as_str().is_some_and(|o| private.contains(o)) { x["title"] = json!("Private event"); any = true; } }
        if any { let t: Vec<String> = i["about"].as_array().into_iter().flatten().map(|x| format!("“{}”", x["title"].as_str().unwrap_or_default())).collect(); i["message"] = json!(format!("Accepted {} for the same time", t.join(" and "))); }
    }
    Ok(json!(issues))
}
/// Writes down who has to agree. True when nobody has to.
async fn steps(tx: &mut Tx, id: Uuid, user: Uuid, from: NaiveDate, to: NaiveDate, set: &rules::Set) -> Result<bool> {
    sqlx::query("delete from timesheet_steps where timesheet_id = $1").bind(id).execute(&mut *tx.c).await?;
    let projects: Vec<(Uuid, Option<Uuid>)> = sqlx::query_as("select distinct p.id, p.manager_id from time_entries t join projects p on p.id = t.project_id where t.user_id = $1 and t.date between $2 and $3 and t.deleted_at is null and t.status <> 'planned'").bind(user).bind(from).bind(to).fetch_all(&mut *tx.c).await?;
    let mut manager = matches!(set.own.approver, Approver::Manager | Approver::Both); let (mut asked, mut wanted) = (0, matches!(set.own.approver, Approver::ProjectManager));
    for (p, boss) in projects {
        let how = set.of(Some(p)).approver; manager |= matches!(how, Approver::Manager | Approver::Both);
        if !matches!(how, Approver::ProjectManager | Approver::Both) { continue; } wanted = true;
        if let Some(boss) = boss.filter(|b| *b != user) { asked += 1; sqlx::query("insert into timesheet_steps (timesheet_id, step, project_id, reviewer_id) values ($1, 1, $2, $3)").bind(id).bind(p).bind(boss).execute(&mut *tx.c).await?; }
    }
    // Time without a project, or on one nobody runs, still needs somebody.
    if wanted && asked == 0 { manager = true; }
    if manager && asked > 0 { sqlx::query("insert into timesheet_steps (timesheet_id, step, reviewer_id) values ($1, 2, (select manager_id from people_profiles where user_id = $2 and deleted_at is null))").bind(id).bind(user).execute(&mut *tx.c).await?; }
    Ok(!manager && asked == 0)
}
/// Whoever is next: the people of the current step, or else the person's manager, or else all managers.
async fn tell_reviewers(tx: &mut Tx, id: Uuid, user: Uuid, from: NaiveDate) -> Result<()> {
    let who: String = sqlx::query_scalar("select name from users where id = $1").bind(user).fetch_one(&mut *tx.c).await?;
    let open: Vec<Option<Uuid>> = sqlx::query_scalar("select distinct reviewer_id from timesheet_steps where timesheet_id = $1 and status = 'pending' and step = (select min(step) from timesheet_steps where timesheet_id = $1 and status = 'pending')").bind(id).fetch_all(&mut *tx.c).await?;
    let mut to: Vec<Uuid> = open.iter().flatten().copied().collect();
    if to.is_empty() { to = sqlx::query_scalar("select coalesce(p.manager_id, m.user_id) from memberships m left join people_profiles p on p.user_id = $1 and p.deleted_at is null where m.org_id = cur_org() and m.active and m.role in ('owner','admin','manager') group by 1").bind(user).fetch_all(&mut *tx.c).await?; }
    let what = if long(tx, id).await? { "month from" } else { "week of" };
    for r in to { notify(tx, r, "timesheet", &format!("{who} submitted the {what} {from}"), None, ("timesheet", id), "/time?tab=approvals").await?; }
    Ok(())
}
async fn long(tx: &mut Tx, id: Uuid) -> Result<bool> { Ok(sqlx::query_scalar("select period_end - week_start > 7 from timesheets where id = $1").bind(id).fetch_one(&mut *tx.c).await?) }
async fn timer_stopped(tx: &mut Tx, user: Uuid, from: NaiveDate, to: NaiveDate) -> Result<()> {
    let running: bool = sqlx::query_scalar("select exists (select 1 from time_entries where user_id = $1 and running and deleted_at is null and date between $2 and $3)").bind(user).bind(from).bind(to).fetch_one(&mut *tx.c).await?;
    if running { Err(Error::Conflict("A timer is still running in that week. Stop it first.".into())) } else { Ok(()) }
}

#[derive(Clone, Deserialize)] struct Remark { entry_id: Uuid, note: String }
#[derive(Default, Clone, Deserialize)] #[serde(default)] struct Note { note: Option<String>, /** About single entries, when sending back. */ comments: Vec<Remark> }
async fn approve_h(ctx: Ctx, Path(id): Path<Uuid>, Maybe(n): Maybe<Note>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; review(&mut tx, id, "approved", &n).await?; let v = sheet(&mut tx, id).await?; tx.commit().await?; Ok(Json(v)) }
async fn reject_h(ctx: Ctx, Path(id): Path<Uuid>, Maybe(n): Maybe<Note>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; review(&mut tx, id, "rejected", &n).await?; let v = sheet(&mut tx, id).await?; tx.commit().await?; Ok(Json(v)) }
#[derive(Deserialize)] struct Many { ids: Vec<Uuid>, note: Option<String> }
/// Each sheet on its own, so one that can't be approved doesn't hold up the rest.
async fn approve_many(ctx: Ctx, Json(b): Json<Many>) -> Result<Json<Value>> {
    if b.ids.is_empty() || b.ids.len() > 200 { return field("ids", "Choose 1 to 200 timesheets"); }
    let (mut done, mut failed) = (vec![], vec![]); let n = Note { note: b.note, comments: vec![] };
    for id in b.ids { let r = async { let mut tx = ctx.tx().await?; review(&mut tx, id, "approved", &n).await?; tx.commit().await }.await; match r { Ok(()) => done.push(id), Err(e) if e.parts().0.is_server_error() => return Err(e), Err(e) => failed.push(json!({"id": id, "message": e.parts().2})) } }
    Ok(Json(json!({"approved": done, "failed": failed})))
}
struct Mine { user: Uuid, from: NaiveDate, to: NaiveDate, status: String, /** Rows of the current step this person decides. */ steps: Vec<Uuid>, stepped: bool, whole: bool }
/// What the caller has to do with a sheet; refused when nothing.
async fn mine(tx: &mut Tx, id: Uuid) -> Result<Mine> {
    let me = tx.who.uid()?;
    let (user, from, to, status): (Uuid, NaiveDate, NaiveDate, String) = sqlx::query_as("select user_id, week_start, period_end, status from timesheets where id = $1 and deleted_at is null for update").bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("timesheet"))?;
    let boss = matches!(tx.who.role.as_str(), "owner" | "admin");
    let all: Vec<(Uuid, Option<Uuid>, Option<Uuid>, bool)> = sqlx::query_as("select id, project_id, reviewer_id, status = 'pending' and step = (select min(step) from timesheet_steps where timesheet_id = $1 and status = 'pending') is true from timesheet_steps where timesheet_id = $1").bind(id).fetch_all(&mut *tx.c).await?;
    let named = all.iter().any(|s| s.2 == Some(me));
    if !tx.who.manages() && !named { return Err(if user == me { Error::Forbidden("Only managers can review timesheets".into()) } else { not_found("timesheet") }); }
    let steps = all.iter().filter(|s| s.3 && (boss || s.2 == Some(me) || s.1.is_none() && tx.who.manages())).map(|s| s.0).collect();
    Ok(Mine { user, from, to, status, steps, stepped: !all.is_empty(), whole: tx.who.manages() })
}
/// Approving locks the entries once everybody has agreed. Sending back unlocks them, including after an earlier approval.
async fn review(tx: &mut Tx, id: Uuid, to: &str, n: &Note) -> Result<()> {
    let m = mine(tx, id).await?; let me = tx.who.uid()?;
    if !matches!((m.status.as_str(), to), ("submitted", _) | ("approved", "rejected")) { return Err(Error::Conflict(format!("This timesheet is {}", m.status))); }
    if to == "approved" {
        if m.user == me && !matches!(tx.who.role.as_str(), "owner" | "admin") { return Err(Error::Forbidden("Somebody else has to approve your own time".into())); }
        timer_stopped(tx, m.user, m.from, m.to).await?;
        if m.stepped {
            if m.steps.is_empty() { return Err(Error::Conflict("Somebody else has to approve this first".into())); }
            sqlx::query("update timesheet_steps set status = 'approved', decided_by = $2, decided_at = now() where id = any($1)").bind(&m.steps).bind(me).execute(&mut *tx.c).await?;
            let (left, next): (i64, bool) = sqlx::query_as("select count(*), coalesce(min(step), 0) = 2 from timesheet_steps where timesheet_id = $1 and status = 'pending'").bind(id).fetch_one(&mut *tx.c).await?;
            if left > 0 { if next { tell_reviewers(tx, id, m.user, m.from).await?; } return Ok(()); }
        }
    } else {
        for r in &n.comments {
            let own: bool = sqlx::query_scalar("select exists (select 1 from time_entries where id = $1 and user_id = $2 and date between $3 and $4 and deleted_at is null)").bind(r.entry_id).bind(m.user).bind(m.from).bind(m.to).fetch_one(&mut *tx.c).await?;
            if !own { return field("comments", "One of these entries isn't on this timesheet"); }
        }
    }
    finish(tx, id, m.user, m.from, m.to, to, Some(n)).await
}
async fn finish(tx: &mut Tx, id: Uuid, user: Uuid, from: NaiveDate, until: NaiveDate, to: &str, n: Option<&Note>) -> Result<()> {
    let (was, now) = if to == "approved" { ("confirmed", "approved") } else { ("approved", "confirmed") };
    sqlx::query("update time_entries set status = $5, review_note = null where user_id = $1 and date between $2 and $3 and status = $4 and deleted_at is null").bind(user).bind(from).bind(until).bind(was).bind(now).execute(&mut *tx.c).await?;
    if to == "rejected" { sqlx::query("delete from timesheet_steps where timesheet_id = $1").bind(id).execute(&mut *tx.c).await?; }
    for r in n.iter().flat_map(|n| &n.comments) { sqlx::query("update time_entries set review_note = nullif(trim($2), '') where id = $1").bind(r.entry_id).bind(&r.note).execute(&mut *tx.c).await?; }
    let note = n.and_then(|n| n.note.as_deref()).or_else(|| n.and_then(|n| n.comments.first()).map(|r| r.note.as_str()));
    let mut set = json!({"status": to, "reviewed_by": n.and(tx.who.user), "reviewed_at": Utc::now()}); if let Some(t) = n.and_then(|n| n.note.as_ref()) { set["note"] = json!(t); }
    system_update(tx, "timesheets", id, set).await?; let what = if long(tx, id).await? { "month from" } else { "week of" };
    notify(tx, user, "timesheet", &format!("Your {what} {from} was {}", if to == "approved" { "approved" } else { "sent back" }), note, ("timesheet", id), &format!("/time?start={from}")).await
}
/// A sheet as its approver reads it: every entry they may see, the conflicts and what the person said about them.
async fn review_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let m = mine(&mut tx, id).await?; let mut v = sheet(&mut tx, id).await?;
    let entries: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', t.id, 'date', t.date, 'started_at', t.started_at, 'ended_at', t.ended_at, 'minutes', t.minutes, 'billable', t.billable, 'note', t.note, 'status', t.status, 'review_note', t.review_note, 'project_id', t.project_id, 'project_name', p.name, 'item_name', case when board_access(i.board_id) <> 'none' then i.name end, 'work_type_name', w.name, 'from_calendar', t.origin is not null)
        from time_entries t left join projects p on p.id = t.project_id left join items i on i.id = t.item_id left join work_types w on w.id = t.work_type_id where t.user_id = $1 and t.date between $2 and $3 and t.deleted_at is null and t.status <> 'planned' and ($4 or t.project_id in (select project_id from timesheet_steps where timesheet_id = $5 and reviewer_id = cur_user())) order by t.date, t.started_at nulls last, t.created_at").bind(m.user).bind(m.from).bind(m.to).bind(m.whole).bind(id).fetch_all(&mut *tx.c).await?;
    if !m.whole { let ids: BTreeSet<&str> = entries.iter().filter_map(|e| e["id"].as_str()).collect(); if let Some(l) = v["issues"].as_array_mut() { l.retain(|i| i["about"].as_array().is_some_and(|a| a.iter().any(|x| x["entry_id"].as_str().is_some_and(|e| ids.contains(e))))); } }
    let days: Vec<Value> = checks::days(&mut tx, m.user, m.from, m.to).await?.into_iter().map(|d| json!({"date": d.date, "contract": d.contract, "expected": d.expected, "holiday": d.holiday, "off": d.off, "blocked": d.blocked})).collect();
    v["user_name"] = sqlx::query_scalar("select to_jsonb(name) from users where id = $1").bind(m.user).fetch_one(&mut *tx.c).await?;
    v["can_approve"] = json!(m.status == "submitted" && (m.user != ctx.user || matches!(tx.who.role.as_str(), "owner" | "admin")) && (!m.stepped || !m.steps.is_empty())); v["entries"] = json!(entries); v["days"] = json!(days);
    Ok(Json(v))
}

// ───────────── who has submitted ─────────────
#[derive(Deserialize)] struct OverQ { start: Option<NaiveDate>, team_id: Option<Uuid> }
/// Everybody's sheet for one period: how much is logged, what is missing, what waits for whom.
async fn overview_h(ctx: Ctx, Query(q): Query<OverQ>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Time, Access::Read)?; let today = org(&mut tx).await?.today; let (from, to, period) = rules::period(&mut tx, q.start.unwrap_or(today)).await?;
    let rows: Vec<Value> = sqlx::query_scalar(&format!("with d as (select user_id, sum(capacity) hours, sum(capacity) filter (where day <= org_today()) due from people_days($1, $2) group by 1),
        t as (select user_id, sum(minutes) m, sum(minutes) filter (where billable) b from time_entries where date between $1 and $2 and deleted_at is null and status <> 'planned' group by 1)
        select jsonb_build_object('user_id', u.id, 'name', u.name, 'color', u.color, 'avatar_url', u.avatar_url, 'expected_minutes', round(d.hours * 60)::int, 'due_minutes', round(coalesce(d.due, 0) * 60)::int, 'minutes', coalesce(t.m, 0), 'billable_minutes', coalesce(t.b, 0), 'status', coalesce(s.status, 'missing'),
          'timesheet', case when s.id is not null then {SHEET} end, 'last_reminded_at', (select max(n.last_at) from timesheet_nudges n where n.user_id = u.id and n.period_start = $1))
        from d join users u on u.id = d.user_id left join t on t.user_id = u.id left join timesheets s on s.user_id = u.id and s.week_start = $1 and s.deleted_at is null
        where ($3 or u.id = cur_user() or exists (select 1 from timesheet_steps x where x.timesheet_id = s.id and x.reviewer_id = cur_user())) and (d.hours > 0 or t.m > 0 or s.id is not null) and ($4::uuid is null or u.id in (select user_id from team_members where team_id = $4)) order by u.name, u.id")).bind(from).bind(to).bind(tx.who.manages()).bind(q.team_id).fetch_all(&mut *tx.c).await?;
    let boss = matches!(tx.who.role.as_str(), "owner" | "admin"); let me = json!(ctx.user); let mut n = Map::new();
    let data: Vec<Value> = rows.into_iter().map(|mut r| {
        let s = r["timesheet"].take(); let steps = s["steps"].as_array().cloned().unwrap_or_default(); let now = steps.iter().filter(|x| x["status"] == "pending").filter_map(|x| x["step"].as_i64()).min();
        let waits: Vec<&Value> = steps.iter().filter(|x| x["status"] == "pending" && x["step"].as_i64() == now).collect();
        r["can_approve"] = json!(r["status"] == "submitted" && (r["user_id"] != me || boss) && if steps.is_empty() { tx.who.manages() } else { boss || waits.iter().any(|x| x["reviewer_id"] == me || x["project_id"].is_null() && tx.who.manages()) });
        r["waiting_for"] = json!(waits.iter().filter_map(|x| x["reviewer_name"].as_str()).collect::<BTreeSet<_>>()); r["issues"] = json!(s["issues"].as_array().map_or(0, Vec::len)); r["timesheet_id"] = s["id"].clone(); r["submitted_at"] = s["submitted_at"].clone(); r["reason"] = s["reason"].clone();
        if let Some(m) = r.as_object_mut() { m.shift_remove("timesheet"); } let k = r["status"].as_str().unwrap_or("missing").to_string(); let c = n.get(&k).and_then(Value::as_i64).unwrap_or(0) + 1; n.insert(k, c.into()); r
    }).collect();
    Ok(Json(json!({"start": from, "end": to, "period": period, "counts": n, "data": data})))
}

#[derive(Deserialize)] struct Nudge { start: Option<NaiveDate>, #[serde(default)] user_ids: Vec<Uuid>, team_id: Option<Uuid>, message: Option<String> }
/// Asks people for their time right now: those named, or everybody whose sheet isn't in. Nobody more than once an hour.
async fn nudge_h(ctx: Ctx, Json(b): Json<Nudge>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; if !tx.who.manages() { return Err(Error::Forbidden("Only managers can remind people".into())); }
    let today = org(&mut tx).await?.today; let (from, to, _) = rules::period(&mut tx, b.start.unwrap_or(today)).await?;
    let who: Vec<Uuid> = sqlx::query_scalar("insert into timesheet_nudges (user_id, period_start, sent, last_at) select d.user_id, $1, 1, now() from (select user_id, sum(capacity) h from people_days($1, $2) group by 1) d join memberships m on m.org_id = cur_org() and m.user_id = d.user_id and m.active
        where (case when cardinality($3::uuid[]) > 0 then d.user_id = any($3) else d.h > 0 end) and d.user_id is distinct from cur_user() and ($4::uuid is null or d.user_id in (select user_id from team_members where team_id = $4)) and not exists (select 1 from timesheets s where s.user_id = d.user_id and s.week_start = $1 and s.status in ('submitted','approved') and s.deleted_at is null)
        on conflict (reminder_id, user_id, period_start) do update set sent = timesheet_nudges.sent + 1, last_at = now() where timesheet_nudges.last_at < now() - interval '1 hour' returning user_id").bind(from).bind(to).bind(&b.user_ids).bind(b.team_id).fetch_all(&mut *tx.c).await?;
    for u in &who { ask(&mut tx, *u, from, to, b.message.as_deref(), true, true).await?; }
    tx.commit().await?; Ok(Json(json!({"start": from, "reminded": who})))
}
/// The reminder itself says what is missing and leads straight there.
pub async fn ask(tx: &mut Tx, user: Uuid, from: NaiveDate, to: NaiveDate, message: Option<&str>, inbox: bool, email: bool) -> Result<()> {
    let (have, want): (i64, i64) = sqlx::query_as("select coalesce((select sum(minutes) from time_entries where user_id = $1 and date between $2 and $3 and deleted_at is null and status <> 'planned'), 0)::bigint, coalesce((select round(sum(capacity) * 60) from people_days($2, least($3, org_today())) where user_id = $1), 0)::bigint").bind(user).bind(from).bind(to).fetch_one(&mut *tx.c).await?;
    let h = keystead_core::timesheet::hours; let (a, z) = (from.format("%-d %B"), to.format("%-d %B")); let title = format!("Your time from {a} to {z} isn't submitted yet");
    let left = if want > have { format!("{} of {} logged.", h(have), h(want)) } else { "Everything is logged. It only needs to be submitted.".into() }; let body = message.map(str::trim).filter(|m| !m.is_empty()).map_or(left.clone(), |m| format!("{m} {left}"));
    send(tx, &[user], Notice { kind: "timesheet", title: &title, body: Some(&body), object_type: "user", object_id: user }, How { at: Some(&format!("/time?start={from}")), inbox, email, ..Default::default() }).await.map(|_| ())
}
