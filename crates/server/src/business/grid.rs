//! A quote worked out as hours: roles or people down the side, weeks or phases across.
//!
//! What an hour is sold for and costs comes from the rates of the day each column begins. Saving turns the hours into lines, so the
//! document stays an ordinary one: a line per row, phase and price, each hours × price rounded to cents, and the grid adds up the lines.
//! Once a document is out, its grid shows the prices it went out with.
use super::{documents::{Doc, load, need_draft}, lines, rates::{self, Work}, util::*};
use crate::{ctx::{App, Ctx, Tx}, crud, error::{Error, Result, bad, field}};
use axum::{Json, Router, extract::Path, routing::get};
use chrono::{Datelike, Days, NaiveDate};
use keystead_core::{caps::{Access, Module}, money};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/documents/{id}/grid", get(show_h).put(put_h)) }

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)] #[serde(rename_all = "snake_case")] pub enum Unit { #[default] Week, Phase }
#[derive(Debug, Clone, Default, Serialize, Deserialize)] #[serde(default)]
pub struct Column { pub key: String, pub name: String, pub start_date: Option<NaiveDate>, pub end_date: Option<NaiveDate>, pub phase_id: Option<Uuid> }
#[derive(Debug, Clone, Default, Serialize, Deserialize)] #[serde(default)]
pub struct Row { pub key: String, pub job_role_id: Option<Uuid>, pub user_id: Option<Uuid>, /** The level asked for beside a role, or alone, while nobody is chosen. */ #[serde(skip_serializing_if = "Option::is_none")] pub job_level_id: Option<Uuid>, pub work_type_id: Option<Uuid>, /** What the client reads. */ pub label: Option<String>, /** Agreed price of an hour, whatever the rates say. */ pub price: Option<Decimal>,
    pub hours: BTreeMap<String, Decimal>, /** Price and cost of an hour per column, as last saved. */ pub rates: BTreeMap<String, (Decimal, Decimal)> }
#[derive(Debug, Clone, Default, Serialize, Deserialize)] #[serde(default)]
pub struct Grid { pub unit: Unit, pub start_date: Option<NaiveDate>, pub weeks: u32, pub columns: Vec<Column>, pub rows: Vec<Row> }

/// The grid a document was worked out with, also when it was converted from the quote that has it.
pub async fn of(tx: &mut Tx, doc: Uuid) -> Result<Option<Grid>> {
    let v: Option<Value> = sqlx::query_scalar("select g.grid from documents d join documents g on g.id in (d.id, d.source_id) and g.grid is not null where d.id = $1 order by g.id = d.id desc limit 1").bind(doc).fetch_optional(&mut *tx.c).await?;
    v.map(serde_json::from_value).transpose().map_err(|e| Error::Internal(e.into()))
}
fn day(d: NaiveDate, n: u64) -> NaiveDate { d.checked_add_days(Days::new(n)).unwrap_or(d) }

