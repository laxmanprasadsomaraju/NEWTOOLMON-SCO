//! What an hour is sold for and what it costs.
use super::util::*;
use crate::{ctx::Tx, error::Result};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde_json::Value;
use uuid::Uuid;

pub struct Work { pub user: Uuid, pub project: Option<Uuid>, pub company: Option<Uuid>, pub work_type: Option<Uuid>, pub on: NaiveDate }

/// (bill, cost) per hour in the organisation's currency. The bill rate is unrounded, so it converts back to what was agreed.
pub async fn resolve(tx: &mut Tx, w: &Work) -> Result<(Decimal, Decimal)> {
    Ok(sqlx::query_as("select bill, cost from work_rates($1, null, $2, $3, $4, $5)").bind(w.user).bind(w.project).bind(w.company).bind(w.work_type).bind(w.on).fetch_one(&mut *tx.c).await?)
}

pub async fn exchange_rate(tx: &mut Tx, b: &mut Body) -> Result<()> {
    currency(b, "currency")?;
    if b.get("rate").and_then(dec).is_some_and(|r| r <= Decimal::ZERO) { return crate::error::field("rate", "The rate must be above zero"); }
    if text(b, "currency").is_some_and(|c| !c.is_empty()) && text(b, "currency") == Some(org(tx).await?.base.as_str()) { return crate::error::field("currency", "This is your own currency; its rate is always 1"); }
    Ok(())
}
pub async fn card(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    currency(b, "currency")?;
    if changes(b, old, "currency") && let Some(c) = text(b, "currency").map(str::to_string) { let today = org(tx).await?.today; if fx(tx, Some(&c), today).await?.is_none() { return no_rate("currency", &c); } }
    Ok(())
}
/// Choosing a new default retires the previous one.
pub async fn single_default(tx: &mut Tx, table: &str, id: Uuid) -> Result<()> {
    sqlx::query(&format!("update {table} set is_default = false where is_default and id <> $1 and exists (select 1 from {table} where id = $1 and is_default)")).bind(id).execute(&mut *tx.c).await?;
    Ok(())
}
