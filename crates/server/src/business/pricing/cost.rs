//! What does this person cost? From a yearly salary, or a freelancer's day rate, to a cost per hour and a price that leaves a margin,
//! with every step of the sum. What is typed here is forgotten unless somebody chooses to keep it.
use super::*;
use crate::{ctx::Who, sealed, security};
use axum::{extract::Path, http::StatusCode};
use chrono::{Datelike, Months, NaiveDate};

/// Whoever looks after finance: owners, admins, and people given all of finance by name. Not every manager, and never an agent.
pub fn opens(w: &Who) -> bool { w.agent.is_none() && !w.system && (matches!(w.role.as_str(), "owner" | "admin") || w.grants.iter().any(|g| g == "finance:write")) }
fn need(tx: &Tx) -> Result<()> { if tx.who.agent.is_some() { return Err(Error::Forbidden("Salaries are only shown to people".into())); }
    if opens(&tx.who) { Ok(()) } else { Err(Error::Forbidden("Only finance admins see salaries".into())) } }

#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)] #[serde(rename_all = "snake_case")] pub enum Over { /** Every hour worked carries the same: right when non-billable hours are logged and costed too. */ #[default] Worked, /** Only billable hours carry it all. */ Billable }
#[derive(Deserialize, Default)] #[serde(deny_unknown_fields, default)]
pub struct Ask { user_id: Option<Uuid>, on: Option<NaiveDate>, /** Before employer costs, for a year. */ salary: Option<Decimal>, employer_pct: Option<Decimal>, /** Everything else in a year: equipment, licences, training, a share of the office. */ extra_costs: Option<Decimal>,
    /** Instead of a salary: what a freelancer charges for a day. */ day_rate: Option<Decimal>, day_hours: Option<Decimal>, weekly_hours: Option<Decimal>, holiday_days: Option<Decimal>, vacation_days: Option<Decimal>, sick_days: Option<Decimal>, billable_pct: Option<Decimal>, margin_pct: Option<Decimal>, over: Over, round: Option<Decimal> }
/// Hours of a year from somebody's real week, holidays and leave: (contract hours, days worked, holiday hours, vacation days, days a week of usual).
type Year = (Decimal, Decimal, Decimal, Option<Decimal>, Option<Decimal>, Option<Decimal>);

fn show(d: Decimal) -> String { let d = money::round2(d).normalize(); let s = d.to_string(); let (a, b) = s.split_once('.').map(|(a, b)| (a.to_string(), format!(".{b}"))).unwrap_or((s, String::new())); let mut o = String::new(); for (i, c) in a.chars().enumerate() { if i > 0 && (a.len() - i) % 3 == 0 && c != '-' && !o.ends_with('-') { o.push(','); } o.push(c); } o + &b }

