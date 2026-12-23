//! Sprints and flow reports. History comes from the event log, so nothing extra has to be recorded.
use super::{model::*, query::{self, Q}};
use crate::{ctx::{Ctx, Tx}, error::{Error, Result, bad, field, not_found}, events::{self, Ev}};
use axum::{Json, extract::{Path, Query}};
use chrono::{DateTime, Days, NaiveDate, Utc};
use keystead_core::{columns::{self, ColumnType as T}, value::{Val, aggregate, dec, num}};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

#[derive(sqlx::FromRow)] struct Sprint { id: Uuid, board_id: Uuid, name: String, start_date: Option<NaiveDate>, end_date: Option<NaiveDate>, state: String, stats: Value }
async fn sprint(tx: &mut Tx, id: Uuid) -> Result<(Sprint, Board)> {
    let s: Sprint = sqlx::query_as("select id, board_id, name, start_date, end_date, state, stats from sprints where id = $1 and deleted_at is null for update").bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("sprint"))?;
    let b = Board::load(tx, s.board_id).await.map_err(|_| not_found("sprint"))?; Ok((s, b))
}
async fn shown(tx: &mut Tx, id: Uuid) -> Result<Value> { Ok(sqlx::query_scalar("select to_jsonb(s) - 'org_id' - 'deleted_at' from sprints s where id = $1").bind(id).fetch_one(&mut *tx.c).await?) }
async fn say(tx: &mut Tx, s: &Sprint, verb: &str, data: Value) -> Result<()> { events::emit(tx, Ev { verb, object_type: "sprint", object_id: s.id, board_id: Some(s.board_id), title: Some(&s.name), data }).await?; Ok(()) }

/// The column that sizes work: the board's choice, else a number column named like points or estimate.
fn points_col(b: &Board) -> Option<&Column> { let named = |c: &&Column| { let n = c.name.to_lowercase(); n.contains("point") || n.contains("estimate") }; b.settings["points_column"].as_str().and_then(|k| b.col(false, k)).filter(|c| c.ty == T::Number && c.visible).or_else(|| b.seen(false).filter(|c| c.ty == T::Number).find(named)) }
/// Without a size column every item counts as one.
fn points(b: &Board, r: &Row) -> Decimal { match points_col(b) { Some(c) => dec(r.cell(&c.key)).unwrap_or(Decimal::ZERO), None => Decimal::ONE } }
async fn sprint_rows(tx: &mut Tx, id: Uuid) -> Result<Vec<(Row, DateTime<Utc>)>> {
    let added: HashMap<Uuid, DateTime<Utc>> = sqlx::query_as("select item_id, added_at from sprint_items where sprint_id = $1").bind(id).fetch_all(&mut *tx.c).await?.into_iter().collect();
    Ok(Row::find_many(tx, &added.keys().copied().collect::<Vec<_>>()).await?.into_iter().filter_map(|r| { let a = *added.get(&r.id)?; Some((r, a)) }).collect())
}

