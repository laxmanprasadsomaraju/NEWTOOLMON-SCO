//! Outgoing email: a queue written in the same transaction as its cause, and the worker that drains it over SMTP.
use crate::{ctx::{App, Tx}, error::Result};
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor, message::{Mailbox, MultiPart}};
use uuid::Uuid;

/// Where links in mail point. Set once at start-up; mail is queued from places that only hold a transaction.
pub static PUBLIC_URL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
pub fn absolute(path: &str) -> String { format!("{}{path}", PUBLIC_URL.get().map(|u| u.trim_end_matches('/')).unwrap_or("")) }

/// Why a message is sent, which decides whether someone who objected still gets it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Purpose { /** Codes and account security: always goes out. */ Essential, /** About something the person is part of: an invitation, an invoice. */ Transactional, #[default] Other }
impl Purpose { pub fn key(self) -> &'static str { match self { Self::Essential => "essential", Self::Transactional => "transactional", Self::Other => "other" } } }

/// Columns, each with whether it holds numbers, and the rows.
pub type Table = (Vec<(String, bool)>, Vec<Vec<String>>);
#[derive(Default)]
pub struct Mail<'a> {
    pub to: &'a str, pub subject: &'a str, pub heading: &'a str, pub body: &'a str, pub button: Option<(&'a str, &'a str)>,
    /// Column headings (and whether they hold figures) with rows, shown under the text.
    pub table: Option<Table>,
    /// Contains a link that signs someone in: hidden from admins and erased once sent.
    pub sensitive: bool, pub related: Option<(&'a str, Uuid)>,
    pub purpose: Purpose,
    /// The row itself goes once the message has left: nobody needs to look it up later.
    pub forget: bool,
}

pub fn escape(s: &str) -> String { s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;") }

fn html(m: &Mail<'_>) -> String {
    let paragraphs: String = m.body.split("\n\n").map(|p| format!("<p style=\"margin:0 0 16px\">{}</p>", escape(p.trim()).replace('\n', "<br>"))).collect();
    let side = |n: bool| if n { "right" } else { "left" };
    let table = m.table.as_ref().map(|(h, rows)| format!("<table width=\"100%\" style=\"border-collapse:collapse;font-size:13px;margin:0 0 16px\"><tr>{}</tr>{}</table>", h.iter().map(|(t, n)| format!("<th style=\"text-align:{};padding:6px 8px;border-bottom:2px solid #d9d9e0\">{}</th>", side(*n), escape(t))).collect::<String>(),
        rows.iter().map(|r| format!("<tr>{}</tr>", r.iter().zip(h).map(|(c, (_, n))| format!("<td style=\"text-align:{};padding:6px 8px;border-bottom:1px solid #e8e8ec\">{}</td>", side(*n), escape(c))).collect::<String>())).collect::<String>())).unwrap_or_default();
    let paragraphs = paragraphs + &table;
    let button = m.button.map(|(label, url)| format!("<p style=\"margin:24px 0\"><a href=\"{}\" style=\"background:#5b5bd6;color:#ffffff;text-decoration:none;padding:12px 20px;border-radius:8px;font-weight:600;display:inline-block\">{}</a></p>", escape(url), escape(label))).unwrap_or_default();
    format!("<!doctype html><html><body style=\"margin:0;background:#f7f7f8;padding:32px 16px;font:15px/1.6 -apple-system,'Segoe UI',Roboto,Helvetica,Arial,sans-serif;color:#1c2024\"><table role=\"presentation\" align=\"center\" width=\"100%\" style=\"max-width:560px;background:#ffffff;border:1px solid #e6e6ea;border-radius:12px\"><tr><td style=\"padding:32px\"><h1 style=\"margin:0 0 16px;font-size:20px;line-height:1.35\">{}</h1>{paragraphs}{button}</td></tr></table></body></html>", escape(m.heading))
}
fn text(m: &Mail<'_>) -> String {
    let button = m.button.map(|(label, url)| format!("\n\n{label}: {url}")).unwrap_or_default();
    let table = m.table.as_ref().map(|(h, rows)| format!("\n\n{}\n{}", h.iter().map(|x| x.0.as_str()).collect::<Vec<_>>().join(" | "), rows.iter().map(|r| r.join(" | ")).collect::<Vec<_>>().join("\n"))).unwrap_or_default();
    format!("{}\n\n{}{table}{button}\n", m.heading, m.body)
}

pub async fn queue(tx: &mut Tx, m: Mail<'_>) -> Result<Uuid> {
    let subject: String = m.subject.chars().map(|c| if c.is_control() { ' ' } else { c }).take(250).collect();
    store(tx, &m, &subject, &text(&m), Some(&html(&m))).await
}
/// The only way into the outbox. An address that may not be written to leaves a note of that, without the message.
pub async fn store(tx: &mut Tx, m: &Mail<'_>, subject: &str, body: &str, html: Option<&str>) -> Result<Uuid> {
    let blocked: Option<String> = sqlx::query_scalar("select mail_blocked($1, $2)").bind(m.to).bind(m.purpose.key()).fetch_one(&mut *tx.c).await?;
    let (body, html) = if blocked.is_some() { ("", None) } else { (body, html) };
    Ok(sqlx::query_scalar("insert into email_outbox (to_email, subject, body_text, body_html, sensitive, related_type, related_id, purpose, forget, status, error) values ($1,$2,$3,$4,$5,$6,$7,$8,$9,case when $10::text is null then 'queued' else 'suppressed' end,$10) returning id")
        .bind(m.to).bind(subject).bind(body).bind(html).bind(m.sensitive).bind(m.related.map(|r| r.0)).bind(m.related.map(|r| r.1)).bind(m.purpose.key()).bind(m.forget).bind(blocked).fetch_one(&mut *tx.c).await?)
}

const MAX_ATTEMPTS: i32 = 8;
/// Sends what is due. Without SMTP configured, mail waits in the queue where admins can see it.
pub async fn run_due(app: &App) -> Result<usize> {
    let Some(url) = &app.cfg.smtp_url else { return Ok(0) };
    let smtp = AsyncSmtpTransport::<Tokio1Executor>::from_url(url).map_err(anyhow::Error::from)?.timeout(Some(std::time::Duration::from_secs(20))).build();
    let mut sent = 0;
    loop {
        // Claiming moves the next attempt forward, so a crash mid-send leads to a retry rather than a lost mail.
        type Row = (Uuid, String, String, String, Option<String>, i32, bool);
        let mut c = Tx::all_orgs(&app.pool).await?;
        // A notification nobody could be sent for a week is noise, not news.
        sqlx::query("update email_outbox set status = 'expired' where status = 'queued' and created_at < now() - interval '7 days'").execute(&mut *c).await?;
        sqlx::query("delete from email_outbox where forget and status in ('expired','failed') and created_at < now() - interval '7 days'").execute(&mut *c).await?;
        // Someone may have objected since the message was queued.
        sqlx::query("update email_outbox set status = 'suppressed', body_text = '', body_html = null, error = mail_blocked(to_email, purpose, org_id) where status = 'queued' and next_attempt_at <= now() and mail_blocked(to_email, purpose, org_id) is not null").execute(&mut *c).await?;
        let batch: Vec<Row> = sqlx::query_as("update email_outbox set attempts = attempts + 1, next_attempt_at = now() + interval '2 minutes' where id in
            (select id from email_outbox where status = 'queued' and next_attempt_at <= now() order by next_attempt_at limit 20 for update skip locked) returning id, to_email, subject, body_text, body_html, attempts, sensitive").fetch_all(&mut *c).await?;
        c.commit().await?;
        if batch.is_empty() { return Ok(sent); }
        for (id, to, subject, body, body_html, attempts, sensitive) in batch {
            let result = match build(&app.cfg.mail_from, &to, subject, body, body_html) { Ok(m) => smtp.send(m).await.map(|_| ()).map_err(|e| (e.is_permanent(), e.to_string())), Err(e) => Err((true, e.to_string())) };
            let mut c = Tx::all_orgs(&app.pool).await?;
            match result {
                Ok(()) => { sent += 1; sqlx::query("update email_outbox set status = 'sent', sent_at = now(), error = null, body_text = case when $2 then '' else body_text end, body_html = case when $2 then null else body_html end where id = $1").bind(id).bind(sensitive).execute(&mut *c).await?; sqlx::query("delete from email_outbox where id = $1 and forget").bind(id).execute(&mut *c).await?; }
                Err((permanent, e)) => { sqlx::query("update email_outbox set status = case when $2 then 'failed' else 'queued' end, error = $3, next_attempt_at = now() + make_interval(secs => $4) where id = $1").bind(id).bind(permanent || attempts >= MAX_ATTEMPTS).bind(e).bind(backoff(attempts)).execute(&mut *c).await?; }
            }
            c.commit().await?;
        }
    }
}
/// 30 s, 1 min, 2 min … doubling per attempt.
pub fn backoff(attempts: i32) -> f64 { 30.0 * 2f64.powi(attempts.clamp(1, 12) - 1) }
fn build(from: &str, to: &str, subject: String, body: String, html: Option<String>) -> anyhow::Result<Message> {
    let b = Message::builder().from(from.parse::<Mailbox>()?).to(to.parse::<Mailbox>()?).subject(subject);
    Ok(match html { Some(h) => b.multipart(MultiPart::alternative_plain_html(body, h))?, None => b.body(body)? })
}

pub async fn run_loop(app: App) {
    loop {
        if let Err(e) = run_due(&app).await { tracing::error!(error = ?e, "email worker"); }
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn templates_escape_user_text() {
        let m = Mail { heading: "<b>Hi</b>", body: "a & b\n\n<script>", button: Some(("Open", "https://x.test/?a=1&b=\"")), ..Default::default() };
        let h = html(&m);
        assert!(!h.contains("<script>") && !h.contains("<b>Hi") && h.contains("a &amp; b") && h.contains("a=1&amp;b=&quot;"));
        assert!(text(&m).contains("Open: https://x.test/"));
        assert_eq!((backoff(1), backoff(3)), (30.0, 120.0));
    }
}
