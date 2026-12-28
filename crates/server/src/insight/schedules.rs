//! Dashboards mailed on a schedule, as a file. Each person inside gets the figures they may see themselves.
use super::{dashboards, export::{self, Ask, File}, stand::{self, Way, What}};
use crate::{agents::later, business::util::org, ctx::{App, Ctx, Tx, Who}, error::{Error, Result, field, not_found}, platform::{self, delivery, mail}, security};
use axum::{Json, Router, extract::Path, http::StatusCode, routing::{get, post, put}};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

const KIND: &str = "dashboard_schedule";
pub fn routes() -> Router<App> { Router::new().route("/dashboards/{id}/schedules", get(list_h).post(create_h)).route("/dashboard-schedules/{id}", put(change_h).delete(drop_h)).route("/dashboard-schedules/{id}/send", post(send_h)) }

#[derive(Deserialize, Default)] #[serde(default, deny_unknown_fields)]
struct Plan { every: String, weekday: Option<i32>, month_day: Option<i32>, hour: Option<i32>, format: String, /** What the figures are narrowed to; the dashboard's own when null. */ filters: Value, recipients: Vec<Uuid>, /** Addresses of people without an account. */ outside: Vec<String>, note: Option<String>, enabled: Option<bool> }

/// The next time it is due, in the organisation's own time.
const NEXT: &str = "(select min(x) from (select ((d::date + make_interval(hours => $H::int)) at time zone coalesce(o.timezone, 'UTC')) x from orgs o, generate_series(org_today(), org_today() + 62, interval '1 day') d where o.id = cur_org() and case $E::text when 'day' then true when 'week' then extract(dow from d) = $W::int else extract(day from d) = $M::int end) t where x > now())";
fn next(h: &str, e: &str, w: &str, m: &str) -> String { NEXT.replace("$H", h).replace("$E", e).replace("$W", w).replace("$M", m) }
const SHOWN: &str = "jsonb_build_object('id', s.id, 'dashboard_id', s.dashboard_id, 'by', s.user_id, 'by_name', (select name from users where id = s.user_id), 'every', s.every, 'weekday', s.weekday, 'month_day', s.month_day, 'hour', s.hour, 'format', s.format, 'filters', s.filters, 'recipients', s.recipients, 'outside', s.outside, 'note', s.note, 'enabled', s.enabled, 'next_at', s.next_at, 'last_at', s.last_at, 'last_result', s.last_result, 'waiting', s.held is not null)";

/// People see their own schedules; whoever may share the dashboard sees all of them.
async fn list(tx: &mut Tx, id: Uuid) -> Result<Vec<Value>> {
    let all = dashboards::level(tx, id).await? == "share";
    let mut l: Vec<Value> = sqlx::query_scalar(&format!("select {SHOWN} from dashboard_schedules s where s.dashboard_id = $1 and s.deleted_at is null and ($2 or s.user_id = cur_user()) and (not agent_scoped() or not names_outside(coalesce(s.filters::text, ''))) order by s.created_at")).bind(id).bind(all).fetch_all(&mut *tx.c).await?;
    for s in l.iter_mut().filter(|s| s["outside"].as_array().is_some_and(|o| !o.is_empty())) { if let Some(i) = s["id"].as_str().and_then(|i| i.parse().ok()) { s["changed_by"] = stand::changed_by(tx, Way::Mail, i).await?.into(); } } Ok(l)
}
async fn list_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; dashboards::need(&mut tx, id, "view").await?; Ok(Json(json!({"data": list(&mut tx, id).await?}))) }

