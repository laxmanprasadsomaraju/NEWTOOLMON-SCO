//! Commission: rules say who earns what on which sales, open amounts follow from invoices and payments, and a statement
//! settles them. What is settled never changes; a payment taken back or an invoice voided later is a correction on the next one.
use super::{papers::{self, Cell, Listing, Sheet}, util::*};
use crate::{ctx::{App, Ctx, Tx}, error::{Error, Result, field, not_found}, security};
use axum::{Json, Router, extract::{Path, Query}, http::StatusCode, response::Response, routing::{get, put}};
use chrono::NaiveDate;
use keystead_core::caps::{Access, Module};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new().route("/commission", get(open_h)).route("/commission/rules", get(rules_h).post(add_rule_h)).route("/commission/rules/{id}", put(set_rule_h).delete(drop_rule_h))
        .route("/commission/statements", get(list_h).post(settle_h)).route("/commission/statements/{id}", get(one_h).patch(paid_h).delete(undo_h)).route("/commission/statements/{id}/file", get(file_h))
}
fn sees(tx: &Tx) -> bool { tx.who.manages() && tx.who.can(Module::Finance, Access::Read) }
fn see(tx: &Tx) -> Result<()> { tx.who.need(Module::Finance, Access::Read)?; if tx.who.manages() { Ok(()) } else { Err(Error::Forbidden("Only managers see everybody's commission".into())) } }
fn change(tx: &Tx) -> Result<()> { see(tx)?; tx.who.need(Module::Finance, Access::Write)?; tx.who.act("money") }

#[derive(Debug, Serialize, sqlx::FromRow)]
struct Entry { user_id: Uuid, person: String, who: String, source_id: Uuid, document_id: Uuid, kind: String, #[serde(rename = "date")] on_: NaiveDate, number: Option<String>, client: Option<String>, rule: Option<String>, of: String, base: Decimal, rate: Decimal, amount: Decimal }
/// One rule counts per document and role: the person's own before everybody's, by the day of the invoice. A sale is earned
/// once, also when its owner or the rule changes afterwards.
const OPEN: &str = "with doc as (select d.*, case when d.kind = 'credit_note' then -1 else 1 end as sign, (d.subtotal - d.cost_total) * d.fx_rate as margin_base, c.name as client, c.owner_id as client_owner, l.owner_id as deal_owner
      from documents d left join companies c on c.id = d.company_id left join projects p on p.id = d.project_id left join deals l on l.id = coalesce(d.deal_id, p.deal_id)
      where d.kind in ('invoice','prepayment_invoice','credit_note') and d.status not in ('draft','pending_approval','approved','void') and d.deleted_at is null and d.total <> 0),
    event as (select d.id as source_id, d.id as document_id, d.kind, d.issue_date as on_, d.number, d.client, round(d.sign * d.subtotal_base, 2) as net, round(d.sign * d.margin_base, 2) as margin from doc d
      union all select p.id, d.id, case when d.kind = 'credit_note' then 'refund' else 'payment' end, p.date, d.number, d.client, round(d.sign * d.subtotal_base * p.amount / d.total, 2), round(d.sign * d.margin_base * p.amount / d.total, 2)
      from payments p join doc d on d.id = p.document_id where p.deleted_at is null and p.credit_note_id is null),
    seller as (select d.id, d.issue_date, w.who, w.user_id from doc d cross join lateral (values ('deal_owner', d.deal_owner), ('client_owner', d.client_owner), ('invoice_owner', d.owner_id)) w (who, user_id) where w.user_id is not null),
    pick as (select distinct on (s.id, s.who) s.id, s.who, s.user_id, r.name as rule, r.earned, r.of, r.rate from seller s join commission_rules r on r.who = s.who and (r.user_id is null or r.user_id = s.user_id) and r.deleted_at is null and s.issue_date >= r.starts_on and (r.ends_on is null or s.issue_date <= r.ends_on)
      order by s.id, s.who, r.user_id is null, r.starts_on desc, r.created_at desc),
    settled as (select l.user_id, l.who, l.source_id, l.document_id, l.of, l.rate, max(l.number) as number, max(l.client) as client, max(l.rule) as rule, sum(l.base) as base, sum(l.amount) as amount from commission_lines l where l.deleted_at is null group by 1, 2, 3, 4, 5, 6),
    fresh as (select k.user_id, k.who, e.source_id, e.document_id, e.kind, e.on_, e.number, e.client, k.rule, k.of, k.rate, case k.of when 'net' then e.net else e.margin end as base from pick k join event e on e.document_id = k.id and (e.source_id = e.document_id) = (k.earned = 'invoiced')
      where e.on_ <= $1 and not exists (select 1 from settled s where s.who = k.who and s.document_id = e.document_id and (s.source_id = e.source_id or (s.source_id = s.document_id) <> (e.source_id = e.document_id)))),
    entry as (select user_id, who, source_id, document_id, kind, on_, number, client, rule, of, rate, base, round(base * rate / 100, 2) as amount from fresh
      union all select s.user_id, s.who, s.source_id, s.document_id, 'correction', least(org_today(), $1), s.number, s.client, s.rule, s.of, s.rate, x.now - s.base, round(x.now * s.rate / 100, 2) - s.amount
        from settled s left join event e on e.source_id = s.source_id cross join lateral (select coalesce(case s.of when 'net' then e.net else e.margin end, 0) as now) x where x.now <> s.base)
    select e.*, u.name as person from entry e join users u on u.id = e.user_id where e.amount <> 0 and ($2::uuid is null or e.user_id = $2) order by u.name, u.id, e.on_, e.number, e.who, e.source_id";
