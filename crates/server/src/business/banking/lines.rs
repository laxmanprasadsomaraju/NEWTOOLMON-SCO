//! Statements: taking a file in, what each line most likely pays for, and booking it once somebody says so.
use super::{mark, reads, writes};
use crate::{business::{documents, expenses, payments, util::*}, ctx::{Ctx, Tx}, crud, error::{Error, Result, bad, field, not_found}, events::{self, Ev}};
use axum::{Json, extract::{Path, Query}, http::StatusCode};
use base64::{Engine, engine::general_purpose::STANDARD};
use chrono::{Days, NaiveDate};
use keystead_core::{bank::{iban, read::{self, Columns, Entry, Statement}, squash, suggest::{Book, Guess, Level, Line as Ask, Open}}, caps::{Access, Module}, money};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;

const OPEN: i64 = 3_000;

// ── taking a file in ──
#[derive(Deserialize)] #[serde(deny_unknown_fields)]
pub struct Upload { #[serde(default)] name: String, /** The file as base64. */ #[serde(default)] data: Option<String>, /** Or as plain text. */ #[serde(default)] text: Option<String>, /** What the columns of a CSV are, where the guess is wrong. */ #[serde(default)] columns: Option<Columns>,
    /// Lines that look like ones already here but say something else, to be taken in all the same.
    #[serde(default)] take_alike: Vec<usize>, /** The file names another account number. */ #[serde(default)] other_account: bool }
#[derive(Debug, Clone, Copy, PartialEq)] enum State { New, Known, Alike }
struct Read { statement: Statement, prints: Vec<(String, i32)>, states: Vec<State>, currency: String, account_name: String, foreign: Option<String> }

async fn take(ctx: &Ctx, tx: &mut Tx, account: Uuid, b: &Upload) -> Result<Read> {
    writes(tx)?; let row: Option<(String, Option<String>, String)> = sqlx::query_as("select name, iban, currency from bank_accounts where id = $1 and deleted_at is null for update").bind(account).fetch_optional(&mut *tx.c).await?; let Some((account_name, own, currency)) = row else { return Err(not_found("bank account")) };
    let text = match (&b.data, &b.text) { (Some(d), _) => { let raw = STANDARD.decode(d.trim()).map_err(|_| Error::Bad("The file didn't arrive whole. Try again.".into()))?; if raw.len() > read::MAX_BYTES { return bad("This file is too large. Export a shorter period."); } read::decode(&raw) } (None, Some(t)) => t.clone(), _ => return field("data", "Send the file") };
    if text.len() > read::MAX_BYTES * 2 { return bad("This file is too large. Export a shorter period."); }
    ctx.app.limits.take("bank_file", &ctx.user.to_string(), 60, 60)?;
    // Reading is work for a processor, not for the threads that answer everybody else.
    let columns = b.columns.clone(); let mut s = tokio::task::spawn_blocking(move || read::read(&text, columns.as_ref())).await.map_err(|e| Error::Internal(e.into()))?.map_err(Error::Bad)?;
    let foreign = s.iban.as_ref().filter(|i| own.as_ref().is_some_and(|o| o != *i)).map(|i| iban::mask(i));
    let n = s.entries.len(); s.entries.retain(|e| e.currency.as_ref().is_none_or(|c| *c == currency)); if s.entries.len() < n { s.notes.push(format!("{} lines in another currency than {currency} were left out", n - s.entries.len())); }
    let (first, last) = (s.entries.iter().map(|e| e.on).min(), s.entries.iter().map(|e| e.on).max());
    let had: Vec<(NaiveDate, Decimal, String)> = sqlx::query_as("select booked_on, amount, print from bank_lines where account_id = $1 and deleted_at is null and booked_on between $2 and $3").bind(account).bind(first).bind(last).fetch_all(&mut *tx.c).await?;
    type ByDay = HashMap<(NaiveDate, Decimal), i32>;
    let (mut same, mut like): (HashMap<&str, i32>, ByDay) = Default::default(); for (on, a, p) in &had { *same.entry(p).or_default() += 1; *like.entry((*on, *a)).or_default() += 1; }
    let prints: Vec<String> = s.entries.iter().map(|e| hex::encode(&Sha256::digest(read::fingerprint(e, &currency).as_bytes())[..16])).collect();
    // The n-th line that says the same is known when that many are here already.
    let mut seen: HashMap<&str, i32> = HashMap::new(); let prints: Vec<(String, i32)> = prints.iter().map(|p| { let n = seen.entry(p).or_default(); *n += 1; (p.clone(), *n) }).collect();
    let mut states: Vec<State> = prints.iter().map(|(p, n)| if *n <= same.get(p.as_str()).copied().unwrap_or(0) { State::Known } else { State::New }).collect();
    for (e, st) in s.entries.iter().zip(&states) { if *st == State::Known && let Some(n) = like.get_mut(&(e.on, e.amount)) { *n -= 1; } }
    // Another export of the same account words the same line differently. Same day and amount, and not accounted for yet: ask.
    for (e, st) in s.entries.iter().zip(&mut states) { if *st == State::New && let Some(n) = like.get_mut(&(e.on, e.amount)).filter(|n| **n > 0) { *n -= 1; *st = State::Alike; } }
    Ok(Read { statement: s, prints, states, currency, account_name, foreign })
}
fn summary(r: &Read) -> Value {
    let s = &r.statement; let n = |x: State| r.states.iter().filter(|s| **s == x).count(); let sum = |f: &dyn Fn(&Entry) -> bool| s.entries.iter().zip(&r.states).filter(|(e, st)| **st == State::New && f(e)).map(|(e, _)| e.amount).sum::<Decimal>();
    json!({"format": s.format, "account": r.account_name, "currency": r.currency, "other_account": r.foreign, "from": s.entries.iter().map(|e| e.on).min(), "to": s.entries.iter().map(|e| e.on).max(), "closing": s.closing, "closing_on": s.closing_on, "new": n(State::New), "known": n(State::Known), "alike": n(State::Alike), "money_in": sum(&|e| e.amount > Decimal::ZERO), "money_out": sum(&|e| e.amount < Decimal::ZERO), "notes": s.notes, "table": s.table})
}
/// Reads the file and changes nothing.
pub async fn preview_h(ctx: Ctx, Path(account): Path<Uuid>, Json(b): Json<Upload>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let r = take(&ctx, &mut tx, account, &b).await?; let mut v = summary(&r);
    // What is new or doubtful comes first: those are the lines somebody looks at.
    let mut order: Vec<usize> = (0..r.states.len()).collect(); order.sort_by_key(|i| (match r.states[*i] { State::Alike => 0, State::New => 1, State::Known => 2 }, *i));
    v["total"] = r.states.len().into(); v["lines"] = order.into_iter().take(300).map(|i| { let e = &r.statement.entries[i]; json!({"index": i, "booked_on": e.on, "amount": e.amount, "name": e.name, "text": e.text, "state": match r.states[i] { State::New => "new", State::Known => "known", State::Alike => "alike" }}) }).collect(); Ok(Json(v))
}
pub async fn import_h(ctx: Ctx, Path(account): Path<Uuid>, Json(b): Json<Upload>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let r = take(&ctx, &mut tx, account, &b).await?; let s = &r.statement;
    if let Some(t) = &s.table && !t.missing.is_empty() { return field("columns", format!("Say which column holds the {}", t.missing.join(" and the "))); }
    if let Some(o) = &r.foreign && !b.other_account { return field("other_account", format!("This file belongs to another account ({o}), not to {}", r.account_name)); }
    if s.entries.is_empty() { return bad("There are no lines to take in"); }
    let taken: Vec<usize> = (0..s.entries.len()).filter(|i| r.states[*i] == State::New || r.states[*i] == State::Alike && b.take_alike.contains(i)).collect(); let mut v = summary(&r); v["taken"] = taken.len().into(); v["import_id"] = Value::Null;
    if taken.is_empty() { return Ok(Json(v)); }
    let name: String = { let n = b.name.rsplit(['/', '\\']).next().unwrap_or_default().trim().chars().take(200).collect::<String>(); if n.is_empty() { "Statement".into() } else { n } };
    let import: Uuid = sqlx::query_scalar("insert into bank_imports (account_id, file_name, format, first_on, last_on, closing, closing_on, taken, known, columns) values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) returning id").bind(account).bind(&name).bind(s.format).bind(s.entries.iter().map(|e| e.on).min()).bind(s.entries.iter().map(|e| e.on).max()).bind(s.closing).bind(s.closing_on).bind(taken.len() as i32).bind((s.entries.len() - taken.len()) as i32).bind(s.table.as_ref().map(|t| json!(t.columns))).fetch_one(&mut *tx.c).await?;
    let rows: Vec<Value> = taken.iter().map(|i| { let e = &s.entries[*i]; json!({"on": e.on, "value": e.value_on, "amount": e.amount, "name": e.name, "text": e.text, "reference": e.reference, "hint": e.iban.as_deref().map(iban::mask), "hash": e.iban.as_deref().map(|i| mark(&ctx.app, i)), "print": r.prints[*i].0, "nth": r.prints[*i].1}) }).collect();
    sqlx::query("insert into bank_lines (account_id, import_id, booked_on, value_on, amount, currency, name, text, reference, other_hint, other_hash, format, print, nth) select $1, $2, (x->>'on')::date, (x->>'value')::date, (x->>'amount')::numeric, $3, x->>'name', x->>'text', x->>'reference', x->>'hint', x->>'hash', $4, x->>'print', (x->>'nth')::int from jsonb_array_elements($5) x").bind(account).bind(import).bind(&r.currency).bind(s.format).bind(json!(rows)).execute(&mut *tx.c).await?;
    events::emit(&mut tx, Ev { verb: "created", object_type: "bank_import", object_id: import, board_id: None, title: Some(&name), data: json!({"account": r.account_name, "taken": taken.len()}) }).await?;
    tx.commit().await?; v["import_id"] = json!(import); Ok(Json(v))
}
#[derive(Deserialize)] pub struct ImportsQ { #[serde(default)] account_id: Option<Uuid> }
pub async fn imports_h(ctx: Ctx, Query(q): Query<ImportsQ>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; reads(&tx)?;
    let rows: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', i.id, 'account_id', i.account_id, 'account', a.name, 'currency', a.currency, 'file_name', i.file_name, 'format', i.format, 'from', i.first_on, 'to', i.last_on, 'closing', i.closing, 'closing_on', i.closing_on, 'taken', i.taken, 'known', i.known, 'columns', i.columns, 'created_at', i.created_at, 'by', u.name, 'open', (select count(*) from bank_lines l where l.import_id = i.id and l.status = 'open'), 'booked', (select count(*) from bank_lines l where l.import_id = i.id and l.status = 'matched'))
        from bank_imports i join bank_accounts a on a.id = i.account_id left join users u on u.id = i.created_by where i.deleted_at is null and a.deleted_at is null and ($1::uuid is null or i.account_id = $1) order by i.created_at desc limit 500").bind(q.account_id).fetch_all(&mut *tx.c).await?; Ok(Json(json!({"data": rows})))
}
/// Takes a file out again as long as nothing was booked from it.
pub async fn forget_h(ctx: Ctx, Path(import): Path<Uuid>) -> Result<StatusCode> {
    let mut tx = ctx.tx().await?; writes(&tx)?; let name: Option<String> = sqlx::query_scalar("select file_name from bank_imports where id = $1 and deleted_at is null for update").bind(import).fetch_optional(&mut *tx.c).await?; let Some(name) = name else { return Err(not_found("statement")) };
    let n: i64 = sqlx::query_scalar("select count(*) from bank_lines where import_id = $1 and settled <> 0").bind(import).fetch_one(&mut *tx.c).await?; if n > 0 { return Err(Error::Conflict(format!("{n} lines of this statement are booked. Undo them first."))); }
    sqlx::query("delete from bank_lines where import_id = $1").bind(import).execute(&mut *tx.c).await?; sqlx::query("delete from bank_imports where id = $1").bind(import).execute(&mut *tx.c).await?;
    events::emit(&mut tx, Ev { verb: "deleted", object_type: "bank_import", object_id: import, board_id: None, title: Some(&name), data: json!({}) }).await?; tx.commit().await?; Ok(StatusCode::NO_CONTENT)
}

// ── what is open ──
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)] enum What { Document(Uuid), Payment(Uuid), Expense(Uuid) }
struct Shelf { open: Vec<Open>, what: Vec<What>, kinds: Vec<String>, docs: Vec<Option<Uuid>> }
#[derive(sqlx::FromRow)] struct OpenRow { what: String, id: Uuid, document_id: Option<Uuid>, kind: String, income: bool, numbers: Vec<String>, label: String, party: Option<Uuid>, party_name: Option<String>, currency: String, left_: Decimal, on_: Option<NaiveDate>, run: Option<Uuid>, run_number: Option<String>, code: Option<String> }
/// Everything money can still come in or go out for, and what was entered by hand and has no line yet.
async fn shelf(tx: &mut Tx, from: Option<NaiveDate>) -> Result<Shelf> {
    let rows: Vec<OpenRow> = sqlx::query_as("with due as (select distinct on (coalesce(i.document_id, i.expense_id)) i.document_id, i.expense_id, i.amount, i.code, r.id as run, r.number from payment_run_items i join payment_runs r on r.id = i.run_id where i.paid_on is null and i.deleted_at is null and r.deleted_at is null and r.status = 'approved' order by coalesce(i.document_id, i.expense_id), r.approved_at desc)
        select 'document' as what, d.id, d.id as document_id, d.kind, d.kind in ('invoice','prepayment_invoice') as income, array_remove(array[d.number, case when d.kind = 'bill' then d.reference end], null) as numbers, coalesce(d.number, d.title, 'Draft') as label, d.company_id as party, c.name as party_name, d.currency, least(d.balance, coalesce(u.amount, d.balance)) as left_, d.due_date as on_, u.run, u.number as run_number, u.code
          from documents d left join companies c on c.id = d.company_id left join due u on u.document_id = d.id where d.deleted_at is null and d.balance > 0 and (d.kind in ('invoice','prepayment_invoice','credit_note') and d.status in ('sent','viewed','partially_paid','overdue') or d.kind = 'bill' and d.status in ('approved','received','partially_paid','overdue'))
        union all select 'expense', e.id, null, 'expense', false, '{}', e.name, e.user_id, w.name, coalesce(e.currency, (select base_currency from orgs where id = e.org_id)), e.amount, e.date, u.run, u.number, u.code from expenses e left join users w on w.id = e.user_id left join due u on u.expense_id = e.id where e.deleted_at is null and e.status = 'approved' and e.paid_by = 'person' and e.amount > 0
        union all select 'payment', p.id, d.id, d.kind, (d.kind in ('invoice','prepayment_invoice')) = (p.amount > 0), array_remove(array[d.number, case when d.kind = 'bill' then d.reference end, p.reference], null), coalesce(d.number, d.title, 'Draft'), d.company_id, c.name, d.currency, abs(p.amount), p.date, null, null, null
          from payments p join documents d on d.id = p.document_id left join companies c on c.id = d.company_id where p.deleted_at is null and d.deleted_at is null and p.credit_note_id is null and p.method <> 'credit' and p.date >= $1 and not exists (select 1 from bank_matches m where m.payment_id = p.id and m.deleted_at is null)
        union all select 'repaid', e.id, null, 'expense', false, '{}', e.name, coalesce(e.supplier_id, e.user_id), coalesce(s.name, w.name), coalesce(e.currency, (select base_currency from orgs where id = e.org_id)), e.amount, coalesce((select max(paid_on) from payment_run_items i where i.expense_id = e.id), case when e.paid_by = 'company' then e.date else e.updated_at::date end), null, null, (select max(code) from payment_run_items i where i.expense_id = e.id and i.paid_on is not null)
          from expenses e left join users w on w.id = e.user_id left join companies s on s.id = e.supplier_id where e.deleted_at is null and e.status = 'reimbursed' and e.amount > 0 and greatest(e.date, e.updated_at::date) >= $1 and not exists (select 1 from bank_matches m where m.expense_id = e.id and m.deleted_at is null)
        order by on_ nulls last, id limit 20000").bind(from.and_then(|d| d.checked_sub_days(Days::new(31))).unwrap_or(NaiveDate::from_ymd_opt(1990, 1, 1).unwrap_or_default())).fetch_all(&mut *tx.c).await?;
    let mut s = Shelf { open: vec![], what: vec![], kinds: vec![], docs: vec![] };
    for r in rows {
        s.what.push(match r.what.as_str() { "document" => What::Document(r.id), "payment" => What::Payment(r.id), _ => What::Expense(r.id) }); s.kinds.push(r.kind); s.docs.push(r.document_id);
        s.open.push(Open { id: r.id, entered: matches!(r.what.as_str(), "payment" | "repaid"), income: r.income, numbers: r.numbers.into_iter().chain(r.code).collect(), label: r.label, party: r.party, party_name: r.party_name.unwrap_or_default(), currency: r.currency, left: r.left_, on: r.on_, run: r.run.zip(r.run_number) });
    }
    Ok(s)
}
#[derive(Debug, Clone, sqlx::FromRow)] struct Line { id: Uuid, booked_on: NaiveDate, amount: Decimal, currency: String, name: String, text: String, reference: String, other_hash: Option<String>, status: String, settled: Decimal }
const LINE: &str = "select l.id, l.booked_on, l.amount, l.currency, l.name, l.text, l.reference, l.other_hash, l.status, l.settled from bank_lines l where l.deleted_at is null";
#[derive(Debug, Clone, sqlx::FromRow)] struct Saved { id: Uuid, contains: String, direction: String, company_id: Option<Uuid>, category: Option<String>, project_id: Option<Uuid>, name: Option<String> }
struct Known { rules: Vec<(String, Saved)>, accounts: HashMap<String, Uuid> }
async fn known(tx: &mut Tx) -> Result<Known> {
    let rules: Vec<Saved> = sqlx::query_as("select id, contains, direction, company_id, category, project_id, name from bank_rules where deleted_at is null order by length(contains) desc, created_at limit 2000").fetch_all(&mut *tx.c).await?;
    let accounts: Vec<(String, Uuid)> = sqlx::query_as("select hash, (array_agg(coalesce(company_id, user_id)))[1] from bank_details where deleted_at is null group by hash having count(*) = 1").fetch_all(&mut *tx.c).await?;
    Ok(Known { rules: rules.into_iter().map(|r| (squash(&r.contains), r)).collect(), accounts: accounts.into_iter().collect() })
}
/// The proposal for one line, if there is one.
struct Idea<'a> { guess: Option<Guess>, rule: Option<&'a Saved> }
fn idea<'a>(b: &Book, k: &'a Known, l: &Line) -> Idea<'a> {
    let hay = squash(&format!("{} {} {}", l.name, l.text, l.reference)); let income = l.amount > Decimal::ZERO;
    let rule = k.rules.iter().find(|(w, r)| hay.contains(w.as_str()) && match r.direction.as_str() { "in" => income, "out" => !income, _ => true }).map(|r| &r.1);
    let account = l.other_hash.as_ref().and_then(|h| k.accounts.get(h)).copied();
    let (party, because) = match (account, rule.and_then(|r| r.company_id)) { (Some(a), _) => (Some(a), "The account number"), (None, Some(c)) => (Some(c), "Your saved text"), _ => (None, "") };
    Idea { guess: b.guess(&Ask { on: l.booked_on, amount: l.amount - l.settled, currency: &l.currency, name: &l.name, text: &format!("{} {}", l.text, l.reference), party, because }), rule }
}
fn key(line: Uuid, g: &Guess, s: &Shelf) -> String { let mut h = Sha256::new(); h.update(line.as_bytes()); for p in &g.parts { h.update(s.open[p.at].id.as_bytes()); h.update(format!("{} {}", p.amount, p.own)); } hex::encode(&h.finalize()[..8]) }
fn part(s: &Shelf, at: usize, amount: Option<(Decimal, Decimal)>) -> Value {
    let o = &s.open[at]; let mut v = json!({"kind": s.kinds[at], "entered": o.entered, "document_id": s.docs[at], "label": o.label, "party_id": o.party, "party": o.party_name, "currency": o.currency, "left": o.left, "date": o.on, "income": o.income});
    match s.what[at] { What::Payment(p) => { v["payment_id"] = json!(p); } What::Expense(e) => { v["expense_id"] = json!(e); } What::Document(_) => {} } if let Some((a, own)) = amount { v["amount"] = json!(a); v["own_amount"] = json!(own); } v
}
fn said(l: &Line, i: &Idea, s: &Shelf, twice: bool) -> Value {
    if let Some(g) = &i.guess {
        let level = if twice && g.level == Level::Certain { Level::Likely } else { g.level }; let mut why = g.why.clone(); if twice { why.push("Another line points at the same one".into()); }
        return json!({"level": level, "why": why, "over": g.over, "key": key(l.id, g, s), "parts": g.parts.iter().map(|p| part(s, p.at, Some((p.amount, p.own)))).collect::<Vec<_>>()});
    }
    match i.rule { Some(r) if l.amount < Decimal::ZERO && r.category.is_some() => json!({"level": "rule", "why": [format!("You saved “{}”", r.contains)], "rule_id": r.id, "expense": {"name": r.name.clone().unwrap_or_else(|| if l.name.is_empty() { l.text.chars().take(80).collect() } else { l.name.clone() }), "category": r.category, "supplier_id": r.company_id, "project_id": r.project_id}}), _ => Value::Null }
}

