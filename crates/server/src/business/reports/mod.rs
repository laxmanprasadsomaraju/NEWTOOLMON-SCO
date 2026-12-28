//! Reports: each is one SQL query plus a description of its columns. All money is in the organisation's currency.
mod ahead; mod drill; mod money; pub use money::TO_COME; mod sales; pub mod targets; mod work;
use super::util::*;
use crate::{context::evidence, ctx::{App, Ctx, Tx}, error::{Error, Result, bad, field, not_found}};
use axum::{Json, Router, extract::{Path, Query}, http::header, response::{IntoResponse, Response}, routing::{get, post}};
use chrono::{Datelike, Days, Months, NaiveDate};
use keystead_core::{caps::{Access, Module}, money as calc};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/reports", get(index_h)).route("/reports/{name}", get(report_h)).route("/reports/{name}/drill", post(drill::drill_h)) }

#[derive(Clone, Copy, PartialEq)] enum Need { /** Finance readers and managers. */ Money, /** Anyone in sales. */ Sales, /** Everyone, but only managers see others. */ Own }
#[derive(Clone, Copy)] enum Span { Month, Year, Around, Ahead, /** From today. */ Next, Any }
struct Def { name: &'static str, title: &'static str, /** How the figure is worked out, for whoever reads it. */ how: &'static str, need: Need, span: Span, groups: &'static [&'static str] }

const DEFS: &[Def] = &[
    Def { name: "utilization", title: "Utilisation", how: "Hours logged ÷ hours available. Available hours are working hours less holidays and time off; planned time doesn't count. Your organisation can measure against agreed hours instead. Target hours are available hours × the target of each day; days without a target count neither for nor against it.", need: Need::Own, span: Span::Month, groups: &["user", "team", "role", "week", "month", "user_week", "role_week", "level"] },
    Def { name: "team-performance", title: "Team performance", how: "Value is billable hours × the billing rate, cost is all hours × the cost rate. Margin is value less cost.", need: Need::Money, span: Span::Month, groups: &["team", "user", "role", "month", "level"] },
    Def { name: "time", title: "Time", how: "All time logged in the period, without planned time. Value is billable hours × the billing rate.", need: Need::Own, span: Span::Month, groups: &["user", "project", "company", "work_type", "item", "date", "week", "month", "level"] },
    Def { name: "billable", title: "Billable time", how: "Billable hours ÷ all hours logged. Value is billable hours × the billing rate, and counts as invoiced once it is on an issued invoice.", need: Need::Money, span: Span::Month, groups: &["user", "project", "company", "work_type", "month", "level"] },
    Def { name: "availability", title: "Hours free ahead", how: "Available hours are working hours less holidays and time off. Free is available less booked, so it falls below zero where more is booked than there is. Bookings that aren't certain yet stand beside them and don't count.", need: Need::Own, span: Span::Next, groups: &["week", "month", "user", "role", "team", "user_week", "role_week", "level"] },
    Def { name: "planned-vs-actual", title: "Planned vs actual hours", how: "Booked hours of each day, without days off and without bookings that aren't certain, beside the hours logged. Time people planned in their own calendar is shown by itself, as it often lies inside a booking. Bookings have no type of work.", need: Need::Own, span: Span::Month, groups: &["project", "user", "work_type", "company", "role", "week", "month", "level"] },
    Def { name: "time-away", title: "Time off", how: "Working days and hours people were or will be away with approval. Weekends, holidays and days somebody doesn't work aren't counted, and a half day counts as half.", need: Need::Own, span: Span::Year, groups: &["user", "type", "role", "team", "month"] },
    Def { name: "profitability", title: "Profitability", how: "Revenue less labour, expenses and bills. Revenue is the value of the work when billed by time, price × progress when the price is fixed, and what was invoiced otherwise.", need: Need::Money, span: Span::Year, groups: &["project", "company", "manager", "billing"] },
    Def { name: "wip", title: "Work in progress", how: "Revenue earned so far less what has been invoiced, for each project. Fixed prices are earned in step with the hours used.", need: Need::Money, span: Span::Any, groups: &["project", "company"] },
    Def { name: "quoted-vs-actual", title: "Quoted vs actual", how: "Hours logged ÷ hours quoted. Without quoted hours the project's own hour budget is used.", need: Need::Money, span: Span::Any, groups: &["project", "phase"] },
    Def { name: "expected", title: "Expected at completion", how: "Running projects. Expected cost is the cost so far, plus booked and planned hours from today × the cost rate, plus supplier orders not billed yet. Expected revenue adds those hours × the billing rate when billed by time, and the rest of the price when it is fixed. Tentative bookings don't count.", need: Need::Money, span: Span::Any, groups: &["project", "company", "manager"] },
    Def { name: "revenue-recognition", title: "Revenue recognition", how: "Revenue in the period it was earned: the value of the work when billed by time, price × progress when the price is fixed, and what was invoiced otherwise.", need: Need::Money, span: Span::Year, groups: &["month", "project"] },
    Def { name: "revenue-forecast", title: "Revenue forecast", how: "Invoices, drafts, retainers still to invoice and sold work not yet invoiced, plus each open deal × its chance of winning. Anything late counts today.", need: Need::Money, span: Span::Ahead, groups: &["month"] },
    Def { name: "receivables-aging", title: "Receivables ageing", how: "What is unpaid on issued invoices, less unused credit, by the days since the due date.", need: Need::Money, span: Span::Any, groups: &["company", "document"] },
    Def { name: "cash-flow", title: "Cash flow", how: "Payments and approved expenses on the day they happened, plus unpaid invoices and bills on the day they are due.", need: Need::Money, span: Span::Around, groups: &["month"] },
    Def { name: "supplier-costs", title: "Supplier costs", how: "Bills received plus expenses, without tax. Orders are shown beside them and not added to the cost.", need: Need::Money, span: Span::Year, groups: &["supplier", "project", "month"] },
    Def { name: "detailed-financial", title: "Detailed financials", how: "Income is what was invoiced less credit, without tax. Cost is bills, expenses and all hours × the cost rate.", need: Need::Money, span: Span::Year, groups: &["none", "account", "type", "month", "project", "company"] },
    Def { name: "targets", title: "Targets", how: "What was reached in the target's own period ÷ the target.", need: Need::Money, span: Span::Year, groups: &["target"] },
    Def { name: "sales-pipeline", title: "Sales pipeline", how: "The value of open deals. The weighted value is each deal × its chance of winning.", need: Need::Sales, span: Span::Any, groups: &["stage", "owner", "company", "month"] },
    Def { name: "sales-performance", title: "Sales performance", how: "Deals won ÷ deals closed in the period. Days to win run from the day the deal was added to the day it was won.", need: Need::Sales, span: Span::Year, groups: &["owner", "month", "company", "source"] },
];

/// What was asked for, after defaults.
pub struct Params { from: Option<NaiveDate>, to: Option<NaiveDate>, week_start: i32, group: &'static str, project: Option<Uuid>, company: Option<Uuid>, user: Option<Uuid>, /** Shares are of agreed hours, not of available ones. */ contracted: bool, /** The caller may see rates and margins. */ money: bool }

type Col = (&'static str, &'static str, &'static str);
#[derive(Default)]
pub struct Report {
    cols: Vec<Col>, rows: Vec<Value>,
    /// Columns that add up.
    sum: &'static [&'static str],
    /// Percentages of totals: (column, part, whole).
    ratio: &'static [(&'static str, &'static str, &'static str)],
    chart: Value, totals: Value,
}
fn chart(kind: &str, x: &str, series: &[(&str, &str)]) -> Value { json!({"type": kind, "x": x, "series": series.iter().map(|(k, l)| json!({"key": k, "label": l})).collect::<Vec<_>>()}) }
/// Heading of the grouping column.
fn heading(g: &str) -> &'static str { match g { "user" => "Person", "owner" => "Owner", "manager" => "Manager", "team" => "Team", "role" => "Role", "level" => "Level", "project" => "Project", "company" => "Client", "supplier" => "Supplier", "work_type" => "Work type", "item" => "Item", "date" => "Date", "week" => "Week", "user_week" => "Person and week", "role_week" => "Role and week", "month" => "Month", "stage" => "Stage", "source" => "Source", "phase" => "Phase", "document" => "Document", "account" => "Account", "type" => "Type", "billing" => "Billing", _ => "Name" } }

fn may(tx: &Tx, n: Need) -> bool {
    let money = tx.who.money() || tx.who.can(Module::Finance, Access::Analytics);
    match n { Need::Money => money, Need::Sales => tx.who.can(Module::Crm, Access::Analytics), Need::Own => money || tx.who.can(Module::Time, Access::Analytics) }
}
async fn index_h(ctx: Ctx) -> Result<Json<Value>> {
    let tx = ctx.tx().await?;
    Ok(Json(json!(DEFS.iter().filter(|d| may(&tx, d.need)).map(|d| json!({"name": d.name, "title": d.title, "how": d.how, "group_bys": d.groups})).collect::<Vec<_>>())))
}

#[derive(Default, Clone, Deserialize)] #[serde(default)]
pub struct Q { from: Option<NaiveDate>, to: Option<NaiveDate>, group_by: Option<String>, project_id: Option<Uuid>, company_id: Option<Uuid>, user_id: Option<Uuid>, /** `available` (default) or `contracted` hours as the whole. */ basis: Option<keystead_core::timesheet::Basis>, format: Option<String>, evidence: bool }

/// One person, project or client to look at.
#[derive(Default, Clone)] pub struct Only { pub user: Option<Uuid>, pub project: Option<Uuid>, pub company: Option<Uuid> }
impl Q { pub fn of(span: Option<(NaiveDate, NaiveDate)>, group_by: Option<&str>, only: &Only) -> Q { Q { basis: None, from: span.map(|s| s.0), to: span.map(|s| s.1), group_by: group_by.map(Into::into), project_id: only.project, company_id: only.company, user_id: only.user, format: None, evidence: false } } }
type Known = (&'static str, &'static str, &'static [&'static str], &'static str);
/// The reports the reader may open: (name, title, groupings, how it is worked out).
pub fn readable(tx: &Tx) -> Vec<Known> { DEFS.iter().filter(|d| may(tx, d.need)).map(|d| (d.name, d.title, d.groups, d.how)).collect() }
async fn report_h(ctx: Ctx, Path(name): Path<String>, Query(q): Query<Q>, axum::extract::RawQuery(raw): axum::extract::RawQuery) -> Result<Response> {
    let mut tx = ctx.tx().await?;
    let csv = match q.format.as_deref() { None | Some("json") => false, Some("csv") => true, _ => return field("format", "Use json or csv") };
    let wants = q.evidence; let mut v = build(&mut tx, &name, q).await?;
    if wants && !csv { let title = DEFS.iter().find(|d| d.name == name).map_or("", |d| d.title); v["evidence"] = evidence::of_report(&mut tx, &name, title, &v, evidence::About { kind: "report", title: title.into(), metric: None, again: ("GET", format!("/reports/{name}?{}", raw.unwrap_or_default()), Value::Null) }).await?; }
    if !csv { return Ok(Json(v).into_response()); }
    Ok(csv_response(&name, &v))
}
/// Rows and columns as a spreadsheet that is safe to open.
pub(crate) fn csv_response(name: &str, v: &Value) -> Response { ([(header::CONTENT_TYPE, "text/csv; charset=utf-8".to_string()), (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{name}.csv\""))], to_csv(v)).into_response() }

