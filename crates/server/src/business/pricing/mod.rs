//! People and prices: who costs what and is sold for what, why a price applies, what somebody costs, and changing many at once.
//! How a price is found is `work_rates` in migration 0044; everything here shows or changes what it reads.
pub mod change; pub mod cost; pub mod people; pub mod reasons; pub mod reprice;
use super::util::*;
use crate::{ctx::{App, Ctx, Tx}, error::{Error, Result, field}, events::{self, Ev}};
use axum::{Json, Router, routing::{get, post, put}};
use keystead_core::{caps::{Access, Module}, money};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new().route("/rates/people", get(people::list_h)).route("/rates/people/{user_id}", get(people::one_h).put(people::set_h)).route("/rates/explain", get(reasons::explain_h)).route("/rates/settings", get(settings_h).put(set_settings_h))
        .route("/rates/cost", post(cost::work_out_h)).route("/rates/salaries/{user_id}", get(cost::salary_h).put(cost::keep_h).delete(cost::forget_h))
        .route("/rates/changes/preview", post(change::preview_h)).route("/rates/changes", post(change::apply_h)).route("/rates/changes/{id}/undo", put(change::undo_h))
        .route("/rates/reprice/preview", post(reprice::preview_h)).route("/rates/reprice", post(reprice::apply_h))
}
fn num(d: Decimal) -> Value { money::json(d) }
fn may_see(tx: &Tx) -> Result<()> { if tx.who.money() { Ok(()) } else { Err(Error::Forbidden("Only finance and managers see prices and costs".into())) } }
fn may_set(tx: &Tx) -> Result<()> { tx.who.need(Module::Finance, Access::Write) }
/// What a list of changes comes to. Sent back with the yes, so that nobody agrees to something other than what they saw.
fn key(v: &Value) -> String { crate::ctx::hash_token(&v.to_string())[..16].into() }
fn same(asked: &Option<String>, key: &str) -> Result<()> { if asked.as_deref().is_some_and(|k| k != key) { return Err(Error::Conflict("Something changed since this was shown. Look at it again, then confirm".into())); } Ok(()) }
/// Shares and amounts that may be sent, and nothing that overflows.
fn within(v: Option<Decimal>, k: &str, lo: i64, hi: i64) -> Result<()> { if v.is_some_and(|d| d < lo.into() || d > hi.into()) { return field(k, format!("Enter a number from {lo} to {hi}")); } Ok(()) }

/// How this organisation works out costs, so that nobody types the same shares again.
#[derive(Debug, Clone, Serialize, Deserialize)] #[serde(default, deny_unknown_fields)]
pub struct Settings { /** People see what they are sold for themselves; never what they cost. */ pub own_price: bool, pub employer_pct: Decimal, pub sick_days: Decimal, pub vacation_days: Decimal, pub billable_pct: Decimal, pub margin_pct: Decimal, /** Amounts worked out here are rounded to this step. */ pub round: Decimal }
impl Default for Settings { fn default() -> Self { Settings { own_price: false, employer_pct: 25.into(), sick_days: 5.into(), vacation_days: 25.into(), billable_pct: 75.into(), margin_pct: 40.into(), round: Decimal::ONE } } }
impl Settings { pub fn json(&self) -> Value { json!({"own_price": self.own_price, "employer_pct": num(self.employer_pct), "sick_days": num(self.sick_days), "vacation_days": num(self.vacation_days), "billable_pct": num(self.billable_pct), "margin_pct": num(self.margin_pct), "round": num(self.round)}) } }
pub async fn settings(tx: &mut Tx) -> Result<Settings> { let v: Value = sqlx::query_scalar("select coalesce(settings->'rates', '{}') from orgs where id = cur_org()").fetch_one(&mut *tx.c).await?; Ok(serde_json::from_value(v).unwrap_or_default()) }
async fn settings_h(ctx: Ctx) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; may_see(&tx)?; Ok(Json(settings(&mut tx).await?.json())) }
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Set { own_price: Option<bool>, employer_pct: Option<Decimal>, sick_days: Option<Decimal>, vacation_days: Option<Decimal>, billable_pct: Option<Decimal>, margin_pct: Option<Decimal>, round: Option<Decimal> }
async fn set_settings_h(ctx: Ctx, Json(b): Json<Set>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; may_set(&tx)?; if b.own_price.is_some() { tx.who.admin()?; }
    within(b.employer_pct, "employer_pct", 0, 300)?; within(b.sick_days, "sick_days", 0, 200)?; within(b.vacation_days, "vacation_days", 0, 200)?; within(b.billable_pct, "billable_pct", 1, 100)?; within(b.margin_pct, "margin_pct", 0, 95)?; step(b.round)?;
    let old = settings(&mut tx).await?;
    let new = Settings { own_price: b.own_price.unwrap_or(old.own_price), employer_pct: b.employer_pct.unwrap_or(old.employer_pct), sick_days: b.sick_days.unwrap_or(old.sick_days), vacation_days: b.vacation_days.unwrap_or(old.vacation_days), billable_pct: b.billable_pct.unwrap_or(old.billable_pct), margin_pct: b.margin_pct.unwrap_or(old.margin_pct), round: b.round.unwrap_or(old.round) };
    sqlx::query("update orgs set settings = settings || jsonb_build_object('rates', $1::jsonb) where id = cur_org()").bind(new.json()).execute(&mut *tx.c).await?;
    let org = tx.who.org; events::emit(&mut tx, Ev { verb: "updated", object_type: "org", object_id: org, board_id: None, title: Some("How costs and prices are worked out"), data: json!({"changes": events::diff(&old.json(), &new.json())}) }).await?;
    tx.commit().await?; Ok(Json(new.json()))
}
const STEPS: &[&str] = &["0.01", "0.1", "0.5", "1", "5", "10"];
fn step(d: Option<Decimal>) -> Result<()> { if d.is_some_and(|d| !STEPS.iter().any(|s| s.parse() == Ok(d))) { return field("round", format!("Round to one of {}", STEPS.join(", "))); } Ok(()) }
/// To the nearest step, halves up.
fn rounded(d: Decimal, step: Decimal) -> Decimal { if step.is_zero() { return money::round2(d); } money::round2((d / step).round_dp_with_strategy(0, rust_decimal::RoundingStrategy::MidpointAwayFromZero) * step) }

/// The names of people in this organisation, among those asked for.
async fn name(tx: &mut Tx, user: Uuid) -> Result<String> { sqlx::query_scalar("select u.name from users u join memberships m on m.user_id = u.id and m.org_id = cur_org() where u.id = $1").bind(user).fetch_optional(&mut *tx.c).await?.ok_or_else(|| crate::error::not_found("person")) }
