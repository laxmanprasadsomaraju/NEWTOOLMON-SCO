//! Looking across boards: search, my work and the trash.
use super::{compute::{self, Item}, files, model::*, query::like};
use crate::{ctx::{Ctx, Tx}, error::{Error, Result}};
use axum::{Json, extract::Query};
use chrono::{DateTime, Datelike, Days, NaiveDate, Utc};
use keystead_core::{caps::{Access, Module}, columns::ColumnType as T, registry, value::parse_date};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use uuid::Uuid;

/// Every open board the caller can see, with columns.
pub(super) async fn open_boards(tx: &mut Tx) -> Result<HashMap<Uuid, Board>> { let ids: Vec<Uuid> = sqlx::query_scalar(&format!("select b.id from boards b where b.deleted_at is null and b.archived_at is null and {}", sees(tx, "b.id"))).fetch_all(&mut *tx.c).await?; Board::load_many(tx, &ids).await }

/// For each board the caller can open: which column says its status, its people and its date, and which statuses mean done.
pub async fn roles(tx: &mut Tx) -> Result<Value> {
    Ok(open_boards(tx).await?.values().map(|b| {
        let st = b.status(false, None); let options: Vec<&Value> = st.and_then(|c| c.settings["options"].as_array()).into_iter().flatten().collect(); let date = b.dates(false).and_then(|(s, e)| if !s.visible { None } else { Some(e.filter(|e| e.visible).unwrap_or(s)) });
        json!({"board": b.id, "status": st.map(|c| &c.key), "options": options.iter().filter_map(|o| Some((o["id"].as_str()?.to_string(), o["label"].clone()))).collect::<Map<_, _>>(),
            "done": options.iter().filter_map(|o| o["id"].as_str()).filter(|o| st.is_some_and(|c| keystead_core::columns::is_done(&c.settings, o))).collect::<Vec<_>>(),
            "people": b.seen(false).find(|c| c.ty == T::People).map(|c| &c.key), "date": date.map(|c| &c.key), "part": if date.is_some_and(|c| c.ty == T::Timeline) { "end" } else { "date" }})
    }).collect())
}