/// The report that was asked for with its defaults filled in, refused when the reader may not see it.
async fn params(tx: &mut Tx, name: &str, q: Q) -> Result<(&'static Def, Params, Org)> {
    let d = DEFS.iter().find(|d| d.name == name).ok_or_else(|| not_found(&format!("Report `{name}`")))?;
    if !may(tx, d.need) { return Err(Error::Forbidden("You don't have access to this report".into())); }
    let group = match q.group_by.as_deref().filter(|g| !g.is_empty()) { None => d.groups[0], Some(g) => match d.groups.iter().find(|x| **x == g) { Some(g) => g, None => return field("group_by", format!("Group by {}", d.groups.join(", "))) } };
    let money = tx.who.money() || tx.who.can(Module::Finance, Access::Analytics);
    let user = if d.need == Need::Own && !money { Some(super::time::whose(tx, q.user_id)?) } else { q.user_id };
    let o = org(tx).await?;
    let month = o.today.with_day(1).unwrap_or(o.today);
    let ahead = |m: u32| month.checked_add_months(Months::new(m)).and_then(|d| d.pred_opt());
    let (from, to) = match d.span {
        Span::Month => (Some(month), Some(o.today)), Span::Year => (month.with_month(1), Some(o.today)), Span::Any => (None, None),
        Span::Around => (month.checked_sub_months(Months::new(2)), ahead(6)), Span::Ahead => (Some(month), ahead(6)), Span::Next => (Some(o.today), ahead(3)),
    };
    let (from, to) = (q.from.or(from.filter(|f| q.to.is_none_or(|t| t >= *f))), q.to.or(to.filter(|t| q.from.is_none_or(|f| *t >= f))));
    // A start after the default end (or the reverse) leaves the other side open; close it at a year.
    let (from, to) = match (from, to, d.span) { (_, _, Span::Any) => (from, to), (Some(f), None, _) => (from, f.checked_add_days(Days::new(365))), (None, Some(t), _) => (t.checked_sub_days(Days::new(365)), to), _ => (from, to) };
    if let (Some(f), Some(t)) = (from, to) { if t < f { return field("to", "The end can't be before the start"); }
        if (t - f).num_days() > 3700 { return bad("Choose a period of up to ten years"); } }
    let contracted = q.basis.unwrap_or(crate::business::rules::org_policy(tx).await?.basis) == keystead_core::timesheet::Basis::Contracted;
    let p = Params { from, to, week_start: o.week_start, group, project: q.project_id, company: q.company_id, user, contracted, money };
    Ok((d, p, o))
}
async fn compute(tx: &mut Tx, name: &str, p: &Params) -> Result<Report> {
    let mut r = match name {
        "availability" => ahead::availability(tx, p).await, "planned-vs-actual" => ahead::planned(tx, p).await, "time-away" => ahead::time_off(tx, p).await,
        "utilization" => work::utilization(tx, p).await, "team-performance" => work::team(tx, p).await, "time" => work::time(tx, p).await, "billable" => work::billable(tx, p).await,
        "profitability" => money::profitability(tx, p).await, "wip" => money::wip(tx, p).await, "expected" => money::expected(tx, p).await, "quoted-vs-actual" => money::quoted(tx, p).await, "revenue-recognition" => money::recognition(tx, p).await,
        "revenue-forecast" => money::forecast(tx, p).await, "receivables-aging" => money::aging(tx, p).await, "cash-flow" => money::cash(tx, p).await, "supplier-costs" => money::suppliers(tx, p).await, "detailed-financial" => money::detailed(tx, p).await,
        "targets" => targets::report(tx, p).await, "sales-pipeline" => sales::pipeline(tx, p).await, _ => sales::performance(tx, p).await,
    }?;
    r.totals = totals(&r);
    // Exact figures behind rounded ones, only there so that totals don't add up the roundings.
    for row in &mut r.rows { if let Some(m) = row.as_object_mut() { m.retain(|k, _| !k.starts_with('_')); } }
    Ok(r)
}

