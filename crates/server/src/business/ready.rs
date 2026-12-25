//! What can be invoiced now, project by project, what is in the way, and one step to the draft.
//! The figures are worked out by the same code that writes the invoice, so the draft comes to what was shown.
use super::{caps, billing::{self, Entry, Look, Rates, Spent}, fixed, util::*};
use crate::{ctx::{App, Ctx, Tx}, error::{Error, Result}};
use axum::{Json, Router, extract::Query, routing::get};
use chrono::NaiveDate;
use keystead_core::{caps::{Access, Module}, money};
use rust_decimal::{Decimal, prelude::ToPrimitive};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/invoices/ready", get(ready_h).post(draft_h)) }

#[derive(Default, Deserialize)] #[serde(default)] struct Q { /** Work up to this day; today when left out. */ to: Option<NaiveDate>, project_id: Option<Uuid> }
async fn ready_h(ctx: Ctx, Query(q): Query<Q>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; Ok(Json(ready(&mut tx, q.to, q.project_id).await?)) }

#[derive(Deserialize)] struct Draft { project_id: Uuid, to: Option<NaiveDate>, group_by: Option<String>, design_id: Option<Uuid>, over_cap: Option<caps::Over>, part_ids: Option<Vec<Uuid>> }
async fn draft_h(ctx: Ctx, Json(b): Json<Draft>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let to = b.to.unwrap_or(org(&mut tx).await?.today);
    let v = billing::from_work(&mut tx, &billing::Work { project_id: Some(b.project_id), to: Some(to), group_by: b.group_by, design_id: b.design_id, include_expenses: true, over_cap: b.over_cap, part_ids: b.part_ids, ready: true, ..Default::default() }).await?;
    tx.commit().await?; Ok(Json(v))
}

type Head = (Uuid, String, Option<String>, String, String, Option<Uuid>, Option<String>, Option<Uuid>, Option<String>, String);
/// Time that can't be billed yet: (project, person, name, why, minutes, first day).
type Open = (Uuid, Uuid, String, String, i64, NaiveDate);

