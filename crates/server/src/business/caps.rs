//! Work billed by time up to a maximum: for a whole project, and for a phase of it.
//!
//! What is used is what stands on invoices plus the work still to be invoiced, worked out by the code that writes the invoice.
//! Whoever bills a project holds its row, so two people can't both take what is left.
use super::{billing::{self, Entry, Look, Rates}, convert::New, documents::Doc, util::*};
use crate::{ctx::{App, Ctx, Tx, Who}, crud, error::{Error, Result, field}};
use axum::{Json, Router, extract::Path, routing::get};
use chrono::{Days, NaiveDate};
use keystead_core::{caps::{Access, Module}, money};
use rust_decimal::{Decimal, RoundingStrategy, prelude::ToPrimitive};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/projects/{id}/cap", get(show_h).put(set_h)) }

/// Days looked back on to see how fast the money goes.
const PACE: i64 = 28;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Cap { pub id: Uuid, pub name: String, pub manager_id: Option<Uuid>, billing: String, pub cap_amount: Option<Decimal>, pub cap_then: String, pub cap_expenses: bool, cap_levels: Value, cap_told: i32, pub currency: String }
#[derive(Debug, Clone)] pub struct Phase { pub id: Uuid, pub name: String, pub cap: Decimal, /** Drafts included. */ pub billed: Decimal, issued: Decimal }
#[derive(Debug, Clone)] pub struct Capped { pub cap: Cap, pub phases: Vec<Phase>, pub billed: Decimal, issued: Decimal }
impl Capped {
    /// Never below zero: what an invoice may still take.
    pub fn room(&self) -> Option<Decimal> { self.cap.cap_amount.map(|c| (c - self.billed).max(Decimal::ZERO)) }
}

