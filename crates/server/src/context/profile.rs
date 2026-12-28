//! How many rows a table has, how full its fields are and how far they range. Measured with the reader's rights and kept
//! for a moment: small tables are always current, large ones at most a few minutes old, and the answer says when.
use super::catalogue::{Catalogue, HIDDEN, Table};
use crate::{ctx::Tx, crud, error::Result, insight::{fields::Source, ontology::readable}, sqlfilter::Ty};
use chrono::{DateTime, Utc};
use keystead_core::registry::REGISTRY;
use serde_json::{Map, Value, json};
use sqlx::QueryBuilder;
use std::{collections::HashMap, hash::{DefaultHasher, Hash, Hasher}, sync::{LazyLock, Mutex}, time::{Duration, Instant}};

/// Newest rows looked at when a table is larger than this.
const SAMPLE: i64 = 20_000;
/// From this size on, a figure may be a few minutes old.
const LARGE: i64 = 5_000;
#[derive(Clone)] struct Kept { taken: Instant, at: DateTime<Utc>, newest: i64, rows: i64, v: Value }
static KEPT: LazyLock<Mutex<HashMap<(u64, String), Kept>>> = LazyLock::new(Default::default);

/// Rights are part of the key: two people never share a figure unless they are the same person with the same rights.
fn reader(tx: &Tx) -> u64 { let w = &tx.who; let mut h = DefaultHasher::new(); (w.org, w.user, &w.role, &w.grants, w.system, &w.reach.kind, &w.reach.companies, &w.reach.projects).hash(&mut h); h.finish() }
async fn newest(tx: &mut Tx) -> Result<i64> { Ok(sqlx::query_scalar("select coalesce((select id from events where org_id = cur_org() order by id desc limit 1), 0)").fetch_one(&mut *tx.c).await?) }
fn kept(k: &(u64, String), newest: i64) -> Option<Kept> { KEPT.lock().unwrap().get(k).filter(|x| { let age = x.taken.elapsed(); (x.newest == newest && age < Duration::from_secs(60)) || (x.rows > LARGE && age < Duration::from_secs(300)) }).cloned() }
fn keep(k: (u64, String), x: Kept) { let mut m = KEPT.lock().unwrap(); if m.len() > 4000 { m.retain(|_, v| v.taken.elapsed() < Duration::from_secs(300)); }
                if m.len() < 8000 { m.insert(k, x); } }

/// Fills in the number of rows and the last change of every table.
pub async fn sizes(tx: &mut Tx, c: &mut Catalogue) -> Result<()> {
    let (now, key) = (newest(tx).await?, (reader(tx), "*".to_string()));
    let v = match kept(&key, now) { Some(k) => k.v, None => {
        let mut q = QueryBuilder::new("select 'users' as k, count(*) as n, null::timestamptz as at from memberships where org_id = cur_org() and active");
        for r in REGISTRY.iter().filter(|r| !HIDDEN.contains(&r.key) && readable(tx, r.key)) { q.push(format!(" union all select '{0}', count(*), max(t.updated_at) from {0} t where t.deleted_at is null", r.key)); crud::push_visible(&mut q, tx, r); }
        q.push(" union all select 'board:' || i.board_id, count(*), max(i.updated_at) from items i where i.deleted_at is null and i.archived_at is null and i.parent_id is null and i.board_id in (select id from boards where deleted_at is null and archived_at is null and board_access(id) <> 'none') group by i.board_id");
        let rows: Vec<(String, i64, Option<DateTime<Utc>>)> = q.build_query_as().fetch_all(&mut *tx.c).await?; let total = rows.iter().map(|r| r.1).max().unwrap_or(0);
        let v = Value::Object(rows.into_iter().map(|(k, n, at)| (k, json!([n, at]))).collect()); keep(key, Kept { taken: Instant::now(), at: Utc::now(), newest: now, rows: total, v: v.clone() }); v } };
    let at = |k: &str| -> (i64, Option<DateTime<Utc>>) { v.get(k).map(|x| (x[0].as_i64().unwrap_or(0), serde_json::from_value(x[1].clone()).ok().flatten())).unwrap_or((0, None)) };
    let boards: Vec<(String, i64, Option<DateTime<Utc>>)> = c.tables.iter().filter(|t| t.board.is_some()).map(|t| { let (n, a) = at(&t.at); (t.at.clone(), n, a) }).collect();
    for t in c.tables.iter_mut().filter(|t| t.kind != "outside") {
        let (n, a) = match t.kind { "type" => boards.iter().filter(|b| t.boards.contains(&b.0)).fold((0, None), |s, b| (s.0 + b.1, s.1.max(b.2))), _ if t.at == "tasks" => boards.iter().fold((0, None), |s, b| (s.0 + b.1, s.1.max(b.2))), _ => at(&t.at) };
        t.rows = Some(n); t.changed_at = a;
    }
    Ok(())
}

