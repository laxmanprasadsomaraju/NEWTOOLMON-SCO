//! A workflow asks people for a yes or no, reminds them, and moves on to someone else when they don't answer.
use super::{actions, engine::Run, workflow::{self, Outcome, did, failed, waits}};
use crate::{ctx::{App, Ctx, Tx}, error::{Error, Result, field, not_found}, events::{self, Ev}, platform::{self, notify::{self, How, Notice}}};
use axum::{Json, Router, extract::{Path, Query}, routing::{get, post}};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/workflow-approvals", get(list)).route("/workflow-approvals/{id}", get(one)).route("/workflow-approvals/{id}/decide", post(decide)) }

fn name_list(names: &[String]) -> String { match names { [] => "nobody".into(), [a] => a.clone(), [rest @ .., last] => format!("{} and {last}", rest.join(", ")) } }
async fn names(tx: &mut Tx, ids: &[Uuid]) -> Result<Vec<String>> { Ok(sqlx::query_scalar("select name from users where id = any($1) order by name").bind(ids).fetch_all(&mut *tx.c).await?) }
async fn tell(tx: &mut Tx, id: Uuid, automation: Uuid, to: &[Uuid], title: &str, body: Option<&str>) -> Result<()> {
    notify::send(tx, to, Notice { kind: "approval", title, body, object_type: "workflow_approval", object_id: id }, How { at: Some(&path(id)), source: Some(("automation", automation)), ..Default::default() }).await?;
    Ok(())
}
pub fn path(id: Uuid) -> String { format!("/inbox?tab=approvals&approval={id}") }

#[derive(sqlx::FromRow)] struct Row { id: Uuid, title: String, message: Option<String>, status: String, due_at: Option<DateTime<Utc>>, remind_at: Option<DateTime<Utc>>, escalated_at: Option<DateTime<Utc>>, note: Option<String> }

