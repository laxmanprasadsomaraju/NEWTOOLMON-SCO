//! Bundles: named sets of rights and reach, given to people or teams. What they add up to is worked out in SQL (migration 0010).
use crate::{ctx::{App, Ctx, Tx}, error::{Error, Result, field, not_found}};
use axum::{Json, Router, extract::Path, http::StatusCode, routing::{get, patch, put}};
use keystead_core::caps::{self, Access, Module};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new().route("/org/bundles", get(list).post(create)).route("/org/bundles/{id}", patch(update).delete(remove)).route("/org/bundles/{id}/holders", put(holders))
        .route("/org/members/{user_id}/access", get(effective)).route("/org/members/{user_id}/bundles", put(member_bundles))
}

const SHOW: &str = "select jsonb_build_object('id', b.id, 'name', b.name, 'description', b.description, 'color', b.color, 'grants', b.grants, 'reach', b.reach, 'company_ids', b.company_ids, 'project_ids', b.project_ids, 'created_at', b.created_at, 'updated_at', b.updated_at,
    'companies', coalesce((select jsonb_agg(jsonb_build_object('id', c.id, 'name', c.name) order by c.name) from companies c where c.id = any(b.company_ids) and c.deleted_at is null), '[]'),
    'projects', coalesce((select jsonb_agg(jsonb_build_object('id', p.id, 'name', p.name) order by p.name) from projects p where p.id = any(b.project_ids) and p.deleted_at is null), '[]'),
    'user_ids', array(select user_id from bundle_holders h where h.bundle_id = b.id and user_id is not null), 'team_ids', array(select team_id from bundle_holders h where h.bundle_id = b.id and team_id is not null)) from access_bundles b where b.deleted_at is null";

