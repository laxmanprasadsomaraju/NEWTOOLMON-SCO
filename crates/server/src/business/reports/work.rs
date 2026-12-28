//! Reports about people's time.
use super::{Col, Params, Report, chart, heading};
use crate::{ctx::Tx, error::Result};
use serde_json::Value;

/// (key, label) SQL for grouping rows `w` that have user_id, project_id, company_id, work_type_id, item_id and date.
/// People in several teams count in the first one by name, so totals stay true.
fn dim(p: &Params) -> (String, String) { dim_of(p.group, "w", p.week_start) }
pub(super) fn dim_of(group: &str, w: &str, week_start: i32) -> (String, String) {
    let named = |id: &str, table: &str, none: &str| (format!("{id}::text"), format!("coalesce((select name from {table} where id = {id}), '{none}')"));
    if let Some(who) = group.strip_suffix("_week") {
        let ((k, l), (w, _)) = (dim_of(if who == "role" { "role" } else { "user" }, w, week_start), dim_of("week", w, week_start)); return (format!("coalesce({k}, '') || ' ' || {w}"), format!("{l} || ', week of ' || {w}"));
    }
    let (key, label) = match group {
        "user" => named("w.user_id", "users", "Unknown"), "project" => named("w.project_id", "projects", "No project"), "company" => named("w.company_id", "companies", "No client"), "work_type" => named("w.work_type_id", "work_types", "No type"),
        "item" => ("w.item_id::text".into(), "case when w.item_id is null then 'No item' else coalesce((select name from items where id = w.item_id and board_access(board_id) <> 'none'), 'Private item') end".into()),
        "team" => named("(select t.id from team_members tm join teams t on t.id = tm.team_id and t.deleted_at is null where tm.user_id = w.user_id order by t.name, t.id limit 1)", "teams", "No team"),
        "role" => named("(select job_role_id from people_profiles pp where pp.user_id = w.user_id and pp.deleted_at is null)", "job_roles", "No role"),
        // The level somebody had on that day, so a past month reads the same after a promotion.
        "level" => named("(select pr.job_level_id from person_rates pr where pr.user_id = w.user_id and pr.deleted_at is null and coalesce(pr.starts_on, '-infinity') <= coalesce(w.date, org_today()) order by pr.starts_on desc nulls last limit 1)", "job_levels", "No level"),
        "date" => ("w.date::text".into(), "w.date::text".into()),
        "week" => { let e = format!("(w.date - ((extract(isodow from w.date)::int - {} + 7) % 7))::text", week_start.rem_euclid(7)); (e.clone(), e) }
        _ => ("to_char(w.date, 'YYYY-MM')".into(), "to_char(w.date, 'YYYY-MM')".into()),
    };
    (key.replace("w.", &format!("{w}.")), label.replace("w.", &format!("{w}.")))
}
fn dated(p: &Params) -> bool { matches!(p.group, "date" | "week" | "month") }

