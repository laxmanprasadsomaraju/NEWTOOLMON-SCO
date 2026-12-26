//! Document lines and the totals that follow from them.
use super::{actions, documents::{Doc, load, need_draft}, util::*};
use crate::{ctx::{Ctx, Tx}, crud, error::{Error, Result, bad, field}, events::{self, Ev}};
use axum::{Json, extract::Path, http::HeaderMap};
use keystead_core::{caps::{Access, Module}, money};
use rust_decimal::Decimal;
use serde_json::{Value, json};
use std::collections::HashSet;
use uuid::Uuid;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Line {
    pub id: Uuid, pub position: f64, pub section: Option<String>, pub name: String, pub description: Option<String>, pub product_id: Option<Uuid>, pub job_role_id: Option<Uuid>, pub phase_id: Option<Uuid>, pub project_id: Option<Uuid>, pub billing_part_id: Option<Uuid>, pub ledger_account_id: Option<Uuid>, pub supplier_id: Option<Uuid>, pub source_line_id: Option<Uuid>,
    pub quantity: Decimal, pub unit: String, pub unit_price: Decimal, pub unit_cost: Decimal, pub discount_pct: Decimal, pub tax_rate: Decimal, pub hours: Decimal, pub amount: Decimal, pub optional: bool, pub selected: bool,
}
impl Line {
    pub fn counts(&self) -> bool { !self.optional || self.selected }
    pub fn net(&self, d: &Doc) -> Decimal { money::net_of(self.amount, d.discount_pct).unwrap_or(self.amount) }
}
pub async fn of(tx: &mut Tx, doc: Uuid) -> Result<Vec<Line>> { Ok(sqlx::query_as("select * from document_lines where document_id = $1 and deleted_at is null order by position, created_at, id").bind(doc).fetch_all(&mut *tx.c).await?) }

/// Recomputes line amounts and document totals. The only place they are written.
pub async fn recalc(tx: &mut Tx, doc: Uuid, announce: bool) -> Result<()> {
    let d = load(tx, doc).await?;
    let ls = of(tx, doc).await?;
    let input: Vec<money::Line> = ls.iter().map(|l| money::Line { quantity: l.quantity, unit_price: l.unit_price, unit_cost: l.unit_cost, discount_pct: l.discount_pct, tax_rate: l.tax_rate, hours: l.hours, optional: l.optional, selected: l.selected }).collect();
    let too_big = || Error::Field { field: "unit_price".into(), message: "The amounts are too large".into() };
    let t = money::totals(&input, d.discount_pct).ok_or_else(too_big)?;
    let (ids, amounts, taxes): (Vec<Uuid>, Vec<Decimal>, Vec<Decimal>) = ls.iter().zip(&t.lines).map(|(l, x)| (l.id, x.amount, x.tax)).collect();
    sqlx::query("update document_lines l set amount = v.a, tax_amount = v.t from unnest($1::uuid[], $2::numeric[], $3::numeric[]) v(id, a, t) where l.id = v.id and (l.amount, l.tax_amount) is distinct from (v.a, v.t)").bind(ids).bind(amounts).bind(taxes).execute(&mut *tx.c).await?;
    let sign = money::sign(&d.kind);
    let base = |x: Decimal| money::to_base(x * sign, d.fx_rate).ok_or_else(too_big);
    let balance = t.total - d.paid_total;
    let v = json!({"subtotal": t.subtotal, "tax_total": t.tax_total, "total": t.total, "cost_total": t.cost_total, "hours_total": t.hours, "balance": balance, "total_base": base(t.total)?, "subtotal_base": base(t.subtotal)?, "balance_base": base(balance)?});
    if announce { system_update(tx, "documents", doc, v).await } else {
        let Value::Object(v) = v else { return Ok(()) };
        crud::write_raw(tx, crud::resource("documents")?, Some(doc), &v).await.map(|_| ())
    }
}

pub async fn before_write(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    if old.is_some() && changes(b, old, "document_id") { return field("document_id", "A line can't move to another document"); }
    let Some(doc) = id(after(b, old, "document_id")) else { return field("document_id", "`document_id` is required") };
    let d = load(tx, doc).await?; need_draft(&d)?;
    prepare(tx, &d, b, old).await
}

