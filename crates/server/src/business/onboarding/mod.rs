//! Bringing people on board. A plan is made once per role and published in versions; a journey is one person going through one or several plans.
//!
//! [`content`] says what a plan is and works without the database, [`plans`] keeps and publishes it, [`start`] makes a journey of it,
//! [`journeys`] and [`steps`] are what people see and do, [`along`] takes people to a newer version, [`daily`] is the server's own part.
//! Who sees what is decided by the row policies in migration 0045, so reports, search and exports follow the same rules.
mod along; pub mod content; mod daily; mod days; mod draft; mod faq; mod journeys; mod materials; mod plans; mod reports; mod start; mod steps;
use super::util::{self, *};
use crate::{ctx::{App, Tx, Who}, error::{Error, Result, not_found}, events::{self, Ev}, platform::{self, notify::{self, How, Notice}}};
use axum::Router;
use chrono::{DateTime, NaiveDate, Utc};
use keystead_core::caps::{Access, Module};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};
use uuid::Uuid;

pub use daily::{day, run_due};
pub use start::{by_rule, joined};
pub use steps::signed;

pub fn routes() -> Router<App> { Router::new().merge(plans::routes()).merge(along::routes()).merge(start::routes()).merge(journeys::routes()).merge(steps::routes()).merge(faq::routes()).merge(reports::routes()).merge(draft::routes()) }

// ───────────── who may what ─────────────
/// Runs onboarding for everybody.
fn runs(who: &Who) -> bool { who.can(Module::Onboarding, Access::Full) }
fn need_plans(tx: &Tx, a: Access) -> Result<()> { tx.who.need(Module::Onboarding, a) }

#[derive(Debug, Clone, sqlx::FromRow)] struct Journey {
    id: Uuid, user_id: Option<Uuid>, email: Option<String>, name: String, purpose: String, status: String, start_date: NaiveDate, finished_on: Option<NaiveDate>, ended_on: Option<NaiveDate>, why: Option<String>, days: Option<i32>, on_time: Option<bool>, plan_ids: Vec<Uuid>, versions: Value,
    job_role_id: Option<Uuid>, job_level_id: Option<Uuid>, buddy_id: Option<Uuid>, manager_id: Option<Uuid>, helper_ids: Vec<Uuid>, note: Option<String>, steps_total: i32, steps_done: i32, late_count: i32, last_step_on: Option<NaiveDate>, created_by: Option<Uuid>, created_at: DateTime<Utc>,
}
#[derive(Debug, Clone, sqlx::FromRow)] struct Step {
    id: Uuid, journey_id: Uuid, plan_id: Option<Uuid>, step_key: Option<Uuid>, phase: String, phase_day: i32, ordered: bool, position: i32, kind: String, title: String, content: Value, minutes: i32, required: bool, who: String, owner_ids: Vec<Uuid>, approver: Option<String>, approver_id: Option<Uuid>,
    due_on: Option<NaiveDate>, due_set: bool, status: String, done_on: Option<NaiveDate>, done_by: Option<Uuid>, days_late: Option<i32>, why: Option<String>, note: Option<String>, tries: i32, confirmed: Value, activity_id: Option<Uuid>, agreement_id: Option<Uuid>, asked_again_at: Option<DateTime<Utc>>,
}
impl Journey {
    fn live(&self) -> bool { matches!(self.status.as_str(), "waiting" | "active" | "paused") }
    fn first_name(&self) -> &str { self.name.split_whitespace().next().unwrap_or(&self.name) }
}
impl Step { fn open(&self) -> bool { self.status == "open" } fn body(&self) -> content::Step { serde_json::from_value(self.content.clone()).unwrap_or_else(|_| serde_json::from_value(json!({"title": self.title})).expect("a title is enough")) } }

