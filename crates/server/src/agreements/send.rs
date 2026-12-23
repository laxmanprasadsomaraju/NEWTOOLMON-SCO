//! Moving an agreement along on the sender's side: approval, sending, reminding, changing who signs, stopping it.
use super::{access::{self, Agreement, Recipient, announce, set_status}, evidence::{self, Entry}, freeze, links::{self, Letter}};
use crate::{business::{actions::Maybe, documents}, crud, ctx::{App, Ctx, Tx}, error::{Error, Result, field}, platform::notify::{Notice, notify_at}};
use axum::{Json, extract::Path};
use chrono::{DateTime, Utc};
use keystead_core::caps::{Access, Module};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

// ── the linked quote ──

/// The engine's own changes to a quote it has locked.
pub async fn as_signing<T>(tx: &mut Tx, f: impl AsyncFnOnce(&mut Tx) -> Result<T>) -> Result<T> {
    sqlx::query("select set_config('app.signing', 'on', true)").execute(&mut *tx.c).await?;
    let r = f(tx).await?;
    sqlx::query("select set_config('app.signing', '', true)").execute(&mut *tx.c).await?; Ok(r)
}
/// Gives the quote back for editing once nobody can sign it any more.
pub async fn release_quote(tx: &mut Tx, a: &Agreement) -> Result<()> {
    let Some(d) = a.document_id else { return Ok(()) };
    let status: Option<String> = sqlx::query_scalar("select status from documents where id = $1 and deleted_at is null for update").bind(d).fetch_optional(&mut *tx.c).await?;
    if !matches!(status.as_deref(), Some("sent" | "viewed")) { return Ok(()); }
    as_signing(tx, async |tx| crate::business::util::system_update(tx, "documents", d, json!({"status": "draft"})).await).await
}

// ── sending ──

#[derive(Default, Deserialize)] #[serde(default)]
pub struct Send { pub subject: Option<String>, pub message: Option<String>, pub silent: bool, pub override_reason: Option<String>, pub confirm: bool }
/// Freezes and sends an agreement the caller has locked and may change.
pub async fn send(tx: &mut Tx, app: &App, a: &mut Agreement, s: &Send) -> Result<()> {
    if !matches!(a.status.as_str(), "draft" | "approved") { return Err(Error::Conflict(match a.status.as_str() { "pending_approval" => "Someone still has to approve this".into(), s => format!("This agreement is already {}", s.replace('_', " ")) })); }
    if a.document_id.is_some() { tx.who.need(Module::Finance, Access::Write)?; }
    let quote = match a.document_id { Some(d) => Some(documents::load(tx, d).await?), None => None };
    let check = freeze::check(tx, app, a).await?;
    if !check.problems.is_empty() { return Err(Error::Conflict(format!("Not ready to send. {}", check.messages()))); }
    let stops: Vec<Value> = check.stops().iter().map(|f| json!({"place": f.place, "text": f.text, "reference": f.reference})).collect();
    let reason = s.override_reason.as_deref().map(str::trim).filter(|r| !r.is_empty());
    if !stops.is_empty() {
        let list = check.stops().iter().map(|f| f.text.clone()).collect::<Vec<_>>().join(" ");
        if reason.is_none() { return Err(Error::Conflict(format!("{list} A manager can send it anyway with a reason."))); }
        if !tx.who.manages() || tx.who.system { return Err(Error::Forbidden(format!("{list} Only a manager can send it anyway."))); }
    }
    if a.status == "approved" && a.approved_hash != Some(freeze::fingerprint(tx, a).await?) {
        sqlx::query("update approvals set deleted_at = now() where object_type = 'agreement' and object_id = $1 and deleted_at is null").bind(a.id).execute(&mut *tx.c).await?;
        return Err(Error::Conflict("Something it refers to changed since it was approved. Revise it and ask again.".into()));
    }
    if let Some(d) = &quote && !matches!(d.status.as_str(), "sent" | "viewed") { crud::update(tx, crud::resource("documents")?, d.id, json!({"status": "sent"})).await?; }
    freeze::freeze(tx, app, a).await?;
    sqlx::query("update agreements set subject = coalesce($2, subject), message = coalesce($3, message) where id = $1").bind(a.id).bind(&s.subject).bind(&s.message).execute(&mut *tx.c).await?;
    if s.subject.is_some() { a.subject.clone_from(&s.subject); } if s.message.is_some() { a.message.clone_from(&s.message); }
    set_status(tx, a, "sent").await?;
    if !stops.is_empty() { evidence::append(tx, a.id, Entry { kind: "fit_overridden", data: json!({"findings": stops}), personal: &[("reason", reason)], ..Default::default() }).await?; }
    let pdf = freeze::version(tx, a.id, a.version).await?.pdf_sha256;
    evidence::append(tx, a.id, Entry { kind: "sent", data: json!({"version": a.version, "content_hash": a.content_hash, "pdf_sha256": pdf, "expires_at": a.expires_at}), ..Default::default() }).await?;
    activate(tx, a, s.silent).await
}
/// Asks everyone whose turn it is and who hasn't been asked yet.
pub async fn activate(tx: &mut Tx, a: &Agreement, silent: bool) -> Result<()> {
    let rs = access::recipients(tx, a.id).await?;
    for r in rs.iter().filter(|r| r.status == "waiting" && r.role != "cc" && (!r.must_finish() || access::active(a, &rs, r))) {
        sqlx::query("update agreement_recipients set status = 'sent', sent_at = now() where id = $1").bind(r.id).execute(&mut *tx.c).await?;
        evidence::append(tx, a.id, Entry { kind: "asked", recipient: Some(r.id), data: json!({"by_mail": !silent}), personal: &[("name", Some(&r.name)), ("email", r.email.as_deref())] }).await?;
        if !silent { links::write(tx, a, r, Letter::Request { subject: None, message: None }).await?; }
        if let Some(u) = r.user_id.filter(|_| r.must_finish()) { notify_at(tx, &[u], Notice { kind: "approval", title: &format!("Please sign {}", a.title), body: None, object_type: "agreement", object_id: a.id }, Some(&format!("/agreements/{}", a.id))).await?; }
    }
    Ok(())
}

