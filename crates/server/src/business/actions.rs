//! What people do to a document: send, chase, approve, accept, void, copy.
use super::{documents::{Doc, allowed, load, noun}, lines, payments, util::*};
use crate::{ctx::{App, Ctx, Tx, Who}, crud, error::{Error, Result, bad, field}, events::{self, Ev}};
use axum::{Json, Router, extract::{FromRequest, Path, Request}, routing::{get, post, put}};
use chrono::Utc;
use keystead_core::{caps::{Access, Module}, registry::Resource};
use rust_decimal::Decimal;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new()
        .route("/documents/{id}/full", get(full_h)).route("/documents/{id}/lines", put(lines::replace_h))
        .route("/documents/{id}/send", post(send_h)).route("/documents/{id}/remind", post(remind_h))
        .route("/documents/{id}/request-approval", post(request_approval_h)).route("/documents/{id}/approve", post(approve_h))
        .route("/documents/{id}/accept", post(accept_h)).route("/documents/{id}/decline", post(decline_h))
        .route("/documents/{id}/void", post(void_h)).route("/documents/{id}/mark-received", post(received_h))
        .route("/documents/{id}/duplicate", post(duplicate_h)).route("/documents/{id}/payments", post(payments::create_h))
}

/// A JSON body that may be left out entirely.
pub struct Maybe<T>(pub T);
impl<S: std::marker::Send + Sync, T: DeserializeOwned + Default> FromRequest<S> for Maybe<T> {
    type Rejection = Error;
    async fn from_request(req: Request, state: &S) -> Result<Self> {
        let b = axum::body::Bytes::from_request(req, state).await.map_err(|e| Error::Bad(e.body_text()))?;
        if b.iter().all(u8::is_ascii_whitespace) { return Ok(Maybe(T::default())); }
        serde_json::from_slice(&b).map(Maybe).map_err(|e| Error::Bad(format!("Invalid request body: {e}")))
    }
}

fn docs() -> Result<&'static Resource> { crud::resource("documents") }
fn url(doc: Uuid) -> String { format!("/documents/{doc}") }
/// Changes status the way a PATCH would, so the same rules and events apply.
async fn set(tx: &mut Tx, doc: Uuid, status: &str) -> Result<Value> {
    tx.who.need(Module::Finance, Access::Write)?;
    if load(tx, doc).await?.status == status { return Err(Error::Conflict(format!("It is already {}", noun(status)))); }
    crud::update(tx, docs()?, doc, json!({"status": status})).await
}

/// The document with everything needed to show or print it.
pub async fn full(tx: &mut Tx, doc: Uuid) -> Result<Value> {
    let document = crud::fetch(tx, docs()?, doc).await?;
    let q = |sort: &str| crud::ListQ { filter: Some(json!({"field": "document_id", "op": "eq", "value": doc}).to_string()), sort: Some(sort.into()), limit: Some(1000), ..Default::default() };
    let lines = crud::list(tx, crud::resource("document_lines")?, &q("position,created_at")).await?["data"].take();
    let payments = crud::list(tx, crud::resource("payments")?, &q("date,created_at")).await?["data"].take();
    let extra: Value = sqlx::query_scalar("with s as (select id, source_id, created_at, jsonb_build_object('id', id, 'kind', kind, 'number', number, 'title', title, 'status', status, 'total', total, 'currency', currency) j from documents where deleted_at is null)
        select jsonb_build_object(
          'company', (select to_jsonb(c) - 'org_id' || coalesce(d.kept_company, '{}') from companies c where c.id = d.company_id), 'contact', (select to_jsonb(c) - 'org_id' || case when d.kept_contact is null then '{}' else jsonb_build_object('name', d.kept_contact) end from contacts c where c.id = d.contact_id), 'project', (select to_jsonb(p) - 'org_id' from projects p where p.id = d.project_id),
          'source', (select j from s where s.id = d.source_id), 'derived', coalesce((select jsonb_agg(j order by s.created_at) from s where s.source_id = d.id), '[]'),
          'client_order', (select jsonb_build_object('id', o.id, 'number', coalesce(d.kept_order, o.number)) from client_orders o where o.id = d.client_order_id),
          'org', (select jsonb_build_object('name', name, 'base_currency', base_currency, 'settings', settings) from orgs where id = cur_org()),
          'approvals', coalesce((select jsonb_agg(jsonb_build_object('id', a.id, 'approver_id', a.approver_id, 'approver_name', u.name, 'status', a.status, 'note', a.note, 'required', a.required, 'decided_at', a.decided_at) order by a.created_at, u.name) from approvals a join users u on u.id = a.approver_id where a.object_type = 'document' and a.object_id = d.id and a.deleted_at is null), '[]'))
        from documents d where d.id = $1").bind(doc).fetch_one(&mut *tx.c).await?;
    let version = super::lines::version(tx, doc).await?;
    let d = super::documents::peek(tx, doc).await?; let mut checks: Vec<Value> = vec![];
    if matches!(d.status.as_str(), "draft" | "pending_approval" | "approved") {
        for x in super::caps::excess(tx, &d, false).await? { let then = x.project.cap.cap_then.as_str(); checks.push(json!({"kind": "over_cap", "text": format!("{}.", x.said()), "then": then, "project_id": x.project.cap.id, "can_allow": then != "not_billable" && !d.allow_over, "allowed": then != "not_billable" && d.allow_over})); }
        if let Some(t) = super::orders::trouble(tx, &d, false).await? { checks.push(json!({"kind": "over_order", "text": format!("{t}."), "can_allow": !d.allow_over, "allowed": d.allow_over})); }
        let open = super::orders::unnamed(tx, &d).await?; if !open.is_empty() { checks.push(json!({"kind": "order_open", "text": format!("This client has an open order this doesn’t name: {}.", open.join(", "))})); }
    }
    let mut out = json!({"document": document, "lines": lines, "lines_version": version, "payments": payments, "checks": checks});
    if let (Some(o), Value::Object(e)) = (out.as_object_mut(), extra) { o.extend(e); }
    Ok(out)
}
async fn full_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; Ok(Json(full(&mut tx, id).await?)) }