/// The step itself: asks the first time it is reached, and each time the run wakes sees whether that led anywhere.
pub async fn ask(tx: &mut Tx, run: &mut Run<'_>, run_id: Option<i64>, path: &str, s: &Value, before: &Value, assume: Option<&Value>) -> Result<Outcome> {
    let now = Utc::now();
    let span = |k: &str| (s[format!("{k}_amount")].as_f64().filter(|n| *n > 0.0), s[format!("{k}_unit")].as_str().unwrap_or("days").to_string());
    let Some(id) = before["approval_id"].as_str().and_then(|i| i.parse::<Uuid>().ok()) else {
        let mut who = actions::recipients(tx, run, &s["approvers"]).await?;
        if s["not_starter"] == true { who.retain(|u| Some(*u) != run.actor); }
        if who.is_empty() { return Ok(failed("There is nobody who can approve this")); }
        let asked = name_list(&names(tx, &who).await?);
        let (title, message) = (run.text(tx, s["title"].as_str().unwrap_or("")).await?, run.text(tx, s["message"].as_str().unwrap_or("")).await?);
        if let Some(a) = assume {
            let d = if a == "declined" { "declined" } else { "approved" };
            run.approval = json!({"decision": d, "by": asked, "note": null});
            return Ok(did(format!("Would ask {asked}: {title}"), json!({"decision": d, "assumed": true})));
        }
        let Some(run_id) = run_id else { return Ok(failed("There is no run to ask for")) };
        let mut at = vec![None, None];
        for (i, k) in ["due", "remind"].into_iter().enumerate() { if let (Some(n), unit) = span(k) { at[i] = Some(workflow::after(tx, now, n, &unit, None).await?); } }
        let (object, object_id) = actions::subject(run).unzip();
        let message = Some(message).filter(|m| !m.trim().is_empty());
        let id: Uuid = sqlx::query_scalar("insert into workflow_approvals (run_id, step_path, automation_id, title, message, object_type, object_id, rule, due_at, remind_at, created_by) values ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11) returning id")
            .bind(run_id).bind(path).bind(run.auto.id).bind(&title).bind(&message).bind(object).bind(object_id).bind(if s["rule"] == "all" { "all" } else { "any" }).bind(at[0]).bind(at[1]).bind(run.actor).fetch_one(&mut *tx.c).await?;
        sqlx::query("insert into workflow_approvers (approval_id, user_id) select $1, unnest($2::uuid[])").bind(id).bind(&who).execute(&mut *tx.c).await?;
        tell(tx, id, run.auto.id, &who, &title, message.as_deref()).await?;
        return Ok(waits(format!("Waiting for {asked}"), json!({"approval_id": id, "due_at": at[0]}), at.into_iter().flatten().min(), None));
    };
    let a: Row = sqlx::query_as("select id, title, message, status, due_at, remind_at, escalated_at, note from workflow_approvals where id = $1 for update").bind(id).fetch_one(&mut *tx.c).await?;
    if a.status != "pending" { return Ok(answered(tx, run, &a, None).await?); }
    let open: Vec<Uuid> = sqlx::query_scalar("select p.user_id from workflow_approvers p join memberships m on m.user_id = p.user_id and m.org_id = cur_org() and m.active where p.approval_id = $1 and p.decision is null").bind(id).fetch_all(&mut *tx.c).await?;
    let detail = json!({"approval_id": id, "due_at": a.due_at});
    if a.due_at.is_some_and(|d| d <= now) || open.is_empty() {
        let mut more = if a.escalated_at.is_none() && s["escalate_to"].is_array() { actions::recipients(tx, run, &s["escalate_to"]).await? } else { vec![] };
        if s["not_starter"] == true { more.retain(|u| Some(*u) != run.actor); }
        let new: Vec<Uuid> = more.into_iter().filter(|u| !open.contains(u)).collect();
        if !new.is_empty() {
            // The next ones decide on their own: whoever was asked first had their time.
            let due = match span("due") { (Some(n), unit) => Some(workflow::after(tx, now, n, &unit, None).await?), _ => None };
            sqlx::query("update workflow_approvals set escalated_at = now(), rule = 'any', due_at = $2, remind_at = null where id = $1").bind(id).bind(due).execute(&mut *tx.c).await?;
            sqlx::query("insert into workflow_approvers (approval_id, user_id, escalated) select $1, unnest($2::uuid[]), true on conflict do nothing").bind(id).bind(&new).execute(&mut *tx.c).await?;
            tell(tx, id, run.auto.id, &new, &format!("Nobody has answered yet: {}", a.title), a.message.as_deref()).await?;
            return Ok(waits(format!("Nobody answered in time. Now also waiting for {}", name_list(&names(tx, &new).await?)), json!({"approval_id": id, "due_at": due, "escalated": true}), due, None));
        }
        if open.is_empty() { return Ok(failed("Everyone who could approve this has left")); }
        let d = match s["on_due"].as_str() { Some("approve") => "approved", Some("wait") => {
            sqlx::query("update workflow_approvals set due_at = null where id = $1").bind(id).execute(&mut *tx.c).await?;
            return Ok(waits(format!("Overdue; still waiting for {}", name_list(&names(tx, &open).await?)), detail, None, None));
        } _ => "declined" };
        sqlx::query("update workflow_approvals set status = $2, decided_at = now(), note = 'Nobody answered in time' where id = $1").bind(id).bind(d).execute(&mut *tx.c).await?;
        return Ok(answered(tx, run, &Row { status: d.into(), note: Some("Nobody answered in time".into()), ..a }, Some("Nobody answered in time")).await?);
    }
    if a.remind_at.is_some_and(|r| r <= now) {
        sqlx::query("update workflow_approvals set remind_at = null where id = $1").bind(id).execute(&mut *tx.c).await?;
        tell(tx, id, run.auto.id, &open, &format!("Reminder: {}", a.title), a.message.as_deref()).await?;
        return Ok(waits(format!("Reminded {}", name_list(&names(tx, &open).await?)), detail, a.due_at, None));
    }
    Ok(waits(format!("Waiting for {}", name_list(&names(tx, &open).await?)), detail, [a.due_at, a.remind_at].into_iter().flatten().min(), None))
}
async fn answered(tx: &mut Tx, run: &mut Run<'_>, a: &Row, how: Option<&str>) -> Result<Outcome> {
    let by: Vec<String> = sqlx::query_scalar("select u.name from workflow_approvers p join users u on u.id = p.user_id where p.approval_id = $1 and p.decision = $2 order by p.decided_at").bind(a.id).bind(&a.status).fetch_all(&mut *tx.c).await?;
    run.approval = json!({"decision": a.status, "by": if by.is_empty() { String::new() } else { name_list(&by) }, "note": a.note});
    let word = if a.status == "approved" { "Approved" } else { "Declined" };
    Ok(did(match how { Some(h) => format!("{word}: {}", h.to_lowercase()), None => format!("{word} by {}{}", name_list(&by), a.note.as_ref().map(|n| format!(": {n}")).unwrap_or_default()) }, json!({"approval_id": a.id, "decision": a.status, "note": a.note})))
}

// ── the people asked ──
/// The question and who answers it. What it is about is linked only for those who may open it.
const SHOW: &str = "to_jsonb(a) - 'org_id' - 'custom' - 'deleted_at' - 'updated_at' - 'step_path' || jsonb_build_object('workflow', w.name, 'asked_by', (select name from users where id = a.created_by), 'mine', exists(select 1 from workflow_approvers x where x.approval_id = a.id and x.user_id = cur_user() and x.decision is null) and a.status = 'pending',
    'approvers', (select jsonb_agg(jsonb_build_object('user_id', p.user_id, 'name', u.name, 'color', u.color, 'avatar_url', u.avatar_url, 'decision', p.decision, 'note', p.note, 'decided_at', p.decided_at, 'escalated', p.escalated) order by p.escalated, u.name) from workflow_approvers p join users u on u.id = p.user_id where p.approval_id = a.id))";
