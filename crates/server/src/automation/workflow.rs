//! Carrying out workflows. Each step is one transaction that holds the run's row: what the step did, the note that it
//! was done and where the run goes next become true together, or not at all. The lease only keeps servers from
//! wasting work on the same run and counts how often one was interrupted.
use super::{approvals, engine::{self, Auto, Run}, flow::{self, Done, Flow, Next}, items, validate, worker::{self, Event}};
use crate::{crud, ctx::{App, Tx, Who}, error::{Error, Result}, platform};
use chrono::{DateTime, Datelike, Days, NaiveDate, TimeDelta, Utc};
use keystead_core::{filter::Filter, filter_eval, recur, registry};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use uuid::Uuid;

/// Steps one run may take, repeats included.
const MAX_STEPS: usize = 2000;
/// Interruptions of one step before the run gives up.
const MAX_TRIES: i32 = 5;
/// Open runs of one workflow.
const MAX_OPEN: i64 = 5000;
const LEASE: &str = "interval '2 minutes'";

fn uuid(v: &Value) -> Option<Uuid> { v.as_str().and_then(|s| s.parse().ok()) }
fn subject_of(r: &Run<'_>) -> (Option<&'static str>, Option<Uuid>, Option<String>) {
    if let Some(res) = r.resource && !r.record.is_null() { return (Some(res.singular), uuid(&r.record["id"]), r.record[res.title].as_str().map(str::to_string)); }
    if !r.item.is_null() { return (Some("item"), uuid(&r.item["id"]), r.item["name"].as_str().map(str::to_string)); }
    (None, None, None)
}

/// Begins a run for a cause that may be delivered more than once. The conditions have been checked.
pub async fn start(tx: &mut Tx, run: &Run<'_>, event: Option<i64>, key: &str) -> Result<Option<i64>> {
    let (kind, id, title) = subject_of(run);
    if crate::privacy::paused(tx, id).await? { return Ok(None); }
    // The row lock makes two causes at the same moment take turns.
    if let (Some(repeat @ ("one_at_a_time" | "once")), Some(id)) = (run.auto.settings["repeat"].as_str(), id) {
        sqlx::query("select 1 from automations where id = $1 for update").bind(run.auto.id).execute(&mut *tx.c).await?;
        let before: bool = sqlx::query_scalar("select exists(select 1 from automation_runs where automation_id = $1 and object_id = $2 and dedupe_key is distinct from $4 and case when $3 then status not in ('skipped','cancelled') else status in ('running','waiting') end)").bind(run.auto.id).bind(id).bind(repeat == "once").bind(key).fetch_one(&mut *tx.c).await?;
        if before { return Ok(None); }
    }
    let open: i64 = sqlx::query_scalar("select count(*) from automation_runs where automation_id = $1 and status in ('running','waiting')").bind(run.auto.id).fetch_one(&mut *tx.c).await?;
    if open >= MAX_OPEN { sqlx::query("update automations set last_error = $2 where id = $1").bind(run.auto.id).bind(format!("Not started: {MAX_OPEN} runs are already open")).execute(&mut *tx.c).await?; return Ok(None); }
    let state = json!({"item_id": run.item["id"], "resource": run.resource.map(|r| r.key), "record_id": run.record["id"], "payload": run.payload, "changes": run.changes, "actor": run.actor, "run_as": run.auto.run_as});
    Ok(sqlx::query_scalar("insert into automation_runs (automation_id, event_id, dedupe_key, status, version, object_type, object_id, title, state, wake_at, depth) values ($1,$2,$3,'running',$4,$5,$6,$7,$8,now(),$9) on conflict (automation_id, dedupe_key) where dedupe_key is not null do nothing returning id")
        .bind(run.auto.id).bind(event).bind(key).bind(run.auto.version).bind(kind).bind(id).bind(title).bind(state).bind(tx.who.depth).fetch_optional(&mut *tx.c).await?)
}
/// Notes that something happened but the conditions kept the workflow from starting. The last fifty are enough to answer "why not?".
pub async fn skipped(tx: &mut Tx, run: &Run<'_>, event: i64, key: &str) -> Result<()> {
    let f = Filter::parse(&run.auto.conditions).map_err(Error::Bad)?;
    let why = flow::unmet(&f, &|k| run.field(k, false), run.today);
    let (kind, id, title) = subject_of(run);
    sqlx::query("insert into automation_runs (automation_id, event_id, dedupe_key, status, version, object_type, object_id, title, detail, finished_at) values ($1,$2,$3,'skipped',$4,$5,$6,$7,$8,now()) on conflict (automation_id, dedupe_key) where dedupe_key is not null do nothing")
        .bind(run.auto.id).bind(event).bind(key).bind(run.auto.version).bind(kind).bind(id).bind(title).bind(json!({"why": why})).execute(&mut *tx.c).await?;
    sqlx::query("delete from automation_runs where automation_id = $1 and status = 'skipped' and id < (select id from automation_runs where automation_id = $1 and status = 'skipped' order by id desc offset 50 limit 1)").bind(run.auto.id).execute(&mut *tx.c).await?;
    Ok(())
}

