//! From what somebody chose to a plan that is stored and carried out: checking it, showing what it would do, and saving it.
use super::{super::{rates, util::*}, moves, team::{self, Team}, work::{self, Period, Piece, Reach, r2}};
use crate::{ctx::Tx, error::{Error, Result, field}, platform::{audit, become_who}};
use chrono::NaiveDate;
use keystead_core::caps::{Access, Module};
use rust_decimal::{Decimal, prelude::ToPrimitive};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;
use uuid::Uuid;

#[derive(Clone, Debug, Deserialize, Serialize)] #[serde(deny_unknown_fields)] pub struct To { pub user_id: Uuid, #[serde(default)] pub hours: Option<f64> }
/// What is to happen with one piece. Whatever isn't named stays with the person.
#[derive(Clone, Debug, Deserialize, Serialize)] #[serde(deny_unknown_fields)] pub struct Choice {
    pub key: String, /** give, keep, later or open */ pub choice: String, #[serde(default)] pub to: Vec<To>, /** The role it stays open for. */ #[serde(default)] pub role_id: Option<Uuid>, /** The new date of a task that can wait. */ #[serde(default)] pub date: Option<NaiveDate>,
}
impl Choice { pub fn give(key: &str, to: Vec<(Uuid, Option<f64>)>) -> Self { Choice { key: key.into(), choice: "give".into(), to: to.into_iter().map(|t| To { user_id: t.0, hours: t.1 }).collect(), role_id: None, date: None } } }

#[derive(Clone, Debug, Default, Deserialize)] #[serde(default, deny_unknown_fields)] pub struct Ask {
    pub user_id: Option<Uuid>, pub start_date: Option<NaiveDate>, pub end_date: Option<NaiveDate>, pub for_good: bool, pub half_day: bool, pub time_off_id: Option<Uuid>, pub pieces: Vec<Choice>, pub note: Option<String>, /** Let people into boards and projects they need for it. */ pub add_access: bool,
    /** Only these, when suggesting. */ pub keys: Option<Vec<String>>, /** The one to list people for. */ pub key: Option<String>,
}
impl Ask {
    /// The dates come from the time off, unless they are given.
    pub async fn period(&self, tx: &mut Tx) -> Result<Period> {
        if let Some(t) = self.time_off_id {
            let row: Option<(Uuid, NaiveDate, NaiveDate, bool, String)> = sqlx::query_as("select user_id, start_date, end_date, half_day, status from time_off where id = $1 and deleted_at is null").bind(t).fetch_optional(&mut *tx.c).await?;
            let Some((user, a, z, half, status)) = row else { return Err(crate::error::not_found("Time off")) }; if self.user_id.is_some_and(|u| u != user) { return field("time_off_id", "That is somebody else's time off"); }
            if status == "rejected" { return field("time_off_id", "This time off was rejected"); }
            return work::period(tx, user, a, Some(z), half).await;
        }
        let user = match self.user_id { Some(u) => u, None => tx.who.uid()? }; let today = org(tx).await?.today;
        if self.for_good { if self.end_date.is_some() { return field("end_date", "Handing over for good has no last day"); } return work::period(tx, user, self.start_date.unwrap_or(today), None, false).await; }
        let Some(z) = self.end_date.or(self.start_date) else { return field("start_date", "Choose the days, or hand over for good") }; work::period(tx, user, self.start_date.unwrap_or(today), Some(z), self.half_day).await
    }
}

/// A choice beside the piece it is about, with everything filled in.
#[derive(Clone, Debug)] pub struct Chosen { at: usize, pub piece: Piece, pub choice: String, pub to: Vec<(Uuid, Option<f64>)>, pub role: Option<Uuid>, pub date: Option<NaiveDate> }
#[derive(Debug)] pub struct Wrong { at: usize, key: String, field: &'static str, message: String, gone: bool }
impl Wrong { fn json(&self) -> Value { json!({"key": self.key, "field": self.field, "message": self.message}) } }

