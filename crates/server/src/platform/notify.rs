//! The inbox: who hears about what, and how they read, snooze or mute it.
use super::{mail::{self, Mail}, updates::canonical};
use crate::{ctx::{App, Ctx, Tx}, error::{Result, bad, not_found}};
use axum::{Json, Router, extract::{Path, Query}, http::StatusCode, routing::{get, post}};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new().route("/notifications", get(list)).route("/notifications/read", post(read))
        .route("/notifications/{id}/snooze", post(snooze)).route("/notifications/{id}/archive", post(archive))
        .route("/subscriptions", get(subscription).put(subscribe_h))
}

pub struct Notice<'a> { pub kind: &'a str, pub title: &'a str, pub body: Option<&'a str>, pub object_type: &'a str, pub object_id: Uuid }

/// Kinds worth an email as well, unless the person turned that off (`settings.notifications.<kind>.email = false`).
const EMAILED: &[&str] = &["mention", "assigned", "comment_assigned", "automation"];

/// Tells people about something. The actor, people who muted it, people who can't see it and duplicates are skipped.
/// Returns who was told.
pub async fn notify(tx: &mut Tx, users: &[Uuid], n: Notice<'_>) -> Result<Vec<Uuid>> { notify_at(tx, users, n, None).await }
/// The same, opening `at` instead of the object's own page.
pub async fn notify_at(tx: &mut Tx, users: &[Uuid], n: Notice<'_>, at: Option<&str>) -> Result<Vec<Uuid>> {
    let mut users = users.to_vec(); users.sort(); users.dedup();
    users.retain(|u| Some(*u) != tx.who.user);
    if users.is_empty() { return Ok(users); }
    let path = match at { Some(p) => p.to_string(), None => super::path_of(n.object_type, n.object_id, super::board_of(tx, n.object_type, n.object_id).await?) };
    let mut told = vec![];
    for user in users {
        let muted: bool = sqlx::query_scalar("select exists(select 1 from subscriptions where user_id = $1 and object_type = $2 and object_id = $3 and muted)").bind(user).bind(n.object_type).bind(n.object_id).fetch_one(&mut *tx.c).await?;
        // Being addressed by name gets through a mute; general chatter doesn't.
        if muted && !matches!(n.kind, "mention" | "assigned" | "comment_assigned") { continue; }
        if !super::visible_to(tx, user, n.object_type, n.object_id).await? { continue; }
        let (email, prefs): (String, Value) = sqlx::query_as("select email, coalesce(settings->'notifications'->$2, '{}') from users where id = $1").bind(user).bind(n.kind).fetch_one(&mut *tx.c).await?;
        if prefs["inbox"] != false {
            sqlx::query("insert into notifications (user_id, kind, title, body, object_type, object_id, url) values ($1,$2,$3,$4,$5,$6,$7)").bind(user).bind(n.kind).bind(n.title).bind(n.body).bind(n.object_type).bind(n.object_id).bind(&path).execute(&mut *tx.c).await?;
        }
        if EMAILED.contains(&n.kind) && prefs["email"] != false {
            let url = mail::absolute(&path);
            mail::queue(tx, Mail { to: &email, subject: n.title, heading: n.title, body: n.body.unwrap_or(""), button: Some(("Open", &url)), table: None, sensitive: false, related: Some((n.object_type, n.object_id)), ..Default::default() }).await?;
        }
        told.push(user);
    }
    Ok(told)
}

pub async fn subscribe(tx: &mut Tx, user: Uuid, object_type: &str, id: Uuid) -> Result<()> {
    sqlx::query("insert into subscriptions (user_id, object_type, object_id) values ($1,$2,$3) on conflict do nothing").bind(user).bind(object_type).bind(id).execute(&mut *tx.c).await?;
    Ok(())
}
pub async fn subscribers(tx: &mut Tx, object_type: &str, id: Uuid) -> Result<Vec<Uuid>> {
    Ok(sqlx::query_scalar("select user_id from subscriptions where object_type = $1 and object_id = $2 and not muted").bind(object_type).bind(id).fetch_all(&mut *tx.c).await?)
}
/// Active members behind a list of (kind, id) people references, teams expanded.
pub async fn people(tx: &mut Tx, refs: &[(String, String)]) -> Result<Vec<Uuid>> {
    let ids = |team: bool| refs.iter().filter(|r| (r.0 == "team") == team).filter_map(|r| r.1.parse().ok()).collect::<Vec<Uuid>>();
    Ok(sqlx::query_scalar("select user_id from memberships where org_id = cur_org() and active and (user_id = any($1) or user_id in (select user_id from team_members where team_id = any($2)))").bind(ids(false)).bind(ids(true)).fetch_all(&mut *tx.c).await?)
}

#[derive(Deserialize)] struct ListQ { #[serde(default)] unread: bool, #[serde(default)] archived: bool, #[serde(default)] snoozed: bool, limit: Option<i64>, before: Option<DateTime<Utc>> }
async fn list(ctx: Ctx, Query(q): Query<ListQ>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    let mut rows: Vec<Value> = sqlx::query_scalar("select to_jsonb(n) - 'org_id' - 'custom' - 'deleted_at' - 'updated_at' from notifications n where user_id = cur_user() and deleted_at is null and (archived_at is not null) = $1
        and case when $2 then snoozed_until > now() else coalesce(snoozed_until <= now(), true) end and (not $3 or read_at is null) and ($4::timestamptz is null or created_at < $4) order by greatest(created_at, coalesce(snoozed_until, created_at)) desc, id limit $5")
        .bind(q.archived).bind(q.snoozed).bind(q.unread).bind(q.before).bind(q.limit.unwrap_or(50).clamp(1, 200)).fetch_all(&mut *tx.c).await?;
    // Access can be withdrawn after the fact; the notification stays, its content doesn't.
    let mut seen: HashMap<Uuid, bool> = HashMap::new();
    for r in &mut rows {
        let (Some(t), Some(id)) = (r["object_type"].as_str().map(str::to_string), r["object_id"].as_str().and_then(|s| s.parse::<Uuid>().ok())) else { continue };
        let ok = match seen.get(&id) { Some(v) => *v, None => { let v = super::visible_in_history(&mut tx, &t, id).await?; seen.insert(id, v); v } };
        if !ok { r["title"] = "No longer available to you".into(); r["body"] = Value::Null; r["url"] = Value::Null; }
    }
    let unread: i64 = sqlx::query_scalar("select count(*) from notifications where user_id = cur_user() and deleted_at is null and read_at is null and archived_at is null and coalesce(snoozed_until <= now(), true)").fetch_one(&mut *tx.c).await?;
    Ok(Json(json!({"data": rows, "unread": unread})))
}
#[derive(Deserialize)] struct Read { #[serde(default)] ids: Vec<Uuid>, #[serde(default)] all: bool, #[serde(default)] read: Option<bool> }
async fn read(ctx: Ctx, Json(b): Json<Read>) -> Result<StatusCode> {
    if !b.all && b.ids.is_empty() { return bad("Send ids, or all: true"); }
    let mut tx = ctx.tx().await?;
    sqlx::query("update notifications set read_at = case when $3 then coalesce(read_at, now()) end where user_id = cur_user() and ($1 or id = any($2))").bind(b.all).bind(&b.ids).bind(b.read.unwrap_or(true)).execute(&mut *tx.c).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
#[derive(Deserialize)] struct Snooze { until: Option<DateTime<Utc>> }
async fn snooze(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Snooze>) -> Result<StatusCode> {
    if b.until.is_some_and(|u| u <= Utc::now()) { return crate::error::field("until", "Pick a time in the future"); }
    // It comes back unread: that is the point of snoozing.
    own(&ctx, "update notifications set snoozed_until = $2, read_at = null where id = $1 and user_id = cur_user()", id, b.until).await
}
async fn archive(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> {
    own(&ctx, "update notifications set archived_at = coalesce($2, now()), read_at = coalesce(read_at, now()) where id = $1 and user_id = cur_user()", id, None).await
}
async fn own(ctx: &Ctx, sql: &str, id: Uuid, at: Option<DateTime<Utc>>) -> Result<StatusCode> {
    let mut tx = ctx.tx().await?;
    if sqlx::query(sql).bind(id).bind(at).execute(&mut *tx.c).await?.rows_affected() == 0 { return Err(not_found("Notification")); }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)] struct SubQ { object_type: String, object_id: Uuid }
async fn subscription(ctx: Ctx, Query(q): Query<SubQ>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    let on: Option<bool> = sqlx::query_scalar("select not muted from subscriptions where user_id = cur_user() and object_type = $1 and object_id = $2").bind(canonical(&q.object_type)).bind(q.object_id).fetch_optional(&mut *tx.c).await?;
    Ok(Json(json!({"on": on.unwrap_or(false), "muted": on == Some(false)})))
}
#[derive(Deserialize)] struct Subscribe { object_type: String, object_id: Uuid, on: bool }
async fn subscribe_h(ctx: Ctx, Json(b): Json<Subscribe>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    super::need_visible(&mut tx, &b.object_type, b.object_id).await?;
    sqlx::query("insert into subscriptions (user_id, object_type, object_id, muted) values (cur_user(),$1,$2,$3) on conflict (user_id, object_type, object_id) do update set muted = excluded.muted").bind(canonical(&b.object_type)).bind(b.object_id).bind(!b.on).execute(&mut *tx.c).await?;
    tx.commit().await?;
    Ok(Json(json!({"on": b.on})))
}
