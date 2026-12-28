//! People and groups an organisation's provider manages, told to us while signing in or through provisioning, and what a group gives here.
use super::{name_of, owner};
use crate::{ctx::{App, Ctx, Tx}, error::{Result, bad, field, not_found}, platform::{self, leave, org::keep_an_owner}};
use axum::{Json, Router, extract::Path, http::StatusCode, routing::{get, patch}};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/org/directory-groups", get(list).post(add)).route("/org/directory-groups/{id}", patch(update).delete(remove)) }

/// What accepting an invitation gives besides membership.
pub async fn use_invite(tx: &mut Tx, invite: Uuid, user: Uuid) -> Result<()> {
    sqlx::query("insert into bundle_holders (bundle_id, user_id) select b.id, $2 from invites i join access_bundles b on b.id = any(i.bundle_ids) and b.deleted_at is null where i.id = $1 on conflict do nothing").bind(invite).bind(user).execute(&mut *tx.c).await?;
    sqlx::query("insert into portal_people (user_id, company_id, finance, decide, project_ids, invited_by) select $2, c.id, coalesce((i.portal->>'finance')::boolean, false), coalesce((i.portal->>'decide')::boolean, false), case when jsonb_typeof(i.portal->'project_ids') = 'array' then array(select jsonb_array_elements_text(i.portal->'project_ids')::uuid) end, i.invited_by
        from invites i join companies c on c.id::text = i.portal->>'company_id' where i.id = $1 on conflict (org_id, user_id, company_id) do nothing").bind(invite).bind(user).execute(&mut *tx.c).await?;
    crate::boards::outside::use_invite(tx, invite, user).await?; crate::business::onboarding::joined(tx, user).await
}
/// Brings somebody the provider vouched for into the organisation. A waiting invitation decides the role; otherwise the default does.
pub async fn join(tx: &mut Tx, user: Uuid, email: &str, active: bool, how: &str) -> Result<()> {
    let invite: Option<(Uuid, String)> = sqlx::query_as("update invites set accepted_at = now() where org_id = cur_org() and lower(email) = $1 and accepted_at is null and expires_at > now() returning id, role").bind(email).fetch_optional(&mut *tx.c).await?;
    let default: Option<(String, Vec<Uuid>)> = sqlx::query_as("select default_role, default_bundles from sso_connections").fetch_optional(&mut *tx.c).await?;
    let (standard, bundles) = default.unwrap_or(("member".into(), vec![])); let role = invite.as_ref().map_or(standard, |i| i.1.clone());
    sqlx::query("insert into memberships (org_id, user_id, role, active) values (cur_org(), $1, $2, $3)").bind(user).bind(&role).bind(active).execute(&mut *tx.c).await?;
    sqlx::query("insert into people_profiles (user_id) values ($1) on conflict do nothing").bind(user).execute(&mut *tx.c).await?;
    match invite { Some((id, _)) => use_invite(tx, id, user).await?,
        None => { sqlx::query("insert into bundle_holders (bundle_id, user_id) select id, $2 from access_bundles where id = any($1) and deleted_at is null on conflict do nothing").bind(bundles).bind(user).execute(&mut *tx.c).await?; crate::business::onboarding::joined(tx, user).await?; } }
    platform::audit(tx, "joined", "member", user, email, json!({"role": role, "through": how})).await.map(|_| ())
}
/// A new account without a password. Its address was vouched for by an organisation that owns the domain, and no one else can already be inside.
pub async fn new_account(tx: &mut Tx, email: &str, name: &str) -> Result<Uuid> {
    let name: String = name.trim().chars().filter(|c| !c.is_control()).take(200).collect(); let name = if name.is_empty() { email.split('@').next().unwrap_or(email).to_string() } else { name };
    Ok(sqlx::query_scalar("insert into users (email, name, password_hash, email_verified_at) values ($1, $2, '!', now()) returning id").bind(email).bind(name).fetch_one(&mut *tx.c).await?)
}
/// Switches somebody on or off. Off ends every way in and all that works in their name at once; the last owner can't be switched off.
pub async fn set_active(tx: &mut Tx, user: Uuid, on: bool) -> Result<()> {
    let (role, was) = platform::org::target_role(tx, user).await?; if was == on { return Ok(()); }
    if !on && role == "owner" { keep_an_owner(tx, user).await?; }
    sqlx::query("update memberships set active = $2 where org_id = cur_org() and user_id = $1").bind(user).bind(on).execute(&mut *tx.c).await?;
    let mut data = json!({"changes": {"active": {"from": was, "to": on}}});
    if !on { let done = leave::cut(tx, user, None, &[]).await?; leave::tell_admins(tx, user, &done).await?; leave::merge(&mut data, done.note()); }
    let name = name_of(tx, user).await?;
    platform::audit(tx, "updated", "member", user, &name, data).await.map(|_| ())
}

// ── groups ──
const TEAM: &str = "team_members"; const BUNDLE: &str = "bundle_holders";
async fn gives(tx: &mut Tx, group: Uuid) -> Result<(Option<Uuid>, Option<Uuid>)> { sqlx::query_as("select team_id, bundle_id from directory_groups where id = $1 for update").bind(group).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Group")) }
/// Gives a group's team and bundle to these people.
async fn grant(tx: &mut Tx, group: Uuid, users: &[Uuid]) -> Result<()> {
    let (team, bundle) = gives(tx, group).await?;
    for (table, col, what) in [(TEAM, "team_id", team), (BUNDLE, "bundle_id", bundle)] {
        if let Some(w) = what { sqlx::query(&format!("insert into {table} ({col}, user_id) select $1, m.user_id from memberships m where m.org_id = cur_org() and m.user_id = any($2) and m.role <> 'guest' and not exists (select 1 from {table} t where t.{col} = $1 and t.user_id = m.user_id)")).bind(w).bind(users).execute(&mut *tx.c).await?; }
    }
    Ok(())
}
/// Takes them away again, unless another of the person's groups gives the same.
async fn revoke(tx: &mut Tx, group: Uuid, users: &[Uuid]) -> Result<()> {
    let (team, bundle) = gives(tx, group).await?;
    for (table, col, what) in [(TEAM, "team_id", team), (BUNDLE, "bundle_id", bundle)] {
        if let Some(w) = what { sqlx::query(&format!("delete from {table} t where t.{col} = $1 and t.user_id = any($2) and not exists (select 1 from directory_members d join directory_groups g on g.id = d.group_id where d.user_id = t.user_id and g.{col} = $1 and g.id <> $3)")).bind(w).bind(users).bind(group).execute(&mut *tx.c).await?; }
    }
    Ok(())
}
pub async fn enter(tx: &mut Tx, group: Uuid, users: &[Uuid]) -> Result<()> {
    let new: Vec<Uuid> = sqlx::query_scalar("insert into directory_members (group_id, user_id) select $1, m.user_id from memberships m where m.org_id = cur_org() and m.role <> 'guest' and m.user_id = any($2) on conflict do nothing returning user_id").bind(group).bind(users).fetch_all(&mut *tx.c).await?;
    if new.is_empty() { return Ok(()); } grant(tx, group, &new).await?; note(tx, group, json!({"added": new})).await
}
pub async fn leave(tx: &mut Tx, group: Uuid, users: &[Uuid]) -> Result<()> {
    let gone: Vec<Uuid> = sqlx::query_scalar("delete from directory_members where group_id = $1 and user_id = any($2) returning user_id").bind(group).bind(users).fetch_all(&mut *tx.c).await?;
    if gone.is_empty() { return Ok(()); } revoke(tx, group, &gone).await?; note(tx, group, json!({"removed": gone})).await
}
pub async fn members(tx: &mut Tx, group: Uuid) -> Result<Vec<Uuid>> { Ok(sqlx::query_scalar("select user_id from directory_members where group_id = $1 order by user_id").bind(group).fetch_all(&mut *tx.c).await?) }
pub async fn replace(tx: &mut Tx, group: Uuid, users: &[Uuid]) -> Result<()> {
    let out: Vec<Uuid> = members(tx, group).await?.into_iter().filter(|u| !users.contains(u)).collect(); leave(tx, group, &out).await?; enter(tx, group, users).await
}
async fn note(tx: &mut Tx, group: Uuid, data: Value) -> Result<()> { let n: String = sqlx::query_scalar("select name from directory_groups where id = $1").bind(group).fetch_one(&mut *tx.c).await?; platform::audit(tx, "updated", "directory_group", group, &n, data).await.map(|_| ()) }
pub async fn drop_group(tx: &mut Tx, group: Uuid) -> Result<()> {
    let all = members(tx, group).await?; revoke(tx, group, &all).await?;
    let n: String = sqlx::query_scalar("delete from directory_groups where id = $1 returning name").bind(group).fetch_one(&mut *tx.c).await?;
    platform::audit(tx, "deleted", "directory_group", group, &n, json!({})).await.map(|_| ())
}
/// Makes somebody's groups match what the provider said while signing in. Groups seen for the first time are kept, so an owner can say what they give.
pub async fn signed_in_with(tx: &mut Tx, user: Uuid, names: &[String]) -> Result<()> {
    let room: i64 = sqlx::query_scalar("select greatest(0, 500 - count(*)) from directory_groups where source = 'sso'").fetch_one(&mut *tx.c).await?;
    sqlx::query("insert into directory_groups (source, name) select 'sso', n from (select distinct on (lower(n)) n from unnest($1::text[]) n where not exists (select 1 from directory_groups g where g.source = 'sso' and lower(g.name) = lower(n)) order by lower(n) limit $2) x on conflict do nothing").bind(names).bind(room).execute(&mut *tx.c).await?;
    let rows: Vec<(Uuid, bool, bool)> = sqlx::query_as("select g.id, lower(g.name) in (select lower(n) from unnest($1::text[]) n), exists(select 1 from directory_members d where d.group_id = g.id and d.user_id = $2) from directory_groups g where g.source = 'sso' order by g.id").bind(names).bind(user).fetch_all(&mut *tx.c).await?;
    for (g, should, is) in rows { match (should, is) { (true, false) => enter(tx, g, &[user]).await?, (false, true) => leave(tx, g, &[user]).await?, _ => {} } }
    Ok(())
}

async fn show(tx: &mut Tx, id: Option<Uuid>) -> Result<Vec<Value>> {
    Ok(sqlx::query_scalar("select jsonb_build_object('id', g.id, 'source', g.source, 'name', g.name, 'team_id', g.team_id, 'team_name', t.name, 'bundle_id', g.bundle_id, 'bundle_name', b.name, 'members', (select count(*) from directory_members d where d.group_id = g.id)) from directory_groups g left join teams t on t.id = g.team_id left join access_bundles b on b.id = g.bundle_id where $1::uuid is null or g.id = $1 order by lower(g.name)").bind(id).fetch_all(&mut *tx.c).await?)
}
async fn list(ctx: Ctx) -> Result<Json<Value>> { ctx.who.admin()?; let mut tx = ctx.tx().await?; Ok(Json(json!({"data": show(&mut tx, None).await?}))) }
#[derive(Deserialize)] struct New { name: String }
async fn add(ctx: Ctx, Json(b): Json<New>) -> Result<(StatusCode, Json<Value>)> {
    owner(&ctx)?; let name = b.name.trim(); if name.is_empty() || name.len() > 300 { return field("name", "Enter the group's name as your provider sends it"); }
    let mut tx = ctx.tx().await?;
    let id: Option<Uuid> = sqlx::query_scalar("insert into directory_groups (source, name) values ('sso', $1) on conflict do nothing returning id").bind(name).fetch_optional(&mut *tx.c).await?;
    let Some(id) = id else { return field("name", "That group is already on the list") };
    platform::audit(&mut tx, "created", "directory_group", id, name, json!({})).await?; let v = show(&mut tx, Some(id)).await?.remove(0); tx.commit().await?; Ok((StatusCode::CREATED, Json(v)))
}
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Gives { team_id: Option<Uuid>, bundle_id: Option<Uuid> }
/// Says what a group gives. Both are set at once; leaving one out takes it away.
async fn update(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Gives>) -> Result<Json<Value>> {
    owner(&ctx)?; let mut tx = ctx.tx().await?; gives(&mut tx, id).await?;
    if let Some(t) = b.team_id { let ok: bool = sqlx::query_scalar("select exists(select 1 from teams where id = $1 and deleted_at is null)").bind(t).fetch_one(&mut *tx.c).await?; if !ok { return field("team_id", "Choose a team"); } }
    if let Some(x) = b.bundle_id { platform::access::known(&mut tx, &[x]).await?; }
    let all = members(&mut tx, id).await?; revoke(&mut tx, id, &all).await?;
    let name: String = sqlx::query_scalar("update directory_groups set team_id = $2, bundle_id = $3, updated_at = now() where id = $1 returning name").bind(id).bind(b.team_id).bind(b.bundle_id).fetch_one(&mut *tx.c).await?;
    grant(&mut tx, id, &all).await?;
    platform::audit(&mut tx, "updated", "directory_group", id, &name, json!({"team_id": b.team_id, "bundle_id": b.bundle_id})).await?;
    let v = show(&mut tx, Some(id)).await?.remove(0); tx.commit().await?; Ok(Json(v))
}
async fn remove(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> {
    owner(&ctx)?; let mut tx = ctx.tx().await?;
    let source: Option<String> = sqlx::query_scalar("select source from directory_groups where id = $1").bind(id).fetch_optional(&mut *tx.c).await?;
    if source.ok_or_else(|| not_found("Group"))? == "scim" { return bad("Your provider manages this group. Remove it there."); }
    drop_group(&mut tx, id).await?; tx.commit().await?; Ok(StatusCode::NO_CONTENT)
}
