//! Who is available, what they are booked on, and time off.
use super::{actions::Maybe, util::*};
use crate::{ctx::{App, Ctx, Tx}, crud, error::{Error, Result, field}};
use axum::{Json, Router, extract::{Path, Query}, routing::{get, post}};
use chrono::{Days, NaiveDate};
use keystead_core::caps::{Access, Module};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/planner", get(planner_h)).route("/bookings/preview", get(preview_h)).route("/bookings/{id}/split", post(split_h)).route("/time-off/{id}/approve", post(approve_h)).route("/time-off/{id}/reject", post(reject_h)) }

pub async fn time_off_rules(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    in_order(b, old, "start_date", "end_date")?;
    if old.is_none() && !b.contains_key("user_id") { b.insert("user_id".into(), json!(tx.who.uid()?)); }
    if tx.who.manages() {
        if changes(b, old, "status") { b.insert("reviewed_by".into(), if text(b, "status") == Some("requested") { Value::Null } else { json!(tx.who.user) }); }
    } else {
        if changes(b, old, "status") && text(b, "status") != Some("requested") { return Err(Error::Forbidden("Only managers can decide on time off".into())); }
        // A decision covers the dates that were asked for, not whatever they become later.
        if ["start_date", "end_date", "kind", "half_day"].iter().any(|k| changes(b, old, k)) { b.insert("status".into(), "requested".into()); b.insert("reviewed_by".into(), Value::Null); }
    }
    super::leave::enough(tx, b, old).await
}
/// What somebody fills in says how they mean it: hours a day, a share of the day, or hours in all. The other two are dropped.
pub fn booking_rules(b: &mut Body, old: Option<&Value>) -> Result<()> {
    in_order(b, old, "start_date", "end_date")?;
    const BY: [(&str, &str); 3] = [("hours", "hours_per_day"), ("share", "share"), ("total", "total_hours")];
    if !b.contains_key("measure") && let Some((m, _)) = BY.iter().rev().find(|(_, f)| changes(b, old, f) && !after(b, old, f).is_null()) { b.insert("measure".into(), json!(m)); }
    let by = after(b, old, "measure").as_str().unwrap_or("hours").to_string();
    for (m, f) in BY { if m == by { if m != "hours" && after(b, old, f).is_null() { return field(f, if m == "share" { "Enter a share of the day" } else { "Enter the hours in all" }); } } else if f != "hours_per_day" && (b.contains_key(f) || old.is_some_and(|o| !o[f].is_null())) { b.insert(f.into(), Value::Null); } else if f == "hours_per_day" { b.shift_remove(f); } }
    if b.get("share").and_then(dec).is_some_and(|h| h <= 0.into() || h > 100.into()) { return field("share", "Enter more than 0 and up to 100 % of a day"); }
    if b.get("total_hours").and_then(dec).is_some_and(|h| h <= 0.into() || h > 20_000.into()) { return field("total_hours", "Enter more than 0 and up to 20,000 hours"); }
    if b.get("hours_per_day").and_then(dec).is_some_and(|h| h <= 0.into() || h > 24.into()) { return field("hours_per_day", "Enter more than 0 and up to 24 hours a day"); }
    Ok(())
}

#[derive(Default, Deserialize)] #[serde(default)] struct Note { note: Option<String> }
async fn approve_h(ctx: Ctx, Path(id): Path<Uuid>, Maybe(n): Maybe<Note>) -> Result<Json<Value>> { decide(ctx, id, "approved", n.note).await }
async fn reject_h(ctx: Ctx, Path(id): Path<Uuid>, Maybe(n): Maybe<Note>) -> Result<Json<Value>> { decide(ctx, id, "rejected", n.note).await }
async fn decide(ctx: Ctx, id: Uuid, to: &str, note: Option<String>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    if !tx.who.manages() { return Err(Error::Forbidden("Only managers can decide on time off".into())); }
    let r = crud::resource("time_off")?;
    if crud::fetch(&mut tx, r, id).await?["status"] == to { return Err(Error::Conflict(format!("It is already {to}"))); }
    let v = crud::update(&mut tx, r, id, json!({"status": to})).await?;
    if let Some(u) = self::id_of_user(&v) { notify(&mut tx, u, "time_off", &format!("Your time off from {} to {} was {to}", v["start_date"].as_str().unwrap_or_default(), v["end_date"].as_str().unwrap_or_default()), note.as_deref(), ("time_off_request", id), "/time-off?tab=requests").await?; }
    tx.commit().await?; Ok(Json(v))
}
fn id_of_user(v: &Value) -> Option<Uuid> { id(&v["user_id"]) }

