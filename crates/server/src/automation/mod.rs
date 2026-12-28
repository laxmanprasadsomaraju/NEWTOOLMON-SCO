//! Automations: "when this happens, and these conditions hold, do that". Also outgoing and incoming webhooks, and
//! recurring items. Everything reacts to the event spine.
pub mod actions; pub mod alerts; pub mod approvals; pub mod catalog; pub mod engine; pub mod flow; pub mod items; pub mod manage; pub mod recurring; pub mod templates; pub mod validate; pub mod webhooks; pub mod worker; pub mod workflow;

use crate::{ctx::{App, Ctx, Tx, Who, hash_token, new_token}, error::{Error, Result, bad, field, not_found}, events::{self, Ev}, platform::{self, limits::Client}};
use axum::{Json, Router, body::Bytes, extract::{Path, Query, State}, http::StatusCode, routing::{get, post}};
use engine::{Auto, Run};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new().route("/automations", get(list).post(create)).route("/automations/catalog", get(|_: Ctx| async { Json(catalog::CATALOG.clone()) }))
        .route("/automations/{id}", get(one).patch(update).delete(remove)).route("/automations/{id}/test", post(test)).route("/automations/{id}/runs", get(runs)).route("/automations/{id}/address", post(new_address))
        .route("/items/{id}/buttons/{column}/click", post(click)).route("/public/hooks/{token}", post(receive))
        .merge(webhooks::routes()).merge(manage::routes()).merge(approvals::routes()).merge(alerts::routes())
}
pub fn spawn(app: &App) { tokio::spawn(worker::run_loop(app.clone())); tokio::spawn(webhooks::run_loop(app.clone())); }
/// Does everything that is due right now, once. Tests call this instead of waiting for the loops.
pub async fn run_due(app: &App) -> Result<()> { worker::run_due(app).await?; platform::delivery::run_due(app).await?; webhooks::run_due(app).await?; Ok(()) }

/// Loads an automation the caller may change.
async fn editable(tx: &mut Tx, id: Uuid) -> Result<Auto> {
    let a = engine::load(tx, id).await?;
    match a.board_id { Some(b) => validate::may_automate(tx, b).await?, None => if !tx.who.manages() { return Err(not_found("Automation")); } }
    Ok(a)
}
async fn show(tx: &mut Tx, id: Uuid) -> Result<Value> {
    Ok(sqlx::query_scalar("select to_jsonb(a) - 'org_id' - 'custom' - 'state' - 'deleted_at' - 'hook_hash' || jsonb_build_object('open_runs', (select count(*) from automation_runs r where r.automation_id = a.id and r.status in ('running','waiting'))) from automations a where id = $1").bind(id).fetch_one(&mut *tx.c).await?)
}
/// The address is a credential: whoever has it can start the automation. It is told once and stored as a hash.
fn address(app: &App, token: Option<String>) -> Value { token.map_or(Value::Null, |t| format!("{}/api/v1/public/hooks/{t}", app.cfg.public_url.trim_end_matches('/')).into()) }
fn with_address(app: &App, mut v: Value, token: Option<String>) -> Value { if token.is_some() { v["hook_url"] = address(app, token); } v }
async fn new_address(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    let a = editable(&mut tx, id).await?;
    if !a.all_triggers().iter().any(|t| t["type"] == "webhook_received") { return bad("Only automations started by another system have an address"); }
    let token = new_token("hook_");
    sqlx::query("update automations set hook_hash = $2 where id = $1").bind(id).bind(hash_token(&token)).execute(&mut *tx.c).await?;
    log(&mut tx, "updated", id, a.board_id, &a.name, json!({"new_address": true})).await?;
    tx.commit().await?;
    Ok(Json(json!({"hook_url": address(&ctx.app, Some(token))})))
}

#[derive(Deserialize)] struct ListQ { board_id: Option<Uuid> }
async fn one(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; editable(&mut tx, id).await?; Ok(Json(show(&mut tx, id).await?)) }
async fn list(ctx: Ctx, Query(q): Query<ListQ>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    if let Some(b) = q.board_id { platform::need_visible(&mut tx, "board", b).await?; }
    let rows: Vec<Uuid> = sqlx::query_scalar("select id from (select id, created_at, case when board_id is null then case when $2 then 'owner' else 'none' end else board_access(board_id) end as access from automations where deleted_at is null and ($1::uuid is null or board_id = $1)) a where access <> 'none' order by created_at").bind(q.board_id).bind(ctx.who.manages()).fetch_all(&mut *tx.c).await?;
    let mut out = vec![];
    for id in rows { out.push(show(&mut tx, id).await?); }
    Ok(Json(json!({"total": out.len(), "data": out})))
}