/// Looks again at runs that wait for something to happen to what this event is about.
pub async fn wake(tx: &mut Tx, ev: &Event, item: Option<&Value>, cols: &[validate::Column]) -> Result<()> {
    let about = item.and_then(|i| uuid(&i["id"])).unwrap_or(ev.object_id);
    let rows: Vec<(i64, Value, Option<Uuid>)> = sqlx::query_as("select r.id, r.wait_for, a.board_id from automation_runs r join automations a on a.id = r.automation_id where r.status = 'waiting' and r.wait_for is not null and r.object_id = any($1) and a.deleted_at is null").bind(vec![ev.object_id, about]).fetch_all(&mut *tx.c).await?;
    for (id, wait, board) in rows {
        let mut signal = Value::Null;
        if wait["on"].is_object() {
            let a = Auto { id: Uuid::nil(), board_id: board, name: String::new(), enabled: true, trigger: wait["on"].clone(), conditions: json!({}), actions: json!([]), run_as: None, agent_id: None, last_error: None, kind: "simple".into(), triggers: json!([]), flow: json!([]), settings: json!({}), version: 0 };
            if worker::matching(tx, &a, ev, item, cols).await?.is_empty() { continue; }
            signal = json!({"event_id": ev.id, "actor": ev.actor_id});
        }
        sqlx::query("update automation_runs set wake_at = now(), lease_until = null, state = case when $2::jsonb = 'null' then state else state || jsonb_build_object('signal', $2::jsonb) end where id = $1 and status = 'waiting'").bind(id).bind(signal).execute(&mut *tx.c).await?;
    }
    Ok(())
}

/// Moves every run on that can move. Returns how many it touched.
pub async fn run_due(app: &App) -> Result<usize> {
    let mut n = 0;
    loop {
        let mut c = Tx::all_orgs(&app.pool).await?;
        // A workflow that is switched off holds its runs; one that was deleted ends them.
        sqlx::query("update automation_runs r set status = 'cancelled', wake_at = null, finished_at = now(), error = 'The workflow was deleted' from automations a where a.id = r.automation_id and a.deleted_at is not null and r.status in ('running','waiting') and a.kind = 'workflow'").execute(&mut *c).await?;
        let row: Option<(i64, Uuid, i32)> = sqlx::query_as(&format!("update automation_runs set lease_until = now() + {LEASE}, attempts = attempts + 1 where id = (select r.id from automation_runs r join automations a on a.id = r.automation_id where r.status in ('running','waiting') and r.wake_at <= now() and (r.lease_until is null or r.lease_until < now()) and a.enabled and a.deleted_at is null and a.kind = 'workflow' and not org_held(a.org_id, a.board_id) order by r.wake_at limit 1 for update of r skip locked) returning id, org_id, attempts")).fetch_optional(&mut *c).await?;
        c.commit().await?;
        let Some((id, org, attempts)) = row else { return Ok(n) };
        n += 1;
        if attempts > MAX_TRIES { let mut tx = Tx::begin(&app.pool, Who::system(org, "automation")).await?; if let Some(r) = Open::load(app, &mut tx, id).await? { r.finish(&mut tx, "failed", Some("Interrupted too often".into())).await?; } tx.commit().await?; continue; }
        if let Err(e) = advance(app, org, id).await {
            // Nothing of the step took effect. Try again a little later each time.
            tracing::error!(error = ?e, run = id, "workflow run");
            let mut c = Tx::all_orgs(&app.pool).await?;
            sqlx::query("update automation_runs set lease_until = null, wake_at = now() + make_interval(secs => 10 * $2 * $2) where id = $1 and status in ('running','waiting')").bind(id).bind(f64::from(attempts)).execute(&mut *c).await?;
            c.commit().await?;
        }
    }
}
/// Takes steps, one transaction each, until the run ends or has to wait.
async fn advance(app: &App, org: Uuid, id: i64) -> Result<()> {
    loop {
        let mut tx = Tx::begin(&app.pool, Who::system(org, "automation")).await?;
        let Some(mut open) = Open::load(app, &mut tx, id).await? else { return Ok(()) };
        // Switched off between two steps: it goes on from here once it is back on.
        if crate::security::stops::held(&mut tx, open.run.auto.board_id).await? { sqlx::query("update automation_runs set lease_until = null, attempts = 0 where id = $1").bind(id).execute(&mut *tx.c).await?; return tx.commit().await; }
        let on = open.step(&mut tx).await?;
        tx.commit().await?;
        if !on { return Ok(()); }
    }
}

