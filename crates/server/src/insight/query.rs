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
    let (label, format) = match (&field, q.measure.agg) { (None, _) => ("Count".to_string(), "number"), (Some(f), Agg::CountDistinct) => (format!("Distinct {}", f.name.to_lowercase()), "number"), (Some(f), a) => (format!("{} {}", match a { Agg::Sum => "Total", Agg::Avg => "Average", Agg::Min => "Lowest", Agg::Max => "Highest", _ => "Median" }, if f.format == Some("minutes") { "time".to_string() } else { f.name.to_lowercase() }), f.format.unwrap_or("number")) };
    columns.push(json!({"key": "value", "label": label, "format": format}));
    Ok(json!({"columns": columns, "rows": rows}))
}

const ROUND: [f64; 4] = [1.0, 2.0, 2.5, 5.0];
/// Even steps from below the lowest to above the highest: (start, width, how many). Whole numbers get whole steps, minutes get steps of a clock.
fn steps(lo: f64, hi: f64, want: i64, whole: bool, minutes: bool) -> (f64, f64, i64) {
    let raw = ((hi - lo) / want as f64).max(1e-9); let mut w = if minutes { [5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 240.0, 480.0, 960.0, 2400.0].into_iter().find(|s| *s >= raw).unwrap_or((raw / 2400.0).ceil() * 2400.0) } else { let p = 10f64.powf(raw.log10().floor()); ROUND.iter().map(|r| r * p).find(|s| *s >= raw * 0.999).unwrap_or(10.0 * p) };
    if whole { w = w.ceil().max(1.0); } let start = (lo / w).floor() * w; (start, w, ((hi - start) / w).floor() as i64 + 1)
}
/// How single values are spread: how many fall into each step, or per group the lowest, the middle half and the highest.
pub async fn spread(tx: &mut Tx, q: &Query, histogram: bool, bins: Option<i64>) -> Result<Value> {
    let filter = Filter::parse(&q.filter).map_err(Error::Bad)?; let name = q.measure.field.as_deref().ok_or_else(|| Error::Bad("Choose the number whose values to spread out".into()))?; let by = if histogram { None } else { q.group_by.first().map(|g| match g { Group::Full { field, bucket } => (field.clone(), bucket.clone()), Group::Name(n) => match n.split_once(':') { Some((f, b)) => (f.into(), Some(b.into())), None => (n.clone(), None) } }) };
    let asked: Vec<String> = [Some(name.to_string()), by.as_ref().map(|b| b.0.clone())].into_iter().flatten().chain(matching::fields(&filter).into_iter().map(String::from)).chain(q.path.iter().map(|s| s.field.clone())).collect();
    let src = Source::open(tx, &q.source, &asked, Some(name)).await?; let filter = src.meant(filter); let week = org(tx).await?.week_start; let f = src.field(tx, name).ok_or_else(|| Error::Bad(format!("Unknown field `{name}`")))?; if f.target.ty != Ty::Num { return bad(format!("`{name}` isn't a number, so its values can't be spread out")); }
    let mut joins = String::new(); let g = match &by { Some((n, b)) => Some(group(&src, tx, n, b.as_deref(), 0, &mut joins, week)?), None => None };
    let base = |tx: &Tx| -> Result<QueryBuilder<'static, sqlx::Postgres>> { let mut s = QueryBuilder::new(format!("with s as (select ({})::text as g0, ({})::float8 as m", g.as_ref().map_or("null", |g| g.2.as_str()), f.target.expr)); src.push_from(&mut s, tx, &joins, q.include_subitems); s.push(" and "); sqlfilter::push(&mut s, &filter, &|n| src.compared(tx, n))?; push_path(&mut s, &src, tx, &q.path, week)?; s.push("), v as (select * from s where m is not null)"); Ok(s) };
    let mut s = base(tx)?; s.push(", q as (select g0, percentile_cont(array[0.25, 0.5, 0.75]) within group (order by m) as p, count(*) as n, avg(m) as a, min(m) as lo, max(m) as hi, bool_and(m = trunc(m)) as whole from v group by g0) ");
    let format = f.format.unwrap_or("number"); let t = super::look::tidy; let n = super::look::num;
    if !histogram {
        s.push("select jsonb_build_array(q.g0, ").push(g.as_ref().and_then(|g| label_sql(tx, &g.1.label, "q.g0")).unwrap_or_else(|| "null::text".into())).push(", p[1], p[2], p[3], n, a, min(m) filter (where m >= p[1] - 1.5 * (p[3] - p[1])), max(m) filter (where m <= p[3] + 1.5 * (p[3] - p[1])), count(*) filter (where m < p[1] - 1.5 * (p[3] - p[1]) or m > p[3] + 1.5 * (p[3] - p[1])), lo, hi) from q join v on v.g0 is not distinct from q.g0 group by q.g0, p, n, a, lo, hi order by ").push(if by.as_ref().is_some_and(|b| b.1.is_some()) { "q.g0" } else { "p[2] desc" }).push(" limit 200");
        let found: Vec<Value> = s.build_query_scalar().fetch_all(&mut *tx.c).await?; let key = by.map(|b| b.0).unwrap_or_else(|| "all".into());
        let rows: Vec<Value> = found.into_iter().map(|mut r| { let mut m = Map::new(); m.insert(key.clone(), r[0].take()); if let Some(g) = g.as_ref().filter(|g| !matches!(g.1.label, Label::None)) { m.insert(format!("{key}_label"), r[1].take()); decorate(&mut m, &key, &g.1.label); } for (i, k) in [(7, "low"), (2, "q1"), (3, "value"), (4, "q3"), (8, "high"), (6, "average"), (5, "count"), (9, "outside"), (10, "lowest"), (11, "highest")] { m.insert(k.into(), t(n(&r[i]))); } Value::Object(m) }).collect();
        let mut columns = vec![json!({"key": key, "label": g.map_or("All".to_string(), |g| g.1.name)})]; columns.extend([("low", "Usual low"), ("q1", "Lower quarter"), ("value", "Middle"), ("q3", "Upper quarter"), ("high", "Usual high"), ("average", "Average")].map(|(k, l)| json!({"key": k, "label": l, "format": format}))); columns.extend([("count", "Values"), ("outside", "Far outside")].map(|(k, l)| json!({"key": k, "label": l, "format": "number"})));
        return Ok(json!({"columns": columns, "rows": rows, "of": f.name}));
    }
    s.push("select to_jsonb(q) from q"); let q: Value = s.build_query_scalar().fetch_optional(&mut *tx.c).await?.unwrap_or_default();
    let columns = json!([{"key": "from", "label": format!("{} from", f.name), "format": format}, {"key": "to", "label": "Up to", "format": format}, {"key": "value", "label": "Count", "format": "number"}]);
    if q.is_null() { return Ok(json!({"columns": columns, "rows": [], "of": f.name})); }
    let (lo, hi, count) = (n(&q["lo"]), n(&q["hi"]), n(&q["n"])); let want = bins.unwrap_or(((count.log2().ceil() as i64) + 1).clamp(6, 20)); let (start, w, many) = if lo == hi { (lo, 1.0, 1) } else { steps(lo, hi, want, q["whole"] == true, format == "minutes") };
    let many = many.clamp(1, 200); let mut s = base(tx)?; s.push(" select least(greatest(floor((m - ").push_bind(start).push(") / ").push_bind(w).push(" + 1e-9), 0), ").push_bind(many - 1).push(")::bigint, count(*) from v group by 1"); let found: Vec<(i64, i64)> = s.build_query_as().fetch_all(&mut *tx.c).await?;
    let mut each = vec![0i64; many as usize]; for (i, c) in found { each[i as usize] = c; }
    let rows: Vec<Value> = each.iter().enumerate().map(|(i, c)| json!({"from": t(start + w * i as f64), "to": t(start + w * (i + 1) as f64), "value": c})).collect();
    Ok(json!({"columns": columns, "rows": rows, "of": f.name, "field": name, "spread": {"count": count as i64, "lowest": t(lo), "highest": t(hi), "average": t(n(&q["a"])), "q1": t(n(&q["p"][0])), "middle": t(n(&q["p"][1])), "q3": t(n(&q["p"][2])), "format": format}}))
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

#[cfg(test)]
mod tests {
    #[test] fn steps_are_round() { for ((lo, hi, n, whole, min), want) in [((0.0, 97.0, 10, false, false), (0.0, 10.0, 10)), ((1.0, 6.0, 8, true, false), (1.0, 1.0, 6)), ((-3.0, 12.0, 6, false, false), (-5.0, 2.5, 7)), ((15.0, 480.0, 8, true, true), (0.0, 60.0, 9))] { assert_eq!(super::steps(lo, hi, n, whole, min), want, "{lo} {hi}"); } }
}
