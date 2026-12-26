//! Orders clients send us: a number, an amount and a period that invoices draw from.
//!
//! What was drawn is worked out from the invoices themselves. Whoever sends an invoice holds the order's row, so two can't take the same money.
use super::{caps, documents::Doc, util::*};
use crate::{ctx::{App, Ctx, Tx, Who}, error::{Error, Result, field}};
use axum::{Json, Router, extract::Query, routing::get};
use chrono::{Days, NaiveDate};
use keystead_core::{caps::{Access, Module}, money};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/client-orders", get(list_h)) }

#[derive(Debug, Clone, sqlx::FromRow)]
struct Order { id: Uuid, company_id: Uuid, number: String, title: Option<String>, amount: Decimal, currency: String, start_date: Option<NaiveDate>, end_date: Option<NaiveDate>, status: String, project_ids: Vec<Uuid>, owner_id: Option<Uuid>, levels: Value, warn_days: i32, note: Option<String>, told: i32, told_end: Option<NaiveDate>, client: String, issued: Decimal, drafts: Decimal }
const ORDER: &str = "select o.id, o.company_id, o.number, o.title, o.amount, coalesce(o.currency, (select base_currency from orgs where id = o.org_id)) as currency, o.start_date, o.end_date, o.status, o.project_ids, o.owner_id, o.levels, o.warn_days, o.note, o.told, o.told_end, c.name as client,
    coalesce((select sum(net) from order_drawn(o.id) where issued), 0) as issued, coalesce((select sum(net) from order_drawn(o.id) where not issued), 0) as drafts from client_orders o join companies c on c.id = o.company_id where o.deleted_at is null";
impl Order {
    fn drawn(&self) -> Decimal { self.issued + self.drafts }
    fn pct(&self) -> Decimal { if self.amount.is_zero() { if self.drawn() > Decimal::ZERO { Decimal::ONE_HUNDRED } else { Decimal::ZERO } } else { money::round2(self.drawn() / self.amount * Decimal::ONE_HUNDRED) } }
    fn on(&self, day: NaiveDate) -> bool { self.start_date.is_none_or(|s| s <= day) && self.end_date.is_none_or(|e| day <= e) }
    fn level(&self) -> i32 { let p = self.pct(); self.levels.as_array().into_iter().flatten().filter_map(Value::as_i64).filter(|l| Decimal::from(*l) <= p).max().unwrap_or(0) as i32 }
}

pub async fn before_write(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    currency(b, "currency")?; range(b, "amount", 0, 999_999_999_999)?; in_order(b, old, "start_date", "end_date")?; caps::levels(b, "levels")?; range(b, "warn_days", 0, 365)?;
    if let Some(n) = text(b, "number").map(|n| n.trim().to_string()) { if n.is_empty() { return field("number", "Enter the order's number"); } b.insert("number".into(), n.into()); }
    if old.is_none() {
        if text(b, "currency").is_none_or(str::is_empty) { let c: Option<String> = match b.get("company_id").and_then(id) { Some(c) => sqlx::query_scalar("select nullif(currency, '') from companies where id = $1").bind(c).fetch_optional(&mut *tx.c).await?.flatten(), None => None }; b.insert("currency".into(), c.unwrap_or(org(tx).await?.base).into()); }
        if b.get("owner_id").is_none_or(Value::is_null) { b.insert("owner_id".into(), json!(tx.who.user)); }
        b.retain(|k, v| !(matches!(k.as_str(), "status" | "project_ids" | "levels" | "warn_days") && v.is_null()));
    }
    let company = id(after(b, old, "company_id"));
    if let Some(o) = old && let Some(o) = id(&o["id"]) && ["company_id", "currency"].iter().any(|k| changes(b, old, k)) {
        let used: bool = sqlx::query_scalar("select exists (select 1 from documents where client_order_id = $1 and deleted_at is null and status <> 'void')").bind(o).fetch_one(&mut *tx.c).await?; if used { return Err(Error::Conflict("Invoices draw from this order, so its client and currency are fixed".into())); }
    }
    if changes(b, old, "project_ids") || (old.is_some() && changes(b, old, "company_id")) {
        let mut ids: Vec<Uuid> = after(b, old, "project_ids").as_array().into_iter().flatten().filter_map(id).collect(); ids.sort(); ids.dedup();
        let known: i64 = sqlx::query_scalar("select count(*) from projects where id = any($1) and company_id = $2 and deleted_at is null").bind(&ids).bind(company).fetch_one(&mut *tx.c).await?;
        if known != ids.len() as i64 { return field("project_ids", "Choose projects of this client"); } b.insert("project_ids".into(), json!(ids));
    }
    if let Some(n) = text(b, "number") { let twice: bool = sqlx::query_scalar("select exists (select 1 from client_orders where company_id = $1 and lower(number) = lower($2) and id is distinct from $3 and deleted_at is null)").bind(company).bind(n).bind(old.and_then(|o| id(&o["id"]))).fetch_one(&mut *tx.c).await?; if twice { return field("number", "This client has an order with this number already"); } }
    if changes(b, old, "amount") || changes(b, old, "levels") { b.insert("told".into(), json!(0)); }
    Ok(())
}
pub async fn before_delete(tx: &mut Tx, order: Uuid) -> Result<()> {
    let used: bool = sqlx::query_scalar("select exists (select 1 from documents where client_order_id = $1 and deleted_at is null and status <> 'void')").bind(order).fetch_one(&mut *tx.c).await?;
    if used { Err(Error::Conflict("Invoices draw from this order. Close it instead.".into())) } else { Ok(()) }
}

