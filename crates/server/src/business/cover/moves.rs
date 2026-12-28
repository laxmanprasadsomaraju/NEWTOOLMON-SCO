//! Carrying a plan out and taking it back. Every piece keeps what was there before and what the plan left, so that whatever
//! somebody changed since is recognised and stays as they made it.
use super::{super::util::*, work::{self, cells_with, names, r2, swap}};
use crate::{boards::{items, search}, crud, ctx::{App, Tx, Who}, error::{Error, Result, field, not_found}, platform::{audit, become_who, handover::{self, attempt}, member, notify::{How, Notice, send}}};
use chrono::{DateTime, Days, NaiveDate, Utc};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashSet};
use uuid::Uuid;

/// Changes to one person's cover happen one after the other.
pub async fn lock(tx: &mut Tx, user: Uuid) -> Result<()> { sqlx::query("select pg_advisory_xact_lock(hashtextextended('cover:' || $1::text, 0))").bind(user).execute(&mut *tx.c).await?; Ok(()) }
/// The server's own hand: whoever is named has been checked already. The source keeps each single change from being told to the new person.
pub fn server(tx: &Tx, user: Option<Uuid>) -> Who { Who { user, ..Who::system(tx.who.org, "handover") } }

#[derive(Clone, Debug, sqlx::FromRow)] pub struct Plan { pub id: Uuid, pub user_id: Uuid, pub name: String, pub for_good: bool, pub start_date: NaiveDate, pub end_date: Option<NaiveDate>, pub half_day: bool, pub time_off_id: Option<Uuid>, pub status: String, pub note: Option<String>, pub created_by: Option<Uuid>, pub created_at: DateTime<Utc>, pub applied_at: Option<DateTime<Utc>>, pub started_at: Option<DateTime<Utc>>, pub ended_at: Option<DateTime<Utc>>, pub decided_by: Option<Uuid>, pub said_yes: Vec<Uuid>, pub opened: Value }
pub const PLAN: &str = "l.id, l.user_id, (select u.name from users u where u.id = l.user_id) as name, l.for_good, l.start_date, l.end_date, l.half_day, l.time_off_id, l.status, l.note, l.created_by, l.created_at, l.applied_at, l.started_at, l.ended_at, l.decided_by, l.said_yes, l.opened";
impl Plan { pub fn live(&self) -> bool { matches!(self.status.as_str(), "proposed" | "planned" | "active") }
    fn days(&self) -> String { let f = |d: NaiveDate| d.format("%-d %B").to_string(); match self.end_date { None => format!("from {}", f(self.start_date)), Some(z) if z == self.start_date => format!("on {}", f(z)), Some(z) => format!("from {} to {}", f(self.start_date), f(z)) } } }
