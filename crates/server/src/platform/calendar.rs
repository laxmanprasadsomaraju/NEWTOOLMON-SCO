//! A person's work in the calendar they already use: a private address that calendar programs read every so often.
use crate::{boards::search::my_work, ctx::{App, Ctx, Tx, Who, hash_token, new_token}, error::{Error, Result, not_found}, platform::limits::Client};
use axum::{Json, Router, extract::{Path, State}, http::{StatusCode, header}, response::{IntoResponse, Response}, routing::get};
use chrono::{DateTime, Days, NaiveDate, Utc};
use keystead_core::caps::{Access, Module};
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/calendar-feed", get(show).post(make).delete(stop)).route("/public/calendar/{token}", get(feed)) }

async fn show(ctx: Ctx) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    let v: Option<Value> = sqlx::query_scalar("select jsonb_build_object('on', true, 'created_at', created_at, 'read_at', read_at) from calendar_feeds where user_id = cur_user()").fetch_optional(&mut *tx.c).await?;
    Ok(Json(v.unwrap_or_else(|| json!({"on": false}))))
}
/// The address is shown once. Asking again makes another and ends the first.
async fn make(ctx: Ctx) -> Result<(StatusCode, Json<Value>)> {
    if ctx.session.is_none() { return Err(Error::Forbidden("Sign in to make a calendar address; API tokens can't".into())); }
    ctx.may("links")?;
    let me = ctx.who.uid()?; let token = new_token("kscal_"); let mut tx = ctx.tx().await?;
    sqlx::query("insert into calendar_feeds (user_id, token_hash) values ($1, $2) on conflict (org_id, user_id) do update set token_hash = excluded.token_hash, created_at = now(), read_at = null").bind(me).bind(hash_token(&token)).execute(&mut *tx.c).await?; crate::agents::later::mark(&mut tx, "calendar_feed", me).await?;
    super::audit(&mut tx, "created", "calendar_feed", me, "Calendar address", json!({})).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({"url": format!("{}/api/v1/public/calendar/{token}.ics", ctx.app.cfg.public_url.trim_end_matches('/'))}))))
}
async fn stop(ctx: Ctx) -> Result<StatusCode> { let mut tx = ctx.tx().await?; sqlx::query("delete from calendar_feeds where user_id = cur_user()").execute(&mut *tx.c).await?; tx.commit().await?; Ok(StatusCode::NO_CONTENT) }

async fn feed(State(app): State<App>, client: Client, Path(token): Path<String>) -> Result<Response> {
    app.limits.take("calendar", &client.ip, 120, 60)?;
    let token = token.trim_end_matches(".ics");
    let found: Option<(Uuid, Uuid)> = { let mut c = Tx::all_orgs(&app.pool).await?; sqlx::query_as("select f.org_id, f.user_id from calendar_feeds f where f.token_hash = $1 and org_gate(f.org_id, null)->>'links' <> 'nobody'").bind(hash_token(token)).fetch_optional(&mut *c).await? };
    let Some((org, user)) = found else { return Err(not_found("Calendar")) };
    let mut tx = Tx::begin(&app.pool, Who::system(org, "system")).await?;
    // Read with the rights the person has at this moment; none once they have left.
    let who = crate::agents::later::behind(&mut tx, Some(user), "calendar_feed", user).await?.ok_or_else(|| not_found("Calendar"))?;
    sqlx::query("update calendar_feeds set read_at = now() where user_id = $1 and (read_at is null or read_at < now() - interval '1 hour')").bind(user).execute(&mut *tx.c).await?;
    super::become_who(&mut tx, who).await?;
    let base = app.cfg.public_url.trim_end_matches('/').to_string(); let mut out = Cal::new();
    if tx.who.can(Module::Work, Access::Read) {
        let work = my_work(&mut tx).await?;
        for i in work["buckets"].as_object().into_iter().flat_map(|m| m.values()).filter_map(Value::as_array).flatten() {
            let (Some(id), Some(day)) = (i["id"].as_str(), i["date"].as_str().and_then(|d| d.get(..10)).and_then(|d| d.parse::<NaiveDate>().ok())) else { continue };
            out.day(id, i["name"].as_str().unwrap_or_default(), i["board_name"].as_str().unwrap_or_default(), day, day, &format!("{base}/items/{id}"));
        }
    }
    type Span = (Uuid, String, NaiveDate, NaiveDate);
    if tx.who.can(Module::Resourcing, Access::Read) {
        let rows: Vec<Span> = sqlx::query_as("select b.id, coalesce(p.name, nullif(b.note, ''), 'Booked') || case when b.tentative then ' (tentative)' else '' end, b.start_date, b.end_date from bookings b left join projects p on p.id = b.project_id where b.user_id = cur_user() and b.deleted_at is null and b.end_date > current_date - 60 limit 1000").fetch_all(&mut *tx.c).await?;
        for (id, name, a, b) in rows { out.day(&id.to_string(), &name, "Booked in the planner", a, b, &format!("{base}/planner")); }
    }
    if tx.who.can(Module::Time, Access::Read) {
        let rows: Vec<Span> = sqlx::query_as("select id, 'Time off', start_date, end_date from time_off where user_id = cur_user() and status = 'approved' and deleted_at is null and end_date > current_date - 60 limit 1000").fetch_all(&mut *tx.c).await?;
        for (id, name, a, b) in rows { out.day(&id.to_string(), &name, "", a, b, &format!("{base}/time-off")); }
    }
    if tx.who.can(Module::Crm, Access::Read) {
        type Planned = (Uuid, String, DateTime<Utc>, Option<DateTime<Utc>>, Option<Uuid>);
        let rows: Vec<Planned> = sqlx::query_as("select id, subject, starts_at, ends_at, deal_id from activities where owner_id = cur_user() and starts_at > now() - interval '60 days' and deleted_at is null order by starts_at limit 1000").fetch_all(&mut *tx.c).await?;
        for (id, name, a, b, deal) in rows { out.time(&id.to_string(), &name, a, b.filter(|b| *b > a).unwrap_or(a + chrono::TimeDelta::minutes(30)), &deal.map_or(format!("{base}/home"), |d| format!("{base}/deals?deal={d}"))); }
    }
    tx.commit().await?;
    Ok(([(header::CONTENT_TYPE, "text/calendar; charset=utf-8"), (header::CACHE_CONTROL, "private, max-age=300")], out.end()).into_response())
}

