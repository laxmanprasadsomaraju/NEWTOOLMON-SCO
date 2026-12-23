//! Starting a project from an accepted quote.
use super::{actions::Maybe, convert::id_of, documents::load, lines::{self, Line}, util::*};
use crate::{ctx::{App, Ctx, Tx}, crud, error::{Error, Result, field}};
use axum::{Json, Router, extract::Path, routing::post};
use chrono::Days;
use keystead_core::caps::{Access, Module};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/documents/{id}/create-project", post(create_h)) }

#[derive(Default, Deserialize)] #[serde(default)] struct Create { template_id: Option<Uuid>, with_tasks: bool }
struct Phase { id: Uuid, name: String, tasks: Vec<Task> }
struct Task { name: String, hours: Decimal }

async fn create_h(ctx: Ctx, Path(doc): Path<Uuid>, Maybe(b): Maybe<Create>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Finance, Access::Write)?;
    let d = load(&mut tx, doc).await?;
    if !matches!(d.kind.as_str(), "quote" | "order" | "contract") { return Err(Error::Conflict("Projects start from a quote, order or contract".into())); }
    if !matches!(d.status.as_str(), "approved" | "sent" | "viewed" | "accepted" | "closed") { return Err(Error::Conflict(format!("{} is {}", d.name(), d.status.replace('_', " ")))); }
    if d.project_id.is_some() { return Err(Error::Conflict("It already belongs to a project".into())); }
    let template: Value = match b.template_id { Some(t) => sqlx::query_scalar("select content from templates where id = $1 and kind = 'project' and deleted_at is null").bind(t).fetch_optional(&mut *tx.c).await?.ok_or_else(|| Error::Field { field: "template_id".into(), message: "Choose a project template".into() })?, None => json!({}) };
    let today = org(&mut tx).await?.today;
    let name = d.title.clone().filter(|t| !t.trim().is_empty()).unwrap_or_else(|| d.name());
    let project = crud::insert(&mut tx, crud::resource("projects")?, json!({"name": name, "company_id": d.company_id, "contact_id": d.contact_id, "deal_id": d.deal_id, "currency": d.currency, "manager_id": ctx.user, "start_date": today, "billing": "fixed", "budget_amount": d.subtotal.to_string(), "budget_hours": d.hours_total.to_string()})).await?;
    let pid = id_of(&project)?;

    let ls: Vec<Line> = lines::of(&mut tx, doc).await?.into_iter().filter(Line::counts).collect();
    let mut sections: Vec<(String, Vec<&Line>)> = vec![];
    for l in &ls {
        let s = l.section.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or("General").to_string();
        match sections.iter_mut().find(|x| x.0 == s) { Some(x) => x.1.push(l), None => sections.push((s, vec![l])) }
    }
    let mut phases: Vec<Phase> = vec![];
    if ls.iter().any(|l| l.section.as_deref().is_some_and(|s| !s.trim().is_empty())) {
        for (i, (s, ls)) in sections.iter().enumerate() {
            let (hours, amount): (Decimal, Decimal) = ls.iter().fold(Default::default(), |a, l| (a.0 + l.hours, a.1 + l.net(&d)));
            let p = crud::insert(&mut tx, crud::resource("project_phases")?, json!({"project_id": pid, "name": s, "position": i + 1, "budget_hours": hours.to_string(), "budget_amount": amount.to_string()})).await?;
            let p = id_of(&p)?;
            sqlx::query("update document_lines set phase_id = $2 where id = any($1)").bind(ls.iter().map(|l| l.id).collect::<Vec<_>>()).bind(p).execute(&mut *tx.c).await?;
            phases.push(Phase { id: p, name: s.clone(), tasks: ls.iter().map(|l| Task { name: l.name.clone(), hours: l.hours }).collect() });
        }
    }
    // Template: {"phases":[{"name","offset_days"?,"duration_days"?,"budget_hours"?,"milestone"?,"tasks":[{"name","hours"?}]}]}. Same-named phases merge.
    for t in template["phases"].as_array().into_iter().flatten() {
        let Some(name) = t["name"].as_str().map(str::trim).filter(|n| !n.is_empty()) else { return field("template_id", "The template has a phase without a name") };
        let start = today.checked_add_days(Days::new(t["offset_days"].as_u64().unwrap_or(0).min(36_500)));
        let end = t["duration_days"].as_u64().and_then(|n| start?.checked_add_days(Days::new(n.min(36_500).saturating_sub(1))));
        let tasks: Vec<Task> = t["tasks"].as_array().into_iter().flatten().filter_map(|t| Some(Task { name: t["name"].as_str()?.to_string(), hours: dec(&t["hours"]).unwrap_or_default() })).collect();
        match phases.iter_mut().find(|p| p.name.eq_ignore_ascii_case(name)) {
            Some(p) => { let id = p.id; p.tasks.extend(tasks); crud::update(&mut tx, crud::resource("project_phases")?, id, json!({"start_date": start, "due_date": end})).await?; }
            None => {
                let p = crud::insert(&mut tx, crud::resource("project_phases")?, json!({"project_id": pid, "name": name, "position": phases.len() + 1, "start_date": start, "due_date": end, "budget_hours": dec(&t["budget_hours"]).map(|d| d.to_string()), "is_milestone": t["milestone"].as_bool()})).await?;
                phases.push(Phase { id: id_of(&p)?, name: name.into(), tasks });
            }
        }
    }
    if b.with_tasks {
        tx.who.need(Module::Work, Access::Write)?;
        if phases.is_empty() { phases.push(Phase { id: pid, name: "Tasks".into(), tasks: ls.iter().map(|l| Task { name: l.name.clone(), hours: l.hours }).collect() }); }
        let board = project_board(&mut tx, &name, &phases).await?;
        system_update(&mut tx, "projects", pid, json!({"board_id": board})).await?;
    }
    system_update(&mut tx, "documents", doc, json!({"project_id": pid})).await?;
    let v = crud::fetch(&mut tx, crud::resource("projects")?, pid).await?;
    tx.commit().await?; Ok(Json(v))
}

