//! Reports about money earned, spent and owed.
use super::{Col, Params, Report, chart, heading};
use crate::{ctx::Tx, error::Result};
use serde_json::Value;

/// Project figures from `project_financials`, grouped. `f` is one project's row, `p` the project.
async fn projects(tx: &mut Tx, p: &Params, from: Option<chrono::NaiveDate>, fields: &str, having: &str, sort: &str) -> Result<Vec<Value>> {
    let named = |id: &str, table: &str, none: &str| (format!("{id}::text"), format!("coalesce((select name from {table} where id = {id}), '{none}')"));
    let (key, label) = match p.group { "company" => named("p.company_id", "companies", "No client"), "manager" => named("p.manager_id", "users", "No manager"), "billing" => ("p.billing".into(), "initcap(replace(p.billing, '_', ' '))".into()), _ => ("p.id::text".into(), "p.name".into()) };
    Ok(sqlx::query_scalar(&format!("with f as (select {key} as gid, {label} as gname, p.budget_hours, f.*, f.labor_cost + f.expenses + f.bills as cost from project_financials($1, $2, $3, $4) f join projects p on p.id = f.project_id where $5::uuid is null or p.manager_id = $5)
        select jsonb_build_object('id', gid, 'name', gname) || {fields} from f group by gid, gname having {having} order by {sort}, gname")).bind(p.project).bind(p.company).bind(from).bind(p.to).bind(p.user).fetch_all(&mut *tx.c).await?)
}

/// What a project still brings in: the rest of a fixed price, or the hours to come at their rate.
pub const TO_COME: &str = "case when p.status = 'cancelled' then 0 when p.billing = 'fixed' then coalesce(f.contract_value - f.revenue, 0) else coalesce(a.value, 0) - over_cap(p.id, f.revenue + coalesce(a.value, 0)) end";
pub async fn expected(tx: &mut Tx, p: &Params) -> Result<Report> {
    let named = |id: &str, table: &str, none: &str| (format!("{id}::text"), format!("coalesce((select name from {table} where id = {id}), '{none}')"));
    let (key, label) = match p.group { "company" => named("p.company_id", "companies", "No client"), "manager" => named("p.manager_id", "users", "No manager"), _ => ("p.id::text".into(), "p.name".into()) };
    let rows = sqlx::query_scalar(&format!("with a as (select project_id, sum(hours) hours, sum(value) value, sum(cost) cost from project_ahead($1, $2) where not tentative group by 1),
        x as (select {key} gid, {label} gname, coalesce(f.contract_value, 0) budget, f.revenue, f.labor_cost + f.expenses + f.bills cost, f.minutes, coalesce(a.hours, 0) hours, coalesce(a.cost, 0) more, {TO_COME} to_come
          from project_financials($1, $2, null, null) f join projects p on p.id = f.project_id left join a on a.project_id = p.id where ($3::uuid is null or p.manager_id = $3) and ($1 is not null or p.status not in ('completed','cancelled')))
        select jsonb_build_object('id', gid, 'name', gname, 'budget', sum(budget), 'revenue', sum(revenue), 'cost', sum(cost), 'hours_ahead', round(sum(hours), 2), '_hours_ahead', sum(hours), 'cost_ahead', sum(more), 'revenue_ahead', sum(to_come), 'revenue_end', sum(revenue + to_come), 'cost_end', sum(cost + more),
          'margin_end', sum(revenue + to_come - cost - more), 'margin_end_pct', round(100 * sum(revenue + to_come - cost - more) / nullif(sum(revenue + to_come), 0), 2))
        from x group by gid, gname having sum(revenue) <> 0 or sum(cost) <> 0 or sum(budget) <> 0 or sum(more) <> 0 or sum(hours) <> 0 order by sum(revenue + to_come - cost - more), gname")).bind(p.project).bind(p.company).bind(p.user).fetch_all(&mut *tx.c).await?;
    Ok(Report {
        cols: vec![("name", heading(p.group), "text"), ("budget", "Agreed price or budget", "money"), ("revenue", "Revenue so far", "money"), ("cost", "Cost so far", "money"), ("hours_ahead", "Hours to come", "hours"), ("revenue_ahead", "Revenue to come", "money"), ("cost_ahead", "Cost to come", "money"), ("revenue_end", "Expected revenue", "money"), ("cost_end", "Expected cost", "money"), ("margin_end", "Expected margin", "money"), ("margin_end_pct", "Expected margin %", "percent")],
        rows, sum: &["budget", "revenue", "cost", "hours_ahead", "revenue_ahead", "cost_ahead", "revenue_end", "cost_end", "margin_end"], ratio: &[("margin_end_pct", "margin_end", "revenue_end")],
        chart: chart("bar", "name", &[("revenue_end", "Expected revenue"), ("cost_end", "Expected cost")]), ..Default::default()
    })
}

pub async fn profitability(tx: &mut Tx, p: &Params) -> Result<Report> {
    let rows = projects(tx, p, p.from, "jsonb_build_object('revenue', sum(revenue), 'invoiced', sum(invoiced), 'labor_cost', sum(labor_cost), 'expenses', sum(expenses), 'bills', sum(bills), 'cost', sum(cost), 'margin', sum(revenue - cost), 'margin_pct', round(100 * sum(revenue - cost) / nullif(sum(revenue), 0), 2), 'hours', round(sum(minutes) / 60.0, 2), '_hours', sum(minutes) / 60.0)", "sum(revenue) <> 0 or sum(cost) <> 0 or sum(invoiced) <> 0 or sum(minutes) <> 0", "sum(revenue - cost) desc").await?;
    Ok(Report { cols: vec![("name", heading(p.group), "text"), ("revenue", "Revenue", "money"), ("invoiced", "Invoiced", "money"), ("labor_cost", "Labour", "money"), ("expenses", "Expenses", "money"), ("bills", "Bills", "money"), ("cost", "Total cost", "money"), ("margin", "Margin", "money"), ("margin_pct", "Margin %", "percent"), ("hours", "Hours", "hours")], rows,
        sum: &["revenue", "invoiced", "labor_cost", "expenses", "bills", "cost", "margin", "hours"], ratio: &[("margin_pct", "margin", "revenue")], chart: chart("bar", "name", &[("revenue", "Revenue"), ("cost", "Cost"), ("margin", "Margin")]), ..Default::default() })
}
pub async fn wip(tx: &mut Tx, p: &Params) -> Result<Report> {
    let rows = projects(tx, p, None, "jsonb_build_object('earned', sum(revenue), 'invoiced', sum(invoiced), 'wip', sum(greatest(revenue - invoiced, 0)), 'deferred', sum(greatest(invoiced - revenue, 0)), 'net', sum(revenue - invoiced), 'progress_pct', case when count(*) = 1 then max(progress) end)", "sum(abs(revenue - invoiced)) <> 0", "sum(revenue - invoiced) desc").await?;
    Ok(Report { cols: vec![("name", heading(p.group), "text"), ("earned", "Earned", "money"), ("invoiced", "Invoiced", "money"), ("wip", "Earned, not invoiced", "money"), ("deferred", "Invoiced, not earned", "money"), ("net", "Net", "money"), ("progress_pct", "Progress", "percent")], rows, sum: &["earned", "invoiced", "wip", "deferred", "net"], ratio: &[], chart: chart("bar", "name", &[("wip", "Earned, not invoiced"), ("deferred", "Invoiced, not earned")]), ..Default::default() })
}
pub async fn quoted(tx: &mut Tx, p: &Params) -> Result<Report> {
    let fields = "jsonb_build_object('quoted', sum(coalesce(contract_value, 0)), 'quoted_hours', sum(coalesce(nullif(quoted_hours, 0), budget_hours, 0)), 'actual_hours', round(sum(minutes) / 60.0, 2), 'hours_difference', sum(coalesce(nullif(quoted_hours, 0), budget_hours, 0)) - round(sum(minutes) / 60.0, 2), 'hours_used_pct', round(sum(minutes) / 0.6 / nullif(sum(coalesce(nullif(quoted_hours, 0), budget_hours, 0)), 0), 2), 'actual_value', sum(work_value), 'invoiced', sum(invoiced), 'cost', sum(cost), '_actual_hours', sum(minutes) / 60.0, '_hours_difference', sum(coalesce(nullif(quoted_hours, 0), budget_hours, 0)) - sum(minutes) / 60.0)";
    let rows = if p.group == "phase" {
        sqlx::query_scalar("select jsonb_build_object('id', h.id, 'name', pr.name || ' / ' || h.name, 'project_id', pr.id, 'quoted', coalesce(h.budget_amount * coalesce(fx_rate(pr.currency, org_today()), 1), 0)::numeric(14,2), 'quoted_hours', coalesce(h.budget_hours, 0), 'actual_hours', w.h, 'hours_difference', coalesce(h.budget_hours, 0) - w.h, 'hours_used_pct', round(100 * w.h / nullif(h.budget_hours, 0), 2), 'actual_value', w.v, 'invoiced', i.v, 'cost', w.c, '_actual_hours', w.x, '_hours_difference', coalesce(h.budget_hours, 0) - w.x)
            from project_phases h join projects pr on pr.id = h.project_id and pr.deleted_at is null
            cross join lateral (select round(coalesce(sum(minutes), 0) / 60.0, 2) h, coalesce(sum(minutes), 0) / 60.0 x, coalesce(sum(value), 0) v, coalesce(sum(cost), 0) c from work_ledger w where w.phase_id = h.id and ($3::date is null or w.date >= $3) and ($4::date is null or w.date <= $4)) w
            cross join lateral (select coalesce(sum(net), 0) v from ledger_lines l where l.phase_id = h.id and l.kind in ('invoice','credit_note')) i
            where h.deleted_at is null and ($1::uuid is null or pr.id = $1) and ($2::uuid is null or pr.company_id = $2) and ($5::uuid is null or pr.manager_id = $5) order by pr.name, h.position, h.created_at").bind(p.project).bind(p.company).bind(p.from).bind(p.to).bind(p.user).fetch_all(&mut *tx.c).await?
    } else { projects(tx, p, p.from, fields, "sum(coalesce(contract_value, 0)) <> 0 or sum(minutes) <> 0 or sum(coalesce(budget_hours, 0)) <> 0", "sum(coalesce(contract_value, 0)) desc").await? };
    Ok(Report { cols: vec![("name", heading(p.group), "text"), ("quoted", "Quoted", "money"), ("quoted_hours", "Quoted hours", "hours"), ("actual_hours", "Actual hours", "hours"), ("hours_difference", "Hours left", "hours"), ("hours_used_pct", "Hours used", "percent"), ("actual_value", "Value of work", "money"), ("invoiced", "Invoiced", "money"), ("cost", "Cost", "money")], rows,
        sum: &["quoted", "quoted_hours", "actual_hours", "hours_difference", "actual_value", "invoiced", "cost"], ratio: &[("hours_used_pct", "actual_hours", "quoted_hours")], chart: chart("bar", "name", &[("quoted_hours", "Quoted hours"), ("actual_hours", "Actual hours")]), ..Default::default() })
}
/// Months from $1 to $2, with the real first and last day of each.
const MONTHS: &str = "months as (select to_char(m, 'YYYY-MM') as month, m::date as a, (m + interval '1 month' - interval '1 day')::date as z from generate_series(date_trunc('month', $1::date::timestamp), $2::date::timestamp, interval '1 month') m)";

pub async fn recognition(tx: &mut Tx, p: &Params) -> Result<Report> {
    if p.group == "project" {
        let rows = projects(tx, p, p.from, "jsonb_build_object('recognised', sum(revenue), 'invoiced', sum(invoiced), 'difference', sum(revenue - invoiced), 'balance', sum(revenue - invoiced))", "sum(abs(revenue)) + sum(abs(invoiced)) <> 0", "sum(revenue) desc").await?;
        return Ok(recognised(p, rows, &["recognised", "invoiced", "difference", "balance"]));
    }
    // The first and last month are cut to the requested period. The balance starts with everything before it.
    let rows = sqlx::query_scalar(&format!("with {MONTHS}, r as (select m.month, sum(f.revenue) revenue, sum(f.invoiced) invoiced from months m cross join lateral project_financials($3, $4, greatest(m.a, $1), least(m.z, $2)) f where $5::uuid is null or f.project_id in (select id from projects where manager_id = $5) group by 1),
            before as (select coalesce(sum(revenue - invoiced), 0) v from project_financials($3, $4, null, $1::date - 1) f where $5::uuid is null or f.project_id in (select id from projects where manager_id = $5))
        select jsonb_build_object('id', month, 'name', month, 'recognised', coalesce(revenue, 0), 'invoiced', coalesce(invoiced, 0), 'difference', coalesce(revenue - invoiced, 0), 'balance', (select v from before) + sum(coalesce(revenue - invoiced, 0)) over (order by month)) from months left join r using (month) order by month"))
        .bind(p.from).bind(p.to).bind(p.project).bind(p.company).bind(p.user).fetch_all(&mut *tx.c).await?;
    Ok(recognised(p, rows, &["recognised", "invoiced", "difference"]))
}
fn recognised(p: &Params, rows: Vec<Value>, sum: &'static [&'static str]) -> Report {
    Report { cols: vec![("name", heading(p.group), "text"), ("recognised", "Recognised", "money"), ("invoiced", "Invoiced", "money"), ("difference", "Difference", "money"), ("balance", "Balance to invoice", "money")], rows, sum, ratio: &[], chart: chart(if p.group == "month" { "line" } else { "bar" }, "name", &[("recognised", "Recognised"), ("invoiced", "Invoiced")]), ..Default::default() }
}

pub async fn forecast(tx: &mut Tx, p: &Params) -> Result<Report> {
    // Anything already late is expected in the current month.
    let rows = sqlx::query_scalar(&format!("with {MONTHS}, src as (
            select issue_date d, subtotal_base v, 'invoiced' k from documents where deleted_at is null and kind in ('invoice','prepayment_invoice','credit_note') and status not in ('draft','pending_approval','approved','void') and ($3::uuid is null or project_id = $3) and ($4::uuid is null or company_id = $4)
            union all select greatest(issue_date, org_today()), subtotal_base, 'drafts' from documents where deleted_at is null and kind in ('invoice','prepayment_invoice') and status in ('draft','pending_approval','approved') and ($3::uuid is null or project_id = $3) and ($4::uuid is null or company_id = $4)
            union all select greatest(s.d, org_today()), round(r.amount * coalesce(fx_rate(r.currency, org_today()), 1), 2), 'retainers' from retainers r
                cross join lateral (select (r.start_date + n * case r.period when 'week' then interval '7 days' when 'month' then interval '1 month' when 'quarter' then interval '3 months' else interval '1 year' end)::date d from generate_series(0, 1000) n) s
                where r.deleted_at is null and r.active and s.d <= $2 and s.d <= coalesce(r.end_date, $2) and s.d >= date_trunc('month', org_today()::timestamp)::date and not exists (select 1 from retainer_periods x where x.retainer_id = r.id and x.start_date = s.d and x.invoice_id is not null) and ($3::uuid is null or r.project_id = $3) and ($4::uuid is null or r.company_id = $4)
            union all select greatest(case when x.billing = 'fixed' then x.due_date end, org_today()), greatest(f.uninvoiced - coalesce((select sum(subtotal_base) from documents d where d.project_id = x.id and d.deleted_at is null and d.kind in ('invoice','prepayment_invoice') and d.status in ('draft','pending_approval','approved')), 0), 0), 'backlog' from project_financials($3, $4, null, null) f join projects x on x.id = f.project_id where x.status in ('planned','active','on_hold','completed')
            union all select org_today(), q.subtotal_base, 'backlog' from documents q where q.deleted_at is null and q.kind in ('quote','order','contract') and q.status = 'accepted' and q.project_id is null and $3::uuid is null and ($4::uuid is null or q.company_id = $4) and not exists (select 1 from documents c where c.source_id = q.id and c.deleted_at is null and c.status <> 'void' and c.kind <> 'purchase_order')
            union all select greatest(d.expected_close, org_today()), round(d.value_base * coalesce(d.probability, s.probability, 0) / 100, 2), 'pipeline' from deals d left join deal_stages s on s.id = d.stage_id where d.deleted_at is null and coalesce(s.kind, 'open') = 'open' and $3::uuid is null and ($4::uuid is null or d.company_id = $4)),
        m as (select month, coalesce(sum(v) filter (where k = 'invoiced'), 0) invoiced, coalesce(sum(v) filter (where k = 'drafts'), 0) drafts, coalesce(sum(v) filter (where k = 'retainers'), 0) retainers, coalesce(sum(v) filter (where k = 'backlog'), 0) backlog, coalesce(sum(v) filter (where k = 'pipeline'), 0) pipeline, coalesce(sum(v), 0) total from months left join src on src.d between greatest(a, $1) and least(z, $2) group by 1)
        select jsonb_build_object('id', month, 'name', month, 'invoiced', invoiced, 'drafts', drafts, 'retainers', retainers, 'backlog', backlog, 'pipeline', pipeline, 'total', total) from m order by month"))
        .bind(p.from).bind(p.to).bind(p.project).bind(p.company).fetch_all(&mut *tx.c).await?;
    Ok(Report { cols: vec![("name", "Month", "text"), ("invoiced", "Invoiced", "money"), ("drafts", "Draft invoices", "money"), ("retainers", "Retainers", "money"), ("backlog", "Sold, not invoiced", "money"), ("pipeline", "Weighted pipeline", "money"), ("total", "Total", "money")], rows, sum: &["invoiced", "drafts", "retainers", "backlog", "pipeline", "total"], ratio: &[],
        chart: chart("stacked_bar", "name", &[("invoiced", "Invoiced"), ("drafts", "Draft invoices"), ("retainers", "Retainers"), ("backlog", "Sold, not invoiced"), ("pipeline", "Weighted pipeline")]), ..Default::default() })
}

pub async fn aging(tx: &mut Tx, p: &Params) -> Result<Report> {
    let (key, label, extra) = if p.group == "document" { ("d.id::text", "d.number", ", 'company', min(company), 'due_date', min(due)") } else { ("d.company_id::text", "coalesce((select name from companies where id = d.company_id), 'No client')", "") };
    // Rebuilt from payments, so an earlier date shows the position as it was. Unused credit counts as not yet due.
    let rows = sqlx::query_scalar(&format!("with o as (select {key} as id, {label} as name, (select name from companies where id = d.company_id) company, d.due_date due, d.kind, coalesce($2, org_today()) - coalesce(d.due_date, d.issue_date) late,
              round((d.total - coalesce((select sum(amount) from payments y where y.document_id = d.id and y.deleted_at is null and ($2::date is null or y.date <= $2)), 0)) * d.fx_rate, 2) * case when d.kind = 'credit_note' then -1 else 1 end open
            from documents d where d.deleted_at is null and d.kind in ('invoice','prepayment_invoice','credit_note') and d.status not in ('draft','pending_approval','approved','void') and ($1::date is null or d.issue_date >= $1) and ($2::date is null or d.issue_date <= $2)
              and ($3::uuid is null or d.project_id = $3) and ($4::uuid is null or d.company_id = $4) and ($5::uuid is null or d.owner_id = $5)),
          b as (select *, case when kind = 'credit_note' or late <= 0 then 0 when late <= 30 then 1 when late <= 60 then 2 when late <= 90 then 3 else 4 end bucket from o where open <> 0)
        select jsonb_build_object('id', id, 'name', name, 'current', coalesce(sum(open) filter (where bucket = 0), 0), 'd30', coalesce(sum(open) filter (where bucket = 1), 0), 'd60', coalesce(sum(open) filter (where bucket = 2), 0), 'd90', coalesce(sum(open) filter (where bucket = 3), 0), 'older', coalesce(sum(open) filter (where bucket = 4), 0), 'total', sum(open){extra}) from b group by id, name order by sum(open) desc, name"))
        .bind(p.from).bind(p.to).bind(p.project).bind(p.company).bind(p.user).fetch_all(&mut *tx.c).await?;
    let mut cols: Vec<Col> = vec![("name", heading(p.group), "text")];
    if p.group == "document" { cols.extend([("company", "Client", "text"), ("due_date", "Due", "date")]); }
    cols.extend([("current", "Not due", "money"), ("d30", "1–30 days", "money"), ("d60", "31–60 days", "money"), ("d90", "61–90 days", "money"), ("older", "Over 90 days", "money"), ("total", "Total", "money")]);
    Ok(Report { cols, rows, sum: &["current", "d30", "d60", "d90", "older", "total"], ratio: &[], chart: chart("stacked_bar", "name", &[("current", "Not due"), ("d30", "1–30 days"), ("d60", "31–60 days"), ("d90", "61–90 days"), ("older", "Over 90 days")]), ..Default::default() })
}

pub async fn cash(tx: &mut Tx, p: &Params) -> Result<Report> {
    let rows = sqlx::query_scalar(&format!("with {MONTHS}, flow as (
            select y.date d, case when dc.kind in ('invoice','prepayment_invoice') then round(y.amount * dc.fx_rate, 2) else 0 end received, case when dc.kind in ('bill','credit_note') then round(y.amount * dc.fx_rate, 2) else 0 end paid, 0::numeric ein, 0::numeric eout
                from payments y join documents dc on dc.id = y.document_id where y.deleted_at is null and y.credit_note_id is null and dc.deleted_at is null and ($3::uuid is null or dc.project_id = $3) and ($4::uuid is null or dc.company_id = $4)
            union all select e.date, 0, round((e.amount + e.tax_amount) * e.fx_rate, 2), 0, 0 from expenses e where e.deleted_at is null and e.status in ('approved','reimbursed') and ($3::uuid is null or e.project_id = $3) and ($4::uuid is null or e.project_id in (select id from projects where company_id = $4))
            union all select greatest(coalesce(due_date, issue_date), org_today()), 0, 0, case when kind in ('invoice','prepayment_invoice') then balance_base else 0 end, case when kind = 'bill' then balance_base when kind = 'credit_note' then -balance_base else 0 end
                from documents where deleted_at is null and balance <> 0 and ((kind in ('invoice','prepayment_invoice','credit_note') and status not in ('draft','pending_approval','approved','void')) or (kind = 'bill' and status in ('received','partially_paid','overdue','approved'))) and ($3::uuid is null or project_id = $3) and ($4::uuid is null or company_id = $4)),
        m as (select month, coalesce(sum(received), 0) received, coalesce(sum(paid), 0) paid, coalesce(sum(ein), 0) ein, coalesce(sum(eout), 0) eout from months left join flow on flow.d between greatest(a, $1) and least(z, $2) group by 1)
        select jsonb_build_object('id', month, 'name', month, 'received', received, 'paid', paid, 'expected_in', ein, 'expected_out', eout, 'net', received + ein - paid - eout, 'cumulative', sum(received + ein - paid - eout) over (order by month)) from m order by month"))
        .bind(p.from).bind(p.to).bind(p.project).bind(p.company).fetch_all(&mut *tx.c).await?;
    Ok(Report { cols: vec![("name", "Month", "text"), ("received", "Received", "money"), ("paid", "Paid out", "money"), ("expected_in", "Expected in", "money"), ("expected_out", "Expected out", "money"), ("net", "Net", "money"), ("cumulative", "Cumulative", "money")], rows, sum: &["received", "paid", "expected_in", "expected_out", "net"], ratio: &[], chart: chart("bar", "name", &[("received", "Received"), ("expected_in", "Expected in"), ("paid", "Paid out"), ("expected_out", "Expected out")]), ..Default::default() })
}

pub async fn suppliers(tx: &mut Tx, p: &Params) -> Result<Report> {
    let (key, label) = match p.group { "project" => ("x.project_id::text", "coalesce((select name from projects where id = x.project_id), 'No project')"), "month" => ("to_char(x.d, 'YYYY-MM')", "to_char(x.d, 'YYYY-MM')"), _ => ("x.supplier::text", "coalesce((select name from companies where id = x.supplier), 'No supplier')") };
    let rows = sqlx::query_scalar(&format!("with x as (
            select company_id supplier, project_id, issue_date d, case when kind = 'purchase_order' then subtotal_base else 0 end ordered, case when kind = 'bill' then subtotal_base else 0 end billed, case when kind = 'bill' then balance_base else 0 end owed, 0::numeric spent
                from documents where deleted_at is null and ((kind = 'purchase_order' and status in ('sent','viewed','accepted','received','closed')) or (kind = 'bill' and status in ('received','partially_paid','paid','overdue')))
            union all select supplier_id, project_id, date, 0, 0, 0, amount_base from expenses where deleted_at is null and status in ('submitted','approved','reimbursed')),
        g as (select {key} id, {label} as name, x.* from x where x.d between $1 and $2 and ($3::uuid is null or project_id = $3) and ($4::uuid is null or supplier = $4))
        select jsonb_build_object('id', id, 'name', name, 'ordered', sum(ordered), 'billed', sum(billed), 'expenses', sum(spent), 'cost', sum(billed + spent), 'outstanding', sum(owed)) from g group by id, name order by {}, name", if p.group == "month" { "name" } else { "sum(billed + spent) desc" }))
        .bind(p.from).bind(p.to).bind(p.project).bind(p.company).fetch_all(&mut *tx.c).await?;
    Ok(Report { cols: vec![("name", heading(p.group), "text"), ("ordered", "Ordered", "money"), ("billed", "Billed", "money"), ("expenses", "Expenses", "money"), ("cost", "Total cost", "money"), ("outstanding", "Outstanding", "money")], rows, sum: &["ordered", "billed", "expenses", "cost", "outstanding"], ratio: &[], chart: chart("hbar", "name", &[("cost", "Total cost")]), ..Default::default() })
}

pub async fn detailed(tx: &mut Tx, p: &Params) -> Result<Report> {
    const LEDGER: &str = "with x as (
        select l.issue_date d, case when l.kind = 'bill' then 'Bill' else 'Invoice' end type, l.number, l.company_id, l.project_id, coalesce((select name from ledger_accounts a where a.id = l.ledger_account_id), case when l.kind = 'bill' then 'Purchases' else 'Sales' end) account, l.name description, case when l.kind = 'bill' then 0 else l.net end income, case when l.kind = 'bill' then l.net else 0 end cost, l.id
            from ledger_lines l where l.kind in ('invoice','prepayment_invoice','credit_note','bill')
        union all select w.date, 'Expense', null, w.company_id, w.project_id, coalesce((select a.name from ledger_accounts a where a.id = e.ledger_account_id), 'Expenses'), e.name, 0, w.cost, w.id from work_ledger w join expenses e on e.id = w.id where w.source = 'expense'
        union all select w.date, 'Labour', null, w.company_id, w.project_id, 'Labour', (select name from users where id = w.user_id), 0, w.cost, w.id from work_ledger w where w.source = 'time' and w.cost <> 0),
      f as (select * from x where d between $1 and $2 and ($3::uuid is null or project_id = $3) and ($4::uuid is null or company_id = $4))";
    let money = [("income", "Income", "money"), ("cost", "Cost", "money"), ("profit", "Profit", "money")];
    if p.group == "none" {
        let rows = sqlx::query_scalar(&format!("{LEDGER} select jsonb_build_object('id', id, 'date', d, 'type', type, 'number', number, 'company', (select name from companies where id = company_id), 'project', (select name from projects where id = project_id), 'account', account, 'description', description, 'income', income, 'cost', cost, 'profit', income - cost) from f order by d, type, number, id limit 20000"))
            .bind(p.from).bind(p.to).bind(p.project).bind(p.company).fetch_all(&mut *tx.c).await?;
        let mut cols: Vec<Col> = vec![("date", "Date", "date"), ("type", "Type", "text"), ("number", "Number", "text"), ("company", "Company", "text"), ("project", "Project", "text"), ("account", "Account", "text"), ("description", "Description", "text")];
        cols.extend(money);
        return Ok(Report { cols, rows, sum: &["income", "cost", "profit"], ratio: &[], ..Default::default() });
    }
    let (key, label) = match p.group { "account" => ("account", "account"), "type" => ("type", "type"), "project" => ("project_id::text", "coalesce((select name from projects where id = f.project_id), 'No project')"), "company" => ("company_id::text", "coalesce((select name from companies where id = f.company_id), 'No company')"), _ => ("to_char(d, 'YYYY-MM')", "to_char(d, 'YYYY-MM')") };
    let rows = sqlx::query_scalar(&format!("{LEDGER}, g as (select {key} gid, {label} gname, income, cost from f) select jsonb_build_object('id', gid, 'name', gname, 'income', sum(income), 'cost', sum(cost), 'profit', sum(income - cost)) from g group by gid, gname order by {}, gname", if p.group == "month" { "gname" } else { "sum(income - cost) desc" }))
        .bind(p.from).bind(p.to).bind(p.project).bind(p.company).fetch_all(&mut *tx.c).await?;
    let mut cols: Vec<Col> = vec![("name", heading(p.group), "text")]; cols.extend(money);
    Ok(Report { cols, rows, sum: &["income", "cost", "profit"], ratio: &[], chart: chart("bar", "name", &[("income", "Income"), ("cost", "Cost")]), ..Default::default() })
}