/// People with rights to money see every project with its amounts. Somebody who only runs projects sees theirs, in hours.
pub async fn ready(tx: &mut Tx, to: Option<NaiveDate>, project: Option<Uuid>) -> Result<Value> {
    tx.who.need(Module::Projects, Access::Read)?;
    let money = tx.who.manages() || tx.who.can(Module::Finance, Access::Read); let o = org(tx).await?; let to = to.unwrap_or(o.today); let me = tx.who.user;
    let heads: Vec<Head> = sqlx::query_as("select p.id, p.name, p.number, p.billing, p.status, p.company_id, c.name, p.manager_id, u.name, coalesce(p.currency, $4) from projects p left join companies c on c.id = p.company_id left join users u on u.id = p.manager_id
        where p.deleted_at is null and p.billing <> 'non_billable' and ($1 or p.manager_id = $2) and ($3::uuid is null or p.id = $3) order by p.name, p.id").bind(money).bind(me).bind(project).bind(&o.base).fetch_all(&mut *tx.c).await?;
    let ids: Vec<Uuid> = heads.iter().map(|h| h.0).collect(); if ids.is_empty() && project.is_some() { return Err(Error::Forbidden("You can only see this for projects you run".into())); }
    if ids.is_empty() { return Ok(json!({"to": to, "currency": o.base, "money": money, "can_draft": false, "projects": [], "totals": totals(money, Decimal::ZERO, 0)})); }
    let look = Look { ids: &ids, from: None, to: Some(to), by: "person", approved: true, lock: false };
    let caps = caps::all(tx, &ids).await?; let hours = billing::hours(tx, &look).await?; let spent = billing::spent(tx, &look).await?;
    let open: Vec<Open> = sqlx::query_as("select e.project_id, e.user_id, u.name, case when e.running then 'running' when e.status = 'approved' then 'no_price' when s.status = 'submitted' then 'waiting' when s.status = 'rejected' then 'sent_back' else 'not_submitted' end as why, sum(e.minutes)::bigint, min(e.date)
        from time_entries e join users u on u.id = e.user_id left join lateral (select status from timesheets s where s.user_id = e.user_id and s.deleted_at is null and e.date between s.week_start and s.period_end order by s.status = 'submitted' desc limit 1) s on true
        where e.project_id = any($1) and e.date <= $2 and e.billable and e.deleted_at is null and e.document_line_id is null and (e.running or e.minutes > 0) and (e.running or e.status = 'confirmed' or e.status = 'approved' and e.bill_rate <= 0) group by 1, 2, 3, 4 order by 3, 6").bind(&ids).bind(to).fetch_all(&mut *tx.c).await?;
    let waiting: Vec<(Uuid, String, i64, Decimal)> = sqlx::query_as("select project_id, status, count(*), sum(round(amount_base * (100 + markup_pct) / 100, 2)) from expenses where project_id = any($1) and date <= $2 and billable and status in ('draft','submitted') and document_line_id is null and deleted_at is null group by 1, 2 order by 2 desc").bind(&ids).bind(to).fetch_all(&mut *tx.c).await?;
    let drafts: Vec<(Uuid, Value)> = if money { sqlx::query_as("select project_id, jsonb_build_object('id', id, 'number', number, 'title', title, 'kind', kind, 'status', status, 'subtotal', subtotal, 'currency', currency) from documents where project_id = any($1) and kind in ('invoice','prepayment_invoice') and status in ('draft','pending_approval','approved') and deleted_at is null order by created_at").bind(&ids).fetch_all(&mut *tx.c).await? } else { vec![] };

    let can = tx.who.can(Module::Finance, Access::Write); let (mut out, mut sum, mut minutes) = (vec![], Decimal::ZERO, 0);
    for (id, name, number, billing, status, company, client, manager, manager_name, currency) in heads {
        let mut blocked: Vec<Value> = vec![]; let mut stop: Option<String> = None;
        let mut mine: Vec<Entry> = hours.iter().filter(|e| e.project_id == id && billing == "time_materials").cloned().collect(); let mut costs: Vec<Spent> = spent.iter().filter(|e| e.project_id == id).cloned().collect();
        let mut price = if billing == "fixed" { fixed::of(tx, id).await? } else { Default::default() };
        let rate = fx(tx, Some(&currency), o.today).await?;
        if company.is_none() { stop = Some("Choose a client for this project first".into()); blocked.push(json!({"reason": "no_client", "text": "The project has no client to invoice", "url": format!("/projects/{id}")})); }
        if rate.is_none() { stop = stop.or(Some(format!("Add an exchange rate for {currency} first"))); blocked.push(json!({"reason": "no_rate", "text": format!("There is no exchange rate for {currency}"), "url": "/products?tab=fx"})); }
        if billing == "retainer" && !costs.is_empty() { stop = stop.or(Some("Its retainer invoices this project".into())); blocked.push(json!({"reason": "retainer", "text": "A retainer covers this project and invoices only what goes over it. Put these expenses on an invoice yourself.", "count": costs.len()})); }
        if billing == "time_materials" { for (why, text) in [("not_submitted", "Logged, but not handed in yet"), ("waiting", "Handed in, waiting for approval"), ("sent_back", "Sent back to be changed"), ("running", "A timer is still running"), ("no_price", "Approved, but no hourly rate is set")] {
            let who: Vec<&Open> = open.iter().filter(|x| x.0 == id && x.3 == why).collect(); if who.is_empty() { continue; }
            let first = who.iter().map(|w| w.5).min(); let url = match why { "no_price" => "/products?tab=rates".into(), _ => format!("/time?tab=approvals&start={}", first.unwrap_or(to)) };
            blocked.push(json!({"reason": why, "text": text, "minutes": who.iter().map(|w| w.4).sum::<i64>(), "since": first, "people": who.iter().map(|w| json!({"user_id": w.1, "name": w.2, "minutes": w.4, "since": w.5})).collect::<Vec<_>>(), "url": url}));
        } }
        if billing != "retainer" { for (_, s, n, amount) in waiting.iter().filter(|w| w.0 == id) { let mut b = json!({"reason": if s == "submitted" { "expense_waiting" } else { "expense_draft" }, "text": if s == "submitted" { "Expenses waiting for approval" } else { "Expenses not submitted yet" }, "count": n, "url": "/expenses"}); if money { b["amount"] = json!(amount); b["currency"] = json!(o.base); } blocked.push(b); } }
        for p in price.later.iter().filter(|p| p.part_id.is_some()) { let mut b = json!({"reason": "part_open", "text": format!("{} can be invoiced {}", p.name, p.when.as_deref().unwrap_or_default()), "part_id": p.part_id, "url": format!("/projects/{id}?tab=budget")}); if money { b["amount"] = json!(p.amount); b["currency"] = json!(currency); } blocked.push(b); }
        price.later.retain(|p| p.part_id.is_none());
        if money { for p in &price.later { blocked.push(json!({"reason": if p.phase_id.is_some() { "phase_open" } else { "project_open" }, "text": if p.phase_id.is_some() { format!("{} isn’t completed yet", p.name) } else { format!("{} can be invoiced when the project is completed", p.name) }, "phase_id": p.phase_id, "amount": p.amount, "currency": currency, "url": format!("/projects/{id}")})); } }
        else { for p in price.later.iter().filter(|p| p.phase_id.is_some()) { blocked.push(json!({"reason": "phase_open", "text": format!("{} isn’t completed yet", p.name), "phase_id": p.phase_id, "url": format!("/projects/{id}")})); } }
        if billing == "fixed" && price.agreed.is_none() && price.ready.is_empty() && price.later.is_empty() && price.plan.iter().all(|s| s.worth.is_none()) { blocked.push(json!({"reason": "no_agreed_price", "text": "No price is set for this project or its phases", "url": format!("/projects/{id}")})); }

        let otherwise = rate.unwrap_or(Decimal::ONE); let rates = Rates::of(tx, &currency, otherwise, mine.iter().map(|e| e.first).chain(costs.iter().map(|e| e.date))).await?;
        let worth = caps::worth;
        // The project's own currency is the one its maximum is in.
        let cap = caps.get(&id); let split = cap.is_some_and(|c| !c.phases.is_empty()); let same = caps::There::of(tx, &currency, otherwise, &currency).await?; let mut off = Decimal::ZERO;
        let both = |h: &[Entry], s: &[Spent]| billing::hour_lines(h.iter(), &rates, split).iter().map(|l| worth(&l.0)).sum::<Decimal>() + s.iter().map(|e| worth(&billing::spent_line(e, &rates))).sum::<Decimal>();
        if let Some(c) = cap && c.usual() == caps::Over::Stop { let all = both(&mine, &costs); caps::trim(c, &mut mine, &mut costs, &rates, &same); off = all - both(&mine, &costs); if off > Decimal::ZERO && mine.is_empty() && costs.is_empty() { stop = stop.or(Some("The agreed maximum is used up".into())); } }
        let lines = billing::hour_lines(mine.iter(), &rates, split);
        let people: Vec<Value> = lines.iter().fold(BTreeMap::<String, (Decimal, Decimal)>::new(), |mut m, (n, _)| { let e = m.entry(n.name.clone()).or_default(); e.0 += n.quantity; e.1 += worth(n); m }).into_iter().map(|(name, (h, a))| { let mut v = json!({"name": name, "minutes": (h * Decimal::from(60)).round().to_i64()}); if money { v["amount"] = json!(a); } v }).collect();
        let (of_hours, of_costs, of_parts) = (lines.iter().map(|l| worth(&l.0)).sum::<Decimal>(), costs.iter().map(|e| worth(&billing::spent_line(e, &rates))).sum::<Decimal>(), price.ready.iter().map(|p| p.amount).sum::<Decimal>());
        let mut charged = Decimal::ZERO;
        if let Some(c) = cap && c.usual() == caps::Over::Deduct { let costs: Vec<_> = costs.iter().filter(|_| c.cap.cap_expenses).map(|e| billing::spent_line(e, &rates)).collect(); charged = -caps::taken_off(c, &lines.iter().map(|l| &l.0).chain(&costs).collect::<Vec<_>>(), &same).iter().map(worth).sum::<Decimal>(); off = charged; }
        if let Some(c) = cap && off > Decimal::ZERO { let mut b = json!({"reason": "over_cap", "then": c.cap.cap_then, "text": match c.cap.cap_then.as_str() { "not_billable" => "Past the agreed maximum, so it isn’t charged", "approval" => "Past the agreed maximum. Billing it needs an approval.", _ => "Past the agreed maximum" }, "url": format!("/projects/{id}?tab=budget")}); if money { b["amount"] = json!(off); b["currency"] = json!(currency); b["left"] = json!(c.room()); } blocked.push(b); }
        let amount = of_hours + of_costs + of_parts - charged; let worked: i64 = mine.iter().map(|e| i64::from(e.minutes)).sum(); let any = !mine.is_empty() || !costs.is_empty() || !price.ready.is_empty();
        let mine_drafts: Vec<&Value> = drafts.iter().filter(|d| d.0 == id).map(|d| &d.1).collect();
        // A client or rate is only worth asking for when there is something to bill.
        if !any && blocked.iter().all(|b| matches!(b["reason"].as_str(), Some("no_client" | "no_rate" | "no_agreed_price"))) && mine_drafts.is_empty() && project.is_none() { continue; }
        if stop.is_none() && any { sum += money::to_base(amount, otherwise).unwrap_or(amount); minutes += worked; }
        let mut row = json!({"project_id": id, "name": name, "number": number, "billing": billing, "status": status, "company_id": company, "company_name": client, "manager_id": manager, "manager_name": manager_name, "currency": currency,
            "ready": {"any": any, "minutes": worked, "people": people, "expenses": costs.len(), "parts": price.ready.iter().map(|p| if money { json!({"phase_id": p.phase_id, "part_id": p.part_id, "name": p.name, "amount": p.amount}) } else { json!({"phase_id": p.phase_id, "part_id": p.part_id, "name": p.name}) }).collect::<Vec<_>>(), "from": mine.iter().map(|e| e.first).chain(costs.iter().map(|e| e.date)).min(), "to": mine.iter().map(|e| e.first).chain(costs.iter().map(|e| e.date)).max()},
            "blocked": blocked, "drafts": mine_drafts, "can_draft": can && any && stop.is_none(), "why_not": stop.or((!any).then(|| "Nothing is ready yet".to_string()))});
        if money { let r = &mut row["ready"]; r["hours_amount"] = json!(of_hours); r["expenses_amount"] = json!(of_costs); r["parts_amount"] = json!(of_parts); r["amount"] = json!(amount); r["amount_base"] = json!(money::to_base(amount, otherwise)); row["agreed"] = json!(price.agreed); row["invoiced"] = if billing == "fixed" { json!(price.invoiced) } else { Value::Null }; }
        out.push(row);
    }
    // The largest first; what can't be billed yet comes after.
    out.sort_by_key(|r| (std::cmp::Reverse(r["can_draft"] == true || r["ready"]["any"] == true), std::cmp::Reverse(dec(&r["ready"]["amount_base"]).unwrap_or_default()), std::cmp::Reverse(r["ready"]["minutes"].as_i64())));
    Ok(json!({"to": to, "currency": o.base, "money": money, "can_draft": can, "projects": out, "totals": totals(money, sum, minutes)}))
}
fn totals(money: bool, sum: Decimal, minutes: i64) -> Value { if money { json!({"amount": sum, "minutes": minutes}) } else { json!({"minutes": minutes}) } }
