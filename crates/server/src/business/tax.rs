//! Tax by rate for a period, with the documents behind each figure: a list to hand to the accountant, nothing more.
use super::{banking, papers::{self, Cell, Listing, Sheet}, util::*};
use crate::{ctx::{App, Ctx, Tx}, error::{Result, field}};
use axum::{Json, Router, extract::Query, response::Response, routing::get};
use chrono::{Datelike, Months, NaiveDate};
use keystead_core::money::{self, Line};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/tax-overview", get(get_h)).route("/tax-overview/file", get(file_h)) }
#[derive(Debug, Clone, Default, Deserialize)] struct Q { #[serde(default)] from: Option<NaiveDate>, #[serde(default)] to: Option<NaiveDate>, #[serde(default)] basis: Option<String>, #[serde(default, rename = "as")] kind: Option<String> }
const NOTE: &str = "An overview of what is in Keystead, to hand to your accountant. It is not checked against any law.";

#[derive(Debug, Clone, sqlx::FromRow)] struct Doc { id: Uuid, kind: String, number: Option<String>, reference: Option<String>, issue_date: NaiveDate, currency: String, fx_rate: Decimal, discount_pct: Decimal, total: Decimal, party: Option<String>, vat_number: Option<String> }
#[derive(Debug, Clone, sqlx::FromRow)] struct L { document_id: Uuid, quantity: Decimal, unit_price: Decimal, discount_pct: Decimal, tax_rate: Decimal, optional: bool, selected: bool }
#[derive(Debug, Clone)] struct Entry { income: bool, rate: Option<Decimal>, on: NaiveDate, kind: String, id: Uuid, number: String, party: String, vat: Option<String>, currency: String, net: Decimal, tax: Decimal, net_base: Decimal, tax_base: Decimal }

