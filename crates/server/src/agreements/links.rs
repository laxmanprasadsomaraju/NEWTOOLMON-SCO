//! Personal links. A token is shown once, in the mail or to whoever asked for it; the database only has its hash.
use super::{access::{Agreement, Recipient}, texts::text};
use crate::{ctx::{Tx, hash_token, new_token}, error::Result, platform::mail::{self, Mail}};
use uuid::Uuid;

/// A new link for one person. Earlier ones keep working unless they are revoked.
pub async fn issue(tx: &mut Tx, r: &Recipient, kind: &str, minutes: Option<i32>) -> Result<String> {
    let token = new_token("sg_");
    sqlx::query("insert into agreement_links (agreement_id, recipient_id, token_hash, kind, host_id, expires_at) values ($1,$2,$3,$4,$5, now() + make_interval(mins => $6))").bind(r.agreement_id).bind(r.id).bind(hash_token(&token)).bind(kind).bind(tx.who.user).bind(minutes).execute(&mut *tx.c).await?;
    Ok(mail::absolute(&format!("/sign/{token}")))
}
pub async fn revoke(tx: &mut Tx, agreement: Uuid, recipient: Option<Uuid>) -> Result<()> {
    sqlx::query("update agreement_links set revoked_at = now(), grant_hash = null where agreement_id = $1 and ($2::uuid is null or recipient_id = $2) and revoked_at is null").bind(agreement).bind(recipient).execute(&mut *tx.c).await?; Ok(())
}

pub enum Letter<'a> { Request { subject: Option<&'a str>, message: Option<&'a str> }, Reminder, Done, Void }
/// Queues a mail in the recipient's language. Mail with a link is hidden from admins and erased once sent.
pub async fn write(tx: &mut Tx, a: &Agreement, r: &Recipient, letter: Letter<'_>) -> Result<()> {
    let Some(to) = r.email.as_deref().filter(|e| !e.is_empty()) else { return Ok(()) };
    let (org, sender) = names(tx, a).await?; let l = r.lang(a);
    let vars: &[(&str, &str)] = &[("org", &org), ("sender", &sender), ("title", &a.title)]; let t = |k: &str| text(l, k, vars);
    let until = a.expires_at.filter(|_| a.out()).map(|d| text(l, "until", &[("date", &format!("{} UTC", d.format("%Y-%m-%d %H:%M")))]));
    let (subject, body, button) = match letter {
        Letter::Request { subject, message } => {
            let reads = !r.must_finish(); let k = if reads { "view" } else { "request" };
            let said = message.or(a.message.as_deref()).map(str::trim).filter(|m| !m.is_empty()).map(str::to_string);
            (subject.or(a.subject.as_deref()).map(str::trim).filter(|s| !s.is_empty()).map_or_else(|| t(&format!("{k}_subject")), str::to_string),
             [Some(t(&format!("{k}_body"))), said, until.filter(|_| !reads), Some(t("personal"))].into_iter().flatten().collect::<Vec<_>>().join("\n\n"), Some("open"))
        }
        Letter::Reminder => (t("reminder_subject"), [Some(t("reminder_body")), until, Some(t("personal"))].into_iter().flatten().collect::<Vec<_>>().join("\n\n"), Some("open")),
        Letter::Done => (t("done_subject"), format!("{}\n\n{}", t("done_body"), t("personal")), Some("copy")),
        Letter::Void => (t("void_subject"), t("void_body"), None),
    };
    let url = match button { Some(_) => Some(issue(tx, r, "sign", None).await?), None => None };
    let label = button.map(t);
    mail::queue(tx, Mail { to, table: None, subject: &subject, heading: &subject, body: &body, button: label.as_deref().zip(url.as_deref()), sensitive: url.is_some(), related: Some(("agreement", a.id)), purpose: mail::Purpose::Transactional, ..Default::default() }).await?;
    Ok(())
}
/// (organisation, whoever sends).
pub async fn names(tx: &mut Tx, a: &Agreement) -> Result<(String, String)> {
    let (org, sender): (String, Option<String>) = sqlx::query_as("select name, (select name from users where id = $1) from orgs where id = cur_org()").bind(a.owner_id.or(a.created_by)).fetch_one(&mut *tx.c).await?;
    let sender = sender.unwrap_or_else(|| org.clone()); Ok((org, sender))
}