async fn sane(ctx: &Ctx, tx: &mut Tx, dash: Uuid, p: &mut Plan) -> Result<()> {
    ctx.may("exports")?; dashboards::need(tx, dash, "view").await?; if ctx.who.role == "guest" { return Err(Error::Forbidden("Guests can’t set up emails".into())); }
    if !["day", "week", "month"].contains(&p.every.as_str()) { return field("every", "Choose day, week or month"); }
    if p.format.is_empty() { p.format = "pdf".into(); }
    if !["pdf", "xlsx"].contains(&p.format.as_str()) { return field("format", "Choose pdf or xlsx"); }
    if !(0..=6).contains(&p.weekday.unwrap_or(1)) { return field("weekday", "0 is Sunday, 6 is Saturday"); }
    if !(1..=28).contains(&p.month_day.unwrap_or(1)) { return field("month_day", "Choose a day from 1 to 28, which every month has"); }
    if !(0..=23).contains(&p.hour.unwrap_or(7)) { return field("hour", "Choose an hour from 0 to 23"); }
    if !(p.filters.is_null() || p.filters.is_object()) || p.filters.to_string().len() > 20_000 { return field("filters", "Send the filters as an object"); }
    if let Some(m) = p.filters.as_object_mut() { m.remove("cross"); }
    if p.note.as_ref().is_some_and(|n| n.chars().count() > 1000) { return field("note", "Keep the note under 1,000 characters"); }
    p.recipients.sort(); p.recipients.dedup(); for a in &mut p.outside { *a = a.trim().to_lowercase(); } p.outside.sort(); p.outside.dedup(); p.outside.retain(|a| !a.is_empty());
    if p.recipients.is_empty() && p.outside.is_empty() { return field("recipients", "Choose who gets it"); }
    if p.recipients.len() > 100 { return field("recipients", "Send it to at most 100 people"); }
    if p.outside.len() > 20 { return field("outside", "Send it to at most 20 addresses outside"); }
    let known: i64 = sqlx::query_scalar("select count(*) from memberships where org_id = cur_org() and active and role <> 'guest' and user_id = any($1)").bind(&p.recipients).fetch_one(&mut *tx.c).await?; if known != p.recipients.len() as i64 { return field("recipients", "Everyone here must be in your team. Put other people’s addresses under `outside`"); }
    if !p.outside.is_empty() {
        ctx.may("links")?; if dashboards::level(tx, dash).await? != "share" { return Err(Error::Forbidden("Only people who may share this dashboard can send it outside the organisation".into())); }
        if let Some(bad) = p.outside.iter().find(|a| a.parse::<lettre::Address>().is_err()) { return field("outside", format!("{bad} isn’t an email address")); }
        // Somebody with an account gets their own figures, not somebody else's.
        let inside: Option<String> = sqlx::query_scalar("select u.email from users u join memberships m on m.user_id = u.id and m.org_id = cur_org() and m.active where lower(u.email) = any($1) limit 1").bind(&p.outside).fetch_optional(&mut *tx.c).await?; if let Some(e) = inside { return field("outside", format!("{e} has an account here. Choose them under people")); }
    }
    Ok(())
}
fn told(p: &Plan) -> Value { json!({"every": p.every, "format": p.format, "people": p.recipients.len(), "outside": p.outside.len()}) }
async fn create_h(ctx: Ctx, Path(id): Path<Uuid>, Json(mut p): Json<Plan>) -> Result<(StatusCode, Json<Value>)> {
    let mut tx = ctx.tx().await?; sane(&ctx, &mut tx, id, &mut p).await?; let n: i64 = sqlx::query_scalar("select count(*) from dashboard_schedules where dashboard_id = $1 and deleted_at is null").bind(id).fetch_one(&mut *tx.c).await?; if n >= 30 { return Err(Error::Bad("A dashboard has at most 30 schedules".into())); }
    let stood = stand::now(&mut tx, "dashboard", id).await?; let new: Uuid = sqlx::query_scalar(&format!("insert into dashboard_schedules (dashboard_id, every, weekday, month_day, hour, format, filters, recipients, outside, note, enabled, stood, next_at) values ($1, $2, $3, $4, $5, $6, nullif($7, 'null'::jsonb), $8, $9, $10, $11, $12, {}) returning id", next("$5", "$2", "$3", "$4"))).bind(id).bind(&p.every).bind(p.weekday.unwrap_or(1)).bind(p.month_day.unwrap_or(1)).bind(p.hour.unwrap_or(7)).bind(&p.format).bind(&p.filters).bind(&p.recipients).bind(&p.outside).bind(&p.note).bind(p.enabled.unwrap_or(true)).bind(stood).fetch_one(&mut *tx.c).await?;
    later::mark(&mut tx, KIND, new).await?; log(&mut tx, "scheduled", id, told(&p)).await?; let out = list(&mut tx, id).await?.into_iter().find(|s| s["id"] == json!(new)); tx.commit().await?; Ok((StatusCode::CREATED, Json(json!(out))))
}
/// The dashboard of a schedule the caller may change: their own, or any where they may share.
async fn mine(tx: &mut Tx, id: Uuid) -> Result<Uuid> {
    let (dash, by): (Uuid, Uuid) = sqlx::query_as("select dashboard_id, user_id from dashboard_schedules where id = $1 and deleted_at is null").bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Schedule"))?;
    let level = dashboards::level(tx, dash).await?; if level == "share" || (Some(by) == tx.who.user && level != "none") { Ok(dash) } else { Err(not_found("Schedule")) }
}
async fn change_h(ctx: Ctx, Path(id): Path<Uuid>, Json(mut p): Json<Plan>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let dash = mine(&mut tx, id).await?; sane(&ctx, &mut tx, dash, &mut p).await?;
    // Whoever changes it answers for it from now on: outside addresses get what they may see.
    let stood = stand::now(&mut tx, "dashboard", dash).await?;
    sqlx::query(&format!("update dashboard_schedules set user_id = cur_user(), stood = $12, held = null, every = $2, weekday = $3, month_day = $4, hour = $5, format = $6, filters = nullif($7, 'null'::jsonb), recipients = $8, outside = $9, note = $10, enabled = $11, last_result = null, next_at = {} where id = $1", next("$5", "$2", "$3", "$4"))).bind(id).bind(&p.every).bind(p.weekday.unwrap_or(1)).bind(p.month_day.unwrap_or(1)).bind(p.hour.unwrap_or(7)).bind(&p.format).bind(&p.filters).bind(&p.recipients).bind(&p.outside).bind(&p.note).bind(p.enabled.unwrap_or(true)).bind(stood).execute(&mut *tx.c).await?;
    later::mark(&mut tx, KIND, id).await?; log(&mut tx, "scheduled", dash, told(&p)).await?; let out = list(&mut tx, dash).await?.into_iter().find(|s| s["id"] == json!(id)); tx.commit().await?; Ok(Json(json!(out)))
}
async fn drop_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> { let mut tx = ctx.tx().await?; let dash = mine(&mut tx, id).await?; sqlx::query("update dashboard_schedules set deleted_at = now(), enabled = false where id = $1").bind(id).execute(&mut *tx.c).await?; log(&mut tx, "unscheduled", dash, json!({})).await?; tx.commit().await?; Ok(StatusCode::NO_CONTENT) }
/// Sends the caller theirs now, so it can be looked at before others get it.
async fn send_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    ctx.may("exports")?; ctx.app.limits.take("schedule-send", &ctx.user.to_string(), 10, 300)?; let mut tx = ctx.tx().await?; mine(&mut tx, id).await?; let s = load(&mut tx, id).await?.ok_or_else(|| not_found("Schedule"))?;
    let email: String = sqlx::query_scalar("select email from users where id = $1").bind(ctx.user).fetch_one(&mut *tx.c).await?; let who = ctx.who.clone(); let Some(f) = made(&mut tx, &s, who, true, false).await? else { return Err(not_found("Dashboard")) };
    post_to(&mut tx, &s, &f, &[email], None).await?; tx.commit().await?; Ok(Json(json!({"sent": 1})))
}
async fn log(tx: &mut Tx, verb: &str, dash: Uuid, data: Value) -> Result<()> { let title = platform::title_of(tx, "dashboard", dash).await?; platform::audit(tx, verb, "dashboard", dash, &title, data).await?; Ok(()) }

