//! `POST /query`: one aggregate, grouped up to three ways, over any resource or board.
//! Field names are looked up in a whitelist of SQL expressions and values are always bound.
use super::fields::{Field, Label, Source, decorate, label_sql};
use crate::{business::util::org, context::evidence, ctx::{App, Ctx, Tx}, error::{Error, Result, bad}, sqlfilter::{self, Ty}};
use axum::{Json, Router, routing::post};
use keystead_core::{filter::Filter, matching};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::QueryBuilder;

pub fn routes() -> Router<App> { Router::new().route("/query", post(query_h)) }

#[derive(Debug, Clone, Copy, Deserialize, PartialEq)] #[serde(rename_all = "snake_case")] pub enum Agg { Count, Sum, Avg, Min, Max, Median, CountDistinct }
#[derive(Debug, Clone, Deserialize)] pub struct Measure { pub agg: Agg, #[serde(default)] pub field: Option<String> }
#[derive(Debug, Clone, Deserialize)] #[serde(untagged)] pub enum Group { Full { field: String, #[serde(default)] bucket: Option<String> }, Name(String) }
#[derive(Debug, Clone, Deserialize)] #[serde(untagged)] pub enum Sort { Full { field: String, #[serde(default)] desc: bool }, Name(String) }
/// One opened group: rows where the field, or its period, has exactly this value.
#[derive(Debug, Clone, Deserialize)] pub struct Step { #[serde(alias = "by")] pub field: String, #[serde(default)] pub bucket: Option<String>, #[serde(default)] pub value: Value }
#[derive(Debug, Clone, Deserialize)]
pub struct Query { pub source: String, pub measure: Measure, #[serde(default)] pub group_by: Vec<Group>, #[serde(default)] pub filter: Value, #[serde(default)] pub limit: Option<i64>, #[serde(default)] pub sort: Option<Vec<Sort>>, #[serde(default)] pub include_subitems: bool, /** Groups already opened, see `drill.rs`. */ #[serde(default)] pub path: Vec<Step> }

/// A question, and whether to say what stands behind the answer.
#[derive(Deserialize)] struct Ask { #[serde(flatten)] q: Query, #[serde(default)] evidence: bool }
async fn query_h(ctx: Ctx, Json(b): Json<Value>) -> Result<Json<Value>> {
    let a: Ask = serde_json::from_value(b.clone()).map_err(|e| Error::Bad(format!("That isn't a valid question: {e}")))?; let mut tx = ctx.tx().await?; let mut v = run(&mut tx, &a.q).await?;
    if a.evidence { v["evidence"] = evidence::of_query(&mut tx, &a.q, &v, evidence::About { kind: "query", title: evidence::titled(&a.q), metric: None, again: ("POST", "/query".into(), b) }).await?; } Ok(Json(v))
}

fn bucketed(e: &str, ty: Ty, bucket: Option<&str>, week_start: i32) -> Result<String> {
    let day = match ty { Ty::Date => e.to_string(), Ty::Datetime => format!("org_date({e})"), _ if bucket.is_some() => return bad("Only dates can be grouped by period"), _ => return Ok(e.into()) };
    Ok(match bucket {
        None | Some("day") => format!("({day})::text"),
        Some("week") => format!("({day} - ((extract(isodow from {day})::int - {} + 7) % 7))::text", week_start.rem_euclid(7)),
        Some("month") => format!("to_char({day}, 'YYYY-MM')"), Some("quarter") => format!("to_char({day}, 'YYYY-\"Q\"Q')"), Some("year") => format!("to_char({day}, 'YYYY')"),
        Some(b) => return bad(format!("Unknown period `{b}`")),
    })
}

pub async fn run(tx: &mut Tx, q: &Query) -> Result<Value> {
    let filter = Filter::parse(&q.filter).map_err(Error::Bad)?;
    let asked: Vec<String> = q.group_by.iter().map(|g| match g { Group::Full { field, .. } => field.as_str(), Group::Name(n) => n.split(':').next().unwrap_or(n) }).chain(q.measure.field.as_deref()).chain(matching::fields(&filter)).chain(q.path.iter().map(|s| s.field.as_str())).map(Into::into).collect();
    let src = Source::open(tx, &q.source, &asked, if q.measure.agg == Agg::CountDistinct { None } else { q.measure.field.as_deref() }).await?; let filter = src.meant(filter);
    let week_start = org(tx).await?.week_start;
    let known = |tx: &Tx, n: &str| src.field(tx, n).ok_or_else(|| Error::Bad(format!("Unknown field `{n}`")));
    if q.group_by.len() > 3 { return bad("Group by at most three fields"); }

    let (mut groups, mut joins): (Vec<(String, Field, String)>, String) = Default::default();
    for (i, g) in q.group_by.iter().enumerate() {
        let (name, bucket) = match g { Group::Full { field, bucket } => (field, bucket.as_deref()), Group::Name(n) => match n.split_once(':') { Some((f, b)) if !b.is_empty() => { let f = f.to_string(); groups.push(group(&src, tx, &f, Some(b), i, &mut joins, week_start)?); continue; } _ => (n, None) } };
        groups.push(group(&src, tx, name, bucket, i, &mut joins, week_start)?);
    }
    if groups.iter().enumerate().any(|(i, g)| g.0 == "value" || groups[..i].iter().any(|h| h.0 == g.0)) { return bad("Group by each field once"); }

    let field = match (&q.measure.field, q.measure.agg) { (_, Agg::Count) => None, (Some(f), _) => Some(known(tx, f)?), (None, _) => return bad("This measure needs a field") };
    let ty = field.as_ref().map(|f| f.target.ty);
    let agg = match (q.measure.agg, ty) {
        (Agg::Count, _) => "count(*)", (Agg::CountDistinct, t) if t != Some(Ty::List) => "count(distinct m)",
        (Agg::Sum, Some(Ty::Num)) => "coalesce(sum(m), 0)", (Agg::Avg, Some(Ty::Num)) => "round(avg(m), 4)", (Agg::Median, Some(Ty::Num)) => "round((percentile_cont(0.5) within group (order by m))::numeric, 4)",
        (Agg::Min, Some(Ty::Num | Ty::Date | Ty::Datetime)) => "min(m)", (Agg::Max, Some(Ty::Num | Ty::Date | Ty::Datetime)) => "max(m)",
        _ => return bad("That measure doesn't work on this field"),
    };
    let picks: Vec<String> = groups.iter().enumerate().map(|(i, g)| format!("{} as g{i}", g.2)).chain([format!("{} as m", field.as_ref().map_or("1", |f| &f.target.expr))]).collect();
    let mut b = QueryBuilder::new(format!("with s as (select {}", picks.join(", ")));
    src.push_from(&mut b, tx, &joins, q.include_subitems);
    b.push(" and "); sqlfilter::push(&mut b, &filter, &|n| src.compared(tx, n))?; push_path(&mut b, &src, tx, &q.path, week_start)?;
    let keys: Vec<String> = (0..groups.len()).map(|i| format!("g{i}")).collect();
    b.push(format!("), a as (select {}{agg} as v from s{}) select jsonb_build_array(v{}", keys.iter().map(|k| format!("{k}, ")).collect::<String>(), if keys.is_empty() { String::new() } else { format!(" group by {}", keys.join(", ")) }, keys.iter().map(|k| format!(", {k}")).collect::<String>()));
    for (i, g) in groups.iter().enumerate() { b.push(", ").push(label_sql(tx, &g.1.label, &format!("g{i}")).unwrap_or_else(|| "null::text".into())); }
    b.push(") from a order by ");
    for s in q.sort.iter().flatten() {
        let (name, desc) = match s { Sort::Full { field, desc } => (field.as_str(), *desc), Sort::Name(n) => n.strip_prefix('-').map_or((n.as_str(), false), |n| (n, true)) };
        let col = if name == "value" { "v".to_string() } else { groups.iter().position(|g| g.0 == name).map(|i| format!("g{i}")).ok_or_else(|| Error::Bad(format!("Sort by `value` or a grouped field, not `{name}`")))? };
        b.push(format!("{col} {} nulls last, ", if desc { "desc" } else { "asc" }));
    }
    // Without a sort, periods run in time order and everything else by size.
    if q.sort.as_ref().is_none_or(Vec::is_empty) { for (i, g) in groups.iter().enumerate() { if matches!(g.1.target.ty, Ty::Date | Ty::Datetime) { b.push(format!("g{i} nulls last, ")); } } b.push("v desc nulls last, "); }
    b.push(keys.iter().map(|k| format!("{k} nulls last, ")).collect::<String>()).push("1 limit "); b.push_bind(q.limit.unwrap_or(1000).clamp(1, 5000));
    let found: Vec<Value> = b.build_query_scalar().fetch_all(&mut *tx.c).await?;

    let n = groups.len();
    let rows: Vec<Value> = found.into_iter().map(|mut r| {
        let mut m = Map::new();
        for (i, g) in groups.iter().enumerate() {
            m.insert(g.0.clone(), r[1 + i].take());
            if !matches!(g.1.label, Label::None) { m.insert(format!("{}_label", g.0), r[1 + n + i].take()); decorate(&mut m, &g.0, &g.1.label); }
        }
        m.insert("value".into(), r[0].take()); Value::Object(m)
    }).collect();
    let mut columns: Vec<Value> = groups.iter().map(|g| { let mut c = json!({"key": g.0, "label": g.1.name}); if let Some(f) = g.1.format { c["format"] = f.into(); } c }).collect();
    let (label, format) = match (&field, q.measure.agg) { (None, _) => ("Count".to_string(), "number"), (Some(f), Agg::CountDistinct) => (format!("Distinct {}", f.name.to_lowercase()), "number"), (Some(f), a) => (format!("{} {}", match a { Agg::Sum => "Total", Agg::Avg => "Average", Agg::Min => "Lowest", Agg::Max => "Highest", _ => "Median" }, f.name.to_lowercase()), f.format.unwrap_or("number")) };
    columns.push(json!({"key": "value", "label": label, "format": format}));
    Ok(json!({"columns": columns, "rows": rows}))
}

/// Narrows to the groups that were opened, compared the same way they were formed.
pub fn push_path(b: &mut QueryBuilder<'_, sqlx::Postgres>, src: &Source, tx: &Tx, path: &[Step], week_start: i32) -> Result<()> {
    for s in path {
        let f = src.field(tx, &s.field).ok_or_else(|| Error::Bad(format!("Unknown field `{}`", s.field)))?.target;
        let v = match &s.value { Value::Null => None, Value::String(v) => Some(v.clone()), Value::Object(_) | Value::Array(_) => return bad("Open one group at a time"), v => Some(v.to_string()) };
        match (f.ty, v) {
            (Ty::List, None) => { b.push(format!(" and coalesce({}, '[]') = '[]'", f.expr)); }
            (Ty::List, Some(v)) => { b.push(format!(" and coalesce({}, '[]') ? ", f.expr)).push_bind(v); }
            (Ty::Num, v) => { b.push(format!(" and {} is not distinct from ", f.expr)).push_bind(v).push("::numeric"); }
            (ty, v) => { b.push(format!(" and ({})::text is not distinct from ", bucketed(&f.expr, ty, s.bucket.as_deref(), week_start)?)).push_bind(v).push("::text"); }
        }
    }
    Ok(())
}

/// (output key, field, SQL). List fields are unfolded, so a row with two people counts once for each of them.
fn group(src: &Source, tx: &Tx, name: &str, bucket: Option<&str>, i: usize, joins: &mut String, week_start: i32) -> Result<(String, Field, String)> {
    let f = src.field(tx, name).ok_or_else(|| Error::Bad(format!("Unknown field `{name}`")))?;
    let sql = if f.target.ty == Ty::List { joins.push_str(&format!(" left join lateral jsonb_array_elements_text(coalesce({}, '[]')) u{i}(x) on true", f.target.expr)); format!("u{i}.x") } else { bucketed(&f.target.expr, f.target.ty, bucket, week_start)? };
    Ok((name.to_string(), f, sql))
}
