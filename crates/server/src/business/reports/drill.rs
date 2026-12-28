//! The records behind any figure of a built-in report. Each report is restated as the rows it is made of ("facts"),
//! so what is listed adds up to the figure that was clicked: the test compares every cell and total.
use super::{Col, Need, Params, Q, compute, heading, params, work};
use crate::{crud, ctx::{Ctx, Tx}, error::{Error, Result, bad, field}, insight::{drill::{self, Ask, Table, describe, narrowed, page}, fields::{Field, Label, Source}, query::Group}, sqlfilter::{self, Target, Ty}};
use axum::{Json, extract::Path, response::Response};
use chrono::NaiveDate;
use keystead_core::{filter::Filter, registry};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::{Postgres, QueryBuilder};
use uuid::Uuid;

#[derive(Deserialize)] pub struct Body { /** The report as it was asked for: period, grouping and filters. */ #[serde(default)] report: Q, /** The figure that was clicked. Default: the first one that adds up. */ #[serde(default)] column: Option<String>, /** The widget it was opened from: period and filters come from there, with the dashboard's locks. */ #[serde(default)] on: Option<crate::insight::locks::On>, #[serde(flatten)] ask: Ask }
pub async fn drill_h(ctx: Ctx, Path(name): Path<String>, Json(mut b): Json<Body>) -> Result<Response> { let mut tx = ctx.tx().await?; if let Some(on) = &b.on { let a = crate::insight::locks::asked(&mut tx, on).await?; if a["report"] != name.as_str() { return field("on", "This widget doesn’t show that report"); } b.report = serde_json::from_value(a).map_err(|e| Error::Bad(e.to_string()))?; } let v = open(&mut tx, &name, b.report, b.column.as_deref(), &b.ask).await?; drill::answer(v, &b.ask, &name) }

