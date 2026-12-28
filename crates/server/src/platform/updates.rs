//! Comments on any object: threads, mentions, assigned comments, reactions.
use super::{notify::{self, Notice}, richtext};
use crate::{ctx::{App, Ctx, Tx}, error::{Error, Result, bad, field, not_found}, events::{self, Ev}};
use axum::{Json, Router, extract::{Path, Query}, http::StatusCode, routing::{get, patch, post, put}};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new().route("/updates", get(list).post(create)).route("/updates/{id}", patch(edit).delete(remove))
        .route("/updates/{id}/reactions/{emoji}", put(react)).route("/updates/{id}/resolve", post(resolve)).route("/updates/{id}/pin", post(pin))
}

/// Events, comments and subscriptions all name a type by its singular (`company`), whichever form the caller used.
pub fn canonical(t: &str) -> String {
    if let Some(r) = super::resource_for(t) { return r.singular.into(); }
    match t { "items" => "item", "boards" => "board", "files" => "file", t => t }.into()
}

const ROW: &str = "to_jsonb(u) - 'org_id' - 'custom' - 'deleted_at' || jsonb_build_object('author_name', a.name, 'agent_name', (select g.name from agents g where g.id = u.agent_id),
    'reactions', coalesce((select jsonb_agg(jsonb_build_object('emoji', r.emoji, 'user_ids', r.users) order by r.emoji) from (select emoji, jsonb_agg(user_id) as users from reactions where update_id = u.id group by emoji) r), '[]'))";

#[derive(Deserialize)] struct ListQ { object_type: Option<String>, object_id: Option<Uuid>, assigned_to: Option<String>, #[serde(default)] resolved: Option<bool> }
async fn list(ctx: Ctx, Query(q): Query<ListQ>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    if let (Some(t), Some(id)) = (&q.object_type, q.object_id) {
        super::need_visible(&mut tx, t, id).await?;
        let rows: Vec<Value> = sqlx::query_scalar(&format!("select {ROW} from updates u left join users a on a.id = u.created_by where u.object_type = $1 and u.object_id = $2 and u.deleted_at is null order by u.pinned desc, u.created_at desc limit 1000")).bind(canonical(t)).bind(id).fetch_all(&mut *tx.c).await?;
        return Ok(Json(json!({"total": rows.len(), "data": rows})));
    }
    if q.assigned_to.as_deref() != Some("me") { return bad("Send object_type and object_id, or assigned_to=me"); }
    let rows: Vec<Value> = sqlx::query_scalar(&format!("select {ROW} from updates u left join users a on a.id = u.created_by where u.assigned_to = cur_user() and u.deleted_at is null and ($1::boolean is null or (u.resolved_at is not null) = $1) order by u.created_at desc limit 200")).bind(q.resolved).fetch_all(&mut *tx.c).await?;
    let mut out = vec![];
    for r in rows {
        let id = r["object_id"].as_str().and_then(|s| s.parse().ok()).unwrap_or_default();
        if super::visible(&mut tx, r["object_type"].as_str().unwrap_or(""), id).await? { out.push(r); }
    }
    Ok(Json(json!({"total": out.len(), "data": out})))
}

#[derive(Deserialize)] struct NewUpdate { object_type: String, object_id: Uuid, #[serde(default)] parent_id: Option<Uuid>, #[serde(default)] body: Value, #[serde(default)] body_text: Option<String>, #[serde(default)] mentions: Vec<Uuid>, #[serde(default)] assigned_to: Option<Uuid> }
async fn create(ctx: Ctx, Json(b): Json<NewUpdate>) -> Result<(StatusCode, Json<Value>)> {
    let mut tx = ctx.tx().await?;
    super::can_comment(&mut tx, &b.object_type, b.object_id).await?;
    let v = add(&mut tx, b).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(v)))
}
fn content(body: &Value, text: Option<&str>) -> Result<(Value, String)> {
    let body = if body.is_null() || body.as_object().is_some_and(|m| m.is_empty()) { richtext::from_text(text.unwrap_or("").trim()) } else { richtext::sanitize(body)? };
    let text = richtext::to_text(&body);
    if text.is_empty() && !body.to_string().contains("\"type\":\"image\"") { return field("body", "Write something first"); }
    Ok((body, text))
}
fn excerpt(s: &str) -> String { let mut c = s.chars(); let e: String = c.by_ref().take(280).collect(); if c.next().is_some() { e + "…" } else { e } }

