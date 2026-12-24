//! How a project is doing financially. The arithmetic is the SQL function `project_financials`.
use crate::{ctx::{App, Ctx, Tx}, crud, error::Result};
use axum::{Json, Router, extract::Path, routing::get};
use keystead_core::caps::{Access, Module};
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/projects/{id}/financials", get(financials_h)) }

async fn financials_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    crud::fetch(&mut tx, crud::resource("projects")?, id).await?;
    let money = tx.who.manages() || tx.who.can(Module::Finance, Access::Read);
    let mut v: Value = sqlx::query_scalar("select jsonb_build_object(
          'project_id', p.id, 'currency', (select base_currency from orgs where id = cur_org()), 'billing', p.billing,
          'budget', jsonb_build_object('amount', round(p.budget_amount * coalesce(fx_rate(p.currency, org_today()), 1), 2), 'hours', p.budget_hours),
          'actual_hours', round(f.minutes / 60.0, 2), 'billable_hours', round(f.billable_minutes / 60.0, 2), 'progress_pct', f.progress,
          'quoted', f.quoted, 'labor_cost', f.labor_cost, 'expenses', f.expenses, 'bills', f.bills, 'cost', f.labor_cost + f.expenses + f.bills, 'invoiced', f.invoiced, 'paid', f.paid, 'uninvoiced', f.uninvoiced,
          'revenue', f.revenue, 'wip', f.revenue - f.invoiced, 'margin', f.revenue - f.labor_cost - f.expenses - f.bills)
        || jsonb_build_object('margin_pct', case when f.revenue <> 0 then round((f.revenue - f.labor_cost - f.expenses - f.bills) / f.revenue * 100, 2) end,
          'budget_used_pct', case when p.budget_hours > 0 then round(f.minutes / 60.0 / p.budget_hours * 100, 2) when p.budget_amount > 0 then round(f.work_value / (p.budget_amount * coalesce(fx_rate(p.currency, org_today()), 1)) * 100, 2) end,
          'phases', coalesce((select jsonb_agg(jsonb_build_object('id', ph.id, 'name', ph.name, 'status', ph.status, 'budget_hours', ph.budget_hours, 'budget_amount', ph.budget_amount, 'actual_hours', round(coalesce(w.m, 0) / 60.0, 2), 'amount', coalesce(w.v, 0), 'cost', coalesce(w.c, 0)) order by ph.position, ph.created_at)
              from project_phases ph left join lateral (select sum(minutes) m, sum(value) v, sum(cost) c from work_ledger where phase_id = ph.id) w on true where ph.project_id = p.id and ph.deleted_at is null), '[]'),
          'people', coalesce((select jsonb_agg(jsonb_build_object('user_id', u.id, 'name', u.name, 'hours', round(w.m / 60.0, 2), 'billable_hours', round(w.b / 60.0, 2), 'amount', w.v, 'cost', w.c) order by w.m desc, u.name)
              from (select user_id, sum(minutes) m, sum(billable_minutes) b, sum(value) v, sum(cost) c from work_ledger where project_id = p.id and source = 'time' group by 1) w join users u on u.id = w.user_id where $2 or u.id = cur_user()), '[]'))
        from projects p join project_financials($1, null, null, null) f on f.project_id = p.id where p.id = $1").bind(id).bind(money).fetch_one(&mut *tx.c).await?;
    if !money { hours_only(&mut v); }
    Ok(Json(v))
}
/// Percent of the budget that is used: of the hours if hours are budgeted, else of the amount. Null without a budget.
pub async fn budget_used(tx: &mut Tx, id: Uuid) -> Result<Value> {
    Ok(sqlx::query_scalar::<_, Option<Value>>("select to_jsonb(case when p.budget_hours > 0 then round(f.minutes / 60.0 / p.budget_hours * 100, 2) when p.budget_amount > 0 then round(f.work_value / (p.budget_amount * coalesce(fx_rate(p.currency, org_today()), 1)) * 100, 2) end)
        from projects p join project_financials($1, null, null, null) f on f.project_id = p.id where p.id = $1").bind(id).fetch_optional(&mut *tx.c).await?.flatten().unwrap_or_default())
}
fn hours_only(v: &mut Value) {
    if v["budget"]["hours"].is_null() { v["budget_used_pct"] = Value::Null; }
    if let Some(o) = v.as_object_mut() { o.retain(|k, _| matches!(k.as_str(), "project_id" | "billing" | "budget" | "actual_hours" | "billable_hours" | "progress_pct" | "budget_used_pct" | "phases" | "people")); }
    v["budget"] = json!({"hours": v["budget"]["hours"]});
    for list in ["phases", "people"] { for x in v[list].as_array_mut().into_iter().flatten() { if let Some(o) = x.as_object_mut() { for k in ["amount", "cost", "budget_amount"] { o.shift_remove(k); } } } }
}
