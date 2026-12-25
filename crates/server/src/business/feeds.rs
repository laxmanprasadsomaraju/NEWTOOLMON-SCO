//! Calendars people connect: read every so often, kept private, and never written to.
//!
//! `provider` says how a calendar is reached. Today that is a private address any calendar program can give out; a
//! sign-in connection only needs its own arm in [`fetch`], everything after it stays the same.
use crate::{ctx::{App, Ctx, Tx, Who}, egress::{self, Req}, error::{Error, Result, bad, field, not_found}, sealed};
use axum::{Json, Router, extract::Path, http::StatusCode, routing::{get, post}};
use chrono::{DateTime, TimeDelta, Utc};
use keystead_core::{caps::{Access, Module}, ical};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new().route("/calendar/sources", get(list).post(add)).route("/calendar/sources/{id}", axum::routing::patch(change).delete(remove)).route("/calendar/sources/{id}/sync", post(sync_h))
}
const SHOWN: &str = "jsonb_build_object('id', s.id, 'provider', s.provider, 'name', s.name, 'color', s.color, 'host', s.host, 'share', s.share, 'emails', s.emails, 'enabled', s.enabled, 'synced_at', s.synced_at, 'next_sync_at', s.next_sync_at, 'last_error', s.last_error, 'events', (select count(*) from calendar_events e where e.source_id = s.id))";

