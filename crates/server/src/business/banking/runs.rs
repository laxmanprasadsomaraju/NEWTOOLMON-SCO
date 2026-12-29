//! Paying suppliers and staff: choose what is due, let a second person look at it, take a file to the bank.
//!
//! We never send anything to a bank. A run is a list and a file; it is paid when the statement shows it or somebody says so.
use super::{alone, reads, writes};
use crate::{boards::export::{quote, safe}, business::{documents, util::*}, ctx::{Ctx, Tx}, crud, error::{Error, Result, field, not_found}, events::{self, Ev}, sealed, security};
use axum::{Json, extract::{Path, Query}, http::{StatusCode, header}, response::{IntoResponse, Response}};
use chrono::{Datelike, Days, NaiveDate, Utc};
use keystead_core::{bank::sepa::{self, Order, Party, Transfer, Version}, money};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

fn person(tx: &Tx, what: &str) -> Result<()> { if tx.who.agent.is_some() { Err(Error::Forbidden(format!("Only a person can {what}"))) } else { Ok(()) } }

/// Bills and approved expenses nobody has put into a run yet. `known` is where the account number stands against the last payment.
const DUE: &str = "select 'bill' as kind, d.id, coalesce(d.reference, d.number, d.title, 'Bill') as label, d.number, d.balance as amount, d.currency, d.due_date as due, 'companies' as party_kind, d.company_id as party_id, c.name as party, b.holder, b.secret, b.hint, b.hash, b.bic, b.changed_at,
      (select i.hash from payment_run_items i join documents x on x.id = i.document_id where x.company_id = d.company_id and i.paid_on is not null and i.deleted_at is null order by i.paid_on desc, i.created_at desc limit 1) as last_hash,
      exists (select 1 from payments p join documents x on x.id = p.document_id where x.company_id = d.company_id and x.kind = 'bill' and p.deleted_at is null) as paid_before,
      exists (select 1 from bank_detail_changes h where h.company_id = d.company_id and h.before_hint is not null and h.created_at::date >= coalesce((select max(p.date) from payments p join documents x on x.id = p.document_id where x.company_id = d.company_id and x.kind = 'bill' and p.deleted_at is null), '-infinity')) as moved
    from documents d left join companies c on c.id = d.company_id left join bank_details b on b.company_id = d.company_id and b.deleted_at is null
    where d.deleted_at is null and d.kind = 'bill' and d.status in ('approved','received','partially_paid','overdue') and d.balance > 0
  union all select 'expense', e.id, e.name, null, e.amount, coalesce(e.currency, (select base_currency from orgs where id = e.org_id)), e.date, 'people', e.user_id, u.name, b.holder, b.secret, b.hint, b.hash, b.bic, b.changed_at,
      (select i.hash from payment_run_items i join expenses x on x.id = i.expense_id where x.user_id = e.user_id and i.paid_on is not null and i.deleted_at is null order by i.paid_on desc, i.created_at desc limit 1),
      exists (select 1 from expenses x where x.user_id = e.user_id and x.status = 'reimbursed' and x.paid_by = 'person' and x.deleted_at is null),
      exists (select 1 from bank_detail_changes h where h.user_id = e.user_id and h.before_hint is not null and h.created_at::date >= coalesce((select max(i.paid_on) from payment_run_items i join expenses x on x.id = i.expense_id where x.user_id = e.user_id and i.deleted_at is null), '-infinity'))
    from expenses e left join users u on u.id = e.user_id left join bank_details b on b.user_id = e.user_id and b.deleted_at is null
    where e.deleted_at is null and e.status = 'approved' and e.paid_by = 'person' and e.amount > 0";
