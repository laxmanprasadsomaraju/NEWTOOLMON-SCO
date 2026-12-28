//! From the calendar to the timesheet: what somebody probably worked on, for them to confirm.
//!
//! Nothing here is stored until it is confirmed. An entry remembers what it was made from (`origin`), and the same
//! origin can't be logged twice; the database sees to that.
use super::{convert::id_of, rules, util::*};
use crate::{ctx::{App, Ctx, Tx}, crud, error::{Result, field, not_found}};
use axum::{Json, Router, extract::{Path, Query}, http::StatusCode, routing::{get, post}};
use chrono::{DateTime, Days, NaiveDate, NaiveTime, TimeDelta, Utc};
use chrono_tz::Tz;
use keystead_core::{caps::{Access, Module}, ical, timesheet::by_day};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new().route("/time/suggestions", get(list_h)).route("/time/log", post(log_h)).route("/time/skip", post(skip_h))
        .route("/time/rules", get(rules_h).post(rule_add)).route("/time/rules/{id}", axum::routing::patch(rule_change).delete(rule_remove))
}

#[derive(Debug, Clone, Serialize)]
pub struct Found {
    pub origin: String, /** meeting, event, booking or planned */ pub kind: &'static str, pub title: String, pub date: NaiveDate, pub start: Option<DateTime<Utc>>, pub end: Option<DateTime<Utc>>, pub minutes: i64,
    pub project_id: Option<Uuid>, pub item_id: Option<Uuid>, pub company_id: Option<Uuid>, pub work_type_id: Option<Uuid>, pub billable: Option<bool>, pub note: Option<String>,
    /// Why this project, in words.
    pub why: Option<String>,
    pub logged: bool, pub skipped: bool,
    /// Nobody else may see the title.
    pub private: bool,
    #[serde(skip)] people: Vec<String>, #[serde(skip)] source: Option<Uuid>, #[serde(skip)] text: String,
}
/// The two moments a run of days begins and ends for somebody.
pub fn window(tz: Tz, from: NaiveDate, to: NaiveDate) -> (DateTime<Utc>, DateTime<Utc>) { (ical::local(tz, from.and_time(NaiveTime::MIN)), ical::local(tz, (to + Days::new(1)).and_time(NaiveTime::MIN))) }