/// Measures one table: how full each field is, its lowest and highest value, and how often each choice is used.
pub async fn fields(tx: &mut Tx, t: &mut Table) -> Result<Value> {
    let Some(source) = t.source.clone() else { return Ok(Value::Null) }; let (now, key) = (newest(tx).await?, (reader(tx), t.at.clone()));
    let k = match kept(&key, now) { Some(k) => k, None => {
        let src = Source::open(tx, &source, &[], &[]).await?; let mut picks = vec![]; let mut outs = vec!["count(*) as n".to_string()]; let mut names: Vec<(String, usize)> = vec![];
        for f in t.fields.iter().filter(|f| f.askable && !matches!(f.raw.as_str(), "formula" | "mirror" | "rollup" | "lookup")) {
            let Some(d) = src.field(tx, &f.key) else { continue }; let i = names.len(); picks.push(format!("{} as f{i}", d.target.expr));
            outs.push(match d.target.ty { Ty::Text => format!("count(*) filter (where f{i} <> '') as c{i}"), Ty::List => format!("count(*) filter (where f{i} <> '[]'::jsonb) as c{i}"), Ty::Bool => format!("count(*) filter (where f{i}) as c{i}"), _ => format!("count(f{i}) as c{i}") });
            if !f.personal && matches!(d.target.ty, Ty::Num | Ty::Date | Ty::Datetime) { outs.push(format!("min(f{i}) as a{i}, max(f{i}) as z{i}")); }
            if !f.choices.is_empty() && d.target.ty == Ty::Text { outs.push(format!("(select jsonb_object_agg(k, n) from (select f{i} as k, count(*) as n from s where f{i} is not null group by 1 order by 2 desc limit 60) x) as v{i}")); }
            names.push((f.key.clone(), i));
        }
        if picks.is_empty() { return Ok(Value::Null); }
        let mut q = QueryBuilder::new(format!("with s as (select {}", picks.join(", "))); src.push_from(&mut q, tx, "", false); q.push(format!(" order by t.created_at desc limit {SAMPLE}) select to_jsonb(x) from (select {} from s) x", outs.join(", ")));
        let row: Value = q.build_query_scalar().fetch_one(&mut *tx.c).await?; let n = row["n"].as_i64().unwrap_or(0);
        let mut m = Map::new(); for (name, i) in names { m.insert(name, json!({"n": row[format!("c{i}")], "lo": row[format!("a{i}")], "hi": row[format!("z{i}")], "v": row[format!("v{i}")]})); }
        let x = Kept { taken: Instant::now(), at: Utc::now(), newest: now, rows: n, v: Value::Object(m) }; keep(key, x.clone()); x } };
    for f in &mut t.fields {
        let Some(p) = k.v.get(&f.key) else { continue }; let n = p["n"].as_i64().unwrap_or(0);
        if k.rows > 0 && f.raw != "bool" && f.raw != "checkbox" { f.filled = Some((1000.0 * n as f64 / k.rows as f64).round() / 10.0); }
        if !f.personal { f.lowest = Some(p["lo"].clone()).filter(|v| !v.is_null()); f.highest = Some(p["hi"].clone()).filter(|v| !v.is_null()); }
        for c in &mut f.choices { if p["v"].is_object() || k.rows > 0 && p["n"] == 0 { c.rows = Some(p["v"][&c.value].as_i64().unwrap_or(0)); } }
    }
    Ok(json!({"measured_at": k.at, "rows": k.rows, "newest_only": k.rows >= SAMPLE}))
}
/// The tables worth measuring when looking for gaps: those with enough rows to say something, the important ones first.
pub fn worth(c: &Catalogue) -> Vec<String> { let mut v: Vec<&Table> = c.tables.iter().filter(|t| t.source.is_some() && t.at != "tasks" && t.rows.unwrap_or(0) >= 20).collect(); v.sort_by_key(|t| (-t.weight, -t.rows.unwrap_or(0))); v.into_iter().take(40).map(|t| t.at.clone()).collect() }