async fn entries(tx: &mut Tx, to: NaiveDate, user: Option<Uuid>) -> Result<Vec<Entry>> { Ok(sqlx::query_as(OPEN).bind(to).bind(user).fetch_all(&mut *tx.c).await?) }

#[derive(Deserialize)] struct Until { to: Option<NaiveDate>, user_id: Option<Uuid> }
async fn open_h(ctx: Ctx, Query(q): Query<Until>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; see(&tx)?; let o = org(&mut tx).await?; let to = q.to.unwrap_or(o.today).min(o.today); let all = entries(&mut tx, to, q.user_id).await?;
    let mut people: Vec<Value> = vec![]; for g in all.chunk_by(|a, b| a.user_id == b.user_id) { people.push(json!({"user_id": g[0].user_id, "name": g[0].person, "total": g.iter().map(|e| e.amount).sum::<Decimal>(), "entries": g})); }
    Ok(Json(json!({"to": to, "currency": o.base, "total": all.iter().map(|e| e.amount).sum::<Decimal>(), "can_change": change(&tx).is_ok(), "data": people})))
}

// ───────────── rules ─────────────

#[derive(Deserialize)] #[serde(deny_unknown_fields)]
struct Rule { name: String, #[serde(default)] user_id: Option<Uuid>, #[serde(default)] who: Option<String>, #[serde(default)] earned: Option<String>, #[serde(default)] of: Option<String>, rate: Value, #[serde(default)] starts_on: Option<NaiveDate>, #[serde(default)] ends_on: Option<NaiveDate>, #[serde(default)] note: Option<String> }
async fn save(tx: &mut Tx, id: Option<Uuid>, r: Rule) -> Result<Value> {
    change(tx)?; if r.user_id.is_some() && r.user_id == tx.who.user && tx.who.role != "owner" { return Err(Error::Forbidden("Somebody else sets the rule for your own commission".into())); }
    let name = r.name.trim(); if name.is_empty() || name.chars().count() > 120 { return field("name", "Enter a name of up to 120 characters"); }
    let Some(rate) = dec(&r.rate).map(|x| x.round_dp(4)).filter(|x| *x > Decimal::ZERO && *x <= Decimal::ONE_HUNDRED) else { return field("rate", "Enter a percentage above 0 and up to 100") };
    let one = |k: &'static str, v: Option<String>, all: &[&str]| -> Result<String> { let v = v.unwrap_or_else(|| all[0].into()); if all.contains(&v.as_str()) { Ok(v) } else { field(k, format!("Choose one of {}", all.join(", "))) } };
    let (who, earned, of) = (one("who", r.who, &["deal_owner", "client_owner", "invoice_owner"])?, one("earned", r.earned, &["paid", "invoiced"])?, one("of", r.of, &["net", "margin"])?);
    let from = match r.starts_on { Some(d) => d, None => org(tx).await?.today }; if r.ends_on.is_some_and(|e| e < from) { return field("ends_on", "The end can't be before the start"); }
    if let Some(u) = r.user_id { let member: bool = sqlx::query_scalar("select exists (select 1 from memberships where org_id = cur_org() and user_id = $1)").bind(u).fetch_one(&mut *tx.c).await?; if !member { return field("user_id", "Choose somebody from your organisation"); } }
    let note = r.note.map(|n| n.trim().chars().take(1000).collect::<String>()).filter(|n| !n.is_empty());
    let sql = if id.is_some() { "update commission_rules set name = $2, user_id = $3, who = $4, earned = $5, of = $6, rate = $7, starts_on = $8, ends_on = $9, note = $10 where id = $1 and deleted_at is null returning to_jsonb(commission_rules)" } else { "insert into commission_rules (id, name, user_id, who, earned, of, rate, starts_on, ends_on, note) values (coalesce($1, gen_random_uuid()), $2, $3, $4, $5, $6, $7, $8, $9, $10) returning to_jsonb(commission_rules)" };
    let v: Option<Value> = sqlx::query_scalar(sql).bind(id).bind(name).bind(r.user_id).bind(&who).bind(&earned).bind(&of).bind(rate).bind(from).bind(r.ends_on).bind(note).fetch_optional(&mut *tx.c).await?;
    let v = v.ok_or_else(|| not_found("commission rule"))?; security::log::add(tx, "commission_rule_saved", "commission_rule", v["id"].as_str().and_then(|s| s.parse().ok()), name, json!({"rate": rate, "who": who, "earned": earned, "of": of, "user_id": r.user_id})); Ok(v)
}
async fn rules_h(ctx: Ctx) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; see(&tx)?; let data: Vec<Value> = sqlx::query_scalar("select to_jsonb(r) || jsonb_build_object('person', u.name) from commission_rules r left join users u on u.id = r.user_id where r.deleted_at is null order by r.ends_on is not null, r.user_id is not null, r.name, r.id").fetch_all(&mut *tx.c).await?;
    Ok(Json(json!({"data": data, "can_change": change(&tx).is_ok()})))
}
async fn add_rule_h(ctx: Ctx, Json(b): Json<Rule>) -> Result<(StatusCode, Json<Value>)> { let mut tx = ctx.tx().await?; let v = save(&mut tx, None, b).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(v))) }
async fn set_rule_h(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Rule>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let v = save(&mut tx, Some(id), b).await?; tx.commit().await?; Ok(Json(v)) }
async fn drop_rule_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> {
    let mut tx = ctx.tx().await?; change(&tx)?; let name: Option<String> = sqlx::query_scalar("update commission_rules set deleted_at = now() where id = $1 and deleted_at is null returning name").bind(id).fetch_optional(&mut *tx.c).await?;
    let name = name.ok_or_else(|| not_found("commission rule"))?; security::log::add(&mut tx, "commission_rule_deleted", "commission_rule", Some(id), &name, json!({})); tx.commit().await?; Ok(StatusCode::NO_CONTENT)
}

