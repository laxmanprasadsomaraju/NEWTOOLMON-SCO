//! Quotes, orders, invoices, purchase orders and bills: numbering, defaults and the status state machine.
//!
//! The rules live in the CRUD hooks, and the action endpoints (see `actions`) are ordinary updates of
//! `status`, so there is exactly one way for a document to change state.
use super::{lines, payments, util::*};
use crate::{ctx::Tx, error::{Error, Result, field, not_found}};
use chrono::{Datelike, Days, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde_json::{Value, json};
use uuid::Uuid;

pub use super::actions::{mark_viewed, public_decision};

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Doc {
    pub id: Uuid, pub kind: String, pub number: Option<String>, pub title: Option<String>, pub status: String,
    pub company_id: Option<Uuid>, pub contact_id: Option<Uuid>, pub project_id: Option<Uuid>, pub deal_id: Option<Uuid>, pub source_id: Option<Uuid>,
    pub issue_date: NaiveDate, pub due_date: Option<NaiveDate>, pub currency: String, pub fx_rate: Decimal, pub discount_pct: Decimal,
    pub subtotal: Decimal, pub total: Decimal, pub paid_total: Decimal, pub balance: Decimal, pub hours_total: Decimal, pub owner_id: Option<Uuid>, pub created_by: Option<Uuid>, pub cost_total: Decimal, pub allow_over: bool, pub client_order_id: Option<Uuid>,
}
impl Doc {
    pub fn name(&self) -> String { self.number.clone().or_else(|| self.title.clone()).unwrap_or_else(|| format!("draft {}", noun(&self.kind))) }
    pub fn statutory(&self) -> bool { statutory(&self.kind) }
}
/// Kinds whose numbers must be gap-free and whose content is final once issued.
pub const KINDS: &[&str] = &["quote", "order", "contract", "invoice", "prepayment_invoice", "credit_note", "purchase_order", "bill"];
pub fn statutory(kind: &str) -> bool { matches!(kind, "invoice" | "prepayment_invoice" | "credit_note") }
pub fn noun(kind: &str) -> String { kind.replace('_', " ") }
fn prefix(kind: &str) -> &'static str { match kind { "quote" => "Q", "order" => "SO", "contract" => "CON", "invoice" => "INV", "prepayment_invoice" => "PRE", "credit_note" => "CN", "purchase_order" => "PO", _ => "BILL" } }

/// Locks the document until the transaction ends. Everything that touches lines, payments or status goes through here first.
pub async fn load(tx: &mut Tx, id: Uuid) -> Result<Doc> {
    sqlx::query_as("select * from documents where id = $1 and deleted_at is null for update").bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("document"))
}
/// Reads it without holding anyone up.
pub async fn peek(tx: &mut Tx, id: Uuid) -> Result<Doc> { sqlx::query_as("select * from documents where id = $1 and deleted_at is null").bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("document")) }
pub fn need_draft(d: &Doc) -> Result<()> {
    if d.status == "draft" { return Ok(()); }
    Err(Error::Conflict(if d.statutory() && !matches!(d.status.as_str(), "pending_approval" | "approved") { format!("{} has been issued and can't be edited. Void it or create a credit note.", d.name()) } else { format!("{} is {}. Move it back to draft to edit it.", d.name(), noun(&d.status)) }))
}

/// Moves people may make. `partially_paid`, `paid` and `overdue` follow from payments and dates, `viewed` from the client opening it.
pub fn allowed(kind: &str, from: &str, to: &str) -> bool {
    let offer = matches!(kind, "quote" | "order" | "contract" | "purchase_order");
    match (from, to) {
        ("draft", "pending_approval" | "approved") | ("pending_approval", "approved" | "draft") | ("approved", "draft" | "pending_approval") => true,
        ("draft" | "approved", "sent") => kind != "bill",
        ("draft" | "approved", "received") | ("received", "draft") => kind == "bill",
        ("approved" | "sent" | "viewed" | "declined", "accepted") | ("sent" | "viewed", "declined") | ("sent" | "viewed" | "declined", "draft") => offer,
        ("sent" | "viewed" | "accepted", "received") => kind == "purchase_order",
        ("accepted" | "received", "closed") => offer,
        // A draft that already took a statutory number can't be deleted, only voided.
        ("draft", "void") => statutory(kind),
        ("approved" | "sent" | "viewed" | "accepted" | "declined" | "received" | "overdue", "void") => true,
        // Its own credit is what settled it; refunds that were really paid out still block this in `transition`.
        ("partially_paid" | "paid", "void") => kind == "credit_note",
        _ => false,
    }
}

