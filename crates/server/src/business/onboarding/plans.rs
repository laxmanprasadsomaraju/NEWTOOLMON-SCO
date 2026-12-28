//! Plans: written as a draft, published in versions that stay for good.
use super::{content::{self, Content, Edit}, *};
use crate::{ctx::Ctx, error::{bad, field}};
use axum::{Json, Router, extract::{Path, Query}, http::StatusCode, routing::{get, post, put}};
use serde::Deserialize;
use serde_json::Map;
use std::sync::LazyLock;

pub(super) fn routes() -> Router<App> {
    Router::new().route("/onboarding/plans", get(list).post(create)).route("/onboarding/ready", get(ready)).route("/onboarding/choices", get(choices)).route("/onboarding/plans/import", post(import)).route("/onboarding/plans/{id}", get(one).patch(change).delete(remove)).route("/onboarding/plans/{id}/bring-back", post(bring_back))
        .route("/onboarding/plans/{id}/draft", put(save)).route("/onboarding/plans/{id}/edit", post(edit)).route("/onboarding/plans/{id}/publish", post(publish)).route("/onboarding/plans/{id}/versions", get(versions)).route("/onboarding/plans/{id}/versions/{version}", get(version)).route("/onboarding/plans/{id}/versions/{version}/restore", post(restore))
        .route("/onboarding/plans/{id}/compare", get(compare)).route("/onboarding/plans/{id}/export", get(export)).route("/onboarding/plans/{id}/steps-from-table", post(from_table)).route("/onboarding/plans/{id}/open", post(open_up))
}

pub(super) static READY: LazyLock<Vec<Value>> = LazyLock::new(|| serde_json::from_str(include_str!("ready.json")).expect("ready.json is valid"));
#[derive(Debug, Clone, sqlx::FromRow)] pub(super) struct Plan { pub id: Uuid, pub name: String, pub purpose: String, pub status: String, pub draft: Value, pub rev: i32, pub version: i32 }
const COLS: &str = "id, name, purpose, status, draft, rev, version";
pub(super) async fn load(tx: &mut Tx, id: Uuid, lock: bool) -> Result<Plan> { sqlx::query_as(&format!("select {COLS} from onboarding_plans where id = $1 and deleted_at is null{}", if lock { " for no key update" } else { "" })).bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Plan")) }
/// What a version says. Always with the server's eyes: whoever starts somebody or takes them along needs it, whatever they may read.
pub(super) async fn published(tx: &mut Tx, id: Uuid, version: i32) -> Result<Content> { as_server!(tx, tx, { let v: Option<Value> = sqlx::query_scalar("select content from onboarding_versions where plan_id = $1 and version = $2").bind(id).bind(version).fetch_optional(&mut *tx.c).await?; v.map(|v| Content::read(&v)).ok_or_else(|| not_found("Version")) }) }

const ROW: &str = "jsonb_build_object('id', p.id, 'name', p.name, 'description', p.description, 'purpose', p.purpose, 'icon', p.icon, 'status', p.status, 'everybody', p.everybody, 'job_role_ids', p.job_role_ids, 'job_level_ids', p.job_level_ids, 'freelancers', p.freelancers, 'owner_id', p.owner_id, 'version', p.version, 'changed', p.changed, 'rev', p.rev, 'published_at', p.published_at, 'steps_count', p.steps_count, 'minutes', p.minutes, 'updated_at', p.updated_at, 'created_at', p.created_at,
    'under_way', (select count(*) from onboarding_journeys j where p.id = any(j.plan_ids) and j.status in ('waiting','active','paused') and j.deleted_at is null), 'finished', (select count(*) from onboarding_journeys j where p.id = any(j.plan_ids) and j.status = 'done' and j.deleted_at is null))";
async fn row(tx: &mut Tx, id: Uuid) -> Result<Value> { Ok(sqlx::query_scalar(&format!("select {ROW} from onboarding_plans p where p.id = $1")).bind(id).fetch_one(&mut *tx.c).await?) }

