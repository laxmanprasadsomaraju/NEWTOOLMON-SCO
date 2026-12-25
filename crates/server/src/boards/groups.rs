//! Groups: the sections of a board.
use super::{board, model::*, transfer};
use crate::{ctx::{Ctx, Tx}, error::{Error, Result, field, not_found}, events::{self, Ev}};
use axum::{Json, extract::Path, http::StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

pub const GROUP: &str = "to_jsonb(g) - 'org_id' - 'custom' - 'deleted_at'";
async fn one(tx: &mut Tx, id: Uuid) -> Result<Value> { Ok(sqlx::query_scalar(&format!("select {GROUP} from groups g where id = $1")).bind(id).fetch_one(&mut *tx.c).await?) }
async fn home(tx: &mut Tx, id: Uuid, trashed: bool) -> Result<Board> {
    let b: Option<Uuid> = sqlx::query_scalar("select board_id from groups where id = $1 and (deleted_at is not null) = $2").bind(id).bind(trashed).fetch_optional(&mut *tx.c).await?;
    let b = Board::load(tx, b.ok_or_else(|| not_found("group"))?).await.map_err(|_| not_found("group"))?; b.need_structure()?; Ok(b)
}
async fn say(tx: &mut Tx, b: &Board, verb: &str, id: Uuid, name: &str, data: Value) -> Result<()> { events::emit(tx, Ev { verb, object_type: "group", object_id: id, board_id: Some(b.id), title: Some(name), data }).await?; Ok(()) }

pub async fn create(tx: &mut Tx, board: Uuid, body: Value) -> Result<Value> {
    let b = Board::load(tx, board).await?; b.need_structure()?; let body = object(body)?;
    let Some(name) = text_of(&body, "name", 200)? else { return field("name", "Enter a name") };
    let color = color_of(&body, "color")?.unwrap_or_else(|| "#5b5bd6".into());
    let position = match num_of(&body, "position")? { Some(p) => p, None => sqlx::query_scalar("select coalesce(max(position), 0) + 1 from groups where board_id = $1").bind(board).fetch_one(&mut *tx.c).await? };
    let id: Uuid = sqlx::query_scalar("insert into groups (board_id, name, color, position, collapsed) values ($1,$2,$3,$4,$5) returning id").bind(board).bind(&name).bind(color).bind(position).bind(bool_of(&body, "collapsed")?.unwrap_or(false)).fetch_one(&mut *tx.c).await?;
    say(tx, &b, "created", id, &name, json!({})).await?; one(tx, id).await
}
pub async fn create_h(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Value>) -> Result<(StatusCode, Json<Value>)> { let mut tx = ctx.tx().await?; let v = create(&mut tx, id, b).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(v))) }