fn fill(b: &mut Body, k: &str, v: Value) { if !v.is_null() && b.get(k).is_none_or(Value::is_null) { b.insert(k.into(), v); } }
/// Checks a line and fills what its product, role or unit implies.
async fn prepare(tx: &mut Tx, d: &Doc, b: &mut Body, old: Option<&Value>) -> Result<()> {
    range(b, "discount_pct", 0, 100)?; range(b, "tax_rate", 0, 100)?; range(b, "hours", 0, 1_000_000)?;
    if let Some(p) = b.get("phase_id").and_then(id) {
        let ok: bool = sqlx::query_scalar("select exists (select 1 from project_phases where id = $1 and project_id is not distinct from $2)").bind(p).bind(d.project_id).fetch_one(&mut *tx.c).await?;
        if !ok { return field("phase_id", "The phase belongs to another project"); }
    }
    if old.is_none() {
        // Catalogue prices are in the organisation's currency.
        let there = |x: Decimal| json!(money::round2(x / d.fx_rate).to_string());
        if let Some(p) = b.get("product_id").and_then(id) {
            type Product = (String, Decimal, Decimal, Option<Decimal>, Option<Uuid>, Option<Uuid>, Option<String>);
            let (unit, price, cost, tax, role, account, description): Product =
                sqlx::query_as("select p.unit, p.price, p.cost, t.rate, p.job_role_id, p.ledger_account_id, p.description from products p left join taxes t on t.id = p.tax_id where p.id = $1").bind(p).fetch_one(&mut *tx.c).await?;
            let buying = matches!(d.kind.as_str(), "purchase_order" | "bill");
            fill(b, "unit", unit.into()); fill(b, "unit_price", there(if buying { cost } else { price })); if !buying { fill(b, "unit_cost", there(cost)); }
            fill(b, "tax_rate", json!(tax.map(|t| t.to_string()))); fill(b, "job_role_id", json!(role)); fill(b, "ledger_account_id", json!(account)); fill(b, "description", json!(description));
        }
        if let Some(role) = b.get("job_role_id").and_then(id) {
            let (rate, cost): (Decimal, Decimal) = sqlx::query_as("select coalesce(bill_rate, 0), coalesce(cost_rate, 0) from job_roles where id = $1").bind(role).fetch_one(&mut *tx.c).await?;
            fill(b, "unit", "h".into()); fill(b, "unit_price", there(rate)); fill(b, "unit_cost", there(cost));
        }
        if b.get("tax_rate").is_none_or(Value::is_null) {
            let t: Option<Decimal> = sqlx::query_scalar("select rate from taxes where is_default and deleted_at is null order by created_at limit 1").fetch_optional(&mut *tx.c).await?;
            b.insert("tax_rate".into(), json!(t.unwrap_or_default().to_string()));
        }
    }
    // Hours follow the quantity of hourly lines until someone sets them apart.
    let hourly = after(b, old, "unit").as_str().is_some_and(|u| matches!(u, "h" | "hour" | "hours"));
    let tied = old.is_none_or(|o| dec(&o["hours"]) == dec(&o["quantity"]));
    if hourly && tied && !changes(b, old, "hours") { let q = dec(after(b, old, "quantity")).unwrap_or(Decimal::ONE); b.insert("hours".into(), json!(q.max(Decimal::ZERO).to_string())); }
    Ok(())
}

pub async fn after_write(tx: &mut Tx, line: Uuid) -> Result<()> {
    let doc: Uuid = sqlx::query_scalar("select document_id from document_lines where id = $1").bind(line).fetch_one(&mut *tx.c).await?;
    recalc(tx, doc, true).await
}
pub async fn before_delete(tx: &mut Tx, old: &Value) -> Result<()> { let Some(doc) = id(&old["document_id"]) else { return Ok(()) }; let d = load(tx, doc).await?; if tx.who.source == "rollback" { Ok(()) } else { need_draft(&d) } }
pub async fn after_delete(tx: &mut Tx, line: Uuid, old: &Value) -> Result<()> {
    release(tx, &[line]).await?;
    match id(&old["document_id"]) { Some(d) => recalc(tx, d, true).await, None => Ok(()) }
}

/// Makes the time and expenses billed on these lines billable again.
pub async fn release(tx: &mut Tx, lines: &[Uuid]) -> Result<()> {
    sqlx::query("update time_entries e set document_line_id = null, status = case when exists (select 1 from timesheets s where s.user_id = e.user_id and s.status = 'approved' and s.deleted_at is null and e.date between s.week_start and s.period_end) then 'approved' else 'confirmed' end where document_line_id = any($1)").bind(lines).execute(&mut *tx.c).await?;
    sqlx::query("update expenses set document_line_id = null where document_line_id = any($1)").bind(lines).execute(&mut *tx.c).await?;
    Ok(())
}