#[derive(Deserialize)] pub struct SearchQ { #[serde(default)] q: String, types: Option<String>, limit: Option<usize> }
/// Record types that search covers: table, columns to look in, subtitle SQL, and the page that shows one.
const RECORDS: &[(&str, &[&str], &str, &str)] = &[
    ("projects", &["name", "number"], "(select c.name from companies c where c.id = t.company_id)", "/projects/{id}"),
    ("companies", &["name", "email", "website"], "t.industry", "/companies/{id}"),
    ("contacts", &["concat_ws(' ', t.first_name, t.last_name)", "email", "phone"], "coalesce((select c.name from companies c where c.id = t.company_id), t.email)", "/contacts?contact={id}"),
    ("deals", &["name"], "(select c.name from companies c where c.id = t.company_id)", "/deals?deal={id}"),
    ("documents", &["number", "title", "reference"], "concat_ws(' · ', initcap(replace(t.kind, '_', ' ')), (select c.name from companies c where c.id = t.company_id))", "/documents/{id}"),
    ("agreements", &["title", "number"], "concat_ws(' · ', initcap(t.kind), (select c.name from companies c where c.id = t.company_id))", "/agreements/{id}"),
    ("rooms", &["name"], "(select c.name from companies c where c.id = t.company_id)", "/rooms/{id}"),
    ("docs", &["title", "content_text"], "null::text", "/docs/{id}"),
];
pub async fn search_h(ctx: Ctx, Query(q): Query<SearchQ>) -> Result<Json<Value>> {
    let w = q.q.trim(); if w.chars().count() < 2 { return Ok(Json(json!({"results": []}))); }
    let w: String = w.chars().take(200).collect(); let pat = like(&w); let starts = pat.trim_start_matches('%').to_string();
    let types: Option<Vec<&str>> = q.types.as_deref().filter(|t| !t.is_empty()).map(|t| t.split(',').map(str::trim).collect()); let wants = |k: &str, s: &str| types.as_ref().is_none_or(|t| t.contains(&k) || t.contains(&s));
    let each = q.limit.unwrap_or(8).clamp(1, 50); let mut tx = ctx.tx().await?; let mut out: Vec<(u8, Value)> = vec![];
    // Best first: the title starts with the words, then contains them, then a match elsewhere.
    let low = w.to_lowercase(); let rank = |t: &str| { let t = t.to_lowercase(); if t.starts_with(&low) { 0 } else if t.contains(&low) { 1 } else { 2 } };
    if tx.who.can(Module::Work, Access::Read) {
        let boards = open_boards(&mut tx).await?; let bids: Vec<Uuid> = boards.keys().copied().collect();
        if wants("items", "item") {
            let cols: Vec<Uuid> = boards.values().flat_map(|b| b.cols.iter()).filter(|c| c.visible && matches!(c.ty, T::Text | T::LongText | T::Email | T::Phone | T::Link | T::Location)).map(|c| c.id).collect();
            let rows: Vec<(Uuid, Uuid, String, i64)> = sqlx::query_as("select t.id, t.board_id, t.name, t.seq from items t join boards b on b.id = t.board_id where t.board_id = any($1) and t.deleted_at is null and t.archived_at is null
                and (t.name ilike $2 or lower(b.key_prefix || '-' || t.seq) = lower($4) or exists(select 1 from columns c where c.board_id = t.board_id and c.id = any($3) and (c.scope = 'subitem') = (t.parent_id is not null) and t.cells->>c.key ilike $2))
                order by lower(b.key_prefix || '-' || t.seq) = lower($4) desc, t.name ilike $5 desc, t.name ilike $2 desc, t.updated_at desc limit $6").bind(&bids).bind(&pat).bind(&cols).bind(&w).bind(&starts).bind(each as i64).fetch_all(&mut *tx.c).await?;
            for (id, bid, name, seq) in rows { let b = &boards[&bid]; let key = format!("{}-{seq}", b.prefix); let r = if key.eq_ignore_ascii_case(&w) { 0 } else { rank(&name) }; out.push((r, json!({"type": "item", "id": id, "title": name, "subtitle": format!("{key} · {}", b.name), "url": format!("/boards/{bid}?item={id}")}))); }
        }
        if wants("boards", "board") { let mut l: Vec<&Board> = boards.values().filter(|b| b.name.to_lowercase().contains(&low)).collect(); l.sort_by(|a, b| (rank(&a.name), &a.name).cmp(&(rank(&b.name), &b.name))); out.extend(l.into_iter().take(each).map(|b| (rank(&b.name), json!({"type": "board", "id": b.id, "title": b.name, "subtitle": null, "url": format!("/boards/{}", b.id)})))); }
    }
    for (key, cols, subtitle, url) in RECORDS {
        let Some(r) = registry::get(key).filter(|r| tx.who.can_on(r, Access::Read) && wants(key, r.singular)) else { continue };
        let cond = cols.iter().map(|c| if c.contains('(') { format!("{c} ilike $1") } else { format!("t.{c} ilike $1") }).collect::<Vec<_>>().join(" or ");
        let kind = if *key == "docs" { "t.kind" } else { "''::text" };
        let rows: Vec<(Uuid, Option<String>, String)> = sqlx::query_as(&format!("select t.id, {subtitle}, {kind} from {key} t where t.deleted_at is null and ({cond}) order by coalesce(t.{}::text, '') ilike $1 desc, t.updated_at desc limit 100", r.title)).bind(&pat).fetch_all(&mut *tx.c).await?;
        let names = compute::titles(&mut tx, key, &rows.iter().map(|r| r.0).collect::<Vec<_>>()).await?;
        out.extend(rows.into_iter().filter_map(|(id, s, k)| { let t = names.get(&id)?; let u = if k == "canvas" { "/canvas/{id}" } else { url }; Some((rank(t), json!({"type": r.singular, "id": id, "title": t, "subtitle": s.filter(|s| !s.is_empty()), "url": u.replace("{id}", &id.to_string())}))) }).take(each));
    }
    if wants("files", "file") {
        type F = (Uuid, String, Option<String>, Option<Uuid>, Option<String>, Option<Uuid>);
        let rows: Vec<F> = sqlx::query_as("select id, name, object_type, object_id, column_key, created_by from files f where deleted_at is null and name ilike $1 and not exists (select 1 from files n where n.replaces_id = f.id and n.deleted_at is null) order by created_at desc limit 60").bind(&pat).fetch_all(&mut *tx.c).await?; let mut n = 0;
        for (id, name, ty, oid, col, by) in rows {
            if n >= each { break; }
            let place = match (&ty, oid) { (Some(t), Some(o)) => match files::access(&mut tx, t, o, col.as_deref(), false).await { Ok(p) => Some(p), Err(Error::Db(e)) => return Err(e.into()), Err(_) => continue }, _ if by.is_some() && by == tx.who.user => None, _ => continue };
            let url = match (ty.as_deref(), oid, place.as_ref().and_then(|p| p.0)) { (Some("item"), Some(o), Some(b)) => format!("/boards/{b}?item={o}"), _ => format!("/api/v1/files/{id}/content") };
            n += 1; out.push((rank(&name), json!({"type": "file", "id": id, "title": name, "subtitle": place.map(|p| p.1), "url": url})));
        }
    }
    out.sort_by_key(|x| x.0); Ok(Json(json!({"results": out.into_iter().map(|x| x.1).collect::<Vec<_>>()})))
}

/// The date an item is due, unless its column is hidden from the caller.
fn due(b: &Board, r: &Row, sub: bool) -> Option<NaiveDate> { b.dates(sub).and_then(|(s, e)| { let v = r.cell(&e.unwrap_or(s).key); if !s.visible { return None; } (if s.ty == T::Timeline { &v["end"] } else { &v["date"] }).as_str().and_then(parse_date).or_else(|| r.cell(&s.key)["date"].as_str().and_then(parse_date)) }) }
/// Moves the date an item is due. A clock time in the cell stays, and a start after the new date comes along.
pub async fn set_due(tx: &mut Tx, id: Uuid, to: NaiveDate) -> Result<Value> {
    let b = super::items::board_for(tx, id).await?; let row = Row::find(tx, id, false).await?; let sub = row.parent_id.is_some();
    let Some((s, e)) = b.dates(sub).filter(|(s, e)| s.visible && e.is_none_or(|e| e.visible)) else { return crate::error::field("date", format!("{} has no date column to change", b.name)) };
    let day = |v: &Value| v.as_str().and_then(parse_date); let moved = |c: &Value| { let mut v = c.as_object().cloned().unwrap_or_default(); v.insert("date".into(), json!(to)); Value::Object(v) }; let mut cells = Map::new(); let at = row.cell(&s.key);
    if s.ty == T::Timeline { let mut v = at.as_object().cloned().unwrap_or_default(); v.insert("start".into(), json!(day(&at["start"]).filter(|d| *d <= to).unwrap_or(to))); v.insert("end".into(), json!(to)); cells.insert(s.key.clone(), Value::Object(v)); }
    else if let Some(e) = e { cells.insert(e.key.clone(), moved(row.cell(&e.key))); if day(&at["date"]).is_some_and(|d| d > to) { cells.insert(s.key.clone(), moved(at)); } }
    else { cells.insert(s.key.clone(), moved(at)); }
    super::items::update(tx, id, json!({"cells": cells})).await
}
/// Unfinished items among `ids` or on `on_boards`, with their dates: {type, id, title, due, url}.
pub async fn open_items(tx: &mut Tx, ids: &[Uuid], on_boards: &[Uuid]) -> Result<Vec<Value>> {
    let boards = open_boards(tx).await?; let bids: Vec<Uuid> = boards.keys().copied().collect();
    let rows: Vec<Row> = sqlx::query_as(&format!("select {ROW} from items t left join groups g on g.id = t.group_id where (t.id = any($1) or t.board_id = any($2)) and t.board_id = any($3) and t.deleted_at is null and t.archived_at is null limit 1000")).bind(ids).bind(on_boards).bind(&bids).fetch_all(&mut *tx.c).await?;
    Ok(rows.iter().filter_map(|r| { let b = &boards[&r.board_id]; if b.is_done(r) { return None; } let d = due(b, r, r.parent_id.is_some()); (d.is_some() || ids.contains(&r.id)).then(|| json!({"type": "item", "id": r.id, "title": r.name, "due": d, "url": format!("/boards/{}?item={}", r.board_id, r.id)})) }).collect())
}

/// Every unfinished item with this person on it, with the cells that name them, on boards the reader may open.
pub async fn open_with(tx: &mut Tx, user: Uuid) -> Result<Vec<(Uuid, Vec<(String, Value)>)>> {
    let boards = open_boards(tx).await?; let mut keys: Vec<&str> = boards.values().flat_map(|b| b.cols.iter()).filter(|c| c.ty == T::People).map(|c| c.key.as_str()).collect(); keys.sort(); keys.dedup();
    let probes: Vec<Value> = keys.iter().map(|k| json!({*k: [{"id": user}]})).collect(); let bids: Vec<Uuid> = boards.keys().copied().collect();
    let rows: Vec<Row> = sqlx::query_as(&format!("select {ROW} from items t left join groups g on g.id = t.group_id where t.cells @> any($1) and t.board_id = any($2) and t.deleted_at is null and t.archived_at is null order by t.created_at")).bind(&probes).bind(&bids).fetch_all(&mut *tx.c).await?;
    Ok(rows.into_iter().filter(|r| !boards[&r.board_id].is_done(r)).map(|r| { let sub = r.parent_id.is_some(); let cells = boards[&r.board_id].cols.iter().filter(|c| c.ty == T::People && c.sub == sub && ids(r.cell(&c.key)).contains(&user)).map(|c| (c.key.clone(), r.cell(&c.key).clone())).collect::<Vec<_>>(); (r.id, cells) }).filter(|x| !x.1.is_empty()).collect())
}
/// An unfinished task of somebody, with what a cover needs to know: when it runs, what is left of the estimate, who else is on it.
pub struct Held { pub id: Uuid, pub name: String, pub board_id: Uuid, pub board: String, pub level: Level, pub start: Option<NaiveDate>, pub due: Option<NaiveDate>, pub hours: Option<f64>, pub others: Vec<Uuid>, /** The caller may change it. */ pub mine: bool, pub movable: bool }
pub async fn held_by(tx: &mut Tx, user: Uuid) -> Result<Vec<Held>> {
    let boards = open_boards(tx).await?; let mut keys: Vec<&str> = boards.values().flat_map(|b| b.cols.iter()).filter(|c| c.visible && c.ty == T::People).map(|c| c.key.as_str()).collect(); keys.sort(); keys.dedup();
    let probes: Vec<Value> = keys.iter().map(|k| json!({*k: [{"id": user}]})).collect(); let bids: Vec<Uuid> = boards.keys().copied().collect();
    let rows: Vec<Row> = sqlx::query_as(&format!("select {ROW} from items t left join groups g on g.id = t.group_id where t.cells @> any($1) and t.board_id = any($2) and t.deleted_at is null and t.archived_at is null order by t.created_at, t.id")).bind(&probes).bind(&bids).fetch_all(&mut *tx.c).await?;
    let rows: Vec<Row> = rows.into_iter().filter(|r| { let b = &boards[&r.board_id]; !b.is_done(r) && b.seen(r.parent_id.is_some()).any(|c| c.ty == T::People && ids(r.cell(&c.key)).contains(&user)) }).collect();
    let all: Vec<Uuid> = rows.iter().map(|r| r.id).collect(); let logged: HashMap<Uuid, f64> = sqlx::query_as::<_, (Uuid, f64)>("select item_id, sum(minutes)::float8 / 60 from time_entries where item_id = any($1) and status <> 'planned' and deleted_at is null group by 1").bind(&all).fetch_all(&mut *tx.c).await?.into_iter().collect();
    let mut out = vec![];
    for r in rows {
        let b = &boards[&r.board_id]; let sub = r.parent_id.is_some(); let mine = b.need_item(tx, &r).await.is_ok(); let end = due(b, &r, sub);
        let start = b.dates(sub).filter(|(s, _)| s.visible).and_then(|(s, _)| { let v = r.cell(&s.key); (if s.ty == T::Timeline { &v["start"] } else { &v["date"] }).as_str().and_then(parse_date) });
        let hours = b.seen(sub).find(|c| c.ty == T::Number && matches!(c.settings["unit"].as_str().map(str::to_lowercase).as_deref(), Some("h" | "hour" | "hours"))).and_then(|c| r.cell(&c.key).as_f64()).filter(|h| *h > 0.0).map(|h| (h - logged.get(&r.id).copied().unwrap_or(0.0)).max(0.0));
        let mut others: Vec<Uuid> = b.seen(sub).filter(|c| c.ty == T::People).flat_map(|c| ids(r.cell(&c.key))).filter(|i| *i != user).collect(); others.sort(); others.dedup();
        out.push(Held { id: r.id, board_id: b.id, board: b.name.clone(), level: b.level, start: start.or(end), due: end, hours, others, mine, movable: mine && b.dates(sub).is_some_and(|(s, _)| s.visible), name: r.name });
    }
    Ok(out)
}
/// Whether a task is finished; `None` when it is gone.
pub async fn finished(tx: &mut Tx, id: Uuid) -> Result<Option<bool>> {
    let Some(r): Option<Row> = sqlx::query_as(&format!("select {ROW} from items t where t.id = $1 and t.deleted_at is null and t.archived_at is null for update")).bind(id).fetch_optional(&mut *tx.c).await? else { return Ok(None) };
    let b = Board::load(tx, r.board_id).await?; Ok(Some(b.is_done(&r)))
}
/// The columns of a task that name people, with what is in them.
pub async fn people_cells(tx: &mut Tx, id: Uuid) -> Result<Map<String, Value>> {
    let r = Row::find(tx, id, false).await?; let b = Board::load(tx, r.board_id).await?; let sub = r.parent_id.is_some();
    Ok(b.scope(sub).filter(|c| c.ty == T::People).map(|c| (c.key.clone(), r.cell(&c.key).clone())).collect())
}
/// A task as a list of work needs it: when it is due, how long it should take, and whether the reader may finish it.
pub struct Task { pub id: Uuid, pub name: String, pub board_id: Uuid, pub due: Option<NaiveDate>, pub done: bool, pub assigned: bool, pub can_finish: bool, /** The board's estimate in hours. */ pub hours: Option<f64> }
/// The option that means a task is done, on the column that says its status.
fn finish(b: &Board, sub: bool) -> Option<(&Column, String)> { let c = b.status(sub, None)?; let o = c.settings["options"].as_array()?.iter().filter_map(|o| o["id"].as_str()).find(|o| keystead_core::columns::is_done(&c.settings, o))?; Some((c, o.to_string())) }
/// What this person, or a team of theirs, is on, and the tasks in `ids`: on boards the reader may open, as far as the reader sees who is on them.
pub async fn tasks_of(tx: &mut Tx, user: Uuid, ids_: &[Uuid]) -> Result<Vec<Task>> {
    let boards = open_boards(tx).await?; let bids: Vec<Uuid> = boards.keys().copied().collect();
    let mut on: Vec<Uuid> = sqlx::query_scalar("select m.team_id from team_members m join teams t on t.id = m.team_id and t.deleted_at is null where m.user_id = $1").bind(user).fetch_all(&mut *tx.c).await?; on.push(user);
    let mut keys: Vec<&str> = boards.values().flat_map(|b| b.cols.iter()).filter(|c| c.visible && c.ty == T::People).map(|c| c.key.as_str()).collect(); keys.sort(); keys.dedup();
    let probes: Vec<Value> = keys.iter().flat_map(|k| on.iter().map(move |i| json!({*k: [{"id": i}]}))).collect();
    let rows: Vec<Row> = sqlx::query_as(&format!("select {ROW} from items t left join groups g on g.id = t.group_id where (t.cells @> any($1) or t.id = any($3)) and t.board_id = any($2) and t.deleted_at is null and t.archived_at is null order by t.created_at, t.id")).bind(&probes).bind(&bids).bind(ids_).fetch_all(&mut *tx.c).await?;
    Ok(rows.into_iter().filter_map(|r| {
        let b = &boards[&r.board_id]; let sub = r.parent_id.is_some(); let done = b.is_done(&r); let assigned = b.seen(sub).any(|c| c.ty == T::People && ids(r.cell(&c.key)).iter().any(|i| on.contains(i)));
        let hours = b.seen(sub).find(|c| c.ty == T::Number && matches!(c.settings["unit"].as_str().map(str::to_lowercase).as_deref(), Some("h" | "hour" | "hours"))).and_then(|c| r.cell(&c.key).as_f64()).filter(|h| *h > 0.0);
        (assigned || ids_.contains(&r.id)).then(|| Task { id: r.id, due: due(b, &r, sub), done, assigned, can_finish: !done && b.need_items().is_ok() && finish(b, sub).is_some(), hours, board_id: r.board_id, name: r.name })
    }).collect())
}
/// Marks a task as done, with the rights the caller has on its board. Returns the label of the status it got.
pub async fn set_done(tx: &mut Tx, id: Uuid) -> Result<Value> {
    let b = super::items::board_for(tx, id).await?; let row = Row::find(tx, id, true).await?; b.need_items()?;
    if b.is_done(&row) { return Err(Error::Conflict("This task is done already".into())); }
    let Some((c, o)) = finish(&b, row.parent_id.is_some()) else { return crate::error::field("status", format!("{} has no status that means done", b.name)) };
    let label = keystead_core::columns::option(&c.settings, &o).map(|o| o["label"].clone()); super::items::update(tx, id, json!({"cells": {c.key.clone(): o}})).await?;
    Ok(json!({"id": id, "done": true, "status": label}))
}
/// Unfinished items the caller, or a team of theirs, is on.
pub async fn my_work_h(ctx: Ctx) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; Ok(Json(my_work(&mut tx).await?)) }
/// Open items assigned to the reader or a team of theirs, sorted into when they are due.
pub async fn my_work(tx: &mut Tx) -> Result<Value> {
    let me = tx.who.uid()?; let clock = Clock::load(tx).await?; let boards = open_boards(tx).await?;
    let mut mine: Vec<Uuid> = sqlx::query_scalar("select m.team_id from team_members m join teams t on t.id = m.team_id and t.deleted_at is null where m.user_id = $1").bind(me).fetch_all(&mut *tx.c).await?; mine.push(me);
    let mut keys: Vec<&str> = boards.values().flat_map(|b| b.cols.iter()).filter(|c| c.visible && c.ty == T::People).map(|c| c.key.as_str()).collect(); keys.sort(); keys.dedup();
    let probes: Vec<Value> = keys.iter().flat_map(|k| mine.iter().map(move |i| json!({*k: [{"id": i}]}))).collect(); let bids: Vec<Uuid> = boards.keys().copied().collect();
    let rows: Vec<Row> = sqlx::query_as(&format!("select {ROW} from items t left join groups g on g.id = t.group_id where t.cells @> any($1) and t.board_id = any($2) and t.deleted_at is null and t.archived_at is null order by t.updated_at desc")).bind(&probes).bind(&bids).fetch_all(&mut *tx.c).await?;
    let today = clock.today(); let ahead = (today.weekday().num_days_from_sunday() as i32 - clock.week_start).rem_euclid(7) as u64; let next = today + Days::new(7 - ahead); let after = next + Days::new(7);
    let mut by: HashMap<Uuid, Vec<Item>> = HashMap::new();
    for r in rows { let b = &boards[&r.board_id]; if !b.is_done(&r) && b.seen(r.parent_id.is_some()).any(|c| c.ty == T::People && ids(r.cell(&c.key)).iter().any(|i| mine.contains(i))) { by.entry(b.id).or_default().push(r.into()); } }
    let mut found: Vec<(Option<NaiveDate>, String, Value)> = vec![];
    for (bid, mut items) in by {
        let b = &boards[&bid]; compute::compute(tx, b, &mut items, None, &clock, super::lookup::DEPTH).await?; compute::counts(tx, &mut items, b).await?;
        for i in &items {
            let sub = i.sub(); let when = due(b, &i.row, sub);
            let st = b.status(sub, None); let mut v = i.json(b); v["board_name"] = b.name.clone().into(); v["date"] = json!(when); v["can_set_date"] = json!(b.need_items().is_ok() && b.dates(sub).is_some_and(|(s, _)| s.visible));
            v["status"] = st.map_or(Value::Null, |c| json!({"column": c.key, "option": i.row.cell(&c.key)})); v["columns"] = st.iter().map(|c| json!({"id": c.id, "key": c.key, "name": c.name, "type": "status", "settings": c.settings})).collect();
            found.push((when, i.row.name.to_lowercase(), v));
        }
    }
    found.sort_by(|a, b| (a.0.is_none(), a.0, &a.1).cmp(&(b.0.is_none(), b.0, &b.1)));
    let mut out: Map<String, Value> = ["overdue", "today", "this_week", "next_week", "later", "no_date"].iter().map(|k| (k.to_string(), json!([]))).collect(); let total = found.len();
    for (d, _, v) in found { let k = match d { None => "no_date", Some(d) if d < today => "overdue", Some(d) if d == today => "today", Some(d) if d < next => "this_week", Some(d) if d < after => "next_week", _ => "later" }; if let Some(l) = out.get_mut(k).and_then(Value::as_array_mut) { l.push(v); } }
    Ok(json!({"buckets": out, "total": total}))
}

