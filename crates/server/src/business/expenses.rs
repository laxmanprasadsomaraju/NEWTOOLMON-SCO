//! Expenses: base-currency value, approval and protection once billed on.
use super::util::*;
use crate::{ctx::Tx, error::{Error, Result, field}};
use keystead_core::money;
use rust_decimal::Decimal;
use serde_json::{Value, json};

pub fn deletable(tx: &Tx, old: &Value) -> Result<()> {
    if !tx.who.manages() && !matches!(old["status"].as_str(), Some("draft" | "rejected")) { return Err(Error::Conflict("This expense was submitted. Take it back to draft first.".into())); }
    unbilled(old)
}
pub fn unbilled(old: &Value) -> Result<()> { if old["document_line_id"].is_null() { Ok(()) } else { Err(Error::Conflict("This expense is on an invoice. Remove it there first.".into())) } }

pub async fn before_write(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    currency(b, "currency")?; range(b, "markup_pct", 0, 999)?;
    if let Some(o) = old && ["amount", "tax_amount", "currency", "fx_rate", "date", "project_id", "billable", "markup_pct"].iter().any(|k| changes(b, old, k)) { unbilled(o)?; }
    let org = org(tx).await?;
    if old.is_none() { if !b.contains_key("currency") { b.insert("currency".into(), org.base.clone().into()); }
        if !b.contains_key("date") { b.insert("date".into(), json!(org.today)); } }
    let from = old.map_or("draft", |o| o["status"].as_str().unwrap_or("draft")).to_string();
    let to = after(b, old, "status").as_str().unwrap_or("draft").to_string();
    if from != to {
        let ok = matches!((from.as_str(), to.as_str()), ("draft" | "rejected", "submitted") | ("submitted" | "rejected", "draft") | ("draft" | "submitted", "approved") | ("submitted", "rejected") | ("approved", "reimbursed" | "draft"));
        if !ok { return Err(Error::Conflict(format!("An expense that is {from} can't become {to}"))); }
        if matches!(to.as_str(), "approved" | "rejected" | "reimbursed") && !tx.who.manages() { return Err(Error::Forbidden("Only managers can decide on expenses".into())); }
        if to == "draft" && from == "approved" && !tx.who.manages() { return Err(Error::Forbidden("Ask a manager to reopen this expense".into())); }
        if to == "draft" && let Some(o) = old { unbilled(o)?; }
    }
    if old.is_none() && !b.contains_key("user_id") && let Some(u) = tx.who.user { b.insert("user_id".into(), json!(u)); }
    // What was submitted is what gets decided: its owner takes it back to draft to change it.
    if let Some(o) = old && !tx.who.manages() && !matches!(from.as_str(), "draft" | "rejected") && to != "draft" && b.iter().any(|(k, v)| k != "status" && &o[k.as_str()] != v) { return Err(Error::Conflict("This expense was submitted. Take it back to draft to change it.".into())); }
    let (cur, on) = (after(b, old, "currency").as_str().unwrap_or(&org.base).to_string(), date(after(b, old, "date")).unwrap_or(org.today));
    if cur == org.base { b.insert("fx_rate".into(), 1.into()); }
    else if !changes(b, old, "fx_rate") && (changes(b, old, "currency") || changes(b, old, "date")) { match fx(tx, Some(&cur), on).await? { Some(r) => { b.insert("fx_rate".into(), json!(r.to_string())); } None => return no_rate("currency", &cur) } }
    let (Some(amount), Some(rate)) = (dec(after(b, old, "amount")), dec(after(b, old, "fx_rate"))) else { return field("amount", "Enter an amount") };
    if rate <= Decimal::ZERO { return field("fx_rate", "The exchange rate must be above zero"); }
    let base = money::to_base(money::round2(amount), rate).ok_or_else(|| Error::Field { field: "amount".into(), message: "The amount is too large".into() })?;
    b.insert("amount_base".into(), json!(base.to_string()));
    Ok(())
}