type Meet = (String, String, String, DateTime<Utc>, DateTime<Utc>, Option<Uuid>, Value, Option<Uuid>, bool, Option<String>, Option<Value>);
/// What the organiser said a meeting is about.
#[derive(Deserialize)] struct About { project: Option<Uuid>, item: Option<Uuid>, kind: Option<Uuid>, billable: Option<bool> }
/// The meetings and calls somebody accepted, from here and from their connected calendars, whether logged or not.
pub async fn meetings(tx: &mut Tx, user: Uuid, from: NaiveDate, to: NaiveDate) -> Result<Vec<Found>> {
    let tz = rules::zone(tx, user).await?; let (a, z) = window(tz, from, to);
    let rows: Vec<Meet> = sqlx::query_as("select 'activity:' || a.id, 'meeting', a.subject, a.starts_at, a.ends_at, a.company_id, coalesce((select jsonb_agg(lower(c.email)) from contacts c where c.id = a.contact_id and c.email is not null), '[]'), null::uuid, a.private, a.body, case when a.project_id is not null or a.item_id is not null or a.work_type_id is not null or a.billable is not null then jsonb_build_object('project', (select p.id from projects p where p.id = a.project_id and p.deleted_at is null), 'item', (select i.id from items i where i.id = a.item_id and i.deleted_at is null and board_access(i.board_id) <> 'none'), 'kind', a.work_type_id, 'billable', a.billable) end
            from activities a where not a.all_day and a.shows_as = 'busy' and a.kind in ('call','meeting') and a.deleted_at is null and (a.owner_id = $1 or $1 = any(a.attendee_ids)) and a.starts_at >= $2 and a.starts_at < $3 and a.ends_at > a.starts_at
        union all select 'event:' || e.key, 'event', e.title, e.starts_at, e.ends_at, null, (select coalesce(jsonb_agg(x->>'email'), '[]') from jsonb_array_elements(e.attendees || jsonb_build_array(jsonb_build_object('email', e.organizer))) x), e.source_id, e.private or s.share = 'busy', e.location, null
            from calendar_events e join calendar_sources s on s.id = e.source_id and s.enabled and s.deleted_at is null where e.user_id = $1 and e.starts_at >= $2 and e.starts_at < $3 and e.answer = 'accepted' and not e.free and not e.all_day and e.ends_at > e.starts_at and e.ends_at <= e.starts_at + interval '14 hours'
        order by 4, 2 desc, 1").bind(user).bind(a).bind(z).fetch_all(&mut *tx.c).await?;
    let origins: Vec<&str> = rows.iter().map(|r| r.0.as_str()).collect();
    let logged: HashSet<String> = sqlx::query_scalar("select distinct regexp_replace(origin, '#\\d+$', '') from time_entries where user_id = $1 and deleted_at is null and regexp_replace(origin, '#\\d+$', '') = any($2)").bind(user).bind(&origins).fetch_all(&mut *tx.c).await?.into_iter().collect();
    let skipped = skipped(tx, user, from, to).await?;
    // The same meeting often sits in two calendars.
    let mut seen: HashMap<(DateTime<Utc>, DateTime<Utc>, String), usize> = HashMap::new(); let mut out: Vec<Found> = vec![];
    for (origin, kind, title, start, end, company_id, people, source, private, place, about) in rows {
        let about: Option<About> = about.and_then(|a| serde_json::from_value(a).ok());
        let done = logged.contains(&origin);
        if let Some(i) = seen.get(&(start, end, title.trim().to_lowercase())) { out[*i].logged |= done; out[*i].skipped |= skipped.contains(&origin); continue; }
        seen.insert((start, end, title.trim().to_lowercase()), out.len());
        out.push(Found { kind: if kind == "event" { "event" } else { "meeting" }, date: start.with_timezone(&tz).date_naive(), minutes: (end - start).num_minutes(), logged: done, skipped: skipped.contains(&origin), text: format!("{title} {}", place.unwrap_or_default()).to_lowercase(), note: Some(title.clone()).filter(|t| !t.is_empty()), title: if title.is_empty() { "Meeting".into() } else { title },
            origin, start: Some(start), end: Some(end), project_id: about.as_ref().and_then(|a| a.project), item_id: about.as_ref().and_then(|a| a.item), company_id, work_type_id: about.as_ref().and_then(|a| a.kind), billable: about.as_ref().and_then(|a| a.billable), why: about.as_ref().filter(|a| a.project.is_some() || a.item.is_some()).map(|_| "Set on the meeting".into()), private, people: people.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_lowercase).collect(), source });
    }
    Ok(out)
}
async fn skipped(tx: &mut Tx, user: Uuid, from: NaiveDate, to: NaiveDate) -> Result<HashSet<String>> { Ok(sqlx::query_scalar("select substr(key, 6) from time_answers where user_id = $1 and key like 'skip:%' and date between $2 and $3").bind(user).bind(from).bind(to).fetch_all(&mut *tx.c).await?.into_iter().collect()) }

