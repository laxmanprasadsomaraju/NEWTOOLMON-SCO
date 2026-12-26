//! Starting a project from an accepted quote.
use super::{actions::Maybe, convert::id_of, documents::load, grid, lines::{self, Line}, util::*};
use crate::{boards, ctx::{App, Ctx, Tx}, crud, error::{Error, Result, field}};
use axum::{Json, Router, extract::Path, routing::post};
use chrono::{Days, NaiveDate};
use keystead_core::caps::{Access, Module};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/documents/{id}/create-project", post(create_h)) }

#[derive(Default, Deserialize)] #[serde(default)] pub struct Create {
    pub template_id: Option<Uuid>, pub with_tasks: bool, /** Books the hours of the grid. */ pub with_bookings: bool, pub start_date: Option<NaiveDate>, pub billing: Billing, /** The agreed total is the most to bill; only when billed by time. */ pub maximum: bool,
}
#[derive(Clone, Copy, Default, PartialEq, Deserialize)] #[serde(rename_all = "snake_case")] pub enum Billing { #[default] Fixed, TimeMaterials }
struct Phase { id: Uuid, name: String, tasks: Vec<Task> }
struct Task { name: String, hours: Decimal }

async fn create_h(ctx: Ctx, Path(doc): Path<Uuid>, Maybe(b): Maybe<Create>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Finance, Access::Write)?;
    let v = create(&mut tx, doc, &b, Some(ctx.user)).await?; tx.commit().await?; Ok(Json(v))
}
/// Also used when a quote is accepted by signing. The caller has checked permission.
pub async fn create(tx: &mut Tx, doc: Uuid, b: &Create, manager: Option<Uuid>) -> Result<Value> {
    let d = load(tx, doc).await?;
    if !matches!(d.kind.as_str(), "quote" | "order" | "contract") { return Err(Error::Conflict("Projects start from a quote, order or contract".into())); }
    if !matches!(d.status.as_str(), "approved" | "sent" | "viewed" | "accepted" | "closed") { return Err(Error::Conflict(format!("{} is {}", d.name(), d.status.replace('_', " ")))); }
    if d.project_id.is_some() { return Err(Error::Conflict("It already belongs to a project".into())); }
    let template: Value = match b.template_id { Some(t) => sqlx::query_scalar("select content from templates where id = $1 and kind = 'project' and deleted_at is null").bind(t).fetch_optional(&mut *tx.c).await?.ok_or_else(|| Error::Field { field: "template_id".into(), message: "Choose a project template".into() })?, None => json!({}) };
    let g = grid::of(tx, doc).await?; if b.with_bookings && g.is_none() { return field("with_bookings", "Only a document worked out in hours says who to book"); }
    let first = g.as_ref().and_then(|g| g.columns.iter().filter_map(|c| c.start_date).min()); let by_time = b.billing == Billing::TimeMaterials;
    if b.maximum && !by_time { return field("maximum", "A maximum is for work billed by time"); }
    let today = match b.start_date.or(first) { Some(d) => d, None => org(tx).await?.today }; let shift = first.map_or(0, |f| (today - f).num_days());
    let last = g.as_ref().and_then(|g| g.columns.iter().filter_map(|c| c.end_date).max()).and_then(|d| d.checked_add_signed(chrono::TimeDelta::days(shift)));
    let name = d.title.clone().filter(|t| !t.trim().is_empty()).unwrap_or_else(|| d.name());
    let project = crud::insert(tx, crud::resource("projects")?, json!({"name": name, "company_id": d.company_id, "contact_id": d.contact_id, "deal_id": d.deal_id, "currency": d.currency, "manager_id": manager, "start_date": today, "due_date": last, "billing": if by_time { "time_materials" } else { "fixed" }, "budget_amount": d.subtotal.to_string(), "budget_hours": d.hours_total.to_string()})).await?;
    let pid = id_of(&project)?; if b.maximum { system_update(tx, "projects", pid, json!({"cap_amount": d.subtotal.to_string()})).await?; }

    let ls: Vec<Line> = lines::of(tx, doc).await?.into_iter().filter(Line::counts).collect();
    let mut sections: Vec<(String, Vec<&Line>)> = vec![];
    for l in &ls {
        let s = l.section.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or("General").to_string();
        match sections.iter_mut().find(|x| x.0 == s) { Some(x) => x.1.push(l), None => sections.push((s, vec![l])) }
    }
    let mut phases: Vec<Phase> = vec![];
    if ls.iter().any(|l| l.section.as_deref().is_some_and(|s| !s.trim().is_empty())) {
        for (i, (s, ls)) in sections.iter().enumerate() {
            let (hours, amount): (Decimal, Decimal) = ls.iter().fold(Default::default(), |a, l| (a.0 + l.hours, a.1 + l.net(&d)));
            let at = g.as_ref().filter(|g| g.unit == grid::Unit::Phase).and_then(|g| g.columns.iter().find(|c| c.name == *s)); let day = |d: Option<NaiveDate>| d.and_then(|d| d.checked_add_signed(chrono::TimeDelta::days(shift)));
            let p = crud::insert(tx, crud::resource("project_phases")?, json!({"project_id": pid, "name": s, "position": i + 1, "start_date": day(at.and_then(|c| c.start_date)), "due_date": day(at.and_then(|c| c.end_date)), "budget_hours": hours.to_string(), "budget_amount": amount.to_string()})).await?;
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
            Some(p) => { let id = p.id; p.tasks.extend(tasks); crud::update(tx, crud::resource("project_phases")?, id, json!({"start_date": start, "due_date": end})).await?; }
            None => {
                let p = crud::insert(tx, crud::resource("project_phases")?, json!({"project_id": pid, "name": name, "position": phases.len() + 1, "start_date": start, "due_date": end, "budget_hours": dec(&t["budget_hours"]).map(|d| d.to_string()), "is_milestone": t["milestone"].as_bool()})).await?;
                phases.push(Phase { id: id_of(&p)?, name: name.into(), tasks });
            }
        }
    }
    if b.with_tasks {
        tx.who.need(Module::Work, Access::Write)?;
        if phases.is_empty() { phases.push(Phase { id: pid, name: "Tasks".into(), tasks: ls.iter().map(|l| Task { name: l.name.clone(), hours: l.hours }).collect() }); }
        let board = project_board(tx, &name, &phases).await?;
        system_update(tx, "projects", pid, json!({"board_id": board})).await?;
    }
    if let Some(g) = &g { grid::join(tx, g, pid, by_time).await?; if b.with_bookings { grid::book(tx, g, pid, shift).await?; } }
    system_update(tx, "documents", doc, json!({"project_id": pid})).await?;
    crud::fetch(tx, crud::resource("projects")?, pid).await
}

