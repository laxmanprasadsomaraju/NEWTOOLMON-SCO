//! Meetings: what they are about, how they repeat, what they use, and who is told.
//! Repeated ones are ordinary meetings that share a `series_id`, so each can be moved, logged or called off by itself.
use super::{rules, util::*};
use crate::{auth::valid_email, crud, ctx::{App, Ctx, Tx, Who}, error::{Error, Result, field}, platform::mail::{self, Mail, Purpose}};
use axum::{Json, Router, extract::{Path, Query}, routing::{get, patch}};
use chrono::{DateTime, Months, NaiveDate, NaiveTime, TimeDelta, Utc};
use chrono_tz::Tz;
use keystead_core::{caps::{Access, Module}, ical, recur};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/calendar/meetings/{id}", patch(change_h).delete(cancel_h)).route("/calendar/resources", get(resources_h)) }

/// A series ends after this many or two years, whichever comes first; until then it is all in the calendar.
const MOST: usize = 200;
fn at(v: &Value) -> Option<DateTime<Utc>> { v.as_str().and_then(|s| s.parse().ok()) }
fn ids(v: &Value) -> Vec<Uuid> { v.as_array().into_iter().flatten().filter_map(id).collect() }
/// The guests of a meeting by address, with the name if one was given.
fn guests(v: &Value) -> Vec<(String, Option<String>)> { v.as_array().into_iter().flatten().filter_map(|g| Some((g["email"].as_str()?.to_string(), g["name"].as_str().map(Into::into)))).collect() }

