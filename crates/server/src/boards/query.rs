//! Finding items: filters, sorts, paging and footers.
//!
//! Stored columns are filtered in SQL. Columns that exist only once computed (formulas, mirrors,
//! rollups, time, files) are filtered and sorted in memory by the same rules.
use super::{compute::*, model::*};
use crate::{ctx::{Ctx, Tx}, error::{Error, Result, bad, field}, sqlfilter::{self, Target, Ty}};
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
    clock.pin(tx).await?;
    let base = |s: &mut QueryBuilder<'_, Postgres>| -> Result<()> {
        s.push(" from items t left join groups g on g.id = t.group_id where t.deleted_at is null and t.board_id = "); s.push_bind(b.id);
        s.push(if q.archived { " and t.archived_at is not null" } else { " and t.archived_at is null" });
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
    s.push(" order by ");
    if !slow { for x in &q.sort {
        let Some(t) = target(b, sub, &x.field) else { continue };
        match b.col(sub, &x.field).filter(|c| c.ty.has_options()) {
            Some(c) => { s.push("array_position("); s.push_bind(option_order(&c.settings)); s.push(match t.ty { Ty::List => format!(", {}->>0)", t.expr), _ => format!(", {})", t.expr) }); }
            None if t.ty == Ty::List => { s.push(format!("jsonb_array_length({})", t.expr)); } None if t.ty == Ty::Text => { s.push(format!("lower({})", t.expr)); } None => { s.push(t.expr); }
        }
        s.push(if x.desc { " desc nulls last, " } else { " asc nulls last, " });
    } }
    s.push("g.position nulls last, t.group_id, t.position, t.seq, t.id");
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
    if q.include_subitems && !items.is_empty() {
        let ids: Vec<Uuid> = items.iter().map(|i| i.row.id).collect();
        items.extend(descendants(tx, &ids).await?.into_iter().map(Item::from));
    }
    compute(tx, b, &mut items, None, clock, super::lookup::DEPTH).await?;
    Ok((items, total))
}
/// Every live subitem below `ids`, at any depth.
pub async fn descendants(tx: &mut Tx, ids: &[Uuid]) -> Result<Vec<Row>> {
    Ok(sqlx::query_as(&format!("with recursive d as (select id from items where parent_id = any($1) and deleted_at is null and archived_at is null union select i.id from items i join d on i.parent_id = d.id where i.deleted_at is null and i.archived_at is null) select {ROW} from items t join d on d.id = t.id order by t.position, t.seq")).bind(ids).fetch_all(&mut *tx.c).await?)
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
    let b = Board::load(&mut tx, id).await?; let clock = Clock::load(&mut tx).await?;
    let (mut items, total) = find(&mut tx, &b, &q, &clock).await?;
    counts(&mut tx, &mut items, &b).await?;
    let labels = labels(&mut tx, &b, &items.iter().collect::<Vec<_>>()).await?;
    Ok(Json(json!({"data": items.iter().map(|i| i.json(&b)).collect::<Vec<_>>(), "total": total, "labels": labels})))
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