/// The maximums that hold for a project, with what is on invoices already. `without`: a document that isn't counted.
pub async fn of(tx: &mut Tx, project: Uuid, lock: bool, without: Option<Uuid>) -> Result<Option<Capped>> {
    let cap: Option<Cap> = sqlx::query_as(&format!("select id, name, manager_id, billing, cap_amount, cap_then, cap_expenses, cap_levels, cap_told, coalesce(currency, (select base_currency from orgs where id = org_id)) as currency from projects where id = $1 and deleted_at is null{}", if lock { " for no key update" } else { "" })).bind(project).fetch_optional(&mut *tx.c).await?;
    let Some(cap) = cap.filter(|c| c.billing == "time_materials") else { return Ok(None) };
    let rows: Vec<(Uuid, String, Decimal, Decimal, Decimal)> = sqlx::query_as("select h.id, h.name, h.cap_amount, coalesce(sum(b.net), 0), coalesce(sum(b.net) filter (where b.issued), 0) from project_phases h left join project_billed($1) b on b.phase_id = h.id and ($2 or not b.expense) and b.document_id is distinct from $3
        where h.project_id = $1 and h.deleted_at is null and h.cap_amount is not null group by h.id, h.name, h.cap_amount, h.position, h.created_at order by h.position, h.created_at").bind(project).bind(cap.cap_expenses).bind(without).fetch_all(&mut *tx.c).await?;
    if cap.cap_amount.is_none() && rows.is_empty() { return Ok(None); }
    let (billed, issued): (Decimal, Decimal) = sqlx::query_as("select coalesce(sum(net), 0), coalesce(sum(net) filter (where issued), 0) from project_billed($1) where ($2 or not expense) and document_id is distinct from $3").bind(project).bind(cap.cap_expenses).bind(without).fetch_one(&mut *tx.c).await?;
    Ok(Some(Capped { cap, phases: rows.into_iter().map(|(id, name, cap, billed, issued)| Phase { id, name, cap, billed, issued }).collect(), billed, issued }))
}

/// What happens to work that doesn't fit: it waits, it is shown and taken off again, or it is billed all the same.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)] #[serde(rename_all = "snake_case")] pub enum Over { Stop, Deduct, Bill }
/// From the document's currency to the project's, as `project_billed` counts it.
pub struct There { rate: Option<Decimal> }
impl There {
    pub async fn of(tx: &mut Tx, currency: &str, fx_rate: Decimal, project: &str) -> Result<There> {
        if currency == project { return Ok(There { rate: None }); }
        let today = org(tx).await?.today; Ok(There { rate: Some(fx_rate / fx(tx, Some(project), today).await?.unwrap_or(Decimal::ONE)) })
    }
    pub fn go(&self, x: Decimal) -> Decimal { self.rate.map_or(x, |r| money::round2(x * r)) }
    fn back(&self, x: Decimal) -> Decimal { self.rate.map_or(x, |r| (x / r).round_dp_with_strategy(2, RoundingStrategy::ToZero)) }
}
pub fn worth(n: &New) -> Decimal { money::round2(n.quantity * n.unit_price) }
fn total(entries: &[&Entry], r: &Rates, t: &There, split: bool) -> Decimal { billing::hour_lines(entries.iter().copied(), r, split).iter().map(|l| t.go(worth(&l.0))).sum() }

/// The oldest work that fits, entry by entry. What is left out stays open for a later invoice.
fn fitting(c: &Capped, entries: &[Entry], r: &Rates, t: &There) -> Vec<Uuid> {
    let split = !c.phases.is_empty(); let mut full = false; let mut closed: Vec<Uuid> = vec![]; let mut took: Vec<&Entry> = vec![];
    // A quick sum first, then the lines as they will stand on the invoice, whose rounding can differ by cents.
    let rough = |e: &Entry| t.go(money::round2(Decimal::from(e.minutes) * r.price(e) / Decimal::from(60)));
    let mut left = c.room(); let mut of: HashMap<Uuid, Decimal> = c.phases.iter().map(|p| (p.id, (p.cap - p.billed).max(Decimal::ZERO))).collect();
    for e in entries {
        if full { break; }
        if e.phase_id.is_some_and(|p| closed.contains(&p)) { continue; }
        let v = rough(e);
        if left.is_some_and(|l| v > l) { full = true; continue; }
        if let Some(p) = e.phase_id && let Some(l) = of.get_mut(&p) { if v > *l { closed.push(p); continue; } *l -= v; }
        left = left.map(|l| l - v); took.push(e);
    }
    loop {
        let over = c.room().is_some_and(|m| total(&took, r, t, split) > m).then_some(None).or_else(|| c.phases.iter().find(|p| { let of: Vec<&Entry> = took.iter().filter(|e| e.phase_id == Some(p.id)).copied().collect(); total(&of, r, t, split) > (p.cap - p.billed).max(Decimal::ZERO) }).map(|p| Some(p.id)));
        let Some(which) = over else { break }; let Some(i) = took.iter().rposition(|e| which.is_none() || e.phase_id == which) else { break }; took.remove(i);
    }
    took.iter().map(|e| e.id).collect()
}
impl Capped {
    /// What is done unless somebody says otherwise. Once a maximum is used up nothing is put on an invoice only to be taken off again.
    pub fn usual(&self) -> Over { if self.cap.cap_then == "not_billable" && !self.room().is_some_and(|r| r.is_zero()) { Over::Deduct } else { Over::Stop } }
}
/// Leaves out the work of this project that doesn't fit.
pub(super) fn trim(c: &Capped, entries: &mut Vec<Entry>, expenses: &mut Vec<billing::Spent>, r: &Rates, t: &There) {
    let mine: Vec<Entry> = entries.iter().filter(|e| e.project_id == c.cap.id).cloned().collect(); let fits = fitting(c, &mine, r, t); entries.retain(|e| e.project_id != c.cap.id || fits.contains(&e.id));
    let Some(room) = c.room().filter(|_| c.cap.cap_expenses) else { return }; let took: Vec<&Entry> = entries.iter().filter(|e| e.project_id == c.cap.id).collect(); let mut left = room - total(&took, r, t, !c.phases.is_empty());
    expenses.retain(|e| { if e.project_id != c.cap.id { return true; } let v = t.go(worth(&billing::spent_line(e, r))); if v <= left { left -= v; true } else { false } });
}
/// Lines that take off what lies past a maximum: phase by phase, then for the project.
pub fn taken_off(c: &Capped, lines: &[&New], t: &There) -> Vec<New> {
    let sum = |of: Option<Uuid>| lines.iter().filter(|l| of.is_none() || l.phase_id == of).map(|l| t.go(worth(l))).sum::<Decimal>(); let mut out = vec![]; let mut off = Decimal::ZERO;
    let line = |name: String, phase, over: Decimal| New { name, quantity: Decimal::ONE, unit: "pc".into(), unit_price: -t.back(over), phase_id: phase, ..Default::default() };
    for p in &c.phases { let over = sum(Some(p.id)) - (p.cap - p.billed).max(Decimal::ZERO); if over > Decimal::ZERO { off += over; out.push(line(format!("Over the agreed maximum for {}, not charged", p.name), Some(p.id), over)); } }
    if let Some(room) = c.room() { let over = sum(None) - off - room; if over > Decimal::ZERO { out.push(line("Over the agreed maximum, not charged".into(), None, over)); } }
    out
}

/// How far a document would go past the maximum of a project, once it is issued.
#[derive(Debug)] pub struct Excess { pub project: Capped, /** The phase, when it is a phase's maximum. */ pub phase: Option<String>, pub by: Decimal, /** Whether the caller may see the project. */ pub known: bool }
impl Excess {
    pub fn said(&self) -> String { if !self.known { return "This goes over the agreed maximum of a project you can’t see".into(); } let c = &self.project.cap; format!("This goes {} {} over the agreed maximum for {}", self.by, c.currency, self.phase.as_ref().map_or_else(|| c.name.clone(), |p| format!("{p} in {}", c.name))) }
}
/// `lock` holds the project until the end of the transaction, so the next invoice sees this one.
pub async fn excess(tx: &mut Tx, d: &Doc, lock: bool) -> Result<Vec<Excess>> {
    let a = aside(tx).await?; let r = everywhere(tx, d, lock).await; let b = back(tx, a).await; let mut out = r?; b?;
    for x in &mut out { x.known = in_sight(tx, "projects", x.project.cap.id).await?; } Ok(out)
}
async fn everywhere(tx: &mut Tx, d: &Doc, lock: bool) -> Result<Vec<Excess>> {
    if !matches!(d.kind.as_str(), "invoice" | "prepayment_invoice") { return Ok(vec![]); }
    let projects: Vec<Uuid> = sqlx::query_scalar("select distinct p from (select coalesce(l.project_id, d.project_id) p from documents d join document_lines l on l.document_id = d.id and l.deleted_at is null where d.id = $1) x where p is not null order by p").bind(d.id).fetch_all(&mut *tx.c).await?;
    let mut out = vec![];
    for p in projects {
        let Some(c) = of(tx, p, lock, Some(d.id)).await? else { continue };
        let mine: Vec<(Option<Uuid>, Decimal)> = sqlx::query_as("select phase_id, net from project_billed($1) where document_id = $2 and ($3 or not expense)").bind(p).bind(d.id).bind(c.cap.cap_expenses).fetch_all(&mut *tx.c).await?;
        let sum = |of: Option<Uuid>| mine.iter().filter(|m| of.is_none() || m.0 == of).map(|m| m.1).sum::<Decimal>();
        let phase = c.phases.iter().map(|h| (h.name.clone(), sum(Some(h.id)), h.issued + sum(Some(h.id)) - h.cap)).find(|x| x.1 > Decimal::ZERO && x.2 > Decimal::ZERO);
        let whole = c.cap.cap_amount.map(|cap| c.issued + sum(None) - cap).filter(|by| *by > Decimal::ZERO && sum(None) > Decimal::ZERO);
        match (whole, phase) { (Some(by), _) => out.push(Excess { project: c, phase: None, by, known: false }), (None, Some((n, _, by))) => out.push(Excess { project: c, phase: Some(n), by, known: false }), _ => {} }
    }
    Ok(out)
}
/// Before an invoice counts for anyone: it stays within the maximum, or somebody decided that it may go over.
pub async fn check(tx: &mut Tx, d: &Doc, allowed: bool) -> Result<()> {
    for x in excess(tx, d, true).await? {
        let said = x.said();
        if x.project.cap.cap_then == "not_billable" { return field("lines", format!("{said}, and nothing past it is billed. Take it off, or raise the maximum on the project.")); }
        if !allowed { return field("allow_over", format!("{said}. Take it off, raise the maximum, or allow it for this invoice.")); }
    }
    Ok(())
}

pub fn may_change(tx: &Tx) -> Result<()> { if tx.who.manages() || tx.who.can(Module::Finance, Access::Write) || tx.who.system { Ok(()) } else { Err(Error::Forbidden("Changing an agreed maximum needs access to finance".into())) } }
pub fn levels(b: &mut Body, key: &str) -> Result<()> {
    let Some(v) = b.get(key) else { return Ok(()) };
    let mut l: Vec<i64> = match v { Value::Null => vec![], Value::Array(a) if a.iter().all(|x| x.as_i64().is_some_and(|n| (1..=500).contains(&n))) && a.len() <= 10 => a.iter().filter_map(Value::as_i64).collect(), _ => return field(key, "Give up to 10 percentages from 1 to 500, such as [75, 90, 100]") };
    l.sort(); l.dedup(); b.insert(key.into(), json!(l)); Ok(())
}
/// Rules for the fields on a project or phase.
pub fn before_write(tx: &Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    if old.is_none() { b.retain(|k, v| !(k == "cap_then" && v.is_null())); }
    if ["cap_amount", "cap_then", "cap_expenses"].iter().any(|k| changes(b, old, k)) { may_change(tx)?; }
    range(b, "cap_amount", 0, 999_999_999_999)?; levels(b, "cap_levels")?;
    // Somebody new to the levels hears of them from the start.
    if changes(b, old, "cap_amount") || changes(b, old, "cap_levels") { b.insert("cap_told".into(), json!(0)); }
    Ok(())
}

struct Use { capped: Capped, open: Decimal, by_phase: HashMap<Uuid, Decimal>, per_day: Decimal, since: i64 }
impl Use {
    fn used(&self) -> Decimal { self.capped.billed + self.open }
    fn pct(used: Decimal, cap: Decimal) -> Decimal { if cap.is_zero() { if used > Decimal::ZERO { Decimal::from(100) } else { Decimal::ZERO } } else { money::round2(used / cap * Decimal::ONE_HUNDRED) } }
    /// The project and every phase with a maximum, the fullest first.
    fn fullest(&self) -> Option<(Decimal, Option<&str>)> {
        self.capped.cap.cap_amount.map(|c| (Use::pct(self.used(), c), None)).into_iter().chain(self.capped.phases.iter().map(|p| (Use::pct(p.billed + self.by_phase.get(&p.id).copied().unwrap_or_default(), p.cap), Some(p.name.as_str())))).max_by_key(|x| x.0)
    }
    fn runs_out(&self, today: NaiveDate) -> Option<NaiveDate> {
        let left = self.capped.cap.cap_amount? - self.used(); if left <= Decimal::ZERO { return Some(today); }
        if self.per_day <= Decimal::ZERO { return None; }
        (left / self.per_day).ceil().to_u64().filter(|d| *d <= 3650).and_then(|d| today.checked_add_days(Days::new(d)))
    }
}
async fn usage(tx: &mut Tx, project: Uuid) -> Result<Option<Use>> {
    let Some(c) = of(tx, project, false, None).await? else { return Ok(None) }; let today = org(tx).await?.today;
    let look = Look { ids: &[project], from: None, to: None, by: "person", approved: false, lock: false }; let entries = billing::hours(tx, &look).await?; let costs = if c.cap.cap_expenses { billing::spent(tx, &look).await? } else { vec![] };
    let rate = fx(tx, Some(&c.cap.currency), today).await?.unwrap_or(Decimal::ONE); let rates = Rates::of(tx, &c.cap.currency, rate, entries.iter().map(|e| e.first).chain(costs.iter().map(|e| e.date))).await?;
    let lines = billing::hour_lines(entries.iter(), &rates, !c.phases.is_empty()); let mut by_phase = HashMap::new(); for (l, _) in &lines { if let Some(p) = l.phase_id { *by_phase.entry(p).or_insert(Decimal::ZERO) += worth(l); } }
    let open = lines.iter().map(|l| worth(&l.0)).sum::<Decimal>() + costs.iter().map(|e| worth(&billing::spent_line(e, &rates))).sum::<Decimal>();
    let (value, first): (Decimal, Option<NaiveDate>) = sqlx::query_as("select coalesce(sum(value) filter (where date > $2 - $3::int), 0), min(date) from work_ledger where project_id = $1 and date <= $2 and ($4 or source = 'time')").bind(project).bind(today).bind(PACE as i32).bind(c.cap.cap_expenses).fetch_one(&mut *tx.c).await?;
    let since = first.map_or(PACE, |f| (today - f).num_days() + 1).clamp(7, PACE);
    Ok(Some(Use { capped: c, open, by_phase, per_day: value / rate / Decimal::from(since), since }))
}

async fn runs(tx: &mut Tx, id: Uuid) -> Result<bool> { Ok(sqlx::query_scalar("select exists (select 1 from projects where id = $1 and manager_id = cur_user() and deleted_at is null)").bind(id).fetch_one(&mut *tx.c).await?) }
async fn show_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; Ok(Json(show(&mut tx, id).await?)) }
/// Amounts for people with rights to money; everybody else on the project sees how full it is.
async fn show(tx: &mut Tx, id: Uuid) -> Result<Value> {
    let p = crud::fetch(tx, crud::resource("projects")?, id).await?; let money = tx.who.manages() || tx.who.can(Module::Finance, Access::Read); let today = org(tx).await?.today;
    let edit = may_change(tx).is_ok(); let warn = edit || runs(tx, id).await?;
    let mut v = json!({"project_id": id, "billing": p["billing"], "capped": false, "then": p["cap_then"], "levels": p["cap_levels"], "expenses": p["cap_expenses"], "can_change": edit, "can_warn": warn, "phases": []});
    let Some(u) = usage(tx, id).await? else { return Ok(v) }; let c = &u.capped;
    v["capped"] = json!(true); v["runs_out_on"] = json!(u.runs_out(today)); v["used_pct"] = json!(c.cap.cap_amount.map(|a| Use::pct(u.used(), a)));
    let full = u.fullest().map(|f| f.0).unwrap_or_default(); v["level"] = json!(c.cap.cap_levels.as_array().into_iter().flatten().filter_map(Value::as_i64).filter(|l| Decimal::from(*l) <= full).max());
    if money {
        let r2 = |mut x: Decimal| { x.rescale(2); json!(x) };
        v["currency"] = json!(c.cap.currency); v["cap"] = c.cap.cap_amount.map_or(Value::Null, r2); v["invoiced"] = r2(c.issued); v["drafts"] = r2(c.billed - c.issued); v["open"] = r2(u.open); v["used"] = r2(u.used()); v["left"] = c.cap.cap_amount.map_or(Value::Null, |a| r2(a - u.used()));
        v["pace"] = json!({"days": u.since, "per_week": r2(money::round2(u.per_day * Decimal::from(7)))});
    }
    v["phases"] = c.phases.iter().map(|h| { let open = u.by_phase.get(&h.id).copied().unwrap_or_default(); let used = h.billed + open; let mut x = json!({"id": h.id, "name": h.name, "used_pct": Use::pct(used, h.cap)}); if money { x["cap"] = json!(h.cap); x["used"] = json!(used); x["left"] = json!(h.cap - used); } x }).collect();
    Ok(v)
}
#[derive(Deserialize)] struct PhaseCap { id: Uuid, amount: Value }
#[derive(Deserialize)] struct Put { amount: Option<Value>, then: Option<String>, expenses: Option<bool>, levels: Option<Vec<i64>>, phases: Option<Vec<PhaseCap>> }
/// Null as an amount takes the maximum away. Whoever runs the project may choose when to be warned.
async fn set_h(ctx: Ctx, Path(id): Path<Uuid>, Json(raw): Json<Value>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let r = crud::resource("projects")?; let old = crud::fetch(&mut tx, r, id).await?;
    let null_amount = raw.get("amount").is_some_and(Value::is_null); let b: Put = serde_json::from_value(raw).map_err(|e| Error::Bad(format!("This can't be read: {e}")))?;
    let mut to = Body::new(); if null_amount { to.insert("cap_amount".into(), Value::Null); }
    if let Some(a) = b.amount { to.insert("cap_amount".into(), a); }
    if let Some(t) = b.then { to.insert("cap_then".into(), json!(t)); }
    if let Some(e) = b.expenses { to.insert("cap_expenses".into(), json!(e)); }
    if let Some(l) = b.levels { to.insert("cap_levels".into(), json!(l)); }
    if !to.is_empty() || b.phases.is_some() {
        if to.keys().any(|k| k != "cap_levels") || b.phases.is_some() { may_change(&tx)?; } else if may_change(&tx).is_err() && !runs(&mut tx, id).await? { return Err(Error::Forbidden("Only whoever runs this project chooses when to be warned".into())); }
        if old["billing"] != "time_materials" && to.get("cap_amount").is_some_and(|a| !a.is_null()) { return field("amount", "A maximum is for work billed by time"); }
        crud::validate(&mut tx, r, &mut to, false).await?; before_write(&tx, &mut to, Some(&old))?; to.shift_remove("cap_told");
        if !to.is_empty() { system_update(&mut tx, "projects", id, Value::Object(to)).await?; sqlx::query("update projects set cap_told = 0, cap_checked_at = null where id = $1").bind(id).execute(&mut *tx.c).await?; }
    }
    for h in b.phases.into_iter().flatten() {
        let ok: bool = sqlx::query_scalar("select exists (select 1 from project_phases where id = $1 and project_id = $2 and deleted_at is null)").bind(h.id).bind(id).fetch_one(&mut *tx.c).await?; if !ok { return field("phases", "Choose phases of this project"); }
        let mut x = Body::from_iter([("cap_amount".to_string(), h.amount)]); crud::validate(&mut tx, crud::resource("project_phases")?, &mut x, false).await?; before_write(&tx, &mut x, None)?; x.shift_remove("cap_told"); system_update(&mut tx, "project_phases", h.id, Value::Object(x)).await?;
    }
    let v = show(&mut tx, id).await?; tx.commit().await?; Ok(Json(v))
}