/// A board with one group per phase and one item per task.
async fn project_board(tx: &mut Tx, name: &str, phases: &[Phase]) -> Result<Uuid> {
    let workspace: Option<Uuid> = sqlx::query_scalar("select w.id from workspaces w where w.deleted_at is null and (w.visibility = 'open' or w.created_by = cur_user() or exists (select 1 from workspace_members m where m.workspace_id = w.id and m.user_id = cur_user())) order by w.position, w.created_at limit 1").fetch_optional(&mut *tx.c).await?;
    let Some(workspace) = workspace else { return Err(Error::Conflict("Create a workspace first".into())) };
    let board = made(&boards::create_board(tx, json!({"name": name, "workspace_id": workspace, "item_name": "Task", "template": "blank"})).await?)?;
    let status = json!({"options": [{"id": "todo", "label": "To do", "color": "#8b8d98", "position": 0}, {"id": "doing", "label": "In progress", "color": "#f5a524", "position": 1}, {"id": "stuck", "label": "Stuck", "color": "#e5484d", "position": 2}, {"id": "done", "label": "Done", "color": "#30a46c", "done": true, "position": 3}]});
    let mut keys = vec![];
    for (label, ty, settings) in [("Status", "status", status), ("People", "people", json!({})), ("Timeline", "timeline", json!({})), ("Estimate", "number", json!({"unit": "h", "unit_position": "right", "decimals": 2, "footer": "sum"})), ("Time tracked", "time_tracking", json!({}))] {
        keys.push(boards::create_column(tx, board, json!({"name": label, "type": ty, "settings": settings})).await?["key"].as_str().unwrap_or_default().to_string());
    }
    for p in phases {
        let group = made(&boards::create_group(tx, board, json!({"name": p.name})).await?)?;
        for t in &p.tasks {
            let mut cells = serde_json::Map::from_iter([(keys[0].clone(), json!("todo"))]);
            if !t.hours.is_zero() { cells.insert(keys[3].clone(), keystead_core::money::json(t.hours)); }
            boards::items::create(tx, board, json!({"name": t.name, "group_id": group, "cells": cells})).await?;
        }
    }
    Ok(board)
}
fn made(v: &Value) -> Result<Uuid> { v["id"].as_str().and_then(|s| s.parse().ok()).ok_or_else(|| Error::Internal(anyhow::anyhow!("created row has no id"))) }
