//! What somebody has in a period that needs a colleague, piece by piece, and who may decide about it.
use super::super::util::*;
use crate::{boards::search::{self, Held}, crud, ctx::{Tx, Who}, error::{Error, Result, field, not_found}, platform::{become_who, handover}};
use chrono::{DateTime, Days, NaiveDate, Utc};
use keystead_core::caps::{Access, Module};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use uuid::Uuid;

/// Whose work, and from when until when. `to` is the last day somebody else is needed; without one it is for good.
#[derive(Clone, Debug)] pub struct Period { pub user: Uuid, pub name: String, pub from: NaiveDate, pub to: Option<NaiveDate>, pub half: bool, pub today: NaiveDate }
impl Period {
    /// The past stays as it was, so nothing before today is moved.
    pub fn first(&self) -> NaiveDate { self.from.max(self.today) }
    /// How far ahead to look when there is no last day.
    pub fn last(&self) -> NaiveDate { self.to.unwrap_or(self.first() + Days::new(366)) }
    pub fn for_good(&self) -> bool { self.to.is_none() }
}
pub async fn period(tx: &mut Tx, user: Uuid, from: NaiveDate, to: Option<NaiveDate>, half: bool) -> Result<Period> {
    let name: Option<String> = sqlx::query_scalar("select u.name from users u join memberships m on m.user_id = u.id and m.org_id = cur_org() and m.role <> 'guest' where u.id = $1").bind(user).fetch_optional(&mut *tx.c).await?;
    let Some(name) = name else { return Err(not_found("Member")) };
    if to.is_some_and(|t| t < from) { return field("end_date", "The end can't be before the start"); }
    if to.is_some_and(|t| (t - from).num_days() > 730) { return field("end_date", "Choose up to two years, or hand over for good"); }
    let today = org(tx).await?.today; if to.is_some_and(|t| t < today) { return field("end_date", "These days are over"); }
    if (from - today).num_days() > 1100 { return field("start_date", "Choose a day closer to now"); }
    Ok(Period { user, name, from, to, half: half && to.is_some(), today })
}

/// What of somebody's work the caller decides about.
#[derive(Clone, Debug, PartialEq)] pub enum Reach { /** All of it. */ All, /** Their own absence. */ Own, /** Work in the projects they manage. */ Projects(Vec<Uuid>) }
impl Reach { fn project(&self, p: Option<Uuid>) -> bool { match self { Reach::Projects(l) => p.is_some_and(|p| l.contains(&p)), _ => true } } }
pub fn runs(w: &Who) -> bool { w.system || matches!(w.role.as_str(), "owner" | "admin") }
pub async fn reach(tx: &mut Tx, user: Uuid) -> Result<Reach> {
    if runs(&tx.who) { return Ok(Reach::All); }
    let me = tx.who.uid()?; if tx.who.role == "guest" { return Err(Error::Forbidden("This is for people of the organisation".into())); }
    if me == user { return Ok(Reach::Own); }
    let boss: Option<Uuid> = sqlx::query_scalar("select manager_id from people_profiles where user_id = $1 and deleted_at is null").bind(user).fetch_optional(&mut *tx.c).await?.flatten();
    // Whoever has no manager named belongs to all of them, as with time off.
    if boss == Some(me) || boss.is_none() && tx.who.role == "manager" { return Ok(Reach::All); }
    let mine: Vec<Uuid> = sqlx::query_scalar("select id from projects where manager_id = $1 and deleted_at is null and status not in ('completed','cancelled')").bind(me).fetch_all(&mut *tx.c).await?;
    if mine.is_empty() { return Err(Error::Forbidden("Only admins, their manager and managers of their projects decide who covers for them".into())); } Ok(Reach::Projects(mine))
}

