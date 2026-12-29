//! The organisation: settings, people and their roles, teams, invitations, audit trail, export.
use super::{leave, mail::{self, Mail}};
use crate::{auth::valid_email, ctx::{App, Ctx, Tx, hash_token, new_token}, error::{Error, Result, field, not_found}};
use axum::{Json, Router, extract::{Path, Query}, http::{StatusCode, header}, response::{IntoResponse, Response}, routing::{delete, get, patch, put}};
use keystead_core::caps::{Access, Module};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new()
        .route("/org", get(show).patch(update)).route("/org/members", get(members)).route("/org/members/{user_id}", patch(update_member).delete(remove_member))
        .route("/org/invites", get(invites).post(invite)).route("/org/invites/{id}", delete(revoke_invite))
        .route("/teams/{id}/members", put(team_members))
        .route("/org/audit", get(audit_log)).route("/org/outbox", get(outbox)).route("/org/export", get(export))
}

async fn show(ctx: Ctx) -> Result<Json<Value>> {
    Ok(Json(sqlx::query_scalar("select case when $2 then org_outside(o) else to_jsonb(o) end from orgs o where id = $1").bind(ctx.who.org).bind(ctx.who.role == "guest").fetch_one(&ctx.app.pool).await?))
}
/// What the company's papers say about it. Checked here, because it ends up on every invoice.
const BRANDING: &[(&str, usize)] = &[("color", 7), ("vat_number", 40), ("bank_details", 1000), ("logo", 90_000), ("reg_number", 40), ("e_address", 60), ("email", 200), ("phone", 40)];
const ADDRESS: &[&str] = &["street", "line1", "line2", "city", "region", "state", "postal_code", "zip", "country"];
async fn check_branding(v: &Value) -> Result<()> {
    let wrong = |k: &str, m: &str| field::<()>(&format!("settings.branding.{k}"), m.to_string());
    let Some(b) = v.as_object() else { return if v.is_null() { Ok(()) } else { wrong("", "Must be an object") } };
    for (k, v) in b.iter().filter(|(_, v)| !v.is_null()) {
        if k == "address" {
            let ok = match v { Value::String(s) => s.len() <= 500, Value::Object(o) => o.iter().all(|(k, v)| ADDRESS.contains(&k.as_str()) && (v.is_null() || v.as_str().is_some_and(|s| s.len() <= 200))), _ => false };
            if !ok { return wrong(k, "Use street, city, region, postal_code and country, as text"); }
            continue;
        }
        let Some((_, max)) = BRANDING.iter().find(|x| x.0 == k) else { return wrong(k, "Is not one of the company's details") };
        let Some(s) = v.as_str().filter(|s| s.len() <= *max) else { return wrong(k, if k == "logo" { "This picture is too large. Use one under 65 KB" } else { "Must be text, and shorter" }) };
        if k == "e_address" && !s.trim().is_empty() && let Err(e) = keystead_core::einvoice::address(s) { return wrong(k, &e); }
        if k == "email" && !s.trim().is_empty() && !crate::auth::valid_email(s.trim()) { return wrong(k, "Enter a valid email address"); }
        if k == "color" && !(s.len() == 7 && s.starts_with('#') && s[1..].chars().all(|c| c.is_ascii_hexdigit())) { return wrong(k, "Use a colour such as #1a6b4f"); }
        if k == "logo" {
            let bytes = s.strip_prefix("data:image/").and_then(|l| l.split_once(";base64,")).filter(|(t, _)| matches!(*t, "png" | "jpeg")).and_then(|(_, d)| base64::Engine::decode(&base64::engine::general_purpose::STANDARD, d).ok());
            let Some(bytes) = bytes else { return wrong(k, "Use a PNG or JPEG picture, sent as data:image/png;base64,…") };
            if crate::agreements::paper::image_info(bytes).await.is_err() { return wrong(k, "That picture can't be read. Use a PNG or JPEG"); }
        }
    }
    Ok(())
}
async fn update(ctx: Ctx, Json(mut b): Json<Map<String, Value>>) -> Result<Json<Value>> {
    ctx.who.admin()?;
    let mut tx = ctx.tx().await?;
    for (k, v) in &b {
        let s = v.as_str();
        match k.as_str() {
            "name" => if !s.is_some_and(|s| !s.trim().is_empty() && s.len() <= 200) { return field(k, "Enter a name"); },
            "timezone" => if !s.is_some_and(|s| s.parse::<chrono_tz::Tz>().is_ok()) { return field(k, "Use a time zone name such as Europe/Berlin"); },
            "week_start" => if !v.as_i64().is_some_and(|n| (0..=6).contains(&n)) { return field(k, "Must be 0 (Sunday) to 6 (Saturday)"); },
            "workdays" => if !v.as_array().is_some_and(|a| !a.is_empty() && a.len() <= 7 && a.iter().all(|d| d.as_i64().is_some_and(|n| (0..=7).contains(&n)))) { return field(k, "Choose at least one weekday"); },
            "hours_per_day" => if !v.as_f64().is_some_and(|n| n > 0.0 && n <= 24.0) { return field(k, "Must be between 0 and 24"); },
            "time_locked_until" => if !(v.is_null() || s.is_some_and(|s| s.parse::<chrono::NaiveDate>().is_ok())) { return field(k, "Must be a date (YYYY-MM-DD)"); },
            "settings" => if !v.is_object() || v.to_string().len() > 100_000 { return field(k, "Must be an object"); } else { crate::insight::look::check_brands(&v["brand_palettes"])?; check_branding(&v["branding"]).await?; },
            "default_reach" => if !matches!(s, Some("assigned" | "team" | "all")) { return field(k, "Use assigned, team or all"); },
            "require_2fa" => match v.as_bool() {
                None => return field(k, "Must be true or false"),
                Some(true) => { let mine: bool = sqlx::query_scalar("select mfa from users where id = $1").bind(ctx.user).fetch_one(&mut *tx.c).await?; if !mine { return field(k, "Turn on two-factor authentication for yourself first"); } }
                _ => {}
            },
            "base_currency" => {
                if !s.is_some_and(|s| s.len() == 3 && s.chars().all(|c| c.is_ascii_uppercase())) { return field(k, "Use a 3-letter currency code"); }
                let changes_books: bool = sqlx::query_scalar("select exists(select 1 from orgs where id = $1 and base_currency <> $2) and exists(select 1 from documents)").bind(tx.who.org).bind(s).fetch_one(&mut *tx.c).await?;
                if changes_books { return field(k, "The base currency can't change once there are financial documents"); }
            }
            _ => return field(k, format!("`{k}` can't be changed")),
        }
    }
    let old: Value = sqlx::query_scalar("select to_jsonb(o) from orgs o where id = $1 for no key update").bind(tx.who.org).fetch_one(&mut *tx.c).await?;
    // The company's details change one by one: what isn't sent stays, and null takes one away.
    if let Some(new) = b.get_mut("settings").and_then(|s| s.get_mut("branding")) && let Some(add) = new.as_object().cloned() {
        let mut all = old["settings"]["branding"].as_object().cloned().unwrap_or_default(); all.extend(add); all.retain(|_, v| !v.is_null()); *new = Value::Object(all);
    }
    let new: Value = sqlx::query_scalar("update orgs o set name = trim(p.name), base_currency = p.base_currency, timezone = p.timezone, week_start = p.week_start, workdays = p.workdays, hours_per_day = p.hours_per_day, time_locked_until = p.time_locked_until, require_2fa = p.require_2fa, default_reach = p.default_reach, settings = o.settings || p.settings
        from jsonb_populate_record((select x from orgs x where x.id = $1), $2) p where o.id = $1 returning to_jsonb(o)").bind(tx.who.org).bind(Value::Object(b)).fetch_one(&mut *tx.c).await?;
    let org = tx.who.org;
    // The log says that the logo changed, without keeping the pictures.
    let brief = |v: &Value| { let mut v = v.clone(); if let Some(l) = v.pointer_mut("/settings/branding/logo") { *l = json!(format!("picture {}", &hash_token(l.as_str().unwrap_or(""))[..8])); } v };
    super::audit(&mut tx, "updated", "org", org, new["name"].as_str().unwrap_or(""), json!({"changes": crate::events::diff(&brief(&old), &brief(&new))})).await?;
    // Where clients send their money is worth a second pair of eyes.
    if old["settings"]["branding"]["bank_details"] != new["settings"]["branding"]["bank_details"] {
        let admins: Vec<Uuid> = sqlx::query_scalar("select user_id from memberships where org_id = cur_org() and active and role in ('owner','admin') and user_id <> $1").bind(ctx.user).fetch_all(&mut *tx.c).await?;
        let now = new["settings"]["branding"]["bank_details"].as_str().unwrap_or("nothing");
        super::notify::notify(&mut tx, &admins, super::notify::Notice { kind: "security", title: "The payment details on your invoices were changed", body: Some(&format!("Invoices now say: {now}. Check that this is right.")), object_type: "org", object_id: org }).await?;
    }
    tx.commit().await?;
    Ok(Json(new))
}

// ── members ──
fn rank(role: &str) -> Option<i32> { Some(match role { "owner" => 5, "admin" => 4, "manager" => 3, "member" => 2, "viewer" | "custom" => 1, "guest" => 0, _ => return None }) }
/// Admins manage people up to their own level; only owners make or touch owners.
pub(crate) fn may_manage(actor: &str, target: &str) -> Result<()> {
    let r = rank(target).ok_or_else(|| Error::Field { field: "role".into(), message: "Unknown role".into() })?;
    if r > rank(actor).unwrap_or(0) { Err(Error::Forbidden(if target == "owner" { "Only an owner can do this" } else { "That role is above your own" }.into())) } else { Ok(()) }
}
pub(super) fn valid_grant(g: &str) -> bool { g.split_once(':').is_some_and(|(m, a)| matches!(a, "analytics" | "read" | "edit" | "write") && Module::ALL.iter().any(|x| *x != Module::Privacy && x.key() == m)) }

async fn members(ctx: Ctx) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    // Guests are outsiders: they see names so people columns make sense, not contact details or permissions.
    let v: Value = sqlx::query_scalar("select coalesce(jsonb_agg(jsonb_build_object('user_id', u.id, 'name', u.name, 'email', case when $1 then null else u.email end, 'color', u.color, 'avatar_url', u.avatar_url, 'title', case when $1 then null else u.title end, 'role', m.role,
        'status', case when $1 then null when (u.settings->'status'->>'until')::timestamptz < now() then null else u.settings->'status' end,
        'away_until', case when not $1 then (select max(f.end_date) from time_off f where f.user_id = u.id and f.status = 'approved' and f.deleted_at is null and current_date between f.start_date and f.end_date) end,
        'grants', case when $1 then '{}' else m.grants end, 'reach', case when $1 then null else m.reach end, 'bundle_ids', case when $1 then '{}' else array(select h.bundle_id from bundle_holders h join access_bundles b on b.id = h.bundle_id and b.deleted_at is null where h.user_id = u.id) end, 'active', m.active, 'totp_enabled', case when $2 then u.mfa end, 'last_seen_at', case when $2 then u.last_seen_at end, 'created_at', case when $1 then null else m.created_at end,
        'team_ids', case when $1 then '{}' else array(select tm.team_id from team_members tm join teams t on t.id = tm.team_id and t.deleted_at is null where tm.user_id = u.id) end, 'lead_team_ids', case when $1 then '{}' else array(select team_id from team_members where user_id = u.id and lead) end) order by u.name), '[]')
        from memberships m join users u on u.id = m.user_id where m.org_id = cur_org()
        -- One client must not learn who the others are, and someone with no board has no use for the team's names either.
        and (not $1 or m.role <> 'guest' and exists (select 1 from board_members where user_id = cur_user()) or m.user_id = cur_user() or exists (select 1 from board_members a join board_members b on b.board_id = a.board_id where a.user_id = cur_user() and b.user_id = m.user_id))").bind(ctx.who.role == "guest").bind(ctx.who.admin().is_ok()).fetch_one(&mut *tx.c).await?;
    Ok(Json(v))
}

