//! The figures made from time, each with what it means and the sum behind it.
use super::{rules, util::*};
use crate::{ctx::{App, Ctx}, error::{Error, Result, field}};
use axum::{Json, Router, extract::Query, routing::get};
use chrono::NaiveDate;
use keystead_core::{caps::{Access, Module}, timesheet::{Basis, Overtime, Period, Realization, period_of}};
use rust_decimal::{Decimal, RoundingStrategy::MidpointAwayFromZero};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/time/figures", get(figures_h)) }

/// (key, label, format, what it means, how others often work it out where that differs)
pub const MEANING: &[(&str, &str, &str, &str, &str)] = &[
    ("contracted", "Agreed hours", "hours", "The hours of the working week for every day in the period, from somebody's first day until their last.", ""),
    ("holidays", "Holidays and blocked days", "hours", "Agreed hours that fall on a holiday of the person's own holiday calendar, or that were blocked for them.", ""),
    ("time_off", "Time off", "hours", "Agreed hours on days of approved time off. Holidays inside it aren't counted twice.", "Some tools take off requested days too. Here a request changes nothing until it is approved."),
    ("capacity", "Available hours", "hours", "Agreed hours without holidays, blocked days and approved time off.", ""),
    ("logged", "Logged hours", "hours", "Confirmed time. Planned time and suggestions don't count until somebody confirms them.", "Some tools count every past calendar event as work done."),
    ("billable", "Billable hours", "hours", "Logged hours marked as billable.", ""),
    ("planned", "Booked hours", "hours", "Firm bookings on working days, without days off. Tentative ones are left out.", "Some tools include tentative bookings."),
    ("tentative", "Tentatively booked", "hours", "Bookings that aren't firm yet, on working days without days off.", ""),
    ("plan_done", "Logged against booked", "percent", "Logged hours as a share of booked hours.", ""),
    ("utilization", "Utilisation", "percent", "Logged hours as a share of available hours, for all work.", "The usual definition counts only billable hours: that is billable utilisation here. Some divide by agreed hours: choose that as the basis."),
    ("billable_utilization", "Billable utilisation", "percent", "Billable hours as a share of available hours. This is what most people call the utilisation rate.", "Some divide by agreed hours, holidays and time off included: choose that as the basis."),
    ("target_pct", "Utilisation target", "percent", "Target hours as a share of available hours, so a target that changes in between counts for the days it was in force. The person's own target comes before their role's, that before everybody's.", ""),
    ("target_hours", "Target hours", "hours", "Available hours times the target of each day. Days without a target are left out.", ""),
    ("target_diff", "Above or below target", "hours", "Billable hours on days with a target, less the target hours.", ""),
    ("billable_share", "Billable share", "percent", "Billable hours as a share of logged hours.", ""),
    ("overtime", "Overtime", "hours", "Hours logged above the available hours of the same week, or of the same day, as your rules say. Hours missing in one week don't cancel overtime in another.", ""),
    ("work_value", "Value of the work", "money", "Billable hours times the rate that was agreed when they were logged.", ""),
    ("cost", "Cost of the work", "money", "All logged hours times what an hour of that person costs.", ""),
    ("invoiced", "Invoiced of it", "money", "What the invoices for this work came to, after discounts and without tax. An invoice line is shared among its hours by their value.", ""),
    ("realization", "Realisation", "percent", "What was invoiced as a share of the value of the work on those invoices.", "Some divide by the value of all billable work, invoiced or not: choose that under your rules."),
    ("effective_rate", "Effective hourly rate", "money", "Value of the work divided by all logged hours, billable or not.", "Some divide by billable hours only, which gives the average agreed rate."),
    ("margin", "Margin", "money", "Value of the work less its cost.", "On a project, revenue takes the place of the value, and expenses and supplier bills count as cost."),
    ("margin_pct", "Margin %", "percent", "Margin as a share of the value of the work.", ""),
];

