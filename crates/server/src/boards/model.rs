//! What every board request starts from: the board, its columns, and what this caller may do and see.
use crate::{ctx::Tx, error::{Error, Result, bad, not_found}};
use chrono::{DateTime, NaiveDate, Utc};
use keystead_core::{columns::ColumnType, formula::Env, schedule::Calendar};
use serde_json::{Map, Value, json};
use sqlx::types::Json;
use std::collections::HashMap;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level { None, Viewer, Editor, Owner }
impl Level {
    pub fn parse(s: &str) -> Self { match s { "owner" => Self::Owner, "editor" => Self::Editor, "viewer" => Self::Viewer, _ => Self::None } }
    pub fn key(self) -> &'static str { match self { Self::Owner => "owner", Self::Editor => "editor", Self::Viewer => "viewer", Self::None => "none" } }
}

#[derive(Debug, Clone)]
pub struct Column { pub id: Uuid, pub key: String, pub name: String, pub ty: ColumnType, pub settings: Value, pub sub: bool, pub required: bool, pub uniq: bool, pub locked: bool, pub hidden: bool, pub position: f64, pub width: i32, pub description: Option<String>, pub restricted: Option<Vec<Uuid>>, /** this caller may see its values */ pub visible: bool }
impl Column { pub fn is_restricted(&self) -> bool { self.restricted.as_ref().is_some_and(|r| !r.is_empty()) } }

#[derive(Debug, Clone)]
pub struct Board { pub id: Uuid, pub name: String, pub prefix: String, pub mode: String, pub settings: Value, pub archived: bool, pub level: Level, pub cols: Vec<Column> }

/// Org facts that dates depend on.
#[derive(Debug, Clone)]
pub struct Clock { pub env: Env, pub tz: String, pub week_start: i32 }
impl Clock {
    pub fn today(&self) -> NaiveDate { self.env.now.date() }
    pub async fn load(tx: &mut Tx) -> Result<Clock> {
        let (tz, days, week_start): (String, Vec<i32>, i32) = sqlx::query_as("select timezone, workdays, week_start from orgs where id = cur_org()").fetch_one(&mut *tx.c).await?;
        let zone: chrono_tz::Tz = tz.parse().unwrap_or(chrono_tz::UTC);
        Ok(Clock { env: Env { now: Utc::now().with_timezone(&zone).naive_local(), calendar: Calendar::new(&days), week_start }, tz: zone.name().into(), week_start })
    }
    /// Makes SQL's `current_date` mean the organisation's today for the rest of this transaction.
    pub async fn pin(&self, tx: &mut Tx) -> Result<()> { sqlx::query("select set_config('TimeZone', $1, true)").bind(&self.tz).execute(&mut *tx.c).await?; Ok(()) }
}

pub async fn level(tx: &mut Tx, board: Uuid) -> Result<Level> {
    if tx.who.system { return Ok(if sqlx::query_scalar("select exists(select 1 from boards where id = $1)").bind(board).fetch_one(&mut *tx.c).await? { Level::Owner } else { Level::None }); }
    Ok(Level::parse(&sqlx::query_scalar::<_, String>("select board_access($1)").bind(board).fetch_one(&mut *tx.c).await?))
}
/// SQL that is true for boards the caller can open. System work sees every board of its organisation.
pub fn sees(tx: &Tx, expr: &str) -> String { if tx.who.system { "true".into() } else { format!("{expr} in (select b_.id from boards b_ where b_.deleted_at is null and board_access(b_.id) <> 'none')") } }

const COLUMN_SQL: &str = "select id, key, name, type, settings, scope, required, uniq, locked, hidden, position, width, description, view_restricted_to, board_id from columns where deleted_at is null and board_id = any($1) order by position, created_at, id";
type ColRow = (Uuid, String, String, String, Value, String, bool, bool, bool, bool, f64, i32, Option<String>, Option<Vec<Uuid>>, Uuid);

