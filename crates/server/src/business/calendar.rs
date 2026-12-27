//! Everything in somebody's days, in one answer: meetings, connected calendars, bookings, tasks, time, holidays and time off.
//! What the reader may not see of a colleague arrives as "Busy", without a word about what it is.
use super::{rules, suggest::{self, Range}, util::*};
use crate::{boards, ctx::{App, Ctx, Tx}, error::{Result, field}};
use axum::{Json, Router, extract::Query, routing::get};
use chrono::{DateTime, NaiveDate, NaiveTime, TimeDelta, Utc};
use keystead_core::{caps::{Access, Module}, ical};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/calendar", get(calendar_h)).route("/calendar/search", get(search_h)) }

pub const LAYERS: &[&str] = &["meetings", "events", "bookings", "tasks", "time", "time_off", "holidays", "blocks", "deadlines", "suggestions"];
#[derive(Default, Deserialize)] pub(super) struct Q { pub from: Option<NaiveDate>, pub to: Option<NaiveDate>, /** Ids with commas between them; your own when empty. */ pub user_ids: Option<String>, pub team_id: Option<Uuid>, /** Which kinds, with commas between them; all when empty. */ pub layers: Option<String>, /** When colleagues are away, in your own days. */ #[serde(default)] pub team_time_off: bool }