async fn overview(tx: &mut Tx, q: &Q) -> Result<(NaiveDate, NaiveDate, bool, Vec<Entry>)> {
    banking::reads(tx)?; let o = org(tx).await?; let cash = match q.basis.as_deref().unwrap_or("invoice") { "invoice" => false, "cash" => true, _ => return field("basis", "Use invoice or cash") };
    // The last full quarter is what people are asked for.
    let start = NaiveDate::from_ymd_opt(o.today.year(), (o.today.month0() / 3) * 3 + 1, 1).unwrap_or(o.today); let from = q.from.unwrap_or_else(|| start.checked_sub_months(Months::new(3)).unwrap_or(start)); let to = q.to.unwrap_or_else(|| from.checked_add_months(Months::new(3)).and_then(|d| d.pred_opt()).unwrap_or(from)); if from > to { return field("to", "The end can't be before the start"); }
    if (to - from).num_days() > 1100 { return field("to", "Choose at most three years"); }
    let docs: Vec<Doc> = sqlx::query_as("select d.id, d.kind, d.number, d.reference, d.issue_date, d.currency, d.fx_rate, d.discount_pct, d.total, c.name as party, c.vat_number from documents d left join companies c on c.id = d.company_id where d.deleted_at is null and (d.kind in ('invoice','prepayment_invoice','credit_note') and d.status not in ('draft','pending_approval','approved','void') or d.kind = 'bill' and d.status in ('approved','received','partially_paid','paid','overdue'))
        and case when $3 then exists (select 1 from payments p where p.document_id = d.id and p.deleted_at is null and p.date between $1 and $2) else d.issue_date between $1 and $2 end order by d.issue_date, d.number limit 50000").bind(from).bind(to).bind(cash).fetch_all(&mut *tx.c).await?;
    let ids: Vec<Uuid> = docs.iter().map(|d| d.id).collect(); let mut lines: BTreeMap<Uuid, Vec<L>> = BTreeMap::new();
    for l in sqlx::query_as::<_, L>("select document_id, quantity, unit_price, discount_pct, tax_rate, optional, selected from document_lines where document_id = any($1) and deleted_at is null order by position, id").bind(&ids).fetch_all(&mut *tx.c).await? { lines.entry(l.document_id).or_default().push(l); }
    let mut pays: BTreeMap<Uuid, Vec<(NaiveDate, Decimal)>> = BTreeMap::new(); if cash { for (d, on, a) in sqlx::query_as::<_, (Uuid, NaiveDate, Decimal)>("select document_id, date, amount from payments where document_id = any($1) and deleted_at is null and date <= $2 order by date, created_at, id").bind(&ids).bind(to).fetch_all(&mut *tx.c).await? { pays.entry(d).or_default().push((on, a)); } }
    let mut out = vec![];
    for d in &docs {
        let ls = lines.remove(&d.id).unwrap_or_default(); let Some(t) = money::totals(&ls.iter().map(|l| Line { quantity: l.quantity, unit_price: l.unit_price, discount_pct: l.discount_pct, tax_rate: l.tax_rate, optional: l.optional, selected: l.selected, ..Default::default() }).collect::<Vec<_>>(), d.discount_pct) else { continue };
        let mut by: BTreeMap<Decimal, (Decimal, Decimal)> = BTreeMap::new(); for (l, x) in ls.iter().zip(&t.lines) { if x.counts { let e = by.entry(l.tax_rate.normalize()).or_default(); e.0 += x.net; e.1 += x.tax; } }
        let sign = money::sign(&d.kind); let mut put = |rate: Decimal, on: NaiveDate, net: Decimal, tax: Decimal| if !(net.is_zero() && tax.is_zero()) { let base = |x: Decimal| money::to_base(x, d.fx_rate).unwrap_or(x);
            out.push(Entry { income: d.kind != "bill", rate: Some(rate), on, kind: d.kind.clone(), id: d.id, number: (if d.kind == "bill" { d.reference.clone().or(d.number.clone()) } else { d.number.clone() }).unwrap_or_default(), party: d.party.clone().unwrap_or_default(), vat: d.vat_number.clone(), currency: d.currency.clone(), net: net * sign, tax: tax * sign, net_base: base(net * sign), tax_base: base(tax * sign) }); };
        if !cash { for (r, (n, x)) in by { put(r, d.issue_date, n, x); } continue; }
        if d.total.is_zero() { continue; }
        // Each payment carries its share. Worked out from what was paid up to then, so the shares of all payments come to the tax exactly.
        let mut sum = Decimal::ZERO; for (on, a) in pays.remove(&d.id).unwrap_or_default() { let had = sum; sum += a; if on < from { continue; } let share = |x: Decimal, p: Decimal| x.checked_mul(p).map(|v| money::round2(v / d.total)).unwrap_or_default(); for (r, (n, x)) in &by { put(*r, on, share(*n, sum) - share(*n, had), share(*x, sum) - share(*x, had)); } }
    }
    // An expense has no payment of its own here, so on both bases it counts on the day on its receipt.
    let rates: Vec<Decimal> = sqlx::query_scalar("select distinct rate from taxes where deleted_at is null").fetch_all(&mut *tx.c).await?;
    type Spent = (Uuid, String, NaiveDate, Decimal, Decimal, Option<String>, Decimal, Option<String>, Option<String>);
    let spent: Vec<Spent> = sqlx::query_as("select e.id, e.name, e.date, e.amount, e.tax_amount, e.currency, e.fx_rate, c.name, c.vat_number from expenses e left join companies c on c.id = e.supplier_id where e.deleted_at is null and e.status in ('approved','reimbursed') and e.date between $1 and $2 order by e.date, e.name limit 50000").bind(from).bind(to).fetch_all(&mut *tx.c).await?;
    for (id, name, on, amount, tax, cur, fx, party, vat) in spent {
        // A receipt says how much tax is in it, not at which rate: the rate is worked out, and named only when it is one of ours.
        let net = amount - tax; let rate = if tax.is_zero() { Some(Decimal::ZERO) } else if net <= Decimal::ZERO { None } else { let r = tax / net * Decimal::ONE_HUNDRED; let slack = Decimal::new(5, 3) / net * Decimal::ONE_HUNDRED * Decimal::TWO + Decimal::new(5, 2); rates.iter().copied().filter(|x| (*x - r).abs() <= slack).min_by_key(|x| (*x - r).abs()).map(|x| x.normalize()) }; let base = |x: Decimal| money::to_base(x, fx).unwrap_or(x);
        out.push(Entry { income: false, rate, on, kind: "expense".into(), id, number: name, party: party.unwrap_or_default(), vat, currency: cur.unwrap_or_else(|| o.base.clone()), net, tax, net_base: base(net), tax_base: base(tax) });
    }
    out.sort_by(|a, b| (!a.income, a.rate.is_none(), a.rate, a.on, &a.number).cmp(&(!b.income, b.rate.is_none(), b.rate, b.on, &b.number))); Ok((from, to, cash, out))
}
type Sums = BTreeMap<(bool, Option<Decimal>), (Decimal, Decimal, usize)>;
fn sums(e: &[Entry]) -> Sums { let mut m = Sums::new(); for x in e { let s = m.entry((x.income, x.rate)).or_default(); s.0 += x.net_base; s.1 += x.tax_base; s.2 += 1; } m }
fn side(m: &Sums, income: bool) -> Value { let mine: Vec<_> = m.iter().filter(|(k, _)| k.0 == income).collect(); json!({"net": mine.iter().map(|x| x.1.0).sum::<Decimal>(), "tax": mine.iter().map(|x| x.1.1).sum::<Decimal>(), "rates": mine.iter().map(|(k, v)| json!({"rate": k.1, "net": v.0, "tax": v.1, "entries": v.2})).collect::<Vec<_>>()}) }
async fn get_h(ctx: Ctx, Query(q): Query<Q>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let (from, to, cash, e) = overview(&mut tx, &q).await?; let base = org(&mut tx).await?.base; let m = sums(&e); let (c, p) = (side(&m, true), side(&m, false)); let diff = dec(&c["tax"]).unwrap_or_default() - dec(&p["tax"]).unwrap_or_default();
    Ok(Json(json!({"from": from, "to": to, "basis": if cash { "cash" } else { "invoice" }, "currency": base, "collected": c, "paid": p, "difference": diff, "note": NOTE,
        "data": e.iter().map(|x| json!({"side": if x.income { "collected" } else { "paid" }, "rate": x.rate, "date": x.on, "kind": x.kind, "id": x.id, "number": x.number, "party": x.party, "vat_number": x.vat, "currency": x.currency, "net": x.net, "tax": x.tax, "net_base": x.net_base, "tax_base": x.tax_base})).collect::<Vec<_>>()})))
}
async fn file_h(ctx: Ctx, Query(q): Query<Q>) -> Result<Response> {
    let mut tx = ctx.tx().await?; let (from, to, cash, e) = overview(&mut tx, &q).await?; let o = org(&mut tx).await?; let m = sums(&e); let rate = |r: &Option<Decimal>| r.map_or(Cell::Text("Several or unknown".into()), Cell::Pct); let mut rows = vec![]; let mut diff = Decimal::ZERO;
    for income in [true, false] { let mine: Vec<_> = m.iter().filter(|(k, _)| k.0 == income).collect(); let tax: Decimal = mine.iter().map(|x| x.1.1).sum(); diff += if income { tax } else { -tax }; let word = if income { "Collected" } else { "Paid" }; for (k, v) in &mine { rows.push(vec![Cell::Text(word.into()), rate(&k.1), Cell::Money(Some(v.0)), Cell::Money(Some(v.1))]); } }
    let mut sheets = vec![Sheet { title: "By rate".into(), subtitle: format!("In {}", o.base), columns: vec![("Tax", false), ("Rate", true), ("Before tax", true), ("Tax amount", true)], rows, foot: Some(vec![Cell::Text("Collected less paid".into()), Cell::Text(String::new()), Cell::Money(None), Cell::Money(Some(diff))]), said: vec![] }];
    for (income, title) in [(true, "Collected"), (false, "Paid")] { let rows: Vec<Vec<Cell>> = e.iter().filter(|x| x.income == income).map(|x| vec![Cell::Day(Some(x.on)), Cell::Text(x.number.clone()), Cell::Text(x.party.clone()), Cell::Text(x.vat.clone().unwrap_or_default()), rate(&x.rate), Cell::Text(x.currency.clone()), Cell::Money(Some(x.net)), Cell::Money(Some(x.tax)), Cell::Money(Some(x.tax_base))]).collect(); if !rows.is_empty() { sheets.push(Sheet { title: title.into(), columns: vec![("Date", false), ("Document", false), ("Who", false), ("Tax number", false), ("Rate", true), ("Currency", false), ("Before tax", true), ("Tax", true), ("Tax in ours", true)], rows, ..Default::default() }); } }
    let day = |d: NaiveDate| Cell::Day(Some(d)).text(); let l = Listing { name: format!("Tax overview {from} to {to}"), title: "Tax overview".into(), subtitle: o.name.clone(), facts: vec![format!("{} to {}", day(from), day(to)), if cash { "By date of payment" } else { "By date of invoice" }.into(), NOTE.into()], footer: o.name, landscape: true, sheets };
    papers::answer(&ctx, papers::file(&mut tx, l, q.kind.as_deref().unwrap_or("xlsx")).await?)
}