/// Runs that still hold what is in them.
const HELD: &str = "exists (select 1 from payment_run_items i join payment_runs r on r.id = i.run_id where (i.document_id = t.id or i.expense_id = t.id) and i.paid_on is null and i.deleted_at is null and r.deleted_at is null and r.status in ('draft','waiting','approved') and r.id is distinct from $1)";
#[derive(Debug, Clone, sqlx::FromRow)] struct Due { kind: String, id: Uuid, label: String, number: Option<String>, amount: Decimal, currency: String, due: Option<NaiveDate>, party_kind: String, party_id: Option<Uuid>, party: Option<String>, holder: Option<String>, secret: Option<String>, hint: Option<String>, hash: Option<String>, bic: Option<String>, changed_at: Option<chrono::DateTime<Utc>>, last_hash: Option<String>, paid_before: bool, moved: bool, #[sqlx(default)] held: bool }
impl Due {
    /// The account number is another than the one last paid to, or was never paid to.
    fn warning(&self) -> Option<&'static str> { let h = self.hash.as_ref()?; match &self.last_hash { Some(l) if l == h => None, Some(_) => Some("changed"), None if self.moved && self.paid_before => Some("changed"), None => Some("first") } }
}
fn meaning(w: &str) -> &'static str { if w == "changed" { "The account number changed since the last payment. Call them on a number you already had before you pay." } else { "First payment to this account from here. Compare the number with the invoice." } }

#[derive(Deserialize)] pub struct DueQ { #[serde(default)] until: Option<NaiveDate> }
pub async fn due_h(ctx: Ctx, Query(q): Query<DueQ>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; reads(&tx)?; let today = org(&mut tx).await?.today;
    let rows: Vec<Due> = sqlx::query_as(&format!("select t.*, false as held from ({DUE}) t where not {HELD} and ($2::date is null or t.kind = 'expense' or t.due is null or t.due <= $2) order by t.due nulls last, t.party, t.id limit 2000")).bind(None::<Uuid>).bind(q.until).fetch_all(&mut *tx.c).await?;
    let hide = tx.who.agent.is_some(); let data: Vec<Value> = rows.iter().map(|d| { let w = d.warning();
        json!({"kind": d.kind, "id": d.id, "label": d.label, "number": d.number, "amount": d.amount, "currency": d.currency, "due_date": d.due, "late": d.kind == "bill" && d.due.is_some_and(|x| x < today), "party_kind": d.party_kind, "party_id": d.party_id, "party": d.party, "account": if hide { None } else { d.hint.clone() }, "has_account": d.secret.is_some(), "warning": w, "warning_text": w.map(meaning), "changed_at": d.changed_at,
            "why_not": if d.party_id.is_none() { Some("It has no supplier") } else if d.secret.is_none() { Some("No bank details yet") } else { None }}) }).collect();
    Ok(Json(json!({"today": today, "data": data, "second_approver": !alone(&mut tx).await?, "can_edit": writes(&tx).is_ok()})))
}

