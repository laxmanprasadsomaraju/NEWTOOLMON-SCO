//! What finance does each morning: invoices to send, and money that is late.
use super::util::*;
use crate::{ctx::{App, Ctx, Tx}, error::Result};
use axum::{Json, Router, routing::get};
use keystead_core::caps::{Access, Module};
use rust_decimal::Decimal;
use serde_json::{Value, json};

pub fn routes() -> Router<App> { Router::new().route("/invoices/chase", get(chase_h)) }
async fn chase_h(ctx: Ctx) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; Ok(Json(chase(&mut tx).await?)) }

/// Days late, in the steps people chase by.
pub const AGES: &[(&str, i32, i32)] = &[("1-30", 1, 30), ("31-60", 31, 60), ("61-90", 61, 90), ("over-90", 91, i32::MAX)];

/// Nothing here sends anything: a reminder goes out when a person presses for it, or through an automation somebody set up.
pub async fn chase(tx: &mut Tx) -> Result<Value> {
    tx.who.need(Module::Finance, Access::Read)?; let o = org(tx).await?;
    let rows: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', d.id, 'kind', d.kind, 'number', d.number, 'title', d.title, 'status', d.status, 'company_id', d.company_id, 'company_name', c.name, 'project_id', d.project_id, 'project_name', p.name, 'owner_id', d.owner_id, 'email', coalesce(nullif(k.email, ''), nullif(c.email, '')), 'contact_name', k.name,
          'currency', d.currency, 'subtotal', d.subtotal, 'total', d.total, 'total_base', d.total_base, 'balance', d.balance, 'balance_base', d.balance_base, 'issue_date', d.issue_date, 'due_date', d.due_date, 'created_at', d.created_at, 'promised_on', d.promised_on, 'last_reminded_at', d.last_reminded_at,
          'late', d.status not in ('draft','pending_approval','approved') and d.due_date < $1, 'days_late', greatest($1 - d.due_date, 0), 'draft', d.status in ('draft','pending_approval','approved'),
          'lines', (select count(*) from document_lines l where l.document_id = d.id and l.deleted_at is null), 'note', (select jsonb_build_object('text', left(n.body_text, 400), 'at', n.created_at, 'by', u.name) from updates n left join users u on u.id = n.created_by where n.object_type = 'document' and n.object_id = d.id and n.deleted_at is null order by n.created_at desc limit 1))
        from documents d left join companies c on c.id = d.company_id left join contacts k on k.id = d.contact_id left join projects p on p.id = d.project_id
        where d.deleted_at is null and (d.kind in ('invoice','prepayment_invoice','credit_note') and d.status in ('draft','pending_approval','approved')
          or d.kind in ('invoice','prepayment_invoice') and d.status in ('sent','viewed','partially_paid','overdue') and d.balance > 0) order by d.due_date nulls last, d.created_at limit 2000").bind(o.today).fetch_all(&mut *tx.c).await?;
    let (mut send, mut late, mut coming) = (vec![], vec![], vec![]);
    for mut r in rows {
        if r["draft"] == true {
            let why = if r["company_id"].is_null() { Some("Choose a client first") } else if r["lines"] == 0 { Some("It has no lines yet") } else if r["status"] == "pending_approval" { Some("Waiting for approval") } else { None };
            r["why_not"] = json!(why); send.push(r); continue;
        }
        // A promise that has passed without the money is the first to call about.
        r["promise"] = json!(date(&r["promised_on"]).map(|p| if p < o.today { "broken" } else { "open" }));
        if r["late"] == true { let n = r["days_late"].as_i64().unwrap_or(0) as i32; r["age"] = json!(AGES.iter().find(|a| (a.1..=a.2).contains(&n)).map(|a| a.0)); late.push(r); } else { coming.push(r); }
    }
    let sum = |v: &[&Value], k: &str| { let mut n: Decimal = v.iter().filter_map(|r| dec(&r[k])).sum(); n.rescale(2); n }; let all = |v: &[Value], k: &str| sum(&v.iter().collect::<Vec<_>>(), k);
    let ages: Vec<Value> = AGES.iter().map(|a| { let of: Vec<&Value> = late.iter().filter(|r| r["age"] == a.0).collect(); json!({"key": a.0, "count": of.len(), "amount": sum(&of, "balance_base")}) }).collect();
    let promised: Vec<&Value> = late.iter().chain(&coming).filter(|r| r["promise"] == "open").collect();
    Ok(json!({"today": o.today, "currency": o.base, "can_edit": tx.who.can(Module::Finance, Access::Write), "ages": ages,
        "totals": {"to_send": all(&send, "total_base"), "late": all(&late, "balance_base"), "not_due": all(&coming, "balance_base"), "promised": sum(&promised, "balance_base")}, "send": send, "late": late, "not_due": coming}))
}