pub async fn update_h(ctx: Ctx, Path(id): Path<Uuid>, Json(body): Json<Value>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let b = home(&mut tx, id, false).await?; let body = object(body)?; let old = one(&mut tx, id).await?;
    sqlx::query("update groups set name = coalesce($2, name), color = coalesce($3, color), position = coalesce($4, position), collapsed = coalesce($5, collapsed) where id = $1")
        .bind(id).bind(text_of(&body, "name", 200)?).bind(color_of(&body, "color")?).bind(num_of(&body, "position")?).bind(bool_of(&body, "collapsed")?).execute(&mut *tx.c).await?;
    if let Some(on) = bool_of(&body, "archived")? {
        b.need_items()?; let was: Option<chrono::DateTime<chrono::Utc>> = sqlx::query_scalar("select archived_at from groups where id = $1").bind(id).fetch_one(&mut *tx.c).await?;
        if on && was.is_none() {
            only_group(&mut tx, &b, id).await?;
            sqlx::query("with g as (update groups set archived_at = now() where id = $1) update items set archived_at = now() where group_id = $1 and archived_at is null").bind(id).execute(&mut *tx.c).await?;
        } else if !on && was.is_some() { sqlx::query("with g as (update groups set archived_at = null where id = $1) update items set archived_at = null where group_id = $1 and archived_at = $2").bind(id).bind(was).execute(&mut *tx.c).await?; }
    }
    let new = one(&mut tx, id).await?; let ch = events::diff(&old, &new);
    if ch.as_object().is_some_and(|c| !c.is_empty()) { say(&mut tx, &b, "updated", id, new["name"].as_str().unwrap_or(""), json!({"changes": ch})).await?; }
    tx.commit().await?; Ok(Json(new))
}
async fn only_group(tx: &mut Tx, b: &Board, id: Uuid) -> Result<()> { let n: i64 = sqlx::query_scalar("select count(*) from groups where board_id = $1 and deleted_at is null and archived_at is null and id <> $2").bind(b.id).bind(id).fetch_one(&mut *tx.c).await?; if n == 0 { Err(Error::Conflict("A board needs at least one group".into())) } else { Ok(()) } }
pub async fn delete_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> {
    let mut tx = ctx.tx().await?; let b = home(&mut tx, id, false).await?; b.need_items()?; only_group(&mut tx, &b, id).await?;
    let all: Vec<Uuid> = sqlx::query_scalar("select id from items where group_id = $1 and deleted_at is null").bind(id).fetch_all(&mut *tx.c).await?; super::links::leaving(&mut tx, &all).await?;
    let (name, n): (String, i64) = sqlx::query_as("with g as (update groups set deleted_at = now() where id = $1 returning name), i as (update items set deleted_at = now() where group_id = $1 and deleted_at is null returning 1) select (select name from g), (select count(*) from i)").bind(id).fetch_one(&mut *tx.c).await?;
    say(&mut tx, &b, "deleted", id, &name, json!({"items": n})).await?; tx.commit().await?; Ok(StatusCode::NO_CONTENT)
}
pub async fn restore_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let b = home(&mut tx, id, true).await?;
    // The CTE reads the old timestamp before clearing it, so only items deleted with the group return.
    sqlx::query("with g as (select id, deleted_at as at from groups where id = $1), i as (update items set deleted_at = null from g where group_id = g.id and items.deleted_at = g.at) update groups set deleted_at = null where id = $1").bind(id).execute(&mut *tx.c).await?;
    let v = one(&mut tx, id).await?; say(&mut tx, &b, "restored", id, v["name"].as_str().unwrap_or(""), json!({})).await?; tx.commit().await?; Ok(Json(v))
}
pub async fn duplicate_h(ctx: Ctx, Path(id): Path<Uuid>, body: Option<Json<Value>>) -> Result<(StatusCode, Json<Value>)> {
    let mut tx = ctx.tx().await?; let b = home(&mut tx, id, false).await?; b.need_items()?;
    let with = body.is_none_or(|b| b["with_items"] != false);
    let new: Uuid = sqlx::query_scalar("insert into groups (board_id, name, color, position) select board_id, left(name, 190) || ' (copy)', color, (position + coalesce((select min(n.position) from groups n where n.board_id = g.board_id and n.position > g.position and n.deleted_at is null), position + 2)) / 2 from groups g where id = $1 returning id").bind(id).fetch_one(&mut *tx.c).await?;
    if with {
        let ids: Vec<(Uuid, String, f64)> = sqlx::query_as("select id, name, position from items where group_id = $1 and parent_id is null and deleted_at is null and archived_at is null order by position").bind(id).fetch_all(&mut *tx.c).await?;
        if ids.len() > board::MAX_COPY { return field("with_items", "This group is too large to copy with its items"); }
        for (i, name, position) in ids { let c = transfer::copy(&mut tx, &b, i).await?; sqlx::query("with recursive d as (select id from items where id = $1 union select i.id from items i join d on i.parent_id = d.id), u as (update items set group_id = $2 where id in (select id from d where id <> $1)) update items set group_id = $2, name = $3, position = $4 where id = $1").bind(c).bind(new).bind(name).bind(position).execute(&mut *tx.c).await?; }
    }
    let v = one(&mut tx, new).await?; say(&mut tx, &b, "created", new, v["name"].as_str().unwrap_or(""), json!({"duplicated_from": id})).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(v)))
}
