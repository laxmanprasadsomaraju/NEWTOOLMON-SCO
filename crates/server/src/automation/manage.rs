//! Editing workflows: a draft beside what is published, versions to go back to, and the runs to look into.
use super::{arm, editable, engine::{self, Run}, flow::{self, Flow}, items, log, show, templates, with_address, workflow};
use crate::{crud, ctx::{App, Ctx, Tx, Who}, error::{Error, Result, bad, field, not_found}, platform};
use axum::{Json, Router, extract::{Path, Query}, http::StatusCode, routing::{get, post}};
use keystead_core::registry;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new().route("/automations/{id}/validate", post(validate_h)).route("/automations/{id}/publish", post(publish)).route("/automations/{id}/versions", get(versions)).route("/automations/{id}/versions/{version}", get(version)).route("/automations/{id}/versions/{version}/restore", post(restore))
        .route("/automations/{id}/duplicate", post(duplicate)).route("/automations/{id}/convert", post(convert))
        .route("/automation-runs", get(runs)).route("/automation-runs/{id}", get(run)).route("/automation-runs/{id}/retry", post(retry)).route("/automation-runs/{id}/cancel", post(cancel))
}

/// Reads what the editor sends. Half-finished is fine; the wrong shape isn't.
pub fn draft(v: &Value) -> Result<Flow> {
    if v.to_string().len() > 200_000 { return field("draft", "This workflow is too large"); }
    let mut f: Flow = serde_json::from_value(v.clone()).map_err(|e| Error::Field { field: "draft".into(), message: format!("The draft isn't right: {e}") })?;
    if f.conditions.is_null() { f.conditions = json!({}); }
    if f.settings.is_null() { f.settings = json!({}); }
    flow::identify(&mut f.flow, &mut Default::default());
    Ok(f)
}
pub fn template(key: &str) -> Result<Value> { templates::all().into_iter().find(|t| t["key"] == key).map(|t| t["definition"].clone()).ok_or_else(|| Error::Field { field: "template".into(), message: "There is no such template".into() }) }
/// The draft, or what is published when nothing is being changed.
async fn current(tx: &mut Tx, id: Uuid) -> Result<(Flow, bool, i32)> {
    let (d, version): (Option<Value>, i32) = sqlx::query_as("select draft, version from automations where id = $1").bind(id).fetch_one(&mut *tx.c).await?;
    match d { Some(d) => Ok((draft(&d)?, true, version)), None => Ok((workflow::version_of(tx, id, version).await?, false, version)) }
}
async fn mine(tx: &mut Tx, id: Uuid) -> Result<engine::Auto> { let a = editable(tx, id).await?; if a.is_workflow() { Ok(a) } else { bad("This is a simple automation. Turn it into a workflow first.") } }

