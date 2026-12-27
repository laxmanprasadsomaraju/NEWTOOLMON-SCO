//! Folders for dashboards and reports, a person's own or shared, and the lists they are shown in. A folder decides where something is found, never who may open it:
//! what somebody may not open isn't listed, counted or named. The topmost folder says who sees it, everything inside follows.
use super::{access::{Of, need}, dashboards};
use crate::{crud, ctx::{App, Ctx, Tx}, error::{Error, Result, bad, field, not_found}, platform};
use axum::{Json, Router, extract::{Path, Query}, http::StatusCode, routing::{get, patch, post}};
use keystead_core::caps::Access;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new().route("/report-folders", get(list_h).post(make_h)).route("/report-folders/{id}", patch(change_h).delete(drop_h)).route("/report-folders/{id}/restore", post(restore_h))
        .route("/pages", get(pages_h)).route("/pages/batch", post(batch_h))
}
const DEEP: usize = 6; const MOST: i64 = 2000;

/// The folder and all above it, the nearest first.
async fn path(tx: &mut Tx, id: Uuid) -> Result<Vec<Uuid>> { Ok(sqlx::query_scalar("with recursive up as (select id, parent_id, 0 as deep from report_folders where id = $1 union all select p.id, p.parent_id, up.deep + 1 from report_folders p join up on p.id = up.parent_id where up.deep < 20) select id from up order by deep").bind(id).fetch_all(&mut *tx.c).await?) }
pub async fn top_of(tx: &mut Tx, id: Uuid) -> Result<Uuid> { path(tx, id).await?.pop().ok_or_else(|| not_found("Folder")) }
/// Only a topmost folder has access of its own.
pub async fn top(tx: &mut Tx, id: Uuid) -> Result<()> { if top_of(tx, id).await? == id { Ok(()) } else { field("id", "A folder inside another one has the access of the topmost one. Change it there") } }
/// The folder and everything inside.
const DOWN: &str = "with recursive down as (select id, 0 as deep from report_folders where id = $1 union all select c.id, down.deep + 1 from report_folders c join down on c.parent_id = down.id where down.deep < 20)";
async fn live(tx: &mut Tx, id: Uuid) -> Result<()> { if sqlx::query_scalar::<_, bool>("select exists(select 1 from report_folders where id = $1 and deleted_at is null)").bind(id).fetch_one(&mut *tx.c).await? { Ok(()) } else { Err(not_found("Folder")) } }
fn may(tx: &Tx) -> Result<()> { tx.who.need_on(crud::resource("dashboards")?, Access::Write) }
fn named(n: &str) -> Result<String> { let n = n.trim(); if n.is_empty() || n.chars().count() > 120 { return field("name", "Give the folder a name of up to 120 characters"); } Ok(n.into()) }

/// What can be opened of either kind, as (kind, id, …) with the level of whoever asks. `$1`: which kind, or null.
const PAGES: &str = "(select 'dashboard'::text as kind, d.id, d.name, d.description, null::text as type, d.visibility, d.everyone, d.created_by, d.created_at, d.updated_at, d.deleted_at, d.settings->>'icon' as icon, dashboard_access(d.id) as level from dashboards d where coalesce($1, 'dashboard') = 'dashboard' \
    union all select 'saved_report', r.id, r.name, r.description, r.type, r.visibility, r.everyone, r.created_by, r.created_at, r.updated_at, r.deleted_at, null, report_access(r.id) from saved_reports r where coalesce($1, 'saved_report') = 'saved_report')";

