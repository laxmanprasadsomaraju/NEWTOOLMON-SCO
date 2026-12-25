//! What doesn't add up in somebody's time, and how they settle it before it goes to whoever approves it.
use super::{rules, suggest::{self, answer}, time::whose, util::*};
use crate::{ctx::{App, Ctx, Tx}, crud, error::{Error, Result, bad, field}};
use axum::{Json, Router, extract::Query, routing::{get, post}};
use chrono::{DateTime, NaiveDate, Utc};
use keystead_core::{caps::{Access, Module}, timesheet::{self, Day, Entry, Meeting, shared, without}};
use rust_decimal::prelude::ToPrimitive;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/timesheets/check", get(check_h)).route("/timesheets/settle", post(settle_h)) }

pub struct Checked { pub open: Vec<Value>, /** Answered, with the reason given. */ pub settled: Vec<Value>, pub minutes: i64, pub expected: i64 }
impl Checked { pub fn blocking(&self) -> usize { self.open.iter().filter(|i| i["level"] == "block").count() } }

type Row = (Uuid, String, NaiveDate, Option<DateTime<Utc>>, Option<DateTime<Utc>>, i32, Option<Uuid>, bool, bool, bool, Option<String>);
type DayRow = (NaiveDate, rust_decimal::Decimal, rust_decimal::Decimal, Option<String>, bool, bool, Option<String>);
pub async fn days(tx: &mut Tx, user: Uuid, from: NaiveDate, to: NaiveDate) -> Result<Vec<Day>> {
    let rows: Vec<DayRow> = sqlx::query_as("select d.day, d.contract, d.capacity, d.holiday_name, d.off > 0, d.blocked > 0, (select min(b.name) from time_blocks b where b.deleted_at is null and b.lowers_hours and d.day between b.start_date and b.end_date and blocks(b, d.user_id)) from people_days($2, $3) d where d.user_id = $1 order by 1").bind(user).bind(from).bind(to).fetch_all(&mut *tx.c).await?;
    Ok(rows.into_iter().map(|r| Day { date: r.0, contract: r.1.to_f64().unwrap_or(0.0), expected: r.2.to_f64().unwrap_or(0.0), holiday: r.3, off: r.4, blocked: r.6.filter(|_| r.5) }).collect())
}
/// Everything about these days. What was answered stays in the list, marked with the answer.
pub async fn check(tx: &mut Tx, user: Uuid, from: NaiveDate, to: NaiveDate) -> Result<Checked> {
    let set = rules::load(tx, user).await?; let own = tx.who.user == Some(user); let tz = rules::zone(tx, user).await?;
    let rows: Vec<Row> = sqlx::query_as("select t.id, coalesce(nullif(t.note, ''), (select name from items where id = t.item_id), (select name from projects where id = t.project_id), 'Time without a note'), t.date, t.started_at, t.ended_at, t.minutes, t.project_id, t.item_id is not null, t.work_type_id is not null, coalesce(t.note, '') <> '', t.origin from time_entries t where t.user_id = $1 and t.date between $2 and $3 and t.deleted_at is null and t.status <> 'planned' and not t.running and t.minutes > 0").bind(user).bind(from).bind(to).fetch_all(&mut *tx.c).await?;
    let entries: Vec<Entry> = rows.into_iter().map(|r| Entry { id: r.0.to_string(), title: r.1, date: r.2, start: r.3, end: r.4, minutes: r.5, project: r.6.map(|p| p.to_string()), item: r.7, work_type: r.8, note: r.9, origin: r.10 }).collect();
    let meetings: Vec<Meeting> = suggest::meetings(tx, user, from, to).await?.into_iter().filter(|m| !m.skipped && m.end.is_some_and(|e| e <= Utc::now())).filter_map(|m| Some(Meeting { title: if m.private && !own { "Private event".into() } else { m.title }, origin: m.origin, date: m.date, start: m.start?, end: m.end?, logged: m.logged })).collect();
    let days = days(tx, user, from, to).await?; let today = Utc::now().with_timezone(&tz).date_naive();
    let found = timesheet::issues(&entries, &meetings, &days, &set.own, &|p| set.of_text(p), today);
    let answers: HashMap<String, (String, Option<String>)> = sqlx::query_as::<_, (String, String, Option<String>)>("select key, action, reason from time_answers where user_id = $1 and key not like 'skip:%' and date between $2 and $3").bind(user).bind(from).bind(to).fetch_all(&mut *tx.c).await?.into_iter().map(|a| (a.0, (a.1, a.2))).collect();
    let mut c = Checked { open: vec![], settled: vec![], minutes: entries.iter().map(|e| e.minutes as i64).sum(), expected: days.iter().map(|d| (d.expected * 60.0).round() as i64).sum() };
    for mut i in found { match answers.get(i["key"].as_str().unwrap_or_default()) { Some((a, r)) if i["kind"] != "incomplete" => { i["answer"] = json!(a); i["reason"] = json!(r); c.settled.push(i); } _ => c.open.push(i) } }
    Ok(c)
}

#[derive(Deserialize)] struct Q { user_id: Option<Uuid>, start: Option<NaiveDate> }
async fn check_h(ctx: Ctx, Query(q): Query<Q>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Time, Access::Read)?; let user = whose(&tx, q.user_id)?;
    Ok(Json(shown(&mut tx, user, q.start).await?))
}
async fn shown(tx: &mut Tx, user: Uuid, on: Option<NaiveDate>) -> Result<Value> {
    let today = org(tx).await?.today; let (from, to) = rules::load(tx, user).await?.period(on.unwrap_or(today)); let c = check(tx, user, from, to).await?;
    let waiting = if tx.who.user == Some(user) { let f = suggest::suggestions(tx, user, from, to).await?; json!({"count": f.len(), "minutes": f.iter().map(|f| f.minutes).sum::<i64>()}) } else { Value::Null };
    Ok(json!({"user_id": user, "start": from, "end": to, "minutes": c.minutes, "expected_minutes": c.expected, "blocking": c.blocking(), "issues": c.open, "settled": c.settled, "suggestions": waiting}))
}