/// Compares the choices with what there is. What is wrong is collected, so a page can show all of it at once.
pub fn sort_out(list: &[Piece], choices: &[Choice], p: &Period) -> (Vec<Chosen>, Vec<Wrong>) {
    let (mut out, mut wrong, mut seen): (Vec<Chosen>, Vec<Wrong>, HashSet<&str>) = (vec![], vec![], HashSet::new());
    for (at, c) in choices.iter().enumerate() {
        let mut no = |field: &'static str, message: String| wrong.push(Wrong { at, key: c.key.clone(), field, message, gone: false });
        if !seen.insert(&c.key) { no("key", "This is in the list twice".into()); continue; }
        if c.choice == "keep" { continue; }
        let Some(x) = list.iter().find(|x| x.key == c.key) else { wrong.push(Wrong { at, key: c.key.clone(), field: "key", message: "This isn't waiting for cover any more. Look again.".into(), gone: true }); continue };
        if !["give", "later", "open"].contains(&c.choice.as_str()) { no("choice", "Use give, keep, later or open".into()); continue; }
        if !x.may.contains(&c.choice.as_str()) { no("choice", x.why.clone().unwrap_or_else(|| match c.choice.as_str() { "later" => "Only tasks with a date can wait".into(), "open" => "Only tasks and booked hours can stay open".into(), _ => "This can't be given away".into() })); continue; }
        let mut to = vec![];
        match c.choice.as_str() {
            "give" => {
                if c.to.is_empty() { no("to", "Choose who takes it".into()); continue; }
                if c.to.len() > 1 && !matches!(x.kind, "task" | "booking") { no("to", "Only one person can take this".into()); continue; }
                if c.to.len() > 10 { no("to", "Share it between up to ten people".into()); continue; }
                if c.to.iter().any(|t| t.user_id == p.user) { no("to", "Choose somebody else".into()); continue; }
                if c.to.iter().map(|t| t.user_id).collect::<HashSet<_>>().len() < c.to.len() { no("to", "Somebody is named twice".into()); continue; }
                if x.kind == "booking" {
                    let need = x.hours.unwrap_or(0.0); let said: f64 = c.to.iter().filter_map(|t| t.hours).sum(); let open = c.to.iter().filter(|t| t.hours.is_none()).count();
                    if c.to.iter().any(|t| t.hours.is_some_and(|h| !h.is_finite() || h < 0.01)) || said > need + 0.011 || open > 0 && need - said < 0.01 { no("hours", format!("There are {} hours to share", r2(need))); continue; }
                    let each = if open > 0 { (need - said) / open as f64 } else { 0.0 }; to = c.to.iter().map(|t| (t.user_id, Some(r2(t.hours.unwrap_or(each))))).collect();
                } else { to = c.to.iter().map(|t| (t.user_id, None)).collect(); }
            }
            "later" => match (c.date, p.to) { (None, _) => { no("date", "Choose the new date".into()); continue; } (Some(d), Some(z)) if d <= z => { no("date", format!("Choose a day after {}", day(z))); continue; } _ => {} },
            _ => {}
        }
        out.push(Chosen { at, piece: x.clone(), choice: c.choice.clone(), to, role: c.role_id, date: c.date });
    }
    (out, wrong)
}
pub fn day(d: NaiveDate) -> String { d.format("%-d %B %Y").to_string() }

/// Whether the people named can take what they are given, and who has to be let in first.
fn people(t: &Team, chosen: &[Chosen], p: &Period) -> (Vec<Wrong>, Vec<Value>) {
    let (mut wrong, mut doors): (Vec<Wrong>, Vec<Value>) = (vec![], vec![]);
    for c in chosen { let at = c.at; for (u, _) in &c.to {
        let mut no = |message: String| wrong.push(Wrong { at, key: c.piece.key.clone(), field: "to", message, gone: false });
        let Some(i) = t.at(*u) else { no("Choose an active colleague who may change work".into()); continue }; let m = &t.mates[i]; let (a, z) = c.piece.span(p);
        if let Some(w) = t.never(m, &c.piece) { no(format!("{}: {}", m.name, low(&w))); continue; }
        if !p.for_good() && !m.works(a, z) { no(format!("{} is away or doesn't work in these days", m.name)); continue; }
        if p.for_good() && c.piece.kind == "booking" && !m.works(a, z) { no(format!("{} doesn't work on any of these days", m.name)); continue; }
        if let Some(s) = t.shut(m, &c.piece) { let d = json!({"user_id": m.id, "name": m.name, "object_type": s.object_type, "object_id": s.object, "title": s.title, "why": s.why, "may_add": s.may_add}); if !doors.contains(&d) { doors.push(d); } }
    } }
    (wrong, doors)
}
fn low(s: &str) -> String { let mut c = s.chars(); c.next().map_or(String::new(), |f| f.to_lowercase().chain(c).collect()) }