/// What happened, or was planned, in these days and isn't on the timesheet: only what is over, never what is still to come.
pub async fn suggestions(tx: &mut Tx, user: Uuid, from: NaiveDate, to: NaiveDate) -> Result<Vec<Found>> {
    let now = Utc::now(); let tz = rules::zone(tx, user).await?; let to = to.min(now.with_timezone(&tz).date_naive()); if to < from { return Ok(vec![]); }
    let mut out: Vec<Found> = meetings(tx, user, from, to).await?.into_iter().filter(|m| !m.logged && !m.skipped && m.end.is_some_and(|e| e <= now)).collect();
    if matching(tx, user, &mut out).await? { out.retain(|m| !m.skipped); }
    let skip = skipped(tx, user, from, to).await?;
    type Plan = (Uuid, String, NaiveDate, Option<DateTime<Utc>>, Option<DateTime<Utc>>, i32, Option<Uuid>, Option<Uuid>, Option<Uuid>, Option<Uuid>, bool, Option<String>);
    let plans: Vec<Plan> = sqlx::query_as("select t.id, coalesce(nullif(t.note, ''), (select name from items where id = t.item_id), (select name from projects where id = t.project_id), 'Planned time'), t.date, t.started_at, t.ended_at, t.minutes, t.project_id, t.item_id, t.company_id, t.work_type_id, t.billable, t.note from time_entries t where t.user_id = $1 and t.status = 'planned' and t.deleted_at is null and t.date between $2 and $3 and coalesce(t.ended_at, now()) <= now() and t.minutes > 0 order by t.date, t.started_at").bind(user).bind(from).bind(to).fetch_all(&mut *tx.c).await?;
    for (id, title, date, start, end, minutes, project_id, item_id, company_id, work_type_id, billable, note) in plans { out.push(Found { origin: format!("planned:{id}"), kind: "planned", title, date, start, end, minutes: minutes.into(), project_id, item_id, company_id, work_type_id, billable: Some(billable), note, why: Some("You planned this".into()), logged: false, skipped: false, private: false, people: vec![], source: None, text: String::new() }); }
    // A booking fills what isn't logged on its project yet, on the days somebody works.
    type Book = (Uuid, String, NaiveDate, i64, Uuid, Option<Uuid>, i64, Option<String>);
    let books: Vec<Book> = sqlx::query_as("select b.id, p.name, d.day, round(least(b.hours, d.capacity) * 60)::bigint, p.id, b.item_id, coalesce((select sum(t.minutes) from time_entries t where t.user_id = $1 and t.project_id = p.id and t.date = d.day and t.deleted_at is null), 0)::bigint, (select k.note from bookings k where k.id = b.id)
        from booking_days($2, $3) b join projects p on p.id = b.project_id and p.deleted_at is null join people_days($2, $3) d on d.user_id = $1 and d.day = b.day and d.capacity > 0 where b.user_id = $1 and not b.tentative
          and not exists (select 1 from time_entries t where t.user_id = $1 and t.origin = 'booking:' || b.id || ':' || d.day and t.deleted_at is null) order by d.day, p.name, b.id").bind(user).bind(from).bind(to).fetch_all(&mut *tx.c).await?;
    let mut taken: HashMap<(NaiveDate, Uuid), i64> = HashMap::new(); for f in &out { if let Some(p) = f.project_id && f.kind != "planned" { *taken.entry((f.date, p)).or_default() += f.minutes; } }
    for (id, title, date, minutes, project, item_id, logged, note) in books {
        let origin = format!("booking:{id}:{date}"); let left = minutes - logged - taken.get(&(date, project)).copied().unwrap_or(0); if left <= 0 || skip.contains(&origin) { continue; }
        *taken.entry((date, project)).or_default() += left;
        out.push(Found { origin, kind: "booking", title, date, start: None, end: None, minutes: left, project_id: Some(project), item_id, company_id: None, work_type_id: None, billable: None, note, why: Some("You are booked on this project".into()), logged: false, skipped: false, private: false, people: vec![], source: None, text: String::new() });
    }
    out.sort_by(|a, b| (a.date, a.start.is_none(), a.start, &a.origin).cmp(&(b.date, b.start.is_none(), b.start, &b.origin)));
    Ok(out)
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)] #[serde(default, deny_unknown_fields)]
struct Match { /** Any of these in the title or place. */ words: Vec<String>, /** Anyone with this address, or at this domain. */ people: Vec<String>, calendars: Vec<Uuid> }
type RuleRow = (Value, bool, Option<Uuid>, Option<Uuid>, Option<Uuid>, Option<bool>, Option<String>, String);
/// Finds the project of each meeting: the person's own rules first, then how they logged it last time, the project's name, and whose client is in it.
async fn matching(tx: &mut Tx, user: Uuid, found: &mut [Found]) -> Result<bool> {
    if found.is_empty() { return Ok(false); }
    let rules: Vec<RuleRow> = sqlx::query_as("select match, skip, project_id, item_id, work_type_id, billable, note, name from time_rules where user_id = $1 and enabled and deleted_at is null order by position, created_at").bind(user).fetch_all(&mut *tx.c).await?;
    let titles: Vec<String> = found.iter().map(|f| f.title.to_lowercase()).collect();
    type Last = (String, Option<Uuid>, Option<Uuid>, Option<Uuid>, bool);
    let last: HashMap<String, Last> = sqlx::query_as::<_, Last>("select distinct on (lower(note)) lower(note), project_id, item_id, work_type_id, billable from time_entries where user_id = $1 and lower(note) = any($2) and origin is not null and project_id is not null and deleted_at is null and status <> 'planned' and date > org_today() - 120 order by lower(note), date desc").bind(user).bind(&titles).fetch_all(&mut *tx.c).await?.into_iter().map(|l| (l.0.clone(), l)).collect();
    // The projects somebody is on count before all others.
    let projects: Vec<(Uuid, String, Option<Uuid>, bool)> = sqlx::query_as("select p.id, p.name, p.company_id, (p.manager_id = $1 or exists (select 1 from project_members m where m.project_id = p.id and m.user_id = $1 and m.deleted_at is null) or exists (select 1 from bookings b where b.project_id = p.id and b.user_id = $1 and b.deleted_at is null)) is true from projects p where p.deleted_at is null and p.status in ('planned','active','on_hold') order by p.created_at desc").bind(user).fetch_all(&mut *tx.c).await?;
    let names: HashMap<Uuid, &str> = projects.iter().map(|p| (p.0, p.1.as_str())).collect();
    let mail: Vec<&str> = found.iter().flat_map(|f| f.people.iter().map(String::as_str)).collect(); let hosts: Vec<&str> = mail.iter().filter_map(|m| m.split_once('@')).map(|m| m.1).filter(|h| !FREE.contains(h)).collect();
    let known: Vec<(String, Uuid, String)> = if tx.who.can(Module::Crm, Access::Read) { sqlx::query_as("select distinct on (1) k, id, name from (select lower(c.email) k, y.id, y.name, 0 o from contacts c join companies y on y.id = c.company_id and y.deleted_at is null where c.deleted_at is null and lower(c.email) = any($1)
        union all select split_part(lower(c.email), '@', 2), y.id, y.name, 1 from contacts c join companies y on y.id = c.company_id and y.deleted_at is null where c.deleted_at is null and split_part(lower(c.email), '@', 2) = any($2)
        union all select split_part(lower(y.email), '@', 2), y.id, y.name, 2 from companies y where y.deleted_at is null and split_part(lower(y.email), '@', 2) = any($2)) x order by 1, o, id").bind(&mail).bind(&hosts).fetch_all(&mut *tx.c).await? } else { vec![] };
    let client: HashMap<String, (Uuid, String)> = known.into_iter().map(|k| (k.0, (k.1, k.2))).collect();
    let mut any = false;
    for f in found.iter_mut() {
        let hit = rules.iter().find(|r| { let m: Match = serde_json::from_value(r.0.clone()).unwrap_or_default(); let (w, p, c) = (!m.words.is_empty(), !m.people.is_empty(), !m.calendars.is_empty());
            (w || p || c) && (!w || m.words.iter().any(|x| f.text.contains(&x.to_lowercase()))) && (!p || m.people.iter().any(|x| { let x = x.trim().trim_start_matches('@').to_lowercase(); f.people.iter().any(|e| *e == x || e.split_once('@').is_some_and(|e| e.1 == x)) })) && (!c || f.source.is_some_and(|s| m.calendars.contains(&s))) });
        if let Some((_, skip, project, item, kind, billable, note, name)) = hit {
            if *skip { f.skipped = true; any = true; continue; }
            // Your own rule can still say more, never something else.
            if f.why.is_none() { (f.project_id, f.item_id, f.work_type_id, f.billable) = (*project, *item, f.work_type_id.or(*kind), f.billable.or(*billable)); }
            if note.as_ref().is_some_and(|n| !n.is_empty()) { f.note.clone_from(note); }
            if f.why.is_some() { continue; } f.why = Some(if name.is_empty() { "Your own rule".into() } else { format!("Your rule “{name}”") }); if project.is_some() || item.is_some() { continue; }
        }
        if f.project_id.is_some() || f.item_id.is_some() { continue; }
        if let Some((_, project, item, kind, billable)) = last.get(&f.title.to_lowercase()) && project.is_some_and(|p| names.contains_key(&p)) { (f.project_id, f.item_id, f.work_type_id, f.billable) = (*project, *item, f.work_type_id.or(*kind), f.billable.or(Some(*billable))); f.why = Some("As you logged it last time".into()); continue; }
        if let Some(p) = projects.iter().filter(|p| p.1.chars().count() > 3 && f.text.contains(&p.1.to_lowercase())).max_by_key(|p| (p.3, p.1.len())) { f.project_id = Some(p.0); f.why = Some("The title names the project".into()); continue; }
        let who = f.company_id.map(|c| (c, None)).or_else(|| f.people.iter().find_map(|e| client.get(e).or_else(|| client.get(e.split_once('@')?.1)).map(|c| (c.0, Some(c.1.clone())))));
        if let Some((company, name)) = who {
            f.company_id = Some(company); let of: Vec<_> = projects.iter().filter(|p| p.2 == Some(company)).collect(); let own: Vec<_> = of.iter().filter(|p| p.3).collect();
            if let Some(p) = if own.len() == 1 { Some(own[0]) } else if of.len() == 1 { Some(&of[0]) } else { None } { f.project_id = Some(p.0); }
            f.why = Some(match (name, f.project_id) { (Some(n), _) => format!("Someone from {n} is in it"), (None, _) => "It is with this client".into() });
        }
    }
    Ok(any)
}
/// Addresses at these say nothing about who somebody works for.
pub(super) const FREE: &[&str] = &["gmail.com", "googlemail.com", "outlook.com", "hotmail.com", "live.com", "msn.com", "yahoo.com", "icloud.com", "me.com", "mac.com", "aol.com", "proton.me", "protonmail.com", "gmx.de", "gmx.net", "web.de", "t-online.de", "group.calendar.google.com", "resource.calendar.google.com"];

#[derive(Deserialize)] pub struct Range { pub from: Option<NaiveDate>, pub to: Option<NaiveDate> }
impl Range {
    /// The days asked for: this week when left out, and at most two months.
    pub async fn days(&self, tx: &mut Tx) -> Result<(NaiveDate, NaiveDate)> {
        let o = org(tx).await?; let from = self.from.unwrap_or_else(|| week_of(self.to.unwrap_or(o.today), o.week_start)); let to = self.to.unwrap_or(from + Days::new(6));
        if to < from || (to - from).num_days() > 62 { return field("to", "Choose a period of up to two months"); } Ok((from, to))
    }
}
/// With the names people need to see beside the ids.
pub async fn named(tx: &mut Tx, found: &[Found]) -> Result<Vec<Value>> {
    let ids = |f: fn(&Found) -> Option<Uuid>| found.iter().filter_map(f).collect::<Vec<Uuid>>();
    let names: Vec<(Uuid, String)> = sqlx::query_as("select id, name from projects where id = any($1) union all select id, case when board_access(board_id) <> 'none' then name else 'Private item' end from items where id = any($2) union all select id, name from work_types where id = any($3) union all select id, name from companies where id = any($4)").bind(ids(|f| f.project_id)).bind(ids(|f| f.item_id)).bind(ids(|f| f.work_type_id)).bind(ids(|f| f.company_id)).fetch_all(&mut *tx.c).await?;
    let names: HashMap<Uuid, String> = names.into_iter().collect(); let name = |i: Option<Uuid>| i.and_then(|i| names.get(&i)).cloned();
    Ok(found.iter().map(|f| { let mut v = json!(f); for (k, i) in [("project_name", f.project_id), ("item_name", f.item_id), ("work_type_name", f.work_type_id), ("company_name", f.company_id)] { v[k] = json!(name(i)); } v }).collect())
}
async fn list_h(ctx: Ctx, Query(q): Query<Range>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Time, Access::Read)?; let (from, to) = q.days(&mut tx).await?;
    let found = suggestions(&mut tx, ctx.user, from, to).await?; let data = named(&mut tx, &found).await?;
    Ok(Json(json!({"from": from, "to": to, "minutes": found.iter().map(|f| f.minutes).sum::<i64>(), "data": data})))
}