pub async fn work_out_h(ctx: Ctx, Json(b): Json<Ask>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; may_see(&tx)?; Ok(Json(work_out(&mut tx, &b).await?)) }
async fn work_out(tx: &mut Tx, b: &Ask) -> Result<Value> {
    let set = settings(tx).await?; let o = org(tx).await?; let (hundred, zero) = (Decimal::ONE_HUNDRED, Decimal::ZERO);
    within(b.salary, "salary", 0, 1_000_000_000)?; within(b.extra_costs, "extra_costs", 0, 1_000_000_000)?; within(b.day_rate, "day_rate", 0, 1_000_000)?; within(b.employer_pct, "employer_pct", 0, 300)?; within(b.weekly_hours, "weekly_hours", 1, 100)?; within(b.day_hours, "day_hours", 1, 24)?;
    for (v, k) in [(b.holiday_days, "holiday_days"), (b.vacation_days, "vacation_days"), (b.sick_days, "sick_days")] { within(v, k, 0, 365)?; } within(b.billable_pct, "billable_pct", 1, 100)?; within(b.margin_pct, "margin_pct", 0, 95)?; step(b.round)?;
    let who = match b.user_id { Some(u) => Some(name(tx, u).await?), None => None }; let round = b.round.unwrap_or(set.round); let margin = b.margin_pct.unwrap_or(set.margin_pct);
    let mut steps: Vec<Value> = vec![]; let mut add = |k: &str, label: String, sum: String, v: Decimal, unit: &str| steps.push(json!({"key": k, "label": label, "sum": sum, "value": num(money::round2(v)), "unit": unit}));
    let price_of = |base: Decimal| rounded(base / (Decimal::ONE - margin / hundred), round);
    if let Some(day) = b.day_rate {
        if b.salary.is_some() { return field("day_rate", "Send a salary or a day rate, not both"); }
        let hours = match b.day_hours { Some(h) => h, None => sqlx::query_scalar("select coalesce(nullif(hours_per_day, 0), 8) from orgs where id = cur_org()").fetch_one(&mut *tx.c).await? }; let pct = b.employer_pct.unwrap_or(zero); let full = day * (hundred + pct) / hundred;
        if !pct.is_zero() { add("day_cost", "What a day costs".into(), format!("{} + {} %", show(day), pct.normalize()), full, "money"); }
        let cost = full / hours; add("cost", "Cost per hour".into(), format!("{} ÷ {} hours a day", show(full), hours.normalize()), cost, "money"); let price = price_of(money::round2(cost)); add("price", format!("Price that leaves {} %", margin.normalize()), format!("{} ÷ (1 − {} %), rounded to {}", show(cost), margin.normalize(), round.normalize()), price, "money");
        return Ok(json!({"user_id": b.user_id, "name": who, "currency": o.base, "inputs": {"day_rate": num(day), "day_hours": num(hours), "employer_pct": num(pct), "margin_pct": num(margin), "round": num(round)}, "steps": steps, "cost_rate": num(money::round2(cost)), "bill_rate": num(price)}));
    }
    let Some(salary) = b.salary else { return field("salary", "Enter the salary of a year, or a freelancer's day rate") };
    let from = b.on.unwrap_or(o.today); if !(2000..2200).contains(&from.year()) { return field("on", "Choose a date in this century"); } let mut sources = json!({"employer_pct": "settings", "sick_days": "settings", "vacation_days": "settings", "billable_pct": "settings", "weekly_hours": "usual", "holiday_days": "calendar"});
    // Days off for illness and leave shrink with a shorter week, as the leave rules have it.
    let (mut weekly, mut per_day, mut share, mut holiday, mut leave, mut target) = (Decimal::from(40), Decimal::from(8), Decimal::ONE, zero, None, None);
    let usual: (Decimal, i32) = sqlx::query_as("select coalesce(nullif(hours_per_day, 0), 8), greatest(cardinality(workdays), 1) from orgs where id = cur_org()").fetch_one(&mut *tx.c).await?; weekly = if b.user_id.is_none() { usual.0 * Decimal::from(usual.1) } else { weekly }; let whole = Decimal::from(usual.1);
    if let Some(u) = b.user_id {
        // A year with an end in it says nothing about a year, and neither does one before somebody started.
        let start: NaiveDate = sqlx::query_scalar("select greatest($2, (select start_date from people_profiles where user_id = $1 and deleted_at is null))").bind(u).bind(from).fetch_one(&mut *tx.c).await?; let end = start.checked_add_months(Months::new(12)).and_then(|d| d.pred_opt()).unwrap_or(start);
        let y: Year = sqlx::query_as("select coalesce(sum(contract) filter (where day < $2 + 364), 0), count(*) filter (where contract > 0 and day < $2 + 364)::numeric, coalesce(sum(holiday), 0), (select days from leave_allowances where user_id = $1 and kind = 'vacation' and year = extract(year from $2) and deleted_at is null), (select days from leave_policies where kind = 'vacation' and from_year <= extract(year from $2) and deleted_at is null order by from_year desc limit 1), (select pct from target_on($1, $2))
            from people_days($2, $3) where user_id = $1").bind(u).bind(start).bind(end).fetch_one(&mut *tx.c).await?;
        // The week is taken from 52 whole ones: a year's odd day would make it a little longer or shorter, depending on the weekday it falls on.
        let span = Decimal::from(52); target = y.5;
        if y.1 > zero { weekly = (y.0 / span).round_dp(1); per_day = y.0 / y.1; let days = y.1 / span; share = days / whole; holiday = y.2 / per_day; sources["weekly_hours"] = "schedule".into(); sources["holiday_days"] = "calendar".into(); }
        if let Some(d) = y.3 { leave = Some(d); sources["vacation_days"] = "own_leave".into(); } else if let Some(d) = y.4 { leave = Some(d * share); sources["vacation_days"] = "leave_rules".into(); }
    } else {
        per_day = usual.0; let days: Decimal = sqlx::query_scalar("select coalesce(sum((o.hours_per_day - x.base) / nullif(o.hours_per_day, 0)), 0) from orgs o cross join usual_days($1, $2) x where o.id = cur_org()").bind(from).bind(from.checked_add_months(Months::new(12)).unwrap_or(from)).fetch_one(&mut *tx.c).await?;
        let worked: i64 = sqlx::query_scalar("select count(*) from generate_series($1::timestamp, $2::timestamp, interval '1 day') g(d), orgs o where o.id = cur_org() and extract(isodow from g.d)::int = any(o.workdays) and g.d::date not in (select day from usual_days($1, $2))").bind(from).bind(from.checked_add_months(Months::new(12)).unwrap_or(from)).fetch_one(&mut *tx.c).await?; holiday = days + Decimal::from(worked);
    }
    if let Some(w) = b.weekly_hours { if b.user_id.is_none() { per_day = w / whole; } else { per_day = per_day * w / weekly; } weekly = w; sources["weekly_hours"] = "given".into(); }
    let mut take = |k: &str, given: Option<Decimal>, or: Decimal| match given { Some(v) => { sources[k] = "given".into(); v } None => or };
    let holidays = take("holiday_days", b.holiday_days, holiday).round_dp(1); let vacation = take("vacation_days", b.vacation_days, leave.unwrap_or(set.vacation_days * share)).round_dp(1); let sick = take("sick_days", b.sick_days, set.sick_days * share).round_dp(1); let employer = take("employer_pct", b.employer_pct, set.employer_pct);
    let own_target = target.filter(|t| *t > zero); let billable = take("billable_pct", b.billable_pct, own_target.unwrap_or(set.billable_pct)); if b.billable_pct.is_none() && own_target.is_some() { sources["billable_pct"] = "target".into(); } let extra = b.extra_costs.unwrap_or(zero);
    let total = salary * (hundred + employer) / hundred + extra; add("total", "What a year costs".into(), format!("{} + {} % for the employer{}", show(salary), employer.normalize(), if extra.is_zero() { String::new() } else { format!(" + {} extra", show(extra)) }), total, "money");
    let weeks: Decimal = Decimal::from(365) / Decimal::from(7); let paid = weekly * weeks; add("paid_hours", "Hours paid in a year".into(), format!("{} hours × 52.14 weeks", weekly.normalize()), paid, "hours");
    let off = (holidays + vacation + sick) * per_day; add("off_hours", "Hours away".into(), format!("({} holidays + {} vacation + {} sick) × {} hours", holidays.normalize(), vacation.normalize(), sick.normalize(), money::round2(per_day).normalize()), off, "hours");
    let worked = paid - off; if worked <= zero { return field("vacation_days", "No working hours are left in that year"); } add("worked_hours", "Hours worked".into(), format!("{} − {}", show(paid), show(off)), worked, "hours");
    let sold = worked * billable / hundred; add("billable_hours", "Hours that can be billed".into(), format!("{} × {} %", show(worked), billable.normalize()), sold, "hours");
    let each = total / worked; let carried = total / sold; add("cost_worked", "Cost of an hour worked".into(), format!("{} ÷ {}", show(total), show(worked)), each, "money"); add("cost_billable", "What a billed hour has to earn".into(), format!("{} ÷ {}", show(total), show(sold)), carried, "money");
    let price = price_of(carried); add("price", format!("Price that leaves {} %", margin.normalize()), format!("{} ÷ (1 − {} %), rounded to {}", show(carried), margin.normalize(), round.normalize()), price, "money");
    let cost = money::round2(if b.over == Over::Billable { carried } else { each });
    if cost > Decimal::from(1_000_000) || price > Decimal::from(1_000_000) { return field("salary", "That comes to more than 1,000,000 an hour. Look at the salary and the hours again"); }
    Ok(json!({"user_id": b.user_id, "name": who, "currency": o.base, "inputs": {"salary": num(salary), "employer_pct": num(employer), "extra_costs": num(extra), "weekly_hours": num(weekly), "holiday_days": num(holidays), "vacation_days": num(vacation), "sick_days": num(sick), "billable_pct": num(billable), "margin_pct": num(margin), "round": num(round), "over": if b.over == Over::Billable { "billable" } else { "worked" }}, "from": sources, "steps": steps, "cost_rate": num(cost), "bill_rate": num(price)}))
}

// ───────────── a salary somebody chose to keep ─────────────
#[derive(Deserialize)] #[serde(deny_unknown_fields)] pub struct Keep { salary: Decimal, #[serde(default)] employer_pct: Option<Decimal>, #[serde(default)] extra_costs: Option<Decimal> }
pub async fn salary_h(ctx: Ctx, Path(user): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; need(&tx)?; let who = name(&mut tx, user).await?;
    let row: Option<(String, chrono::DateTime<chrono::Utc>, Option<String>)> = sqlx::query_as("select s.secret, s.changed_at, u.name from person_salaries s left join users u on u.id = s.changed_by where s.user_id = $1 and s.deleted_at is null").bind(user).fetch_optional(&mut *tx.c).await?;
    let mut v = json!({"user_id": user, "name": who, "kept": row.is_some()});
    if let Some((secret, at, by)) = row { let k: Value = serde_json::from_str(&sealed::open(&ctx.app, &secret)?).map_err(|e| Error::Internal(e.into()))?; for f in ["salary", "employer_pct", "extra_costs"] { v[f] = k[f].clone(); } v["changed_at"] = json!(at); v["changed_by"] = json!(by); security::log::add(&mut tx, "salary_shown", "user", Some(user), &who, json!({})); }
    tx.commit().await?; Ok(Json(v))
}
pub async fn keep_h(ctx: Ctx, Path(user): Path<Uuid>, Json(b): Json<Keep>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; need(&tx)?; let who = name(&mut tx, user).await?; within(Some(b.salary), "salary", 0, 1_000_000_000)?; within(b.employer_pct, "employer_pct", 0, 300)?; within(b.extra_costs, "extra_costs", 0, 1_000_000_000)?;
    let secret = sealed::seal(&ctx.app, &json!({"salary": num(b.salary), "employer_pct": b.employer_pct.map(num), "extra_costs": b.extra_costs.map(num)}).to_string())?;
    sqlx::query("insert into person_salaries (user_id, secret) values ($1, $2) on conflict (org_id, user_id) where deleted_at is null do update set secret = excluded.secret, changed_by = cur_user(), changed_at = now()").bind(user).bind(secret).execute(&mut *tx.c).await?;
    security::log::add(&mut tx, "salary_changed", "user", Some(user), &who, json!({})); tx.commit().await?; Ok(Json(json!({"user_id": user, "name": who, "kept": true})))
}
/// Gone for good, not into the trash.
pub async fn forget_h(ctx: Ctx, Path(user): Path<Uuid>) -> Result<StatusCode> {
    let mut tx = ctx.tx().await?; need(&tx)?; let who = name(&mut tx, user).await?; let n = sqlx::query("delete from person_salaries where user_id = $1").bind(user).execute(&mut *tx.c).await?.rows_affected();
    if n > 0 { security::log::add(&mut tx, "salary_removed", "user", Some(user), &who, json!({})); } tx.commit().await?; Ok(StatusCode::NO_CONTENT)
}
#[cfg(test)] mod tests { use super::*; #[test] fn thousands() { for (a, b) in [("80000", "80,000"), ("999", "999"), ("1234567.5", "1,234,567.5"), ("0.1", "0.1")] { assert_eq!(show(a.parse().unwrap()), b); } } }