pub async fn before_write(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    currency(b, "currency")?; range(b, "discount_pct", 0, 100)?;
    if b.get("fx_rate").and_then(dec).is_some_and(|d| d <= Decimal::ZERO) { return field("fx_rate", "The exchange rate must be above zero"); }
    match old { None => create(tx, b).await?, Some(o) => change(tx, b, o).await? }
    super::orders::on_document(tx, b, old).await
}

type Parent = Option<(Option<Uuid>, Option<Uuid>, Option<String>)>;
async fn create(tx: &mut Tx, b: &mut Body) -> Result<()> {
    let kind = text(b, "kind").unwrap_or_default().to_string();
    if text(b, "status").is_some_and(|s| s != "draft") { return field("status", "New documents start as drafts"); }
    if statutory(&kind) && b.contains_key("number") && tx.who.source != "import" { return field("number", "Numbers are assigned when the document is issued"); }
    let project: Parent = match b.get("project_id").and_then(id) { Some(p) => sqlx::query_as("select company_id, contact_id, currency from projects where id = $1").bind(p).fetch_optional(&mut *tx.c).await?, None => None };
    let deal: Parent = match b.get("deal_id").and_then(id) { Some(d) => sqlx::query_as("select company_id, contact_id, currency from deals where id = $1").bind(d).fetch_optional(&mut *tx.c).await?, None => None };
    if !b.contains_key("company_id") && !matches!(kind.as_str(), "purchase_order" | "bill") && let Some((Some(c), contact, _)) = project.as_ref().filter(|p| p.0.is_some()).or(deal.as_ref()) {
        b.insert("company_id".into(), json!(c));
        if !b.contains_key("contact_id") && let Some(x) = contact { b.insert("contact_id".into(), json!(x)); }
    }
    let o = org(tx).await?;
    if !b.contains_key("currency") {
        let company: Option<String> = match b.get("company_id").and_then(id) { Some(c) => sqlx::query_scalar("select currency from companies where id = $1").bind(c).fetch_optional(&mut *tx.c).await?.flatten(), None => None };
        b.insert("currency".into(), project.and_then(|p| p.2).or(deal.and_then(|d| d.2)).or(company).filter(|c| !c.is_empty()).unwrap_or(o.base).into());
    }
    if !b.contains_key("issue_date") { b.insert("issue_date".into(), json!(o.today)); }
    rate(tx, b, None).await?; due(tx, b, None, &kind).await?;
    in_order(b, None, "issue_date", "due_date")?;
    if !statutory(&kind) && text(b, "number").is_none_or(|n| n.trim().is_empty()) {
        let year = date(&b["issue_date"]).map_or(o.today.year(), |d| d.year());
        b.insert("number".into(), next_number(tx, "documents", Some(&kind), prefix(&kind), year).await?.into());
    }
    if kind == "bill" { once(tx, b, None).await?; }
    Ok(())
}
/// A bill carries its supplier's number, so two suppliers may use the same one, and the same supplier's twice is the same bill.
async fn once(tx: &mut Tx, b: &Body, old: Option<&Value>) -> Result<()> {
    let (Some(c), Some(n)) = (id(after(b, old, "company_id")), after(b, old, "number").as_str()) else { return Ok(()) }; let me = old.and_then(|o| id(&o["id"]));
    let there: bool = sqlx::query_scalar("select exists (select 1 from documents where kind = 'bill' and company_id = $1 and lower(btrim(number)) = lower(btrim($2)) and id is distinct from $3 and status <> 'void' and deleted_at is null)").bind(c).bind(n).bind(me).fetch_one(&mut *tx.c).await?;
    if there { return field("number", format!("Bill {} of this supplier is here already", n.trim())); } Ok(())
}

