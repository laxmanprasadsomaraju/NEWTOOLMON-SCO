//! Doc rules on top of generic CRUD: version checks, history snapshots, locks, safe links.
use super::richtext;
use crate::{crud, ctx::{App, Ctx, Tx}, error::{Error, Result, field, not_found}};
use axum::{Json, Router, extract::Path, http::{HeaderMap, header}, routing::{get, post}};
use serde_json::{Map, Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/docs/{id}/versions", get(versions)).route("/docs/{id}/versions/{version}/restore", post(restore)).route("/docs/{id}/here", post(here)) }

/// `If-Match: <version>` is what the editor had loaded; a different current version means someone else saved in between.
/// The row stays locked until this save is done, so two editors can't both pass.
pub async fn if_match(tx: &mut Tx, id: Uuid, headers: &HeaderMap) -> Result<()> {
    let Some(h) = headers.get(header::IF_MATCH) else { return Ok(()) };
    let want = h.to_str().ok().and_then(|s| s.trim().trim_start_matches("W/").trim_matches('"').split('.').next()?.parse::<i32>().ok());
    let now: Option<i32> = sqlx::query_scalar("select version from docs where id = $1 for update").bind(id).fetch_optional(&mut *tx.c).await?;
    if now.is_some() && now != want { return Err(Error::Conflict("Someone else changed this doc. Reload to see their version.".into())); }
    Ok(())
}
pub async fn before_write(tx: &mut Tx, body: &mut Map<String, Value>, old: Option<&Value>) -> Result<()> {
    if let Some(u) = body.get("content").and_then(richtext::unsafe_link) { return field("content", format!("That link isn't allowed: {u}")); }
    if let Some(c) = body.get("content") && !body.contains_key("content_text") && c["type"] == "doc" { let t = richtext::to_text(c); body.insert("content_text".into(), t.into()); }
    let Some(old) = old else { return Ok(()) };
    let mine = old["created_by"].as_str().map(str::to_string) == tx.who.user.map(|u| u.to_string());
    if old["locked"] == true && !mine && tx.who.admin().is_err() { return Err(Error::Forbidden("This doc is locked by its author".into())); }
    let edits = ["content", "title"].iter().any(|k| body.get(*k).is_some_and(|v| v != &old[*k]));
    if !edits { return Ok(()); }
    snapshot(tx, old, 5).await?;
    let next = old["version"].as_i64().unwrap_or(1) + 1;
    body.insert("version".into(), next.into());
    Ok(())
}
/// Keeps the outgoing text, at most once per `minutes`: an autosaving editor would otherwise write one per keystroke.
async fn snapshot(tx: &mut Tx, old: &Value, minutes: i32) -> Result<()> {
    let id: Uuid = old["id"].as_str().and_then(|s| s.parse().ok()).ok_or_else(|| not_found("Doc"))?;
    sqlx::query("insert into doc_versions (doc_id, version, title, content) select $1, $2, $3, $4 where not exists (select 1 from doc_versions where doc_id = $1 and (version = $2 or created_at > now() - make_interval(mins => $5)))")
        .bind(id).bind(old["version"].as_i64().unwrap_or(1) as i32).bind(old["title"].as_str().unwrap_or("")).bind(&old["content"]).bind(minutes).execute(&mut *tx.c).await?;
    Ok(())
}

async fn versions(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    crud::fetch(&mut tx, crud::resource("docs")?, id).await?;
    let rows: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', v.id, 'version', v.version, 'title', v.title, 'content', v.content, 'created_at', v.created_at, 'created_by', v.created_by, 'author_name', u.name) from doc_versions v left join users u on u.id = v.created_by where v.doc_id = $1 order by v.version desc limit 200").bind(id).fetch_all(&mut *tx.c).await?;
    Ok(Json(json!({"total": rows.len(), "data": rows})))
}
async fn restore(ctx: Ctx, Path((id, version)): Path<(Uuid, i32)>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    let docs = crud::resource("docs")?;
    let now = crud::fetch(&mut tx, docs, id).await?;
    let row: Option<(String, Value)> = sqlx::query_as("select title, content from doc_versions where doc_id = $1 and version = $2").bind(id).bind(version).fetch_optional(&mut *tx.c).await?;
    let (title, content) = row.ok_or_else(|| not_found("Version"))?;
    snapshot(&mut tx, &now, 0).await?; // restoring must itself be undoable
    let v = crud::update(&mut tx, docs, id, json!({"title": title, "content": content})).await?;
    tx.commit().await?;
    Ok(Json(v))
}

/// `anchor` and `head` are places in the text of `version`.
#[derive(serde::Deserialize)] #[serde(deny_unknown_fields)] struct Here { tab: Uuid, version: Option<i32>, anchor: Option<u32>, head: Option<u32>, /** Where the pointer is, on a canvas. */ x: Option<i32>, y: Option<i32>, /** Just came: whoever is here answers. */ #[serde(default)] hello: bool, #[serde(default)] left: bool }
/// Who has the doc open, and where. Told to everyone who may see the doc, through the event stream, and kept nowhere.
async fn here(ctx: Ctx, Path(id): Path<Uuid>, Json(h): Json<Here>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    crud::fetch(&mut tx, crud::resource("docs")?, id).await?;
    sqlx::query("select pg_notify('events', json_build_object('id', 0, 'org_id', cur_org(), 'verb', 'here', 'object_type', 'doc', 'object_id', $1, 'actor_id', u.id, 'name', left(coalesce((select g.name from agents g where g.id = $9), u.name), 200), 'color', u.color, 'tab', $2, 'version', $3, 'anchor', $4, 'head', $5, 'left', $6, 'hello', $8, 'x', $10, 'y', $11)::text) from users u where u.id = $7")
        .bind(id).bind(h.tab).bind(h.version).bind(h.anchor.map(i64::from)).bind(h.head.map(i64::from)).bind(h.left).bind(ctx.user).bind(h.hello).bind(tx.who.agent.as_ref().map(|a| a.id)).bind(h.x).bind(h.y).execute(&mut *tx.c).await?;
    tx.commit().await?;
    Ok(Json(json!({"ok": true})))
}