// ───────────── statements ─────────────

const RUN: &str = "select to_jsonb(r) || jsonb_build_object('person', u.name, 'by', b.name) from commission_runs r join users u on u.id = r.user_id left join users b on b.id = r.created_by where r.deleted_at is null";
/// Managers see all, everybody else their own.
async fn run(tx: &mut Tx, id: Uuid) -> Result<Value> {
    let v: Option<Value> = sqlx::query_scalar(&format!("{RUN} and r.id = $1")).bind(id).fetch_optional(&mut *tx.c).await?; let v = v.ok_or_else(|| not_found("commission statement"))?;
    if sees(tx) || tx.who.user.is_some_and(|u| v["user_id"] == json!(u)) { Ok(v) } else { Err(not_found("commission statement")) }
}
pub async fn sees_one(tx: &mut Tx, id: Uuid) -> Result<bool> { match run(tx, id).await { Ok(_) => Ok(true), Err(Error::NotFound(_)) => Ok(false), Err(e) => Err(e) } }
async fn lines(tx: &mut Tx, run: Uuid) -> Result<Vec<Value>> { Ok(sqlx::query_scalar("select jsonb_build_object('document_id', document_id, 'kind', kind, 'who', who, 'date', on_, 'number', number, 'client', client, 'rule', rule, 'of', of, 'base', base, 'rate', rate, 'amount', amount) from commission_lines where run_id = $1 and deleted_at is null order by on_, number, who, id").bind(run).fetch_all(&mut *tx.c).await?) }
#[derive(Deserialize)] struct Whose { user_id: Option<Uuid> }
async fn list_h(ctx: Ctx, Query(q): Query<Whose>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let user = if sees(&tx) { q.user_id } else { Some(tx.who.uid()?) };
    let data: Vec<Value> = sqlx::query_scalar(&format!("{RUN} and ($1::uuid is null or r.user_id = $1) order by r.paid_on is not null, r.up_to desc, r.created_at desc limit 500")).bind(user).fetch_all(&mut *tx.c).await?; Ok(Json(json!({"data": data, "everybody": sees(&tx), "can_change": change(&tx).is_ok()})))
}
async fn one_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let mut v = run(&mut tx, id).await?; v["lines"] = lines(&mut tx, id).await?.into(); v["can_change"] = change(&tx).is_ok().into(); Ok(Json(v)) }
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Settle { user_id: Uuid, #[serde(default)] to: Option<NaiveDate>, #[serde(default)] note: Option<String>, /** What the caller saw. Refused when it has changed since. */ #[serde(default)] total: Option<Value> }
async fn settle_h(ctx: Ctx, Json(b): Json<Settle>) -> Result<(StatusCode, Json<Value>)> {
    let mut tx = ctx.tx().await?; change(&tx)?; if Some(b.user_id) == tx.who.user && tx.who.role != "owner" { return Err(Error::Forbidden("Somebody else settles your own commission".into())); }
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('commission:' || cur_org()::text, 0))").execute(&mut *tx.c).await?;
    let o = org(&mut tx).await?; let to = b.to.unwrap_or(o.today); if to > o.today { return field("to", "A statement can't reach into the future"); }
    let all = entries(&mut tx, to, Some(b.user_id)).await?; let Some(name) = all.first().map(|e| e.person.clone()) else { return Err(Error::Conflict("There is nothing to settle for them up to that day".into())) };
    let total: Decimal = all.iter().map(|e| e.amount).sum(); if b.total.as_ref().and_then(dec).is_some_and(|t| t != total) { return Err(Error::Conflict(format!("It has changed since you looked: it is {} {} now. Look again first.", papers::amount(total), o.base))); }
    let note = b.note.map(|n| n.trim().chars().take(1000).collect::<String>()).filter(|n| !n.is_empty());
    let id: Uuid = sqlx::query_scalar("insert into commission_runs (user_id, up_to, currency, total, note) values ($1, $2, $3, $4, $5) returning id").bind(b.user_id).bind(to).bind(&o.base).bind(total).bind(note).fetch_one(&mut *tx.c).await?;
    for e in &all { sqlx::query("insert into commission_lines (run_id, user_id, who, source_id, document_id, kind, on_, number, client, rule, of, base, rate, amount) values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14)").bind(id).bind(b.user_id).bind(&e.who).bind(e.source_id).bind(e.document_id).bind(&e.kind).bind(e.on_).bind(&e.number).bind(&e.client).bind(&e.rule).bind(&e.of).bind(e.base).bind(e.rate).bind(e.amount).execute(&mut *tx.c).await?; }
    security::log::add(&mut tx, "commission_settled", "commission_statement", Some(id), &name, json!({"total": total, "currency": o.base, "up_to": to}));
    if Some(b.user_id) != tx.who.user { notify(&mut tx, b.user_id, "alert", &format!("Your commission statement is ready: {} {}", papers::amount(total), o.base), None, ("commission_statement", id), &format!("/commission?statement={id}")).await?; }
    let mut v = run(&mut tx, id).await?; v["lines"] = lines(&mut tx, id).await?.into(); tx.commit().await?; Ok((StatusCode::CREATED, Json(v)))
}
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Paid { paid_on: Option<NaiveDate> }
async fn paid_h(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Paid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; change(&tx)?; let old = run(&mut tx, id).await?; if old["user_id"] == json!(tx.who.user) && tx.who.role != "owner" { return Err(Error::Forbidden("Somebody else settles your own commission".into())); }
    sqlx::query("update commission_runs set paid_on = $2 where id = $1").bind(id).bind(b.paid_on).execute(&mut *tx.c).await?; security::log::add(&mut tx, "commission_paid", "commission_statement", Some(id), old["person"].as_str().unwrap_or_default(), json!({"from": old["paid_on"], "to": b.paid_on})); let v = run(&mut tx, id).await?; tx.commit().await?; Ok(Json(v))
}
async fn undo_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> {
    let mut tx = ctx.tx().await?; change(&tx)?; let old = run(&mut tx, id).await?; if !old["paid_on"].is_null() { return Err(Error::Conflict("This statement is paid, so it stays. Changes come on the next one.".into())); }
    sqlx::query("delete from commission_runs where id = $1").bind(id).execute(&mut *tx.c).await?; security::log::add(&mut tx, "commission_undone", "commission_statement", Some(id), old["person"].as_str().unwrap_or_default(), json!({"total": old["total"], "up_to": old["up_to"]})); tx.commit().await?; Ok(StatusCode::NO_CONTENT)
}
#[derive(Deserialize)] struct As { #[serde(rename = "as")] kind: Option<String> }
fn word(k: &str) -> &'static str { match k { "invoice" => "Invoice", "prepayment_invoice" => "Prepayment invoice", "credit_note" => "Credit note", "refund" => "Refund", "correction" => "Correction", _ => "Payment" } }
async fn file_h(ctx: Ctx, Path(id): Path<Uuid>, Query(q): Query<As>) -> Result<Response> {
    let mut tx = ctx.tx().await?; let v = run(&mut tx, id).await?; let ls = lines(&mut tx, id).await?; let name = org(&mut tx).await?.name; let s = |v: &Value| v.as_str().unwrap_or_default().to_string(); let day = |v: &Value| Cell::Day(date(v));
    let rows = ls.iter().map(|l| vec![day(&l["date"]), Cell::Text(word(l["kind"].as_str().unwrap_or_default()).into()), Cell::Text(s(&l["number"])), Cell::Text(s(&l["client"])), Cell::Money(dec(&l["base"])), Cell::Pct(dec(&l["rate"]).unwrap_or_default()), Cell::Money(dec(&l["amount"]))]).collect();
    let sheet = Sheet { title: "Commission".into(), subtitle: format!("In {}", s(&v["currency"])), columns: vec![("Date", false), ("What", false), ("Number", false), ("Client", false), ("Counted", true), ("Rate", true), ("Commission", true)], rows, foot: Some(vec![Cell::Text("Total".into()), Cell::Text(String::new()), Cell::Text(String::new()), Cell::Text(String::new()), Cell::Money(None), Cell::Text(String::new()), Cell::Money(dec(&v["total"]))]), said: vec![] };
    let l = Listing { name: format!("Commission {} {}", s(&v["person"]), s(&v["up_to"])), title: "Commission statement".into(), subtitle: s(&v["person"]), facts: vec![format!("Up to {}", day(&v["up_to"]).text())], footer: name, landscape: false, sheets: vec![sheet] };
    papers::answer(&ctx, papers::file(&mut tx, l, q.kind.as_deref().unwrap_or("pdf")).await?)
}
