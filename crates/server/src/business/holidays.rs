//! Holiday calendars: worked out for a country or region, read from a file, or written by hand; and who they are for.
use super::util::*;
use crate::{ctx::{App, Ctx, Tx}, crud, error::{Result, bad, field, not_found}};
use axum::{Json, Router, extract::{Path, Query}, http::StatusCode, routing::{get, post, put}};
use chrono::{Datelike, Days, NaiveDate, TimeDelta, Utc};
use keystead_core::{caps::{Access, Module}, ical};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::LazyLock};
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new().route("/holiday-calendars", get(list_h)).route("/holiday-calendars/available", get(available_h)).route("/holiday-calendars/preview", get(preview_h))
        .route("/holiday-calendars/from-country", post(country_h)).route("/holiday-calendars/import", post(import_h)).route("/holiday-calendars/{id}/people", put(people_h))
}

#[derive(Deserialize)] struct Data { first: i32, last: i32, countries: BTreeMap<String, Country> }
#[derive(Deserialize)] struct Country { #[serde(rename = "n")] name: String, #[serde(rename = "r")] regions: BTreeMap<String, String>, #[serde(rename = "d")] days: Vec<Vec<String>> }
static DATA: LazyLock<Data> = LazyLock::new(|| serde_json::from_str(include_str!("../../data/holidays.json")).expect("holiday data"));

fn easter(y: i32, orthodox: bool) -> Option<NaiveDate> {
    if orthodox { let (a, b, c) = (y % 4, y % 7, y % 19); let d = (19 * c + 15) % 30; let e = (2 * a + 4 * b - d + 34) % 7; let m = d + e + 114; return NaiveDate::from_ymd_opt(y, (m / 31) as u32, (m % 31 + 1) as u32)?.checked_add_days(Days::new(13)); }
    let (a, b, c) = (y % 19, y / 100, y % 100); let (d, e) = (b / 4, b % 4); let g = (8 * b + 13) / 25; let h = (19 * a + b - d - g + 15) % 30; let (i, k) = (c / 4, c % 4); let l = (32 + 2 * e + 2 * i - h - k) % 7; let m = (a + 11 * h + 19 * l) / 433; let n = (h + l - 7 * m + 90) / 25; let p = (h + l - 7 * m + 33 * n + 19) % 32;
    NaiveDate::from_ymd_opt(y, n as u32, p as u32)
}
/// The dates a rule means in one year. See tools/make-holidays.py.
fn on(rule: &str, y: i32) -> Vec<NaiveDate> {
    if let Some(n) = rule.strip_prefix('E') { return n.parse().ok().and_then(|n| Some(easter(y, false)? + TimeDelta::days(n))).into_iter().collect(); }
    if let Some(n) = rule.strip_prefix('O') { return n.parse().ok().and_then(|n| Some(easter(y, true)? + TimeDelta::days(n))).into_iter().collect(); }
    if let Some((m, r)) = rule.split_once('#') { return (|| { let (n, w) = r.split_once('.')?; let (m, n, w): (u32, i32, u32) = (m.parse().ok()?, n.parse().ok()?, w.parse().ok()?); let days: Vec<NaiveDate> = NaiveDate::from_ymd_opt(y, m, 1)?.iter_days().take_while(|d| d.month() == m).filter(|d| d.weekday().number_from_monday() == w).collect(); if n < 0 { days.last().copied() } else { days.get(n as usize - 1).copied() } })().into_iter().collect(); }
    if rule.len() == 5 { return rule.split_once('-').and_then(|(m, d)| NaiveDate::from_ymd_opt(y, m.parse().ok()?, d.parse().ok()?)).into_iter().collect(); }
    rule.split(' ').filter_map(|d| NaiveDate::parse_from_str(&format!("20{d}"), "%Y%m%d").ok()).filter(|d| d.year() == y).collect()
}
/// (date, name, rule) for a place and year, one line per day.
fn days_of(country: &str, region: Option<&str>, y: i32) -> Option<Vec<(NaiveDate, String, String)>> {
    let c = DATA.countries.get(country)?; let r = region.filter(|r| !r.is_empty()).unwrap_or("-"); if r != "-" && !c.regions.contains_key(r) { return None; }
    let mut out: BTreeMap<NaiveDate, (String, String)> = BTreeMap::new();
    for d in &c.days { let [name, rule, rest @ ..] = &d[..] else { continue }; if rest.first().is_some_and(|w| !w.split(' ').any(|x| x == r)) { continue; } for at in on(rule, y) { let e = out.entry(at).or_default(); if e.0.is_empty() { *e = (name.clone(), format!("{name}/{at}")); } else if !e.0.contains(name.as_str()) { e.0 = format!("{}, {name}", e.0); } } }
    Some(out.into_iter().map(|(d, (n, r))| (d, n, r)).collect())
}