/// Runs a change on a locked agreement the caller may change and answers with the full record.
async fn change(ctx: &Ctx, id: Uuid, f: impl AsyncFnOnce(&mut Tx, &mut Agreement) -> Result<()>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let mut a = access::edit(&mut tx, id).await?; f(&mut tx, &mut a).await?;
    let v = super::plain::full(&mut tx, id).await?; tx.commit().await?; Ok(Json(v))
}
pub async fn send_h(ctx: Ctx, Path(id): Path<Uuid>, Maybe(s): Maybe<Send>) -> Result<Json<Value>> { change(&ctx, id, async |tx, a| send(tx, &ctx.app, a, &s).await).await }

// ── approval ──

#[derive(Default, Deserialize)] #[serde(default)] pub struct Ask { approver_ids: Vec<Uuid>, note: Option<String> }
#[derive(Default, Deserialize)] #[serde(default)] pub struct Note { note: Option<String>, reason: Option<String> }
pub async fn request_approval_h(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Ask>) -> Result<Json<Value>> {
    change(&ctx, id, async |tx, a| {
        access::need_draft(a)?;
        let mut who = b.approver_ids.clone(); who.sort(); who.dedup();
        if who.is_empty() || who.len() > 20 { return field("approver_ids", "Choose 1 to 20 people"); }
        let ok: i64 = sqlx::query_scalar("select count(*) from memberships where org_id = cur_org() and active and role <> 'guest' and user_id = any($1)").bind(&who).fetch_one(&mut *tx.c).await?;
        if ok as usize != who.len() { return field("approver_ids", "Choose active members of this organisation"); }
        // Approvers must be able to read what they approve.
        sqlx::query("update agreements set approved_hash = $2, collaborator_ids = (select array_agg(distinct x) from unnest(collaborator_ids || $3) x) where id = $1").bind(id).bind(freeze::fingerprint(tx, a).await?).bind(&who).execute(&mut *tx.c).await?;
        sqlx::query("update approvals set deleted_at = now() where object_type = 'agreement' and object_id = $1 and deleted_at is null").bind(id).execute(&mut *tx.c).await?;
        for u in &who { sqlx::query("insert into approvals (object_type, object_id, approver_id, required, note) values ('agreement', $1, $2, true, $3)").bind(id).bind(u).bind(&b.note).execute(&mut *tx.c).await?; }
        set_status(tx, a, "pending_approval").await?;
        notify_at(tx, &who, Notice { kind: "approval", title: &format!("Please approve {}", a.name()), body: b.note.as_deref(), object_type: "agreement", object_id: id }, Some(&format!("/agreements/{id}"))).await?;
        evidence::append(tx, id, Entry { kind: "approval_requested", data: json!({"approver_ids": who}), ..Default::default() }).await.map(|_| ())
    }).await
}
async fn decide(ctx: Ctx, id: Uuid, yes: bool, note: Option<String>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let mut a = access::lock(&mut tx, id).await?;
    if a.status != "pending_approval" { return Err(Error::Conflict("Nobody is waiting for an approval".into())); }
    let status = if yes { "approved" } else { "rejected" };
    let n = sqlx::query("update approvals set status = $2, note = coalesce($3, note), decided_at = now() where object_type = 'agreement' and object_id = $1 and approver_id = cur_user() and status = 'pending' and deleted_at is null").bind(id).bind(status).bind(&note).execute(&mut *tx.c).await?.rows_affected();
    if n == 0 { return Err(Error::Forbidden("You weren't asked to approve this, or already answered".into())); }
    if yes && a.approved_hash != Some(freeze::fingerprint(&mut tx, &a).await?) { return Err(Error::Conflict("It changed since you were asked. Reject it so the owner can ask again.".into())); }
    evidence::append(&mut tx, id, Entry { kind: status, personal: &[("reason", note.as_deref())], ..Default::default() }).await?;
    let waiting: bool = sqlx::query_scalar("select exists (select 1 from approvals where object_type = 'agreement' and object_id = $1 and status = 'pending' and deleted_at is null)").bind(id).fetch_one(&mut *tx.c).await?;
    if !yes || !waiting { set_status(&mut tx, &mut a, if yes { "approved" } else { "draft" }).await?; }
    let me: String = sqlx::query_scalar("select name from users where id = cur_user()").fetch_one(&mut *tx.c).await?;
    access::tell_owner(&mut tx, &a, &format!("{me} {} {}", if yes { "approved" } else { "rejected" }, a.name()), note.as_deref()).await?;
    let v = super::plain::full(&mut tx, id).await?; tx.commit().await?; Ok(Json(v))
}
pub async fn approve_h(ctx: Ctx, Path(id): Path<Uuid>, Maybe(b): Maybe<Note>) -> Result<Json<Value>> { decide(ctx, id, true, b.note).await }
pub async fn reject_h(ctx: Ctx, Path(id): Path<Uuid>, Maybe(b): Maybe<Note>) -> Result<Json<Value>> { decide(ctx, id, false, b.note.or(b.reason)).await }

