//! How a project is doing financially. The arithmetic is the SQL function `project_financials`.
use crate::{ctx::{App, Ctx, Tx}, crud, error::Result, insight::query::{self, Query}};
use axum::{Json, Router, extract::Path, routing::get};
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/projects/{id}/financials", get(financials_h)).route("/projects/{id}/expected", get(expected_h)) }

async fn financials_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    crud::fetch(&mut tx, crud::resource("projects")?, id).await?;
    let money = tx.who.money();
    let mut v: Value = sqlx::query_scalar("select jsonb_build_object(
          'project_id', p.id, 'currency', (select base_currency from orgs where id = cur_org()), 'billing', p.billing,
          'budget', jsonb_build_object('amount', round(p.budget_amount * coalesce(fx_rate(p.currency, org_today()), 1), 2), 'hours', p.budget_hours),
          'actual_hours', round(f.minutes / 60.0, 2), 'billable_hours', round(f.billable_minutes / 60.0, 2), 'other_hours', round((f.minutes - f.billable_minutes) / 60.0, 2), 'booked_hours', round(a.hours, 2), 'left_hours', round(p.budget_hours - f.minutes / 60.0 - a.hours, 2),
          'due_date', p.due_date, 'days_left', case when p.status not in ('completed','cancelled') then p.due_date - org_today() end, 'progress_pct', f.progress,
          'quoted', f.quoted, 'labor_cost', f.labor_cost, 'expenses', f.expenses, 'bills', f.bills, 'cost', f.labor_cost + f.expenses + f.bills, 'invoiced', f.invoiced, 'paid', f.paid, 'uninvoiced', f.uninvoiced,
          'revenue', f.revenue, 'wip', f.revenue - f.invoiced, 'margin', f.revenue - f.labor_cost - f.expenses - f.bills)
        || jsonb_build_object('margin_pct', case when f.revenue <> 0 then round((f.revenue - f.labor_cost - f.expenses - f.bills) / f.revenue * 100, 2) end,
          'budget_used_pct', case when p.budget_hours > 0 then round(f.minutes / 60.0 / p.budget_hours * 100, 2) when p.budget_amount > 0 then round(f.work_value / (p.budget_amount * coalesce(fx_rate(p.currency, org_today()), 1)) * 100, 2) end,
          'phases', coalesce((select jsonb_agg(jsonb_build_object('id', ph.id, 'name', ph.name, 'status', ph.status, 'budget_hours', ph.budget_hours, 'budget_amount', ph.budget_amount, 'actual_hours', round(coalesce(w.m, 0) / 60.0, 2), 'amount', coalesce(w.v, 0), 'cost', coalesce(w.c, 0)) order by ph.position, ph.created_at)
              from project_phases ph left join lateral (select sum(minutes) m, sum(value) v, sum(cost) c from work_ledger where phase_id = ph.id) w on true where ph.project_id = p.id and ph.deleted_at is null), '[]'),
          'people', coalesce((select jsonb_agg(jsonb_build_object('user_id', u.id, 'name', u.name, 'hours', round(w.m / 60.0, 2), 'billable_hours', round(w.b / 60.0, 2), 'amount', w.v, 'cost', w.c) order by w.m desc, u.name)
              from (select user_id, sum(minutes) m, sum(billable_minutes) b, sum(value) v, sum(cost) c from work_ledger where project_id = p.id and source = 'time' group by 1) w join users u on u.id = w.user_id where $2 or u.id = cur_user()), '[]'))
        from projects p join project_financials($1, null, null, null) f on f.project_id = p.id cross join lateral (select coalesce(sum(hours) filter (where not tentative and kind <> 'documents'), 0) hours from project_ahead($1, null)) a where p.id = $1").bind(id).bind(money).fetch_one(&mut *tx.c).await?;
    // Counted like any other question about tasks, so only what the reader may see.
    let late = serde_json::from_value::<Query>(json!({"source": "tasks", "measure": {"agg": "count"}, "filter": {"and": [{"field": "project_id", "op": "eq", "value": id}, {"field": "overdue", "op": "eq", "value": true}]}})).map_err(anyhow::Error::from)?;
    v["late_tasks"] = query::run(&mut tx, &late).await?["rows"][0]["value"].take();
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
    if let Some(o) = v.as_object_mut() { o.retain(|k, _| matches!(k.as_str(), "project_id" | "billing" | "budget" | "actual_hours" | "billable_hours" | "other_hours" | "booked_hours" | "left_hours" | "due_date" | "days_left" | "late_tasks" | "progress_pct" | "budget_used_pct" | "phases" | "people")); }
    v["budget"] = json!({"hours": v["budget"]["hours"]});
    for list in ["phases", "people"] { for x in v[list].as_array_mut().into_iter().flatten() { if let Some(o) = x.as_object_mut() { for k in ["amount", "cost", "budget_amount"] { o.shift_remove(k); } } } }
}