// ───────────── sending ─────────────

#[derive(Default, Deserialize)] #[serde(default)]
struct Send {
    to: Option<String>, cc: Vec<String>, bcc: Vec<String>, message: Option<String>, subject: Option<String>, share_url: Option<String>,
    /// The message goes out as written, without the total and due date added below it.
    exact: bool,
    /// Files to send along: pdf, docx or html. A PDF unless something else is asked for.
    attach: Option<Vec<super::designs::Format>>,
    /** Marks it sent without emailing anyone. */ silent: bool,
}

async fn recipient(tx: &mut Tx, d: &Doc, given: Option<&str>) -> Result<Option<String>> {
    if let Some(t) = given.map(str::trim).filter(|t| !t.is_empty()) { return Ok(Some(t.into())); }
    Ok(sqlx::query_scalar("select coalesce((select nullif(email, '') from contacts where id = $1), (select nullif(email, '') from companies where id = $2))").bind(d.contact_id).bind(d.company_id).fetch_one(&mut *tx.c).await?)
}
async fn letter(tx: &mut Tx, app: Option<&App>, d: &Doc, s: &Send, to: &str, reminder: bool) -> Result<()> {
    if s.share_url.as_ref().is_some_and(|u| !u.starts_with(&crate::platform::mail::absolute("/"))) { return field("share_url", "The link must point to this workspace"); }
    if !crate::auth::valid_email(to) { return field("to", "Enter a valid email address"); }
    let clean = |v: &[String]| v.iter().map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect::<Vec<_>>(); let (cc, bcc) = (clean(&s.cc), clean(&s.bcc));
    for (k, v) in [("cc", &cc), ("bcc", &bcc)] { if v.len() > 20 { return field(k, "Up to 20 addresses fit here"); }
        if let Some(x) = v.iter().find(|x| !crate::auth::valid_email(x)) { return field(k, format!("{x} isn't a valid email address")); } }
    let from = org(tx).await?.name; let (what, name) = (noun(&d.kind), d.name());
    let given = |s: &Option<String>| s.as_ref().filter(|m| !m.trim().is_empty()).map(|m| m.replace(super::designs::NUMBER, &name)); let ready = super::designs::letter(tx, d, reminder).await?;
    let subject = given(&s.subject).or_else(|| ready.as_ref().map(|r| r.subject.clone())).unwrap_or_else(|| format!("{}{}{} {name} from {from}", if reminder { "Reminder: " } else { "" }, what[..1].to_uppercase(), &what[1..]));
    let own = given(&s.message); let exact = s.exact || (own.is_none() && ready.is_some());
    let mut body = own.or_else(|| ready.map(|r| r.message)).unwrap_or_else(|| if reminder { format!("This is a reminder that {what} {name} has not been settled yet.") } else { format!("Please find {what} {name} from {from}.") });
    if !exact {
        body += &format!("\n\nTotal: {} {}", d.total, d.currency);
        if reminder { body += &format!("\nOutstanding: {} {}", d.balance, d.currency); }
        if let Some(due) = d.due_date.filter(|_| d.kind.ends_with("invoice")) { body += &format!("\nDue: {due}"); }
    }
    let mut files = vec![];
    if let Some(app) = app { let mut formats = s.attach.clone().unwrap_or_else(|| vec![super::designs::Format::Pdf]); formats.dedup(); for f in formats.into_iter().take(3) { files.push(super::designs::attach(tx, app, d, f).await?); } }
    let button = s.share_url.as_deref().map(|u| ("View it online", u));
    crate::platform::mail::queue(tx, crate::platform::mail::Mail { to, subject: &subject, heading: &subject, body: &body, button, related: Some(("document", d.id)), purpose: crate::platform::mail::Purpose::Transactional, cc: &cc, bcc: &bcc, files: &files, ..Default::default() }).await?;
    Ok(())
}
async fn send_h(ctx: Ctx, Path(id): Path<Uuid>, Maybe(s): Maybe<Send>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Finance, Access::Write)?;
    // Sending again re-sends the email; the document itself doesn't change.
    if !matches!(load(&mut tx, id).await?.status.as_str(), "sent" | "viewed" | "overdue" | "partially_paid") { set(&mut tx, id, "sent").await?; }
    let d = load(&mut tx, id).await?;
    let to = if s.silent { None } else { recipient(&mut tx, &d, s.to.as_deref()).await? };
    if let Some(to) = &to { letter(&mut tx, Some(&ctx.app), &d, &s, to, false).await?; }
    let mut v = crud::fetch(&mut tx, docs()?, id).await?; v["emailed_to"] = json!(to);
    tx.commit().await?; Ok(Json(v))
}
/// A reminder a workflow sends, by the same rules as the button. Returns the address.
pub async fn remind(tx: &mut Tx, app: Option<&App>, id: Uuid, subject: &str, message: &str) -> Result<String> {
    tx.who.need(Module::Finance, Access::Write)?;
    chase(tx, app, id, &Send { subject: Some(subject.into()), message: Some(message.into()), ..Default::default() }).await
}
async fn chase(tx: &mut Tx, app: Option<&App>, id: Uuid, s: &Send) -> Result<String> {
    let d = load(tx, id).await?;
    if !d.kind.ends_with("invoice") || !matches!(d.status.as_str(), "sent" | "viewed" | "overdue" | "partially_paid") || d.balance <= Decimal::ZERO { return Err(Error::Conflict("Only unpaid invoices can be chased".into())); }
    let Some(to) = recipient(tx, &d, s.to.as_deref()).await? else { return field("to", "The client has no email address. Enter one.") };
    letter(tx, app, &d, s, &to, true).await?;
    system_update(tx, "documents", id, json!({"last_reminded_at": Utc::now()})).await?;
    Ok(to)
}
async fn remind_h(ctx: Ctx, Path(id): Path<Uuid>, Maybe(s): Maybe<Send>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Finance, Access::Write)?;
    let to = chase(&mut tx, Some(&ctx.app), id, &s).await?;
    let mut v = crud::fetch(&mut tx, docs()?, id).await?; v["emailed_to"] = json!(to);
    tx.commit().await?; Ok(Json(v))
}