/// How a column is made from facts.
pub(super) enum Sum {
    /// Adds up: (one row's part, what is done to the total).
    Add(&'static str, &'static str),
    /// One total over another: (part, whole, factor, decimals, names of both).
    Ratio(&'static str, &'static str, &'static str, u8, [&'static str; 2], &'static str),
    /// How many different ones.
    Distinct(&'static str),
    /// One figure per record, such as how far a project is.
    Max(&'static str),
    /// Everything up to and including the period.
    Running(&'static str),
}
impl Sum {
    /// The exact figure over facts, and the one that is shown.
    pub(super) fn exact(&self) -> (String, String) { match self { Add(e, w) => { let s = format!("coalesce(sum({e}), 0){w}"); (s.clone(), format!("round({s}, 2)")) } Ratio(a, b, w, n, ..) => { let s = format!("(sum({a}){w} / nullif(sum({b}), 0))::numeric"); (s.clone(), format!("round({s}, {n})")) } Max(e) | Running(e) | Distinct(e) => (format!("max({e})"), format!("max({e})")) } }
}
use Sum::*;
const H: &str = " / 60.0";
pub(super) fn made(report: &str, group: &str, col: &str) -> Option<Sum> {
    let time = match col {
        "hours" | "actual_hours" => Some(Add("fact.minutes", H)), "billable_hours" => Some(Add("fact.billable", H)), "non_billable_hours" => Some(Add("(fact.minutes - fact.billable)", H)), "capacity_hours" => Some(Add("fact.capacity", "")), "entries" => Some(Add("fact.n", "")),
        "target_hours" => Some(Add("fact.goal", "")), "target_diff" => Some(Add("(fact.met / 60.0 - fact.goal)", "")), "target_pct" => Some(Ratio("fact.goal", "fact.aimed", " * 100.0", 2, ["Target hours", "Available hours with a target"], "")),
        "utilization_pct" => Some(Ratio("fact.minutes", "fact.capacity", " / 0.6", 2, ["Hours", "Capacity"], H)), "people" => Some(Distinct("fact.user_id")),
        _ => None,
    };
    if time.is_some() { return time; }
    let plain = |c: &'static str| Some(Add(c, ""));
    match (report, col) {
        ("availability", "booked_hours") | ("planned-vs-actual", "planned_hours") => plain("fact.hours_ahead"), ("availability", "tentative_hours") | ("planned-vs-actual", "own_hours") => plain("fact.quoted_hours"), ("availability", "free_hours") => plain("(fact.capacity - fact.hours_ahead)"), ("availability", "booked_pct") => Some(Ratio("fact.hours_ahead", "fact.capacity", " * 100.0", 2, ["Booked hours", "Capacity"], "")),
        ("planned-vs-actual", "over_hours") => plain("(fact.minutes / 60.0 - fact.hours_ahead)"), ("planned-vs-actual", "done_pct") => Some(Ratio("fact.minutes", "fact.hours_ahead", " / 0.6", 2, ["Hours", "Booked hours"], H)),
        ("time-away", "days_off") => plain("fact.days"), ("time-away", "hours_off") => plain("fact.hours_ahead"), ("time-away", "days_asked") => plain("fact.n"),
        ("utilization", "billable_pct") => Some(Ratio("fact.billable", "fact.capacity", " / 0.6", 2, ["Billable hours", "Capacity"], H)),
        ("billable", "billable_pct") => Some(Ratio("fact.billable", "fact.minutes", " * 100.0", 2, ["Billable minutes", "Minutes"], "")),
        ("billable", "invoiced") => plain("fact.invoiced"), ("billable", "uninvoiced") => plain("(fact.value - fact.invoiced)"),
        ("time" | "billable" | "team-performance", "value") => plain("fact.value"), ("time" | "team-performance", "cost") => plain("fact.labor"),
        ("team-performance", "margin") => plain("(fact.value - fact.labor)"), ("team-performance", "margin_pct") => Some(Ratio("(fact.value - fact.labor)", "fact.value", " * 100.0", 2, ["Margin", "Value"], "")),
        ("profitability", "margin_pct") => Some(Ratio("(fact.revenue - fact.labor - fact.expenses - fact.bills)", "fact.revenue", " * 100.0", 2, ["Margin", "Revenue"], "")),
        ("profitability", "margin") => plain("(fact.revenue - fact.labor - fact.expenses - fact.bills)"), ("profitability" | "quoted-vs-actual", "cost") => plain("(fact.labor + fact.expenses + fact.bills)"),
        ("profitability", "labor_cost") => plain("fact.labor"), ("profitability", "expenses") => plain("fact.expenses"), ("profitability", "bills") => plain("fact.bills"),
        ("profitability", "revenue") | ("wip", "earned") | ("revenue-recognition", "recognised") => plain("fact.revenue"), ("profitability" | "wip" | "quoted-vs-actual" | "revenue-recognition", "invoiced") => plain("fact.invoiced"),
        ("wip", "wip") => plain("(case when fact.side > 0 then fact.revenue - fact.invoiced else 0 end)"), ("wip", "deferred") => plain("(case when fact.side < 0 then fact.invoiced - fact.revenue else 0 end)"), ("wip", "net") => plain("(fact.revenue - fact.invoiced)"), ("wip", "progress_pct") if group == "project" => Some(Max("fact.progress")),
        ("quoted-vs-actual", "quoted") => plain("fact.quoted"), ("quoted-vs-actual", "quoted_hours") => plain("fact.quoted_hours"), ("quoted-vs-actual", "hours_difference") => plain("(fact.quoted_hours - fact.minutes / 60.0)"), ("quoted-vs-actual", "actual_value") => plain("fact.value"), ("quoted-vs-actual", "hours_used_pct") => Some(Ratio("fact.minutes", "fact.quoted_hours", " / 0.6", 2, ["Actual hours", "Quoted hours"], H)),
        ("revenue-recognition", "difference") => plain("(fact.revenue - fact.invoiced)"), ("revenue-recognition", "balance") if group == "month" => Some(Running("(fact.revenue - fact.invoiced)")), ("revenue-recognition", "balance") => plain("(fact.revenue - fact.invoiced)"),
        ("expected", "budget") => plain("fact.quoted"), ("expected", "revenue") => plain("fact.revenue"), ("expected", "cost") => plain("(fact.labor + fact.expenses + fact.bills)"), ("expected", "hours_ahead") => plain("fact.hours_ahead"), ("expected", "revenue_ahead") => plain("fact.value_ahead"), ("expected", "cost_ahead") => plain("fact.cost_ahead"),
        ("expected", "revenue_end") => plain("(fact.revenue + fact.value_ahead)"), ("expected", "cost_end") => plain("(fact.labor + fact.expenses + fact.bills + fact.cost_ahead)"), ("expected", "margin_end") => plain("(fact.revenue + fact.value_ahead - fact.labor - fact.expenses - fact.bills - fact.cost_ahead)"),
        ("expected", "margin_end_pct") => Some(Ratio("(fact.revenue + fact.value_ahead - fact.labor - fact.expenses - fact.bills - fact.cost_ahead)", "(fact.revenue + fact.value_ahead)", " * 100.0", 2, ["Margin", "Revenue"], "")),
        ("revenue-forecast", "total") => plain("fact.value"), ("revenue-forecast", "invoiced") => plain("(case when fact.part = 'invoiced' then fact.value else 0 end)"), ("revenue-forecast", "drafts") => plain("(case when fact.part = 'drafts' then fact.value else 0 end)"), ("revenue-forecast", "retainers") => plain("(case when fact.part = 'retainers' then fact.value else 0 end)"), ("revenue-forecast", "backlog") => plain("(case when fact.part = 'backlog' then fact.value else 0 end)"), ("revenue-forecast", "pipeline") => plain("(case when fact.part = 'pipeline' then fact.value else 0 end)"),
        ("receivables-aging", "total") => plain("fact.value"), ("receivables-aging", "current") => plain("(case when fact.part = '0' then fact.value else 0 end)"), ("receivables-aging", "d30") => plain("(case when fact.part = '1' then fact.value else 0 end)"), ("receivables-aging", "d60") => plain("(case when fact.part = '2' then fact.value else 0 end)"), ("receivables-aging", "d90") => plain("(case when fact.part = '3' then fact.value else 0 end)"), ("receivables-aging", "older") => plain("(case when fact.part = '4' then fact.value else 0 end)"),
        ("cash-flow", "received") => plain("(case when fact.part = 'received' then fact.value else 0 end)"), ("cash-flow", "paid") => plain("(case when fact.part = 'paid' then fact.value else 0 end)"), ("cash-flow", "expected_in") => plain("(case when fact.part = 'expected_in' then fact.value else 0 end)"), ("cash-flow", "expected_out") => plain("(case when fact.part = 'expected_out' then fact.value else 0 end)"),
        ("cash-flow", "net") => plain("(case when fact.part in ('received', 'expected_in') then fact.value else -fact.value end)"), ("cash-flow", "cumulative") => Some(Running("(case when fact.part in ('received', 'expected_in') then fact.value else -fact.value end)")),
        ("supplier-costs", "ordered") => plain("fact.quoted"), ("supplier-costs", "billed") => plain("fact.bills"), ("supplier-costs", "expenses") => plain("fact.expenses"), ("supplier-costs", "cost") => plain("(fact.bills + fact.expenses)"), ("supplier-costs", "outstanding") => plain("fact.value"),
        ("detailed-financial", "income") => plain("fact.revenue"), ("detailed-financial", "cost") => plain("fact.bills"), ("detailed-financial", "profit") => plain("(fact.revenue - fact.bills)"),
        ("targets", "actual") => plain("fact.value"), ("targets", "target") => plain("fact.quoted"), ("targets", "difference") => plain("(fact.value - fact.quoted)"), ("targets", "attainment_pct") => Some(Ratio("fact.value", "fact.quoted", " * 100.0", 2, ["Actual", "Target"], "")),
        ("sales-pipeline", "deals") => plain("fact.n"), ("sales-pipeline", "value") => plain("fact.value"), ("sales-pipeline", "weighted") => plain("fact.revenue"), ("sales-pipeline", "average") => Some(Ratio("fact.value", "fact.n", "", 2, ["Value", "Deals"], "")),
        ("sales-performance", "won") => plain("(case when fact.part = 'won' then 1 else 0 end)"), ("sales-performance", "lost") => plain("(case when fact.part = 'lost' then 1 else 0 end)"), ("sales-performance", "won_value") => plain("(case when fact.part = 'won' then fact.value else 0 end)"), ("sales-performance", "lost_value") => plain("(case when fact.part = 'lost' then fact.value else 0 end)"),
        ("sales-performance", "win_rate") => Some(Ratio("(case when fact.part = 'won' then 1 else 0 end)", "fact.n", " * 100.0", 2, ["Won", "Closed"], "")), ("sales-performance", "average") => Some(Ratio("(case when fact.part = 'won' then fact.value else 0 end)", "(case when fact.part = 'won' then 1 else 0 end)", "", 2, ["Won value", "Won"], "")), ("sales-performance", "days_to_win") => Some(Ratio("(case when fact.part = 'won' then fact.days else 0 end)", "(case when fact.part = 'won' then 1 else 0 end)", "", 1, ["Days", "Won"], "")),
        _ => None,
    }
}

/// Whether a column's figures can be opened.
pub fn opens(report: &str, group: &str, col: &str) -> bool { made(report, group, col).is_some() }

/// What every fact can carry. Anything a report doesn't fill in is null, or 0 for figures.
const TEXTS: &[&str] = &["name", "number", "status", "account", "type", "source", "part"];
const IDS: &[&str] = &["user_id", "project_id", "company_id", "phase_id", "work_type_id", "item_id", "supplier_id", "owner_id", "stage_id", "target_id", "document_id", "ref"];
const DATES: &[&str] = &["date", "due"];
const FIGURES: &[&str] = &["n", "minutes", "billable", "capacity", "value", "labor", "revenue", "invoiced", "expenses", "bills", "quoted", "quoted_hours", "days", "goal", "aimed", "met", "hours_ahead", "value_ahead", "cost_ahead"];
/// One SELECT of facts: the kind of record, its id, what is known about it, and where it comes from.
fn sel(kind: &str, id: &str, set: &[(&str, &str)], from: &str) -> String {
    debug_assert!(set.iter().all(|s| s.0 == "progress" || s.0 == "early" || TEXTS.contains(&s.0) || IDS.contains(&s.0) || DATES.contains(&s.0) || FIGURES.contains(&s.0)), "{set:?}");
    let v = |k: &str| set.iter().find(|s| s.0 == k).map(|s| s.1);
    let cols = |l: &[&str], ty: &str, none: &str| l.iter().map(|k| format!(", ({})::{ty} as {k}", v(k).unwrap_or(none))).collect::<String>();
    format!("select '{kind}'::text as kind, ({id})::uuid as id{}{}{}{}, ({})::numeric as progress, {} as early from {from}", cols(TEXTS, "text", "null"), cols(IDS, "uuid", "null"), cols(DATES, "date", "null"), cols(FIGURES, "numeric", "0"), v("progress").unwrap_or("null"), v("early").unwrap_or("false"))
}

/// Dates and ids as literals. They have been parsed, so there is nothing in them to escape.
fn date_lit(d: Option<NaiveDate>) -> String { d.map_or("null::date".into(), |d| format!("'{d}'::date")) }
fn id_lit(d: Option<Uuid>) -> String { d.map_or("null::uuid".into(), |d| format!("'{d}'::uuid")) }
/// ` and expr = id`, when there is one to look for.
fn only(e: &str, id: Option<Uuid>) -> String { id.map_or(String::new(), |id| format!(" and {e} = '{id}'::uuid")) }
fn between(e: &str, a: Option<NaiveDate>, z: Option<NaiveDate>) -> String { a.map_or(String::new(), |d| format!(" and {e} >= '{d}'::date")) + &z.map_or(String::new(), |d| format!(" and {e} <= '{d}'::date")) }

const SENT: &str = "('draft','pending_approval','approved','void')";
const ENTRY: &str = "coalesce((select nullif(e.note, '') from time_entries e where e.id = w.id), (select i.name from items i where i.id = w.item_id and board_access(i.board_id) <> 'none'), (select t.name from work_types t where t.id = w.work_type_id), 'Time')";
const SPENT: &str = "(select e.name from expenses e where e.id = w.id)";
/// What a project's status is called here: the organisation's own name for it, or the built-in one.
const PR_STATUS: &str = "coalesce((select s.name from project_statuses s where s.id = pr.status_id and s.deleted_at is null), pr.status)";
const BX_STATUS: &str = "coalesce((select s.name from project_statuses s where s.id = bx.status_id and s.deleted_at is null), bx.status)";
const DOC: &str = "coalesce(nullif(d.title, ''), d.number, 'Draft')";

/// Time worked, one row per entry, and hours available, one row per person and day.
fn worked(p: &Params, capacity: bool) -> Vec<String> {
    let mut out = vec![sel("time_entries", "w.id", &[("name", ENTRY), ("date", "w.date"), ("user_id", "w.user_id"), ("project_id", "w.project_id"), ("company_id", "w.company_id"), ("phase_id", "w.phase_id"), ("work_type_id", "w.work_type_id"), ("item_id", "w.item_id"), ("n", "1"), ("minutes", "w.minutes"), ("billable", "w.billable_minutes"), ("met", if capacity { "case when (select t.pct from target_on(w.user_id, w.date) t) is not null then w.billable_minutes else 0 end" } else { "0" }), ("value", "w.value"), ("labor", "w.cost"), ("invoiced", "case when exists (select 1 from ledger_lines l where l.id = w.document_line_id) then w.value else 0 end")],
        &format!("work_ledger w where w.source = 'time'{}{}{}{}", between("w.date", p.from, p.to), only("w.project_id", p.project), only("w.company_id", p.company), only("w.user_id", p.user)))];
    if capacity { out.extend(available(p)); }
    out
}
fn available(p: &Params) -> Option<String> {
    if matches!(p.group, "user" | "team" | "role" | "level" | "week" | "month" | "user_week" | "role_week") && p.project.is_none() && p.company.is_none() {
        let h = if p.contracted { "c.contract" } else { "c.capacity" };
        return Some(sel("capacity", "null", &[("name", if p.contracted { "'Agreed for that day'" } else { "'Available that day'" }), ("date", "c.day"), ("user_id", "c.user_id"), ("capacity", h), ("aimed", "case when a.pct is not null then c.capacity else 0 end"), ("goal", "coalesce(c.capacity * a.pct / 100, 0)")], &format!("people_days(coalesce({}, org_today()), coalesce({}, org_today())) c left join target_spans(coalesce({}, org_today()), coalesce({}, org_today())) a on a.user_id = c.user_id and c.day between a.first_day and a.last_day where {h} > 0{}", date_lit(p.from), date_lit(p.to), date_lit(p.from), date_lit(p.to), only("c.user_id", p.user))));
    }
    None
}
/// What is booked, a line for each person and day. Without a person nobody's hours are taken yet.
fn booked(p: &Params, set: &[(&str, &str)]) -> String {
    let mut all = vec![("name", "coalesce((select nullif(k.note, '') from bookings k where k.id = b.id), 'Booking')"), ("date", "b.day"), ("user_id", "b.user_id"), ("project_id", "b.project_id"), ("company_id", "pr.company_id"), ("item_id", "b.item_id")]; all.extend(set);
    sel("bookings", "b.id", &all, &format!("booking_days(coalesce({}, org_today()), coalesce({}, org_today())) b left join projects pr on pr.id = b.project_id where b.user_id is not null{}{}{}", date_lit(p.from), date_lit(p.to), only("b.project_id", p.project), only("pr.company_id", p.company), only("b.user_id", p.user)))
}
const OFF: &str = "case x.kind when 'vacation' then 'Holiday leave' when 'sick' then 'Sick' when 'parental' then 'Parental leave' when 'public_holiday' then 'Public holiday' else 'Other' end";

/// A project's money, restated: `spans` is a query of (a, z) periods, each worked out on its own like the report does.
fn earned(p: &Params, spans: &str, wants: &[&str], early: &str) -> Vec<String> {
    let has = |k: &str| wants.contains(&k);
    let pf = format!("({spans}) span cross join lateral project_financials({}, {}, span.a, span.z) f join projects pr on pr.id = f.project_id and ({m}::uuid is null or pr.manager_id = {m})", id_lit(p.project), id_lit(p.company), m = id_lit(p.user));
    // Fixed prices are earned as the project progresses; everything else as it is worked or billed.
    let fixed = "(pr.billing = 'fixed' and f.contract_value is not null and f.progress is not null)"; let within = |e: &str| format!("(span.a is null or {e} >= span.a) and (span.z is null or {e} <= span.z)");
    let mut out = vec![];
    if has("work") {
        let base = [("date", "w.date"), ("user_id", "w.user_id"), ("project_id", "w.project_id"), ("company_id", "pr.company_id"), ("phase_id", "w.phase_id"), ("work_type_id", "w.work_type_id"), ("item_id", "w.item_id"), ("early", early), ("minutes", "w.minutes"), ("value", "w.value"), ("revenue", "case when pr.billing = 'time_materials' then w.value else 0 end")];
        for (kind, source, name, cost) in [("time_entries", "time", ENTRY, "labor"), ("expenses", "expense", SPENT, "expenses")] { let mut set = base.to_vec(); set.extend([("name", name), (cost, "w.cost")]); out.push(sel(kind, "w.id", &set, &format!("{pf} join work_ledger w on w.project_id = f.project_id and w.source = '{source}' and {}", within("w.date")))); }
    }
    if has("lines") {
        // What was billed beyond the work itself. A line made from tracked time or expenses is already counted above.
        let billed = format!("case when {fixed} then 0 else case when l.kind in ('invoice','credit_note') and not l.deduction then l.net else 0 end - case when pr.billing = 'time_materials' and l.kind = 'invoice' then coalesce((select sum(k.value) from work_ledger k where k.document_line_id = l.id and k.project_id in (select project_id from project_financials({}, {}, null, null))), 0) else 0 end end", id_lit(p.project), id_lit(p.company));
        out.push(sel("documents", "l.document_id", &[("ref", "l.id"), ("name", "l.name"), ("number", "l.number"), ("status", "l.status"), ("date", "l.issue_date"), ("project_id", "l.project_id"), ("company_id", "pr.company_id"), ("phase_id", "l.phase_id"), ("early", early), ("bills", "case when l.kind = 'bill' then l.net else 0 end"), ("revenue", &billed)], &format!("{pf} join ledger_lines l on l.project_id = f.project_id and l.kind in ('invoice','credit_note','bill') and {}", within("l.issue_date"))));
    }
    if has("fixed") { out.push(sel("projects", "pr.id", &[("name", "pr.name || ': price × progress'"), ("number", "pr.number"), ("status", PR_STATUS), ("date", "coalesce(span.z, org_today())"), ("project_id", "pr.id"), ("company_id", "pr.company_id"), ("early", early), ("revenue", &format!("case when {fixed} then f.revenue else 0 end")), ("progress", "f.progress")], &pf)); }
    if has("docs") { out.push(sel("documents", "d.id", &[("name", DOC), ("number", "d.number"), ("status", "d.status"), ("date", "d.issue_date"), ("due", "d.due_date"), ("project_id", "d.project_id"), ("company_id", "pr.company_id"), ("owner_id", "d.owner_id"), ("early", early), ("invoiced", "d.subtotal_base")], &format!("{pf} join documents d on d.project_id = f.project_id and d.deleted_at is null and d.kind in ('invoice','prepayment_invoice','credit_note') and d.status not in ('draft','pending_approval','approved','void','declined') and {}", within("d.issue_date")))); }
    if has("quote") { out.push(sel("projects", "pr.id", &[("name", "pr.name || ': what was agreed'"), ("number", "pr.number"), ("status", PR_STATUS), ("date", "pr.start_date"), ("project_id", "pr.id"), ("company_id", "pr.company_id"), ("quoted", "coalesce(f.contract_value, 0)"), ("quoted_hours", "coalesce(nullif(f.quoted_hours, 0), pr.budget_hours, 0)")], &pf)); }
    out
}
fn span(a: Option<NaiveDate>, z: Option<NaiveDate>) -> String { format!("select {} a, {} z", date_lit(a), date_lit(z)) }
fn months(p: &Params) -> String { format!("select greatest(m::date, {a}) a, least((m + interval '1 month' - interval '1 day')::date, {z}) z from generate_series(date_trunc('month', {a}::timestamp), {z}::timestamp, interval '1 month') m", a = date_lit(p.from), z = date_lit(p.to)) }

pub(super) struct Facts { pub from: String, groups: &'static [&'static str] }
pub(super) fn facts(report: &str, p: &Params, running: bool) -> Facts {
    const TIME: &[&str] = &["company", "project", "user", "team", "role", "level", "work_type", "item", "month", "week", "date"];
    const MONEY: &[&str] = &["company", "project", "phase", "user", "manager", "billing", "month", "kind"];
    let doc = |more: &str| format!("documents d where d.deleted_at is null and {more}{}{}", only("d.project_id", p.project), only("d.company_id", p.company));
    let (rows, groups): (Vec<String>, &'static [&'static str]) = match report {
        "availability" => { let mut r = vec![booked(p, &[("hours_ahead", "case when b.tentative then 0 else b.net end"), ("quoted_hours", "case when b.tentative then b.net else 0 end")])]; r.extend(available(p)); (r, &["user", "team", "role", "level", "week", "month", "date", "project", "company", "kind"]) }
        "planned-vs-actual" => {
            let mut r = worked(p, false); r.push(booked(p, &[("hours_ahead", "case when b.tentative then 0 else b.net end")]));
            r.push(sel("time_entries", "e.id", &[("name", "coalesce(nullif(e.note, ''), 'Planned time')"), ("date", "e.date"), ("user_id", "e.user_id"), ("project_id", "e.project_id"), ("company_id", "coalesce(e.company_id, pr.company_id)"), ("work_type_id", "e.work_type_id"), ("item_id", "e.item_id"), ("quoted_hours", "e.minutes / 60.0")], &format!("time_entries e left join projects pr on pr.id = e.project_id where e.deleted_at is null and e.status = 'planned'{}{}{}{}", between("e.date", p.from, p.to), only("e.project_id", p.project), only("coalesce(e.company_id, pr.company_id)", p.company), only("e.user_id", p.user))));
            (r, TIME)
        }
        // Two requests for one day are one day away.
        "time-away" => (vec![sel("time_off", "x.id", &[("name", OFF), ("type", OFF), ("status", "x.status"), ("date", "c.day"), ("user_id", "x.user_id"), ("days", "case when x.status = 'approved' then x.share else 0 end"), ("hours_ahead", "case when x.status = 'approved' then (c.contract - c.holiday - c.blocked) * x.share else 0 end"), ("n", "case when x.status = 'requested' then x.share else 0 end")],
            &format!("people_days(coalesce({a}, org_today()), coalesce({z}, org_today())) c join lateral (select o.id, o.user_id, o.kind, o.status, case when o.half_day then 0.5 else 1 end share from time_off o where o.user_id = c.user_id and c.day between o.start_date and o.end_date and o.status in ('approved', 'requested') and o.deleted_at is null order by o.status, o.half_day, o.id limit 1) x on true where c.contract - c.holiday - c.blocked > 0{}", only("x.user_id", p.user), a = date_lit(p.from), z = date_lit(p.to)))], &["user", "team", "role", "type", "week", "month", "date"]),
        "utilization" | "team-performance" => (worked(p, true), &["user", "team", "role", "level", "month", "week", "date", "project", "company", "work_type", "kind"]), "time" | "billable" => (worked(p, false), TIME),
        "profitability" => (earned(p, &span(p.from, p.to), &["work", "lines", "fixed", "docs"], "false"), MONEY),
        "wip" => { let r = earned(p, &span(None, p.to), &["work", "lines", "fixed", "docs"], "false"); return Facts { from: format!("(select r.*, sum(r.revenue - r.invoiced) over (partition by r.project_id) as side from ({}) r) fact", r.join(" union all ")), groups: MONEY }; }
        "expected" => {
            let (one, of) = (id_lit(p.project), id_lit(p.company)); let mut r = earned(p, &span(None, None), &["work", "lines", "fixed", "quote"], "false");
            for (kind, name) in [("bookings", "coalesce((select nullif(k.note, '') from bookings k where k.id = a.id), 'Booking')"), ("time_entries", "coalesce((select nullif(k.note, '') from time_entries k where k.id = a.id), 'Planned time')"), ("documents", "(select coalesce(nullif(k.title, ''), k.number, 'Order') from documents k where k.id = a.id)")] {
                r.push(sel(kind, "a.id", &[("name", name), ("date", "a.date"), ("user_id", "a.user_id"), ("project_id", "a.project_id"), ("company_id", "pr.company_id"), ("hours_ahead", "a.hours"), ("value_ahead", "case when pr.billing = 'fixed' then 0 else a.value end"), ("cost_ahead", "a.cost")], &format!("project_ahead({one}, {of}) a join projects pr on pr.id = a.project_id where a.kind = '{kind}' and not a.tentative{}", only("pr.manager_id", p.user))));
            }
            r.push(sel("projects", "pr.id", &[("name", "pr.name || ': rest of the agreed price'"), ("number", "pr.number"), ("status", PR_STATUS), ("date", "coalesce(pr.due_date, org_today())"), ("project_id", "pr.id"), ("company_id", "pr.company_id"), ("value_ahead", "coalesce(f.contract_value - f.revenue, 0)")], &format!("project_financials({one}, {of}, null, null) f join projects pr on pr.id = f.project_id where pr.billing = 'fixed' and pr.status <> 'cancelled'{}", only("pr.manager_id", p.user))));
            r.push(sel("projects", "pr.id", &[("name", "pr.name || ': past the agreed maximum, not billed'"), ("number", "pr.number"), ("status", PR_STATUS), ("date", "org_today()"), ("project_id", "pr.id"), ("company_id", "pr.company_id"), ("value_ahead", "-o.over")], &format!("project_financials({one}, {of}, null, null) f join projects pr on pr.id = f.project_id cross join lateral (select over_cap(pr.id, f.revenue + coalesce((select sum(value) from project_ahead(pr.id, null) where not tentative), 0)) as over) o where pr.status <> 'cancelled' and o.over > 0{}", only("pr.manager_id", p.user))));
            return Facts { from: format!("(select r.* from ({}) r join projects g on g.id = r.project_id{}) fact", r.join(" union all "), if p.project.is_some() { "" } else { " and g.status not in ('completed','cancelled')" }), groups: MONEY };
        }
        "quoted-vs-actual" if p.group == "phase" => {
            let of = format!("project_phases h join projects pr on pr.id = h.project_id and pr.deleted_at is null{}{}{}", only("pr.id", p.project), only("pr.company_id", p.company), only("pr.manager_id", p.user));
            (vec![
                sel("project_phases", "h.id", &[("name", "pr.name || ' / ' || h.name || ': what was agreed'"), ("status", "h.status"), ("date", "h.start_date"), ("project_id", "pr.id"), ("company_id", "pr.company_id"), ("phase_id", "h.id"), ("quoted", "coalesce(h.budget_amount * coalesce(fx_rate(pr.currency, org_today()), 1), 0)::numeric(14,2)"), ("quoted_hours", "coalesce(h.budget_hours, 0)")], &format!("{of} where h.deleted_at is null")),
                sel("time_entries", "w.id", &[("name", ENTRY), ("date", "w.date"), ("user_id", "w.user_id"), ("project_id", "pr.id"), ("company_id", "pr.company_id"), ("phase_id", "h.id"), ("work_type_id", "w.work_type_id"), ("item_id", "w.item_id"), ("minutes", "w.minutes"), ("value", "w.value"), ("labor", "w.cost")], &format!("{of} join work_ledger w on w.phase_id = h.id where h.deleted_at is null{}", between("w.date", p.from, p.to))),
                sel("documents", "l.document_id", &[("ref", "l.id"), ("name", "l.name"), ("number", "l.number"), ("status", "l.status"), ("date", "l.issue_date"), ("project_id", "pr.id"), ("company_id", "pr.company_id"), ("phase_id", "h.id"), ("invoiced", "l.net")], &format!("{of} join ledger_lines l on l.phase_id = h.id and l.kind in ('invoice','credit_note') where h.deleted_at is null")),
            ], MONEY)
        }
        "quoted-vs-actual" => (earned(p, &span(p.from, p.to), &["work", "lines", "docs", "quote"], "false"), MONEY),
        "revenue-recognition" if p.group == "month" => { let all = ["work", "lines", "fixed", "docs"]; let mut r = earned(p, &months(p), &all, "false"); if running { r.extend(earned(p, &span(None, p.from.and_then(|d| d.pred_opt())), &all, "true")); } (r, MONEY) }
        "revenue-recognition" => (earned(p, &span(p.from, p.to), &["work", "lines", "fixed", "docs"], "false"), MONEY),
        "revenue-forecast" => {
            let common = [("name", DOC), ("number", "d.number"), ("status", "d.status"), ("due", "d.due_date"), ("project_id", "d.project_id"), ("company_id", "d.company_id"), ("owner_id", "d.owner_id"), ("value", "d.subtotal_base")];
            let docs = |part: &'static str, date: &'static str, more: &str| { let mut s = common.to_vec(); s.extend([("part", part), ("date", date)]); sel("documents", "d.id", &s, &doc(more)) };
            let mut r = vec![docs("'invoiced'", "d.issue_date", &format!("d.kind in ('invoice','prepayment_invoice','credit_note') and d.status not in {SENT}")), docs("'drafts'", "greatest(d.issue_date, org_today())", "d.kind in ('invoice','prepayment_invoice') and d.status in ('draft','pending_approval','approved')"),
                sel("retainers", "r.id", &[("name", "r.name"), ("part", "'retainers'"), ("date", "greatest(s.d, org_today())"), ("project_id", "r.project_id"), ("company_id", "r.company_id"), ("value", "round(r.amount * coalesce(fx_rate(r.currency, org_today()), 1), 2)")], &format!("retainers r cross join lateral (select (r.start_date + n * case r.period when 'week' then interval '7 days' when 'month' then interval '1 month' when 'quarter' then interval '3 months' else interval '1 year' end)::date d from generate_series(0, 1000) n) s where r.deleted_at is null and r.active and s.d <= {z} and s.d <= coalesce(r.end_date, {z}) and s.d >= date_trunc('month', org_today()::timestamp)::date and not exists (select 1 from retainer_periods x where x.retainer_id = r.id and x.start_date = s.d and x.invoice_id is not null){}{}", only("r.project_id", p.project), only("r.company_id", p.company), z = date_lit(p.to))),
                sel("projects", "bx.id", &[("name", "bx.name"), ("number", "bx.number"), ("status", BX_STATUS), ("part", "'backlog'"), ("date", "greatest(case when bx.billing = 'fixed' then bx.due_date end, org_today())"), ("due", "bx.due_date"), ("project_id", "bx.id"), ("company_id", "bx.company_id"), ("owner_id", "bx.manager_id"), ("value", "greatest(f.uninvoiced - coalesce((select sum(d.subtotal_base) from documents d where d.project_id = bx.id and d.deleted_at is null and d.kind in ('invoice','prepayment_invoice') and d.status in ('draft','pending_approval','approved')), 0), 0)")], &format!("project_financials({}, {}, null, null) f join projects bx on bx.id = f.project_id where bx.status in ('planned','active','on_hold','completed')", id_lit(p.project), id_lit(p.company)))];
            if p.project.is_none() {
                r.push(docs("'backlog'", "org_today()", "d.kind in ('quote','order','contract') and d.status = 'accepted' and d.project_id is null and not exists (select 1 from documents c where c.source_id = d.id and c.deleted_at is null and c.status <> 'void' and c.kind <> 'purchase_order')"));
                r.push(sel("deals", "d.id", &[("name", "d.name"), ("status", "s.name"), ("part", "'pipeline'"), ("date", "greatest(d.expected_close, org_today())"), ("company_id", "d.company_id"), ("owner_id", "d.owner_id"), ("stage_id", "d.stage_id"), ("source", "d.source"), ("value", "round(d.value_base * coalesce(d.probability, s.probability, 0) / 100, 2)")], &format!("deals d left join deal_stages s on s.id = d.stage_id where d.deleted_at is null and coalesce(s.kind, 'open') = 'open'{}", only("d.company_id", p.company))));
            }
            return Facts { from: format!("(select * from ({}) r where true{}) fact", r.join(" union all "), between("r.date", p.from, p.to)), groups: &["company", "project", "owner", "month", "kind"] };
        }
        "receivables-aging" => {
            let (z, late) = (date_lit(p.to), format!("(coalesce({}, org_today()) - coalesce(d.due_date, d.issue_date))", date_lit(p.to)));
            (vec![sel("documents", "d.id", &[("name", DOC), ("number", "d.number"), ("status", "d.status"), ("type", "d.kind"), ("date", "d.issue_date"), ("due", "d.due_date"), ("project_id", "d.project_id"), ("company_id", "d.company_id"), ("owner_id", "d.owner_id"), ("document_id", "d.id"), ("days", &format!("greatest({late}, 0)")),
                ("part", &format!("case when d.kind = 'credit_note' or {late} <= 0 then 0 when {late} <= 30 then 1 when {late} <= 60 then 2 when {late} <= 90 then 3 else 4 end")), ("value", &format!("round((d.total - coalesce((select sum(amount) from payments y where y.document_id = d.id and y.deleted_at is null and ({z} is null or y.date <= {z})), 0)) * d.fx_rate, 2) * case when d.kind = 'credit_note' then -1 else 1 end"))],
                &format!("{}{}{}", doc(&format!("d.kind in ('invoice','prepayment_invoice','credit_note') and d.status not in {SENT}")), between("d.issue_date", p.from, p.to), only("d.owner_id", p.user)))], &["company", "document", "project", "owner", "month"])
        }
        "cash-flow" => {
            let doc_of = [("name", DOC), ("number", "d.number"), ("status", "d.status"), ("due", "d.due_date"), ("project_id", "d.project_id"), ("company_id", "d.company_id"), ("document_id", "d.id")];
            let mut paid = doc_of.to_vec(); paid.extend([("part", "case when d.kind in ('invoice','prepayment_invoice') then 'received' else 'paid' end"), ("date", "y.date"), ("value", "round(y.amount * d.fx_rate, 2)")]);
            let mut open = doc_of.to_vec(); open.extend([("part", "case when d.kind in ('invoice','prepayment_invoice') then 'expected_in' else 'expected_out' end"), ("date", "greatest(coalesce(d.due_date, d.issue_date), org_today())"), ("value", "case when d.kind = 'credit_note' then -d.balance_base else d.balance_base end")]);
            let r = [sel("payments", "y.id", &paid, &format!("payments y join documents d on d.id = y.document_id where y.deleted_at is null and y.credit_note_id is null and d.deleted_at is null and d.kind in ('invoice','prepayment_invoice','bill','credit_note'){}{}", only("d.project_id", p.project), only("d.company_id", p.company))),
                sel("expenses", "e.id", &[("name", "e.name"), ("status", "e.status"), ("part", "'paid'"), ("date", "e.date"), ("project_id", "e.project_id"), ("user_id", "e.user_id"), ("company_id", "(select company_id from projects q where q.id = e.project_id)"), ("supplier_id", "e.supplier_id"), ("value", "round(e.amount * e.fx_rate, 2)")], &format!("expenses e where e.deleted_at is null and e.status in ('approved','reimbursed'){}{}", only("e.project_id", p.project), p.company.map_or(String::new(), |c| format!(" and e.project_id in (select id from projects where company_id = '{c}'::uuid)")))),
                sel("documents", "d.id", &open, &doc(&format!("d.balance <> 0 and ((d.kind in ('invoice','prepayment_invoice','credit_note') and d.status not in {SENT}) or (d.kind = 'bill' and d.status in ('received','partially_paid','overdue','approved')))")))];
            return Facts { from: format!("(select * from ({}) r where true{}) fact", r.join(" union all "), between("r.date", p.from, p.to)), groups: &["company", "project", "month", "week", "kind"] };
        }
        "supplier-costs" => (vec![
            sel("documents", "d.id", &[("name", DOC), ("number", "d.number"), ("status", "d.status"), ("type", "d.kind"), ("date", "d.issue_date"), ("due", "d.due_date"), ("project_id", "d.project_id"), ("supplier_id", "d.company_id"), ("quoted", "case when d.kind = 'purchase_order' then d.subtotal_base else 0 end"), ("bills", "case when d.kind = 'bill' then d.subtotal_base else 0 end"), ("value", "case when d.kind = 'bill' then d.balance_base else 0 end")],
                &format!("documents d where d.deleted_at is null and ((d.kind = 'purchase_order' and d.status in ('sent','viewed','accepted','received','closed')) or (d.kind = 'bill' and d.status in ('received','partially_paid','paid','overdue'))){}{}{}", between("d.issue_date", p.from, p.to), only("d.project_id", p.project), only("d.company_id", p.company))),
            sel("expenses", "e.id", &[("name", "e.name"), ("status", "e.status"), ("type", "'expense'"), ("date", "e.date"), ("project_id", "e.project_id"), ("supplier_id", "e.supplier_id"), ("user_id", "e.user_id"), ("expenses", "e.amount_base")], &format!("expenses e where e.deleted_at is null and e.status in ('submitted','approved','reimbursed'){}{}{}", between("e.date", p.from, p.to), only("e.project_id", p.project), only("e.supplier_id", p.company))),
        ], &["supplier", "project", "month", "user", "kind"]),
        "detailed-financial" => {
            let near = |e: &str| format!("{}{}{}", between(&format!("{e}.date"), p.from, p.to), only(&format!("{e}.project_id"), p.project), only(&format!("{e}.company_id"), p.company));
            (vec![
                sel("documents", "l.document_id", &[("ref", "l.id"), ("name", "l.name"), ("number", "l.number"), ("status", "l.status"), ("type", "case when l.kind = 'bill' then 'Bill' else 'Invoice' end"), ("date", "l.issue_date"), ("project_id", "l.project_id"), ("company_id", "l.company_id"), ("account", "coalesce((select name from ledger_accounts a where a.id = l.ledger_account_id), case when l.kind = 'bill' then 'Purchases' else 'Sales' end)"), ("revenue", "case when l.kind = 'bill' then 0 else l.net end"), ("bills", "case when l.kind = 'bill' then l.net else 0 end")],
                    &format!("ledger_lines l where l.kind in ('invoice','prepayment_invoice','credit_note','bill'){}{}{}", between("l.issue_date", p.from, p.to), only("l.project_id", p.project), only("l.company_id", p.company))),
                sel("expenses", "w.id", &[("ref", "w.id"), ("name", "e.name"), ("status", "e.status"), ("type", "'Expense'"), ("date", "w.date"), ("user_id", "w.user_id"), ("project_id", "w.project_id"), ("company_id", "w.company_id"), ("account", "coalesce((select a.name from ledger_accounts a where a.id = e.ledger_account_id), 'Expenses')"), ("bills", "w.cost")], &format!("work_ledger w join expenses e on e.id = w.id where w.source = 'expense'{}", near("w"))),
                sel("time_entries", "w.id", &[("ref", "w.id"), ("name", ENTRY), ("type", "'Labour'"), ("date", "w.date"), ("user_id", "w.user_id"), ("project_id", "w.project_id"), ("company_id", "w.company_id"), ("work_type_id", "w.work_type_id"), ("item_id", "w.item_id"), ("account", "'Labour'"), ("bills", "w.cost")], &format!("work_ledger w where w.source = 'time' and w.cost <> 0{}", near("w"))),
            ], &["account", "type", "company", "project", "month", "user"])
        }
        "targets" => {
            let t = format!("budget_targets t where t.deleted_at is null and t.period_start <= {} and t.period_end >= {}{}", date_lit(p.to), date_lit(p.from), only("t.user_id", p.user));
            let on = |join: &str, metrics: &str, date: &str, who: &str| format!("budget_targets t join {join} on {date} between t.period_start and t.period_end and mine(t, {who}) and t.metric in ({metrics}) where t.deleted_at is null and t.period_start <= {} and t.period_end >= {}{}", date_lit(p.to), date_lit(p.from), only("t.user_id", p.user));
            let docs = [("target_id", "t.id"), ("name", DOC), ("number", "d.number"), ("status", "d.status"), ("project_id", "d.project_id"), ("company_id", "d.company_id"), ("owner_id", "d.owner_id"), ("document_id", "d.id")];
            let mut inv = docs.to_vec(); inv.extend([("date", "d.issue_date"), ("value", "d.subtotal_base")]); let mut paid = docs.to_vec(); paid.extend([("date", "y.date"), ("value", "round(y.amount * d.fx_rate, 2) * case when d.kind = 'credit_note' then -1 else 1 end")]);
            (vec![sel("budget_targets", "t.id", &[("target_id", "t.id"), ("name", "'The target'"), ("date", "t.period_end"), ("user_id", "t.user_id"), ("quoted", "t.amount")], &t),
                sel("documents", "d.id", &inv, &on(&format!("documents d on d.deleted_at is null and d.kind in ('invoice','prepayment_invoice','credit_note') and d.status not in {SENT} join (select 1) one"), "'invoiced'", "d.issue_date", "d.owner_id")),
                sel("payments", "y.id", &paid, &on("payments y on y.deleted_at is null and y.credit_note_id is null join documents d on d.id = y.document_id and d.deleted_at is null and d.kind <> 'bill'", "'paid'", "y.date", "d.owner_id").replacen(" on y.date between", " and y.date between", 1)),
                sel("deals", "d.id", &[("target_id", "t.id"), ("name", "d.name"), ("status", "s.name"), ("date", "org_date(d.closed_at)"), ("company_id", "d.company_id"), ("owner_id", "d.owner_id"), ("stage_id", "d.stage_id"), ("source", "d.source"), ("value", "case when t.metric = 'sales' then d.value_base else 1 end")], &on("deals d on d.deleted_at is null join deal_stages s on s.id = d.stage_id and s.kind = 'won'", "'sales','won_deals'", "org_date(d.closed_at)", "d.owner_id").replacen(" on org_date(", " and org_date(", 1)),
                sel("time_entries", "w.id", &[("target_id", "t.id"), ("name", ENTRY), ("date", "w.date"), ("user_id", "w.user_id"), ("project_id", "w.project_id"), ("company_id", "w.company_id"), ("work_type_id", "w.work_type_id"), ("item_id", "w.item_id"), ("minutes", "0"), ("value", "case t.metric when 'hours' then w.minutes / 60.0 when 'billable_hours' then w.billable_minutes / 60.0 else w.value end")], &on("work_ledger w", "'hours','billable_hours','work_value'", "w.source = 'time' and w.date", "w.user_id")),
            ], &["target", "user", "company", "project", "owner", "month", "kind"])
        }
        report => {
            let won = report == "sales-performance";
            let more = if won { format!(" and s.kind <> 'open'{}", between("org_date(d.closed_at)", p.from, p.to)) } else { format!(" and coalesce(s.kind, 'open') = 'open'{}", between("d.expected_close", p.from, p.to)) };
            (vec![sel("deals", "d.id", &[("name", "d.name"), ("status", "s.name"), ("part", "coalesce(s.kind, 'open')"), ("date", if won { "org_date(d.closed_at)" } else { "d.expected_close" }), ("company_id", "d.company_id"), ("owner_id", "d.owner_id"), ("stage_id", "d.stage_id"), ("source", "nullif(d.source, '')"), ("n", "1"), ("value", "d.value_base"), ("revenue", "round(d.value_base * coalesce(d.probability, s.probability, 0) / 100, 2)"), ("days", if won { "extract(epoch from d.closed_at - d.created_at) / 86400" } else { "0" })],
                &format!("deals d left join deal_stages s on s.id = d.stage_id where d.deleted_at is null{}{}{more}", only("d.company_id", p.company), only("d.owner_id", p.user)))], &["stage", "owner", "company", "source", "month"])
        }
    };
    Facts { from: format!("({}) fact", rows.join(" union all ")), groups }
}

/// (key, label) SQL of a grouping over facts `x`: the report's own keys, so what is clicked is what is found.
pub(super) fn dim(report: &str, p: &Params, g: &str) -> Option<(String, String)> {
    let named = |id: &str, table: &str, none: &str| Some((format!("{id}::text"), format!("coalesce((select name from {table} where id = {id}), '{none}')")));
    let time = |g: &'static str| Some(work::dim_of(g, "fact", p.week_start));
    match g {
        "user" => time("user"), "team" => time("team"), "role" => time("role"), "level" => time("level"), "work_type" => time("work_type"), "item" => time("item"), "date" => time("date"), "week" => time("week"), "user_week" => time("user_week"), "role_week" => time("role_week"),
        "month" if report.starts_with("sales") => Some(("coalesce(to_char(fact.date, 'YYYY-MM'), 'No date')".into(), "coalesce(to_char(fact.date, 'YYYY-MM'), 'No date')".into())), "month" => time("month"),
        "project" => named("fact.project_id", "projects", "No project"), "company" => named("fact.company_id", "companies", if report == "detailed-financial" { "No company" } else { "No client" }), "supplier" => named("fact.supplier_id", "companies", "No supplier"), "owner" => named("fact.owner_id", "users", "No owner"), "stage" => named("fact.stage_id", "deal_stages", "No stage"),
        "phase" => Some(("fact.phase_id::text".into(), "coalesce((select h.name from project_phases h where h.id = fact.phase_id), 'No phase')".into())),
        "manager" => named("(select q.manager_id from projects q where q.id = fact.project_id)", "users", "No manager"), "billing" => Some(("(select q.billing from projects q where q.id = fact.project_id)".into(), "(select initcap(replace(q.billing, '_', ' ')) from projects q where q.id = fact.project_id)".into())),
        "source" => Some(("fact.source".into(), "coalesce(fact.source, 'Unknown')".into())), "account" => Some(("fact.account".into(), "fact.account".into())), "type" => Some(("fact.type".into(), "fact.type".into())), "document" => Some(("fact.document_id::text".into(), "fact.number".into())),
        "target" => Some(("fact.target_id::text".into(), "(select initcap(replace(b.metric, '_', ' ')) || ' ' || b.period_start || ' to ' || b.period_end from budget_targets b where b.id = fact.target_id)".into())),
        "none" => Some(("fact.ref::text".into(), "fact.name".into())), "kind" => Some(("fact.kind".into(), kind_label("fact.kind"))),
        _ => None,
    }
}
const KINDS: &[(&str, &str)] = &[("time_entries", "Time entry"), ("capacity", "Available hours"), ("expenses", "Expense"), ("documents", "Document"), ("payments", "Payment"), ("projects", "Project"), ("project_phases", "Phase"), ("retainers", "Retainer"), ("bookings", "Booking"), ("time_off", "Time off"), ("deals", "Deal"), ("budget_targets", "Target")];
fn kind_label(e: &str) -> String { format!("case {e} {} end", KINDS.iter().map(|k| format!("when '{}' then '{}'", k.0, k.1)).collect::<Vec<_>>().join(" ")) }

/// What can be shown, filtered and sorted of the facts, plus every field of the records themselves the reader may see.
async fn fields(tx: &mut Tx, f: &Facts, own: &[&str], open: &str) -> Result<Vec<(String, Field)>> {
    let plain = |label: &str, expr: String, ty, l, format| Field { name: label.into(), target: Target { expr, ty }, label: l, format };
    let row = |t: &str| Label::Row(t.into()); let shown = |e: &str| format!("(case when {open} then {e} else 'Not shown' end)");
    let mut out: Vec<(String, Field)> = vec![
        ("name".into(), plain("Name", shown("fact.name"), Ty::Text, Label::None, None)), ("kind".into(), plain("What it is", "fact.kind".into(), Ty::Text, Label::Options(json!(KINDS.iter().map(|k| json!({"id": k.0, "label": k.1})).collect::<Vec<_>>())), None)),
        ("date".into(), plain("Date", "fact.date".into(), Ty::Date, Label::None, Some("date"))),
    ];
    for (k, l, label) in [("user_id", "Person", Label::People), ("project_id", "Project", row("projects")), ("company_id", "Client", row("companies")), ("supplier_id", "Supplier", row("companies")), ("phase_id", "Phase", row("project_phases")), ("work_type_id", "Work type", row("work_types")), ("item_id", "Item", row("items")), ("owner_id", "Owner", Label::People), ("stage_id", "Stage", row("deal_stages"))] { if !filled(&f.from, k, "uuid") { continue; } out.push((k.into(), plain(l, format!("fact.{k}"), Ty::Uuid, label, None))); }
    for (k, l) in [("number", "Number"), ("status", "Status"), ("account", "Account"), ("source", "Source"), ("type", "Type")] { if filled(&f.from, k, "text") { out.push((k.into(), plain(l, if k == "number" { shown("fact.number") } else { format!("fact.{k}") }, Ty::Text, if k == "status" { Label::Words } else { Label::None }, None))); } }
    if filled(&f.from, "due", "date") { out.push(("due".into(), plain("Due", "fact.due".into(), Ty::Date, Label::None, Some("date")))); }
    // The records' own fields, looked up only when they are asked for. Two kinds with the same field share one column.
    type Shared = (String, Field, Vec<(String, String)>);
    let mut more: Vec<Shared> = vec![];
    for kind in own {
        let src = match Source::whole(tx, kind, &[]).await { Ok(s) => s, Err(Error::Forbidden(_)) => continue, Err(e) => return Err(e) };
        for n in src.names(tx).await? {
            if n == "id" || out.iter().any(|o| o.0 == n) { continue; }
            let Some(fd) = src.field(tx, &n) else { continue };
            let sql = format!("(select {} from {kind} t where t.id = fact.id)", fd.target.expr);
            match more.iter_mut().find(|m| m.0 == n) { Some(m) if m.1.target.ty == fd.target.ty => m.2.push((kind.to_string(), sql)), Some(_) => {} None => more.push((n, fd, vec![(kind.to_string(), sql)])) }
        }
    }
    out.extend(more.into_iter().map(|(n, mut fd, l)| { fd.target.expr = format!("(case fact.kind {} end)", l.iter().map(|(k, s)| format!("when '{k}' then {s}")).collect::<Vec<_>>().join(" ")); (n, fd) }));
    Ok(out)
}
/// Whether any of the facts fill this column in.
fn filled(sql: &str, k: &str, ty: &str) -> bool { sql.matches(&format!(")::{ty} as {k},")).count() > sql.matches(&format!("(null)::{ty} as {k},")).count() }

pub async fn open(tx: &mut Tx, name: &str, q: Q, column: Option<&str>, ask: &Ask) -> Result<Value> {
    let (d, p, _) = params(tx, name, q).await?; let report = compute(tx, name, &p).await?;
    if ask.path.len() > 12 { return bad("That is as deep as it goes"); }
    let col: &Col = match column { None => report.cols.iter().find(|c| made(name, p.group, c.0).is_some()), Some(c) => report.cols.iter().find(|x| x.0 == c && made(name, p.group, c).is_some()) }
        .ok_or_else(|| Error::Field { field: "column".into(), message: format!("Choose one of {}", report.cols.iter().map(|c| c.0).filter(|c| made(name, p.group, c).is_some()).collect::<Vec<_>>().join(", ")) })?;
    let sum = made(name, p.group, col.0).unwrap(); let running = matches!(sum, Running(_)); let f = facts(name, &p, running);
    if name == "targets" && !ask.path.iter().any(|s| s.field == "target") { return field("path", "Choose a target first: {\"field\": \"target\", \"value\": its id}"); }
    let own: Vec<&str> = KINDS.iter().map(|k| k.0).filter(|k| f.from.contains(&format!("select '{k}'::text as kind"))).collect();
    let readable: Vec<&str> = own.iter().copied().filter(|k| *k == "capacity" || registry::get(k).is_some_and(|r| crud::may_read(&tx.who, r).is_ok())).collect();
    let open = format!("fact.kind in ('capacity'{})", readable.iter().map(|k| format!(", '{k}'")).collect::<String>());
    let fields = fields(tx, &f, &own.iter().copied().filter(|k| *k != "capacity").collect::<Vec<_>>(), &open).await?; let ask = &crate::insight::records::laid(ask, &|n| fields.iter().any(|f| f.0 == n))?;

    // Which facts the figure is made of.
    let mut parts: Vec<(String, Option<String>)> = vec![]; let mut said = vec![];
    for (i, s) in ask.path.iter().enumerate() {
        let group = s.field.strip_suffix("_id").unwrap_or(&s.field); let (key, label) = dim(name, &p, group).filter(|_| group == p.group || f.groups.contains(&group)).ok_or_else(|| Error::Bad(format!("This report can't be opened by `{}`. Choose from {}", s.field, f.groups.join(", "))))?;
        let v = match &s.value { Value::Null => None, Value::String(v) => Some(v.clone()), v => Some(v.to_string()) };
        let same = |b: &mut QueryBuilder<'_, Postgres>| { b.push(format!("({key})::text is not distinct from ")).push_bind(v.clone()).push("::text"); };
        let mut b = QueryBuilder::new(format!("select min({label}) from {} where ", f.from)); same(&mut b);
        let l: Option<String> = b.build_query_scalar().fetch_one(&mut *tx.c).await?;
        said.push(json!({"field": group, "label": heading_of(group), "value": s.value, "value_label": l.or(v.clone()).unwrap_or_else(|| "Empty".into())}));
        parts.push((if running && i == 0 && group == "month" { format!("(fact.early or ({key})::text <= ") } else { format!("(({key})::text is not distinct from ") }, v));
    }
    // A report leaves out groups with nothing to say, so its totals do too.
    let listed: Option<(String, Vec<String>, bool)> = (matches!(name, "wip" | "profitability" | "quoted-vs-actual" | "expected") && !ask.path.iter().any(|s| s.field == p.group)).then(|| { let ids: Vec<&Value> = report.rows.iter().map(|r| &r["id"]).collect(); (dim(name, &p, p.group).unwrap().0, ids.iter().filter_map(|v| v.as_str().map(String::from)).collect(), ids.iter().any(|v| v.is_null())) });
    let amount: Vec<(&'static str, String, &'static str, String)> = match &sum {
        Add(e, w) => vec![("amount", col.1.into(), col.2, format!("({e}{w})"))], Running(e) => vec![("amount", col.1.into(), col.2, e.to_string())],
        Ratio(a, b, _, _, [la, lb], w) => { let f = |l: &str| if l.contains("ours") || l == "Capacity" { "hours" } else if l == "Won" || l == "Closed" || l == "Deals" || l == "Days" || l.contains("inutes") { "number" } else { "money" }; vec![("amount", la.to_string(), f(la), format!("({a}{w})")), ("whole", lb.to_string(), f(lb), format!("({b}{})", if *lb == "Hours" { w } else { "" }))] }
        Max(e) => vec![("amount", col.1.into(), col.2, e.to_string())], Distinct(_) => vec![],
    };
    let counts = match &sum { Add(e, _) | Running(e) => format!("{e} <> 0"), Ratio(a, b, ..) => format!("({a} <> 0 or {b} <> 0)"), Max(e) | Distinct(e) => format!("{e} is not null") };
    let figure = match &sum { Add(e, w) => format!("round(coalesce(sum({e}), 0){w}, 2)"), Running(e) => format!("round(coalesce(sum({e}), 0), 2)"), Ratio(a, b, w, n, ..) => format!("round((sum({a}){w} / nullif(sum({b}), 0))::numeric, {n})"), Max(e) => format!("max({e})"), Distinct(e) => format!("count(distinct {e})") };
    let filter = Filter::parse(&narrowed(&fields, ask)?).map_err(Error::Bad)?;
    let base = |b: &mut QueryBuilder<'_, Postgres>, _: &Tx| -> Result<()> {
        b.push(format!(" from {} where {counts}{}", f.from, if running { "" } else { " and not fact.early" }));
        for (sql, v) in &parts { b.push(" and ").push(sql).push_bind(v.clone()).push("::text)"); }
        if let Some((key, ids, none)) = &listed { b.push(format!(" and (({key})::text = any(")).push_bind(ids.clone()).push(format!("){})", if *none { format!(" or {key} is null") } else { String::new() })); }
        b.push(" and "); sqlfilter::push(b, &filter, &|n| fields.iter().find(|f| f.0 == n).map(|f| f.1.target.clone()))
    };
    let mut b = QueryBuilder::new(format!("select to_jsonb({figure})")); base(&mut b, tx)?;
    let value: Option<Value> = b.build_query_scalar().fetch_one(&mut *tx.c).await?;
    let groups: Vec<Value> = f.groups.iter().filter(|g| !ask.path.iter().any(|s| s.field == **g || s.field.strip_suffix("_id") == Some(g))).map(|g| json!({"key": g, "label": heading_of(g)})).collect();
    let mut out = json!({"report": name, "title": d.title, "column": col.0, "from": p.from, "to": p.to, "value": value, "value_label": col.1, "format": col.2, "adds_up": matches!(sum, Add(..) | Running(_)), "trail": said, "groups": groups, "fields": fields.iter().map(|(k, f)| describe(k, f)).collect::<Vec<_>>()});
    if d.need == Need::Own && !p.money { out["own"] = true.into(); }
    if let Some(g) = &ask.group_by {
        let g = match g { Group::Name(n) => n, Group::Full { field, .. } => field }; let g = g.strip_suffix("_id").unwrap_or(g);
        let (key, label) = dim(name, &p, g).filter(|_| f.groups.contains(&g)).ok_or_else(|| Error::Field { field: "group_by".into(), message: format!("Group by {}", f.groups.join(", ")) })?;
        let sort = match ask.sort.as_deref() { Some("amount" | "value") => "v asc nulls last", Some(s) if s.trim_start_matches('-') == g => if s.starts_with('-') { "l desc" } else { "l" }, Some("-amount" | "-value") => "v desc nulls last", _ if matches!(g, "month" | "week" | "date") => "k nulls last", _ => "v desc nulls last" };
        let mut b = QueryBuilder::new(format!("select jsonb_build_array(k, l, v, n) from (select k, l, {figure} as v, count(*) as n from (select fact.*, ({key})::text as k, ({label})::text as l")); base(&mut b, tx)?; b.push(format!(") fact group by k, l) g order by {sort}, l limit ")); b.push_bind(ask.limit.unwrap_or(500).clamp(1, 1000));
        let found: Vec<Value> = b.build_query_scalar().fetch_all(&mut *tx.c).await?;
        out["count"] = json!(found.len());
        out["rows"] = found.into_iter().map(|mut r| Value::Object(Map::from_iter([(g.to_string(), r[0].take()), (format!("{g}_label"), r[1].take()), ("value".into(), r[2].take()), ("records".into(), r[3].take())]))).collect();
        out["columns"] = json!([{"key": g, "label": heading_of(g)}, {"key": "value", "label": col.1, "format": col.2}, {"key": "records", "label": "Records", "format": "number"}]);
        return Ok(out);
    }
    let preset = ["name", "kind", "date", "user_id", "project_id", "company_id", "supplier_id", "number", "status", "account"].iter().filter(|k| fields.iter().any(|f| f.0 == **k)).filter(|k| **k != "kind" || own.len() > 1).take(6).map(|k| k.to_string()).collect();
    let t = Table { fields: fields.clone(), preset, amounts: amount, record: (format!("(case when {open} then fact.kind end)"), format!("(case when {open} then fact.id end)")), sort: if matches!(sum, Distinct(_)) { "name" } else { "-date" } };
    let (rows, count, columns) = page(tx, &t, ask, &base).await?;
    out["rows"] = json!(rows); out["count"] = json!(count); out["columns"] = json!(columns);
    Ok(out)
}
fn heading_of(g: &str) -> &'static str { match g { "kind" => "What it is", "target" => "Target", "none" => "Line", g => heading(g) } }
