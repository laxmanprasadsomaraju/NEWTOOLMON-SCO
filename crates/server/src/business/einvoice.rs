//! Electronic invoices: ours as Peppol BIS Billing 3.0 with everything missing said beforehand, and a supplier's file as a draft bill.
//! Handing it to a delivery network is up to a provider of the company's choice.
use super::{banking, convert::{New, insert_line}, designs, documents::{Doc, load, statutory}, lines, util::*};
use crate::{boards::files, crud, ctx::{App, Ctx, Tx}, error::{Error, Result, bad, field, not_found}, events::{self, Ev}, platform::share};
use axum::{Json, Router, extract::{DefaultBodyLimit, Path}, http::StatusCode, routing::{get, post}};
use base64::{Engine, engine::general_purpose::STANDARD};
use keystead_core::{bank::iban, caps::{Access, Module}, dedupe, einvoice::{self, read, write::{self, NoTax, Party}}, money};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

const MAX: usize = 12 << 20;
pub fn routes() -> Router<App> { Router::new().route("/documents/{id}/e-invoice", get(get_h).put(put_h)).route("/bills/from-e-invoice", post(take_h).layer(DefaultBodyLimit::max(MAX / 3 * 4 + 4096))) }

fn s(v: &Value) -> Option<String> { v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string) }
fn placed(p: &mut Party, a: &Value) {
    // An address may be a few lines of text; then only its last line can be a country.
    if let Some(t) = a.as_str() { let mut l: Vec<_> = t.lines().map(str::trim).filter(|x| !x.is_empty()).collect(); if let Some(c) = l.last().filter(|c| einvoice::country(c).is_some()) { p.country = Some((*c).into()); l.pop(); } p.street = (!l.is_empty()).then(|| l.join(", ")); return; }
    let g = |k: &str, o: &str| s(&a[k]).or_else(|| s(&a[o])); (p.street, p.line2, p.city, p.zip, p.region, p.country) = (g("street", "line1"), s(&a["line2"]), s(&a["city"]), g("postal_code", "zip"), g("region", "state"), s(&a["country"]));
}
struct Ready { invoice: write::Invoice, stored: Option<String>, suggested: Option<&'static str>, address: Option<String> }
async fn gather(tx: &mut Tx, d: &Doc) -> Result<Ready> {
    if !statutory(&d.kind) { return Err(Error::Conflict("Only invoices and credit notes have an electronic version".into())); }
    let v = share::document(tx, d.id).await?; let (doc, org) = (&v["document"], &v["org"]);
    let more: Value = sqlx::query_scalar("select jsonb_build_object('b', o.settings->'branding', 'c', (select to_jsonb(c) from (select reg_number, email, phone, e_address, buyer_reference from companies where id = d.company_id) c), 'who', (select jsonb_build_object('name', u.name, 'email', u.email) from users u where u.id = coalesce(d.owner_id, d.created_by)),
        'bank', (select jsonb_build_object('iban', iban, 'bic', bic, 'holder', holder) from bank_accounts where iban is not null and active and deleted_at is null and currency = d.currency order by is_default desc, created_at limit 1), 'of', (select jsonb_build_object('number', s.number, 'date', s.issue_date) from documents s where s.id = d.source_id and s.number is not null and s.kind <> 'credit_note'),
        'zero', d.zero_tax, 'text', d.zero_tax_text, 'last', (select jsonb_build_object('zero', p.zero_tax, 'text', p.zero_tax_text) from documents p where p.company_id = d.company_id and p.id <> d.id and p.zero_tax is not null and p.deleted_at is null order by p.created_at desc limit 1)) from documents d join orgs o on o.id = d.org_id where d.id = $1").bind(d.id).fetch_one(&mut *tx.c).await?;
    let (b, c) = (&more["b"], &more["c"]);
    let mut seller = Party { name: s(&org["name"]).unwrap_or_default(), vat: s(&org["vat_number"]), reg: s(&b["reg_number"]), address: s(&b["e_address"]), contact: s(&more["who"]["name"]), phone: s(&b["phone"]), email: s(&b["email"]).or_else(|| s(&more["who"]["email"])), ..Default::default() }; placed(&mut seller, &org["address"]);
    let mut buyer = Party { name: s(&v["company"]["name"]).unwrap_or_default(), vat: s(&v["company"]["vat_number"]), reg: s(&c["reg_number"]), address: s(&c["e_address"]), contact: s(&v["contact"]["name"]), phone: None, email: s(&v["contact"]["email"]).or_else(|| s(&c["email"])), ..Default::default() }; placed(&mut buyer, &v["company"]["address"]);
    let at = |p: &Party| p.country.as_deref().and_then(einvoice::country); let suggested = match (at(&seller), at(&buyer)) { (Some(a), Some(b)) if a != b && einvoice::in_eu(a) && einvoice::in_eu(b) && buyer.vat.is_some() => Some("reverse_charge"), (Some(a), Some(b)) if einvoice::in_eu(a) && !einvoice::in_eu(b) => Some("outside"), _ => None };
    // What was said last time for this client counts until somebody says otherwise.
    let from = if more["zero"].is_null() { &more["last"] } else { &Value::Null }; let (zero, text) = if more["zero"].is_null() { (s(&from["zero"]), s(&from["text"])) } else { (s(&more["zero"]), s(&more["text"])) };
    let lines = v["lines"].as_array().into_iter().flatten().filter(|l| l["optional"] != true || l["selected"] == true).map(|l| write::Line { name: s(&l["name"]).unwrap_or_default(), description: s(&l["description"]), quantity: dec(&l["quantity"]).unwrap_or_default(), unit: s(&l["unit"]).unwrap_or_default(), unit_price: dec(&l["unit_price"]).unwrap_or_default(), discount_pct: dec(&l["discount_pct"]).unwrap_or_default(), tax_rate: dec(&l["tax_rate"]).unwrap_or_default() }).collect();
    let address = seller_or(&buyer); let invoice = write::Invoice {
        kind: match d.kind.as_str() { "credit_note" => write::Kind::Credit, "prepayment_invoice" => write::Kind::Prepayment, _ => write::Kind::Invoice }, number: d.number.clone().unwrap_or_default(), issued: d.issue_date, due: d.due_date, currency: d.currency.clone(), buyer_reference: s(&c["buyer_reference"]).or_else(|| s(&doc["reference"])).or_else(|| s(&v["contact"]["name"])), order: s(&doc["client_order"]), corrects: s(&more["of"]["number"]).zip(date(&more["of"]["date"])),
        iban: s(&more["bank"]["iban"]), bic: s(&more["bank"]["bic"]), holder: s(&more["bank"]["holder"]).or_else(|| Some(seller.name.clone())), note: s(&doc["title"]), terms: s(&doc["terms"]), discount_pct: d.discount_pct, no_tax: zero.as_deref().and_then(NoTax::parse), no_tax_text: text, seller, buyer, lines };
    Ok(Ready { invoice, stored: zero, suggested, address })
}
fn seller_or(p: &Party) -> Option<String> { p.address.clone().or_else(|| { let v = einvoice::vat(p.vat.as_deref()?, einvoice::country(p.country.as_deref()?)?)?; einvoice::address_from_vat(&v).map(|(a, b)| format!("{a}:{b}")) }) }
async fn state(tx: &mut Tx, d: &Doc) -> Result<Value> {
    let r = gather(tx, d).await?; let i = &r.invoice; let mut probe = i.clone();
    // The number comes when it goes out, so its absence stops nobody from getting everything else right first.
    let numbered = !probe.number.is_empty(); if !numbered { probe.number = "0".into(); } let problems = write::write(&probe).err().unwrap_or_default();
    Ok(json!({"ready": problems.is_empty(), "numbered": numbered, "problems": problems.iter().map(|p| json!({"at": p.at, "text": p.text})).collect::<Vec<_>>(), "no_tax": i.lines.iter().any(|l| l.tax_rate.is_zero()), "zero_tax": r.stored, "zero_tax_text": i.no_tax_text, "suggested": r.suggested, "to": r.address}))
}
async fn get_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let d = designs::allowed(&mut tx, id).await?; Ok(Json(state(&mut tx, &d).await?)) }
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Why { zero_tax: Option<String>, #[serde(default)] zero_tax_text: Option<String> }
/// Also on an invoice that is out: it explains what the invoice says and changes none of its figures.
async fn put_h(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Why>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Finance, Access::Write)?; let d = designs::allowed(&mut tx, id).await?; if !statutory(&d.kind) { return Err(Error::Conflict("Only invoices and credit notes have an electronic version".into())); }
    if d.status == "void" { return Err(Error::Conflict("This document is void".into())); }
    if b.zero_tax.as_deref().is_some_and(|z| NoTax::parse(z).is_none()) { return field("zero_tax", "Use reverse_charge, exempt, export, zero_rate or outside"); } let text = b.zero_tax_text.as_deref().map(str::trim).filter(|t| !t.is_empty()); if text.is_some_and(|t| t.chars().count() > 300) { return field("zero_tax_text", "Use up to 300 characters"); }
    let was: (Option<String>, Option<String>) = sqlx::query_as("select zero_tax, zero_tax_text from documents where id = $1").bind(id).fetch_one(&mut *tx.c).await?;
    sqlx::query("update documents set zero_tax = $2, zero_tax_text = $3 where id = $1").bind(id).bind(&b.zero_tax).bind(text).execute(&mut *tx.c).await?;
    if was != (b.zero_tax.clone(), text.map(str::to_string)) { events::emit(&mut tx, Ev { verb: "updated", object_type: "document", object_id: id, board_id: None, title: d.number.as_deref(), data: json!({"changes": {"zero_tax": {"from": was.0, "to": b.zero_tax}, "zero_tax_text": {"from": was.1, "to": text}}}) }).await?; }
    let v = state(&mut tx, &d).await?; tx.commit().await?; Ok(Json(v))
}
/// The file itself. Everything missing at once, so nobody learns of it one by one.
pub async fn file(tx: &mut Tx, d: &Doc) -> Result<Vec<u8>> {
    let r = gather(tx, d).await?; write::write(&r.invoice).map(String::into_bytes).map_err(|p| Error::Field { field: "e_invoice".into(), message: format!("The electronic invoice isn’t complete: {}", p.iter().map(|p| p.text.trim_end_matches('.')).collect::<Vec<_>>().join(". ")) })
}
pub async fn wanted(tx: &mut Tx, d: &Doc) -> Result<bool> { Ok(statutory(&d.kind) && sqlx::query_scalar::<_, bool>("select e_invoice from companies where id = $1").bind(d.company_id).fetch_optional(&mut *tx.c).await?.unwrap_or(false)) }