/// Open items on boards the caller can see that these people are on, with a date in the period: {id, name, board_id, board_name, users, start, time, end, end_time, timeline}.
pub async fn dated(tx: &mut Tx, users: &[Uuid], from: NaiveDate, to: NaiveDate) -> Result<Vec<Value>> {
    let boards = open_boards(tx).await?; let teams: Vec<(Uuid, Uuid)> = sqlx::query_as("select m.team_id, m.user_id from team_members m join teams t on t.id = m.team_id and t.deleted_at is null where m.user_id = any($1)").bind(users).fetch_all(&mut *tx.c).await?;
    let mut who: Vec<Uuid> = users.to_vec(); who.extend(teams.iter().map(|t| t.0)); who.sort(); who.dedup();
    let mut keys: Vec<&str> = boards.values().flat_map(|b| b.cols.iter()).filter(|c| c.visible && c.ty == T::People).map(|c| c.key.as_str()).collect(); keys.sort(); keys.dedup();
    let probes: Vec<Value> = keys.iter().flat_map(|k| who.iter().map(move |i| json!({*k: [{"id": i}]}))).collect(); let bids: Vec<Uuid> = boards.keys().copied().collect();
    let rows: Vec<Row> = sqlx::query_as(&format!("select {ROW} from items t left join groups g on g.id = t.group_id where t.cells @> any($1) and t.board_id = any($2) and t.deleted_at is null and t.archived_at is null")).bind(&probes).bind(&bids).fetch_all(&mut *tx.c).await?;
    Ok(rows.iter().filter_map(|r| {
        let b = &boards[&r.board_id]; let sub = r.parent_id.is_some(); if b.is_done(r) { return None; } let (s, e) = b.dates(sub)?; if !s.visible { return None; }
        let (a, z) = (r.cell(&s.key), e.filter(|e| e.visible).map(|e| r.cell(&e.key))); let timeline = s.ty == T::Timeline; let day = |v: &Value| v.as_str().and_then(parse_date);
        let start = day(if timeline { &a["start"] } else { &a["date"] })?; let end = if timeline { day(&a["end"]) } else { z.as_ref().and_then(|z| day(&z["date"])) }.unwrap_or(start); if start > to || end < from { return None; }
        let on: Vec<Uuid> = b.seen(sub).filter(|c| c.ty == T::People).flat_map(|c| ids(r.cell(&c.key))).collect(); let users: Vec<Uuid> = users.iter().filter(|u| on.contains(u) || teams.iter().any(|(t, m)| m == *u && on.contains(t))).copied().collect(); if users.is_empty() { return None; }
        Some(json!({"id": r.id, "name": r.name, "board_id": b.id, "board_name": b.name, "users": users, "start": start, "time": a["time"], "end": end, "end_time": z.map(|z| z["time"].clone()), "timeline": timeline || e.is_some()}))
    }).collect())
}