/// How a step ended, or what it waits for.
pub struct Outcome { pub status: &'static str, pub summary: String, pub detail: Value, pub wake: Option<DateTime<Utc>>, pub watch: Option<Value> }
pub fn did(summary: impl Into<String>, detail: Value) -> Outcome { Outcome { status: "ok", summary: summary.into(), detail, wake: None, watch: None } }
pub fn failed(why: impl Into<String>) -> Outcome { Outcome { status: "failed", summary: why.into(), detail: json!({}), wake: None, watch: None } }
pub fn waits(summary: impl Into<String>, detail: Value, wake: Option<DateTime<Utc>>, watch: Option<Value>) -> Outcome { Outcome { status: "waiting", summary: summary.into(), detail, wake, watch } }

/// A run as it stands: what started it, read afresh, and what has been done.
struct Open<'a> { id: i64, run: Run<'a>, def: Flow, done: HashMap<String, Done>, signal: Value, state: Value, gone: Option<String> }
type RunRow = (Uuid, Option<i32>, Value, i32, String);
impl<'a> Open<'a> {
    /// Locks the run. `None` if it has ended. Waits for whoever has it: another server looking for work locks it for a
    /// moment, and walking away then would leave the run lying until its lease ends.
    async fn load(app: &'a App, tx: &mut Tx, id: i64) -> Result<Option<Open<'a>>> {
        let row: Option<RunRow> = sqlx::query_as("select automation_id, version, state, depth, status from automation_runs where id = $1 and status in ('running','waiting') for update").bind(id).fetch_optional(&mut *tx.c).await?;
        let Some((auto, version, state, depth, _)) = row else { return Ok(None) };
        tx.who.depth = depth;
        let mut auto = engine::load(tx, auto).await?;
        let def = version_of(tx, auto.id, version.unwrap_or(0)).await?;
        // Retried by a person, it runs as them.
        let now = uuid(&state["run_as"]); if now != auto.run_as || state["by_person"] == true { auto.agent_id = None; } auto.run_as = now;
        let (run, gone) = resume(app, tx, auto, &state).await?;
        let rows: Vec<(String, String, Value)> = sqlx::query_as("select path, status, detail from automation_run_steps where run_id = $1").bind(id).fetch_all(&mut *tx.c).await?;
        let done = rows.into_iter().map(|(p, s, d)| (p, Done { ok: matches!(s.as_str(), "ok" | "skipped"), detail: d })).collect();
        Ok(Some(Open { id, run, def, done, signal: state["signal"].clone(), state, gone }))
    }
    /// Takes the next step. Returns whether there may be another right away.
    async fn step(&mut self, tx: &mut Tx) -> Result<bool> {
        if let Some(why) = self.gone.take() { self.finish(tx, "stopped", Some(why)).await?; return Ok(false); }
        let (_, subject, _) = subject_of(&self.run);
        if crate::privacy::paused(tx, subject).await? { self.finish(tx, "stopped", Some("Work on this record is restricted at someone's request".into())).await?; return Ok(false); }
        let steps = std::mem::take(&mut self.def.flow);
        let r = self.take(tx, &steps).await;
        self.def.flow = steps; r
    }
    async fn take(&mut self, tx: &mut Tx, steps: &[Value]) -> Result<bool> {
        let (path, step, each) = match flow::next(steps, "", None, &self.done) {
            Next::End => { self.finish(tx, "ok", None).await?; return Ok(false); }
            Next::Stopped => { let why: Option<String> = sqlx::query_scalar("select summary from automation_run_steps where run_id = $1 and type = 'stop' order by id desc limit 1").bind(self.id).fetch_optional(&mut *tx.c).await?.flatten(); self.finish(tx, "stopped", why).await?; return Ok(false); }
            Next::Step { path, step, each } => (path, step, each),
        };
        if self.done.len() >= MAX_STEPS { self.finish(tx, "failed", Some(format!("Stopped after {MAX_STEPS} steps"))).await?; return Ok(false); }
        // The rights are the ones the author has now, not the ones they had when they published.
        let text = json!([step, self.run.auto.conditions]).to_string();
        let refused = flow::still_may(tx, self.run.auto.run_as, self.run.auto.agent_id, self.run.auto.board_id, &text).await?;
        let started = Utc::now();
        // Held by the unique path: whoever gets here second, however that happens, finds the row and does nothing.
        let fresh: Option<i64> = sqlx::query_scalar("insert into automation_run_steps (run_id, path, step_id, type, status, started_at) values ($1,$2,$3,$4,'waiting',$5) on conflict (run_id, path) do update set status = 'waiting', finished_at = null where automation_run_steps.status in ('waiting','failed') returning id")
            .bind(self.id).bind(&path).bind(step["id"].as_str()).bind(step["type"].as_str()).bind(started).fetch_optional(&mut *tx.c).await?;
        let Some(row) = fresh else { return Ok(false) };
        let before = self.done.get(&path).map(|d| d.detail.clone()).unwrap_or_else(|| json!({}));
        let out = match refused {
            Some(why) => failed(why),
            None => {
                let here = At { run_id: Some(self.id), path: &path, step, before: &before, signal: &self.signal, assume: None, started };
                match place(tx, &mut self.run, &self.done, each).await? { Some(gone) => Outcome { status: "skipped", ..did(gone, json!({})) }, None => perform(tx, &mut self.run, here).await? }
            }
        };
        let mut detail = out.detail;
        // What went wrong earlier stays on record next to how it turned out.
        if let (Some(m), true) = (detail.as_object_mut(), before["tries"].is_array()) { m.insert("tries".into(), before["tries"].clone()); }
        if out.status == "failed" { let mut t = before["tries"].as_array().cloned().unwrap_or_default(); t.push(json!({"at": Utc::now(), "error": out.summary})); detail["tries"] = t.into(); }
        sqlx::query("update automation_run_steps set status = $2, summary = $3, detail = $4, finished_at = case when $2 = 'waiting' then null else now() end where id = $1").bind(row).bind(out.status).bind(&out.summary).bind(&detail).execute(&mut *tx.c).await?;
        self.done.insert(path, Done { ok: matches!(out.status, "ok" | "skipped"), detail });
        for (k, v) in [("created", &self.run.created), ("created_item", &json!(self.run.created_item)), ("approval", &self.run.approval)] { if !v.is_null() { self.state[k] = v.clone(); } }
        // Only a finished step has used up the signal it waited for.
        if out.status != "waiting" { self.state.as_object_mut().map(|m| m.shift_remove("signal")); }
        match out.status {
            "failed" => { self.finish(tx, "failed", Some(out.summary)).await?; Ok(false) }
            "waiting" => { sqlx::query("update automation_runs set status = 'waiting', state = $2, wake_at = $3, wait_for = $4, lease_until = null, attempts = 0 where id = $1").bind(self.id).bind(&self.state).bind(out.wake).bind(out.watch).execute(&mut *tx.c).await?; Ok(false) }
            _ => { sqlx::query(&format!("update automation_runs set status = 'running', state = $2, wake_at = now(), wait_for = null, lease_until = now() + {LEASE}, attempts = 1 where id = $1")).bind(self.id).bind(&self.state).execute(&mut *tx.c).await?; Ok(true) }
        }
    }
    async fn finish(&self, tx: &mut Tx, status: &str, why: Option<String>) -> Result<()> {
        let (_, id, title) = subject_of(&self.run);
        sqlx::query("update automation_runs r set status = $2, error = $3, state = $4, wake_at = null, wait_for = null, lease_until = null, finished_at = now(), ms = least(extract(epoch from now() - created_at) * 1000, 2147483647)::int,
            detail = jsonb_build_object('object_id', $5::uuid, 'title', $6::text, 'actions', coalesce((select jsonb_agg(jsonb_build_object('type', s.type, 'status', s.status, case when s.status = 'failed' then 'error' else 'summary' end, s.summary) order by s.id) from (select * from automation_run_steps where run_id = r.id order by id limit 100) s), '[]')) where id = $1")
            .bind(self.id).bind(status).bind(&why).bind(&self.state).bind(id).bind(title).execute(&mut *tx.c).await?;
        sqlx::query("update workflow_approvals set status = 'cancelled' where run_id = $1 and status = 'pending'").bind(self.id).execute(&mut *tx.c).await?;
        let error = why.filter(|_| status == "failed");
        sqlx::query("update automations set runs = runs + 1, last_run_at = now(), last_error = $2 where id = $1").bind(self.run.auto.id).bind(&error).execute(&mut *tx.c).await?;
        if let (Some(e), None) = (&error, &self.run.auto.last_error) { self.run.tell_owner(tx, e).await?; }
        Ok(())
    }
}
pub async fn version_of(tx: &mut Tx, auto: Uuid, version: i32) -> Result<Flow> {
    let row: Option<(Value, Value, Value, Value)> = sqlx::query_as("select triggers, conditions, flow, settings from automation_versions where automation_id = $1 and version = $2").bind(auto).bind(version).fetch_optional(&mut *tx.c).await?;
    let (t, conditions, f, settings) = row.ok_or_else(|| crate::error::not_found("Version"))?;
    Ok(Flow { triggers: t.as_array().cloned().unwrap_or_default(), conditions, flow: f.as_array().cloned().unwrap_or_default(), settings })
}
/// Puts a run back together from its ids, with today's values. The second part says what is no longer there.
async fn resume<'a>(app: &'a App, tx: &mut Tx, auto: Auto, state: &Value) -> Result<(Run<'a>, Option<String>)> {
    let mut run = Run::new(app, tx, auto, uuid(&state["actor"])).await?;
    run.payload = state["payload"].clone(); run.changes = state["changes"].clone(); run.created = state["created"].clone(); run.created_item = state["created_item"] == true; run.approval = state["approval"].clone();
    let mut gone = None;
    if let Some(i) = uuid(&state["item_id"]) { match items::fetch(tx, i).await { Ok(v) => run.item = v, Err(Error::NotFound(_)) => gone = Some("The item no longer exists".to_string()), Err(e) => return Err(e) } }
    if let (Some(r), Some(i)) = (state["resource"].as_str().and_then(registry::get), uuid(&state["record_id"])) { run.resource = Some(r); match crud::fetch(tx, r, i).await { Ok(v) => { run.record = v; engine::enrich(tx, Some(r), &mut run.record).await?; } Err(Error::NotFound(_)) => gone = Some("The record no longer exists".to_string()), Err(e) => return Err(e) } }
    Ok((run, gone))
}
/// Points a run at what the innermost repeat is at, or at nothing outside one.
async fn place(tx: &mut Tx, run: &mut Run<'_>, done: &HashMap<String, Done>, each: Option<(String, usize)>) -> Result<Option<String>> {
    run.each = Value::Null; run.each_resource = None;
    let Some((path, i)) = each else { return Ok(None) };
    let Some(d) = done.get(&path) else { return Ok(None) };
    let Some(id) = uuid(&d.detail["ids"][i]) else { return Ok(None) };
    run.each_resource = d.detail["of"].as_str().and_then(registry::get);
    let there = match run.each_resource { Some(r) => crud::fetch(tx, r, id).await, None => items::fetch(tx, id).await };
    match there { Ok(v) => { run.each = v; engine::enrich(tx, run.each_resource, &mut run.each).await?; Ok(None) } Err(Error::NotFound(_)) => Ok(Some("It no longer exists".into())), Err(e) => Err(e) }
}

/// Where a step is taken. `assume` is set in a rehearsal, which waits for nobody and tells nobody.
struct At<'x> { run_id: Option<i64>, path: &'x str, step: &'x Value, before: &'x Value, signal: &'x Value, assume: Option<&'x Value>, started: DateTime<Utc> }