#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct L { #[serde(default)] status: Option<String>, #[serde(default)] purpose: Option<String>, #[serde(default)] q: Option<String> }
async fn list(ctx: Ctx, Query(q): Query<L>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; need_plans(&tx, Access::Read)?;
    let l: Vec<Value> = sqlx::query_scalar(&format!("select {ROW} from onboarding_plans p where p.deleted_at is null and ($1::text is null and p.status <> 'archived' or p.status = $1) and ($2::text is null or p.purpose = $2) and ($3::text is null or p.name ilike '%' || $3 || '%') order by p.purpose = 'leaving', not p.everybody, lower(p.name), p.id limit 300")).bind(q.status).bind(q.purpose).bind(q.q.filter(|s| !s.trim().is_empty())).fetch_all(&mut *tx.c).await?;
    Ok(Json(json!({"total": l.len(), "data": l})))
}
/// Names to choose from while writing a plan. Roles belong to the money side of the product, and a plan only needs what they are called.
async fn choices(ctx: Ctx) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; need_plans(&tx, Access::Read)?; let mut v = json!({}); for (k, sql) in [("roles", "select id, name from job_roles where deleted_at is null order by lower(name)"), ("levels", "select id, name from job_levels where deleted_at is null order by position, lower(name)"), ("teams", "select id, name from teams where deleted_at is null order by lower(name)")] { let l: Vec<(Uuid, String)> = sqlx::query_as(sql).fetch_all(&mut *tx.c).await?; v[k] = l.into_iter().map(|x| json!({"id": x.0, "name": x.1})).collect(); }
    let l: Vec<(Uuid, String)> = if tx.who.can(Module::Agreements, Access::Read) { sqlx::query_as("select id, name from agreement_templates where deleted_at is null order by lower(name)").fetch_all(&mut *tx.c).await? } else { vec![] }; v["agreement_templates"] = l.into_iter().map(|x| json!({"id": x.0, "name": x.1})).collect(); Ok(Json(v))
}
async fn ready(ctx: Ctx) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; need_plans(&tx, Access::Read)?; let have: Vec<String> = sqlx::query_scalar("select ready_key from onboarding_plans where ready_key is not null and deleted_at is null").fetch_all(&mut *tx.c).await?;
    Ok(Json(json!({"data": READY.iter().map(|r| { let c = Content::read(&r["content"]); json!({"key": r["key"], "name": r["name"], "description": r["description"], "purpose": r["purpose"], "icon": r["icon"], "steps_count": c.count(), "minutes": c.minutes(), "phases": c.phases.iter().map(|p| json!({"name": p.name, "steps": p.steps.iter().map(|s| &s.title).collect::<Vec<_>>()})).collect::<Vec<_>>(), "used": have.iter().any(|h| r["key"] == json!(h))}) }).collect::<Vec<_>>()})))
}

/// A plan with its draft, what is still in the way of publishing, and what is worth a look.
pub(super) async fn full(tx: &mut Tx, id: Uuid) -> Result<Value> {
    let p = load(tx, id, false).await?; let c = Content::read(&p.draft); let mut v = row(tx, id).await?; let look = materials::worth_a_look(tx, &c).await?; let all: Vec<content::Material> = c.steps().flat_map(|s| s.materials.clone()).collect();
    let mut problems = c.problems(); problems.extend(look); v["draft"] = json!(c); v["problems"] = json!(problems); v["materials"] = json!(materials::shown(tx, &all).await?);
    let asked: Vec<(Option<Uuid>, i64)> = sqlx::query_as("select s.step_key, count(*) from updates u join onboarding_steps s on s.id = u.object_id where u.object_type = 'onboarding_step' and u.parent_id is null and u.deleted_at is null and s.plan_id = $1 group by 1").bind(id).fetch_all(&mut *tx.c).await?; v["questions"] = json!(asked.into_iter().filter_map(|(k, n)| Some((k?.to_string(), n))).collect::<HashMap<_, _>>());
    v["owner"] = match util_id(&v["owner_id"]) { Some(o) => json!(faces(tx, [o]).await?.get(&o)), None => Value::Null }; v["can"] = json!({"edit": tx.who.can(Module::Onboarding, Access::Write), "delete": runs(&tx.who)}); Ok(v)
}
fn util_id(v: &Value) -> Option<Uuid> { id(v) }
async fn one(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; need_plans(&tx, Access::Read)?; Ok(Json(full(&mut tx, id).await?)) }