async fn available_h(ctx: Ctx) -> Result<Json<Value>> {
    ctx.who.need(Module::Resourcing, Access::Read)?;
    Ok(Json(json!({"first_year": DATA.first, "last_year": DATA.last, "data": DATA.countries.iter().map(|(k, c)| json!({"code": k, "name": c.name, "regions": c.regions.iter().map(|(k, n)| json!({"code": k, "name": n})).collect::<Vec<_>>()})).collect::<Vec<_>>()})))
}
#[derive(Deserialize)] struct Place { country: String, region: Option<String>, year: Option<i32> }
async fn preview_h(ctx: Ctx, Query(q): Query<Place>) -> Result<Json<Value>> {
    ctx.who.need(Module::Resourcing, Access::Read)?; let y = q.year.unwrap_or(Utc::now().year()); let Some(d) = days_of(&q.country.to_uppercase(), q.region.as_deref(), y) else { return field("country", "There are no holidays for this place. Import a file instead.") };
    Ok(Json(json!({"year": y, "data": d.into_iter().map(|(d, n, _)| json!({"date": d, "name": n})).collect::<Vec<_>>()})))
}
const SHOWN: &str = "to_jsonb(c) - 'org_id' - 'custom' - 'deleted_at' || jsonb_build_object('days', (select count(*) from holidays h where h.calendar_id = c.id and h.deleted_at is null and h.date between date_trunc('year', org_today()) and date_trunc('year', org_today()) + interval '1 year' - interval '1 day'), 'next', (select jsonb_build_object('date', h.date, 'name', h.name) from holidays h where h.calendar_id = c.id and h.deleted_at is null and h.date >= org_today() order by h.date limit 1), 'user_ids', (select coalesce(jsonb_agg(user_id), '[]') from holiday_calendar_people p where p.calendar_id = c.id and user_id is not null), 'team_ids', (select coalesce(jsonb_agg(team_id), '[]') from holiday_calendar_people p where p.calendar_id = c.id and team_id is not null))";
async fn list_h(ctx: Ctx) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Resourcing, Access::Read)?; let v: Vec<Value> = sqlx::query_scalar(&format!("select {SHOWN} from holiday_calendars c where deleted_at is null order by is_default desc, name")).fetch_all(&mut *tx.c).await?;
    let loose: i64 = sqlx::query_scalar("select count(*) from holidays where calendar_id is null and deleted_at is null").fetch_one(&mut *tx.c).await?; Ok(Json(json!({"data": v, "without_calendar": loose})))
}
async fn shown(tx: &mut Tx, id: Uuid) -> Result<Value> { sqlx::query_scalar(&format!("select {SHOWN} from holiday_calendars c where id = $1 and deleted_at is null")).bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Holiday calendar")) }

#[derive(Deserialize)] struct FromCountry { country: String, region: Option<String>, name: Option<String>, #[serde(default)] is_default: bool }
async fn country_h(ctx: Ctx, Json(b): Json<FromCountry>) -> Result<(StatusCode, Json<Value>)> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Resourcing, Access::Write)?; let country = b.country.to_uppercase(); let region = b.region.filter(|r| !r.is_empty());
    let Some(c) = DATA.countries.get(&country) else { return field("country", "There are no holidays for this country. Import a file instead.") };
    let Some(r) = region.as_ref().map_or(Some(None), |r| c.regions.get(r).map(Some)) else { return field("region", "This country has no such region") };
    let there: bool = sqlx::query_scalar("select exists (select 1 from holiday_calendars where country = $1 and region is not distinct from $2 and deleted_at is null)").bind(&country).bind(&region).fetch_one(&mut *tx.c).await?; if there { return field("country", "You already have this calendar"); }
    let name = b.name.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| r.map_or(c.name.clone(), |r| format!("{}, {r}", c.name)));
    let id: Uuid = sqlx::query_scalar("insert into holiday_calendars (name, country, region, is_default, source) values ($1, $2, $3, $4, 'country') returning id").bind(name).bind(&country).bind(&region).bind(b.is_default).fetch_one(&mut *tx.c).await?;
    extend(&mut tx, id).await?; let v = shown(&mut tx, id).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(v)))
}
/// Adds what is missing from last year until two years ahead. A holiday somebody removed or changed is left as they want it.
pub async fn extend(tx: &mut Tx, calendar: Uuid) -> Result<usize> {
    let row: Option<(Option<String>, Option<String>)> = sqlx::query_as("select country, region from holiday_calendars where id = $1 and source = 'country' and deleted_at is null for update").bind(calendar).fetch_optional(&mut *tx.c).await?;
    let Some((Some(country), region)) = row else { return Ok(0) }; let y = org(tx).await?.today.year(); let mut n = 0;
    for y in y - 1..=y + 2 { for (d, name, rule) in days_of(&country, region.as_deref(), y).unwrap_or_default() {
        n += sqlx::query("insert into holidays (name, date, calendar_id, rule) select $1, $2, $3, $4 where not exists (select 1 from holidays where calendar_id = $3 and rule = $4)").bind(name).bind(d).bind(calendar).bind(&rule).execute(&mut *tx.c).await?.rows_affected() as usize;
    } }
    Ok(n)
}
#[derive(Deserialize)] struct Import { content: String, name: Option<String>, calendar_id: Option<Uuid>, #[serde(default)] is_default: bool }
/// A calendar file, or lines of `date, name` with an optional third column `half`.
async fn import_h(ctx: Ctx, Json(b): Json<Import>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Resourcing, Access::Write)?; if b.content.len() > 2 << 20 { return field("content", "That file is too large"); }
    let today = org(&mut tx).await?.today; let mut days: Vec<(NaiveDate, String, bool)> = vec![]; let (mut title, mut wrong) = (String::new(), vec![]);
    if b.content.contains("BEGIN:VCALENDAR") {
        let at = |d: NaiveDate| d.and_hms_opt(0, 0, 0).unwrap_or_default().and_utc(); let f = ical::read(&b.content, &ical::Window { from: at(today - Days::new(800)), to: at(today + Days::new(1200)), home: chrono_tz::Tz::UTC, me: &[], limit: 2000 }); let Ok(f) = f else { return field("content", "This calendar file can't be read") }; title = f.name;
        for e in f.events { let (a, z) = e.days.unwrap_or((e.start.date_naive(), e.start.date_naive())); for d in a.iter_days().take_while(|d| *d <= z).take(31) { days.push((d, e.title.clone(), false)); } }
    } else { for (n, l) in b.content.lines().enumerate() {
        let l = l.trim().trim_start_matches('\u{feff}'); if l.is_empty() { continue; } let sep = if l.contains(';') { ';' } else if l.contains('\t') { '\t' } else { ',' }; let c: Vec<&str> = l.split(sep).map(|c| c.trim().trim_matches('"').trim()).collect();
        let d = ["%Y-%m-%d", "%d.%m.%Y", "%d/%m/%Y"].iter().find_map(|f| NaiveDate::parse_from_str(c[0], f).ok()); match (d, c.get(1)) { (Some(d), Some(name)) if !name.is_empty() => days.push((d, name.to_string(), c.get(2).is_some_and(|h| h.to_lowercase().starts_with("half")))), _ if n == 0 => {} _ => wrong.push(n + 1) }
    } }
    if days.is_empty() { return field("content", "No holidays found. Use a calendar file, or lines like 2026-12-24, Christmas Eve"); }
    if days.len() > 5000 { return bad("That is more than 5000 days"); }
    let id = match b.calendar_id { Some(i) => { shown(&mut tx, i).await?; i } None => { let name = b.name.filter(|n| !n.trim().is_empty()).unwrap_or(if title.is_empty() { "Imported holidays".into() } else { title }); sqlx::query_scalar("insert into holiday_calendars (name, is_default, source) values ($1, $2, 'file') returning id").bind(name).bind(b.is_default).fetch_one(&mut *tx.c).await? } };
    let mut added = 0; for (d, name, half) in days { added += sqlx::query("insert into holidays (name, date, half_day, calendar_id) select $1, $2, $3, $4 where not exists (select 1 from holidays where calendar_id = $4 and date = $2 and lower(name) = lower($1) and deleted_at is null)").bind(name).bind(d).bind(half).bind(id).execute(&mut *tx.c).await?.rows_affected(); }
    let v = shown(&mut tx, id).await?; tx.commit().await?; Ok(Json(json!({"calendar": v, "added": added, "unread_lines": wrong})))
}
#[derive(Deserialize)] struct People { #[serde(default)] everyone: bool, #[serde(default)] user_ids: Vec<Uuid>, #[serde(default)] team_ids: Vec<Uuid> }
/// Who has these holidays. Somebody named here has only the calendars that name them; the rest have their team's, or everybody's.
async fn people_h(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<People>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Resourcing, Access::Write)?; shown(&mut tx, id).await?;
    for (t, ids, f) in [("users", &b.user_ids, "user_ids"), ("teams", &b.team_ids, "team_ids")] { for i in ids { if !crud::check_ref(&mut tx, t, *i).await? { return field(f, "One of these doesn't exist"); } } }
    sqlx::query("update holiday_calendars set is_default = $2 where id = $1").bind(id).bind(b.everyone).execute(&mut *tx.c).await?; sqlx::query("delete from holiday_calendar_people where calendar_id = $1").bind(id).execute(&mut *tx.c).await?;
    sqlx::query("insert into holiday_calendar_people (calendar_id, user_id, team_id) select $1, u, null::uuid from unnest($2::uuid[]) u union select $1, null, t from unnest($3::uuid[]) t").bind(id).bind(&b.user_ids).bind(&b.team_ids).execute(&mut *tx.c).await?;
    crate::platform::audit(&mut tx, "updated", "holiday_calendar", id, "Holiday calendar", json!({"everyone": b.everyone, "people": b.user_ids.len(), "teams": b.team_ids.len()})).await?;
    let v = shown(&mut tx, id).await?; tx.commit().await?; Ok(Json(v))
}