pub async fn start_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let (s, b) = sprint(&mut tx, id).await?; b.need_items()?;
    if s.state != "planned" { return Err(Error::Conflict("This sprint has already started".into())); }
    sqlx::query("select pg_advisory_xact_lock(hashtextextended($1::text, 2))").bind(b.id).execute(&mut *tx.c).await?;
    if sqlx::query_scalar::<_, bool>("select exists(select 1 from sprints where board_id = $1 and state = 'active' and deleted_at is null)").bind(b.id).fetch_one(&mut *tx.c).await? { return Err(Error::Conflict("Another sprint is active on this board. Complete it first.".into())); }
    let rows = sprint_rows(&mut tx, id).await?; let committed: Decimal = rows.iter().map(|r| points(&b, &r.0)).sum(); let today = Clock::load(&mut tx).await?.today();
    sqlx::query("update sprints set state = 'active', start_date = coalesce(start_date, $2), end_date = coalesce(end_date, coalesce(start_date, $2) + 13), stats = stats || $3 where id = $1").bind(id).bind(today).bind(json!({"committed": num(committed), "committed_items": rows.len(), "started_at": Utc::now()})).execute(&mut *tx.c).await?;
    say(&mut tx, &s, "started", json!({})).await?; let v = shown(&mut tx, id).await?; tx.commit().await?; Ok(Json(v))
}
#[derive(Default, Deserialize)] #[serde(default)] pub struct Complete { move_open_to: Option<Uuid> }
/// Freezes the results. Unfinished items go to `move_open_to`, or back to the backlog.
pub async fn complete_h(ctx: Ctx, Path(id): Path<Uuid>, body: Option<Json<Complete>>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let (s, b) = sprint(&mut tx, id).await?; b.need_items()?;
    if s.state != "active" { return Err(Error::Conflict("Only an active sprint can be completed".into())); }
    let to = body.and_then(|b| b.0.move_open_to);
    if let Some(t) = to { let ok: bool = sqlx::query_scalar("select exists(select 1 from sprints where id = $1 and board_id = $2 and state <> 'completed' and id <> $3 and deleted_at is null)").bind(t).bind(b.id).bind(id).fetch_one(&mut *tx.c).await?; if !ok { return field("move_open_to", "Choose an unfinished sprint on this board"); } }
    let rows = sprint_rows(&mut tx, id).await?;
    let (done, open): (Vec<_>, Vec<_>) = rows.iter().partition(|r| b.is_done(&r.0));
    let sum = |l: &[&(Row, DateTime<Utc>)]| num(l.iter().map(|r| points(&b, &r.0)).sum());
    let stats = json!({"completed": sum(&done), "completed_items": done.len(), "open": sum(&open), "open_items": open.len(), "completed_at": Utc::now(), "open_item_ids": open.iter().map(|r| r.0.id).collect::<Vec<_>>()});
    let ids: Vec<Uuid> = open.iter().map(|r| r.0.id).collect();
    if let Some(t) = to { sqlx::query("insert into sprint_items (sprint_id, item_id) select $1, unnest($2::uuid[]) on conflict do nothing").bind(t).bind(&ids).execute(&mut *tx.c).await?; }
    // Rows stay on the finished sprint: they are its record.
    sqlx::query("update sprints set state = 'completed', stats = stats || $2 where id = $1").bind(id).bind(&stats).execute(&mut *tx.c).await?;
    say(&mut tx, &s, "completed", json!({"moved": ids.len(), "to": to})).await?; let v = shown(&mut tx, id).await?; tx.commit().await?; Ok(Json(v))
}
#[derive(Deserialize)] pub struct Scope { #[serde(default)] add: Vec<Uuid>, #[serde(default)] remove: Vec<Uuid> }
pub async fn items_h(ctx: Ctx, Path(id): Path<Uuid>, Json(p): Json<Scope>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let (s, b) = sprint(&mut tx, id).await?; b.need_items()?;
    if s.state == "completed" { return Err(Error::Conflict("This sprint is finished. Its items can't change.".into())); }
    if p.add.len() + p.remove.len() > 2000 { return bad("At most 2000 items at a time"); }
    let want: HashSet<Uuid> = p.add.iter().copied().collect(); let n: i64 = sqlx::query_scalar("select count(*) from items where id = any($1) and board_id = $2 and deleted_at is null").bind(&p.add).bind(b.id).fetch_one(&mut *tx.c).await?;
    if n != want.len() as i64 { return field("add", "Some items aren't on this board"); }
    sqlx::query("delete from sprint_items where sprint_id = $1 and item_id = any($2)").bind(id).bind(&p.remove).execute(&mut *tx.c).await?;
    // An item belongs to one unfinished sprint at a time.
    sqlx::query("delete from sprint_items where item_id = any($1) and sprint_id in (select id from sprints where board_id = $2 and state <> 'completed' and id <> $3)").bind(&p.add).bind(b.id).bind(id).execute(&mut *tx.c).await?;
    sqlx::query("insert into sprint_items (sprint_id, item_id) select distinct $1::uuid, x from unnest($2::uuid[]) x on conflict do nothing").bind(id).bind(&p.add).execute(&mut *tx.c).await?;
    say(&mut tx, &s, "updated", json!({"added": p.add, "removed": p.remove})).await?;
    let ids: Vec<Uuid> = sqlx::query_scalar("select item_id from sprint_items where sprint_id = $1 order by added_at, item_id").bind(id).fetch_all(&mut *tx.c).await?; tx.commit().await?;
    Ok(Json(json!({"item_ids": ids})))
}