async fn check(tx: &mut Tx, d: &Doc, g: &mut Grid) -> Result<()> {
    if !matches!(d.kind.as_str(), "quote" | "order" | "contract") { return Err(Error::Conflict("Only quotes, orders and contracts are worked out in hours".into())); }
    if g.rows.len() > 100 { return field("rows", "At most 100 rows"); }
    if g.unit == Unit::Week {
        if g.weeks == 0 || g.weeks > 104 { return field("weeks", "Choose 1 to 104 weeks"); }
        let Some(s) = g.start_date else { return field("start_date", "Choose the first week") }; if !(1990..2200).contains(&s.year()) { return field("start_date", "Choose a date in this century"); }
        let s = s.week(chrono::Weekday::Mon).first_day(); g.start_date = Some(s);
        g.columns = (0..g.weeks).map(|i| { let a = day(s, u64::from(i) * 7); Column { key: (i + 1).to_string(), name: format!("Week {}", i + 1), start_date: Some(a), end_date: Some(day(a, 6)), phase_id: None } }).collect();
    } else {
        g.start_date = None; g.weeks = 0; if g.columns.is_empty() || g.columns.len() > 60 { return field("columns", "Use 1 to 60 phases"); }
        let mut seen = HashSet::new();
        for (i, c) in g.columns.iter_mut().enumerate() {
            c.name = c.name.trim().chars().take(200).collect(); if c.name.is_empty() { return field(&format!("columns.{i}.name"), "Give the phase a name"); }
            if c.key.is_empty() || c.key.len() > 40 || c.key.contains('|') { c.key = Uuid::new_v4().simple().to_string()[..8].into(); }
            if !seen.insert(c.key.clone()) { return field(&format!("columns.{i}.key"), "Two phases have the same key"); }
            if c.start_date.zip(c.end_date).is_some_and(|(a, z)| z < a) { return field(&format!("columns.{i}.end_date"), "The end can't be before the start"); }
            if let Some(p) = c.phase_id && !sqlx::query_scalar::<_, bool>("select exists (select 1 from project_phases where id = $1 and project_id = $2 and deleted_at is null)").bind(p).bind(d.project_id).fetch_one(&mut *tx.c).await? { return field(&format!("columns.{i}.phase_id"), "The phase belongs to another project"); }
        }
    }
    let keys: HashSet<&str> = g.columns.iter().map(|c| c.key.as_str()).collect(); let mut seen = HashSet::new();
    for (i, r) in g.rows.iter_mut().enumerate() {
        let at = |k: &str| format!("rows.{i}.{k}");
        if r.key.is_empty() || r.key.len() > 40 || r.key.contains('|') { r.key = Uuid::new_v4().simple().to_string()[..8].into(); }
        if !seen.insert(r.key.clone()) { return field(&at("key"), "Two rows have the same key"); }
        if r.user_id.is_some() == (r.job_role_id.is_some() || r.job_level_id.is_some()) { return field(&at("job_role_id"), "Choose a role or a person"); }
        for (id, sql, k) in [(r.user_id, "select exists (select 1 from memberships where user_id = $1 and org_id = cur_org())", "user_id"), (r.job_role_id, "select exists (select 1 from job_roles where id = $1 and deleted_at is null)", "job_role_id"), (r.job_level_id, "select exists (select 1 from job_levels where id = $1 and deleted_at is null)", "job_level_id"), (r.work_type_id, "select exists (select 1 from work_types where id = $1 and deleted_at is null)", "work_type_id")] {
            if let Some(id) = id && !sqlx::query_scalar::<_, bool>(sql).bind(id).fetch_one(&mut *tx.c).await? { return field(&at(k), "This isn't there any more"); }
        }
        r.label = r.label.take().map(|l| l.trim().chars().take(200).collect::<String>()).filter(|l| !l.is_empty()); if let Some(p) = &mut r.price { if *p < Decimal::ZERO || *p > Decimal::from(100_000_000) { return field(&at("price"), "Enter a price from 0"); } *p = money::round2(*p); }
        r.hours.retain(|k, h| keys.contains(k.as_str()) && !h.is_zero());
        for (k, h) in &mut r.hours { if *h < Decimal::ZERO || *h > Decimal::from(100_000) { return field(&at(&format!("hours.{k}")), "Enter hours from 0"); } *h = money::round2(*h); }
    }
    Ok(())
}
/// Price and cost per hour of every cell in the document's currency, by today's rates.
async fn price(tx: &mut Tx, d: &Doc, g: &mut Grid) -> Result<()> {
    let today = org(tx).await?.today; let mut asks = vec![]; let mut levels = vec![]; let mut cells = vec![];
    for (i, r) in g.rows.iter().enumerate() { for c in &g.columns { asks.push(Work { user: r.user_id, role: r.job_role_id, project: d.project_id, company: d.company_id, work_type: r.work_type_id, on: c.start_date.unwrap_or(today) }); levels.push(r.job_level_id); cells.push((i, c.key.clone())); } }
    for r in &mut g.rows { r.rates.clear(); } let got = rates::resolve_levels(tx, &asks, &levels).await?;
    for ((i, k), (bill, cost)) in cells.into_iter().zip(got) { let r = &mut g.rows[i]; let p = r.price.unwrap_or_else(|| money::round2(bill / d.fx_rate)); r.rates.insert(k, (p, money::round2(cost / d.fx_rate))); }
    Ok(())
}
#[derive(Default, Clone, Copy)] struct Sum { hours: Decimal, price: Decimal, cost: Decimal }
impl Sum {
    fn add(&mut self, o: Sum) { self.hours += o.hours; self.price += o.price; self.cost += o.cost; }
    fn json(self) -> Value { let m = self.price - self.cost; json!({"hours": num(self.hours), "price": num(self.price), "cost": num(self.cost), "margin": num(m), "margin_pct": (!self.price.is_zero()).then(|| num(money::round2(m / self.price * Decimal::ONE_HUNDRED)))}) }
}
fn num(d: Decimal) -> Value { money::json(d) }
/// What one line of the document will say.
struct Out<'a> { row: &'a Row, col: Option<&'a Column>, key: String, sum: Sum, price: Decimal, unit_cost: Decimal }
/// A row becomes a line per phase and price; weeks run together as long as the price stays. A cost that changes is averaged over the line.
fn out(g: &Grid) -> Vec<Out<'_>> {
    let mut all = vec![];
    let mut put = |r: &'_ Row, c: Option<usize>, cols: &[Column]| {
        let mut by: Vec<(Decimal, Sum)> = vec![];
        for c in cols { let Some(h) = r.hours.get(&c.key) else { continue }; let (p, k) = r.rates.get(&c.key).copied().unwrap_or_default(); let s = Sum { hours: *h, price: Decimal::ZERO, cost: h * k }; match by.iter_mut().find(|x| x.0 == p) { Some(x) => x.1.add(s), None => by.push((p, s)) } }
        for (n, (p, mut s)) in by.into_iter().enumerate() { let unit = (s.cost / s.hours).round_dp_with_strategy(4, rust_decimal::RoundingStrategy::MidpointAwayFromZero); s.price = money::round2(s.hours * p); s.cost = money::round2(s.hours * unit); all.push((r.key.clone(), c, n, p, unit, s)); }
    };
    if g.unit == Unit::Week { for r in &g.rows { put(r, None, &g.columns); } } else { for (i, c) in g.columns.iter().enumerate() { for r in &g.rows { put(r, Some(i), std::slice::from_ref(c)); } } }
    all.into_iter().filter_map(|(k, c, n, price, unit_cost, sum)| { let row = g.rows.iter().find(|r| r.key == k)?; let col = c.map(|c| &g.columns[c]); Some(Out { row, col, key: format!("{k}|{}|{n}", col.map_or("", |c| &c.key)), sum, price, unit_cost }) }).collect()
}