impl Board {
    /// 404 when the caller can't open it, so ids of private boards reveal nothing.
    pub async fn load(tx: &mut Tx, id: Uuid) -> Result<Board> { Self::load_many(tx, &[id]).await?.remove(&id).ok_or_else(|| not_found("board")) }
    /// The boards among `ids` that the caller can open.
    pub async fn load_many(tx: &mut Tx, ids: &[Uuid]) -> Result<HashMap<Uuid, Board>> {
        type Row = (Uuid, String, String, String, Value, bool, String);
        let rows: Vec<Row> = sqlx::query_as("select id, name, key_prefix, permissions, settings, archived_at is not null, case when $2 then 'owner' else board_access(id) end from boards where id = any($1) and deleted_at is null").bind(ids).bind(tx.who.system).fetch_all(&mut *tx.c).await?;
        // People from outside never change how a board is built, and those who see part of it change only their part.
        let partial: Vec<Uuid> = if tx.who.role == "guest" { sqlx::query_scalar("select board_id from board_members where user_id = cur_user() and scope = 'assigned'").fetch_all(&mut *tx.c).await? } else { vec![] };
        let mut out: HashMap<Uuid, Board> = rows.into_iter().map(|r| (r.0, Board { id: r.0, name: r.1, prefix: r.2, mode: r.3, settings: r.4, archived: r.5, level: Level::parse(&r.6), cols: vec![] })).map(|(id, mut b)| { if tx.who.role == "guest" { if b.mode == "edit" { b.mode = "content".into(); } if b.mode == "content" && partial.contains(&id) { b.mode = "assigned".into(); } } (id, b) }).filter(|(_, b)| b.level > Level::None).collect();
        let ids: Vec<Uuid> = out.keys().copied().collect();
        let me = tx.who.user;
        for c in sqlx::query_as::<_, ColRow>(COLUMN_SQL).bind(&ids).fetch_all(&mut *tx.c).await? {
            let (Some(b), Some(ty)) = (out.get_mut(&c.14), ColumnType::parse(&c.3)) else { continue };
            let visible = b.level == Level::Owner || c.13.as_ref().is_none_or(|r| r.is_empty() || me.is_some_and(|m| r.contains(&m)));
            b.cols.push(Column { id: c.0, key: c.1, name: c.2, ty, settings: c.4, sub: c.5 == "subitem", required: c.6, uniq: c.7, locked: c.8, hidden: c.9, position: c.10, width: c.11, description: c.12, restricted: c.13, visible });
        }
        Ok(out)
    }
    pub fn col(&self, sub: bool, key: &str) -> Option<&Column> { self.cols.iter().find(|c| c.sub == sub && c.key == key) }
    pub fn scope(&self, sub: bool) -> impl Iterator<Item = &Column> { self.cols.iter().filter(move |c| c.sub == sub) }
    pub fn seen(&self, sub: bool) -> impl Iterator<Item = &Column> { self.scope(sub).filter(|c| c.visible) }
    pub fn can_structure(&self) -> bool { self.level == Level::Owner || (self.level == Level::Editor && self.mode == "edit") }
    pub fn need_structure(&self) -> Result<()> { if self.can_structure() { Ok(()) } else { Err(Error::Forbidden("You can't change this board's structure".into())) } }
    pub fn need_owner(&self) -> Result<()> { if self.level == Level::Owner { Ok(()) } else { Err(Error::Forbidden("Only a board owner can do this".into())) } }
    pub fn need_items(&self) -> Result<()> {
        if self.level < Level::Editor { return Err(Error::Forbidden("You can only view this board".into())); }
        if self.archived { return Err(Error::Conflict("This board is archived. Unarchive it to make changes.".into())); }
        Ok(())
    }
    /// Boards in `assigned` mode let editors change only items they made or are on.
    pub async fn need_item(&self, tx: &mut Tx, it: &Row) -> Result<()> {
        self.need_items()?;
        if self.level == Level::Owner || self.mode != "assigned" || (it.created_by.is_some() && it.created_by == tx.who.user) { return Ok(()); }
        let mut mine: Vec<Uuid> = sqlx::query_scalar("select team_id from team_members where user_id = cur_user()").fetch_all(&mut *tx.c).await?;
        mine.extend(tx.who.user);
        let on = self.scope(it.parent_id.is_some()).filter(|c| c.ty == ColumnType::People).any(|c| it.cells.get(&c.key).and_then(Value::as_array).into_iter().flatten().any(|p| uid(&p["id"]).is_some_and(|i| mine.contains(&i))));
        if on { Ok(()) } else { Err(Error::Forbidden("You can only change items assigned to you".into())) }
    }
    pub fn can(&self) -> Value { json!({"structure": self.can_structure(), "items": self.level >= Level::Editor && !self.archived, "manage": self.level == Level::Owner}) }
    /// The columns that say when an item happens: start, and a separate end if there is one.
    pub fn dates(&self, sub: bool) -> Option<(&Column, Option<&Column>)> {
        let pick = |k: &str| self.settings[k].as_str().and_then(|k| self.col(sub, k)).filter(|c| matches!(c.ty, ColumnType::Date | ColumnType::Timeline));
        let first = |ty| self.scope(sub).find(|c| c.ty == ty);
        let start = pick("date_column").or_else(|| first(ColumnType::Timeline)).or_else(|| first(ColumnType::Date))?;
        Some((start, if start.ty == ColumnType::Date { pick("end_column").filter(|e| e.ty == ColumnType::Date && e.id != start.id) } else { None }))
    }
    /// First status column the caller sees, or the one asked for.
    pub fn status(&self, sub: bool, key: Option<&str>) -> Option<&Column> { self.seen(sub).find(|c| c.ty == ColumnType::Status && key.is_none_or(|k| k == c.key)) }
    pub fn is_done(&self, it: &Row) -> bool { self.scope(it.parent_id.is_some()).filter(|c| c.ty == ColumnType::Status).any(|c| it.cells.get(&c.key).and_then(Value::as_str).is_some_and(|s| keystead_core::columns::is_done(&c.settings, s))) }
}

