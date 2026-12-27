//! A person's open tasks, and giving them a time: planned work in their own calendar, or a new due date.
use super::{rules, suggest, util::*};
use crate::{boards::search, ctx::{App, Ctx}, error::{Result, field}};
use axum::{Json, Router, extract::Path, http::StatusCode, routing::{get, post, put}};
use chrono::{DateTime, NaiveDate, TimeDelta, Utc};
use keystead_core::caps::{Access, Module};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/time/tasks", get(list_h)).route("/time/tasks/{id}/plan", post(plan_h)).route("/time/tasks/{id}/due", put(due_h)).route("/time/tasks/{id}/done", post(done_h)) }

/// Open tasks the caller or a team of theirs is on. Those without planned time ahead come first, then by date.
async fn list_h(ctx: Ctx) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Time, Access::Read)?; let work = search::my_work(&mut tx).await?;
    type Ahead = (Uuid, Option<DateTime<Utc>>, NaiveDate, i64);
    let ahead: Vec<Ahead> = sqlx::query_as("select item_id, min(started_at), min(date), sum(minutes)::bigint from time_entries where user_id = cur_user() and item_id is not null and status = 'planned' and deleted_at is null and coalesce(ended_at > now(), date >= person_date(cur_user(), now())) group by 1").fetch_all(&mut *tx.c).await?;
    let ahead: HashMap<Uuid, Ahead> = ahead.into_iter().map(|a| (a.0, a)).collect(); let mut out: Vec<Value> = vec![];
    for k in ["overdue", "today", "this_week", "next_week", "later", "no_date"] {
        for i in work["buckets"][k].as_array().into_iter().flatten() {
            let plan = id(&i["id"]).and_then(|i| ahead.get(&i));
            out.push(json!({"id": i["id"], "key": i["key"], "name": i["name"], "board_id": i["board_id"], "board_name": i["board_name"], "url": format!("/boards/{}?item={}", i["board_id"].as_str().unwrap_or_default(), i["id"].as_str().unwrap_or_default()),
                "due": i["date"], "overdue": k == "overdue", "can_set_due": i["can_set_date"], "planned_date": plan.map(|p| p.2), "planned_start": plan.and_then(|p| p.1), "planned_minutes": plan.map_or(0, |p| p.3)}));
        }
    }
    out.sort_by_key(|i| !i["planned_date"].is_null()); let open = out.iter().filter(|i| i["planned_date"].is_null()).count();
    Ok(Json(json!({"total": out.len(), "unplanned": open, "data": out})))
}

#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Plan { start: DateTime<Utc>, end: Option<DateTime<Utc>>, minutes: Option<i64>, note: Option<String> }
/// Planned work on a task, for the caller: an hour unless they say otherwise. It counts nowhere until it is confirmed.
async fn plan_h(ctx: Ctx, Path(item): Path<Uuid>, Json(b): Json<Plan>) -> Result<(StatusCode, Json<Value>)> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Time, Access::Write)?; crate::boards::items::fetch(&mut tx, item).await?;
    let end = b.end.unwrap_or(b.start + TimeDelta::minutes(b.minutes.unwrap_or(60).clamp(0, 44_640))); if end <= b.start { return field("end", "The end must be after the start"); }
    let tz = rules::zone(&mut tx, ctx.user).await?; let mut row = Map::from_iter([("item_id".to_string(), json!(item)), ("status".to_string(), json!("planned")), ("started_at".to_string(), json!(b.start)), ("ended_at".to_string(), json!(end))]);
    if let Some(n) = b.note.filter(|n| !n.trim().is_empty()) { row.insert("note".into(), json!(n)); }
    let made = suggest::write(&mut tx, ctx.user, row, None, tz).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(json!({"planned": made}))))
}

#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Due { date: NaiveDate }
/// Moves the date a task is due, with the rights the caller has on its board.
async fn due_h(ctx: Ctx, Path(item): Path<Uuid>, Json(b): Json<Due>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let v = search::set_due(&mut tx, item, b.date).await?; tx.commit().await?; Ok(Json(v)) }
/// Whoever logs the last hour of a task can finish it there and then.
async fn done_h(ctx: Ctx, Path(item): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let v = search::set_done(&mut tx, item).await?; tx.commit().await?; Ok(Json(v)) }