#[derive(Deserialize)] struct Answer { key: String, action: String, /** The entry or meeting that stays. */ keep: Option<String>, reason: Option<String> }
#[derive(Deserialize)] struct Settle { start: Option<NaiveDate>, answers: Vec<Answer> }
/// Each answer is applied to what is there now; one that no longer fits says so instead of guessing.
async fn settle_h(ctx: Ctx, Json(b): Json<Settle>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Time, Access::Write)?; let me = ctx.user;
    if b.answers.is_empty() || b.answers.len() > 200 { return field("answers", "Send 1 to 200 answers"); }
    let today = org(&mut tx).await?.today; let (from, to) = rules::load(&mut tx, me).await?.period(b.start.unwrap_or(today));
    for a in &b.answers {
        let c = check(&mut tx, me, from, to).await?;
        let Some(i) = c.open.iter().chain(&c.settled).find(|i| i["key"] == a.key.as_str()) else { if b.answers.len() > 1 { continue; } return Err(Error::Conflict("This has changed in the meantime. Look at the list again.".into())) };
        settle(&mut tx, me, i, a).await?;
    }
    let v = shown(&mut tx, me, Some(from)).await?; tx.commit().await?; Ok(Json(v))
}
async fn settle(tx: &mut Tx, me: Uuid, i: &Value, a: &Answer) -> Result<()> {
    let r = crud::resource("time_entries")?; let on = date(&i["date"]).unwrap_or_default();
    if !i["options"].as_array().is_some_and(|o| o.iter().any(|x| x == a.action.as_str())) { return field("action", format!("Choose one of: {}", i["options"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))); }
    let about = i["about"].as_array().cloned().unwrap_or_default(); let kind = i["kind"].as_str().unwrap_or_default();
    let which = |k: &str| match about.iter().position(|x| x[k].as_str() == a.keep.as_deref()) { Some(0) => Ok((about[0].clone(), about[1].clone())), Some(_) => Ok((about[1].clone(), about[0].clone())), None => field("keep", "Say which of the two stays") };
    match (kind, a.action.as_str()) {
        (_, "both_real" | "accept") => {
            let why = a.reason.as_deref().map(str::trim).filter(|r| !r.is_empty());
            if i["level"] == "block" && why.is_none() { return field("reason", "Add a short reason for whoever approves your time"); }
            answer(tx, me, &a.key, on, &a.action, why).await?;
        }
        ("overlap", "keep_one") => { let (_, other) = which("entry_id")?; drop_entry(tx, me, &other, on).await?; }
        ("overlap", _) => {
            let span = |v: &Value| -> Option<(DateTime<Utc>, DateTime<Utc>)> { Some((v["start"].as_str()?.parse().ok()?, v["end"].as_str()?.parse().ok()?)) };
            let work: Vec<(Value, Vec<_>)> = if a.action == "split" { let (Some(x), Some(y)) = (span(&about[0]), span(&about[1])) else { return bad("These entries have no times") }; let (p, q) = shared(x, y); vec![(about[0].clone(), p), (about[1].clone(), q)] }
                else { let (stays, other) = which("entry_id")?; let (Some(x), Some(y)) = (span(&stays), span(&other)) else { return bad("These entries have no times") }; vec![(other, without(y, x))] };
            for (e, parts) in work {
                let Some(entry) = id(&e["entry_id"]) else { continue }; if parts.is_empty() { drop_entry(tx, me, &e, on).await?; continue; }
                let row = crud::fetch(tx, r, entry).await?;
                for (n, (s, t)) in parts.iter().enumerate() {
                    let set = json!({"started_at": s, "ended_at": t, "minutes": (*t - *s).num_minutes()});
                    if n == 0 { crud::update(tx, r, entry, set).await?; } else { let mut new = Map::new(); for k in ["user_id", "item_id", "project_id", "phase_id", "company_id", "work_type_id", "billable", "note", "date"] { new.insert(k.into(), row[k].clone()); } new.extend(set.as_object().cloned().unwrap_or_default()); crud::insert(tx, r, Value::Object(new)).await?; }
                }
            }
        }
        ("meetings", "keep_one") => {
            let (_, other) = which("origin")?; let o = other["origin"].as_str().unwrap_or_default();
            let logged: Vec<Uuid> = sqlx::query_scalar("select id from time_entries where user_id = $1 and deleted_at is null and regexp_replace(origin, '#\\d+$', '') = $2").bind(me).bind(o).fetch_all(&mut *tx.c).await?;
            for e in logged { crud::delete(tx, r, e).await?; }
            answer(tx, me, &format!("skip:{o}"), on, "skip", a.reason.as_deref()).await?;
        }
        ("day_off", "remove") => for e in &about { drop_entry(tx, me, e, on).await?; },
        _ => return field("action", "Change the entry itself, then look at the list again"),
    }
    Ok(())
}
/// Removes an entry, and doesn't suggest what it came from again.
async fn drop_entry(tx: &mut Tx, me: Uuid, e: &Value, on: NaiveDate) -> Result<()> {
    let Some(entry) = id(&e["entry_id"]) else { return Ok(()) }; crud::delete(tx, crud::resource("time_entries")?, entry).await?;
    if let Some(o) = e["origin"].as_str() { answer(tx, me, &format!("skip:{}", o.rsplit_once('#').map_or(o, |x| x.0)), on, "skip", None).await?; }
    Ok(())
}
