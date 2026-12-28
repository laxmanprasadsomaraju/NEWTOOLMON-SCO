//! Items that create themselves on a calendar: `recurring_rules` of kind `item`.
use super::items;
use crate::{ctx::{App, Tx, Who}, error::{Error, Result, field}, platform::{self, notify::{self, Notice}}};
use chrono::NaiveDate;
use keystead_core::recur;
use serde_json::{Map, Value, json};
use uuid::Uuid;

/// Save-time check. The rule later creates items unattended, so whoever saves it must be able to create them now.
pub async fn check(tx: &mut Tx, body: &mut Map<String, Value>, old: Option<&Value>) -> Result<()> {
    let get = |k: &str| body.get(k).or_else(|| old.and_then(|o| o.get(k))).cloned().unwrap_or_default();
    if get("kind") != "item" { return Ok(()); }
    let rule = get("rrule");
    if !rule.is_null() { recur::next_date(&rule, chrono::Utc::now().date_naive()).map_err(|m| Error::Field { field: "rrule".into(), message: m })?; }
    let mut fixed = None;
    // "Monthly" from the 31st means month ends. Without the day it would stick at the 28th after February.
    if matches!(rule["freq"].as_str(), Some("monthly" | "yearly")) && rule["day"].is_null() && let Some(d) = get("next_run").as_str().and_then(|s| s.parse::<NaiveDate>().ok()) {
        let mut r = rule.clone(); r["day"] = chrono::Datelike::day(&d).into(); fixed = Some(r);
    }
    let t = get("template");
    let Some(board) = t["board_id"].as_str().and_then(|s| s.parse::<Uuid>().ok()) else { return field("template", "Choose a board") };
    if !t["name"].as_str().is_some_and(|n| !n.trim().is_empty()) { return field("template", "Name the item"); }
    if let Some(r) = fixed { body.insert("rrule".into(), r); }
    platform::need_board_editor(tx, board).await
}

pub async fn run_due(app: &App) -> Result<()> { while one(app).await? {} Ok(()) }

type Rule = (Uuid, Uuid, String, Value, Value, NaiveDate, Option<NaiveDate>, Option<Uuid>, NaiveDate);
async fn one(app: &App) -> Result<bool> {
    let mut c = Tx::all_orgs(&app.pool).await?;
    let row: Option<Rule> = sqlx::query_as("select r.id, r.org_id, r.name, r.template, r.rrule, r.next_run, r.end_date, r.created_by, (now() at time zone o.timezone)::date from recurring_rules r join orgs o on o.id = r.org_id
        where r.kind = 'item' and r.active and r.deleted_at is null and r.next_run <= (now() at time zone o.timezone)::date and not org_held(r.org_id, case when pg_input_is_valid(r.template->>'board_id', 'uuid') then (r.template->>'board_id')::uuid end) order by r.next_run limit 1 for update of r skip locked").fetch_optional(&mut *c).await?;
    let Some((id, org, name, template, rule, due, end, by, today)) = row else { return Ok(false) };
    let mut tx = super::worker::enter(c, Who::system(org, "system")).await?;
    // After downtime the rule makes one item and moves on, rather than one for every day missed.
    let mut next = due;
    let mut alive = true;
    while next <= today { match recur::next_date(&rule, next) { Ok(d) => next = d, Err(_) => { alive = false; break; } } }
    alive &= end.is_none_or(|e| next <= e);
    if end.is_none_or(|e| due <= e) {
        sqlx::query("savepoint item").execute(&mut *tx.c).await?;
        if let Err(e) = make(&mut tx, id, &template, by, due).await {
            sqlx::query("rollback to savepoint item").execute(&mut *tx.c).await?;
            tx.who = Who::system(org, "system");
            let (status, _, message, _) = e.parts();
            if status.is_server_error() { return Err(e); }
            // The board is gone or the author lost access: it won't fix itself.
            alive = false;
            if let (Some(u), Some(b)) = (by, template["board_id"].as_str().and_then(|s| s.parse().ok())) { notify::notify(&mut tx, &[u], Notice { kind: "automation", title: &format!("Recurring item \"{name}\" stopped"), body: Some(&message), object_type: "board", object_id: b }).await?; }
        }
    }
    sqlx::query("update recurring_rules set next_run = $2, active = $3, last_run_at = now(), runs = runs + 1 where id = $1").bind(id).bind(next).bind(alive).execute(&mut *tx.c).await?;
    tx.commit().await?;
    Ok(true)
}
async fn make(tx: &mut Tx, rule: Uuid, t: &Value, by: Option<Uuid>, due: NaiveDate) -> Result<()> {
    let who = crate::agents::later::behind(tx, by, "recurring_rules", rule).await?.ok_or_else(|| Error::Bad("Whoever set this up has left".into()))?;
    let board = t["board_id"].as_str().and_then(|s| s.parse().ok()).ok_or_else(|| Error::Bad("No board".into()))?;
    let name = t["name"].as_str().unwrap_or("").replace("{today}", &due.to_string());
    let mut body = json!({"name": name, "cells": t.get("cells").filter(|c| c.is_object()).cloned().unwrap_or_else(|| json!({}))});
    if t["group_id"].is_string() { body["group_id"] = t["group_id"].clone(); }
    let me = platform::become_who(tx, who).await?;
    let made = items::create(tx, board, body).await?;
    platform::become_who(tx, me).await?;
    if let Some(item) = made["id"].as_str().and_then(|s| s.parse().ok()) { crate::business::cover::made_by_rule(tx, rule, item).await?; }
    Ok(())
}