pub async fn before_write(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    if let Some(u) = text(b, "video_url").map(str::trim).map(str::to_string) {
        if u.is_empty() { b.insert("video_url".into(), Value::Null); } else if u.len() > 2000 || !url::Url::parse(&u).is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some()) { return field("video_url", "Enter a web address that starts with https://"); } else { b.insert("video_url".into(), json!(u)); }
    }
    if changes(b, old, "guests") {
        let Some(l) = b["guests"].as_array() else { return field("guests", "Use a list of {email, name}") }; if l.len() > 50 { return field("guests", "Ask up to 50 guests"); }
        let (mut out, mut seen) = (vec![], BTreeSet::new());
        for g in l { let mail = g.as_str().or_else(|| g["email"].as_str()).unwrap_or_default().trim().to_lowercase(); if !valid_email(&mail) { return field("guests", format!("“{}” is not an email address", mail.chars().take(80).collect::<String>())); }
            if seen.insert(mail.clone()) { let mut v = json!({"email": mail}); if let Some(n) = g["name"].as_str().map(str::trim).filter(|n| !n.is_empty()) { v["name"] = json!(n.chars().take(120).collect::<String>()); } out.push(v); } }
        b.insert("guests".into(), out.into());
    }
    if changes(b, old, "reminders") {
        let l: Option<BTreeSet<i64>> = b["reminders"].as_array().and_then(|l| l.iter().map(Value::as_i64).collect()); let Some(l) = l.filter(|l| l.len() <= 5 && l.iter().all(|m| (0..=40_320).contains(m))) else { return field("reminders", "Up to five numbers of minutes before the meeting, four weeks at most") }; b.insert("reminders".into(), json!(l));
    }
    if changes(b, old, "repeats") && !b["repeats"].is_null() {
        if old.is_some() { return field("repeats", "How a meeting repeats is changed for all that follow: PATCH /calendar/meetings/{id} with scope following"); }
        if at(after(b, old, "starts_at")).is_none() { return field("starts_at", "A meeting that repeats needs a start"); } check_rule(&b["repeats"])?;
    }
    // The task says which project it is, the project which client, unless somebody said so themselves.
    if changes(b, old, "item_id") && after(b, old, "project_id").is_null() && let Some(i) = id(after(b, old, "item_id")) && let Some(p) = super::time::project_of(tx, i).await? { b.insert("project_id".into(), json!(p)); }
    if let Some(ph) = id(after(b, old, "phase_id")) && ["phase_id", "project_id"].iter().any(|k| changes(b, old, k)) {
        let p: Option<Uuid> = sqlx::query_scalar("select project_id from project_phases where id = $1").bind(ph).fetch_optional(&mut *tx.c).await?;
        if after(b, old, "project_id").is_null() { b.insert("project_id".into(), json!(p)); } else if id(after(b, old, "project_id")) != p { if changes(b, old, "phase_id") { return field("phase_id", "This phase belongs to another project"); } b.insert("phase_id".into(), Value::Null); }
    }
    if old.is_none() && after(b, old, "company_id").is_null() && let Some(p) = id(after(b, old, "project_id")) && let Some(c) = sqlx::query_scalar::<_, Option<Uuid>>("select company_id from projects where id = $1").bind(p).fetch_optional(&mut *tx.c).await?.flatten() { b.insert("company_id".into(), json!(c)); }
    let owner = id(after(b, old, "owner_id")).or(tx.who.user);
    if after(b, old, "all_day") == &json!(true) && ["all_day", "starts_at", "ends_at"].iter().any(|k| changes(b, old, k)) && let (Some(s), Some(u)) = (at(after(b, old, "starts_at")), owner) {
        let tz = rules::zone(tx, u).await?; let day = |t: DateTime<Utc>| t.with_timezone(&tz).date_naive(); let e = at(after(b, old, "ends_at")).unwrap_or(s); let last = day((e - TimeDelta::seconds(1)).max(s));
        b.insert("starts_at".into(), json!(ical::local(tz, day(s).and_time(NaiveTime::MIN)))); b.insert("ends_at".into(), json!(ical::local(tz, last.succ_opt().unwrap_or(last).and_time(NaiveTime::MIN))));
    }
    if ["starts_at", "ends_at", "resource_ids"].iter().any(|k| changes(b, old, k)) {
        let had = old.map(|o| ids(&o["resource_ids"])).unwrap_or_default(); let want = ids(after(b, old, "resource_ids")); if want.is_empty() { return Ok(()); }
        let Some(s) = at(after(b, old, "starts_at")) else { return field("starts_at", "Say when, to use a room or equipment") }; let e = at(after(b, old, "ends_at")).unwrap_or(s);
        let new: Vec<Uuid> = want.iter().filter(|w| !had.contains(w)).copied().collect(); let off: Option<String> = sqlx::query_scalar("select name from bookable_resources where id = any($1) and (not active or deleted_at is not null) limit 1").bind(&new).fetch_optional(&mut *tx.c).await?;
        if let Some(n) = off { return field("resource_ids", format!("{n} can't be booked any more")); }
        taken(tx, &want, s, e, old.and_then(|o| id(&o["id"])), old.and_then(|o| id(&o["series_id"])), None).await?;
    }
    Ok(())
}
/// Says which one is taken, before the database would. It is the database that makes sure.
async fn taken(tx: &mut Tx, want: &[Uuid], s: DateTime<Utc>, e: DateTime<Utc>, but: Option<Uuid>, series: Option<Uuid>, day: Option<NaiveDate>) -> Result<()> {
    let n: Option<String> = sqlx::query_scalar("select r.name from resource_uses u join bookable_resources r on r.id = u.resource_id where u.resource_id = any($1) and u.during && tstzrange($2, greatest($3, $2 + interval '15 minutes')) and u.activity_id is distinct from $4 and not exists (select 1 from activities a where a.id = u.activity_id and (a.series_id = $5 or a.id = $5)) order by r.name limit 1").bind(want).bind(s).bind(e).bind(but).bind(series).fetch_optional(&mut *tx.c).await?;
    match n { Some(n) => Err(Error::Conflict(match day { Some(d) => format!("{n} is already taken on {}", d.format("%-d %B %Y")), None => format!("{n} is already taken at that time") })), None => Ok(()) }
}

