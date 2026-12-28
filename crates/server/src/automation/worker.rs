//! The event consumer. Each event is claimed, matched and marked done in one transaction: either all of its effects
//! exist or it is tried again. `automation_runs.dedupe_key` covers the causes that are not events.
use super::{alerts, engine::{self, AUTO, Auto, Run}, items, recurring, validate::{self, Column}, webhooks, workflow};
use crate::{crud, ctx::{App, Tx, Who}, error::{Error, Result}, platform::{self, notify::{self, Notice}}};
use chrono::{DateTime, Days, NaiveDate, NaiveDateTime, TimeDelta, TimeZone, Utc};
use chrono_tz::Tz;
use keystead_core::recur;
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use std::time::Duration;
use uuid::Uuid;

const MAX_DEPTH: i32 = 5;
/// Items one scheduled automation touches per occurrence.
const BATCH: i64 = 500;

pub async fn run_loop(app: App) {
    for tick in 0..=u64::MAX {
        let r = if tick.is_multiple_of(20) { run_due(&app).await } else { settle(&app).await };
        if let Err(e) = r { tracing::error!(error = ?e, "automation worker"); }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}
pub async fn run_due(app: &App) -> Result<()> { schedules(app).await?; dates(app).await?; recurring::run_due(app).await?; alerts::run_due(app).await?; settle(app).await }
/// Events start and wake workflows, and their steps write events: goes round until neither has anything left. The depth
/// limit ends chains; the bound here only keeps one busy organisation from holding up the clock.
async fn settle(app: &App) -> Result<()> { for _ in 0..20 { events(app).await?; if workflow::run_due(app).await? == 0 { break; } } Ok(()) }

/// Narrows a cross-tenant claim down to the organisation it belongs to.
pub async fn enter(mut c: Transaction<'static, Postgres>, who: Who) -> Result<Tx> {
    who.enter(&mut c).await?;
    Ok(Tx::over(c, who))
}

// ── events ──
#[derive(sqlx::FromRow)]
pub struct Event { pub id: i64, pub org_id: Uuid, pub actor_id: Option<Uuid>, pub source: String, pub depth: i32, pub verb: String, pub object_type: String, pub object_id: Uuid, pub board_id: Option<Uuid>, pub title: Option<String>, pub data: Value, pub cause_id: Option<Uuid>, pub created_at: DateTime<Utc> }

async fn events(app: &App) -> Result<()> {
    loop {
        let mut c = Tx::all_orgs(&app.pool).await?;
        let ev: Option<Event> = sqlx::query_as("select id, org_id, actor_id, source, depth, verb, object_type, object_id, board_id, title, data, cause_id, created_at from events where processed_at is null order by id limit 1 for update skip locked").fetch_optional(&mut *c).await?;
        let Some(ev) = ev else { return Ok(()) };
        let mut tx = enter(c, Who { depth: ev.depth + 1, ..Who::system(ev.org_id, "automation") }).await?;
        let done = match handle(app, &mut tx, &ev).await {
            // Ticking it off is the server's own housekeeping: an event of a project that is switched off is out of sight here, and would come up for ever.
            Ok(()) => { sqlx::query("select set_config('app.stops', '', true)").execute(&mut *tx.c).await?; sqlx::query("update events set processed_at = now() where id = $1").bind(ev.id).execute(&mut *tx.c).await?; tx.commit().await }
            Err(e) => { drop(tx); Err(e) }
        };
        if let Err(e) = done {
            tracing::error!(error = ?e, event = ev.id, "event failed");
            let mut c = Tx::all_orgs(&app.pool).await?;
            sqlx::query("update events set attempts = attempts + 1, processed_at = case when attempts >= 4 then now() end where id = $1").bind(ev.id).execute(&mut *c).await?;
            c.commit().await?;
        }
    }
}

async fn handle(app: &App, tx: &mut Tx, ev: &Event) -> Result<()> {
    // A project that is switched off is as if nothing happened there. With everything off, webhooks are written down and wait, and nothing starts.
    let off = crate::security::stops::held(tx, None).await?; if !off && ev.board_id.is_some() && crate::security::stops::held(tx, ev.board_id).await? { return Ok(()); }
    webhooks::enqueue(tx, ev).await?;
    // An import moves thousands of rows that already have a history; reacting to each would flood everyone.
    if ev.source == "import" { return Ok(()); }
    let item = if ev.object_type == "item" && !matches!(ev.verb.as_str(), "deleted" | "archived") { found(items::fetch(tx, ev.object_id).await)? } else { None };
    assigned(tx, ev, item.as_ref()).await?;
    if !off { alerts::changed(app, tx, ev, item.as_ref()).await?; }
    if ev.depth >= MAX_DEPTH { return Ok(()); }
    let (subject, board) = if ev.object_type == "time_entry" && ev.verb == "created" && ev.data["after"]["running"] != true && let Some(id) = uuid(&ev.data["after"]["item_id"]) {
        let i = found(items::fetch(tx, id).await)?; let b = i.as_ref().and_then(|i| uuid(&i["board_id"])); (i, b)
    } else { let b = item.as_ref().and_then(|i| uuid(&i["board_id"])); (item, b) };
    let autos: Vec<Auto> = sqlx::query_as(&format!("select {AUTO} from automations a where a.enabled and a.deleted_at is null and (a.board_id = $1 or a.board_id is null or a.id = $2) and a.id is distinct from $3 order by a.created_at, a.id")).bind(board).bind(ev.object_id).bind(ev.cause_id).fetch_all(&mut *tx.c).await?;
    let cols = match board { Some(b) => validate::columns(tx, b).await?, None => vec![] };
    workflow::wake(tx, ev, subject.as_ref(), &cols).await?; if off { return Ok(()); }
    for auto in autos {
        // Several triggers may fit one event; it still starts one run.
        let mut hits = vec![];
        for t in auto.all_triggers() { hits = matching(tx, &auto.with(t), ev, subject.as_ref(), &cols).await?; if !hits.is_empty() { break; } }
        for (item, record, suffix) in hits {
            if engine::throttled(tx, auto.id).await? { break; }
            let mut run = Run::new(app, tx, auto.clone(), ev.actor_id).await?;
            run.resource = record.is_object().then(|| platform::resource_for(&ev.object_type)).flatten();
            run.item = item; run.record = record; run.payload = ev.data["payload"].clone(); run.changes = ev.data["changes"].clone();
            engine::enrich(tx, run.resource, &mut run.record).await?;
            fire(tx, run, Some(ev.id), &format!("event:{}{suffix}", ev.id)).await?;
        }
    }
    Ok(())
}
/// Runs a simple automation on the spot, or starts a workflow, if the conditions hold. Says whether they did.
async fn fire(tx: &mut Tx, mut run: Run<'_>, event: Option<i64>, key: &str) -> Result<bool> {
    let hold = run.conditions_hold()?;
    match (hold, run.auto.is_workflow(), event) {
        (true, true, _) => { workflow::start(tx, &run, event, key).await?; }
        (true, false, _) => run.execute(tx, event, key).await?,
        // A schedule passing over a record is no news; an event that led to nothing is something people ask about.
        (false, true, Some(ev)) => workflow::skipped(tx, &run, ev, key).await?,
        _ => {}
    }
    Ok(hold)
}
fn uuid(v: &Value) -> Option<Uuid> { v.as_str().and_then(|s| s.parse().ok()) }
/// Gone since the event was written is not a failure.
fn found(r: Result<Value>) -> Result<Option<Value>> { match r { Ok(v) => Ok(Some(v)), Err(Error::NotFound(_)) => Ok(None), Err(e) => Err(e) } }

fn ids(v: &Value) -> Vec<&str> { v.as_array().into_iter().flatten().filter_map(|p| p["id"].as_str().or_else(|| p.as_str())).collect() }
/// People in the event's new value who weren't in the old one, as (kind, id).
fn added(ev: &Event, key: &str) -> Vec<(String, String)> {
    let (from, to) = if ev.verb == "created" { (&Value::Null, &ev.data["after"]["cells"][key]) } else { let c = &ev.data["changes"][format!("cells.{key}")]; (&c["from"], &c["to"]) };
    let before = ids(from);
    to.as_array().into_iter().flatten().filter_map(|p| Some((p["kind"].as_str().unwrap_or("user").to_string(), p["id"].as_str()?.to_string()))).filter(|p| !before.contains(&p.1.as_str())).collect()
}
/// Whether a cell holds the wanted value; for lists, whether it contains it.
pub fn same(v: &Value, want: &Value) -> bool {
    let text = |v: &Value| v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string());
    match v { Value::Null => want.is_null() || want == "", Value::Array(a) if !want.is_array() => a.iter().any(|x| same(x, want)) || ids(v).iter().any(|i| *i == text(want)), Value::Object(m) if want.is_string() => m.get("date").or_else(|| m.get("start")).or_else(|| m.get("id")).is_some_and(|x| x == want), v => v == want || text(v) == text(want) }
}
/// Finished means the item's main status sits on an option marked as done.
fn done(item: &Value, cols: &[Column]) -> bool { main_status(item, cols).is_some_and(|c| c.settings["options"].as_array().into_iter().flatten().any(|o| o["done"] == true && o["id"] == item["cells"][&c.key])) }
fn main_status<'a>(item: &Value, cols: &'a [Column]) -> Option<&'a Column> {
    let scope = if item["parent_id"].is_null() { "item" } else { "subitem" };
    cols.iter().find(|c| c.scope == scope && c.ty == "status" && c.settings["options"].as_array().into_iter().flatten().any(|o| o["done"] == true))
}

