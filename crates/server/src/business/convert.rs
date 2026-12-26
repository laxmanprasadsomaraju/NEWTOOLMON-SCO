//! Turning one document into the next while making sure nothing is billed twice.
//!
//! Every created line points at the line it came from. What is left to bill is always derived from those
//! links, across the whole family of documents that descend from the same original.
use super::{actions::Maybe, documents::{Doc, load, noun}, lines::{self, Line}, util::*};
use crate::{ctx::{App, Ctx, Tx}, crud, error::{Error, Result, field}};
use axum::{Json, Router, extract::Path, routing::post};
use keystead_core::{caps::{Access, Module}, money};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/documents/{id}/convert", post(convert_h)) }

const SALES: &[&str] = &["quote", "order", "contract"];
/// Which kinds a conversion draws from. Lines are traced back through these to the original.
fn sources(to: &str) -> &'static [&'static str] { match to { "order" | "contract" => &["quote"], "invoice" | "prepayment_invoice" | "purchase_order" => SALES, "bill" => &["purchase_order"], _ => &["invoice", "prepayment_invoice"] } }
/// Credit is counted per invoice; everything else against the original line it stems from.
fn traced(to: &str) -> &'static [&'static str] { if to == "credit_note" { &[] } else { sources(to) } }
/// Kinds that use up the same amount.
fn rivals(to: &str) -> Vec<String> { match to { "order" | "contract" => vec!["order".into(), "contract".into()], k => vec![k.into()] } }
fn ready(d: &Doc) -> Result<()> {
    let ok = match d.kind.as_str() {
        "quote" => d.status == "accepted",
        "order" | "contract" => matches!(d.status.as_str(), "approved" | "sent" | "viewed" | "accepted"),
        "purchase_order" => matches!(d.status.as_str(), "approved" | "sent" | "viewed" | "accepted" | "received"),
        _ => matches!(d.status.as_str(), "sent" | "viewed" | "partially_paid" | "paid" | "overdue"),
    };
    if ok { Ok(()) } else { Err(Error::Conflict(match d.kind.as_str() { "quote" => format!("{} has to be accepted first", d.name()), _ => format!("{} is {} and can't be converted", d.name(), noun(&d.status)) })) }
}

/// A line about to be written to a new document.
#[derive(Default)]
pub struct New { pub section: Option<String>, pub name: String, pub description: Option<String>, pub product_id: Option<Uuid>, pub job_role_id: Option<Uuid>, pub phase_id: Option<Uuid>, /** On an invoice for several projects. */ pub project_id: Option<Uuid>, pub billing_part_id: Option<Uuid>, pub ledger_account_id: Option<Uuid>, pub supplier_id: Option<Uuid>, pub source_line_id: Option<Uuid>, pub quantity: Decimal, pub unit: String, pub unit_price: Decimal, pub unit_cost: Decimal, pub discount_pct: Decimal, pub tax_rate: Decimal, pub hours: Decimal }
pub async fn insert_line(tx: &mut Tx, doc: Uuid, position: usize, n: &New) -> Result<Uuid> {
    Ok(sqlx::query_scalar("insert into document_lines (document_id, position, section, name, description, product_id, job_role_id, phase_id, ledger_account_id, supplier_id, source_line_id, quantity, unit, unit_price, unit_cost, discount_pct, tax_rate, hours, project_id, billing_part_id) values ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20) returning id")
        .bind(doc).bind(position as f64).bind(&n.section).bind(&n.name).bind(&n.description).bind(n.product_id).bind(n.job_role_id).bind(n.phase_id).bind(n.ledger_account_id).bind(n.supplier_id).bind(n.source_line_id).bind(n.quantity).bind(&n.unit).bind(n.unit_price).bind(n.unit_cost).bind(n.discount_pct).bind(n.tax_rate).bind(n.hours).bind(n.project_id).bind(n.billing_part_id).fetch_one(&mut *tx.c).await?)
}
impl New {
    fn copy(l: &Line) -> New { New { section: l.section.clone(), name: l.name.clone(), description: l.description.clone(), product_id: l.product_id, job_role_id: l.job_role_id, phase_id: l.phase_id, project_id: l.project_id, billing_part_id: l.billing_part_id, ledger_account_id: l.ledger_account_id, supplier_id: l.supplier_id, source_line_id: Some(l.id), quantity: l.quantity, unit: l.unit.clone(), unit_price: l.unit_price, unit_cost: l.unit_cost, discount_pct: l.discount_pct, tax_rate: l.tax_rate, hours: l.hours } }
    /// Part of a line, as a single exact amount.
    fn part(l: &Line, whole: Decimal, amount: Decimal, label: &str) -> New {
        let share = |x: Decimal| if whole.is_zero() { Decimal::ZERO } else { money::round2(x * amount / whole) };
        New { name: format!("{} ({label})", l.name), quantity: Decimal::ONE, unit: "pc".into(), unit_price: amount, unit_cost: share(l.quantity * l.unit_cost), discount_pct: Decimal::ZERO, hours: share(l.hours).max(Decimal::ZERO), ..New::copy(l) }
    }
}