/// One thing that somebody else could do. `key` names it in every call.
#[derive(Clone, Debug)] pub struct Piece {
    pub key: String, pub kind: &'static str, pub object_type: String, pub id: Uuid, pub title: String, pub url: Option<String>, pub board: Option<(Uuid, String)>, pub project: Option<(Uuid, String)>, pub company: Option<Uuid>,
    pub start: Option<NaiveDate>, pub due: Option<NaiveDate>, /** A meeting's clock time. */ pub at: Option<DateTime<Utc>>,
    /// Hours that need somebody in these days, and for bookings on which.
    pub hours: Option<f64>, pub days: BTreeMap<NaiveDate, f64>, pub role: Option<Uuid>, pub others: Vec<Uuid>, pub may: Vec<&'static str>, pub why: Option<String>,
}
impl Piece {
    /// The days within the period this is about.
    pub fn span(&self, p: &Period) -> (NaiveDate, NaiveDate) {
        match self.kind { "booking" => (self.start.unwrap_or(p.first()).max(p.first()), self.due.unwrap_or(p.last()).min(p.last())), "meeting" => { let d = self.start.unwrap_or(p.first()); (d, d) }
            _ => { let a = self.start.unwrap_or(p.first()).max(p.first()); let z = self.due.unwrap_or(p.last()).min(p.last()); if z < a { (p.first(), p.last()) } else { (a, z) } } }
    }
    pub fn json(&self) -> Value {
        json!({"key": self.key, "kind": self.kind, "object_type": self.object_type, "id": self.id, "title": self.title, "url": self.url, "board": self.board.as_ref().map(|b| json!({"id": b.0, "name": b.1})), "project": self.project.as_ref().map(|b| json!({"id": b.0, "name": b.1})),
            "start_date": self.start, "due_date": self.due, "starts_at": self.at, "hours": self.hours.map(r2), "days": self.days.len(), "role_id": self.role, "others": self.others, "choices": self.may, "why_not": self.why})
    }
}
pub fn r2(x: f64) -> f64 { (x * 100.0).round() / 100.0 + 0.0 }
pub struct Found { pub list: Vec<Piece>, /** More than the caller can see: how many, nothing else. */ pub hidden: usize }

/// The project a board belongs to, among those the caller sees.
async fn projects_of(tx: &mut Tx, boards: &[Uuid]) -> Result<HashMap<Uuid, (Uuid, String)>> {
    if !tx.who.can(Module::Projects, Access::Read) { return Ok(HashMap::new()); }
    let l: Vec<(Uuid, Uuid, String)> = sqlx::query_as("select distinct on (board_id) board_id, id, name from projects where board_id = any($1) and deleted_at is null order by board_id, created_at").bind(boards).fetch_all(&mut *tx.c).await?;
    Ok(l.into_iter().map(|x| (x.0, (x.1, x.2))).collect())
}
fn in_period(p: &Period, h: &Held) -> bool { p.for_good() || match h.due.or(h.start) { None => false, Some(d) => d < p.today || (h.start.unwrap_or(d) <= p.last() && d >= p.first()) } }
/// The part of a task's hours that falls into the period: all of them, unless it also runs before or after.
fn share(p: &Period, h: &Held) -> Option<f64> {
    let hours = h.hours?; let (Some(a), Some(z)) = (h.start, h.due) else { return Some(hours) }; let a = a.max(p.today); if z < a || p.for_good() { return Some(hours); }
    let work = |a: NaiveDate, z: NaiveDate| a.iter_days().take_while(|d| *d <= z).filter(|d| chrono::Datelike::weekday(d).number_from_monday() < 6).count() as f64;
    let whole = work(a, z); let part = if a.max(p.first()) > z.min(p.last()) { 0.0 } else { work(a.max(p.first()), z.min(p.last())) }; Some(if whole > 0.0 { hours * part / whole } else { hours })
}