async fn calendar_h(ctx: Ctx, Query(q): Query<Q>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; Ok(Json(look(&mut tx, &q).await?)) }
/// The answer of `/calendar`; My week shows the caller's own.
pub(super) async fn look(tx: &mut Tx, q: &Q) -> Result<Value> {
    tx.who.need(Module::Time, Access::Read)?; let me = tx.who.uid()?;
    let (from, to) = Range { from: q.from, to: q.to }.days(tx).await?;
    let layers: HashSet<&str> = match q.layers.as_deref().filter(|l| !l.is_empty()) { Some(l) => l.split(',').map(str::trim).collect(), None => LAYERS.iter().copied().collect() };
    if let Some(l) = layers.iter().find(|l| !LAYERS.contains(l)) { return field("layers", format!("`{l}` isn't one of {}", LAYERS.join(", "))); }
    let mut asked: Vec<Uuid> = vec![]; for i in q.user_ids.iter().flat_map(|s| s.split(',')).map(str::trim).filter(|s| !s.is_empty()) { match i.parse() { Ok(u) => asked.push(u), Err(_) => return field("user_ids", "These must be ids") } }
    if let Some(t) = q.team_id { asked.extend(sqlx::query_scalar::<_, Uuid>("select user_id from team_members where team_id = $1").bind(t).fetch_all(&mut *tx.c).await?); }
    if asked.is_empty() { asked.push(me); }
    if asked.len() > 60 { return field("user_ids", "Look at up to 60 people at a time"); }
    type Face = (Uuid, String, Option<String>, Option<String>, Option<String>);
    let people: Vec<Face> = sqlx::query_as("select u.id, u.name, u.color, u.avatar_url, u.timezone from users u join memberships m on m.user_id = u.id and m.org_id = cur_org() and m.active and m.role <> 'guest' where u.id = any($1) order by u.id <> cur_user(), u.name").bind(&asked).fetch_all(&mut *tx.c).await?;
    let users: Vec<Uuid> = people.iter().map(|p| p.0).collect();
    let mut blocks: Vec<Value> = vec![]; let on = |l: &str| layers.contains(l);
    let tz = rules::zone(tx, me).await?; let (a, z) = suggest::window(tz, from, to);
    if on("meetings") { meetings(tx, me, &users, a, z, tz, &mut blocks).await?; }
    if on("events") { events(tx, me, &users, a, z, &mut blocks).await?; }
    if on("time") { time(tx, me, &users, a, z, from, to, &mut blocks).await?; }
    if on("bookings") && tx.who.can(Module::Resourcing, Access::Read) {
        let v: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', 'booking:' || b.id, 'row_id', b.id, 'kind', 'booking', 'user_id', b.user_id, 'title', coalesce(p.name, nullif(b.note, ''), 'Booked'), 'all_day', true, 'start_date', b.start_date, 'end_date', b.end_date, 'hours_per_day', coalesce(d.per, b.hours_per_day), 'hours', d.days, 'tentative', b.tentative, 'project_id', b.project_id, 'project_name', p.name, 'color', p.color, 'note', b.note, 'editable', $4) from bookings b left join projects p on p.id = b.project_id left join (select id, round(avg(hours), 2)::float8 per, jsonb_object_agg(day, round(hours, 2)::float8) days from booking_days($2, $3) where hours > 0 group by 1) d on d.id = b.id where b.user_id = any($1) and b.deleted_at is null and b.start_date <= $3 and b.end_date >= $2 order by b.start_date").bind(&users).bind(from).bind(to).bind(tx.who.can(Module::Resourcing, Access::Write)).fetch_all(&mut *tx.c).await?; blocks.extend(v);
    }
    if on("time_off") {
        let v: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', 'time_off:' || t.id, 'row_id', t.id, 'kind', 'time_off', 'user_id', t.user_id, 'title', case when $4 or t.user_id = cur_user() then case t.kind when 'vacation' then 'Holiday leave' when 'sick' then 'Sick' else 'Time off' end else 'Away' end, 'all_day', true, 'start_date', t.start_date, 'end_date', t.end_date, 'half_day', t.half_day, 'status', t.status, 'tentative', t.status = 'requested', 'note', case when $4 or t.user_id = cur_user() then t.note end) from time_off t where t.user_id = any($1) and t.deleted_at is null and t.status <> 'rejected' and t.start_date <= $3 and t.end_date >= $2 order by t.start_date").bind(&users).bind(from).bind(to).bind(tx.who.manages()).bind(tz.name()).fetch_all(&mut *tx.c).await?; blocks.extend(v);
    }
    if q.team_time_off {
        let v: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', 'away:' || t.id, 'row_id', t.id, 'kind', 'away', 'user_id', cur_user(), 'person_id', t.user_id, 'title', u.name, 'all_day', true, 'start_date', t.start_date, 'end_date', t.end_date, 'half_day', t.half_day) from time_off t join users u on u.id = t.user_id join memberships m on m.org_id = cur_org() and m.user_id = t.user_id and m.active and m.role <> 'guest' where t.user_id <> cur_user() and t.deleted_at is null and t.status = 'approved' and t.start_date <= $2 and t.end_date >= $1 order by t.start_date, u.name limit 500").bind(from).bind(to).fetch_all(&mut *tx.c).await?; blocks.extend(v);
    }
    if on("holidays") {
        let v: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', 'holiday:' || h.id, 'row_id', h.id, 'kind', 'holiday', 'title', h.name, 'all_day', true, 'start_date', h.date, 'end_date', h.date, 'half_day', h.half_day, 'calendar', c.name, 'user_ids', u.ids) from holidays h left join holiday_calendars c on c.id = h.calendar_id
            cross join lateral (select array_agg(x.id) ids from unnest($1::uuid[]) x(id) left join people_profiles p on p.user_id = x.id and p.deleted_at is null where case when h.calendar_id is null then coalesce(h.region, '') = '' or h.region = p.location else h.calendar_id in (select holiday_calendars_of(x.id)) end) u where h.deleted_at is null and h.date between $2 and $3 and cardinality(u.ids) > 0 order by h.date, h.name").bind(&users).bind(from).bind(to).fetch_all(&mut *tx.c).await?; blocks.extend(v);
    }
    if on("blocks") {
        type B = (Uuid, String, Option<String>, NaiveDate, NaiveDate, Option<String>, Option<String>, bool, Vec<Uuid>);
        let rows: Vec<B> = sqlx::query_as("select b.id, b.name, b.note, b.start_date, b.end_date, b.start_time, b.end_time, b.lowers_hours, u.ids from time_blocks b cross join lateral (select array_agg(x) ids from unnest($1::uuid[]) x where blocks(b, x)) u where b.deleted_at is null and b.start_date <= $3 and b.end_date >= $2 and cardinality(u.ids) > 0 order by b.start_date").bind(&users).bind(from).bind(to).fetch_all(&mut *tx.c).await?;
        for (id, name, note, a, z, s, e, lowers, ids) in rows {
            let base = json!({"row_id": id, "kind": "block", "title": name, "note": note, "user_ids": ids, "lowers_hours": lowers, "editable": tx.who.can(Module::Resourcing, Access::Write)});
            let clock = |t: &Option<String>| t.as_deref().and_then(|t| NaiveTime::parse_from_str(t, "%H:%M").ok());
            match (clock(&s), clock(&e)) {
                // Clock times mean the organisation's own.
                (Some(s), Some(e)) => { let (otz, _) = crate::platform::local_day(tx).await?; for d in a.max(from).iter_days().take_while(|d| *d <= z.min(to)) { let mut v = base.clone(); v["id"] = json!(format!("block:{id}:{d}")); v["start"] = json!(ical::local(otz, d.and_time(s))); v["end"] = json!(ical::local(otz, d.and_time(e))); blocks.push(v); } }
                _ => { let mut v = base; v["id"] = json!(format!("block:{id}")); v["all_day"] = json!(true); v["start_date"] = json!(a); v["end_date"] = json!(z); blocks.push(v); }
            }
        }
    }
    if (on("tasks") || on("deadlines")) && tx.who.can(Module::Work, Access::Read) { tasks(tx, &users, from, to, on("tasks"), on("deadlines"), &mut blocks).await?; }
    if on("deadlines") && tx.who.can(Module::Projects, Access::Read) {
        let v: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', 'project:' || p.id, 'row_id', p.id, 'kind', 'deadline', 'title', p.name || ' is due', 'all_day', true, 'start_date', p.due_date, 'end_date', p.due_date, 'project_id', p.id, 'project_name', p.name, 'color', p.color, 'url', '/projects/' || p.id, 'user_ids', u.ids) from projects p cross join lateral (select array_agg(x) ids from unnest($1::uuid[]) x where p.manager_id = x or exists (select 1 from project_members m where m.project_id = p.id and m.user_id = x and m.deleted_at is null)) u where p.deleted_at is null and p.status not in ('completed','cancelled') and p.due_date between $2 and $3 and cardinality(u.ids) > 0
            union all select jsonb_build_object('id', 'phase:' || f.id, 'row_id', f.id, 'kind', 'deadline', 'title', f.name, 'all_day', true, 'start_date', f.due_date, 'end_date', f.due_date, 'milestone', f.is_milestone, 'project_id', p.id, 'project_name', p.name, 'color', p.color, 'url', '/projects/' || p.id, 'user_ids', u.ids) from project_phases f join projects p on p.id = f.project_id and p.deleted_at is null cross join lateral (select array_agg(x) ids from unnest($1::uuid[]) x where p.manager_id = x or exists (select 1 from project_members m where m.project_id = p.id and m.user_id = x and m.deleted_at is null)) u where f.deleted_at is null and f.status <> 'completed' and f.due_date between $2 and $3 and cardinality(u.ids) > 0").bind(&users).bind(from).bind(to).fetch_all(&mut *tx.c).await?; blocks.extend(v);
    }
    if on("suggestions") && users.contains(&me) {
        // Which meetings aren't on the timesheet yet, with the project they probably belong to.
        let found = suggest::suggestions(tx, me, from, to).await?; let found = suggest::named(tx, &found).await?; let by: HashMap<&str, &Value> = found.iter().filter_map(|f| Some((f["origin"].as_str()?, f))).collect();
        for b in blocks.iter_mut().filter(|b| b["user_id"] == json!(me)) { if let Some(f) = b["origin"].as_str().and_then(|o| by.get(o)) { b["suggestion"] = (*f).clone(); } }
    }
    let days: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('user_id', d.user_id, 'date', d.day, 'contract', d.contract, 'expected', d.capacity, 'holiday', d.holiday_name, 'off', d.off > 0, 'day_start', coalesce((select s.day_start from work_schedules s where s.user_id = d.user_id and s.starts_on <= d.day and s.deleted_at is null order by s.starts_on desc limit 1), '09:00')) || case when $4 or d.user_id = cur_user() then jsonb_build_object('minutes', coalesce((select sum(minutes) from time_entries t where t.user_id = d.user_id and t.date = d.day and t.deleted_at is null and t.status <> 'planned'), 0)) else '{}' end from people_days($2, $3) d where d.user_id = any($1) order by d.user_id, d.day").bind(&users).bind(from).bind(to).bind(tx.who.money()).fetch_all(&mut *tx.c).await?;
    let people: Vec<Value> = people.into_iter().map(|(id, name, color, avatar, zone)| json!({"id": id, "name": name, "color": color, "avatar_url": avatar, "timezone": zone})).collect();
    Ok(json!({"from": from, "to": to, "timezone": tz.name(), "people": people, "days": days, "blocks": blocks}))
}

