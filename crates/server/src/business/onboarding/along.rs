//! A plan changed while people follow it. They keep their version until somebody takes them along, after a look at what that does to each of them.
use super::{content::{self, Content, Placed, merge}, days::calendar, *};
use crate::{ctx::Ctx, error::field};
use axum::{Json, Router, extract::Path, routing::{get, post}};
use serde::Deserialize;

pub(super) fn routes() -> Router<App> { Router::new().route("/onboarding/plans/{id}/along", get(look).post(take)).route("/onboarding/plans/{id}/ask-again", post(ask_again)) }

struct Move { add: Vec<Placed>, change: Vec<(Step, Placed)>, drop: Vec<Step>, keep: usize, order: Vec<(Uuid, Placed)> }
/// What becomes of this person's steps. Whatever is finished stays finished, also when the plan no longer has it.
async fn work_out(tx: &mut Tx, j: &Journey, plan: Uuid, new: &Content) -> Result<Move> {
    let mut plans: Vec<(Uuid, Content)> = vec![]; for p in &j.plan_ids { if *p == plan { plans.push((*p, new.clone())); } else if let Some(v) = j.versions[p.to_string()].as_i64() { plans.push((*p, plans::published(tx, *p, v as i32).await?)); } }
    let (list, _) = merge(&plans); let have: Vec<Step> = as_server!(tx, tx, Ok(sqlx::query_as("select * from onboarding_steps where journey_id = $1 and deleted_at is null").bind(j.id).fetch_all(&mut *tx.c).await?))?; let mut m = Move { add: vec![], change: vec![], drop: vec![], keep: 0, order: vec![] };
    for p in list {
        let is = have.iter().find(|s| s.step_key == Some(p.step.id) && s.status != "dropped"); let Some(s) = is else { if p.plan == plan { m.add.push(p); } continue; }; m.order.push((s.id, p.clone())); if p.plan != plan { continue; }
        // A version of a document moves with every publication; that alone is no change for somebody under way.
        if s.open() && (!content::same_step(&s.body(), &p.step) || s.phase != p.phase) { m.change.push((s.clone(), p)); } else { m.keep += 1; }
    }
    let still: BTreeSet<Uuid> = m.order.iter().map(|x| x.0).collect(); for s in have { if s.plan_id == Some(plan) && s.open() && !still.contains(&s.id) { m.drop.push(s); } } Ok(m)
}
async fn behind(tx: &mut Tx, plan: Uuid, version: i32, only: Option<&[Uuid]>) -> Result<Vec<(Journey, Part)>> {
    let l: Vec<Journey> = sqlx::query_as("select * from onboarding_journeys where $1 = any(plan_ids) and status in ('waiting','active','paused') and deleted_at is null and (versions->>($1::uuid)::text)::int < $2 and ($3::uuid[] is null or id = any($3)) order by start_date, id").bind(plan).bind(version).bind(only).fetch_all(&mut *tx.c).await?;
    let mut out = vec![]; for j in l { let p = part(tx, &j).await?; if p.leads() { out.push((j, p)); } } Ok(out)
}
async fn look(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; need_plans(&tx, Access::Write)?; let p = plans::load(&mut tx, id, false).await?; if p.version == 0 { return Ok(Json(json!({"version": 0, "people": []}))); } let new = plans::published(&mut tx, id, p.version).await?; let mut out = vec![];
    for (j, _) in behind(&mut tx, id, p.version, None).await? { let m = work_out(&mut tx, &j, id, &new).await?; out.push(json!({"id": j.id, "name": j.name, "version": j.versions[id.to_string()], "added": m.add.iter().map(|p| json!({"title": p.step.title, "phase": p.phase})).collect::<Vec<_>>(), "changed": m.change.iter().map(|(_, p)| json!({"title": p.step.title, "phase": p.phase})).collect::<Vec<_>>(), "dropped": m.drop.iter().map(|s| json!({"title": s.title, "phase": s.phase})).collect::<Vec<_>>(), "stays": m.keep})); }
    let all: i64 = as_server!(&mut tx, tx, Ok(sqlx::query_scalar("select count(*) from onboarding_journeys where $1 = any(plan_ids) and status in ('waiting','active','paused') and deleted_at is null and (versions->>($1::uuid)::text)::int < $2").bind(id).bind(p.version).fetch_one(&mut *tx.c).await?))?; let hidden = all - out.len() as i64; Ok(Json(json!({"version": p.version, "people": out, "hidden": hidden})))
}
#[derive(Default, Deserialize)] #[serde(default, deny_unknown_fields)] struct Take { /** All that may be taken along, when left out. */ journey_ids: Option<Vec<Uuid>>, /** The version that was looked at. */ version: Option<i32> }
async fn take(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Take>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; need_plans(&tx, Access::Write)?; let p = plans::load(&mut tx, id, false).await?; if b.version.is_some_and(|v| v != p.version) { return Err(Error::Conflict("There is a newer version by now. Look again.".into())); }
    let new = if p.version > 0 { plans::published(&mut tx, id, p.version).await? } else { return Err(Error::Conflict("Publish the plan first".into())) }; let l = behind(&mut tx, id, p.version, b.journey_ids.as_deref()).await?; if b.journey_ids.as_ref().is_some_and(|x| x.len() != l.len()) { return field("journey_ids", "Somebody here has the newest version already, or isn't yours to take along"); } let mut done = vec![];
    for (j, _) in l {
        let m = work_out(&mut tx, &j, id, &new).await?; let (a, c, d) = (m.add.len(), m.change.len(), m.drop.len());
        as_server!(&mut tx, tx, {
            sqlx::query("select 1 from onboarding_journeys where id = $1 for no key update").bind(j.id).execute(&mut *tx.c).await?; let cal = calendar(tx, j.user_id, j.start_date).await?; for p in &m.add { start::insert_step(tx, &j, &cal, p).await?; }
            for (s, p) in &m.change { let x = &p.step; let who = start::owners(tx, &j, &x.who.kind, x.who.id).await?; let yes = match x.yes.as_deref() { Some("buddy") => j.buddy_id, Some(_) => j.manager_id, None => None }; let due = if s.due_set { s.due_on } else { Some(cal.due(x.due.as_ref(), p.day, p.until)) };
                sqlx::query("update onboarding_steps set kind = $2, title = $3, content = $4, minutes = $5, required = $6, who = $7, owner_ids = $8, approver = $9, approver_id = $10, due_on = $11, phase = $12, phase_day = $13, ordered = $14 where id = $1 and status = 'open'").bind(s.id).bind(&x.kind).bind(&x.title).bind(json!(x)).bind(x.minutes).bind(x.required).bind(&x.who.kind).bind(who).bind(&x.yes).bind(yes).bind(due).bind(&p.phase).bind(p.day).bind(p.ordered).execute(&mut *tx.c).await?; }
            // Not deleted: comments and files on it stay readable in the history.
            sqlx::query("update onboarding_steps set status = 'dropped' where id = any($1) and status = 'open'").bind(m.drop.iter().map(|s| s.id).collect::<Vec<_>>()).execute(&mut *tx.c).await?;
            for (s, p) in &m.order { sqlx::query("update onboarding_steps set phase_position = $2, position = $3, phase_day = $4, ordered = $5 where id = $1").bind(s).bind(p.phase_no).bind(p.no).bind(p.day).bind(p.ordered).execute(&mut *tx.c).await?; }
            sqlx::query("update onboarding_journeys set versions = versions || jsonb_build_object($2::text, $3::int), plan_version = case when plan_id = $4 then $3 else plan_version end where id = $1").bind(j.id).bind(id.to_string()).bind(p.version).bind(id).execute(&mut *tx.c).await?; recount(tx, j.id).await?;
            if a + c + d > 0 { let to: Vec<Uuid> = [j.user_id].into_iter().flatten().collect(); tell(tx, &to, &j, "Your plan has changed", Some(&words(a, c, d)), None).await?; } Ok(())
        })?;
        platform::audit(&mut tx, "taken_along", "onboarding_journey", j.id, &j.name, json!({"person": j.name, "plan": p.name, "from": j.versions[id.to_string()], "to": p.version, "added": a, "changed": c, "dropped": d})).await?; tx.changes += (a + c + d + 1) as i32; done.push(json!({"id": j.id, "name": j.name, "added": a, "changed": c, "dropped": d}));
    } tx.commit().await?; Ok(Json(json!({"version": p.version, "people": done})))
}
fn words(a: usize, c: usize, d: usize) -> String { let n = |n: usize, w: &str| (n > 0).then(|| format!("{n} {w}")); format!("{}. What you finished stays.", [n(a, "new"), n(c, "changed"), n(d, "no longer needed")].into_iter().flatten().collect::<Vec<_>>().join(", ")) }