/// Keeps `fx_rate` on the published rate for the issue date unless someone typed their own.
async fn rate(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    let (cur, on) = (after(b, old, "currency").as_str().unwrap_or_default().to_string(), date(after(b, old, "issue_date")));
    let typed = changes(b, old, "fx_rate");
    if cur == org(tx).await?.base { b.insert("fx_rate".into(), 1.into()); b.insert("fx_manual".into(), false.into()); return Ok(()); }
    if typed { b.insert("fx_manual".into(), true.into()); } else if changes(b, old, "currency") { b.insert("fx_manual".into(), false.into()); }
    if after(b, old, "fx_manual") != &Value::Bool(true) && let Some(on) = on { b.insert("fx_rate".into(), json!(fx(tx, Some(&cur), on).await?.unwrap_or(Decimal::ONE).to_string())); }
    Ok(())
}
async fn terms(tx: &mut Tx, company: Option<Uuid>, issued: Option<NaiveDate>) -> Result<Option<NaiveDate>> {
    let (Some(c), Some(i)) = (company, issued) else { return Ok(None) };
    let days: Option<i32> = sqlx::query_scalar("select payment_terms_days from companies where id = $1").bind(c).fetch_optional(&mut *tx.c).await?;
    Ok(days.and_then(|d| i.checked_add_days(Days::new(d.max(0) as u64))))
}
/// Payment terms set the due date unless someone chose one.
async fn due(tx: &mut Tx, b: &mut Body, old: Option<&Value>, kind: &str) -> Result<()> {
    if !matches!(kind, "invoice" | "prepayment_invoice" | "bill") || b.get("due_date").is_some_and(|d| !d.is_null() && old.is_none()) || changes(b, old, "due_date") { return Ok(()); }
    if let Some(o) = old {
        let had = date(&o["due_date"]);
        if had.is_some() && had != terms(tx, id(&o["company_id"]), date(&o["issue_date"])).await? { return Ok(()); }
    }
    let new = terms(tx, id(after(b, old, "company_id")), date(after(b, old, "issue_date"))).await?;
    if new.is_some() { b.insert("due_date".into(), json!(new)); }
    Ok(())
}

async fn change(tx: &mut Tx, b: &mut Body, old: &Value) -> Result<()> {
    let d = load(tx, id(&old["id"]).ok_or(Error::Unauthorized)?).await?;
    if changes(b, Some(old), "kind") { return field("kind", "A document can't change kind. Convert it instead."); }
    let edits: Vec<String> = b.keys().filter(|k| changes(b, Some(old), k)).cloned().collect();
    if edits.iter().any(|k| !matches!(k.as_str(), "status" | "owner_id" | "deal_id" | "due_date" | "promised_on" | "allow_over" | "custom")) { need_draft(&d)?; }
    if edits.iter().any(|k| k == "number") {
        if d.statutory() && tx.who.source != "import" { return field("number", "Numbers are assigned when the document is issued"); }
        if text(b, "number").is_none_or(|n| n.trim().is_empty()) { return field("number", "Enter a number"); }
    }
    if d.kind == "bill" && edits.iter().any(|k| matches!(k.as_str(), "number" | "company_id")) { once(tx, b, Some(old)).await?; }
    if d.statutory() && d.source_id.is_some() && edits.iter().any(|k| matches!(k.as_str(), "currency" | "company_id")) { return Err(Error::Conflict(format!("{} was created from another document, so its client and currency are fixed", d.name()))); }
    if d.status == "draft" { rate(tx, b, Some(old)).await?; due(tx, b, Some(old), &d.kind).await?; }
    in_order(b, Some(old), "issue_date", "due_date")?;
    if edits.iter().any(|k| k == "status") { let to = text(b, "status").unwrap_or_default().to_string(); transition(tx, &d, &to, b, old).await?; }
    Ok(())
}