#[derive(Deserialize)] struct Find { #[serde(default)] q: String }
/// Your own meetings, connected events, planned and logged time with these words, a year either way, the nearest first.
async fn search_h(ctx: Ctx, Query(q): Query<Find>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Time, Access::Read)?; let text = q.q.trim(); if text.chars().count() < 2 { return Ok(Json(json!({"data": []}))); }
    let like = crate::boards::query::like(text);
    let v: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', id, 'kind', kind, 'title', title, 'start', at, 'date', day, 'color', color, 'with', extra) from (
          select 'activity:' || a.id as id, case when a.kind = 'task' then 'task' else 'meeting' end as kind, a.subject as title, a.starts_at as at, person_date(cur_user(), a.starts_at) as day, null as color, (select name from companies where id = a.company_id) as extra from activities a where a.deleted_at is null and a.kind in ('call','meeting','task') and a.starts_at is not null and (a.owner_id = cur_user() or cur_user() = any(a.attendee_ids))
          union all select 'event:' || e.id, 'event', e.title, e.starts_at, coalesce(e.start_date, person_date(cur_user(), e.starts_at)), s.color, s.name from calendar_events e join calendar_sources s on s.id = e.source_id and s.enabled and s.deleted_at is null where e.user_id = cur_user()
          union all select 'time:' || t.id, case when t.status = 'planned' then 'planned' else 'time' end, coalesce(nullif(t.note, ''), case when board_access(i.board_id) <> 'none' then i.name end, p.name, 'Time'), t.started_at, t.date, p.color, p.name from time_entries t left join projects p on p.id = t.project_id left join items i on i.id = t.item_id where t.user_id = cur_user() and t.deleted_at is null) x
        where (title ilike $1 or extra ilike $1) and day between current_date - 366 and current_date + 366 order by abs(day - current_date), at limit 30").bind(like).fetch_all(&mut *tx.c).await?;
    Ok(Json(json!({"data": v})))
}