// ── one run ──
#[derive(Debug, Clone, sqlx::FromRow)] struct Run { id: Uuid, number: String, account_id: Uuid, pay_on: NaiveDate, currency: String, total: Decimal, status: String, asked_by: Option<Uuid>, created_by: Option<Uuid>, changed_by: Option<Uuid>, approved_at: Option<chrono::DateTime<Utc>> }
async fn hold(tx: &mut Tx, run: Uuid) -> Result<Run> { sqlx::query_as("select id, number, account_id, pay_on, currency, total, status, asked_by, created_by, changed_by, approved_at from payment_runs where id = $1 and deleted_at is null for update").bind(run).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("payment run")) }
fn at(r: &Run, ok: &[&str], what: &str) -> Result<()> { if ok.contains(&r.status.as_str()) { Ok(()) } else { Err(Error::Conflict(format!("{} is {} and can’t be {what}", r.number, match r.status.as_str() { "waiting" => "waiting for approval", s => s }))) } }
async fn emit(tx: &mut Tx, r: &Run, verb: &'static str, data: Value) -> Result<()> { events::emit(tx, Ev { verb, object_type: "payment_run", object_id: r.id, board_id: None, title: Some(&r.number), data }).await?; Ok(()) }
async fn turn(tx: &mut Tx, r: &Run, to: &str) -> Result<()> { sqlx::query("update payment_runs set status = $2 where id = $1").bind(r.id).bind(to).execute(&mut *tx.c).await?; emit(tx, r, "updated", json!({"changes": {"status": {"from": r.status, "to": to}}})).await }

#[derive(Default, Deserialize)] #[serde(default, deny_unknown_fields)] pub struct ListQ { /** Only what the caller is to approve. */ for_me: bool }
pub async fn list_h(ctx: Ctx, Query(q): Query<ListQ>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; reads(&tx)?;
    // The same people who get past `approve_h`.
    if q.for_me && (tx.who.agent.is_some() || !tx.who.manages() || writes(&tx).is_err()) { return Ok(Json(json!({"data": []}))); }
    let alone = alone(&mut tx).await?;
    let rows: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', r.id, 'number', r.number, 'status', r.status, 'pay_on', r.pay_on, 'total', r.total, 'currency', r.currency, 'account', a.name, 'items', (select count(*) from payment_run_items i where i.run_id = r.id), 'paid', (select count(*) from payment_run_items i where i.run_id = r.id and i.paid_on is not null), 'warnings', (select count(*) from payment_run_items i where i.run_id = r.id and i.warning is not null), 'by', u.name, 'approved_by', p.name, 'exported_at', r.exported_at, 'created_at', r.created_at, 'note', r.note, 'asked_by', r.asked_by, 'asked_at', r.asked_at)
        from payment_runs r join bank_accounts a on a.id = r.account_id left join users u on u.id = r.created_by left join users p on p.id = r.approved_by where r.deleted_at is null and (not $1 or r.status = 'waiting' and ($2 or not coalesce(cur_user() in (r.created_by, r.changed_by, r.asked_by), false))) order by r.created_at desc limit 500").bind(q.for_me).bind(alone).fetch_all(&mut *tx.c).await?; Ok(Json(json!({"data": rows})))
}
async fn full(tx: &mut Tx, run: Uuid) -> Result<Value> {
    let v: Option<Value> = sqlx::query_scalar("select jsonb_build_object('id', r.id, 'number', r.number, 'status', r.status, 'pay_on', r.pay_on, 'total', r.total, 'currency', r.currency, 'account_id', r.account_id, 'account', a.name, 'note', r.note, 'by', u.name, 'created_by', r.created_by, 'asked_by', r.asked_by, 'changed_by', r.changed_by, 'asked_at', r.asked_at, 'approved_by', p.name, 'approved_at', r.approved_at, 'exported_at', r.exported_at, 'exported_by', x.name, 'sent_back', r.sent_back, 'created_at', r.created_at,
        'items', coalesce((select jsonb_agg(jsonb_build_object('id', i.id, 'kind', case when i.document_id is null then 'expense' else 'bill' end, 'document_id', i.document_id, 'expense_id', i.expense_id, 'payee', i.payee, 'account', i.hint, 'amount', i.amount, 'code', i.code, 'text', i.text, 'warning', i.warning, 'paid_on', i.paid_on, 'due_date', d.due_date, 'party_kind', case when i.document_id is null then 'people' else 'companies' end, 'party_id', coalesce(d.company_id, e.user_id)) order by i.position) from payment_run_items i left join documents d on d.id = i.document_id left join expenses e on e.id = i.expense_id where i.run_id = r.id and i.deleted_at is null), '[]'))
        from payment_runs r join bank_accounts a on a.id = r.account_id left join users u on u.id = r.created_by left join users p on p.id = r.approved_by left join users x on x.id = r.exported_by where r.id = $1 and r.deleted_at is null").bind(run).fetch_optional(&mut *tx.c).await?;
    let mut v = v.ok_or_else(|| not_found("payment run"))?; let agent = tx.who.agent.is_some(); let second = !alone(tx).await?;
    if let Some(i) = v["items"].as_array_mut() { for x in i { x["warning_text"] = json!(x["warning"].as_str().map(meaning)); if agent { x["account"] = Value::Null; } } }
    let me = json!(tx.who.user); let mine = ["created_by", "changed_by", "asked_by"].iter().any(|k| v[*k] == me); let why = if agent { Some("Only a person can approve payments") } else if !tx.who.manages() || writes(tx).is_err() { Some("Payments are approved by a manager who may change finance") } else if second && mine { Some("Somebody else has to approve this, because you prepared it") } else { None };
    let open = matches!(v["status"].as_str(), Some("draft" | "waiting")); v["second_approver"] = second.into(); v["can_approve"] = (open && why.is_none()).into(); v["why_not"] = json!(why.filter(|_| open)); v["can_edit"] = writes(tx).is_ok().into(); v["said"] = "Nothing has been sent to a bank. Upload the file there and approve it with your bank.".into(); Ok(v)
}
pub async fn get_h(ctx: Ctx, Path(run): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; reads(&tx)?; Ok(Json(full(&mut tx, run).await?)) }

#[derive(Deserialize)] #[serde(deny_unknown_fields)] pub struct Pick { #[serde(default)] bill_id: Option<Uuid>, #[serde(default)] expense_id: Option<Uuid>, /** Less than is open, for a part payment of a bill. */ #[serde(default)] amount: Option<Decimal> }
#[derive(Deserialize)] #[serde(deny_unknown_fields)] pub struct Make { /** The default one when left out. */ #[serde(default)] account_id: Option<Uuid>, #[serde(default)] pay_on: Option<NaiveDate>, items: Vec<Pick>, #[serde(default)] note: Option<String>, /** Ask for approval at once. */ #[serde(default)] submit: bool }
pub async fn create_h(ctx: Ctx, Json(b): Json<Make>) -> Result<(StatusCode, Json<Value>)> {
    let mut tx = ctx.tx().await?; writes(&tx)?; let today = org(&mut tx).await?.today; let number = next_number(&mut tx, "payment_runs", None, "PAY", today.year()).await?;
    let id: Uuid = Uuid::new_v4(); fill(&mut tx, id, &number, &b, true).await?; let r = hold(&mut tx, id).await?; emit(&mut tx, &r, "created", json!({"total": r.total, "currency": r.currency})).await?;
    if b.submit { ask(&mut tx, &r).await?; } let v = full(&mut tx, id).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(v)))
}
/// Replaces what is in a run that nobody has approved. Whoever was asked looks at the new list.
pub async fn replace_h(ctx: Ctx, Path(run): Path<Uuid>, Json(b): Json<Make>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; writes(&tx)?; let r = hold(&mut tx, run).await?; at(&r, &["draft", "waiting"], "changed")?; fill(&mut tx, run, &r.number, &b, false).await?;
    if r.status == "waiting" { turn(&mut tx, &r, "draft").await?; } let r = hold(&mut tx, run).await?; emit(&mut tx, &r, "updated", json!({"changes": {"total": {"from": null, "to": r.total}}})).await?; if b.submit { ask(&mut tx, &r).await?; } let v = full(&mut tx, run).await?; tx.commit().await?; Ok(Json(v))
}
async fn fill(tx: &mut Tx, run: Uuid, number: &str, b: &Make, new: bool) -> Result<()> {
    let o = org(tx).await?; if b.items.is_empty() { return field("items", "Choose at least one bill or expense"); }
    if b.items.len() > 500 { return field("items", "Up to 500 payments fit into one run"); }
    let acc: Option<(Uuid, String, Option<String>, String)> = sqlx::query_as("select id, currency, iban, name from bank_accounts where deleted_at is null and active and ($1::uuid is null or id = $1) order by is_default desc, created_at limit 1").bind(b.account_id).fetch_optional(&mut *tx.c).await?;
    let Some((account, cur, own, acc_name)) = acc else { return if b.account_id.is_some() { Err(not_found("bank account")) } else { field("account_id", "Add your bank account first") } }; if own.is_none() { return field("account_id", format!("{acc_name} has no IBAN yet. Add it to pay from this account.")); }
    let day = b.pay_on.unwrap_or(o.today); if day < o.today { return field("pay_on", "Choose today or a later day"); }
    if day > o.today.checked_add_days(Days::new(366)).unwrap_or(o.today) { return field("pay_on", "Choose a day within a year"); }
    let mut ids: Vec<Uuid> = vec![]; for p in &b.items { match (p.bill_id, p.expense_id) { (Some(i), None) | (None, Some(i)) => ids.push(i), _ => return field("items", "Each entry names one bill or one expense") } } let n = ids.len(); let mut u = ids.clone(); u.sort(); u.dedup(); if u.len() < n { return field("items", "Something is in here twice"); }
    // Locked, so two runs prepared at the same moment can't both hold a bill.
    sqlx::query("select 1 from documents where id = any($1) order by id for update").bind(&u).execute(&mut *tx.c).await?; sqlx::query("select 1 from expenses where id = any($1) order by id for update").bind(&u).execute(&mut *tx.c).await?;
    let rows: Vec<Due> = sqlx::query_as(&format!("select t.*, {HELD} as held from ({DUE}) t where t.id = any($2)")).bind(run).bind(&u).fetch_all(&mut *tx.c).await?;
    if new { sqlx::query("insert into payment_runs (id, number, account_id, pay_on, currency, note) values ($1, $2, $3, $4, $5, $6)").bind(run).bind(number).bind(account).bind(day).bind(&cur).bind(note(&b.note)?).execute(&mut *tx.c).await?; }
    else { sqlx::query("update payment_runs set account_id = $2, pay_on = $3, currency = $4, note = $5, sent_back = null where id = $1").bind(run).bind(account).bind(day).bind(&cur).bind(note(&b.note)?).execute(&mut *tx.c).await?; sqlx::query("delete from payment_run_items where run_id = $1").bind(run).execute(&mut *tx.c).await?; }
    let mut total = Decimal::ZERO;
    for (i, p) in b.items.iter().enumerate() {
        let id = p.bill_id.or(p.expense_id).unwrap_or_default(); let Some(d) = rows.iter().find(|r| r.id == id && (r.kind == "bill") == p.bill_id.is_some()) else { return field("items", "One of these is not open any more, or not approved. Load the list again.") }; let who = d.party.clone().unwrap_or_default();
        if d.held { return Err(Error::Conflict(format!("{} is in another payment run already", d.label))); }
        if d.currency != cur { return field("items", format!("{} is in {}, and this account pays in {cur}", d.label, d.currency)); }
        let (Some(iban), Some(hint), Some(hash)) = (&d.secret, &d.hint, &d.hash) else { return field("items", format!("There are no bank details for {}", if who.is_empty() { &d.label } else { &who })) };
        let amount = p.amount.map(money::round2).unwrap_or(d.amount); if amount <= Decimal::ZERO || amount > d.amount || d.kind == "expense" && amount != d.amount { return field("amount", format!("{} {} is open on {}", d.amount, d.currency, d.label)); }
        let text = if d.kind == "bill" { d.label.clone() } else { format!("Expense {}", d.label) }; total += amount;
        sqlx::query("insert into payment_run_items (run_id, position, document_id, expense_id, amount, code, text, payee, secret, hint, hash, bic, warning) values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)").bind(run).bind(i as i32 + 1).bind(p.bill_id).bind(p.expense_id).bind(amount).bind(format!("{number}-{}", i + 1)).bind(text.chars().take(140).collect::<String>()).bind(d.holder.clone().unwrap_or(who)).bind(iban).bind(hint).bind(hash).bind(&d.bic).bind(d.warning()).execute(&mut *tx.c).await?;
    }
    sqlx::query("update payment_runs set total = $2, changed_by = cur_user() where id = $1").bind(run).bind(total).execute(&mut *tx.c).await?; Ok(())
}
fn note(n: &Option<String>) -> Result<Option<String>> { match n.as_deref().map(str::trim).filter(|x| !x.is_empty()) { Some(x) if x.chars().count() > 1000 => field("note", "Use up to 1,000 characters"), x => Ok(x.map(str::to_string)) } }

