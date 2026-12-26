//! Retainers: a fixed fee per period for a pool of hours, with rollover and overage.
use super::{actions::Maybe, convert::{New, id_of, insert_line}, lines, recur::step, util::*};
use crate::{ctx::{App, Ctx, Tx}, crud, error::{Error, Result, field, not_found}};
use axum::{Json, Router, extract::Path, routing::{get, post}};
use chrono::{Days, NaiveDate};
use keystead_core::{caps::{Access, Module}, money};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/retainers/{id}/usage", get(usage_h)).route("/retainers/{id}/generate-periods", post(generate_h)) }

#[derive(sqlx::FromRow)]
struct Retainer { id: Uuid, name: String, company_id: Uuid, project_id: Option<Uuid>, period: String, start_date: NaiveDate, end_date: Option<NaiveDate>, hours: Decimal, amount: Decimal, currency: Option<String>, overage_rate: Decimal, rollover: bool, rollover_cap: Option<Decimal>, auto_invoice: bool, active: bool, created_by: Option<Uuid>, since: NaiveDate }
#[derive(sqlx::FromRow)]
struct Period { id: Uuid, start_date: NaiveDate, end_date: NaiveDate, hours: Decimal, rolled_in: Decimal, used: Decimal, amount: Decimal, invoice_id: Option<Uuid>, overage_invoice_id: Option<Uuid>, closed: bool }
impl Period { fn available(&self) -> Decimal { self.hours + self.rolled_in } fn overage(&self) -> Decimal { (self.used - self.available()).max(Decimal::ZERO) } }

async fn load(tx: &mut Tx, id: Uuid, wait: bool) -> Result<Option<Retainer>> { Ok(sqlx::query_as(&format!("select *, org_date(created_at) as since from retainers where id = $1 and deleted_at is null for update{}", if wait { "" } else { " skip locked" })).bind(id).fetch_optional(&mut *tx.c).await?) }
async fn periods(tx: &mut Tx, id: Uuid) -> Result<Vec<Period>> { Ok(sqlx::query_as("select * from retainer_periods where retainer_id = $1 and deleted_at is null order by start_date").bind(id).fetch_all(&mut *tx.c).await?) }

pub fn before_write(b: &mut Body, old: Option<&Value>) -> Result<()> {
    currency(b, "currency")?; in_order(b, old, "start_date", "end_date")?;
    for k in ["hours", "amount", "overage_rate", "rollover_cap"] { range(b, k, 0, 999_999_999)?; }
    if old.is_some() && (changes(b, old, "start_date") || changes(b, old, "period")) { return Err(Error::Conflict("Periods already follow this start and length. End this retainer and create a new one.".into())); }
    Ok(())
}
pub async fn after_write(tx: &mut Tx, id: Uuid) -> Result<()> { let today = org(tx).await?.today; if let Some(r) = load(tx, id, true).await? && r.active { generate(tx, &r, today).await?; } Ok(()) }
pub fn period_rules(b: &mut Body, old: Option<&Value>) -> Result<()> {
    range(b, "hours", 0, 999_999_999)?; range(b, "amount", 0, 999_999_999)?; in_order(b, old, "start_date", "end_date")?;
    if let Some(o) = old {
        if o["closed"] == true { return Err(Error::Conflict("This period is closed".into())); }
        if !o["invoice_id"].is_null() && ["amount", "start_date", "end_date"].iter().any(|k| changes(b, old, k)) { return Err(Error::Conflict("This period has been invoiced".into())); }
        if changes(b, old, "retainer_id") { return field("retainer_id", "A period can't move to another retainer"); }
    }
    Ok(())
}
pub fn period_deletable(old: &Value) -> Result<()> { if old["closed"] == true || !old["invoice_id"].is_null() { Err(Error::Conflict("A closed or invoiced period can't be deleted".into())) } else { Ok(()) } }