async fn list(ctx: Ctx) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Time, Access::Read)?;
    let rows: Vec<(Value, Option<String>)> = sqlx::query_as(&format!("select {SHOWN}, s.address from calendar_sources s where user_id = cur_user() and deleted_at is null order by created_at, id")).fetch_all(&mut *tx.c).await?;
    let v: Vec<Value> = rows.into_iter().map(|(mut v, a)| { let of = a.and_then(|a| sealed::open(&ctx.app, &a).ok()).and_then(|a| owner(&a)); v["account"] = of.map(Value::from).unwrap_or_else(|| Some(v["emails"][0].clone()).filter(Value::is_string).unwrap_or_else(|| v["host"].clone())); v }).collect();
    Ok(Json(json!({"data": v})))
}
/// Whose account a calendar belongs to, when its address names one. Nothing else of the address is ever shown.
fn owner(address: &str) -> Option<String> {
    let u = url::Url::parse(address).ok()?; let parts: Vec<String> = u.path_segments()?.map(|s| url::form_urlencoded::parse(format!("x={}", s.replace('+', "%2B")).as_bytes()).next().map(|p| p.1.into_owned()).unwrap_or_default()).collect();
    parts.into_iter().find(|s| crate::auth::valid_email(s) && !s.contains("group.")).map(|s| s.to_lowercase())
}
async fn shown(tx: &mut Tx, id: Uuid) -> Result<Value> { sqlx::query_scalar(&format!("select {SHOWN} from calendar_sources s where id = $1 and user_id = cur_user() and deleted_at is null")).bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Calendar")) }

/// `webcal:` is https by another name.
fn address(app: &App, a: &str) -> Result<url::Url> {
    let a = a.trim(); let web = ["webcals://", "webcal://"].iter().find_map(|p| a.get(..p.len()).filter(|s| s.eq_ignore_ascii_case(p)).map(|_| format!("https://{}", &a[p.len()..])));
    match egress::check_url(app, web.as_deref().unwrap_or(a)) { Err(Error::Field { message, .. }) => field("address", message), r => r }
}
#[derive(Deserialize)] struct Add { address: String, name: Option<String>, color: Option<String>, share: Option<String>, #[serde(default)] emails: Vec<String> }
/// Reads the calendar before keeping it, so a wrong address is found out right away.
async fn add(ctx: Ctx, Json(b): Json<Add>) -> Result<(StatusCode, Json<Value>)> {
    ctx.who.need(Module::Time, Access::Write)?; ctx.app.limits.take("calendar-add", &ctx.user.to_string(), 30, 3600)?;
    check(b.share.as_deref(), b.color.as_deref(), &b.emails)?;
    let u = address(&ctx.app, &b.address)?;
    let n: i64 = { let mut tx = ctx.tx().await?; sqlx::query_scalar("select count(*) from calendar_sources where user_id = cur_user() and deleted_at is null").fetch_one(&mut *tx.c).await? };
    if n >= 20 { return bad("You can connect up to 20 calendars"); }
    let Got::New { text, etag, modified } = fetch(&ctx.app, "address", u.as_str(), None, None).await? else { return bad("The calendar sent nothing") };
    let mut tx = ctx.tx().await?;
    let feed = read(&mut tx, ctx.user, &b.emails, &text).await?;
    let name = b.name.filter(|n| !n.trim().is_empty()).unwrap_or(if feed.name.is_empty() { "Calendar".into() } else { feed.name.clone() });
    let id: Uuid = sqlx::query_scalar("insert into calendar_sources (user_id, name, color, address, host, share, emails, etag, modified, read_at, synced_at, next_sync_at) values (cur_user(), $1, coalesce($2, '#2f7de1'), $3, $4, coalesce($5, 'busy'), $6, $7, $8, now(), now(), now() + interval '15 minutes') returning id")
        .bind(name.chars().take(120).collect::<String>()).bind(b.color).bind(sealed::seal(&ctx.app, u.as_str())?).bind(u.host_str()).bind(b.share).bind(lower(&b.emails)).bind(etag).bind(modified).fetch_one(&mut *tx.c).await?;
    keep(&mut tx, id, ctx.user, &feed).await?;
    let v = shown(&mut tx, id).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(v)))
}
fn lower(e: &[String]) -> Vec<String> { e.iter().map(|x| x.trim().to_lowercase()).collect() }
fn check(share: Option<&str>, color: Option<&str>, emails: &[String]) -> Result<()> {
    if share.is_some_and(|s| !matches!(s, "busy" | "details")) { return field("share", "Others see either `busy` or `details`"); }
    if color.is_some_and(|c| c.len() != 7 || !c.starts_with('#') || !c[1..].bytes().all(|b| b.is_ascii_hexdigit())) { return field("color", "Use a colour like #2f7de1"); }
    if emails.len() > 10 || emails.iter().any(|e| !crate::auth::valid_email(e.trim())) { return field("emails", "Enter valid email addresses"); }
    Ok(())
}
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Change { name: Option<String>, color: Option<String>, share: Option<String>, enabled: Option<bool>, emails: Option<Vec<String>>, address: Option<String> }
async fn change(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Change>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Time, Access::Write)?; shown(&mut tx, id).await?;
    check(b.share.as_deref(), b.color.as_deref(), b.emails.as_deref().unwrap_or_default())?;
    if b.name.as_ref().is_some_and(|n| n.trim().is_empty()) { return field("name", "Give it a name"); }
    let u = match &b.address { Some(a) => Some(address(&ctx.app, a)?), None => None };
    let again = u.is_some() || b.emails.is_some() || b.enabled == Some(true);
    sqlx::query("update calendar_sources set name = coalesce($2, name), color = coalesce($3, color), share = coalesce($4, share), enabled = coalesce($5, enabled), emails = coalesce($6, emails), address = coalesce($7, address), host = coalesce($8, host), etag = case when $9 then null else etag end, modified = case when $9 then null else modified end, failures = case when $9 then 0 else failures end, next_sync_at = case when $9 then now() else next_sync_at end where id = $1")
        .bind(id).bind(b.name.map(|n| n.chars().take(120).collect::<String>())).bind(b.color).bind(b.share).bind(b.enabled).bind(b.emails.as_deref().map(lower)).bind(match &u { Some(u) => Some(sealed::seal(&ctx.app, u.as_str())?), None => None }).bind(u.as_ref().and_then(|u| u.host_str())).bind(again).execute(&mut *tx.c).await?;
    let v = shown(&mut tx, id).await?; tx.commit().await?; Ok(Json(v))
}
/// Disconnecting forgets the address and every event that came from it. Time already logged stays.
async fn remove(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> {
    let mut tx = ctx.tx().await?; let n = sqlx::query("delete from calendar_sources where id = $1 and user_id = cur_user()").bind(id).execute(&mut *tx.c).await?.rows_affected();
    if n == 0 { return Err(not_found("Calendar")); }
    tx.commit().await?; Ok(StatusCode::NO_CONTENT)
}
async fn sync_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    ctx.app.limits.take("calendar-sync", &ctx.user.to_string(), 30, 600)?;
    { let mut tx = ctx.tx().await?; shown(&mut tx, id).await?; }
    sync(&ctx.app, ctx.who.org, id).await?;
    let mut tx = ctx.tx().await?; Ok(Json(shown(&mut tx, id).await?))
}

