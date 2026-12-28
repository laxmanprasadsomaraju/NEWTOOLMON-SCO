//! A client's statement of account: what was invoiced and paid in a period, with the balance after each line, and what is still open.
use super::{papers::{self, Cell, Listing, Sheet, amount}, util::*};
use crate::{ctx::{App, Ctx, Tx}, error::{Result, field, not_found}, insight::export, platform::mail::{self, Mail, Purpose}};
use axum::{Json, Router, extract::{Path, Query}, response::Response, routing::{get, post}};
use chrono::{Datelike, NaiveDate};
use keystead_core::caps::{Access, Module};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/companies/{id}/statement", get(get_h)).route("/companies/{id}/statement/file", get(file_h)).route("/companies/{id}/statement/send", post(send_h)) }

#[derive(Debug, Clone, Default, Deserialize)] pub struct Period { #[serde(default)] pub from: Option<NaiveDate>, #[serde(default)] pub to: Option<NaiveDate>, #[serde(default, rename = "as")] pub kind: Option<String> }
/// This year up to today unless somebody says otherwise.
async fn days(tx: &mut Tx, p: &Period) -> Result<(NaiveDate, NaiveDate)> {
    let today = org(tx).await?.today; let to = p.to.unwrap_or(today); let from = p.from.unwrap_or_else(|| NaiveDate::from_ymd_opt(to.year(), 1, 1).unwrap_or(to)); if from > to { return field("to", "The end can't be before the start"); } Ok((from, to))
}
#[derive(Debug, Clone, sqlx::FromRow)] struct Row { on_: NaiveDate, kind: String, id: Uuid, number: Option<String>, title: Option<String>, currency: String, amount: Decimal, due_date: Option<NaiveDate>, reference: Option<String> }