async fn names(tx: &mut Tx, g: &Grid) -> Result<HashMap<Uuid, (String, Option<String>)>> {
    let users: Vec<Uuid> = g.rows.iter().filter_map(|r| r.user_id).collect(); let roles: Vec<Uuid> = g.rows.iter().flat_map(|r| [r.job_role_id, r.job_level_id]).flatten().collect();
    let got: Vec<(Uuid, String, Option<String>)> = sqlx::query_as("select u.id, u.name, r.name from users u left join people_profiles p on p.user_id = u.id and p.deleted_at is null left join job_roles r on r.id = p.job_role_id and r.deleted_at is null where u.id = any($1) union all select id, name, name from job_roles where id = any($2) union all select id, name, name from job_levels where id = any($2)").bind(users).bind(roles).fetch_all(&mut *tx.c).await?;
    Ok(got.into_iter().map(|(i, n, r)| (i, (n, r))).collect())
}
fn who(r: &Row) -> Uuid { r.user_id.or(r.job_role_id).or(r.job_level_id).unwrap_or_default() }

async fn show(tx: &mut Tx, doc: Uuid) -> Result<Value> {
    let d = super::documents::peek(tx, doc).await?; let draft = d.status == "draft"; let version = lines::version(tx, doc).await?;
    let own: Option<Value> = sqlx::query_scalar("select grid from documents where id = $1").bind(doc).fetch_one(&mut *tx.c).await?;
    let base = json!({"can_change": draft && tx.who.can(Module::Finance, Access::Write) && matches!(d.kind.as_str(), "quote" | "order" | "contract"), "currency": d.currency, "discount_pct": num(d.discount_pct), "lines_version": version});
    let mut v = match own { None => json!({"unit": Value::Null, "columns": [], "rows": []}), Some(g) => {
        let mut g: Grid = serde_json::from_value(g).map_err(|e| Error::Internal(e.into()))?; let saved = g.clone();
        if draft { price(tx, &d, &mut g).await?; }
        let moved = g.rows.iter().zip(&saved.rows).any(|(a, b)| a.hours.keys().any(|k| a.rates.get(k) != b.rates.get(k)));
        let names = names(tx, &g).await?; let ls = out(&g); let mut total = Sum::default(); let mut rows = vec![];
        for r in &g.rows {
            let mut s = Sum::default(); for l in ls.iter().filter(|l| l.row.key == r.key) { s.add(l.sum); } total.add(s); let n = names.get(&who(r));
            let mut j = json!({"key": r.key, "job_role_id": r.job_role_id, "job_level_id": r.job_level_id, "user_id": r.user_id, "work_type_id": r.work_type_id, "label": r.label, "price": r.price.map(num), "name": n.map(|n| &n.0), "says": said(r, n, &names), "level": level(r, &names), "hours": r.hours.iter().map(|(k, h)| (k.clone(), num(*h))).collect::<serde_json::Map<_, _>>(),
                "rates": r.rates.iter().map(|(k, (p, c))| (k.clone(), json!({"price": num(*p), "cost": num(*c)}))).collect::<serde_json::Map<_, _>>(), "no_price": r.hours.keys().any(|k| r.rates.get(k).is_none_or(|x| x.0.is_zero())), "no_cost": r.hours.keys().any(|k| r.rates.get(k).is_none_or(|x| x.1.is_zero()))});
            j["total"] = s.json(); rows.push(j);
        }
        let cols: Vec<Value> = g.columns.iter().map(|c| { let mut s = Sum::default(); for r in &g.rows { if let Some(h) = r.hours.get(&c.key) { let (p, k) = r.rates.get(&c.key).copied().unwrap_or_default(); s.add(Sum { hours: *h, price: money::round2(h * p), cost: money::round2(h * k) }); } } let mut j = json!(c); j["total"] = s.json(); j }).collect();
        let net = Sum { price: money::net_of(total.price, d.discount_pct).unwrap_or(total.price), ..total };
        // Somebody may have changed a line by hand since.
        let there: Vec<(String, Decimal, Decimal)> = sqlx::query_as("select grid_key, quantity, unit_price from document_lines where document_id = $1 and grid_key is not null and deleted_at is null").bind(doc).fetch_all(&mut *tx.c).await?; let was = out(&saved);
        let in_step = there.len() == was.len() && was.iter().all(|w| there.iter().any(|t| t.0 == w.key && t.1 == w.sum.hours && t.2 == w.price));
        json!({"unit": g.unit, "start_date": g.start_date, "weeks": (g.unit == Unit::Week).then_some(g.weeks), "columns": cols, "rows": rows, "total": total.json(), "net": net.json(), "rates_changed": moved, "lines_changed": !in_step})
    } };
    if let (Some(o), Value::Object(b)) = (v.as_object_mut(), base) { o.extend(b); } Ok(v)
}
/// What the client reads: the name given, else the role, else the person.
fn level<'a>(r: &Row, names: &'a HashMap<Uuid, (String, Option<String>)>) -> Option<&'a String> { r.job_level_id.and_then(|l| names.get(&l)).map(|n| &n.0) }
fn said(r: &Row, n: Option<&(String, Option<String>)>, names: &HashMap<Uuid, (String, Option<String>)>) -> String {
    // "Senior Developer" beside "Junior Developer": without the level two lines would read the same.
    if let (None, Some(_), Some(l), Some(n)) = (&r.label, r.job_role_id, level(r, names), n) { return format!("{l} {}", n.0); }
    r.label.clone().or_else(|| n.map(|n| n.1.clone().unwrap_or_else(|| n.0.clone()))).unwrap_or_else(|| "Hours".into())
}