pub fn uid(v: &Value) -> Option<Uuid> { v.as_str().and_then(|s| Uuid::parse_str(s).ok()) }
/// Ids held by a cell, whether it stores them bare or as `{id}`.
pub fn ids(v: &Value) -> Vec<Uuid> { match v { Value::Array(a) => a.iter().filter_map(|x| uid(x).or_else(|| uid(&x["id"]))).collect(), o => uid(o).into_iter().collect() } }

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Row {
    pub id: Uuid, pub board_id: Uuid, pub group_id: Option<Uuid>, pub parent_id: Option<Uuid>, pub name: String, pub seq: i64, pub cells: Json<Map<String, Value>>, pub position: f64, pub version: i32,
    pub description: Option<Value>, pub archived_at: Option<DateTime<Utc>>, pub created_at: DateTime<Utc>, pub created_by: Option<Uuid>, pub updated_at: DateTime<Utc>, pub updated_by: Option<Uuid>,
}
/// Select list for [`Row`] from `items t`. Lists leave out descriptions, which can be large.
pub const ROW: &str = "t.id, t.board_id, t.group_id, t.parent_id, t.name, t.seq, t.cells, t.position, t.version, null::jsonb as description, t.archived_at, t.created_at, t.created_by, t.updated_at, t.updated_by";
pub const ROW_FULL: &str = "t.id, t.board_id, t.group_id, t.parent_id, t.name, t.seq, t.cells, t.position, t.version, t.description, t.archived_at, t.created_at, t.created_by, t.updated_at, t.updated_by";

