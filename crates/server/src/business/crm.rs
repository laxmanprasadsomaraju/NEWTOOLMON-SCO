//! Rules for deals, their stages, and projects.
use super::util::*;
use crate::{ctx::Tx, error::{Error, Result, field}};
use chrono::{Datelike, Utc};
use keystead_core::money;
use rust_decimal::Decimal;
use serde_json::{Value, json};
use uuid::Uuid;

/// Keeps pipeline, stage, probability and closing date telling the same story.
pub async fn deal(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    currency(b, "currency")?; range(b, "probability", 0, 100)?;
    let new_pipeline = changes(b, old, "pipeline_id");
    if (old.is_none() || new_pipeline) && !changes(b, old, "stage_id") {
        if old.is_none() && !b.contains_key("pipeline_id") {
            let p: Option<Uuid> = sqlx::query_scalar("select id from pipelines where deleted_at is null order by is_default desc, created_at limit 1").fetch_optional(&mut *tx.c).await?;
            if let Some(p) = p { b.insert("pipeline_id".into(), json!(p)); }
        }
        let first: Option<Uuid> = sqlx::query_scalar("select id from deal_stages where pipeline_id = $1 and deleted_at is null order by kind <> 'open', position limit 1").bind(b.get("pipeline_id").and_then(id)).fetch_optional(&mut *tx.c).await?;
        b.insert("stage_id".into(), json!(first));
    }
    if changes(b, old, "stage_id") && let Some(stage) = b.get("stage_id").and_then(id) {
        let (pipeline, kind, probability): (Uuid, String, i32) = sqlx::query_as("select pipeline_id, kind, probability from deal_stages where id = $1").bind(stage).fetch_one(&mut *tx.c).await?;
        if new_pipeline && id(&b["pipeline_id"]) != Some(pipeline) { return field("stage_id", "That stage belongs to another pipeline"); }
        b.insert("pipeline_id".into(), json!(pipeline));
        let was = match old.and_then(|o| id(&o["stage_id"])) { Some(s) => sqlx::query_scalar::<_, String>("select kind from deal_stages where id = $1").bind(s).fetch_optional(&mut *tx.c).await?, None => None };
        if kind == "open" {
            b.insert("closed_at".into(), Value::Null);
            if was.as_deref() == Some("lost") && !b.contains_key("lost_reason") { b.insert("lost_reason".into(), Value::Null); }
            if !changes(b, old, "probability") { b.insert("probability".into(), json!(probability)); }
        } else {
            if was.as_deref() != Some(kind.as_str()) { b.insert("closed_at".into(), json!(Utc::now())); }
            b.insert("probability".into(), json!(if kind == "won" { 100 } else { 0 }));
        }
    }
    let o = org(tx).await?;
    if old.is_none() && !b.contains_key("currency") { b.insert("currency".into(), o.base.into()); }
    if old.is_none() && !b.contains_key("owner_id") && let Some(u) = tx.who.user { b.insert("owner_id".into(), json!(u)); }
    if old.is_none() || changes(b, old, "value") || changes(b, old, "currency") {
        let cur = after(b, old, "currency").as_str().map(str::to_string);
        // Without a published rate the deal counts one to one; reports say so.
        let rate = fx(tx, cur.as_deref(), o.today).await?.unwrap_or(Decimal::ONE);
        let v = money::to_base(money::round2(dec(after(b, old, "value")).unwrap_or_default()), rate).ok_or_else(|| Error::Field { field: "value".into(), message: "The amount is too large".into() })?;
        b.insert("value_base".into(), json!(v.to_string()));
    }
    Ok(())
}
/// An accepted offer wins its deal, unless someone already closed it or the pipeline has no won stage.
pub async fn win(tx: &mut Tx, doc: Uuid) -> Result<()> {
    let won: Option<(Uuid, Uuid)> = sqlx::query_as("select d.id, w.id from documents o join deals d on d.id = o.deal_id and d.deleted_at is null and d.closed_at is null
        join lateral (select id from deal_stages s where s.pipeline_id = d.pipeline_id and s.kind = 'won' and s.deleted_at is null order by position limit 1) w on true where o.id = $1").bind(doc).fetch_optional(&mut *tx.c).await?;
    if let Some((deal, stage)) = won { system_update(tx, "deals", deal, json!({"stage_id": stage, "probability": 100, "closed_at": Utc::now()})).await?; }
    Ok(())
}
/// A new exchange rate changes what open deals in that currency are worth.
pub async fn revalue(tx: &mut Tx, rate: Uuid) -> Result<()> {
    sqlx::query("update deals d set value_base = round(d.value * fx_rate(d.currency, org_today()), 2) where d.closed_at is null and d.deleted_at is null and d.currency = (select currency from exchange_rates where id = $1) and fx_rate(d.currency, org_today()) is not null").bind(rate).execute(&mut *tx.c).await?;
    Ok(())
}

pub async fn stage(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    range(b, "probability", 0, 100)?;
    if let Some(o) = old && (changes(b, old, "kind") || changes(b, old, "pipeline_id")) && let Some(s) = id(&o["id"]) { stage_in_use(tx, s).await?; }
    Ok(())
}
pub async fn stage_in_use(tx: &mut Tx, stage: Uuid) -> Result<()> {
    let n: i64 = sqlx::query_scalar("select count(*) from deals where stage_id = $1 and deleted_at is null").bind(stage).fetch_one(&mut *tx.c).await?;
    if n > 0 { return Err(Error::Conflict(format!("Move the {n} deal{} in this stage first", if n == 1 { "" } else { "s" }))); }
    Ok(())
}

pub async fn project(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    currency(b, "currency")?; in_order(b, old, "start_date", "due_date")?;
    super::caps::before_write(tx, b, old)?; range(b, "budget_hours", 0, 10_000_000)?; range(b, "budget_amount", 0, 999_999_999_999)?;
    if changes(b, old, "board_id") && let Some(board) = b.get("board_id").and_then(id) {
        // Time on a board is booked to its project, so a board can only have one.
        let taken: Option<String> = sqlx::query_scalar("select name from projects where board_id = $1 and deleted_at is null and id is distinct from $2 limit 1").bind(board).bind(old.and_then(|o| id(&o["id"]))).fetch_optional(&mut *tx.c).await?;
        if let Some(n) = taken { return field("board_id", format!("That board already belongs to {n}")); }
    }
    if changes(b, old, "status") { let done = text(b, "status") == Some("completed"); b.insert("completed_at".into(), if done { json!(Utc::now()) } else { Value::Null }); }
    if old.is_none() { let year = org(tx).await?.today.year(); b.insert("number".into(), next_number(tx, "projects", None, "PRJ", year).await?.into()); }
    Ok(())
}