async fn validate_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    let a = mine(&mut tx, id).await?;
    let (mut f, ..) = current(&mut tx, id).await?;
    let problems = flow::check(&ctx.app, &mut tx, a.board_id, &mut f).await?;
    Ok(Json(json!({"ok": problems.is_empty(), "problems": problems})))
}
#[derive(Deserialize, Default)] struct Publish { #[serde(default)] note: Option<String> }
async fn publish(ctx: Ctx, Path(id): Path<Uuid>, body: Option<Json<Publish>>) -> Result<Json<Value>> {
    let note = body.and_then(|b| b.0.note).filter(|n| !n.trim().is_empty());
    if note.as_ref().is_some_and(|n| n.len() > 1000) { return field("note", "Keep the note under 1000 characters"); }
    let mut tx = ctx.tx().await?;
    let a = mine(&mut tx, id).await?;
    sqlx::query("select 1 from automations where id = $1 for update").bind(id).execute(&mut *tx.c).await?;
    let (mut f, changed, _) = current(&mut tx, id).await?;
    if !changed { return Err(Error::Conflict("Everything is published already".into())); }
    flow::refuse(&flow::check(&ctx.app, &mut tx, a.board_id, &mut f).await?)?;
    let token = put(&mut tx, id, &f, note.as_deref()).await?;
    let v = with_address(&ctx.app, show(&mut tx, id).await?, token);
    log(&mut tx, "published", id, a.board_id, &a.name, json!({"version": v["version"], "note": note})).await?;
    tx.commit().await?;
    Ok(Json(v))
}
/// Makes a checked definition the next version and switches it on.
async fn put(tx: &mut Tx, id: Uuid, f: &Flow, note: Option<&str>) -> Result<Option<String>> {
    let version: i32 = sqlx::query_scalar("update automations set version = version + 1, published_at = now(), kind = 'workflow', trigger = $2, triggers = $3, conditions = $4, flow = $5, settings = $6, actions = '[]', draft = null, enabled = true, run_as = cur_user(), last_error = null where id = $1 returning version")
        .bind(id).bind(f.triggers.first()).bind(json!(f.triggers)).bind(&f.conditions).bind(json!(f.flow)).bind(&f.settings).fetch_one(&mut *tx.c).await?;
    sqlx::query("insert into automation_versions (automation_id, version, triggers, conditions, flow, settings, note) values ($1,$2,$3,$4,$5,$6,$7)").bind(id).bind(version).bind(json!(f.triggers)).bind(&f.conditions).bind(json!(f.flow)).bind(&f.settings).bind(note).execute(&mut *tx.c).await?;
    arm(tx, id, &f.triggers).await
}
async fn versions(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; mine(&mut tx, id).await?;
    let rows: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('version', v.version, 'note', v.note, 'published_at', v.published_at, 'published_by', v.published_by, 'published_by_name', u.name, 'open_runs', (select count(*) from automation_runs r where r.automation_id = v.automation_id and r.version = v.version and r.status in ('running','waiting'))) from automation_versions v left join users u on u.id = v.published_by where v.automation_id = $1 order by v.version desc").bind(id).fetch_all(&mut *tx.c).await?;
    Ok(Json(json!({"total": rows.len(), "data": rows})))
}
async fn version(ctx: Ctx, Path((id, n)): Path<(Uuid, i32)>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; mine(&mut tx, id).await?; Ok(Json(json!({"version": n, "definition": workflow::version_of(&mut tx, id, n).await?}))) }
/// Brings an old version back as a draft: nothing changes for anyone until it is published.
async fn restore(ctx: Ctx, Path((id, n)): Path<(Uuid, i32)>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; mine(&mut tx, id).await?;
    let f = workflow::version_of(&mut tx, id, n).await?;
    sqlx::query("update automations set draft = $2 where id = $1").bind(id).bind(json!(f)).execute(&mut *tx.c).await?;
    let v = show(&mut tx, id).await?; tx.commit().await?; Ok(Json(v))
}
/// A copy starts as a draft, switched off, so two never react to the same thing by accident.
async fn duplicate(ctx: Ctx, Path(id): Path<Uuid>) -> Result<(StatusCode, Json<Value>)> {
    let mut tx = ctx.tx().await?;
    let a = editable(&mut tx, id).await?;
    let name: String = format!("{} (copy)", a.name).chars().take(300).collect();
    let draft = if a.is_workflow() { Some(json!(current(&mut tx, id).await?.0)) } else { None };
    let new: Uuid = sqlx::query_scalar("insert into automations (board_id, name, description, enabled, kind, folder, trigger, conditions, actions, draft, run_as) select board_id, $2, description, false, kind, folder, case when kind = 'simple' then trigger else '{}' end, case when kind = 'simple' then conditions else '{}' end, actions, $3, cur_user() from automations where id = $1 returning id").bind(id).bind(&name).bind(draft).fetch_one(&mut *tx.c).await?;
    log(&mut tx, "created", new, a.board_id, &name, json!({"copy_of": id})).await?;
    let v = show(&mut tx, new).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(v)))
}
/// A simple automation as a workflow that does the same, ready to grow. It keeps its address, its history and its switch.
async fn convert(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    let a = editable(&mut tx, id).await?;
    if a.is_workflow() { return Err(Error::Conflict("This is a workflow already".into())); }
    let mut f = Flow { triggers: vec![a.trigger.clone()], conditions: a.conditions.clone(), flow: a.steps().to_vec(), settings: json!({}) };
    flow::refuse(&flow::check(&ctx.app, &mut tx, a.board_id, &mut f).await?)?;
    let token = put(&mut tx, id, &f, Some("Made from a simple automation")).await?;
    if !a.enabled { sqlx::query("update automations set enabled = false where id = $1").bind(id).execute(&mut *tx.c).await?; }
    log(&mut tx, "updated", id, a.board_id, &a.name, json!({"converted": true})).await?;
    let v = with_address(&ctx.app, show(&mut tx, id).await?, token); tx.commit().await?; Ok(Json(v))
}