/// Keeps a document and its order together: same client, and a project the order is for.
pub async fn on_document(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    let Some(order) = id(after(b, old, "client_order_id")) else { return Ok(()) }; let given = changes(b, old, "client_order_id"); if !given && !["company_id", "project_id"].iter().any(|k| changes(b, old, k)) { return Ok(()); }
    if given && !matches!(text_of(after(b, old, "kind")), "invoice" | "prepayment_invoice" | "credit_note") { return field("client_order_id", "Only invoices draw from a client's order"); }
    let row: Option<(Uuid, Vec<Uuid>, String)> = sqlx::query_as("select company_id, project_ids, status from client_orders where id = $1 and deleted_at is null").bind(order).fetch_optional(&mut *tx.c).await?; let Some((company, projects, status)) = row else { return field("client_order_id", "Choose an order of this client") };
    let fits = id(after(b, old, "company_id")) == Some(company) && id(after(b, old, "project_id")).is_none_or(|p| projects.is_empty() || projects.contains(&p));
    if fits && !(given && status == "closed" && after(b, old, "kind") != "credit_note") { return Ok(()); }
    if !given { b.insert("client_order_id".into(), Value::Null); return Ok(()); }
    field("client_order_id", if status == "closed" { "This order is closed" } else if id(after(b, old, "company_id")) != Some(company) { "This order is from another client" } else { "This order is for other projects" })
}
fn text_of(v: &Value) -> &str { v.as_str().unwrap_or_default() }

/// Gives a new invoice the order it belongs to: open on its date, for its projects, with room for it. The one that ends first goes first.
pub async fn attach(tx: &mut Tx, doc: Uuid) -> Result<()> {
    type Head = (Option<Uuid>, Option<Uuid>, NaiveDate, String, Vec<Uuid>, bool); let (has, company, on, kind, projects, some_without): Head = sqlx::query_as("select d.client_order_id, d.company_id, d.issue_date, d.kind, coalesce(array_agg(distinct coalesce(l.project_id, d.project_id)) filter (where coalesce(l.project_id, d.project_id) is not null), '{}'), coalesce(bool_or(coalesce(l.project_id, d.project_id) is null), false) from documents d left join document_lines l on l.document_id = d.id and l.deleted_at is null where d.id = $1 group by d.id").bind(doc).fetch_one(&mut *tx.c).await?;
    if has.is_some() || company.is_none() || !matches!(kind.as_str(), "invoice" | "prepayment_invoice") { return Ok(()); }
    let open: Vec<Order> = sqlx::query_as(&format!("{ORDER} and o.company_id = $1 and o.status = 'active' order by o.project_ids = '{{}}', o.end_date nulls last, o.created_at")).bind(company).fetch_all(&mut *tx.c).await?;
    let fits: Vec<&Order> = open.iter().filter(|o| o.on(on) && (o.project_ids.is_empty() || (!some_without && projects.iter().all(|p| o.project_ids.contains(p))))).collect();
    let mut best = None;
    for o in &fits { sqlx::query("update documents set client_order_id = $2 where id = $1").bind(doc).bind(o.id).execute(&mut *tx.c).await?; let net = mine(tx, o.id, doc).await?; if o.drawn() + net <= o.amount { best = Some(o.id); break; } }
    // None has room for all of it: the first with anything left, so whoever sends it is told.
    let best = best.or_else(|| fits.iter().find(|o| o.drawn() < o.amount).map(|o| o.id)); sqlx::query("update documents set client_order_id = $2 where id = $1").bind(doc).bind(best).execute(&mut *tx.c).await?; Ok(())
}
async fn mine(tx: &mut Tx, order: Uuid, doc: Uuid) -> Result<Decimal> { Ok(sqlx::query_scalar("select coalesce(sum(net), 0) from order_drawn($1) where document_id = $2").bind(order).bind(doc).fetch_one(&mut *tx.c).await?) }