fn check_rule(r: &Value) -> Result<()> {
    let bad = |m: &str| field::<()>("repeats", m); let Some(o) = r.as_object() else { return bad("Use {freq, interval, until or count}") };
    if let Some(k) = o.keys().find(|k| !["freq", "interval", "until", "count"].contains(&k.as_str())) { return bad(&format!("There is no `{k}` here")); }
    if !matches!(r["freq"].as_str(), Some("daily" | "workdays" | "weekly" | "monthly" | "yearly")) { return bad("Repeats daily, on workdays, weekly, monthly or yearly"); }
    if !r["interval"].is_null() && !r["interval"].as_u64().is_some_and(|n| (1..=52).contains(&n)) { return bad("Every 1 to 52"); }
    if !r["count"].is_null() && !r["count"].as_u64().is_some_and(|n| (2..=MOST as u64).contains(&n)) { return bad(&format!("From 2 to {MOST} times")); }
    if !r["until"].is_null() && date(&r["until"]).is_none() { return bad("The last day must be a date"); } Ok(())
}
/// The days after the first one.
fn days(r: &Value, first: NaiveDate, workdays: &[i32]) -> Result<Vec<NaiveDate>> {
    use chrono::Datelike;
    let last = first.checked_add_months(Months::new(24)).unwrap_or(first); let last = date(&r["until"]).map_or(last, |u| u.min(last)); let most = r["count"].as_u64().map_or(MOST, |n| n as usize) - 1;
    let work = r["freq"] == "workdays"; let mut rule = json!({"freq": if work { json!("daily") } else { r["freq"].clone() }, "interval": if work { json!(1) } else { r["interval"].clone() }}); if r["freq"] == "monthly" || r["freq"] == "yearly" { rule["day"] = json!(first.day()); }
    let (mut out, mut d) = (vec![], first); while out.len() < most { d = recur::next_date(&rule, d).map_err(|m| Error::Field { field: "repeats".into(), message: m })?; if d > last { break; }
        if !work || workdays.contains(&(d.weekday().number_from_monday() as i32)) { out.push(d); } } Ok(out)
}
/// Puts the rest of a series into the calendar, at the same local time also after the clocks change.
async fn repeat(tx: &mut Tx, first: Uuid) -> Result<()> {
    type Row = (DateTime<Utc>, Option<DateTime<Utc>>, Option<Uuid>, Value, Vec<Uuid>); let (s, e, owner, rule, res): Row = sqlx::query_as("select starts_at, ends_at, owner_id, repeats, resource_ids from activities where id = $1").bind(first).fetch_one(&mut *tx.c).await?;
    let tz = match owner.or(tx.who.user) { Some(u) => rules::zone(tx, u).await?, None => Tz::UTC }; let work: Vec<i32> = sqlx::query_scalar("select workdays from orgs where id = cur_org()").fetch_one(&mut *tx.c).await?;
    let local = s.with_timezone(&tz).naive_local(); let long = e.map(|e| e.with_timezone(&tz).naive_local() - local);
    let starts: Vec<DateTime<Utc>> = days(&rule, local.date(), &work)?.into_iter().map(|d| ical::local(tz, d.and_time(local.time()))).collect(); let ends: Vec<Option<DateTime<Utc>>> = starts.iter().map(|s| long.map(|l| ical::local(tz, s.with_timezone(&tz).naive_local() + l))).collect();
    if !res.is_empty() { for (s, e) in starts.iter().zip(&ends) { taken(tx, &res, *s, e.unwrap_or(*s), None, Some(first), Some(s.with_timezone(&tz).date_naive())).await?; } }
    sqlx::query("update activities set series_id = id where id = $1").bind(first).execute(&mut *tx.c).await?;
    sqlx::query("insert into activities (kind, subject, body, company_id, contact_id, deal_id, owner_id, attendee_ids, custom, project_id, phase_id, item_id, work_type_id, billable, place, video_url, all_day, private, shows_as, repeats, series_id, reminders, guests, resource_ids, starts_at, ends_at)
        select a.kind, a.subject, a.body, a.company_id, a.contact_id, a.deal_id, a.owner_id, a.attendee_ids, a.custom, a.project_id, a.phase_id, a.item_id, a.work_type_id, a.billable, a.place, a.video_url, a.all_day, a.private, a.shows_as, a.repeats, a.id, a.reminders, a.guests, a.resource_ids, t.s, t.e
        from activities a cross join unnest($2::timestamptz[], $3::timestamptz[]) t(s, e) where a.id = $1").bind(first).bind(&starts).bind(&ends).execute(&mut *tx.c).await?; Ok(())
}

/// While a whole series is changed, its guests hear about it once and not for each meeting.
async fn hush(tx: &mut Tx, on: bool) -> Result<()> { sqlx::query("select set_config('app.hush', $1, true)").bind(if on { "on" } else { "" }).execute(&mut *tx.c).await?; Ok(()) }
pub async fn changed(tx: &mut Tx, activity: Uuid, old: Option<&Value>, gone: bool) -> Result<()> {
    if sqlx::query_scalar::<_, bool>("select coalesce(current_setting('app.hush', true), '') = 'on'").fetch_one(&mut *tx.c).await? { return Ok(()); }
    let now: Value = sqlx::query_scalar("select to_jsonb(a) from activities a where id = $1").bind(activity).fetch_one(&mut *tx.c).await?;
    if old.is_none() && !now["repeats"].is_null() && now["series_id"].is_null() { repeat(tx, activity).await?; }
    tell(tx, &now, old, gone).await
}
fn rhythm(r: &Value) -> String {
    let n = r["interval"].as_u64().unwrap_or(1); let every = |one: &str, many: &str| if n == 1 { format!("Every {one}") } else { format!("Every {n} {many}") };
    let mut s = match r["freq"].as_str() { Some("daily") => every("day", "days"), Some("workdays") => "Every working day".into(), Some("weekly") => every("week", "weeks"), Some("monthly") => every("month", "months"), Some("yearly") => every("year", "years"), _ => return String::new() };
    if let Some(u) = date(&r["until"]) { s += &format!(" until {}", u.format("%-d %B %Y")); } else if let Some(c) = r["count"].as_u64() { s += &format!(", {c} times"); } s
}
/// Guests get what the organiser wrote for them: subject, time, place, link and description. Nothing about the project, the client's record or each other.
async fn tell(tx: &mut Tx, a: &Value, old: Option<&Value>, gone: bool) -> Result<()> {
    let now = guests(&a["guests"]); let had = old.map(|o| guests(&o["guests"])).unwrap_or_default(); if now.is_empty() && had.is_empty() || !matches!(a["kind"].as_str(), Some("meeting" | "call")) { return Ok(()); }
    let (Some(activity), Some(s)) = (id(&a["id"]), at(&a["starts_at"])) else { return Ok(()) }; if s <= Utc::now() { return Ok(()); }
    let moved = old.is_some_and(|o| at(&o["starts_at"]) != Some(s) || at(&o["ends_at"]) != at(&a["ends_at"])); let other = old.is_some_and(|o| ["subject", "place", "video_url", "body", "repeats"].iter().any(|k| o[*k] != a[*k]));
    let mail_of = |l: &[(String, Option<String>)], m: &str| l.iter().any(|g| g.0 == m); let owner = id(&a["owner_id"]).or(tx.who.user); let tz = match owner { Some(u) => rules::zone(tx, u).await?, None => Tz::UTC };
    let host: String = sqlx::query_scalar("select coalesce((select name from users where id = $1), '') || ', ' || (select name from orgs where id = cur_org())").bind(owner).fetch_one(&mut *tx.c).await?;
    let l = s.with_timezone(&tz); let end = at(&a["ends_at"]).map(|e| e.with_timezone(&tz)); let when = if a["all_day"] == true { format!("{}, all day", l.format("%A %-d %B %Y")) } else { format!("{}{} ({})", l.format("%A %-d %B %Y, %H:%M"), end.map(|e| format!(" to {}", e.format("%H:%M"))).unwrap_or_default(), tz.name().replace('_', " ")) };
    let get = |k: &str| a[k].as_str().map(str::trim).filter(|s| !s.is_empty()); let subject = get("subject").unwrap_or("Meeting"); let about = [Some(when.clone()), Some(rhythm(&a["repeats"])).filter(|r| !r.is_empty()), get("place").map(Into::into), get("body").map(|b| format!("\n{b}")), Some(format!("\nOrganised by {host}"))].into_iter().flatten().collect::<Vec<_>>().join("\n");
    for (mail, _) in now.iter().chain(had.iter().filter(|h| !mail_of(&now, &h.0))) {
        let (title, body) = if gone || !mail_of(&now, mail) { if gone || mail_of(&had, mail) { (format!("Cancelled: {subject}"), format!("This meeting won't take place for you:\n{when}")) } else { continue } } else if !mail_of(&had, mail) { (format!("Invitation: {subject}"), about.clone()) } else if moved { (format!("New time: {subject}"), about.clone()) } else if other { (format!("Changed: {subject}"), about.clone()) } else { continue };
        let button = get("video_url").filter(|_| !title.starts_with("Cancelled")).map(|u| ("Join online", u));
        mail::queue(tx, Mail { to: mail, subject: &title, heading: &title, body: &body, button, related: Some(("activity", activity)), purpose: Purpose::Transactional, ..Default::default() }).await?;
    }
    Ok(())
}

#[derive(Default, Deserialize, PartialEq, Clone, Copy)] #[serde(rename_all = "snake_case")] enum Scope { #[default] One, Following }
#[derive(Deserialize)] struct Which { #[serde(default)] scope: Scope }
/// This meeting and all later ones of its series, the first of them being this one.
async fn following(tx: &mut Tx, this: &Value) -> Result<Vec<Uuid>> {
    let Some(s) = id(&this["series_id"]) else { return Ok(vec![id(&this["id"]).unwrap_or_default()]) };
    Ok(sqlx::query_scalar("select id from activities where series_id = $1 and starts_at >= $2 and deleted_at is null order by starts_at, id").bind(s).bind(at(&this["starts_at"])).fetch_all(&mut *tx.c).await?)
}
async fn change_h(ctx: Ctx, Path(which): Path<Uuid>, Query(w): Query<Which>, Json(b): Json<Map<String, Value>>) -> Result<Json<Value>> {
    let mut own = ctx.tx().await?; let tx = &mut own; let r = crud::resource("activities")?; let this = crud::fetch(tx, r, which).await?;
    if w.scope == Scope::One { let v = crud::update(tx, r, which, Value::Object(b)).await?; own.commit().await?; return Ok(Json(json!({"meeting": v, "changed": 1}))); }
    let mut b = b; let rule = b.shift_remove("repeats").filter(|n| *n != this["repeats"]); if let Some(n) = rule.as_ref().filter(|n| !n.is_null()) { check_rule(n)?; }
    let mut list = following(tx, &this).await?; hush(tx, true).await?;
    // Another rhythm: the later ones go, and new ones follow from this one.
    if rule.is_some() { for i in list.drain(1..) { crud::delete(tx, r, i).await?; } }
    let owner = id(b.get("owner_id").unwrap_or(&this["owner_id"])).or(tx.who.user); let tz = match owner { Some(u) => rules::zone(tx, u).await?, None => Tz::UTC }; let local = |t: DateTime<Utc>| t.with_timezone(&tz).naive_local();
    let (was, wase) = (at(&this["starts_at"]), at(&this["ends_at"])); let start = b.get("starts_at").and_then(at).or(was); let end = b.get("ends_at").and_then(at).or(match (wase, was, start) { (Some(e), Some(a), Some(s)) => Some(s + (e - a)), (e, ..) => e }); let timed = b.contains_key("starts_at") || b.contains_key("ends_at");
    // Moved past each other, two of them may want the same room for a moment.
    sqlx::query("set constraints resource_uses_once deferred").execute(&mut *tx.c).await?;
    for i in &list {
        let mut p = b.clone();
        if timed && let (Some(was), Some(start)) = (was, start) {
            let row: DateTime<Utc> = sqlx::query_scalar("select starts_at from activities where id = $1").bind(i).fetch_one(&mut *tx.c).await?; let days = local(start).date() - local(was).date(); let s = (local(row).date() + days).and_time(local(start).time());
            p.insert("starts_at".into(), json!(ical::local(tz, s))); if let Some(e) = end { p.insert("ends_at".into(), json!(ical::local(tz, s + (local(e) - local(start))))); }
        }
        if !p.is_empty() { crud::update(tx, r, *i, Value::Object(p)).await?; }
    }
    if let Some(n) = rule { sqlx::query("update activities set repeats = $2, series_id = null where id = $1").bind(which).bind((!n.is_null()).then_some(&n)).execute(&mut *tx.c).await?; if !n.is_null() { repeat(tx, which).await?; } }
    sqlx::query("set constraints resource_uses_once immediate").execute(&mut *tx.c).await?; hush(tx, false).await?;
    let v = crud::fetch(tx, r, which).await?; tell(tx, &v, Some(&this), false).await?; let n = following(tx, &v).await?.len(); own.commit().await?; Ok(Json(json!({"meeting": v, "changed": n})))
}
async fn cancel_h(ctx: Ctx, Path(which): Path<Uuid>, Query(w): Query<Which>) -> Result<Json<Value>> {
    let mut own = ctx.tx().await?; let tx = &mut own; let r = crud::resource("activities")?; let this = crud::fetch(tx, r, which).await?;
    let list = if w.scope == Scope::One { vec![which] } else { following(tx, &this).await? }; let all = list.len() > 1; if all { hush(tx, true).await?; } for i in &list { crud::delete(tx, r, *i).await?; }
    if all { hush(tx, false).await?; tell(tx, &this, Some(&this), true).await?; } own.commit().await?; Ok(Json(json!({"cancelled": list.len()})))
}

#[derive(Deserialize)] struct Free { start: DateTime<Utc>, end: DateTime<Utc>, /** The meeting being changed. */ but: Option<Uuid> }
/// Rooms and equipment, and whether each is free then. Who has it isn't said.
async fn resources_h(ctx: Ctx, Query(q): Query<Free>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Crm, Access::Read)?; tx.who.need(Module::Resourcing, Access::Read)?; if q.end < q.start { return field("end", "The end can't be before the start"); }
    Ok(Json(sqlx::query_scalar("select coalesce(jsonb_agg(jsonb_build_object('id', r.id, 'name', r.name, 'kind', r.kind, 'place', r.place, 'seats', r.seats, 'free', not exists (select 1 from resource_uses u where u.resource_id = r.id and u.activity_id is distinct from $3 and u.during && tstzrange($1, greatest($2, $1 + interval '15 minutes')))) order by r.kind, r.name, r.id), '[]') from bookable_resources r where r.deleted_at is null and r.active").bind(q.start).bind(q.end).bind(q.but).fetch_one(&mut *tx.c).await?))
}
pub fn resource_rules(tx: &Tx) -> Result<()> { if tx.who.manages() { Ok(()) } else { Err(Error::Forbidden("Only managers set up rooms and equipment".into())) } }