/// Everybody who could approve is told, except whoever prepared it.
async fn ask(tx: &mut Tx, r: &Run) -> Result<()> {
    at(r, &["draft"], "sent for approval")?; sqlx::query("update payment_runs set asked_by = cur_user(), asked_at = now(), sent_back = null where id = $1").bind(r.id).execute(&mut *tx.c).await?; turn(tx, r, "waiting").await?;
    let who: Vec<Uuid> = sqlx::query_scalar("select user_id from memberships where org_id = cur_org() and active and role in ('owner','admin','manager') and user_id is distinct from $1 and user_id is distinct from $2 and user_id is distinct from cur_user()").bind(r.created_by).bind(r.changed_by).fetch_all(&mut *tx.c).await?;
    if who.is_empty() && !alone(tx).await? { return Err(Error::Conflict("Nobody else here can approve payments. Invite a second manager, or let an admin switch the second approval off.".into())); }
    for u in who { notify(tx, u, "approval", &format!("Approve payment run {}", r.number), Some(&format!("{} {} on {}", r.total, r.currency, r.pay_on)), ("payment_run", r.id), &format!("/bank?tab=pay&run={}", r.id)).await?; } Ok(())
}
pub async fn submit_h(ctx: Ctx, Path(run): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; writes(&tx)?; let r = hold(&mut tx, run).await?; ask(&mut tx, &r).await?; let v = full(&mut tx, run).await?; tx.commit().await?; Ok(Json(v)) }
pub async fn approve_h(ctx: Ctx, Path(run): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; person(&tx, "approve payments")?; writes(&tx)?; if !tx.who.manages() { return Err(Error::Forbidden("Payments are approved by a manager".into())); }
    let r = hold(&mut tx, run).await?; at(&r, &["draft", "waiting"], "approved")?; let me = tx.who.user;
    if !alone(&mut tx).await? && [r.created_by, r.changed_by, r.asked_by].contains(&me) { return Err(Error::Forbidden("Somebody else has to approve this, because you prepared it".into())); }
    // Between preparing and approving, an account number may have been changed or a bill paid. What is approved is what was looked at.
    let moved: Vec<String> = sqlx::query_scalar("select distinct i.payee from payment_run_items i left join documents d on d.id = i.document_id left join expenses e on e.id = i.expense_id left join bank_details b on b.deleted_at is null and (b.company_id = d.company_id or b.user_id = e.user_id) where i.run_id = $1 and b.hash is distinct from i.hash").bind(run).fetch_all(&mut *tx.c).await?;
    if !moved.is_empty() { return Err(Error::Conflict(format!("The bank details of {} changed after this run was prepared. Send it back and prepare it again.", moved.join(", ")))); }
    let gone: Vec<String> = sqlx::query_scalar("select i.text from payment_run_items i left join documents d on d.id = i.document_id left join expenses e on e.id = i.expense_id where i.run_id = $1 and not coalesce(d.deleted_at is null and d.status in ('approved','received','partially_paid','overdue') and d.balance >= i.amount, e.deleted_at is null and e.status = 'approved' and e.amount = i.amount)").bind(run).fetch_all(&mut *tx.c).await?;
    if !gone.is_empty() { return Err(Error::Conflict(format!("{} is not open any more. Send the run back and take it out.", gone.join(", ")))); }
    sqlx::query("update payment_runs set approved_by = cur_user(), approved_at = now() where id = $1").bind(run).execute(&mut *tx.c).await?; turn(&mut tx, &r, "approved").await?;
    security::log::add(&mut tx, "payment_run_approved", "payment_run", Some(run), &r.number, json!({"total": r.total, "currency": r.currency}));
    if let Some(u) = r.asked_by.or(r.created_by).filter(|u| Some(*u) != me) { notify(&mut tx, u, "approval", &format!("{} is approved", r.number), Some("Download the file and upload it at your bank."), ("payment_run", run), &format!("/bank?tab=pay&run={run}")).await?; }
    let v = full(&mut tx, run).await?; tx.commit().await?; Ok(Json(v))
}
#[derive(Default, Deserialize)] #[serde(default, deny_unknown_fields)] pub struct Back { note: Option<String> }
pub async fn send_back_h(ctx: Ctx, Path(run): Path<Uuid>, crate::business::actions::Maybe(b): crate::business::actions::Maybe<Back>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; writes(&tx)?; let r = hold(&mut tx, run).await?; at(&r, &["waiting", "approved"], "sent back")?; if r.status == "approved" { person(&tx, "take back an approval")?; let paid: bool = sqlx::query_scalar("select exists (select 1 from payment_run_items where run_id = $1 and paid_on is not null)").bind(run).fetch_one(&mut *tx.c).await?; if paid { return Err(Error::Conflict("Some of this run is paid already".into())); } }
    let n = note(&b.note)?; sqlx::query("update payment_runs set sent_back = $2, approved_by = null, approved_at = null, exported_at = null, exported_by = null where id = $1").bind(run).bind(&n).execute(&mut *tx.c).await?; turn(&mut tx, &r, "draft").await?;
    if let Some(u) = r.asked_by.filter(|u| Some(*u) != tx.who.user) { notify(&mut tx, u, "approval", &format!("{} came back", r.number), n.as_deref(), ("payment_run", run), &format!("/bank?tab=pay&run={run}")).await?; }
    let v = full(&mut tx, run).await?; tx.commit().await?; Ok(Json(v))
}
/// Lets go of what isn't paid. What was paid stays paid.
pub async fn cancel_h(ctx: Ctx, Path(run): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; writes(&tx)?; let r = hold(&mut tx, run).await?; at(&r, &["draft", "waiting", "approved"], "cancelled")?; if r.status == "approved" { person(&tx, "cancel an approved run")?; security::log::add(&mut tx, "payment_run_cancelled", "payment_run", Some(run), &r.number, json!({})); }
    turn(&mut tx, &r, "cancelled").await?; let v = full(&mut tx, run).await?; tx.commit().await?; Ok(Json(v))
}

