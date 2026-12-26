//! People from outside the organisation on a board, and asking for access to something.
use super::model::Board;
use crate::{ctx::{App, Ctx, Tx}, error::{Error, Result, field, not_found}, platform::{self, notify::{Notice, How, notify, send}}};
use axum::{Json, Router, extract::{Path, Query}, http::StatusCode, routing::{get, post}};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new().route("/boards/{id}/guests", get(waiting).post(invite)).route("/boards/{id}/guests/{invite_id}", axum::routing::delete(withdraw))
        .route("/access-requests", get(list).post(ask)).route("/access-requests/{id}/decide", post(decide))
}
fn editor() -> String { "editor".into() } fn assigned() -> String { "assigned".into() }
fn check(access: &str, scope: &str) -> Result<()> {
    if !matches!(access, "editor" | "viewer") { return field("access", "Use editor or viewer"); }
    if !matches!(scope, "all" | "assigned") { return field("scope", "Use all or assigned"); }
    Ok(())
}
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Invite { email: String, #[serde(default = "editor")] access: String, #[serde(default = "assigned")] scope: String, #[serde(default)] item_ids: Vec<Uuid> }

/// Opens a board, and items on it by name. Wider access than they already have stays.
pub async fn open(tx: &mut Tx, user: Uuid, board: Uuid, access: &str, scope: &str, items: &[Uuid]) -> Result<()> {
    sqlx::query("insert into board_members (board_id, user_id, access, scope) values ($1, $2, $3, $4) on conflict (board_id, user_id) do update set access = case when board_members.access = 'viewer' then excluded.access else board_members.access end, scope = case when board_members.scope = 'all' then 'all' else excluded.scope end").bind(board).bind(user).bind(access).bind(scope).execute(&mut *tx.c).await?;
    show(tx, board, items, &[user]).await
}
/// Lets people who see only part of a board see these items too.
pub async fn show(tx: &mut Tx, board: Uuid, items: &[Uuid], users: &[Uuid]) -> Result<()> {
    if items.is_empty() || users.is_empty() { return Ok(()); }
    sqlx::query("insert into item_guests (item_id, user_id) select i.id, m.user_id from items i join board_members m on m.board_id = i.board_id and m.scope = 'assigned' where i.board_id = $1 and i.id = any($2) and m.user_id = any($3) on conflict do nothing").bind(board).bind(items).bind(users).execute(&mut *tx.c).await?;
    Ok(())
}
async fn on_board(tx: &mut Tx, board: Uuid, items: &[Uuid]) -> Result<()> {
    let n: i64 = sqlx::query_scalar("select count(distinct id) from items where id = any($1) and board_id = $2 and deleted_at is null").bind(items).bind(board).fetch_one(&mut *tx.c).await?;
    if n as usize == items.len() { Ok(()) } else { field("item_ids", "One of those items isn't on this board") }
}
async fn invite(ctx: Ctx, Path(id): Path<Uuid>, Json(mut b): Json<Invite>) -> Result<(StatusCode, Json<Value>)> {
    let mut tx = ctx.tx().await?; let board = Board::load(&mut tx, id).await?; board.need_owner()?; check(&b.access, &b.scope)?; b.item_ids.sort(); b.item_ids.dedup(); on_board(&mut tx, id, &b.item_ids).await?;
    let email = b.email.trim().to_lowercase(); if !crate::auth::valid_email(&email) { return field("email", "Enter a valid email address"); }
    let known: Option<(Uuid, String, bool)> = sqlx::query_as("select u.id, m.role, m.active from memberships m join users u on u.id = m.user_id where m.org_id = cur_org() and lower(u.email) = $1").bind(&email).fetch_optional(&mut *tx.c).await?;
    if let Some((user, role, active)) = known {
        if !active { return field("email", "That person's account is deactivated. An admin can activate it in Members."); }
        ctx.may("guests").or_else(|e| if role == "guest" { Err(e) } else { Ok(()) })?;
        open(&mut tx, user, id, &b.access, if role == "guest" { &b.scope } else { "all" }, &b.item_ids).await?;
        super::board::say(&mut tx, "members_changed", id, &board.name, json!({"added": [user], "removed": []})).await?; welcome(&mut tx, user, id, &board.name).await?;
        tx.commit().await?; return Ok((StatusCode::CREATED, Json(json!({"user_id": user, "email": email}))));
    }
    // One invitation per address: what an earlier one already gave comes along.
    let before: Option<(Option<Value>, Value, String)> = sqlx::query_as("select portal, boards, role from invites where org_id = cur_org() and email = $1 and accepted_at is null").bind(&email).fetch_optional(&mut *tx.c).await?;
    if before.as_ref().is_some_and(|x| x.2 != "guest") { return field("email", "That person is already invited as a colleague. Add them to the board once they have joined."); }
    let (portal, boards) = before.map_or((None, json!([])), |x| (x.0, x.1));
    let mut boards: Vec<Value> = boards.as_array().cloned().unwrap_or_default(); boards.retain(|x| x["board_id"] != json!(id));
    boards.push(json!({"board_id": id, "access": b.access, "scope": b.scope, "item_ids": b.item_ids}));
    let v = platform::org::send_invite(&mut tx, &ctx, &email, "guest", &[], portal, None).await?;
    sqlx::query("update invites set boards = $2 where id::text = $1 and org_id = cur_org()").bind(v["id"].as_str()).bind(json!(boards)).execute(&mut *tx.c).await?;
    tx.commit().await?; Ok((StatusCode::CREATED, Json(v)))
}
/// Called when an invitation is accepted, as the new person. The boards were checked when it was sent; whoever sent it must still own them.
pub async fn use_invite(tx: &mut Tx, invite: Uuid, user: Uuid) -> Result<()> {
    let found: Option<(Value, Option<Uuid>)> = sqlx::query_as("select boards, invited_by from invites where id = $1 and org_id = cur_org()").bind(invite).fetch_optional(&mut *tx.c).await?;
    let Some((boards, Some(by))) = found else { return Ok(()) }; if boards.as_array().is_none_or(|l| l.is_empty()) { return Ok(()); }
    let Some(sender) = crate::agents::later::behind_if_on(tx, Some(by), "invite", invite).await? else { return Ok(()) };
    let me = platform::become_who(tx, sender).await?;
    for x in boards.as_array().into_iter().flatten() {
        let Some(id) = x["board_id"].as_str().and_then(|s| s.parse::<Uuid>().ok()) else { continue }; let Ok(b) = Board::load(tx, id).await else { continue }; if b.need_owner().is_err() { continue; }
        let items: Vec<Uuid> = x["item_ids"].as_array().into_iter().flatten().filter_map(|s| s.as_str()?.parse().ok()).collect();
        open(tx, user, id, x["access"].as_str().unwrap_or("viewer"), x["scope"].as_str().unwrap_or("assigned"), &items).await?;
        welcome(tx, user, id, &b.name).await?;
    }
    platform::become_who(tx, me).await?; Ok(())
}
async fn welcome(tx: &mut Tx, user: Uuid, board: Uuid, name: &str) -> Result<()> { notify(tx, &[user], Notice { kind: "assigned", title: &format!("You now have access to {name}"), body: None, object_type: "board", object_id: board }).await.map(|_| ()) }
async fn waiting(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; Board::load(&mut tx, id).await?.need_owner()?;
    let v: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', i.id, 'email', i.email, 'access', b->>'access', 'scope', b->>'scope', 'created_at', i.created_at, 'expired', i.expires_at < now()) from invites i, jsonb_array_elements(i.boards) b where i.org_id = cur_org() and i.accepted_at is null and b->>'board_id' = $1::text order by i.created_at desc").bind(id.to_string()).fetch_all(&mut *tx.c).await?;
    Ok(Json(json!({"data": v})))
}
async fn withdraw(ctx: Ctx, Path((id, invite)): Path<(Uuid, Uuid)>) -> Result<StatusCode> {
    let mut tx = ctx.tx().await?; Board::load(&mut tx, id).await?.need_owner()?;
    // Nothing left in it means no invitation; a client's own page or another board keeps it alive.
    let left: Option<(Value, bool)> = sqlx::query_as("update invites i set boards = (select coalesce(jsonb_agg(b), '[]') from jsonb_array_elements(i.boards) b where b->>'board_id' <> $2) where i.id = $1 and i.org_id = cur_org() and i.accepted_at is null and i.boards @> jsonb_build_array(jsonb_build_object('board_id', $2)) returning boards, portal is not null").bind(invite).bind(id.to_string()).fetch_optional(&mut *tx.c).await?;
    let (boards, portal) = left.ok_or_else(|| not_found("Invitation"))?;
    if !portal && boards == json!([]) { sqlx::query("delete from invites where id = $1 and org_id = cur_org()").bind(invite).execute(&mut *tx.c).await?; }
    platform::audit(&mut tx, "deleted", "invite", invite, "", json!({"board_id": id})).await?; tx.commit().await?; Ok(StatusCode::NO_CONTENT)
}

// ───────────── asking for access ─────────────
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Ask { object_type: String, object_id: Uuid, #[serde(default)] note: Option<String> }
/// Always answers the same, so it can't be used to find out what exists.
async fn ask(ctx: Ctx, Json(b): Json<Ask>) -> Result<(StatusCode, Json<Value>)> {
    let kind = match b.object_type.as_str() { "board" | "item" | "project" => b.object_type.as_str(), _ => return field("object_type", "Use board, item or project") };
    let note = b.note.as_deref().map(str::trim).filter(|s| !s.is_empty()); if note.is_some_and(|n| n.chars().count() > 1000) { return field("note", "Keep it under 1,000 characters"); }
    ctx.app.limits.take("access-requests", &ctx.user.to_string(), 20, 3600)?;
    let mut tx = ctx.tx().await?; let said = Ok((StatusCode::ACCEPTED, Json(json!({"sent": true}))));
    let system = crate::ctx::Who { user: Some(ctx.user), ..crate::ctx::Who::system(tx.who.org, "user") }; let me = platform::become_who(&mut tx, system).await?;
    let board: Option<Uuid> = sqlx::query_scalar(match kind { "board" => "select id from boards where id = $1 and deleted_at is null", "item" => "select board_id from items where id = $1 and deleted_at is null", _ => "select board_id from projects where id = $1 and deleted_at is null" }).bind(b.object_id).fetch_optional(&mut *tx.c).await?.flatten();
    let project = kind == "project" && sqlx::query_scalar::<_, bool>("select exists(select 1 from projects where id = $1 and deleted_at is null)").bind(b.object_id).fetch_one(&mut *tx.c).await?;
    if board.is_none() && !project { return said; }
    // Whoever runs it: the board's owners and the project's manager. Admins when nobody does.
    let mut who: Vec<Uuid> = sqlx::query_scalar("select u from (select user_id as u from board_members where board_id = $1 and access = 'owner' union select created_by from boards where id = $1 union select manager_id from projects where deleted_at is null and (board_id = $1 or $3 and id = $2)) x join memberships m on m.user_id = x.u and m.org_id = cur_org() and m.active and m.role not in ('guest','viewer') where u <> $4").bind(board).bind(b.object_id).bind(project).bind(ctx.user).fetch_all(&mut *tx.c).await?;
    if who.is_empty() { who = sqlx::query_scalar("select user_id from memberships where org_id = cur_org() and active and role in ('owner','admin') and user_id <> $1").bind(ctx.user).fetch_all(&mut *tx.c).await?; }
    let new: Option<Uuid> = sqlx::query_scalar("insert into access_requests (user_id, object_type, object_id, board_id, note, deciders) values ($1, $2, $3, $4, $5, $6) on conflict (org_id, user_id, object_type, object_id) where status = 'open' and deleted_at is null do nothing returning id").bind(ctx.user).bind(kind).bind(b.object_id).bind(board).bind(note).bind(&who).fetch_optional(&mut *tx.c).await?;
    if new.is_some() {
        let (name, title): (String, String) = (sqlx::query_scalar("select name from users where id = $1").bind(ctx.user).fetch_one(&mut *tx.c).await?, platform::title_of(&mut tx, kind, b.object_id).await?);
        // About the person: a project's manager answers even when they aren't on its board themselves.
        send(&mut tx, &who, Notice { kind: "approval", title: &format!("{name} asks for access to {title}"), body: note, object_type: "user", object_id: ctx.user }, How { at: Some("/access"), ..Default::default() }).await?;
    }
    platform::become_who(&mut tx, me).await?; tx.commit().await?; said
}
#[derive(Deserialize)] struct ListQ { #[serde(default)] status: Option<String> }
const SHOWN: &str = "jsonb_build_object('id', r.id, 'user_id', r.user_id, 'name', u.name, 'email', u.email, 'color', u.color, 'avatar_url', u.avatar_url, 'role', m.role, 'object_type', r.object_type, 'object_id', r.object_id, 'board_id', r.board_id, 'title', case r.object_type when 'item' then (select name from items where id = r.object_id) when 'board' then (select name from boards where id = r.object_id) else (select name from projects where id = r.object_id) end, 'note', r.note, 'status', r.status, 'created_at', r.created_at, 'decided_at', r.decided_at)";
/// Those waiting for the reader's answer. Admins see all of them.
async fn list(ctx: Ctx, Query(q): Query<ListQ>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; if tx.who.role == "guest" { return Ok(Json(json!({"total": 0, "data": []}))); } let admin = tx.who.admin().is_ok();
    let v: Vec<Value> = sqlx::query_scalar(&format!("select {SHOWN} from access_requests r join users u on u.id = r.user_id join memberships m on m.user_id = u.id and m.org_id = r.org_id where r.deleted_at is null and ($1::text is null or r.status = $1) and ($2 or cur_user() = any(r.deciders)) order by r.status <> 'open', r.created_at desc limit 200")).bind(&q.status).bind(admin).fetch_all(&mut *tx.c).await?;
    Ok(Json(json!({"total": v.len(), "data": v})))
}
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Decide { grant: bool, #[serde(default = "editor")] access: String, #[serde(default)] scope: Option<String> }
async fn decide(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Decide>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; check(&b.access, b.scope.as_deref().unwrap_or("all"))?;
    type Req = (Uuid, String, Uuid, Option<Uuid>, String, Vec<Uuid>);
    let r: Option<Req> = sqlx::query_as("select user_id, object_type, object_id, board_id, status, deciders from access_requests where id = $1 and deleted_at is null for update").bind(id).fetch_optional(&mut *tx.c).await?;
    let (user, kind, object, board, status, deciders) = r.filter(|r| tx.who.admin().is_ok() || tx.who.role != "guest" && r.5.contains(&ctx.user)).ok_or_else(|| not_found("Request"))?; let _ = deciders;
    if status != "open" { return Err(Error::Conflict("Somebody already answered this".into())); }
    if b.grant { may_give(&mut tx, &kind, object, board).await?; }
    let them = platform::member(&mut tx, user).await?; if b.grant && them.is_none() { return Err(Error::Conflict("That person is no longer here".into())); }
    let title = platform::title_of(&mut tx, &kind, object).await?;
    if b.grant && let Some(them) = them {
        let guest = them.role == "guest"; if guest { ctx.may("guests")?; if kind == "project" && board.is_none() { return Err(Error::Conflict("This project has no board to show them. Add one, or invite them as a client on the client's page.".into())); } }
        let scope = if !guest { "all" } else { b.scope.as_deref().unwrap_or(if kind == "item" { "assigned" } else { "all" }) };
        if let Some(bo) = board { let items = if kind == "item" { vec![object] } else { vec![] }; open(&mut tx, user, bo, &b.access, scope, &items).await?; }
        if kind == "project" && !guest { sqlx::query("insert into project_members (project_id, user_id) select $1, $2 where not exists (select 1 from project_members where project_id = $1 and user_id = $2 and deleted_at is null)").bind(object).bind(user).execute(&mut *tx.c).await?; }
    }
    sqlx::query("update access_requests set status = $2, decided_by = cur_user(), decided_at = now() where id = $1").bind(id).bind(if b.grant { "granted" } else { "declined" }).execute(&mut *tx.c).await?;
    platform::audit(&mut tx, if b.grant { "granted" } else { "declined" }, "access_request", id, &title, json!({"user_id": user, "object_type": kind, "object_id": object, "access": b.access})).await?;
    if b.grant { let (t, o) = match (kind.as_str(), board) { ("project", Some(bo)) => ("board", bo), _ => (kind.as_str(), object) }; notify(&mut tx, &[user], Notice { kind: "approval", title: &format!("You now have access to {title}"), body: None, object_type: t, object_id: o }).await?; }
    else { sqlx::query("insert into notifications (user_id, kind, title, object_type, object_id, url) values ($1, 'approval', 'Your request for access was declined', 'user', $1, '/inbox')").bind(user).execute(&mut *tx.c).await?; }
    tx.commit().await?; Ok(Json(json!({"id": id, "status": if b.grant { "granted" } else { "declined" }})))
}
/// Asked at the time of the answer: somebody who lost the board since can't open it to others. A project's manager may, for its board.
async fn may_give(tx: &mut Tx, kind: &str, object: Uuid, board: Option<Uuid>) -> Result<()> {
    if tx.who.admin().is_ok() { return Ok(()); }
    let runs: bool = sqlx::query_scalar("select exists(select 1 from projects where deleted_at is null and manager_id = cur_user() and (board_id = $1 or $3 and id = $2))").bind(board).bind(object).bind(kind == "project").fetch_one(&mut *tx.c).await?;
    if runs { return Ok(()); }
    match board { Some(b) => Board::load(tx, b).await?.need_owner(), None => Err(Error::Forbidden("Only the project's manager or an admin can do this".into())) }
}