/// Budget, so far, and what the project is expected to come to, each figure with the parts it is made of.
async fn expected_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let project = crud::fetch(&mut tx, crud::resource("projects")?, id).await?; let money = tx.who.money();
    let v: Value = sqlx::query_scalar(&format!("select jsonb_build_object('currency', (select base_currency from orgs where id = cur_org()), 'logged', round(f.minutes / 60.0, 2), 'budget_hours', p.budget_hours, 'budget', f.contract_value, 'labor', f.labor_cost, 'expenses', f.expenses, 'bills', f.bills, 'revenue', f.revenue, 'to_come', {to_come},
          'hours', round(coalesce(a.hours, 0), 2), 'hours_end', round(f.minutes / 60.0 + coalesce(a.hours, 0), 2), 'work', coalesce(a.work, 0), 'orders', coalesce(a.orders, 0), 'unpriced', coalesce(a.unpriced, 0), 'tentative_hours', round(coalesce(a.maybe, 0), 2), 'tentative_cost', coalesce(a.maybe_cost, 0), 'tentative_value', case when p.billing = 'time_materials' then coalesce(a.maybe_value, 0) else 0 end,
          'cost', f.labor_cost + f.expenses + f.bills, 'cost_ahead', coalesce(a.cost, 0), 'cost_end', f.labor_cost + f.expenses + f.bills + coalesce(a.cost, 0), 'revenue_end', f.revenue + {to_come}, 'margin_end', f.revenue + {to_come} - f.labor_cost - f.expenses - f.bills - coalesce(a.cost, 0),
          'margin_end_pct', round(100 * (f.revenue + {to_come} - f.labor_cost - f.expenses - f.bills - coalesce(a.cost, 0)) / nullif(f.revenue + {to_come}, 0), 2))
        from project_financials($1, null, null, null) f join projects p on p.id = f.project_id cross join lateral (select sum(hours) filter (where not tentative) hours, sum(value) filter (where not tentative) value, sum(cost) filter (where not tentative) cost, sum(cost) filter (where not tentative and kind <> 'documents') work, sum(cost) filter (where kind = 'documents') orders,
          sum(hours) filter (where tentative) maybe, sum(cost) filter (where tentative) maybe_cost, sum(value) filter (where tentative) maybe_value, count(distinct coalesce(user_id, id)) filter (where unpriced) unpriced from project_ahead($1, null)) a", to_come = super::reports::TO_COME)).bind(id).fetch_one(&mut *tx.c).await?;
    let part = |label: &str, k: &str, format: &str| json!({"label": label, "value": v[k], "format": format});
    // Only figures of the report open to records; the others are made of these.
    let fig = |key: &str, label: &str, format: &str, formula: &str, parts: Vec<Value>, column: Option<&str>| json!({"key": key, "label": label, "value": v[key], "format": format, "formula": formula, "parts": parts, "drill": column.filter(|_| money).map(|c| json!({"report": "expected", "column": c, "project_id": id, "path": [{"field": "project", "value": id}]}))});
    let mut out = vec![fig("hours_end", "Hours", "hours", "Hours logged + hours booked or planned from today", vec![part("Logged", "logged", "hours"), part("Booked or planned", "hours", "hours")], None)];
    if money {
        let fixed = project["billing"] == "fixed"; let timed = project["billing"] == "time_materials";
        out = vec![fig("budget", "Agreed price or budget", "money", if project["budget_amount"].is_null() { "What the accepted quotes come to" } else { "The budget set on the project" }, vec![], Some("budget")), out.remove(0),
            fig("cost", "Cost so far", "money", "Hours logged × each person's cost rate + expenses + supplier bills", vec![part("Work", "labor", "money"), part("Expenses", "expenses", "money"), part("Supplier bills", "bills", "money")], Some("cost")),
            fig("cost_ahead", "Cost to come", "money", "Hours booked or planned from today × each person's cost rate + supplier orders not billed yet", vec![part("Work", "work", "money"), part("Supplier orders", "orders", "money")], Some("cost_ahead")),
            fig("cost_end", "Expected cost", "money", "Cost so far + cost to come", vec![part("So far", "cost", "money"), part("To come", "cost_ahead", "money")], Some("cost_end")),
            fig("revenue_end", "Expected revenue", "money", if fixed { "Revenue so far + the rest of the agreed price" } else if timed { "Revenue so far + hours to come × the billing rate" } else { "What was invoiced so far. Nothing is added for this kind of billing." }, vec![part("So far", "revenue", "money"), part("To come", "to_come", "money")], Some("revenue_end")),
            fig("margin_end", "Expected margin", "money", "Expected revenue − expected cost", vec![part("Revenue", "revenue_end", "money"), json!({"label": "Cost", "value": v["cost_end"], "format": "money", "minus": true})], Some("margin_end")),
            fig("margin_end_pct", "Expected margin %", "percent", "Expected margin ÷ expected revenue", vec![], Some("margin_end_pct"))];
    }
    let mut notes = vec![];
    if v["hours"].as_f64() == Some(0.0) && !matches!(project["status"].as_str(), Some("completed" | "cancelled")) { notes.push("Nobody is booked and nothing is planned from today on, so no work is added.".to_string()); }
    if money && let Some(n) = v["unpriced"].as_i64().filter(|n| *n > 0) { notes.push(format!("{n} {} no cost rate, so the hours to come count as free.", if n == 1 { "person or role has" } else { "people or roles have" })); }
    if money && v["budget"].is_null() && project["billing"] == "fixed" { notes.push("No price is set, so no revenue is expected beyond what was invoiced.".into()); }
    let maybe = v["tentative_hours"].as_f64().filter(|h| *h > 0.0).map(|_| if money { json!({"hours": v["tentative_hours"], "cost": v["tentative_cost"], "revenue": v["tentative_value"]}) } else { json!({"hours": v["tentative_hours"]}) });
    Ok(Json(json!({"project_id": id, "currency": if money { v["currency"].clone() } else { Value::Null }, "budget_hours": v["budget_hours"], "figures": out, "tentative": maybe, "notes": notes})))
}