// ── the file ──
#[derive(Deserialize)] pub struct FileQ { #[serde(default, rename = "as")] kind: Option<String>, #[serde(default)] version: Option<String> }
pub async fn file_h(ctx: Ctx, Path(run): Path<Uuid>, Query(q): Query<FileQ>) -> Result<Response> {
    ctx.may("exports")?; let mut tx = ctx.tx().await?; person(&tx, "take payment files")?; writes(&tx)?; let r = hold(&mut tx, run).await?; if r.approved_at.is_none() || !matches!(r.status.as_str(), "approved" | "done") { return Err(Error::Conflict("The file is ready once the run is approved".into())); }
    let (name, holder, iban, bic): (String, Option<String>, Option<String>, Option<String>) = sqlx::query_as("select o.name, a.holder, a.iban, a.bic from bank_accounts a, orgs o where a.id = $1 and o.id = cur_org()").bind(r.account_id).fetch_one(&mut *tx.c).await?; let Some(iban) = iban else { return field("account_id", "Your account has no IBAN") };
    let rows: Vec<(String, String, Option<String>, Decimal, String, String)> = sqlx::query_as("select payee, secret, bic, amount, code, text from payment_run_items where run_id = $1 and deleted_at is null and paid_on is null order by position").bind(run).fetch_all(&mut *tx.c).await?; if rows.is_empty() { return Err(Error::Conflict("Everything in this run is paid".into())); }
    let mut to = vec![]; for (n, i, b, amount, code, text) in rows { to.push(Transfer { to: Party { name: n, iban: sealed::open(&ctx.app, &i)?, bic: b }, amount, end_to_end: code, text }); }
    let (body, mime, ext) = match q.kind.as_deref().unwrap_or("sepa") {
        "sepa" => { if r.currency != "EUR" { return Err(Error::Conflict(format!("SEPA files are for euros, and this run is in {}. Take the CSV instead.", r.currency))); } let v = match q.version.as_deref().unwrap_or("9") { "9" => Version::V9, "3" => Version::V3, _ => return field("version", "Use 9 or 3") };
            // Never a day in the past: banks refuse the whole file.
            let on = r.pay_on.max(org(&mut tx).await?.today); (sepa::pain001(&Order { id: r.number.clone(), made: Utc::now(), on, from: Party { name: holder.unwrap_or(name), iban, bic }, transfers: to.clone() }, v), "application/xml", "xml") }
        "csv" => { let mut o = String::from("\u{feff}Name,IBAN,BIC,Amount,Currency,Text,Reference,Date\r\n"); for t in &to { let c = [safe(&t.to.name), t.to.iban.clone(), t.to.bic.clone().unwrap_or_default(), t.amount.to_string(), r.currency.clone(), safe(&t.text), t.end_to_end.clone(), r.pay_on.to_string()]; o += &c.iter().map(|x| quote(x)).collect::<Vec<_>>().join(","); o += "\r\n"; } (o, "text/csv; charset=utf-8", "csv") }
        _ => return field("as", "Use sepa or csv"),
    };
    sqlx::query("update payment_runs set exported_at = now(), exported_by = cur_user() where id = $1").bind(run).execute(&mut *tx.c).await?; security::log::add(&mut tx, "payment_file_taken", "payment_run", Some(run), &r.number, json!({"as": ext, "payments": to.len(), "total": to.iter().map(|t| t.amount).sum::<Decimal>()})); tx.commit().await?;
    Ok(([(header::CONTENT_TYPE, mime.to_string()), (header::CONTENT_DISPOSITION, crate::boards::files::disposition(true, &format!("{}.{ext}", r.number))), (header::CACHE_CONTROL, "no-store".into())], body).into_response())
}

