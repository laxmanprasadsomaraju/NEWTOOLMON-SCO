//! Timelines on a board: critical path, baselines, and moving dependent work when dates change.
use super::{links, model::*};
use crate::{ctx::{Ctx, Tx}, error::{Result, bad, field}, events::{self, Ev}};
use axum::{Json, extract::Path, http::StatusCode};
use keystead_core::{columns::ColumnType as T, schedule::{Calendar, Dep, Edge, Mode, Task, critical_path, shift}, value::parse_date};
use serde_json::{Value, json};
use std::collections::HashMap;
use uuid::Uuid;

fn edges_of(b: &Board, r: &Row) -> Vec<Edge<Uuid>> {
    b.scope(r.parent_id.is_some()).filter(|c| c.ty == T::Dependency).flat_map(|c| r.cell(&c.key).as_array().into_iter().flatten()).filter_map(|d| Some(Edge { from: uid(&d["id"])?, to: r.id, kind: d["type"].as_str().and_then(Dep::parse).unwrap_or(Dep::FS), lag: d["lag"].as_i64().unwrap_or(0) })).collect()
}
async fn rows(tx: &mut Tx, b: &Board) -> Result<Vec<Row>> { Ok(sqlx::query_as(&format!("select {ROW} from items t left join groups g on g.id = t.group_id where t.board_id = $1 and t.deleted_at is null and t.archived_at is null order by g.position, t.position, t.seq")).bind(b.id).fetch_all(&mut *tx.c).await?) }
/// Every dependency on the board, for loop checks.
pub async fn edges(tx: &mut Tx, b: &Board) -> Result<Vec<Edge<Uuid>>> { Ok(rows(tx, b).await?.iter().flat_map(|r| edges_of(b, r)).collect()) }

fn task(b: &Board, r: &Row) -> Option<Task<Uuid>> {
    let (s, e) = b.dates(r.parent_id.is_some())?; let v = r.cell(&s.key);
    let at = |v: &Value, k: &str| v[k].as_str().and_then(parse_date);
    let (start, end) = if s.ty == T::Timeline { (at(v, "start")?, at(v, "end")?) } else { let a = at(v, "date"); let z = e.and_then(|e| at(r.cell(&e.key), "date")); (a.or(z)?, z.or(a)?) };
    Some(Task { id: r.id, start, end: end.max(start) })
}
async fn calendar(tx: &mut Tx, b: &Board) -> Result<Calendar> { Ok(if b.settings["skip_weekends"] == true { Clock::load(tx).await?.env.calendar } else { Calendar::every_day() }) }

/// Called after an item's cells change: moves what depends on it when the board asks for that.
pub async fn follow(tx: &mut Tx, b: &Board, row: &Row, cells: &[(String, Value)]) -> Result<()> {
    let mode = match b.settings["dependency_mode"].as_str() { Some("strict") => Mode::Strict, Some("flexible") => Mode::Flexible, _ => return Ok(()) };
    let sub = row.parent_id.is_some();
    let dated = b.dates(sub).is_some_and(|(s, e)| cells.iter().any(|(k, _)| *k == s.key || e.is_some_and(|e| *k == e.key)));
    // A new dependency moves this item into line behind each predecessor.
    let preds: Vec<Uuid> = cells.iter().filter(|(k, _)| b.col(sub, k).is_some_and(|c| c.ty == T::Dependency)).flat_map(|(_, v)| ids(v)).collect();
    if dated || !preds.is_empty() { run(tx, b, preds.into_iter().chain(dated.then_some(row.id)).collect(), mode).await?; }
    Ok(())
}
/// Pushes everything after `item` so its dependencies hold, whatever the board's setting. Returns how many moved.
pub async fn shift_dependents(tx: &mut Tx, item: Uuid) -> Result<usize> { let b = super::items::board_for(tx, item).await?; b.need_items()?; let mode = if b.settings["dependency_mode"] == "strict" { Mode::Strict } else { Mode::Flexible }; run(tx, &b, vec![item], mode).await }
async fn run(tx: &mut Tx, b: &Board, changed: Vec<Uuid>, mode: Mode) -> Result<usize> {
    let cal = calendar(tx, b).await?; let mut moved = 0;
    for id in changed {
        let all = rows(tx, b).await?;
        let edges: Vec<_> = all.iter().flat_map(|r| edges_of(b, r)).collect();
        if !edges.iter().any(|e| e.from == id) { continue; }
        let tasks: Vec<_> = all.iter().filter_map(|r| task(b, r)).collect();
        let by: HashMap<Uuid, &Row> = all.iter().map(|r| (r.id, r)).collect();
        for t in shift(&tasks, &edges, id, mode, cal) {
            let Some(r) = by.get(&t.id) else { continue }; let Some((s, e)) = b.dates(r.parent_id.is_some()) else { continue };
            let keep = |k: &str, d: String| { let mut v = r.cell(k).clone(); if v.is_object() { v["date"] = d.into(); v } else { json!({"date": d}) } };
            let cells = match (s.ty, e) { (T::Timeline, _) => vec![(s.key.clone(), json!({"start": t.start.to_string(), "end": t.end.to_string()}))], (_, Some(e)) => vec![(s.key.clone(), keep(&s.key, t.start.to_string())), (e.key.clone(), keep(&e.key, t.end.to_string()))], _ => vec![(s.key.clone(), keep(&s.key, t.start.to_string()))] };
            links::set_cells(tx, b, r, cells).await?; moved += 1;
        }
    }
    Ok(moved)
}