#[derive(Deserialize)] struct Log { #[serde(default)] entries: Vec<Map<String, Value>>, /** Everything suggested in these days that has a project. */ #[serde(default)] all: bool, from: Option<NaiveDate>, to: Option<NaiveDate> }
const TAKEN: &[&str] = &["project_id", "phase_id", "item_id", "company_id", "work_type_id", "billable", "note", "date", "minutes", "started_at", "ended_at", "custom"];
/// Turns suggestions, or any stretch of time, into entries. Safe to repeat: what is already there is left alone and named in `skipped`.
async fn log_h(ctx: Ctx, Json(b): Json<Log>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Time, Access::Write)?; let me = ctx.user;
    sqlx::query("select pg_advisory_xact_lock(hashtextextended($1, 42))").bind(format!("{}{me}", tx.who.org)).execute(&mut *tx.c).await?;
    if b.entries.len() > 500 { return field("entries", "Log up to 500 entries at a time"); }
    let tz = rules::zone(&mut tx, me).await?; let today = Utc::now().with_timezone(&tz).date_naive();
    let (from, to) = if b.from.is_some() || b.to.is_some() || b.all { Range { from: b.from, to: b.to }.days(&mut tx).await? } else { (today - Days::new(62), today) };
    let known: HashMap<String, Found> = if b.all || b.entries.iter().any(|e| e.contains_key("origin")) { let mut k: HashMap<String, Found> = meetings(&mut tx, me, from, to).await?.into_iter().map(|f| (f.origin.clone(), f)).collect(); k.extend(suggestions(&mut tx, me, from, to).await?.into_iter().map(|f| (f.origin.clone(), f))); k } else { HashMap::new() };
    let mut entries = b.entries;
    if b.all { let have: HashSet<String> = entries.iter().filter_map(|e| text(e, "origin").map(str::to_string)).collect(); let mut rest: Vec<&Found> = known.values().filter(|f| !f.logged && !f.skipped && f.project_id.is_some() && f.end.is_none_or(|e| e <= Utc::now()) && !have.contains(&f.origin)).collect(); rest.sort_by_key(|f| (f.date, f.start)); entries.extend(rest.into_iter().map(|f| Map::from_iter([("origin".to_string(), json!(f.origin))]))); }
    let (mut logged, mut left) = (vec![], vec![]);
    for mut e in entries {
        let origin = e.remove("origin").and_then(|o| o.as_str().map(str::to_string));
        if let Some(k) = e.keys().find(|k| !TAKEN.contains(&k.as_str())) { return field(k, format!("`{k}` can't be set here")); }
        let mut row = Map::new();
        if let Some(o) = &origin {
            let Some(f) = known.get(o) else { left.push(json!({"origin": o, "reason": "It isn't in these days, or it is logged already"})); continue };
            if f.logged { left.push(json!({"origin": o, "title": f.title, "reason": "Already logged"})); continue; }
            if let Some(entry) = o.strip_prefix("planned:").and_then(|i| i.parse().ok()) { e.insert("status".into(), "confirmed".into()); logged.push(crud::update(&mut tx, crud::resource("time_entries")?, entry, Value::Object(e)).await?); continue; }
            for (k, v) in [("project_id", json!(f.project_id)), ("item_id", json!(f.item_id)), ("company_id", json!(f.company_id)), ("work_type_id", json!(f.work_type_id)), ("billable", json!(f.billable)), ("note", json!(f.note)), ("date", json!(f.date)), ("started_at", json!(f.start)), ("ended_at", json!(f.end)), ("minutes", json!(f.minutes))] { if !v.is_null() { row.insert(k.into(), v); } }
            // Another length moves the end; other times decide the length.
            if e.contains_key("started_at") || e.contains_key("ended_at") { row.shift_remove("minutes"); row.shift_remove("date"); }
            else if let (Some(m), Some(s)) = (e.get("minutes").and_then(Value::as_i64), f.start) { row.insert("ended_at".into(), json!(s + TimeDelta::minutes(m.clamp(0, 100_000)))); }
        }
        row.extend(e); logged.extend(write(&mut tx, me, row, origin.as_deref(), tz).await?);
    }
    tx.commit().await?; Ok(Json(json!({"logged": logged, "skipped": left})))
}
/// One entry, or one per day when the time goes past midnight.
pub(super) async fn write(tx: &mut Tx, user: Uuid, mut row: Map<String, Value>, origin: Option<&str>, tz: Tz) -> Result<Vec<Value>> {
    let r = crud::resource("time_entries")?; row.insert("user_id".into(), json!(user));
    let at = |k: &str| row.get(k).and_then(Value::as_str).and_then(|s| DateTime::parse_from_rfc3339(s).ok()).map(|d| d.with_timezone(&Utc));
    let parts = match (at("started_at"), at("ended_at")) { (Some(a), Some(b)) if b > a => { if b - a > TimeDelta::days(31) { return field("ended_at", "That is more than a month"); } by_day(a, b, tz) } _ => vec![] };
    let mut out = vec![];
    if parts.len() < 2 { if let [(d, ..)] = parts[..] { row.insert("date".into(), json!(d)); } out.push(crud::insert(tx, r, Value::Object(row)).await?); }
    else { for (d, a, b) in parts { let mut one = row.clone(); one.shift_remove("minutes"); one.extend([("date".to_string(), json!(d)), ("started_at".to_string(), json!(a)), ("ended_at".to_string(), json!(b))]); out.push(crud::insert(tx, r, Value::Object(one)).await?); } }
    if let Some(o) = origin { for (i, e) in out.iter_mut().enumerate() { let id = id_of(e)?; let o = if i == 0 { o.to_string() } else { format!("{o}#{i}") }; crud::write_raw(tx, r, Some(id), &Map::from_iter([("origin".to_string(), json!(o))])).await?; e["origin"] = json!(o); } }
    Ok(out)
}
pub async fn answer(tx: &mut Tx, user: Uuid, key: &str, date: NaiveDate, action: &str, reason: Option<&str>) -> Result<()> {
    sqlx::query("insert into time_answers (user_id, key, date, action, reason) values ($1, $2, $3, $4, $5) on conflict (org_id, user_id, key) do update set action = excluded.action, reason = excluded.reason, date = excluded.date, created_by = cur_user()").bind(user).bind(key).bind(date).bind(action).bind(reason).execute(&mut *tx.c).await?; Ok(())
}
#[derive(Deserialize)] struct Skip { origins: Vec<String>, date: Option<NaiveDate>, #[serde(default)] undo: bool }
/// "This wasn't work", or "I wasn't there": it isn't suggested any more.
async fn skip_h(ctx: Ctx, Json(b): Json<Skip>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Time, Access::Write)?; let today = org(&mut tx).await?.today;
    if b.origins.len() > 500 { return field("origins", "Skip up to 500 at a time"); }
    if b.undo { let keys: Vec<String> = b.origins.iter().map(|o| format!("skip:{o}")).collect(); sqlx::query("delete from time_answers where user_id = cur_user() and key = any($1)").bind(keys).execute(&mut *tx.c).await?; }
    else { let all = suggestions(&mut tx, ctx.user, b.date.unwrap_or(today - Days::new(62)), b.date.unwrap_or(today)).await?;
        for o in &b.origins { let Some(f) = all.iter().find(|f| f.origin == *o) else { continue };
            if let Some(e) = o.strip_prefix("planned:").and_then(|i| i.parse().ok()) { crud::delete(&mut tx, crud::resource("time_entries")?, e).await?; } else { answer(&mut tx, ctx.user, &format!("skip:{o}"), f.date, "skip", None).await?; } } }
    tx.commit().await?; Ok(Json(json!({"ok": true})))
}

