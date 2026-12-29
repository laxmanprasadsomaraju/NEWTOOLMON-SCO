//! What a client gets: a document in one of the organisation's designs, as a PDF, a Word file or a web page, and the
//! mail around it. Lines and parties come from the same query as the public link, so costs and margins can't slip in.
use super::{documents::{Doc, load}, util::*};
use crate::{agreements::{content, paper::{self, nodes}}, boards::files, crud, ctx::{App, Ctx, Tx}, error::{Error, Result, field, not_found}, platform::share};
use axum::{Json, Router, body::Body as Out, extract::{Path, Query}, http::{HeaderValue, header}, response::Response, routing::{get, post}};
use base64::Engine as _;
use chrono::NaiveDate;
use keystead_core::{caps::{Access, Module}, money};
use keystead_paper as lib;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::{BTreeMap, BTreeSet}, sync::LazyLock};
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new().route("/documents/{id}/file", get(file_h)).route("/documents/{id}/letter", get(letter_h)).route("/document-designs/preview", post(preview_h)).route("/document-designs/words", get(words_h))
}

static WORDS: LazyLock<BTreeMap<String, BTreeMap<String, String>>> = LazyLock::new(|| serde_json::from_str(include_str!("design_words.json")).expect("design_words.json is valid"));
/// Columns after the description, in the order a design gives them. The amount is always there.
const COLUMNS: &[&str] = &["quantity", "unit_price", "discount", "tax", "amount"];
/// What can be switched on or off, and whether it is on when a design says nothing.
const SHOW: &[(&str, bool)] = &[("logo", true), ("descriptions", true), ("section_sums", true), ("contact", true), ("tax_numbers", true), ("reference", true), ("project", false), ("hours_total", false), ("terms", true), ("bank", true), ("pay_code", true), ("people", true)];

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    layout: lib::Layout, color: Option<String>, size: Option<f64>, paper: lib::Paper, language: Option<String>,
    columns: Option<Vec<String>>, show: BTreeMap<String, bool>, words: BTreeMap<String, String>,
    /// none, entries (each hour worked) or people (hours per person).
    hours: Option<String>,
    /// auto, comma (1,234.56), point (1.234,56) or space (1 234,56).
    numbers: Option<String>,
    /// auto, iso, dmy or mdy.
    dates: Option<String>, footer: Option<String>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Design { pub name: String, pub settings: Settings, pub before: Value, pub after: Value, pub email_subject: Option<String>, pub email_message: Option<String>, pub reminder_subject: Option<String>, pub reminder_message: Option<String> }

