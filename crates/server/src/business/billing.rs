//! Invoicing tracked time and expenses.
use super::{caps, convert::{New, id_of, insert_line}, documents::load, fixed, lines, util::*};
use crate::{ctx::{App, Ctx, Tx}, crud, error::{Error, Result, field}};
use axum::{Json, Router, routing::post};
use chrono::NaiveDate;
use keystead_core::{caps::{Access, Module}, money};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/invoices/from-work", post(from_work_h)) }

#[derive(Default, Deserialize)]
pub struct Work { /** One project, or several of the same client. */ #[serde(default)] pub project_id: Option<Uuid>, #[serde(default)] pub project_ids: Vec<Uuid>, #[serde(default)] pub design_id: Option<Uuid>, pub from: Option<NaiveDate>, pub to: Option<NaiveDate>, #[serde(default)] pub group_by: Option<String>, #[serde(default)] pub include_expenses: bool, /** Only what is approved and priced, with the finished parts of a fixed price; see [`super::ready`]. */ #[serde(skip)] pub ready: bool, /** What to do with work past an agreed maximum; see [`super::caps`]. */ #[serde(default)] pub over_cap: Option<caps::Over>, /** Only these parts of the billing plan, and nothing else. */ #[serde(skip)] pub part_ids: Option<Vec<Uuid>> }
async fn from_work_h(ctx: Ctx, Json(b): Json<Work>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let v = from_work(&mut tx, &b).await?; tx.commit().await?; Ok(Json(v)) }

#[derive(Clone, sqlx::FromRow)]
pub(super) struct Entry { pub id: Uuid, pub minutes: i32, pub bill_rate: Decimal, pub cost_rate: Decimal, group_key: Option<Uuid>, group_name: Option<String>, job_role_id: Option<Uuid>, pub phase_id: Option<Uuid>, phase: Option<String>, pub first: NaiveDate, pub project_id: Uuid, by: Option<String> }
#[derive(Clone, sqlx::FromRow)]
pub(super) struct Spent { pub id: Uuid, name: String, amount_base: Decimal, markup_pct: Decimal, ledger_account_id: Option<Uuid>, pub date: NaiveDate, pub project_id: Uuid }
/// What to look for: these projects, these days, and whether only approved time counts.
pub(super) struct Look<'a> { pub ids: &'a [Uuid], pub from: Option<NaiveDate>, pub to: Option<NaiveDate>, pub by: &'a str, pub approved: bool, /** Hold the rows until the end of the transaction, so nobody else can bill them. */ pub lock: bool }

pub(super) async fn hours(tx: &mut Tx, l: &Look<'_>) -> Result<Vec<Entry>> {
    // Generic conditions; `e` is the time entry. Group names are looked up after the rows are locked.
    let (key, name, note) = match l.by {
        "person" => ("e.user_id", "(select name from users where id = e.user_id)", ""), "work_type" => ("e.work_type_id", "(select name from work_types where id = e.work_type_id)", ""),
        "item" => ("e.item_id", "(select name from items where id = e.item_id)", ""), "none" => ("null::uuid", "null::text", ""),
        "entry" => ("e.id", "coalesce(nullif(btrim(e.note), ''), (select name from items where id = e.item_id), (select name from work_types where id = e.work_type_id))", "(select name from users where id = e.user_id)"), _ => return field("group_by", "Group by person, work_type, item, entry or none"),
    };
    let by = if note.is_empty() { "null::text" } else { note };
    Ok(sqlx::query_as(&format!("select e.id, e.minutes, e.bill_rate, e.cost_rate, {key} as group_key, {name} as group_name, (select job_role_id from people_profiles p where p.user_id = e.user_id and p.deleted_at is null) as job_role_id, e.phase_id, (select name from project_phases where id = e.phase_id) as phase, e.date as first, e.project_id, {by} as by
        from time_entries e where e.project_id = any($1) and ($2::date is null or e.date >= $2) and ($3::date is null or e.date <= $3) and e.billable and not e.running and e.minutes > 0 and {} and e.document_line_id is null and e.deleted_at is null order by e.date, e.id{}", if l.approved { "e.status = 'approved' and e.bill_rate > 0" } else { "e.status in ('confirmed','approved')" }, if l.lock { " for update of e" } else { "" }))
        .bind(l.ids).bind(l.from).bind(l.to).fetch_all(&mut *tx.c).await?)
}
pub(super) async fn spent(tx: &mut Tx, l: &Look<'_>) -> Result<Vec<Spent>> {
    Ok(sqlx::query_as(&format!("select id, name, amount_base, markup_pct, ledger_account_id, date, project_id from expenses where project_id = any($1) and ($2::date is null or date >= $2) and ($3::date is null or date <= $3) and billable and status in ('approved','reimbursed') and document_line_id is null and deleted_at is null order by date, id{}", if l.lock { " for update" } else { "" })).bind(l.ids).bind(l.from).bind(l.to).fetch_all(&mut *tx.c).await?)
}
/// Work and expenses were valued on their own day; going back at that day's rate gives the price that was agreed.
pub(super) struct Rates { days: BTreeMap<NaiveDate, Decimal>, otherwise: Decimal }
impl Rates {
    pub async fn of(tx: &mut Tx, currency: &str, otherwise: Decimal, on: impl Iterator<Item = NaiveDate>) -> Result<Rates> {
        let mut days = BTreeMap::new(); for day in on { if let std::collections::btree_map::Entry::Vacant(e) = days.entry(day) { e.insert(fx(tx, Some(currency), day).await?.unwrap_or(otherwise)); } } Ok(Rates { days, otherwise })
    }
    pub fn price(&self, e: &Entry) -> Decimal { self.there(e.bill_rate, e.first) }
    fn there(&self, base: Decimal, day: NaiveDate) -> Decimal { money::round2(base / self.days.get(&day).copied().unwrap_or(self.otherwise)) }
}
/// One line per group and rate, so quantity × price is exactly the work done. With each line come the entries on it.
/// `split`: a line never covers two phases, because phases have a maximum of their own.
pub(super) fn hour_lines<'a>(entries: impl Iterator<Item = &'a Entry>, r: &Rates, split: bool) -> Vec<(New, Vec<Uuid>)> {
    type Key = (Option<(Option<String>, Option<Uuid>)>, Option<NaiveDate>, Option<String>, Option<Uuid>, Decimal);
    let mut groups: BTreeMap<Key, Vec<&Entry>> = BTreeMap::new();
    for e in entries { groups.entry((split.then(|| (e.phase.clone(), e.phase_id)), e.by.is_some().then_some(e.first), e.group_name.clone(), e.group_key, r.there(e.bill_rate, e.first))).or_default().push(e); }
    groups.into_iter().map(|((_, _, name, _, rate), es)| {
        let minutes: Decimal = es.iter().map(|e| Decimal::from(e.minutes)).sum(); let hours = (minutes / Decimal::from(60)).round_dp(8);
        let cost: Decimal = es.iter().map(|e| Decimal::from(e.minutes) * e.cost_rate).sum::<Decimal>() / minutes;
        let (from, to) = (es.iter().map(|e| e.first).min(), es.iter().map(|e| e.first).max()); let same_role = es.iter().all(|e| e.job_role_id == es[0].job_role_id);
        (New { section: es[0].phase.clone().filter(|_| split), phase_id: es[0].phase_id.filter(|_| split), name: name.unwrap_or_else(|| "Time worked".into()), description: from.zip(to).map(|(f, t)| if f == t { f.to_string() } else { format!("{f} to {t}") }).map(|d| match &es[0].by { Some(who) => format!("{d} · {who}"), None => d }), quantity: hours, unit: "h".into(), unit_price: rate, unit_cost: (cost / r.otherwise).round_dp(4), hours: money::round2(hours), job_role_id: es[0].job_role_id.filter(|_| same_role), ..Default::default() }, es.iter().map(|e| e.id).collect())
    }).collect()
}
pub(super) fn spent_line(e: &Spent, r: &Rates) -> New {
    let price = money::pct_of(e.amount_base, Decimal::ONE_HUNDRED + e.markup_pct).unwrap_or(e.amount_base);
    New { name: e.name.clone(), description: Some(e.date.to_string()), quantity: Decimal::ONE, unit: "pc".into(), unit_price: r.there(price, e.date), unit_cost: r.there(e.amount_base, e.date), ledger_account_id: e.ledger_account_id, ..Default::default() }
}

/// Drafts an invoice for a project's unbilled billable work. The work is claimed at once, so it can't end up on two invoices.
pub async fn from_work(tx: &mut Tx, b: &Work) -> Result<Value> {
    tx.who.need(Module::Finance, Access::Write)?;
    let mut ids = b.project_ids.clone(); ids.extend(b.project_id); let mut seen = std::collections::BTreeSet::new(); ids.retain(|p| seen.insert(*p));
    if ids.is_empty() || ids.len() > 50 { return field("project_id", "Choose a project, or up to 50 of one client"); }
    if b.ready { fixed::lock(tx, &ids).await?; }
    // One draft at a time for a project: whoever comes second sees what the first one took.
    let projects: Vec<(Uuid, String, Option<Uuid>, String)> = sqlx::query_as("select id, name, company_id, billing from projects where id = any($1) and deleted_at is null order by id for no key update").bind(&ids).fetch_all(&mut *tx.c).await?;
    let mut projects = projects; projects.sort_by(|a, b| (&a.1, a.0).cmp(&(&b.1, b.0)));
    if projects.len() != ids.len() { return field("project_id", "Choose a project"); }
    if let Some(p) = projects.iter().find(|p| p.2.is_none()) { return field("project_id", if projects.len() == 1 { "This project has no client to invoice".into() } else { format!("{} has no client to invoice", p.1) }); }
    if projects.iter().any(|p| p.2 != projects[0].2) { return field("project_ids", "These projects belong to different clients. Make one invoice for each client."); }
    if let Some(p) = projects.iter().find(|p| p.3 == "retainer") { return Err(Error::Conflict(if projects.len() == 1 { "This project is covered by a retainer, which invoices its own overage".into() } else { format!("{} is covered by a retainer, which invoices its own overage", p.1) })); }
    if b.from.zip(b.to).is_some_and(|(f, t)| t < f) { return field("to", "The end can't be before the start"); }
    let look = Look { ids: &ids, from: b.from, to: b.to, by: b.group_by.as_deref().unwrap_or("person"), approved: b.ready, lock: true };
    let mut entries = hours(tx, &look).await?; let mut expenses = if b.include_expenses { spent(tx, &look).await? } else { vec![] };
    let mut parts = vec![];
    if b.ready { for p in &projects { if p.3 != "time_materials" { entries.retain(|e| e.project_id != p.0); }
    if p.3 == "fixed" { parts.push((p.0, fixed::of(tx, p.0).await?.ready)); } } }
    if let Some(only) = &b.part_ids {
        entries.clear(); expenses.clear(); for p in &mut parts { p.1.retain(|x| x.part_id.is_some_and(|x| only.contains(&x))); }
        if parts.iter().flat_map(|p| &p.1).count() != only.iter().collect::<std::collections::BTreeSet<_>>().len() { return Err(Error::Conflict("Part of this isn’t reached yet, or it is on an invoice already. Look at the plan again.".into())); }
    }
    let mut caps = BTreeMap::new(); for p in &projects { if let Some(c) = caps::of(tx, p.0, true, None).await? { caps.insert(p.0, c); } }
    let how = |c: &caps::Capped| b.over_cap.unwrap_or(c.usual());
    for c in caps.values() {
        if how(c) == caps::Over::Bill && c.cap.cap_then == "not_billable" { return field("over_cap", format!("Nothing past the agreed maximum of {} is billed", c.cap.name)); }
    }
    if entries.is_empty() && expenses.is_empty() && parts.iter().all(|p| p.1.is_empty()) { return Err(Error::Conflict(if b.ready { "Nothing is ready to invoice here any more. It may just have been put on another draft.".into() } else { "There is no unbilled work in this period".into() })); }

    let made = crud::insert(tx, crud::resource("documents")?, json!({"kind": "invoice", "company_id": projects[0].2, "project_id": (projects.len() == 1).then_some(projects[0].0), "title": projects.iter().map(|p| p.1.as_str()).collect::<Vec<_>>().join(", ").chars().take(200).collect::<String>(), "design_id": b.design_id, "allow_over": (b.over_cap == Some(caps::Over::Bill)).then_some(true)})).await?;
    let made = id_of(&made)?;
    let d = load(tx, made).await?;
    if fx(tx, Some(&d.currency), d.issue_date).await?.is_none() { return no_rate("currency", &d.currency); }
    let rates = Rates::of(tx, &d.currency, d.fx_rate, entries.iter().map(|e| e.first).chain(expenses.iter().map(|e| e.date))).await?;
    let mut there = BTreeMap::new();
    for (p, c) in &caps {
        let t = caps::There::of(tx, &d.currency, d.fx_rate, &c.cap.currency).await?;
        if how(c) == caps::Over::Stop { caps::trim(c, &mut entries, &mut expenses, &rates, &t); }
        there.insert(*p, t);
    }
    if entries.is_empty() && expenses.is_empty() && parts.iter().all(|p| p.1.is_empty()) { return Err(Error::Conflict("Nothing more fits under the agreed maximum. Raise it, or say what to do with the work past it.".into())); }
    let tax: Decimal = sqlx::query_scalar("select rate from taxes where is_default and deleted_at is null order by created_at limit 1").fetch_optional(&mut *tx.c).await?.unwrap_or_default();

    // Several projects each get a heading of their own.
    let many = projects.len() > 1; let mut position = 0;
    for (pid, project, ..) in &projects {
        let put = |n: New| New { section: if many { Some(project.clone()) } else { n.section }, project_id: many.then_some(*pid), tax_rate: tax, ..n };
        for p in parts.iter().filter(|p| p.0 == *pid).flat_map(|p| &p.1) { position += 1; insert_line(tx, made, position, &put(New { name: p.name.clone(), quantity: Decimal::ONE, unit: "pc".into(), unit_price: p.amount, phase_id: p.phase_id, billing_part_id: p.part_id, ..Default::default() })).await?; }
        let cap = caps.get(pid); let hours = hour_lines(entries.iter().filter(|e| e.project_id == *pid), &rates, cap.is_some_and(|c| !c.phases.is_empty()));
        let off = match cap.filter(|c| how(c) == caps::Over::Deduct).zip(there.get(pid)) { Some((c, t)) => { let costs: Vec<New> = expenses.iter().filter(|e| c.cap.cap_expenses && e.project_id == *pid).map(|e| spent_line(e, &rates)).collect(); caps::taken_off(c, &hours.iter().map(|h| &h.0).chain(&costs).collect::<Vec<_>>(), t) } None => vec![] };
        for (line, on) in hours {
            position += 1; let line = insert_line(tx, made, position, &put(line)).await?;
            sqlx::query("update time_entries set document_line_id = $2, status = 'invoiced' where id = any($1)").bind(on).bind(line).execute(&mut *tx.c).await?;
        }
        for e in expenses.iter().filter(|e| e.project_id == *pid) {
            position += 1; let line = insert_line(tx, made, position, &put(spent_line(e, &rates))).await?;
            sqlx::query("update expenses set document_line_id = $2 where id = $1").bind(e.id).bind(line).execute(&mut *tx.c).await?;
        }
        for n in off { position += 1; insert_line(tx, made, position, &put(n)).await?; }
    }
    lines::recalc(tx, made, true).await?; super::orders::attach(tx, made).await?;
    crud::fetch(tx, crud::resource("documents")?, made).await
}