/// What speaks against drawing this document from its order.
pub async fn trouble(tx: &mut Tx, d: &Doc, lock: bool) -> Result<Option<String>> {
    let a = aside(tx).await?; let r = everywhere(tx, d, lock).await; let b = back(tx, a).await; let said = r?; b?; let Some(said) = said else { return Ok(None) };
    Ok(Some(if let Some(o) = d.client_order_id && in_sight(tx, "client_orders", o).await? { said } else { "This doesn’t fit the client’s order it draws from".into() }))
}
async fn everywhere(tx: &mut Tx, d: &Doc, lock: bool) -> Result<Option<String>> {
    let Some(order) = d.client_order_id.filter(|_| matches!(d.kind.as_str(), "invoice" | "prepayment_invoice")) else { return Ok(None) };
    if lock { sqlx::query("select 1 from client_orders where id = $1 for no key update").bind(order).execute(&mut *tx.c).await?; }
    let Some(o): Option<Order> = sqlx::query_as(&format!("{ORDER} and o.id = $1")).bind(order).fetch_optional(&mut *tx.c).await? else { return Ok(None) };
    if o.status == "closed" { return Ok(Some(format!("Order {} is closed", o.number))); }
    if !o.on(d.issue_date) { return Ok(Some(match (o.start_date, o.end_date) { (_, Some(e)) if d.issue_date > e => format!("Order {} ended on {e}", o.number), (Some(s), _) => format!("Order {} starts on {s}", o.number), _ => String::new() })); }
    let here = mine(tx, order, d.id).await?; let others: Decimal = sqlx::query_scalar("select coalesce(sum(net), 0) from order_drawn($1) where issued and document_id <> $2").bind(order).bind(d.id).fetch_one(&mut *tx.c).await?;
    let over = others + here - o.amount; Ok((over > Decimal::ZERO && here > Decimal::ZERO).then(|| format!("This goes {over} {} over order {}", o.currency, o.number)))
}
pub async fn check(tx: &mut Tx, d: &Doc, allowed: bool) -> Result<()> { match trouble(tx, d, true).await? { Some(t) if !allowed => field("allow_over", format!("{t}. Choose another order, or allow it for this invoice.")), _ => Ok(()) } }
/// Open orders this invoice could draw from while it names none.
pub async fn unnamed(tx: &mut Tx, d: &Doc) -> Result<Vec<String>> {
    if d.client_order_id.is_some() || !matches!(d.kind.as_str(), "invoice" | "prepayment_invoice") { return Ok(vec![]); }
    Ok(sqlx::query_scalar("select number from client_orders where company_id = $1 and status = 'active' and deleted_at is null and (project_ids = '{}' or $2 is null or $2 = any(project_ids)) and coalesce(start_date, $3) <= $3 and coalesce(end_date, $3) >= $3 order by end_date nulls last limit 5").bind(d.company_id).bind(d.project_id).bind(d.issue_date).fetch_all(&mut *tx.c).await?)
}