/// A document changed so much that everybody should read it anew. The old confirmation stays in the history.
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Again { /** The step in the plan. */ step_id: Uuid, /** Also those who have finished. */ #[serde(default)] finished: bool }
async fn ask_again(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Again>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; need_plans(&tx, Access::Write)?; let p = plans::load(&mut tx, id, false).await?; let c = Content::read(&p.draft); let Some(x) = c.find(b.step_id).filter(|s| s.kind == "confirm") else { return field("step_id", "Choose a step that asks to be confirmed") }; let title = x.title.clone();
    let l: Vec<Step> = as_server!(&mut tx, tx, Ok(sqlx::query_as("select s.* from onboarding_steps s join onboarding_journeys j on j.id = s.journey_id join memberships m on m.user_id = j.user_id and m.org_id = cur_org() and m.active where s.step_key = $1 and s.plan_id = $2 and s.status = 'done' and s.deleted_at is null and j.deleted_at is null and (j.status in ('active','paused') or $3 and j.status = 'done')").bind(b.step_id).bind(id).bind(b.finished).fetch_all(&mut *tx.c).await?))?; let today = org(&mut tx).await?.today; let mut n = 0;
    for s in l {
        let (j, part) = match journey(&mut tx, s.journey_id).await { Ok(x) => x, Err(Error::NotFound(_)) => continue, Err(e) => return Err(e) }; if !part.leads() { continue; }
        let mut now = false; for k in s.confirmed.as_array().into_iter().flatten().filter(|k| k["kind"] == "doc") { let v: Option<i32> = sqlx::query_scalar("select version from docs where id = $1").bind(util::id(&k["of"])).fetch_optional(&mut *tx.c).await?; now |= v.is_some_and(|v| json!(v) != k["version"]); } if !now { continue; } n += 1;
        as_server!(&mut tx, tx, {
            let cal = calendar(tx, j.user_id, j.start_date).await?; let due = cal.later(today, 5); sqlx::query("update onboarding_steps set status = 'open', asked_again_at = now(), done_on = null, done_at = null, done_by = null, days_late = null, due_on = $2, late_told_at = null where id = $1").bind(s.id).bind(due).execute(&mut *tx.c).await?;
            emit_step(tx, "asked_again", &s, json!({"person": j.name, "confirmed": s.confirmed})).await?; recount(tx, j.id).await?; let to: Vec<Uuid> = j.user_id.into_iter().collect(); tell(tx, &to, &j, &format!("Please read “{title}” again"), Some("It has changed since you confirmed it."), Some(&format!("/onboarding/journeys/{}?step={}", j.id, s.id))).await
        })?;
    } tx.changes += n; platform::audit(&mut tx, "asked_again", "onboarding_plan", id, &p.name, json!({"step": title, "people": n})).await?; tx.commit().await?; Ok(Json(json!({"people": n})))
}