// ── while it is out ──

#[derive(Default, Deserialize)] #[serde(default)] pub struct Remind { recipient_id: Option<Uuid> }
pub async fn remind(tx: &mut Tx, a: &Agreement, only: Option<Uuid>) -> Result<usize> {
    access::need_out(a)?; let rs = access::recipients(tx, a.id).await?; let mut n = 0;
    for r in rs.iter().filter(|r| r.must_finish() && matches!(r.status.as_str(), "sent" | "viewed") && access::active(a, &rs, r) && only.is_none_or(|o| o == r.id)) {
        sqlx::query("update agreement_recipients set reminded_at = now(), reminders_sent = reminders_sent + 1 where id = $1").bind(r.id).execute(&mut *tx.c).await?;
        links::write(tx, a, r, Letter::Reminder).await?; evidence::append(tx, a.id, Entry { kind: "reminded", recipient: Some(r.id), ..Default::default() }).await?; n += 1;
    }
    Ok(n)
}
pub async fn remind_h(ctx: Ctx, Path(id): Path<Uuid>, Maybe(b): Maybe<Remind>) -> Result<Json<Value>> {
    ctx.app.limits.take("agreement_remind", &id.to_string(), 5, 3600)?;
    change(&ctx, id, async |tx, a| { if remind(tx, a, b.recipient_id).await? == 0 { return Err(Error::Conflict("Nobody is being waited for".into())); } Ok(()) }).await
}
/// Ends an agreement that people were asked to sign: links stop, the quote is free again, and everyone who knew hears it.
pub async fn stop(tx: &mut Tx, a: &mut Agreement, status: &str) -> Result<()> { set_status(tx, a, status).await?; release_quote(tx, a).await }
pub async fn void_h(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Note>) -> Result<Json<Value>> {
    change(&ctx, id, async |tx, a| {
        let Some(why) = b.reason.as_deref().map(str::trim).filter(|r| !r.is_empty()) else { return field("reason", "Say why it is voided") };
        if !(a.out() || matches!(a.status.as_str(), "pending_approval" | "approved")) { return Err(Error::Conflict(format!("This agreement is {}", a.status.replace('_', " ")))); }
        let was_out = a.out(); stop(tx, a, "voided").await?;
        evidence::append(tx, id, Entry { kind: "voided", personal: &[("reason", Some(why))], ..Default::default() }).await?;
        if was_out { for r in access::recipients(tx, id).await?.iter().filter(|r| r.sent_at.is_some()) { links::write(tx, a, r, Letter::Void).await?; } }
        Ok(())
    }).await
}
#[derive(Deserialize)] pub struct Extend { expires_at: Option<DateTime<Utc>> }
pub async fn extend_h(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Extend>) -> Result<Json<Value>> {
    change(&ctx, id, async |tx, a| {
        if !a.out() { return Err(Error::Conflict("Only agreements out for signature can be extended".into())); }
        if b.expires_at.is_some_and(|t| t <= Utc::now()) { return field("expires_at", "Pick a time in the future"); }
        sqlx::query("update agreements set expires_at = $2 where id = $1").bind(id).bind(b.expires_at).execute(&mut *tx.c).await?;
        evidence::append(tx, id, Entry { kind: "extended", data: json!({"from": a.expires_at, "to": b.expires_at}), ..Default::default() }).await?;
        announce(tx, a, "updated", json!({"changes": {"expires_at": {"from": a.expires_at, "to": b.expires_at}}})).await
    }).await
}
/// Back to draft. What people saw and signed stays in the versions and the evidence; everyone signs the new version.
pub async fn revise_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    change(&ctx, id, async |tx, a| {
        if matches!(a.status.as_str(), "draft" | "completed") { access::need_draft(a)?; return Err(Error::Conflict("This is a draft already".into())); }
        stop(tx, a, "draft").await?; links::revoke(tx, id, None).await?;
        sqlx::query("update approvals set deleted_at = now() where object_type = 'agreement' and object_id = $1 and deleted_at is null").bind(id).execute(&mut *tx.c).await?;
        sqlx::query("update agreement_recipients set status = 'waiting', sent_at = null, viewed_at = null, signed_at = null, declined_at = null, decline_reason = null, consent = null, signature = null, reminded_at = null, reminders_sent = 0 where agreement_id = $1").bind(id).execute(&mut *tx.c).await?;
        sqlx::query("update agreement_fields set value = null where agreement_id = $1").bind(id).execute(&mut *tx.c).await?;
        sqlx::query("delete from agreement_progress where recipient_id in (select id from agreement_recipients where agreement_id = $1)").bind(id).execute(&mut *tx.c).await?;
        // The old deadline has often passed, which would block sending again.
        sqlx::query("update agreements set approved_hash = null, expires_at = case when expires_at > now() then expires_at end where id = $1").bind(id).execute(&mut *tx.c).await?;
        evidence::append(tx, id, Entry { kind: "revised", data: json!({"version": a.version}), ..Default::default() }).await.map(|_| ())
    }).await
}