/// The (item, record, key suffix) triples an automation should run for because of this event.
pub async fn matching(tx: &mut Tx, auto: &Auto, ev: &Event, item: Option<&Value>, cols: &[Column]) -> Result<Vec<(Value, Value, String)>> {
    let t = &auto.trigger;
    let kind = t["type"].as_str().unwrap_or("");
    let nothing = Ok(vec![]);
    if kind == "webhook_received" { return Ok(if ev.verb == kind && ev.object_type == "automation" && ev.object_id == auto.id { vec![(Value::Null, Value::Null, String::new())] } else { vec![] }); }
    if matches!(kind, "record_changed" | "record_created" | "record_commented") {
        let Some(r) = platform::resource_for(&ev.object_type).filter(|r| t["resource"] == r.key) else { return nothing };
        let changes = &ev.data["changes"];
        let hit = if kind == "record_created" { ev.verb == "created" } else if kind == "record_commented" { ev.verb == "commented" } else { t.get("from").is_none_or(|w| t["field"].as_str().is_some_and(|f| changes.get(f).is_some_and(|c| same(&c["from"], w)))) && match (t["field"].as_str(), t.get("to")) {
            (None, _) => ev.verb == "created" || ev.verb == "updated",
            (Some(f), Some(to)) => if ev.verb == "created" { same(&ev.data["after"][f], to) } else { changes.get(f).is_some_and(|c| same(&c["to"], to)) },
            (Some(f), None) => changes.get(f).is_some(),
        } };
        if !hit || matches!(ev.verb.as_str(), "deleted") { return nothing; }
        return Ok(found(crud::fetch(tx, r, ev.object_id).await)?.map(|row| (Value::Null, row, String::new())).into_iter().collect());
    }
    if let Some((ty, verb)) = match kind { "onboarding_started" => Some(("onboarding_journey", "started")), "onboarding_finished" => Some(("onboarding_journey", "finished")), "onboarding_step_done" => Some(("onboarding_step", "step_done")), "onboarding_step_late" => Some(("onboarding_step", "late")), _ => None } {
        if ev.object_type != ty || ev.verb != verb { return nothing; } let Some(r) = platform::resource_for(ty) else { return nothing };
        return Ok(found(crud::fetch(tx, r, ev.object_id).await)?.map(|mut row| { row["person"] = ev.data["person"].clone(); (Value::Null, row, String::new()) }).into_iter().collect());
    }
    if matches!(kind, "cover_started" | "cover_ended") { return Ok(if ev.verb == kind && ev.object_type == "cover_plan" { let mut plan = ev.data.clone(); plan["id"] = json!(ev.object_id); plan["name"] = ev.data["person"].clone(); plan["object_type"] = json!("cover_plan"); vec![(Value::Null, plan, String::new())] } else { vec![] }); }
    let Some(item) = item else { return nothing };
    let Some(board) = auto.board_id else { return nothing };
    let changes = &ev.data["changes"];
    let sub = !item["parent_id"].is_null();
    let created = ev.verb == "created" && ev.object_type == "item";
    let updated = ev.verb == "updated";
    let hit = match kind {
        "item_created" => created && !sub,
        "subitem_created" => created && sub,
        "form_submitted" => created && ev.source == "form",
        "item_updated" => updated || ev.verb == "moved",
        "name_changed" => changes.get("name").is_some(),
        "item_moved" => changes.get("group_id").is_some_and(|c| t.get("group_id").is_none_or(|g| &c["to"] == g)),
        "column_changed" | "status_changed" => {
            let key = t["column"].as_str().or_else(|| cols.iter().find(|c| c.ty == "status" && (c.scope == "subitem") == sub).map(|c| c.key.as_str())).unwrap_or("");
            changes.get(format!("cells.{key}")).is_some_and(|c| {
                // Values of a restricted column aren't in the event; the current one is as good as the new one.
                let hidden = c["restricted"] == true;
                let to = if hidden { &item["cells"][key] } else { &c["to"] };
                t.get("to").is_none_or(|w| same(to, w)) && t.get("from").is_none_or(|w| !hidden && same(&c["from"], w))
            })
        }
        "person_assigned" => cols.iter().filter(|c| c.ty == "people" && t["column"].as_str().is_none_or(|k| k == c.key)).any(|c| added(ev, &c.key).iter().any(|p| t["user_id"].as_str().is_none_or(|u| u == p.1))),
        "button_clicked" => ev.verb == kind && ev.data["column"] == t["column"],
        "timer_stopped" => ev.verb == kind,
        "time_tracked" => ev.verb == "timer_stopped" || ev.object_type == "time_entry",
        "update_posted" => ev.verb == "commented",
        "file_added" => ev.verb == kind && t.get("column").is_none_or(|c| &ev.data["column_key"] == c),
        "all_subitems_done" | "dependency_done" => {
            let just_done = main_status(item, cols).is_some_and(|c| changes.get(format!("cells.{}", c.key)).is_some()) && done(item, cols);
            if !just_done { return nothing; }
            let candidates: Vec<Uuid> = if kind == "all_subitems_done" {
                let Some(parent) = uuid(&item["parent_id"]) else { return nothing };
                let family: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('parent_id', parent_id, 'cells', cells) from items where parent_id = $1 and deleted_at is null and archived_at is null").bind(parent).fetch_all(&mut *tx.c).await?;
                if family.iter().all(|s| done(s, cols)) { vec![parent] } else { vec![] }
            } else { unblocked(tx, ev.object_id, board, cols).await? };
            let mut out = vec![];
            for id in candidates { if let Some(i) = found(items::fetch(tx, id).await)? { out.push((i, Value::Null, format!(":{id}"))); } }
            return Ok(out);
        }
        _ => false,
    };
    Ok(if hit { vec![(item.clone(), Value::Null, String::new())] } else { vec![] })
}
/// Items on this board that wait for `id` and now wait for nothing else.
async fn unblocked(tx: &mut Tx, id: Uuid, board: Uuid, cols: &[Column]) -> Result<Vec<Uuid>> {
    let mut out = vec![];
    for c in cols.iter().filter(|c| c.ty == "dependency") {
        let rows: Vec<(Uuid, Value)> = sqlx::query_as("select id, cells->$2 from items where board_id = $1 and deleted_at is null and archived_at is null and cells->$2 @> jsonb_build_array(jsonb_build_object('id', $3::text))").bind(board).bind(&c.key).bind(id).fetch_all(&mut *tx.c).await?;
        for (waiting, deps) in rows {
            let deps: Vec<String> = ids(&deps).into_iter().map(str::to_string).collect();
            let before: Vec<(Uuid, Value)> = sqlx::query_as("select board_id, jsonb_build_object('parent_id', parent_id, 'cells', cells) from items where id::text = any($1) and deleted_at is null").bind(&deps).fetch_all(&mut *tx.c).await?;
            let mut all = true;
            for (b, i) in &before { all &= if *b == board { done(i, cols) } else { done(i, &validate::columns(tx, *b).await?) }; }
            if all && !out.contains(&waiting) { out.push(waiting); }
        }
    }
    Ok(out)
}