/// What the caller is on somebody's way.
#[derive(Debug, Clone, Copy, Default, PartialEq)] struct Part { runs: bool, me: bool, manager: bool, buddy: bool, started: bool }
impl Part {
    /// Dates, people, leaving steps out, ending it.
    fn leads(self) -> bool { self.runs || self.manager || self.started }
    /// Answers to questions and what a survey said.
    fn answers(self) -> bool { self.runs || self.manager || self.me }
    fn whole(self) -> bool { self.leads() || self.me || self.buddy }
}
/// The journey, if the caller may know of it, and what they are on it.
async fn journey(tx: &mut Tx, id: Uuid) -> Result<(Journey, Part)> {
    let j: Journey = sqlx::query_as("select * from onboarding_journeys where id = $1 and deleted_at is null").bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Onboarding"))?;
    let p = part(tx, &j).await?; if !p.whole() && !tx.who.user.is_some_and(|u| j.helper_ids.contains(&u)) { return Err(not_found("Onboarding")); } Ok((j, p))
}
async fn part(tx: &mut Tx, j: &Journey) -> Result<Part> {
    let me = tx.who.user; if tx.who.system { return Ok(Part { runs: true, ..Default::default() }); }
    let boss: bool = match (me, j.user_id) { (Some(m), Some(u)) => sqlx::query_scalar("select exists(select 1 from people_profiles where user_id = $1 and manager_id = $2 and deleted_at is null)").bind(u).bind(m).fetch_one(&mut *tx.c).await?, _ => false };
    let on = |x: Option<Uuid>| x.is_some() && x == me; let mut p = Part { runs: runs(&tx.who), me: on(j.user_id), manager: on(j.manager_id) || boss, buddy: on(j.buddy_id), started: on(j.created_by) && tx.who.can(Module::Onboarding, Access::Write) };
    // An agent without a say in onboarding helps its person with their own way, not with anybody else's.
    if tx.who.agent.is_some() && !tx.who.can(Module::Onboarding, Access::Read) { p = Part { me: p.me, buddy: p.buddy, ..Default::default() }; } Ok(p)
}
async fn step(tx: &mut Tx, id: Uuid, lock: bool) -> Result<(Step, Journey, Part)> {
    let s: Step = sqlx::query_as(&format!("select * from onboarding_steps where id = $1 and deleted_at is null and status <> 'dropped'{}", if lock { " for no key update" } else { "" })).bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Step"))?;
    let (j, p) = journey(tx, s.journey_id).await?; Ok((s, j, p))
}
/// Does something with the server's own eyes: helpers can't see all steps, but progress counts them all, and whoever hands a role on may lose sight of the row.
macro_rules! as_server { ($tx:expr, $t:ident, $body:expr) => {{ let me = $crate::business::onboarding::server_eyes($tx).await?; let r: $crate::error::Result<_> = async { let $t: &mut $crate::ctx::Tx = &mut *$tx; $body }.await; $crate::business::onboarding::own_eyes($tx, me, r).await }} }
use as_server;
async fn server_eyes(tx: &mut Tx) -> Result<Who> { let who = Who { user: tx.who.user, ..Who::system(tx.who.org, tx.who.source) }; platform::become_who(tx, who).await }
/// After a failed statement the way back fails, too, and nothing of this is kept.
async fn own_eyes<T>(tx: &mut Tx, me: Who, r: Result<T>) -> Result<T> { let back = platform::become_who(tx, me).await; let r = r?; back?; Ok(r) }

fn faces<'a, L: IntoIterator<Item = Uuid>>(tx: &'a mut Tx, l: L) -> impl Future<Output = Result<HashMap<Uuid, Value>>> + Send + use<'a, L> {
    let ids: Vec<Uuid> = l.into_iter().collect::<BTreeSet<_>>().into_iter().collect(); known(tx, ids)
}
async fn known(tx: &mut Tx, ids: Vec<Uuid>) -> Result<HashMap<Uuid, Value>> {
    let v: Vec<(Uuid, Value)> = sqlx::query_as("select u.id, jsonb_build_object('id', u.id, 'name', u.name, 'color', u.color, 'avatar_url', u.avatar_url, 'title', u.title, 'active', coalesce(m.active, false)) from users u left join memberships m on m.user_id = u.id and m.org_id = cur_org() where u.id = any($1)").bind(ids).fetch_all(&mut *tx.c).await?; Ok(v.into_iter().collect())
}
/// An active colleague who may take part.
async fn colleague(tx: &mut Tx, k: &str, u: Uuid) -> Result<()> {
    if platform::member(tx, u).await?.is_some_and(|m| m.role != "guest") { Ok(()) } else { crate::error::field(k, "Choose an active colleague") }
}

