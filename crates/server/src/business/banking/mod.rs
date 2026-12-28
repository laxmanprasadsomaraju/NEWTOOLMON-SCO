//! The organisation's accounts: statements people upload, what their lines pay for, and payments they prepare for the bank.
//!
//! Nothing here talks to a bank. A line becomes a payment only when somebody confirms it, and it does so through the same
//! code as a payment entered by hand.
pub mod details; pub mod lines; pub mod runs;
use super::util::*;
use crate::{ctx::{App, Ctx, Tx}, error::{Error, Result, field}, security};
use axum::{Json, Router, extract::DefaultBodyLimit, routing::{delete, get, post, put}};
use hmac::{Hmac, Mac};
use keystead_core::{bank::iban, caps::{Access, Module}};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new()
        .route("/bank/accounts", get(accounts_h)).route("/bank/settings", get(settings_h).put(set_settings_h))
        .route("/bank/accounts/{id}/preview", post(lines::preview_h).layer(DefaultBodyLimit::max(BODY))).route("/bank/accounts/{id}/import", post(lines::import_h).layer(DefaultBodyLimit::max(BODY)))
        .route("/bank/imports", get(lines::imports_h)).route("/bank/imports/{id}", delete(lines::forget_h))
        .route("/bank/lines", get(lines::list_h)).route("/bank/confirm", post(lines::confirm_many_h))
        .route("/bank/lines/{id}/candidates", get(lines::candidates_h)).route("/bank/lines/{id}/confirm", post(lines::confirm_h)).route("/bank/lines/{id}/expense", post(lines::expense_h))
        .route("/bank/lines/{id}/ignore", post(lines::ignore_h)).route("/bank/lines/{id}/undo", post(lines::undo_h))
        .route("/bank-details", get(details::list_h)).route("/bank-details/{kind}/{id}", get(details::get_h).put(details::put_h).delete(details::remove_h))
        .route("/payment-runs", get(runs::list_h).post(runs::create_h)).route("/payment-runs/due", get(runs::due_h)).route("/payment-runs/{id}", get(runs::get_h).put(runs::replace_h))
        .route("/payment-runs/{id}/submit", post(runs::submit_h)).route("/payment-runs/{id}/approve", post(runs::approve_h)).route("/payment-runs/{id}/send-back", post(runs::send_back_h)).route("/payment-runs/{id}/cancel", post(runs::cancel_h))
        .route("/payment-runs/{id}/file", get(runs::file_h)).route("/payment-runs/{id}/paid", put(runs::paid_h))
}
/// A file of the largest size, written as base64 in JSON.
const BODY: usize = 12 * 1024 * 1024;

pub(super) fn reads(tx: &Tx) -> Result<()> { tx.who.need(Module::Finance, Access::Read)?; whole(tx) }
pub(super) fn writes(tx: &Tx) -> Result<()> { tx.who.need(Module::Finance, Access::Write)?; whole(tx) }
fn whole(tx: &Tx) -> Result<()> { if tx.who.limited() { Err(Error::Forbidden("Bank accounts belong to the whole organisation, and you see part of it".into())) } else { Ok(()) } }
/// The same account always has the same mark, and the mark says nothing without the server's key.
pub fn mark(app: &App, iban: &str) -> String { let mut m = Hmac::<sha2::Sha256>::new_from_slice(&app.key).expect("any length works"); m.update(b"iban:"); m.update(iban.as_bytes()); hex::encode(&m.finalize().into_bytes()[..16]) }