async fn meetings(tx: &mut Tx, me: Uuid, users: &[Uuid], a: DateTime<Utc>, z: DateTime<Utc>, tz: chrono_tz::Tz, out: &mut Vec<Value>) -> Result<()> {
    let sees = tx.who.can(Module::Crm, Access::Read);
    let v: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', 'activity:' || a.id || ':' || u.id, 'origin', 'activity:' || a.id, 'row_id', a.id, 'user_id', u.id, 'start', a.starts_at, 'end', case when a.ends_at > a.starts_at then a.ends_at else a.starts_at + interval '30 minutes' end) || case when $4 or u.id = $5 then jsonb_build_object('kind', case when a.kind = 'task' then 'task' else 'meeting' end, 'activity_kind', a.kind, 'title', a.subject, 'note', a.body, 'company_id', a.company_id, 'company_name', (select name from companies where id = a.company_id), 'contact_id', a.contact_id, 'contact_name', (select name from contacts where id = a.contact_id), 'deal_id', a.deal_id, 'done', a.done, 'owner_id', a.owner_id, 'attendee_ids', a.attendee_ids, 'project_id', a.project_id, 'project_name', p.name, 'color', p.color, 'phase_id', a.phase_id, 'item_id', a.item_id, 'item_name', (select i.name from items i where i.id = a.item_id and board_access(i.board_id) <> 'none'), 'work_type_id', a.work_type_id, 'billable', a.billable, 'location', a.place, 'url', a.video_url, 'private', a.private, 'free', a.shows_as = 'free', 'repeats', a.repeats, 'series_id', a.series_id, 'reminders', a.reminders, 'attendees', a.guests, 'resources', (select jsonb_agg(jsonb_build_object('id', r.id, 'name', r.name) order by r.name) from bookable_resources r where r.id = any(a.resource_ids)), 'editable', $6 and (a.owner_id = $5 or $7)) else jsonb_build_object('kind', 'busy', 'title', 'Busy', 'private', true) end || case when a.all_day then jsonb_build_object('start_date', (a.starts_at at time zone $8)::date, 'end_date', ((a.ends_at - interval '1 minute') at time zone $8)::date) else '{}' end || jsonb_build_object('all_day', a.all_day, 'logged', u.id = $5 and exists (select 1 from time_entries t where t.user_id = $5 and t.deleted_at is null and (t.origin = 'activity:' || a.id or t.origin like 'activity:' || a.id || '#%')))
        from activities a join unnest($1::uuid[]) u(id) on a.owner_id = u.id or u.id = any(a.attendee_ids) left join projects p on p.id = a.project_id and p.deleted_at is null where (u.id = $5 or a.shows_as = 'busy' or $5 = any(a.attendee_ids) or a.owner_id = $5) and a.kind in ('call','meeting','task') and a.deleted_at is null and a.starts_at < $3 and greatest(a.ends_at, a.starts_at + interval '1 minute') > $2 order by a.starts_at")
        .bind(users).bind(a).bind(z).bind(sees).bind(me).bind(tx.who.can(Module::Crm, Access::Write)).bind(tx.who.manages()).fetch_all(&mut *tx.c).await?;
    out.extend(v);
    // Private ones of others can't be read above; that the time is taken can be known.
    let v: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', 'activity:' || m.id || ':' || m.user_id, 'user_id', m.user_id, 'start', m.starts_at, 'end', m.ends_at, 'kind', 'busy', 'title', 'Busy', 'private', true) from private_meetings($1, $2, $3) m").bind(users).bind(a).bind(z).fetch_all(&mut *tx.c).await?;
    out.extend(v); Ok(())
}
/// Connected calendars. Others see "Busy" unless the owner chose to share details, and private events never show theirs.
async fn events(tx: &mut Tx, me: Uuid, users: &[Uuid], a: DateTime<Utc>, z: DateTime<Utc>, out: &mut Vec<Value>) -> Result<()> {
    let v: Vec<Value> = sqlx::query_scalar("select distinct on (e.user_id, e.key) jsonb_build_object('id', 'event:' || e.id, 'user_id', e.user_id, 'start', e.starts_at, 'end', e.ends_at, 'all_day', e.all_day, 'start_date', e.start_date, 'end_date', e.end_date, 'answer', e.answer, 'tentative', e.answer in ('tentative','waiting'), 'free', e.free) || case when e.user_id = $4 or s.share = 'details' and not e.private then jsonb_build_object('kind', 'event', 'title', coalesce(nullif(e.title, ''), 'Event'), 'location', nullif(e.location, ''), 'url', nullif(e.url, ''), 'organizer', nullif(e.organizer, ''), 'attendees', e.attendees, 'color', s.color, 'calendar', s.name) else jsonb_build_object('kind', 'busy', 'title', 'Busy', 'private', true) end
          || case when e.user_id = $4 then jsonb_build_object('private', e.private, 'origin', 'event:' || e.key, 'source_id', s.id, 'logged', exists (select 1 from time_entries t where t.user_id = $4 and t.deleted_at is null and regexp_replace(t.origin, '#\\d+$', '') = 'event:' || e.key)) else '{}' end
        from calendar_events e join calendar_sources s on s.id = e.source_id and s.enabled and s.deleted_at is null where e.user_id = any($1) and e.starts_at < $3 and e.ends_at >= $2 and e.answer <> 'declined' and (e.user_id = $4 or not e.free) order by e.user_id, e.key, s.created_at").bind(users).bind(a).bind(z).bind(me).fetch_all(&mut *tx.c).await?;
    out.extend(v); Ok(())
}
#[allow(clippy::too_many_arguments)]
async fn time(tx: &mut Tx, me: Uuid, users: &[Uuid], a: DateTime<Utc>, z: DateTime<Utc>, from: NaiveDate, to: NaiveDate, out: &mut Vec<Value>) -> Result<()> {
    let all = tx.who.money(); let users: Vec<Uuid> = users.iter().copied().filter(|u| all || *u == me).collect();
    let v: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', 'time:' || t.id, 'row_id', t.id, 'kind', case when t.status = 'planned' then 'planned' else 'time' end, 'user_id', t.user_id, 'title', coalesce(nullif(t.note, ''), case when board_access(i.board_id) <> 'none' then i.name end, p.name, 'Time'), 'date', t.date, 'start', t.started_at, 'end', case when t.running then now() else t.ended_at end, 'untimed', t.started_at is null or (t.ended_at is null and not t.running), 'minutes', t.minutes, 'running', t.running, 'status', t.status, 'billable', t.billable, 'note', t.note, 'project_id', t.project_id, 'project_name', p.name, 'color', p.color, 'item_id', t.item_id, 'item_name', case when board_access(i.board_id) <> 'none' then i.name end, 'work_type_id', t.work_type_id, 'company_id', t.company_id, 'from_origin', t.origin, 'review_note', t.review_note, 'editable', $6 and not t.running and t.status in ('planned','confirmed') and (t.user_id = $7 or $8), 'origin', case when t.status = 'planned' then 'planned:' || t.id end)
        from time_entries t left join projects p on p.id = t.project_id left join items i on i.id = t.item_id where t.user_id = any($1) and t.deleted_at is null and (t.date between $2 and $3 or t.started_at < $5 and t.ended_at > $4) order by t.date, t.started_at nulls last, t.created_at").bind(&users).bind(from).bind(to).bind(a).bind(z).bind(tx.who.can(Module::Time, Access::Write)).bind(me).bind(tx.who.manages()).fetch_all(&mut *tx.c).await?;
    out.extend(v); Ok(())
}
/// Items with a clock time are blocks; the others are due that day.
async fn tasks(tx: &mut Tx, users: &[Uuid], from: NaiveDate, to: NaiveDate, tasks: bool, deadlines: bool, out: &mut Vec<Value>) -> Result<()> {
    let (tz, _) = crate::platform::local_day(tx).await?; let clock = |v: &Value| v.as_str().and_then(|t| NaiveTime::parse_from_str(t, "%H:%M").ok());
    for i in boards::search::dated(tx, users, from, to).await? {
        let (Some(s), Some(e)) = (date(&i["start"]), date(&i["end"])) else { continue }; let base = json!({"row_id": i["id"], "item_id": i["id"], "title": i["name"], "board_id": i["board_id"], "board_name": i["board_name"], "url": format!("/boards/{}?item={}", i["board_id"].as_str().unwrap_or_default(), i["id"].as_str().unwrap_or_default())});
        for u in i["users"].as_array().into_iter().flatten() {
            let mut v = base.clone(); v["user_id"] = u.clone(); let key = format!("{}:{}", i["id"].as_str().unwrap_or_default(), u.as_str().unwrap_or_default());
            if let Some(t) = clock(&i["time"]) { if !tasks { continue; } let a = ical::local(tz, s.and_time(t)); let z = clock(&i["end_time"]).map(|t| ical::local(tz, e.and_time(t))).filter(|z| *z > a).unwrap_or(a + TimeDelta::minutes(30)); v["id"] = json!(format!("task:{key}")); v["kind"] = json!("task"); v["start"] = json!(a); v["end"] = json!(z); out.push(v); }
            else if deadlines && e >= from && e <= to { v["id"] = json!(format!("due:{key}")); v["kind"] = json!("deadline"); v["all_day"] = json!(true); v["start_date"] = json!(e); v["end_date"] = json!(e); out.push(v); }
        }
    }
    Ok(())
}
