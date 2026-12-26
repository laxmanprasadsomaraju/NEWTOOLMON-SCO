//! An agreed price paid in parts: amounts or percentages that can be invoiced once a phase is done, a day has come or somebody says so.
//!
//! Every invoice line remembers its part, so a part is invoiced once and a credit note opens it again. What was billed towards
//! the price without naming a part, a deposit from the quote for example, fills the parts from the first one on.
use super::{caps::may_change, documents::Doc, fixed, util::*};
use crate::{ctx::{App, Ctx, Tx}, crud, error::{Error, Result, bad, field}, events::{self, Ev}};
use axum::{Json, Router, extract::Path, routing::{get, post}};
use chrono::NaiveDate;
use keystead_core::{caps::{Access, Module}, money};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashSet;
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/projects/{id}/billing-plan", get(show_h).put(put_h)).route("/billing-parts/{id}/reached", post(reached_h)) }

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Row { pub id: Uuid, pub name: String, position: f64, amount: Option<Decimal>, percent: Option<Decimal>, pub phase_id: Option<Uuid>, phase: Option<String>, phase_done: bool, due_on: Option<NaiveDate>, reached_on: Option<NaiveDate>, /** On invoices, drafts included. */ net: Decimal, issued: Decimal }
#[derive(Debug, Clone)]
pub struct Step { pub row: Row, /** Not known while a percentage has no price to be a part of. */ pub worth: Option<Decimal>, pub left: Decimal, pub reached: bool }
impl Step { pub fn part(&self, amount: Decimal) -> fixed::Part { fixed::Part { phase_id: self.row.phase_id, part_id: Some(self.row.id), when: Some(self.row.when()), name: self.row.name.clone(), amount } } }
impl Row {
    fn reached(&self, today: NaiveDate) -> bool { self.reached_on.is_some() || self.phase_done || self.due_on.is_some_and(|d| d <= today) }
    fn when(&self) -> String { match (&self.phase, self.due_on) { (Some(p), _) if p == &self.name => "when its phase is completed".into(), (Some(p), _) => format!("when {p} is completed"), (None, Some(d)) => format!("on {d}"), _ => "when somebody marks it as reached".into() } }
}
async fn rows(tx: &mut Tx, project: Uuid) -> Result<Vec<Row>> {
    Ok(sqlx::query_as("select b.id, b.name, b.position, b.amount, b.percent, b.phase_id, h.name as phase, coalesce(h.status = 'completed', false) as phase_done, b.due_on, b.reached_on, coalesce(sum(x.net), 0) as net, coalesce(sum(x.net) filter (where x.issued), 0) as issued
        from billing_parts b left join project_phases h on h.id = b.phase_id and h.deleted_at is null left join project_billed($1) x on x.part_id = b.id where b.project_id = $1 and b.deleted_at is null group by b.id, h.name, h.status order by b.position, b.created_at, b.id").bind(project).fetch_all(&mut *tx.c).await?)
}
/// What each part comes to. Percentages are rounded to cents; when they make up the whole price, the last one takes what rounding left.
fn worth(rows: &[Row], agreed: Option<Decimal>) -> Vec<Option<Decimal>> {
    let mut out: Vec<Option<Decimal>> = rows.iter().map(|r| r.amount.or_else(|| money::pct_of(agreed?, r.percent?))).collect();
    if let Some(a) = agreed && !rows.is_empty() && rows.iter().all(|r| r.percent.is_some()) && rows.iter().filter_map(|r| r.percent).sum::<Decimal>() == Decimal::ONE_HUNDRED {
        let before: Decimal = out[..out.len() - 1].iter().flatten().sum(); if let Some(l) = out.last_mut() { *l = Some(a - before); }
    }
    out
}
/// The plan of a project, if it has one. `invoiced`: everything billed towards the price.
pub async fn steps(tx: &mut Tx, project: Uuid, agreed: Option<Decimal>, invoiced: Decimal, done: bool) -> Result<Vec<Step>> {
    let rows = rows(tx, project).await?; if rows.is_empty() { return Ok(vec![]); } let today = org(tx).await?.today; let worth = worth(&rows, agreed);
    let mut apart = (invoiced - rows.iter().map(|r| r.net).sum::<Decimal>()).max(Decimal::ZERO);
    Ok(rows.into_iter().zip(worth).map(|(row, worth)| {
        let open = worth.map_or(Decimal::ZERO, |w| (w - row.net).min(w).max(Decimal::ZERO)); let taken = open.min(apart); apart -= taken;
        Step { reached: done || row.reached(today), left: open - taken, worth, row }
    }).collect())
}
/// What the parts with a fixed amount come to: the price of a project nobody gave one.
pub async fn sum(tx: &mut Tx, project: Uuid) -> Result<Option<Decimal>> { Ok(sqlx::query_scalar("select case when bool_and(amount is not null) then sum(amount) end from billing_parts where project_id = $1 and deleted_at is null").bind(project).fetch_one(&mut *tx.c).await?) }

/// Before an invoice counts for anyone: no part of it may be billed for more than it is worth.
pub async fn check(tx: &mut Tx, d: &Doc) -> Result<()> {
    let a = aside(tx).await?; let r = everywhere(tx, d).await; let b = back(tx, a).await; let said = r?; b?; let Some((p, said)) = said else { return Ok(()) };
    field("lines", if in_sight(tx, "projects", p).await? { said } else { "This bills more than the plan of a project you can’t see has left".into() })
}
async fn everywhere(tx: &mut Tx, d: &Doc) -> Result<Option<(Uuid, String)>> {
    if !matches!(d.kind.as_str(), "invoice" | "prepayment_invoice") { return Ok(None); }
    let projects: Vec<Uuid> = sqlx::query_scalar("select distinct b.project_id from document_lines l join billing_parts b on b.id = l.billing_part_id where l.document_id = $1 and l.deleted_at is null order by 1").bind(d.id).fetch_all(&mut *tx.c).await?;
    for p in projects {
        sqlx::query("select 1 from projects where id = $1 for no key update").bind(p).execute(&mut *tx.c).await?;
        let f = fixed::of(tx, p).await?; let rows = rows(tx, p).await?; let worth = worth(&rows, f.agreed);
        let mine: Vec<(Option<Uuid>, Decimal, Decimal)> = sqlx::query_as("select part_id, coalesce(sum(net) filter (where document_id = $2), 0), coalesce(sum(net) filter (where issued and document_id <> $2), 0) from project_billed($1) where part_id is not null group by 1").bind(p).bind(d.id).fetch_all(&mut *tx.c).await?;
        for (r, w) in rows.iter().zip(worth) {
            let Some((_, here, before)) = mine.iter().find(|m| m.0 == Some(r.id)) else { continue }; let Some(w) = w else { continue };
            if *here > Decimal::ZERO && *here + *before > w { return Ok(Some((p, if *before > Decimal::ZERO { format!("{} was invoiced already: {before} of {w}. Take it off this invoice.", r.name) } else { format!("{} comes to {w} in the billing plan, and this bills {here}. Change the line or the plan.", r.name) }))); }
        }
    }
    Ok(None)
}

async fn project(tx: &mut Tx, id: Uuid) -> Result<Value> { crud::fetch(tx, crud::resource("projects")?, id).await }
fn when(b: &Body, old: Option<&Value>) -> Result<()> {
    if after(b, old, "amount").is_null() == after(b, old, "percent").is_null() { return field("amount", "Give each part either an amount or a percentage"); }
    if !after(b, old, "phase_id").is_null() && !after(b, old, "due_on").is_null() { return field("due_on", "A part waits for a phase or for a day, not both"); }
    for k in ["amount", "percent"] { if after(b, old, k).as_str().map(|_| ()).is_some() || !after(b, old, k).is_null() { let d = dec(after(b, old, k)); if d.is_none_or(|d| d <= Decimal::ZERO || k == "percent" && d > Decimal::ONE_HUNDRED) { return field(k, if k == "percent" { "Enter a percentage above 0 and up to 100" } else { "Enter an amount above zero" }); } } }
    if text(b, "name").is_some_and(|n| n.trim().is_empty()) { return field("name", "Give this part a name"); }
    Ok(())
}
async fn belongs(tx: &mut Tx, project: Uuid, b: &Body) -> Result<()> {
    let Some(h) = b.get("phase_id").and_then(id) else { return Ok(()) }; let ok: bool = sqlx::query_scalar("select exists (select 1 from project_phases where id = $1 and project_id = $2 and deleted_at is null)").bind(h).bind(project).fetch_one(&mut *tx.c).await?;
    if ok { Ok(()) } else { field("phase_id", "Choose a phase of this project") }
}
pub async fn before_write(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    may_change(tx)?; if old.is_some() && changes(b, old, "project_id") { return field("project_id", "A part can't move to another project"); }
    let Some(p) = id(after(b, old, "project_id")) else { return Ok(()) }; let billing: Option<String> = sqlx::query_scalar("select billing from projects where id = $1 for no key update").bind(p).fetch_optional(&mut *tx.c).await?;
    if billing.as_deref() != Some("fixed") { return field("project_id", "A billing plan is for projects with a fixed price"); }
    when(b, old)?; belongs(tx, p, b).await
}
/// Whole and consistent: not more than was agreed, and no part below what stands on its invoices.
pub async fn sound(tx: &mut Tx, project: Uuid) -> Result<()> {
    let f = fixed::of(tx, project).await?; let rows = rows(tx, project).await?; let worth = worth(&rows, f.agreed);
    if rows.iter().filter_map(|r| r.percent).sum::<Decimal>() > Decimal::ONE_HUNDRED { return field("parts", "The percentages come to more than 100"); }
    let all: Decimal = worth.iter().flatten().sum(); if let Some(a) = f.agreed && all > a { return field("parts", format!("The parts come to {all}, which is {} more than was agreed", all - a)); }
    if let Some((r, w)) = rows.iter().zip(&worth).find_map(|(r, w)| w.filter(|w| r.net > *w).map(|w| (r, w))) { return field("parts", format!("{} has {} on invoices already, so it can't be {w}", r.name, r.net)); }
    Ok(())
}
pub async fn before_delete(tx: &mut Tx, part: Uuid, project: Uuid) -> Result<()> {
    may_change(tx)?; let billed: Decimal = sqlx::query_scalar("select coalesce(sum(net), 0) from project_billed($1) where part_id = $2").bind(project).bind(part).fetch_one(&mut *tx.c).await?;
    if billed.is_zero() || tx.who.source == "rollback" { Ok(()) } else { Err(Error::Conflict("This part is on an invoice. Void or credit it first.".into())) }
}

async fn show_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; Ok(Json(show(&mut tx, id).await?)) }
/// People without rights to money see what has to happen and what was reached, without any figures.
async fn show(tx: &mut Tx, pid: Uuid) -> Result<Value> {
    let p = project(tx, pid).await?; let money = tx.who.manages() || tx.who.can(Module::Finance, Access::Read); let edit = may_change(tx).is_ok(); let mark = edit || p["manager_id"].as_str().and_then(|m| m.parse().ok()) == tx.who.user;
    let f = if p["billing"] == "fixed" { fixed::of(tx, pid).await? } else { Default::default() }; let currency = match p["currency"].as_str() { Some(c) => c.to_string(), None => org(tx).await?.base };
    let docs: Vec<(Uuid, Value)> = if money { sqlx::query_as("select l.billing_part_id, jsonb_build_object('id', d.id, 'number', d.number, 'kind', d.kind, 'status', d.status) from document_lines l join documents d on d.id = l.document_id join billing_parts b on b.id = l.billing_part_id where b.project_id = $1 and l.deleted_at is null and d.deleted_at is null and d.status <> 'void' group by l.billing_part_id, d.id order by d.created_at").bind(pid).fetch_all(&mut *tx.c).await? } else { vec![] };
    let parts: Vec<Value> = f.plan.iter().map(|s| {
        let r = &s.row; let full = s.worth.is_some_and(|w| s.left < w); let state = if s.worth.is_some() && s.left.is_zero() { if r.net > r.issued { "drafted" } else { "invoiced" } } else if s.reached { "ready" } else { "later" };
        let mut v = json!({"id": r.id, "name": r.name, "position": r.position, "phase_id": r.phase_id, "phase_name": r.phase, "due_on": r.due_on, "reached_on": r.reached_on, "reached": s.reached, "state": state, "when": r.when(), "partly_invoiced": full && !s.left.is_zero()});
        if money { let o = &mut v; o["amount"] = json!(r.amount); o["percent"] = json!(r.percent.map(|p| p.normalize())); o["worth"] = json!(s.worth); o["left"] = json!(s.left); o["invoiced"] = json!(s.worth.map(|w| w - s.left)); o["documents"] = docs.iter().filter(|d| d.0 == r.id).map(|d| d.1.clone()).collect(); }
        v
    }).collect();
    let mut v = json!({"project_id": pid, "billing": p["billing"], "can_change": edit && p["billing"] == "fixed", "can_mark": mark, "can_invoice": tx.who.can(Module::Finance, Access::Write), "parts": parts});
    if money { let all: Decimal = f.plan.iter().filter_map(|s| s.worth).sum(); v["currency"] = json!(currency); v["agreed"] = json!(f.agreed); v["invoiced"] = json!(f.invoiced); v["planned"] = json!(all); v["unplanned"] = json!(f.agreed.map(|a| a - all)); }
    Ok(v)
}
#[derive(Deserialize)] struct Put { parts: Vec<Value> }
/// The whole plan at once: parts with a known `id` are changed, the rest are added, and missing ones are removed.
async fn put_h(ctx: Ctx, Path(pid): Path<Uuid>, Json(b): Json<Put>) -> Result<Json<Value>> {
    if b.parts.len() > 100 { return bad("At most 100 parts"); }
    let mut tx = ctx.tx().await?; tx.who.need(Module::Projects, Access::Read)?; may_change(&tx)?; let p = project(&mut tx, pid).await?; if p["billing"] != "fixed" { return field("parts", "A billing plan is for projects with a fixed price"); }
    sqlx::query("select 1 from projects where id = $1 for no key update").bind(pid).execute(&mut *tx.c).await?;
    let r = crud::resource("billing_parts")?; let have: Vec<Value> = sqlx::query_scalar("select to_jsonb(b) from billing_parts b where project_id = $1 and deleted_at is null").bind(pid).fetch_all(&mut *tx.c).await?; let mut kept: HashSet<Uuid> = HashSet::new();
    for (i, part) in b.parts.into_iter().enumerate() {
        let Value::Object(mut b) = part else { return bad("Each part must be an object") }; let named = |e: Error| match e { Error::Field { field, message } => Error::Field { field: format!("parts.{i}.{field}"), message }, e => e };
        let old = b.get("id").and_then(id).and_then(|x| have.iter().find(|h| id(&h["id"]) == Some(x)));
        b.retain(|k, _| matches!(k.as_str(), "name" | "amount" | "percent" | "phase_id" | "due_on")); b.insert("project_id".into(), json!(pid)); b.insert("position".into(), json!(i + 1)); if old.is_none() { b.retain(|_, v| !v.is_null()); }
        crud::validate(&mut tx, r, &mut b, old.is_none()).await.map_err(named)?; when(&b, old).map_err(named)?; belongs(&mut tx, pid, &b).await.map_err(named)?;
        match old { Some(o) => { let x = id(&o["id"]).ok_or(Error::Db(sqlx::Error::RowNotFound))?; if !kept.insert(x) { return field(&format!("parts.{i}.id"), "This part is listed twice"); } crud::write_raw(&mut tx, r, Some(x), &b).await?; } None => { crud::write_raw(&mut tx, r, None, &b).await?; } }
    }
    for x in have.iter().filter_map(|h| id(&h["id"])).filter(|x| !kept.contains(x)) { before_delete(&mut tx, x, pid).await?; sqlx::query("update billing_parts set deleted_at = now() where id = $1").bind(x).execute(&mut *tx.c).await?; }
    sound(&mut tx, pid).await?;
    events::emit(&mut tx, Ev { verb: "billing_plan_changed", object_type: "project", object_id: pid, board_id: None, title: p["name"].as_str(), data: json!({}) }).await?;
    let v = show(&mut tx, pid).await?; tx.commit().await?; Ok(Json(v))
}
#[derive(Deserialize)] struct Mark { #[serde(default = "yes")] reached: bool } fn yes() -> bool { true }
/// Whoever runs the project knows when a part is reached, with or without rights to money.
async fn reached_h(ctx: Ctx, Path(part): Path<Uuid>, b: Option<Json<Mark>>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Projects, Access::Read)?; let reached = b.is_none_or(|b| b.0.reached);
    let pid: Uuid = sqlx::query_scalar("select project_id from billing_parts where id = $1 and deleted_at is null for update").bind(part).fetch_optional(&mut *tx.c).await?.ok_or_else(|| crate::error::not_found("billing part"))?;
    let p = project(&mut tx, pid).await?; if may_change(&tx).is_err() && id(&p["manager_id"]) != tx.who.user { return Err(Error::Forbidden("Only whoever runs this project says when a part is reached".into())); }
    let today = org(&mut tx).await?.today; system_update(&mut tx, "billing_parts", part, json!({"reached_on": reached.then_some(today)})).await?;
    let v = show(&mut tx, pid).await?; tx.commit().await?; Ok(Json(v))
}
