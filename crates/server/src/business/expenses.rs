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

/// Driving and days away are paid by a rate. Rates are the organisation's own decision, so only an admin sets them.
pub async fn rate_rules(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    tx.who.admin()?; currency(b, "currency")?; in_order(b, old, "starts_on", "ends_on")?; if text(b, "name").is_some_and(|n| n.trim().is_empty()) { return field("name", "Give the rate a name, such as Car or Full day"); }
    if let Some(c) = text(b, "country").map(|c| c.trim().to_uppercase()) { if c.is_empty() { b.insert("country".into(), Value::Null); } else if c.len() != 2 || !c.bytes().all(|x| x.is_ascii_uppercase()) { return field("country", "Use the two letters of the country, such as DE"); } else { b.insert("country".into(), c.into()); } }
    if b.get("rate").and_then(dec).is_some_and(|r| r <= Decimal::ZERO || r > Decimal::from(100_000)) { return field("rate", "Enter a rate above zero"); }
    if old.is_none() && text(b, "currency").is_none_or(str::is_empty) { b.insert("currency".into(), org(tx).await?.base.into()); }
    let day = after(b, old, "kind") == "allowance"; let unit = after(b, old, "unit").as_str().unwrap_or(if day { "day" } else { "km" }).to_string(); if day != (unit == "day") { if b.contains_key("unit") && !b["unit"].is_null() { return field("unit", if day { "An allowance is per day" } else { "Driving is per km or mile" }); } b.insert("unit".into(), if day { "day" } else { "km" }.into()); } else if old.is_none() { b.insert("unit".into(), unit.into()); }
    // What was claimed keeps the rate it was claimed with, so a rate in use only ends; a new figure is a new rate.
    if let Some(o) = old && ["rate", "currency", "kind", "unit"].iter().any(|k| changes(b, old, k)) && let Some(r) = id(&o["id"]) && in_use(tx, r).await? { return Err(Error::Conflict("Expenses were claimed with this rate. Give it a last day and add a new one from the day after.".into())); } Ok(())
}
async fn in_use(tx: &mut Tx, rate: uuid::Uuid) -> Result<bool> { Ok(sqlx::query_scalar("select exists (select 1 from expenses where rate_id = $1 and deleted_at is null)").bind(rate).fetch_one(&mut *tx.c).await?) }
pub async fn rate_deletable(tx: &mut Tx, rate: uuid::Uuid) -> Result<()> { tx.who.admin()?; if in_use(tx, rate).await? { Err(Error::Conflict("Expenses were claimed with this rate. Give it a last day instead.".into())) } else { Ok(()) } }
/// Distance or days times the rate of that day. The amount is never typed.
async fn by_rate(tx: &mut Tx, b: &mut Body, old: Option<&Value>, today: chrono::NaiveDate) -> Result<()> {
    let kind = after(b, old, "kind").as_str().unwrap_or("receipt").to_string();
    if kind == "receipt" { if old.is_some_and(|o| o["kind"] != "receipt") { for k in ["rate_id", "quantity", "unit_rate", "route"] { b.insert(k.into(), Value::Null); } } else { b.shift_remove("unit_rate"); if b.get("rate_id").is_some_and(|r| !r.is_null()) { return field("kind", "Say whether this is a drive (mileage) or days away (allowance)"); } } return Ok(()); }
    if old.is_some() && !["kind", "rate_id", "quantity", "date", "amount", "currency", "tax_amount"].iter().any(|k| changes(b, old, k)) { return Ok(()); }
    let Some(rate) = id(after(b, old, "rate_id")) else { return field("rate_id", if kind == "mileage" { "Choose the rate for this drive" } else { "Choose the allowance" }) };
    let Some(n) = dec(after(b, old, "quantity")).filter(|n| *n > Decimal::ZERO) else { return field("quantity", if kind == "mileage" { "Enter the distance" } else { "Enter the number of days" }) }; if n > Decimal::from(if kind == "mileage" { 20_000 } else { 366 }) { return field("quantity", "That is more than one expense can hold"); }
    let on = date(after(b, old, "date")).unwrap_or(today);
    let r: Option<(Decimal, String, String, bool, chrono::NaiveDate, Option<chrono::NaiveDate>)> = sqlx::query_as("select rate, currency, kind, starts_on <= $2 and (ends_on is null or ends_on >= $2), starts_on, ends_on from expense_rates where id = $1 and deleted_at is null").bind(rate).bind(on).fetch_optional(&mut *tx.c).await?;
    let Some((each, cur, k, valid, from, to)) = r else { return field("rate_id", "This rate is gone. Choose another.") }; if k != kind { return field("rate_id", if kind == "mileage" { "This is an allowance for days, not a rate for driving" } else { "This is a rate for driving, not an allowance" }); }
    if !valid { return field("rate_id", format!("This rate counts from {from}{}. Choose the one for {on}.", to.map(|t| format!(" to {t}")).unwrap_or_default())); }
    let amount = n.checked_mul(each).map(money::round2).filter(|a| *a < Decimal::from(1_000_000_000)).ok_or_else(|| Error::Field { field: "quantity".into(), message: "The amount is too large".into() })?;
    b.insert("unit_rate".into(), json!(each.to_string())); b.insert("amount".into(), json!(amount.to_string())); b.insert("currency".into(), cur.into()); b.insert("tax_amount".into(), 0.into()); Ok(())
}