/// A refusal is how the step turned out; anything else undoes the step and is tried again.
async fn perform(tx: &mut Tx, run: &mut Run<'_>, at: At<'_>) -> Result<Outcome> {
    match carry_out(tx, run, at).await { Err(e) if e.parts().0.is_client_error() => Ok(failed(e.parts().2)), r => r }
}
async fn carry_out(tx: &mut Tx, run: &mut Run<'_>, at: At<'_>) -> Result<Outcome> {
    let s = at.step;
    let ty = s["type"].as_str().unwrap_or("");
    match ty {
        "stop" => { let why = run.text(tx, s["reason"].as_str().unwrap_or("")).await?; Ok(did(if why.trim().is_empty() { "Stopped here".into() } else { why }, json!({}))) }
        "if" => branch(run, s, at.path),
        "wait" => wait(tx, run, at).await,
        "for_each" => repeat(tx, run, s).await,
        "approval" => approvals::ask(tx, run, at.run_id, at.path, s, at.before, at.assume).await,
        _ => {
            // Events written by the step carry this workflow's id, which keeps it from starting itself.
            sqlx::query("select set_config('app.cause', $1, true)").bind(run.auto.id.to_string()).execute(&mut *tx.c).await?;
            let r = run.act(tx, s).await?;
            sqlx::query("select set_config('app.cause', '', true)").execute(&mut *tx.c).await?;
            Ok(match r { Ok(summary) => did(summary, input(s)), Err(e) => Outcome { detail: input(s), ..failed(e) } })
        }
    }
}
/// The settings a step ran with, kept with its outcome.
fn input(s: &Value) -> Value { json!({"input": s.as_object().into_iter().flatten().filter(|(k, _)| !matches!(k.as_str(), "id" | "type" | "note")).map(|(k, v)| (k.clone(), v.clone())).collect::<Map<_, _>>()}) }