#[derive(Deserialize)] struct New { #[serde(default)] board_id: Option<Uuid>, name: String, #[serde(default)] description: Option<String>, #[serde(default)] enabled: Option<bool>, #[serde(default)] trigger: Value, #[serde(default)] conditions: Value, #[serde(default)] actions: Value, #[serde(default)] kind: Option<String>, #[serde(default)] folder: Option<String>, #[serde(default)] draft: Option<Value>, #[serde(default)] template: Option<String> }
async fn create(ctx: Ctx, Json(b): Json<New>) -> Result<(StatusCode, Json<Value>)> {
    if b.name.trim().is_empty() || b.name.len() > 300 { return field("name", "Name this automation"); }
    if b.folder.as_ref().is_some_and(|f| f.len() > 100) { return field("folder", "Keep the folder's name under 100 characters"); }
    let folder = b.folder.as_deref().map(str::trim).filter(|f| !f.is_empty());
    let mut tx = ctx.tx().await?;
    match b.kind.as_deref() {
        None | Some("simple") => {}
        // A workflow starts as a draft: it may be unfinished, and does nothing until it is published.
        Some("workflow") => {
            match b.board_id { Some(b) => validate::may_automate(&mut tx, b).await?, None => if !tx.who.manages() { return Err(Error::Forbidden("Only managers can create workflows that aren't on a board".into())); } }
            let d = manage::draft(&match (&b.draft, &b.template) { (Some(d), _) => d.clone(), (None, Some(t)) => manage::template(t)?, _ => json!({}) })?;
            let id: Uuid = sqlx::query_scalar("insert into automations (board_id, name, description, folder, enabled, kind, trigger, draft, run_as) values ($1,$2,$3,$4,false,'workflow','{}',$5,cur_user()) returning id").bind(b.board_id).bind(b.name.trim()).bind(b.description).bind(folder).bind(json!(d)).fetch_one(&mut *tx.c).await?;
            log(&mut tx, "created", id, b.board_id, b.name.trim(), json!({"kind": "workflow"})).await?;
            let v = show(&mut tx, id).await?;
            tx.commit().await?;
            return Ok((StatusCode::CREATED, Json(v)));
        }
        Some(_) => return field("kind", "Use simple or workflow"),
    }
    if b.trigger.is_null() { return field("trigger", "Choose what starts this automation"); }
    let conditions = if b.conditions.is_null() { json!({}) } else { b.conditions };
    let d = validate::check(&ctx.app, &mut tx, b.board_id, validate::Definition { trigger: b.trigger, conditions, actions: b.actions }).await?;
    let id: Uuid = sqlx::query_scalar("insert into automations (board_id, name, description, enabled, trigger, conditions, actions, folder, run_as) values ($1,$2,$3,$4,$5,$6,$7,$8,cur_user()) returning id")
        .bind(b.board_id).bind(b.name.trim()).bind(b.description).bind(b.enabled.unwrap_or(true)).bind(&d.trigger).bind(&d.conditions).bind(&d.actions).bind(folder).fetch_one(&mut *tx.c).await?;
    let token = arm(&mut tx, id, std::slice::from_ref(&d.trigger)).await?;
    log(&mut tx, "created", id, b.board_id, b.name.trim(), json!({"trigger": d.trigger["type"]})).await?;
    let v = with_address(&ctx.app, show(&mut tx, id).await?, token);
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(v)))
}
/// Sets up what the trigger needs to fire: a schedule slot, or an address. Returns the address's token if it is new.
async fn arm(tx: &mut Tx, id: Uuid, triggers: &[Value]) -> Result<Option<String>> {
    let is = |t: &Value, kinds: &[&str]| t["type"].as_str().is_some_and(|k| kinds.contains(&k));
    let next = match triggers.iter().find(|t| is(t, &["every", "record_schedule"])) { Some(t) => Some(worker::next_slot(tx, t, chrono::Utc::now()).await?), None => None };
    let token = triggers.iter().any(|t| is(t, &["webhook_received"])).then(|| new_token("hook_"));
    let hash = token.as_deref().map(hash_token);
    let kept: Option<String> = sqlx::query_scalar("update automations set next_run_at = $2, armed_at = now(), hook_hash = case when $3::text is null then null else coalesce(hook_hash, $3) end where id = $1 returning hook_hash").bind(id).bind(next).bind(&hash).fetch_one(&mut *tx.c).await?;
    Ok(token.filter(|_| kept == hash))
}
async fn log(tx: &mut Tx, verb: &str, id: Uuid, board: Option<Uuid>, title: &str, data: Value) -> Result<()> { events::emit(tx, Ev { verb, object_type: "automation", object_id: id, board_id: board, title: Some(title), data }).await?; Ok(()) }