/// Each item's statuses over time: when it entered each one. The last entry is where it is now.
struct Trail(HashMap<Uuid, Vec<(DateTime<Utc>, Option<String>)>>);
impl Trail {
    async fn load(tx: &mut Tx, rows: &[&Row], key: &str) -> Result<Trail> {
        let ids: Vec<Uuid> = rows.iter().map(|r| r.id).collect(); let field = format!("cells.{key}");
        let ev: Vec<(Uuid, DateTime<Utc>, Value)> = sqlx::query_as("select object_id, created_at, data->'changes'->$2 from events where object_type = 'item' and object_id = any($1) and data->'changes' ? $2 order by id").bind(&ids).bind(&field).fetch_all(&mut *tx.c).await?;
        let mut by: HashMap<Uuid, Vec<(DateTime<Utc>, Value)>> = HashMap::new(); for (i, at, c) in ev { by.entry(i).or_default().push((at, c)); }
        let s = |v: &Value| v.as_str().map(str::to_string);
        Ok(Trail(rows.iter().map(|r| {
            let changes = by.remove(&r.id).unwrap_or_default();
            // Whatever the first change moved away from is what the item was created with.
            let first = changes.first().map(|c| s(&c.1["from"])).unwrap_or_else(|| s(r.cell(key)));
            let mut t = vec![(r.created_at, first)]; t.extend(changes.into_iter().map(|(at, c)| (at, s(&c["to"])))); (r.id, t)
        }).collect()))
    }
    fn at(&self, id: Uuid, when: DateTime<Utc>) -> Option<&str> { self.0.get(&id)?.iter().rev().find(|x| x.0 <= when)?.1.as_deref() }
    fn exists(&self, id: Uuid, when: DateTime<Utc>) -> bool { self.0.get(&id).and_then(|t| t.first()).is_some_and(|x| x.0 <= when) }
}
/// The moment a day ends where the organisation is.
fn day_end(d: NaiveDate, tz: &str) -> DateTime<Utc> { let zone: chrono_tz::Tz = tz.parse().unwrap_or(chrono_tz::UTC); let n = (d + Days::new(1)).and_time(chrono::NaiveTime::MIN); n.and_local_timezone(zone).earliest().map(|t| t.with_timezone(&Utc)).unwrap_or_else(|| n.and_utc()) }

pub async fn report_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let (s, b) = sprint(&mut tx, id).await?; let clock = Clock::load(&mut tx).await?;
    let rows = sprint_rows(&mut tx, id).await?; let refs: Vec<&Row> = rows.iter().map(|r| &r.0).collect();
    let status = b.status(false, None); let trail = match status { Some(c) => Some((c, Trail::load(&mut tx, &refs, &c.key).await?)), None => None };
    let open_end: Option<DateTime<Utc>> = s.stats["completed_at"].as_str().and_then(|t| t.parse().ok());
    let started: Option<DateTime<Utc>> = s.stats["started_at"].as_str().and_then(|t| t.parse().ok());
    let mut days = vec![];
    if let (Some(from), Some(to)) = (s.start_date, s.end_date) {
        let to = to.max(from).min(from + Days::new(180)); let n = (to - from).num_days().max(1);
        let total: Decimal = s.stats.get("committed").and_then(dec).unwrap_or_else(|| rows.iter().map(|r| points(&b, &r.0)).sum());
        for k in 0..=(to - from).num_days() {
            let d = from + Days::new(k as u64); let mut when = day_end(d, &clock.tz); if let Some(e) = open_end { when = when.min(e); }
            let ideal = num((total * Decimal::from(n - k) / Decimal::from(n)).round_dp(2));
            if d > clock.today() { days.push(json!({"date": d, "ideal": ideal, "remaining": null, "completed": null, "scope": null})); continue; }
            let (mut scope, mut done) = (Decimal::ZERO, Decimal::ZERO);
            for (r, added) in &rows { if *added > when && started.is_none_or(|s| *added > s) { continue; } let p = points(&b, r); scope += p; if trail.as_ref().is_some_and(|(c, t)| t.at(r.id, when).is_some_and(|o| columns::is_done(&c.settings, o))) { done += p; } }
            days.push(json!({"date": d, "ideal": ideal, "remaining": num(scope - done), "completed": num(done), "scope": num(scope)}));
        }
    }
    let past: Vec<(Uuid, String, Value)> = sqlx::query_as("select id, name, stats from sprints where board_id = $1 and state = 'completed' and deleted_at is null order by (stats->>'completed_at')::timestamptz desc limit 10").bind(b.id).fetch_all(&mut *tx.c).await?;
    let velocity: Vec<Value> = past.iter().rev().map(|(i, n, st)| json!({"id": i, "name": n, "committed": st["committed"], "completed": st["completed"]})).collect();
    let average = aggregate("avg", &past.iter().filter_map(|p| dec(&p.2["completed"]).map(Val::Num)).collect::<Vec<_>>()).unwrap_or(Val::Null).json();
    let ids: Vec<Uuid> = rows.iter().map(|r| r.0.id).collect();
    let left: HashSet<Uuid> = self::ids(&s.stats["open_item_ids"]).into_iter().collect();
    let items: Vec<Value> = rows.iter().map(|(r, a)| json!({"id": r.id, "name": r.name, "key": r.key(&b), "points": num(points(&b, r)), "done": if s.state == "completed" { !left.contains(&r.id) } else { b.is_done(r) }, "added_at": a, "added_late": started.is_some_and(|s| *a > s)})).collect();
    let sprint = shown(&mut tx, id).await?;
    Ok(Json(json!({"sprint": sprint, "days": days, "velocity": velocity, "average_velocity": average, "item_ids": ids, "items": items, "unit": if points_col(&b).is_some() { "points" } else { "items" }})))
}

