//! What an hour is sold for and what it costs.
use super::util::*;
use crate::{ctx::Tx, error::Result};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde_json::Value;
use uuid::Uuid;

pub struct Work { pub user: Uuid, pub project: Option<Uuid>, pub company: Option<Uuid>, pub work_type: Option<Uuid>, pub on: NaiveDate }

/// (bill, cost) per hour in the organisation's currency. The bill rate is unrounded, so it converts back to what was agreed.
/// Billing: the project's rate for this person, the client's rate card, the default card, the person's own rate, their role's.
/// Within a card the most specific row wins: person, then role, then type of work.
pub async fn resolve(tx: &mut Tx, w: &Work) -> Result<(Decimal, Decimal)> {
    Ok(sqlx::query_as("
        with me as (select p.job_role_id, p.bill_rate, p.cost_rate from (select 1) one left join people_profiles p on p.user_id = $1 and p.deleted_at is null),
        pm as (select m.job_role_id, m.bill_rate * coalesce(fx_rate(p.currency, $5), 1) as bill_rate from (select 1) one left join project_members m on m.project_id = $2 and m.user_id = $1 and m.deleted_at is null left join projects p on p.id = m.project_id order by m.bill_rate is null, m.created_at limit 1),
        cards as (select r.hourly * coalesce(fx_rate(c.currency, $5), 1) as rate, c.company_id is not null as own, r.user_id, r.job_role_id, r.work_type_id, r.created_at
            from rates r join rate_cards c on c.id = r.rate_card_id, me, pm
            where r.deleted_at is null and c.deleted_at is null and (c.company_id = $3 or (c.company_id is null and c.is_default))
              and (r.user_id is null or r.user_id = $1) and (r.job_role_id is null or r.job_role_id = coalesce(pm.job_role_id, me.job_role_id)) and (r.work_type_id is null or r.work_type_id = $4))
        select round(coalesce(pm.bill_rate, (select rate from cards order by own desc, user_id is null, job_role_id is null, work_type_id is null, created_at desc limit 1), nullif(me.bill_rate, 0),
                 (select bill_rate from job_roles where id = coalesce(pm.job_role_id, me.job_role_id)), 0), 8),
               round(coalesce(nullif(me.cost_rate, 0), (select cost_rate from job_roles where id = coalesce(me.job_role_id, pm.job_role_id)), 0), 2)
        from me, pm").bind(w.user).bind(w.project).bind(w.company).bind(w.work_type).bind(w.on).fetch_one(&mut *tx.c).await?)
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