#[derive(Clone, Debug, sqlx::FromRow)] pub struct Row { pub id: Uuid, pub kind: String, pub object_type: String, pub object_id: Uuid, pub choice: String, pub to_ids: Vec<Uuid>, pub hours: Option<Vec<f64>>, pub job_role_id: Option<Uuid>, pub new_date: Option<NaiveDate>, pub need: Option<f64>, pub state: String, pub why: Option<String>, pub before: Value, pub after: Value }
pub async fn plan(tx: &mut Tx, id: Uuid) -> Result<Plan> { sqlx::query_as(&format!("select {PLAN} from cover_plans l where l.id = $1 and l.deleted_at is null")).bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Cover plan")) }
/// The plan, with everybody else kept from changing it meanwhile.
pub async fn hold(tx: &mut Tx, id: Uuid) -> Result<Plan> { let p = plan(tx, id).await?; lock(tx, p.user_id).await?; sqlx::query("select 1 from cover_plans where id = $1 for update").bind(id).execute(&mut *tx.c).await?; plan(tx, id).await }
pub async fn rows(tx: &mut Tx, plan: Uuid) -> Result<Vec<Row>> { Ok(sqlx::query_as("select id, kind, object_type, object_id, choice, to_ids, hours::float8[] as hours, job_role_id, new_date, need::float8 as need, state, why, before, after from cover_pieces where plan_id = $1 and deleted_at is null order by created_at, kind = 'task', id").bind(plan).fetch_all(&mut *tx.c).await?) }
async fn state(tx: &mut Tx, r: &Row, state: &str, why: Option<&str>, before: Option<&Value>, after: Option<&Value>) -> Result<()> { sqlx::query("update cover_pieces set state = $2, why = $3, before = coalesce($4, before), after = coalesce($5, after) where id = $1").bind(r.id).bind(state).bind(why).bind(before).bind(after).execute(&mut *tx.c).await?; Ok(()) }

// ───────────── bookings ─────────────
struct Seg { user: Option<Uuid>, role: Option<Uuid>, start: NaiveDate, end: NaiveDate, by: String, amount: f64 }
const KEPT: &[&str] = &["id", "user_id", "job_role_id", "project_id", "item_id", "start_date", "end_date", "measure", "hours_per_day", "share", "total_hours", "tentative"];
fn pick(b: &Value) -> Value { Value::Object(KEPT.iter().map(|k| (k.to_string(), b[*k].clone())).collect()) }
async fn booking(tx: &mut Tx, id: Uuid) -> Result<Option<Value>> { Ok(sqlx::query_scalar("select to_jsonb(b) from bookings b where id = $1 and deleted_at is null for update").bind(id).fetch_optional(&mut *tx.c).await?) }
/// The hours of each day of a booking, as it was before the plan and as if nobody were away.
async fn gross(tx: &mut Tx, user: Uuid, b: &Value) -> Result<BTreeMap<NaiveDate, f64>> {
    let l: Vec<(NaiveDate, f64)> = sqlx::query_as("with here as (select exists (select 1 from memberships where org_id = cur_org() and user_id = $1 and active) yes), d as (select day, contract - holiday - blocked base from people_days($2, $3) where user_id = $1 and (select yes from here) union all select day, base from usual_days($2, $3) where not (select yes from here))
        select day, booked_hours($4, $5::float8::numeric, $6::float8::numeric, $7::float8::numeric, base, base, sum(base) over ())::float8 from d where base > 0").bind(user).bind(date(&b["start_date"])).bind(date(&b["end_date"])).bind(b["measure"].as_str()).bind(b["hours_per_day"].as_f64()).bind(b["share"].as_f64()).bind(b["total_hours"].as_f64()).fetch_all(&mut *tx.c).await?;
    Ok(l.into_iter().collect())
}
fn field_of(by: &str) -> &'static str { match by { "share" => "share", "total" => "total_hours", _ => "hours_per_day" } }
/// Cuts a booking: what lies outside the days stays with the person, the hours inside go to the people named, and what they don't take stays too.
fn cut(b: &Value, user: Uuid, g: &BTreeMap<NaiveDate, f64>, from: NaiveDate, to: NaiveDate, half: bool, share: &[(Option<Uuid>, Option<Uuid>, f64)]) -> Vec<Seg> {
    let (Some(s), Some(e)) = (date(&b["start_date"]), date(&b["end_date"])) else { return vec![] }; let by = b["measure"].as_str().unwrap_or("hours").to_string(); let amount = b[field_of(&by)].as_f64().unwrap_or(0.0); let own = id(&b["job_role_id"]);
    let (a, z) = (from.max(s), to.min(e)); let keep = |start, end, amount| Seg { user: Some(user), role: own, start, end, by: by.clone(), amount }; if a > z { return vec![keep(s, e, amount)]; }
    let sum = |x: NaiveDate, y: NaiveDate| if x > y { 0.0 } else { g.range(x..=y).map(|d| d.1).sum::<f64>() }; let inside = r2(sum(a, z)); let need = if half { r2(inside * 0.5) } else { inside }; let given: Vec<f64> = share.iter().map(|x| r2(x.2 * need)).collect(); let gone: f64 = given.iter().sum(); if need < 0.01 || gone < 0.01 { return vec![keep(s, e, amount)]; }
    let total = by == "total"; let mut out = vec![]; let rest = r2(inside - gone);
    let after = r2(sum(z + Days::new(1), e)); if a > s && sum(s, a - Days::new(1)) > 0.0 { out.push(keep(s, a - Days::new(1), if total { r2(amount - inside - after) } else { amount })); }
    if z < e && after > 0.0 { out.push(keep(z + Days::new(1), e, if total { after } else { amount })); }
    // Their own half of half days is in here too.
    if rest > 0.01 { out.push(Seg { user: Some(user), role: own, start: a, end: z, by: "total".into(), amount: rest }); }
    for ((who, role, _), h) in share.iter().zip(given) { if h > 0.009 { out.push(Seg { user: *who, role: role.or(own), start: a, end: z, by: "total".into(), amount: h }); } }
    out.retain(|x| x.amount > 0.0); out
}
/// Writes the parts, using the rows that are there. The first one of the person keeps the old id, so whoever refers to it still finds it.
async fn lay(tx: &mut Tx, b: &Value, made: &[Uuid], parts: Vec<Seg>) -> Result<Value> {
    let r = crud::resource("bookings")?; let Some(first) = id(&b["id"]) else { return Err(not_found("booking")) }; let owner = id(&b["user_id"]); let mut free: Vec<(Uuid, Option<Uuid>)> = vec![];
    for m in made { if let Some(x) = booking(tx, *m).await? { free.push((*m, id(&x["user_id"]))); } }
    let keeps = parts.iter().position(|p| p.user == owner).unwrap_or(0); let mut out = vec![];
    for (n, p) in parts.into_iter().enumerate() {
        let mut v = json!({"user_id": p.user, "job_role_id": p.role, "start_date": p.start, "end_date": p.end, "measure": p.by}); v[field_of(&p.by)] = json!(p.amount);
        let row = if n == keeps { Some(first) } else { free.iter().position(|f| f.1 == p.user).map(|i| free.remove(i).0) };
        let saved = match row { Some(x) => crud::update(tx, r, x, v).await?, None => { for k in ["project_id", "item_id", "tentative", "note"] { if !b[k].is_null() { v[k] = b[k].clone(); } } crud::insert(tx, r, v).await? } }; out.push(id(&saved["id"]).unwrap_or_default());
    }
    for (x, _) in free { crud::delete(tx, r, x).await?; } let mut now = vec![]; for x in out { if let Some(v) = booking(tx, x).await? { now.push(pick(&v)); } } Ok(json!({"rows": now}))
}
/// What somebody said about a booking. Of the three amounts only the one it is measured by: the others are worked out and move when its person takes a day off.
fn said(mut v: Value) -> Value { let by = field_of(v["measure"].as_str().unwrap_or("hours")); if let Some(m) = v.as_object_mut() { m.retain(|k, _| !["hours_per_day", "share", "total_hours"].contains(&k.as_str()) || k == by); } v }
async fn untouched(tx: &mut Tx, after: &Value) -> Result<bool> { for w in after["rows"].as_array().into_iter().flatten() { let Some(x) = id(&w["id"]) else { return Ok(false) }; match booking(tx, x).await? { Some(v) if said(pick(&v)) == said(w.clone()) => {} _ => return Ok(false) } } Ok(true) }
fn made(r: &Row) -> Vec<Uuid> { let own = r.object_id; r.after["rows"].as_array().into_iter().flatten().filter_map(|w| id(&w["id"])).filter(|x| *x != own).collect() }
fn shares(r: &Row) -> Vec<(Option<Uuid>, Option<Uuid>, f64)> { let need = r.need.unwrap_or(0.0).max(0.01); match &r.hours { _ if r.choice == "open" => vec![(None, r.job_role_id, 1.0)], Some(h) => r.to_ids.iter().zip(h).map(|(u, h)| (Some(*u), None, h / need)).collect(), None => vec![] } }
/// Whoever took it went away too and gave it on: that comes back first, so that what this plan did can be changed at all. What is then without anybody shows up again as not covered.
async fn unchain(tx: &mut Tx, p: &Plan, r: &Row) -> Result<()> {
    let on: Vec<Uuid> = r.after["rows"].as_array().into_iter().flatten().filter_map(|w| id(&w["id"])).collect();
    let l: Vec<(Uuid, Uuid)> = sqlx::query_as("select c.plan_id, c.id from cover_pieces c join cover_plans l on l.id = c.plan_id where c.kind = 'booking' and c.state = 'given' and c.object_id = any($1) and c.plan_id <> $2 and l.user_id = any($3) and l.status in ('planned','active') and l.applied_at >= $4 and c.deleted_at is null and l.deleted_at is null order by l.applied_at desc").bind(&on).bind(p.id).bind(&r.to_ids).bind(p.applied_at).fetch_all(&mut *tx.c).await?;
    for (other, piece) in l {
        let q = plan(tx, other).await?; let Some(x) = rows(tx, other).await?.into_iter().find(|x| x.id == piece) else { continue };
        if Box::pin(relay(tx, &q, &x, None)).await? { state(tx, &x, "gone", Some("Went back to whom it belongs"), None, None).await?; let to: Vec<Uuid> = x.to_ids.clone(); say(tx, &q, &to, "assigned", &format!("Booked hours you had for {} went back", q.name), Some(&format!("They belong to {}, whose cover has changed.", p.name))).await?; }
    }
    Ok(())
}
/// Lays a covered booking out again for other days, or as it was. False: somebody changed it since, so it stays.
async fn relay(tx: &mut Tx, p: &Plan, r: &Row, days: Option<(NaiveDate, NaiveDate)>) -> Result<bool> {
    let b = r.before["row"].clone(); if b.is_null() { return Ok(false); } unchain(tx, p, r).await?; if !untouched(tx, &r.after).await? { return Ok(false); } let Some(who) = id(&b["user_id"]) else { return Ok(false) }; let g = gross(tx, who, &b).await?;
    // What had come and gone when the plan was made was never part of it.
    let from = date(&r.before["from"]); let parts = match days { Some((a, z)) => cut(&b, who, &g, from.map_or(a, |f| f.max(a)), z, p.half_day, &shares(r)), None => { let by = b["measure"].as_str().unwrap_or("hours").to_string(); vec![Seg { user: Some(who), role: id(&b["job_role_id"]), start: date(&b["start_date"]).unwrap_or(p.start_date), end: date(&b["end_date"]).unwrap_or(p.start_date), amount: b[field_of(&by)].as_f64().unwrap_or(0.0), by }] } };
    let after = lay(tx, &b, &made(r), parts).await?; sqlx::query("update cover_pieces set after = $2 where id = $1").bind(r.id).bind(&after).execute(&mut *tx.c).await?; Ok(true)
}

// ───────────── carrying out ─────────────
/// Dated things move at once: bookings, meetings, new dates and who approves. Tasks move on the first day.
pub async fn carry(tx: &mut Tx, plan_id: Uuid) -> Result<()> {
    let p = plan(tx, plan_id).await?; let today = org(tx).await?.today; open_doors(tx, &p).await?; let last = p.end_date.unwrap_or(NaiveDate::MAX - Days::new(400));
    for r in rows(tx, p.id).await?.into_iter().filter(|r| r.state == "waiting") {
        match (r.kind.as_str(), r.choice.as_str()) {
            ("booking", _) => { let from = p.start_date.max(today); match booking(tx, r.object_id).await? { Some(b) if id(&b["user_id"]) == Some(p.user_id) => { let g = gross(tx, p.user_id, &b).await?; let after = lay(tx, &b, &[], cut(&b, p.user_id, &g, from, last, p.half_day, &shares(&r))).await?; state(tx, &r, "given", None, Some(&json!({"row": b, "from": from})), Some(&after)).await?; } _ => state(tx, &r, "gone", Some("The booking is no longer theirs"), None, None).await? } }
            ("task", "later") => { let was = cells(tx, r.object_id).await?; if let Some(d) = r.new_date { match attempt(tx, async |tx| search::set_due(tx, r.object_id, d).await).await? { None => { let now = cells(tx, r.object_id).await?; let (a, b) = differ(&was, &now); state(tx, &r, "given", None, Some(&json!({"cells": a})), Some(&json!({"cells": b}))).await?; } Some(e) => state(tx, &r, "left", Some(&e), None, None).await? } } }
            ("meeting", _) => { let Some(to) = r.to_ids.first() else { continue }; let old: Option<(Option<Uuid>, Vec<Uuid>)> = sqlx::query_as("select owner_id, attendee_ids from activities where id = $1 and deleted_at is null for update").bind(r.object_id).fetch_optional(&mut *tx.c).await?;
                match old { Some((o, l)) if o == Some(p.user_id) => { let now: Vec<Uuid> = l.iter().filter(|x| **x != p.user_id && *x != to).copied().collect(); let v = json!({"owner_id": to, "attendee_ids": now}); match attempt(tx, async |tx| crud::update(tx, crud::resource("activities")?, r.object_id, v.clone()).await).await? { None => state(tx, &r, "given", None, Some(&json!({"owner_id": o, "attendee_ids": l})), Some(&v)).await?, Some(e) => state(tx, &r, "left", Some(&e), None, None).await? } } _ => state(tx, &r, "gone", Some("The meeting is no longer theirs"), None, None).await? } }
            ("approvals", _) => { let Some(to) = r.to_ids.first() else { continue }; let old: Option<Uuid> = sqlx::query_scalar("update stand_ins set deleted_at = now() where user_id = $1 and deleted_at is null returning id").bind(p.user_id).fetch_optional(&mut *tx.c).await?;
                let new: Uuid = sqlx::query_scalar("insert into stand_ins (user_id, stand_in_id, start_date, end_date) values ($1, $2, $3, $4) returning id").bind(p.user_id).bind(to).bind(p.start_date).bind(p.end_date).fetch_one(&mut *tx.c).await?; state(tx, &r, "given", None, Some(&json!({"stand_in": old})), Some(&json!({"stand_in": new}))).await?; }
            _ => {}
        }
    }
    sqlx::query("update cover_plans set status = 'planned', applied_at = now() where id = $1").bind(p.id).execute(&mut *tx.c).await?; tell(tx, &p).await?;
    if ready(tx, &p, today).await? { start(tx, p.id).await?; } Ok(())
}
/// Work only changes hands when the person really goes: not while their time off waits for a yes.
async fn ready(tx: &mut Tx, p: &Plan, today: NaiveDate) -> Result<bool> { if p.start_date > today { return Ok(false); } match p.time_off_id { Some(t) => Ok(sqlx::query_scalar::<_, bool>("select exists (select 1 from time_off where id = $1 and status = 'approved' and deleted_at is null)").bind(t).fetch_one(&mut *tx.c).await?), None => Ok(true) } }
async fn cells(tx: &mut Tx, item: Uuid) -> Result<Map<String, Value>> { match sqlx::query_scalar("select cells from items where id = $1 and deleted_at is null for update").bind(item).fetch_optional(&mut *tx.c).await? { Some(Value::Object(m)) => Ok(m), _ => Ok(Map::new()) } }
/// What differs, as (before, after).
fn differ(a: &Map<String, Value>, b: &Map<String, Value>) -> (Value, Value) { let k: HashSet<&String> = a.keys().chain(b.keys()).filter(|k| a.get(*k) != b.get(*k)).collect(); let of = |m: &Map<String, Value>| Value::Object(k.iter().map(|k| (k.to_string(), m.get(*k).cloned().unwrap_or(Value::Null))).collect()); (of(a), of(b)) }

pub async fn start(tx: &mut Tx, plan_id: Uuid) -> Result<()> {
    let p = plan(tx, plan_id).await?; let mut left = 0;
    for r in rows(tx, p.id).await?.into_iter().filter(|r| r.state == "waiting") { left += give(tx, &p, &r).await? as usize; }
    sqlx::query("update cover_plans set status = case when for_good then 'ended' else 'active' end, started_at = coalesce(started_at, now()), ended_at = case when for_good then now() end where id = $1").bind(p.id).execute(&mut *tx.c).await?;
    audit(tx, "cover_started", "cover_plan", p.id, &p.name, json!({"user_id": p.user_id, "person": p.name, "start_date": p.start_date, "end_date": p.end_date, "for_good": p.for_good})).await?;
    if left > 0 { let l = deciders(tx, &p).await?; say(tx, &p, &l, "assigned", &format!("{left} of {}'s tasks could not be handed over", p.name), Some("Open the plan to see why.")).await?; } Ok(())
}
/// One task, repeating task or record. True when it stayed although it shouldn't have.
async fn give(tx: &mut Tx, p: &Plan, r: &Row) -> Result<bool> {
    match r.kind.as_str() {
        "task" => {
            match search::finished(tx, r.object_id).await? { None => { state(tx, r, "gone", Some("It was deleted"), None, None).await?; return Ok(false) } Some(true) => { state(tx, r, "finished", Some("Finished before cover began"), None, None).await?; return Ok(false) } _ => {} }
            let was = cells_with(&search::people_cells(tx, r.object_id).await?, p.user_id); if was.is_empty() { state(tx, r, "gone", Some("Somebody else has it already"), None, None).await?; return Ok(false); }
            // Access can have ended between planning and the first day.
            for u in &r.to_ids { let Some(w) = member(tx, *u).await? else { state(tx, r, "left", Some("The colleague has left"), None, None).await?; return Ok(true) }; let me = become_who(tx, w).await?; let ok = async { let b = items::board_of(tx, r.object_id).await?; crate::platform::need_board_editor(tx, b).await }.await; become_who(tx, me).await?; if ok.is_err() { state(tx, r, "left", Some("The colleague can't work on this board"), None, None).await?; return Ok(true); } }
            let new: Map<String, Value> = was.iter().map(|(k, v)| (k.clone(), swap(v, &[p.user_id], &r.to_ids))).collect();
            match attempt(tx, async |tx| items::update(tx, r.object_id, json!({"cells": new})).await).await? { Some(e) => { state(tx, r, "left", Some(&e), None, None).await?; Ok(true) } None => { let now = search::people_cells(tx, r.object_id).await?; let now: Map<String, Value> = was.keys().map(|k| (k.clone(), now.get(k).cloned().unwrap_or(Value::Null))).collect(); state(tx, r, "given", None, Some(&json!({"cells": was})), Some(&json!({"cells": now}))).await?; Ok(false) } }
        }
        "recurring" => {
            let old: Option<(Value, Option<Uuid>)> = sqlx::query_as("select template, created_by from recurring_rules where id = $1 and deleted_at is null for update").bind(r.object_id).fetch_optional(&mut *tx.c).await?; let Some((mut t, by)) = old else { state(tx, r, "gone", Some("It was deleted"), None, None).await?; return Ok(false) };
            let was = cells_with(t["cells"].as_object().unwrap_or(&Map::new()), p.user_id); for (k, v) in &was { t["cells"][k] = swap(v, &[p.user_id], &r.to_ids); }
            if !was.is_empty() && let Some(e) = attempt(tx, async |tx| crud::update(tx, crud::resource("recurring_rules")?, r.object_id, json!({"template": t})).await).await? { state(tx, r, "left", Some(&e), None, None).await?; return Ok(true); }
            // It runs in the name of whoever set it up, and that ends with them.
            if p.for_good && by == Some(p.user_id) { sqlx::query("update recurring_rules set created_by = $2 where id = $1").bind(r.object_id).bind(r.to_ids.first()).execute(&mut *tx.c).await?; }
            let now: Map<String, Value> = was.keys().map(|k| (k.clone(), t["cells"][k].clone())).collect(); state(tx, r, "given", None, Some(&json!({"cells": was, "created_by": by})), Some(&json!({"cells": now}))).await?; Ok(false)
        }
        k => {
            let Some(kind) = handover::KINDS.iter().find(|x| x.0 == k) else { return Ok(false) }; let to = r.to_ids.first().copied(); let whose = if k == "people_profiles" { sqlx::query_scalar::<_, Uuid>("select user_id from people_profiles where id = $1").bind(r.object_id).fetch_optional(&mut *tx.c).await? } else { None };
            // Nobody becomes their own manager.
            let v = json!({kind.1: if whose.is_some() && whose == to { None } else { to }}); let now: Option<Option<Uuid>> = sqlx::query_scalar(&format!("select {} from {k} where id = $1 and deleted_at is null", kind.1)).bind(r.object_id).fetch_optional(&mut *tx.c).await?;
            if now.flatten() != Some(p.user_id) { state(tx, r, "gone", Some("Somebody else has it already"), None, None).await?; return Ok(false); }
            match attempt(tx, async |tx| crud::update(tx, crud::resource(kind.0)?, r.object_id, v.clone()).await).await? { None => { state(tx, r, "given", None, Some(&json!({kind.1: p.user_id})), Some(&v)).await?; Ok(false) } Some(e) => { state(tx, r, "left", Some(&e), None, None).await?; Ok(true) } }
        }
    }
}
/// A task that a covered rule made while the person was away: it is theirs, so it goes back with the rest.
pub async fn made_by_rule(tx: &mut Tx, rule: Uuid, item: Uuid) -> Result<()> {
    let l: Vec<(Uuid, Uuid, Vec<Uuid>, Value)> = sqlx::query_as("select l.id, l.user_id, c.to_ids, c.before from cover_pieces c join cover_plans l on l.id = c.plan_id where c.object_id = $1 and c.kind = 'recurring' and c.state = 'given' and l.status = 'active' and c.deleted_at is null and l.deleted_at is null").bind(rule).fetch_all(&mut *tx.c).await?;
    for (plan, _, to, before) in l { let now = search::people_cells(tx, item).await?; let was = before["cells"].as_object().cloned().unwrap_or_default(); let now: Map<String, Value> = was.keys().map(|k| (k.clone(), now.get(k).cloned().unwrap_or(Value::Null))).collect();
        sqlx::query("insert into cover_pieces (plan_id, kind, object_type, object_id, choice, to_ids, state, before, after) values ($1, 'task', 'item', $2, 'give', $3, 'given', $4, $5) on conflict do nothing").bind(plan).bind(item).bind(&to).bind(json!({"cells": was})).bind(json!({"cells": now})).execute(&mut *tx.c).await?; }
    Ok(())
}

// ───────────── coming back ─────────────
/// People who have it now on behalf of those it was given to, because they went away themselves: (their piece, whom it was given on to).
async fn chain(tx: &mut Tx, r: &Row, plan: Uuid) -> Result<Vec<(Uuid, Vec<Uuid>)>> { Ok(sqlx::query_as("select c.id, c.to_ids from cover_pieces c join cover_plans l on l.id = c.plan_id where c.object_id = $1 and c.plan_id <> $2 and c.kind = $3 and c.state = 'given' and c.choice = 'give' and l.status = 'active' and l.user_id = any($4) and c.deleted_at is null").bind(r.object_id).bind(plan).bind(&r.kind).bind(&r.to_ids).fetch_all(&mut *tx.c).await?) }
/// The cells with the person in their place again, or nothing if somebody has reassigned it meanwhile.
fn back(p: &Plan, r: &Row, now: &Map<String, Value>, on: &[Uuid]) -> Map<String, Value> {
    let mut out = Map::new(); let mut all = r.to_ids.clone(); all.extend(on);
    for (k, was) in r.before["cells"].as_object().into_iter().flatten() {
        let cur = now.get(k).cloned().unwrap_or(Value::Null); let left = &r.after["cells"][k]; let blank = |v: &Value| v.as_array().is_none_or(Vec::is_empty);
        if cur == *left || blank(&cur) && blank(left) { out.insert(k.clone(), was.clone()); continue; }
        // Whoever was on it before stays; only those who came for the cover go.
        let came: Vec<Uuid> = all.iter().filter(|u| !names(was, **u) && names(&cur, **u)).copied().collect(); if came.is_empty() { continue; } let v = swap(&cur, &came, &[p.user_id]); if v != cur { out.insert(k.clone(), v); }
    }
    out
}
#[derive(Clone, Copy, PartialEq)] pub enum Why { /** The last day is over. */ Over, /** They are back sooner. */ Early, /** As if it had never been. */ Undo }
async fn take_back(tx: &mut Tx, p: &Plan, r: &Row, why: Why, today: NaiveDate) -> Result<()> {
    const KEPT: &str = "Changed since, so it stays as it is"; let on: Vec<(Uuid, Vec<Uuid>)> = if matches!(r.kind.as_str(), "task" | "recurring") { chain(tx, r, p.id).await? } else { vec![] }; let others: Vec<Uuid> = on.iter().flat_map(|x| x.1.clone()).collect();
    match (r.kind.as_str(), r.choice.as_str()) {
        ("task", "later") => if why == Why::Undo { let now = cells(tx, r.object_id).await?; let same = r.after["cells"].as_object().is_some_and(|m| m.iter().all(|(k, v)| now.get(k).unwrap_or(&Value::Null) == v)); let e = if same { attempt(tx, async |tx| items::update(tx, r.object_id, json!({"cells": r.before["cells"]})).await).await? } else { Some(KEPT.into()) }; state(tx, r, if e.is_none() { "back" } else { "left" }, e.as_deref(), None, None).await?; } else { state(tx, r, "finished", None, None, None).await?; },
        ("task", _) => match search::finished(tx, r.object_id).await? {
            None => state(tx, r, "gone", Some("It was deleted"), None, None).await?, Some(true) if why != Why::Undo => state(tx, r, "finished", None, None, None).await?,
            _ => { let now = search::people_cells(tx, r.object_id).await?; let new = back(p, r, &now, &others); if new.is_empty() { return state(tx, r, "left", Some("Somebody else has it now"), None, None).await; }
                match attempt(tx, async |tx| items::update(tx, r.object_id, json!({"cells": new})).await).await? { None => { state(tx, r, "back", None, None, None).await?; for (x, _) in &on { sqlx::query("update cover_pieces set state = 'gone', why = 'Went back to whom it belongs' where id = $1").bind(x).execute(&mut *tx.c).await?; } } Some(e) => state(tx, r, "left", Some(&e), None, None).await? } }
        },
        ("recurring", _) => { let t: Option<Value> = sqlx::query_scalar("select template from recurring_rules where id = $1 and deleted_at is null for update").bind(r.object_id).fetch_optional(&mut *tx.c).await?; let Some(mut t) = t else { return state(tx, r, "gone", Some("It was deleted"), None, None).await };
            let new = back(p, r, t["cells"].as_object().unwrap_or(&Map::new()), &others); let mine = r.before["cells"].as_object().is_some_and(|m| !m.is_empty()); if new.is_empty() && mine { return state(tx, r, "left", Some(KEPT), None, None).await; } for (k, v) in new { t["cells"][k] = v; }
            let e = if mine { attempt(tx, async |tx| crud::update(tx, crud::resource("recurring_rules")?, r.object_id, json!({"template": t})).await).await? } else { None }; if e.is_none() && p.for_good && id(&r.before["created_by"]) == Some(p.user_id) { sqlx::query("update recurring_rules set created_by = $2 where id = $1 and created_by = $3").bind(r.object_id).bind(p.user_id).bind(r.to_ids.first()).execute(&mut *tx.c).await?; }
            state(tx, r, if e.is_none() { "back" } else { "left" }, e.as_deref(), None, None).await?; for (x, _) in &on { sqlx::query("update cover_pieces set state = 'gone', why = 'Went back to whom it belongs' where id = $1").bind(x).execute(&mut *tx.c).await?; } }
        ("booking", _) => { let last = today - Days::new(1); let ok = match why { Why::Over => { return state(tx, r, "finished", None, None, None).await } Why::Undo => relay(tx, p, r, None).await?, Why::Early if last < p.start_date.max(date(&r.before["from"]).unwrap_or(p.start_date)) => relay(tx, p, r, None).await?, Why::Early => relay(tx, p, r, Some((p.start_date, last))).await? }; state(tx, r, if ok { "back" } else { "left" }, (!ok).then_some(KEPT), None, None).await? }
        ("meeting", _) => { let now: Option<(Option<Uuid>, Option<DateTime<Utc>>)> = sqlx::query_as("select owner_id, starts_at from activities where id = $1 and deleted_at is null for update").bind(r.object_id).fetch_optional(&mut *tx.c).await?; match now { None => state(tx, r, "gone", Some("It was called off"), None, None).await?, Some((_, Some(s))) if why != Why::Undo && s < Utc::now() => state(tx, r, "finished", None, None, None).await?, Some((o, _)) if o == r.to_ids.first().copied() => { let e = attempt(tx, async |tx| crud::update(tx, crud::resource("activities")?, r.object_id, r.before.clone()).await).await?; state(tx, r, if e.is_none() { "back" } else { "left" }, e.as_deref(), None, None).await? } _ => state(tx, r, "left", Some(KEPT), None, None).await? } }
        ("approvals", _) => { let ours = id(&r.after["stand_in"]); let n = sqlx::query("update stand_ins set deleted_at = now() where id = $1 and deleted_at is null").bind(ours).execute(&mut *tx.c).await?.rows_affected(); if n > 0 && let Some(old) = id(&r.before["stand_in"]) { sqlx::query("update stand_ins set deleted_at = null where id = $1 and coalesce(end_date, 'infinity') >= org_today()").bind(old).execute(&mut *tx.c).await?; } state(tx, r, if n > 0 { "back" } else { "left" }, (n == 0).then_some(KEPT), None, None).await? }
        (k, _) => { let Some(kind) = handover::KINDS.iter().find(|x| x.0 == k) else { return Ok(()) }; let now: Option<Option<Uuid>> = sqlx::query_scalar(&format!("select {} from {k} where id = $1 and deleted_at is null for update", kind.1)).bind(r.object_id).fetch_optional(&mut *tx.c).await?; let same = now.is_some_and(|n| json!(n) == r.after[kind.1]); let e = if same { attempt(tx, async |tx| crud::update(tx, crud::resource(kind.0)?, r.object_id, r.before.clone()).await).await? } else { Some(KEPT.into()) }; state(tx, r, if e.is_none() { "back" } else { "left" }, e.as_deref(), None, None).await? }
    }
    Ok(())
}
/// Ends a plan. Doing it twice changes nothing: only what is still given away goes back.
pub async fn finish(tx: &mut Tx, p: &Plan, why: Why) -> Result<()> {
    let today = org(tx).await?.today; for r in rows(tx, p.id).await? { match r.state.as_str() { "given" => take_back(tx, p, &r, why, today).await?, "waiting" => state(tx, &r, "gone", Some("Cover ended before it began"), None, None).await?, _ => {} } }
    close_doors(tx, p).await?; let early = today.checked_sub_days(Days::new(1)).unwrap_or(today).max(p.start_date);
    sqlx::query("update cover_plans set status = $2, ended_at = now(), end_date = case when for_good or $3::date is null then end_date else least(end_date, $3) end where id = $1").bind(p.id).bind(if why == Why::Undo { "undone" } else { "ended" }).bind((why == Why::Early).then_some(early)).execute(&mut *tx.c).await?;
    audit(tx, if why == Why::Undo { "cover_undone" } else { "cover_ended" }, "cover_plan", p.id, &p.name, json!({"user_id": p.user_id, "person": p.name, "start_date": p.start_date, "end_date": p.end_date, "early": why == Why::Early})).await?;
    let to = helpers(tx, p.id).await?; match why { Why::Undo => say(tx, p, &to, "assigned", &format!("You no longer cover for {}", p.name), Some("The plan was taken back.")).await?, Why::Early => say(tx, p, &to, "assigned", &format!("{} is back", p.name), Some("What isn't finished went back to them.")).await?, Why::Over => {} }
    if why != Why::Undo && p.started_at.is_some() { let (_, words) = result(tx, p).await?; say(tx, p, &[p.user_id], "assigned", "Your work is back with you", Some(&words)).await?; } Ok(())
}
/// What became of everything, in numbers and in a sentence.
pub async fn result(tx: &mut Tx, p: &Plan) -> Result<(Value, String)> {
    let l = rows(tx, p.id).await?; let n = |k: &str| l.iter().filter(|r| r.kind == "task" && r.choice != "later" && r.state == k).count(); let ids: Vec<Uuid> = l.iter().filter(|r| r.kind == "task").map(|r| r.object_id).collect(); let on: Vec<Uuid> = l.iter().filter_map(|r| id(&r.before["row"]["project_id"])).collect(); let who: HashSet<Uuid> = l.iter().flat_map(|r| r.to_ids.clone()).collect();
    let minutes: i64 = sqlx::query_scalar("select coalesce(sum(minutes), 0)::bigint from time_entries where deleted_at is null and status <> 'planned' and user_id = any($1) and (item_id = any($2) or project_id = any($3)) and date between $4 and coalesce($5, org_today())").bind(who.iter().copied().collect::<Vec<_>>()).bind(&ids).bind(&on).bind(p.start_date).bind(p.end_date).fetch_one(&mut *tx.c).await?;
    let (done, back, left) = (n("finished"), n("back"), n("left")); let h = r2(minutes as f64 / 60.0); let mut s = vec![]; if done > 0 { s.push(format!("{done} finished")); }
    if back > 0 { s.push(format!("{back} back with you")); }
    if left > 0 { s.push(format!("{left} stayed with somebody else")); }
    if h > 0.0 { s.push(format!("{h} h worked on them")); }
    Ok((json!({"finished": done, "back": back, "stayed": left, "worked_hours": h}), if s.is_empty() { "Nothing had to be done.".into() } else { format!("Tasks: {}.", s.join(", ")) }))
}

/// Other days for a plan that is under way or still to come: longer, shorter, or moved.
pub async fn shift(tx: &mut Tx, p: &Plan, start: NaiveDate, end: NaiveDate, half: bool) -> Result<()> {
    let today = org(tx).await?.today; if end < today { return finish(tx, p, Why::Early).await; }
    if (p.start_date, p.end_date, p.half_day) == (start, Some(end), half) { return Ok(()); }
    let q = Plan { start_date: start, end_date: Some(end), half_day: half, ..p.clone() }; let again = p.status == "active" && start > today;
    sqlx::query("update cover_plans set start_date = $2, end_date = $3, half_day = $4, status = case when $5 then 'planned' else status end where id = $1").bind(p.id).bind(start).bind(end).bind(half).bind(again).execute(&mut *tx.c).await?; if p.status == "proposed" { return Ok(()); }
    for r in rows(tx, p.id).await?.into_iter().filter(|r| r.state == "given") {
        match r.kind.as_str() {
            "booking" => { let mut r = r; if p.status == "planned" { r.before["from"] = json!(start.max(today)); state(tx, &r, "given", None, Some(&r.before), None).await?; }
            if !relay(tx, &q, &r, Some((start, end))).await? { state(tx, &r, "left", Some("Changed since, so it stays as it is"), None, None).await?; } }
            "meeting" => { let at: Option<Option<DateTime<Utc>>> = sqlx::query_scalar("select starts_at from activities where id = $1").bind(r.object_id).fetch_optional(&mut *tx.c).await?; if let Some(d) = at.flatten().map(|a| a.date_naive()) && (d > end || d < start) { take_back(tx, p, &r, Why::Early, today).await?; } }
            "approvals" => { sqlx::query("update stand_ins set start_date = $2, end_date = $3 where id = $1 and deleted_at is null").bind(id(&r.after["stand_in"])).bind(start).bind(end).execute(&mut *tx.c).await?; }
            "task" | "recurring" if again && r.choice != "later" => { take_back(tx, p, &r, Why::Early, today).await?; sqlx::query("update cover_pieces set state = 'waiting' where id = $1 and state = 'back'").bind(r.id).execute(&mut *tx.c).await?; }
            _ => {}
        }
    }
    audit(tx, "cover_moved", "cover_plan", p.id, &p.name, json!({"user_id": p.user_id, "from": {"start_date": p.start_date, "end_date": p.end_date}, "to": {"start_date": start, "end_date": end}})).await?;
    let to = helpers(tx, p.id).await?; say(tx, &q, &to, "assigned", &format!("You cover for {} {} now", p.name, q.days()), Some("The days have changed.")).await?;
    if q.status == "planned" && ready(tx, &q, today).await? { self::start(tx, p.id).await?; } Ok(())
}
/// Time off that is moved, shortened, refused or taken back takes its cover along.
/// Boxed, because changing a record may lead back here.
pub fn time_off(tx: &mut Tx, id: Uuid, gone: bool) -> std::pin::Pin<Box<dyn Future<Output = Result<()>> + Send + '_>> { Box::pin(with_time_off(tx, id, gone)) }
async fn with_time_off(tx: &mut Tx, id_: Uuid, gone: bool) -> Result<()> {
    let l: Vec<Uuid> = sqlx::query_scalar("select id from cover_plans where time_off_id = $1 and status in ('proposed','planned','active') and deleted_at is null").bind(id_).fetch_all(&mut *tx.c).await?; if l.is_empty() { return Ok(()); }
    let t: (NaiveDate, NaiveDate, bool, String) = sqlx::query_as("select start_date, end_date, half_day, status from time_off where id = $1").bind(id_).fetch_one(&mut *tx.c).await?; let who = server(tx, tx.who.user); let me = become_who(tx, who).await?;
    let r = async { for x in l { let p = hold(tx, x).await?; if !p.live() { continue; }
    if gone || t.3 == "rejected" { if p.status == "proposed" { sqlx::query("update cover_plans set status = 'ended', ended_at = now() where id = $1").bind(x).execute(&mut *tx.c).await?; } else { finish(tx, &p, if p.status == "planned" { Why::Undo } else { Why::Early }).await?; } } else { shift(tx, &p, t.0, t.1, t.2).await?; let today = org(tx).await?.today; if p.status == "planned" && ready(tx, &p, today).await? && plan(tx, x).await?.status == "planned" { start(tx, x).await?; } } } Ok::<_, Error>(()) }.await; become_who(tx, me).await?; r
}

// ───────────── access ─────────────
async fn open_doors(tx: &mut Tx, p: &Plan) -> Result<()> {
    let mut l = p.opened.as_array().cloned().unwrap_or_default(); if l.is_empty() { return Ok(()); }
    for d in &mut l { let (Some(o), Some(u)) = (id(&d["id"]), id(&d["user_id"])) else { continue };
        if d["type"] == "board" { let had: Option<String> = sqlx::query_scalar("select access from board_members where board_id = $1 and user_id = $2").bind(o).bind(u).fetch_optional(&mut *tx.c).await?; d["had"] = json!(had); sqlx::query("insert into board_members (board_id, user_id, access) values ($1, $2, 'editor') on conflict (board_id, user_id) do update set access = 'editor' where board_members.access = 'viewer'").bind(o).bind(u).execute(&mut *tx.c).await?; let name = crate::platform::title_of(tx, "board", o).await?; crate::events::emit(tx, crate::events::Ev { verb: "members_changed", object_type: "board", object_id: o, board_id: Some(o), title: Some(&name), data: json!({"added": [u], "removed": [], "cover": p.id}) }).await?; }
        else { let v = crud::insert(tx, crud::resource("project_members")?, json!({"project_id": o, "user_id": u})).await?; d["row"] = v["id"].clone(); } }
    sqlx::query("update cover_plans set opened = $2 where id = $1").bind(p.id).bind(Value::Array(l)).execute(&mut *tx.c).await?; Ok(())
}
/// Doors opened for the cover close with it, unless somebody has given that access another meaning since.
async fn close_doors(tx: &mut Tx, p: &Plan) -> Result<()> {
    if p.for_good && p.status == "ended" && p.end_date.is_some() { return Ok(()); } let p = plan(tx, p.id).await?;
    for d in p.opened.as_array().into_iter().flatten() { let (Some(o), Some(u)) = (id(&d["id"]), id(&d["user_id"])) else { continue };
        // Another plan may still need it.
        let used: bool = sqlx::query_scalar("select exists (select 1 from cover_plans l, jsonb_array_elements(l.opened) x where l.id <> $1 and l.status in ('planned','active') and l.deleted_at is null and x->>'id' = $2 and x->>'user_id' = $3)").bind(p.id).bind(o.to_string()).bind(u.to_string()).fetch_one(&mut *tx.c).await?; if used { continue; }
        if d["type"] == "board" { match d["had"].as_str() { None => { sqlx::query("delete from board_members where board_id = $1 and user_id = $2 and access = 'editor'").bind(o).bind(u).execute(&mut *tx.c).await?; } Some("viewer") => { sqlx::query("update board_members set access = 'viewer' where board_id = $1 and user_id = $2 and access = 'editor'").bind(o).bind(u).execute(&mut *tx.c).await?; } _ => {} } }
        else if let Some(x) = id(&d["row"]) { attempt(tx, async |tx| crud::delete(tx, crud::resource("project_members")?, x).await).await?; } }
    Ok(())
}

// ───────────── telling people ─────────────
pub async fn helpers(tx: &mut Tx, plan: Uuid) -> Result<Vec<Uuid>> { Ok(sqlx::query_scalar("select distinct u from cover_pieces c, unnest(c.to_ids) u where c.plan_id = $1 and c.deleted_at is null").bind(plan).fetch_all(&mut *tx.c).await?) }
/// Whoever made or agreed to the plan, and otherwise the person's manager.
async fn deciders(tx: &mut Tx, p: &Plan) -> Result<Vec<Uuid>> { let boss: Option<Uuid> = sqlx::query_scalar("select manager_id from people_profiles where user_id = $1 and deleted_at is null").bind(p.user_id).fetch_optional(&mut *tx.c).await?.flatten(); let mut l: Vec<Uuid> = [p.created_by.filter(|c| *c != p.user_id), p.decided_by, boss].into_iter().flatten().collect(); if l.is_empty() { l = sqlx::query_scalar("select user_id from memberships where org_id = cur_org() and active and role in ('owner','admin') and user_id <> $1").bind(p.user_id).fetch_all(&mut *tx.c).await?; } Ok(l) }
async fn say(tx: &mut Tx, p: &Plan, to: &[Uuid], kind: &str, title: &str, body: Option<&str>) -> Result<()> { send(tx, to, Notice { kind, title, body, object_type: "cover_plan", object_id: p.id }, How { at: Some(&format!("/cover?plan={}", p.id)), ..Default::default() }).await?; Ok(()) }
/// What one of them takes, in a few words.
async fn takes(tx: &mut Tx, p: &Plan, u: Uuid) -> Result<String> {
    let l = rows(tx, p.id).await?; let mine: Vec<&Row> = l.iter().filter(|r| r.to_ids.contains(&u)).collect(); let n = |k: &str| mine.iter().filter(|r| r.kind == k).count(); let h: f64 = mine.iter().filter_map(|r| r.to_ids.iter().position(|x| *x == u).and_then(|i| r.hours.as_ref()?.get(i).copied())).sum(); let many = |n: usize, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
    let known = ["task", "booking", "meeting", "recurring", "approvals"]; let rest = mine.iter().filter(|r| !known.contains(&r.kind.as_str())).count(); let mut s = vec![]; if n("task") > 0 { s.push(many(n("task"), "task")); }
    if h > 0.0 { s.push(format!("{} booked hours", r2(h))); }
    if n("meeting") > 0 { s.push(many(n("meeting"), "meeting")); }
    if n("recurring") > 0 { s.push(many(n("recurring"), "recurring task")); }
    if n("approvals") > 0 { s.push("approvals".into()); }
    if rest > 0 { s.push(many(rest, "other thing")); } Ok(s.join(", "))
}
/// One notice for each of those who help, however much it is, and one for the person.
async fn tell(tx: &mut Tx, p: &Plan) -> Result<()> {
    let l = helpers(tx, p.id).await?; for u in &l { let what = takes(tx, p, *u).await?; let body = [Some(what), p.note.clone()].into_iter().flatten().collect::<Vec<_>>().join(". "); say(tx, p, &[*u], "assigned", &if p.for_good { format!("{}'s work is now yours", p.name) } else { format!("You cover for {} {}", p.name, p.days()) }, Some(&body)).await?; }
    if !p.for_good { let who: Option<String> = sqlx::query_scalar("select string_agg(name, ', ' order by name) from users where id = any($1)").bind(&l).fetch_one(&mut *tx.c).await?; if let Some(w) = who { say(tx, p, &[p.user_id], "assigned", "Your work is covered", Some(&format!("{w} {} over {}.", if l.len() == 1 { "takes" } else { "take" }, p.days()))).await?; } } Ok(())
}
/// Somebody's own proposal: the colleagues and the manager are asked, and either can say yes.
pub async fn ask(tx: &mut Tx, plan_id: Uuid) -> Result<()> {
    let p = plan(tx, plan_id).await?; for u in helpers(tx, p.id).await? { let what = takes(tx, &p, u).await?; say(tx, &p, &[u], "approval", &format!("{} asks you to cover {}", p.name, p.days()), Some(&what)).await?; }
    let boss: Option<Uuid> = sqlx::query_scalar("select manager_id from people_profiles where user_id = $1 and deleted_at is null").bind(p.user_id).fetch_optional(&mut *tx.c).await?.flatten(); if let Some(b) = boss { say(tx, &p, &[b], "approval", &format!("{} proposes who covers for them", p.name), Some(&p.days())).await?; } Ok(())
}
/// Says yes to a proposal. A manager's yes is enough; otherwise everybody who is asked has to agree.
pub async fn accept(tx: &mut Tx, id: Uuid) -> Result<()> {
    let p = hold(tx, id).await?; if p.status != "proposed" { return Err(Error::Conflict("This was decided already".into())); } let me = tx.who.uid()?; let to = helpers(tx, id).await?;
    let boss = me != p.user_id && matches!(work::reach(tx, p.user_id).await, Ok(work::Reach::All)); if !boss && !to.contains(&me) { return Err(Error::Forbidden("The colleagues who are asked or a manager decide about this".into())); }
    let mut yes = p.said_yes.clone(); if to.contains(&me) && !yes.contains(&me) { yes.push(me); } let all = boss || to.iter().all(|t| yes.contains(t)); sqlx::query("update cover_plans set said_yes = $2, decided_by = case when $3 then $4 end where id = $1").bind(id).bind(&yes).bind(all).bind(me).execute(&mut *tx.c).await?; if !all { return Ok(()); }
    if p.end_date.is_some_and(|z| z < p.start_date) || p.end_date.is_some_and(|z| z < Utc::now().date_naive() - Days::new(1)) { return field("end_date", "These days are over"); }
    let who = server(tx, p.created_by); let was = become_who(tx, who).await?; let r = carry(tx, id).await; become_who(tx, was).await?; r?; audit(tx, "cover_accepted", "cover_plan", id, &p.name, json!({"user_id": p.user_id})).await?; Ok(())
}
pub async fn decline(tx: &mut Tx, id: Uuid, note: Option<&str>) -> Result<()> {
    let p = hold(tx, id).await?; if p.status != "proposed" { return Err(Error::Conflict("This was decided already".into())); } let me = tx.who.uid()?; let to = helpers(tx, id).await?; let boss = matches!(work::reach(tx, p.user_id).await, Ok(work::Reach::All));
    if !boss && me != p.user_id && !to.contains(&me) { return Err(Error::Forbidden("The colleagues who are asked or a manager decide about this".into())); }
    sqlx::query("update cover_plans set status = 'declined', decided_by = $2, ended_at = now() where id = $1").bind(id).bind(me).execute(&mut *tx.c).await?; audit(tx, "cover_declined", "cover_plan", id, &p.name, json!({"user_id": p.user_id})).await?;
    if me != p.user_id { let name: String = sqlx::query_scalar("select name from users where id = $1").bind(me).fetch_one(&mut *tx.c).await?; let who = server(tx, Some(me)); let was = become_who(tx, who).await?; let r = say(tx, &p, &[p.user_id], "approval", &format!("{name} can't cover for you"), note.or(Some("Ask somebody else."))).await; become_who(tx, was).await?; r?; } Ok(())
}

// ───────────── every minute ─────────────
/// Begins what begins today and ends what is over. Each plan is a transaction of its own that claims its row, so two servers can run this and nothing happens twice.
pub async fn run_due(app: &App) -> Result<usize> {
    let mut all = Tx::all_orgs(&app.pool).await?; let l: Vec<(Uuid, Uuid)> = sqlx::query_as("select org_id, id from cover_plans where deleted_at is null and (status = 'planned' and start_date <= current_date + 1 or status = 'active' and end_date <= current_date + 1) order by end_date nulls last, id").fetch_all(&mut *all).await?; drop(all); let mut n = 0;
    for (org_id, x) in l {
        let r = async { let mut tx = Tx::begin(&app.pool, Who::system(org_id, "handover")).await?; let free: Option<Uuid> = sqlx::query_scalar("select id from cover_plans where id = $1 and status in ('planned','active') for update skip locked").bind(x).fetch_optional(&mut *tx.c).await?; if free.is_none() { return Ok(false); }
            let p = plan(&mut tx, x).await?; let today = org(&mut tx).await?.today; let who = server(&tx, p.created_by); become_who(&mut tx, who).await?;
            if p.end_date.is_some_and(|z| z < today) { let never = p.status == "planned" && !ready(&mut tx, &p, today).await?; finish(&mut tx, &p, if never { Why::Undo } else { Why::Over }).await?; } else if p.status == "planned" && ready(&mut tx, &p, today).await? { start(&mut tx, x).await?; } else { return Ok(false); } tx.commit().await?; Ok::<_, Error>(true) }.await;
        match r { Ok(did) => n += did as usize, Err(e) => tracing::error!(%org_id, plan = %x, error = ?e, "cover plan failed") }
    }
    Ok(n)
}