// ── accounts and rules ──
pub async fn account_rules(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    whole(tx)?; if tx.who.agent.is_some() { return Err(Error::Forbidden("Only a person adds or changes the organisation's bank accounts".into())); }
    currency(b, "currency")?; if text(b, "name").is_some_and(|n| n.trim().is_empty()) { return field("name", "Give the account a name"); }
    if old.is_none() && text(b, "currency").is_none_or(str::is_empty) { b.insert("currency".into(), org(tx).await?.base.into()); }
    if let Some(i) = text(b, "iban").map(str::to_string) { if i.trim().is_empty() { b.insert("iban".into(), Value::Null); } else { match iban::check(&i) { Ok(i) => { b.insert("iban".into(), i.into()); } Err(e) => return field("iban", e) } } }
    if let Some(i) = text(b, "bic").map(str::to_string) { if i.trim().is_empty() { b.insert("bic".into(), Value::Null); } else { match iban::check_bic(&i) { Ok(i) => { b.insert("bic".into(), i.into()); } Err(e) => return field("bic", e) } } }
    if changes(b, old, "currency") && let Some(a) = old.and_then(|o| id(&o["id"])) { let used: bool = sqlx::query_scalar("select exists (select 1 from bank_lines where account_id = $1 and deleted_at is null)").bind(a).fetch_one(&mut *tx.c).await?; if used { return Err(Error::Conflict("Statements were taken in for this account, so its currency is fixed".into())); } }
    Ok(())
}
pub async fn account_saved(tx: &mut Tx, account: Uuid, old: Option<&Value>) -> Result<()> {
    sqlx::query("update bank_accounts set is_default = false where id <> $1 and is_default and (select is_default from bank_accounts where id = $1)").bind(account).execute(&mut *tx.c).await?;
    let new: Value = sqlx::query_scalar("select to_jsonb(a) from bank_accounts a where id = $1").bind(account).fetch_one(&mut *tx.c).await?;
    if old.is_none_or(|o| ["iban", "bic", "holder"].iter().any(|k| o[*k] != new[*k])) { let hint = |v: &Value| v["iban"].as_str().map(iban::mask); security::log::add(tx, if old.is_none() { "bank_account_added" } else { "bank_account_changed" }, "bank_account", Some(account), new["name"].as_str().unwrap_or_default(), json!({"from": old.and_then(hint), "to": hint(&new)})); } Ok(())
}
pub async fn account_deletable(tx: &mut Tx, account: Uuid) -> Result<()> {
    if tx.who.agent.is_some() { return Err(Error::Forbidden("Only a person removes a bank account".into())); }
    let used: bool = sqlx::query_scalar("select exists (select 1 from payment_runs where account_id = $1 and deleted_at is null and status in ('draft','waiting','approved')) or exists (select 1 from bank_lines where account_id = $1 and deleted_at is null and status = 'matched')").bind(account).fetch_one(&mut *tx.c).await?;
    if used { Err(Error::Conflict("Payments were matched or prepared on this account. Switch it off instead.".into())) } else { Ok(()) }
}
/// Saved words are a person's decision, so an agent can't teach them.
pub fn rule_rules(tx: &Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    whole(tx)?; if tx.who.agent.is_some() { return Err(Error::Forbidden("Only a person decides what a text on a statement means from now on".into())); }
    if let Some(c) = text(b, "contains").map(|c| c.split_whitespace().collect::<Vec<_>>().join(" ")) { if keystead_core::bank::squash(&c).len() < 3 { return field("contains", "Use at least three letters or digits, or it would fit almost every line"); } b.insert("contains".into(), c.into()); }
    if after(b, old, "company_id").is_null() && after(b, old, "category").as_str().is_none_or(|c| c.trim().is_empty()) { return field("company_id", "Say whose lines these are, or which category they get"); } Ok(())
}

async fn accounts_h(ctx: Ctx) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; reads(&tx)?;
    let rows: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', a.id, 'name', a.name, 'iban', a.iban, 'currency', a.currency, 'is_default', a.is_default, 'active', a.active, 'open', (select count(*) from bank_lines l where l.account_id = a.id and l.status = 'open' and l.deleted_at is null), 'last_line', (select max(l.booked_on) from bank_lines l where l.account_id = a.id and l.deleted_at is null),
        'balance', i.closing, 'balance_on', i.closing_on) from bank_accounts a left join lateral (select closing, closing_on from bank_imports i where i.account_id = a.id and i.closing is not null and i.deleted_at is null order by closing_on desc, created_at desc limit 1) i on true where a.deleted_at is null order by a.active desc, a.is_default desc, a.name").fetch_all(&mut *tx.c).await?;
    // Our own number is on every invoice; an agent has no use for it all the same.
    let hide = tx.who.agent.is_some(); let rows: Vec<Value> = rows.into_iter().map(|mut r| { if hide { r["iban"] = json!(r["iban"].as_str().map(iban::mask)); } r }).collect(); Ok(Json(json!({"data": rows})))
}

// ── settings ──
pub(super) async fn alone(tx: &mut Tx) -> Result<bool> { Ok(sqlx::query_scalar("select pay_alone from orgs where id = cur_org()").fetch_one(&mut *tx.c).await?) }
async fn settings_h(ctx: Ctx) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; reads(&tx)?; Ok(Json(json!({"second_approver": !alone(&mut tx).await?, "can_change": tx.who.admin().is_ok()}))) }
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Set { second_approver: bool }
async fn set_settings_h(ctx: Ctx, Json(b): Json<Set>) -> Result<Json<Value>> {
    { let mut tx = ctx.tx().await?; tx.who.admin()?; if tx.who.agent.is_some() { return Err(Error::Forbidden("Only a person changes who has to approve payments".into())); }
      if alone(&mut tx).await? == b.second_approver { sqlx::query("update orgs set pay_alone = $1 where id = cur_org()").bind(!b.second_approver).execute(&mut *tx.c).await?; let org = tx.who.org; security::log::add(&mut tx, if b.second_approver { "payments_need_second_person" } else { "payments_by_one_person" }, "org", Some(org), "Payment runs", json!({})); }
      tx.commit().await?; }
    settings_h(ctx).await
}
