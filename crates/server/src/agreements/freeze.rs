//! Turning a draft into the exact thing people sign: is it ready, what does it say, and what is its hash.
use super::{access::{self, Agreement, Recipient}, content, evidence, fields::{self, Field}, fit, paper};
use crate::{boards::files, business::util::{dec, id}, ctx::{App, Tx}, error::{Error, Result}, platform::share};
use keystead_core::caps::{Access, Module};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use uuid::Uuid;

pub struct Draft { pub content: Value, pub quote: Option<Value>, pub missing: BTreeSet<String> }
/// The text with variables filled in and the quote as it is now. Without `money` figures stay out.
pub async fn draft(tx: &mut Tx, a: &Agreement, money: bool) -> Result<Draft> {
    let vals = content::values(tx, a, money).await?; let mut missing = BTreeSet::new();
    let content = if a.format == "rich" { content::fill_doc(&a.content, &vals, &mut missing) } else { Value::Null };
    let quote = match a.document_id { Some(d) if money => Some(quote(tx, d).await?), _ => None };
    Ok(Draft { content, quote, missing })
}
async fn quote(tx: &mut Tx, doc: Uuid) -> Result<Value> {
    let v = share::document(tx, doc).await?; let d = &v["document"];
    Ok(json!({"number": d["number"], "title": d["title"], "currency": d["currency"], "subtotal": d["subtotal"], "tax_total": d["tax_total"], "total": d["total"], "discount_pct": d["discount_pct"], "intro": d["intro"], "terms": d["terms"], "lines": v["lines"]}))
}
/// Prices in the linked quote follow the finance rules, also where they are part of a document.
pub fn need_money(tx: &Tx, a: &Agreement) -> Result<()> { if a.document_id.is_none() || tx.who.can(Module::Finance, Access::Read) { Ok(()) } else { Err(Error::Forbidden("This contains prices, which need access to finance".into())) } }

/// Everything the content hash covers. People appear by id only: their names can be erased later without breaking it.
fn snapshot(a: &Agreement, rs: &[Recipient], fs: &[Field], d: &Draft, pdf_sha256: &str, version: i32) -> Value {
    json!({
        "agreement": {"id": a.id, "number": a.number, "title": a.title, "kind": a.kind, "format": a.format, "language": a.language, "document_type": a.document_type, "governing_law": a.governing_law, "signature_level": a.signature_level, "ordered": a.ordered},
        "version": version, "pdf_sha256": pdf_sha256, "content": d.content, "document": d.quote,
        "recipients": rs.iter().map(|r| json!({"id": r.id, "role": r.role, "role_key": r.role_key, "sign_order": r.sign_order, "auth": r.auth, "meaning": r.meaning})).collect::<Vec<_>>(),
        "fields": fs.iter().map(|f| { let mut v = f.public(); v["recipient_id"] = json!(f.recipient_id); v }).collect::<Vec<_>>(),
    })
}
/// What a draft says, without version or file: tells whether it changed since someone approved it.
pub async fn fingerprint(tx: &mut Tx, a: &Agreement) -> Result<String> {
    let d = draft(tx, a, true).await?; let (rs, fs) = (access::recipients(tx, a.id).await?, fields::of(tx, a.id).await?);
    Ok(evidence::hash_json(&evidence::stored(tx, &snapshot(a, &rs, &fs, &d, "", 0)).await?))
}