async fn show_h(ctx: Ctx, Path(doc): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; tx.who.need(Module::Finance, Access::Read)?; Ok(Json(show(&mut tx, doc).await?)) }
#[derive(Deserialize)] struct Put { #[serde(flatten)] grid: Grid, lines_version: Option<String> }
/// Saves the grid and writes its lines. Without rows the grid and its lines are taken away; other lines are never touched.
async fn put_h(ctx: Ctx, Path(doc): Path<Uuid>, Json(b): Json<Put>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Finance, Access::Write)?; let d = load(&mut tx, doc).await?; need_draft(&d)?;
    if b.lines_version.is_some() && b.lines_version != Some(lines::version(&mut tx, doc).await?) { return Err(Error::Conflict("Someone else changed this document while you were editing".into())); }
    let mut g = b.grid; let empty = g.rows.is_empty(); if !empty { check(&mut tx, &d, &mut g).await?; price(&mut tx, &d, &mut g).await?; }
    let names = names(&mut tx, &g).await?; let ls = if empty { vec![] } else { out(&g) }; if ls.len() > 900 { return bad("This makes too many lines. Use fewer rows or phases."); }
    let have: Vec<(Uuid, Option<String>)> = sqlx::query_as("select id, grid_key from document_lines where document_id = $1 and deleted_at is null order by position, created_at, id").bind(doc).fetch_all(&mut *tx.c).await?;
    let first = have.iter().position(|h| h.1.is_some()).unwrap_or(have.len());
    let mut rows: Vec<Value> = have[..first].iter().map(|h| json!({"id": h.0})).collect(); let from = rows.len();
    for l in &ls {
        let mut v = json!({"name": said(l.row, names.get(&who(l.row)), &names), "quantity": l.sum.hours.to_string(), "unit": "h", "hours": l.sum.hours.to_string(), "unit_price": l.price.to_string(), "unit_cost": l.unit_cost.to_string(), "job_role_id": l.row.job_role_id});
        if let Some(c) = l.col { v["section"] = json!(c.name); if d.project_id.is_some() { v["phase_id"] = json!(c.phase_id); } }
        // Text, tax and discount somebody gave this line stay.
        if let Some(h) = have.iter().find(|h| h.1.as_deref() == Some(&l.key)) { v["id"] = json!(h.0); }
        rows.push(v);
    }
    rows.extend(have[first..].iter().filter(|h| h.1.is_none()).map(|h| json!({"id": h.0})));
    lines::replace(&mut tx, doc, rows).await?;
    for (i, l) in ls.iter().enumerate() { sqlx::query("update document_lines set grid_key = $3 where document_id = $1 and position = $2 and deleted_at is null").bind(doc).bind((from + i + 1) as f64).bind(&l.key).execute(&mut *tx.c).await?; }
    drop(ls); sqlx::query("update documents set grid = $2, updated_at = now() where id = $1").bind(doc).bind((!empty).then(|| json!(g))).execute(&mut *tx.c).await?;
    let v = show(&mut tx, doc).await?; tx.commit().await?; Ok(Json(v))
}