// ───────────── approval ─────────────

#[derive(Default, Deserialize)] #[serde(default)] struct Ask { approver_ids: Vec<Uuid>, note: Option<String> }
#[derive(Default, Deserialize)] #[serde(default)] struct Note { note: Option<String>, reason: Option<String>, name: Option<String>, line_ids: Option<Vec<Uuid>> }

/// Named approvers must all agree. With nobody named, any one manager will do.
pub async fn ask(tx: &mut Tx, d: &Doc, named: &[Uuid], note: Option<&str>) -> Result<()> {
    let asked: bool = sqlx::query_scalar("select exists (select 1 from approvals where object_type = 'document' and object_id = $1 and deleted_at is null)").bind(d.id).fetch_one(&mut *tx.c).await?;
    if asked { return Ok(()); }
    let who: Vec<Uuid> = if !named.is_empty() { named.to_vec() } else {
        let others: Vec<Uuid> = sqlx::query_scalar("select user_id from memberships where org_id = cur_org() and active and role in ('owner','admin','manager') and user_id is distinct from cur_user()").fetch_all(&mut *tx.c).await?;
        // A sole manager signs off their own work.
        if others.is_empty() { tx.who.user.into_iter().collect() } else { others }
    };
    for u in who {
        sqlx::query("insert into approvals (object_type, object_id, approver_id, required, note) values ('document', $1, $2, $3, $4)").bind(d.id).bind(u).bind(!named.is_empty()).bind(note).execute(&mut *tx.c).await?;
        notify(tx, u, "approval", &format!("Approve {} {}", noun(&d.kind), d.name()), note, ("document", d.id), &url(d.id)).await?;
    }
    Ok(())
}
async fn request_approval_h(ctx: Ctx, Path(doc): Path<Uuid>, Maybe(a): Maybe<Ask>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Finance, Access::Write)?;
    let d = load(&mut tx, doc).await?;
    if d.status != "draft" { return Err(Error::Conflict("Only drafts can be sent for approval".into())); }
    let mut ids = a.approver_ids; ids.sort(); ids.dedup();
    for u in &ids {
        let ok: bool = sqlx::query_scalar("select exists (select 1 from memberships where org_id = cur_org() and user_id = $1 and active and (role in ('owner','admin','manager') or (grants || bundle_grants) && '{finance:read,finance:write}'))").bind(u).fetch_one(&mut *tx.c).await?;
        if !ok { return field("approver_ids", "Approvers need access to finance"); }
    }
    if !ids.is_empty() { ask(&mut tx, &d, &ids, a.note.as_deref()).await?; }
    let v = set(&mut tx, doc, "pending_approval").await?;
    tx.commit().await?; Ok(Json(v))
}
/// Records the caller's own decision on a pending document, then moves it on if that settles the matter.
/// Being asked to approve is itself the permission to do so, even for people who can only read finance.
async fn decide(tx: &mut Tx, d: &Doc, status: &str, note: Option<&str>) -> Result<()> {
    let n = sqlx::query("update approvals set status = $2, note = coalesce($3, note), decided_at = now() where object_type = 'document' and object_id = $1 and approver_id = cur_user() and status = 'pending' and deleted_at is null").bind(d.id).bind(status).bind(note).execute(&mut *tx.c).await?.rows_affected();
    if n == 0 { return Err(Error::Forbidden("You aren't one of this document's approvers".into())); }
    let waiting: bool = sqlx::query_scalar("select exists (select 1 from approvals where object_type = 'document' and object_id = $1 and deleted_at is null and status = 'pending' and required)").bind(d.id).fetch_one(&mut *tx.c).await?;
    let to = match status { "rejected" => "draft", _ if waiting => return Ok(()), _ => "approved" };
    let mut raised = tx.who.clone(); raised.grants.push("finance:write".into());
    let who: Who = std::mem::replace(&mut tx.who, raised);
    let r = set(tx, d.id, to).await; tx.who = who; r?;
    if let Some(o) = d.owner_id { notify(tx, o, "approval", &format!("{} was {}", d.name(), if to == "draft" { "sent back" } else { "approved" }), note, ("document", d.id), &url(d.id)).await?; }
    Ok(())
}
async fn approve_h(ctx: Ctx, Path(doc): Path<Uuid>, Maybe(b): Maybe<Note>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Finance, Access::Read)?;
    let d = load(&mut tx, doc).await?;
    if d.status == "pending_approval" { decide(&mut tx, &d, "approved", b.note.as_deref()).await?; } else { set(&mut tx, doc, "approved").await?; }
    let v = crud::fetch(&mut tx, docs()?, doc).await?;
    tx.commit().await?; Ok(Json(v))
}
async fn decline_h(ctx: Ctx, Path(doc): Path<Uuid>, Maybe(b): Maybe<Note>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Finance, Access::Read)?;
    let d = load(&mut tx, doc).await?;
    let why = b.reason.or(b.note);
    if d.status == "pending_approval" { decide(&mut tx, &d, "rejected", why.as_deref()).await?; } else { set(&mut tx, doc, "declined").await?; explain(&mut tx, &d, "declined", why).await?; }
    let v = crud::fetch(&mut tx, docs()?, doc).await?;
    tx.commit().await?; Ok(Json(v))
}
async fn explain(tx: &mut Tx, d: &Doc, verb: &str, why: Option<String>) -> Result<()> {
    if let Some(why) = why.filter(|w| !w.trim().is_empty()) { events::emit(tx, Ev { verb, object_type: "document", object_id: d.id, board_id: None, title: d.number.as_deref(), data: json!({"reason": why}) }).await?; }
    Ok(())
}