/// Goes through the draft (or what is published) for real and rolls it back.
pub async fn rehearse(ctx: &Ctx, mut tx: Tx, a: engine::Auto, b: super::Test) -> Result<Json<Value>> {
    let (mut f, drafted, version) = current(&mut tx, a.id).await?;
    if drafted { flow::refuse(&flow::check(&ctx.app, &mut tx, a.board_id, &mut f).await?)?; }
    let mut a = a; a.conditions = f.conditions.clone(); a.run_as = Some(ctx.user); a.agent_id = ctx.who.agent.as_ref().map(|g| g.id);
    let mut run = Run::new(&ctx.app, &mut tx, a, Some(ctx.user)).await?;
    run.payload = b.payload;
    if let Some(i) = b.item_id { if platform::board_of(&mut tx, "item", i).await? != run.auto.board_id { return field("item_id", "That item is on another board"); } run.item = items::fetch(&mut tx, i).await?; }
    let res = f.triggers.iter().find_map(|t| t["resource"].as_str()).and_then(registry::get);
    if let (Some(r), Some(res)) = (b.record_id, res) { run.record = crud::fetch(&mut tx, res, r).await?; run.resource = Some(res); engine::enrich(&mut tx, Some(res), &mut run.record).await?; }
    if res.is_some() && run.record.is_null() { return field("record_id", "Choose a record to try this on"); }
    if res.is_none() && run.auto.board_id.is_some() && flow::needs_item(&f.flow) && run.item.is_null() { return field("item_id", "Choose an item to try this on"); }
    let matched = run.conditions_hold()?;
    let why = if matched { vec![] } else { flow::unmet(&keystead_core::filter::Filter::parse(&run.auto.conditions).map_err(Error::Bad)?, &|k| run.field(k, false), run.today) };
    platform::become_who(&mut tx, Who { depth: 1, ..Who::system(ctx.who.org, "automation") }).await?;
    let (status, note, steps) = workflow::rehearse(&mut tx, &mut run, &f, &b.assume).await?;
    drop(tx);
    Ok(Json(json!({"matched": matched, "why": why, "status": status, "error": note, "version": if drafted { Value::Null } else { version.into() }, "steps": steps, "definition": f})))
}