/// Creates every period that starts on or before `through`. Safe to repeat.
async fn generate(tx: &mut Tx, r: &Retainer, through: NaiveDate) -> Result<usize> {
    let mut made = 0;
    for n in 0..2000 {
        let (Some(start), Some(next)) = (step(r.start_date, &r.period, n), step(r.start_date, &r.period, n + 1)) else { break };
        if start > through || r.end_date.is_some_and(|e| start > e) { break; }
        let last = next.checked_sub_days(Days::new(1)).unwrap_or(next);
        let end = r.end_date.map_or(last, |e| e.min(last));
        made += sqlx::query("insert into retainer_periods (retainer_id, start_date, end_date, hours, amount) values ($1,$2,$3,$4,$5) on conflict (retainer_id, start_date) do nothing").bind(r.id).bind(start).bind(end).bind(r.hours).bind(r.amount).execute(&mut *tx.c).await?.rows_affected() as usize;
    }
    Ok(made)
}

/// Billable hours the retainer covers: its project, or the client's retainer work that no other retainer claims.
async fn worked(tx: &mut Tx, r: &Retainer, p: &Period) -> Result<Decimal> {
    Ok(sqlx::query_scalar("select coalesce(round(sum(t.minutes) / 60.0, 2), 0) from time_entries t left join projects p on p.id = t.project_id
        where t.deleted_at is null and t.billable and t.status <> 'planned' and t.date between $1 and $2 and case when $3::uuid is not null then t.project_id = $3
          else t.company_id = $4 and (p.id is null or p.billing = 'retainer') and not exists (select 1 from retainers o where o.project_id = t.project_id and o.deleted_at is null and o.id <> $5) end")
        .bind(p.start_date).bind(p.end_date).bind(r.project_id).bind(r.company_id).bind(r.id).fetch_one(&mut *tx.c).await?)
}
/// Recomputes usage and rollover in order. Closed periods keep the figures they were closed with.
async fn refresh(tx: &mut Tx, r: &Retainer) -> Result<Vec<Period>> {
    let mut ps = periods(tx, r.id).await?;
    let mut carry = Decimal::ZERO;
    for p in &mut ps {
        if !p.closed {
            let (used, rolled) = (worked(tx, r, p).await?, if r.rollover { r.rollover_cap.map_or(carry, |c| carry.min(c)) } else { Decimal::ZERO });
            if (used, rolled) != (p.used, p.rolled_in) { sqlx::query("update retainer_periods set used = $2, rolled_in = $3 where id = $1").bind(p.id).bind(used).bind(rolled).execute(&mut *tx.c).await?; p.used = used; p.rolled_in = rolled; }
        }
        carry = (p.available() - p.used).max(Decimal::ZERO);
    }
    Ok(ps)
}

/// Percent of the current period's hours that is used. Null when there is no period or it has no hours.
pub async fn used_pct(tx: &mut Tx, id: Uuid) -> Result<Value> {
    let Some(r) = load(tx, id, true).await? else { return Ok(Value::Null) };
    let today = org(tx).await?.today;
    let ps = refresh(tx, &r).await?;
    Ok(ps.iter().find(|p| p.start_date <= today && today <= p.end_date && !p.available().is_zero()).map_or(Value::Null, |p| money::json(money::round2(p.used / p.available() * Decimal::ONE_HUNDRED))))
}
async fn usage_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    let retainer = crud::fetch(&mut tx, crud::resource("retainers")?, id).await?;
    let r = load(&mut tx, id, true).await?.ok_or_else(|| not_found("retainer"))?;
    let today = org(&mut tx).await?.today;
    let ps = refresh(&mut tx, &r).await?;
    let (mut out, mut current): (Vec<Value>, Value) = (vec![], Value::Null);
    for p in &ps {
        let mut v = crud::fetch(&mut tx, crud::resource("retainer_periods")?, p.id).await?;
        let late = if p.closed { worked(&mut tx, &r, p).await? - p.used } else { Decimal::ZERO };
        let extra = [("available", p.available()), ("remaining", (p.available() - p.used).max(Decimal::ZERO)), ("overage", p.overage()), ("overage_amount", money::round2(p.overage() * r.overage_rate)), ("late_hours", late)];
        for (k, x) in extra { v[k] = money::json(x); }
        v["used_pct"] = if p.available().is_zero() { Value::Null } else { money::json(money::round2(p.used / p.available() * Decimal::ONE_HUNDRED)) };
        if p.start_date <= today && today <= p.end_date { current = v.clone(); }
        out.push(v);
    }
    tx.commit().await?;
    Ok(Json(json!({"retainer": retainer, "periods": out, "current": current})))
}
#[derive(Default, Deserialize)] #[serde(default)] struct Through { through: Option<NaiveDate> }
async fn generate_h(ctx: Ctx, Path(id): Path<Uuid>, Maybe(b): Maybe<Through>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Finance, Access::Write)?;
    let r = load(&mut tx, id, true).await?.ok_or_else(|| not_found("retainer"))?;
    let today = org(&mut tx).await?.today;
    let through = b.through.unwrap_or(today);
    if (through - today).num_days() > 1830 { return field("through", "Choose a date within the next five years"); }
    let created = generate(&mut tx, &r, through).await?;
    refresh(&mut tx, &r).await?;
    let q = crud::ListQ { filter: Some(json!({"field": "retainer_id", "op": "eq", "value": id}).to_string()), sort: Some("start_date".into()), limit: Some(1000), ..Default::default() };
    let data = crud::list(&mut tx, crud::resource("retainer_periods")?, &q).await?["data"].take();
    tx.commit().await?; Ok(Json(json!({"created": created, "periods": data})))
}