#[derive(Deserialize)] struct Q { from: Option<NaiveDate>, to: Option<NaiveDate> }
async fn planner_h(ctx: Ctx, Query(q): Query<Q>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Resourcing, Access::Read)?;
    let o = org(&mut tx).await?;
    let from = q.from.unwrap_or_else(|| week_of(o.today, o.week_start));
    let to = q.to.or_else(|| from.checked_add_days(Days::new(27))).unwrap_or(from);
    if to < from || (to - from).num_days() > 366 { return field("to", "Choose a period of up to a year"); }
    let mut people: Vec<Value> = sqlx::query_scalar(PEOPLE).bind(from).bind(to).bind(super::utilisation::sees_all(&tx)).fetch_all(&mut *tx.c).await?;
    let rows = |filter: Value| crud::ListQ { filter: Some(filter.to_string()), sort: Some("start_date".into()), limit: Some(1000), ..Default::default() };
    let overlap = json!([{"field": "start_date", "op": "lte", "value": to}, {"field": "end_date", "op": "gte", "value": from}]);
    let bookings = crud::list(&mut tx, crud::resource("bookings")?, &rows(json!({"and": overlap}))).await?["data"].take();
    let mut off = if tx.who.can(Module::Time, Access::Read) { crud::list(&mut tx, crud::resource("time_off")?, &rows(json!({"and": [{"and": overlap}, {"field": "status", "op": "ne", "value": "rejected"}]}))).await?["data"].take() } else { json!([]) };
    // Colleagues need to see that someone is away, not why.
    if !tx.who.manages() || !tx.who.can(Module::Time, Access::Read) { for t in off.as_array_mut().into_iter().flatten() { if id(&t["user_id"]) != tx.who.user && let Some(m) = t.as_object_mut() { m.shift_remove("kind"); m.shift_remove("note"); } } }
    let of = |list: &Value, user: &Value| Value::Array(list.as_array().into_iter().flatten().filter(|x| x["user_id"] == *user).cloned().collect());
    // The hours of each day, however the booking was put, so that the page has nothing to work out.
    let days: Vec<(Uuid, Value)> = sqlx::query_as("select id, jsonb_object_agg(day, round(hours, 2)::float8) filter (where hours > 0) from booking_days($1, $2) group by id").bind(from).bind(to).fetch_all(&mut *tx.c).await?;
    let days: std::collections::HashMap<Uuid, Value> = days.into_iter().collect(); let mut bookings = bookings;
    for b in bookings.as_array_mut().into_iter().flatten() { let d = id(&b["id"]).and_then(|i| days.get(&i).cloned()).unwrap_or(Value::Null); b["days"] = if d.is_null() { json!({}) } else { d }; }
    for p in &mut people { let u = p["user"]["id"].clone(); p["bookings"] = of(&bookings, &u); p["time_off"] = of(&off, &u); }
    let holidays: Value = sqlx::query_scalar("select coalesce(jsonb_agg(jsonb_build_object('id', id, 'date', date, 'name', name, 'region', region) order by date), '[]') from holidays where deleted_at is null and date between $1 and $2").bind(from).bind(to).fetch_one(&mut *tx.c).await?;
    Ok(Json(json!({"from": from, "to": to, "people": people, "unassigned": of(&bookings, &Value::Null), "holidays": holidays})))
}

