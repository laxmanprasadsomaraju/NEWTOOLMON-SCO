//! A task from nothing but its name: which board, which column says who and which says when is worked out here, for people, agents and scripts alike.
use super::{items, model::*, search::open_boards};
use crate::{ctx::{Ctx, Tx}, error::{Error, Result, field, not_found}};
use axum::{Json, http::StatusCode};
use chrono::NaiveDate;
use keystead_core::{caps::{Access, Module}, columns::ColumnType as T};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use uuid::Uuid;

/// A locked column is filled by the owners of a board only.
fn fills(b: &Board, c: &Column) -> bool { !c.locked || b.level == Level::Owner }
/// The column that names who does it, and the one that says until when.
fn who(b: &Board) -> Option<&Column> { b.seen(false).find(|c| c.ty == T::People && fills(b, c)) }
fn when(b: &Board) -> Option<&Column> { let (s, e) = b.dates(false)?; let c = e.unwrap_or(s); (c.visible && fills(b, c)).then_some(c) }

/// Where the caller may add tasks: where they last did first, then by name. Boards of finished projects come last.
async fn places(tx: &mut Tx) -> Result<Vec<Value>> {
    tx.who.need(Module::Work, Access::Read)?;
    let boards: Vec<Board> = open_boards(tx).await?.into_values().filter(|b| b.need_items().is_ok()).collect(); let ids: Vec<Uuid> = boards.iter().map(|b| b.id).collect();
    let last: HashMap<Uuid, chrono::DateTime<chrono::Utc>> = sqlx::query_as("select board_id, max(created_at) from items where created_by = $1 and board_id = any($2) and deleted_at is null group by 1").bind(tx.who.user).bind(&ids).fetch_all(&mut *tx.c).await?.into_iter().collect();
    type P = (Uuid, Uuid, String, String, Option<String>); let mut projects: HashMap<Uuid, P> = HashMap::new();
    if tx.who.can(Module::Projects, Access::Read) {
        let l: Vec<P> = sqlx::query_as("select p.board_id, p.id, p.name, p.status, c.name from projects p left join companies c on c.id = p.company_id and c.deleted_at is null and $2 where p.board_id = any($1) and p.deleted_at is null order by p.status in ('completed', 'cancelled'), p.created_at desc, p.id").bind(&ids).bind(tx.who.can(Module::Crm, Access::Read)).fetch_all(&mut *tx.c).await?;
        for p in l { projects.entry(p.0).or_insert(p); }
    }
    let mut out: Vec<_> = boards.iter().map(|b| { let p = projects.get(&b.id); (p.is_some_and(|p| matches!(p.3.as_str(), "completed" | "cancelled")), std::cmp::Reverse(last.get(&b.id).copied()), b.name.to_lowercase(), b.id,
        json!({"board_id": b.id, "name": b.name, "project": p.map(|p| json!({"id": p.1, "name": p.2, "client": p.4})), "people": who(b).is_some(), "date": when(b).is_some(), "last_used": last.get(&b.id)})) }).collect();
    out.sort_by(|a, b| (a.0, a.1, &a.2, a.3).cmp(&(b.0, b.1, &b.2, b.3))); Ok(out.into_iter().map(|x| x.4).collect())
}
pub async fn places_h(ctx: Ctx) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; Ok(Json(json!({"data": places(&mut tx).await?}))) }

#[derive(Deserialize)] #[serde(deny_unknown_fields)]
pub struct New { name: String, board_id: Option<Uuid>, project_id: Option<Uuid>, due: Option<NaiveDate>, /** Whoever adds it, unless somebody else is named; an empty list leaves it open. */ people: Option<Vec<Uuid>> }
pub async fn create(tx: &mut Tx, n: New) -> Result<Value> {
    tx.who.need(Module::Work, Access::Read)?; let name = n.name.trim(); if name.is_empty() { return field("name", "Say what there is to do"); }
    let at = match (n.board_id, n.project_id) {
        (Some(b), _) => b,
        (None, Some(p)) => { tx.who.need(Module::Projects, Access::Read)?; match sqlx::query_scalar::<_, Option<Uuid>>("select board_id from projects where id = $1 and deleted_at is null").bind(p).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("project"))? { Some(b) => b, None => return field("project_id", "This project has no board for tasks yet") } }
        // Nothing said: where they last added one, or the only place there is.
        (None, None) => { let l = places(tx).await?; match l.first().filter(|p| l.len() == 1 || !p["last_used"].is_null()).and_then(|p| p["board_id"].as_str()?.parse().ok()) { Some(b) => b, None => return field("board_id", if l.is_empty() { "There is no board you can add tasks to yet" } else { "Say on which board or project" }) } }
    };
    let b = Board::load(tx, at).await?; let mut cells = Map::new();
    if let Some(d) = n.due { match when(&b) { Some(c) if c.ty == T::Timeline => { cells.insert(c.key.clone(), json!({"start": d, "end": d})); } Some(c) => { cells.insert(c.key.clone(), json!({"date": d})); } None => return field("due", format!("{} has no date column", b.name)) } }
    let asked = n.people.is_some(); let people = n.people.unwrap_or_else(|| tx.who.user.into_iter().collect());
    if !people.is_empty() { match who(&b) { Some(c) => { cells.insert(c.key.clone(), people.iter().map(|p| json!({"id": p})).collect()); } None if asked => return field("people", format!("{} has no column for people", b.name)), None => {} } }
    let v = items::create(tx, at, json!({"name": name, "cells": cells})).await?;
    Ok(json!({"id": v["id"], "key": v["key"], "name": v["name"], "board_id": at, "board_name": b.name, "due": n.due, "people": if who(&b).is_some() { json!(people) } else { json!([]) }, "url": format!("/boards/{at}?item={}", v["id"].as_str().unwrap_or_default())}))
}
pub async fn create_h(ctx: Ctx, body: std::result::Result<Json<New>, axum::extract::rejection::JsonRejection>) -> Result<(StatusCode, Json<Value>)> {
    let Json(n) = body.map_err(|e| Error::Bad(e.body_text()))?; let mut tx = ctx.tx().await?; let v = create(&mut tx, n).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(v)))
}