/// Books the hours on a new project, `shift` days later than planned. A role that needs more than eight hours a day is asked for as several people.
pub async fn book(tx: &mut Tx, g: &Grid, project: Uuid, shift: i64) -> Result<usize> {
    tx.who.need(Module::Resourcing, Access::Write)?;
    let work: Vec<i32> = sqlx::query_scalar("select workdays from orgs where id = cur_org()").fetch_one(&mut *tx.c).await?; let mut made = 0;
    let mut spans = HashMap::new();
    for c in &g.columns {
        if !g.rows.iter().any(|r| r.hours.contains_key(&c.key)) { continue; }
        let (Some(a), Some(z)) = (c.start_date, c.end_date) else { return Err(Error::Conflict(format!("Give “{}” a first and a last day, or start the project without bookings", c.name))) };
        let move_ = |d: NaiveDate| d.checked_add_signed(chrono::TimeDelta::days(shift)).unwrap_or(d); let (a, z) = (move_(a), move_(z));
        let all: Vec<NaiveDate> = a.iter_days().take_while(|d| *d <= z).collect(); let on: Vec<NaiveDate> = all.iter().copied().filter(|d| work.contains(&(d.weekday().number_from_monday() as i32))).collect(); let on = if on.is_empty() { all } else { on };
        spans.insert(c.key.as_str(), (on[0], on[on.len() - 1], Decimal::from(on.len())));
    }
    for r in &g.rows {
        // Neighbouring weeks with the same load become one booking.
        let mut runs: Vec<(NaiveDate, NaiveDate, Decimal)> = vec![]; let mut last = None;
        for (i, c) in g.columns.iter().enumerate() {
            let Some(h) = r.hours.get(&c.key) else { continue }; let (a, z, n) = spans[c.key.as_str()]; let per = (h / n).round_dp(4);
            match runs.last_mut() { Some(x) if g.unit == Unit::Week && last == Some(i.wrapping_sub(1)) && x.2 == per && !work.is_empty() => x.1 = z, _ => runs.push((a, z, per)) } last = Some(i);
        }
        for (a, z, per) in runs {
            let people = if r.user_id.is_some() || per <= Decimal::from(8) { Decimal::ONE } else { (per / Decimal::from(8)).ceil() }; let each = (per / people).round_dp(4);
            if each > Decimal::from(24) { return Err(Error::Conflict(format!("{} would work more than 24 hours a day from {a}", names(tx, g).await?.get(&who(r)).map_or("Somebody", |n| n.0.as_str())))); }
            if each.is_zero() { continue; }
            let mut n = Decimal::ZERO; while n < people { crud::insert(tx, crud::resource("bookings")?, json!({"user_id": r.user_id, "job_role_id": r.job_role_id, "project_id": project, "start_date": a, "end_date": z, "hours_per_day": each.to_string()})).await?; made += 1; n += Decimal::ONE; if made > 2000 { return bad("This makes too many bookings"); } }
        }
    }
    Ok(made)
}
/// People planned on it join the project; where work is billed by time, at the price the client agreed to.
pub async fn join(tx: &mut Tx, g: &Grid, project: Uuid, by_time: bool) -> Result<()> {
    let mut done = HashSet::new();
    for r in &g.rows {
        let Some(u) = r.user_id.filter(|u| !r.hours.is_empty() && done.insert(*u)) else { continue };
        let prices: HashSet<Decimal> = g.rows.iter().filter(|x| x.user_id == Some(u)).flat_map(|x| x.hours.keys().filter_map(|k| x.rates.get(k).map(|p| p.0))).collect();
        let price = prices.iter().next().filter(|_| by_time && prices.len() == 1); crud::insert(tx, crud::resource("project_members")?, json!({"project_id": project, "user_id": u, "bill_rate": price.map(|p| p.to_string())})).await?;
    }
    Ok(())
}