// ───────────── the client's answer ─────────────

async fn accept(tx: &mut Tx, doc: Uuid, name: Option<&str>, chosen: Option<&[Uuid]>) -> Result<()> {
    let d = load(tx, doc).await?;
    if !allowed(&d.kind, &d.status, "accepted") { return Err(Error::Conflict(format!("A {} {} can't be accepted", noun(&d.status), noun(&d.kind)))); }
    if let Some(ids) = chosen {
        // The one change the other party may make: which optional extras they want.
        let known: i64 = sqlx::query_scalar("select count(*) from document_lines where document_id = $1 and deleted_at is null and optional and id = any($2)").bind(doc).bind(ids).fetch_one(&mut *tx.c).await?;
        if known != ids.len() as i64 { return field("line_ids", "Only this document's optional lines can be chosen"); }
        sqlx::query("update document_lines set selected = id = any($2) where document_id = $1 and optional and deleted_at is null").bind(doc).bind(ids).execute(&mut *tx.c).await?;
        lines::recalc(tx, doc, true).await?;
    }
    set(tx, doc, "accepted").await?;
    super::crm::win(tx, doc).await?;
    if let Some(n) = name.map(str::trim).filter(|n| !n.is_empty()) { system_update(tx, "documents", doc, json!({"accepted_by_name": n.chars().take(200).collect::<String>()})).await?; }
    Ok(())
}
async fn accept_h(ctx: Ctx, Path(doc): Path<Uuid>, Maybe(b): Maybe<Note>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Finance, Access::Write)?;
    accept(&mut tx, doc, b.name.as_deref(), b.line_ids.as_deref()).await?;
    let v = crud::fetch(&mut tx, docs()?, doc).await?;
    tx.commit().await?; Ok(Json(v))
}
/// A client's answer from a public link. The caller has verified the link and passes a system transaction.
pub async fn public_decision(tx: &mut Tx, doc: Uuid, decision: &str, name: Option<&str>, line_ids: Option<&[Uuid]>) -> Result<()> {
    let d = load(tx, doc).await?;
    if !matches!(d.kind.as_str(), "quote" | "order" | "contract") || !matches!(d.status.as_str(), "sent" | "viewed") { return Err(Error::Conflict("This document is no longer open for a decision".into())); }
    match decision {
        "accepted" => { if name.is_none_or(|n| n.trim().is_empty()) { return field("name", "Enter your name"); } accept(tx, doc, name, line_ids).await?; }
        "declined" => { set(tx, doc, "declined").await?; }
        _ => return bad("The decision must be accepted or declined"),
    }
    if let Some(o) = d.owner_id { notify(tx, o, "decision", &format!("{} was {decision}{}", d.name(), name.map(|n| format!(" by {}", n.trim())).unwrap_or_default()), None, ("document", doc), &url(doc)).await?; }
    Ok(())
}
/// The client opened it. Does nothing unless it was waiting to be seen.
pub async fn mark_viewed(tx: &mut Tx, doc: Uuid) -> Result<()> { if load(tx, doc).await?.status == "sent" { set(tx, doc, "viewed").await?; } Ok(()) }