/// `fields` are SQL aggregates over `w`: one row per person and day of capacity, one per time entry.
async fn run(tx: &mut Tx, p: &Params, fields: &str, sort: &str) -> Result<Vec<Value>> {
    let (key, label) = dim(p); let sort = if p.group.ends_with("_week") { "name" } else { sort }; let hours = if p.contracted { "contract" } else { "capacity" };
    let sql = format!("with aim as materialized (select * from target_spans(coalesce($1, org_today()), coalesce($2, org_today())) where $6 and pct is not null), w as (
            select l.user_id, project_id, company_id, work_type_id, item_id, date, minutes, billable_minutes, value, cost, 0::numeric capacity, document_line_id, 0::numeric aimed, 0::numeric goal, case when a.pct is not null then billable_minutes else 0 end met from work_ledger l left join aim a on a.user_id = l.user_id and l.date between a.first_day and a.last_day where source = 'time' and ($1::date is null or date >= $1) and ($2::date is null or date <= $2)
            union all select d.user_id, null, null, null, null, day, 0, 0, 0, 0, {hours}, null, case when a.pct is not null then d.capacity else 0 end, coalesce(d.capacity * a.pct / 100, 0), 0 from people_days(coalesce($1, org_today()), coalesce($2, org_today())) d left join aim a on a.user_id = d.user_id and d.day between a.first_day and a.last_day where $6 and {hours} > 0),
        g as (select {key} as id, {label} as name, w.* from w where ($3::uuid is null or w.project_id = $3) and ($4::uuid is null or w.company_id = $4) and ($5::uuid is null or w.user_id = $5))
        select jsonb_build_object('id', id, 'name', name, '_hours', sum(minutes) / 60.0, '_billable_hours', sum(billable_minutes) / 60.0, '_non_billable_hours', (sum(minutes) - sum(billable_minutes)) / 60.0, '_capacity_hours', sum(capacity), '_aimed', sum(aimed), '_target_hours', sum(goal), '_target_diff', sum(met) / 60.0 - sum(goal)) || {fields} from g w group by id, name order by {sort}, name, id");
    let capacity = matches!(p.group, "user" | "team" | "role" | "level" | "week" | "month" | "user_week" | "role_week") && p.project.is_none() && p.company.is_none();
    Ok(sqlx::query_scalar(&sql).bind(p.from).bind(p.to).bind(p.project).bind(p.company).bind(p.user).bind(capacity && fields.contains("capacity")).fetch_all(&mut *tx.c).await?)
}
/// The target of the people in a row, weighted by what each has available. Hours on days without a target count neither way.
const TARGET: &str = ", 'target_pct', round(100 * sum(goal) / nullif(sum(aimed), 0), 2), 'target_hours', case when sum(aimed) > 0 then round(sum(goal), 2) end, 'target_diff', case when sum(aimed) > 0 or sum(met) > 0 then round(sum(met) / 60.0 - sum(goal), 2) end";
const AIM: [Col; 3] = [("target_pct", "Target", "percent"), ("target_hours", "Target hours", "hours"), ("target_diff", "Above or below target", "hours")];
const PCT: &str = "round(100.0 * sum(billable_minutes) / nullif(sum(minutes), 0), 2)";