pub async fn build(tx: &mut Tx, name: &str, q: Q) -> Result<Value> {
    let (d, p, o) = params(tx, name, q).await?; let r = compute(tx, name, &p).await?;
    let unknown: Vec<String> = sqlx::query_scalar("select distinct currency from (select currency from deals where deleted_at is null union select currency from projects where deleted_at is null union select currency from retainers where deleted_at is null) c where currency is not null and fx_rate(currency, org_today()) is null order by 1").fetch_all(&mut *tx.c).await?;
    let warnings: Vec<String> = if d.need == Need::Own { vec![] } else { unknown.iter().map(|c| format!("There is no exchange rate for {c}, so those amounts are counted one to one")).collect() };
    Ok(json!({"name": d.name, "title": d.title, "how": d.how, "from": p.from, "to": p.to, "group_by": p.group, "group_bys": d.groups, "currency": o.base, "columns": r.cols.iter().map(|(k, l, f)| json!({"key": k, "label": l, "format": f, "drill": drill::opens(name, p.group, k)})).collect::<Vec<_>>(), "totals": r.totals, "rows": r.rows, "chart": r.chart, "warnings": warnings}))
}

fn totals(r: &Report) -> Value {
    let of = |k: &str| r.rows.iter().filter_map(|row| dec(&row[format!("_{k}")]).or_else(|| dec(&row[k]))).sum::<Decimal>();
    let exact = |k: &str| r.rows.iter().any(|row| row.get(format!("_{k}")).is_some());
    let mut t = Map::new();
    for k in r.sum { t.insert(k.to_string(), calc::json(if exact(k) { calc::round2(of(k)) } else { of(k) })); }
    for (k, part, whole) in r.ratio { let w = of(whole); t.insert(k.to_string(), if w.is_zero() { Value::Null } else { calc::json(calc::round2(of(part) / w * Decimal::ONE_HUNDRED)) }); }
    Value::Object(t)
}

