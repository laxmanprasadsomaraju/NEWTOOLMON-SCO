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

// ───────────── levels, prices of people, and what differs in a project ─────────────

/// As [`resolve_many`], for work somebody of a certain level does while nobody is chosen: a level per piece of work, in the same order.
pub async fn resolve_levels(tx: &mut Tx, w: &[Work], levels: &[Option<Uuid>]) -> Result<Vec<(Decimal, Decimal)>> {
    Ok(sqlx::query_as("select z.bill, z.cost from unnest($1::uuid[], $2::uuid[], $3::uuid[], $4::uuid[], $5::date[], $6::uuid[], $7::uuid[]) with ordinality as w(user_id, project_id, company_id, work_type_id, day, role_id, level_id, n) cross join lateral work_rates(w.user_id, w.role_id, w.project_id, w.company_id, w.work_type_id, w.day, w.level_id) z order by w.n")
        .bind(w.iter().map(|w| w.user).collect::<Vec<_>>()).bind(w.iter().map(|w| w.project).collect::<Vec<_>>()).bind(w.iter().map(|w| w.company).collect::<Vec<_>>()).bind(w.iter().map(|w| w.work_type).collect::<Vec<_>>()).bind(w.iter().map(|w| w.on).collect::<Vec<_>>()).bind(w.iter().map(|w| w.role).collect::<Vec<_>>()).bind(levels).fetch_all(&mut *tx.c).await?)
}
pub(super) fn amount(b: &Body, k: &str) -> Result<()> {
    if let Some(d) = b.get(k).and_then(dec) && (d < Decimal::ZERO || d > Decimal::from(1_000_000)) { return crate::error::field(k, "Enter an amount from 0 to 1,000,000"); } Ok(())
}
/// The row that counts for somebody on a day.
pub async fn person_on(tx: &mut Tx, user: Uuid, on: NaiveDate) -> Result<Option<Value>> {
    Ok(sqlx::query_scalar("select to_jsonb(x) from person_rates x where x.user_id = $1 and x.deleted_at is null and coalesce(x.starts_on, '-infinity') <= $2 order by x.starts_on desc nulls last limit 1").bind(user).bind(on).fetch_optional(&mut *tx.c).await?)
}
/// What isn't said stays as it was the day before.
pub async fn person(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    amount(b, "cost_rate")?; amount(b, "bill_rate")?;
    for k in ["cost_rate", "bill_rate"] { if b.get(k).is_some_and(Value::is_null) { b.insert(k.into(), 0.into()); } }
    if changes(b, old, "user_id") && old.is_some() { return crate::error::field("user_id", "Add a price for the other person instead"); }
    let Some(user) = id(after(b, old, "user_id")) else { return Ok(()) }; let on = date(after(b, old, "starts_on"));
    if old.is_none() || changes(b, old, "starts_on") || b.contains_key("starts_on") {
        let there: bool = sqlx::query_scalar("select exists (select 1 from person_rates where user_id = $1 and starts_on is not distinct from $2 and deleted_at is null and id is distinct from $3)").bind(user).bind(on).bind(old.and_then(|o| id(&o["id"]))).fetch_one(&mut *tx.c).await?;
        if there { return crate::error::field("starts_on", "There is a price from that day already. Change that one"); }
    }
    if old.is_none() {
        // Two people setting the same person's price take turns.
        sqlx::query("select 1 from memberships where user_id = $1 and org_id = cur_org() for no key update").bind(user).execute(&mut *tx.c).await?;
        if let (Some(on), true) = (on, ["cost_rate", "bill_rate", "job_level_id"].iter().any(|k| !b.contains_key(*k))) && let Some(was) = person_on(tx, user, on).await? { for k in ["cost_rate", "bill_rate", "job_level_id"] { if !b.contains_key(k) { b.insert(k.into(), was[k].clone()); } } }
    }
    Ok(())
}
pub fn member(b: &mut Body, old: Option<&Value>) -> Result<()> {
    amount(b, "bill_rate")?; amount(b, "cost_rate")?; range(b, "discount_pct", 0, 100)?; in_order(b, old, "starts_on", "ends_on")?;
    if let Some(h) = b.get("day_hours").and_then(dec) && (h <= Decimal::ZERO || h > Decimal::from(24)) { return crate::error::field("day_hours", "Enter up to 24 hours"); }
    if b.get("bill_per").is_some_and(Value::is_null) { b.insert("bill_per".into(), "hour".into()); }
    if (changes(b, old, "discount_pct") || changes(b, old, "bill_rate")) && dec(after(b, old, "discount_pct")).is_some_and(|d| !d.is_zero()) && !after(b, old, "bill_rate").is_null() { return crate::error::field("discount_pct", "Set a price or a percentage off, not both"); }
    Ok(())
}
pub fn level(b: &mut Body) -> Result<()> { amount(b, "bill_rate")?; amount(b, "cost_rate")?; for k in ["cost_rate", "bill_rate", "position"] { if b.get(k).is_some_and(Value::is_null) { b.insert(k.into(), 0.into()); } } Ok(()) }
pub async fn level_deletable(tx: &mut Tx, level: Uuid) -> Result<()> {
    let n: i64 = sqlx::query_scalar("select count(distinct user_id) from people_profiles where job_level_id = $1 and deleted_at is null").bind(level).fetch_one(&mut *tx.c).await?;
    if n > 0 { return Err(crate::error::Error::Conflict(format!("{n} {} this level. Give them another one first.", if n == 1 { "person has" } else { "people have" }))); } Ok(())
}
/// A price that was set for later has begun: profiles show the one that counts today.
pub async fn upkeep(app: &crate::ctx::App) -> Result<()> {
    let due: Vec<Uuid> = { let mut all = Tx::all_orgs(&app.pool).await?; sqlx::query_scalar("select distinct org_id from person_rates where deleted_at is null and starts_on between current_date - 2 and current_date + 1").fetch_all(&mut *all).await? };
    for o in due { let mut tx = Tx::begin(&app.pool, crate::ctx::Who::system(o, "system")).await?;
        // Through the trigger of the prices, so that it isn't taken for somebody setting a new one.
        sqlx::query("update person_rates x set updated_at = x.updated_at from people_profiles p where p.user_id = x.user_id and p.org_id = x.org_id and x.id = (person_rate_on(x.org_id, x.user_id, org_today())).id and (p.cost_rate, p.bill_rate, p.job_level_id) is distinct from (x.cost_rate, x.bill_rate, x.job_level_id)").execute(&mut *tx.c).await?; tx.commit().await?; }
    Ok(())
}