// ───────────── a person's own rules ─────────────
const RULE: &str = "to_jsonb(r) - 'org_id' - 'custom' - 'deleted_at' - 'created_by' - 'user_id' || jsonb_build_object('project_name', (select name from projects where id = r.project_id), 'work_type_name', (select name from work_types where id = r.work_type_id), 'item_name', (select name from items where id = r.item_id and board_access(board_id) <> 'none'))";
async fn rules_h(ctx: Ctx) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; tx.who.need(Module::Time, Access::Read)?; let v: Vec<Value> = sqlx::query_scalar(&format!("select {RULE} from time_rules r where user_id = cur_user() and deleted_at is null order by position, created_at")).fetch_all(&mut *tx.c).await?; Ok(Json(json!({"data": v}))) }
#[derive(Default, Deserialize)] #[serde(default, deny_unknown_fields)] struct Rule { name: Option<String>, position: Option<i32>, enabled: Option<bool>, #[serde(rename = "match")] when: Option<Match>, skip: Option<bool>, project_id: Option<Uuid>, item_id: Option<Uuid>, work_type_id: Option<Uuid>, billable: Option<bool>, note: Option<String> }
async fn rule_add(ctx: Ctx, Json(b): Json<Rule>) -> Result<(StatusCode, Json<Value>)> { let v = rule_write(ctx, None, b).await?; Ok((StatusCode::CREATED, Json(v))) }
async fn rule_change(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Rule>) -> Result<Json<Value>> { Ok(Json(rule_write(ctx, Some(id), b).await?)) }
/// A rule is written whole; only its switch and place can be changed on their own.
async fn rule_write(ctx: Ctx, id: Option<Uuid>, b: Rule) -> Result<Value> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Time, Access::Write)?;
    let id = match id { Some(i) => { let own: bool = sqlx::query_scalar("select exists (select 1 from time_rules where id = $1 and user_id = cur_user() and deleted_at is null)").bind(i).fetch_one(&mut *tx.c).await?; if !own { return Err(not_found("Rule")); } i } None => { if b.when.is_none() { return field("match", "Say which meetings this rule is for"); } sqlx::query_scalar("insert into time_rules (user_id, position) values (cur_user(), coalesce((select max(position) + 1 from time_rules where user_id = cur_user() and deleted_at is null), 0)) returning id").fetch_one(&mut *tx.c).await? } };
    if let Some(m) = &b.when {
        let clean = |l: &[String]| l.iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).take(50).collect::<Vec<_>>(); let m = Match { words: clean(&m.words), people: clean(&m.people), calendars: m.calendars.clone() };
        if m.words.is_empty() && m.people.is_empty() && m.calendars.is_empty() { return field("match", "Say which meetings this rule is for: words, people or calendars"); }
        for (t, i, f) in [("projects", b.project_id, "project_id"), ("items", b.item_id, "item_id"), ("work_types", b.work_type_id, "work_type_id")] { if let Some(i) = i && !crud::check_ref(&mut tx, t, i).await? { return field(f, "That doesn't exist, or you can't see it"); } }
        if !b.skip.unwrap_or(false) && b.project_id.is_none() && b.item_id.is_none() && b.work_type_id.is_none() && b.billable.is_none() { return field("project_id", "Choose a project, or that these are skipped"); }
        sqlx::query("update time_rules set match = $2, name = coalesce($3, ''), skip = $4, project_id = $5, item_id = $6, work_type_id = $7, billable = $8, note = $9 where id = $1").bind(id).bind(json!(m)).bind(b.name).bind(b.skip.unwrap_or(false)).bind(b.project_id).bind(b.item_id).bind(b.work_type_id).bind(b.billable).bind(b.note).execute(&mut *tx.c).await?;
    }
    sqlx::query("update time_rules set enabled = coalesce($2, enabled), position = coalesce($3, position) where id = $1").bind(id).bind(b.enabled).bind(b.position).execute(&mut *tx.c).await?;
    let v = sqlx::query_scalar(&format!("select {RULE} from time_rules r where id = $1")).bind(id).fetch_one(&mut *tx.c).await?; tx.commit().await?; Ok(v)
}
async fn rule_remove(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> { let mut tx = ctx.tx().await?; let n = sqlx::query("delete from time_rules where id = $1 and user_id = cur_user()").bind(id).execute(&mut *tx.c).await?.rows_affected(); if n == 0 { return Err(not_found("Rule")); } tx.commit().await?; Ok(StatusCode::NO_CONTENT) }

/// A timer that ran past midnight belongs to both days. Called once it has stopped; the rest of the entry is copied as it is.
pub async fn past_midnight(tx: &mut Tx, entry: Uuid) -> Result<()> {
    type Span = (Uuid, Option<DateTime<Utc>>, Option<DateTime<Utc>>);
    let row: Option<Span> = sqlx::query_as("select user_id, started_at, ended_at from time_entries where id = $1").bind(entry).fetch_optional(&mut *tx.c).await?;
    let Some((user, Some(a), Some(b))) = row else { return Ok(()) }; let tz = rules::zone(tx, user).await?; let parts = by_day(a, b, tz); if parts.len() < 2 { return Ok(()); }
    for (i, (day, a, b)) in parts.into_iter().enumerate() {
        let minutes = ((b - a).num_seconds() as f64 / 60.0).round() as i64; if i == 0 { system_update(tx, "time_entries", entry, json!({"date": day, "ended_at": b, "minutes": minutes})).await?; continue; }
        if minutes < 1 { continue; }
        sqlx::query("insert into time_entries (user_id, item_id, project_id, phase_id, company_id, work_type_id, billable, note, bill_rate, cost_rate, status, created_by, date, started_at, ended_at, minutes) select user_id, item_id, project_id, phase_id, company_id, work_type_id, billable, note, bill_rate, cost_rate, status, created_by, $2, $3, $4, $5 from time_entries where id = $1").bind(entry).bind(day).bind(a).bind(b).bind(minutes as i32).execute(&mut *tx.c).await?;
    }
    Ok(())
}