#[derive(Deserialize)] struct Which { #[serde(default)] trashed: bool, #[serde(default)] kind: Option<String> }
/// Every folder the caller may look into, with how much of it they can open.
async fn list_h(ctx: Ctx, Query(w): Query<Which>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; crud::may_read(&tx.who, crud::resource("dashboards")?)?; let k = kind(w.kind.as_deref())?;
    let l: Vec<Value> = sqlx::query_scalar(&format!("with p as materialized (select kind, id from {PAGES} x where deleted_at is null and level <> 'none'), n as (select i.folder_id, count(*) as n from report_folder_items i join p on p.kind = i.object_type and p.id = i.object_id group by 1) \
        select jsonb_build_object('id', f.id, 'name', f.name, 'parent_id', f.parent_id, 'visibility', f.visibility, 'level', f.level, 'mine', f.created_by = cur_user(), 'owner_id', f.created_by, 'owner', (select name from users u where u.id = f.created_by), 'count', coalesce(n.n, 0)) \
        from (select *, folder_access(id) as level from report_folders where (deleted_at is not null) = $2) f left join n on n.folder_id = f.id where f.level <> 'none' and (not $2 or f.level = 'share') order by lower(f.name), f.id limit 2000")).bind(k).bind(w.trashed).fetch_all(&mut *tx.c).await?;
    Ok(Json(json!({"folders": l})))
}
fn kind(k: Option<&str>) -> Result<Option<&'static str>> { Ok(match k { None | Some("" | "all") => None, Some("dashboard" | "dashboards") => Some("dashboard"), Some("report" | "saved_report" | "saved_reports") => Some("saved_report"), _ => return field("kind", "Choose dashboard or saved_report") }) }
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct New { name: String, #[serde(default)] parent_id: Option<Uuid>, /** main: for everyone in the organisation. Only for a topmost folder. */ #[serde(default)] visibility: Option<String>, #[serde(default)] everyone: Option<String> }
async fn make_h(ctx: Ctx, Json(b): Json<New>) -> Result<(StatusCode, Json<Value>)> {
    let mut tx = ctx.tx().await?; may(&tx)?; let name = named(&b.name)?;
    if let Some(p) = b.parent_id { live(&mut tx, p).await?; need(&mut tx, Of::Folder, p, "edit").await?; if path(&mut tx, p).await?.len() >= DEEP { return field("parent_id", format!("Folders go {DEEP} levels deep")); }
    if b.visibility.is_some() || b.everyone.is_some() { return field("visibility", "A folder inside another one has the access of the topmost one"); } }
    if !matches!(b.visibility.as_deref(), None | Some("main" | "private")) { return field("visibility", "Choose main or private"); }
    if !matches!(b.everyone.as_deref(), None | Some("view" | "edit" | "share")) { return field("everyone", "Choose view, edit or share"); }
    let n: i64 = sqlx::query_scalar("select count(*) from report_folders where deleted_at is null").fetch_one(&mut *tx.c).await?; if n >= MOST { return bad(format!("There can be {MOST} folders. Delete some first")); }
    let id: Uuid = sqlx::query_scalar("insert into report_folders (name, parent_id, visibility, everyone) values ($1, $2, coalesce($3, 'private'), coalesce($4, 'view')) returning id").bind(&name).bind(b.parent_id).bind(&b.visibility).bind(&b.everyone).fetch_one(&mut *tx.c).await?;
    platform::audit(&mut tx, "created", "report_folder", id, &name, json!({"visibility": b.visibility})).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(json!({"id": id, "name": name, "parent_id": b.parent_id}))))
}
fn sent<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<Option<Uuid>>, D::Error> { Option::<Uuid>::deserialize(d).map(Some) }
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Change { #[serde(default)] name: Option<String>, /** null: to the top. */ #[serde(default, deserialize_with = "sent")] parent_id: Option<Option<Uuid>> }
async fn change_h(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Change>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; may(&tx)?; live(&mut tx, id).await?; need(&mut tx, Of::Folder, id, "edit").await?;
    if let Some(n) = &b.name { sqlx::query("update report_folders set name = $2 where id = $1").bind(id).bind(named(n)?).execute(&mut *tx.c).await?; }
    if let Some(to) = b.parent_id {
        // Moves take turns: two at once could otherwise put two folders into each other.
        sqlx::query("select pg_advisory_xact_lock(hashtextextended(cur_org()::text, 37))").execute(&mut *tx.c).await?;
        // Where a folder stands decides who sees it, so moving it is sharing it.
        need(&mut tx, Of::Folder, id, "share").await?; let was: Option<Uuid> = sqlx::query_scalar("select parent_id from report_folders where id = $1").bind(id).fetch_one(&mut *tx.c).await?;
        if to != was { match to {
            Some(p) => {
                live(&mut tx, p).await?; need(&mut tx, Of::Folder, p, "edit").await?; let up = path(&mut tx, p).await?; if up.contains(&id) { return field("parent_id", "A folder can't go into itself"); }
                let tall: i32 = sqlx::query_scalar(&format!("{DOWN} select max(deep) from down")).bind(id).fetch_one(&mut *tx.c).await?; if up.len() + tall as usize + 1 > DEEP { return field("parent_id", format!("Folders go {DEEP} levels deep")); }
                sqlx::query("delete from report_shares where object_type = 'folder' and object_id = $1").bind(id).execute(&mut *tx.c).await?; sqlx::query("update report_folders set parent_id = $2 where id = $1").bind(id).bind(p).execute(&mut *tx.c).await?;
            }
            // On its own again it belongs to whoever took it out, and nobody else sees it until they share it.
            None => { sqlx::query("update report_folders set parent_id = null, visibility = 'private', everyone = 'view', created_by = cur_user() where id = $1").bind(id).execute(&mut *tx.c).await?; }
        } }
    }
    let (name, parent): (String, Option<Uuid>) = sqlx::query_as("select name, parent_id from report_folders where id = $1").bind(id).fetch_one(&mut *tx.c).await?; platform::audit(&mut tx, "updated", "report_folder", id, &name, json!({"parent_id": parent})).await?; tx.commit().await?; Ok(Json(json!({"id": id, "name": name, "parent_id": parent})))
}
/// The folders go to the trash; what was in them stays where it is and is found in the list of all.
async fn drop_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> {
    let mut tx = ctx.tx().await?; may(&tx)?; live(&mut tx, id).await?; need(&mut tx, Of::Folder, id, "share").await?;
    sqlx::query(&format!("{DOWN} update report_folders set deleted_at = now() where id in (select id from down) and deleted_at is null")).bind(id).execute(&mut *tx.c).await?;
    let name: String = sqlx::query_scalar("select name from report_folders where id = $1").bind(id).fetch_one(&mut *tx.c).await?; platform::audit(&mut tx, "deleted", "report_folder", id, &name, json!({})).await?; tx.commit().await?; Ok(StatusCode::NO_CONTENT)
}
async fn restore_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; may(&tx)?; need(&mut tx, Of::Folder, id, "share").await?;
    let (name, orphan): (String, bool) = sqlx::query_as("select f.name, exists (select 1 from report_folders p where p.id = f.parent_id and p.deleted_at is not null) from report_folders f where f.id = $1 and f.deleted_at is not null").bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Folder"))?;
    // What went with it comes back with it; what had been deleted before stays in the trash.
    sqlx::query(&format!("{DOWN} update report_folders set deleted_at = null where id in (select id from down) and deleted_at = (select deleted_at from report_folders where id = $1)")).bind(id).execute(&mut *tx.c).await?;
    if orphan { sqlx::query("update report_folders set parent_id = null, visibility = 'private', everyone = 'view', created_by = cur_user() where id = $1").bind(id).execute(&mut *tx.c).await?; }
    platform::audit(&mut tx, "restored", "report_folder", id, &name, json!({})).await?; tx.commit().await?; Ok(Json(json!({"id": id, "name": name})))
}