/// Posts as the transaction's actor. For automations, which were authorised when they were saved.
pub async fn post_text(tx: &mut Tx, object_type: &str, object_id: Uuid, text: &str) -> Result<Value> {
    add(tx, NewUpdate { object_type: object_type.into(), object_id, parent_id: None, body: Value::Null, body_text: Some(text.into()), mentions: vec![], assigned_to: None }).await
}
/// A question put to somebody.
pub async fn ask(tx: &mut Tx, object_type: &str, object_id: Uuid, text: &str, to: Option<Uuid>) -> Result<Value> {
    super::can_comment(tx, object_type, object_id).await?; add(tx, NewUpdate { object_type: object_type.into(), object_id, parent_id: None, body: Value::Null, body_text: Some(text.into()), mentions: vec![], assigned_to: to }).await
}
/// Addressing somebody from outside on an item shows it to them. Only for those who may change the board's items.
async fn share(tx: &mut Tx, kind: &str, id: Uuid, users: &[Uuid]) -> Result<()> {
    if kind != "item" || users.is_empty() || tx.who.role == "guest" { return Ok(()); }
    let Some(board) = super::board_of(tx, kind, id).await? else { return Ok(()) };
    if matches!(super::board_access(tx, board).await?.as_str(), "owner" | "editor") { crate::boards::outside::show(tx, board, &[id], users).await?; }
    Ok(())
}
async fn add(tx: &mut Tx, b: NewUpdate) -> Result<Value> {
    let kind = canonical(&b.object_type);
    let (body, text) = content(&b.body, b.body_text.as_deref())?;
    let mut root: Option<Uuid> = None;
    if let Some(p) = b.parent_id {
        // Replies are one level deep: answering a reply continues its thread.
        let found: Option<(Uuid, Option<Uuid>)> = sqlx::query_as("select id, parent_id from updates where id = $1 and object_type = $2 and object_id = $3 and deleted_at is null").bind(p).bind(&kind).bind(b.object_id).fetch_optional(&mut *tx.c).await?;
        let Some((id, parent)) = found else { return field("parent_id", "That comment is no longer there") };
        root = Some(parent.unwrap_or(id));
    }
    let mut refs = richtext::mentions(&body); refs.extend(b.mentions.iter().map(|u| ("user".to_string(), u.to_string())));
    let mentioned = notify::people(tx, &refs).await?;
    let mut addressed = mentioned.clone(); addressed.extend(b.assigned_to); share(tx, &kind, b.object_id, &addressed).await?;
    if let Some(u) = b.assigned_to && !super::visible_to(tx, u, &kind, b.object_id).await? { return field("assigned_to", "That person can't see this"); }
    let id: Uuid = sqlx::query_scalar("insert into updates (object_type, object_id, parent_id, body, body_text, mentions, assigned_to) values ($1,$2,$3,$4,$5,$6,$7) returning id").bind(&kind).bind(b.object_id).bind(root).bind(&body).bind(&text).bind(&mentioned).bind(b.assigned_to).fetch_one(&mut *tx.c).await?;

    // Each person hears about one comment once, for the most specific reason that applies to them.
    let title = super::title_of(tx, &kind, b.object_id).await?;
    let (who, short) = (author(tx).await?, excerpt(&text));
    let mut told: Vec<Uuid> = vec![];
    let direct = [("comment_assigned", "assigned you a comment", b.assigned_to.into_iter().collect()), ("mention", "mentioned you", mentioned)];
    for (reason, did, users) in direct {
        let users: Vec<Uuid> = users.into_iter().filter(|u| !told.contains(u)).collect();
        told.extend(notify::notify(tx, &users, Notice { kind: reason, title: &format!("{who} {did} on {title}"), body: Some(&short), object_type: &kind, object_id: b.object_id }).await?);
    }
    let joining: Vec<Uuid> = told.iter().copied().chain(tx.who.user).collect();
    for u in joining { notify::subscribe(tx, u, &kind, b.object_id).await?; }
    let mut audience = notify::subscribers(tx, &kind, b.object_id).await?;
    audience.extend(creator(tx, &kind, b.object_id).await?);
    audience.retain(|u| !told.contains(u));
    notify::notify(tx, &audience, Notice { kind: "comment", title: &format!("{who} commented on {title}"), body: Some(&short), object_type: &kind, object_id: b.object_id }).await?;

    emit(tx, "commented", &kind, b.object_id, json!({"update_id": id, "parent_id": root, "text": short})).await?;
    one(tx, id).await
}
async fn emit(tx: &mut Tx, verb: &str, kind: &str, object: Uuid, data: Value) -> Result<()> {
    let (board, title) = (super::board_of(tx, kind, object).await?, super::title_of(tx, kind, object).await?);
    events::emit(tx, Ev { verb, object_type: kind, object_id: object, board_id: board, title: Some(&title), data }).await?;
    Ok(())
}
async fn author(tx: &mut Tx) -> Result<String> {
    let Some(u) = tx.who.user else { return Ok("An automation".into()) };
    let name: String = sqlx::query_scalar("select name from users where id = $1").bind(u).fetch_one(&mut *tx.c).await?;
    Ok(match &tx.who.agent { Some(g) => format!("{} (for {name})", g.name), None => name })
}
async fn creator(tx: &mut Tx, kind: &str, id: Uuid) -> Result<Option<Uuid>> {
    let Some(table) = super::resource_for(kind).map(|r| r.key).or(match kind { "item" => Some("items"), "board" => Some("boards"), _ => None }) else { return Ok(None) };
    Ok(sqlx::query_scalar(&format!("select created_by from {table} where id = $1")).bind(id).fetch_optional(&mut *tx.c).await?.flatten())
}
async fn one(tx: &mut Tx, id: Uuid) -> Result<Value> { Ok(sqlx::query_scalar(&format!("select {ROW} from updates u left join users a on a.id = u.created_by where u.id = $1")).bind(id).fetch_one(&mut *tx.c).await?) }