fn branch(run: &Run<'_>, s: &Value, path: &str) -> Result<Outcome> {
    let each = s["subject"] == "each" || s["subject"].is_null() && path.contains('#');
    let mut why = vec![];
    for (i, b) in s["branches"].as_array().into_iter().flatten().enumerate() {
        let f = Filter::parse(&b["conditions"]).map_err(Error::Bad)?;
        if filter_eval::matches(&f, &|k| run.field(k, each), run.today).map_err(Error::Bad)? { return Ok(did(format!("Took {}", b["name"].as_str().filter(|n| !n.is_empty()).map_or(format!("path {}", i + 1), |n| format!("\"{n}\""))), json!({"branch": i, "why": why}))); }
        why.push(json!({"branch": i, "unmet": flow::unmet(&f, &|k| run.field(k, each), run.today)}));
    }
    let other = s["else"].as_array().is_some_and(|e| !e.is_empty());
    Ok(did(if other { "Took \"Otherwise\"" } else { "No path matched" }, json!({"branch": if other { json!("else") } else { Value::Null }, "why": why})))
}

/// `n` units from `from`. Days are calendar days where the organisation is, so nine o'clock stays nine o'clock.
pub async fn after(tx: &mut Tx, from: DateTime<Utc>, n: f64, unit: &str, at: Option<&Value>) -> Result<DateTime<Utc>> {
    let short = |m: f64| TimeDelta::try_seconds((n * m) as i64).and_then(|d| from.checked_add_signed(d)).ok_or_else(|| Error::Bad("That is too far away".into()));
    match unit { "minutes" => return short(60.0), "hours" => return short(3600.0), _ => {} }
    let (tz, _) = platform::local_day(tx).await?;
    let local = from.with_timezone(&tz).naive_local();
    let far = || Error::Bad("That is too far away".into());
    let day = match unit {
        "working_days" => working(tx, local.date(), n as i64).await?,
        "weeks" => local.date().checked_add_days(Days::new((n * 7.0) as u64)).ok_or_else(far)?,
        _ => local.date().checked_add_days(Days::new(n as u64)).ok_or_else(far)?,
    };
    let time = match at { Some(t) if t.is_string() => recur::time_of(&json!({"at": t}), "at", (9, 0)).map_err(Error::Bad)?, _ => local.time() };
    Ok(worker::instant(tz, day.and_time(time)))
}
async fn working(tx: &mut Tx, from: NaiveDate, mut n: i64) -> Result<NaiveDate> {
    let days: Vec<i32> = sqlx::query_scalar("select workdays from orgs where id = cur_org()").fetch_one(&mut *tx.c).await?;
    let off: Vec<NaiveDate> = sqlx::query_scalar("select date from holidays where deleted_at is null and date between $1 and $1 + 400").bind(from).fetch_all(&mut *tx.c).await?;
    let mut d = from;
    // An organisation without working days would wait for ever.
    for _ in 0..4000 { if n <= 0 { break; } d = d.succ_opt().ok_or_else(|| Error::Bad("That is too far away".into()))?; if (days.is_empty() || days.contains(&(d.weekday().number_from_monday() as i32))) && !off.contains(&d) { n -= 1; } }
    Ok(d)
}
pub fn when(d: &Value) -> Option<DateTime<Utc>> { d.as_str().and_then(|s| s.parse().ok()) }