#[derive(Default, Deserialize)] #[serde(default, deny_unknown_fields)] struct New { name: Option<String>, description: Option<String>, purpose: Option<String>, /** Key of a plan that comes with the product. */ ready: Option<String>, /** Another plan to copy. */ copy_of: Option<Uuid>, content: Option<Value> }
pub(super) struct Made<'a> { pub name: &'a str, pub description: Option<&'a str>, pub purpose: &'a str, pub icon: Option<&'a str>, pub everybody: bool, pub freelancers: bool, pub ready: Option<&'a str> }
pub(super) async fn insert(tx: &mut Tx, m: Made<'_>, mut c: Content) -> Result<Uuid> {
    let name = m.name.trim(); if name.is_empty() { return field("name", "Give the plan a name"); }
    if name.chars().count() > 120 { return field("name", "Use up to 120 characters"); }
    if !["onboarding", "new_role", "project", "leaving"].contains(&m.purpose) { return field("purpose", "Use onboarding, new_role, project or leaving"); } c.check()?; materials::may_link(tx, &c, &Content::default()).await?;
    let id: Uuid = sqlx::query_scalar("insert into onboarding_plans (name, description, purpose, icon, everybody, freelancers, ready_key, owner_id, draft, steps_count, minutes) values ($1,$2,$3,$4,$5,$6,$7,cur_user(),$8,$9,$10) returning id").bind(name).bind(m.description).bind(m.purpose).bind(m.icon).bind(m.everybody).bind(m.freelancers).bind(m.ready).bind(json!(c)).bind(c.count()).bind(c.minutes()).fetch_one(&mut *tx.c).await?;
    tx.changes += 1; platform::audit(tx, "created", "onboarding_plan", id, name, json!({"purpose": m.purpose, "steps": c.count()})).await?; Ok(id)
}
async fn create(ctx: Ctx, Json(b): Json<New>) -> Result<(StatusCode, Json<Value>)> {
    let mut tx = ctx.tx().await?; need_plans(&tx, Access::Write)?;
    let id = if let Some(k) = &b.ready {
        let Some(r) = READY.iter().find(|r| r["key"] == json!(k)) else { return field("ready", "There is no such ready plan") }; let c = Content::read(&r["content"]).renewed(); let id = insert(&mut tx, Made { name: b.name.as_deref().or(r["name"].as_str()).unwrap_or(""), description: b.description.as_deref().or(r["description"].as_str()), purpose: r["purpose"].as_str().unwrap_or("onboarding"), icon: r["icon"].as_str(), everybody: r["everybody"] == true, freelancers: r["freelancers"] == true, ready: Some(k) }, c).await?;
        // Suggested for the role of the same name, when there is one.
        let words: Vec<String> = r["roles"].as_array().into_iter().flatten().filter_map(|w| w.as_str().map(|w| format!("%{}%", w.to_lowercase()))).collect(); if !words.is_empty() { sqlx::query("update onboarding_plans set job_role_ids = coalesce((select array_agg(id) from job_roles where deleted_at is null and lower(name) like any($2)), '{}') where id = $1").bind(id).bind(words).execute(&mut *tx.c).await?; } id
    } else if let Some(o) = b.copy_of {
        let p = load(&mut tx, o, false).await?; let name = b.name.clone().unwrap_or_else(|| format!("{} (copy)", p.name)); insert(&mut tx, Made { name: &name, description: b.description.as_deref(), purpose: b.purpose.as_deref().unwrap_or(&p.purpose), icon: None, everybody: false, freelancers: false, ready: None }, Content::read(&p.draft).renewed()).await?
    } else {
        let c = match &b.content { Some(v) => parse(v)?, None => blank(b.purpose.as_deref() == Some("leaving")) }; insert(&mut tx, Made { name: b.name.as_deref().unwrap_or(""), description: b.description.as_deref(), purpose: b.purpose.as_deref().unwrap_or("onboarding"), icon: None, everybody: false, freelancers: false, ready: None }, c).await?
    };
    let v = full(&mut tx, id).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(v)))
}
/// The usual phases, so that nobody starts from nothing.
fn blank(leaving: bool) -> Content { let p = |name: &str, day: i32, until: i32| content::Phase { id: Uuid::new_v4(), name: name.into(), day, until: Some(until), ordered: false, intro: String::new(), steps: vec![] };
    Content { phases: if leaving { vec![p("Before the last day", -14, -1), p("Last day", 0, 0), p("Afterwards", 1, 14)] } else { vec![p("Before the first day", -14, -1), p("First day", 0, 0), p("First week", 1, 6), p("First month", 7, 29), p("Days 31–60", 30, 59), p("Days 61–90", 60, 89)] } } }