/// Text that a spreadsheet would run as a formula is prefixed with an apostrophe. Numbers are left alone.
fn cell(v: &Value) -> String {
    let s = match v { Value::Null => return String::new(), Value::String(s) => { if s.starts_with(['=', '+', '-', '@', '\t', '\r', '\n']) { format!("'{s}") } else { s.clone() } } o => return o.to_string() };
    if s.contains([',', '"', '\n', '\r', ';']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s }
}
fn to_csv(v: &Value) -> String {
    let cols: Vec<&Value> = v["columns"].as_array().into_iter().flatten().collect();
    let line = |f: &dyn Fn(&Value) -> String| cols.iter().map(|c| f(c)).collect::<Vec<_>>().join(",") + "\r\n";
    let key = |c: &Value| c["key"].as_str().unwrap_or_default().to_string();
    let mut out = line(&|c| cell(&c["label"]));
    for r in v["rows"].as_array().into_iter().flatten() { out += &line(&|c| cell(&r[key(c)])); }
    let first = cols.first().map(|c| key(c)).unwrap_or_default();
    if v["totals"].as_object().is_some_and(|t| !t.is_empty()) { out += &line(&|c| { let k = key(c); if k == first { "Total".into() } else { cell(&v["totals"][k]) } }); }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn csv_cannot_carry_formulas() {
        for s in ["=1+1", "+1", "-1", "@SUM(A1)", "\t=1", "\r=1"] { assert!(cell(&json!(s)).trim_start_matches('"').starts_with('\''), "{s:?}"); }
        assert_eq!(cell(&json!(-5.5)), "-5.5"); assert_eq!(cell(&json!("a,\"b\"")), "\"a,\"\"b\"\"\""); assert_eq!(cell(&json!("=HYPERLINK(\"x\")")), "\"'=HYPERLINK(\"\"x\"\")\"");
    }
}
