//! Rows a timesheet offers before there are hours on them: tasks somebody is on, what they are booked on that week, and projects they
//! are a member of; without any of that, what they worked on lately. Both the person and whoever looks have to be allowed to see a row; a person's rights are asked for as that person.
use super::{rules, time, util::*};
use crate::{boards::search::{self, Task}, crud, ctx::{App, Ctx, Tx}, error::{Result, field, not_found}, platform};
use axum::{Json, Router, extract::Query, routing::get};
use chrono::{Days, NaiveDate, Utc};
use keystead_core::{caps::{Access, Module}, timesheet::Need};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/time/defaults", get(defaults_h)) }

/// Rows without hours shown at first. "Show all" asks for the rest.
const MOST: usize = 40;
/// How far back a sheet looks for work when nobody was given any.
const LATELY: u64 = 28;

#[derive(sqlx::FromRow)] struct Project { id: Uuid, name: String, board_id: Option<Uuid>, status: String, budget_hours: Option<f64>, company_id: Option<Uuid>, company: Option<String>, member: bool }
#[derive(Clone, Copy)] struct Booked { minutes: i64, tentative: bool }
#[derive(Clone, Copy, Default)] struct Logged { all: i64, own: i64 }

/// The tasks and projects this person has something to do with, as far as the reader may see them.
async fn seen(tx: &mut Tx, user: Uuid, items: &[Uuid], projects: &[Uuid]) -> Result<(Vec<Task>, Vec<Project>)> {
    let tasks = if tx.who.can(Module::Work, Access::Read) { search::tasks_of(tx, user, items).await? } else { vec![] };
    if !tx.who.can(Module::Projects, Access::Read) { return Ok((tasks, vec![])); }
    let boards: Vec<Uuid> = tasks.iter().map(|t| t.board_id).collect::<HashSet<_>>().into_iter().collect();
    let found = sqlx::query_as("select p.id, p.name, p.board_id, p.status, p.budget_hours::float8 as budget_hours, c.id as company_id, c.name as company, exists (select 1 from project_members m where m.project_id = p.id and m.user_id = $1 and m.deleted_at is null) as member
        from projects p left join companies c on c.id = p.company_id and c.deleted_at is null and $4 where p.deleted_at is null and (p.id = any($2) or p.board_id = any($3) or p.id in (select project_id from project_members where user_id = $1 and deleted_at is null)) order by p.created_at, p.id")
        .bind(user).bind(projects).bind(&boards).bind(tx.who.can(Module::Crm, Access::Read)).fetch_all(&mut *tx.c).await?;
    Ok((tasks, found))
}
async fn logged(tx: &mut Tx, user: Uuid, by: &'static str, ids: &[Uuid]) -> Result<HashMap<Uuid, Logged>> {
    let rows: Vec<(Uuid, i64, i64)> = sqlx::query_as(&format!("select {by}, sum(minutes)::bigint, coalesce(sum(minutes) filter (where user_id = $1), 0)::bigint from time_entries where {by} = any($2) and deleted_at is null and status <> 'planned' group by 1")).bind(user).bind(ids).fetch_all(&mut *tx.c).await?;
    Ok(rows.into_iter().map(|r| (r.0, Logged { all: r.1, own: r.2 })).collect())
}
/// The type of work somebody last put on each of these.
async fn last_types(tx: &mut Tx, user: Uuid, by: &'static str, ids: &[Uuid]) -> Result<HashMap<Uuid, Value>> {
    let rows: Vec<(Uuid, Uuid, String)> = sqlx::query_as(&format!("select distinct on (t.{by}) t.{by}, w.id, w.name from time_entries t join work_types w on w.id = t.work_type_id and w.deleted_at is null where t.user_id = $1 and t.{by} = any($2) and t.deleted_at is null order by t.{by}, t.date desc, t.created_at desc, t.id")).bind(user).bind(ids).fetch_all(&mut *tx.c).await?;
    Ok(rows.into_iter().map(|r| (r.0, json!({"id": r.1, "name": r.2}))).collect())
}
fn name(id: Uuid, name: &str) -> Value { json!({"id": id, "name": name}) }

/// Says about each row with hours what is known of its task or project, and adds the rows that have none. Returns what was left out.
pub async fn add(tx: &mut Tx, user: Uuid, (start, end): (NaiveDate, NaiveDate), set: &rules::Set, all: bool, rows: &mut Vec<Value>) -> Result<Value> {
    let mine = tx.who.user == Some(user); let today = Utc::now().with_timezone(&rules::zone(tx, user).await?).date_naive();
    let of = |r: &Value, k: &str| id(&r[k]["id"]); let (mut items, mut projects): (Vec<Uuid>, Vec<Uuid>) = (rows.iter().filter_map(|r| of(r, "item")).collect(), rows.iter().filter_map(|r| of(r, "project")).collect());
    // Bookings count on days the person works, and never for more than the day has.
    let booked: Vec<(Option<Uuid>, Option<Uuid>, i64, bool)> = if tx.who.can(Module::Resourcing, Access::Read) { sqlx::query_as("select b.item_id, b.project_id, round(sum(least(b.hours, d.capacity)) * 60)::bigint, bool_and(b.tentative) from booking_days($2, $3) b join people_days($2, $3) d on d.user_id = b.user_id and d.day = b.day and d.capacity > 0
        where b.user_id = $1 and (b.item_id is not null or b.project_id is not null) group by 1, 2").bind(user).bind(start).bind(end).fetch_all(&mut *tx.c).await? } else { vec![] };
    let lately: Vec<(Option<Uuid>, Option<Uuid>)> = sqlx::query_as("select item_id, project_id from time_entries where user_id = $1 and date >= $2 and date < $3 and deleted_at is null and status <> 'planned' and (item_id is not null or project_id is not null) group by 1, 2 order by max(date) desc, 1, 2 limit 20")
        .bind(user).bind(start - Days::new(LATELY)).bind(start).fetch_all(&mut *tx.c).await?;
    items.extend(lately.iter().filter_map(|l| l.0)); projects.extend(lately.iter().filter_map(|l| l.1));
    let (mut on_item, mut on_project): (HashMap<Uuid, Booked>, HashMap<Uuid, Booked>) = Default::default();
    for (item, project, minutes, tentative) in booked {
        if let Some(p) = project { projects.push(p); } let (map, key) = match (item, project) { (Some(i), _) => { items.push(i); (&mut on_item, i) } (None, Some(p)) => (&mut on_project, p), _ => continue };
        map.entry(key).and_modify(|b| { b.minutes += minutes; b.tentative &= tentative; }).or_insert(Booked { minutes, tentative });
    }
    // First as the person, then as whoever reads: a row needs both.
    let theirs = if mine { None } else { match platform::member(tx, user).await? {
        None => Some((HashSet::new(), HashSet::new())),
        Some(w) => { let me = platform::become_who(tx, w).await?; let found = seen(tx, user, &items, &projects).await; platform::become_who(tx, me).await?; let (t, p) = found?; Some((t.into_iter().map(|t| (t.id, t.assigned)).collect::<HashSet<_>>(), p.into_iter().map(|p| p.id).collect::<HashSet<_>>())) }
    } };
    let (tasks, found) = seen(tx, user, &items, &projects).await?;
    let tasks: HashMap<Uuid, Task> = tasks.into_iter().filter(|t| theirs.as_ref().is_none_or(|(i, _)| i.contains(&(t.id, true)) || !t.assigned && i.contains(&(t.id, false)))).map(|t| (t.id, t)).collect();
    let mut of_board: HashMap<Uuid, Uuid> = HashMap::new(); for p in &found { if let Some(b) = p.board_id { of_board.entry(b).or_insert(p.id); } }
    let found: HashMap<Uuid, Project> = found.into_iter().filter(|p| theirs.as_ref().is_none_or(|(_, x)| x.contains(&p.id))).map(|p| (p.id, p)).collect();

    let have: HashSet<Uuid> = rows.iter().filter_map(|r| of(r, "item")).collect(); let bare: HashSet<Uuid> = rows.iter().filter(|r| r["item"].is_null()).filter_map(|r| of(r, "project")).collect();
    let going = |p: &Project| matches!(p.status.as_str(), "planned" | "active");
    // Asked of everything, also of what has hours by now, so that the other rows stay once the first is filled in.
    let given = tasks.values().any(|t| !t.done && (t.assigned || on_item.contains_key(&t.id))) || found.values().any(|p| on_project.contains_key(&p.id) || p.member && going(p));
    let recent: HashSet<Uuid> = if given { HashSet::new() } else { lately.iter().filter_map(|l| l.0.or(l.1)).collect() };
    let mut new: Vec<(Uuid, Option<Uuid>)> = tasks.values().filter(|t| !have.contains(&t.id) && !t.done && (t.assigned || on_item.contains_key(&t.id) || recent.contains(&t.id))).map(|t| (t.id, of_board.get(&t.board_id).copied().filter(|p| found.contains_key(p)))).collect();
    let no_task = |p: &Uuid| !set.of(Some(*p)).require.contains(&Need::Item);
    let loose: Vec<Uuid> = found.values().filter(|p| !bare.contains(&p.id) && no_task(&p.id) && (on_project.contains_key(&p.id) || (p.member || recent.contains(&p.id)) && going(p))).map(|p| p.id).collect();
    // What somebody is booked on comes first, then what is due first.
    new.sort_by_key(|(i, _)| { let t = &tasks[i]; (!on_item.contains_key(i), t.due.is_none(), t.due, t.name.to_lowercase(), t.id) });
    let (ids, pids): (Vec<Uuid>, Vec<Uuid>) = (tasks.keys().copied().collect(), found.keys().copied().collect());
    let (by_item, by_project) = (logged(tx, user, "item_id", &ids).await?, logged(tx, user, "project_id", &pids).await?); let (type_item, type_project) = (last_types(tx, user, "item_id", &ids).await?, last_types(tx, user, "project_id", &pids).await?);

    let about = |item: Option<Uuid>, project: Option<Uuid>, r: &mut Value| {
        let (t, p) = (item.and_then(|i| tasks.get(&i)), project.and_then(|p| found.get(&p))); let plan = match (item, project) { (Some(i), _) => on_item.get(&i), (None, Some(p)) => on_project.get(&p), _ => None };
        let sum = match (t, p) { (Some(t), _) => Some(by_item.get(&t.id).copied().unwrap_or_default()), (None, Some(p)) if item.is_none() => Some(by_project.get(&p.id).copied().unwrap_or_default()), _ => None };
        let planned = match (t, p) { (Some(t), _) => t.hours, (None, Some(p)) if item.is_none() => p.budget_hours.filter(|h| *h > 0.0), _ => None }.map(|h| (h * 60.0).round() as i64);
        let why: Vec<&str> = [(t.is_some_and(|t| t.assigned), "assigned"), (plan.is_some(), "booked"), (item.is_none() && p.is_some_and(|p| p.member), "member"), (item.or(project).is_some_and(|i| recent.contains(&i)), "recent")].into_iter().filter(|w| w.0).map(|w| w.1).collect();
        let done = t.is_some_and(|t| t.done); let due = t.and_then(|t| t.due);
        for (k, v) in [("client", p.and_then(|p| Some(name(p.company_id?, p.company.as_deref()?))).unwrap_or_default()), ("why", json!(why)), ("due", json!(due)), ("overdue", json!(!done && due.is_some_and(|d| d < today))), ("done", json!(done)), ("can_finish", json!(t.is_some_and(|t| t.can_finish))),
            ("planned_minutes", json!(planned)), ("logged_minutes", json!(sum.map(|s| s.all))), ("my_minutes", json!(sum.map(|s| s.own))), ("left_minutes", json!(planned.zip(sum).map(|(p, s)| p - s.all))), ("booked_minutes", json!(plan.map(|b| b.minutes))), ("tentative", json!(plan.is_some_and(|b| b.tentative))),
            ("url", json!(t.map(|t| format!("/boards/{}?item={}", t.board_id, t.id)).or_else(|| p.map(|p| format!("/projects/{}", p.id))))) ] { r[k] = v; }
    };
    for r in rows.iter_mut() { let (i, p) = (of(r, "item"), of(r, "project")); about(i, p, r); }
    let row = |item: Option<Uuid>, project: Option<Uuid>| {
        let ty = item.and_then(|i| type_item.get(&i)).or_else(|| project.and_then(|p| type_project.get(&p))).cloned().unwrap_or_default();
        let mut r = json!({"item": item.map(|i| name(i, &tasks[&i].name)), "project": project.map(|p| name(p, &found[&p].name)), "work_type": ty, "days": {}}); about(item, project, &mut r); r
    };
    let mut bare: Vec<Value> = loose.iter().map(|p| row(None, Some(*p))).collect(); bare.sort_by_key(|r| (r["booked_minutes"].is_null(), r["project"]["name"].as_str().unwrap_or_default().to_lowercase()));
    let (soon, later): (Vec<Value>, Vec<Value>) = bare.into_iter().partition(|r| !r["booked_minutes"].is_null());
    let (now, rest): (Vec<Value>, Vec<Value>) = new.iter().map(|(i, p)| row(Some(*i), *p)).partition(|r| !r["booked_minutes"].is_null());
    let mut offers: Vec<Value> = now.into_iter().chain(soon).chain(rest).chain(later).collect();

    let choices = |k: &str| { let mut l: Vec<Value> = vec![]; for r in rows.iter().chain(&offers) { if !r[k].is_null() && !l.iter().any(|x| x["id"] == r[k]["id"]) { l.push(r[k].clone()); } } l.sort_by_key(|x| x["name"].as_str().unwrap_or_default().to_lowercase()); l };
    let (projects, clients, total) = (choices("project"), choices("client"), offers.len());
    // Hiding is for one's own screen; whoever looks at somebody else's week sees all of it.
    let hidden: HashSet<String> = if mine { sqlx::query_scalar::<_, Option<Value>>("select settings #> '{timesheet,hidden}' from users where id = $1").bind(user).fetch_one(&mut *tx.c).await?.and_then(|v| v.as_array().map(|l| l.iter().filter_map(|x| x.as_str().map(String::from)).collect())).unwrap_or_default() } else { Default::default() };
    for r in &mut offers { let k = if r["item"].is_null() { &r["project"] } else { &r["item"] }; let h = k["id"].as_str().is_some_and(|i| hidden.contains(i)); r["hidden"] = json!(h); }
    let out = offers.iter().filter(|r| r["hidden"] == true).count(); let mut more = 0;
    if !all { offers.retain(|r| r["hidden"] != true); more = offers.len().saturating_sub(MOST); offers.truncate(MOST); }
    rows.extend(offers);
    Ok(json!({"total": total, "more": more, "hidden": out, "projects": projects, "clients": clients}))
}

#[derive(Deserialize)] struct Q { user_id: Option<Uuid>, item_id: Option<Uuid>, project_id: Option<Uuid>, /** An id, or `none`. The type last used when left out. */ work_type_id: Option<String> }
/// What an entry on this would become when nothing more is said, why, and which rules it has to meet.
async fn defaults_h(ctx: Ctx, Query(q): Query<Q>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let tx = &mut tx; tx.who.need(Module::Time, Access::Read)?; let user = time::whose(tx, q.user_id)?;
    if let Some(i) = q.item_id && !crud::check_ref(tx, "items", i).await? { return Err(not_found("item")); }
    let project = match (q.project_id, q.item_id) { (Some(p), _) => Some(p), (None, Some(i)) => time::project_of(tx, i).await?, _ => None };
    let shown: Option<Value> = match project { Some(p) => Some(sqlx::query_scalar("select jsonb_build_object('id', id, 'name', name, 'billing', billing) from projects where id = $1 and deleted_at is null").bind(p).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("project"))?), None => None };
    let ty = match q.work_type_id.as_deref() {
        Some("none") => None,
        Some(w) => { let Ok(w) = w.parse::<Uuid>() else { return field("work_type_id", "Give the id of a type of work, or none") }; let n: Option<String> = sqlx::query_scalar("select name from work_types where id = $1 and deleted_at is null").bind(w).fetch_optional(&mut *tx.c).await?; let Some(n) = n else { return Err(not_found("type of work")) }; Some(name(w, &n)) }
        None => { let mut t = match q.item_id { Some(i) => last_types(tx, user, "item_id", &[i]).await?.remove(&i), None => None }; if t.is_none() && let Some(p) = project { t = last_types(tx, user, "project_id", &[p]).await?.remove(&p); } t }
    };
    let (billable, why) = time::billable(tx, project, ty.as_ref().and_then(|t| id(&t["id"]))).await?; let policy = rules::load(tx, user).await?.of(project);
    let finish = match q.item_id { Some(i) => search::tasks_of(tx, user, &[i]).await?.iter().any(|t| t.id == i && t.can_finish), None => false };
    Ok(Json(json!({"project": shown, "work_type": ty, "billable": billable, "billable_why": why, "policy": policy, "can_finish": finish})))
}