/// Deleted things the caller could bring back, newest first.
pub async fn trash_h(ctx: Ctx) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let mut out: Vec<(DateTime<Utc>, Value)> = vec![]; let sys = tx.who.system;
    type R = (Uuid, String, DateTime<Utc>, Option<Uuid>, Option<String>);
    let mut add = |ty: &str, rows: Vec<R>| out.extend(rows.into_iter().map(|(id, t, at, b, n)| (at, json!({"type": ty, "id": id, "title": t, "deleted_at": at, "board_id": b, "board_name": n}))));
    add("boards", sqlx::query_as("select id, name, deleted_at, null::uuid, null::text from boards where deleted_at is not null and ($1 or board_access(id) = 'owner') order by deleted_at desc limit 200").bind(sys).fetch_all(&mut *tx.c).await?);
    let ids: Vec<Uuid> = sqlx::query_scalar(&format!("select b.id from boards b where b.deleted_at is null and {}", sees(&tx, "b.id"))).fetch_all(&mut *tx.c).await?; let boards = Board::load_many(&mut tx, &ids).await?;
    let edit: Vec<Uuid> = boards.values().filter(|b| b.need_items().is_ok() && (b.mode != "assigned" || b.level == Level::Owner)).map(|b| b.id).collect(); let shape: Vec<Uuid> = boards.values().filter(|b| b.can_structure()).map(|b| b.id).collect(); let own: Vec<Uuid> = boards.values().filter(|b| b.level == Level::Owner).map(|b| b.id).collect(); let own_items: Vec<Uuid> = boards.values().filter(|b| b.need_items().is_ok()).map(|b| b.id).collect();
    // Things deleted along with their parent or group come back with it, so only the top one is listed.
    add("items", sqlx::query_as("select t.id, t.name, t.deleted_at, b.id, b.name from items t join boards b on b.id = t.board_id left join items p on p.id = t.parent_id left join groups g on g.id = t.group_id where t.deleted_at is not null and (t.board_id = any($1) or (t.board_id = any($2) and t.created_by = cur_user())) and p.deleted_at is distinct from t.deleted_at and g.deleted_at is distinct from t.deleted_at order by t.deleted_at desc limit 500").bind(&edit).bind(&own_items).fetch_all(&mut *tx.c).await?);
    add("groups", sqlx::query_as("select t.id, t.name, t.deleted_at, b.id, b.name from groups t join boards b on b.id = t.board_id where t.deleted_at is not null and t.board_id = any($1) order by t.deleted_at desc limit 200").bind(&shape).fetch_all(&mut *tx.c).await?);
    add("columns", sqlx::query_as("select t.id, t.name, t.deleted_at, b.id, b.name from columns t join boards b on b.id = t.board_id where t.deleted_at is not null and t.board_id = any($1) and (coalesce(cardinality(t.view_restricted_to), 0) = 0 or t.board_id = any($2)) order by t.deleted_at desc limit 200").bind(&shape).bind(&own).fetch_all(&mut *tx.c).await?);
    for r in registry::REGISTRY.iter() {
        if !tx.who.can_on(r, Access::Write) || r.title == "id" || r.key == "sprints" { continue; }
        let mut q = sqlx::QueryBuilder::new(format!("select t.id, coalesce(nullif(t.{}::text, ''), ", r.title)); q.push_bind(r.label).push(format!("), t.deleted_at, null::uuid, null::text from {} t where t.deleted_at is not null", r.key));
        crate::crud::push_visible(&mut q, &tx, r); if let (Some(o), false) = (r.owner, tx.who.manages()) { q.push(format!(" and t.{o} = cur_user()")); }
        q.push(" order by t.deleted_at desc limit 100"); add(r.key, q.build_query_as().fetch_all(&mut *tx.c).await?);
    }
    out.sort_by_key(|x| std::cmp::Reverse(x.0)); out.truncate(500); Ok(Json(json!({"total": out.len(), "data": out.into_iter().map(|x| x.1).collect::<Vec<_>>()})))
}