async fn wait(tx: &mut Tx, run: &mut Run<'_>, at: At<'_>) -> Result<Outcome> {
    let (s, now) = (at.step, Utc::now());
    let mode = s["mode"].as_str().unwrap_or("time");
    let deadline = match when(&at.before["deadline"]) { Some(d) => Some(d), None => match s["timeout_amount"].as_f64().filter(|_| mode != "time") { Some(n) => Some(after(tx, at.started, n, s["timeout_unit"].as_str().unwrap_or("days"), None).await?), None => None } };
    let late = |d: &DateTime<Utc>| *d <= now;
    let out = json!({"deadline": deadline});
    // The rehearsal says what it would wait for and goes on as if it had come.
    let rehearse = |what: String, until: Option<DateTime<Utc>>| did(what, if at.assume.is_some_and(|a| *a == "timeout") { json!({"timed_out": true, "until": until}) } else { json!({"until": until}) });
    let gave_up = || did("Nothing happened in time", json!({"timed_out": true, "deadline": deadline}));
    if mode == "time" {
        let until = match when(&at.before["until"]) { Some(u) => u, None => after(tx, at.started, s["amount"].as_f64().unwrap_or(1.0), s["unit"].as_str().unwrap_or("days"), s.get("at")).await? };
        if at.assume.is_some() { return Ok(rehearse("Would wait here".into(), Some(until))); }
        return Ok(if late(&until) { did("Waited", json!({"until": until})) } else { waits("Waiting", json!({"until": until}), Some(until), None) });
    }
    let hour = now + TimeDelta::hours(1);
    let next = |t: DateTime<Utc>| Some(deadline.map_or(t, |d| d.min(t)));
    match mode {
        "date" => {
            let key = s["field"].as_str().unwrap_or("");
            let v = run.field(key, false);
            let day: Option<NaiveDate> = v["end"].as_str().or(v["date"].as_str()).or(v.as_str()).and_then(|d| d.get(..10)?.parse().ok());
            let (tz, _) = platform::local_day(tx).await?;
            let time = recur::time_of(s, "at", (9, 0)).map_err(Error::Bad)?;
            let until = day.and_then(|d| d.checked_add_signed(TimeDelta::try_days(s["offset_days"].as_f64().unwrap_or(0.0) as i64)?)).map(|d| worker::instant(tz, d.and_time(time)));
            if at.assume.is_some() { return Ok(rehearse(if until.is_some() { "Would wait for the date" } else { "There is no date yet; would wait for one" }.into(), until)); }
            if until.as_ref().is_some_and(late) { return Ok(did("The date has come", json!({"until": until}))); }
            if deadline.as_ref().is_some_and(late) { return Ok(gave_up()); }
            // The date can move while this waits, so every change to the record is a reason to look again.
            Ok(waits(if until.is_some() { "Waiting for the date" } else { "Waiting for a date to be set" }, json!({"until": until, "deadline": deadline}), next(until.unwrap_or(hour)), Some(json!({}))))
        }
        "condition" => {
            let f = Filter::parse(&s["conditions"]).map_err(Error::Bad)?;
            if filter_eval::matches(&f, &|k| run.field(k, false), run.today).map_err(Error::Bad)? { return Ok(did("The conditions hold", json!({}))); }
            let unmet = flow::unmet(&f, &|k| run.field(k, false), run.today);
            if at.assume.is_some() { let mut o = rehearse("Would wait until the conditions hold".into(), None); o.detail["unmet"] = json!(unmet); return Ok(o); }
            if deadline.as_ref().is_some_and(late) { return Ok(gave_up()); }
            let mut d = out; d["unmet"] = json!(unmet);
            Ok(waits("Waiting until the conditions hold", d, next(hour), Some(json!({}))))
        }
        _ => {
            if at.assume.is_some() { return Ok(rehearse("Would wait for this to happen".into(), None)); }
            if at.signal.is_object() { return Ok(did("It happened", json!({"event_id": at.signal["event_id"]}))); }
            if deadline.as_ref().is_some_and(late) { return Ok(gave_up()); }
            Ok(waits("Waiting for this to happen", out, deadline, Some(json!({"on": s["on"]}))))
        }
    }
}