/// Daily upkeep of one retainer: new periods, closing finished ones and drafting the invoice for fees and overage.
/// Returns the drafted invoice. Skips retainers another worker is on.
pub async fn upkeep(tx: &mut Tx, id: Uuid) -> Result<Option<Uuid>> {
    let Some(r) = load(tx, id, false).await? else { return Ok(None) };
    if !r.active { return Ok(None); }
    let today = org(tx).await?.today;
    generate(tx, &r, today).await?;
    let still = r.auto_invoice && crate::agents::later::stopped(tx, "retainers", r.id).await?;
    let mut bill: Vec<(Uuid, &'static str, New)> = vec![];
    for p in refresh(tx, &r).await? {
        let over = p.end_date < today;
        if over && !p.closed { system_update(tx, "retainer_periods", p.id, json!({"closed": true})).await?; }
        // Periods from before the retainer was entered here were billed elsewhere.
        if !r.auto_invoice || still || p.start_date > today || p.end_date < r.since { continue; }
        let span = format!("{} to {}", p.start_date, p.end_date);
        if p.invoice_id.is_none() && p.amount > Decimal::ZERO { bill.push((p.id, "invoice_id", New { name: format!("{} ({span})", r.name), quantity: Decimal::ONE, unit: "pc".into(), unit_price: p.amount, hours: p.hours, ..Default::default() })); }
        if over && p.overage_invoice_id.is_none() && p.overage() > Decimal::ZERO && r.overage_rate > Decimal::ZERO { bill.push((p.id, "overage_invoice_id", New { name: format!("{}: additional hours ({span})", r.name), quantity: p.overage(), unit: "h".into(), unit_price: r.overage_rate, hours: p.overage(), ..Default::default() })); }
    }
    if bill.is_empty() { return Ok(None); }
    let tax: Decimal = sqlx::query_scalar("select rate from taxes where is_default and deleted_at is null order by created_at limit 1").fetch_optional(&mut *tx.c).await?.unwrap_or_default();
    let doc = crud::insert(tx, crud::resource("documents")?, json!({"kind": "invoice", "title": r.name, "company_id": r.company_id, "project_id": r.project_id, "retainer_id": r.id, "currency": r.currency, "owner_id": r.created_by})).await?;
    let doc = id_of(&doc)?;
    for (i, (period, column, mut line)) in bill.into_iter().enumerate() {
        line.tax_rate = tax; insert_line(tx, doc, i + 1, &line).await?;
        system_update(tx, "retainer_periods", period, json!({column: doc})).await?;
    }
    lines::recalc(tx, doc, true).await?; super::orders::attach(tx, doc).await?;
    if let Some(u) = r.created_by { notify(tx, u, "document", &format!("An invoice for {} is ready to send", r.name), None, ("document", doc), &format!("/documents/{doc}")).await?; }
    Ok(Some(doc))
}