#[derive(Deserialize, Default)] #[serde(default, deny_unknown_fields)] struct Pages { kind: Option<String>, q: Option<String>, /** An id, or `none` for what lies in no folder. */ folder: Option<String>, /** Who made it: an id, `me` or `others`. */ by: Option<String>, /** private, shared or everyone. */ access: Option<String>, sort: Option<String>, trashed: bool, limit: Option<i64>, offset: Option<i64> }
/// Dashboards and saved reports the caller may open, with who made and last changed them and where they lie.
async fn pages_h(ctx: Ctx, Query(b): Query<Pages>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; crud::may_read(&tx.who, crud::resource("dashboards")?)?; let k = kind(b.kind.as_deref())?; let q = b.q.as_deref().map(str::trim).filter(|q| !q.is_empty()).map(|q| format!("%{}%", q.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")));
    let (folder, loose) = match b.folder.as_deref() { None | Some("") => (None, false), Some("none") => (None, true), Some(f) => { let f: Uuid = f.parse().map_err(|_| Error::Field { field: "folder".into(), message: "Send the id of a folder, or none".into() })?; live(&mut tx, f).await?; need(&mut tx, Of::Folder, f, "view").await?; (Some(f), false) } };
    let (by, others) = match b.by.as_deref() { None | Some("") => (None, false), Some("me") => (tx.who.user, false), Some("others") => (tx.who.user, true), Some(i) => (Some(i.parse().map_err(|_| Error::Field { field: "by".into(), message: "Send the id of a person, me or others".into() })?), false) };
    let seen = match b.access.as_deref() { None | Some("") => "true", Some("private") => "x.visibility = 'private' and not x.named", Some("shared") => "x.visibility = 'private' and x.named", Some("everyone") => "x.visibility = 'main'", _ => return field("access", "Choose private, shared or everyone") };
    let s = b.sort.as_deref().unwrap_or("name"); let (s, down) = s.strip_prefix('-').map_or((s, false), |s| (s, true)); let sort = match s { "name" => "lower(x.name)", "changed" => "x.changed", "created" => "x.created_at", "opened" => "x.opened", "by" => "lower(x.by_name)", "kind" => "x.kind || coalesce(x.type, '')", _ => return field("sort", "Sort by name, changed, created, opened, by or kind, with - in front for the other way round") };
    // Inside a folder a search also looks into the folders below it.
    let sql = format!("with recursive open as (select f.id, f.name from report_folders f where f.deleted_at is null and folder_access(f.id) <> 'none'), down as (select $4::uuid as id union all select c.id from report_folders c join down on c.parent_id = down.id where $3::text is not null and c.deleted_at is null), \
        x as (select p.*, coalesce(v.updated_at, p.updated_at) as changed, coalesce(v.created_by, p.created_by) as changed_by, v.source, (select name from users u where u.id = p.created_by) as by_name, (select max(o.last_at) from report_opens o where o.object_type = p.kind and o.object_id = p.id and o.user_id = cur_user()) as opened, \
            exists (select 1 from dashboard_shares s where p.kind = 'dashboard' and s.dashboard_id = p.id) or exists (select 1 from report_shares s where s.object_type = p.kind and s.object_id = p.id and s.deleted_at is null) as named, \
            coalesce((select jsonb_agg(jsonb_build_object('id', o.id, 'name', o.name) order by lower(o.name)) from report_folder_items i join open o on o.id = i.folder_id where i.object_type = p.kind and i.object_id = p.id), '[]') as folders \
            from {PAGES} p left join lateral (select updated_at, created_by, source from report_versions v where v.object_type = p.kind and v.object_id = p.id order by n desc limit 1) v on true \
            where p.level <> 'none' and (p.deleted_at is not null) = $2 and (not $2 or p.level = 'share') and ($3::text is null or p.name ilike $3 or p.description ilike $3) and ($4::uuid is null or exists (select 1 from report_folder_items i where i.object_type = p.kind and i.object_id = p.id and i.folder_id in (select id from down))) and ($6::uuid is null or (p.created_by is not distinct from $6) <> $7)) \
        select jsonb_build_object('total', (select count(*) from x where {seen} and (not $5 or x.folders = '[]')), 'data', coalesce((select jsonb_agg(j) from (select jsonb_build_object('kind', x.kind, 'id', x.id, 'name', x.name, 'description', x.description, 'type', x.type, 'icon', x.icon, 'visibility', x.visibility, 'everyone', x.everyone, 'named', x.named, 'level', x.level, 'mine', x.created_by is not distinct from cur_user(), 'by', x.created_by, 'by_name', x.by_name, 'created_at', x.created_at, 'changed_at', x.changed, 'changed_by', x.changed_by, 'changed_by_name', (select name from users u where u.id = x.changed_by), 'opened_at', x.opened, 'deleted_at', x.deleted_at, 'folders', x.folders) as j \
            from x where {seen} and (not $5 or x.folders = '[]') order by {sort} {} nulls last, lower(x.name), x.id limit $8 offset $9) y), '[]'))", if down { "desc" } else { "asc" });
    let v: Value = sqlx::query_scalar(&sql).bind(k).bind(b.trashed).bind(q).bind(folder).bind(loose).bind(by).bind(others).bind(b.limit.unwrap_or(100).clamp(1, 500)).bind(b.offset.unwrap_or(0).max(0)).fetch_one(&mut *tx.c).await?; Ok(Json(v))
}

#[derive(Deserialize)] struct Item { #[serde(alias = "type", alias = "object_type")] kind: String, id: Uuid }
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Batch { /** move, delete or restore. */ action: String, items: Vec<Item>, /** Where to; null takes them out of the folders. */ #[serde(default)] folder_id: Option<Uuid>, /** Leave them in the folders they lie in as well. */ #[serde(default)] keep: bool }
/// The same step for many. What the caller may not do is left alone and said; the rest happens.
async fn batch_h(ctx: Ctx, Json(b): Json<Batch>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; may(&tx)?; if b.items.is_empty() || b.items.len() > 200 { return field("items", "Name 1 to 200 dashboards and reports"); }
    if !["move", "delete", "restore"].contains(&b.action.as_str()) { return field("action", "Choose move, delete or restore"); }
    if b.action == "move" && let Some(f) = b.folder_id { live(&mut tx, f).await?; need(&mut tx, Of::Folder, f, "edit").await?; }
    let (mut done, mut refused) = (vec![], vec![]);
    for i in &b.items {
        let k = kind(Some(&i.kind))?.ok_or_else(|| Error::Field { field: "items".into(), message: "Each has a kind, dashboard or saved_report".into() })?; sqlx::query("savepoint one_page").execute(&mut *tx.c).await?;
        match step(&mut tx, &b, k, i.id).await { Ok(()) => done.push(i.id), Err(e) if e.parts().0.is_server_error() => return Err(e), Err(e) => { sqlx::query("rollback to savepoint one_page").execute(&mut *tx.c).await?; refused.push(json!({"id": i.id, "kind": k, "why": e.parts().2})); } }
    }
    tx.commit().await?; Ok(Json(json!({"done": done, "refused": refused})))
}
async fn step(tx: &mut Tx, b: &Batch, k: &'static str, id: Uuid) -> Result<()> {
    let r = crud::resource(if k == "dashboard" { "dashboards" } else { "saved_reports" })?;
    match b.action.as_str() {
        "delete" => crud::delete(tx, r, id).await,
        "restore" => { if k == "dashboard" { dashboards::need(tx, id, "share").await?; } else { need(tx, Of::Report, id, "share").await?; } crud::restore(tx, r, id).await.map(|_| ()) }
        _ => {
            platform::need_visible(tx, k, id).await?;
            // Only out of folders the caller may change; from somebody else's it doesn't vanish.
            if !b.keep || b.folder_id.is_none() { sqlx::query("delete from report_folder_items where object_type = $1 and object_id = $2 and folder_id is distinct from $3 and folder_access(folder_id) in ('edit', 'share')").bind(k).bind(id).bind(b.folder_id).execute(&mut *tx.c).await?; }
            if let Some(f) = b.folder_id { sqlx::query("insert into report_folder_items (folder_id, object_type, object_id) values ($1, $2, $3) on conflict do nothing").bind(f).bind(k).bind(id).execute(&mut *tx.c).await?; } Ok(())
        }
    }
}
/// Reports: who may change one, and who may say who sees it.
pub async fn before_report(tx: &mut Tx, b: &crate::business::util::Body, old: Option<&Value>) -> Result<()> {
    let Some(o) = old else { return Ok(()) }; let id = o["id"].as_str().and_then(|i| i.parse().ok()).unwrap_or_default();
    need(tx, Of::Report, id, if ["visibility", "everyone"].iter().any(|k| b.get(*k).is_some_and(|v| *v != o[*k])) { "share" } else { "edit" }).await
}