// ── paid ──
#[derive(Default, Deserialize)] #[serde(default, deny_unknown_fields)] pub struct Paid { paid_on: Option<NaiveDate>, /** All that are open when left out. */ item_ids: Option<Vec<Uuid>> }
/// By hand, for when no statement is uploaded. A statement that comes later is tied to what is entered here.
pub async fn paid_h(ctx: Ctx, Path(run): Path<Uuid>, crate::business::actions::Maybe(b): crate::business::actions::Maybe<Paid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; writes(&tx)?; let r = hold(&mut tx, run).await?; at(&r, &["approved"], "marked as paid")?; let o = org(&mut tx).await?; let on = b.paid_on.unwrap_or(o.today); if on > o.today { return field("paid_on", "Choose today or an earlier day"); }
    type Item = (Uuid, Option<Uuid>, Option<Uuid>, Decimal, String);
    let rows: Vec<Item> = sqlx::query_as("select id, document_id, expense_id, amount, code from payment_run_items where run_id = $1 and paid_on is null and deleted_at is null and ($2::uuid[] is null or id = any($2)) order by position").bind(run).bind(&b.item_ids).fetch_all(&mut *tx.c).await?; if rows.is_empty() { return Err(Error::Conflict("These are paid already".into())); }
    for (_, doc, exp, amount, code) in rows {
        if let Some(d) = doc { documents::load(&mut tx, d).await?; let p = crud::insert(&mut tx, crud::resource("payments")?, json!({"document_id": d, "date": on, "amount": amount.to_string(), "method": "bank", "reference": code})).await?; settled(&mut tx, Some(d), None, on, id(&p["id"])).await?; }
        if let Some(e) = exp { let st: Option<String> = sqlx::query_scalar("select status from expenses where id = $1 and deleted_at is null for update").bind(e).fetch_optional(&mut *tx.c).await?; if st.as_deref() == Some("approved") { system_update(&mut tx, "expenses", e, json!({"status": "reimbursed"})).await?; } settled(&mut tx, None, Some(e), on, None).await?; }
    }
    let v = full(&mut tx, run).await?; tx.commit().await?; Ok(Json(v))
}
/// Whatever paid it, the run that holds it hears of it.
pub async fn settled(tx: &mut Tx, doc: Option<Uuid>, exp: Option<Uuid>, on: NaiveDate, payment: Option<Uuid>) -> Result<()> {
    let run: Option<Uuid> = sqlx::query_scalar("update payment_run_items i set paid_on = $3, payment_id = $4 where i.id = (select i.id from payment_run_items i join payment_runs r on r.id = i.run_id where (i.document_id = $1 or i.expense_id = $2) and i.paid_on is null and i.deleted_at is null and r.status = 'approved' and r.deleted_at is null order by r.approved_at limit 1) returning run_id").bind(doc).bind(exp).bind(on).bind(payment).fetch_optional(&mut *tx.c).await?;
    let Some(run) = run else { return Ok(()) }; let left: bool = sqlx::query_scalar("select exists (select 1 from payment_run_items where run_id = $1 and paid_on is null and deleted_at is null)").bind(run).fetch_one(&mut *tx.c).await?;
    if !left { let r = hold(tx, run).await?; if r.status == "approved" { turn(tx, &r, "done").await?; } } Ok(())
}
pub async fn unsettled(tx: &mut Tx, payment: Option<Uuid>, exp: Option<Uuid>) -> Result<()> {
    let run: Option<Uuid> = sqlx::query_scalar("update payment_run_items i set paid_on = null, payment_id = null where i.paid_on is not null and (i.payment_id = $1 or i.expense_id = $2) returning run_id").bind(payment).bind(exp).fetch_optional(&mut *tx.c).await?;
    if let Some(run) = run { let r = hold(tx, run).await?; if r.status == "done" { turn(tx, &r, "approved").await?; } } Ok(())
}