/// How much of each line has gone into live documents of `kinds` already, and in how many parts.
async fn used(tx: &mut Tx, lines: &[Uuid], to: &str) -> Result<HashMap<Uuid, (Decimal, u32)>> {
    let rows: Vec<(Uuid, Decimal, i64)> = sqlx::query_as("
        with recursive up(start, id, source, depth) as (
            select l.id, l.id, l.source_line_id, 0 from document_lines l where l.id = any($1)
            union all select up.start, p.id, p.source_line_id, up.depth + 1 from up join document_lines p on p.id = up.source join documents d on d.id = p.document_id where d.kind = any($2) and up.depth < 50),
        root as (select distinct on (start) start, id from up order by start, depth desc),
        down(start, id, depth) as (
            select start, id, 0 from root
            union all select down.start, l.id, down.depth + 1 from down join document_lines l on l.source_line_id = down.id where l.deleted_at is null and down.depth < $5)
        select down.start, sum(case when d.kind = any($3) then l.amount when d.kind = 'credit_note' and $4 and d.status <> 'draft' then -l.amount else 0 end), count(*) filter (where d.kind = any($3))
        from down join document_lines l on l.id = down.id join documents d on d.id = l.document_id
        where d.deleted_at is null and d.status <> 'void' and down.depth > 0 and (not l.optional or l.selected) group by 1")
        .bind(lines).bind(traced(to)).bind(rivals(to)).bind(to == "invoice").bind(if to == "credit_note" { 1 } else { 50 }).fetch_all(&mut *tx.c).await?;
    Ok(rows.into_iter().map(|(id, a, n)| (id, (a, n as u32))).collect())
}

/// The first document in the chain. Conversions of one family take turns by locking it.
pub(super) async fn lock_family(tx: &mut Tx, doc: Uuid) -> Result<Uuid> {
    let root: Uuid = sqlx::query_scalar("with recursive up(id, source, depth) as (select id, source_id, 0 from documents where id = $1 union all select d.id, d.source_id, up.depth + 1 from up join documents d on d.id = up.source where up.depth < 50) select id from up order by depth desc limit 1").bind(doc).fetch_optional(&mut *tx.c).await?.ok_or_else(|| crate::error::not_found("document"))?;
    sqlx::query("select pg_advisory_xact_lock(hashtextextended($1, 41))").bind(root.to_string()).execute(&mut *tx.c).await?;
    Ok(root)
}

struct Prepaid { line: Uuid, number: String, tax_rate: Decimal, open: Decimal }
/// Issued prepayments of this family and how much of each is not yet deducted from an invoice.
async fn prepaid(tx: &mut Tx, root: Uuid) -> Result<Vec<Prepaid>> {
    const FAMILY: &str = "with recursive fam(id, depth) as (select $1::uuid, 0 union all select d.id, fam.depth + 1 from fam join documents d on d.source_id = fam.id where d.deleted_at is null and d.status <> 'void' and fam.depth < 50)";
    let draft: bool = sqlx::query_scalar(&format!("{FAMILY} select exists (select 1 from fam join documents d using (id) where d.kind = 'prepayment_invoice' and d.status in ('draft','pending_approval','approved'))")).bind(root).fetch_one(&mut *tx.c).await?;
    if draft { return Err(Error::Conflict("Issue or delete the draft prepayment invoice first".into())); }
    let rows: Vec<(Uuid, Option<String>, Decimal, Decimal)> = sqlx::query_as(&format!("{FAMILY} select l.id, d.number, l.tax_rate, l.amount
            + coalesce((select sum(u.amount) from document_lines u join documents x on x.id = u.document_id where u.source_line_id = l.id and x.kind <> 'credit_note' and u.deleted_at is null and x.deleted_at is null and x.status <> 'void'), 0)
            - coalesce((select sum(u.amount) from document_lines u join documents x on x.id = u.document_id where u.source_line_id = l.id and x.kind = 'credit_note' and u.deleted_at is null and x.deleted_at is null and x.status not in ('void','draft')), 0)
            - coalesce((select sum(c.amount) from document_lines u join document_lines c on c.source_line_id = u.id join documents x on x.id = c.document_id where u.source_line_id = l.id and x.kind = 'credit_note' and c.deleted_at is null and x.deleted_at is null and x.status not in ('void','draft')), 0)
        from fam join documents d using (id) join document_lines l on l.document_id = d.id where d.kind = 'prepayment_invoice' and l.deleted_at is null order by d.issue_date, d.number, l.position")).bind(root).fetch_all(&mut *tx.c).await?;
    Ok(rows.into_iter().map(|(line, number, tax_rate, open)| Prepaid { line, number: number.unwrap_or_default(), tax_rate, open }).collect())
}

#[derive(Default, Deserialize)] #[serde(default)] struct Convert { to: String, line_ids: Option<Vec<Uuid>>, percent: Option<Value> }
async fn convert_h(ctx: Ctx, Path(id): Path<Uuid>, Maybe(b): Maybe<Convert>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Finance, Access::Write)?;
    let percent = match b.percent { None | Some(Value::Null) => None, Some(v) => match dec(&v) { Some(p) if p > Decimal::ZERO && p <= Decimal::ONE_HUNDRED => Some(p), _ => return field("percent", "Enter a percentage above 0 and up to 100") } };
    let v = convert(&mut tx, id, &b.to, b.line_ids.as_deref(), percent).await?;
    tx.commit().await?; Ok(Json(v))
}

pub async fn convert(tx: &mut Tx, id: Uuid, to: &str, line_ids: Option<&[Uuid]>, percent: Option<Decimal>) -> Result<Value> {
    if !matches!(to, "order" | "contract" | "invoice" | "prepayment_invoice" | "purchase_order" | "bill" | "credit_note") { return field("to", "Choose what to create"); }
    let root = lock_family(tx, id).await?;
    let d = load(tx, id).await?;
    if !sources(to).contains(&d.kind.as_str()) { return field("to", format!("A {} can't become a {}", noun(&d.kind), noun(to))); }
    ready(&d)?;
    let all: Vec<Line> = lines::of(tx, id).await?.into_iter().filter(Line::counts).collect();
    let chosen: Vec<&Line> = match line_ids {
        Some(ids) => { if ids.is_empty() || ids.iter().any(|i| !all.iter().any(|l| l.id == *i)) { return field("line_ids", "Choose lines that are part of this document"); } all.iter().filter(|l| ids.contains(&l.id)).collect() }
        None if to == "purchase_order" => all.iter().filter(|l| l.supplier_id.is_some() || l.unit_cost > Decimal::ZERO).collect(),
        None => all.iter().collect(),
    };
    let taken = used(tx, &all.iter().map(|l| l.id).collect::<Vec<_>>(), to).await?;
    let buying = to == "purchase_order";
    // What a line is worth in the new document: its cost when buying, its price otherwise.
    let worth = |l: &Line| if buying { money::round2(l.quantity * l.unit_cost) } else { l.amount };
    let left = |l: &Line| worth(l) - taken.get(&l.id).map_or(Decimal::ZERO, |t| t.0);

    let mut new: Vec<New> = vec![];
    if to == "prepayment_invoice" {
        let Some(p) = percent else { return field("percent", "Say how many percent to bill up front") };
        let billed = used(tx, &all.iter().map(|l| l.id).collect::<Vec<_>>(), "invoice").await?;
        let (mut groups, mut room): (BTreeMap<Decimal, Decimal>, Decimal) = Default::default();
        for l in &all { room += money::net_of(l.amount - billed.get(&l.id).map_or(Decimal::ZERO, |t| t.0), d.discount_pct).unwrap_or_default(); }
        for l in &chosen { *groups.entry(l.tax_rate).or_default() += l.net(&d); }
        for x in prepaid(tx, root).await? { room -= x.open; }
        for (tax, net) in groups { let a = money::pct_of(net, p).unwrap_or_default(); if a > Decimal::ZERO { room -= a; new.push(New { name: format!("Prepayment {}% of {}", p.normalize(), d.name()), quantity: Decimal::ONE, unit: "pc".into(), unit_price: a, tax_rate: tax, ..Default::default() }); } }
        if room < Decimal::ZERO { return Err(Error::Conflict("That is more than is left to invoice".into())); }
    } else {
        let mut after: BTreeMap<Decimal, (Decimal, Decimal)> = BTreeMap::new(); // tax rate → (on this invoice, still open afterwards)
        for l in &all {
            let (w, l_left) = (worth(l), left(l));
            let n = taken.get(&l.id).map_or(0, |t| t.1);
            let mut billed = Decimal::ZERO;
            if chosen.iter().any(|c| c.id == l.id) {
                let fresh = n == 0 && l_left == w;
                match percent.filter(|p| *p != Decimal::ONE_HUNDRED || !fresh) {
                    None if fresh => { billed = w; new.push(New::copy(l)); }
                    None => if l_left.is_sign_negative() == w.is_sign_negative() && !l_left.is_zero() { billed = l_left; new.push(New::part(l, w, l_left, "remainder")); },
                    Some(p) => {
                        let left_after_overrun = if l_left.is_sign_negative() != w.is_sign_negative() { Decimal::ZERO } else { l_left };
                        billed = money::part(w, w - left_after_overrun, p, n).map_err(|avail| Error::Conflict(format!("Only {}% of “{}” is left", avail.normalize(), l.name)))?;
                        if !billed.is_zero() { new.push(New::part(l, w, billed, &format!("{}%", p.normalize()))); }
                    }
                }
            }
            let g = after.entry(l.tax_rate).or_default();
            g.0 += money::net_of(billed, d.discount_pct).unwrap_or_default();
            g.1 += money::net_of(l_left - billed, d.discount_pct).unwrap_or_default();
        }
        if new.is_empty() { return Err(Error::Conflict(match to { "invoice" => "Everything here has already been invoiced", "credit_note" => "Everything here has already been credited", "purchase_order" => "No lines with a cost or supplier are left to order", _ => "Everything here has already been converted" }.into())); }
        if to == "invoice" {
            for p in prepaid(tx, root).await? {
                let Some((here, open_after)) = after.get_mut(&p.tax_rate) else { continue };
                // Held back until later invoices can no longer absorb it, so all of it is deducted by the last one.
                let cut = (p.open - *open_after).min(*here).min(p.open);
                if cut <= Decimal::ZERO { *open_after -= p.open.min(*open_after); continue; }
                *here -= cut; *open_after -= p.open - cut;
                new.push(New { name: format!("Less prepayment {}", p.number), quantity: Decimal::ONE, unit: "pc".into(), unit_price: -cut, tax_rate: p.tax_rate, source_line_id: Some(p.line), ..Default::default() });
            }
        }
        if buying { for n in &mut new { n.unit_price = n.unit_cost; n.unit_cost = Decimal::ZERO; n.discount_pct = Decimal::ZERO; } }
    }

    // Parts of a fixed price are also invoiced straight from the project. Together they can't come to more than was agreed.
    if matches!(to, "invoice" | "prepayment_invoice") && let Some(p) = d.project_id { super::fixed::room_for(tx, p, new.iter().map(|n| money::net_of(money::round2(n.quantity * n.unit_price), if to == "invoice" { d.discount_pct } else { Decimal::ZERO }).unwrap_or_default()).sum(), &d.currency).await?; }

    let mut company = d.company_id;
    if buying {
        let mut s: Vec<Uuid> = new.iter().filter_map(|n| n.supplier_id).collect(); s.sort(); s.dedup();
        if s.len() > 1 { return field("line_ids", "These lines have different suppliers. Order from one supplier at a time."); }
        company = s.first().copied();
    }
    let mut b = json!({"kind": to, "title": d.title, "company_id": company, "project_id": d.project_id, "deal_id": d.deal_id, "currency": d.currency});
    if company == d.company_id { b["contact_id"] = json!(d.contact_id); }
    if !buying && to != "prepayment_invoice" { b["discount_pct"] = json!(d.discount_pct.to_string()); }
    // Credit at the rate that was invoiced, so the two cancel out exactly.
    if to == "credit_note" { b["fx_rate"] = json!(d.fx_rate.to_string()); }
    if matches!(to, "credit_note" | "invoice") { b["client_order_id"] = json!(d.client_order_id); }
    let r = crud::resource("documents")?;
    let made = crud::insert(tx, r, b).await?;
    let made = self::id_of(&made)?;
    system_update(tx, "documents", made, json!({"source_id": id})).await?;
    for (i, n) in new.iter().enumerate() { insert_line(tx, made, i + 1, n).await?; }
    lines::recalc(tx, made, true).await?; super::orders::attach(tx, made).await?;
    crud::fetch(tx, r, made).await
}
pub fn id_of(row: &Value) -> Result<Uuid> { id(&row["id"]).ok_or(Error::Db(sqlx::Error::RowNotFound)) }