#[derive(Default)]
pub struct Check { pub problems: Vec<Value>, pub fit: Vec<fit::Finding> }
impl Check {
    fn add(&mut self, code: &str, message: impl Into<String>) { self.problems.push(json!({"code": code, "message": message.into()})); }
    fn on(&mut self, code: &str, message: impl Into<String>, key: &str, id: Uuid) { self.problems.push(json!({"code": code, "message": message.into(), key: id})); }
    pub fn stops(&self) -> Vec<&fit::Finding> { self.fit.iter().filter(|f| f.severity == "stop").collect() }
    pub fn json(&self) -> Value { json!({"ready": self.problems.is_empty() && self.stops().is_empty(), "problems": self.problems, "fit": self.fit}) }
    pub fn messages(&self) -> String { self.problems.iter().filter_map(|p| p["message"].as_str()).collect::<Vec<_>>().join(" ") }
}
pub async fn check(tx: &mut Tx, app: &App, a: &Agreement) -> Result<Check> {
    let mut c = Check::default(); let (rs, fs) = (access::recipients(tx, a.id).await?, fields::of(tx, a.id).await?);
    if !rs.iter().any(|r| r.role == "signer") { c.add("no_signer", "Add at least one signer."); }
    let settings = super::settings::load(tx).await?;
    let codes: Vec<Uuid> = sqlx::query_scalar("select c.recipient_id from agreement_codes c join agreement_recipients r on r.id = c.recipient_id where r.agreement_id = $1").bind(a.id).fetch_all(&mut *tx.c).await?;
    for r in &rs {
        let who = if r.name.trim().is_empty() { "A recipient" } else { r.name.as_str() };
        if let Some(x) = paper::missing_glyphs(&r.name).first() { c.on("characters", format!("“{x}” in {who} can't be printed."), "recipient_id", r.id); }
        if r.name.trim().is_empty() { c.on("recipient_name", "A recipient has no name.", "recipient_id", r.id); }
        if !r.email.as_deref().is_some_and(crate::auth::valid_email) { c.on("recipient_email", format!("{who} has no email address."), "recipient_id", r.id); }
        match r.auth.as_str() {
            "access_code" if !codes.contains(&r.id) => c.on("access_code", format!("Set an access code for {who}."), "recipient_id", r.id),
            "sms_code" if r.phone.as_deref().is_none_or(|p| p.trim().is_empty()) => c.on("phone", format!("{who} needs a phone number to get a code by text message."), "recipient_id", r.id),
            "sms_code" if settings.sms_url.is_none() => c.on("sms_gateway", "Text messages need a gateway. An admin can set one up under Signing.", "recipient_id", r.id),
            "account" if r.user_id.is_none() => c.on("account", format!("{who} has no account here, so can't sign in to sign."), "recipient_id", r.id),
            _ => {}
        }
        if r.role == "signer" && !fs.iter().any(|f| f.recipient_id == Some(r.id) && f.kind == "signature") { c.on("no_signature_field", format!("{who} has nowhere to sign. Add a signature field."), "recipient_id", r.id); }
    }
    if a.expires_at.is_some_and(|t| t <= chrono::Utc::now()) { c.add("expiry", "The deadline is in the past."); }
    let pages = match (a.format.as_str(), a.file_id) {
        ("pdf", Some(f)) => match paper::inspect(files::bytes(tx, app, f).await?).await { Ok(i) => i.pages.len() as i32, Err(e) => { c.add("file", e.to_string()); 0 } },
        ("pdf", None) => { c.add("file", "Upload the PDF to sign."); 0 } _ => 0,
    };
    let places: Vec<&str> = content::nodes(&a.content, "field").iter().filter_map(|n| n["attrs"]["id"].as_str()).collect();
    for f in &fs {
        let name = f.name();
        let Some(r) = f.recipient_id.and_then(|r| rs.iter().find(|x| x.id == r)) else { c.on("field_recipient", format!("Choose who fills in “{name}”."), "field_id", f.id); continue };
        if !r.must_finish() { c.on("field_recipient", format!("{} only reads, so can't fill in “{name}”.", r.name), "field_id", f.id); }
        if a.format == "pdf" && !(f.page.is_some_and(|p| (1..=pages.max(1)).contains(&p)) && f.x.is_some() && f.y.is_some() && f.w.is_some() && f.h.is_some()) { c.on("field_place", format!("Place “{name}” on a page."), "field_id", f.id); }
        if a.format == "rich" && !f.node_id.as_deref().is_some_and(|n| places.contains(&n)) { c.on("field_place", format!("“{name}” isn't in the text."), "field_id", f.id); }
        if let Some(on) = f.condition.as_ref().and_then(|c| id(&c["field_id"])) && fs.iter().find(|x| x.id == on).is_none_or(|x| x.recipient_id != f.recipient_id) { c.on("condition", format!("“{name}” can only depend on a field of the same person."), "field_id", f.id); }
    }
    if a.format == "rich" {
        for p in &places { if !fs.iter().any(|f| f.node_id.as_deref() == Some(*p)) { c.add("field_unknown", "A field in the text isn't set up. Remove it or assign it."); } }
        if crate::platform::richtext::to_text(&a.content).trim().is_empty() && content::nodes(&a.content, "quote_table").is_empty() { c.add("empty", "The document is empty."); }
        if a.document_id.is_none() && !content::nodes(&a.content, "quote_table").is_empty() { c.add("quote", "There is a price table but no linked quote."); }
        let d = draft(tx, a, true).await?; let odd = paper::missing_glyphs(&crate::platform::richtext::to_text(&d.content));
        if !odd.is_empty() { c.add("characters", format!("These characters can't be printed: {}", odd.iter().take(20).collect::<String>())); }
        for m in d.missing { c.add("variable", format!("{{{{{m}}}}} has no value yet.")); }
    }
    if let Some(d) = a.document_id {
        let row: Option<(String, i64, Option<String>)> = sqlx::query_as("select status, (select count(*) from document_lines l where l.document_id = d.id and l.deleted_at is null), quote_lock(d.id) from documents d where id = $1 and deleted_at is null").bind(d).fetch_optional(&mut *tx.c).await?;
        match row {
            None => c.add("quote", "The linked quote was deleted."),
            Some((s, n, lock)) => { if !matches!(s.as_str(), "draft" | "approved" | "sent" | "viewed") { c.add("quote", format!("The linked quote is {}.", s.replace('_', " "))); } if n == 0 { c.add("quote", "The linked quote has no lines."); } if let Some(l) = lock.filter(|l| a.number.as_ref() != Some(l)) { c.add("quote", format!("The linked quote is already out for signature with {l}.")); } }
        }
    }
    if a.signature_level != "simple" {
        let ok: bool = sqlx::query_scalar("select exists (select 1 from signing_providers where id = $1 and deleted_at is null and status = 'ok' and $2 = any(levels))").bind(a.provider_id).bind(&a.signature_level).fetch_one(&mut *tx.c).await?;
        if !ok { c.add("provider", "This signature level needs a connected signing provider that offers it."); }
    }
    c.fit = fit::check(a, &rs); Ok(c)
}