fn settings(v: &Value) -> Result<Settings> {
    if v.is_null() { return Ok(Settings::default()); }
    let s: Settings = serde_json::from_value(v.clone()).map_err(|e| Error::Field { field: "settings".into(), message: format!("These settings can't be used: {e}") })?;
    let wrong = |m: String| field::<()>("settings", m);
    if let Some(c) = &s.color && !(c.len() == 7 && c.starts_with('#') && c[1..].bytes().all(|b| b.is_ascii_hexdigit())) { wrong("Choose a colour such as #0f766e".into())?; }
    if s.size.is_some_and(|z| !(8.0..=13.0).contains(&z)) { wrong("The text size can be 8 to 13".into())?; }
    for c in s.columns.iter().flatten() { if !COLUMNS.contains(&c.as_str()) { wrong(format!("There is no column `{c}`. Use {}", COLUMNS.join(", ")))?; } }
    for k in s.show.keys() { if !SHOW.iter().any(|x| x.0 == k) { wrong(format!("There is nothing called `{k}` to show"))?; } }
    for (k, v) in &s.words { if !WORDS.contains_key(k) { wrong(format!("There is no word `{k}`"))?; }
        if v.chars().count() > 80 { wrong(format!("The word for `{k}` can have up to 80 characters"))?; } }
    for (what, v, ok) in [("hours", &s.hours, &["none", "entries", "people"][..]), ("numbers", &s.numbers, &["auto", "comma", "point", "space"][..]), ("dates", &s.dates, &["auto", "iso", "dmy", "mdy"][..])] { if let Some(v) = v && !ok.contains(&v.as_str()) { wrong(format!("`{what}` can be {}", ok.join(", ")))?; } }
    if s.language.as_ref().is_some_and(|l| l.len() > 12 || !l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')) { wrong("Choose a language such as en or de".into())?; }
    if s.footer.as_ref().is_some_and(|f| f.chars().count() > 300) { wrong("The footer can have up to 300 characters".into())?; }
    Ok(s)
}
pub async fn before_write(tx: &mut Tx, b: &mut Body) -> Result<()> {
    if let Some(v) = b.get("settings") { let clean = settings(v)?; b.insert("settings".into(), serde_json::to_value(clean).map_err(|e| Error::Internal(e.into()))?); }
    for k in ["before", "after"] { if let Some(v) = b.get(k).filter(|v| !v.is_null()).cloned() { if v["type"] != "doc" { return field(k, "Send the editor's document, or leave it out"); } content::check_pictures(tx, &v).await?; } }
    if let Some(k) = b.get("kinds").and_then(Value::as_array) { for k in k { if !super::documents::KINDS.contains(&k.as_str().unwrap_or_default()) { return field("kinds", format!("There is no kind of document called {k}")); } } }
    Ok(())
}
fn read(v: &Value) -> Result<Design> {
    if !v.is_object() { return Err(Error::Bad("Send the design as an object".into())); }
    settings(&v["settings"])?;
    let mut v = v.clone(); if v["settings"].is_null() { v["settings"] = json!({}); }
    if v["name"].is_null() { v["name"] = "".into(); }
    serde_json::from_value(v).map_err(|e| Error::Bad(format!("This design can't be used: {e}")))
}
/// The design kept when the document was issued, the one chosen for it, or the organisation's own for this kind.
pub async fn design_of(tx: &mut Tx, d: &Doc, given: Option<Uuid>) -> Result<Design> { find(tx, d, given, true).await }
async fn find(tx: &mut Tx, d: &Doc, given: Option<Uuid>, kept: bool) -> Result<Design> {
    let v: Option<Value> = sqlx::query_scalar("select coalesce(case when $3::uuid is null and $4 then d.kept_design end, (select to_jsonb(x) from document_designs x where x.deleted_at is null and ($3::uuid is null or x.id = $3) and (x.id = coalesce($3, d.design_id) or (d.design_id is null and $3::uuid is null and (x.kinds = '{}' or $2 = any(x.kinds))) or ($3::uuid is null and x.is_default))
        order by x.id is not distinct from coalesce($3, d.design_id) desc, $2 = any(x.kinds) desc, x.is_default desc, x.created_at, x.id limit 1)) from documents d where d.id = $1").bind(d.id).bind(&d.kind).bind(given).bind(kept).fetch_optional(&mut *tx.c).await?.flatten();
    match v { Some(v) => read(&v), None if given.is_some() => Err(not_found("document_design")), None => Ok(Design::default()) }
}
/// Fixes how the document looks from now on, so a client's copy stays what it was.
pub async fn keep(tx: &mut Tx, d: &Doc) -> Result<()> {
    let x = design_of(tx, d, None).await?; let x = serde_json::to_value(x).map_err(|e| Error::Internal(e.into()))?;
    sqlx::query("update documents set kept_design = $2 where id = $1").bind(d.id).bind(x).execute(&mut *tx.c).await?; Ok(())
}

// ───────────── writing things out ─────────────

