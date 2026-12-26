//! What an hour is sold for and what it costs.
use super::util::*;
use crate::{ctx::Tx, error::Result};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde_json::Value;
use uuid::Uuid;

pub struct Work { pub user: Option<Uuid>, /** The role asked for while nobody is chosen. */ pub role: Option<Uuid>, pub project: Option<Uuid>, pub company: Option<Uuid>, pub work_type: Option<Uuid>, pub on: NaiveDate }

/// (bill, cost) per hour in the organisation's currency. The bill rate is unrounded, so it converts back to what was agreed.
pub async fn resolve(tx: &mut Tx, w: &Work) -> Result<(Decimal, Decimal)> { Ok(resolve_many(tx, std::slice::from_ref(w)).await?.pop().unwrap_or_default()) }
/// The rates of many pieces of work, in their order.
pub async fn resolve_many(tx: &mut Tx, w: &[Work]) -> Result<Vec<(Decimal, Decimal)>> {
    Ok(sqlx::query_as("select z.bill, z.cost from unnest($1::uuid[], $2::uuid[], $3::uuid[], $4::uuid[], $5::date[], $6::uuid[]) with ordinality as w(user_id, project_id, company_id, work_type_id, day, role_id, n) cross join lateral work_rates(w.user_id, w.role_id, w.project_id, w.company_id, w.work_type_id, w.day) z order by w.n")
        .bind(w.iter().map(|w| w.user).collect::<Vec<_>>()).bind(w.iter().map(|w| w.project).collect::<Vec<_>>()).bind(w.iter().map(|w| w.company).collect::<Vec<_>>()).bind(w.iter().map(|w| w.work_type).collect::<Vec<_>>()).bind(w.iter().map(|w| w.on).collect::<Vec<_>>()).bind(w.iter().map(|w| w.role).collect::<Vec<_>>()).fetch_all(&mut *tx.c).await?)
}

pub async fn exchange_rate(tx: &mut Tx, b: &mut Body) -> Result<()> {
    currency(b, "currency")?;
    if b.get("rate").and_then(dec).is_some_and(|r| r <= Decimal::ZERO) { return crate::error::field("rate", "The rate must be above zero"); }
    if text(b, "currency").is_some_and(|c| !c.is_empty()) && text(b, "currency") == Some(org(tx).await?.base.as_str()) { return crate::error::field("currency", "This is your own currency; its rate is always 1"); }
    Ok(())
}
pub async fn card(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    currency(b, "currency")?; in_order(b, old, "valid_from", "valid_to")?;
    if changes(b, old, "currency") && let Some(c) = text(b, "currency").map(str::to_string) { let today = org(tx).await?.today; if fx(tx, Some(&c), today).await?.is_none() { return no_rate("currency", &c); } }
    Ok(())
}
/// Choosing a new default retires the previous one. Rate cards for different times can be the default one after the other.
pub async fn single_default(tx: &mut Tx, table: &str, id: Uuid) -> Result<()> {
    let both = if table == "rate_cards" { "and daterange(t.valid_from, t.valid_to, '[]') && daterange(n.valid_from, n.valid_to, '[]')" } else { "" };
    sqlx::query(&format!("update {table} t set is_default = false from {table} n where t.is_default and t.id <> $1 and n.id = $1 and n.is_default {both}")).bind(id).execute(&mut *tx.c).await?;
    Ok(())
}
