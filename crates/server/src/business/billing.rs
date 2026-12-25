//! Invoicing tracked time and expenses.
use super::{convert::{New, id_of, insert_line}, documents::load, lines, util::*};
use crate::{ctx::{App, Ctx, Tx}, crud, error::{Error, Result, field}};
use axum::{Json, Router, routing::post};
use chrono::NaiveDate;
use keystead_core::{caps::{Access, Module}, money};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/invoices/from-work", post(from_work_h)) }

#[derive(Deserialize)]
pub struct Work { /** One project, or several of the same client. */ #[serde(default)] project_id: Option<Uuid>, #[serde(default)] project_ids: Vec<Uuid>, #[serde(default)] design_id: Option<Uuid>, from: Option<NaiveDate>, to: Option<NaiveDate>, #[serde(default)] group_by: Option<String>, #[serde(default)] include_expenses: bool }
async fn from_work_h(ctx: Ctx, Json(b): Json<Work>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let v = from_work(&mut tx, &b).await?; tx.commit().await?; Ok(Json(v)) }

#[derive(sqlx::FromRow)]
struct Entry { id: Uuid, minutes: i32, bill_rate: Decimal, cost_rate: Decimal, group_key: Option<Uuid>, group_name: Option<String>, job_role_id: Option<Uuid>, first: NaiveDate, project_id: Uuid, by: Option<String> }

/// Drafts an invoice for a project's unbilled billable work. The work is claimed at once, so it can't end up on two invoices.
pub async fn from_work(tx: &mut Tx, b: &Work) -> Result<Value> {
    tx.who.need(Module::Finance, Access::Write)?;
    // Generic conditions; `e` is the time entry. Group names are looked up after the rows are locked.
    let (key, name, note) = match b.group_by.as_deref().unwrap_or("person") {
        "person" => ("e.user_id", "(select name from users where id = e.user_id)", ""), "work_type" => ("e.work_type_id", "(select name from work_types where id = e.work_type_id)", ""),
        "item" => ("e.item_id", "(select name from items where id = e.item_id)", ""), "none" => ("null::uuid", "null::text", ""),
        "entry" => ("e.id", "coalesce(nullif(btrim(e.note), ''), (select name from items where id = e.item_id), (select name from work_types where id = e.work_type_id))", "(select name from users where id = e.user_id)"), _ => return field("group_by", "Group by person, work_type, item, entry or none"),
    };
    let mut ids = b.project_ids.clone(); ids.extend(b.project_id); let mut seen = std::collections::BTreeSet::new(); ids.retain(|p| seen.insert(*p));
    if ids.is_empty() || ids.len() > 50 { return field("project_id", "Choose a project, or up to 50 of one client"); }
    let projects: Vec<(Uuid, String, Option<Uuid>, String)> = sqlx::query_as("select id, name, company_id, billing from projects where id = any($1) and deleted_at is null order by name, id").bind(&ids).fetch_all(&mut *tx.c).await?;
    if projects.len() != ids.len() { return field("project_id", "Choose a project"); }
    if let Some(p) = projects.iter().find(|p| p.2.is_none()) { return field("project_id", if projects.len() == 1 { "This project has no client to invoice".into() } else { format!("{} has no client to invoice", p.1) }); }
    if projects.iter().any(|p| p.2 != projects[0].2) { return field("project_ids", "These projects belong to different clients. Make one invoice for each client."); }
    if let Some(p) = projects.iter().find(|p| p.3 == "retainer") { return Err(Error::Conflict(if projects.len() == 1 { "This project is covered by a retainer, which invoices its own overage".into() } else { format!("{} is covered by a retainer, which invoices its own overage", p.1) })); }
    if b.from.zip(b.to).is_some_and(|(f, t)| t < f) { return field("to", "The end can't be before the start"); }

    let by = if note.is_empty() { "null::text" } else { note };
    let entries: Vec<Entry> = sqlx::query_as(&format!("select e.id, e.minutes, e.bill_rate, e.cost_rate, {key} as group_key, {name} as group_name, (select job_role_id from people_profiles p where p.user_id = e.user_id and p.deleted_at is null) as job_role_id, e.date as first, e.project_id, {by} as by
        from time_entries e where e.project_id = any($1) and ($2::date is null or e.date >= $2) and ($3::date is null or e.date <= $3) and e.billable and not e.running and e.minutes > 0 and e.status in ('confirmed','approved') and e.document_line_id is null and e.deleted_at is null order by e.date, e.id for update of e"))
        .bind(&ids).bind(b.from).bind(b.to).fetch_all(&mut *tx.c).await?;
    type Expense = (Uuid, String, Decimal, Decimal, Option<Uuid>, NaiveDate, Uuid);
    let expenses: Vec<Expense> = if b.include_expenses { sqlx::query_as("select id, name, amount_base, markup_pct, ledger_account_id, date, project_id from expenses where project_id = any($1) and ($2::date is null or date >= $2) and ($3::date is null or date <= $3) and billable and status in ('approved','reimbursed') and document_line_id is null and deleted_at is null order by date, id for update").bind(&ids).bind(b.from).bind(b.to).fetch_all(&mut *tx.c).await? } else { vec![] };
    if entries.is_empty() && expenses.is_empty() { return Err(Error::Conflict("There is no unbilled work in this period".into())); }

    let made = crud::insert(tx, crud::resource("documents")?, json!({"kind": "invoice", "company_id": projects[0].2, "project_id": (projects.len() == 1).then_some(projects[0].0), "title": projects.iter().map(|p| p.1.as_str()).collect::<Vec<_>>().join(", ").chars().take(200).collect::<String>(), "design_id": b.design_id})).await?;
    let made = id_of(&made)?;
    let d = load(tx, made).await?;
    if fx(tx, Some(&d.currency), d.issue_date).await?.is_none() { return no_rate("currency", &d.currency); }
    // Work and expenses were valued on their own day; going back at that day's rate gives the price that was agreed.
    let mut days: BTreeMap<NaiveDate, Decimal> = BTreeMap::new();
    for day in entries.iter().map(|e| e.first).chain(expenses.iter().map(|e| e.5)) { if let std::collections::btree_map::Entry::Vacant(e) = days.entry(day) { e.insert(fx(tx, Some(&d.currency), day).await?.unwrap_or(d.fx_rate)); } }
    let there = |base: Decimal, day: NaiveDate| money::round2(base / days.get(&day).copied().unwrap_or(d.fx_rate));
    let tax: Decimal = sqlx::query_scalar("select rate from taxes where is_default and deleted_at is null order by created_at limit 1").fetch_optional(&mut *tx.c).await?.unwrap_or_default();

    // One line per group and rate, so quantity × price is exactly the work done.
    // Several projects each get a heading of their own.
    type Key = (Option<NaiveDate>, Option<String>, Option<Uuid>, Decimal);
    let many = projects.len() > 1; let mut position = 0;
    for (pid, project, ..) in &projects {
    let section = many.then(|| project.clone());
    let mut groups: BTreeMap<Key, Vec<&Entry>> = BTreeMap::new();
    for e in entries.iter().filter(|e| e.project_id == *pid) { groups.entry((e.by.is_some().then_some(e.first), e.group_name.clone(), e.group_key, there(e.bill_rate, e.first))).or_default().push(e); }
    for ((_, name, _, rate), es) in groups {
        let minutes: Decimal = es.iter().map(|e| Decimal::from(e.minutes)).sum();
        let hours = (minutes / Decimal::from(60)).round_dp(8);
        let cost: Decimal = es.iter().map(|e| Decimal::from(e.minutes) * e.cost_rate).sum::<Decimal>() / minutes;
        let (from, to) = (es.iter().map(|e| e.first).min(), es.iter().map(|e| e.first).max());
        let same_role = es.iter().all(|e| e.job_role_id == es[0].job_role_id);
        position += 1;
        let line = insert_line(tx, made, position, &New { name: name.unwrap_or_else(|| "Time worked".into()), description: from.zip(to).map(|(f, t)| if f == t { f.to_string() } else { format!("{f} to {t}") }).map(|d| match &es[0].by { Some(who) => format!("{d} · {who}"), None => d }), section: section.clone(), quantity: hours, unit: "h".into(), unit_price: rate, unit_cost: (cost / d.fx_rate).round_dp(4), tax_rate: tax, hours: money::round2(hours), job_role_id: es[0].job_role_id.filter(|_| same_role), ..Default::default() }).await?;
        sqlx::query("update time_entries set document_line_id = $2, status = 'invoiced' where id = any($1)").bind(es.iter().map(|e| e.id).collect::<Vec<_>>()).bind(line).execute(&mut *tx.c).await?;
    }
    for (id, name, amount, markup, account, date, _) in expenses.iter().filter(|e| e.6 == *pid).cloned() {
        position += 1;
        let price = money::pct_of(amount, Decimal::ONE_HUNDRED + markup).unwrap_or(amount);
        let line = insert_line(tx, made, position, &New { name, description: Some(date.to_string()), section: section.clone(), quantity: Decimal::ONE, unit: "pc".into(), unit_price: there(price, date), unit_cost: there(amount, date), tax_rate: tax, ledger_account_id: account, ..Default::default() }).await?;
        sqlx::query("update expenses set document_line_id = $2 where id = $1").bind(id).bind(line).execute(&mut *tx.c).await?;
    }
    }
    lines::recalc(tx, made, true).await?;
    crud::fetch(tx, crud::resource("documents")?, made).await
}