/// `[line]`, in order. Lines with a known `id` are updated, the rest are added, and missing ones are removed.
/// `If-Match: <lines_version>` refuses the write when someone else changed the lines since they were read.
pub async fn replace_h(ctx: Ctx, Path(doc): Path<Uuid>, headers: HeaderMap, Json(rows): Json<Vec<Value>>) -> Result<Json<Value>> {
    if rows.len() > 1000 { return bad("At most 1000 lines per document"); }
    let mut tx = ctx.tx().await?;
    if let Some(seen) = headers.get("if-match").and_then(|h| h.to_str().ok()) {
        sqlx::query("select 1 from documents where id = $1 for update").bind(doc).execute(&mut *tx.c).await?;
        if version(&mut tx, doc).await? != seen { return Err(Error::Conflict("Someone else changed these lines while you were editing".into())); }
    }
    replace(&mut tx, doc, rows).await?;
    let v = actions::full(&mut tx, doc).await?; tx.commit().await?; Ok(Json(v))
}
/// Changes whenever what people edit on the lines changes; recalculated amounts don't count.
pub async fn version(tx: &mut Tx, doc: Uuid) -> Result<String> { Ok(sqlx::query_scalar("select md5(coalesce(string_agg((to_jsonb(l) - 'updated_at' - 'amount' - 'tax_amount')::text, '' order by position, id), '')) from document_lines l where document_id = $1 and deleted_at is null").bind(doc).fetch_one(&mut *tx.c).await?) }
pub async fn replace(tx: &mut Tx, doc: Uuid, rows: Vec<Value>) -> Result<()> {
    tx.who.need(Module::Finance, Access::Write)?;
    let d = load(tx, doc).await?; need_draft(&d)?;
    let r = crud::resource("document_lines")?;
    let have: Vec<Value> = sqlx::query_scalar("select to_jsonb(l) from document_lines l where document_id = $1 and deleted_at is null").bind(doc).fetch_all(&mut *tx.c).await?;
    let mut kept: HashSet<Uuid> = HashSet::new();
    let (mut added, mut changed) = (0, 0);
    for (i, row) in rows.into_iter().enumerate() {
        let Value::Object(mut b) = row else { return bad("Each line must be an object") };
        let old = b.get("id").and_then(id).and_then(|x| have.iter().find(|h| id(&h["id"]) == Some(x)));
        for k in ["amount", "tax_amount", "source_line_id", "billing_part_id", "project_id", "grid_key"] { b.remove(k); }
        b.insert("document_id".into(), json!(doc)); b.insert("position".into(), json!(i + 1));
        if old.is_none() { b.retain(|_, v| !v.is_null()); }
        let named = |e: Error| match e { Error::Field { field, message } => Error::Field { field: format!("lines.{i}.{field}"), message }, e => e };
        crud::validate(tx, r, &mut b, old.is_none()).await.map_err(named)?;
        prepare(tx, &d, &mut b, old).await.map_err(named)?;
        match old {
            Some(o) => { let x = id(&o["id"]).ok_or(Error::Db(sqlx::Error::RowNotFound))?; if !kept.insert(x) { return field(&format!("lines.{i}.id"), "This line is listed twice"); }
                if b.keys().any(|k| changes(&b, Some(o), k)) { changed += 1; crud::write_raw(tx, r, Some(x), &b).await?; } }
            None => { added += 1; crud::write_raw(tx, r, None, &b).await?; }
        }
    }
    let gone: Vec<Uuid> = have.iter().filter_map(|h| id(&h["id"])).filter(|x| !kept.contains(x)).collect();
    if !gone.is_empty() { sqlx::query("update document_lines set deleted_at = now() where id = any($1)").bind(&gone).execute(&mut *tx.c).await?; release(tx, &gone).await?; }
    recalc(tx, doc, true).await?;
    if added + changed + gone.len() > 0 { events::emit(tx, Ev { verb: "lines_changed", object_type: "document", object_id: doc, board_id: None, title: d.number.as_deref(), data: json!({"added": added, "changed": changed, "removed": gone.len()}) }).await?; }
    Ok(())
}