pub(super) fn parse(v: &Value) -> Result<Content> { let mut c: Content = serde_json::from_value(v.clone()).map_err(|e| Error::Field { field: "content".into(), message: format!("The plan isn't understood: {e}") })?; c.check()?; Ok(c) }

const SETTINGS: &[&str] = &["name", "description", "purpose", "icon", "everybody", "job_role_ids", "job_level_ids", "freelancers", "owner_id", "status"];
async fn change(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Map<String, Value>>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; need_plans(&tx, Access::Write)?; let p = load(&mut tx, id, true).await?; if let Some(k) = b.keys().find(|k| !SETTINGS.contains(&k.as_str())) { return field(k, format!("`{k}` can't be changed here")); }
    if let Some(n) = b.get("name") { let n = n.as_str().unwrap_or("").trim(); if n.is_empty() || n.chars().count() > 120 { return field("name", "Use 1 to 120 characters"); } }
    if let Some(s) = b.get("status").and_then(Value::as_str) { match (s, p.version) { ("archived", _) => {} ("live", v) if v > 0 => {} ("draft", 0) => {} _ => return Err(Error::Conflict("Publish the plan first".into())) } }
    if let Some(o) = b.get("owner_id").filter(|v| !v.is_null()) { match util_id(o) { Some(u) => colleague(&mut tx, "owner_id", u).await?, None => return field("owner_id", "Choose a colleague") } }
    for (k, t) in [("job_role_ids", "job_roles"), ("job_level_ids", "job_levels")] { if let Some(v) = b.get(k) { let ids: Vec<Uuid> = v.as_array().into_iter().flatten().filter_map(util_id).collect(); let n: i64 = sqlx::query_scalar(&format!("select count(*) from {t} where id = any($1) and deleted_at is null")).bind(&ids).fetch_one(&mut *tx.c).await?; if n as usize != ids.len() || ids.len() != v.as_array().map_or(0, Vec::len) { return field(k, "One of these isn't there any more"); } } }
    let old = row(&mut tx, id).await?;
    sqlx::query("update onboarding_plans p set name = n.name, description = n.description, purpose = n.purpose, icon = n.icon, everybody = n.everybody, job_role_ids = n.job_role_ids, job_level_ids = n.job_level_ids, freelancers = n.freelancers, owner_id = n.owner_id, status = n.status from (select (jsonb_populate_record(x, $2)).* from onboarding_plans x where x.id = $1) n where p.id = $1").bind(id).bind(json!(b)).execute(&mut *tx.c).await.map_err(shape)?;
    let new = row(&mut tx, id).await?; let d = events::diff(&old, &new); if d != json!({}) { tx.changes += 1; platform::audit(&mut tx, "updated", "onboarding_plan", id, new["name"].as_str().unwrap_or(""), json!({"changes": d})).await?; } let v = full(&mut tx, id).await?; tx.commit().await?; Ok(Json(v))
}
/// A value of the wrong kind is the caller's mistake, not ours.
fn shape(e: sqlx::Error) -> Error { match e.as_database_error().and_then(|d| d.code()) { Some(c) if c.starts_with("22") || c.starts_with("23") => Error::Bad("One of the values has the wrong form".into()), _ => e.into() } }
async fn remove(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> {
    let mut tx = ctx.tx().await?; need_plans(&tx, Access::Full)?; let p = load(&mut tx, id, true).await?; as_server!(&mut tx, tx, { sqlx::query("update onboarding_plans set deleted_at = now() where id = $1").bind(id).execute(&mut *tx.c).await?; Ok(()) })?; tx.changes += 1;
    platform::audit(&mut tx, "deleted", "onboarding_plan", id, &p.name, json!({})).await?; tx.commit().await?; Ok(StatusCode::NO_CONTENT)
}
async fn bring_back(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; need_plans(&tx, Access::Full)?; let n: Option<String> = sqlx::query_scalar("update onboarding_plans set deleted_at = null where id = $1 and deleted_at is not null returning name").bind(id).fetch_optional(&mut *tx.c).await?; let Some(n) = n else { return Err(not_found("Plan")) };
    platform::audit(&mut tx, "restored", "onboarding_plan", id, &n, json!({})).await?; let v = full(&mut tx, id).await?; tx.commit().await?; Ok(Json(v))
}

// ───────────── the draft ─────────────
async fn keep(tx: &mut Tx, p: &Plan, c: Content) -> Result<()> {
    let old = Content::read(&p.draft); materials::may_link(tx, &c, &old).await?; let changed = p.version == 0 || content::compare(&published(tx, p.id, p.version).await?, &c)["same"] != true;
    sqlx::query("update onboarding_plans set draft = $2, rev = rev + 1, changed = $3, steps_count = $4, minutes = $5 where id = $1").bind(p.id).bind(json!(c)).bind(changed).bind(c.count()).bind(c.minutes()).execute(&mut *tx.c).await?; tx.changes += 1;
    // An editor saves every few seconds. History says once in a while that somebody is writing; versions say what came of it.
    let said: bool = sqlx::query_scalar("select exists(select 1 from events where object_type = 'onboarding_plan' and object_id = $1 and verb = 'edited' and actor_id is not distinct from cur_user() and created_at > now() - interval '30 minutes')").bind(p.id).fetch_one(&mut *tx.c).await?;
    if !said { let d = content::compare(&old, &c); events::emit(tx, Ev { verb: "edited", object_type: "onboarding_plan", object_id: p.id, board_id: None, title: Some(&p.name), data: json!({"added": d["added"], "changed": d["changed"], "dropped": d["dropped"]}) }).await?; } Ok(())
}
fn fresh(p: &Plan, rev: Option<i32>) -> Result<()> { if rev.is_some_and(|r| r != p.rev) { Err(Error::Conflict("Somebody else changed this plan in the meantime. Load it again to see their version.".into())) } else { Ok(()) } }
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Save { rev: i32, content: Value }
async fn save(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Save>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; need_plans(&tx, Access::Write)?; let p = load(&mut tx, id, true).await?; fresh(&p, Some(b.rev))?; keep(&mut tx, &p, parse(&b.content)?).await?; let v = full(&mut tx, id).await?; tx.commit().await?; Ok(Json(v))
}
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Edits { #[serde(default)] rev: Option<i32>, changes: Vec<Value> }
async fn edit(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Edits>) -> Result<Json<Value>> {
    if b.changes.is_empty() || b.changes.len() > 200 { return field("changes", "Send 1 to 200 changes"); } let mut tx = ctx.tx().await?; need_plans(&tx, Access::Write)?; let p = load(&mut tx, id, true).await?; fresh(&p, b.rev)?; let mut c = Content::read(&p.draft);
    for (i, e) in b.changes.into_iter().enumerate() { let e: Edit = serde_json::from_value(e).map_err(|e| Error::Field { field: format!("changes.{i}"), message: format!("That change isn't understood: {e}") })?; c.edit(e)?; } c.check()?; keep(&mut tx, &p, c).await?; let v = full(&mut tx, id).await?; tx.commit().await?; Ok(Json(v))
}
#[derive(Default, Deserialize)] #[serde(default, deny_unknown_fields)] struct Table { /** Pasted from a spreadsheet, or the text of a CSV file. */ text: Option<String>, /** An uploaded spreadsheet of the caller's. */ file_id: Option<Uuid>, /** Look first. */ dry_run: bool }
async fn from_table(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Table>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; need_plans(&tx, Access::Write)?; let p = load(&mut tx, id, true).await?;
    let rows = match (&b.text, b.file_id) { (Some(t), _) if t.len() <= 2_000_000 => content::rows_of(t), (None, Some(f)) => {
        if !crate::boards::files::may_open(&mut tx, f).await? { return field("file_id", "That file isn't there"); } let name = platform::title_of(&mut tx, "file", f).await?; let bytes = crate::boards::files::bytes(&mut tx, &ctx.app, f).await?; if bytes.len() > 5_000_000 { return field("file_id", "Use a file of up to 5 MB"); }
        if name.to_lowercase().ends_with(".xlsx") { sheet(&ctx.app, bytes).await? } else { content::rows_of(&String::from_utf8_lossy(&bytes)) } } _ => return field("text", "Paste a table, or choose a file") };
    if rows.len() > 300 { return field("text", "Use up to 300 rows"); } let (steps, unsure) = content::from_rows(&rows)?; let mut c = Content::read(&p.draft); let n = steps.len();
    for (phase, s) in steps { let at = if phase.is_empty() { None } else { c.phases.iter().position(|x| x.name.to_lowercase() == phase.to_lowercase()) }; let i = match at { Some(i) => i, None => { if phase.is_empty() && !c.phases.is_empty() { 0 } else { c.edit(Edit::AddPhase { name: if phase.is_empty() { "Steps".into() } else { phase }, day: None, until: None, at: None })?; c.phases.len() - 1 } } }; c.phases[i].steps.push(s); }
    c.check()?; if b.dry_run { return Ok(Json(json!({"steps": n, "unsure": unsure, "content": c}))); } keep(&mut tx, &p, c).await?; let mut v = full(&mut tx, id).await?; v["steps_added"] = json!(n); v["unsure"] = json!(unsure); tx.commit().await?; Ok(Json(v))
}
async fn sheet(app: &App, bytes: Vec<u8>) -> Result<Vec<Map<String, Value>>> {
    use crate::bulk::read; let dir = std::path::PathBuf::from(&app.cfg.data_dir).join("tmp"); tokio::fs::create_dir_all(&dir).await.map_err(anyhow::Error::from)?; let path = dir.join(Uuid::new_v4().to_string()); tokio::fs::write(&path, bytes).await.map_err(anyhow::Error::from)?;
    let mut rx = read::open(read::Source::sheet(path.clone())); let mut out = vec![]; let mut wrong = None; while let Some(l) = rx.recv().await { match l { Ok(l) => out.extend(l.into_iter().filter_map(|r| r.body.ok())), Err(e) => wrong = Some(e) } if out.len() > 1000 { break; } }
    let _ = tokio::fs::remove_file(&path).await; match wrong { Some(e) => Err(e), None => Ok(out) }
}
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Open { doc_id: Uuid }
async fn open_up(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Open>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; need_plans(&tx, Access::Write)?; let p = load(&mut tx, id, false).await?; if !Content::read(&p.draft).steps().any(|s| s.materials.iter().any(|m| m.of == Some(b.doc_id))) { return Err(not_found("Document")); } materials::open_up(&mut tx, b.doc_id).await?; let v = full(&mut tx, id).await?; tx.commit().await?; Ok(Json(v))
}

// ───────────── versions ─────────────
#[derive(Default, Deserialize)] #[serde(default, deny_unknown_fields)] struct Publish { note: Option<String>, rev: Option<i32> }
async fn publish(ctx: Ctx, Path(id): Path<Uuid>, b: Option<Json<Publish>>) -> Result<Json<Value>> {
    let b = b.map(|b| b.0).unwrap_or_default(); if b.note.as_ref().is_some_and(|n| n.chars().count() > 500) { return field("note", "Use up to 500 characters"); }
    let mut tx = ctx.tx().await?; need_plans(&tx, Access::Write)?; let p = load(&mut tx, id, true).await?; fresh(&p, b.rev)?; let mut c = Content::read(&p.draft);
    if let Some(x) = c.problems().iter().find(|x| x["stops"] == true) { return field("draft", x["text"].as_str().unwrap_or("The plan isn't finished")); }
    let last = if p.version > 0 { Some(published(&mut tx, id, p.version).await?) } else { None }; for s in c.steps_mut() { materials::stamp(&mut tx, &mut s.materials).await?; }
    if last.as_ref().is_some_and(|l| *l == c) && p.status == "live" { return Err(Error::Conflict("Nothing has changed since the last version".into())); }
    let n = p.version + 1; sqlx::query("insert into onboarding_versions (plan_id, version, content, note) values ($1, $2, $3, $4)").bind(id).bind(n).bind(json!(c)).bind(b.note.as_deref().map(str::trim).filter(|n| !n.is_empty())).execute(&mut *tx.c).await?;
    sqlx::query("update onboarding_plans set version = $2, changed = false, status = 'live', published_at = now(), draft = $3, rev = rev + 1 where id = $1").bind(id).bind(n).bind(json!(c)).execute(&mut *tx.c).await?; tx.changes += 1;
    let d = last.map(|l| content::compare(&l, &c)); platform::audit(&mut tx, "published", "onboarding_plan", id, &p.name, json!({"version": n, "note": b.note, "added": d.as_ref().map(|d| &d["added"]), "changed": d.as_ref().map(|d| &d["changed"]), "dropped": d.as_ref().map(|d| &d["dropped"])})).await?;
    let v = full(&mut tx, id).await?; tx.commit().await?; Ok(Json(v))
}
async fn versions(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; need_plans(&tx, Access::Read)?; load(&mut tx, id, false).await?;
    let l: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('version', v.version, 'note', v.note, 'created_at', v.created_at, 'by', u.name, 'steps_count', (select coalesce(sum(jsonb_array_length(coalesce(p->'steps', '[]'))), 0) from jsonb_array_elements(v.content->'phases') p), 'under_way', (select count(*) from onboarding_journeys j where j.versions->>($1::uuid)::text = v.version::text and j.status in ('waiting','active','paused') and j.deleted_at is null)) from onboarding_versions v left join users u on u.id = v.created_by where v.plan_id = $1 order by v.version desc").bind(id).fetch_all(&mut *tx.c).await?; Ok(Json(json!({"data": l})))
}
async fn version(ctx: Ctx, Path((id, n)): Path<(Uuid, i32)>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; need_plans(&tx, Access::Read)?; load(&mut tx, id, false).await?; Ok(Json(json!({"version": n, "content": published(&mut tx, id, n).await?}))) }
async fn restore(ctx: Ctx, Path((id, n)): Path<(Uuid, i32)>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; need_plans(&tx, Access::Write)?; let p = load(&mut tx, id, true).await?; let c = published(&mut tx, id, n).await?;
    // What an old version showed may be out of this person's sight by now. It was theirs to show then, so it stays; the page says what can't be opened.
    let was = Plan { draft: json!(c), ..p.clone() }; keep(&mut tx, &was, c).await?; platform::audit(&mut tx, "version_restored", "onboarding_plan", id, &p.name, json!({"version": n})).await?; let v = full(&mut tx, id).await?; tx.commit().await?; Ok(Json(v))
}
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Cmp { from: i32, /** Without it, the draft. */ #[serde(default)] to: Option<i32> }
async fn compare(ctx: Ctx, Path(id): Path<Uuid>, Query(q): Query<Cmp>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; need_plans(&tx, Access::Read)?; let p = load(&mut tx, id, false).await?; let a = published(&mut tx, id, q.from).await?; let b = match q.to { Some(t) => published(&mut tx, id, t).await?, None => Content::read(&p.draft) };
    let mut v = content::compare(&a, &b); v["from"] = json!(q.from); v["to"] = json!(q.to); Ok(Json(v))
}

// ───────────── taking a plan to another company ─────────────
const FILE: &str = "keystead-onboarding-plan";
async fn export(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; need_plans(&tx, Access::Read)?; let p = load(&mut tx, id, false).await?; let mut c = Content::read(&p.draft); let (mut left, mut names) = (vec![], Map::new());
    for s in c.steps_mut() {
        // Our own documents, people and roles mean nothing elsewhere. They are named, so that somebody can put theirs in.
        for m in s.materials.iter().filter(|m| m.of.is_some()) { let t = if materials::may_open(&mut tx, m).await? { platform::title_of(&mut tx, &m.kind, m.of.unwrap_or_default()).await? } else { m.title.clone() }; left.push(json!({"step": s.title, "kind": m.kind, "title": t})); } s.materials.retain(|m| m.of.is_none());
        if let Some(w) = s.who.id.take() && let Some(n) = match s.who.kind.as_str() { "role" => sqlx::query_scalar::<_, String>("select name from job_roles where id = $1"), "team" => sqlx::query_scalar("select name from teams where id = $1"), _ => { continue; } }.bind(w).fetch_optional(&mut *tx.c).await? { names.insert(s.id.to_string(), json!(n)); }
    }
    let d: Option<String> = sqlx::query_scalar("select description from onboarding_plans where id = $1").bind(id).fetch_one(&mut *tx.c).await?; let head = json!({"steps": c.count(), "left_out": left.len()}); platform::audit(&mut tx, "exported", "onboarding_plan", id, &p.name, head).await?; tx.commit().await?;
    Ok(Json(json!({"kind": FILE, "format": 1, "name": p.name, "description": d, "purpose": p.purpose, "content": c, "who": names, "left_out": left})))
}
async fn import(ctx: Ctx, Json(b): Json<Value>) -> Result<(StatusCode, Json<Value>)> {
    if b["kind"] != FILE || b["format"] != 1 { return bad("This isn't a file with an onboarding plan"); } let mut tx = ctx.tx().await?; need_plans(&tx, Access::Write)?; let mut c = parse(&b["content"])?;
    for s in c.steps_mut() { s.materials.retain(|m| m.of.is_none()); s.who.id = None; if let Some(n) = b["who"][s.id.to_string()].as_str() { s.who.id = match s.who.kind.as_str() { "role" => sqlx::query_scalar("select id from job_roles where lower(name) = lower($1) and deleted_at is null limit 1"), _ => sqlx::query_scalar("select id from teams where lower(name) = lower($1) and deleted_at is null limit 1") }.bind(n).fetch_optional(&mut *tx.c).await?; } }
    let id = insert(&mut tx, Made { name: b["name"].as_str().unwrap_or(""), description: b["description"].as_str(), purpose: b["purpose"].as_str().unwrap_or("onboarding"), icon: None, everybody: false, freelancers: false, ready: None }, c.renewed()).await?; let mut v = full(&mut tx, id).await?; v["left_out"] = b["left_out"].clone(); tx.commit().await?; Ok((StatusCode::CREATED, Json(v)))
}