/// What the editor may send back unchanged because it was given it; these are ours to maintain.
const OURS: &[&str] = &["id", "board_id", "created_at", "created_by", "updated_at", "runs", "last_run_at", "last_error", "next_run_at", "armed_at", "run_as", "hook_url", "kind", "version", "published_at", "triggers", "flow", "settings", "open_runs"];
async fn update(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Map<String, Value>>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    let old = editable(&mut tx, id).await?;
    if let Some(k) = b.keys().find(|k| !["name", "description", "enabled", "trigger", "conditions", "actions", "folder", "draft"].contains(&k.as_str()) && !OURS.contains(&k.as_str())) { return field(k, format!("Unknown field `{k}`")); }
    if let Some(n) = b.get("name") && !n.as_str().is_some_and(|n| !n.trim().is_empty() && n.len() <= 300) { return field("name", "Name this automation"); }
    if let Some(e) = b.get("enabled") && !e.is_boolean() { return field("enabled", "Must be true or false"); }
    if let Some(f) = b.get("folder") && !(f.is_null() || f.as_str().is_some_and(|f| f.len() <= 100)) { return field("folder", "Keep the folder's name under 100 characters"); }
    if b.contains_key("folder") { sqlx::query("update automations set folder = nullif(trim($2), '') where id = $1").bind(id).bind(b.get("folder").and_then(Value::as_str)).execute(&mut *tx.c).await?; }
    if old.is_workflow() {
        if let Some(d) = b.get("draft") { let d = if d.is_null() { None } else { Some(json!(manage::draft(d)?)) }; if d.is_none() && old.version == 0 { return field("draft", "There is no published version to go back to"); } sqlx::query("update automations set draft = $2 where id = $1").bind(id).bind(d).execute(&mut *tx.c).await?; }
    } else if b.get("draft").is_some_and(|d| !d.is_null()) { return field("draft", "Turn this into a workflow first"); }
    let part = |k: &str, old: &Value| b.get(k).filter(|v| !v.is_null()).unwrap_or(old).clone();
    let d = validate::Definition { trigger: part("trigger", &old.trigger), conditions: part("conditions", &old.conditions), actions: part("actions", &old.actions) };
    let on = b.get("enabled").and_then(Value::as_bool).unwrap_or(old.enabled);
    if old.is_workflow() {
        if on && old.version == 0 { return field("enabled", "Publish this workflow first"); }
        let mut token = None;
        if on && !old.enabled {
            let mut f = workflow::version_of(&mut tx, id, old.version).await?;
            flow::refuse(&flow::check(&ctx.app, &mut tx, old.board_id, &mut f).await?)?;
            token = arm(&mut tx, id, &f.triggers).await?;
        }
        sqlx::query("update automations set name = coalesce($2, name), description = case when $3 then $4 else description end, enabled = $5 where id = $1").bind(id).bind(b.get("name").and_then(Value::as_str).map(str::trim)).bind(b.contains_key("description")).bind(b.get("description").and_then(Value::as_str)).bind(on).execute(&mut *tx.c).await?;
        // Drafts are saved every few seconds; only what others notice belongs in the log.
        if on != old.enabled || b.contains_key("name") { log(&mut tx, "updated", id, old.board_id, &old.name, json!({"changes": {"enabled": {"from": old.enabled, "to": on}}})).await?; }
        let v = with_address(&ctx.app, show(&mut tx, id).await?, token);
        tx.commit().await?;
        return Ok(Json(v));
    }
    let changed = d.trigger != old.trigger || d.conditions != old.conditions || d.actions != old.actions;
    // Switching one back on is a decision to let it run, so it is checked like a save.
    let mut token = None;
    if changed || (on && !old.enabled) {
        let d = validate::check(&ctx.app, &mut tx, old.board_id, d).await?;
        sqlx::query("update automations set trigger = $2, conditions = $3, actions = $4, run_as = cur_user(), last_error = null where id = $1").bind(id).bind(&d.trigger).bind(&d.conditions).bind(&d.actions).execute(&mut *tx.c).await?;
        token = arm(&mut tx, id, std::slice::from_ref(&d.trigger)).await?;
    }
    sqlx::query("update automations set name = coalesce($2, name), description = case when $3 then $4 else description end, enabled = $5 where id = $1").bind(id).bind(b.get("name").and_then(Value::as_str).map(str::trim)).bind(b.contains_key("description")).bind(b.get("description").and_then(Value::as_str)).bind(on).execute(&mut *tx.c).await?;
    log(&mut tx, "updated", id, old.board_id, &old.name, json!({"changes": {"enabled": {"from": old.enabled, "to": on}}, "definition_changed": changed})).await?;
    let v = with_address(&ctx.app, show(&mut tx, id).await?, token);
    tx.commit().await?;
    Ok(Json(v))
}
async fn remove(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> {
    let mut tx = ctx.tx().await?;
    let a = editable(&mut tx, id).await?;
    sqlx::query("update automations set deleted_at = now(), enabled = false, hook_hash = null, next_run_at = null where id = $1").bind(id).execute(&mut *tx.c).await?;
    log(&mut tx, "deleted", id, a.board_id, &a.name, json!({})).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, Default)] pub struct Test { #[serde(default)] pub item_id: Option<Uuid>, #[serde(default)] pub record_id: Option<Uuid>, #[serde(default)] pub payload: Value, /** step id → approved | declined | timeout */ #[serde(default)] pub assume: Value }
/// Performs the automation for real and rolls it back, so the preview can't drift from what will happen.
async fn test(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Test>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    let a = editable(&mut tx, id).await?;
    if a.is_workflow() { return manage::rehearse(&ctx, tx, a, b).await; }
    let mut run = Run::new(&ctx.app, &mut tx, a, Some(ctx.user)).await?;
    run.dry = true; run.payload = b.payload;
    if let Some(i) = b.item_id {
        if platform::board_of(&mut tx, "item", i).await? != run.auto.board_id { return field("item_id", "That item is on another board"); }
        run.item = items::fetch(&mut tx, i).await?;
    }
    if let (Some(r), Some(res)) = (b.record_id, run.auto.trigger["resource"].as_str().and_then(keystead_core::registry::get)) { run.record = crate::crud::fetch(&mut tx, res, r).await?; run.resource = Some(res); }
    if run.auto.needs_item() && run.item.is_null() { return field("item_id", "Choose an item to try this on"); }
    let matched = run.conditions_hold()?;
    let org = tx.who.org;
    platform::become_who(&mut tx, Who { depth: 1, ..Who::system(org, "automation") }).await?;
    let failed = run.perform(&mut tx).await?.is_some();
    drop(tx);
    Ok(Json(json!({"matched": matched, "status": if failed { "failed" } else { "ok" }, "actions": run.steps})))
}
#[derive(Deserialize)] struct RunsQ { limit: Option<i64>, before: Option<i64> }
async fn runs(ctx: Ctx, Path(id): Path<Uuid>, Query(q): Query<RunsQ>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    editable(&mut tx, id).await?;
    let rows: Vec<Value> = sqlx::query_scalar("select to_jsonb(r) - 'org_id' - 'dedupe_key' - 'state' - 'lease_until' - 'wait_for' from automation_runs r where automation_id = $1 and ($2::bigint is null or id < $2) order by id desc limit $3").bind(id).bind(q.before).bind(q.limit.unwrap_or(50).clamp(1, 200)).fetch_all(&mut *tx.c).await?;
    Ok(Json(json!({"data": rows})))
}

async fn click(ctx: Ctx, Path((id, column)): Path<(Uuid, String)>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    let item = items::fetch(&mut tx, id).await?;
    let Some(board) = platform::board_of(&mut tx, "item", id).await? else { return Err(not_found("Item")) };
    platform::need_board_editor(&mut tx, board).await?;
    if crate::security::stops::held(&mut tx, Some(board)).await? { return Err(crate::security::stops::closed("sending")); }
    if !validate::columns(&mut tx, board).await?.iter().any(|c| c.key == column && c.ty == "button") { return Err(not_found("Button")); }
    let event = events::emit(&mut tx, Ev { verb: "button_clicked", object_type: "item", object_id: id, board_id: Some(board), title: item["name"].as_str(), data: json!({"column": column}) }).await?;
    tx.commit().await?;
    Ok(Json(json!({"event_id": event})))
}

/// Another system calling in. Unknown and disabled addresses look the same from outside.
async fn receive(State(app): State<App>, client: Client, Path(token): Path<String>, body: Bytes) -> Result<StatusCode> {
    app.limits.take("hook-ip", &client.ip, 300, 60)?;
    if body.len() > 256 * 1024 { return bad("Send at most 256 KB"); }
    let row: Option<(Uuid, Uuid, Option<Uuid>, String)> = { let mut c = Tx::all_orgs(&app.pool).await?; sqlx::query_as("select org_id, id, board_id, name from automations where hook_hash = $1 and enabled and deleted_at is null").bind(hash_token(&token)).fetch_optional(&mut *c).await? };
    let (org, id, board, name) = row.ok_or_else(|| not_found("Webhook"))?;
    app.limits.take("hook", &id.to_string(), 120, 60)?;
    let payload: Value = if body.is_empty() { json!({}) } else { serde_json::from_slice(&body).map_err(|_| Error::Bad("Send JSON".into()))? };
    let mut tx = Tx::begin(&app.pool, Who::system(org, "api")).await?;
    // Whoever calls is told, so they can call again: nothing would come of it now.
    if crate::security::stops::held(&mut tx, board).await? { return Err(crate::security::stops::closed("outside")); }
    log(&mut tx, "webhook_received", id, board, &name, json!({"payload": payload})).await?;
    tx.commit().await?;
    Ok(StatusCode::ACCEPTED)
}