/// What the period would earn and cost differently, in total. Only for people who may see money.
async fn money(tx: &mut Tx, p: &Period, chosen: &[Chosen]) -> Result<Option<Value>> {
    if !tx.who.can(Module::Finance, Access::Read) { return Ok(None); }
    let mut w = vec![]; let mut hours = vec![];
    for c in chosen.iter().filter(|c| c.piece.kind == "booking" && c.choice == "give") { let on = c.piece.span(p).0; for (u, h) in &c.to { for who in [p.user, *u] { w.push(rates::Work { user: Some(who), role: c.piece.role, project: c.piece.project.as_ref().map(|x| x.0), company: c.piece.company, work_type: None, on }); } hours.push((c.piece.project.as_ref().map(|x| x.0), Decimal::from_f64_retain(h.unwrap_or(0.0)).unwrap_or_default().round_dp(2))); } }
    if w.is_empty() { return Ok(None); }
    let sold: HashSet<Uuid> = sqlx::query_scalar("select id from projects where id = any($1) and billing = 'time_materials'").bind(hours.iter().filter_map(|h| h.0).collect::<Vec<_>>()).fetch_all(&mut *tx.c).await?.into_iter().collect();
    let r = rates::resolve_many(tx, &w).await?; let (mut price, mut cost) = (Decimal::ZERO, Decimal::ZERO);
    for (i, (pr, h)) in hours.iter().enumerate() { let (old, new) = (r[i * 2], r[i * 2 + 1]); if pr.is_some_and(|x| sold.contains(&x)) { price += (new.0 - old.0) * h; } cost += (new.1 - old.1) * h; }
    Ok(Some(json!({"price_difference": price.round_dp(2).to_f64(), "cost_difference": cost.round_dp(2).to_f64(), "currency": org(tx).await?.base})))
}

/// Everything a plan would do, without saving anything.
pub async fn preview(tx: &mut Tx, ask: &Ask) -> Result<Value> {
    let p = ask.period(tx).await?; let reach = work::reach(tx, p.user).await?; let f = work::find(tx, &p, &reach).await?; let mut t = team::load(tx, &p, &f.list).await?; let before = t.free_now(&p);
    let (chosen, mut wrong) = sort_out(&f.list, &ask.pieces, &p); let (more, doors) = people(&t, &chosen, &p); wrong.extend(more); fill(&mut t, &chosen, &p);
    let mut left: Vec<Piece> = f.list.iter().filter(|x| !chosen.iter().any(|c| c.piece.key == x.key)).cloned().collect(); let short: f64 = chosen.iter().filter(|c| c.piece.kind == "booking" && c.choice == "give").map(|c| c.piece.hours.unwrap_or(0.0) - c.to.iter().filter_map(|t| t.1).sum::<f64>()).sum();
    left.retain(|x| x.kind != "approvals"); let mut uncovered = work::sum(&left); if short > 0.01 { uncovered["hours"] = json!(r2(uncovered["hours"].as_f64().unwrap_or(0.0) + short)); }
    let mut v = json!({"ok": wrong.is_empty() && doors.iter().all(|d| d["may_add"] == true), "problems": wrong.iter().map(Wrong::json).collect::<Vec<_>>(), "needs_access": doors, "people": t.loads(&before, &p), "uncovered": uncovered, "needs_yes": needs_yes(tx, &reach).await?});
    if let Some(m) = money(tx, &p, &chosen).await? { v["money"] = m; } Ok(v)
}
pub fn fill(t: &mut Team, chosen: &[Chosen], p: &Period) {
    let mut l: Vec<&Chosen> = chosen.iter().filter(|c| c.choice == "give").collect(); l.sort_by_key(|c| c.piece.kind != "booking");
    for c in l { for (u, h) in &c.to { if let Some(i) = t.at(*u) { t.take(i, &c.piece, *h, p); } } }
}
/// The one setting: does a plan somebody makes for their own absence wait for a yes?
pub async fn needs_yes(tx: &mut Tx, r: &Reach) -> Result<bool> { Ok(*r == Reach::Own && sqlx::query_scalar::<_, bool>("select coalesce(settings->>'cover_needs_yes', 'true') <> 'false' from orgs where id = cur_org()").fetch_one(&mut *tx.c).await?) }