struct Row { id: Uuid, dash: Uuid, by: Uuid, format: String, filters: Value, people: Vec<Uuid>, outside: Vec<String>, note: String }
async fn load(tx: &mut Tx, id: Uuid) -> Result<Option<Row>> {
    type R = (Uuid, Uuid, Uuid, String, Option<Value>, Vec<Uuid>, Vec<String>, Option<String>); let r: Option<R> = sqlx::query_as("select id, dashboard_id, user_id, format, filters, recipients, outside, note from dashboard_schedules where id = $1 and deleted_at is null for update skip locked").bind(id).fetch_optional(&mut *tx.c).await?;
    Ok(r.map(|(id, dash, by, format, filters, people, outside, note)| Row { id, dash, by, format, filters: filters.unwrap_or_default(), people, outside, note: note.unwrap_or_default() }))
}
struct Ready { file: Option<File>, name: String, words: String }
/// The dashboard as `who` sees it, or nothing when they may not open it. What others changed since stays out of a file for people outside. Without the right to export they still get told where it is.
async fn made(tx: &mut Tx, s: &Row, who: Who, file: bool, outside: bool) -> Result<Option<Ready>> {
    let me = platform::become_who(tx, who).await?; sqlx::query("savepoint one_reader").execute(&mut *tx.c).await?;
    let ask = Ask { what: "dashboard".into(), id: Some(s.dash), filters: s.filters.clone(), format: s.format.clone(), ..Default::default() }; let got = export::gather(tx, &ask).await;
    if got.is_err() { sqlx::query("rollback to savepoint one_reader").execute(&mut *tx.c).await?; } platform::become_who(tx, me).await?;
    let mut sheet = match got { Ok(x) => x, Err(e) if e.parts().0.is_server_error() => return Err(e), Err(_) => return Ok(None) };
    if outside { let st = stand::of(tx, Way::Mail, s.id).await?; let since = stand::since(tx, &st).await?; if !since.nobody() { let out = stand::waits(tx, &st, &since, What::File(&ask), &stand::of_sheet(&sheet)).await?; stand::tell(tx, &st, &since, out.len()).await?; stand::hold_back(&mut sheet, &out); } }
    let (name, words) = (sheet.name.clone(), if sheet.filters.is_empty() { String::new() } else { format!("{}.", sheet.filters.iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join("; ")) });
    Ok(Some(Ready { file: if file { Some(export::draw(sheet, export::options(&ask)?).await?) } else { None }, name, words }))
}
/// Queues the mail with its file, which goes once the message has left.
async fn post_to(tx: &mut Tx, s: &Row, r: &Ready, to: &[String], outside: Option<&str>) -> Result<()> {
    let files: Vec<Uuid> = match &r.file { Some(f) => vec![export::keep(tx, f, s.by).await?], None => vec![] }; let url = mail::absolute(&platform::path_of("dashboard", s.dash, None)); let attached = if files.is_empty() { "Open it in Keystead to see the figures: your organisation doesn’t let you export them." } else { "The file is attached." };
    let mut body = [s.note.trim(), r.words.as_str(), attached].iter().filter(|x| !x.is_empty()).copied().collect::<Vec<_>>().join("\n\n"); if let Some(by) = outside { body += &format!("\n\n{by} set this up for you."); }
    for a in to {
        let stop = outside.map(|_| delivery::outside_way_out(tx.who.org, s.id, a));
        mail::queue(tx, mail::Mail { to: a, subject: &r.name, heading: &r.name, body: &body, button: if outside.is_none() { Some(("Open dashboard", &url)) } else { None }, stop: stop.as_deref().map(|t| ("You get this because someone chose to send it to you regularly.", t)), related: Some(("dashboard", s.dash)), files: &files, ..Default::default() }).await?;
    }
    Ok(())
}
/// What goes out now. Each schedule moves its date first, so it goes once however many servers run.
pub async fn run_due(app: &App) -> Result<usize> {
    let mut all = Tx::all_orgs(&app.pool).await?; let due: Vec<(Uuid, Uuid)> = sqlx::query_as("select org_id, id from dashboard_schedules where enabled and deleted_at is null and next_at <= now() and not org_held(org_id) order by next_at limit 200").fetch_all(&mut *all).await?; drop(all); let mut n = 0;
    for (o, id) in due { match one(app, o, id).await { Ok(x) => n += x, Err(e) => { tracing::error!(org = %o, schedule = %id, error = ?e, "sending a dashboard failed");
        // Tried again tomorrow at the earliest, so one that can't be made doesn't hold up the others all day.
        let mut c = Tx::all_orgs(&app.pool).await?; sqlx::query("update dashboard_schedules set next_at = now() + interval '1 day', last_result = 'It couldn’t be made. It is tried again tomorrow.' where id = $1").bind(id).execute(&mut *c).await?; c.commit().await?; } } }
    Ok(n)
}
async fn one(app: &App, o: Uuid, id: Uuid) -> Result<usize> {
    let mut tx = Tx::begin(&app.pool, Who::system(o, "system")).await?; let Some(s) = load(&mut tx, id).await? else { return Ok(0) }; org(&mut tx).await?;
    let moved = sqlx::query(&format!("update dashboard_schedules set next_at = {}, last_at = now(), last_result = null where id = $1 and next_at <= now() and enabled", next("dashboard_schedules.hour", "dashboard_schedules.every", "dashboard_schedules.weekday", "dashboard_schedules.month_day"))).bind(id).execute(&mut *tx.c).await?.rows_affected(); if moved == 0 { return Ok(0); }
    // One that an agent set up stands still while the agent is off, and when it or its person may no longer do this.
    let mut agent = None; if later::of(&mut tx, KIND, id).await?.is_some() {
        let ask = json!({"outside": s.outside, "recipients": s.people}); match later::still(&mut tx, Some(s.by), KIND, id, ("POST", &format!("/dashboards/{}/schedules", s.dash), &ask)).await? {
            Ok(w) => agent = Some(w), Err(why) => { sqlx::query("update dashboard_schedules set last_result = $2 where id = $1").bind(id).bind(format!("Not sent. {why}")).execute(&mut *tx.c).await?; tx.commit().await?; return Ok(0); } }
    }
    let (mut n, mut without) = (0, 0);
    for p in &s.people {
        let Some(them) = platform::member(&mut tx, *p).await?.filter(|w| w.role != "guest") else { without += 1; continue }; let may = security::policy(&mut tx.c, o, Some(*p)).await?.may("exports", &them.role).is_ok();
        let Some(r) = made(&mut tx, &s, them, may, false).await? else { without += 1; continue }; let email: String = sqlx::query_scalar("select email from users where id = $1").bind(p).fetch_one(&mut *tx.c).await?; post_to(&mut tx, &s, &r, &[email], None).await?; n += 1;
    }
    let mut said = (without > 0).then(|| format!("{without} {} got nothing: they may not open it.", if without == 1 { "person" } else { "people" }));
    if !s.outside.is_empty() {
        // Rights are looked at again each time: they may have changed since it was set up.
        let ok = match agent.or(platform::member(&mut tx, s.by).await?) { Some(w) => { let p = security::policy(&mut tx.c, o, Some(s.by)).await?; let rules = p.may("links", &w.role).is_ok() && p.may("exports", &w.role).is_ok(); let me = platform::become_who(&mut tx, w.clone()).await?; let level = dashboards::level(&mut tx, s.dash).await?; platform::become_who(&mut tx, me).await?; (rules && level == "share").then_some(w) } None => None };
        let sent = match ok { Some(w) => match made(&mut tx, &s, w, true, true).await? { Some(r) => { let by: String = sqlx::query_scalar("select name from users where id = $1").bind(s.by).fetch_one(&mut *tx.c).await?; post_to(&mut tx, &s, &r, &s.outside, Some(&by)).await?; n += s.outside.len(); true } None => false }, None => false };
        if !sent { sqlx::query("update dashboard_schedules set outside = '{}', enabled = recipients <> '{}' where id = $1").bind(id).execute(&mut *tx.c).await?; said = Some("The addresses outside were taken off: whoever set this up may no longer share the dashboard.".into()); }
        else { let title = platform::title_of(&mut tx, "dashboard", s.dash).await?; security::log::add(&mut tx, "sent_outside", "dashboard", Some(s.dash), &title, json!({"format": s.format, "addresses": s.outside.len(), "by": s.by})); }
    }
    sqlx::query("update dashboard_schedules set last_result = $2 where id = $1").bind(id).bind(said.unwrap_or_else(|| format!("Sent to {n}."))).execute(&mut *tx.c).await?; tx.commit().await?; Ok(n)
}
/// Someone outside doesn't want it any more.
pub async fn leave(tx: &mut Tx, id: Uuid, address: &str) -> Result<()> { sqlx::query("update dashboard_schedules set outside = array_remove(outside, $2), enabled = enabled and (recipients <> '{}' or array_remove(outside, $2) <> '{}') where id = $1").bind(id).bind(address).execute(&mut *tx.c).await?; Ok(()) }