// ───────────── the rest ─────────────

async fn void_h(ctx: Ctx, Path(id): Path<Uuid>, Maybe(b): Maybe<Note>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Finance, Access::Write)?;
    let d = load(&mut tx, id).await?;
    let v = set(&mut tx, id, "void").await?; explain(&mut tx, &d, "voided", b.reason.or(b.note)).await?;
    tx.commit().await?; Ok(Json(v))
}
async fn received_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let v = set(&mut tx, id, "received").await?; tx.commit().await?; Ok(Json(v)) }

async fn duplicate_h(ctx: Ctx, Path(old_id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Finance, Access::Write)?;
    let old = crud::fetch(&mut tx, docs()?, old_id).await?;
    let b: Body = ["kind", "title", "company_id", "contact_id", "project_id", "deal_id", "currency", "discount_pct", "intro", "terms", "reference", "custom"].iter().map(|k| (k.to_string(), old[*k].clone())).collect();
    let new = crud::insert(&mut tx, docs()?, Value::Object(b)).await?;
    let new_id = id(&new["id"]).ok_or(Error::Db(sqlx::Error::RowNotFound))?;
    sqlx::query("insert into document_lines (document_id, position, section, name, description, product_id, job_role_id, ledger_account_id, quantity, unit, unit_price, unit_cost, discount_pct, tax_rate, hours, optional, selected, supplier_id, custom, project_id, billing_part_id)
        select $2, position, section, name, description, product_id, job_role_id, ledger_account_id, quantity, unit, unit_price, unit_cost, discount_pct, tax_rate, hours, optional, selected, supplier_id, custom, project_id, billing_part_id from document_lines where document_id = $1 and deleted_at is null").bind(old_id).bind(new_id).execute(&mut *tx.c).await?;
    lines::recalc(&mut tx, new_id, false).await?;
    let v = crud::fetch(&mut tx, docs()?, new_id).await?;
    tx.commit().await?; Ok(Json(v))
}
