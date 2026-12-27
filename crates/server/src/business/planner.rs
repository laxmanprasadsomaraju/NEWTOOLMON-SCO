//! Who is available, what they are booked on, and time off.
use super::{actions::Maybe, util::*};
use crate::{ctx::{App, Ctx, Tx}, crud, error::{Error, Result, field}};
use axum::{Json, Router, extract::{Path, Query}, routing::{get, post}};
use chrono::{Days, NaiveDate};
use keystead_core::caps::{Access, Module};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/planner", get(planner_h)).route("/time-off/{id}/approve", post(approve_h)).route("/time-off/{id}/reject", post(reject_h)) }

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
pub fn booking_rules(b: &mut Body, old: Option<&Value>) -> Result<()> {
    in_order(b, old, "start_date", "end_date")?;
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
    for p in &mut people { let u = p["user"]["id"].clone(); p["bookings"] = of(&bookings, &u); p["time_off"] = of(&off, &u); }
    let holidays: Value = sqlx::query_scalar("select coalesce(jsonb_agg(jsonb_build_object('id', id, 'date', date, 'name', name, 'region', region) order by date), '[]') from holidays where deleted_at is null and date between $1 and $2").bind(from).bind(to).fetch_one(&mut *tx.c).await?;
    Ok(Json(json!({"from": from, "to": to, "people": people, "unassigned": of(&bookings, &Value::Null), "holidays": holidays})))
}

/// Item load: the board's estimate in hours (its first number column measured in "h") spread over the working days of the item's
/// dates and split between its people. Finished items and boards the caller can't open are left out.
const PEOPLE: &str = "
with cap as (select * from people_capacity($1, $2)),
aim as materialized (select * from target_spans($1, $2) where pct is not null and ($3 or user_id = cur_user())),
book as (select c.user_id, c.day, sum(b.hours_per_day) filter (where not b.tentative) booked, sum(b.hours_per_day) filter (where b.tentative) tentative, sum(b.hours_per_day) filter (where not b.tentative and b.project_id is not null and coalesce(pr.billing, '') <> 'non_billable') billable
    from cap c join bookings b on b.user_id = c.user_id and c.day between b.start_date and b.end_date and b.deleted_at is null left join projects pr on pr.id = b.project_id where c.base > 0 group by 1, 2),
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