#[derive(Deserialize)] struct Q { from: Option<NaiveDate>, to: Option<NaiveDate>, user_id: Option<Uuid>, team_id: Option<Uuid>, project_id: Option<Uuid>, basis: Option<Basis>, #[serde(default)] everyone: bool }
#[derive(sqlx::FromRow)] struct Row { user_id: Uuid, day: NaiveDate, contract: Decimal, closed: Decimal, off: Decimal, capacity: Decimal, planned: Decimal, tentative: Decimal, minutes: i64, billable: i64, value: Decimal, cost: Decimal, linked: Decimal, invoiced: Decimal, aimed: Decimal, goal: Decimal, met: i64, sure: bool }
#[derive(Default, Clone)] struct Sum { contract: Decimal, closed: Decimal, off: Decimal, capacity: Decimal, planned: Decimal, tentative: Decimal, minutes: i64, billable: i64, value: Decimal, cost: Decimal, linked: Decimal, invoiced: Decimal, over: Decimal, aimed: Decimal, goal: Decimal, met: i64 }

const DAYS: &str = "with u as (select distinct user_id from people_days($1, $2) where $5 or user_id = any($3) union select unnest($3::uuid[])),
    d as (select * from people_days($1, $2) where $4::uuid is null and user_id in (select user_id from u)),
    b as (select d.user_id, d.day, sum(case when d.contract > 0 then b.hours_per_day * d.capacity / nullif(d.capacity + d.off, 0) end) filter (where not b.tentative) planned, sum(b.hours_per_day * d.capacity / nullif(d.capacity + d.off, 0)) filter (where b.tentative) tentative
        from people_days($1, $2) d join bookings b on b.user_id = d.user_id and b.deleted_at is null and d.day between b.start_date and b.end_date where d.capacity > 0 and (d.user_id in (select user_id from u) or $4 is not null) and ($4::uuid is null or b.project_id = $4) group by 1, 2),
    w as (select w.user_id, w.date as day, sum(w.minutes)::bigint minutes, sum(w.billable_minutes)::bigint billable, sum(w.value) value, sum(w.cost) cost, coalesce(sum(w.value) filter (where l.id is not null), 0) linked, coalesce(sum(l.net * w.value / nullif(s.value, 0)), 0) invoiced
        from work_ledger w left join ledger_lines l on l.id = w.document_line_id and l.kind = 'invoice' left join lateral (select sum(x.value) value from work_ledger x where x.document_line_id = l.id) s on l.id is not null
        where w.source = 'time' and w.date between $1 and $2 and (w.user_id in (select user_id from u) or $4 is not null) and ($4::uuid is null or w.project_id = $4) group by 1, 2)
    select user_id, day, coalesce(case when a.pct is not null then d.capacity end, 0) aimed, coalesce(d.capacity * a.pct / 100, 0) goal, coalesce(case when a.pct is not null then w.billable end, 0) met, coalesce(a.sure or a.via <> 'role', true) sure, coalesce(d.contract, 0) contract, coalesce(d.holiday + d.blocked, 0) closed, coalesce(d.off, 0) off, coalesce(d.capacity, 0) capacity, coalesce(b.planned, 0) planned, coalesce(b.tentative, 0) tentative, coalesce(w.minutes, 0) minutes, coalesce(w.billable, 0) billable, coalesce(w.value, 0) value, coalesce(w.cost, 0) cost, coalesce(w.linked, 0) linked, coalesce(w.invoiced, 0) invoiced
    from d full join b using (user_id, day) full join w using (user_id, day) left join target_spans($1, $2) a on $4::uuid is null and a.user_id = coalesce(d.user_id, b.user_id, w.user_id) and coalesce(d.day, b.day, w.day) between a.first_day and a.last_day";