/// Loads a live comment the caller may take part in: (object_type, object_id, author).
async fn head(tx: &mut Tx, id: Uuid) -> Result<(String, Uuid, Option<Uuid>)> {
    let h: (String, Uuid, Option<Uuid>) = sqlx::query_as("select object_type, object_id, created_by from updates where id = $1 and deleted_at is null for update").bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Comment"))?;
    super::can_comment(tx, &h.0, h.1).await.map_err(|e| match e { Error::NotFound(_) => not_found("Comment"), e => e })?;
    Ok(h)
}

#[derive(Deserialize)] struct Edit { #[serde(default)] body: Value, #[serde(default)] body_text: Option<String>, #[serde(default, deserialize_with = "present")] assigned_to: Option<Option<Uuid>> }
/// Tells "not sent" apart from "sent as null".
fn present<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<Option<Uuid>>, D::Error> { Option::<Uuid>::deserialize(d).map(Some) }
async fn edit(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Edit>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    let (kind, object, by) = head(&mut tx, id).await?;
    let (who, title) = (author(&mut tx).await?, super::title_of(&mut tx, &kind, object).await?);
    if !b.body.is_null() || b.body_text.is_some() {
        if by != Some(ctx.user) { return Err(Error::Forbidden("Only the author can edit a comment".into())); }
        let (body, text) = content(&b.body, b.body_text.as_deref())?;
        let mentioned = notify::people(&mut tx, &richtext::mentions(&body)).await?;
        share(&mut tx, &kind, object, &mentioned).await?;
        let before: Vec<Uuid> = sqlx::query_scalar("select mentions from updates where id = $1").bind(id).fetch_one(&mut *tx.c).await?;
        sqlx::query("update updates set body = $2, body_text = $3, mentions = $4, edited_at = now() where id = $1").bind(id).bind(&body).bind(&text).bind(&mentioned).execute(&mut *tx.c).await?;
        let new: Vec<Uuid> = mentioned.into_iter().filter(|u| !before.contains(u)).collect();
        notify::notify(&mut tx, &new, Notice { kind: "mention", title: &format!("{who} mentioned you on {title}"), body: Some(&excerpt(&text)), object_type: &kind, object_id: object }).await?;
    }
    if let Some(to) = b.assigned_to {
        if let Some(u) = to {
            if !super::visible_to(&mut tx, u, &kind, object).await? { return field("assigned_to", "That person can't see this"); }
            notify::notify(&mut tx, &[u], Notice { kind: "comment_assigned", title: &format!("{who} assigned you a comment on {title}"), body: None, object_type: &kind, object_id: object }).await?;
        }
        sqlx::query("update updates set assigned_to = $2, resolved_at = null where id = $1").bind(id).bind(to).execute(&mut *tx.c).await?;
    }
    emit(&mut tx, "comment_edited", &kind, object, json!({"update_id": id})).await?;
    let v = one(&mut tx, id).await?;
    tx.commit().await?;
    Ok(Json(v))
}
async fn remove(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> {
    let mut tx = ctx.tx().await?;
    let (kind, object, by) = head(&mut tx, id).await?;
    if by != Some(ctx.user) && ctx.who.admin().is_err() { return Err(Error::Forbidden("Only the author or an admin can delete a comment".into())); }
    sqlx::query("update updates set deleted_at = now() where id = $1 or parent_id = $1").bind(id).execute(&mut *tx.c).await?;
    emit(&mut tx, "comment_deleted", &kind, object, json!({"update_id": id})).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
async fn react(ctx: Ctx, Path((id, emoji)): Path<(Uuid, String)>) -> Result<Json<Value>> {
    if emoji.is_empty() || emoji.chars().count() > 32 || emoji.chars().any(|c| c.is_control() || matches!(c, '<' | '>' | '&' | '"')) { return field("emoji", "That isn't an emoji"); }
    let mut tx = ctx.tx().await?;
    let (kind, object, _) = head(&mut tx, id).await?;
    let gone = sqlx::query("delete from reactions where update_id = $1 and user_id = cur_user() and emoji = $2").bind(id).bind(&emoji).execute(&mut *tx.c).await?.rows_affected();
    if gone == 0 { sqlx::query("insert into reactions (update_id, user_id, emoji) values ($1, cur_user(), $2)").bind(id).bind(&emoji).execute(&mut *tx.c).await?; }
    emit(&mut tx, "reacted", &kind, object, json!({"update_id": id, "emoji": emoji, "on": gone == 0})).await?;
    let v = one(&mut tx, id).await?;
    tx.commit().await?;
    Ok(Json(v))
}
async fn resolve(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { toggle(ctx, id, "resolved_at = case when resolved_at is null then now() end", "resolved_at is not null", "comment_resolved").await }
async fn pin(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { toggle(ctx, id, "pinned = not pinned", "pinned", "comment_pinned").await }
async fn toggle(ctx: Ctx, id: Uuid, set: &str, state: &str, verb: &str) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    let (kind, object, _) = head(&mut tx, id).await?;
    let on: bool = sqlx::query_scalar(&format!("update updates set {set} where id = $1 returning {state}")).bind(id).fetch_one(&mut *tx.c).await?;
    emit(&mut tx, verb, &kind, object, json!({"update_id": id, "on": on})).await?;
    let v = one(&mut tx, id).await?;
    tx.commit().await?;
    Ok(Json(v))
}
