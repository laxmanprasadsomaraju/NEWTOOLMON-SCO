//! Answering a request: carried out or refused by an admin, and the person told how it ended.
use super::{erase, person::Person, restrict};
use crate::{ctx::{Tx, hash_token, new_token}, error::{Error, Result, field, not_found}, platform::{self, mail::{self, Mail, Purpose}}};
use serde_json::{Map, Value, json};
use uuid::Uuid;

/// How long the person can download their copy.
const COPY_DAYS: i32 = 30;

/// Rules for requests entered or changed by an admin. The due date follows the place until someone sets it.
pub async fn before_write(tx: &mut Tx, b: &mut Map<String, Value>, old: Option<&Value>) -> Result<()> {
    if let Some(e) = b.get_mut("subject_email").filter(|e| !e.is_null()) {
        let v = e.as_str().unwrap_or("").trim().to_lowercase();
        if !crate::auth::valid_email(&v) { return field("subject_email", "Enter a valid email address"); }
        *e = v.into();
    }
    if let Some(p) = b.get("place").and_then(Value::as_str).filter(|p| !p.is_empty()) { super::places::known("place", p)?; }
    if old.is_none() && b.get("received_on").is_none_or(Value::is_null) { b.insert("received_on".into(), json!(platform::local_day(tx).await?.1)); }
    if b.get("due_date").is_none_or(Value::is_null) && (old.is_none() || b.contains_key("due_date") || b.contains_key("place") || b.contains_key("received_on")) {
        let now = |k: &str| b.get(k).or_else(|| old.and_then(|o| o.get(k))).and_then(Value::as_str).map(str::to_string);
        let received = now("received_on").and_then(|d| d.parse().ok()).ok_or_else(|| Error::Field { field: "received_on".into(), message: "Enter a date".into() })?;
        b.insert("due_date".into(), json!(super::places::due(received, now("place").as_deref())));
    }
    Ok(())
}

#[derive(sqlx::FromRow)] struct Request { kind: String, status: String, subject_email: Option<String> }
async fn open(tx: &mut Tx, id: Uuid) -> Result<(String, String)> {
    let r: Request = sqlx::query_as("select kind, status, subject_email from privacy_requests where id = $1 and deleted_at is null for update").bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Request"))?;
    if r.status != "open" { return Err(Error::Conflict(if r.status == "unconfirmed" { "The person hasn't confirmed their address yet" } else { "This request is already answered" }.into())); }
    Ok((r.kind, r.subject_email.ok_or_else(|| Error::Conflict("The address was erased".into()))?))
}
async fn close(tx: &mut Tx, id: Uuid, status: &str, note: Option<&str>) -> Result<()> {
    sqlx::query("update privacy_requests set status = $2, decision = $3, completed_at = now() where id = $1").bind(id).bind(status).bind(note).execute(&mut *tx.c).await?;
    platform::audit(tx, if status == "done" { "completed" } else { "refused" }, "privacy_request", id, "", json!({})).await?;
    Ok(())
}
/// A link to the status page. Only its hash is stored, so each mail gets its own.
async fn link(tx: &mut Tx, id: Uuid, email: &str) -> Result<String> {
    let token = new_token("");
    sqlx::query("insert into privacy_codes (request_id, email, email_hash, tokens) values ($1, $2, '', array[$3]) on conflict (request_id) do update set tokens = privacy_codes.tokens || excluded.tokens").bind(id).bind(email).bind(hash_token(&token)).execute(&mut *tx.c).await?;
    let slug: String = sqlx::query_scalar("select slug from orgs where id = cur_org()").fetch_one(&mut *tx.c).await?;
    Ok(mail::absolute(&format!("/privacy/{slug}?request={token}")))
}
async fn tell(tx: &mut Tx, email: &str, body: &str, button: Option<(&str, &str)>) -> Result<()> {
    let org: String = sqlx::query_scalar("select name from orgs where id = cur_org()").fetch_one(&mut *tx.c).await?;
    mail::queue(tx, Mail { to: email, table: None, subject: &format!("Your privacy request to {org}"), heading: "Your privacy request", body, button, sensitive: true, forget: true, purpose: Purpose::Essential, related: None }).await?;
    Ok(())
}

pub async fn carry_out(tx: &mut Tx, id: Uuid, confirm: bool, note: Option<&str>) -> Result<Value> {
    let (kind, email) = open(tx, id).await?;
    let note = note.map(str::trim).filter(|n| !n.is_empty());
    let extra = note.map(|n| format!("\n\n{n}")).unwrap_or_default();
    let mut out = json!({});
    match kind.as_str() {
        "access" | "export" | "portability" => {
            let url = link(tx, id, &email).await?;
            sqlx::query("update privacy_requests set copy_until = now() + make_interval(days => $2) where id = $1").bind(id).bind(COPY_DAYS).execute(&mut *tx.c).await?;
            tell(tx, &email, &format!("A copy of your data is ready. You can download it for {COPY_DAYS} days. We send a new code to this address before it opens.{extra}"), Some(("Get your data", &url))).await?;
        }
        "erase" => {
            if !confirm { return field("confirm", "Erasing can't be undone. Look at the preview, then send confirm: true"); }
            let p = Person::by_email(tx, &email).await?;
            let r = erase::erase(tx, &p).await?;
            let kept = if r.stays.is_empty() { String::new() } else { format!("\n\nSome records stay: {}.", r.stays.iter().map(|s| { let until = s.until.map(|d| format!(" until {d}")).unwrap_or_default(); format!("{}{until}", s.what.to_lowercase()) }).collect::<Vec<_>>().join(", ")) };
            tell(tx, &email, &format!("Your data was erased.{kept}{extra}"), None).await?;
            out = json!(r);
        }
        "restrict" => {
            let p = Person::by_email(tx, &email).await?;
            out = restrict::restrict(tx, &p, &email, Some(id), note).await?;
            tell(tx, &email, &format!("We keep your data but no longer use or change it.{extra}"), None).await?;
        }
        "object" | "withdraw" => {
            restrict::suppress(tx, &email, if kind == "object" { "objected" } else { "withdrawn" }).await?;
            tell(tx, &email, &format!("We won't send you any more messages, apart from those about something you take part in, such as an invoice.{extra}"), None).await?;
        }
        _ => {
            if note.is_none() { return field("note", "Say what was corrected; the person gets this text"); }
            tell(tx, &email, &format!("Your data was corrected.{extra}"), None).await?;
        }
    }
    close(tx, id, "done", note).await?;
    Ok(out)
}
pub async fn refuse(tx: &mut Tx, id: Uuid, reason: &str) -> Result<()> {
    let (_, email) = open(tx, id).await?;
    if reason.trim().is_empty() { return field("reason", "Say why; the person gets this text"); }
    tell(tx, &email, &format!("We can't do what you asked, for this reason:\n\n{}\n\nIf you disagree, reply to the organisation or contact the data protection authority where you live.", reason.trim()), None).await?;
    close(tx, id, "refused", Some(reason.trim())).await
}