/// Tells whoever runs a project when it passes one of its levels, once each. No amounts: the message is read on phones and in mail.
pub async fn warn_due(app: &App) -> Result<usize> {
    let due: Vec<(Uuid, Uuid)> = { let mut all = Tx::all_orgs(&app.pool).await?; sqlx::query_as("select p.org_id, p.id from projects p where p.deleted_at is null and p.billing = 'time_materials' and p.status not in ('completed','cancelled') and (p.cap_amount is not null or exists (select 1 from project_phases h where h.project_id = p.id and h.cap_amount is not null and h.deleted_at is null))
        and (p.cap_checked_at is null or p.cap_checked_at < now() - interval '1 hour' or exists (select 1 from time_entries e where e.project_id = p.id and e.updated_at > p.cap_checked_at)) limit 500").fetch_all(&mut *all).await? };
    let mut told = 0;
    for (org, id) in due {
        let r = async { let mut tx = Tx::begin(&app.pool, Who::system(org, "system")).await?; let n = warn(&mut tx, id).await?; tx.commit().await?; Ok::<_, Error>(n) }.await;
        match r { Ok(n) => told += n as usize, Err(e) => tracing::error!(%org, project = %id, error = ?e, "checking a maximum failed") }
    }
    Ok(told)
}
async fn warn(tx: &mut Tx, id: Uuid) -> Result<bool> {
    if sqlx::query("select 1 from projects where id = $1 for no key update skip locked").bind(id).fetch_optional(&mut *tx.c).await?.is_none() { return Ok(false); }
    let Some(u) = usage(tx, id).await? else { return Ok(false) }; let c = &u.capped.cap; let (full, phase) = u.fullest().unwrap_or_default();
    let level = c.cap_levels.as_array().into_iter().flatten().filter_map(Value::as_i64).filter(|l| Decimal::from(*l) <= full).max().unwrap_or(0) as i32;
    // Falling back below a level, after a credit note say, means hearing of it again later.
    sqlx::query("update projects set cap_told = $2, cap_checked_at = now() where id = $1").bind(id).bind(level).execute(&mut *tx.c).await?;
    if level <= c.cap_told { return Ok(false); }
    let to: Vec<Uuid> = match c.manager_id { Some(m) => vec![m], None => sqlx::query_scalar("select user_id from memberships where org_id = cur_org() and active and role in ('owner','admin')").fetch_all(&mut *tx.c).await? };
    let today = org(tx).await?.today; let title = format!("{}: {}% of the agreed maximum is used{}", c.name, full.floor().normalize(), phase.map(|p| format!(" in {p}")).unwrap_or_default());
    let body = u.runs_out(today).filter(|d| *d > today).map(|d| format!("At the present pace it runs out on {d}."));
    for m in to { notify(tx, m, "alert", &title, body.as_deref(), ("project", id), &format!("/projects/{id}?tab=budget")).await?; }
    Ok(true)
}
/// Which projects on a list have a maximum: room left, in the project's currency.
pub async fn all(tx: &mut Tx, ids: &[Uuid]) -> Result<BTreeMap<Uuid, Capped>> {
    let some: Vec<Uuid> = sqlx::query_scalar("select id from projects p where id = any($1) and billing = 'time_materials' and (cap_amount is not null or exists (select 1 from project_phases h where h.project_id = p.id and h.cap_amount is not null and h.deleted_at is null))").bind(ids).fetch_all(&mut *tx.c).await?;
    let mut out = BTreeMap::new(); for p in some { if let Some(c) = of(tx, p, false, None).await? { out.insert(p, c); } } Ok(out)
}