// ── runs ──
#[derive(Deserialize)] struct RunsQ { automation_id: Option<Uuid>, status: Option<String>, object_id: Option<Uuid>, limit: Option<i64>, before: Option<i64> }
const RUN: &str = "to_jsonb(r) - 'org_id' - 'dedupe_key' - 'state' - 'lease_until' - 'wait_for' - 'attempts' || jsonb_build_object('automation', a.name, 'kind', a.kind, 'board_id', a.board_id, 'enabled', a.enabled)";
/// Runs of everything the caller may edit, newest first.
async fn runs(ctx: Ctx, Query(q): Query<RunsQ>) -> Result<Json<Value>> {
    let states: Option<Vec<String>> = q.status.as_deref().filter(|s| !s.is_empty()).map(|s| s.split(',').map(str::to_string).collect());
    let mut tx = ctx.tx().await?;
    if let Some(a) = q.automation_id { editable(&mut tx, a).await?; }
    // Which automations may be looked into is decided once, by the rule that decides who may change them.
    let all: Vec<Uuid> = sqlx::query_scalar("select id from automations where deleted_at is null and ($1::uuid is null or id = $1)").bind(q.automation_id).fetch_all(&mut *tx.c).await?;
    let mut ids = vec![]; for a in all { if editable(&mut tx, a).await.is_ok() { ids.push(a); } }
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    let rows: Vec<Value> = sqlx::query_scalar(&format!("select {RUN} from automation_runs r join automations a on a.id = r.automation_id where r.automation_id = any($1) and ($2::text[] is null or r.status = any($2)) and ($3::uuid is null or r.object_id = $3 or r.detail->>'object_id' = $3::text) and ($4::bigint is null or r.id < $4) order by r.id desc limit $5")).bind(&ids).bind(&states).bind(q.object_id).bind(q.before).bind(limit).fetch_all(&mut *tx.c).await?;
    let counts: Value = sqlx::query_scalar("select coalesce(jsonb_object_agg(status, n), '{}') from (select status, count(*) n from automation_runs where automation_id = any($1) and created_at > now() - interval '30 days' group by 1) x").bind(&ids).fetch_one(&mut *tx.c).await?;
    Ok(Json(json!({"next_before": rows.last().filter(|_| rows.len() as i64 == limit).map(|r| r["id"].clone()), "counts": counts, "data": rows})))
}
async fn run_of(tx: &mut Tx, id: i64) -> Result<(Uuid, String)> {
    let (a, s): (Uuid, String) = sqlx::query_as("select automation_id, status from automation_runs where id = $1 for update").bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Run"))?;
    editable(tx, a).await.map_err(|_| not_found("Run"))?;
    Ok((a, s))
}
async fn detail(tx: &mut Tx, id: i64) -> Result<Value> {
    let mut v: Value = sqlx::query_scalar(&format!("select {RUN} || jsonb_build_object('steps', coalesce((select jsonb_agg(to_jsonb(s) - 'org_id' - 'run_id' order by s.id) from automation_run_steps s where s.run_id = r.id), '[]'), 'started_by', (select name from users where id::text = r.state->>'actor')) from automation_runs r join automations a on a.id = r.automation_id where r.id = $1")).bind(id).fetch_one(&mut *tx.c).await?;
    if let (Some(a), Some(n)) = (v["automation_id"].as_str().and_then(|s| s.parse().ok()), v["version"].as_i64().filter(|n| *n > 0)) { v["definition"] = json!(workflow::version_of(tx, a, n as i32).await?); }
    if let (Some(k), Some(i)) = (v["object_type"].as_str().map(str::to_string), v["object_id"].as_str().and_then(|s| s.parse().ok())) && platform::visible(tx, &k, i).await? { let b = platform::board_of(tx, &k, i).await?; v["object_url"] = platform::path_of(&k, i, b).into(); }
    Ok(v)
}
async fn run(ctx: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; run_of(&mut tx, id).await?; Ok(Json(detail(&mut tx, id).await?)) }
/// Goes on from the step that failed, with the rights of whoever asks. Steps that succeeded are not repeated.
async fn retry(ctx: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    let (a, status) = run_of(&mut tx, id).await?; let a = mine(&mut tx, a).await?;
    if status != "failed" { return Err(Error::Conflict("Only a failed run can be tried again".into())); }
    if !a.enabled { return Err(Error::Conflict("Switch the workflow on first".into())); }
    sqlx::query("update automation_runs set status = 'running', wake_at = now(), lease_until = null, attempts = 0, error = null, finished_at = null, state = state || jsonb_build_object('run_as', cur_user(), 'by_person', cur_agent() is null) where id = $1").bind(id).execute(&mut *tx.c).await?;
    log(&mut tx, "run_retried", a.id, a.board_id, &a.name, json!({"run_id": id})).await?;
    let v = detail(&mut tx, id).await?; tx.commit().await?; Ok(Json(v))
}
async fn cancel(ctx: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    let (a, status) = run_of(&mut tx, id).await?; let a = mine(&mut tx, a).await?;
    if !matches!(status.as_str(), "running" | "waiting") { return Err(Error::Conflict("This run has ended".into())); }
    sqlx::query("update automation_runs set status = 'cancelled', wake_at = null, wait_for = null, lease_until = null, finished_at = now(), error = (select 'Cancelled by ' || name from users where id = cur_user()) where id = $1").bind(id).execute(&mut *tx.c).await?;
    sqlx::query("update workflow_approvals set status = 'cancelled' where run_id = $1 and status = 'pending'").bind(id).execute(&mut *tx.c).await?;
    log(&mut tx, "run_cancelled", a.id, a.board_id, &a.name, json!({"run_id": id})).await?;
    let v = detail(&mut tx, id).await?; tx.commit().await?; Ok(Json(v))
}