/// Whether an agent may look at this kind at all. What it may not is only counted, as private boards are.
fn in_sight(who: &crate::ctx::Who, key: &str) -> bool {
    use keystead_core::agents::{Level, Need, Verdict, area_of};
    let (Some(a), Some(area)) = (&who.agent, area_of(key)) else { return true }; !matches!(a.rules.judge(&Need { areas: vec![(area, Level::View)], ..Default::default() }), Verdict::No(_))
}
/// Everything of theirs in the period that nobody covers yet.
pub async fn find(tx: &mut Tx, p: &Period, reach: &Reach) -> Result<Found> {
    tx.who.need(Module::Work, Access::Read)?; let mut out: Vec<Piece> = vec![]; let mut hidden = 0;
    // Waiting for the first day, so still in their name, but settled.
    let settled: HashSet<Uuid> = sqlx::query_scalar("select c.object_id from cover_pieces c join cover_plans l on l.id = c.plan_id where l.user_id = $1 and l.deleted_at is null and c.deleted_at is null and c.state = 'waiting' and l.status in ('proposed','planned','active') and l.start_date <= $3 and coalesce(l.end_date, 'infinity') >= $2").bind(p.user).bind(p.first()).bind(p.last()).fetch_all(&mut *tx.c).await?.into_iter().collect();
    // ── tasks ──
    let tasks = search::held_by(tx, p.user).await?; let on: Vec<Uuid> = tasks.iter().map(|t| t.board_id).collect(); let pr = projects_of(tx, &on).await?;
    let seen = tasks.iter().filter(|t| in_period(p, t)).count(); hidden += out_of_sight(tx, p, seen).await?;
    for t in tasks.iter().filter(|t| in_period(p, t) && !settled.contains(&t.id)) {
        let project = pr.get(&t.board_id).cloned(); if !reach.project(project.as_ref().map(|x| x.0)) { hidden += 1; continue; }
        let mut may = vec![]; if t.mine { may.push("give"); if t.movable && !p.for_good() { may.push("later"); } may.push("open"); }
        out.push(Piece { key: format!("task:{}", t.id), kind: "task", object_type: "item".into(), id: t.id, title: t.name.clone(), url: Some(format!("/boards/{}?item={}", t.board_id, t.id)), board: Some((t.board_id, t.board.clone())), project, company: None, start: t.start, due: t.due, at: None, hours: share(p, t), days: BTreeMap::new(), role: None, others: t.others.clone(), why: (!t.mine).then(|| "You can only view this board".into()), may });
    }
    // ── booked hours ──
    let may_plan = *reach == Reach::Own || matches!(reach, Reach::Projects(_)) || tx.who.can(Module::Resourcing, Access::Write);
    if tx.who.can(Module::Resourcing, Access::Read) || *reach == Reach::Own {
        type B = (Uuid, NaiveDate, NaiveDate, Option<Uuid>, Option<String>, Option<Uuid>, Option<String>, Option<Uuid>, Option<String>);
        let rows: Vec<B> = sqlx::query_as("select b.id, b.start_date, b.end_date, p.id, p.name, p.company_id, b.note, b.job_role_id, (select i.name from items i where i.id = b.item_id and i.deleted_at is null and board_access(i.board_id) <> 'none') from bookings b left join projects p on p.id = b.project_id and p.deleted_at is null where b.user_id = $1 and b.deleted_at is null and b.start_date <= $3 and b.end_date >= $2 order by b.start_date, b.id").bind(p.user).bind(p.first()).bind(p.last()).fetch_all(&mut *tx.c).await?;
        let mut need: HashMap<Uuid, BTreeMap<NaiveDate, f64>> = HashMap::new(); let part = if p.half { 0.5 } else { 1.0 };
        for (id, day, h) in sqlx::query_as::<_, (Uuid, NaiveDate, f64)>("select id, day, hours::float8 from cover_hours($1, $2, $3) where hours > 0").bind(p.user).bind(p.first()).bind(p.last()).fetch_all(&mut *tx.c).await? { need.entry(id).or_default().insert(day, h * part); }
        for (id, start, end, project, name, company, note, role, item) in rows {
            let Some(mut days) = need.remove(&id) else { continue }; if !reach.project(project) { hidden += 1; continue; } let mut hours: f64 = days.values().sum(); if hours < 0.01 { continue; }
            // On half days their own half stays booked. How much of the other half somebody has already is known from the plan.
            if p.half { let had: (Option<f64>, Option<f64>) = sqlx::query_as("select max(c.need)::float8, sum((select sum(h) from unnest(c.hours) h))::float8 from cover_pieces c join cover_plans l on l.id = c.plan_id where c.after->'rows' @> jsonb_build_array(jsonb_build_object('id', $1::text)) and c.state = 'given' and l.half_day and l.status in ('planned','active') and l.start_date <= $3 and l.end_date >= $2 and c.deleted_at is null").bind(id).bind(p.first()).bind(p.last()).fetch_one(&mut *tx.c).await?;
                if let (Some(need), given) = had { let left = need - given.unwrap_or(need); if left < 0.02 { continue; } days.values_mut().for_each(|d| *d *= left / hours); hours = left; } }
            let title = name.clone().or(item).or(note).unwrap_or_else(|| "Booked time".into());
            out.push(Piece { key: format!("booking:{id}"), kind: "booking", object_type: "booking".into(), id, title, url: Some(format!("/planner?booking={id}")), board: None, project: project.zip(name), company, start: Some(start), due: Some(end), at: None, hours: Some(hours), days, role, others: vec![], may: if may_plan { vec!["give", "open"] } else { vec![] }, why: (!may_plan).then(|| "You may not change bookings".into()) });
        }
    }
    if matches!(reach, Reach::Projects(_)) { return Ok(Found { list: out, hidden }); }
    // ── meetings they organise ──
    let (a, z) = super::super::suggest::window(crate::platform::local_day(tx).await?.0, p.first(), p.last()); let own = *reach == Reach::Own;
    type M = (Uuid, String, DateTime<Utc>, bool, Option<Uuid>, Option<String>, Vec<Uuid>);
    let rows: Vec<M> = sqlx::query_as("select a.id, a.subject, a.starts_at, a.private, p.id, p.name, a.attendee_ids from activities a left join projects p on p.id = a.project_id and p.deleted_at is null where a.owner_id = $1 and a.kind in ('meeting','call') and not a.done and a.deleted_at is null and a.starts_at >= greatest($2, now()) and a.starts_at < $3 order by a.starts_at, a.id").bind(p.user).bind(a).bind(z).fetch_all(&mut *tx.c).await?;
    let crm = tx.who.can(Module::Crm, Access::Write) || own; let tz = crate::platform::local_day(tx).await?.0;
    for (id, title, at, private, project, name, others) in rows {
        if private && !own || !in_sight(&tx.who, "activities") { hidden += 1; continue; } let day = at.with_timezone(&tz).date_naive();
        out.push(Piece { key: format!("meeting:{id}"), kind: "meeting", object_type: "activity".into(), id, title: if title.is_empty() { "Meeting".into() } else { title }, url: Some(format!("/calendar?date={day}")), board: None, project: project.zip(name), company: None, start: Some(day), due: Some(day), at: Some(at), hours: None, days: BTreeMap::new(), role: None, others: others.into_iter().filter(|o| *o != p.user).collect(), may: if crm { vec!["give"] } else { vec![] }, why: (!crm).then(|| "You may not change meetings".into()) });
    }
    // ── recurring work ──
    let r = crud::resource("recurring_rules")?; let ids: Vec<Uuid> = sqlx::query_scalar("select id from recurring_rules t where active and deleted_at is null and next_run <= $2 and coalesce(end_date, 'infinity') >= $3 and (kind = 'item' and jsonb_path_exists(template, '$.cells.*[*].id ? (@ == $u)', jsonb_build_object('u', $1::text)) or $4 and created_by = $1) order by next_run, id").bind(p.user).bind(p.last()).bind(p.first()).bind(p.for_good()).fetch_all(&mut *tx.c).await?;
    let shown = in_sight(&tx.who, r.key); if !shown { hidden += ids.len(); } for v in if shown && !ids.is_empty() { crud::fetch_all(tx, r, &ids).await? } else { vec![] } {
        let Some(rule) = id(&v["id"]) else { continue }; if settled.contains(&rule) { continue; } let board = id(&v["template"]["board_id"]); let ok = match board { Some(b) => crate::platform::need_board_editor(tx, b).await.is_ok(), None => tx.who.can(Module::Finance, Access::Write) };
        let next = date(&v["next_run"]); let name = match board { Some(b) => Some((b, sqlx::query_scalar::<_, String>("select name from boards where id = $1").bind(b).fetch_optional(&mut *tx.c).await?.unwrap_or_default())), None => None };
        out.push(Piece { key: format!("recurring:{rule}"), kind: "recurring", object_type: "recurring_rule".into(), id: rule, title: v["name"].as_str().unwrap_or("Recurring task").into(), url: Some("/settings/recurring".into()), board: name, project: None, company: None, start: next, due: None, at: None, hours: None, days: BTreeMap::new(), role: None, others: vec![], may: if ok { vec!["give"] } else { vec![] }, why: (!ok).then(|| "You may not change this".into()) });
    }
    // ── approvals ──
    if super::super::approval::able(tx, &[p.user]).await? && (own || tx.who.manages()) {
        let has: bool = sqlx::query_scalar("select exists (select 1 from stand_ins where user_id = $1 and deleted_at is null and (start_date is null or start_date <= $2 and coalesce(end_date, 'infinity') >= $3))").bind(p.user).bind(p.first()).bind(if p.for_good() { p.first() } else { p.last() }).fetch_one(&mut *tx.c).await?;
        if !has { out.push(Piece { key: format!("approvals:{}", p.user), kind: "approvals", object_type: "user".into(), id: p.user, title: "Documents that wait for approval".into(), url: Some("/inbox?tab=approvals".into()), board: None, project: None, company: None, start: None, due: None, at: None, hours: None, days: BTreeMap::new(), role: None, others: vec![], may: vec!["give"], why: None }); }
    }
    if !p.for_good() { return Ok(Found { list: out, hidden }); }
    // ── what they are responsible for ──
    for k in handover::KINDS {
        let r = crud::resource(k.0)?; let ids = handover::rows(tx, p.user, *k).await?; if ids.is_empty() { continue; }
        if !tx.who.can_on(r, Access::Read) || !in_sight(&tx.who, r.key) { hidden += ids.len(); continue; }
        let ok = tx.who.can_on(r, Access::Write); let rows = crud::fetch_all(tx, r, &ids).await?; hidden += ids.len() - rows.len();
        for v in rows {
            let Some(row) = id(&v["id"]) else { continue }; if settled.contains(&row) { continue; }
            let title = if k.0 == "people_profiles" { v["_labels"]["user_id"].as_str() } else { v[r.title].as_str() }.filter(|t| !t.is_empty()).unwrap_or(r.label).to_string();
            let project = if k.0 == "projects" { Some((row, title.clone())) } else { None };
            out.push(Piece { key: format!("{}:{row}", k.0), kind: k.0, object_type: r.singular.into(), id: row, url: Some(if k.0 == "people_profiles" { "/settings/people".into() } else { crate::platform::path_of(r.singular, row, None) }), title, board: None, project, company: None, start: None, due: ["due_date", "expected_close"].iter().find_map(|f| date(&v[*f])), at: None, hours: None, days: BTreeMap::new(), role: None, others: vec![], may: if ok { vec!["give"] } else { vec![] }, why: (!ok).then(|| "You may not change this".into()) });
        }
    }
    Ok(Found { list: out, hidden })
}
/// Tasks on boards the caller isn't on. Counted, never shown: the board's owner decides about them.
async fn out_of_sight(tx: &mut Tx, p: &Period, seen: usize) -> Result<usize> {
    let me = become_who(tx, Who { user: tx.who.user, ..Who::system(tx.who.org, "handover") }).await?; let all = search::held_by(tx, p.user).await.map(|l| l.iter().filter(|t| in_period(p, t)).count()); become_who(tx, me).await?; Ok(all?.saturating_sub(seen))
}
/// How much there is, in the words a page needs: "6 tasks and 24 booked hours".
pub fn sum(l: &[Piece]) -> Value {
    let n = |k: &str| l.iter().filter(|x| x.kind == k).count(); let h = |k: &str| r2(l.iter().filter(|x| x.kind == k).filter_map(|x| x.hours).sum());
    let rest = l.iter().filter(|x| !["task", "booking", "meeting", "recurring", "approvals"].contains(&x.kind)).count();
    let (t, b, m) = (n("task"), h("booking"), n("meeting")); let many = |n: usize, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
    let mut say = vec![]; if t > 0 { say.push(many(t, "task")); }
    if b > 0.0 { say.push(format!("{b} booked hours")); }
    if m > 0 { say.push(many(m, "meeting")); }
    if n("recurring") > 0 { say.push(many(n("recurring"), "recurring task")); }
    if rest > 0 { say.push(many(rest, "other thing")); }
    let words = match say.len() { 0 => String::new(), 1 => say.remove(0), n => format!("{} and {}", say[..n - 1].join(", "), say[n - 1]) };
    json!({"tasks": t, "task_hours": h("task"), "hours": b, "meetings": m, "recurring": n("recurring"), "approvals": n("approvals") > 0, "other": rest, "total": l.len(), "text": words})
}
/// Puts colleagues in somebody's place in a cell that names people. Whoever is there already stays, once.
pub fn swap(cell: &Value, out: &[Uuid], into: &[Uuid]) -> Value {
    let mut l: Vec<Value> = vec![]; let add = |v: Value, l: &mut Vec<Value>| if !l.iter().any(|x| x["id"] == v["id"]) { l.push(v) };
    for x in cell.as_array().into_iter().flatten() { if id(&x["id"]).is_some_and(|i| out.contains(&i)) { for i in into { add(json!({"id": i}), &mut l); } } else { add(x.clone(), &mut l); } } Value::Array(l)
}
pub fn names(cell: &Value, who: Uuid) -> bool { cell.as_array().into_iter().flatten().any(|x| id(&x["id"]) == Some(who)) }
pub fn cells_with(cells: &Map<String, Value>, who: Uuid) -> Map<String, Value> { cells.iter().filter(|(_, v)| names(v, who)).map(|(k, v)| (k.clone(), v.clone())).collect() }
