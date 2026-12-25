//! Targets for the company, a team or a person, compared with what happened.
use super::{Params, Report, chart};
use crate::{business::util::*, ctx::Tx, error::{Result, field}};
use serde_json::Value;

const METRICS: &[&str] = &["invoiced", "paid", "sales", "won_deals", "hours", "billable_hours", "work_value"];

pub fn rules(b: &mut Body, old: Option<&Value>) -> Result<()> {
    if text(b, "metric").is_some_and(|m| !METRICS.contains(&m)) { return field("metric", format!("Choose one of {}", METRICS.join(", "))); }
    in_order(b, old, "period_start", "period_end")?;
    match after(b, old, "scope").as_str().unwrap_or("company") {
        "team" if after(b, old, "team_id").is_null() => field("team_id", "Choose a team"),
        "user" if after(b, old, "user_id").is_null() => field("user_id", "Choose a person"),
        _ => Ok(()),
    }
}
pub async fn report(tx: &mut Tx, p: &Params) -> Result<Report> {
    let rows: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', t.id, 'name', case t.scope when 'team' then (select name from teams where id = t.team_id) when 'user' then (select name from users where id = t.user_id) else (select name from orgs where id = cur_org()) end,
            'scope', t.scope, 'metric', t.metric, 'unit', case when t.metric in ('hours','billable_hours') then 'hours' when t.metric = 'won_deals' then 'number' else 'money' end, 'period_start', t.period_start, 'period_end', t.period_end, 'target', t.amount, 'actual', round(a.v, 2), 'difference', round(a.v - t.amount, 2), 'attainment_pct', round(100 * a.v / nullif(t.amount, 0), 2))
        from budget_targets t cross join lateral (select case t.metric
            when 'invoiced' then (select coalesce(sum(subtotal_base), 0) from documents d where d.deleted_at is null and d.kind in ('invoice','prepayment_invoice','credit_note') and d.status not in ('draft','pending_approval','approved','void') and d.issue_date between t.period_start and t.period_end and mine(t, d.owner_id))
            when 'paid' then (select coalesce(sum(round(y.amount * d.fx_rate, 2) * case when d.kind = 'credit_note' then -1 else 1 end), 0) from payments y join documents d on d.id = y.document_id where y.deleted_at is null and y.credit_note_id is null and d.deleted_at is null and d.kind <> 'bill' and y.date between t.period_start and t.period_end and mine(t, d.owner_id))
            when 'sales' then (select coalesce(sum(value_base), 0) from deals d join deal_stages s on s.id = d.stage_id and s.kind = 'won' where d.deleted_at is null and org_date(d.closed_at) between t.period_start and t.period_end and mine(t, d.owner_id))
            when 'won_deals' then (select count(*) from deals d join deal_stages s on s.id = d.stage_id and s.kind = 'won' where d.deleted_at is null and org_date(d.closed_at) between t.period_start and t.period_end and mine(t, d.owner_id))
            when 'hours' then (select coalesce(sum(minutes), 0) / 60.0 from work_ledger w where w.source = 'time' and w.date between t.period_start and t.period_end and mine(t, w.user_id))
            when 'billable_hours' then (select coalesce(sum(billable_minutes), 0) / 60.0 from work_ledger w where w.source = 'time' and w.date between t.period_start and t.period_end and mine(t, w.user_id))
            else (select coalesce(sum(value), 0) from work_ledger w where w.source = 'time' and w.date between t.period_start and t.period_end and mine(t, w.user_id)) end::numeric v) a
        where t.deleted_at is null and t.period_start <= $2 and t.period_end >= $1 and ($3::uuid is null or t.user_id = $3) order by t.period_start, t.scope, t.metric, t.id").bind(p.from).bind(p.to).bind(p.user).fetch_all(&mut *tx.c).await?;
    Ok(Report { cols: vec![("name", "For", "text"), ("metric", "Metric", "text"), ("period_start", "From", "date"), ("period_end", "To", "date"), ("target", "Target", "number"), ("actual", "Actual", "number"), ("difference", "Difference", "number"), ("attainment_pct", "Attainment", "percent")], rows, sum: &[], ratio: &[], chart: chart("bar", "name", &[("target", "Target"), ("actual", "Actual")]), ..Default::default() })
}