struct Style { lang: String, numbers: char, dates: String, words: BTreeMap<String, String> }
impl Style {
    fn new(s: &Settings) -> Style {
        let lang = s.language.clone().filter(|l| !l.is_empty()).unwrap_or_else(|| "en".into()); let base = lang.split('-').next().unwrap_or("en").to_ascii_lowercase();
        let numbers = match s.numbers.as_deref() { Some("comma") => ',', Some("point") => '.', Some("space") => ' ', _ => match base.as_str() { "de" | "es" | "it" | "nl" | "pt" => '.', "fr" => ' ', _ => ',' } };
        let dates = match s.dates.as_deref() { Some("iso") => "%Y-%m-%d", Some("dmy") => "%d/%m/%Y", Some("mdy") => "%m/%d/%Y", _ => match base.as_str() { "de" => "%d.%m.%Y", "fr" | "es" | "it" | "pt" => "%d/%m/%Y", "nl" => "%d-%m-%Y", "en" => "%-d %b %Y", _ => "%Y-%m-%d" } };
        let words = WORDS.iter().map(|(k, v)| (k.clone(), s.words.get(k).filter(|w| !w.trim().is_empty()).or_else(|| v.get(&base)).or_else(|| v.get("en")).cloned().unwrap_or_default())).collect();
        Style { lang, numbers, dates: dates.into(), words }
    }
    fn w(&self, k: &str) -> String { self.words.get(k).cloned().unwrap_or_else(|| k.into()) }
    /// Lines made from hours say when they were worked, as `2026-12-01 to 2026-12-24`; shown like every other date.
    fn span(&self, t: &str) -> String {
        let day = |x: &str| x.parse::<NaiveDate>().ok().map(|d| d.format(&self.dates).to_string());
        match t.split_once(" to ") { Some((a, b)) => day(a).zip(day(b)).map(|(a, b)| format!("{a} – {b}")), None => day(t) }.unwrap_or_else(|| t.into())
    }
    fn date(&self, v: &Value) -> Option<String> { v.as_str()?.parse::<NaiveDate>().ok().map(|d| d.format(&self.dates).to_string()) }
    fn number(&self, d: Decimal, places: Option<u32>) -> String {
        let d = match places { Some(p) => { let mut d = d.round_dp_with_strategy(p, rust_decimal::RoundingStrategy::MidpointAwayFromZero); d.rescale(p); d } None => d.normalize() };
        let s = d.abs().to_string(); let (whole, part) = s.split_once('.').map_or((s.as_str(), None), |(a, b)| (a, Some(b)));
        // Not breaking, so a figure never falls apart at the end of a line.
        let sep = if self.numbers == ' ' { '\u{a0}' } else { self.numbers };
        let grouped: String = whole.chars().enumerate().flat_map(|(i, c)| (i > 0 && (whole.len() - i) % 3 == 0).then_some(sep).into_iter().chain([c])).collect();
        format!("{}{grouped}{}", if d.is_sign_negative() && !d.is_zero() { "−" } else { "" }, part.map(|p| format!("{}{p}", if self.numbers == ',' { '.' } else { ',' })).unwrap_or_default())
    }
    fn plain(&self, d: Decimal) -> String { self.number(d, Some(2)) }
    fn money(&self, d: Decimal, currency: &str) -> String {
        let sign = match currency { "EUR" => "€", "USD" => "$", "GBP" => "£", "INR" => "₹", _ => return format!("{}\u{a0}{currency}", self.plain(d)) };
        if self.numbers == ',' { let n = self.plain(d.abs()); format!("{}{sign}{n}", if d.is_sign_negative() && !d.is_zero() { "−" } else { "" }) } else { format!("{}\u{a0}{sign}", self.plain(d)) }
    }
    fn pct(&self, d: Decimal) -> String { format!("{}\u{a0}%", self.number(d, None)) }
}
fn dec(v: &Value) -> Decimal { match v { Value::Number(n) => n.to_string().parse().or_else(|_| Decimal::from_scientific(&n.to_string())).unwrap_or_default(), Value::String(s) => s.parse().unwrap_or_default(), _ => Decimal::ZERO } }
fn text(v: &Value) -> Option<String> { v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string) }
fn address(v: &Value) -> Vec<String> {
    match v {
        Value::String(s) => s.lines().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect(),
        Value::Object(_) => { let g = |k: &str| text(&v[k]); let town = [g("postal_code").or_else(|| g("zip")), g("city")].into_iter().flatten().collect::<Vec<_>>().join(" "); [g("street").or_else(|| g("line1")), g("line2"), Some(town).filter(|t| !t.is_empty()), g("region").or_else(|| g("state")), g("country")].into_iter().flatten().collect() }
        _ => vec![],
    }
}