/// Locks the organisation's memberships so two simultaneous demotions can't remove the last owner.
pub(crate) async fn target_role(tx: &mut Tx, user: Uuid) -> Result<(String, bool)> {
    // Not "for update": every row anybody writes names its organisation, and would wait for this.
    sqlx::query("select 1 from orgs where id = cur_org() for no key update").execute(&mut *tx.c).await?;
    sqlx::query_as("select role, active from memberships where org_id = cur_org() and user_id = $1").bind(user).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Member"))
}
pub(crate) async fn keep_an_owner(tx: &mut Tx, leaving: Uuid) -> Result<()> {
    let others: bool = sqlx::query_scalar("select exists(select 1 from memberships where org_id = cur_org() and role = 'owner' and active and user_id <> $1)").bind(leaving).fetch_one(&mut *tx.c).await?;
    if others { Ok(()) } else { Err(Error::Conflict("An organisation needs at least one owner. Make someone else an owner first.".into())) }
}
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct MemberPatch { role: Option<String>, grants: Option<Vec<String>>, active: Option<bool> }
async fn update_member(ctx: Ctx, Path(user): Path<Uuid>, Json(b): Json<MemberPatch>) -> Result<Json<Value>> {
    ctx.who.admin()?;
    let mut tx = ctx.tx().await?;
    let (role, active) = target_role(&mut tx, user).await?;
    may_manage(&ctx.who.role, &role)?;
    let next = b.role.clone().unwrap_or_else(|| role.clone());
    may_manage(&ctx.who.role, &next)?;
    if let Some(g) = b.grants.iter().flatten().find(|g| !valid_grant(g)) { return field("grants", format!("`{g}` isn't a permission")); }
    let stays = b.active.unwrap_or(active);
    if role == "owner" && active && (next != "owner" || !stays) { keep_an_owner(&mut tx, user).await?; }
    let grants: Vec<String> = sqlx::query_scalar("update memberships set role = $2, grants = coalesce($3, grants), active = $4 where org_id = cur_org() and user_id = $1 returning grants").bind(user).bind(&next).bind(&b.grants).bind(stays).fetch_one(&mut *tx.c).await?;
    let mut data = json!({"changes": {"role": {"from": role, "to": next}, "active": {"from": active, "to": stays}}, "grants": grants});
    if !stays { leave::merge(&mut data, leave::cut(&mut tx, user, None, &[]).await?.note()); }
    let name: String = sqlx::query_scalar("select name from users where id = $1").bind(user).fetch_one(&mut *tx.c).await?;
    super::audit(&mut tx, "updated", "member", user, &name, data).await?;
    tx.commit().await?;
    Ok(Json(json!({"user_id": user, "role": next, "active": stays, "grants": grants})))
}
async fn remove_member(ctx: Ctx, Path(user): Path<Uuid>) -> Result<StatusCode> {
    // Anyone may leave; removing somebody else takes an admin.
    if user != ctx.user { ctx.who.admin()?; }
    let mut tx = ctx.tx().await?;
    let (role, active) = target_role(&mut tx, user).await?;
    may_manage(&ctx.who.role, &role)?;
    if role == "owner" && active { keep_an_owner(&mut tx, user).await?; }
    let mut data = json!({"role": role}); leave::merge(&mut data, leave::cut(&mut tx, user, None, &[]).await?.note());
    remove_everywhere(&mut tx, user).await?;
    let name: String = sqlx::query_scalar("select name from users where id = $1").bind(user).fetch_one(&mut *tx.c).await?;
    super::audit(&mut tx, "deleted", "member", user, &name, data).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
/// Takes somebody whose access has ended out of every list. What they made keeps their name.
pub(crate) async fn remove_everywhere(tx: &mut Tx, user: Uuid) -> Result<()> {
    for t in ["team_members", "board_members", "workspace_members", "subscriptions", "bundle_holders", "portal_people", "notification_mail", "sso_identities", "directory_members", "directory_people"] { sqlx::query(&format!("delete from {t} where user_id = $1")).bind(user).execute(&mut *tx.c).await?; }
    sqlx::query("delete from alerts where owner_id = $1 and not shared").bind(user).execute(&mut *tx.c).await?;
    sqlx::query("delete from memberships where org_id = cur_org() and user_id = $1").bind(user).execute(&mut *tx.c).await?;
    Ok(())
}

#[derive(Deserialize)] struct TeamMembers { user_ids: Vec<Uuid>, #[serde(default)] lead_ids: Vec<Uuid> }
async fn team_members(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<TeamMembers>) -> Result<Json<Value>> {
    ctx.who.need(Module::Admin, Access::Write)?;
    let mut tx = ctx.tx().await?;
    let name: Option<String> = sqlx::query_scalar("select name from teams where id = $1 and deleted_at is null for update").bind(id).fetch_optional(&mut *tx.c).await?;
    let name = name.ok_or_else(|| not_found("Team"))?;
    let mut all = b.user_ids; all.extend(&b.lead_ids); all.sort(); all.dedup();
    let known: i64 = sqlx::query_scalar("select count(*) from memberships where org_id = cur_org() and user_id = any($1)").bind(&all).fetch_one(&mut *tx.c).await?;
    if known != all.len() as i64 { return field("user_ids", "Someone on that list isn't a member of this organisation"); }
    // Joining a team that holds bundles is being given rights, and only admins give those.
    let held: bool = sqlx::query_scalar("select exists(select 1 from bundle_holders h join access_bundles b on b.id = h.bundle_id and b.deleted_at is null where h.team_id = $1)").bind(id).fetch_one(&mut *tx.c).await?;
    if held { ctx.who.admin()?; }
    sqlx::query("delete from team_members where team_id = $1").bind(id).execute(&mut *tx.c).await?;
    sqlx::query("insert into team_members (team_id, user_id, lead) select $1, u, u = any($3) from unnest($2::uuid[]) u").bind(id).bind(&all).bind(&b.lead_ids).execute(&mut *tx.c).await?;
    super::audit(&mut tx, "updated", "team", id, &name, json!({"members": all, "leads": b.lead_ids})).await?;
    tx.commit().await?;
    Ok(Json(json!({"id": id, "user_ids": all, "lead_ids": b.lead_ids})))
}

// ── invitations ──
async fn invites(ctx: Ctx) -> Result<Json<Value>> {
    ctx.who.admin()?;
    Ok(Json(sqlx::query_scalar("select coalesce(jsonb_agg(jsonb_build_object('id', i.id, 'email', i.email, 'role', i.role, 'bundle_ids', i.bundle_ids, 'invited_by', i.invited_by, 'invited_by_name', u.name, 'created_at', i.created_at, 'expires_at', i.expires_at, 'expired', i.expires_at < now()) order by i.created_at desc), '[]') from invites i left join users u on u.id = i.invited_by where i.org_id = $1 and i.accepted_at is null").bind(ctx.who.org).fetch_one(&ctx.app.pool).await?))
}
#[derive(Deserialize)] struct NewInvite { email: String, #[serde(default)] role: Option<String>, #[serde(default)] bundle_ids: Vec<Uuid> }
async fn invite(ctx: Ctx, Json(mut b): Json<NewInvite>) -> Result<impl IntoResponse> {
    ctx.who.admin()?;
    let email = b.email.trim().to_lowercase();
    if !valid_email(&email) { return field("email", "Enter a valid email address"); }
    let role = b.role.unwrap_or_else(|| "member".into());
    may_manage(&ctx.who.role, &role)?;
    let mut tx = ctx.tx().await?;
    b.bundle_ids.sort(); b.bundle_ids.dedup(); super::access::known(&mut tx, &b.bundle_ids).await?;
    let v = send_invite(&mut tx, &ctx, &email, &role, &b.bundle_ids, None, None).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(v)))
}
/// Creates and mails an invitation. Whether the caller may invite someone like this must already be checked.
pub async fn send_invite(tx: &mut Tx, ctx: &Ctx, email: &str, role: &str, bundles: &[Uuid], portal: Option<Value>, client: Option<&str>) -> Result<Value> {
    if role == "guest" { ctx.may("guests")?; }
    ctx.app.limits.take("invites", &ctx.who.org.to_string(), 200, 3600)?;
    let already: bool = sqlx::query_scalar("select exists(select 1 from memberships m join users u on u.id = m.user_id where m.org_id = cur_org() and lower(u.email) = $1 and (m.active or m.role = 'owner'))").bind(email).fetch_one(&mut *tx.c).await?;
    if already { return field("email", "That person is already a member"); }
    // An invitation this person couldn't have issued isn't theirs to replace.
    let pending: Option<String> = sqlx::query_scalar("select role from invites where org_id = cur_org() and email = $1 and accepted_at is null").bind(email).fetch_optional(&mut *tx.c).await?;
    if let Some(r) = pending { may_manage(&ctx.who.role, &r)?; if r != "guest" { ctx.who.admin()?; } }
    sqlx::query("delete from invites where org_id = cur_org() and email = $1 and accepted_at is null").bind(email).execute(&mut *tx.c).await?;
    let token = new_token("");
    let id: Uuid = sqlx::query_scalar("insert into invites (org_id, email, role, token_hash, invited_by, bundle_ids, portal) values (cur_org(), $1, $2, $3, $4, $5, $6) returning id").bind(email).bind(role).bind(hash_token(&token)).bind(ctx.user).bind(bundles).bind(&portal).fetch_one(&mut *tx.c).await?; crate::agents::later::mark(tx, "invite", id).await?;
    let url = format!("{}/invite/{token}", ctx.app.cfg.public_url);
    let (org, by): (String, String) = sqlx::query_as("select o.name, u.name from orgs o, users u where o.id = cur_org() and u.id = $1").bind(ctx.user).fetch_one(&mut *tx.c).await?;
    let (heading, body) = match client { Some(c) => (format!("Your projects with {org}"), format!("{by} set up a page where you can follow {c}'s projects with {org}, send files and messages, and see what is waiting for you. The invitation is valid for 14 days.")), None => (format!("Join {org}"), format!("{by} invited you to work together in {org}. The invitation is valid for 14 days.")) };
    mail::queue(tx, Mail { to: email, subject: &format!("{by} invited you to {org}"), heading: &heading, body: &body, button: Some(("Accept invitation", &url)), table: None, sensitive: true, related: Some(("invite", id)), purpose: mail::Purpose::Transactional, ..Default::default() }).await?;
    super::audit(tx, "created", "invite", id, email, json!({"role": role, "bundle_ids": bundles, "portal": portal})).await?;
    Ok(json!({"id": id, "url": url, "email": email, "role": role}))
}
async fn revoke_invite(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> {
    ctx.who.admin()?;
    let mut tx = ctx.tx().await?;
    let row: Option<(String, String)> = sqlx::query_as("delete from invites where id = $1 and org_id = cur_org() and accepted_at is null returning email, role").bind(id).fetch_optional(&mut *tx.c).await?;
    let (email, role) = row.ok_or_else(|| not_found("Invitation"))?;
    may_manage(&ctx.who.role, &role)?;
    super::audit(&mut tx, "deleted", "invite", id, &email, json!({})).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

// ── audit, outbox, export ──
#[derive(Deserialize)] struct AuditQ { object_type: Option<String>, actor_id: Option<Uuid>, before: Option<i64>, limit: Option<i64> }
async fn audit_log(ctx: Ctx, Query(q): Query<AuditQ>) -> Result<Json<Value>> {
    ctx.who.admin()?;
    let mut tx = ctx.tx().await?;
    let mut rows: Vec<Value> = sqlx::query_scalar("select to_jsonb(e) - 'org_id' - 'processed_at' || jsonb_build_object('actor_name', u.name, 'agent_name', g.name) from events e left join users u on u.id = e.actor_id left join agents g on g.id = e.agent_id
        where ($1::text is null or e.object_type = $1) and ($2::uuid is null or e.actor_id = $2) and ($3::bigint is null or e.id < $3) order by e.id desc limit $4")
        .bind(q.object_type).bind(q.actor_id).bind(q.before).bind(q.limit.unwrap_or(100).clamp(1, 500)).fetch_all(&mut *tx.c).await?;
    // Admins learn that something happened to a private object, not what is in it.
    super::feed::redact(&mut tx, &mut rows, false).await?;
    Ok(Json(json!({"data": rows})))
}

#[derive(Deserialize)] struct OutboxQ { status: Option<String>, limit: Option<i64> }
async fn outbox(ctx: Ctx, Query(q): Query<OutboxQ>) -> Result<Json<Value>> {
    ctx.who.admin()?;
    let mut tx = ctx.tx().await?;
    // A message carrying a sign-in link would let whoever reads this list become its recipient.
    let mut rows: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', id, 'to_email', to_email, 'subject', subject, 'status', status, 'attempts', attempts, 'error', error, 'sent_at', sent_at, 'created_at', created_at, 'sensitive', sensitive, 'body_text', case when sensitive then null else body_text end, 'related_type', related_type, 'related_id', related_id)
        from email_outbox where deleted_at is null and ($1::text is null or status = $1) order by created_at desc limit $2").bind(q.status).bind(q.limit.unwrap_or(100).clamp(1, 500)).fetch_all(&mut *tx.c).await?;
    // As in the audit log: admins see that a mail went out about a private object, not what it said.
    for r in &mut rows {
        let (Some(kind), Some(id)) = (r["related_type"].as_str().map(str::to_string), r["related_id"].as_str().and_then(|s| s.parse().ok())) else { continue };
        if !super::visible_in_history(&mut tx, &kind, id).await? { r["subject"] = "About something private".into(); r["body_text"] = Value::Null; }
    }
    Ok(Json(json!({"data": rows, "configured": ctx.app.cfg.smtp_url.is_some()})))
}

/// Everything the organisation owns, minus secrets and machine logs.
#[derive(Deserialize)] struct ExportQ { format: Option<String> }
async fn export(ctx: Ctx, Query(q): Query<ExportQ>) -> Result<Response> {
    if ctx.who.role != "owner" { return Err(Error::Forbidden("Only an owner can export the organisation".into())); }
    ctx.may("exports")?;
    let format = q.format.as_deref().unwrap_or("json"); if !matches!(format, "json" | "zip") { return field("format", "Use json or zip"); }
    let mut tx = ctx.tx().await?; let (id, name): (Uuid, String) = sqlx::query_as("select id, name from orgs where id = cur_org()").fetch_one(&mut *tx.c).await?;
    super::audit(&mut tx, "exported", "org", id, &name, json!({"format": format})).await?;
    if format == "zip" { return super::takeaway::archive(ctx, tx).await; }
    let all = everything(&mut tx).await?; tx.commit().await?;
    Ok(([(header::CONTENT_DISPOSITION, "attachment; filename=\"organisation-export.json\"")], Json(all)).into_response())
}
/// Every record the organisation has, without secrets.
pub async fn everything(tx: &mut Tx) -> Result<Value> {
    let tables: Vec<String> = sqlx::query_scalar("select c.table_name::text from information_schema.columns c join information_schema.tables t using (table_schema, table_name) where c.table_schema = 'core' and c.column_name = 'org_id' and t.table_type = 'BASE TABLE'
        and c.table_name not in ('sessions','api_tokens','agent_requests','agent_calls','agent_days','agent_marks','invites','events','email_outbox','webhook_deliveries','automation_runs','automation_run_steps','alert_states','notifications','notification_mail','agreement_codes','agreement_links','agreement_form_links','agreement_jobs','agreement_progress','signing_secrets','signing_settings','signing_sessions','room_links','auth_ceremonies','org_security','org_domains','sso_connections','security_log','security_log_heads','calendar_feeds','calendar_sources','mail_apps','mailboxes','logged_mails','booking_links','calendar_events','time_rules','time_answers','ai_connections','assistant_chats','assistant_turns') order by 1").fetch_all(&mut *tx.c).await?;
    let mut data = Map::new();
    for t in tables {
        let scope = if t == "memberships" { "where org_id = cur_org()" } else { "" };
        let rows: Value = sqlx::query_scalar(&format!("select coalesce(jsonb_agg(to_jsonb(t) - 'org_id' - 'secret' - 'token' - 'hook_hash' - 'chat_url' - 'password_hash' - 'storage_key'), '[]') from {t} t {scope}")).fetch_one(&mut *tx.c).await?;
        data.insert(t, rows);
    }
    let users: Value = sqlx::query_scalar("select coalesce(jsonb_agg(jsonb_build_object('id', u.id, 'name', u.name, 'email', u.email, 'title', u.title)), '[]') from users u join memberships m on m.user_id = u.id where m.org_id = cur_org()").fetch_one(&mut *tx.c).await?;
    data.insert("users".into(), users);
    let org: Value = sqlx::query_scalar("select to_jsonb(o) from orgs o where id = cur_org()").fetch_one(&mut *tx.c).await?;
    Ok(json!({"format": "keystead-export", "version": 1, "exported_at": chrono::Utc::now(), "org": org, "data": data}))
}