async fn figures_h(ctx: Ctx, Query(q): Query<Q>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Time, Access::Read)?; let o = org(&mut tx).await?; let p = rules::org_policy(&mut tx).await?;
    let from = q.from.unwrap_or_else(|| week_of(o.today, o.week_start)); let to = q.to.unwrap_or(from + chrono::Days::new(6)); if to < from || (to - from).num_days() > 731 { return field("to", "Choose a period of up to two years"); }
    let money = tx.who.money(); let wide = q.everyone || q.team_id.is_some() || q.project_id.is_some() && q.user_id.is_none();
    if wide && !money { return Err(Error::Forbidden("You can only see figures about your own time".into())); }
    if [q.user_id.is_some(), q.team_id.is_some(), q.project_id.is_some(), q.everyone].iter().filter(|x| **x).count() > 1 { return field("user_id", "Choose one: a person, a team, a project or everyone"); }
    let users: Vec<Uuid> = match q.team_id { Some(t) => sqlx::query_scalar("select user_id from team_members where team_id = $1").bind(t).fetch_all(&mut *tx.c).await?, None if q.everyone || q.project_id.is_some() => vec![], None => vec![super::time::whose(&tx, q.user_id)?] };
    if let Some(pr) = q.project_id && !crate::crud::check_ref(&mut tx, "projects", pr).await? { return Err(crate::error::not_found("project")); }
    let rows: Vec<Row> = sqlx::query_as(DAYS).bind(from).bind(to).bind(&users).bind(q.project_id).bind(q.everyone).fetch_all(&mut *tx.c).await?;
    let basis = q.basis.unwrap_or(p.basis);
    let (mut all, mut each): (Sum, BTreeMap<Uuid, Sum>) = Default::default(); let mut spans: BTreeMap<(Uuid, NaiveDate), (Decimal, i64)> = BTreeMap::new();
    for r in &rows {
        for s in [&mut all, each.entry(r.user_id).or_default()] { s.contract += r.contract; s.closed += r.closed; s.off += r.off; s.capacity += r.capacity; s.planned += r.planned; s.tentative += r.tentative; s.minutes += r.minutes; s.billable += r.billable; s.value += r.value; s.cost += r.cost; s.linked += r.linked; s.invoiced += r.invoiced; s.aimed += r.aimed; s.goal += r.goal; s.met += r.met; }
        let k = if p.overtime == Overtime::Day { r.day } else { period_of(r.day, Period::Week, o.week_start).0 }; let e = spans.entry((r.user_id, k)).or_default(); e.0 += r.capacity; e.1 += r.minutes;
    }
    for ((u, _), (cap, m)) in spans { let over = (hours(m) - cap).max(Decimal::ZERO); all.over += over; if let Some(s) = each.get_mut(&u) { s.over += over; } }
    let mut project = None;
    if let Some(pr) = q.project_id { let v: (Decimal, Decimal, Decimal) = sqlx::query_as("select revenue, labor_cost + expenses + bills, expenses + bills from project_financials($1, null, $2, $3)").bind(pr).bind(from).bind(to).fetch_one(&mut *tx.c).await?; project = Some(v); }
    let figures = list(&all, basis, p.realization, money, project, &o.base);
    let names: Vec<(Uuid, String)> = sqlx::query_as("select id, name from users where id = any($1) order by name, id").bind(each.keys().copied().collect::<Vec<_>>()).fetch_all(&mut *tx.c).await?;
    let people: Vec<Value> = if wide { names.into_iter().map(|(u, n)| { let f = list(&each[&u], basis, p.realization, money, None, &o.base); let mut v = json!({"user_id": u, "name": n}); for x in f { v[x["key"].as_str().unwrap_or_default()] = x["value"].clone(); } v }).collect() } else { vec![] };
    Ok(Json(json!({"from": from, "to": to, "basis": basis, "overtime": p.overtime, "realization": p.realization, "currency": o.base, "figures": figures, "people": people, "roles_known": rows.iter().all(|r| r.sure)})))
}
fn hours(m: i64) -> Decimal { Decimal::from(m) / Decimal::from(60) }
fn two(d: Decimal) -> Decimal { d.round_dp_with_strategy(2, MidpointAwayFromZero) }
fn list(s: &Sum, basis: Basis, real: Realization, money: bool, project: Option<(Decimal, Decimal, Decimal)>, cur: &str) -> Vec<Value> {
    let (logged, billable) = (hours(s.minutes), hours(s.billable)); let (base, name) = if basis == Basis::Contracted { (s.contract, "agreed") } else { (s.capacity, "available") };
    let share = |a: Decimal, b: Decimal| (b > Decimal::ZERO).then(|| two(a * Decimal::ONE_HUNDRED / b)); let per = |a: Decimal, b: Decimal| (b > Decimal::ZERO).then(|| two(a / b));
    let h = |d: Decimal| format!("{} h", two(d).normalize()); let m = |d: Decimal| format!("{} {cur}", two(d).normalize());
    let whole = if real == Realization::All { s.value } else { s.linked }; let (worth, cost) = project.map_or((s.value, s.cost), |p| (p.0, p.1)); let worded = if project.is_some() { "revenue" } else { "value" };
    let mut out: Vec<(&str, Option<Decimal>, String)> = vec![];
    if project.is_none() { out.extend([
        ("contracted", Some(s.contract), h(s.contract)), ("holidays", Some(s.closed), h(s.closed)), ("time_off", Some(s.off), h(s.off)), ("capacity", Some(s.capacity), format!("{} agreed − {} holidays and blocked − {} time off", h(s.contract), h(s.closed), h(s.off))),
        ("utilization", share(logged, base), format!("{} logged ÷ {} {name}", h(logged), h(base))), ("billable_utilization", share(billable, base), format!("{} billable ÷ {} {name}", h(billable), h(base))), ("target_pct", share(s.goal, s.aimed), format!("{} target ÷ {} available on days with a target", h(s.goal), h(s.aimed))), ("target_hours", (s.aimed > Decimal::ZERO).then_some(s.goal), h(s.goal)), ("target_diff", (s.aimed > Decimal::ZERO).then(|| hours(s.met) - s.goal), format!("{} billable − {} target", h(hours(s.met)), h(s.goal))), ("overtime", Some(s.over), format!("{} above what was available", h(s.over)))]); }
    out.extend([("logged", Some(logged), format!("{} min ÷ 60", s.minutes)), ("billable", Some(billable), format!("{} min ÷ 60", s.billable)), ("billable_share", share(billable, logged), format!("{} billable ÷ {} logged", h(billable), h(logged))),
        ("planned", Some(s.planned), h(s.planned)), ("tentative", Some(s.tentative), h(s.tentative)), ("plan_done", share(logged, s.planned), format!("{} logged ÷ {} booked", h(logged), h(s.planned)))]);
    if money { out.extend([("work_value", Some(s.value), format!("{} at the rates agreed for them", h(billable))), ("cost", Some(cost), if let Some(p) = project { format!("{} work + {} expenses and bills", m(p.1 - p.2), m(p.2)) } else { format!("{} at what they cost", h(logged)) }), ("invoiced", Some(s.invoiced), m(s.invoiced)),
        ("realization", share(s.invoiced, whole), format!("{} invoiced ÷ {} value of {}", m(s.invoiced), m(whole), if real == Realization::All { "all billable work" } else { "that work" })), ("effective_rate", per(worth, logged), format!("{} {worded} ÷ {} logged", m(worth), h(logged))),
        ("margin", Some(worth - cost), format!("{} {worded} − {} cost", m(worth), m(cost))), ("margin_pct", (worth > Decimal::ZERO).then(|| two((worth - cost) * Decimal::ONE_HUNDRED / worth)), format!("{} margin ÷ {} {worded}", m(worth - cost), m(worth)))]); }
    MEANING.iter().filter_map(|d| out.iter().find(|x| x.0 == d.0).map(|(k, v, f)| json!({"key": k, "label": d.1, "format": d.2, "value": v.map(|v| serde_json::Number::from_f64(num(two(v)))), "formula": f, "definition": d.3, "differs": if d.4.is_empty() { Value::Null } else { d.4.into() }}))).collect()
}
fn num(d: Decimal) -> f64 { rust_decimal::prelude::ToPrimitive::to_f64(&d).unwrap_or(0.0) }