#[derive(Deserialize)] pub struct ListQ { #[serde(default)] account_id: Option<Uuid>, #[serde(default)] import_id: Option<Uuid>, #[serde(default)] status: Option<String>, #[serde(default)] level: Option<String>, #[serde(default)] q: Option<String>, #[serde(default)] limit: Option<i64>, #[serde(default)] offset: Option<i64> }
pub async fn list_h(ctx: Ctx, Query(q): Query<ListQ>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; reads(&tx)?; let status = q.status.as_deref().unwrap_or("open"); if !matches!(status, "open" | "matched" | "ignored" | "all") { return field("status", "Use open, matched, ignored or all"); }
    if q.level.as_deref().is_some_and(|l| !matches!(l, "certain" | "likely" | "possible" | "rule" | "none")) { return field("level", "Use certain, likely, possible, rule or none"); }
    let (limit, offset) = (q.limit.unwrap_or(100).clamp(1, 500), q.offset.unwrap_or(0).max(0));
    // Every open line is looked at, whatever page is asked for: two lines can claim one invoice, and the number of certain ones is for all.
    let open: Vec<Line> = sqlx::query_as(&format!("{LINE} and l.status = 'open' and ($1::uuid is null or l.account_id = $1) order by l.booked_on desc, l.created_at, l.id limit {OPEN}")).bind(q.account_id).fetch_all(&mut *tx.c).await?;
    let s = shelf(&mut tx, open.iter().map(|l| l.booked_on).min()).await?; let k = known(&mut tx).await?; let hints = guess_all(&open, &s, &k);
    let count = |l: &str| hints.values().filter(|h| h["level"] == l).count(); let counts: Value = sqlx::query_scalar("select jsonb_build_object('open', count(*) filter (where status = 'open'), 'matched', count(*) filter (where status = 'matched'), 'ignored', count(*) filter (where status = 'ignored')) from bank_lines where deleted_at is null and ($1::uuid is null or account_id = $1)").bind(q.account_id).fetch_one(&mut *tx.c).await?;
    let of_level: Option<Vec<Uuid>> = q.level.as_deref().map(|l| open.iter().map(|o| o.id).filter(|i| if l == "none" { hints.get(i).is_none_or(|h| h["level"] == "possible") } else { hints.get(i).is_some_and(|h| h["level"] == l) }).collect());
    let like = q.q.as_deref().map(str::trim).filter(|x| !x.is_empty()).map(|x| format!("%{}%", x.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")));
    let cond = "l.deleted_at is null and ($1::uuid is null or l.account_id = $1) and ($2 = 'all' or l.status = $2) and ($3::uuid is null or l.import_id = $3) and ($4::text is null or l.name || ' ' || l.text || ' ' || l.reference || ' ' || abs(l.amount)::text ilike $4) and ($5::uuid[] is null or l.id = any($5))";
    let total: i64 = sqlx::query_scalar(&format!("select count(*) from bank_lines l where {cond}")).bind(q.account_id).bind(status).bind(q.import_id).bind(&like).bind(&of_level).fetch_one(&mut *tx.c).await?;
    let mut rows: Vec<Value> = sqlx::query_scalar(&format!("select jsonb_build_object('id', l.id, 'account_id', l.account_id, 'account', a.name, 'booked_on', l.booked_on, 'value_on', l.value_on, 'amount', l.amount, 'currency', l.currency, 'left', l.amount - l.settled, 'name', l.name, 'text', l.text, 'reference', l.reference, 'other_account', l.other_hint, 'status', l.status, 'reason', l.reason, 'done_by', u.name, 'done_at', l.done_at,
        'booked', coalesce((select jsonb_agg(jsonb_build_object('kind', m.kind, 'amount', m.amount, 'made', m.made, 'payment_id', m.payment_id, 'expense_id', m.expense_id, 'document_id', d.id, 'label', coalesce(d.number, d.title, e.name), 'party', coalesce(c.name, w.name)) order by m.created_at, m.id) from bank_matches m left join payments p on p.id = m.payment_id left join documents d on d.id = p.document_id left join companies c on c.id = d.company_id left join expenses e on e.id = m.expense_id left join users w on w.id = e.user_id where m.line_id = l.id and m.deleted_at is null), '[]'))
        from bank_lines l join bank_accounts a on a.id = l.account_id left join users u on u.id = l.done_by where {cond} order by l.booked_on desc, l.created_at, l.id limit {limit} offset {offset}")).bind(q.account_id).bind(status).bind(q.import_id).bind(&like).bind(&of_level).fetch_all(&mut *tx.c).await?;
    let agent = tx.who.agent.is_some(); for r in &mut rows { let i: Option<Uuid> = id(&r["id"]); r["suggestion"] = i.and_then(|i| hints.get(&i)).cloned().unwrap_or(Value::Null); if agent { r["other_account"] = Value::Null; } }
    Ok(Json(json!({"data": rows, "total": total, "counts": counts, "certain": count("certain"), "likely": count("likely"), "can_edit": writes(&tx).is_ok()})))
}
fn guess_all(open: &[Line], s: &Shelf, k: &Known) -> BTreeMap<Uuid, Value> {
    let b = Book::new(&s.open); let ideas: Vec<(&Line, Idea)> = open.iter().map(|l| (l, idea(&b, k, l))).collect();
    let mut used: HashMap<Uuid, usize> = HashMap::new(); for g in ideas.iter().filter_map(|i| i.1.guess.as_ref()).filter(|g| g.level > Level::Possible) { for p in &g.parts { *used.entry(s.open[p.at].id).or_default() += 1; } }
    ideas.iter().map(|(l, i)| (l.id, said(l, i, s, i.guess.as_ref().is_some_and(|g| g.parts.iter().any(|p| used.get(&s.open[p.at].id).is_some_and(|n| *n > 1)))))).filter(|x| !x.1.is_null()).collect()
}
#[derive(Deserialize)] pub struct FindQ { #[serde(default)] q: Option<String> }
/// What a line could be for, best fit first, for choosing by hand.
pub async fn candidates_h(ctx: Ctx, Path(line): Path<Uuid>, Query(q): Query<FindQ>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; reads(&tx)?; let l: Line = sqlx::query_as(&format!("{LINE} and l.id = $1")).bind(line).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("line"))?;
    let s = shelf(&mut tx, Some(l.booked_on)).await?; let want = squash(q.q.as_deref().unwrap_or_default()); let income = l.amount > Decimal::ZERO; let left = (l.amount - l.settled).abs(); let hay = squash(&format!("{} {}", l.name, l.text));
    let mut v: Vec<(i32, usize)> = (0..s.open.len()).filter(|i| s.open[*i].income == income).filter(|i| { let o = &s.open[*i]; want.is_empty() || squash(&format!("{} {} {} {}", o.label, o.party_name, o.numbers.join(" "), o.left)).contains(&want) }).map(|i| { let o = &s.open[i]; let words = keystead_core::dedupe::name_words(&o.party_name).concat().to_uppercase(); (-(i32::from(o.left == left && o.currency == l.currency) * 4 + i32::from(words.len() > 3 && hay.contains(&words)) * 3 + i32::from(!o.entered)), i) }).collect(); v.sort();
    Ok(Json(json!({"data": v.iter().take(50).map(|(_, i)| part(&s, *i, None)).collect::<Vec<_>>(), "total": v.len()})))
}

// ── booking ──
#[derive(Debug, Clone, Default, Deserialize)] #[serde(deny_unknown_fields)] pub struct Part { #[serde(default)] document_id: Option<Uuid>, #[serde(default)] payment_id: Option<Uuid>, #[serde(default)] expense_id: Option<Uuid>, /** In the currency of the account; all of it when left out. */ #[serde(default)] amount: Option<Decimal>, /** In the currency of the document, when that is another. */ #[serde(default)] own_amount: Option<Decimal> }
#[derive(Debug, Clone, Deserialize)] #[serde(deny_unknown_fields)] pub struct Difference { #[serde(default)] name: Option<String>, #[serde(default)] category: Option<String> }
#[derive(Debug, Clone, Default, Deserialize)] #[serde(deny_unknown_fields)] pub struct Confirm { #[serde(default)] parts: Vec<Part>, /** The proposal somebody saw. Refused when it is another by now. */ #[serde(default)] key: Option<String>, /** What the bank kept, or the client took off, as an expense. */ #[serde(default)] difference: Option<Difference> }

async fn hold(tx: &mut Tx, line: Uuid) -> Result<Line> {
    let l: Line = sqlx::query_as(&format!("{LINE} and l.id = $1 for update")).bind(line).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("line"))?;
    if l.status != "open" { return Err(Error::Conflict(if l.status == "matched" { "This line is booked already" } else { "This line was set aside. Open it again first." }.into())); } Ok(l)
}
/// The parts of the proposal, as somebody would have chosen them.
async fn proposed(tx: &mut Tx, l: &Line, want: Option<&str>) -> Result<Vec<Part>> {
    let s = shelf(tx, Some(l.booked_on)).await?; let k = known(tx).await?; let Some(g) = idea(&Book::new(&s.open), &k, l).guess else { return Err(Error::Conflict("There is no proposal for this line any more. Choose what it pays for.".into())) };
    if want.is_some_and(|w| w != key(l.id, &g, &s)) { return Err(Error::Conflict("The proposal for this line has changed. Look at it again.".into())); }
    Ok(g.parts.iter().map(|p| { let mut o = Part { amount: Some(p.amount), own_amount: Some(p.own), ..Default::default() }; match s.what[p.at] { What::Document(d) => o.document_id = Some(d), What::Payment(d) => o.payment_id = Some(d), What::Expense(d) => o.expense_id = Some(d) } o }).collect())
}
async fn tie(tx: &mut Tx, line: Uuid, payment: Option<Uuid>, expense: Option<Uuid>, amount: Decimal, made: bool, was: Option<&str>) -> Result<()> {
    let taken: bool = sqlx::query_scalar("select exists (select 1 from bank_matches where deleted_at is null and (payment_id = $1 or expense_id = $2))").bind(payment).bind(expense).fetch_one(&mut *tx.c).await?; if taken { return Err(Error::Conflict("This was matched with another line already".into())); }
    sqlx::query("insert into bank_matches (line_id, kind, payment_id, expense_id, amount, made, was) values ($1, $2, $3, $4, $5, $6, $7)").bind(line).bind(if payment.is_some() { "payment" } else { "expense" }).bind(payment).bind(expense).bind(amount).bind(made).bind(was).execute(&mut *tx.c).await?; Ok(())
}
async fn book(tx: &mut Tx, l: &Line, parts: &[Part], difference: Option<&Difference>) -> Result<()> {
    if parts.is_empty() { return field("parts", "Say what this line pays for"); }
    if parts.len() > 100 { return field("parts", "Up to 100 at a time"); }
    let left = l.amount - l.settled; let income = left > Decimal::ZERO; let mut sum = Decimal::ZERO; let on = json!(l.booked_on);
    let says: String = { let t = if l.text.is_empty() { &l.name } else { &l.text }; t.chars().take(140).collect() };
    for p in parts {
        let given = p.amount.map(money::round2); if given.is_some_and(|a| a <= Decimal::ZERO) { return field("amount", "Enter an amount above zero"); }
        match (p.document_id, p.payment_id, p.expense_id) {
            (Some(doc), None, None) => {
                let d = documents::load(tx, doc).await?; let comes = d.kind != "credit_note" && d.kind != "bill"; let sign = if comes { Decimal::ONE } else { Decimal::NEGATIVE_ONE };
                // An invoice may be paid less what a credit note still owes them, but a line of money out never pays an invoice alone.
                if parts.len() == 1 && comes != income { return field("document_id", if income { "Money that came in can’t pay a bill or refund a credit note" } else { "Money that went out can’t pay an invoice" }); }
                let same = d.currency == l.currency; let rest = d.balance; let amount = match given { Some(a) => a, None if same => rest.min(if parts.len() == 1 && difference.is_none() { left.abs() } else { rest }), None => return field("amount", format!("{} is in {}. Say how much of the line pays it.", d.name(), d.currency)) };
                let own = match p.own_amount { Some(o) => money::round2(o), None if same => amount, None => return field("own_amount", format!("Say how much of {} this pays, in {}", d.name(), d.currency)) }; if same && own != amount { return field("own_amount", "Both are in the same currency, so they are the same amount"); }
                if own > rest { return field("amount", format!("Only {rest} {} is outstanding on {}", d.currency, d.name())); }
                let row = crud::insert(tx, crud::resource("payments")?, json!({"document_id": doc, "date": on, "amount": own.to_string(), "method": "bank", "reference": says})).await?; let Some(pay) = id(&row["id"]) else { return Err(Error::Internal(anyhow::anyhow!("payment without id"))) };
                sum += amount * sign; tie(tx, l.id, Some(pay), None, amount * sign, true, None).await?; super::runs::settled(tx, Some(doc), None, l.booked_on, Some(pay)).await?;
            }
            (None, Some(pay), None) => {
                let r: Option<(Decimal, String, String)> = sqlx::query_as("select p.amount, d.currency, d.kind from payments p join documents d on d.id = p.document_id where p.id = $1 and p.deleted_at is null and p.credit_note_id is null for update of p").bind(pay).fetch_optional(&mut *tx.c).await?; let Some((a, cur, kind)) = r else { return Err(not_found("payment")) };
                let sign = if (kind != "credit_note" && kind != "bill") == (a > Decimal::ZERO) { Decimal::ONE } else { Decimal::NEGATIVE_ONE }; let amount = match given { Some(g) if cur == l.currency && g != a.abs() => return field("amount", format!("This payment was entered as {}", a.abs())), Some(g) => g, None if cur == l.currency => a.abs(), None => left.abs() };
                sum += amount * sign; tie(tx, l.id, Some(pay), None, amount * sign, false, None).await?;
            }
            (None, None, Some(exp)) => {
                let r: Option<(Decimal, Option<String>, String, String)> = sqlx::query_as("select amount, currency, status, paid_by from expenses where id = $1 and deleted_at is null for update").bind(exp).fetch_optional(&mut *tx.c).await?; let Some((a, cur, status, _)) = r else { return Err(not_found("expense")) };
                if !matches!(status.as_str(), "approved" | "reimbursed") { return Err(Error::Conflict("This expense isn’t approved yet".into())); } let base = org(tx).await?.base; let same = cur.unwrap_or(base) == l.currency;
                let amount = match given { Some(g) if same && g != a => return field("amount", format!("An expense is paid back in full: {a}")), Some(g) => g, None if same => a, None => left.abs() };
                sum -= amount; tie(tx, l.id, None, Some(exp), -amount, false, Some(&status)).await?; if status == "approved" { system_update(tx, "expenses", exp, json!({"status": "reimbursed"})).await?; } super::runs::settled(tx, None, Some(exp), l.booked_on, None).await?;
            }
            _ => return field("parts", "Each part names one document, one payment or one expense"),
        }
    }
    // What the parts come to and what the bank moved can differ by a fee. That is only booked when somebody says so.
    let missing = sum - left; let mut settled = sum;
    if let Some(d) = difference {
        if missing <= Decimal::ZERO { return field("difference", "There is nothing missing on this line. What is left over stays open."); }
        let name = d.name.as_deref().map(str::trim).filter(|n| !n.is_empty()).unwrap_or("Bank fee"); let category = d.category.as_deref().map(str::trim).filter(|n| !n.is_empty()).unwrap_or("Bank fees");
        let e = spend(tx, l, json!({"name": name, "amount": missing.to_string(), "category": category})).await?; tie(tx, l.id, None, Some(e), -missing, true, None).await?; settled = left;
    } else if income && missing > Decimal::ZERO { return field("difference", format!("These come to {sum} {} and the line has {left}. Pay less of one, or say what the difference is.", l.currency)); }
    else if !income && missing < Decimal::ZERO { return field("amount", format!("These come to {} {} and only {} went out", -sum, l.currency, -left)); }
    if settled.is_zero() || (settled > Decimal::ZERO) != income { return field("parts", "These add up to the other direction than the line"); }
    let all = settled == left;
    sqlx::query("update bank_lines set settled = settled + $2, status = case when $3 then 'matched' else 'open' end, done_by = cur_user(), done_at = now() where id = $1").bind(l.id).bind(settled).bind(all).execute(&mut *tx.c).await?;
    say(tx, l, "updated", json!({"changes": {"status": {"from": "open", "to": if all { "matched" } else { "open" }}}})).await
}
async fn say(tx: &mut Tx, l: &Line, verb: &'static str, data: Value) -> Result<()> { let t = if l.name.is_empty() { &l.text } else { &l.name }; let t: String = t.chars().take(120).collect(); events::emit(tx, Ev { verb, object_type: "bank_line", object_id: l.id, board_id: None, title: Some(&t), data }).await?; Ok(()) }
/// An expense the organisation's own account already paid. Those who may decide on expenses settle it at once; for others it waits for approval.
async fn spend(tx: &mut Tx, l: &Line, mut b: Value) -> Result<Uuid> {
    tx.who.need(Module::Time, Access::Write)?; b["date"] = json!(l.booked_on); b["currency"] = l.currency.clone().into(); b["paid_by"] = "company".into(); if let Some(o) = b.as_object_mut() { o.retain(|_, v| !v.is_null()); }
    let r = crud::resource("expenses")?; let e = crud::insert(tx, r, b).await?; let Some(e) = id(&e["id"]) else { return Err(Error::Internal(anyhow::anyhow!("expense without id"))) };
    if tx.who.manages() && tx.who.agent.is_none() { crud::update(tx, r, e, json!({"status": "approved"})).await?; } else { crud::update(tx, r, e, json!({"status": "submitted"})).await?; } Ok(e)
}
async fn answer(tx: &mut Tx, line: Uuid) -> Result<Value> { Ok(sqlx::query_scalar("select jsonb_build_object('id', l.id, 'status', l.status, 'amount', l.amount, 'left', l.amount - l.settled, 'reason', l.reason, 'booked', coalesce((select jsonb_agg(jsonb_build_object('kind', m.kind, 'amount', m.amount, 'made', m.made, 'payment_id', m.payment_id, 'expense_id', m.expense_id) order by m.created_at, m.id) from bank_matches m where m.line_id = l.id and m.deleted_at is null), '[]')) from bank_lines l where l.id = $1").bind(line).fetch_one(&mut *tx.c).await?) }

pub async fn confirm_h(ctx: Ctx, Path(line): Path<Uuid>, crate::business::actions::Maybe(b): crate::business::actions::Maybe<Confirm>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; writes(&tx)?; let l = hold(&mut tx, line).await?;
    let parts = if b.parts.is_empty() { proposed(&mut tx, &l, b.key.as_deref()).await? } else { b.parts };
    book(&mut tx, &l, &parts, b.difference.as_ref()).await?; let v = answer(&mut tx, line).await?; tx.commit().await?; Ok(Json(v))
}
#[derive(Deserialize)] #[serde(deny_unknown_fields)] pub struct Seen { id: Uuid, key: String }
#[derive(Deserialize)] #[serde(deny_unknown_fields)] pub struct Many { lines: Vec<Seen> }
/// Books proposals as they were shown. One that is no longer the same is left alone and named.
pub async fn confirm_many_h(ctx: Ctx, Json(b): Json<Many>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; writes(&tx)?; if b.lines.len() > 500 { return field("lines", "Up to 500 lines at a time"); } let (mut done, mut not) = (0, vec![]);
    for x in b.lines {
        sqlx::query("savepoint one").execute(&mut *tx.c).await?;
        let r: Result<()> = async { let l = hold(&mut tx, x.id).await?; let p = proposed(&mut tx, &l, Some(&x.key)).await?; book(&mut tx, &l, &p, None).await }.await;
        match r { Ok(()) => { sqlx::query("release savepoint one").execute(&mut *tx.c).await?; done += 1; } Err(e @ (Error::Db(_) | Error::Internal(_) | Error::Agent { .. } | Error::Ask(_) | Error::Forbidden(_))) => return Err(e), Err(e) => { sqlx::query("rollback to savepoint one").execute(&mut *tx.c).await?; not.push(json!({"id": x.id, "why": e.parts().2})); } }
    }
    tx.commit().await?; Ok(Json(json!({"confirmed": done, "left_alone": not})))
}
#[derive(Deserialize)] #[serde(deny_unknown_fields)] pub struct Spend { name: String, #[serde(default)] category: Option<String>, #[serde(default)] supplier_id: Option<Uuid>, #[serde(default)] project_id: Option<Uuid>, #[serde(default)] billable: Option<bool>, #[serde(default)] tax_amount: Option<Decimal>, #[serde(default)] ledger_account_id: Option<Uuid>, #[serde(default)] note: Option<String>, #[serde(default)] amount: Option<Decimal> }
pub async fn expense_h(ctx: Ctx, Path(line): Path<Uuid>, Json(b): Json<Spend>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; writes(&tx)?; let l = hold(&mut tx, line).await?; let left = l.amount - l.settled; if left > Decimal::ZERO { return Err(Error::Conflict("Only money that went out can become an expense".into())); }
    let amount = b.amount.map(money::round2).unwrap_or(-left); if amount <= Decimal::ZERO || amount > -left { return field("amount", format!("The line has {} left", -left)); }
    if b.tax_amount.is_some_and(|t| t < Decimal::ZERO || t > amount) { return field("tax_amount", "The tax is part of the amount"); }
    let e = spend(&mut tx, &l, json!({"name": b.name, "category": b.category, "supplier_id": b.supplier_id, "project_id": b.project_id, "billable": b.billable, "tax_amount": b.tax_amount.map(|t| t.to_string()), "ledger_account_id": b.ledger_account_id, "note": b.note, "amount": amount.to_string()})).await?;
    tie(&mut tx, l.id, None, Some(e), -amount, true, None).await?;
    sqlx::query("update bank_lines set settled = settled - $2, status = case when settled - $2 = amount then 'matched' else 'open' end, done_by = cur_user(), done_at = now() where id = $1").bind(l.id).bind(amount).execute(&mut *tx.c).await?;
    say(&mut tx, &l, "updated", json!({"changes": {"status": {"from": "open", "to": "matched"}}})).await?; let mut v = answer(&mut tx, line).await?; v["expense_id"] = json!(e); tx.commit().await?; Ok(Json(v))
}
#[derive(Deserialize)] #[serde(deny_unknown_fields)] pub struct Why { reason: String }
pub async fn ignore_h(ctx: Ctx, Path(line): Path<Uuid>, Json(b): Json<Why>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; writes(&tx)?; let l = hold(&mut tx, line).await?; let why = b.reason.trim(); if why.is_empty() || why.chars().count() > 300 { return field("reason", "Say in a few words why this line needs no booking"); }
    sqlx::query("update bank_lines set status = 'ignored', reason = $2, done_by = cur_user(), done_at = now() where id = $1").bind(line).bind(why).execute(&mut *tx.c).await?; say(&mut tx, &l, "updated", json!({"changes": {"status": {"from": "open", "to": "ignored"}, "reason": {"from": null, "to": why}}})).await?;
    let v = answer(&mut tx, line).await?; tx.commit().await?; Ok(Json(v))
}
/// Takes back everything that was done with a line. What confirming made goes; what was there before stays as it was.
pub async fn undo_h(ctx: Ctx, Path(line): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; writes(&tx)?; let l: Line = sqlx::query_as(&format!("{LINE} and l.id = $1 for update")).bind(line).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("line"))?;
    if l.status == "open" && l.settled.is_zero() { return Err(Error::Conflict("Nothing was done with this line yet".into())); }
    type Done = (Uuid, Option<Uuid>, Option<Uuid>, bool, Option<String>);
    let done: Vec<Done> = sqlx::query_as("select id, payment_id, expense_id, made, was from bank_matches where line_id = $1 and deleted_at is null order by created_at desc, id").bind(line).fetch_all(&mut *tx.c).await?;
    for (m, pay, exp, made, was) in done {
        sqlx::query("update bank_matches set deleted_at = now() where id = $1").bind(m).execute(&mut *tx.c).await?;
        if let Some(p) = pay && made { super::runs::unsettled(&mut tx, Some(p), None).await?; payments::take_back(&mut tx, p).await?; }
        if let Some(e) = exp {
            let row: Option<Value> = sqlx::query_scalar("select to_jsonb(e) - 'org_id' from expenses e where id = $1 and deleted_at is null for update").bind(e).fetch_optional(&mut *tx.c).await?; let Some(row) = row else { continue };
            if made { expenses::unbilled(&row)?; sqlx::query("update expenses set deleted_at = now() where id = $1").bind(e).execute(&mut *tx.c).await?; events::emit(&mut tx, Ev { verb: "deleted", object_type: "expense", object_id: e, board_id: None, title: row["name"].as_str(), data: json!({}) }).await?; }
            else if was.as_deref() == Some("approved") { super::runs::unsettled(&mut tx, None, Some(e)).await?; system_update(&mut tx, "expenses", e, json!({"status": "approved"})).await?; }
        }
    }
    sqlx::query("update bank_lines set status = 'open', settled = 0, reason = null, done_by = null, done_at = null where id = $1").bind(line).execute(&mut *tx.c).await?; say(&mut tx, &l, "updated", json!({"changes": {"status": {"from": l.status, "to": "open"}}})).await?;
    let v = answer(&mut tx, line).await?; tx.commit().await?; Ok(Json(v))
}
/// A payment somebody deletes by hand frees the line it came from, so the two never tell different stories.
pub async fn let_go(tx: &mut Tx, payment: Option<Uuid>, expense: Option<Uuid>) -> Result<()> {
    // Whoever may delete the payment may not see the bank's side of it.
    let a = aside(tx).await?; super::runs::unsettled(tx, payment, expense).await?;
    let m: Option<(Uuid, Uuid, Decimal)> = sqlx::query_as("update bank_matches set deleted_at = now() where deleted_at is null and (payment_id = $1 or expense_id = $2) returning id, line_id, amount").bind(payment).bind(expense).fetch_optional(&mut *tx.c).await?;
    if let Some((_, line, amount)) = m { sqlx::query("update bank_lines set settled = settled - $2, status = 'open' where id = $1").bind(line).bind(amount).execute(&mut *tx.c).await?; } back(tx, a).await
}