/// Tells people that something became theirs, and keeps those involved subscribed.
async fn assigned(tx: &mut Tx, ev: &Event, item: Option<&Value>) -> Result<()> {
    // A handover tells the new person once, itself.
    if !matches!(ev.verb.as_str(), "created" | "updated") || ev.source == "handover" { return Ok(()); }
    if ev.object_type == "project_member" { return joined(tx, ev).await; }
    let mut refs = vec![];
    if item.is_some() && let Some(b) = ev.board_id {
        if ev.verb == "created" && let Some(a) = ev.actor_id { notify::subscribe(tx, a, "item", ev.object_id).await?; }
        for c in validate::columns(tx, b).await?.iter().filter(|c| c.ty == "people") { refs.extend(added(ev, &c.key)); }
    } else if platform::resource_for(&ev.object_type).is_some() {
        for k in ["owner_id", "manager_id"] { let v = if ev.verb == "created" { &ev.data["after"][k] } else { &ev.data["changes"][k]["to"] }; refs.extend(v.as_str().map(|s| ("user".to_string(), s.to_string()))); }
    }
    if refs.is_empty() { return Ok(()); }
    let mut people = notify::people(tx, &refs).await?;
    people.retain(|u| Some(*u) != ev.actor_id);
    if people.is_empty() { return Ok(()); }
    let by: Option<String> = sqlx::query_scalar("select name from users where id = $1").bind(ev.actor_id).fetch_optional(&mut *tx.c).await?;
    let title = format!("{} assigned you to {}", by.as_deref().unwrap_or("An automation"), ev.title.as_deref().unwrap_or("something"));
    for u in &people { notify::subscribe(tx, *u, &ev.object_type, ev.object_id).await?; }
    notify::notify(tx, &people, Notice { kind: "assigned", title: &title, body: None, object_type: &ev.object_type, object_id: ev.object_id }).await?;
    Ok(())
}