#[derive(Default, Deserialize)] #[serde(default)] struct Q { id: Option<Uuid>, company_id: Option<Uuid>, project_id: Option<Uuid>, /** Only those still open. */ open: bool }
/// Orders with what was drawn from them. One asked for by id comes with its invoices.
async fn list_h(ctx: Ctx, Query(q): Query<Q>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Finance, Access::Read)?; let today = org(&mut tx).await?.today;
    let rows: Vec<Order> = sqlx::query_as(&format!("{ORDER} and ($1::uuid is null or o.id = $1) and ($2::uuid is null or o.company_id = $2) and ($3::uuid is null or $3 = any(o.project_ids) or o.project_ids = '{{}}' and o.company_id = (select company_id from projects where id = $3)) and (not $4 or o.status = 'active') order by o.status, o.end_date nulls last, c.name, o.number limit 1000")).bind(q.id).bind(q.company_id).bind(q.project_id).bind(q.open).fetch_all(&mut *tx.c).await?;
    let mut out = vec![];
    for o in rows {
        let names: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', id, 'name', name) from projects where id = any($1) and deleted_at is null order by name").bind(&o.project_ids).fetch_all(&mut *tx.c).await?;
        let mut v = json!({"id": o.id, "number": o.number, "title": o.title, "company_id": o.company_id, "company_name": o.client, "currency": o.currency, "amount": o.amount, "drawn": o.issued, "drafts": o.drafts, "left": o.amount - o.issued, "used_pct": o.pct(), "start_date": o.start_date, "end_date": o.end_date, "days_left": o.end_date.map(|e| (e - today).num_days()), "status": o.status,
            "ends_soon": o.status == "active" && o.end_date.is_some_and(|e| today + Days::new(o.warn_days.max(0) as u64) >= e), "level": o.level(), "levels": o.levels, "warn_days": o.warn_days, "projects": names, "owner_id": o.owner_id, "note": o.note});
        if q.id.is_some() { v["documents"] = json!(sqlx::query_scalar::<_, Value>("select jsonb_build_object('id', d.id, 'number', d.number, 'title', d.title, 'kind', d.kind, 'status', d.status, 'issue_date', d.issue_date, 'net', x.net, 'issued', x.issued) from order_drawn($1) x join documents d on d.id = x.document_id order by d.issue_date desc, d.created_at desc").bind(o.id).fetch_all(&mut *tx.c).await?); }
        out.push(v);
    }
    Ok(Json(json!({"total": out.len(), "can_change": tx.who.can(Module::Finance, Access::Write), "data": out})))
}

/// Tells whoever looks after an order when it runs low or is about to end, once for each level and end date.
pub async fn warn_due(app: &App) -> Result<usize> {
    let due: Vec<(Uuid, Uuid)> = { let mut all = Tx::all_orgs(&app.pool).await?; sqlx::query_as("select o.org_id, o.id from client_orders o where o.deleted_at is null and o.status = 'active' and (o.checked_at is null or o.checked_at < now() - interval '1 hour' or exists (select 1 from documents d where d.client_order_id = o.id and d.updated_at > o.checked_at)) limit 500").fetch_all(&mut *all).await? }; let mut told = 0;
    for (org, id) in due {
        let r = async { let mut tx = Tx::begin(&app.pool, Who::system(org, "system")).await?; let n = warn(&mut tx, id).await?; tx.commit().await?; Ok::<_, Error>(n) }.await;
        match r { Ok(n) => told += n, Err(e) => tracing::error!(%org, order = %id, error = ?e, "checking a client's order failed") }
    }
    Ok(told)
}
async fn warn(tx: &mut Tx, order: Uuid) -> Result<usize> {
    if sqlx::query("select 1 from client_orders where id = $1 for no key update skip locked").bind(order).fetch_optional(&mut *tx.c).await?.is_none() { return Ok(0); }
    let Some(o): Option<Order> = sqlx::query_as(&format!("{ORDER} and o.id = $1")).bind(order).fetch_optional(&mut *tx.c).await? else { return Ok(0) }; let today = org(tx).await?.today; let level = o.level();
    let ends = o.end_date.filter(|e| today + Days::new(o.warn_days.max(0) as u64) >= *e && *e >= today && o.told_end != Some(*e));
    sqlx::query("update client_orders set told = $2, told_end = coalesce($3, told_end), checked_at = now() where id = $1").bind(order).bind(level).bind(ends).execute(&mut *tx.c).await?;
    let mut say = vec![]; if level > o.told { say.push(format!("Order {} of {}: {}% is used", o.number, o.client, o.pct().floor().normalize())); }
    if let Some(e) = ends { say.push(format!("Order {} of {} ends on {e}", o.number, o.client)); }
    if say.is_empty() { return Ok(0); }
    let owner: Option<Uuid> = sqlx::query_scalar("select user_id from memberships where org_id = cur_org() and user_id = $1 and active").bind(o.owner_id).fetch_optional(&mut *tx.c).await?;
    let to: Vec<Uuid> = match owner { Some(u) => vec![u], None => sqlx::query_scalar("select user_id from memberships where org_id = cur_org() and active and role in ('owner','admin')").fetch_all(&mut *tx.c).await? };
    for u in to { for t in &say { notify(tx, u, "alert", t, None, ("client_order", order), &format!("/invoices?tab=orders&order={order}")).await?; } }
    Ok(say.len())
}