#[derive(Deserialize)] struct Preview { user_id: Option<Uuid>, start_date: NaiveDate, end_date: NaiveDate, measure: Option<String>, amount: rust_decimal::Decimal, /** The booking being changed, which doesn't stand in its own way. */ instead_of: Option<Uuid> }
/// What a booking would take before it is saved: working days, hours, days that drop out, and days that would be too full.
async fn preview_h(ctx: Ctx, Query(q): Query<Preview>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Resourcing, Access::Read)?; if q.end_date < q.start_date || (q.end_date - q.start_date).num_days() > 1100 { return field("end_date", "Choose a period of up to three years"); }
    let m = q.measure.as_deref().unwrap_or("hours"); if !["hours", "share", "total"].contains(&m) { return field("measure", "Use hours, share or total"); }
    let v: Value = sqlx::query_scalar("with d as (select day, contract, contract - holiday - blocked base, capacity cap, off, holiday_name from people_days($2, $3) where user_id = $1 and contract > 0 union all select day, base, base, base, 0, null from usual_days($2, $3) where $1 is null),
        h as (select d.*, booked_hours($4, $5, $5, $5, base, cap, sum(cap) over ()) h from d), n as (select h.*, case when base > 0 then case when $4 = 'total' then h else h * cap / base end else 0 end net from h),
        o as (select day, sum(net) h from booking_days($2, $3) where user_id = $1 and not tentative and id is distinct from $6 group by 1)
        select jsonb_build_object('days', count(*) filter (where net > 0), 'minutes', coalesce(round(sum(net) * 60), 0)::int, 'most', coalesce(max(net), 0)::float8, 'free_minutes', coalesce(round(sum(greatest(cap - coalesce(o.h, 0), 0)) * 60), 0)::int,
          'skipped', coalesce(jsonb_agg(jsonb_build_object('date', day, 'why', case when off > 0 and base > 0 then 'Time off' else coalesce(holiday_name, 'Not worked') end) order by day) filter (where cap = 0), '[]'), 'too_full', coalesce(jsonb_agg(day order by day) filter (where net + coalesce(o.h, 0) > cap + 0.01), '[]'))
        from n left join o using (day)").bind(q.user_id).bind(q.start_date).bind(q.end_date).bind(m).bind(q.amount).bind(q.instead_of).fetch_one(&mut *tx.c).await?;
    Ok(Json(v))
}
/// Stored beside a share or a total, for whoever only reads hours a day.
pub async fn booking_saved(tx: &mut Tx, id: Uuid) -> Result<()> {
    let most: Option<f64> = sqlx::query_scalar("with b as (select * from bookings where id = $1 and measure <> 'hours'), d as (select d.hours from b cross join lateral booking_days(b.start_date, b.end_date) d where d.id = b.id and d.hours > 0), s as (update bookings set hours_per_day = coalesce((select round(avg(hours), 2) from d), 0) where id in (select id from b)) select max(hours)::float8 from d").bind(id).fetch_one(&mut *tx.c).await?;
    if most.is_some_and(|m| m > 24.0) { return field("total_hours", "That is more than 24 hours on a working day"); } Ok(())
}

#[derive(Deserialize)] struct Split { /** First day of the second part. */ on: NaiveDate, /** Who does the second part; nobody yet if null, the same person if left out. */ #[serde(default, deserialize_with = "given")] user_id: Option<Option<Uuid>> }
fn given<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<Option<Uuid>>, D::Error> { Option::deserialize(d).map(Some) }
/// Two bookings instead of one. Hours in all are shared out by what falls on each side.
async fn split_h(ctx: Ctx, Path(id): Path<Uuid>, Json(s): Json<Split>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let r = crud::resource("bookings")?; tx.who.need_on(r, Access::Write)?; let b = crud::fetch(&mut tx, r, id).await?;
    let (Some(a), Some(z)) = (date(&b["start_date"]), date(&b["end_date"])) else { return Err(crate::error::not_found("booking")) }; if s.on <= a || s.on > z { return field("on", "Choose a day after the first and up to the last"); }
    let (mut first, mut second) = (json!({"end_date": s.on - Days::new(1)}), Map::new());
    for k in ["user_id", "job_role_id", "project_id", "item_id", "tentative", "note", "measure", "hours_per_day", "share", "total_hours"] { if !b[k].is_null() { second.insert(k.into(), b[k].clone()); } }
    if b["measure"] == "total" {
        let (x, all): (rust_decimal::Decimal, rust_decimal::Decimal) = sqlx::query_as("select coalesce(sum(net) filter (where day < $4), 0), coalesce(sum(net), 0) from booking_days($2, $3) where id = $1").bind(id).bind(a).bind(z).bind(s.on).fetch_one(&mut *tx.c).await?;
        let x = calc::round2(x); if x.is_zero() || x >= all { return field("on", "One of the parts would have no working day"); }
        first["total_hours"] = json!(x.to_string()); second.insert("total_hours".into(), json!((dec(&b["total_hours"]).unwrap_or(all) - x).to_string()));
    }
    second.insert("start_date".into(), json!(s.on)); second.insert("end_date".into(), json!(z)); if let Some(u) = s.user_id { second.insert("user_id".into(), json!(u)); }
    let first = crud::update(&mut tx, r, id, first).await?; let second = crud::insert(&mut tx, r, Value::Object(second)).await?; tx.commit().await?; Ok(Json(json!({"first": first, "second": second})))
}

