//! Who is under way, one way in full, and changes to it as a whole.
use super::{days::calendar, *};
use crate::{ctx::Ctx, error::field};
use axum::{Json, Router, extract::{Path, Query}, routing::{get, post}};
use chrono::Days;
use serde::Deserialize;

pub(super) fn routes() -> Router<App> {
    Router::new().route("/onboarding/journeys", get(list)).route("/onboarding/mine", get(mine)).route("/onboarding/journeys/{id}", get(one).patch(change)).route("/onboarding/journeys/{id}/end", post(end)).route("/onboarding/journeys/{id}/reopen", post(reopen)).route("/onboarding/journeys/{id}/steps", post(add))
}

/// What a list shows: how far, how late, what is next and whom it waits for.
pub(super) async fn short(tx: &mut Tx, j: &Journey, p: Part) -> Result<Value> { Ok(many(tx, vec![(j.clone(), p)]).await?.remove(0)) }
async fn many(tx: &mut Tx, l: Vec<(Journey, Part)>) -> Result<Vec<Value>> {
    let ids: Vec<Uuid> = l.iter().map(|x| x.0.id).collect(); let today = org(tx).await?.today;
    type Next = (Uuid, Uuid, String, String, String, Option<NaiveDate>, Vec<Uuid>, Option<Uuid>);
    let next: Vec<Next> = as_server!(tx, tx, Ok(sqlx::query_as("select distinct on (journey_id) journey_id, id, title, phase, status, due_on, owner_ids, approver_id from onboarding_steps where journey_id = any($1) and deleted_at is null and status in ('open','check') and required order by journey_id, due_on nulls last, phase_position, position, id").bind(&ids).fetch_all(&mut *tx.c).await?))?;
    let next: HashMap<Uuid, Next> = next.into_iter().map(|n| (n.0, n)).collect(); let plans: Vec<(Uuid, String, i32)> = as_server!(tx, tx, Ok(sqlx::query_as("select id, name, version from onboarding_plans where id = any($1)").bind(l.iter().flat_map(|x| x.0.plan_ids.clone()).collect::<Vec<_>>()).fetch_all(&mut *tx.c).await?))?; let plans: HashMap<Uuid, (String, i32)> = plans.into_iter().map(|p| (p.0, (p.1, p.2))).collect();
    let roles: HashMap<Uuid, String> = sqlx::query_as("select id, name from job_roles where id = any($1) union all select id, name from job_levels where id = any($2)").bind(l.iter().filter_map(|x| x.0.job_role_id).collect::<Vec<_>>()).bind(l.iter().filter_map(|x| x.0.job_level_id).collect::<Vec<_>>()).fetch_all(&mut *tx.c).await?.into_iter().collect();
    let f = faces(tx, l.iter().flat_map(|(j, _)| [j.user_id, j.buddy_id, j.manager_id]).flatten().chain(next.values().flat_map(|n| n.6.iter().copied().chain(n.7)))).await?; let gaps = gaps(tx, &l.iter().map(|x| &x.0).collect::<Vec<_>>()).await?;
    Ok(l.iter().map(|(j, p)| {
        let n = next.get(&j.id); let quiet = j.last_step_on.unwrap_or(j.start_date); let stuck = j.status == "active" && j.late_count > 0 && (today - quiet).num_days() >= 7 && today > j.start_date;
        let waits: Vec<&Value> = n.map(|n| if n.4 == "check" { n.7.iter().filter_map(|u| f.get(u)).collect() } else { n.6.iter().filter_map(|u| f.get(u)).collect() }).unwrap_or_default();
        json!({"id": j.id, "user": j.user_id.and_then(|u| f.get(&u)), "name": j.name, "email": j.email, "purpose": j.purpose, "status": j.status, "start_date": j.start_date, "day": (today - j.start_date).num_days(), "finished_on": j.finished_on, "ended_on": j.ended_on, "days": j.days, "on_time": j.on_time, "why": j.why, "note": j.note,
            "plans": j.plan_ids.iter().map(|i| { let v = &j.versions[i.to_string()]; let (name, now) = plans.get(i).cloned().unwrap_or(("A deleted plan".into(), 0)); json!({"id": i, "name": name, "version": v, "newer": j.live() && v.as_i64().is_some_and(|v| i64::from(now) > v)}) }).collect::<Vec<_>>(), "role": j.job_role_id.and_then(|r| roles.get(&r)), "level": j.job_level_id.and_then(|r| roles.get(&r)),
            "buddy": j.buddy_id.and_then(|u| f.get(&u)), "manager": j.manager_id.and_then(|u| f.get(&u)), "steps_total": j.steps_total, "steps_done": j.steps_done, "late": j.late_count, "stuck": stuck, "last_step_on": j.last_step_on, "gaps": gaps.get(&j.id).cloned().unwrap_or_default(),
            "next": if p.whole() { n.map(|n| json!({"id": n.1, "title": n.2, "phase": n.3, "waits_for_yes": n.4 == "check", "due_on": n.5, "late": n.5.is_some_and(|d| d < today), "people": waits})) } else { None }, "can": {"lead": p.leads(), "answers": p.answers()}, "created_at": j.created_at})
    }).collect())
}
/// Places nobody fills: no buddy or manager where one is needed, or one who left or is away.
async fn gaps(tx: &mut Tx, l: &[&Journey]) -> Result<HashMap<Uuid, Vec<Value>>> {
    let mut out: HashMap<Uuid, Vec<Value>> = HashMap::new(); let ids: Vec<Uuid> = l.iter().filter(|j| j.live()).map(|j| j.id).collect(); if ids.is_empty() { return Ok(out); } let today = org(tx).await?.today;
    type G = (Uuid, String, Option<Uuid>, Option<String>, Option<bool>, Option<NaiveDate>);
    let rows: Vec<G> = as_server!(tx, tx, Ok(sqlx::query_as("with p as (select j.id, x.kind, x.who from onboarding_journeys j cross join lateral (values ('buddy', j.buddy_id), ('manager', j.manager_id)) x(kind, who) where j.id = any($1) and exists (select 1 from onboarding_steps s where s.journey_id = j.id and s.deleted_at is null and s.status in ('open','check') and (s.who = x.kind or s.approver = x.kind)))
        select p.id, p.kind, p.who, u.name, m.active, (select max(t.end_date) from time_off t where t.user_id = p.who and t.status = 'approved' and t.deleted_at is null and $2 between t.start_date and t.end_date) from p left join users u on u.id = p.who left join memberships m on m.user_id = p.who and m.org_id = cur_org()").bind(&ids).bind(today).fetch_all(&mut *tx.c).await?))?;
    for (j, kind, who, name, active, away) in rows { let name = name.unwrap_or_default(); let v = match (who, active, away) { (None, ..) => json!({"kind": kind, "what": "nobody", "text": format!("There is no {kind} yet")}), (_, a, _) if a != Some(true) => json!({"kind": kind, "what": "left", "text": format!("{name} is no longer here")}), (_, _, Some(d)) if d > today + Days::new(1) => json!({"kind": kind, "what": "away", "until": d, "text": format!("{name} is away until {}", d.format("%-d %B"))}), _ => continue }; out.entry(j).or_default().push(v); }
    let none: Vec<(Uuid, i64)> = as_server!(tx, tx, Ok(sqlx::query_as("select journey_id, count(*) from onboarding_steps where journey_id = any($1) and deleted_at is null and status = 'open' and who in ('person','role','team') and not exists (select 1 from memberships m where m.org_id = cur_org() and m.active and m.user_id = any(owner_ids)) group by 1").bind(&ids).fetch_all(&mut *tx.c).await?))?;
    for (j, n) in none { out.entry(j).or_default().push(json!({"kind": "steps", "what": "nobody", "text": if n == 1 { "One step has nobody who does it".to_string() } else { format!("{n} steps have nobody who does them") }})); } Ok(out)
}

#[derive(Default, Deserialize)] #[serde(default, deny_unknown_fields)] struct L { /** open (default), waiting, active, paused, done, ended or all */ status: Option<String>, user_id: Option<Uuid>, plan_id: Option<Uuid>, purpose: Option<String>, limit: Option<i64> }
async fn list(ctx: Ctx, Query(q): Query<L>) -> Result<Json<Value>> {
    let st = q.status.as_deref().unwrap_or("open"); if !["open", "all", "waiting", "active", "paused", "done", "ended"].contains(&st) { return field("status", "Use open, waiting, active, paused, done, ended or all"); }
    let mut tx = ctx.tx().await?; let l: Vec<Journey> = sqlx::query_as("select * from onboarding_journeys j where deleted_at is null and ($1 = 'all' or status = $1 or $1 = 'open' and status in ('waiting','active','paused')) and ($2::uuid is null or user_id = $2) and ($3::uuid is null or $3 = any(plan_ids)) and ($4::text is null or purpose = $4) order by status in ('done','ended'), start_date desc, lower(name), id limit $5").bind(st).bind(q.user_id).bind(q.plan_id).bind(q.purpose).bind(q.limit.unwrap_or(200).clamp(1, 500)).fetch_all(&mut *tx.c).await?;
    let mut keep = vec![]; for j in l { let p = part(&mut tx, &j).await?; if p.whole() { keep.push((j, p)); } } let data = many(&mut tx, keep).await?; Ok(Json(json!({"total": data.len(), "data": data})))
}
/// What the caller has to do: their own way, steps for others, and what waits for their yes.
async fn mine(ctx: Ctx) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let me = tx.who.uid()?; let today = org(&mut tx).await?.today; let l: Vec<Journey> = sqlx::query_as("select * from onboarding_journeys where user_id = $1 and deleted_at is null and (status in ('active','paused') or status = 'done' and (finished_on >= $2 or exists (select 1 from onboarding_steps s where s.journey_id = onboarding_journeys.id and s.asked_again_at is not null and s.status = 'open'))) order by start_date").bind(me).bind(today - Days::new(7)).fetch_all(&mut *tx.c).await?;
    let mut own = vec![]; for j in l { let p = part(&mut tx, &j).await?; own.push((j, p)); } let own = many(&mut tx, own).await?;
    type S = (Uuid, Uuid, String, String, String, Option<NaiveDate>, String, Option<Uuid>, bool, String, i32, Option<NaiveDate>, String);
    let l: Vec<S> = as_server!(&mut tx, tx, Ok(sqlx::query_as("select s.id, s.journey_id, s.title, s.kind, s.phase, s.due_on, s.status, j.user_id, s.required, j.name, s.minutes, j.start_date, j.purpose from onboarding_steps s join onboarding_journeys j on j.id = s.journey_id where s.deleted_at is null and j.deleted_at is null and (j.status in ('active','waiting') or j.status = 'done' and s.asked_again_at is not null)
        and (s.status = 'open' and $1 = any(s.owner_ids) or s.status = 'check' and s.approver_id = $1) order by s.due_on nulls last, s.phase_position, s.position, s.id limit 500").bind(me).fetch_all(&mut *tx.c).await?))?;
    let f = faces(&mut tx, l.iter().filter_map(|s| s.7)).await?; let steps: Vec<Value> = l.iter().map(|s| json!({"id": s.0, "journey_id": s.1, "title": s.2, "kind": s.3, "phase": s.4, "due_on": s.5, "late": s.5.is_some_and(|d| d < today), "check": s.6 == "check", "own": s.7 == Some(me), "required": s.8, "person": s.9, "user": s.7.and_then(|u| f.get(&u)), "minutes": s.10, "purpose": s.12})).collect();
    let follow: i64 = sqlx::query_scalar("select count(*) from onboarding_journeys where deleted_at is null and status in ('waiting','active','paused') and (buddy_id = $1 or manager_id = $1)").bind(me).fetch_one(&mut *tx.c).await?;
    Ok(Json(json!({"journeys": own, "steps": steps, "following": follow})))
}
async fn one(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; Ok(Json(full(&mut tx, id).await?)) }
pub(super) async fn full(tx: &mut Tx, id: Uuid) -> Result<Value> {
    let (j, p) = journey(tx, id).await?; let mut v = short(tx, &j, p).await?; let steps = steps::views(tx, &j, p, None).await?; v["phases"] = json!(phases(&steps)); v["steps"] = json!(steps); v["me"] = json!({"newcomer": p.me, "buddy": p.buddy, "manager": p.manager, "runs": p.runs, "whole": p.whole()});
    // How to reach the two people who matter most now. A phone number is only given to somebody they work with.
    if p.whole() { let l: Vec<(Uuid, String, Option<String>, Option<String>)> = sqlx::query_as("select u.id, u.email, u.phone, u.timezone from users u join memberships m on m.user_id = u.id and m.org_id = cur_org() and m.active where u.id = any($1)").bind([j.buddy_id, j.manager_id].into_iter().flatten().collect::<Vec<_>>()).fetch_all(&mut *tx.c).await?; for (u, email, phone, tz) in l { for k in ["buddy", "manager"] { if v[k]["id"] == json!(u) { v[k]["email"] = json!(email); v[k]["phone"] = json!(phone); v[k]["timezone"] = json!(tz); } } } }
    if !p.whole() { v["note"] = Value::Null; } Ok(v)
}
fn phases(steps: &[Value]) -> Vec<Value> {
    let mut l: Vec<Value> = vec![]; for s in steps { if l.last().is_none_or(|p| p["name"] != s["phase"]) { l.push(json!({"name": s["phase"], "day": s["phase_day"], "ordered": s["ordered"], "total": 0, "done": 0, "minutes": 0})); }
    if let Some(p) = l.last_mut() && s["required"] == true { p["total"] = json!(p["total"].as_i64().unwrap_or(0) + 1); if s["status"] == "done" || s["status"] == "skipped" { p["done"] = json!(p["done"].as_i64().unwrap_or(0) + 1); } p["minutes"] = json!(p["minutes"].as_i64().unwrap_or(0) + s["minutes"].as_i64().unwrap_or(0)); } } l
}

/// Works out days and people anew for everything still open. A day somebody set by hand stays.
pub(super) async fn settle(tx: &mut Tx, j: &Journey, days: bool) -> Result<()> {
    let cal = calendar(tx, j.user_id, j.start_date).await?; let l: Vec<Step> = sqlx::query_as("select * from onboarding_steps where journey_id = $1 and deleted_at is null and status in ('open','check')").bind(j.id).fetch_all(&mut *tx.c).await?;
    let until: HashMap<(Uuid, String), Option<i32>> = untils(tx, j).await?;
    for s in l {
        let b = s.body(); let who = start::owners(tx, j, &s.who, b.who.id).await?; let yes = match s.approver.as_deref() { Some("buddy") => j.buddy_id, Some(_) => j.manager_id, None => None }; let who = if matches!(s.who.as_str(), "person" | "role" | "team") && who.is_empty() { s.owner_ids.clone() } else { who };
        let due = if days && !s.due_set && s.asked_again_at.is_none() && s.plan_id.is_some() { let u = s.plan_id.and_then(|p| until.get(&(p, s.phase.to_lowercase())).copied()).flatten(); Some(cal.due(b.due.as_ref(), s.phase_day, u)) } else { s.due_on };
        sqlx::query("update onboarding_steps set owner_ids = $2, approver_id = $3, due_on = $4, late_told_at = case when due_on is distinct from $4 then null else late_told_at end where id = $1").bind(s.id).bind(who).bind(yes).bind(due).execute(&mut *tx.c).await?;
    } Ok(())
}
/// The last day of each phase, as the version of the plan says that the person follows.
async fn untils(tx: &mut Tx, j: &Journey) -> Result<HashMap<(Uuid, String), Option<i32>>> { let mut out = HashMap::new(); for (p, v) in j.versions.as_object().into_iter().flatten() { if let (Ok(p), Some(v)) = (p.parse::<Uuid>(), v.as_i64()) && let Ok(c) = plans::published(tx, p, v as i32).await { for x in c.phases { out.insert((p, x.name.trim().to_lowercase()), x.until); } } } Ok(out) }

#[derive(Default, Deserialize)] #[serde(default, deny_unknown_fields)] struct Change { start_date: Option<NaiveDate>, #[serde(deserialize_with = "crate::business::onboarding::maybe")] buddy_id: Option<Option<Uuid>>, #[serde(deserialize_with = "crate::business::onboarding::maybe")] manager_id: Option<Option<Uuid>>, paused: Option<bool>, #[serde(deserialize_with = "crate::business::onboarding::maybe")] note: Option<Option<String>> }
async fn change(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Change>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let (j, p) = journey(&mut tx, id).await?; if !p.leads() { return Err(Error::Forbidden("Whoever started this, the manager or somebody who runs onboarding can change it".into())); }
    if !j.live() { return Err(Error::Conflict("This is over already".into())); } let today = org(&mut tx).await?.today;
    if let Some(d) = b.start_date && (d - today).num_days().abs() > 730 { return field("start_date", "Choose a day within two years"); }
    for (k, x) in [("buddy_id", b.buddy_id), ("manager_id", b.manager_id)] { if let Some(Some(u)) = x { if Some(u) == j.user_id { return field(k, "Choose somebody else"); } colleague(&mut tx, k, u).await?; } }
    if let Some(Some(n)) = &b.note && n.chars().count() > 2000 { return field("note", "Use up to 2,000 characters"); }
    let n = Journey { start_date: b.start_date.unwrap_or(j.start_date), buddy_id: b.buddy_id.unwrap_or(j.buddy_id), manager_id: b.manager_id.unwrap_or(j.manager_id), note: b.note.unwrap_or(j.note.clone()), status: match b.paused { Some(true) if j.status == "active" => "paused".into(), Some(false) if j.status == "paused" => "active".into(), _ => j.status.clone() }, ..j.clone() };
    let mut d = serde_json::Map::new(); for (k, a, z) in [("start_date", json!(j.start_date), json!(n.start_date)), ("buddy_id", json!(j.buddy_id), json!(n.buddy_id)), ("manager_id", json!(j.manager_id), json!(n.manager_id)), ("status", json!(j.status), json!(n.status))] { if a != z { d.insert(k.into(), json!({"from": a, "to": z})); } }
    put(&mut tx, &j, &n).await?; if !d.is_empty() { platform::audit(&mut tx, "updated", "onboarding_journey", id, &j.name, json!({"changes": d, "person": j.name})).await?; } tx.changes += 1;
    // Whoever hands somebody on may not see them any more; then there is nothing to show.
    let v = match full(&mut tx, id).await { Ok(v) => v, Err(Error::NotFound(_)) => json!({"id": id, "gone": true}), Err(e) => return Err(e) }; tx.commit().await?; Ok(Json(v))
}
pub(super) async fn put(tx: &mut Tx, j: &Journey, n: &Journey) -> Result<()> {
    as_server!(tx, tx, {
        sqlx::query("update onboarding_journeys set start_date = $2, buddy_id = $3, manager_id = $4, note = $5, status = $6 where id = $1").bind(j.id).bind(n.start_date).bind(n.buddy_id).bind(n.manager_id).bind(&n.note).bind(&n.status).execute(&mut *tx.c).await?; settle(tx, n, n.start_date != j.start_date).await?; recount(tx, j.id).await?;
        if n.buddy_id != j.buddy_id && let Some(b) = n.buddy_id { tell(tx, &[b], n, &format!("You are {}'s buddy", n.first_name()), Some("Their steps show where you can help."), None).await?; }
        if n.manager_id != j.manager_id && let Some(m) = n.manager_id { tell(tx, &[m], n, &format!("You look after {}'s first weeks", n.first_name()), None, None).await?; }
        if n.start_date != j.start_date { let to: Vec<Uuid> = [n.buddy_id, n.manager_id, n.user_id].into_iter().flatten().chain(n.helper_ids.clone()).collect(); tell(tx, &to, n, &format!("{} now {} on {}", n.name, if n.purpose == "leaving" { "leaves" } else { "starts" }, n.start_date.format("%-d %B")), Some("Open steps have moved along."), None).await?; } Ok(())
    })
}
#[derive(Default, Deserialize)] #[serde(default, deny_unknown_fields)] struct End { why: Option<String> }
async fn end(ctx: Ctx, Path(id): Path<Uuid>, b: Option<Json<End>>) -> Result<Json<Value>> {
    let why = b.and_then(|b| b.0.why).map(|w| w.trim().to_string()).filter(|w| !w.is_empty()); if why.as_ref().is_some_and(|w| w.chars().count() > 500) { return field("why", "Use up to 500 characters"); }
    let mut tx = ctx.tx().await?; let (j, p) = journey(&mut tx, id).await?; if !p.leads() { return Err(Error::Forbidden("Whoever started this, the manager or somebody who runs onboarding can end it".into())); }
    if !j.live() { return Err(Error::Conflict("This is over already".into())); }
    stop(&mut tx, &j, why.as_deref()).await?; let v = full(&mut tx, id).await?; tx.commit().await?; Ok(Json(v))
}
async fn stop(tx: &mut Tx, j: &Journey, why: Option<&str>) -> Result<()> { let today = org(tx).await?.today; as_server!(tx, tx, { sqlx::query("update onboarding_journeys set status = 'ended', ended_on = $2, why = $3 where id = $1").bind(j.id).bind(today).bind(why).execute(&mut *tx.c).await?; Ok(()) })?; tx.changes += 1; platform::audit(tx, "ended", "onboarding_journey", j.id, &j.name, json!({"person": j.name, "why": why})).await.map(|_| ()) }
async fn reopen(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let (j, p) = journey(&mut tx, id).await?; if !p.leads() { return Err(Error::Forbidden("Whoever started this, the manager or somebody who runs onboarding can go on with it".into())); }
    if j.status != "ended" { return Err(Error::Conflict("This hasn't been ended".into())); }
    if let Some(u) = j.user_id { if platform::member(&mut tx, u).await?.is_none() { return Err(Error::Conflict(format!("{} is no longer here", j.name))); }
    if start::busy(&mut tx, u, &j.purpose).await? { return Err(Error::Conflict(format!("{} has begun another one since", j.name))); } }
    as_server!(&mut tx, tx, { sqlx::query("update onboarding_journeys set status = case when user_id is null then 'waiting' else 'active' end, ended_on = null, why = null where id = $1").bind(id).execute(&mut *tx.c).await?; settle(tx, &j, false).await?; recount(tx, id).await })?; tx.changes += 1; platform::audit(&mut tx, "reopened", "onboarding_journey", id, &j.name, json!({"person": j.name})).await?; let v = full(&mut tx, id).await?; tx.commit().await?; Ok(Json(v))
}

/// A step for this one person, which no plan has.
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Add { title: String, #[serde(default)] text: String, #[serde(default)] kind: Option<String>, /** newcomer, buddy, manager or person */ #[serde(default)] who: Option<String>, #[serde(default)] user_id: Option<Uuid>, #[serde(default)] due_on: Option<NaiveDate>, #[serde(default)] url: Option<String>, #[serde(default)] required: Option<bool> }
async fn add(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Add>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let (j, p) = journey(&mut tx, id).await?; if !p.leads() && !p.buddy { return Err(Error::Forbidden("The buddy, the manager or somebody who runs onboarding can add steps".into())); }
    if !j.live() { return Err(Error::Conflict("This is over already".into())); }
    let who = b.who.unwrap_or_else(|| "newcomer".into()); if !["newcomer", "buddy", "manager", "person"].contains(&who.as_str()) { return field("who", "Use newcomer, buddy, manager or person"); } let kind = b.kind.unwrap_or_else(|| if b.url.is_some() { "read".into() } else { "do".into() }); if !["do", "read", "watch", "upload", "meet", "confirm"].contains(&kind.as_str()) { return field("kind", "Use do, read, watch, upload, meet or confirm"); }
    if who == "person" { match b.user_id { Some(u) => colleague(&mut tx, "user_id", u).await?, None => return field("user_id", "Choose who does it") } }
    if b.title.trim().is_empty() { return field("title", "Say what there is to do"); }
    let mats: Vec<Value> = b.url.iter().map(|u| json!({"kind": if content::is_video(u) { "video" } else { "link" }, "url": u})).collect(); let c = plans::parse(&json!({"phases": [{"name": "x", "steps": [{"title": b.title, "text": b.text, "kind": kind, "required": b.required.unwrap_or(true), "who": {"kind": who, "id": b.user_id}, "materials": mats}]}]}))?; let s = &c.phases[0].steps[0];
    let today = org(&mut tx).await?.today; as_server!(&mut tx, tx, {
        // It goes into the phase it falls into, at the end.
        let due = b.due_on.unwrap_or(today.max(j.start_date) + Days::new(7)); let day = (due - j.start_date).num_days() as i32; let at: Option<(String, i32, i32, i32)> = sqlx::query_as("select phase, phase_day, phase_position, max(position) + 1 from onboarding_steps where journey_id = $1 and deleted_at is null group by 1, 2, 3 order by phase_day > $2, abs(phase_day - $2), 3 limit 1").bind(id).bind(day).fetch_optional(&mut *tx.c).await?; let (phase, pd, pp, n) = at.unwrap_or(("Extra".into(), 0, 0, 0)); let own = start::owners(tx, &j, &s.who.kind, s.who.id).await?;
        sqlx::query("insert into onboarding_steps (journey_id, user_id, step_key, phase, phase_day, phase_position, position, kind, title, content, required, who, owner_ids, due_on, due_set) values ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,true)").bind(id).bind(j.user_id).bind(s.id).bind(&phase).bind(pd).bind(pp).bind(n).bind(&s.kind).bind(&s.title).bind(json!(s)).bind(s.required).bind(&s.who.kind).bind(&own).bind(due).execute(&mut *tx.c).await?;
        recount(tx, id).await?; emit(tx, "step_added", &j, json!({"title": s.title})).await?; let to: Vec<Uuid> = own.into_iter().filter(|u| Some(*u) != j.user_id).collect(); tell(tx, &to, &j, &format!("A step for {} is yours", j.first_name()), Some(&s.title), None).await
    })?; tx.changes += 1; let v = full(&mut tx, id).await?; tx.commit().await?; Ok(Json(v))
}
