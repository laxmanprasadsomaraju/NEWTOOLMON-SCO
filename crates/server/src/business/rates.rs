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
pub async fn resolve(tx: &mut Tx, w: &Work) -> Result<(Decimal, Decimal)> { Ok(resolve_many(tx, std::slice::from_ref(w)).await?.pop().unwrap_or_default()) }
/// The rates of many pieces of work, in their order.
pub async fn resolve_many(tx: &mut Tx, w: &[Work]) -> Result<Vec<(Decimal, Decimal)>> {
    Ok(sqlx::query_as("select z.bill, z.cost from unnest($1::uuid[], $2::uuid[], $3::uuid[], $4::uuid[], $5::date[]) with ordinality as w(user_id, project_id, company_id, work_type_id, day, n) cross join lateral (
        with me as (select p.job_role_id, p.bill_rate, p.cost_rate from (select 1) one left join people_profiles p on p.user_id = w.user_id and p.deleted_at is null),
        pm as (select m.job_role_id, m.bill_rate * coalesce(fx_rate(p.currency, w.day), 1) as bill_rate from (select 1) one left join project_members m on m.project_id = w.project_id and m.user_id = w.user_id and m.deleted_at is null left join projects p on p.id = m.project_id order by m.bill_rate is null, m.created_at limit 1),
        cards as (select r.hourly * coalesce(fx_rate(c.currency, w.day), 1) as rate, c.company_id is not null as own, r.user_id, r.job_role_id, r.work_type_id, r.created_at
            from rates r join rate_cards c on c.id = r.rate_card_id, me, pm
            where r.deleted_at is null and c.deleted_at is null and (c.company_id = w.company_id or (c.company_id is null and c.is_default))
              and (r.user_id is null or r.user_id = w.user_id) and (r.job_role_id is null or r.job_role_id = coalesce(pm.job_role_id, me.job_role_id)) and (r.work_type_id is null or r.work_type_id = w.work_type_id))
        select round(coalesce(pm.bill_rate, (select rate from cards order by own desc, user_id is null, job_role_id is null, work_type_id is null, created_at desc limit 1), nullif(me.bill_rate, 0),
                 (select bill_rate from job_roles where id = coalesce(pm.job_role_id, me.job_role_id)), 0), 8) as bill,
               round(coalesce(nullif(me.cost_rate, 0), (select cost_rate from job_roles where id = coalesce(me.job_role_id, pm.job_role_id)), 0), 2) as cost
        from me, pm) z order by w.n")
        .bind(w.iter().map(|w| w.user).collect::<Vec<_>>()).bind(w.iter().map(|w| w.project).collect::<Vec<_>>()).bind(w.iter().map(|w| w.company).collect::<Vec<_>>()).bind(w.iter().map(|w| w.work_type).collect::<Vec<_>>()).bind(w.iter().map(|w| w.on).collect::<Vec<_>>()).fetch_all(&mut *tx.c).await?)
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