pub async fn before_write(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    currency(b, "currency")?; range(b, "markup_pct", 0, 999)?; let today = org(tx).await?.today; if old.is_none_or(|o| o["kind"] != "receipt") || b.contains_key("kind") || b.contains_key("rate_id") { by_rate(tx, b, old, today).await?; }
    if let Some(o) = old && changes(b, old, "paid_by") && matches!(o["status"].as_str(), Some("reimbursed")) { return Err(Error::Conflict("This expense is settled already".into())); }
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
        // The organisation paid it itself: once approved, nobody is owed anything.
        if to == "approved" && after(b, old, "paid_by") == "company" { b.insert("status".into(), "reimbursed".into()); }
    }
    if old.is_none() && !b.contains_key("user_id") && let Some(u) = tx.who.user { b.insert("user_id".into(), json!(u)); }
    // What was submitted is what gets decided: its owner takes it back to draft to change it.
    if let Some(o) = old && !tx.who.manages() && !matches!(from.as_str(), "draft" | "rejected") && to != "draft" && b.iter().any(|(k, v)| k != "status" && &o[k.as_str()] != v) { return Err(Error::Conflict("This expense was submitted. Take it back to draft to change it.".into())); }
    let (cur, on) = (after(b, old, "currency").as_str().unwrap_or(&org.base).to_string(), date(after(b, old, "date")).unwrap_or(org.today));
    if cur == org.base { b.insert("fx_rate".into(), 1.into()); }
    else if !changes(b, old, "fx_rate") && (changes(b, old, "currency") || changes(b, old, "date")) { match fx(tx, Some(&cur), on).await? { Some(r) => { b.insert("fx_rate".into(), json!(r.to_string())); } None => return no_rate("currency", &cur) } }
    let (Some(amount), Some(rate)) = (dec(after(b, old, "amount")), dec(after(b, old, "fx_rate"))) else { return field("amount", "Enter an amount") };
    if rate <= Decimal::ZERO { return field("fx_rate", "The exchange rate must be above zero"); }
    // The amount is what was paid, the tax is part of it. What it cost, for reports and for billing on, is without.
    let tax = dec(after(b, old, "tax_amount")).unwrap_or_default(); if !tax.is_zero() && (tax.is_sign_negative() != amount.is_sign_negative() || tax.abs() >= amount.abs()) { return field("tax_amount", "The tax is part of the amount, so it has to be less than it"); }
    let base = money::to_base(money::round2(amount) - money::round2(tax), rate).ok_or_else(|| Error::Field { field: "amount".into(), message: "The amount is too large".into() })?;
    b.insert("amount_base".into(), json!(base.to_string()));
    Ok(())
}