// ── a supplier's file ──
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Upload { #[serde(default)] name: String, /** The file as base64: XML, or a PDF with the invoice inside. */ data: String }
async fn take_h(ctx: Ctx, Json(b): Json<Upload>) -> Result<(StatusCode, Json<Value>)> {
    ctx.app.limits.take("bank_file", &ctx.user.to_string(), 60, 60)?; let mut tx = ctx.tx().await?; banking::writes(&tx)?;
    let raw = STANDARD.decode(b.data.trim()).map_err(|_| Error::Bad("The file didn't arrive whole. Try again.".into()))?; if raw.len() > MAX { return bad("This file is too large"); } let pdf = raw.starts_with(b"%PDF"); let copy = raw.clone();
    let v = tokio::task::spawn_blocking(move || -> std::result::Result<read::Bill, String> { let x = if pdf { read::in_pdf(&raw).ok_or("This PDF is only a picture of an invoice: there is no electronic one inside. Add the bill by hand.")? } else { String::from_utf8(raw).map_err(|_| "This is not an electronic invoice")? }; read::parse(&x) }).await.map_err(|e| Error::Internal(e.into()))?.or_else(|e| field("data", e))?;
    if v.credit || v.total.is_sign_negative() { return field("data", "This is a credit note. Book it on the supplier’s bill by hand."); }
    let mut notes: Vec<String> = vec![]; let (company, fresh) = supplier(&mut tx, &v.seller).await?;
    // Two people taking the same file in at once make one bill.
    sqlx::query("select id from companies where id = $1 for no key update").bind(company).execute(&mut *tx.c).await?;
    if let Some((id, name)) = sqlx::query_as::<_, (Uuid, Option<String>)>("select id, number from documents where kind = 'bill' and company_id = $1 and lower($2) in (lower(btrim(reference)), lower(btrim(number))) and status <> 'void' and deleted_at is null limit 1").bind(company).bind(v.number.trim()).fetch_optional(&mut *tx.c).await? { return Err(Error::Conflict(format!("{} of {} is here already{}", v.number, v.seller.name, name.map(|n| format!(", as {n}")).unwrap_or_else(|| format!(" (/documents/{id})"))))); }
    let (made, extra) = book(&mut tx, company, &v).await?; notes.extend(extra);
    if fresh { notes.push(format!("{} is new here and was added as a supplier", v.seller.name)); }
    let ours: Option<String> = sqlx::query_scalar("select settings->'branding'->>'vat_number' from orgs where id = cur_org()").fetch_one(&mut *tx.c).await?;
    if let (Some(a), Some(b)) = (ours.as_deref().and_then(dedupe::tax), v.buyer.vat.as_deref().and_then(dedupe::tax)) && a != b { notes.push(format!("It is made out to {}, with another tax number than yours", v.buyer.name)); }
    // The usual fraud is a real invoice with another account on it.
    if let Some(n) = v.iban.as_deref().and_then(|i| iban::check(i).ok()) {
        let known: Option<(String, String)> = sqlx::query_as("select hash, hint from bank_details where company_id = $1 and deleted_at is null").bind(company).fetch_optional(&mut *tx.c).await?;
        match known { Some((h, _)) if h == banking::mark(&ctx.app, &n) => {} Some((_, hint)) => notes.push(format!("Careful: it asks for payment to {}, but you know this supplier’s account as {hint}. Call them on a number you already have before you pay.", iban::mask(&n))), None => notes.push(format!("It asks for payment to {}. There is no account on file for this supplier yet.", iban::mask(&n))) }
    }
    if v.paid > Decimal::ZERO { notes.push(format!("The supplier says {} {} is paid already", v.paid, v.currency)); }
    let name: String = b.name.rsplit(['/', '\\']).next().unwrap_or("").trim().chars().take(200).collect(); let name = if name.is_empty() { format!("invoice.{}", if pdf { "pdf" } else { "xml" }) } else { name };
    files::store(&mut tx, &ctx.app, &copy, &name, if pdf { "application/pdf" } else { "application/xml" }, files::On { object_type: Some("document"), object_id: Some(made), column_key: None, replaces: None }).await?;
    let doc = crud::fetch(&mut tx, crud::resource("documents")?, made).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(json!({"document": doc, "notes": notes, "new_supplier": fresh}))))
}
/// The supplier we know by its tax number, else by its exact name, else a new one.
async fn supplier(tx: &mut Tx, w: &read::Who) -> Result<(Uuid, bool)> {
    let all: Vec<(Uuid, String, Option<String>)> = sqlx::query_as("select id, name, vat_number from companies where deleted_at is null and ($1 and nullif(btrim(vat_number), '') is not null or lower(btrim(name)) = lower($2)) order by (kind = 'supplier') desc, created_at").bind(w.vat.is_some()).bind(&w.name).fetch_all(&mut *tx.c).await?;
    let tax = w.vat.as_deref().and_then(dedupe::tax); let of = |c: &(Uuid, String, Option<String>)| c.2.as_deref().and_then(dedupe::tax);
    if let Some(c) = all.iter().find(|c| tax.is_some() && of(c) == tax) { return Ok((c.0, false)); }
    // The same name with another tax number is another company.
    if let Some(c) = all.iter().find(|c| c.1.trim().to_lowercase() == w.name.to_lowercase() && (tax.is_none() || of(c).is_none())) { return Ok((c.0, false)); }
    let country = w.country.as_deref().and_then(einvoice::country); let short = |s: &Option<String>, n: usize| s.as_ref().map(|s| s.chars().take(n).collect::<String>());
    let made = crud::insert(tx, crud::resource("companies")?, json!({"name": w.name.chars().take(200).collect::<String>(), "kind": "supplier", "vat_number": short(&w.vat, 60), "reg_number": short(&w.reg, 60), "e_address": w.e_address.as_deref().filter(|a| einvoice::address(a).is_ok()), "email": w.email.as_deref().filter(|e| crate::auth::valid_email(e)), "phone": short(&w.phone, 60), "address": {"street": short(&w.street, 200), "line2": short(&w.line2, 200), "postal_code": short(&w.zip, 40), "city": short(&w.city, 100), "region": short(&w.region, 100), "country": country}})).await?;
    Ok((id(&made["id"]).ok_or_else(|| not_found("company"))?, true))
}
async fn book(tx: &mut Tx, company: Uuid, v: &read::Bill) -> Result<(Uuid, Vec<String>)> {
    let mut notes = vec![]; let made = crud::insert(tx, crud::resource("documents")?, json!({"kind": "bill", "company_id": company, "number": v.number.trim(), "reference": v.number.trim(), "currency": v.currency, "issue_date": v.issued, "due_date": v.due, "intro": v.note})).await?; let made = id(&made["id"]).ok_or_else(|| not_found("document"))?; let d = load(tx, made).await?;
    if fx(tx, Some(&d.currency), d.issue_date).await?.is_none() { return no_rate("currency", &d.currency); }
    let of = |l: &read::Line| New { name: l.name.chars().take(500).collect(), description: l.description.clone(), quantity: l.quantity, unit: l.unit.clone(), unit_price: l.unit_price, tax_rate: l.tax_rate, ..Default::default() }; let mut all: Vec<New> = v.lines.iter().map(of).collect();
    if v.lines.iter().any(|l| l.tax_rate.is_sign_negative() || l.tax_rate > Decimal::ONE_HUNDRED) { return field("data", "A tax rate on this invoice can’t be right"); }
    let sum = |n: &[New]| money::totals(&n.iter().map(|l| money::Line { quantity: l.quantity, unit_price: l.unit_price, tax_rate: l.tax_rate, ..Default::default() }).collect::<Vec<_>>(), Decimal::ZERO).map(|t| t.total); let Some(ours) = sum(&all) else { return field("data", "The amounts are too large") };
    // We round tax per line, many suppliers once per rate. What is owed is what their invoice says.
    let off = v.total - ours; if !off.is_zero() { if off.abs() <= Decimal::ONE { all.push(New { name: "Rounding".into(), quantity: Decimal::ONE, unit: "pc".into(), unit_price: off, ..Default::default() }); } else { notes.push(format!("The lines come to {ours} {c}, but the invoice says {} {c}. Check it before you approve it.", v.total, c = v.currency)); } }
    for (i, n) in all.iter().enumerate() { insert_line(tx, made, i + 1, n).await?; }
    lines::recalc(tx, made, true).await?; Ok((made, notes))
}
/// Called for companies on every write.
pub fn check_company(b: &mut Body, old: Option<&Value>) -> Result<()> {
    if changes(b, old, "e_address") && let Some(a) = text(b, "e_address").map(str::to_string) { let v = if a.trim().is_empty() { Value::Null } else { let (x, y) = einvoice::address(&a).or_else(|e| field("e_address", e))?; format!("{x}:{y}").into() }; b.insert("e_address".into(), v); }
    Ok(())
}
