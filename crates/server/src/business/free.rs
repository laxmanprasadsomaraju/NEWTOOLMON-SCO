//! When people are free: inside their working hours, away from holidays, days off and everything in their calendars.
//! Worked out by the system, so it is right whoever asks. Only free times leave this file, never what fills the others.
use super::rules;
use crate::{ctx::{App, Ctx, Tx, Who}, error::{Result, field}};
use axum::{Json, Router, extract::Query, routing::get};
use chrono::{DateTime, Days, NaiveDate, NaiveTime, TimeDelta, Utc};
use keystead_core::{caps::{Access, Module}, ical, slots::{self, Span}};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/calendar/free", get(free_h)) }

/// The days somebody works, each with their hours in their own time zone. A day with a holiday or time off in it, even half a one, isn't offered.
pub async fn workdays(tx: &mut Tx, user: Uuid, from: NaiveDate, to: NaiveDate) -> Result<Vec<(NaiveDate, Span)>> {
    let tz = rules::zone(tx, user).await?;
    let days: Vec<(NaiveDate, f64, String)> = sqlx::query_as("select d.day, d.contract::float8, coalesce((select s.day_start from work_schedules s where s.user_id = d.user_id and s.starts_on <= d.day and s.deleted_at is null order by s.starts_on desc limit 1), '09:00') from people_days($2, $3) d where d.user_id = $1 and d.capacity > 0 and d.holiday = 0 and d.off = 0 order by d.day").bind(user).bind(from).bind(to).fetch_all(&mut *tx.c).await?;
    // More than six hours have an hour's break in them, as the calendar shades them.
    Ok(days.into_iter().filter_map(|(d, h, s)| { let a = ical::local(tz, d.and_time(NaiveTime::parse_from_str(&s, "%H:%M").ok()?)); Some((d, (a, a + TimeDelta::minutes((h * 60.0).round() as i64 + if h > 6.0 { 60 } else { 0 })))) }).collect())
}
/// Everything that fills somebody's time but the meeting `but`: meetings, connected events that aren't marked free or declined, planned work, blocked hours.
pub async fn taken(tx: &mut Tx, user: Uuid, a: DateTime<Utc>, z: DateTime<Utc>, but: Option<Uuid>) -> Result<Vec<Span>> {
    let tz = rules::zone(tx, user).await?; let (otz, _) = crate::platform::local_day(tx).await?;
    let mut l: Vec<Span> = sqlx::query_as("select starts_at, greatest(ends_at, starts_at + interval '30 minutes') from activities where deleted_at is null and id is distinct from $4 and kind in ('call','meeting','task') and shows_as = 'busy' and (owner_id = $1 or $1 = any(attendee_ids)) and starts_at < $3 and greatest(ends_at, starts_at + interval '30 minutes') > $2
        union all select started_at, ended_at from time_entries where user_id = $1 and deleted_at is null and status = 'planned' and started_at < $3 and ended_at > $2
        union all select e.starts_at, e.ends_at from calendar_events e join calendar_sources s on s.id = e.source_id and s.enabled and s.deleted_at is null where e.user_id = $1 and not e.all_day and not e.free and e.answer <> 'declined' and e.starts_at < $3 and e.ends_at > $2").bind(user).bind(a).bind(z).bind(but).fetch_all(&mut *tx.c).await?;
    // Private meetings can't be read by others, but their time is taken all the same.
    l.extend(sqlx::query_as::<_, Span>("select starts_at, ends_at from private_meetings(array[$1]::uuid[], $2, $3) where id is distinct from $4").bind(user).bind(a).bind(z).bind(but).fetch_all(&mut *tx.c).await?);
    let (from, to) = ((a - TimeDelta::days(1)).date_naive(), (z + TimeDelta::days(1)).date_naive());
    let whole: Vec<(NaiveDate, NaiveDate)> = sqlx::query_as("select e.start_date, coalesce(e.end_date, e.start_date) from calendar_events e join calendar_sources s on s.id = e.source_id and s.enabled and s.deleted_at is null where e.user_id = $1 and e.all_day and not e.free and e.answer <> 'declined' and e.start_date <= $3 and coalesce(e.end_date, e.start_date) >= $2
        union all select start_date, end_date from time_off where user_id = $1 and deleted_at is null and status = 'approved' and start_date <= $3 and end_date >= $2
        union all select b.start_date, b.end_date from time_blocks b where b.deleted_at is null and (b.start_time is null or b.end_time is null) and blocks(b, $1) and b.start_date <= $3 and b.end_date >= $2").bind(user).bind(from).bind(to).fetch_all(&mut *tx.c).await?;
    l.extend(whole.into_iter().map(|(s, e)| (ical::local(tz, s.max(from).and_time(NaiveTime::MIN)), ical::local(tz, (e.min(to) + Days::new(1)).and_time(NaiveTime::MIN)))));
    let parts: Vec<(NaiveDate, NaiveDate, String, String)> = sqlx::query_as("select b.start_date, b.end_date, b.start_time, b.end_time from time_blocks b where b.deleted_at is null and b.start_time is not null and b.end_time is not null and blocks(b, $1) and b.start_date <= $3 and b.end_date >= $2").bind(user).bind(from).bind(to).fetch_all(&mut *tx.c).await?;
    for (s, e, f, u) in parts { let clock = |t: &str| NaiveTime::parse_from_str(t, "%H:%M").ok(); if let (Some(f), Some(u)) = (clock(&f), clock(&u)) { l.extend(s.max(from).iter_days().take_while(|d| *d <= e.min(to)).map(|d| (ical::local(otz, d.and_time(f)), ical::local(otz, d.and_time(u))))); } }
    Ok(slots::merged(l))
}
/// The spans in which all of them are at work and free.
async fn together(tx: &mut Tx, users: &[Uuid], from: NaiveDate, to: NaiveDate) -> Result<Vec<Span>> {
    let mut left: Option<Vec<Span>> = None;
    for u in users {
        // A day more on both sides: somebody else's Monday can begin on this one's Sunday.
        let own = slots::merged(workdays(tx, *u, from - Days::new(1), to + Days::new(1)).await?.into_iter().map(|d| d.1).collect());
        let base = match left { Some(l) => slots::both(&l, &own), None => own }; let (Some(a), Some(z)) = (base.first().map(|s| s.0), base.last().map(|s| s.1)) else { return Ok(vec![]) };
        let busy = taken(tx, *u, a, z, None).await?; left = Some(slots::without(&base, &busy));
    }
    Ok(left.unwrap_or_default())
}

#[derive(Deserialize)] struct Q { /** Ids with commas between them; you are always one of them. */ #[serde(default)] user_ids: String, from: Option<NaiveDate>, to: Option<NaiveDate>, minutes: Option<i64>, step: Option<i64> }
async fn free_h(ctx: Ctx, Query(q): Query<Q>) -> Result<Json<Value>> {
    let zone = { let mut tx = ctx.tx().await?; tx.who.need(Module::Time, Access::Read)?; rules::zone(&mut tx, ctx.user).await? }; let today = Utc::now().with_timezone(&zone).date_naive();
    let from = q.from.unwrap_or(today).max(today); let to = q.to.unwrap_or(from + Days::new(13)); let minutes = q.minutes.unwrap_or(30);
    if to < from || (to - from).num_days() > 61 { return field("to", "Look at up to two months, from today on"); }
    if !(5..=720).contains(&minutes) { return field("minutes", "Between 5 minutes and 12 hours"); }
    let mut users = vec![ctx.user]; for i in q.user_ids.split(',').map(str::trim).filter(|s| !s.is_empty()) { match i.parse::<Uuid>() { Ok(u) if !users.contains(&u) => users.push(u), Ok(_) => {} Err(_) => return field("user_ids", "These must be ids") } }
    if users.len() > 20 { return field("user_ids", "Choose up to 20 people"); }
    let mut tx = Tx::begin(&ctx.app.pool, Who::system(ctx.who.org, "calendar")).await?;
    let people: Vec<(Uuid, String)> = sqlx::query_as("select u.id, u.name from users u join memberships m on m.user_id = u.id and m.org_id = cur_org() and m.active and m.role <> 'guest' where u.id = any($1) order by u.id <> $2, u.name").bind(&users).bind(ctx.user).fetch_all(&mut *tx.c).await?;
    if people.len() != users.len() { return field("user_ids", "One of these people isn't here"); }
    let free = together(&mut tx, &users, from, to).await?; let (a, z) = (ical::local(zone, from.and_time(NaiveTime::MIN)), ical::local(zone, (to + Days::new(1)).and_time(NaiveTime::MIN)));
    let mut starts = slots::starts(&slots::both(&free, &[(a, z)]), minutes, q.step.unwrap_or(30).clamp(5, 240), Utc::now()); let more = starts.len() > 500; starts.truncate(500);
    Ok(Json(json!({"timezone": zone.name(), "minutes": minutes, "people": people.iter().map(|p| json!({"id": p.0, "name": p.1})).collect::<Vec<_>>(), "slots": starts.iter().map(|s| json!({"start": s, "end": *s + TimeDelta::minutes(minutes)})).collect::<Vec<_>>(), "more": more})))
}