pub async fn time(tx: &mut Tx, p: &Params) -> Result<Report> {
    let money = if p.money { ", 'value', sum(value), 'cost', sum(cost)" } else { "" };
    let rows = run(tx, p, &format!("jsonb_build_object('hours', round(sum(minutes) / 60.0, 2), 'billable_hours', round(sum(billable_minutes) / 60.0, 2), 'entries', count(*){money})"), if dated(p) { "id" } else { "sum(minutes) desc" }).await?;
    let mut cols: Vec<Col> = vec![("name", heading(p.group), "text"), ("hours", "Hours", "hours"), ("billable_hours", "Billable hours", "hours"), ("entries", "Entries", "number")];
    if p.money { cols.extend([("value", "Value", "money"), ("cost", "Cost", "money")]); }
    Ok(Report { cols, rows, sum: if p.money { &["hours", "billable_hours", "entries", "value", "cost"] } else { &["hours", "billable_hours", "entries"] }, ratio: &[], chart: chart(if dated(p) { "bar" } else { "hbar" }, "name", &[("hours", "Hours")]), ..Default::default() })
}
pub async fn billable(tx: &mut Tx, p: &Params) -> Result<Report> {
    let billed = "sum(value) filter (where exists (select 1 from ledger_lines l where l.id = w.document_line_id))";
    let rows = run(tx, p, &format!("jsonb_build_object('hours', round(sum(minutes) / 60.0, 2), 'billable_hours', round(sum(billable_minutes) / 60.0, 2), 'non_billable_hours', round((sum(minutes) - sum(billable_minutes)) / 60.0, 2), 'billable_pct', {PCT}, 'value', sum(value), 'invoiced', coalesce({billed}, 0), 'uninvoiced', sum(value) - coalesce({billed}, 0))"), if dated(p) { "id" } else { "sum(value) desc" }).await?;
    Ok(Report { cols: vec![("name", heading(p.group), "text"), ("hours", "Hours", "hours"), ("billable_hours", "Billable", "hours"), ("non_billable_hours", "Non-billable", "hours"), ("billable_pct", "Billable share", "percent"), ("value", "Value", "money"), ("invoiced", "Invoiced", "money"), ("uninvoiced", "Not invoiced", "money")], rows,
        sum: &["hours", "billable_hours", "non_billable_hours", "value", "invoiced", "uninvoiced"], ratio: &[("billable_pct", "billable_hours", "hours")], chart: chart("stacked_bar", "name", &[("billable_hours", "Billable"), ("non_billable_hours", "Non-billable")]), ..Default::default() })
}
pub async fn utilization(tx: &mut Tx, p: &Params) -> Result<Report> {
    let rows = run(tx, p, &format!("jsonb_build_object('capacity_hours', round(sum(capacity), 2), 'hours', round(sum(minutes) / 60.0, 2), 'billable_hours', round(sum(billable_minutes) / 60.0, 2), 'utilization_pct', round(sum(minutes) / 0.6 / nullif(sum(capacity), 0), 2), 'billable_pct', round(sum(billable_minutes) / 0.6 / nullif(sum(capacity), 0), 2){TARGET})"), if dated(p) { "id" } else { "sum(billable_minutes) desc" }).await?;
    let mut cols: Vec<Col> = vec![("name", heading(p.group), "text"), ("capacity_hours", "Capacity", "hours"), ("hours", "Hours", "hours"), ("billable_hours", "Billable hours", "hours"), ("utilization_pct", "Utilisation", "percent"), ("billable_pct", "Billable utilisation", "percent")]; cols.extend(AIM);
    Ok(Report { cols, rows, sum: &["capacity_hours", "hours", "billable_hours", "target_hours", "target_diff"], ratio: &[("utilization_pct", "hours", "capacity_hours"), ("billable_pct", "billable_hours", "capacity_hours"), ("target_pct", "target_hours", "aimed")], chart: chart("bar", "name", &[("utilization_pct", "Utilisation"), ("billable_pct", "Billable utilisation")]), ..Default::default() })
}
pub async fn team(tx: &mut Tx, p: &Params) -> Result<Report> {
    let rows = run(tx, p, &format!("jsonb_build_object('people', count(distinct user_id), 'capacity_hours', round(sum(capacity), 2), 'hours', round(sum(minutes) / 60.0, 2), 'billable_hours', round(sum(billable_minutes) / 60.0, 2), 'utilization_pct', round(sum(minutes) / 0.6 / nullif(sum(capacity), 0), 2), 'value', sum(value), 'cost', sum(cost), 'margin', sum(value) - sum(cost), 'margin_pct', round(100 * (sum(value) - sum(cost)) / nullif(sum(value), 0), 2){TARGET})"), if dated(p) { "id" } else { "sum(value) desc" }).await?;
    let mut cols: Vec<Col> = vec![("name", heading(p.group), "text"), ("people", "People", "number"), ("capacity_hours", "Capacity", "hours"), ("hours", "Hours", "hours"), ("billable_hours", "Billable hours", "hours"), ("utilization_pct", "Utilisation", "percent"), ("value", "Value", "money"), ("cost", "Cost", "money"), ("margin", "Margin", "money"), ("margin_pct", "Margin %", "percent")]; cols.extend(AIM);
    Ok(Report { cols, rows,
        sum: &["capacity_hours", "hours", "billable_hours", "value", "cost", "margin", "target_hours", "target_diff"], ratio: &[("target_pct", "target_hours", "aimed"), ("utilization_pct", "hours", "capacity_hours"), ("margin_pct", "margin", "value")], chart: chart("bar", "name", &[("value", "Value"), ("cost", "Cost")]), ..Default::default() })
}