/// Item load: the board's estimate in hours (its first number column measured in "h") spread over the working days of the item's
/// dates and split between its people. Finished items and boards the caller can't open are left out.
const PEOPLE: &str = "
with cap as (select * from people_capacity($1, $2)),
aim as materialized (select * from target_spans($1, $2) where pct is not null and ($3 or user_id = cur_user())),
book as (select b.user_id, b.day, sum(b.hours) filter (where not b.tentative) booked, sum(b.hours) filter (where b.tentative) tentative, sum(b.hours) filter (where not b.tentative and b.project_id is not null and coalesce(pr.billing, '') <> 'non_billable') billable
    from booking_days($1, $2) b left join projects pr on pr.id = b.project_id where b.user_id is not null group by 1, 2),
cols as (select b.id board_id,
      (select key from columns where board_id = b.id and type = 'people' and scope = 'item' and deleted_at is null order by position limit 1) people,
      (select key from columns where board_id = b.id and type in ('timeline','date') and scope = 'item' and deleted_at is null order by type desc, position limit 1) dates,
      (select key from columns where board_id = b.id and type = 'number' and scope = 'item' and lower(settings->>'unit') in ('h','hour','hours') and deleted_at is null order by position limit 1) hours,
      (select key from columns where board_id = b.id and type = 'status' and scope = 'item' and deleted_at is null order by position limit 1) status,
      (select array_agg(o->>'id') from (select settings from columns where board_id = b.id and type = 'status' and scope = 'item' and deleted_at is null order by position limit 1) s, jsonb_array_elements(case when jsonb_typeof(s.settings->'options') = 'array' then s.settings->'options' else '[]' end) o where o->'done' = 'true') done
    from boards b where b.deleted_at is null and b.archived_at is null and board_access(b.id) <> 'none'),
task as (select i.id, (i.cells->c.hours)::text::numeric hours, i.cells->c.people people, d.s, coalesce(d.e, d.s) e
    from cols c join items i on i.board_id = c.board_id and i.deleted_at is null and i.archived_at is null and i.parent_id is null
    cross join lateral (select (coalesce(i.cells->c.dates->>'start', i.cells->c.dates->>'date'))::date s, (i.cells->c.dates->>'end')::date e) d
    where c.people is not null and c.dates is not null and c.hours is not null and jsonb_typeof(i.cells->c.hours) = 'number' and jsonb_typeof(i.cells->c.people) = 'array' and d.s <= $2 and coalesce(d.e, d.s) >= $1
      and not coalesce(i.cells->>c.status = any(c.done), false)),
share as (select t.id, t.s, t.e, t.hours / greatest(jsonb_array_length(t.people), 1) hours, p->>'id' user_id from task t, jsonb_array_elements(t.people) p),
full_cap as (select * from people_capacity(least($1, (select min(s) from share)), greatest($2, (select max(e) from share)))),
load as (select s.user_id, c.day, sum(s.hours / n.days) hours from share s join full_cap c on c.user_id::text = s.user_id and c.day between s.s and s.e and c.base > 0
    cross join lateral (select count(*) days from full_cap f where f.user_id = c.user_id and f.day between s.s and s.e and f.base > 0) n where c.day between $1 and $2 group by 1, 2)
select jsonb_build_object('user', jsonb_build_object('id', u.id, 'name', u.name, 'color', u.color, 'avatar_url', u.avatar_url, 'title', u.title), 'role', case when r.id is not null then jsonb_build_object('id', r.id, 'name', r.name) end,
    'skills', coalesce(p.skills, '{}'), 'department', p.department, 'location', p.location, 'weekly_hours', coalesce(p.weekly_hours, 40),
    'days', (select jsonb_object_agg(c.day, jsonb_build_object('capacity', round(c.capacity, 2), 'booked', round(coalesce(b.booked, 0), 2), 'tentative', round(coalesce(b.tentative, 0), 2), 'tasks', round(coalesce(l.hours, 0), 2), 'time_off', round(c.off, 2), 'billable', round(coalesce(b.billable, 0), 2), 'target', round(c.capacity * a.pct / 100, 2)) order by c.day)
        from cap c left join book b using (user_id, day) left join load l on l.user_id = c.user_id::text and l.day = c.day left join aim a on a.user_id = c.user_id and c.day between a.first_day and a.last_day where c.user_id = u.id))
from memberships m join users u on u.id = m.user_id left join people_profiles p on p.user_id = u.id and p.deleted_at is null left join job_roles r on r.id = p.job_role_id and r.deleted_at is null
where m.org_id = cur_org() and m.active and m.role <> 'guest' order by u.name, u.id";