// ───────────── rules for rows ─────────────
pub fn block_rules(b: &mut Body, old: Option<&Value>) -> Result<()> {
    in_order(b, old, "start_date", "end_date")?; let (s, e) = (after(b, old, "start_time").clone(), after(b, old, "end_time").clone());
    for (k, v) in [("start_time", &s), ("end_time", &e)] { if let Some(t) = v.as_str() && chrono::NaiveTime::parse_from_str(t, "%H:%M").is_err() { return field(k, "Use a time like 09:00"); } }
    if s.is_null() != e.is_null() { return field("end_time", "Give both a start and an end, or neither for whole days"); }
    if let (Some(s), Some(e)) = (s.as_str(), e.as_str()) && e <= s { return field("end_time", "The end has to be after the start"); }
    Ok(())
}
pub fn schedule_rules(b: &mut Body) -> Result<()> {
    if let Some(h) = b.get("hours") { let ok = h.as_array().is_some_and(|a| a.len() == 7 && a.iter().all(|x| x.as_f64().is_some_and(|n| (0.0..=24.0).contains(&n)))); if !ok { return field("hours", "Give the hours of seven days, Monday first, such as [8,8,8,8,8,0,0]"); } }
    if let Some(t) = text(b, "day_start") && chrono::NaiveTime::parse_from_str(t, "%H:%M").is_err() { return field("day_start", "Use a time like 09:00"); }
    Ok(())
}
/// Once a day: country calendars reach two years ahead again.
pub async fn upkeep(app: &App) -> Result<usize> {
    let due: Vec<(Uuid, Uuid)> = { let mut all = Tx::all_orgs(&app.pool).await?; sqlx::query_as("select org_id, id from holiday_calendars c where source = 'country' and deleted_at is null and not exists (select 1 from holidays h where h.calendar_id = c.id and h.date >= make_date(extract(year from now())::int + 2, 1, 1)) limit 100").fetch_all(&mut *all).await? };
    let mut n = 0; for (org, id) in due { let mut tx = Tx::begin(&app.pool, crate::ctx::Who::system(org, "system")).await?; n += extend(&mut tx, id).await?; tx.commit().await?; } Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn d(s: &str) -> NaiveDate { s.parse().unwrap() }
    #[test] fn rules_find_their_day() {
        assert_eq!(on("E+1", 2026), [d("2026-04-06")]); assert_eq!(on("E-2", 2027), [d("2027-03-26")]); assert_eq!(on("O+0", 2026), [d("2026-04-12")]); assert_eq!(on("O+1", 2028), [d("2028-04-17")]);
        assert_eq!(on("11#4.4", 2026), [d("2026-11-26")]); assert_eq!(on("05#-1.1", 2026), [d("2026-05-25")]); assert_eq!(on("251119 261118", 2026), [d("2026-11-18")]);
    }
    #[test] fn places_differ() {
        let names = |c: &str, r: Option<&str>| days_of(c, r, 2026).unwrap().into_iter().map(|x| x.0.to_string()).collect::<Vec<_>>();
        assert!(names("DE", Some("BY")).contains(&"2026-01-06".to_string()) && !names("DE", Some("BE")).contains(&"2026-01-06".to_string())); assert_eq!(names("DE", None).len(), 9);
        assert!(days_of("DE", Some("XX"), 2026).is_none()); assert!(DATA.countries.len() > 200);
        for (k, c) in &DATA.countries { for x in &c.days { assert!((DATA.first..=DATA.last).any(|y| !on(&x[1], y).is_empty()), "{k} {x:?}"); } }
    }
}