impl Row {
    pub fn cell(&self, key: &str) -> &Value { self.cells.get(key).unwrap_or(&Value::Null) }
    pub async fn find(tx: &mut Tx, id: Uuid, lock: bool) -> Result<Row> {
        sqlx::query_as(&format!("select {ROW_FULL} from items t where t.id = $1 and t.deleted_at is null{}", if lock { " for update" } else { "" })).bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("item"))
    }
    pub async fn find_many(tx: &mut Tx, ids: &[Uuid]) -> Result<Vec<Row>> { Ok(sqlx::query_as(&format!("select {ROW} from items t where t.id = any($1) and t.deleted_at is null")).bind(ids).fetch_all(&mut *tx.c).await?) }
    /// Safe for anyone who can see the board: columns limited to some people are left out.
    pub fn public_json(&self, b: &Board) -> Value { self.json(b, &|c| !c.is_restricted()) }
    pub fn json(&self, b: &Board, show: &dyn Fn(&Column) -> bool) -> Value {
        let cells: Map<String, Value> = b.scope(self.parent_id.is_some()).filter(|c| show(c)).filter_map(|c| self.cells.get(&c.key).filter(|v| !v.is_null()).map(|v| (c.key.clone(), v.clone()))).collect();
        json!({"id": self.id, "board_id": self.board_id, "group_id": self.group_id, "parent_id": self.parent_id, "name": self.name, "key": self.key(b), "seq": self.seq, "cells": cells, "position": self.position, "version": self.version, "archived_at": self.archived_at, "created_at": self.created_at, "created_by": self.created_by, "updated_at": self.updated_at, "updated_by": self.updated_by})
    }
    pub fn key(&self, b: &Board) -> String { format!("{}-{}", b.prefix, self.seq) }
}

/// Names of people and teams of this organisation, for turning ids into text.
pub async fn people(tx: &mut Tx) -> Result<HashMap<Uuid, String>> {
    Ok(sqlx::query_as::<_, (Uuid, String)>("select u.id, u.name from memberships m join users u on u.id = m.user_id where m.org_id = cur_org() union all select id, name from teams where deleted_at is null").fetch_all(&mut *tx.c).await?.into_iter().collect())
}

pub fn text_of(b: &Map<String, Value>, k: &str, max: usize) -> Result<Option<String>> {
    match b.get(k) { None => Ok(None), Some(Value::String(s)) => { let s = s.trim().replace('\0', ""); if s.is_empty() { return crate::error::field(k, format!("`{k}` can't be empty")); } if s.chars().count() > max { return crate::error::field(k, format!("`{k}` must be at most {max} characters")); } Ok(Some(s)) } Some(_) => crate::error::field(k, format!("`{k}` must be text")) }
}
pub fn object(v: Value) -> Result<Map<String, Value>> { match v { Value::Object(m) => Ok(m), Value::Null => Ok(Map::new()), _ => bad("Send a JSON object") } }
/// Reads an optional id: absent, null, or a valid one.
pub fn id_of(b: &Map<String, Value>, k: &str) -> Result<Option<Option<Uuid>>> { match b.get(k) { None => Ok(None), Some(Value::Null) => Ok(Some(None)), Some(v) => match uid(v) { Some(u) => Ok(Some(Some(u))), None => crate::error::field(k, format!("`{k}` must be an id")) } } }
pub fn num_of(b: &Map<String, Value>, k: &str) -> Result<Option<f64>> { match b.get(k) { None | Some(Value::Null) => Ok(None), Some(v) => match v.as_f64().filter(|f| f.is_finite()) { Some(f) => Ok(Some(f)), None => crate::error::field(k, format!("`{k}` must be a number")) } } }
pub fn bool_of(b: &Map<String, Value>, k: &str) -> Result<Option<bool>> { match b.get(k) { None => Ok(None), Some(Value::Bool(x)) => Ok(Some(*x)), Some(_) => crate::error::field(k, format!("`{k}` must be true or false")) } }
pub fn color_of(b: &Map<String, Value>, k: &str) -> Result<Option<String>> { match b.get(k) { None | Some(Value::Null) => Ok(None), Some(v) => match v.as_str().filter(|s| s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|c| c.is_ascii_hexdigit())) { Some(s) => Ok(Some(s.to_lowercase())), None => crate::error::field(k, "Colors look like #30a46c") } } }