/// Being put on a project is said with the project's name and the role, and opens the project.
async fn joined(tx: &mut Tx, ev: &Event) -> Result<()> {
    let user = if ev.verb == "created" { &ev.data["after"]["user_id"] } else { &ev.data["changes"]["user_id"]["to"] };
    let Some(user) = user.as_str().and_then(|u| u.parse::<Uuid>().ok()).filter(|u| Some(*u) != ev.actor_id) else { return Ok(()) };
    let found: Option<(Uuid, String, Option<String>)> = sqlx::query_as("select p.id, p.name, r.name from project_members m join projects p on p.id = m.project_id and p.deleted_at is null left join job_roles r on r.id = m.job_role_id where m.id = $1 and m.user_id = $2 and m.deleted_at is null").bind(ev.object_id).bind(user).fetch_optional(&mut *tx.c).await?;
    let Some((project, name, role)) = found else { return Ok(()) };
    let by: Option<String> = sqlx::query_scalar("select name from users where id = $1").bind(ev.actor_id).fetch_optional(&mut *tx.c).await?;
    let title = format!("{} put you on {name}{}", by.as_deref().unwrap_or("An automation"), role.map(|r| format!(" as {r}")).unwrap_or_default());
    notify::subscribe(tx, user, "project", project).await?;
    notify::notify(tx, &[user], Notice { kind: "assigned", title: &title, body: None, object_type: "project", object_id: project }).await?;
    Ok(())
}