// ── one recipient ──

async fn pending(tx: &mut Tx, a: &Agreement, rid: Uuid) -> Result<Recipient> {
    access::need_out(a)?; let rs = access::recipients(tx, a.id).await?; let r = access::recipient(&rs, rid)?.clone();
    if r.finished() { return Err(Error::Conflict(format!("{} has finished", r.name))); } Ok(r)
}
/// Replaces the person's links. Whoever asks for a link could sign with it, so it is written down.
pub async fn link_h(ctx: Ctx, Path((id, rid)): Path<(Uuid, Uuid)>) -> Result<Json<Value>> { fresh(ctx, id, rid, "sign").await }
pub async fn in_person_h(ctx: Ctx, Path((id, rid)): Path<(Uuid, Uuid)>) -> Result<Json<Value>> { fresh(ctx, id, rid, "in_person").await }
async fn fresh(ctx: Ctx, id: Uuid, rid: Uuid, kind: &str) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let a = access::edit(&mut tx, id).await?; let r = pending(&mut tx, &a, rid).await?;
    let here = kind == "in_person"; let rs = access::recipients(&mut tx, id).await?;
    if here && !access::active(&a, &rs, &r) { return Err(Error::Conflict("It isn't this person's turn yet".into())); }
    links::revoke(&mut tx, id, Some(rid)).await?;
    let url = links::issue(&mut tx, &r, kind, here.then_some(30)).await?;
    evidence::append(&mut tx, id, Entry { kind: if here { "in_person_started" } else { "link_created" }, recipient: Some(rid), ..Default::default() }).await?;
    tx.commit().await?; Ok(Json(json!({"url": url, "expires_in_minutes": here.then_some(30)})))
}
/// A member's own link, from inside Keystead. They are signed in, which is why no mail is needed; codes still apply.
pub async fn my_link_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let url = own_link(&mut tx, id, ctx.user, None).await?; tx.commit().await?; Ok(Json(json!({"url": url})))
}
/// `email` is given only for someone whose address an invitation has proved.
pub async fn own_link(tx: &mut Tx, id: Uuid, user: Uuid, email: Option<&str>) -> Result<String> {
    let a = access::lock(tx, id).await?; let rs = access::recipients(tx, id).await?;
    let me = |r: &Recipient| r.user_id == Some(user) || r.user_id.is_none() && matches!((r.email.as_deref(), email), (Some(a), Some(b)) if a.eq_ignore_ascii_case(b));
    let Some(r) = rs.iter().filter(|r| me(r) && (a.status == "completed" || r.sent_at.is_some())).min_by_key(|r| (r.finished(), !access::active(&a, &rs, r))) else { return Err(Error::Forbidden("You aren't asked to sign this".into())) };
    links::issue(tx, r, "sign", Some(60)).await
}
#[derive(Deserialize)] pub struct Person { pub name: String, pub email: String, #[serde(default)] pub reason: Option<String> }
/// Someone else signs instead. The old link stops at once and nothing the first person typed is passed on.
pub async fn replace(tx: &mut Tx, a: &Agreement, r: &Recipient, p: &Person, kind: &str) -> Result<()> {
    let (name, email) = (p.name.trim(), p.email.trim());
    if name.is_empty() || name.len() > 200 || name.chars().any(char::is_control) { return field("name", "Enter their name"); }
    if !crate::auth::valid_email(email) { return field("email", "Enter a valid email address"); }
    if r.email.as_deref().is_some_and(|e| e.eq_ignore_ascii_case(email)) { return field("email", "That is the same address"); }
    links::revoke(tx, a.id, Some(r.id)).await?;
    evidence::append(tx, a.id, Entry { kind, recipient: Some(r.id), data: json!({}), personal: &[("name", Some(name)), ("email", Some(email)), ("previous_name", Some(&r.name)), ("previous_email", r.email.as_deref()), ("reason", p.reason.as_deref())] }).await?;
    sqlx::query("delete from agreement_progress where recipient_id = $1").bind(r.id).execute(&mut *tx.c).await?;
    sqlx::query("update agreement_recipients set name = $2, email = $3, phone = null, contact_id = null, user_id = null, consent = null, viewed_at = null, sent_at = null, status = 'waiting', reminded_at = null, reminders_sent = 0 where id = $1").bind(r.id).bind(name).bind(email).execute(&mut *tx.c).await?;
    activate(tx, a, false).await
}
pub async fn reassign_h(ctx: Ctx, Path((id, rid)): Path<(Uuid, Uuid)>, Json(b): Json<Person>) -> Result<Json<Value>> {
    change(&ctx, id, async |tx, a| {
        let r = pending(tx, a, rid).await?;
        if matches!(r.auth.as_str(), "account" | "sms_code") { return Err(Error::Conflict("This person proves who they are with their own account or phone. Revise the agreement to name someone else.".into())); }
        replace(tx, a, &r, &b, "reassigned").await
    }).await
}
