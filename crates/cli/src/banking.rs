//! `keystead bank …`, `keystead payments …`, `keystead statement`, `keystead tax`, `keystead mileage`
use crate::{Res, client::{Client, usage}, show};
use base64::{Engine, engine::general_purpose::STANDARD};
use clap::Subcommand;
use keystead_core::tools::encode;
use reqwest::Method;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

#[derive(Subcommand)] pub enum Bank {
    /// Your bank accounts, with how many lines are open on each
    Accounts,
    /// Look into a statement file without taking it in
    Check { file: PathBuf, /// Id of the account; the only one when left out
        #[arg(long)] account: Option<String>, /// For a CSV, where the guess is wrong: '{"date":0,"amount":3}'
        #[arg(long)] columns: Option<String> },
    /// Take the new lines of a statement in. The same line is never taken twice
    Import { file: PathBuf, #[arg(long)] account: Option<String>, #[arg(long)] columns: Option<String>, /// Also lines that look like ones already here, by position: 3,7
        #[arg(long, value_delimiter = ',')] alike: Vec<usize>, /// Although the file names another account number
        #[arg(long)] other_account: bool },
    /// Statements taken in
    Statements,
    /// Lines, with what each most likely pays for
    Lines { /// open, matched, ignored or all
        #[arg(long)] status: Option<String>, /// certain, likely, possible, rule or none
        #[arg(long)] level: Option<String>, #[arg(long)] account: Option<String>, #[arg(long, short)] q: Option<String>, #[arg(long)] limit: Option<u32> },
    /// What a line could be for
    Candidates { line: String, #[arg(long, short)] q: Option<String> },
    /// Book a line: as proposed, or on what you name
    Confirm { line: String, /// Invoice or bill ids, each with an amount if it is not all: ID or ID=250.00
        #[arg(long)] document: Vec<String>, #[arg(long)] expense: Vec<String>, #[arg(long)] payment: Vec<String>, /// Book what is missing as an expense with this name
        #[arg(long)] difference: Option<String> },
    /// Book every line whose number and amount both agree
    ConfirmCertain { #[arg(long)] account: Option<String>, /// Only say which
        #[arg(long)] dry_run: bool },
    /// Make an expense from money that went out
    Expense { line: String, name: String, #[arg(long)] category: Option<String>, #[arg(long)] supplier: Option<String>, #[arg(long)] project: Option<String>, #[arg(long)] billable: bool, #[arg(long)] tax: Option<String> },
    /// Set a line aside
    Ignore { line: String, reason: String },
    /// Take back what was done with a line
    Undo { line: String },
}
#[derive(Subcommand)] pub enum Payments {
    /// Bills and expenses that are to be paid
    Due { #[arg(long)] until: Option<String> },
    List, Show { run: String },
    /// Put bills and expenses into a payment run. It pays nothing
    Prepare { /// Bill ids, each with an amount if it is not all: ID or ID=250.00
        #[arg(long)] bill: Vec<String>, #[arg(long)] expense: Vec<String>, #[arg(long)] account: Option<String>, #[arg(long)] pay_on: Option<String>, #[arg(long)] note: Option<String>, /// Ask for approval at once
        #[arg(long)] submit: bool },
    Submit { run: String }, /// Approve a run somebody else prepared
    Approve { run: String }, SendBack { run: String, #[arg(long)] note: Option<String> }, Cancel { run: String },
    /// Save the file to upload at your bank. Nothing is sent from here
    File { run: String, /// sepa or csv
        #[arg(long = "as", default_value = "sepa")] kind: String, /// Version of the SEPA file: 9 or 3
        #[arg(long)] version: Option<String>, #[arg(long, short)] out: Option<PathBuf> },
    /// Record payments by hand
    Paid { run: String, #[arg(long)] on: Option<String>, #[arg(long)] item: Vec<String> },
    /// Bank details of a supplier (companies) or colleague (people), by their last digits
    Details { kind: String, id: String },
    /// Set them. The change is logged
    SetDetails { kind: String, id: String, iban: String, #[arg(long)] bic: Option<String>, #[arg(long)] holder: Option<String>, /// How it was checked
        #[arg(long)] note: Option<String> },
}
#[derive(clap::Args)] pub struct Statement { /// Company id
    company: String, #[arg(long)] from: Option<String>, #[arg(long)] to: Option<String>, /// Save as pdf or xlsx
    #[arg(long = "as")] kind: Option<String>, #[arg(long, short)] out: Option<PathBuf>, /// Email it to the client
    #[arg(long)] send: bool, #[arg(long)] email: Option<String> }
#[derive(clap::Args)] pub struct Tax { #[arg(long)] from: Option<String>, #[arg(long)] to: Option<String>, /// invoice or cash
    #[arg(long)] basis: Option<String>, /// Save as xlsx or pdf
    #[arg(long = "as")] kind: Option<String>, #[arg(long, short)] out: Option<PathBuf> }
#[derive(clap::Args)] pub struct Mileage { /// Distance, e.g. 84.5
    distance: String, /// What for
    name: String, /// Rate id; the only one that fits the day when left out
    #[arg(long)] rate: Option<String>, #[arg(long)] on: Option<String>, #[arg(long)] route: Option<String>, #[arg(long)] project: Option<String>, #[arg(long)] billable: bool, /// Days away at a daily rate instead of a drive
    #[arg(long)] days: bool, #[arg(long)] submit: bool }

fn query(p: &[(&str, Option<String>)]) -> String { let q: Vec<String> = p.iter().filter_map(|(k, v)| Some(format!("{k}={}", encode(v.as_ref()?)))).collect(); if q.is_empty() { String::new() } else { format!("?{}", q.join("&")) } }
fn obj(p: Vec<(&str, Value)>) -> Value { Value::Object(p.into_iter().filter(|x| !x.1.is_null()).map(|(k, v)| (k.to_string(), v)).collect::<Map<_, _>>()) }
fn list(v: &Value, fields: &[&str], js: bool) { if js { return show::json(v); } show::rows(v["data"].as_array().map_or(&[], Vec::as_slice), &fields.iter().map(|s| s.to_string()).collect::<Vec<_>>()) }
fn number(s: &str, what: &str) -> Res<Value> { match s.parse::<serde_json::Number>() { Ok(n) => Ok(Value::Number(n)), Err(_) => usage(format!("{what} has to be a number like 12.50")) } }
/// `ID` or `ID=250.00`
fn picks(key: &str, v: &[String]) -> Res<Vec<Value>> { v.iter().map(|s| Ok(match s.split_once('=') { Some((i, a)) => json!({key: i, "amount": number(a, "The amount")?}), None => json!({key: s}) })).collect() }
async fn account(c: &Client, given: Option<String>) -> Res<String> {
    if let Some(a) = given { return Ok(a); } let v = c.get("/bank/accounts").await?; let all: Vec<&Value> = v["data"].as_array().into_iter().flatten().filter(|a| a["active"] == true).collect();
    match all[..] { [a] => Ok(a["id"].as_str().unwrap_or_default().into()), [] => usage("There is no bank account yet. Add one: keystead create bank_accounts name=… iban=…"), _ => usage(format!("Say which account with --account: {}", all.iter().map(|a| format!("{} ({})", show::cell(&a["name"]), show::cell(&a["id"]))).collect::<Vec<_>>().join(", "))) }
}
fn upload(file: &Path, columns: Option<String>) -> Res<Vec<(&'static str, Value)>> {
    let Ok(b) = std::fs::read(file) else { return usage(format!("Can't read {}", file.display())) }; let mut o = vec![("name", json!(file.file_name().map(|n| n.to_string_lossy().into_owned()))), ("data", json!(STANDARD.encode(b)))];
    if let Some(c) = columns { let Ok(c) = serde_json::from_str::<Value>(&c) else { return usage("--columns has to be JSON like '{\"date\":0,\"amount\":3}'") }; o.push(("columns", c)); } Ok(o)
}
async fn save(c: &Client, path: &str, out: Option<PathBuf>, name: String) -> Res<()> {
    let b = c.bytes(c.request(Method::GET, path)).await?; let p = out.unwrap_or_else(|| PathBuf::from(name)); crate::write_file(&p, &b)?; show::out(&format!("Saved {}", p.display())); Ok(())
}
pub async fn bank(c: &Client, cmd: Bank, js: bool) -> Res<()> {
    let v = match cmd {
        Bank::Accounts => { list(&c.get("/bank/accounts").await?, &["name", "iban", "currency", "open", "last_line", "balance", "id"], js); return Ok(()); }
        Bank::Check { file, account: a, columns } => { let a = account(c, a).await?; let v = c.post(&format!("/bank/accounts/{}/preview", encode(&a)), &obj(upload(&file, columns)?)).await?; if js { show::json(&v); return Ok(()); } show::out(&format!("{} new, {} already here, {} look like ones that are here", v["new"], v["known"], v["alike"])); for n in v["notes"].as_array().into_iter().flatten() { show::out(&show::cell(n)); } if let Some(m) = v["table"]["missing"].as_array().filter(|m| !m.is_empty()) { show::out(&format!("Say with --columns where these are: {}", m.iter().map(show::cell).collect::<Vec<_>>().join(", "))); } show::rows(v["lines"].as_array().map_or(&[], Vec::as_slice), &["index", "state", "booked_on", "amount", "name", "text"].map(String::from)); return Ok(()); }
        Bank::Import { file, account: a, columns, alike, other_account } => { let a = account(c, a).await?; let mut o = upload(&file, columns)?; o.push(("take_alike", json!(alike))); o.push(("other_account", json!(other_account))); let v = c.post(&format!("/bank/accounts/{}/import", encode(&a)), &obj(o)).await?; if !js { show::out(&format!("{} taken in, {} already here, {} look like ones that are here", v["taken"], v["known"], v["alike"])); return Ok(()); } v }
        Bank::Statements => { list(&c.get("/bank/imports").await?, &["file_name", "account", "from", "to", "taken", "booked", "open", "id"], js); return Ok(()); }
        Bank::Lines { status, level, account, q, limit } => {
            let v = c.get(&format!("/bank/lines{}", query(&[("status", status), ("level", level), ("account_id", account), ("q", q), ("limit", limit.map(|l| l.to_string()))]))).await?; if js { show::json(&v); return Ok(()); }
            let rows: Vec<Vec<String>> = v["data"].as_array().into_iter().flatten().map(|l| { let s = &l["suggestion"]; vec![show::cell(&l["booked_on"]), show::cell(&l["amount"]), show::cell(&l["name"]), show::cell(&l["text"]).chars().take(50).collect(), if l["status"] == "open" { show::cell(&s["level"]) } else { show::cell(&l["status"]) }, s["parts"].as_array().or(l["booked"].as_array()).into_iter().flatten().map(|p| show::cell(&p["label"])).collect::<Vec<_>>().join(", "), show::cell(&l["id"])] }).collect();
            show::table(&["date", "amount", "name", "text", "match", "for", "id"].map(String::from), &rows); show::out(&format!("{} lines, {} open, {} certain", v["total"], v["counts"]["open"], v["certain"])); return Ok(());
        }
        Bank::Candidates { line, q } => { list(&c.get(&format!("/bank/lines/{}/candidates{}", encode(&line), query(&[("q", q)]))).await?, &["label", "kind", "party", "left", "currency", "date", "document_id", "expense_id", "payment_id"], js); return Ok(()); }
        Bank::Confirm { line, document, expense, payment, difference } => { let mut parts = picks("document_id", &document)?; parts.extend(picks("expense_id", &expense)?); parts.extend(picks("payment_id", &payment)?); c.post(&format!("/bank/lines/{}/confirm", encode(&line)), &obj(vec![("parts", json!(parts)), ("difference", difference.map_or(Value::Null, |d| json!({"name": d})))])).await? }
        Bank::ConfirmCertain { account, dry_run } => {
            let v = c.get(&format!("/bank/lines{}", query(&[("level", Some("certain".into())), ("limit", Some("500".into())), ("account_id", account)]))).await?; let lines: Vec<Value> = v["data"].as_array().into_iter().flatten().map(|l| json!({"id": l["id"], "key": l["suggestion"]["key"]})).collect();
            if dry_run || lines.is_empty() { if js { show::json(&v); } else if lines.is_empty() { show::out("No line is certain."); } else { for l in v["data"].as_array().into_iter().flatten() { show::out(&format!("{} {} {} → {}", show::cell(&l["booked_on"]), show::cell(&l["amount"]), show::cell(&l["name"]), l["suggestion"]["parts"].as_array().into_iter().flatten().map(|p| show::cell(&p["label"])).collect::<Vec<_>>().join(", "))); } } return Ok(()); }
            c.post("/bank/confirm", &json!({"lines": lines})).await?
        }
        Bank::Expense { line, name, category, supplier, project, billable, tax } => { let tax = match tax { Some(t) => number(&t, "The tax")?, None => Value::Null }; c.post(&format!("/bank/lines/{}/expense", encode(&line)), &obj(vec![("name", json!(name)), ("category", json!(category)), ("supplier_id", json!(supplier)), ("project_id", json!(project)), ("billable", json!(billable)), ("tax_amount", tax)])).await? }
        Bank::Ignore { line, reason } => c.post(&format!("/bank/lines/{}/ignore", encode(&line)), &json!({"reason": reason})).await?,
        Bank::Undo { line } => c.post(&format!("/bank/lines/{}/undo", encode(&line)), &json!({})).await?,
    };
    if js { show::json(&v) } else { show::any(&v, &[]) } Ok(())
}
pub async fn payments(c: &Client, cmd: Payments, js: bool) -> Res<()> {
    let at = |r: &str, w: &str| format!("/payment-runs/{}{w}", encode(r));
    let v = match cmd {
        Payments::Due { until } => { list(&c.get(&format!("/payment-runs/due{}", query(&[("until", until)]))).await?, &["kind", "label", "party", "amount", "currency", "due_date", "account", "warning", "why_not", "id"], js); return Ok(()); }
        Payments::List => { list(&c.get("/payment-runs").await?, &["number", "status", "pay_on", "total", "currency", "items", "paid", "by", "approved_by", "id"], js); return Ok(()); }
        Payments::Show { run } => { let v = c.get(&at(&run, "")).await?; if js { show::json(&v); return Ok(()); } show::out(&format!("{}: {}, {} {} on {}", show::cell(&v["number"]), show::cell(&v["status"]), v["total"], show::cell(&v["currency"]), show::cell(&v["pay_on"]))); show::rows(v["items"].as_array().map_or(&[], Vec::as_slice), &["payee", "account", "amount", "text", "warning_text", "paid_on", "id"].map(String::from)); return Ok(()); }
        Payments::Prepare { bill, expense, account, pay_on, note, submit } => { let mut i = picks("bill_id", &bill)?; i.extend(picks("expense_id", &expense)?); if i.is_empty() { return usage("Name at least one --bill or --expense. `keystead payments due` lists them"); } c.post("/payment-runs", &obj(vec![("items", json!(i)), ("account_id", json!(account)), ("pay_on", json!(pay_on)), ("note", json!(note)), ("submit", json!(submit))])).await? }
        Payments::Submit { run } => c.post(&at(&run, "/submit"), &json!({})).await?, Payments::Approve { run } => c.post(&at(&run, "/approve"), &json!({})).await?, Payments::SendBack { run, note } => c.post(&at(&run, "/send-back"), &obj(vec![("note", json!(note))])).await?, Payments::Cancel { run } => c.post(&at(&run, "/cancel"), &json!({})).await?,
        Payments::File { run, kind, version, out } => { let name = c.get(&at(&run, "")).await?["number"].as_str().unwrap_or("payments").to_string(); let ext = if kind == "csv" { "csv" } else { "xml" }; save(c, &at(&run, &format!("/file{}", query(&[("as", Some(kind)), ("version", version)]))), out, format!("{name}.{ext}")).await?; show::out("Nothing was sent. Upload the file at your bank."); return Ok(()); }
        Payments::Paid { run, on, item } => { c.send(c.request(Method::PUT, &at(&run, "/paid")).json(&obj(vec![("paid_on", json!(on)), ("item_ids", if item.is_empty() { Value::Null } else { json!(item) })]))).await? }
        Payments::Details { kind, id } => c.get(&format!("/bank-details/{}/{}", encode(&kind), encode(&id))).await?,
        Payments::SetDetails { kind, id, iban, bic, holder, note } => { c.send(c.request(Method::PUT, &format!("/bank-details/{}/{}", encode(&kind), encode(&id))).json(&obj(vec![("iban", json!(iban)), ("bic", json!(bic)), ("holder", json!(holder)), ("note", json!(note))]))).await? }
    };
    if js { show::json(&v) } else { show::any(&v, &[]) } Ok(())
}
pub async fn statement(c: &Client, s: Statement, js: bool) -> Res<()> {
    let at = format!("/companies/{}/statement", encode(&s.company));
    if s.send { let v = c.post(&format!("{at}/send"), &obj(vec![("email", json!(s.email)), ("from", json!(s.from)), ("to", json!(s.to))])).await?; if js { show::json(&v); } else { show::out(&format!("On its way to {}", show::cell(&v["emailed_to"]))); } return Ok(()); }
    if let Some(k) = s.kind { let name = format!("statement.{k}"); return save(c, &format!("{at}/file{}", query(&[("as", Some(k)), ("from", s.from), ("to", s.to)])), s.out, name).await; }
    let v = c.get(&format!("{at}{}", query(&[("from", s.from), ("to", s.to)]))).await?; if js { show::json(&v); return Ok(()); }
    for a in v["accounts"].as_array().into_iter().flatten() { show::out(&format!("{}: {} brought forward", show::cell(&a["currency"]), a["opening"])); show::rows(a["rows"].as_array().map_or(&[], Vec::as_slice), &["date", "kind", "number", "charge", "payment", "balance"].map(String::from)); show::out(&format!("Balance {} {}", a["closing"], show::cell(&a["currency"]))); } Ok(())
}
pub async fn tax(c: &Client, t: Tax, js: bool) -> Res<()> {
    if let Some(k) = t.kind { let name = format!("tax-overview.{k}"); return save(c, &format!("/tax-overview/file{}", query(&[("as", Some(k)), ("from", t.from), ("to", t.to), ("basis", t.basis)])), t.out, name).await; }
    let v = c.get(&format!("/tax-overview{}", query(&[("from", t.from), ("to", t.to), ("basis", t.basis)]))).await?; if js { show::json(&v); return Ok(()); }
    let rows: Vec<Vec<String>> = ["collected", "paid"].iter().flat_map(|k| v[*k]["rates"].as_array().into_iter().flatten().map(move |r| vec![k.to_string(), show::cell(&r["rate"]), show::cell(&r["net"]), show::cell(&r["tax"]), show::cell(&r["entries"])])).collect(); show::out(&format!("{} to {}, in {}", show::cell(&v["from"]), show::cell(&v["to"]), show::cell(&v["currency"])));
    show::table(&["tax", "rate", "before tax", "tax amount", "entries"].map(String::from), &rows); show::out(&format!("Collected less paid: {}", v["difference"])); show::out(&show::cell(&v["note"])); Ok(())
}
pub async fn mileage(c: &Client, m: Mileage, js: bool) -> Res<()> {
    let kind = if m.days { "allowance" } else { "mileage" }; let n = number(&m.distance, if m.days { "The number of days" } else { "The distance" })?;
    let rate = match m.rate { Some(r) => r, None => { let v = c.get("/r/expense_rates?limit=200").await?; let all: Vec<&Value> = v["data"].as_array().into_iter().flatten().filter(|r| r["kind"] == kind && m.on.as_deref().is_none_or(|d| r["starts_on"].as_str().is_none_or(|s| s <= d) && r["ends_on"].as_str().is_none_or(|e| d <= e)) && (m.on.is_some() || r["ends_on"].is_null())).collect();
        match all[..] { [r] => r["id"].as_str().unwrap_or_default().into(), [] => return usage("There is no rate for that. An admin adds one: keystead create expense_rates kind=mileage name=Car rate=…"), _ => return usage(format!("Say which rate with --rate: {}", all.iter().map(|r| format!("{} {} per {} ({})", show::cell(&r["name"]), show::cell(&r["rate"]), show::cell(&r["unit"]), show::cell(&r["id"]))).collect::<Vec<_>>().join(", "))) } } };
    let v = c.post("/r/expenses", &obj(vec![("kind", json!(kind)), ("name", json!(m.name)), ("rate_id", json!(rate)), ("quantity", n), ("date", json!(m.on)), ("route", json!(m.route)), ("project_id", json!(m.project)), ("billable", json!(m.billable)), ("status", if m.submit { json!("submitted") } else { Value::Null })])).await?;
    if js { show::json(&v) } else { show::out(&format!("{}: {} {} ({})", show::cell(&v["name"]), v["amount"], show::cell(&v["currency"]), show::cell(&v["id"]))) } Ok(())
}