pub(crate) struct Cal { text: String, now: String }
impl Cal {
    pub fn new() -> Self { let mut c = Cal { text: String::new(), now: Utc::now().format("%Y%m%dT%H%M%SZ").to_string() }; for l in ["BEGIN:VCALENDAR", "VERSION:2.0", "PRODID:-//Keystead//Work//EN", "CALSCALE:GREGORIAN", "METHOD:PUBLISH", "X-WR-CALNAME:My work", "REFRESH-INTERVAL;VALUE=DURATION:PT1H", "X-PUBLISHED-TTL:PT1H"] { c.line(l); } c }
    /// A line holds at most 75 bytes; the rest goes on, indented.
    fn line(&mut self, l: &str) { let mut n = 0; for c in l.chars() { if n + c.len_utf8() > 74 { self.text += "\r\n "; n = 1; } self.text.push(c); n += c.len_utf8(); } self.text += "\r\n"; }
    fn event(&mut self, id: &str, name: &str, about: &str, url: &str, when: [String; 2]) {
        let esc = |s: &str| s.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace(['\r', '\n'], " ");
        let stamp = format!("DTSTAMP:{}", self.now); let about = [about, url].iter().filter(|s| !s.is_empty()).map(|s| esc(s)).collect::<Vec<_>>().join("\\n");
        for l in ["BEGIN:VEVENT".into(), format!("UID:{id}@keystead"), stamp, format!("SUMMARY:{}", esc(name)), format!("DESCRIPTION:{about}"), format!("URL:{url}")].iter().chain(&when) { self.line(l); }
        self.line("TRANSP:TRANSPARENT"); self.line("END:VEVENT");
    }
    /// Whole days; the end is the day after the last one.
    fn day(&mut self, id: &str, name: &str, about: &str, from: NaiveDate, to: NaiveDate, url: &str) { let to = to.max(from) + Days::new(1); self.event(id, name, about, url, [format!("DTSTART;VALUE=DATE:{}", from.format("%Y%m%d")), format!("DTEND;VALUE=DATE:{}", to.format("%Y%m%d"))]); }
    pub fn time(&mut self, id: &str, name: &str, from: DateTime<Utc>, to: DateTime<Utc>, url: &str) { self.event(id, name, "", url, [format!("DTSTART:{}", from.format("%Y%m%dT%H%M%SZ")), format!("DTEND:{}", to.format("%Y%m%dT%H%M%SZ"))]); }
    pub fn end(mut self) -> String { self.line("END:VCALENDAR"); self.text }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn long_and_awkward_text_stays_one_event() {
        let mut c = Cal::new(); let d = NaiveDate::from_ymd_opt(2026, 3, 31).unwrap(); c.day("1", &format!("Pläne, Skizzen; {}\nEND:VEVENT", "ü".repeat(80)), "", d, d, "https://x.test"); let t = c.end();
        assert!(t.contains("SUMMARY:Pläne\\, Skizzen\\; ") && t.contains("DTEND;VALUE=DATE:20260401")); assert!(t.split("\r\n").all(|l| l.len() <= 75)); assert_eq!(t.matches("\r\nEND:VEVENT").count(), 1);
    }
}