/// Builds the file everyone will sign.
pub async fn pdf(tx: &mut Tx, app: &App, a: &Agreement, d: &Draft, watermark: Option<&str>) -> Result<paper::Rendered> {
    if a.format == "pdf" { let Some(f) = a.file_id else { return Err(Error::Conflict("There is no PDF yet".into())) }; return Ok(paper::Rendered { pdf: files::bytes(tx, app, f).await?, fields: vec![] }); }
    let fs = fields::of(tx, a.id).await?;
    let brand = paper::brand(tx).await?; let images = images(tx, app, &d.content).await?;
    paper::render(paper::Doc { title: a.title.clone(), subtitle: a.number.clone(), language: a.language.clone(), content: paper::nodes(&d.content, &fs), quote: d.quote.as_ref().map(quote_on_paper), images, watermark: watermark.map(str::to_string), footer: Some([a.number.clone().unwrap_or_default(), brand.name.clone()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")), ..Default::default() }, brand).await
}
/// Pictures in the text are files of ours; nothing is fetched from elsewhere.
async fn images(tx: &mut Tx, app: &App, v: &Value) -> Result<std::collections::BTreeMap<String, Vec<u8>>> {
    let mut out = std::collections::BTreeMap::new();
    for n in content::nodes(v, "image") {
        let Some(src) = n["attrs"]["src"].as_str() else { continue };
        let Some(f) = src.split_once("/files/").and_then(|(_, r)| r.split('/').next()).and_then(|s| s.parse::<Uuid>().ok()) else { continue };
        if files::may_open(tx, f).await? && let Ok(b) = files::bytes(tx, app, f).await { out.insert(src.to_string(), b); }
    }
    Ok(out)
}
fn amount(v: &Value) -> String {
    let s = dec(v).unwrap_or_default().round_dp(2); let s = format!("{s:.2}"); let (neg, s) = s.strip_prefix('-').map_or((false, s.as_str()), |s| (true, s)); let (whole, cents) = s.split_once('.').unwrap_or((s, "00"));
    let grouped: String = whole.chars().enumerate().flat_map(|(i, c)| (i > 0 && (whole.len() - i) % 3 == 0).then_some(',').into_iter().chain([c])).collect();
    format!("{}{grouped}.{cents}", if neg { "-" } else { "" })
}
fn quote_on_paper(q: &Value) -> paper::Quote {
    let s = |v: &Value| v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let plain = |v: &Value| dec(v).map(|d| d.normalize().to_string()); let pct = |v: &Value| dec(v).filter(|d| !d.is_zero()).map(|d| format!("{} %", d.normalize()));
    let cur = q["currency"].as_str().unwrap_or_default();
    paper::Quote {
        currency: cur.into(), subtotal: Some(format!("{} {cur}", amount(&q["subtotal"]))), tax: Some(format!("{} {cur}", amount(&q["tax_total"]))), total: format!("{} {cur}", amount(&q["total"])), discount: pct(&q["discount_pct"]), notes: s(&q["terms"]),
        lines: q["lines"].as_array().into_iter().flatten().map(|l| paper::QuoteLine { section: s(&l["section"]), name: s(&l["name"]).unwrap_or_default(), description: s(&l["description"]), quantity: plain(&l["quantity"]), unit: s(&l["unit"]), unit_price: Some(amount(&l["unit_price"])), discount: pct(&l["discount_pct"]), tax: pct(&l["tax_rate"]), amount: amount(&l["amount"]), optional: l["optional"] == true, selected: l["selected"] == true }).collect(),
    }
}

/// Writes the version people will sign and returns the agreement as sent.
pub async fn freeze(tx: &mut Tx, app: &App, a: &mut Agreement) -> Result<()> {
    let d = draft(tx, a, true).await?;
    if !d.missing.is_empty() { return Err(Error::Conflict("Some variables have no value".into())); }
    let made = pdf(tx, app, a, &d, None).await?; let sha = evidence::sha(&made.pdf);
    for p in &made.fields { if let Ok(f) = p.id.parse::<Uuid>() { sqlx::query("update agreement_fields set page = $3, x = $4, y = $5, w = $6, h = $7 where id = $1 and agreement_id = $2").bind(f).bind(a.id).bind(p.page as i32).bind(p.x).bind(p.y).bind(p.w).bind(p.h).execute(&mut *tx.c).await?; } }
    let (rs, fs) = (access::recipients(tx, a.id).await?, fields::of(tx, a.id).await?);
    let version = a.version + 1;
    let snap = evidence::stored(tx, &snapshot(a, &rs, &fs, &d, &sha, version)).await?; let hash = evidence::hash_json(&snap);
    let file = files::store(tx, app, &made.pdf, &format!("{}-v{version}.pdf", a.number.as_deref().unwrap_or("agreement")), "application/pdf", files::On { object_type: Some("agreement"), object_id: Some(a.id), column_key: Some("sent"), replaces: None }).await?;
    sqlx::query("insert into agreement_versions (agreement_id, version, snapshot, content_hash, pdf_file_id, pdf_sha256) values ($1,$2,$3,$4,$5,$6)").bind(a.id).bind(version).bind(&snap).bind(&hash).bind(file).bind(&sha).execute(&mut *tx.c).await?;
    sqlx::query("update agreements set version = $2, content_hash = $3, sent_at = now() where id = $1").bind(a.id).bind(version).bind(&hash).execute(&mut *tx.c).await?;
    a.version = version; a.content_hash = Some(hash); Ok(())
}

#[derive(sqlx::FromRow)] pub struct Version { pub snapshot: Value, pub content_hash: String, pub pdf_file_id: Option<Uuid>, pub pdf_sha256: String }
pub async fn version(tx: &mut Tx, agreement: Uuid, n: i32) -> Result<Version> { sqlx::query_as("select snapshot, content_hash, pdf_file_id, pdf_sha256 from agreement_versions where agreement_id = $1 and version = $2").bind(agreement).bind(n).fetch_optional(&mut *tx.c).await?.ok_or_else(|| crate::error::not_found("version")) }

#[cfg(test)]
mod tests { use super::*; #[test] fn amounts() { assert_eq!(amount(&json!("1234567.5")), "1,234,567.50"); assert_eq!(amount(&json!("-950")), "-950.00"); assert_eq!(amount(&json!(12)), "12.00"); } }