/// Name of a live document that builds on this one, if any.
async fn derived(tx: &mut Tx, id: Uuid) -> Result<Option<String>> {
    Ok(sqlx::query_scalar("select coalesce(number, 'a draft ' || replace(kind, '_', ' ')) from documents where source_id = $1 and deleted_at is null and status <> 'void'
        union all select coalesce(d.number, 'a draft invoice') from document_lines l join document_lines p on p.id = l.source_line_id join documents d on d.id = l.document_id where p.document_id = $1 and l.deleted_at is null and d.deleted_at is null and d.status <> 'void' limit 1").bind(id).fetch_optional(&mut *tx.c).await?)
}

async fn transition(tx: &mut Tx, d: &Doc, to: &str, b: &mut Body, old: &Value) -> Result<()> {
    if matches!(to, "partially_paid" | "paid" | "overdue") { return Err(Error::Conflict(format!("`{to}` follows from payments and due dates. Record a payment instead."))); }
    let viewed = to == "viewed" && d.status == "sent" && tx.who.system;
    if !viewed && !allowed(&d.kind, &d.status, to) { return Err(Error::Conflict(format!("A {} {} can't become {}", noun(&d.status), noun(&d.kind), noun(to)))); }
    match to {
        "approved" => {
            if d.status == "pending_approval" {
                if !super::approval::settled(tx, d.id).await? { return Err(Error::Conflict("This document is still waiting for its approvers".into())); }
            } else if !tx.who.manages() { return Err(Error::Forbidden("Only managers can approve. Request approval instead.".into())); }
            ready(tx, d, b, old).await?;
            b.insert("approved_by".into(), json!(tx.who.user));
        }
        "pending_approval" if d.status == "approved" && super::approval::open_reasons(tx, d).await?.is_empty() => return Err(Error::Conflict(format!("{} is already approved", d.name()))),
        "pending_approval" | "received" => ready(tx, d, b, old).await?,
        "sent" => {
            ready(tx, d, b, old).await?;
            b.insert("sent_at".into(), json!(Utc::now())); super::designs::keep(tx, d).await?;
            sqlx::query("update documents d set kept_order = (select number from client_orders o where o.id = d.client_order_id) where id = $1").bind(d.id).execute(&mut *tx.c).await?;
        }
        "accepted" => {
            b.insert("accepted_at".into(), json!(Utc::now()));
            if let Some(u) = tx.who.user { let n: String = sqlx::query_scalar("select name from users where id = $1").bind(u).fetch_one(&mut *tx.c).await?; b.insert("accepted_by_name".into(), n.into()); }
        }
        "draft" => {
            if let Some(x) = derived(tx, d.id).await? { return Err(Error::Conflict(format!("{x} is already based on this document"))); }
            if d.paid_total != Decimal::ZERO { return Err(Error::Conflict("Remove its payments first".into())); }
            for k in ["sent_at", "accepted_at", "accepted_by_name", "approved_by"] { b.insert(k.into(), Value::Null); }
            sqlx::query("update documents set kept_design = null, kept_order = null where id = $1").bind(d.id).execute(&mut *tx.c).await?;
        }
        "void" => {
            if let Some(x) = derived(tx, d.id).await? { return Err(Error::Conflict(format!("Void {x} first, because it is based on this document"))); }
            let paid: i64 = sqlx::query_scalar("select count(*) from payments where document_id = $1 and deleted_at is null and credit_note_id is distinct from $1").bind(d.id).fetch_one(&mut *tx.c).await?;
            if paid > 0 { return Err(Error::Conflict("It has payments. Remove or refund them, or create a credit note.".into())); }
        }
        _ => {}
    }
    // Last, so the counter row is locked as briefly as possible.
    if d.statutory() && d.status == "draft" && d.number.is_none() && to != "void" {
        let year = date(after(b, Some(old), "issue_date")).unwrap_or(d.issue_date).year();
        b.insert("number".into(), next_number(tx, "documents", Some(&d.kind), prefix(&d.kind), year).await?.into());
    }
    Ok(())
}

/// Agreed maximums, plans, orders and approvals hold for every way a document can go out. They are looked at once it is written,
/// so a change that comes along with the new status counts too; an error takes all of it back.
async fn may_leave(tx: &mut Tx, d: &Doc, was: &str) -> Result<()> {
    if !matches!(was, "draft" | "approved" | "pending_approval") || !matches!(d.status.as_str(), "pending_approval" | "approved" | "sent" | "received" | "accepted") { return Ok(()); }
    super::plan::check(tx, d).await?; super::orders::check(tx, d, d.allow_over).await?; super::caps::check(tx, d, d.allow_over).await?;
    if d.status == "pending_approval" || was == "pending_approval" { Ok(()) } else { super::approval::gate(tx, d).await }
}

/// What a document needs before anyone else may rely on it.
async fn ready(tx: &mut Tx, d: &Doc, b: &mut Body, old: &Value) -> Result<()> {
    if after(b, Some(old), "company_id").is_null() { return field("company_id", if matches!(d.kind.as_str(), "purchase_order" | "bill") { "Choose a supplier first" } else { "Choose a client first" }); }
    if d.kind != "contract" {
        let any: bool = sqlx::query_scalar("select exists (select 1 from document_lines where document_id = $1 and deleted_at is null)").bind(d.id).fetch_one(&mut *tx.c).await?;
        if !any { return field("lines", "Add at least one line first"); }
    }
    if d.total < Decimal::ZERO { return field("lines", "The total can't be negative. Use a credit note to give money back."); }
    let cur = after(b, Some(old), "currency").as_str().unwrap_or_default().to_string();
    let on = date(after(b, Some(old), "issue_date")).unwrap_or(d.issue_date);
    if after(b, Some(old), "fx_manual") != &Value::Bool(true) && fx(tx, Some(&cur), on).await?.is_none() { return no_rate("fx_rate", &cur); }
    if d.kind == "credit_note" && let Some(src) = d.source_id {
        let s = load(tx, src).await?;
        let credited: Decimal = sqlx::query_scalar("select coalesce(sum(total), 0) from documents where source_id = $1 and kind = 'credit_note' and id <> $2 and deleted_at is null and status not in ('draft','void')").bind(src).bind(d.id).fetch_one(&mut *tx.c).await?;
        if credited + d.total > s.total { return field("lines", format!("Credit notes can't exceed {} ({} {} left)", s.name(), s.total - credited, s.currency)); }
    }
    Ok(())
}

pub async fn after_write(tx: &mut Tx, doc: Uuid, old: Option<&Value>) -> Result<()> {
    let mut d = load(tx, doc).await?;
    let was = old.and_then(|o| o["status"].as_str());
    if d.status == "draft" || was == Some("draft") { lines::recalc(tx, doc, false).await?; d = load(tx, doc).await?; }
    if let Some(w) = was.filter(|w| *w != d.status) { may_leave(tx, &d, w).await?; }
    // A new due date can make a late invoice timely again, or the reverse.
    if was == Some(d.status.as_str()) && matches!(d.kind.as_str(), "invoice" | "bill") && matches!(d.status.as_str(), "sent" | "viewed" | "received" | "partially_paid" | "overdue") && old.is_some_and(|o| date(&o["due_date"]) != d.due_date) { return payments::settle(tx, doc).await; }
    if was.is_none_or(|w| w == d.status) { return Ok(()); }
    match d.status.as_str() {
        "pending_approval" => super::approval::ask(tx, &d, &[], None).await?,
        "draft" => { sqlx::query("update approvals set deleted_at = now() where object_type = 'document' and object_id = $1 and deleted_at is null").bind(doc).execute(&mut *tx.c).await?; }
        "sent" if d.kind == "credit_note" => payments::apply_credit(tx, doc).await?,
        "void" => {
            release(tx, doc).await?;
            if d.kind == "credit_note" { payments::unapply_credit(tx, &d).await?; }
            zero(tx, doc).await?;
        }
        _ => {}
    }
    Ok(())
}
async fn zero(tx: &mut Tx, doc: Uuid) -> Result<()> { sqlx::query("update documents set status = 'void', balance = 0, balance_base = 0 where id = $1").bind(doc).execute(&mut *tx.c).await?; Ok(()) }

pub async fn before_delete(tx: &mut Tx, doc: Uuid) -> Result<()> {
    let d = load(tx, doc).await?;
    if tx.who.source != "rollback" && (d.status != "draft" || (d.statutory() && d.number.is_some())) { return Err(Error::Conflict(format!("{} can't be deleted because it has left draft. Void it instead.", d.name()))); }
    if let Some(x) = derived(tx, doc).await? { return Err(Error::Conflict(format!("{x} is based on this document"))); }
    Ok(())
}
/// A deleted draft gives back the time, expenses and quoted amounts it had claimed. Someone may claim them again,
/// so if it is ever restored it comes back void.
pub async fn after_delete(tx: &mut Tx, doc: Uuid) -> Result<()> {
    let claimed: bool = sqlx::query_scalar("select exists (select 1 from documents where id = $1 and source_id is not null) or exists (select 1 from document_lines l where l.document_id = $1 and (l.source_line_id is not null
        or exists (select 1 from time_entries e where e.document_line_id = l.id) or exists (select 1 from expenses e where e.document_line_id = l.id)))").bind(doc).fetch_one(&mut *tx.c).await?;
    if claimed { release(tx, doc).await?; zero(tx, doc).await?; }
    Ok(())
}
async fn release(tx: &mut Tx, doc: Uuid) -> Result<()> {
    let ids: Vec<Uuid> = sqlx::query_scalar("select id from document_lines where document_id = $1").bind(doc).fetch_all(&mut *tx.c).await?;
    lines::release(tx, &ids).await
}