// ── the clock ──
/// Local wall-clock time as an instant. A time skipped by daylight saving becomes the moment the clocks jump past it.
pub fn instant(tz: Tz, t: NaiveDateTime) -> DateTime<Utc> { tz.from_local_datetime(&t).earliest().or_else(|| tz.from_local_datetime(&(t + TimeDelta::hours(1))).earliest()).map(|d| d.with_timezone(&Utc)).unwrap_or_else(|| t.and_utc()) }

/// When an `every` trigger fires next, in the organisation's time zone.
pub async fn next_slot(tx: &mut Tx, trigger: &Value, after: DateTime<Utc>) -> Result<DateTime<Utc>> {
    let (tz, _) = platform::local_day(tx).await?;
    let slot = recur::next_slot(trigger, after.with_timezone(&tz).naive_local()).map_err(Error::Bad)?;
    let at = instant(tz, slot);
    // When clocks go back, the same wall-clock hour comes twice; don't stand still.
    Ok(if at > after { at } else { after + TimeDelta::hours(1) })
}
async fn schedules(app: &App) -> Result<()> {
    loop {
        let mut c = Tx::all_orgs(&app.pool).await?;
        let row: Option<(Uuid, Uuid, DateTime<Utc>)> = sqlx::query_as("select org_id, id, next_run_at from automations where enabled and deleted_at is null and next_run_at <= now() and not org_held(org_id, board_id) order by next_run_at limit 1 for update skip locked").fetch_optional(&mut *c).await?;
        let Some((org, id, slot)) = row else { return Ok(()) };
        let mut tx = enter(c, Who { depth: 1, ..Who::system(org, "automation") }).await?;
        let auto = engine::load(&mut tx, id).await?;
        // Spaced from the slot that fired, not from when this got round to it. Slots missed while down are skipped.
        let t = scheduled(&auto).unwrap_or_else(|| auto.trigger.clone());
        let now = Utc::now(); let mut next = next_slot(&mut tx, &t, slot).await?;
        for _ in 0..500 { if next > now { break; } next = next_slot(&mut tx, &t, next).await?; }
        if next <= now { next = next_slot(&mut tx, &t, now).await?; }
        // Moved on first and separately from the work's outcome, so a broken automation can't spin.
        sqlx::query("update automations set next_run_at = $2 where id = $1").bind(id).bind(next).execute(&mut *tx.c).await?;
        sqlx::query("savepoint slot").execute(&mut *tx.c).await?;
        if let Err(e) = tick(app, &mut tx, auto, slot).await {
            tracing::error!(error = ?e, automation = %id, "scheduled automation");
            sqlx::query("rollback to savepoint slot").execute(&mut *tx.c).await?;
            sqlx::query("update automations set last_error = 'The scheduled run failed' where id = $1").bind(id).execute(&mut *tx.c).await?;
        }
        tx.commit().await?;
    }
}
/// The one trigger that follows a schedule.
pub fn scheduled(a: &Auto) -> Option<Value> { a.all_triggers().into_iter().find(|t| matches!(t["type"].as_str(), Some("every" | "record_schedule"))) }
async fn tick(app: &App, tx: &mut Tx, auto: Auto, slot: DateTime<Utc>) -> Result<()> {
    let key = format!("every:{}", slot.timestamp());
    if let Some(r) = scheduled(&auto).filter(|t| t["type"] == "record_schedule").and_then(|t| platform::resource_for(t["resource"].as_str()?)) {
        let (mut from, mut ran) = (0, 0);
        loop {
            // In the order they were made, so what the runs change doesn't shift the pages.
            let q = crud::ListQ { sort: Some("created_at".into()), limit: Some(200), offset: Some(from), ..Default::default() };
            let page = crud::list(tx, r, &q).await?["data"].take();
            let page = page.as_array().cloned().unwrap_or_default();
            if page.is_empty() { return Ok(()); }
            from += page.len() as i64;
            for mut record in page {
                engine::enrich(tx, Some(r), &mut record).await?;
                let mut run = Run::new(app, tx, auto.clone(), None).await?;
                let k = format!("{key}:{}", record["id"].as_str().unwrap_or(""));
                run.resource = Some(r); run.record = record;
                ran += i64::from(fire(tx, run, None, &k).await?);
                if ran >= BATCH { return Ok(()); }
            }
        }
    }
    let (true, Some(board)) = (auto.needs_item(), auto.board_id) else {
        let run = Run::new(app, tx, auto, None).await?;
        return if run.auto.is_workflow() { fire(tx, run, None, &key).await.map(|_| ()) } else { let mut run = run; run.execute(tx, None, &key).await };
    };
    let mut after = Uuid::nil();
    let mut ran = 0;
    // Pages through the board: the conditions decide which items count, and the cap is on those.
    loop {
        let page: Vec<Uuid> = sqlx::query_scalar("select id from items where board_id = $1 and parent_id is null and deleted_at is null and archived_at is null and id > $2 order by id limit 200").bind(board).bind(after).fetch_all(&mut *tx.c).await?;
        let Some(last) = page.last() else { return Ok(()) };
        after = *last;
        for id in page {
            // An earlier run in this very slot may have removed it.
            let Some(item) = found(items::fetch(tx, id).await)? else { continue };
            let mut run = Run::new(app, tx, auto.clone(), None).await?;
            run.item = item;
            if !fire(tx, run, None, &format!("{key}:{id}")).await? { continue; }
            ran += 1;
            if ran >= BATCH { return Ok(()); }
        }
    }
}

