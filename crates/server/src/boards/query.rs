//! Finding items: filters, sorts, paging and footers.
//!
//! Stored columns are filtered in SQL. Columns that exist only once computed (formulas, mirrors,
//! rollups, time, files) are filtered and sorted in memory by the same rules.
use super::{compute::*, model::*};
use crate::{crud::paging, ctx::{Ctx, Tx}, error::{Error, Result, bad, field}, sqlfilter::{self, Target, Ty}};
use axum::{Json, extract::{Path, Query as Qs}};
use keystead_core::{columns::{self, ColumnType as T, Shape}, filter::Filter, matching, value::{Val, aggregate, num}};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::{Postgres, QueryBuilder};
use std::{cmp::Ordering, collections::HashMap};
use uuid::Uuid;

#[derive(Debug, Clone, Deserialize)] pub struct Sort { pub field: String, #[serde(default)] pub desc: bool }
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Q { pub filter: Value, pub sort: Vec<Sort>, pub group_id: Option<Uuid>, pub parent_id: Option<Uuid>, pub q: Option<String>, pub limit: Option<i64>, pub offset: Option<i64>, pub include_subitems: bool, pub archived: bool,
    /// Pages that go on after an item instead of after a count; `""` starts. Sorted by `seq`, `created_at` or `updated_at`.
    pub cursor: Option<String>,
    /// Only what changed at or after this moment, archived items and all.
    pub updated_since: Option<String>, pub include_deleted: bool,
    /// Internal: top-level items and subitems alike.
    #[serde(skip)] pub everything: bool }

/// SQL for a stored column. `key` is safe to embed: keys are checked against [a-z0-9_] when made.
fn cell(c: &Column, part: &str) -> Option<Target> {
    if late(c.ty) || !columns::valid_key(&c.key) { return None; }
    let k = &c.key; let v = format!("(t.cells->'{k}')");
    let (expr, ty) = match c.ty {
        T::AutoNumber => ("t.seq".into(), Ty::Num), T::CreatedLog => ("t.created_at".into(), Ty::Datetime), T::UpdatedLog => ("t.updated_at".into(), Ty::Datetime), T::ItemId => ("t.seq::text".into(), Ty::Text), T::Button => ("null::text".into(), Ty::Text),
        T::Timeline | T::Week => (format!("nullif({v}->>'{}', '')::date", if part == "end" { "end" } else { "start" }), Ty::Date), T::Date => (format!("nullif({v}->>'date', '')::date"), Ty::Date),
        T::Checkbox => (format!("coalesce({v} = 'true'::jsonb, false)"), Ty::Bool),
        T::Location => (format!("({v}->>'address')"), Ty::Text),
        T::Email | T::Phone | T::Link => (format!("(case jsonb_typeof({v}) when 'object' then concat_ws(' ', {v}->>'text', coalesce({v}->>'url', {v}->>'email', {v}->>'phone')) else t.cells->>'{k}' end)"), Ty::Text),
        T::People | T::Dependency => (format!("(case jsonb_typeof({v}) when 'array' then jsonb_path_query_array({v}, '$[*].id') end)"), Ty::List),
        _ => match c.ty.shape(&c.settings) { Shape::Num => (format!("(case jsonb_typeof({v}) when 'number' then {v}::numeric end)"), Ty::Num), Shape::List => (format!("(case jsonb_typeof({v}) when 'array' then {v} when 'string' then jsonb_build_array({v}) end)"), Ty::List), _ => (format!("(t.cells->>'{k}')"), Ty::Text) },
    };
    Some(Target { expr, ty })
}
fn split(f: &str) -> (&str, &str) { f.strip_suffix(".end").map(|k| (k, "end")).or_else(|| f.strip_suffix(".start").map(|k| (k, "start"))).unwrap_or((f, "")) }
/// Item fields and visible columns. Hidden-from-you columns answer like ones that don't exist.
fn target(b: &Board, sub: bool, f: &str) -> Option<Target> {
    let t = |e: &str, ty| Some(Target { expr: e.into(), ty });
    let (k, part) = split(f);
    if let Some(c) = b.col(sub, k) { return if c.visible { cell(c, part) } else { None }; }
    match f { "name" => t("t.name", Ty::Text), "id" => t("t.id", Ty::Uuid), "group_id" => t("t.group_id", Ty::Uuid), "parent_id" => t("t.parent_id", Ty::Uuid), "created_by" => t("t.created_by", Ty::Uuid), "updated_by" => t("t.updated_by", Ty::Uuid), "created_at" => t("t.created_at", Ty::Datetime), "updated_at" => t("t.updated_at", Ty::Datetime), "position" => t("t.position", Ty::Num), "seq" => t("t.seq", Ty::Num),
        "sprint_id" => t("(select jsonb_agg(si.sprint_id) from sprint_items si where si.item_id = t.id)", Ty::List), _ => None }
}
fn is_late(b: &Board, sub: bool, f: &str) -> bool { b.col(sub, f).is_some_and(|c| c.visible && late(c.ty)) }

/// `me` becomes the caller and option labels become ids, so filters read the way people write them.
pub fn personalise(tx: &Tx, b: &Board, sub: bool, f: Filter) -> Filter {
    let me = tx.who.user.map(|u| u.to_string()).unwrap_or_default();
    matching::map(f, &|field, op, value| {
        let c = b.col(sub, split(&field).0);
        let fix = |v: Value| match (&v, c) {
            (Value::String(s), Some(c)) if c.ty.has_options() => columns::option_id(&c.settings, s).map(Value::from).unwrap_or(v),
            (Value::String(s), c) if s == "me" && (field == "created_by" || field == "updated_by" || c.is_some_and(|c| matches!(c.ty, T::People | T::Vote))) => me.clone().into(), _ => v,
        };
        let value = match value { Value::Array(a) => a.into_iter().map(fix).collect(), v => fix(v) };
        (field, op, value)
    })
}
pub fn parse_filter(v: &Value) -> Result<Filter> { let v = match v { Value::String(s) if !s.trim().is_empty() => serde_json::from_str(s).map_err(|e| Error::Bad(format!("filter is not JSON: {e}")))?, Value::String(_) => Value::Null, v => v.clone() }; Filter::parse(&v).map_err(Error::Bad) }
pub fn like(w: &str) -> String { format!("%{}%", w.trim().replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")) }

/// Rows matching `q`, computed columns filled in, plus the total before paging.
pub async fn find(tx: &mut Tx, b: &Board, q: &Q, clock: &Clock) -> Result<(Vec<Item>, i64)> {
    let sub = q.parent_id.is_some();
    let filter = personalise(tx, b, sub, parse_filter(&q.filter)?);
    let fields: Vec<String> = matching::fields(&filter).into_iter().chain(q.sort.iter().map(|s| s.field.as_str())).map(Into::into).collect();
    for f in &fields { if target(b, sub, f).is_none() && !is_late(b, sub, f) { return bad(format!("Unknown field `{}`", f.chars().take(60).collect::<String>())); } }
    let slow = fields.iter().any(|f| is_late(b, sub, f));
    let (limit, offset) = (q.limit.unwrap_or(500).clamp(1, 10_000), q.offset.unwrap_or(0).max(0));
    let since = q.updated_since.as_deref().filter(|s| !s.is_empty()).map(crate::crud::moment).transpose()?;
    let (keys, sorted) = if q.paged() { page_keys(q)? } else { (vec![], String::new()) };
    let from = q.cursor.as_deref().filter(|c| !c.is_empty()).map(paging::open).transpose()?;
    if slow && q.paged() { return bad("Pages by cursor can't be filtered by calculated columns. Use `offset`, or filter on your side"); }
    clock.pin(tx).await?;
    let base = |s: &mut QueryBuilder<'_, Postgres>| -> Result<()> {
        s.push(" from items t left join groups g on g.id = t.group_id where t.board_id = "); s.push_bind(b.id);
        if !q.include_deleted { s.push(" and t.deleted_at is null"); }
        // Archiving is a change like any other to someone keeping a copy.
        match since { Some(m) => { s.push(" and t.updated_at >= ").push_bind(m); } None => { s.push(if q.archived { " and t.archived_at is not null" } else { " and t.archived_at is null" }); } }
        match q.parent_id { Some(p) => { s.push(" and t.parent_id = "); s.push_bind(p); } None if !q.everything => { s.push(" and t.parent_id is null"); } None => {} }
        if let Some(g) = q.group_id { s.push(" and t.group_id = "); s.push_bind(g); }
        if let Some(w) = q.q.as_deref().map(str::trim).filter(|w| !w.is_empty()) {
            s.push(" and (t.name ilike "); s.push_bind(like(w));
            s.push(" or lower("); s.push_bind(b.prefix.clone()); s.push(" || '-' || t.seq) = lower("); s.push_bind(w.to_string()); s.push(")");
            for c in b.seen(sub).filter(|c| matches!(c.ty, T::Text | T::LongText | T::Email | T::Phone | T::Link | T::Location)) { if let Some(t) = cell(c, "") { s.push(format!(" or {} ilike ", t.expr)); s.push_bind(like(w)); } }
            s.push(")");
        }
        if !slow { s.push(" and "); sqlfilter::push(s, &filter, &|f| target(b, sub, f))?; }
        Ok(())
    };
    let mut s = QueryBuilder::new(format!("select {ROW}")); base(&mut s)?;
    if let Some(c) = &from { paging::after(&mut s, &keys, c, &sorted)?; }
    s.push(" order by ");
    if q.paged() { for k in &keys { s.push(format!("{} {}, ", k.target.expr, if k.desc { "desc" } else { "asc" })); } s.push("t.id"); }
    if !slow && !q.paged() { for x in &q.sort {
        let Some(t) = target(b, sub, &x.field) else { continue };
        match b.col(sub, &x.field).filter(|c| c.ty.has_options()) {
            Some(c) => { s.push("array_position("); s.push_bind(option_order(&c.settings)); s.push(match t.ty { Ty::List => format!(", {}->>0)", t.expr), _ => format!(", {})", t.expr) }); }
            None if t.ty == Ty::List => { s.push(format!("jsonb_array_length({})", t.expr)); } None if t.ty == Ty::Text => { s.push(format!("lower({})", t.expr)); } None => { s.push(t.expr); }
        }
        s.push(if x.desc { " desc nulls last, " } else { " asc nulls last, " });
    } }
    if !q.paged() { s.push("g.position nulls last, t.group_id, t.position, t.seq, t.id"); }
    if !slow { s.push(" limit "); s.push_bind(limit); s.push(" offset "); s.push_bind(offset); }
    let rows: Vec<Row> = s.build_query_as().fetch_all(&mut *tx.c).await?;
    let mut items: Vec<Item> = rows.into_iter().map(Item::from).collect();
    let total;
    if slow {
        if fields.iter().any(|f| f == "sprint_id") { counts(tx, &mut items, b).await?; }
        compute(tx, b, &mut items, Some(fields), clock, super::lookup::DEPTH).await?;
        let mut kept = Vec::with_capacity(items.len());
        for it in items { if matching::matches(&filter, &|f| value(b, &it, f), clock.today()).map_err(Error::Bad)? { kept.push(it); } }
        total = kept.len() as i64;
        if !q.sort.is_empty() {
            let mut keyed: Vec<(Vec<Val>, Item)> = kept.into_iter().map(|it| (q.sort.iter().map(|s| sort_key(b, &it, &s.field)).collect(), it)).collect();
            keyed.sort_by(|x, y| q.sort.iter().enumerate().map(|(i, s)| { let (a, c) = (&x.0[i], &y.0[i]); match (a.is_empty(), c.is_empty()) { (true, true) => Ordering::Equal, (true, _) => Ordering::Greater, (_, true) => Ordering::Less, _ if s.desc => c.order(a), _ => a.order(c) } }).find(|o| o.is_ne()).unwrap_or(Ordering::Equal));
            kept = keyed.into_iter().map(|x| x.1).collect();
        }
        items = kept.into_iter().skip(offset as usize).take(limit as usize).collect();
    } else if offset == 0 && (items.len() as i64) < limit { total = items.len() as i64; } else {
        let mut c = QueryBuilder::new("select count(*)"); base(&mut c)?;
        total = c.build_query_scalar().fetch_one(&mut *tx.c).await?;
    }
    if q.include_subitems && !q.paged() && !items.is_empty() {
        let ids: Vec<Uuid> = items.iter().map(|i| i.row.id).collect();
        items.extend(descendants(tx, &ids).await?.into_iter().map(Item::from));
    }
    compute(tx, b, &mut items, None, clock, super::lookup::DEPTH).await?;
    Ok((items, total))
}
impl Q { pub fn paged(&self) -> bool { self.cursor.is_some() || self.updated_since.as_deref().is_some_and(|s| !s.is_empty()) } }
fn page_keys(q: &Q) -> Result<(Vec<paging::Key>, String)> {
    let (f, desc) = match &q.sort[..] { [] => (if q.updated_since.is_some() { "updated_at" } else { "seq" }, false), [s] if matches!(s.field.as_str(), "seq" | "created_at" | "updated_at") => (s.field.as_str(), s.desc), _ => return field("sort", "Pages by cursor are sorted by seq, created_at or updated_at. Use `offset` for any other order") };
    let ty = if f == "seq" { Ty::Num } else { Ty::Datetime };
    Ok((vec![paging::Key { target: Target { expr: format!("t.{f}"), ty }, desc }], format!("{}{f}", if desc { "-" } else { "" })))
}
/// One page as the API answers it.
pub async fn page(tx: &mut Tx, b: &Board, mut q: Q) -> Result<Value> {
    let clock = Clock::load(tx).await?; let paged = q.paged(); let limit = q.limit.unwrap_or(500).clamp(1, 10_000);
    let until = if q.updated_since.is_some() { Some(crate::crud::settled(tx).await?) } else { None };
    if paged { q.limit = Some(limit.min(9_999) + 1); q.everything = q.include_subitems; }
    let (mut items, total) = find(tx, b, &q, &clock).await?; let mut next = None;
    if paged && items.len() as i64 > limit.min(9_999) {
        items.pop(); let (_, sort) = page_keys(&q)?;
        next = items.last().map(|i| { let r = &i.row; let k = match sort.trim_start_matches('-') { "seq" => r.seq.to_string(), "created_at" => r.created_at.to_rfc3339(), _ => r.updated_at.to_rfc3339() }; paging::seal(&sort, &[Some(k)], &r.id.to_string()) });
    }
    counts(tx, &mut items, b).await?;
    let labels = labels(tx, b, &items.iter().collect::<Vec<_>>()).await?;
    let mut data: Vec<Value> = if crate::wire::hints().format == crate::wire::format::Format::Json { items.iter().map(|i| i.json(b)).collect() } else { super::export::readable(tx, b, &items, &labels).await? };
    if q.include_deleted && !items.is_empty() {
        let gone: HashMap<Uuid, chrono::DateTime<chrono::Utc>> = sqlx::query_as("select id, deleted_at from items where id = any($1) and deleted_at is not null").bind(items.iter().map(|i| i.row.id).collect::<Vec<_>>()).fetch_all(&mut *tx.c).await?.into_iter().collect();
        for (v, i) in data.iter_mut().zip(&items) { v["deleted_at"] = json!(gone.get(&i.row.id)); }
    }
    let mut out = json!({"data": data, "total": if q.cursor.as_deref().is_some_and(|c| !c.is_empty()) { Value::Null } else { total.into() }, "labels": labels});
    if paged { out["next_cursor"] = json!(next); }
    if let Some(u) = until { out["synced_until"] = json!(u); }
    Ok(out)
}
#[derive(Deserialize)] pub struct ListQ { filter: Option<String>, sort: Option<String>, q: Option<String>, group_id: Option<Uuid>, parent_id: Option<Uuid>, limit: Option<i64>, offset: Option<i64>, cursor: Option<String>, updated_since: Option<String>, #[serde(default)] include_deleted: bool, #[serde(default)] include_subitems: bool, #[serde(default)] archived: bool }
/// The same as a query with a body, for whoever can only send an address. Pages by cursor unless `offset` or another order is asked for.
pub async fn list_h(ctx: Ctx, Path(id): Path<Uuid>, Qs(l): Qs<ListQ>) -> Result<Json<Value>> {
    let sort: Vec<Sort> = l.sort.as_deref().unwrap_or_default().split(',').map(str::trim).filter(|s| !s.is_empty()).map(|s| match s.strip_prefix('-') { Some(f) => Sort { field: f.into(), desc: true }, None => Sort { field: s.into(), desc: false } }).collect();
    let plain = l.offset.is_none() && l.parent_id.is_none() && sort.iter().all(|s| matches!(s.field.as_str(), "seq" | "created_at" | "updated_at")) && sort.len() < 2;
    let mut tx = ctx.tx().await?; let b = Board::load(&mut tx, id).await?;
    let q = Q { filter: l.filter.map(Value::from).unwrap_or(Value::Null), sort, q: l.q, group_id: l.group_id, parent_id: l.parent_id, limit: Some(l.limit.unwrap_or(100).clamp(1, 1000)), offset: l.offset, cursor: l.cursor.or(plain.then(String::new)), updated_since: l.updated_since, include_deleted: l.include_deleted, include_subitems: l.include_subitems, archived: l.archived, everything: false };
    Ok(Json(page(&mut tx, &b, q).await?))
}
/// Every live subitem below `ids`, at any depth.
pub async fn descendants(tx: &mut Tx, ids: &[Uuid]) -> Result<Vec<Row>> {
    Ok(sqlx::query_as(&format!("with recursive d as (select id from items where parent_id = any($1) and deleted_at is null and archived_at is null union select i.id from items i join d on i.parent_id = d.id where i.deleted_at is null and i.archived_at is null) select {ROW} from items t join d on d.id = t.id order by t.position, t.seq")).bind(ids).fetch_all(&mut *tx.c).await?)
}
/// The ids of all top-level items a list would show, in its order.
pub async fn all_ids(tx: &mut Tx, b: &Board, q: &Q, clock: &Clock) -> Result<Vec<Uuid>> {
    let filter = personalise(tx, b, false, parse_filter(&q.filter)?);
    if !q.sort.is_empty() || matching::fields(&filter).iter().any(|f| is_late(b, false, f)) { return Ok(find_all(tx, b, Q { include_subitems: false, ..q.clone() }, clock).await?.iter().map(|i| i.row.id).collect()); }
    if let Some(f) = matching::fields(&filter).into_iter().find(|f| target(b, false, f).is_none()) { return bad(format!("Unknown field `{}`", f.chars().take(60).collect::<String>())); }
    clock.pin(tx).await?;
    let mut s = QueryBuilder::new("select t.id from items t left join groups g on g.id = t.group_id where t.deleted_at is null and t.archived_at is null and t.parent_id is null and t.board_id = "); s.push_bind(b.id); s.push(" and ");
    sqlfilter::push(&mut s, &filter, &|f| target(b, false, f))?; s.push(" order by g.position nulls last, t.group_id, t.position, t.seq, t.id"); Ok(s.build_query_scalar().fetch_all(&mut *tx.c).await?)
}
/// These items in this order, each with its subitems after it, computed cells filled in.
pub async fn with_ids(tx: &mut Tx, b: &Board, ids: &[Uuid], subitems: bool, clock: &Clock) -> Result<Vec<Item>> {
    let place: HashMap<Uuid, usize> = ids.iter().enumerate().map(|(n, i)| (*i, n)).collect(); let mut rows = Row::find_many(tx, ids).await?; rows.sort_by_key(|r| place.get(&r.id).copied().unwrap_or(usize::MAX));
    if subitems { rows.extend(descendants(tx, ids).await?); }
    let mut items: Vec<Item> = rows.into_iter().map(Item::from).collect(); compute(tx, b, &mut items, None, clock, super::lookup::DEPTH).await?; Ok(items)
}
/// Every item of a board matching `filter`, for exports and reports.
pub async fn find_all(tx: &mut Tx, b: &Board, mut q: Q, clock: &Clock) -> Result<Vec<Item>> {
    let mut all = vec![]; let mut seen = 0; q.limit = Some(10_000);
    loop { q.offset = Some(seen); let (page, total) = find(tx, b, &q, clock).await?; seen += page.iter().filter(|i| q.everything || !i.sub() || q.parent_id.is_some()).count() as i64; let done = page.is_empty() || seen >= total; all.extend(page); if done { return Ok(all); } }
}
fn option_order(settings: &Value) -> Vec<String> { let mut o: Vec<&Value> = columns::options(settings).iter().collect(); o.sort_by(|a, b| a["position"].as_f64().unwrap_or(0.0).total_cmp(&b["position"].as_f64().unwrap_or(0.0))); o.iter().filter_map(|o| o["id"].as_str().map(Into::into)).collect() }

/// Any filterable field of a loaded item.
pub fn value(b: &Board, it: &Item, f: &str) -> Option<Val> {
    let r = &it.row; let id = |u: Option<Uuid>| u.map(|u| Val::Str(u.to_string())).unwrap_or(Val::Null);
    let (k, part) = split(f);
    if part == "end" && let Some(c) = b.col(it.sub(), k).filter(|c| c.visible && matches!(c.ty, T::Timeline | T::Week)) { return Some(r.cell(&c.key)["end"].as_str().and_then(keystead_core::value::parse_date).map(Val::Date).unwrap_or(Val::Null)); }
    if b.col(it.sub(), k).is_some() { return it.raw(b, k); }
    Some(match f { "name" => Val::Str(r.name.clone()), "id" => id(Some(r.id)), "group_id" => id(r.group_id), "parent_id" => id(r.parent_id), "created_by" => id(r.created_by), "updated_by" => id(r.updated_by), "created_at" => Val::Time(r.created_at.naive_utc()), "updated_at" => Val::Time(r.updated_at.naive_utc()), "position" => Val::Num(rust_decimal::Decimal::from_f64_retain(r.position)?), "seq" => Val::Num(r.seq.into()), "sprint_id" => Val::List(it.sprints.iter().map(Uuid::to_string).collect()), _ => return None })
}
fn sort_key(b: &Board, it: &Item, f: &str) -> Val {
    let v = value(b, it, f).unwrap_or(Val::Null);
    match (b.col(it.sub(), f).filter(|c| c.ty.has_options()), v) { (Some(c), Val::Str(s)) => option_order(&c.settings).iter().position(|o| *o == s).map(|p| Val::Num(p.into())).unwrap_or(Val::Null), (_, v) => v }
}

pub async fn query_h(ctx: Ctx, Path(id): Path<Uuid>, Json(q): Json<Q>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    let b = Board::load(&mut tx, id).await?;
    Ok(Json(page(&mut tx, &b, q).await?))
}

#[derive(Deserialize)] pub struct SummaryQ { group_by: Option<String>, filter: Option<String> }
/// Footer aggregates per column, per group and overall.
pub async fn summary_h(ctx: Ctx, Path(id): Path<Uuid>, Qs(q): Qs<SummaryQ>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    let b = Board::load(&mut tx, id).await?; let clock = Clock::load(&mut tx).await?;
    let by = q.group_by.unwrap_or_else(|| "group_id".into());
    let gcol = b.col(false, &by).filter(|c| c.visible);
    if gcol.is_none() && !["group_id", "created_by"].contains(&by.as_str()) { return field("group_by", "Unknown column"); }
    let all = find_all(&mut tx, &b, Q { filter: q.filter.map(Value::from).unwrap_or(Value::Null), ..Default::default() }, &clock).await?;
    let mut names: HashMap<String, String> = match by.as_str() { "group_id" => sqlx::query_as::<_, (Uuid, String)>("select id, name from groups where board_id = $1").bind(b.id).fetch_all(&mut *tx.c).await?.into_iter().map(|x| (x.0.to_string(), x.1)).collect(), _ => people(&mut tx).await?.into_iter().map(|x| (x.0.to_string(), x.1)).collect() };
    if let Some(c) = gcol { for o in columns::options(&c.settings) { if let (Some(i), Some(l)) = (o["id"].as_str(), o["label"].as_str()) { names.insert(i.into(), l.into()); } } }
    let mut groups: Vec<(String, Vec<&Item>)> = vec![]; let mut at: HashMap<String, usize> = HashMap::new();
    for it in &all {
        let keys = match value(&b, it, &by) { Some(Val::List(l)) if !l.is_empty() => l, Some(v) if !v.is_empty() => vec![v.text()], _ => vec![String::new()] };
        for k in keys { let i = *at.entry(k.clone()).or_insert_with(|| { groups.push((k.clone(), vec![])); groups.len() - 1 }); groups[i].1.push(it); }
    }
    let out: Vec<Value> = groups.iter().map(|(k, v)| json!({"key": if k.is_empty() { Value::Null } else { k.clone().into() }, "label": names.get(k).cloned().unwrap_or_else(|| k.clone()), "count": v.len(), "columns": footers(&b, v)})).collect();
    Ok(Json(json!({"group_by": by, "groups": out, "total": {"count": all.len(), "columns": footers(&b, &all.iter().collect::<Vec<_>>())}})))
}
fn footers(b: &Board, items: &[&Item]) -> Value {
    let mut out = Map::new();
    for c in b.seen(false) {
        let vals: Vec<Val> = items.iter().map(|i| i.raw(b, &c.key).unwrap_or(Val::Null)).collect();
        let filled = vals.iter().filter(|v| !v.is_empty()).count();
        let mut o = json!({"filled": filled});
        let shape = c.ty.shape(&c.settings);
        match shape {
            Shape::Option => { let mut n: Map<String, Value> = Map::new(); for v in &vals { let e = n.entry(v.text()).or_insert(0.into()); *e = (e.as_i64().unwrap_or(0) + 1).into(); } o["counts"] = n.into(); o["done"] = vals.iter().filter(|v| columns::is_done(&c.settings, &v.text())).count().into(); }
            Shape::Bool => o["checked"] = vals.iter().filter(|v| **v == Val::Bool(true)).count().into(),
            Shape::Date => { let ends: Vec<Val> = items.iter().filter_map(|i| value(b, i, &format!("{}.end", c.key))).collect(); o["min"] = aggregate("min", &vals).unwrap_or(Val::Null).json(); o["max"] = aggregate("max", if c.ty == T::Date { &vals } else { &ends }).unwrap_or(Val::Null).json(); }
            Shape::List => o["unique"] = aggregate("count_unique", &vals).unwrap_or(Val::Null).json(),
            _ => {}
        }
        if shape == Shape::Num || vals.iter().any(|v| matches!(v, Val::Num(_))) {
            for a in ["sum", "avg", "min", "max", "median"] { o[a] = aggregate(a, &vals).unwrap_or(Val::Null).json(); }
            let f = c.settings["footer"].as_str().unwrap_or("sum"); o["agg"] = f.into(); o["value"] = match f { "none" => Value::Null, "count" => num(filled.into()), f => o[f].clone() };
        }
        out.insert(c.key.clone(), o);
    }
    out.into()
}