/// A board with one group per phase and one item per task. The only place outside the boards module that writes boards.
async fn project_board(tx: &mut Tx, name: &str, phases: &[Phase]) -> Result<Uuid> {
    let workspace: Option<Uuid> = sqlx::query_scalar("select w.id from workspaces w where w.deleted_at is null and (w.visibility = 'open' or w.created_by = cur_user() or exists (select 1 from workspace_members m where m.workspace_id = w.id and m.user_id = cur_user())) order by w.position, w.created_at limit 1").fetch_optional(&mut *tx.c).await?;
    let Some(workspace) = workspace else { return Err(Error::Conflict("Create a workspace first".into())) };
    let board: Uuid = sqlx::query_scalar("insert into boards (name, workspace_id, item_name) values ($1, $2, 'Task') returning id").bind(name).bind(workspace).fetch_one(&mut *tx.c).await?;
    let status = json!({"options": [{"id": "todo", "label": "To do", "color": "#8b8d98", "position": 0}, {"id": "doing", "label": "In progress", "color": "#f5a524", "position": 1}, {"id": "stuck", "label": "Stuck", "color": "#e5484d", "position": 2}, {"id": "done", "label": "Done", "color": "#30a46c", "done": true, "position": 3}]});
    for (i, (key, label, ty, settings)) in [("status", "Status", "status", status), ("people", "People", "people", json!({})), ("timeline", "Timeline", "timeline", json!({})), ("estimate", "Estimate", "number", json!({"unit": "h", "unit_position": "right", "decimals": 2, "footer": "sum"})), ("time", "Time tracked", "time_tracking", json!({}))].into_iter().enumerate() {
        sqlx::query("insert into columns (board_id, key, name, type, settings, position) values ($1,$2,$3,$4,$5,$6)").bind(board).bind(key).bind(label).bind(ty).bind(settings).bind(i as f64).execute(&mut *tx.c).await?;
    }
    sqlx::query("insert into views (board_id, name, type, is_default, position) values ($1, 'Table', 'table', true, 0), ($1, 'Board', 'kanban', false, 1)").bind(board).execute(&mut *tx.c).await?;
    let mut seq = 0i64;
    for (g, p) in phases.iter().enumerate() {
        let group: Uuid = sqlx::query_scalar("insert into groups (board_id, name, position) values ($1,$2,$3) returning id").bind(board).bind(&p.name).bind(g as f64).fetch_one(&mut *tx.c).await?;
        for t in &p.tasks {
            seq += 1;
            let mut cells = json!({"status": "todo"}); if !t.hours.is_zero() { cells["estimate"] = keystead_core::money::json(t.hours); }
            sqlx::query("insert into items (board_id, group_id, name, seq, position, cells) values ($1,$2,$3,$4,$5,$6)").bind(board).bind(group).bind(&t.name).bind(seq).bind(seq as f64).bind(cells).execute(&mut *tx.c).await?;
        }
    }
    crate::events::emit(tx, crate::events::Ev { verb: "created", object_type: "board", object_id: board, board_id: Some(board), title: Some(name), data: json!({"items": seq}) }).await?;
    Ok(board)
}