/// Decides once what to repeat for. Later changes don't add or drop anything, so a repeat always ends.
async fn repeat(tx: &mut Tx, run: &Run<'_>, s: &Value) -> Result<Outcome> {
    let limit = (s["limit"].as_f64().unwrap_or(50.0) as usize).clamp(1, 200);
    let f = Filter::parse(&s["conditions"]).map_err(Error::Bad)?;
    let over = s["over"].as_str().unwrap_or("");
    if over == "records" {
        let Some(r) = s["resource"].as_str().and_then(registry::get) else { return Ok(failed("There is no such type of record")) };
        let mut parts = vec![]; if s["conditions"].as_object().is_some_and(|m| !m.is_empty()) { parts.push(s["conditions"].clone()); }
        if let Some(k) = s["field"].as_str() { let Some(id) = uuid(&run.record["id"]) else { return Ok(failed("There is no record to find these by")) }; parts.push(json!({"field": k, "op": "eq", "value": id})); }
        let q = crud::ListQ { filter: Some(if parts.is_empty() { json!({}) } else { json!({"and": parts}) }.to_string()), limit: Some(limit as i64), ..Default::default() };
        let author = crate::agents::behind(tx, run.auto.run_as, run.auto.agent_id).await?;
        let Some(author) = author else { return Ok(failed("Whoever published this workflow has left. Publish it again to take it over.")) };
        let me = platform::become_who(tx, author).await?;
        let found = crud::list(tx, r, &q).await;
        platform::become_who(tx, me).await?;
        let found = match found { Ok(v) => v, Err(e) if e.parts().0.is_client_error() => return Ok(failed(e.parts().2)), Err(e) => return Err(e) };
        let ids: Vec<Value> = found["data"].as_array().into_iter().flatten().map(|x| x["id"].clone()).collect();
        return Ok(did(counted(ids.len(), found["total"].as_u64().unwrap_or(0) as usize, "record"), json!({"ids": ids, "of": r.key, "total": found["total"]})));
    }
    let ids: Vec<Uuid> = match over {
        "subitems" => sqlx::query_scalar("select id from items where parent_id::text = $1 and deleted_at is null and archived_at is null order by position, id").bind(run.item["id"].as_str()).fetch_all(&mut *tx.c).await?,
        "linked" => run.item["cells"][s["column"].as_str().unwrap_or("")].as_array().into_iter().flatten().filter_map(|x| uuid(x).or_else(|| uuid(&x["id"]))).collect(),
        _ => sqlx::query_scalar("select id from items where board_id = $1 and parent_id is null and deleted_at is null and archived_at is null order by position, id").bind(uuid(&s["board_id"]).or(run.auto.board_id)).fetch_all(&mut *tx.c).await?,
    };
    let (mut keep, mut total) = (vec![], 0);
    for id in ids {
        let item = match items::fetch(tx, id).await { Ok(v) => v, Err(Error::NotFound(_)) => continue, Err(e) => return Err(e) };
        if !filter_eval::matches(&f, &|k| filter_eval::item_field(&item, k), run.today).map_err(Error::Bad)? { continue; }
        total += 1;
        if keep.len() < limit { keep.push(json!(id)); }
    }
    Ok(did(counted(keep.len(), total, "item"), json!({"ids": keep, "total": total})))
}
fn counted(n: usize, total: usize, what: &str) -> String { let s = if total == 1 { "" } else { "s" }; if n < total { format!("The first {n} of {total} {what}s") } else { format!("{n} {what}{s}") } }

