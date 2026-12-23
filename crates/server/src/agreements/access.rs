//! The agreement row and its recipients: loading, locking and who may change them. Who may *see* them is decided by the
//! database (`readers` policies in 0006), so nothing here filters rows.
use crate::{ctx::Tx, error::{Error, Result, not_found}};
use chrono::{DateTime, Utc};
use keystead_core::caps::{Access, Module};
use serde_json::Value;
use uuid::Uuid;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Agreement {
    pub id: Uuid, pub kind: String, pub title: String, pub number: Option<String>, pub status: String, pub visibility: String, pub format: String, pub content: Value, pub variables: Value,
    pub file_id: Option<Uuid>, pub template_id: Option<Uuid>, pub company_id: Option<Uuid>, pub contact_id: Option<Uuid>, pub deal_id: Option<Uuid>, pub project_id: Option<Uuid>, pub document_id: Option<Uuid>,
    pub owner_id: Option<Uuid>, pub collaborator_ids: Vec<Uuid>, pub created_by: Option<Uuid>, pub ordered: bool, pub expires_at: Option<DateTime<Utc>>, pub reminders: Value,
    pub subject: Option<String>, pub message: Option<String>, pub redirect_url: Option<String>, pub kickoff: Value, pub document_type: String, pub governing_law: Option<String>, pub language: String,
    pub signature_level: String, pub provider_id: Option<Uuid>, pub level_achieved: Option<String>, pub level_declared_by: Option<String>, pub version: i32, pub content_hash: Option<String>, pub approved_hash: Option<String>,
    pub signed_file_id: Option<Uuid>, pub certificate_file_id: Option<Uuid>, pub sent_at: Option<DateTime<Utc>>, pub completed_at: Option<DateTime<Utc>>,
}
impl Agreement {
    /// Out for signature.
    pub fn out(&self) -> bool { matches!(self.status.as_str(), "sent" | "viewed" | "partially_signed") }
    /// Past its deadline, whether or not the worker has noticed yet.
    pub fn overdue(&self) -> bool { self.out() && self.expires_at.is_some_and(|t| t <= Utc::now()) }
    pub fn name(&self) -> String { match &self.number { Some(n) => format!("{} ({n})", self.title), None => self.title.clone() } }
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Recipient {
    pub id: Uuid, pub agreement_id: Uuid, pub role: String, pub role_key: Option<String>, pub name: String, pub email: Option<String>, pub phone: Option<String>, pub contact_id: Option<Uuid>, pub user_id: Option<Uuid>,
    pub sign_order: i32, pub auth: String, pub country: Option<String>, pub language: Option<String>, pub meaning: String, pub consent: Option<Value>, pub signature: Option<Value>, pub status: String,
    pub sent_at: Option<DateTime<Utc>>, pub viewed_at: Option<DateTime<Utc>>, pub signed_at: Option<DateTime<Utc>>, pub declined_at: Option<DateTime<Utc>>, pub decline_reason: Option<String>, pub reminded_at: Option<DateTime<Utc>>, pub reminders_sent: i32,
}
impl Recipient {
    /// The agreement waits for this person.
    pub fn must_finish(&self) -> bool { matches!(self.role.as_str(), "signer" | "approver") }
    pub fn finished(&self) -> bool { self.status == "signed" }
    pub fn lang<'a>(&'a self, a: &'a Agreement) -> &'a str { self.language.as_deref().filter(|l| !l.is_empty()).unwrap_or(&a.language) }
}

pub async fn load(tx: &mut Tx, id: Uuid) -> Result<Agreement> {
    tx.who.need(Module::Agreements, Access::Read)?;
    sqlx::query_as("select * from agreements where id = $1 and deleted_at is null").bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("agreement"))
}
/// Locks the agreement until the transaction ends. Everything that changes its state goes through here first, before any
/// other lock, so people finishing at the same moment are handled one after the other.
pub async fn lock(tx: &mut Tx, id: Uuid) -> Result<Agreement> {
    tx.who.need(Module::Agreements, Access::Read)?;
    sqlx::query_as("select * from agreements where id = $1 and deleted_at is null for update").bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("agreement"))
}
/// Locked, and the caller may change it.
pub async fn edit(tx: &mut Tx, id: Uuid) -> Result<Agreement> { let a = lock(tx, id).await?; need_change(tx, &a)?; Ok(a) }