enum Got { Same, New { text: String, etag: Option<String>, modified: Option<String> } }
/// Reads a calendar through the protected way out. Every redirect is checked like the address itself.
async fn fetch(app: &App, provider: &str, address: &str, etag: Option<&str>, modified: Option<&str>) -> Result<Got> {
    if provider != "address" { return bad("This kind of calendar isn't available here yet"); }
    let mut at = address.to_string();
    for _ in 0..4 {
        let mut r = Req::new(reqwest::Method::GET, &at).header("accept", "text/calendar, text/plain;q=0.8, */*;q=0.5"); r.timeout = std::time::Duration::from_secs(30); r.max_bytes = 10 << 20;
        if let Some(e) = etag { r = r.header("if-none-match", e); }
        if let Some(m) = modified { r = r.header("if-modified-since", m); }
        let res = egress::send(app, r).await?; let head = |k: &str| res.headers.get(k).and_then(|v| v.to_str().ok()).map(str::to_string);
        match res.status {
            200 => return Ok(Got::New { etag: head("etag"), modified: head("last-modified"), text: String::from_utf8_lossy(&res.body).into_owned() }),
            304 => return Ok(Got::Same),
            301 | 302 | 303 | 307 | 308 => { let to = head("location").and_then(|l| url::Url::parse(&at).ok()?.join(&l).ok()); let Some(to) = to else { return bad("The calendar moved without saying where") }; at = to.into(); }
            401 | 403 => return bad("The calendar refused access. Copy its private address again."),
            404 | 410 => return bad("There is no calendar at this address any more"),
            s => return bad(format!("The calendar's server answered with an error ({s})")),
        }
    }
    bad("The calendar's address keeps leading somewhere else")
}
async fn read(tx: &mut Tx, user: Uuid, emails: &[String], text: &str) -> Result<ical::Feed> {
    let tz = super::rules::zone(tx, user).await?; let mine: String = sqlx::query_scalar("select lower(email) from users where id = $1").bind(user).fetch_one(&mut *tx.c).await?;
    let mut me = lower(emails); me.push(mine); let now = Utc::now(); let text = text.to_string();
    let feed = tokio::task::spawn_blocking(move || ical::read(&text, &ical::Window { from: now - TimeDelta::days(62), to: now + TimeDelta::days(370), home: tz, me: &me, limit: 5000 })).await.map_err(anyhow::Error::from)?;
    match feed { Ok(f) => Ok(f), Err(_) => bad("That address doesn't lead to a calendar. Copy the private address in iCal format.") }
}
async fn keep(tx: &mut Tx, source: Uuid, user: Uuid, feed: &ical::Feed) -> Result<()> {
    let clip = |s: &str, n: usize| s.chars().take(n).collect::<String>();
    // What this app put into the other calendar doesn't come back as something new.
    let rows: Vec<Value> = feed.events.iter().filter(|e| !e.key.contains("@keystead@")).map(|e| json!({"key": clip(&e.key, 500), "title": clip(&e.title, 300), "starts_at": e.start, "ends_at": e.end, "all_day": e.days.is_some(), "start_date": e.days.map(|d| d.0), "end_date": e.days.map(|d| d.1), "location": clip(&e.location, 300), "url": clip(&e.url, 1000), "organizer": e.organizer,
        "attendees": e.attendees.iter().take(50).map(|a| json!({"email": clip(&a.email, 200), "name": clip(&a.name, 120), "answer": a.answer})).collect::<Vec<_>>(), "answer": e.answer, "free": e.free, "private": e.private})).collect();
    let rows = Value::Array(rows); const COLS: &str = "title, starts_at, ends_at, all_day, start_date, end_date, location, url, organizer, attendees, answer, free, private";
    sqlx::query("delete from calendar_events where source_id = $1 and key not in (select x->>'key' from jsonb_array_elements($2) x)").bind(source).bind(&rows).execute(&mut *tx.c).await?;
    sqlx::query(&format!("insert into calendar_events (source_id, user_id, key, {COLS}) select distinct on (key) $1, $2, key, {COLS} from jsonb_populate_recordset(null::calendar_events, $3)
        on conflict (source_id, key) do update set ({COLS}) = ({}) where ({}) is distinct from ({})", COLS.split(", ").map(|c| format!("excluded.{c}")).collect::<Vec<_>>().join(", "), COLS.split(", ").map(|c| format!("calendar_events.{c}")).collect::<Vec<_>>().join(", "), COLS.split(", ").map(|c| format!("excluded.{c}")).collect::<Vec<_>>().join(", "))).bind(source).bind(user).bind(&rows).execute(&mut *tx.c).await?;
    Ok(())
}
type Row = (Uuid, String, Option<String>, Vec<String>, Option<String>, Option<String>, Option<DateTime<Utc>>, i32);
/// Reads one calendar again. A failure is kept with it, for its owner to see, and the next try waits longer.
pub async fn sync(app: &App, org: Uuid, id: Uuid) -> Result<()> {
    let begin = async || Tx::begin(&app.pool, Who::system(org, "system")).await;
    let row: Option<Row> = { let mut tx = begin().await?; sqlx::query_as("select user_id, provider, address, emails, etag, modified, read_at, failures from calendar_sources where id = $1 and deleted_at is null").bind(id).fetch_optional(&mut *tx.c).await? };
    let Some((user, provider, sealed_address, emails, etag, modified, read_at, failures)) = row else { return Ok(()) };
    // Repeating events are worked out up to a year ahead, so the file is read in full once a day even if it hasn't changed.
    let fresh = read_at.is_some_and(|t| Utc::now() - t < TimeDelta::hours(20)); let (etag, modified) = if fresh { (etag, modified) } else { (None, None) };
    let done = async {
        let got = fetch(app, &provider, &sealed::open(app, sealed_address.as_deref().unwrap_or_default())?, etag.as_deref(), modified.as_deref()).await?;
        let mut tx = begin().await?;
        if let Got::New { text, etag, modified } = got {
            let feed = read(&mut tx, user, &emails, &text).await?; keep(&mut tx, id, user, &feed).await?;
            sqlx::query("update calendar_sources set etag = $2, modified = $3, read_at = now() where id = $1").bind(id).bind(etag).bind(modified).execute(&mut *tx.c).await?;
        }
        sqlx::query("update calendar_sources set synced_at = now(), next_sync_at = now() + interval '15 minutes', failures = 0, last_error = null where id = $1").bind(id).execute(&mut *tx.c).await?;
        tx.commit().await
    }.await;
    if let Err(e) = done {
        let mut tx = begin().await?; let (_, _, message, _) = e.parts(); if matches!(e, Error::Internal(_) | Error::Db(_)) { tracing::error!(%org, source = %id, error = ?e, "reading a calendar failed"); }
        sqlx::query("update calendar_sources set failures = failures + 1, last_error = $2, next_sync_at = now() + make_interval(mins => $3) where id = $1").bind(id).bind(message).bind((15 << failures.clamp(0, 6)).min(720)).execute(&mut *tx.c).await?;
        tx.commit().await?;
    }
    Ok(())
}
/// Reads the calendars whose turn it is. Claiming them moves their next turn, so two servers never read the same one.
pub async fn run_due(app: &App) -> Result<usize> {
    let mut all = Tx::all_orgs(&app.pool).await?;
    let due: Vec<(Uuid, Uuid)> = sqlx::query_as("update calendar_sources set next_sync_at = now() + interval '10 minutes' where id in (select s.id from calendar_sources s where s.enabled and s.deleted_at is null and s.next_sync_at <= now() and exists (select 1 from memberships m where m.org_id = s.org_id and m.user_id = s.user_id and m.active) order by s.next_sync_at limit 40 for update of s skip locked) returning org_id, id").fetch_all(&mut *all).await?;
    all.commit().await?; let n = due.len(); let mut going = tokio::task::JoinSet::new();
    for (org, id) in due { let app = app.clone(); if going.len() >= 4 { going.join_next().await; } going.spawn(async move { if let Err(e) = sync(&app, org, id).await { tracing::error!(%org, source = %id, error = ?e, "reading a calendar failed"); } }); }
    while going.join_next().await.is_some() {}
    Ok(n)
}
