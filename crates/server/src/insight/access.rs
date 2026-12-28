//! Who may do what with saved reports and with folders: the same levels as for dashboards.
use super::folders;
use crate::{crud, ctx::{App, Ctx, Tx}, error::{Error, Result, field, not_found}, platform};
use axum::{Json, Router, extract::Path, routing::get};
use keystead_core::caps::Access;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/saved_reports/{id}/access", get(report_h).put(set_report_h)).route("/report-folders/{id}/access", get(folder_h).put(set_folder_h)) }

const LEVELS: [&str; 4] = ["none", "view", "edit", "share"];
pub fn reaches(has: &str, want: &str) -> bool { let rank = |l: &str| LEVELS.iter().position(|x| *x == l); rank(has) >= rank(want) }
#[derive(Clone, Copy, PartialEq)] pub enum Of { Report, Folder }
impl Of {
    fn table(self) -> &'static str { if self == Of::Report { "saved_reports" } else { "report_folders" } }
    fn kind(self) -> &'static str { if self == Of::Report { "saved_report" } else { "folder" } }
    fn noun(self) -> &'static str { if self == Of::Report { "report" } else { "folder" } }
}
pub async fn level(tx: &mut Tx, of: Of, id: Uuid) -> Result<String> { Ok(sqlx::query_scalar(if of == Of::Report { "select report_access($1)" } else { "select folder_access($1)" }).bind(id).fetch_one(&mut *tx.c).await?) }
/// Refuses unless the caller may do this much. Someone who can't see it hears that there is nothing there.
pub async fn need(tx: &mut Tx, of: Of, id: Uuid, want: &str) -> Result<()> {
    let has = level(tx, of, id).await?; if reaches(&has, want) { return Ok(()); }
    if has == "none" { return Err(not_found(if of == Of::Report { "Report" } else { "Folder" })); }
    Err(Error::Forbidden(if want == "share" { format!("Only its owner, admins and people allowed to share this {} can do that", of.noun()) } else if of == Of::Report { "You can look at this report but not change it. Ask its owner, or make your own copy".into() } else { "You can look into this folder but not change it. Ask its owner".into() }))
}
async fn of(tx: &mut Tx, of: Of, id: Uuid) -> Result<Value> {
    let level = level(tx, of, id).await?; let mut head: Value = sqlx::query_scalar(&format!("select jsonb_build_object('owner_id', created_by, 'visibility', visibility, 'everyone', everyone) from {} where id = $1 and deleted_at is null", of.table())).bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("That"))?;
    let people: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('user_id', s.user_id, 'team_id', s.team_id, 'level', s.level, 'name', coalesce((select name from users where id = s.user_id), (select name from teams where id = s.team_id))) from report_shares s where s.object_type = $1 and s.object_id = $2 and s.deleted_at is null order by s.created_at").bind(of.kind()).bind(id).fetch_all(&mut *tx.c).await?;
    let (look, change) = if of == Of::Report { ("Open it, filter it, open the records behind a figure, export", "Also change what it shows and see who opened it") } else { ("Find what is in it, as far as they may open it", "Also put things in and take them out, and make folders inside") };
    head["mine"] = json!(level); head["people"] = json!(people); head["can"] = json!({"edit": reaches(&level, "edit"), "share": level == "share"});
    head["levels"] = json!([{"key": "view", "label": "Look", "about": look}, {"key": "edit", "label": "Change", "about": change}, {"key": "share", "label": "Change and share", "about": "Also decide who has access, and delete it"}]);
    if of == Of::Folder { head["note"] = json!("A folder never opens what is in it: a report or dashboard is only listed for people who may open it anyway."); } Ok(head)
}
#[derive(Deserialize)] pub struct Person { #[serde(default)] pub user_id: Option<Uuid>, #[serde(default)] pub team_id: Option<Uuid>, pub level: String }
#[derive(Deserialize)] #[serde(deny_unknown_fields)] pub struct In { #[serde(default)] visibility: Option<String>, #[serde(default)] everyone: Option<String>, #[serde(default)] people: Option<Vec<Person>> }
async fn set(tx: &mut Tx, what: Of, id: Uuid, b: In) -> Result<Value> {
    tx.who.need_on(crud::resource("saved_reports")?, Access::Write)?; need(tx, what, id, "share").await?; if what == Of::Folder { folders::top(tx, id).await?; }
    if let Some(v) = &b.visibility && !["main", "private"].contains(&v.as_str()) { return field("visibility", "Choose main or private"); }
    if let Some(e) = &b.everyone && !["view", "edit", "share"].contains(&e.as_str()) { return field("everyone", "Choose view, edit or share"); }
    if b.visibility.is_some() || b.everyone.is_some() { sqlx::query(&format!("update {} set visibility = coalesce($2, visibility), everyone = coalesce($3, everyone) where id = $1", what.table())).bind(id).bind(&b.visibility).bind(&b.everyone).execute(&mut *tx.c).await?; }
    if let Some(people) = b.people {
        if people.len() > 200 { return field("people", "Name at most 200 people and teams"); }
        sqlx::query("delete from report_shares where object_type = $1 and object_id = $2").bind(what.kind()).bind(id).execute(&mut *tx.c).await?;
        for p in people {
            if !["view", "edit", "share"].contains(&p.level.as_str()) { return field("people", "Each person's level is view, edit or share"); }
            let ok: bool = match (p.user_id, p.team_id) { (Some(u), None) => sqlx::query_scalar("select exists(select 1 from memberships where user_id = $1 and org_id = cur_org() and active and role <> 'guest')").bind(u).fetch_one(&mut *tx.c).await?, (None, Some(t)) => sqlx::query_scalar("select exists(select 1 from teams where id = $1 and deleted_at is null)").bind(t).fetch_one(&mut *tx.c).await?, _ => return field("people", "Name a person or a team") };
            if !ok { return field("people", "Everyone you share with must be in your team"); }
            sqlx::query("insert into report_shares (object_type, object_id, user_id, team_id, level) values ($1, $2, $3, $4, $5) on conflict do nothing").bind(what.kind()).bind(id).bind(p.user_id).bind(p.team_id).bind(p.level).execute(&mut *tx.c).await?;
        }
    }
    let out = of(tx, what, id).await?; let title: String = sqlx::query_scalar(&format!("select name from {} where id = $1", what.table())).bind(id).fetch_one(&mut *tx.c).await?;
    platform::audit(tx, "shared", if what == Of::Report { "saved_report" } else { "report_folder" }, id, &title, json!({"visibility": out["visibility"], "everyone": out["everyone"], "people": out["people"].as_array().map_or(0, Vec::len)})).await?; Ok(out)
}
async fn report_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; crud::may_read(&tx.who, crud::resource("saved_reports")?)?; need(&mut tx, Of::Report, id, "view").await?; Ok(Json(of(&mut tx, Of::Report, id).await?)) }
async fn set_report_h(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<In>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let v = set(&mut tx, Of::Report, id, b).await?; tx.commit().await?; Ok(Json(v)) }
async fn folder_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; need(&mut tx, Of::Folder, id, "view").await?; let top = folders::top_of(&mut tx, id).await?; let mut v = of(&mut tx, Of::Folder, top).await?; if top != id { v["from"] = sqlx::query_scalar("select jsonb_build_object('id', id, 'name', name) from report_folders where id = $1").bind(top).fetch_one(&mut *tx.c).await?; } Ok(Json(v)) }
async fn set_folder_h(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<In>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let v = set(&mut tx, Of::Folder, id, b).await?; tx.commit().await?; Ok(Json(v)) }