async fn emit(tx: &mut Tx, verb: &str, j: &Journey, data: Value) -> Result<()> { let mut d = data; d["person"] = json!(j.name); d["user_id"] = json!(j.user_id); events::emit(tx, Ev { verb, object_type: "onboarding_journey", object_id: j.id, board_id: None, title: Some(&j.name), data: d }).await.map(|_| ()) }
async fn emit_step(tx: &mut Tx, verb: &str, s: &Step, data: Value) -> Result<()> { let mut d = data; d["journey_id"] = json!(s.journey_id); events::emit(tx, Ev { verb, object_type: "onboarding_step", object_id: s.id, board_id: None, title: Some(&s.title), data: d }).await.map(|_| ()) }
/// Tells people about a journey. Never the one who did it.
async fn tell(tx: &mut Tx, to: &[Uuid], j: &Journey, title: &str, body: Option<&str>, at: Option<&str>) -> Result<()> {
    let path = format!("/onboarding/journeys/{}", j.id); notify::send(tx, to, Notice { kind: "onboarding", title, body, object_type: "onboarding_journey", object_id: j.id }, How { at: Some(at.unwrap_or(&path)), ..Default::default() }).await.map(|_| ())
}

/// Counts a journey anew after anything in it changed, and finishes or reopens it. Always with the server's eyes.
async fn recount(tx: &mut Tx, id: Uuid) -> Result<()> {
    as_server!(tx, tx, {
        let j: Journey = sqlx::query_as("select * from onboarding_journeys where id = $1 for no key update").bind(id).fetch_one(&mut *tx.c).await?; let today = org(tx).await?.today;
        type N = (i64, i64, i64, i64, Option<NaiveDate>, Option<NaiveDate>, Vec<Uuid>); let (total, done, late, open, last_due, last_step, mut help): N = sqlx::query_as("select count(*) filter (where required), count(*) filter (where required and status in ('done','skipped')), count(*) filter (where status = 'open' and due_on < $2), count(*) filter (where required and status in ('open','check') and asked_again_at is null),
            max(due_on) filter (where required), max(done_on), coalesce((select array_agg(distinct o) from onboarding_steps x, unnest(x.owner_ids || x.approver_id) o where x.journey_id = $1 and x.deleted_at is null and x.status <> 'dropped' and o is not null), '{}') from onboarding_steps where journey_id = $1 and deleted_at is null and status <> 'dropped'").bind(id).bind(today).fetch_one(&mut *tx.c).await?;
        help.retain(|u| Some(*u) != j.user_id && Some(*u) != j.buddy_id && Some(*u) != j.manager_id);
        sqlx::query("update onboarding_journeys set steps_total = $2, steps_done = $3, late_count = $4, helper_ids = $5, last_step_on = $6 where id = $1").bind(id).bind(total as i32).bind(done as i32).bind(late as i32).bind(help).bind(last_step).execute(&mut *tx.c).await?;
        if j.status == "active" && open == 0 && total > 0 {
            let days = (today - j.start_date).num_days().max(0) as i32; let on_time = last_due.is_none_or(|d| today <= d);
            sqlx::query("update onboarding_journeys set status = 'done', finished_on = $2, days = $3, on_time = $4 where id = $1").bind(id).bind(today).bind(days).bind(on_time).execute(&mut *tx.c).await?;
            emit(tx, "finished", &j, json!({"days": days, "on_time": on_time})).await?; let to: Vec<Uuid> = [j.buddy_id, j.manager_id, j.created_by].into_iter().flatten().collect(); tell(tx, &to, &j, &format!("{} has finished everything", j.name), Some(&format!("{days} days after the first day")), None).await?;
        } else if j.status == "done" && open > 0 { sqlx::query("update onboarding_journeys set status = 'active', finished_on = null, days = null, on_time = null where id = $1").bind(id).execute(&mut *tx.c).await?; }
        Ok(())
    })
}

/// Tells `null` (nobody) from a field that wasn't sent.
fn maybe<'de, T: serde::Deserialize<'de>, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<Option<T>>, D::Error> { serde::Deserialize::deserialize(d).map(Some) }

// ───────────── what other parts of the product ask or do ─────────────
/// Whether the caller sees one of these. The row policies decide, not the right to the area: everybody has a way of their own.
pub async fn sees(tx: &mut Tx, kind: &str, id: Uuid, trashed: bool) -> Result<Option<bool>> {
    let live = if trashed { "" } else { " and t.deleted_at is null" };
    let sql = match kind {
        "onboarding_plan" | "onboarding_plans" => if tx.who.agent.is_some() && !tx.who.can(Module::Onboarding, Access::Read) { return Ok(Some(false)); } else { format!("select exists(select 1 from onboarding_plans t where t.id = $1{live})") },
        "onboarding_journey" | "onboarding_journeys" => format!("select exists(select 1 from onboarding_journeys t where t.id = $1{live})"), "onboarding_step" | "onboarding_steps" => format!("select exists(select 1 from onboarding_steps t where t.id = $1{live})"),
        // What somebody handed in: for them, whoever checks it and whoever leads, but not for the buddy.
        "onboarding_upload" => format!("select exists(select 1 from onboarding_steps t join onboarding_journeys j on j.id = t.journey_id where t.id = $1{live} and (runs_onboarding() or cur_user() = any(t.owner_ids) or cur_user() in (t.user_id, t.approver_id, j.manager_id) or exists (select 1 from people_profiles p where p.user_id = j.user_id and p.manager_id = cur_user() and p.deleted_at is null)))"),
        _ => return Ok(None) };
    Ok(Some(sqlx::query_scalar(&sql).bind(id).fetch_one(&mut *tx.c).await?))
}
/// Who may add or remove files on a plan or a step.
pub async fn may_attach(tx: &mut Tx, kind: &str, id: Uuid) -> Result<()> {
    if kind == "onboarding_plan" { need_plans(tx, Access::Write)?; plans::load(tx, id, false).await?; return Ok(()); } let (s, j, p) = step(tx, id, false).await?;
    if !s.open() || j.status == "ended" { return Err(Error::Conflict("This is done already".into())); }
    if p.leads() || tx.who.user.is_some_and(|u| s.owner_ids.contains(&u)) { Ok(()) } else { Err(Error::Forbidden("This step is for somebody else".into())) }
}
/// A file that belongs to a plan is shown to whoever has a step with it, and to nobody else outside those who look after plans.
pub async fn shows_file(tx: &mut Tx, file: Uuid) -> Result<bool> {
    let ok: bool = sqlx::query_scalar("select reads_plans() or exists(select 1 from onboarding_steps where deleted_at is null and status <> 'dropped' and content->'materials' @> jsonb_build_array(jsonb_build_object('of', $1::uuid)))").bind(file).fetch_one(&mut *tx.c).await?; Ok(ok && (tx.who.agent.is_none() || tx.who.can(Module::Onboarding, Access::Read) || tx.who.can(Module::Work, Access::Read)))
}
/// The general way of changing records only knows two things here: who the buddy is and who the manager is. That is how work is handed over and covered.
pub async fn before_write(tx: &mut Tx, r: &keystead_core::registry::Resource, b: &mut Body, old: Option<&Value>) -> Result<()> {
    let Some(old) = old.filter(|_| r.key == "onboarding_journeys") else { return Err(Error::Conflict("Plans and what people do with them are changed under Onboarding".into())) };
    if let Some(k) = b.keys().find(|k| !matches!(k.as_str(), "buddy_id" | "manager_id")) { return crate::error::field(k, "This is changed under Onboarding"); }
    if !tx.who.system { let (j, p) = journey(tx, id(&old["id"]).unwrap_or_default()).await?; if !p.leads() { return Err(Error::Forbidden("Whoever started this, the manager or somebody who runs onboarding can change it".into())); }
    if !j.live() { return Err(Error::Conflict("This is over already".into())); } }
    for k in ["buddy_id", "manager_id"] { if let Some(u) = b.get(k).and_then(id) { if old["user_id"] == json!(u) { return crate::error::field(k, "Choose somebody else"); } colleague(tx, k, u).await?; } } Ok(())
}
/// Steps follow a new buddy or manager.
pub async fn handed(tx: &mut Tx, id: Uuid, old: &Value) -> Result<()> {
    let was = |k: &str| util::id(&old[k]); as_server!(tx, tx, { let n: Journey = sqlx::query_as("select * from onboarding_journeys where id = $1").bind(id).fetch_one(&mut *tx.c).await?; journeys::put(tx, &Journey { buddy_id: was("buddy_id"), manager_id: was("manager_id"), ..n.clone() }, &n).await })
}
/// Somebody has a new manager: what the old one did for their first weeks goes along.
pub async fn new_manager(tx: &mut Tx, profile: Uuid, old: &Value) -> Result<()> {
    let was = util::id(&old["manager_id"]); let (user, now): (Uuid, Option<Uuid>) = sqlx::query_as("select user_id, manager_id from people_profiles where id = $1").bind(profile).fetch_one(&mut *tx.c).await?; if was == now || now.is_none() { return Ok(()); }
    as_server!(tx, tx, { let l: Vec<Journey> = sqlx::query_as("select * from onboarding_journeys where user_id = $1 and manager_id is not distinct from $2 and status in ('waiting','active','paused') and deleted_at is null").bind(user).bind(was).fetch_all(&mut *tx.c).await?; for j in l { journeys::put(tx, &j, &Journey { manager_id: now, ..j.clone() }).await?; } Ok(()) })
}