/// Goes through a definition for real and leaves the caller to roll it back, so a rehearsal can't drift from what
/// will happen. Nobody is asked or waited for: `assume` says how each approval ("approved", "declined") and wait
/// ("timeout") turns out.
pub async fn rehearse(tx: &mut Tx, run: &mut Run<'_>, def: &Flow, assume: &Value) -> Result<(String, Option<String>, Vec<Value>)> {
    run.dry = true;
    let (mut done, mut out): (HashMap<String, Done>, Vec<Value>) = (HashMap::new(), vec![]);
    loop {
        let (path, step, each) = match flow::next(&def.flow, "", None, &done) { Next::End => return Ok(("ok".into(), None, out)), Next::Stopped => return Ok(("stopped".into(), None, out)), Next::Step { path, step, each } => (path, step, each) };
        if done.len() >= 300 { return Ok(("ok".into(), Some("Only the first 300 steps are shown".into()), out)); }
        let default = Value::String(String::new());
        let at = At { run_id: None, path: &path, step, before: &Value::Null, signal: &Value::Null, assume: Some(step["id"].as_str().and_then(|i| assume.get(i)).unwrap_or(&default)), started: Utc::now() };
        let o = match place(tx, run, &done, each).await? { Some(gone) => Outcome { status: "skipped", ..did(gone, json!({})) }, None => perform(tx, run, at).await? };
        out.push(json!({"path": path, "step_id": step["id"], "type": step["type"], "status": o.status, "summary": o.summary, "detail": o.detail}));
        if o.status == "failed" { return Ok(("failed".into(), Some(o.summary), out)); }
        done.insert(path, Done { ok: true, detail: o.detail });
    }
}