/// `projects`: only these, for somebody at the client who sees part of the work.
pub async fn statement(tx: &mut Tx, company: Uuid, p: &Period, projects: Option<&[Uuid]>) -> Result<Value> {
    let (from, to) = days(tx, p).await?; let today = org(tx).await?.today;
    let who: Option<Value> = sqlx::query_scalar("select jsonb_build_object('id', id, 'name', name, 'email', nullif(email, ''), 'vat_number', vat_number) from companies where id = $1 and deleted_at is null").bind(company).fetch_optional(&mut *tx.c).await?; let Some(who) = who else { return Err(not_found("company")) };
    // What a credit note settled on an invoice is not money: the credit note itself is already on the statement.
    let rows: Vec<Row> = sqlx::query_as("with d as (select * from documents d where d.company_id = $1 and d.deleted_at is null and d.kind in ('invoice','prepayment_invoice','credit_note') and d.status not in ('draft','pending_approval','approved','void') and ($3::uuid[] is null or d.project_id = any($3)))
        select issue_date as on_, kind, id, number, title, currency, case when kind = 'credit_note' then -total else total end as amount, due_date, reference from d where issue_date <= $2
        union all select p.date, 'payment', d.id, d.number, null, d.currency, case when d.kind = 'credit_note' then p.amount else -p.amount end, null, p.reference from payments p join d on d.id = p.document_id where p.deleted_at is null and p.credit_note_id is null and p.date <= $2
        order by on_, kind desc, number limit 50000").bind(company).bind(to).bind(projects).fetch_all(&mut *tx.c).await?;
    let mut order: Vec<String> = vec![]; for r in &rows { if !order.contains(&r.currency) { order.push(r.currency.clone()); } }
    let accounts: Vec<Value> = order.iter().map(|cur| {
        let mine = rows.iter().filter(|r| r.currency == *cur); let mut bal: Decimal = mine.clone().filter(|r| r.on_ < from).map(|r| r.amount).sum(); let opening = bal; let (mut charged, mut paid) = (Decimal::ZERO, Decimal::ZERO);
        let lines: Vec<Value> = mine.filter(|r| r.on_ >= from).map(|r| { bal += r.amount; if r.kind == "payment" { paid -= r.amount; } else { charged += r.amount; } json!({"date": r.on_, "kind": r.kind, "document_id": r.id, "number": r.number, "title": r.title, "due_date": r.due_date, "reference": r.reference, "charge": (r.kind != "payment").then_some(r.amount), "payment": (r.kind == "payment").then_some(-r.amount), "balance": bal}) }).collect();
        json!({"currency": cur, "opening": opening, "invoiced": charged, "paid": paid, "closing": bal, "rows": lines})
    }).collect();
    let open: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', d.id, 'kind', d.kind, 'number', d.number, 'issue_date', d.issue_date, 'due_date', d.due_date, 'currency', d.currency, 'total', d.total, 'balance', case when d.kind = 'credit_note' then -d.balance else d.balance end, 'days_late', case when d.kind <> 'credit_note' then greatest($3 - d.due_date, 0) else 0 end) from documents d where d.company_id = $1 and d.deleted_at is null and d.kind in ('invoice','prepayment_invoice','credit_note') and d.status not in ('draft','pending_approval','approved','void') and d.balance <> 0 and ($2::uuid[] is null or d.project_id = any($2)) order by d.due_date nulls last, d.number limit 5000").bind(company).bind(projects).bind(today).fetch_all(&mut *tx.c).await?;
    Ok(json!({"company": who, "from": from, "to": to, "today": today, "accounts": accounts, "open": open}))
}
fn noun(k: &str) -> &'static str { match k { "invoice" => "Invoice", "prepayment_invoice" => "Prepayment invoice", "credit_note" => "Credit note", _ => "Payment" } }
pub async fn listing(tx: &mut Tx, v: &Value) -> Result<Listing> {
    let name = org(tx).await?.name; let s = |v: &Value| v.as_str().unwrap_or_default().to_string(); let day = |v: &Value| Cell::Day(date(v)); let client = s(&v["company"]["name"]); let mut sheets = vec![]; let many = v["accounts"].as_array().is_some_and(|a| a.len() > 1);
    for a in v["accounts"].as_array().into_iter().flatten() {
        let cur = s(&a["currency"]); let mut rows = vec![vec![day(&v["from"]), Cell::Text("Balance brought forward".into()), Cell::Text(String::new()), Cell::Day(None), Cell::Money(None), Cell::Money(None), Cell::Money(dec(&a["opening"]))]];
        for r in a["rows"].as_array().into_iter().flatten() { rows.push(vec![day(&r["date"]), Cell::Text(noun(r["kind"].as_str().unwrap_or_default()).into()), Cell::Text(s(&r["number"])), day(&r["due_date"]), Cell::Money(dec(&r["charge"])), Cell::Money(dec(&r["payment"])), Cell::Money(dec(&r["balance"]))]); }
        sheets.push(Sheet { title: if many { format!("Account in {cur}") } else { "Account".into() }, subtitle: format!("All amounts in {cur}"), columns: vec![("Date", false), ("What", false), ("Number", false), ("Due", false), ("Invoiced", true), ("Paid", true), ("Balance", true)], rows, foot: Some(vec![day(&v["to"]), Cell::Text("Balance".into()), Cell::Text(String::new()), Cell::Day(None), Cell::Money(dec(&a["invoiced"])), Cell::Money(dec(&a["paid"])), Cell::Money(dec(&a["closing"]))]), said: vec![] });
    }
    let open: Vec<Vec<Cell>> = v["open"].as_array().into_iter().flatten().map(|d| vec![Cell::Text(noun(d["kind"].as_str().unwrap_or_default()).into()), Cell::Text(s(&d["number"])), day(&d["issue_date"]), day(&d["due_date"]), Cell::Text(match d["days_late"].as_i64() { Some(n) if n > 0 => format!("{n} days late"), _ => String::new() }), Cell::Text(s(&d["currency"])), Cell::Money(dec(&d["balance"]))]).collect();
    if !open.is_empty() { sheets.push(Sheet { title: "Still open".into(), subtitle: format!("As of {}", Cell::Day(date(&v["today"])).text()), columns: vec![("What", false), ("Number", false), ("Date", false), ("Due", false), ("Late", false), ("Currency", false), ("Open", true)], rows: open, foot: None, said: vec![] }); }
    if sheets.is_empty() { sheets.push(Sheet { title: "Account".into(), columns: vec![("Date", false), ("What", false), ("Balance", true)], said: vec!["Nothing was invoiced or paid in this period.".into()], ..Default::default() }); }
    Ok(Listing { name: format!("Statement {client} {}", s(&v["to"])), title: "Statement of account".into(), subtitle: client, facts: vec![format!("{} to {}", Cell::Day(date(&v["from"])).text(), Cell::Day(date(&v["to"])).text())], footer: name, landscape: false, sheets })
}

async fn get_h(ctx: Ctx, Path(id): Path<Uuid>, Query(p): Query<Period>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; tx.who.need(Module::Finance, Access::Read)?; let mut v = statement(&mut tx, id, &p, None).await?; v["can_send"] = tx.who.can(Module::Finance, Access::Write).into(); Ok(Json(v)) }
async fn file_h(ctx: Ctx, Path(id): Path<Uuid>, Query(p): Query<Period>) -> Result<Response> { let mut tx = ctx.tx().await?; tx.who.need(Module::Finance, Access::Read)?; let v = statement(&mut tx, id, &p, None).await?; let l = listing(&mut tx, &v).await?; papers::answer(&ctx, papers::file(&mut tx, l, p.kind.as_deref().unwrap_or("pdf")).await?) }

#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Letter { /** The client's address when left out. */ #[serde(default)] email: Option<String>, #[serde(default)] from: Option<NaiveDate>, #[serde(default)] to: Option<NaiveDate>, #[serde(default)] subject: Option<String>, #[serde(default)] message: Option<String> }
async fn send_h(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Letter>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Finance, Access::Write)?; tx.who.act("send")?; let v = statement(&mut tx, id, &Period { from: b.from, to: b.to, kind: None }, None).await?;
    let given = |s: &Option<String>| s.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string); let Some(to) = given(&b.email).or_else(|| v["company"]["email"].as_str().map(str::to_string)) else { return field("email", "The client has no email address. Enter one.") }; if !crate::auth::valid_email(&to) { return field("email", "Enter a valid email address"); }
    if b.message.as_ref().is_some_and(|m| m.chars().count() > 5000) || b.subject.as_ref().is_some_and(|m| m.chars().count() > 200) { return field("message", "This is too long"); }
    let o = org(&mut tx).await?; let due: Vec<String> = v["accounts"].as_array().into_iter().flatten().filter_map(|a| Some(format!("{} {}", amount(dec(&a["closing"])?), a["currency"].as_str()?))).collect();
    let (from, until) = (Cell::Day(date(&v["from"])).text(), Cell::Day(date(&v["to"])).text());
    let subject = given(&b.subject).unwrap_or_else(|| format!("Statement of account from {}", o.name)); let body = given(&b.message).unwrap_or_else(|| format!("Please find your statement of account from {} for {from} to {until}.{}", o.name, if due.is_empty() { String::new() } else { format!("\n\nThe balance is {}.", due.join(" and ")) }));
    let l = listing(&mut tx, &v).await?; let f = papers::file(&mut tx, l, "pdf").await?; let file = export::keep(&mut tx, &f, ctx.user).await?;
    mail::queue(&mut tx, Mail { to: &to, subject: &subject, heading: &subject, body: &body, related: Some(("company", id)), purpose: Purpose::Transactional, files: &[file], ..Default::default() }).await?;
    crate::events::emit(&mut tx, crate::events::Ev { verb: "updated", object_type: "company", object_id: id, board_id: None, title: v["company"]["name"].as_str(), data: json!({"changes": {"statement_sent_to": {"from": null, "to": to}}}) }).await?; tx.commit().await?; Ok(Json(json!({"emailed_to": to})))
}
