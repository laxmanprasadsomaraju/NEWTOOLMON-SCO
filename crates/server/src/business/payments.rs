//! Payments and what they do to a document's balance and status.
use super::{documents::{Doc, load}, util::*};
use crate::{ctx::{Ctx, Tx}, crud, error::{Error, Result, field}};
use axum::{Json, extract::Path};
use keystead_core::money;
use rust_decimal::Decimal;
use serde_json::{Value, json};
use uuid::Uuid;

pub async fn create_h(ctx: Ctx, Path(doc): Path<Uuid>, Json(mut b): Json<Value>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    if let Some(o) = b.as_object_mut() { o.insert("document_id".into(), json!(doc)); }
    let p = crud::insert(&mut tx, crud::resource("payments")?, b).await?;
    let mut v = crud::fetch(&mut tx, crud::resource("documents")?, doc).await?; v["payment"] = p;
    tx.commit().await?; Ok(Json(v))
}

pub async fn before_write(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    if old.is_some() && changes(b, old, "document_id") { return field("document_id", "A payment can't move to another document"); }
    own(old)?;
    let Some(doc) = id(after(b, old, "document_id")) else { return field("document_id", "`document_id` is required") };
    open(&load(tx, doc).await?)?;
    if text(b, "method") == Some("credit") { return field("method", "Issue a credit note to settle an invoice with credit"); }
    if b.get("amount").and_then(dec).is_some_and(|a| money::round2(a).is_zero()) { return field("amount", "Enter an amount"); }
    if old.is_none() && !b.contains_key("date") { b.insert("date".into(), json!(org(tx).await?.today)); }
    Ok(())
}
fn own(old: Option<&Value>) -> Result<()> { if old.is_some_and(|o| !o["credit_note_id"].is_null()) { return Err(Error::Conflict("This payment comes from a credit note. Void the credit note instead.".into())); } Ok(()) }
fn open(d: &Doc) -> Result<()> {
    let ok = match d.kind.as_str() { "bill" => matches!(d.status.as_str(), "approved" | "received" | "partially_paid" | "paid" | "overdue"), _ if d.statutory() => matches!(d.status.as_str(), "sent" | "viewed" | "partially_paid" | "paid" | "overdue"), _ => return Err(Error::Conflict("Payments belong on invoices, credit notes and bills".into())) };
    if ok { Ok(()) } else { Err(Error::Conflict(format!("{} is {} and can't take payments", d.name(), d.status.replace('_', " ")))) }
}
pub async fn after_write(tx: &mut Tx, payment: Uuid) -> Result<()> {
    let doc: Uuid = sqlx::query_scalar("select document_id from payments where id = $1").bind(payment).fetch_one(&mut *tx.c).await?;
    open(&load(tx, doc).await?)?; // a restored payment skipped before_write
    settle(tx, doc).await
}
pub async fn before_delete(old: &Value) -> Result<()> { own(Some(old)) }
/// Undoes a payment that confirming a bank line made. Whoever may confirm may also take it back, without the right to delete.
pub async fn take_back(tx: &mut Tx, payment: Uuid) -> Result<()> {
    let old: Option<Value> = sqlx::query_scalar("update payments set deleted_at = now() where id = $1 and deleted_at is null returning to_jsonb(payments) - 'org_id'").bind(payment).fetch_optional(&mut *tx.c).await?; let Some(old) = old else { return Ok(()) };
    after_delete(tx, &old).await?; crate::events::emit(tx, crate::events::Ev { verb: "updated", object_type: "payment", object_id: payment, board_id: None, title: old["reference"].as_str(), data: json!({"changes": {"deleted_at": {"from": null, "to": "now"}}}) }).await?; Ok(())
}
pub async fn after_delete(tx: &mut Tx, old: &Value) -> Result<()> { super::banking::lines::let_go(tx, id(&old["id"]), None).await?; match id(&old["document_id"]) { Some(d) => settle(tx, d).await, None => Ok(()) } }

/// Recomputes what was paid, and with it the balance and status. The document stays locked, so concurrent payments queue here.
pub async fn settle(tx: &mut Tx, doc: Uuid) -> Result<()> {
    let d = load(tx, doc).await?;
    let paid: Decimal = sqlx::query_scalar("select coalesce(sum(amount), 0) from payments where document_id = $1 and deleted_at is null").bind(doc).fetch_one(&mut *tx.c).await?;
    if paid > d.total { return field("amount", format!("Only {} {} is outstanding", money::round2(d.total - d.paid_total), d.currency)); }
    if paid < Decimal::ZERO { return field("amount", "A refund can't exceed what was paid"); }
    let late = match d.due_date { Some(x) => x < org(tx).await?.today, None => false };
    let status = if paid == d.total { "paid" } else if d.kind != "credit_note" && late && (d.status == "overdue" || d.status == "paid" || paid.is_zero()) { "overdue" }
        else if !paid.is_zero() { "partially_paid" } else if matches!(d.status.as_str(), "paid" | "partially_paid" | "overdue") { if d.kind == "bill" { "received" } else { "sent" } } else { d.status.as_str() };
    let balance = d.total - paid;
    let base = money::to_base(balance * money::sign(&d.kind), d.fx_rate).unwrap_or(balance);
    system_update(tx, "documents", doc, json!({"paid_total": paid, "balance": balance, "balance_base": base, "status": status})).await
}

/// An issued credit note first settles what is still owed on its invoice; the rest is open to be refunded.
pub async fn apply_credit(tx: &mut Tx, note: Uuid) -> Result<()> {
    let n = load(tx, note).await?;
    let Some(src) = n.source_id else { return Ok(()) };
    let s = load(tx, src).await?;
    let amount = s.balance.min(n.total);
    if amount <= Decimal::ZERO || open(&s).is_err() { return Ok(()); }
    for (doc, reference) in [(src, &n.number), (note, &s.number)] {
        sqlx::query("insert into payments (document_id, date, amount, method, reference, credit_note_id) values ($1, $2, $3, 'credit', $4, $5)").bind(doc).bind(n.issue_date).bind(amount).bind(reference).bind(note).execute(&mut *tx.c).await?;
        settle(tx, doc).await?;
    }
    Ok(())
}
pub async fn unapply_credit(tx: &mut Tx, note: &Doc) -> Result<()> {
    sqlx::query("update payments set deleted_at = now() where credit_note_id = $1 and deleted_at is null").bind(note.id).execute(&mut *tx.c).await?;
    if let Some(src) = note.source_id { settle(tx, src).await?; }
    Ok(sqlx::query("update documents set paid_total = 0 where id = $1").bind(note.id).execute(&mut *tx.c).await.map(|_| ())?)
}

/// Marks unpaid documents past their due date. Returns how many changed.
pub async fn mark_overdue(tx: &mut Tx) -> Result<usize> {
    let ids: Vec<Uuid> = sqlx::query_scalar("select id from documents where deleted_at is null and due_date < org_today() and balance > 0
        and ((kind in ('invoice','prepayment_invoice') and status in ('sent','viewed','partially_paid')) or (kind = 'bill' and status in ('approved','received','partially_paid'))) for update skip locked").fetch_all(&mut *tx.c).await?;
    for id in &ids {
        system_update(tx, "documents", *id, json!({"status": "overdue"})).await?;
        let d = load(tx, *id).await?;
        if let Some(o) = d.owner_id { notify(tx, o, "document", &format!("{} is overdue", d.name()), Some(&format!("{} {} outstanding", d.balance, d.currency)), ("document", *id), &format!("/documents/{id}")).await?; }
    }
    Ok(ids.len())
}