/// Reminds everybody in a meeting of it. Each moment is claimed in the row, so several servers never remind twice, and a new time reminds again.
pub async fn remind_due(app: &App) -> Result<usize> {
    let orgs: Vec<Uuid> = { let mut all = Tx::all_orgs(&app.pool).await?; sqlx::query_scalar("select distinct org_id from activities a where deleted_at is null and reminders <> '[]' and starts_at > now() - interval '2 minutes' and starts_at < now() + interval '29 days'").fetch_all(&mut *all).await? }; let mut n = 0;
    for o in orgs {
        let mut tx = Tx::begin(&app.pool, Who::system(o, "system")).await?;
        type Due = (Uuid, String, DateTime<Utc>, Option<Uuid>, Vec<Uuid>, Option<String>);
        let due: Vec<Due> = sqlx::query_as("with d as (select a.id, array_agg(m || '@' || extract(epoch from a.starts_at)::bigint) k from activities a cross join lateral jsonb_array_elements_text(a.reminders) m where a.deleted_at is null and a.starts_at > now() - interval '2 minutes' and a.starts_at - make_interval(mins => m::int) <= now() and not (m || '@' || extract(epoch from a.starts_at)::bigint) = any(a.reminded) and a.kind in ('call','meeting','task') and not a.done group by 1)
            update activities a set reminded = a.reminded || d.k from d where a.id = d.id and not a.reminded && d.k returning a.id, a.subject, a.starts_at, a.owner_id, a.attendee_ids, coalesce(nullif(a.place, ''), a.video_url)").fetch_all(&mut *tx.c).await?;
        for (i, subject, start, owner, with, place) in due {
            for u in owner.into_iter().chain(with).collect::<BTreeSet<_>>() {
                let tz = rules::zone(&mut tx, u).await?; let l = start.with_timezone(&tz); let body = [Some(l.format("%A %-d %B, %H:%M").to_string()), place.clone()].into_iter().flatten().collect::<Vec<_>>().join("\n");
                notify(&mut tx, u, "meeting", &format!("Soon: {subject}"), Some(&body), ("activity", i), &format!("/calendar?date={}", l.date_naive())).await?; n += 1;
            }
        }
        tx.commit().await?;
    }
    Ok(n)
}