/// Puts the document into the design's terms. `tx` must already have been allowed to read it.
pub async fn bill(tx: &mut Tx, app: &App, d: &Doc, x: &Design) -> Result<(lib::Bill, lib::Brand)> {
    let v = share::document(tx, d.id).await?; let project: Option<String> = sqlx::query_scalar("select name from projects where id = $1").bind(d.project_id).fetch_optional(&mut *tx.c).await?;
    let s = &x.settings; let st = Style::new(s); let on = |k: &str| s.show.get(k).copied().unwrap_or_else(|| SHOW.iter().any(|x| x.0 == k && x.1));
    let mut brand = paper::brand(tx).await?; if s.color.is_some() { brand.color = s.color.clone(); }
    let (doc, org, purchase) = (&v["document"], &v["org"], matches!(d.kind.as_str(), "purchase_order" | "bill"));
    let vals = values(tx, d, &st).await?; let mut missing = BTreeSet::new();
    let mut fill = |t: &str| content::fill(t, &vals, &mut missing);

    let ls = v["lines"].as_array().cloned().unwrap_or_default();
    let input: Vec<money::Line> = ls.iter().map(|l| money::Line { quantity: dec(&l["quantity"]), unit_price: dec(&l["unit_price"]), discount_pct: dec(&l["discount_pct"]), tax_rate: dec(&l["tax_rate"]), optional: l["optional"] == true, selected: l["selected"] == true, ..Default::default() }).collect();
    let t = money::totals(&input, d.discount_pct).ok_or_else(|| Error::Conflict("The amounts are too large".into()))?;
    let mut columns: Vec<&str> = s.columns.as_ref().map(|c| c.iter().map(String::as_str).collect()).unwrap_or_else(|| COLUMNS.to_vec());
    // A discount nobody gave needs no column. The amount can't be left out.
    if !input.iter().any(|l| !l.discount_pct.is_zero()) { columns.retain(|c| *c != "discount"); }
    if !columns.contains(&"amount") { columns.push("amount"); }
    let mut seen = BTreeSet::new(); columns.retain(|c| seen.insert(*c));
    let col = |label: String, end: bool, wide: bool| lib::Column { label, end, wide };
    let mut lines = lib::Table { title: None, columns: std::iter::once(col(st.w("description"), false, true)).chain(columns.iter().map(|c| col(st.w(c), true, false))).collect(), rows: vec![] };
    let mut section: Option<String> = None;
    for (i, l) in ls.iter().enumerate() {
        let (now, sum) = (text(&l["section"]), &t.lines[i]);
        if now != section { section = now.clone(); if let Some(n) = now {
            let total: Decimal = ls.iter().zip(&t.lines).skip(i).take_while(|(l, _)| text(&l["section"]).as_ref() == Some(&n)).filter(|(_, x)| x.counts).map(|(_, x)| x.amount).sum();
            let mut cells = vec![n]; cells.resize(columns.len(), String::new()); cells.push(if on("section_sums") { st.plain(total) } else { String::new() });
            lines.rows.push(lib::TableRow { section: true, cells, ..Default::default() });
        } }
        let name = text(&l["name"]).unwrap_or_default(); let name = if l["optional"] == true { format!("{name} ({})", st.w("optional")) } else { name };
        let cells = std::iter::once(name).chain(columns.iter().map(|c| match *c {
            "quantity" => [Some(st.number(input[i].quantity.round_dp(2), None)), text(&l["unit"])].into_iter().flatten().collect::<Vec<_>>().join("\u{a0}"),
            "unit_price" => st.plain(input[i].unit_price), "discount" => if input[i].discount_pct.is_zero() { String::new() } else { st.pct(input[i].discount_pct) }, "tax" => st.pct(input[i].tax_rate), _ => st.plain(sum.amount),
        })).collect();
        lines.rows.push(lib::TableRow { cells, note: text(&l["description"]).filter(|_| on("descriptions")).map(|t| st.span(&t)), muted: !sum.counts, section: false });
    }

    let cur = d.currency.as_str(); let sum = |label: String, value: String, strong: bool| lib::Sum { label, value, strong }; let mut sums = vec![];
    if !d.discount_pct.is_zero() { let gross: Decimal = t.lines.iter().filter(|l| l.counts).map(|l| l.amount).sum(); sums.push(sum(format!("{} {}", st.w("discount"), st.pct(d.discount_pct)), st.money(t.subtotal - gross, cur), false)); }
    sums.push(sum(st.w("subtotal"), st.money(t.subtotal, cur), false));
    let mut taxes: BTreeMap<Decimal, Decimal> = BTreeMap::new(); for (l, x) in input.iter().zip(&t.lines) { if x.counts { *taxes.entry(l.tax_rate.normalize()).or_default() += x.tax; } }
    for (rate, tax) in taxes { sums.push(sum(format!("{} {}", st.w("tax"), st.pct(rate)), st.money(tax, cur), false)); }
    sums.push(sum(st.w("total"), st.money(t.total, cur), true));
    if !d.paid_total.is_zero() { sums.push(sum(st.w("paid"), st.money(d.paid_total, cur), false)); sums.push(sum(st.w("amount_due"), st.money(d.balance, cur), true)); }

    let mut facts = vec![(st.w("date"), st.date(&doc["issue_date"]))];
    if d.kind != "credit_note" { facts.push((st.w(if d.kind == "quote" { "valid_until" } else { "due" }), st.date(&doc["due_date"]))); }
    if on("reference") { facts.push((st.w("reference"), text(&doc["reference"]))); }
    facts.push((st.w("client_order"), order_number(tx, d.id).await?));
    if on("project") { facts.push((st.w("project"), project)); }
    if on("hours_total") && !d.hours_total.is_zero() { facts.push((st.w("hours_total"), Some(st.number(d.hours_total, None)))); }
    let tax_no = |v: &Value| text(v).filter(|_| on("tax_numbers")).map(|n| format!("{} {n}", st.w("tax_number")));
    let us = lib::Party { label: st.w(if purchase { "for" } else { "from" }), name: brand.name.clone(), lines: address(&org["address"]).into_iter().chain(tax_no(&org["vat_number"])).collect() };
    let them = lib::Party { label: st.w(if purchase { "from" } else { "for" }), name: text(&v["company"]["name"]).unwrap_or_else(|| "–".into()), lines: text(&v["contact"]["name"]).filter(|_| on("contact")).into_iter().chain(address(&v["company"]["address"])).chain(tax_no(&v["company"]["vat_number"])).collect() };
    let mut notes = vec![];
    if on("terms") && let Some(t) = text(&doc["terms"]) { notes.push((st.w("terms"), t)); }
    if on("bank") && matches!(d.kind.as_str(), "invoice" | "prepayment_invoice") && let Some(t) = text(&org["bank_details"]) { notes.push((st.w("payment_details"), t)); }
    let code = v["pay"]["code"].as_str().filter(|_| on("pay_code")).and_then(|c| base64::engine::general_purpose::STANDARD.decode(c).ok()).map(|png| (st.w("scan_to_pay"), png));
    let own = |v: &Value| { let v = if v.is_object() { content::fill_doc(v, &vals, &mut BTreeSet::new()) } else { Value::Null }; nodes(&v, &[]) };
    let (before, after) = (own(&x.before), own(&x.after)); let mut images = BTreeMap::new();
    for v in [&before, &after] { images.extend(crate::agreements::freeze::images(tx, app, v).await?); }
    let state = match d.status.as_str() { "draft" | "pending_approval" | "approved" => Some(st.w("draft")), "void" => Some(st.w("void")), _ => None };
    let annexes = hours(tx, d, s, &st, on("people")).await?.into_iter().collect();
    let heading = format!("{}{}", st.w(&d.kind), d.number.as_ref().map(|n| format!(" {n}")).unwrap_or_default());
    let footer = Some(s.footer.as_deref().filter(|f| !f.trim().is_empty()).map(&mut fill).unwrap_or_else(|| [Some(heading.clone()), Some(brand.name.clone())].into_iter().flatten().collect::<Vec<_>>().join(" · ")));
    Ok((lib::Bill { layout: s.layout, language: st.lang.clone(), paper: s.paper, size: s.size.unwrap_or(10.0), show_logo: on("logo"), watermark: state.clone(), state, heading, from: us, to: them, facts: facts.into_iter().filter_map(|(k, v)| Some((k, v?))).collect(), title: text(&doc["title"]), intro: text(&doc["intro"]), before, after, lines, sums, notes, code, annexes, images, footer }, brand))
}
/// The client's own order number: as it was when this went out. Always shown, because clients pay by it.
pub async fn order_number(tx: &mut Tx, doc: Uuid) -> Result<Option<String>> { Ok(sqlx::query_scalar("select coalesce(d.kept_order, o.number) from documents d join client_orders o on o.id = d.client_order_id where d.id = $1").bind(doc).fetch_optional(&mut *tx.c).await?.flatten()) }
/// The hours billed on this document, as a page of its own.
async fn hours(tx: &mut Tx, d: &Doc, s: &Settings, st: &Style, people: bool) -> Result<Option<lib::Table>> {
    let each = match s.hours.as_deref() { Some("entries") => true, Some("people") if people => false, _ => return Ok(None) };
    type Row = (NaiveDate, String, String, Option<String>, i32);
    let rows: Vec<Row> = sqlx::query_as("select e.date, coalesce(u.name, ''), coalesce(i.name, w.name, p.name, ''), nullif(btrim(e.note), ''), e.minutes from time_entries e join document_lines l on l.id = e.document_line_id left join users u on u.id = e.user_id left join items i on i.id = e.item_id left join work_types w on w.id = e.work_type_id left join projects p on p.id = e.project_id
        where l.document_id = $1 and l.deleted_at is null and e.deleted_at is null order by e.date, u.name, e.created_at limit 10000").bind(d.id).fetch_all(&mut *tx.c).await?;
    if rows.is_empty() { return Ok(None); }
    let h = |m: i64| st.plain(Decimal::from(m) / Decimal::from(60)); let all: i64 = rows.iter().map(|r| r.4 as i64).sum();
    let col = |k: &str, end: bool, wide: bool| lib::Column { label: st.w(k), end, wide }; let row = |cells: Vec<String>| lib::TableRow { cells, ..Default::default() };
    let (columns, mut out): (Vec<lib::Column>, Vec<lib::TableRow>) = if each {
        let mut c = vec![col("date", false, false)]; if people { c.push(col("person", false, false)); } c.extend([col("work", false, true), col("hours", true, false)]);
        (c, rows.iter().map(|(day, who, what, note, m)| { let mut c = vec![day.format(&st.dates).to_string()]; if people { c.push(who.clone()); } c.push([Some(what.clone()).filter(|w| !w.is_empty()), note.clone()].into_iter().flatten().collect::<Vec<_>>().join("\n")); c.push(h(*m as i64)); row(c) }).collect())
    } else {
        let mut by: BTreeMap<&str, i64> = BTreeMap::new(); for r in &rows { *by.entry(&r.1).or_default() += r.4 as i64; }
        (vec![col("person", false, true), col("hours", true, false)], by.into_iter().map(|(n, m)| row(vec![n.to_string(), h(m)])).collect())
    };
    let mut last = vec![st.w("total")]; last.resize(columns.len() - 1, String::new()); last.push(h(all)); out.push(lib::TableRow { section: true, cells: last, ..Default::default() });
    Ok(Some(lib::Table { title: Some(st.w("hours_list")), columns, rows: out }))
}

/// Names that may stand in a design's texts and mails.
async fn values(tx: &mut Tx, d: &Doc, st: &Style) -> Result<content::Values> {
    let r: Value = sqlx::query_scalar("select jsonb_build_object('company', (select name from companies where id = $1), 'contact', (select to_jsonb(c) from (select name, coalesce(nullif(first_name, ''), split_part(name, ' ', 1)) as first_name from contacts where id = $2) c), 'project', (select name from projects where id = $3), 'org', (select name from orgs where id = cur_org()), 'me', (select to_jsonb(u) from (select name, email from users where id = coalesce(cur_user(), $4)) u),
        'reference', (select reference from documents where id = $5), 'worked', (select jsonb_build_object('from', min(e.date), 'to', max(e.date)) from time_entries e join document_lines l on l.id = e.document_line_id where l.document_id = $5 and l.deleted_at is null and e.deleted_at is null))")
        .bind(d.company_id).bind(d.contact_id).bind(d.project_id).bind(d.owner_id).bind(d.id).fetch_one(&mut *tx.c).await?;
    let day = |x: Option<NaiveDate>| x.map(|x| x.format(&st.dates).to_string());
    let period = st.date(&r["worked"]["from"]).zip(st.date(&r["worked"]["to"])).map(|(a, b)| if a == b { a } else { format!("{a} – {b}") });
    Ok([("kind", Some(st.w(&d.kind))), ("document.number", d.number.clone().or_else(|| d.title.clone())), ("document.title", d.title.clone()), ("document.total", Some(st.money(d.total, &d.currency))), ("document.balance", Some(st.money(d.balance, &d.currency))), ("document.issue_date", day(Some(d.issue_date))), ("document.due_date", day(d.due_date)), ("document.reference", text(&r["reference"])),
        ("document.hours", Some(st.number(d.hours_total, None))), ("document.period", period), ("company.name", text(&r["company"])), ("contact.name", text(&r["contact"]["name"])), ("contact.first_name", text(&r["contact"]["first_name"])), ("project.name", text(&r["project"])), ("org.name", text(&r["org"])), ("me.name", text(&r["me"]["name"])), ("me.email", text(&r["me"]["email"]))]
        .into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

// ───────────── files ─────────────

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)] #[serde(rename_all = "lowercase")]
pub enum Format { #[default] Pdf, Docx, Html, /** For the client's program: see `einvoice`. */ Xml }
impl Format {
    fn parts(self) -> (&'static str, &'static str) { match self { Self::Pdf => ("pdf", "application/pdf"), Self::Docx => ("docx", "application/vnd.openxmlformats-officedocument.wordprocessingml.document"), Self::Html => ("html", "text/html"), Self::Xml => ("xml", "application/xml") } }
}
pub struct Made { pub bytes: Vec<u8>, pub name: String, pub mime: &'static str }
pub async fn make(tx: &mut Tx, app: &App, d: &Doc, x: &Design, f: Format) -> Result<Made> {
    let (ext, mime) = f.parts();
    if f == Format::Xml { let bytes = super::einvoice::file(tx, d).await?; return Ok(Made { bytes, name: format!("{}.xml", d.name()), mime }); }
    let (b, brand) = bill(tx, app, d, x).await?;
    let name = format!("{}.{ext}", [Some(d.name()), text(&json!(b.to.name)).filter(|n| n != "–")].into_iter().flatten().collect::<Vec<_>>().join(" ").chars().take(100).collect::<String>());
    let bytes = tokio::task::spawn_blocking(move || match f { Format::Pdf => lib::bill(&b, &brand), Format::Docx => lib::bill_word(&b, &brand), Format::Html | Format::Xml => lib::bill_html(&b, &brand).map(String::into_bytes) }).await.map_err(|e| Error::Internal(e.into()))?.map_err(paper::wrong)?;
    Ok(Made { bytes, name, mime })
}
pub fn respond(m: Made, download: bool) -> Result<Response> {
    // A web page made of people's text is only ever handed over as a file, never opened on our own address.
    let download = download || m.mime != "application/pdf"; let mut r = Response::new(Out::from(m.bytes));
    for (k, v) in [(header::CONTENT_TYPE, m.mime.to_string()), (header::CONTENT_DISPOSITION, files::disposition(download, &m.name)), (header::CACHE_CONTROL, "private, no-store".into()), (header::X_CONTENT_TYPE_OPTIONS, "nosniff".into()), (header::REFERRER_POLICY, "no-referrer".into()), (header::CONTENT_SECURITY_POLICY, "default-src 'none'; object-src 'self'; style-src 'unsafe-inline'".into())] { r.headers_mut().insert(k, HeaderValue::from_str(&v).map_err(|e| Error::Internal(e.into()))?); }
    Ok(r)
}
/// Keeps the file with the document, where it shows under Files and mail can carry it.
pub async fn attach(tx: &mut Tx, app: &App, d: &Doc, f: Format) -> Result<Uuid> {
    let x = design_of(tx, d, None).await?; let m = make(tx, app, d, &x, f).await?;
    files::store(tx, app, &m.bytes, &m.name, m.mime, files::On { object_type: Some("document"), object_id: Some(d.id), column_key: None, replaces: None }).await
}

#[derive(Default, Deserialize)] #[serde(default)] struct FileQ { format: Format, design_id: Option<Uuid>, download: Option<String> }
/// Reading the row through the usual path applies everything that decides who may see it.
pub(super) async fn allowed(tx: &mut Tx, id: Uuid) -> Result<Doc> { tx.who.need(Module::Finance, Access::Read)?; crud::fetch(tx, crud::resource("documents")?, id).await?; load(tx, id).await }
async fn file_h(ctx: Ctx, Path(id): Path<Uuid>, Query(q): Query<FileQ>) -> Result<Response> {
    ctx.app.limits.take("document_file", &ctx.user.to_string(), 120, 60)?;
    let mut tx = ctx.tx().await?; let d = allowed(&mut tx, id).await?; let x = design_of(&mut tx, &d, q.design_id).await?;
    respond(make(&mut tx, &ctx.app, &d, &x, q.format).await?, q.download.is_some_and(|d| d != "0" && d != "false"))
}
#[derive(Deserialize)] struct Preview { #[serde(default)] document_id: Option<Uuid>, design: Value }
/// A design that need not be saved yet, on a real document or on an example.
async fn preview_h(ctx: Ctx, Json(b): Json<Preview>) -> Result<Response> {
    ctx.app.limits.take("document_file", &ctx.user.to_string(), 120, 60)?;
    let mut tx = ctx.tx().await?; tx.who.need(Module::Finance, Access::Read)?;
    let x = read(&b.design)?; for v in [&x.before, &x.after] { content::check_pictures(&mut tx, v).await?; }
    let made = match b.document_id {
        Some(id) => { let d = allowed(&mut tx, id).await?; make(&mut tx, &ctx.app, &d, &x, Format::Pdf).await? }
        None => {
            let (bill, brand) = example(&mut tx, &ctx.app, &x).await?;
            let bytes = tokio::task::spawn_blocking(move || lib::bill(&bill, &brand)).await.map_err(|e| Error::Internal(e.into()))?.map_err(paper::wrong)?; Made { bytes, name: "Example.pdf".into(), mime: "application/pdf" }
        }
    };
    respond(made, false)
}
/// An invoice written into a transaction that is never committed, so an example goes through exactly what a real one does.
async fn example(tx: &mut Tx, app: &App, x: &Design) -> Result<(lib::Bill, lib::Brand)> {
    let id: Uuid = sqlx::query_scalar("with c as (insert into companies (name, address, vat_number) values ('Harbour & Sons', '{\"street\":\"Quay 4\",\"postal_code\":\"20457\",\"city\":\"Hamburg\"}', 'DE123456789') returning id), k as (insert into contacts (first_name, last_name, company_id) select 'Ada', 'Example', id from c returning id)
        insert into documents (kind, number, title, status, company_id, contact_id, issue_date, due_date, currency, intro, reference, hours_total) select 'invoice', 'INV-EXAMPLE', 'Website relaunch', 'sent', c.id, k.id, org_today(), org_today() + 30, (select base_currency from orgs where id = cur_org()), 'Thank you for working with us. This is our work of the past month.', 'PO 7731', 26 from c, k returning id").fetch_one(&mut *tx.c).await?;
    for (n, (section, name, note, q, unit, price, hours)) in [("Design", "Workshops", "Two days with your team", 12, "h", 120, 12), ("Design", "Page designs", "Home, services and contact", 14, "h", 110, 14), ("Expenses", "Train to Hamburg", "", 1, "pc", 96, 0)].into_iter().enumerate() {
        let line: Uuid = sqlx::query_scalar("insert into document_lines (document_id, position, section, name, description, quantity, unit, unit_price, tax_rate, hours) values ($1,$2,$3,$4,$5,$6,$7,$8,20,$9) returning id").bind(id).bind(n as f64).bind(section).bind(name).bind(note).bind(Decimal::from(q)).bind(unit).bind(Decimal::from(price)).bind(Decimal::from(hours)).fetch_one(&mut *tx.c).await?;
        for i in 0..hours / 4 { sqlx::query("insert into time_entries (date, minutes, note, document_line_id) values (org_today() - $1::int, 240, $2, $3)").bind(20 - i).bind(name).bind(line).execute(&mut *tx.c).await?; }
    }
    super::lines::recalc(tx, id, false).await?;
    let d = load(tx, id).await?; bill(tx, app, &d, x).await
}
async fn words_h(ctx: Ctx) -> Result<Json<Value>> { ctx.tx().await?.who.need(Module::Finance, Access::Read)?; Ok(Json(json!({"words": *WORDS, "columns": COLUMNS, "show": SHOW.iter().map(|(k, on)| json!({"key": k, "on": on})).collect::<Vec<_>>()}))) }

// ───────────── the mail around it ─────────────

/// Stands for a number that isn't known yet.
pub const NUMBER: &str = "[number]";
pub struct Letter { pub subject: String, pub message: String, pub missing: Vec<String> }
/// The design's mail with everything filled in, if it has one. A name without a value leaves nothing behind.
pub async fn letter(tx: &mut Tx, d: &Doc, reminder: bool) -> Result<Option<Letter>> {
    let x = find(tx, d, None, false).await?; let (s, m) = if reminder { (&x.reminder_subject, &x.reminder_message) } else { (&x.email_subject, &x.email_message) };
    let (Some(s), Some(m)) = (s.as_ref().filter(|s| !s.trim().is_empty()), m.as_ref().filter(|s| !s.trim().is_empty())) else { return Ok(None) };
    let mut vals = values(tx, d, &Style::new(&x.settings)).await?; let mut missing = BTreeSet::new();
    // An invoice gets its number when it goes out; until then the text says where it will stand.
    if d.number.is_none() { missing.insert("document.number".to_string()); vals.insert("document.number".into(), Some(NUMBER.into())); }
    let (mut subject, mut message) = (content::fill(s, &vals, &mut missing), content::fill(m, &vals, &mut missing));
    for k in &missing { for t in [&mut subject, &mut message] { *t = t.replace(&format!(" {{{{{k}}}}}"), "").replace(&format!("{{{{{k}}}}}"), ""); } }
    Ok(Some(Letter { subject, message, missing: missing.into_iter().collect() }))
}
#[derive(Default, Deserialize)] #[serde(default)] struct LetterQ { reminder: bool }
async fn letter_h(ctx: Ctx, Path(id): Path<Uuid>, Query(q): Query<LetterQ>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let d = allowed(&mut tx, id).await?;
    let (to, name): (Option<String>, Option<String>) = sqlx::query_as("select coalesce((select nullif(email, '') from contacts where id = $1), (select nullif(email, '') from companies where id = $2)), (select name from contacts where id = $1)").bind(d.contact_id).bind(d.company_id).fetch_one(&mut *tx.c).await?;
    let l = letter(&mut tx, &d, q.reminder).await?;
    Ok(Json(json!({"to": to, "name": name, "subject": l.as_ref().map(|l| &l.subject), "message": l.as_ref().map(|l| &l.message), "missing": l.map(|l| l.missing).unwrap_or_default()})))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn figures_and_dates_follow_the_language() {
        let st = |l: &str| Style::new(&Settings { language: Some(l.into()), ..Default::default() }); let n = |s: &str| s.parse::<Decimal>().unwrap();
        assert_eq!((st("en").money(n("1234567.5"), "EUR"), st("de").money(n("-1234.5"), "EUR"), st("fr").money(n("1234.5"), "CHF")), ("€1,234,567.50".into(), "−1.234,50\u{a0}€".into(), "1\u{a0}234,50\u{a0}CHF".into()));
        assert_eq!((st("en").money(n("-3"), "USD"), st("en").money(n("0"), "USD"), st("de").pct(n("19.500"))), ("−$3.00".into(), "$0.00".into(), "19,5\u{a0}%".into()));
        assert_eq!(st("de").date(&json!("2026-12-05")).as_deref(), Some("05.12.2026")); assert_eq!(st("xx").w("invoice"), "Invoice"); assert_eq!(st("de-AT").w("invoice"), "Rechnung");
    }
    #[test]
    fn settings_are_checked() {
        assert!(settings(&json!({"layout": "modern", "columns": ["amount"], "show": {"bank": false}})).is_ok());
        for bad in [json!({"layout": "odd"}), json!({"columns": ["unit_cost"]}), json!({"show": {"margin": true}}), json!({"words": {"x": "y"}}), json!({"color": "red"}), json!({"size": 40}), json!({"nonsense": 1})] { assert!(settings(&bad).is_err(), "{bad}"); }
    }
    #[test]
    fn every_word_has_every_language() { for (k, v) in WORDS.iter() { assert_eq!(v.keys().map(String::as_str).collect::<Vec<_>>(), ["de", "en", "es", "fr", "it", "nl", "pt"], "{k}"); } }
}