/// Being asked to sign lets someone read an agreement, not run it.
pub fn may_change(tx: &Tx, a: &Agreement) -> bool {
    let me = tx.who.user;
    tx.who.can(Module::Agreements, Access::Write) && (tx.who.manages() || a.visibility == "team" || (me.is_some() && (a.owner_id == me || a.created_by == me)) || me.is_some_and(|m| a.collaborator_ids.contains(&m)))
}
pub fn need_change(tx: &Tx, a: &Agreement) -> Result<()> {
    tx.who.need(Module::Agreements, Access::Write)?;
    if may_change(tx, a) { Ok(()) } else { Err(Error::Forbidden("Only the owner, collaborators and managers can change this agreement".into())) }
}
pub fn need_draft(a: &Agreement) -> Result<()> {
    match a.status.as_str() {
        "draft" => Ok(()),
        "completed" => Err(Error::Conflict("This agreement is signed and can't be changed. Duplicate it to start a new one.".into())),
        s => Err(Error::Conflict(format!("This agreement is {}. Revise it to change it.", s.replace('_', " ")))),
    }
}
pub fn need_out(a: &Agreement) -> Result<()> { if a.out() && !a.overdue() { Ok(()) } else { Err(Error::Conflict(format!("This agreement is {}, not out for signature", if a.overdue() { "expired".into() } else { a.status.replace('_', " ") }))) } }

pub async fn recipients(tx: &mut Tx, id: Uuid) -> Result<Vec<Recipient>> { Ok(sqlx::query_as("select * from agreement_recipients where agreement_id = $1 and deleted_at is null order by sign_order, position, created_at, id").bind(id).fetch_all(&mut *tx.c).await?) }
pub fn recipient(rs: &[Recipient], id: Uuid) -> Result<&Recipient> { rs.iter().find(|r| r.id == id).ok_or_else(|| not_found("recipient")) }
/// The order group whose turn it is. `None` when everyone is done.
pub fn turn(rs: &[Recipient]) -> Option<i32> { rs.iter().filter(|r| r.must_finish() && !r.finished()).map(|r| r.sign_order).min() }
/// Whether this person's turn has come. Without an order that is always so.
pub fn active(a: &Agreement, rs: &[Recipient], r: &Recipient) -> bool { !a.ordered || turn(rs).is_none_or(|t| r.sign_order <= t) }

/// Moves the agreement to a new status and tells the rest of the system.
pub async fn set_status(tx: &mut Tx, a: &mut Agreement, status: &str) -> Result<()> {
    if a.status == status { return Ok(()); }
    sqlx::query("update agreements set status = $2 where id = $1").bind(a.id).bind(status).execute(&mut *tx.c).await?;
    let from = std::mem::replace(&mut a.status, status.into());
    crate::events::emit(tx, crate::events::Ev { verb: "updated", object_type: "agreement", object_id: a.id, board_id: None, title: Some(&a.title), data: serde_json::json!({"changes": {"status": {"from": from, "to": status}}}) }).await?;
    Ok(())
}
/// Something worth an entry in the activity feed besides a change of status. Never carries signers' answers.
pub async fn announce(tx: &mut Tx, a: &Agreement, verb: &str, data: Value) -> Result<()> {
    crate::events::emit(tx, crate::events::Ev { verb, object_type: "agreement", object_id: a.id, board_id: None, title: Some(&a.title), data }).await.map(|_| ())
}
pub async fn tell_owner(tx: &mut Tx, a: &Agreement, title: &str, body: Option<&str>) -> Result<()> {
    let Some(o) = a.owner_id.or(a.created_by) else { return Ok(()) };
    crate::business::util::notify(tx, o, "decision", title, body, ("agreement", a.id), &format!("/agreements/{}", a.id)).await
}
