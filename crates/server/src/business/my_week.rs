//! One person's week on one page: what was planned beside what is logged, what is missing, and whether it can be handed in.
//! It adds nothing of its own. The calendar, the suggestions, the checks and the timesheet answer here as they do elsewhere,
//! and nothing is logged by looking.
use super::{calendar, checks, rules, suggest, util::*};
use crate::{ctx::{App, Ctx}, error::Result};
use axum::{Json, Router, extract::Query, routing::get};
use chrono::{DateTime, Days, NaiveDate, Utc};
use keystead_core::caps::{Access, Module};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/time/my-week", get(week_h)) }

#[derive(Deserialize)] struct Q { /** Any day of the week. */ start: Option<NaiveDate> }
async fn week_h(ctx: Ctx, Query(q): Query<Q>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let tx = &mut tx; tx.who.need(Module::Time, Access::Read)?; let me = ctx.user;
    let o = org(tx).await?; let set = rules::load(tx, me).await?; let tz = rules::zone(tx, me).await?; let today = Utc::now().with_timezone(&tz).date_naive();
    let start = week_of(q.start.unwrap_or(today), o.week_start); let end = start + Days::new(6);
    // Time is handed in by the week or by the month; what is asked about it is about that whole period.
    let (from, to) = set.period(q.start.unwrap_or(today).max(start));
    let seen = calendar::look(tx, &calendar::Q { from: Some(start), to: Some(end), layers: Some("meetings,events,bookings,tasks,time,time_off,deadlines".into()), ..Default::default() }).await?;
    let blocks: Vec<Value> = seen["blocks"].as_array().cloned().unwrap_or_default();
    let found = suggest::suggestions(tx, me, start, end).await?; let found = suggest::named(tx, &found).await?;
    let checked = checks::check(tx, me, from, to).await?;
    let running: Option<NaiveDate> = sqlx::query_scalar("select date from time_entries where user_id = $1 and running and deleted_at is null").bind(me).fetch_optional(&mut *tx.c).await?;
    let (mut days, mut minutes, mut expected, mut missing) = (vec![], 0, 0, vec![]);
    for d in checks::days(tx, me, start, end).await? {
        let here = |b: &&Value| match (date(&b["start_date"]), date(&b["end_date"])) { (Some(a), z) => a <= d.date && z.unwrap_or(a) >= d.date, _ => date(&b["date"]).or_else(|| b["start"].as_str().and_then(|s| s.parse::<DateTime<Utc>>().ok()).map(|s| s.with_timezone(&tz).date_naive())) == Some(d.date) };
        let of = |kinds: &[&str]| blocks.iter().filter(here).filter(|b| b["kind"].as_str().is_some_and(|k| kinds.contains(&k))).collect::<Vec<_>>();
        let logged: Vec<Value> = of(&["time"]).into_iter().map(|b| pick(b, &["row_id", "title", "start", "end", "minutes", "running", "status", "billable", "project_id", "project_name", "color", "item_id", "item_name", "from_origin", "review_note", "editable"])).collect();
        let plan: Vec<Value> = of(&["meeting", "event", "task", "booking", "planned", "deadline"]).into_iter()
            .filter(|b| b["kind"] != "booking" || d.expected > 0.0).map(|b| {
                let mut v = pick(b, &["id", "kind", "row_id", "title", "start", "end", "all_day", "url", "project_id", "project_name", "color", "item_id", "tentative", "logged", "milestone", "company_name"]);
                let span = |k: &str| b[k].as_str().and_then(|s| s.parse::<DateTime<Utc>>().ok());
                v["minutes"] = match b["kind"].as_str() { Some("booking") => json!((dec(&b["hours"][d.date.to_string()]).and_then(|h| h.to_string().parse::<f64>().ok()).unwrap_or(0.0).min(d.expected) * 60.0).round() as i64), Some("planned") => b["minutes"].clone(), Some("deadline") => Value::Null,
                    _ => match (span("start"), span("end")) { (Some(a), Some(z)) if b["all_day"] != true => json!((z - a).num_minutes()), _ => Value::Null } };
                v
            }).collect();
        let away: Vec<Value> = of(&["time_off"]).into_iter().map(|b| pick(b, &["row_id", "title", "half_day", "status"])).collect();
        let waiting: Vec<&Value> = found.iter().filter(|f| date(&f["date"]) == Some(d.date)).collect();
        let (has, want) = (logged.iter().filter_map(|e| e["minutes"].as_i64()).sum::<i64>(), (d.expected * 60.0).round() as i64);
        // Today isn't over, so it can't be missing yet.
        let short = if d.date < today { (want - has).max(0) } else { 0 }; if short > 0 { missing.push(d.date); } minutes += has; expected += want;
        days.push(json!({"date": d.date, "expected_minutes": want, "contract_minutes": (d.contract * 60.0).round() as i64, "holiday": d.holiday, "off": d.off, "away": away, "blocked": d.blocked, "minutes": has, "missing_minutes": short, "locked": o.locked_until.is_some_and(|l| d.date <= l), "plan": plan, "logged": logged, "suggestions": waiting}));
    }
    let sheet: Option<Uuid> = sqlx::query_scalar("select id from timesheets where user_id = $1 and week_start = $2 and deleted_at is null").bind(me).bind(from).fetch_optional(&mut *tx.c).await?;
    let sheet = match sheet { Some(s) => super::timesheets::sheet(tx, s).await?, None => Value::Null };
    let done = matches!(sheet["status"].as_str(), Some("submitted" | "approved")); let blocking = checked.blocking();
    let why = if done { None } else if blocking > 0 { Some(if blocking == 1 { "One thing has to be settled first".to_string() } else { format!("{blocking} things have to be settled first") }) } else if checked.minutes == 0 { Some("Nothing is logged yet".into()) } else { None };
    let target = super::utilisation::of(tx, me, start, end).await?;
    Ok(Json(json!({"target": target, "start": start, "end": end, "today": today, "timezone": tz.name(), "period": {"start": from, "end": to, "minutes": checked.minutes, "expected_minutes": checked.expected}, "days": days, "minutes": minutes, "expected_minutes": expected, "missing_days": missing,
        "suggested": {"count": found.len(), "minutes": found.iter().filter_map(|f| f["minutes"].as_i64()).sum::<i64>(), "ready": found.iter().filter(|f| !f["project_id"].is_null()).count()},
        "timesheet": sheet, "issues": checked.open, "blocking": blocking, "can_submit": !done && why.is_none() && tx.who.can(Module::Time, Access::Write), "why_not": why, "timer_running": running})))
}
/// Only what the page needs of a block. A missing value stays out.
fn pick(b: &Value, keys: &[&str]) -> Value { Value::Object(keys.iter().filter(|k| !b[**k].is_null()).map(|k| (k.to_string(), b[*k].clone())).collect()) }