async fn linked(tx: &mut Tx, v: &mut Value) -> Result<()> {
    let (Some(kind), Some(id)) = (v["object_type"].as_str().map(str::to_string), v["object_id"].as_str().and_then(|s| s.parse::<Uuid>().ok())) else { return Ok(()) };
    if platform::visible(tx, &kind, id).await? { let b = platform::board_of(tx, &kind, id).await?; v["object_url"] = platform::path_of(&kind, id, b).into(); v["object_title"] = platform::title_of(tx, &kind, id).await?.into(); }
    else { v["object_type"] = Value::Null; v["object_id"] = Value::Null; }
    Ok(())
}
#[derive(Deserialize)] struct Q { status: Option<String> }
/// Mine to decide, or with `status=decided` what I decided before.
async fn list(ctx: Ctx, Query(q): Query<Q>) -> Result<Json<Value>> {
    let open = match q.status.as_deref() { None | Some("pending") => true, Some("decided") => false, _ => return field("status", "Use pending or decided") };
    let mut tx = ctx.tx().await?;
    let mut rows: Vec<Value> = sqlx::query_scalar(&format!("select {SHOW} from workflow_approvals a join automations w on w.id = a.automation_id where exists (select 1 from workflow_approvers p where p.approval_id = a.id and p.user_id = cur_user() and (p.decision is null) = $1) and ($1 and a.status = 'pending' or not $1) order by a.due_at nulls last, a.created_at desc limit 200")).bind(open).fetch_all(&mut *tx.c).await?;
    for r in &mut rows { linked(&mut tx, r).await?; }
    Ok(Json(json!({"total": rows.len(), "data": rows})))
}
async fn show(tx: &mut Tx, id: Uuid) -> Result<Value> {
    platform::need_visible(tx, "workflow_approval", id).await.map_err(|_| not_found("Approval"))?;
    let mut v: Value = sqlx::query_scalar(&format!("select {SHOW} from workflow_approvals a join automations w on w.id = a.automation_id where a.id = $1")).bind(id).fetch_one(&mut *tx.c).await?;
    linked(tx, &mut v).await?;
    Ok(v)
}
async fn one(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; Ok(Json(show(&mut tx, id).await?)) }

#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Decide { decision: String, #[serde(default)] note: Option<String> }
async fn decide(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Decide>) -> Result<Json<Value>> {
    if !matches!(b.decision.as_str(), "approved" | "declined") { return field("decision", "Use approved or declined"); }
    let note = b.note.as_deref().map(str::trim).filter(|n| !n.is_empty());
    if note.is_some_and(|n| n.len() > 2000) { return field("note", "Keep the note under 2000 characters"); }
    let mut tx = ctx.tx().await?;
    // Two answers at the same moment take turns, so the rule is applied to both.
    let row: Option<(i64, Uuid, String, String, String)> = sqlx::query_as("select run_id, automation_id, title, rule, status from workflow_approvals where id = $1 for update").bind(id).fetch_optional(&mut *tx.c).await?;
    let (run, auto, title, rule, status) = row.ok_or_else(|| not_found("Approval"))?;
    let asked: Option<Option<String>> = sqlx::query_scalar("select decision from workflow_approvers where approval_id = $1 and user_id = cur_user()").bind(id).fetch_optional(&mut *tx.c).await?;
    let Some(mine) = asked else { return Err(not_found("Approval")) };
    if status != "pending" { return Err(Error::Conflict(match status.as_str() { "cancelled" => "This is no longer needed".into(), s => format!("This was already {s}") })); }
    if mine.is_some() { return Err(Error::Conflict("You have already answered".into())); }
    sqlx::query("update workflow_approvers set decision = $2, note = $3, decided_at = now() where approval_id = $1 and user_id = cur_user()").bind(id).bind(&b.decision).bind(note).execute(&mut *tx.c).await?;
    // People who have left can't hold everyone else up.
    let left: i64 = sqlx::query_scalar("select count(*) from workflow_approvers p join memberships m on m.user_id = p.user_id and m.org_id = cur_org() and m.active where p.approval_id = $1 and p.decision is null").bind(id).fetch_one(&mut *tx.c).await?;
    if rule == "any" || b.decision == "declined" || left == 0 {
        sqlx::query("update workflow_approvals set status = $2, decided_at = now(), note = $3 where id = $1").bind(id).bind(&b.decision).bind(note).execute(&mut *tx.c).await?;
        sqlx::query("update automation_runs set wake_at = now(), lease_until = null where id = $1 and status = 'waiting'").bind(run).execute(&mut *tx.c).await?;
    }
    events::emit(&mut tx, Ev { verb: &b.decision, object_type: "workflow_approval", object_id: id, board_id: None, title: Some(&title), data: json!({"note": note, "automation_id": auto}) }).await?;
    // Answered: the request leaves the inbox of whoever dealt with it.
    sqlx::query("update notifications set read_at = coalesce(read_at, now()) where user_id = cur_user() and object_type = 'workflow_approval' and object_id = $1").bind(id).execute(&mut *tx.c).await?;
    let v = show(&mut tx, id).await?;
    tx.commit().await?;
    Ok(Json(v))
}