pub async fn schedule_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let b = Board::load(&mut tx, id).await?;
    let hidden = |sub| b.dates(sub).is_none_or(|(s, e)| !s.visible || e.is_some_and(|e| !e.visible));
    let all: Vec<Row> = rows(&mut tx, &b).await?.into_iter().filter(|r| !hidden(r.parent_id.is_some())).collect();
    let tasks: Vec<_> = all.iter().filter_map(|r| task(&b, r)).collect();
    let on: HashMap<Uuid, &Task<Uuid>> = tasks.iter().map(|t| (t.id, t)).collect();
    let edges: Vec<_> = all.iter().filter(|r| b.scope(r.parent_id.is_some()).filter(|c| c.ty == T::Dependency).all(|c| c.visible)).flat_map(|r| edges_of(&b, r)).filter(|e| on.contains_key(&e.from) && on.contains_key(&e.to)).collect();
    let cal = calendar(&mut tx, &b).await?;
    let plan = match critical_path(&tasks, &edges, cal) { Ok(p) => p, Err(_) => return bad("Some dependencies on this board form a loop") };
    // Without dependencies every last-ending task would be "critical", which tells nobody anything.
    let tied: std::collections::HashSet<Uuid> = edges.iter().flat_map(|e| [e.from, e.to]).collect();
    let by: HashMap<Uuid, _> = plan.into_iter().map(|p| (p.id, p)).collect();
    let items: Vec<Value> = all.iter().filter_map(|r| { let (t, p) = (on.get(&r.id)?, by.get(&r.id)?); Some(json!({"id": r.id, "name": r.name, "key": r.key(&b), "group_id": r.group_id, "parent_id": r.parent_id, "start": t.start, "end": t.end, "slack": p.slack, "critical": p.critical && tied.contains(&r.id)})) }).collect();
    Ok(Json(json!({"items": items, "edges": edges.iter().map(|e| json!({"from": e.from, "to": e.to, "type": e.kind.key(), "lag": e.lag})).collect::<Vec<_>>()})))
}

pub async fn baselines_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let b = Board::load(&mut tx, id).await?;
    if b.cols.iter().any(|c| !c.visible && matches!(c.ty, T::Date | T::Timeline)) { return Ok(Json(json!({"data": [], "total": 0}))); } // a snapshot can't be partly hidden
    let v: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', id, 'name', name, 'created_at', created_at, 'created_by', created_by, 'snapshot', snapshot) from baselines where board_id = $1 and deleted_at is null order by created_at desc").bind(id).fetch_all(&mut *tx.c).await?;
    Ok(Json(json!({"total": v.len(), "data": v})))
}
pub async fn baseline_h(ctx: Ctx, Path(id): Path<Uuid>, Json(body): Json<Value>) -> Result<(StatusCode, Json<Value>)> {
    let mut tx = ctx.tx().await?; let b = Board::load(&mut tx, id).await?; b.need_items()?;
    if b.cols.iter().any(|c| !c.visible && matches!(c.ty, T::Date | T::Timeline)) { return Err(crate::error::Error::Forbidden("This board has dates you can't see, so you can't take a baseline of it".into())); }
    let Some(name) = text_of(&object(body)?, "name", 200)? else { return field("name", "Name this baseline") };
    let items: Vec<Value> = rows(&mut tx, &b).await?.iter().filter_map(|r| task(&b, r).map(|t| json!({"id": r.id, "name": r.name, "start": t.start, "end": t.end}))).collect();
    if items.is_empty() { return bad("Give items dates before taking a baseline"); }
    let (bid, v): (Uuid, Value) = sqlx::query_as("insert into baselines (board_id, name, snapshot) values ($1,$2,$3) returning id, jsonb_build_object('id', id, 'name', name, 'created_at', created_at, 'created_by', created_by, 'snapshot', snapshot)").bind(id).bind(&name).bind(json!({"items": items})).fetch_one(&mut *tx.c).await?;
    events::emit(&mut tx, Ev { verb: "created", object_type: "baseline", object_id: bid, board_id: Some(id), title: Some(&name), data: json!({}) }).await?;
    tx.commit().await?; Ok((StatusCode::CREATED, Json(v)))
}
