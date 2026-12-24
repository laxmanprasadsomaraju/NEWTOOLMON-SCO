//! The inbox: who hears about what, and how they read, snooze or mute it.
use super::{delivery::{self, Line, Prefs}, updates::canonical};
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

/// Roles that can be named where people are.
pub const ROLES: &[&str] = &["owner", "admin", "manager", "member"];
/// Kinds where repeats about the same thing become one line with a count.
const FOLDED: &[&str] = &["comment", "automation", "alert"];

/// Tells people about something. The actor, people who muted it, people who can't see it and duplicates are skipped.
/// Returns who was told.
pub async fn notify(tx: &mut Tx, users: &[Uuid], n: Notice<'_>) -> Result<Vec<Uuid>> { send(tx, users, n, How::default()).await }
/// The same, opening `at` instead of the object's own page.
pub async fn notify_at(tx: &mut Tx, users: &[Uuid], n: Notice<'_>, at: Option<&str>) -> Result<Vec<Uuid>> { send(tx, users, n, How { at, ..Default::default() }).await }
/// Where it leads, which automation or alert says it, and whether that wants the inbox and mail used at all.
pub struct How<'a> { pub at: Option<&'a str>, pub source: Option<(&'a str, Uuid)>, pub inbox: bool, pub email: bool }
impl Default for How<'_> { fn default() -> Self { How { at: None, source: None, inbox: true, email: true } } }
pub async fn send(tx: &mut Tx, users: &[Uuid], n: Notice<'_>, how: How<'_>) -> Result<Vec<Uuid>> {
    let mut users = users.to_vec(); users.sort(); users.dedup();
    // An agent is not its person: they have to hear what it asks them.
    users.retain(|u| Some(*u) != tx.who.user || tx.who.agent.is_some() && n.kind == "approval");
    if users.is_empty() { return Ok(users); }
    let path = match how.at { Some(p) => p.to_string(), None => super::path_of(n.object_type, n.object_id, super::board_of(tx, n.object_type, n.object_id).await?) };
    let (source_type, source_id) = how.source.unzip();
    let mut told = vec![];
    for user in users {
        let muted: Vec<String> = sqlx::query_scalar("select object_type from subscriptions where user_id = $1 and muted and (object_type = $2 and object_id = $3 or object_type = $4 and object_id = $5)").bind(user).bind(n.object_type).bind(n.object_id).bind(source_type).bind(source_id).fetch_all(&mut *tx.c).await?;
        // Being addressed by name, or asked for a decision, gets through a mute; general chatter doesn't.
        if !muted.is_empty() && !matches!(n.kind, "mention" | "assigned" | "comment_assigned" | "approval") { continue; }
        if !super::visible_to(tx, user, n.object_type, n.object_id).await? { continue; }
        let email: String = sqlx::query_scalar("select email from users where id = $1").bind(user).fetch_one(&mut *tx.c).await?;
        let prefs = Prefs::load(tx, user).await?;
        let mut repeated = false;
        if how.inbox && prefs.inbox(n.kind) {
            let open: Option<(Uuid, bool)> = if FOLDED.contains(&n.kind) { sqlx::query_as("select id, updated_at > now() - interval '10 minutes' from notifications where user_id = $1 and kind = $2 and object_id = $3 and source_id is not distinct from $4 and read_at is null and archived_at is null and snoozed_until is null and deleted_at is null and created_at > now() - interval '1 day' order by created_at desc limit 1 for update").bind(user).bind(n.kind).bind(n.object_id).bind(source_id).fetch_optional(&mut *tx.c).await? } else { None };
            if let Some((id, recent)) = open {
                repeated = recent;
                sqlx::query("update notifications set count = count + 1, earlier = (jsonb_build_array(jsonb_build_object('title', title, 'body', body, 'at', created_at)) || case when jsonb_array_length(earlier) >= 20 then earlier - 19 else earlier end), title = $2, body = $3, url = $4, created_at = now() where id = $1").bind(id).bind(n.title).bind(n.body).bind(&path).execute(&mut *tx.c).await?;
            } else {
                sqlx::query("insert into notifications (user_id, kind, title, body, object_type, object_id, url, source_type, source_id) values ($1,$2,$3,$4,$5,$6,$7,$8,$9)").bind(user).bind(n.kind).bind(n.title).bind(n.body).bind(n.object_type).bind(n.object_id).bind(&path).bind(source_type).bind(source_id).execute(&mut *tx.c).await?;
            }
        }
        if how.email { delivery::email(tx, user, &email, &prefs, &Line { kind: n.kind, title: n.title, body: n.body, object_type: n.object_type, object_id: n.object_id, url: &path, source: how.source }, repeated).await?; }
        told.push(user);
    }
    Ok(told)
}

pub async fn mute(tx: &mut Tx, user: Uuid, object_type: &str, id: Uuid) -> Result<()> {
    sqlx::query("insert into subscriptions (user_id, object_type, object_id, muted) values ($1,$2,$3,true) on conflict (user_id, object_type, object_id) do update set muted = true").bind(user).bind(object_type).bind(id).execute(&mut *tx.c).await?;
    Ok(())
}
pub async fn subscribe(tx: &mut Tx, user: Uuid, object_type: &str, id: Uuid) -> Result<()> {
    sqlx::query("insert into subscriptions (user_id, object_type, object_id) values ($1,$2,$3) on conflict do nothing").bind(user).bind(object_type).bind(id).execute(&mut *tx.c).await?;
    Ok(())
}
pub async fn subscribers(tx: &mut Tx, object_type: &str, id: Uuid) -> Result<Vec<Uuid>> {
    Ok(sqlx::query_scalar("select user_id from subscriptions where object_type = $1 and object_id = $2 and not muted").bind(object_type).bind(id).fetch_all(&mut *tx.c).await?)
}
/// Active members behind a list of (kind, id) people references, teams and roles expanded.
pub async fn people(tx: &mut Tx, refs: &[(String, String)]) -> Result<Vec<Uuid>> {
    let ids = |team: bool| refs.iter().filter(|r| r.0 != "role" && (r.0 == "team") == team).filter_map(|r| r.1.parse().ok()).collect::<Vec<Uuid>>();
    let roles: Vec<&str> = refs.iter().filter(|r| r.0 == "role").map(|r| r.1.as_str()).collect();
    Ok(sqlx::query_scalar("select user_id from memberships where org_id = cur_org() and active and (user_id = any($1) or role = any($3) or user_id in (select user_id from team_members where team_id = any($2)))").bind(ids(false)).bind(ids(true)).bind(&roles).fetch_all(&mut *tx.c).await?)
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
        if !ok { r["title"] = "No longer available to you".into(); r["body"] = Value::Null; r["url"] = Value::Null; r["earlier"] = json!([]); }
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
