//! Conversations. Each belongs to the person who had it; nobody else can open one, admins included.
use super::{ask::show_sql, settings::member};
use crate::{ctx::{App, Ctx}, error::{Result, field, not_found}};
use axum::{Json, Router, extract::{Path, Query}, http::StatusCode, routing::get};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/assistant/chats", get(list)).route("/assistant/chats/{id}", get(one).patch(rename).delete(remove)) }
#[derive(Deserialize)] struct Find { #[serde(default)] q: String, limit: Option<i64>, offset: Option<i64> }
/// Newest first. `q` looks in titles, questions and answers.
async fn list(ctx: Ctx, Query(f): Query<Find>) -> Result<Json<Value>> {
    member(&ctx)?; let mut tx = ctx.tx().await?; let like = format!("%{}%", f.q.trim().replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
    let rows: Vec<(i64, Value)> = sqlx::query_as("select count(*) over (), jsonb_build_object('id', c.id, 'title', c.title, 'last_at', c.last_at, 'created_at', c.created_at, 'questions', (select count(*) from assistant_turns t where t.chat_id = c.id), 'running', exists (select 1 from assistant_turns t where t.chat_id = c.id and t.status = 'running'))
        from assistant_chats c where c.user_id = cur_user() and c.deleted_at is null and ($1 = '%%' or c.title ilike $1 or exists (select 1 from assistant_turns t where t.chat_id = c.id and (t.question ilike $1 or t.answer ilike $1))) order by c.last_at desc limit $2 offset $3").bind(like).bind(f.limit.unwrap_or(30).clamp(1, 200)).bind(f.offset.unwrap_or(0).max(0)).fetch_all(&mut *tx.c).await?;
    Ok(Json(json!({"total": rows.first().map_or(0, |r| r.0), "data": rows.into_iter().map(|r| r.1).collect::<Vec<_>>()})))
}
async fn one(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    let v: Option<Value> = sqlx::query_scalar(&format!("select jsonb_build_object('id', c.id, 'title', c.title, 'last_at', c.last_at, 'created_at', c.created_at, 'turns', coalesce((select jsonb_agg({} order by t.created_at) from assistant_turns t where t.chat_id = c.id), '[]')) from assistant_chats c where c.id = $1 and c.user_id = cur_user() and c.deleted_at is null", show_sql())).bind(id).fetch_optional(&mut *tx.c).await?;
    Ok(Json(v.ok_or_else(|| not_found("Conversation"))?))
}
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Name { title: String }
async fn rename(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Name>) -> Result<Json<Value>> {
    let t = b.title.trim(); if t.is_empty() || t.chars().count() > 200 { return field("title", "Enter a name of up to 200 characters"); } let mut tx = ctx.tx().await?;
    let v: Option<Value> = sqlx::query_scalar("update assistant_chats set title = $2 where id = $1 and user_id = cur_user() and deleted_at is null returning jsonb_build_object('id', id, 'title', title, 'last_at', last_at)").bind(id).bind(t).fetch_optional(&mut *tx.c).await?; let v = v.ok_or_else(|| not_found("Conversation"))?; tx.commit().await?; Ok(Json(v))
}
/// Gone at once and for good, with every question and answer in it. A question still being answered stops.
async fn remove(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> {
    let mut tx = ctx.tx().await?; let n = sqlx::query("delete from assistant_chats where id = $1 and user_id = cur_user()").bind(id).execute(&mut *tx.c).await?.rows_affected(); if n == 0 { return Err(not_found("Conversation")); } tx.commit().await?; Ok(StatusCode::NO_CONTENT)
}