async fn show(tx: &mut Tx, id: Uuid) -> Result<Value> { sqlx::query_scalar(&format!("{SHOW} and b.id = $1")).bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Bundle")) }
async fn list(ctx: Ctx) -> Result<Json<Value>> {
    ctx.who.admin()?; let mut tx = ctx.tx().await?;
    let rows: Vec<Value> = sqlx::query_scalar(&format!("{SHOW} order by lower(b.name)")).fetch_all(&mut *tx.c).await?;
    Ok(Json(json!({"data": rows})))
}

#[derive(Deserialize, Default)] #[serde(deny_unknown_fields, default)]
struct Body { name: Option<String>, description: Option<String>, color: Option<String>, grants: Option<Vec<String>>, #[serde(deserialize_with = "present")] reach: Option<Option<String>>, company_ids: Option<Vec<Uuid>>, project_ids: Option<Vec<Uuid>> }
/// Tells `"reach": null` (say nothing about reach) from a body that doesn't mention it.
fn present<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<Option<String>>, D::Error> { Option::deserialize(d).map(Some) }

async fn check(tx: &mut Tx, b: &Body, id: Option<Uuid>) -> Result<()> {
    if let Some(n) = &b.name {
        if n.trim().is_empty() || n.chars().count() > 80 { return field("name", "Enter a name of up to 80 characters"); }
        let taken: bool = sqlx::query_scalar("select exists(select 1 from access_bundles where lower(name) = lower(trim($1)) and deleted_at is null and id is distinct from $2)").bind(n).bind(id).fetch_one(&mut *tx.c).await?;
        if taken { return field("name", "There is already a bundle with this name"); }
    }
    if b.description.as_ref().is_some_and(|d| d.chars().count() > 500) { return field("description", "Keep it under 500 characters"); }
    if let Some(c) = &b.color && (c.len() != 7 || !c.starts_with('#') || !c[1..].chars().all(|c| c.is_ascii_hexdigit())) { return field("color", "Use a colour such as #5b5bd6"); }
    if let Some(g) = b.grants.iter().flatten().find(|g| !super::org::valid_grant(g)) { return field("grants", format!("`{g}` isn't a permission")); }
    if let Some(Some(r)) = &b.reach && !matches!(r.as_str(), "assigned" | "team" | "all") { return field("reach", "Use assigned, team or all"); }
    for (name, table, ids) in [("company_ids", "companies", &b.company_ids), ("project_ids", "projects", &b.project_ids)] {
        let Some(ids) = ids else { continue };
        if ids.len() > 500 { return field(name, "Choose up to 500"); }
        let known: i64 = sqlx::query_scalar(&format!("select count(*) from {table} where id = any($1)")).bind(ids).fetch_one(&mut *tx.c).await?;
        if known != ids.iter().collect::<std::collections::HashSet<_>>().len() as i64 { return field(name, "Something on this list no longer exists"); }
    }
    Ok(())
}

async fn create(ctx: Ctx, Json(b): Json<Body>) -> Result<(StatusCode, Json<Value>)> {
    ctx.who.admin()?; let mut tx = ctx.tx().await?;
    if b.name.is_none() { return field("name", "Enter a name"); }
    check(&mut tx, &b, None).await?;
    let id: Uuid = sqlx::query_scalar("insert into access_bundles (name, description, color, grants, reach, company_ids, project_ids) values (trim($1), $2, coalesce($3, '#5b5bd6'), $4, $5, $6, $7) returning id")
        .bind(&b.name).bind(&b.description).bind(&b.color).bind(b.grants.unwrap_or_default()).bind(b.reach.flatten()).bind(b.company_ids.unwrap_or_default()).bind(b.project_ids.unwrap_or_default()).fetch_one(&mut *tx.c).await?;
    let v = show(&mut tx, id).await?;
    super::audit(&mut tx, "created", "bundle", id, v["name"].as_str().unwrap_or(""), json!({"grants": v["grants"], "reach": v["reach"]})).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(v)))
}
async fn update(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Body>) -> Result<Json<Value>> {
    ctx.who.admin()?; let mut tx = ctx.tx().await?;
    let old = show(&mut tx, id).await?; check(&mut tx, &b, Some(id)).await?;
    sqlx::query("update access_bundles set name = coalesce(trim($2), name), description = coalesce($3, description), color = coalesce($4, color), grants = coalesce($5, grants), reach = case when $6 then $7 else reach end, company_ids = coalesce($8, company_ids), project_ids = coalesce($9, project_ids) where id = $1")
        .bind(id).bind(&b.name).bind(&b.description).bind(&b.color).bind(&b.grants).bind(b.reach.is_some()).bind(b.reach.flatten()).bind(&b.company_ids).bind(&b.project_ids).execute(&mut *tx.c).await?;
    let v = show(&mut tx, id).await?;
    super::audit(&mut tx, "updated", "bundle", id, v["name"].as_str().unwrap_or(""), json!({"changes": crate::events::diff(&old, &v)})).await?;
    tx.commit().await?;
    Ok(Json(v))
}
async fn remove(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> {
    ctx.who.admin()?; let mut tx = ctx.tx().await?; let v = show(&mut tx, id).await?;
    // Quietly handing its holders the organisation's default could show them more than before.
    if v["user_ids"].as_array().is_some_and(|a| !a.is_empty()) || v["team_ids"].as_array().is_some_and(|a| !a.is_empty()) { return Err(Error::Conflict("People still have this bundle. Take it from them first.".into())); }
    sqlx::query("update access_bundles set deleted_at = now() where id = $1").bind(id).execute(&mut *tx.c).await?;
    super::audit(&mut tx, "deleted", "bundle", id, v["name"].as_str().unwrap_or(""), json!({})).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Holders { user_ids: Vec<Uuid>, #[serde(default)] team_ids: Vec<Uuid> }
async fn holders(ctx: Ctx, Path(id): Path<Uuid>, Json(mut b): Json<Holders>) -> Result<Json<Value>> {
    ctx.who.admin()?; let mut tx = ctx.tx().await?; let old = show(&mut tx, id).await?;
    for v in [&mut b.user_ids, &mut b.team_ids] { v.sort(); v.dedup(); }
    let people: i64 = sqlx::query_scalar("select count(*) from memberships where org_id = cur_org() and user_id = any($1)").bind(&b.user_ids).fetch_one(&mut *tx.c).await?;
    if people != b.user_ids.len() as i64 { return field("user_ids", "Someone on that list isn't a member of this organisation"); }
    let teams: i64 = sqlx::query_scalar("select count(*) from teams where deleted_at is null and id = any($1)").bind(&b.team_ids).fetch_one(&mut *tx.c).await?;
    if teams != b.team_ids.len() as i64 { return field("team_ids", "A team on that list no longer exists"); }
    sqlx::query("delete from bundle_holders where bundle_id = $1 and not (coalesce(user_id = any($2), false) or coalesce(team_id = any($3), false))").bind(id).bind(&b.user_ids).bind(&b.team_ids).execute(&mut *tx.c).await?;
    sqlx::query("insert into bundle_holders (bundle_id, user_id) select $1, u from unnest($2::uuid[]) u on conflict do nothing").bind(id).bind(&b.user_ids).execute(&mut *tx.c).await?;
    sqlx::query("insert into bundle_holders (bundle_id, team_id) select $1, u from unnest($2::uuid[]) u on conflict do nothing").bind(id).bind(&b.team_ids).execute(&mut *tx.c).await?;
    let v = show(&mut tx, id).await?;
    super::audit(&mut tx, "updated", "bundle", id, v["name"].as_str().unwrap_or(""), json!({"changes": crate::events::diff(&old, &v)})).await?;
    tx.commit().await?;
    Ok(Json(v))
}

pub async fn known(tx: &mut Tx, ids: &[Uuid]) -> Result<()> {
    let n: i64 = sqlx::query_scalar("select count(*) from access_bundles where deleted_at is null and id = any($1)").bind(ids).fetch_one(&mut *tx.c).await?;
    if n == ids.len() as i64 { Ok(()) } else { field("bundle_ids", "A bundle on that list no longer exists") }
}
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Given { bundle_ids: Vec<Uuid> }
/// The bundles someone holds themselves; those that come with a team stay with the team.
async fn member_bundles(ctx: Ctx, Path(user): Path<Uuid>, Json(mut b): Json<Given>) -> Result<Json<Value>> {
    ctx.who.admin()?; let mut tx = ctx.tx().await?; b.bundle_ids.sort(); b.bundle_ids.dedup(); known(&mut tx, &b.bundle_ids).await?;
    let name: Option<String> = sqlx::query_scalar("select u.name from memberships m join users u on u.id = m.user_id where m.org_id = cur_org() and m.user_id = $1").bind(user).fetch_optional(&mut *tx.c).await?;
    let name = name.ok_or_else(|| not_found("Member"))?;
    sqlx::query("delete from bundle_holders where user_id = $1 and bundle_id <> all($2)").bind(user).bind(&b.bundle_ids).execute(&mut *tx.c).await?;
    sqlx::query("insert into bundle_holders (bundle_id, user_id) select b, $1 from unnest($2::uuid[]) b on conflict do nothing").bind(user).bind(&b.bundle_ids).execute(&mut *tx.c).await?;
    super::audit(&mut tx, "updated", "member", user, &name, json!({"bundle_ids": b.bundle_ids})).await?;
    let v = explain(&mut tx, user).await?;
    tx.commit().await?;
    Ok(Json(v))
}

/// What someone can do and see, where each right comes from, and a look through their eyes.
async fn effective(ctx: Ctx, Path(user): Path<Uuid>) -> Result<Json<Value>> {
    if ctx.user != user { ctx.who.admin()?; }
    let mut tx = ctx.tx().await?; Ok(Json(explain(&mut tx, user).await?))
}
/// How much there is of each kind through somebody's eyes, and the first few by name.
pub async fn sees(tx: &mut Tx, them: crate::ctx::Who, keys: &[&str]) -> Result<serde_json::Map<String, Value>> {
    let me = super::become_who(tx, them).await?; let mut sees = serde_json::Map::new();
    for key in keys {
        let r = if *key == "boards" { json!({"total": sqlx::query_scalar::<_, i64>("select count(*) from boards where deleted_at is null and archived_at is null and board_access(id) <> 'none'").fetch_one(&mut *tx.c).await?, "data": sqlx::query_scalar::<_, Value>("select jsonb_build_object('id', id, 'name', name) from boards where deleted_at is null and archived_at is null and board_access(id) <> 'none' and visibility = 'main' order by updated_at desc limit 8").fetch_all(&mut *tx.c).await?}) }
            else { let q = crate::crud::ListQ { limit: Some(8), ..Default::default() }; match crate::crud::list(tx, crate::crud::resource(key)?, &q).await { Ok(v) => v, Err(Error::Forbidden(_) | Error::Agent { .. }) => json!({"total": 0, "data": []}), Err(e) => return Err(e) } };
        let names: Vec<Value> = r["data"].as_array().into_iter().flatten().map(|x| json!({"id": x["id"], "name": (["name", "title", "number", "first_name"].iter().find_map(|k| x.get(*k).filter(|v| !v.is_null())).cloned().unwrap_or_default())})).collect();
        sees.insert((*key).into(), json!({"total": r["total"], "first": names}));
    }
    super::become_who(tx, me).await?; Ok(sees)
}
async fn explain(tx: &mut Tx, user: Uuid) -> Result<Value> {
    let them = super::member(tx, user).await?.ok_or_else(|| not_found("Member"))?;
    let own: Vec<String> = sqlx::query_scalar("select unnest(grants) from memberships where org_id = cur_org() and user_id = $1").bind(user).fetch_all(&mut *tx.c).await?;
    type Held = (Uuid, String, String, Vec<String>, Option<String>, Option<String>, bool);
    let held: Vec<Held> = sqlx::query_as("select b.id, b.name, b.color, b.grants, b.reach, string_agg(t.name, ', ' order by t.name), bool_or(h.user_id is not null) from access_bundles b join bundle_holders h on h.bundle_id = b.id left join teams t on t.id = h.team_id and t.deleted_at is null
        where b.deleted_at is null and (h.user_id = $1 or t.id is not null and exists (select 1 from team_members tm where tm.team_id = t.id and tm.user_id = $1)) group by b.id order by lower(b.name)").bind(user).fetch_all(&mut *tx.c).await?;
    let word = Access::word;
    let modules: Vec<Value> = Module::ALL.iter().map(|m| {
        let (all, role) = (caps::access(&them.role, &them.grants, *m), caps::access(&them.role, &[], *m));
        let mut from = vec![]; if all > Access::None { if role == all { from.push("Role".to_string()); }
            if caps::access("", &own, *m) == all { from.push("Given directly".into()); } for h in &held { if caps::access("", &h.3, *m) == all { from.push(h.1.clone()); } } }
        json!({"module": m.key(), "access": word(all), "from": from})
    }).collect();
    let bundles: Vec<Value> = held.iter().map(|h| json!({"id": h.0, "name": h.1, "color": h.2, "reach": h.4, "through_team": h.5, "direct": h.6})).collect();
    let (role, reach, limited) = (them.role.clone(), them.reach.clone(), them.limited());
    let sees = sees(tx, them, &["companies", "projects", "deals", "documents", "boards"]).await?;
    Ok(json!({"user_id": user, "role": role, "modules": modules, "bundles": bundles, "reach": if limited { reach.kind.as_str() } else { "all" }, "sees": sees}))
}