async fn dates(app: &App) -> Result<()> {
    let autos: Vec<(Uuid, Uuid)> = { let mut c = Tx::all_orgs(&app.pool).await?; sqlx::query_as("select org_id, id from automations where enabled and deleted_at is null and not org_held(org_id, board_id) and (trigger->>'type' in ('date_arrives','record_date_arrives') or triggers @> '[{\"type\":\"date_arrives\"}]' or triggers @> '[{\"type\":\"record_date_arrives\"}]')").fetch_all(&mut *c).await? };
    for (org, id) in autos {
        let mut tx = Tx::begin(&app.pool, Who { depth: 1, ..Who::system(org, "automation") }).await?;
        match arrived(app, &mut tx, id).await { Ok(()) => tx.commit().await?, Err(e) => tracing::error!(error = ?e, automation = %id, "date automation") }
    }
    Ok(())
}
async fn arrived(app: &App, tx: &mut Tx, id: Uuid) -> Result<()> {
    let Some(armed) = sqlx::query_scalar::<_, DateTime<Utc>>("select armed_at from automations where id = $1 and enabled and deleted_at is null for update skip locked").bind(id).fetch_optional(&mut *tx.c).await? else { return Ok(()) };
    let auto = engine::load(tx, id).await?;
    for t in auto.all_triggers() {
        match (t["type"].as_str(), auto.board_id) { (Some("date_arrives"), Some(b)) => on_items(app, tx, &auto, &t, b, armed).await?, (Some("record_date_arrives"), _) => on_records(app, tx, &auto, &t, armed).await?, _ => {} }
    }
    Ok(())
}
/// The days whose moment has come: today, and yesterday for the time this was down. Dates before the automation was switched on never fire.
fn moments(t: &Value, tz: Tz, today: NaiveDate, armed: DateTime<Utc>) -> Result<Vec<NaiveDate>> {
    let at = recur::time_of(t, "at", (9, 0)).map_err(Error::Bad)?; let now = Utc::now();
    let offset = t["offset_days"].as_f64().unwrap_or(0.0) as i64;
    Ok([Some(today), today.checked_sub_days(Days::new(1))].into_iter().flatten().filter(|d| { let m = instant(tz, d.and_time(at)); m <= now && m > now - TimeDelta::hours(24) && m >= armed }).filter_map(|d| shift(d, -offset)).collect())
}
async fn on_records(app: &App, tx: &mut Tx, auto: &Auto, t: &Value, armed: DateTime<Utc>) -> Result<()> {
    let (Some(r), Some(field)) = (t["resource"].as_str().and_then(platform::resource_for), t["field"].as_str()) else { return Ok(()) };
    let offset = t["offset_days"].as_f64().unwrap_or(0.0) as i64;
    let (tz, today) = platform::local_day(tx).await?;
    for date in moments(t, tz, today, armed)? {
        let mut from = 0;
        loop {
            let q = crud::ListQ { filter: Some(json!({"field": field, "op": "eq", "value": date}).to_string()), sort: Some("created_at".into()), limit: Some(200), offset: Some(from), ..Default::default() };
            let page = crud::list(tx, r, &q).await?["data"].take();
            let page = page.as_array().cloned().unwrap_or_default();
            if page.is_empty() { break; }
            from += page.len() as i64;
            for mut record in page {
                let key = format!("date:{field}:{}:{date}:{offset}", record["id"].as_str().unwrap_or(""));
                if sqlx::query_scalar("select exists(select 1 from automation_runs where automation_id = $1 and dedupe_key = $2)").bind(auto.id).bind(&key).fetch_one(&mut *tx.c).await? { continue; }
                engine::enrich(tx, Some(r), &mut record).await?;
                let mut run = Run::new(app, tx, auto.clone(), None).await?;
                run.resource = Some(r); run.record = record;
                fire(tx, run, None, &key).await?;
            }
        }
    }
    Ok(())
}
async fn on_items(app: &App, tx: &mut Tx, auto: &Auto, t: &Value, board: Uuid, armed: DateTime<Utc>) -> Result<()> {
    let id = auto.id;
    let key = t["column"].as_str().unwrap_or("").to_string();
    let offset = t["offset_days"].as_f64().unwrap_or(0.0) as i64;
    let (tz, today) = platform::local_day(tx).await?;
    let Some(col) = validate::columns(tx, board).await?.into_iter().find(|c| c.key == key) else { return Ok(()) };
    let part = if col.ty == "timeline" { if t["edge"] == "end" { "end" } else { "start" } } else { "date" };
    // A day of look-back survives downtime without reviving old dates.
    for date in moments(t, tz, today, armed)? {
        let due: Vec<Uuid> = sqlx::query_scalar("select i.id from items i where i.board_id = $1 and (i.parent_id is not null) = $2 and i.deleted_at is null and i.archived_at is null and i.cells->$3->>$4 = $5
            and not exists (select 1 from automation_runs r where r.automation_id = $6 and r.dedupe_key = 'date:' || i.id || ':' || $5 || ':' || $7) order by i.id limit $8")
            .bind(board).bind(col.scope == "subitem").bind(&key).bind(part).bind(date.to_string()).bind(id).bind(offset.to_string()).bind(BATCH).fetch_all(&mut *tx.c).await?;
        for i in due {
            let Some(item) = found(items::fetch(tx, i).await)? else { continue };
            let mut run = Run::new(app, tx, auto.clone(), None).await?;
            run.item = item;
            fire(tx, run, None, &format!("date:{i}:{date}:{offset}")).await?;
        }
    }
    Ok(())
}
fn shift(d: NaiveDate, days: i64) -> Option<NaiveDate> { d.checked_add_signed(TimeDelta::try_days(days)?) }

/// The public shape of an event, for webhooks.
pub fn payload(ev: &Event, title: &Value, data: &Value) -> Value {
    json!({"id": ev.id, "type": format!("{}.{}", ev.object_type, ev.verb), "org_id": ev.org_id, "created_at": ev.created_at, "actor_id": ev.actor_id, "object": {"type": ev.object_type, "id": ev.object_id, "title": title, "board_id": ev.board_id}, "data": data})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn values_match_across_shapes() {
        assert!(same(&json!("a"), &json!("a")) && same(&json!(5), &json!("5")) && same(&json!(true), &json!("true")));
        assert!(same(&json!(["x", "y"]), &json!("y")) && same(&json!([{"id": "u", "kind": "user"}]), &json!("u")) && same(&json!({"date": "2026-01-01"}), &json!("2026-01-01")));
        assert!(!same(&json!("a"), &json!("b")) && !same(&Value::Null, &json!("a")) && !same(&json!([]), &json!("a")));
    }
    #[test]
    fn wall_clock_survives_daylight_saving() {
        let tz: Tz = "Europe/Berlin".parse().unwrap();
        let t = |s: &str| s.parse::<NaiveDateTime>().unwrap();
        assert_eq!(instant(tz, t("2026-01-05T09:00:00")).to_rfc3339(), "2026-01-05T08:00:00+00:00");
        assert_eq!(instant(tz, t("2026-07-05T09:00:00")).to_rfc3339(), "2026-07-05T07:00:00+00:00");
        assert_eq!(instant(tz, t("2026-03-29T02:30:00")).to_rfc3339(), "2026-03-29T01:30:00+00:00"); // 02:30 doesn't exist that night
    }
}