/// Saves a plan, all of it or nothing, and does what is due already.
pub async fn apply(tx: &mut Tx, ask: &Ask) -> Result<Uuid> {
    if ask.note.as_ref().is_some_and(|n| n.chars().count() > 2000) { return field("note", "Use up to 2,000 characters"); }
    if ask.pieces.len() > 2000 { return field("pieces", "Up to 2,000 at once"); }
    // The same plan sent twice waits here, and then finds the work gone.
    if let Some(u) = ask.user_id.or(tx.who.user) { moves::lock(tx, u).await?; } let p = ask.period(tx).await?; moves::lock(tx, p.user).await?;
    let reach = work::reach(tx, p.user).await?; let f = work::find(tx, &p, &reach).await?; let mut t = team::load(tx, &p, &f.list).await?;
    let (chosen, wrong) = sort_out(&f.list, &ask.pieces, &p); refuse(&wrong)?; if chosen.is_empty() { return field("pieces", "Choose what somebody takes over"); }
    let (wrong, doors) = people(&t, &chosen, &p); refuse(&wrong)?;
    if let Some(d) = doors.iter().find(|d| d["may_add"] != true || !ask.add_access) { return field("to", format!("{}: {}.{}", d["name"].as_str().unwrap_or(""), low(d["why"].as_str().unwrap_or("")), if d["may_add"] == true { " Send add_access to let them in." } else { " Ask whoever owns it to let them in." })); }
    if !doors.is_empty() { tx.who.act("access")?; }
    fill(&mut t, &chosen, &p); let waits = needs_yes(tx, &reach).await?;
    if let Some(b) = chosen.iter().find_map(|c| c.role) && !crate::crud::check_ref(tx, "job_roles", b).await? { return field("role_id", "There is no such role"); }
    let me = tx.who.uid()?;
    let id: Uuid = sqlx::query_scalar("insert into cover_plans (user_id, for_good, start_date, end_date, half_day, time_off_id, note, status, opened) values ($1, $2, $3, $4, $5, $6, nullif(trim($7), ''), 'proposed', $8) returning id").bind(p.user).bind(p.for_good()).bind(p.from).bind(p.to).bind(p.half).bind(ask.time_off_id).bind(ask.note.as_deref()).bind(Value::Array(doors.iter().map(|d| json!({"type": d["object_type"], "id": d["object_id"], "user_id": d["user_id"]})).collect())).fetch_one(&mut *tx.c).await?;
    for c in &chosen {
        let need = c.piece.hours.filter(|_| c.piece.kind == "booking").map(r2); let hours: Option<Vec<f64>> = (c.piece.kind == "booking" && c.choice == "give").then(|| c.to.iter().map(|t| t.1.unwrap_or(0.0)).collect());
        sqlx::query("insert into cover_pieces (plan_id, kind, object_type, object_id, choice, to_ids, hours, job_role_id, new_date, need) values ($1, $2, $3, $4, $5, $6, $7::float8[]::numeric[], $8, $9, $10::float8::numeric)").bind(id).bind(c.piece.kind).bind(&c.piece.object_type).bind(c.piece.id).bind(&c.choice).bind(c.to.iter().map(|t| t.0).collect::<Vec<_>>()).bind(hours).bind(c.role).bind(c.date).bind(need).execute(&mut *tx.c).await?;
    }
    tx.changes += chosen.len() as i32;
    audit(tx, "cover_planned", "cover_plan", id, &p.name, json!({"user_id": p.user, "start_date": p.from, "end_date": p.to, "for_good": p.for_good(), "pieces": chosen.len(), "waits": waits})).await?;
    if waits { moves::ask(tx, id).await?; } else { let who = moves::server(tx, Some(me)); let was = become_who(tx, who).await?; let r = moves::carry(tx, id).await; become_who(tx, was).await?; r?; }
    Ok(id)
}
fn refuse(l: &[Wrong]) -> Result<()> { match l.iter().find(|w| w.gone).or(l.first()) { None => Ok(()), Some(w) if w.gone => Err(Error::Conflict(format!("{} ({})", w.message, w.key))), Some(w) => field(&format!("pieces.{}.{}", w.at, w.field), w.message.clone()) } }

