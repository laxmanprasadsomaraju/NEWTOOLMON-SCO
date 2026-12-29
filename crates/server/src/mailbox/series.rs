//! Email series: mails that follow each other to one contact, a few working days apart, from the mailbox of whoever started
//! them. An answer ends it. Agents may write series; only a person starts one, because it writes to outsiders in their name.
use super::{About, Mailbox, open, provider::{self, Draft}, put_down};
use crate::{auth::valid_email, crud, ctx::{App, Ctx, Tx, Who}, error::{Error, Result, bad, field, not_found}, platform::{self, delivery, mail::absolute, notify}};
use axum::{Json, Router, extract::{Path, Query}, http::StatusCode, routing::{get, post}};
use chrono::{DateTime, Utc};
use keystead_core::caps::{Access, Module};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

/// As many as go out of one mailbox in a day. Providers block mailboxes that send much more.
const A_DAY: i64 = 100;
const WORDS: [&str; 6] = ["first_name", "last_name", "name", "company", "deal", "my_name"];

pub fn routes() -> Router<App> {
    Router::new().route("/email-series", get(list).post(add)).route("/email-series/{id}", get(one).put(change).delete(remove)).route("/email-series/{id}/start", post(start))
        .route("/email-series/runs", get(runs)).route("/email-series/runs/{id}/stop", post(stop)).route("/email-series/runs/{id}/resume", post(resume))
}

#[derive(Debug, Clone, Serialize, Deserialize)] #[serde(deny_unknown_fields)]
struct Step { /** Working days after the one before. */ #[serde(default)] days: i32, /** Without one it answers the mail before. */ #[serde(default)] subject: String, text: String }
#[derive(Deserialize)] #[serde(deny_unknown_fields)]
struct In { name: String, #[serde(default)] note: Option<String>, steps: Vec<Step>, #[serde(default)] send_at: Option<String>, #[serde(default)] paused: bool, #[serde(default)] agreed_only: bool }

/// The words in braces that a text uses.
fn words(s: &str) -> std::result::Result<Vec<&str>, String> {
    let mut out = vec![]; let mut rest = s;
    while let Some(a) = rest.find('{') { let Some(b) = rest[a..].find('}') else { break }; let w = &rest[a + 1..a + b]; if !WORDS.contains(&w) { return Err(format!("{{{w}}} means nothing here. Use {}", WORDS.map(|w| format!("{{{w}}}")).join(", "))); } out.push(w); rest = &rest[a + b + 1..]; }
    Ok(out)
}
fn fill(s: &str, v: &Value) -> String { WORDS.iter().fold(s.to_string(), |s, w| if s.contains('{') { s.replace(&format!("{{{w}}}"), &v[*w].as_str().unwrap_or("").replace('{', "(")) } else { s }) }

fn tidy(b: In) -> Result<(In, chrono::NaiveTime)> {
    let name = b.name.trim().to_string(); if name.is_empty() || name.chars().count() > 120 { return field("name", "Enter a name of up to 120 characters"); }
    if b.steps.is_empty() || b.steps.len() > 12 { return field("steps", "A series has 1 to 12 mails"); }
    let mut steps = vec![];
    for (i, s) in b.steps.into_iter().enumerate() {
        let subject = s.subject.split_whitespace().collect::<Vec<_>>().join(" "); let n = i + 1;
        if subject.is_empty() && i == 0 { return field("steps", "The first mail needs a subject"); }
        if subject.chars().count() > 200 { return field("steps", format!("The subject of mail {n} is too long")); }
        if s.text.trim().is_empty() || s.text.chars().count() > 20_000 { return field("steps", format!("Write the text of mail {n}, up to 20,000 characters")); }
        if !(0..=90).contains(&s.days) || i > 0 && s.days == 0 { return field("steps", format!("Mail {n} needs 1 to 90 working days after the one before")); }
        for t in [&subject, &s.text] { if let Err(e) = words(t) { return field("steps", format!("Mail {n}: {e}")); } }
        steps.push(Step { days: s.days, subject, text: s.text.trim().replace('\0', "") });
    }
    let at = match b.send_at.as_deref() { None => chrono::NaiveTime::from_hms_opt(9, 0, 0), Some(t) => ["%H:%M", "%H:%M:%S"].iter().find_map(|f| chrono::NaiveTime::parse_from_str(t, f).ok()) }; let Some(at) = at else { return field("send_at", "Enter a time like 09:00") };
    let note = b.note.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()); if note.as_ref().is_some_and(|n| n.chars().count() > 2000) { return field("note", "Up to 2,000 characters"); }
    Ok((In { name, note, steps, send_at: None, paused: b.paused, agreed_only: b.agreed_only }, at))
}
const SHOWN: &str = "select to_jsonb(x) from (select s.id, s.name, s.note, s.steps, to_char(s.send_at, 'HH24:MI') as send_at, s.paused, s.agreed_only, s.created_by, s.created_at,
      count(r.id) as people, count(r.id) filter (where r.status = 'active') as active, count(r.id) filter (where r.status = 'replied') as replied, count(r.id) filter (where r.status = 'done') as done,
      count(r.id) filter (where r.status = 'unsubscribed') as unsubscribed, count(r.id) filter (where r.status = 'failed') as failed
    from mail_series s left join mail_runs r on r.series_id = s.id and r.deleted_at is null where s.deleted_at is null and ($1::uuid is null or s.id = $1) group by s.id order by s.name, s.id) x";