#[derive(Default, Deserialize)] pub struct FlowQ { column: Option<String>, from: Option<NaiveDate>, to: Option<NaiveDate>, filter: Option<String> }
struct Flow { b: Board, col: Column, rows: Vec<Row>, trail: Trail, clock: Clock }
async fn flow(tx: &mut Tx, id: Uuid, q: &FlowQ) -> Result<Flow> {
    let b = Board::load(tx, id).await?; let clock = Clock::load(tx).await?;
    let Some(col) = b.status(false, q.column.as_deref()).cloned() else { return field("column", "This report needs a status column") };
    if col.is_restricted() { return field("column", "History isn't kept for columns limited to some people"); }
    let rows: Vec<Row> = query::find_all(tx, &b, Q { filter: q.filter.clone().map(Value::from).unwrap_or(Value::Null), ..Default::default() }, &clock).await?.into_iter().map(|i| i.row).collect();
    let trail = Trail::load(tx, &rows.iter().collect::<Vec<_>>(), &col.key).await?;
    Ok(Flow { b, col, rows, trail, clock })
}
const HOUR: Decimal = Decimal::from_parts(3600, 0, 0, false, 0);
pub async fn time_in_status_h(ctx: Ctx, Path(id): Path<Uuid>, Query(q): Query<FlowQ>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let f = flow(&mut tx, id, &q).await?; let now = Utc::now();
    let mut sums: HashMap<String, (i64, HashSet<Uuid>)> = HashMap::new(); let mut items = vec![];
    for r in &f.rows {
        let t = &f.trail.0[&r.id]; let mut mine: HashMap<&str, i64> = HashMap::new();
        for (i, (at, s)) in t.iter().enumerate() { let Some(s) = s else { continue }; let end = t.get(i + 1).map(|x| x.0).unwrap_or(now); *mine.entry(s).or_default() += (end - at).num_seconds().max(0); }
        for (s, n) in &mine { let e = sums.entry(s.to_string()).or_default(); e.0 += n; e.1.insert(r.id); }
        items.push(json!({"id": r.id, "name": r.name, "key": r.key(&f.b), "hours": mine.iter().map(|(s, n)| (s.to_string(), num((Decimal::from(*n) / HOUR).round_dp(2)))).collect::<Map<_, _>>()}));
    }
    let rows: Vec<Value> = columns::options(&f.col.settings).iter().map(|o| { let (n, ids) = o["id"].as_str().and_then(|i| sums.get(i)).map(|x| (x.0, x.1.len())).unwrap_or_default(); json!({"status": o["id"], "label": o["label"], "color": o["color"], "items": ids, "avg_hours": if ids == 0 { json!(0) } else { num((Decimal::from(n) / HOUR / Decimal::from(ids)).round_dp(2)) }, "total_hours": num((Decimal::from(n) / HOUR).round_dp(2))}) }).collect();
    Ok(Json(json!({"column": f.col.key, "rows": rows, "items": items})))
}
pub async fn flow_h(ctx: Ctx, Path(id): Path<Uuid>, Query(q): Query<FlowQ>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let f = flow(&mut tx, id, &q).await?;
    let to = q.to.unwrap_or(f.clock.today()).min(f.clock.today()); let from = q.from.unwrap_or(to - Days::new(29)); if from > to || (to - from).num_days() > 366 { return field("from", "Choose a range of up to a year, ending no later than today"); }
    let mut series: Vec<Value> = columns::options(&f.col.settings).iter().map(|o| json!({"key": o["id"], "label": o["label"], "color": o["color"]})).collect(); series.push(json!({"key": "none", "label": "No status", "color": "#c1c4cc"}));
    let mut rows = vec![]; let mut d = from;
    while d <= to {
        let when = day_end(d, &f.clock.tz); let mut n: Map<String, Value> = Map::new(); n.insert("date".into(), json!(d)); for s in &series { if let Some(k) = s["key"].as_str() { n.insert(k.into(), 0.into()); } }
        for r in f.rows.iter().filter(|r| f.trail.exists(r.id, when)) { let k = f.trail.at(r.id, when).unwrap_or("none"); let k = if k != "date" && n.contains_key(k) { k } else { "none" }; n[k] = (n[k].as_i64().unwrap_or(0) + 1).into(); }
        rows.push(Value::Object(n)); d = d + Days::new(1);
    }
    Ok(Json(json!({"column": f.col.key, "series": series, "rows": rows})))
}
/// Days from first leaving the starting status to being done.
pub async fn cycle_h(ctx: Ctx, Path(id): Path<Uuid>, Query(q): Query<FlowQ>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let f = flow(&mut tx, id, &q).await?; let day = Decimal::from(86_400);
    let mut out: Vec<(DateTime<Utc>, Decimal, Decimal, Value)> = vec![];
    for r in &f.rows {
        let t = &f.trail.0[&r.id]; let done = |s: &Option<String>| s.as_deref().is_some_and(|s| columns::is_done(&f.col.settings, s));
        if !t.last().is_some_and(|x| done(&x.1)) { continue; }
        // Reopened work counts until it was finished for good.
        let Some(end) = t.iter().enumerate().rev().take_while(|(_, x)| done(&x.1)).last().map(|(i, _)| i).filter(|i| *i > 0) else { continue };
        let (fin, begin) = (t[end].0, t.get(1).filter(|_| end > 1).map(|x| x.0).unwrap_or(t[0].0));
        let d = f.clock.tz.parse::<chrono_tz::Tz>().map(|z| fin.with_timezone(&z).date_naive()).unwrap_or(fin.date_naive()); if q.from.is_some_and(|x| d < x) || q.to.is_some_and(|x| d > x) { continue; }
        let days = |a: DateTime<Utc>| (Decimal::from((fin - a).num_seconds().max(0)) / day).round_dp(2);
        out.push((fin, days(begin), days(r.created_at), json!({"item_id": r.id, "name": r.name, "key": r.key(&f.b), "completed_at": fin, "days": num(days(begin)), "lead_days": num(days(r.created_at))})));
    }
    out.sort_by_key(|x| x.0);
    let mut c: Vec<Decimal> = out.iter().map(|x| x.1).collect(); c.sort(); let vals: Vec<Val> = c.iter().map(|d| Val::Num(*d)).collect(); let leads: Vec<Val> = out.iter().map(|x| Val::Num(x.2)).collect();
    let agg = |k: &str, v: &[Val]| aggregate(k, v).unwrap_or(Val::Null).json();
    let p85 = if c.is_empty() { Value::Null } else { num(c[(c.len() * 85).div_ceil(100).saturating_sub(1)]) };
    Ok(Json(json!({"rows": out.into_iter().map(|x| x.3).collect::<Vec<_>>(), "median": if c.is_empty() { Value::Null } else { agg("median", &vals) }, "average": agg("avg", &vals), "p85": p85, "median_lead": if leads.is_empty() { Value::Null } else { agg("median", &leads) }})))
}