async fn load(tx: &mut Tx, id: Uuid) -> Result<Value> { sqlx::query_scalar(SHOWN).bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Email series")) }

async fn list(ctx: Ctx) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Crm, Access::Read)?; let v: Vec<Value> = sqlx::query_scalar(SHOWN).bind(None::<Uuid>).fetch_all(&mut *tx.c).await?;
    Ok(Json(json!({"data": v, "words": WORDS, "can_change": tx.who.can(Module::Crm, Access::Write)})))
}
async fn one(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; tx.who.need(Module::Crm, Access::Read)?; Ok(Json(load(&mut tx, id).await?)) }
async fn add(ctx: Ctx, Json(b): Json<In>) -> Result<(StatusCode, Json<Value>)> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Crm, Access::Write)?; let (b, at) = tidy(b)?;
    let id: Uuid = sqlx::query_scalar("insert into mail_series (name, note, steps, send_at, paused, agreed_only) values ($1,$2,$3,$4,$5,$6) returning id").bind(&b.name).bind(&b.note).bind(json!(b.steps)).bind(at).bind(b.paused).bind(b.agreed_only).fetch_one(&mut *tx.c).await?;
    platform::audit(&mut tx, "created", "mail_series", id, &b.name, json!({})).await?; let v = load(&mut tx, id).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(v)))
}
/// Running series go on with the new texts. While one runs, an agent can't change what goes out in somebody's name.
async fn change(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<In>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Crm, Access::Write)?; let (b, at) = tidy(b)?; let old = load(&mut tx, id).await?;
    if tx.who.agent.is_some() && old["active"].as_i64() != Some(0) { return Err(Error::Forbidden("People are getting this series now, so only a person can change it. Make a new one instead.".into())); }
    sqlx::query("update mail_series set name = $2, note = $3, steps = $4, send_at = $5, paused = $6, agreed_only = $7 where id = $1").bind(id).bind(&b.name).bind(&b.note).bind(json!(b.steps)).bind(at).bind(b.paused).bind(b.agreed_only).execute(&mut *tx.c).await?;
    platform::audit(&mut tx, "updated", "mail_series", id, &b.name, json!({})).await?; let v = load(&mut tx, id).await?; tx.commit().await?; Ok(Json(v))
}
async fn remove(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Crm, Access::Full)?; tx.who.act("delete")?; let v = load(&mut tx, id).await?;
    sqlx::query("update mail_runs set status = 'stopped', ended_at = now(), next_at = null, reason = 'The series was deleted' where series_id = $1 and status = 'active'").bind(id).execute(&mut *tx.c).await?;
    sqlx::query("update mail_series set deleted_at = now() where id = $1").bind(id).execute(&mut *tx.c).await?;
    platform::audit(&mut tx, "deleted", "mail_series", id, v["name"].as_str().unwrap_or(""), json!({})).await?; tx.commit().await?; Ok(StatusCode::NO_CONTENT)
}

/// What the words stand for with this contact.
async fn meaning(tx: &mut Tx, contact: Uuid, deal: Option<Uuid>, user: Uuid) -> Result<Option<Value>> {
    Ok(sqlx::query_scalar("select jsonb_build_object('first_name', c.first_name, 'last_name', c.last_name, 'name', c.name, 'company', o.name, 'company_id', c.company_id, 'deal', d.name, 'my_name', u.name, 'email', lower(trim(c.email)), 'agreed', c.marketing_consent, 'org', (select name from orgs where id = cur_org()))
        from contacts c join users u on u.id = $3 left join companies o on o.id = c.company_id left join deals d on d.id = $2 where c.id = $1 and c.deleted_at is null").bind(contact).bind(deal).bind(user).fetch_optional(&mut *tx.c).await?)
}
/// Why this contact can't get these mails, if so.
async fn why_not(tx: &mut Tx, v: &Value, steps: &[Step], agreed_only: bool) -> Result<Option<String>> {
    let Some(to) = v["email"].as_str().filter(|e| valid_email(e)) else { return Ok(Some("No email address".into())) };
    if let Some(b) = sqlx::query_scalar::<_, Option<String>>("select mail_blocked($1, 'other')").bind(to).fetch_one(&mut *tx.c).await? { return Ok(Some(b)); }
    if agreed_only && v["agreed"] != json!(true) { return Ok(Some("Hasn't agreed to marketing".into())); }
    for w in steps.iter().flat_map(|s| [&s.subject, &s.text]).flat_map(|t| words(t).unwrap_or_default()) { if v[w].as_str().is_none_or(|x| x.trim().is_empty()) { return Ok(Some(format!("{{{w}}} is empty"))); } }
    Ok(None)
}

#[derive(Deserialize)] #[serde(deny_unknown_fields)]
struct Go { contact_ids: Vec<Uuid>, mailbox_id: Uuid, #[serde(default)] deal_id: Option<Uuid>, /** Also those who had it before. */ #[serde(default)] again: bool, /** Only say what would happen. */ #[serde(default)] check: bool }
async fn start(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Go>) -> Result<Json<Value>> {
    super::person(&ctx)?; let mut tx = ctx.tx().await?; tx.who.need(Module::Crm, Access::Write)?; let v = load(&mut tx, id).await?; let steps = steps_of(&v["steps"])?;
    if v["paused"] == json!(true) && !b.check { return bad("This series is paused"); }
    let mut people = b.contact_ids; people.sort(); people.dedup(); if people.is_empty() || people.len() > 200 { return field("contact_ids", "Choose 1 to 200 people"); }
    let mine: bool = sqlx::query_scalar("select exists(select 1 from mailboxes where id = $1 and user_id = cur_user())").bind(b.mailbox_id).fetch_one(&mut *tx.c).await?; if !mine { return field("mailbox_id", "Choose one of your own mailboxes"); }
    if let Some(d) = b.deal_id { crud::fetch(&mut tx, crud::resource("deals")?, d).await?; }
    let (mut started, mut skipped, mut example) = (vec![], vec![], None);
    for c in people {
        let who = crud::fetch(&mut tx, crud::resource("contacts")?, c).await?; let name = who["name"].clone(); let Some(m) = meaning(&mut tx, c, b.deal_id, ctx.user).await? else { return Err(not_found("Contact")) };
        let had: Option<(String, String)> = sqlx::query_as("select s.name, r.status from mail_runs r join mail_series s on s.id = r.series_id where r.contact_id = $1 and r.deleted_at is null and (r.status = 'active' or r.series_id = $2 and not $3) order by (r.status = 'active') desc limit 1").bind(c).bind(id).bind(b.again).fetch_optional(&mut *tx.c).await?;
        let no = match had { Some((s, st)) if st == "active" => Some(format!("Gets “{s}” now")), Some(_) => Some("Had this series before".into()), None => why_not(&mut tx, &m, &steps, v["agreed_only"] == json!(true)).await? };
        if let Some(why) = no { skipped.push(json!({"contact_id": c, "name": name, "why": why})); continue; }
        if example.is_none() { example = Some(steps.iter().map(|s| json!({"days": s.days, "subject": fill(&s.subject, &m), "text": fill(&s.text, &m)})).collect::<Vec<_>>()); }
        if !b.check {
            let n = sqlx::query("insert into mail_runs (series_id, contact_id, deal_id, user_id, mailbox_id, next_at) values ($1,$2,$3,cur_user(),$4, case when $5 = 0 then now() else mail_day($5, $6::text::time) end) on conflict (org_id, contact_id) where status = 'active' and deleted_at is null do nothing")
                .bind(id).bind(c).bind(b.deal_id).bind(b.mailbox_id).bind(steps[0].days).bind(v["send_at"].as_str()).execute(&mut *tx.c).await?.rows_affected();
            if n == 0 { skipped.push(json!({"contact_id": c, "name": name, "why": "Just got into another series"})); continue; }
        }
        started.push(json!({"contact_id": c, "name": name, "agreed": m["agreed"]}));
    }
    if !b.check && !started.is_empty() { platform::audit(&mut tx, "started", "mail_series", id, v["name"].as_str().unwrap_or(""), json!({"people": started.len()})).await?; }
    tx.commit().await?; Ok(Json(json!({"started": started, "skipped": skipped, "example": example})))
}
fn steps_of(v: &Value) -> Result<Vec<Step>> { Ok(serde_json::from_value(v.clone()).map_err(anyhow::Error::from)?) }

#[derive(Deserialize)] struct Which { series_id: Option<Uuid>, contact_id: Option<Uuid>, deal_id: Option<Uuid>, status: Option<String> }
async fn runs(ctx: Ctx, Query(q): Query<Which>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Crm, Access::Read)?;
    let v: Vec<Value> = sqlx::query_scalar("select to_jsonb(x) from (select r.id, r.series_id, s.name as series, r.contact_id, c.name as contact, r.deal_id, r.user_id, u.name as by, r.status, r.step as sent, jsonb_array_length(s.steps) as steps, r.next_at, r.started_at, r.ended_at, r.reason, s.paused,
          r.user_id = cur_user() as mine, coalesce((select jsonb_agg(jsonb_build_object('step', m.step + 1, 'subject', m.subject, 'sent_at', m.sent_at) order by m.step) from mail_run_mails m where m.run_id = r.id), '[]') as mails
        from mail_runs r join mail_series s on s.id = r.series_id join contacts c on c.id = r.contact_id and c.deleted_at is null join users u on u.id = r.user_id
        where r.deleted_at is null and ($1::uuid is null or r.series_id = $1) and ($2::uuid is null or r.contact_id = $2) and ($3::uuid is null or r.deal_id = $3) and ($4::text is null or r.status = $4) order by (r.status = 'failed') desc, (r.status = 'active') desc, coalesce(r.ended_at, r.started_at) desc, r.id limit 500) x")
        .bind(q.series_id).bind(q.contact_id).bind(q.deal_id).bind(q.status).fetch_all(&mut *tx.c).await?;
    Ok(Json(json!({"data": v})))
}
async fn stop(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Crm, Access::Write)?;
    let r: Option<(String, Uuid)> = sqlx::query_as("select status, contact_id from mail_runs where id = $1 and deleted_at is null for update").bind(id).fetch_optional(&mut *tx.c).await?; let Some((s, c)) = r else { return Err(not_found("That series")) }; if s != "active" { return Err(Error::Conflict("It has ended already".into())); }
    sqlx::query("update mail_runs set status = 'stopped', ended_at = now(), next_at = null, reason = null where id = $1").bind(id).execute(&mut *tx.c).await?;
    platform::audit(&mut tx, "stopped", "mail_series", c, "", json!({"run": id})).await?; tx.commit().await?; Ok(Json(json!({"id": id, "status": "stopped"})))
}
#[derive(Deserialize, Default)] #[serde(deny_unknown_fields)] struct Next { /** The mail that failed did leave: go on with the next. */ #[serde(default)] skip: bool }
/// Only the person whose mailbox it is: it goes on writing in their name.
async fn resume(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Next>) -> Result<Json<Value>> {
    super::person(&ctx)?; let mut tx = ctx.tx().await?; tx.who.need(Module::Crm, Access::Write)?;
    let r: Option<(String, i32, i32, Uuid, bool, Option<Uuid>)> = sqlx::query_as("select r.status, r.step, jsonb_array_length(s.steps), r.contact_id, r.user_id = cur_user(), r.mailbox_id from mail_runs r join mail_series s on s.id = r.series_id and s.deleted_at is null where r.id = $1 and r.deleted_at is null for update of r").bind(id).fetch_optional(&mut *tx.c).await?;
    let Some((status, step, all, contact, mine, mailbox)) = r else { return Err(not_found("That series")) }; if !mine { return Err(Error::Forbidden("Only the person who started it can go on".into())); }
    if !matches!(status.as_str(), "stopped" | "failed" | "replied") { return Err(Error::Conflict("There is nothing to go on with".into())); }
    if mailbox.is_none() { return bad("The mailbox it used is no longer connected. Start the series again."); }
    let step = step + i32::from(b.skip && status == "failed"); if step >= all { return Err(Error::Conflict("Every mail has been sent".into())); }
    let other: bool = sqlx::query_scalar("select exists(select 1 from mail_runs where contact_id = $1 and status = 'active' and deleted_at is null)").bind(contact).fetch_one(&mut *tx.c).await?; if other { return Err(Error::Conflict("This person gets another series now".into())); }
    // An answer that came before now has been read.
    sqlx::query("update mail_runs r set status = 'active', step = $2, reason = null, ended_at = null, sending = false, busy_until = null, started_at = now(), checked_at = now(), next_at = mail_day(1, (select send_at from mail_series s where s.id = r.series_id)) where id = $1").bind(id).bind(step).execute(&mut *tx.c).await?;
    platform::audit(&mut tx, "resumed", "mail_series", contact, "", json!({"run": id})).await?; tx.commit().await?; Ok(Json(json!({"id": id, "status": "active"})))
}

/// Somebody used the link in a mail: nothing more in any series, and they are on the do-not-contact list.
pub async fn leave(tx: &mut Tx, run: Uuid) -> Result<()> {
    let Some(c) = contact_of(tx, run).await? else { return Ok(()) };
    if let Some(e) = &c.1 { sqlx::query("insert into suppressions (email, email_hash, reason) values ($1, '', 'unsubscribed') on conflict (org_id, email_hash) where deleted_at is null do nothing").bind(e).execute(&mut *tx.c).await?; }
    sqlx::query("update mail_runs set status = 'unsubscribed', ended_at = now(), next_at = null, reason = null where contact_id = $1 and status in ('active','failed','stopped')").bind(c.0).execute(&mut *tx.c).await?; Ok(())
}
pub async fn contact_of(tx: &mut Tx, run: Uuid) -> Result<Option<(Uuid, Option<String>, String)>> { Ok(sqlx::query_as("select c.id, c.email, (select name from orgs where id = cur_org()) from mail_runs r join contacts c on c.id = r.contact_id where r.id = $1").bind(run).fetch_optional(&mut *tx.c).await?) }

// ── the worker ──

/// One mail per mailbox and round, which also spreads a long list over the day.
pub async fn run_due(app: &App) -> Result<usize> {
    let mut all = Tx::all_orgs(&app.pool).await?;
    let due: Vec<(Uuid, Uuid)> = sqlx::query_as("with r as (select r.*, r.next_at <= now() and (select count(*) from mail_run_mails m where m.mailbox_id = r.mailbox_id and m.sent_at > now() - interval '1 day') < $1 as due from mail_runs r join mail_series s on s.id = r.series_id
          where r.status = 'active' and r.deleted_at is null and not s.paused and (r.busy_until is null or r.busy_until < now()) and (r.next_at <= now() or r.checked_at < now() - interval '3 hours') and not org_held(r.org_id))
        select org_id, id from (select distinct on (coalesce(mailbox_id, id)) * from r where due or checked_at < now() - interval '3 hours' order by coalesce(mailbox_id, id), due desc, next_at) x limit 100").bind(A_DAY).fetch_all(&mut *all).await?; drop(all);
    let mut n = 0;
    for (org, id) in due { match step(app, org, id).await { Ok(sent) => n += usize::from(sent), Err(e) => tracing::error!(%org, run = %id, error = ?e, "email series failed") } }
    Ok(n)
}
type Run = (Uuid, Uuid, Option<Uuid>, Option<Uuid>, i32, bool, bool, DateTime<Utc>, Value, String, bool);
async fn step(app: &App, org: Uuid, id: Uuid) -> Result<bool> {
    let system = || Who::system(org, "system"); let mut tx = Tx::begin(&app.pool, system()).await?;
    let r: Option<Run> = sqlx::query_as("update mail_runs r set busy_until = now() + interval '10 minutes', checked_at = now() from mail_series s where r.id = $1 and s.id = r.series_id and r.status = 'active' and (r.busy_until is null or r.busy_until < now())
        returning r.contact_id, r.user_id, r.deal_id, r.mailbox_id, r.step, r.sending, r.next_at <= now(), r.started_at, s.steps, s.name, s.agreed_only").bind(id).fetch_optional(&mut *tx.c).await?;
    let Some((contact, user, deal, mailbox, at, sending, due, since, steps, series, agreed_only)) = r else { return Ok(false) };
    let member = platform::member(&mut tx, user).await?; tx.commit().await?;
    let end = async |status: &str, reason: Option<&str>| end(app, org, id, status, reason, user, contact, &series).await;
    if sending { return end("failed", Some("The server stopped while a mail was leaving. Look in your sent mail whether it did.")).await; }
    let (Some(who), Some(mailbox)) = (member.filter(|w| w.can(Module::Crm, Access::Write)), mailbox) else { return end("failed", Some("The mailbox it is sent from is no longer connected")).await };
    let steps = steps_of(&steps)?; let Some(s) = steps.get(at as usize) else { return end("done", None).await };
    let mut tx = Tx::begin(&app.pool, who.clone()).await?; let m = meaning(&mut tx, contact, deal, user).await?; let no = match &m { None => Some("The contact is gone".to_string()), Some(m) => why_not(&mut tx, m, &steps[at as usize..], agreed_only).await? };
    let before: Option<String> = sqlx::query_scalar("select subject from mail_run_mails where run_id = $1 order by step desc limit 1").bind(id).fetch_optional(&mut *tx.c).await?; tx.commit().await?;
    if let Some(why) = no { return end("failed", Some(&why)).await; } let Some(m) = m else { return Ok(false) }; let to = m["email"].as_str().unwrap_or("").to_string();
    // Reading first: whoever has answered gets nothing more.
    let read = async { let b: Mailbox = open(app, &who, mailbox).await?; let l = provider::letters(app, b.provider, &b.token, std::slice::from_ref(&to), None).await?.0; Ok::<_, Error>((b, l)) }.await;
    let (b, letters) = match read { Ok(x) => x, Err(e) => {
        let mut tx = Tx::begin(&app.pool, system()).await?; let broken: bool = sqlx::query_scalar("select coalesce((select last_error is not null from mailboxes where id = $1), true)").bind(mailbox).fetch_one(&mut *tx.c).await?;
        if !broken { tracing::warn!(error = ?e, "a mailbox couldn't be read for an email series"); sqlx::query("update mail_runs set busy_until = now() + interval '15 minutes' where id = $1").bind(id).execute(&mut *tx.c).await?; tx.commit().await?; return Ok(false); }
        tx.commit().await?; return end("failed", Some("Your mailbox has to be connected again")).await } };
    if letters.iter().any(|l| l.from.address == to && l.at.is_some_and(|t| t > since)) { return end("replied", None).await; }
    let mut tx = Tx::begin(&app.pool, system()).await?;
    // The last look before it leaves: somebody may have stopped it in the meantime.
    let go: bool = sqlx::query_scalar("update mail_runs r set sending = $2, busy_until = case when $2 then busy_until end from mail_series s where r.id = $1 and s.id = r.series_id and r.status = 'active' and not s.paused and not org_held(r.org_id) returning true").bind(id).bind(due).fetch_optional(&mut *tx.c).await?.unwrap_or(false); tx.commit().await?;
    if !go || !due { if !go { let mut tx = Tx::begin(&app.pool, system()).await?; sqlx::query("update mail_runs set busy_until = null where id = $1").bind(id).execute(&mut *tx.c).await?; tx.commit().await?; } return Ok(false); }
    let mut subject = fill(&s.subject, &m); let mut answers = None;
    if subject.is_empty() {
        let last = before.unwrap_or_default(); let bare = last.strip_prefix("Re: ").unwrap_or(&last).to_lowercase();
        if let Some(l) = letters.iter().filter(|l| l.from.address == b.email.to_lowercase() && !bare.is_empty() && l.subject.to_lowercase().contains(&bare)).max_by_key(|l| l.at) { answers = provider::letter(app, b.provider, &b.token, &l.id).await.ok(); }
        subject = if last.starts_with("Re: ") { last } else { format!("Re: {last}") };
    }
    let token = delivery::series_way_out(org, id); let text = format!("{}\n\n--\nNo more emails from {}: {}\n", fill(&s.text, &m), m["org"].as_str().unwrap_or("us"), absolute(&format!("/unsubscribe/{token}")));
    let one_click = absolute(&format!("/api/v1/public/unsubscribe/{token}")); let list = [to.clone()];
    let sent = provider::send(app, b.provider, &b.token, &Draft { from: &b.email, name: &b.name, to: &list, cc: &[], subject: &subject, text: &text, answers: answers.as_ref(), stop: Some(&one_click) }).await;
    let new = match sent { Ok(n) => n, Err(e) => { tracing::warn!(error = ?e, "a mail of a series wasn't sent"); return end("failed", Some("The provider didn't take the mail. Look in your sent mail whether it left all the same.")).await; } };
    let next = steps.get(at as usize + 1).map(|s| s.days); let mut tx = Tx::begin(&app.pool, system()).await?;
    sqlx::query("insert into mail_run_mails (run_id, step, mailbox_id, subject) values ($1,$2,$3,$4) on conflict do nothing").bind(id).bind(at).bind(mailbox).bind(&subject).execute(&mut *tx.c).await?;
    sqlx::query("update mail_runs r set step = $2, sending = false, busy_until = null, next_at = case when status = 'active' and $3::int is not null then mail_day($3, (select send_at from mail_series s where s.id = r.series_id)) end, ended_at = case when status = 'active' and $3::int is null then now() else ended_at end, status = case when status = 'active' and $3::int is null then 'done' else status end where id = $1").bind(id).bind(at + 1).bind(next).execute(&mut *tx.c).await?; tx.commit().await?;
    // Into the client's history like any mail one keeps. It has left, so a problem here changes nothing.
    let there = match &new { Some(n) => provider::letter(app, b.provider, &b.token, n).await.ok(), None => None };
    let l = there.unwrap_or_else(|| provider::Letter::written(provider::Person { name: b.name.clone(), address: b.email.clone() }, vec![provider::Person { name: String::new(), address: to }], vec![], subject, text));
    let mut tx = Tx::begin(&app.pool, who).await?; let kept = put_down(&mut tx, &About { company_id: None, contact_id: Some(contact), deal_id: deal }, &l).await; match kept { Ok(_) => tx.commit().await?, Err(e) => tracing::warn!(error = ?e, "a mail of a series isn't in the history") }
    Ok(true)
}
#[allow(clippy::too_many_arguments)]
async fn end(app: &App, org: Uuid, id: Uuid, status: &str, reason: Option<&str>, user: Uuid, contact: Uuid, series: &str) -> Result<bool> {
    let mut tx = Tx::begin(&app.pool, Who::system(org, "system")).await?;
    let n = sqlx::query("update mail_runs set status = $2, reason = $3, ended_at = now(), next_at = null, busy_until = null, sending = false where id = $1 and status = 'active'").bind(id).bind(status).bind(reason).execute(&mut *tx.c).await?.rows_affected();
    if n > 0 && status != "done" {
        let name: Option<String> = sqlx::query_scalar("select name from contacts where id = $1").bind(contact).fetch_optional(&mut *tx.c).await?; let name = name.unwrap_or_else(|| "A contact".into());
        let title = if status == "replied" { format!("{name} answered, so “{series}” has ended") } else { format!("“{series}” to {name} has stopped") };
        notify::notify_at(&mut tx, &[user], notify::Notice { kind: "alert", title: &title, body: reason, object_type: "contact", object_id: contact }, Some(&format!("/email-series?run={id}"))).await?;
    }
    tx.commit().await?; Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_known_words_are_filled_once() {
        assert_eq!(words("Hi {first_name}, {company}").unwrap(), ["first_name", "company"]); assert!(words("{password}").is_err()); assert!(words("a { b").unwrap().is_empty());
        // What a contact is called is text, not another word to fill.
        assert_eq!(fill("Hi {first_name} of {company}", &json!({"first_name": "{company}", "company": "Quay"})), "Hi (company} of Quay");
    }
}
