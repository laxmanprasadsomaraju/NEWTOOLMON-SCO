//! What stands behind a figure: its definition, the filters, how many rows, up to when, and the records themselves.
//! Asked for with `evidence`, worked out with the same question and the same rights as the figure, so both always agree.
//! Nothing is stored: `id` names the question, `fingerprint` the answer, and `recheck` asks again.
use super::{catalogue::{self, Catalogue, Table, table_name}, find::line, uses};
use crate::{ctx::Tx, error::{Error, Result}, insight::{fields::{Source, humanise}, query::{self, Agg, Group, Measure, Query}}, platform, sqlfilter};
use chrono::{DateTime, Datelike, Days, Months, NaiveDate, Utc};
use keystead_core::{caps::{Access, Module}, filter::Filter, registry};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::QueryBuilder;
use uuid::Uuid;

const SHOWN: i64 = 10;
const GROUPS: usize = 200;
fn hash(p: &str, v: &str) -> String { format!("{p}{}", &hex::encode(Sha256::digest(v.as_bytes()))[..16]) }

/// What is being shown: a plain question, a metric or a saved report. `title` and `path` lead back to it.
pub struct About<'a> { pub kind: &'static str, pub title: String, pub metric: Option<&'a str>, /** `(method, path, body)` that gives the same answer again. */ pub again: (&'static str, String, Value) }

/// The day a period begins and ends, from what the query groups by.
fn period(v: &str, bucket: &str) -> Option<(NaiveDate, NaiveDate)> {
    let first: NaiveDate = match bucket { "month" => format!("{v}-01").parse().ok()?, "year" => format!("{v}-01-01").parse().ok()?, "quarter" => { let (y, q) = v.split_once("-Q")?; NaiveDate::from_ymd_opt(y.parse().ok()?, q.parse::<u32>().ok()? * 3 - 2, 1)? } _ => v.parse().ok()? };
    let next = match bucket { "month" => first.checked_add_months(Months::new(1))?, "quarter" => first.checked_add_months(Months::new(3))?, "year" => NaiveDate::from_ymd_opt(first.year() + 1, 1, 1)?, "week" => first.checked_add_days(Days::new(7))?, _ => first.succ_opt()? };
    Some((first, next))
}
fn both(a: &Value, b: Vec<Value>) -> Value { let mut l: Vec<Value> = if a.as_object().is_some_and(|m| !m.is_empty()) { vec![a.clone()] } else { vec![] }; l.extend(b); match l.len() { 0 => json!({}), 1 => l.remove(0), _ => json!({"and": l}) } }

/// Where the records behind a filter can be read.
fn records_at(source: &str, filter: &Value) -> Value {
    match source.strip_prefix("board:") { Some(b) => json!({"method": "POST", "path": format!("/boards/{b}/items/query"), "body": {"filter": filter}}), None if source == "tasks" => Value::Null, None => json!({"method": "GET", "path": format!("/{source}"), "query": {"filter": filter.to_string()}}) }
}
type Behind = (i64, Option<DateTime<Utc>>, Vec<(Uuid, Option<String>, Option<Uuid>)>);
async fn behind(tx: &mut Tx, q: &Query) -> Result<Behind> {
    let filter = Filter::parse(&q.filter).map_err(Error::Bad)?; let used: Vec<String> = keystead_core::matching::fields(&filter).into_iter().map(Into::into).chain(q.path.iter().map(|s| s.field.clone())).collect(); let src = Source::open(tx, &q.source, &used, None).await?; let filter = src.meant(filter); let week_start = crate::business::util::org(tx).await?.week_start; let items = q.source == "tasks" || q.source.starts_with("board:");
    let title = if items { "t.name".to_string() } else { registry::get(&q.source).map_or("null".into(), |r| format!("t.{}::text", r.title)) };
    let mut b = QueryBuilder::new(format!("with s as materialized (select t.id, {title} as title, {} as board, t.updated_at", if items { "t.board_id" } else { "null::uuid" })); src.push_from(&mut b, tx, "", q.include_subitems); b.push(" and "); sqlfilter::push(&mut b, &filter, &|n| src.compared(tx, n))?; query::push_path(&mut b, &src, tx, &q.path, week_start)?;
    b.push(format!(") select (select count(*) from s), (select max(updated_at) from s), coalesce((select jsonb_agg(jsonb_build_array(id, title, board)) from (select * from s order by updated_at desc, id limit {SHOWN}) x), '[]')"));
    let (n, at, l): (i64, Option<DateTime<Utc>>, Value) = b.build_query_as().fetch_one(&mut *tx.c).await?; Ok((n, at, serde_json::from_value(l).unwrap_or_default()))
}
async fn open(tx: &mut Tx) -> Result<Option<Catalogue>> { if tx.who.can(Module::Ontology, Access::Read) { Ok(Some(Catalogue::load(tx).await?)) } else { Ok(None) } }

pub async fn of_query(tx: &mut Tx, q: &Query, result: &Value, a: About<'_>) -> Result<Value> {
    let c = open(tx).await?; let (rows, fresh, sample) = behind(tx, q).await?; let (now, tz, currency): (DateTime<Utc>, String, String) = sqlx::query_as("select now(), timezone, base_currency from orgs where id = cur_org()").fetch_one(&mut *tx.c).await?;
    let blank = Table { name: if q.source.starts_with("board:") { "Items".into() } else { table_name(&q.source) }, at: q.source.clone(), ..Default::default() }; let t = c.as_ref().and_then(|c| c.tables.iter().find(|t| t.source.as_deref() == Some(&q.source))).unwrap_or(&blank);
    let metric = a.metric.and_then(|k| c.as_ref()?.metric(k)); let format = metric.map_or_else(|| result["columns"].as_array().and_then(|c| c.last()).and_then(|c| c["format"].as_str()).unwrap_or("number").to_string(), |m| m.format.clone());
    let agg = match q.measure.agg { Agg::Count => "count", Agg::Sum => "sum", Agg::Avg => "avg", Agg::Min => "min", Agg::Max => "max", Agg::Median => "median", Agg::CountDistinct => "count_distinct" };
    let org = c.as_ref().map(|c| c.org.clone()).unwrap_or_else(|| catalogue::Basics { name: String::new(), currency: currency.clone(), timezone: tz.clone(), week_starts: "", working_days: vec![], hours_per_day: 0.0, today: String::new(), first_day: 1 });
    let mut v = json!({"id": hash("ev_", &format!("{}{}{}{}", tx.who.org, a.again.0, a.again.1, a.again.2)), "fingerprint": hash("", &result["rows"].to_string()), "kind": a.kind, "title": a.title,
        "definition": line(&catalogue::define(t, &json!({"agg": agg, "field": q.measure.field}), &q.filter, &format, &org)), "filters": line(&catalogue::say(t, &q.filter)), "filter": q.filter, "source": q.source, "source_name": t.name,
        "rows": rows, "as_of": now, "fresh_at": fresh, "timezone": tz, "currency": currency,
        "records": {"total": rows, "shown": sample.into_iter().map(|(id, title, board)| json!({"id": id, "title": title, "url": platform::path_of(registry::get(&q.source).map_or("item", |r| r.singular), id, board)})).collect::<Vec<_>>(), "all": records_at(&q.source, &q.filter)},
        "recheck": {"method": a.again.0, "path": a.again.1, "body": a.again.2}});
    if let Some(m) = metric { v["about"] = json!(m.about); v["certified"] = m.certified.clone().unwrap_or_default(); v["metric"] = m.key.clone().into(); v["url"] = format!("/context?tab=metrics&metric={}", m.key).into(); } else if c.is_some() && !t.kind.is_empty() { v["url"] = format!("/context?ref={}", t.at).into(); }
    let grouped: Vec<(String, Option<String>)> = q.group_by.iter().map(|g| match g { Group::Full { field, bucket } => (field.clone(), bucket.clone()), Group::Name(n) => match n.split_once(':') { Some((f, b)) if !b.is_empty() => (f.into(), Some(b.into())), _ => (n.clone(), None) } }).collect();
    let mut looked: Vec<String> = q.measure.field.iter().cloned().chain(uses::filter_fields(&q.filter)).chain(grouped.iter().map(|g| g.0.clone())).map(|f| format!("{}.{}", t.at, catalogue::plain(&f))).collect(); looked.push(t.at.clone()); if let Some(k) = a.metric { looked.push(format!("metric:{k}")); } looked.push("org".into());
    v["rules"] = c.iter().flat_map(|c| &c.notes).filter(|n| matches!(n.kind.as_str(), "rule" | "caution") && looked.contains(&n.about)).take(20).map(|n| { let mut r = json!({"kind": n.kind, "text": line(&n.body), "about": n.about_name}); if n.unconfirmed() { r["unconfirmed"] = true.into(); } r }).collect();
    if grouped.is_empty() { return Ok(v); }
    // Every line of a grouped answer gets its own filter and count, so each can be cited by itself.
    let counts = query::run(tx, &Query { measure: Measure { agg: Agg::Count, field: None }, limit: Some(5000), sort: None, ..q.clone() }).await?;
    let same = |a: &Value, b: &Value| grouped.iter().all(|(k, _)| a[k] == b[k]); let mut out = vec![];
    for r in result["rows"].as_array().into_iter().flatten().take(GROUPS) {
        let parts = grouped.iter().map(|(k, b)| { let x = &r[k]; let dated = x.as_str().filter(|_| b.is_some() || t.fields.iter().any(|f| f.key == catalogue::plain(k) && matches!(f.raw.as_str(), "date" | "datetime" | "timeline" | "week")) || k.ends_with("_at")).and_then(|v| period(v, b.as_deref().unwrap_or("day")));
            match dated { Some((a, z)) => json!({"and": [{"field": k, "op": "gte", "value": a}, {"field": k, "op": "lt", "value": z}]}), None if x.is_null() => json!({"field": k, "op": "empty"}), None => { let list = t.fields.iter().any(|f| f.key == catalogue::plain(k) && matches!(f.raw.as_str(), "people" | "tags" | "relation" | "record" | "refs")); json!({"field": k, "op": if list { "contains" } else { "eq" }, "value": x}) } } }).collect();
        let mut at = Map::new(); for (k, _) in &grouped { at.insert(k.clone(), r[k].clone()); if !r[format!("{k}_label")].is_null() { at.insert(format!("{k}_label"), r[format!("{k}_label")].clone()); } }
        out.push(json!({"id": hash("ev_", &format!("{}{}{}", v["id"], json!(at), "")), "group": at, "value": r["value"], "filter": both(&q.filter, parts), "rows": counts["rows"].as_array().into_iter().flatten().find(|c| same(c, r)).map(|c| c["value"].clone())}));
    }
    v["groups"] = json!(out); if result["rows"].as_array().is_some_and(|r| r.len() > GROUPS) { v["groups_shortened"] = true.into(); } Ok(v)
}

/// A built-in report is worked out from several tables at once. It names them, how fresh each is, and the choices made.
pub async fn of_report(tx: &mut Tx, name: &str, title: &str, result: &Value, a: About<'_>) -> Result<Value> {
    let (now, tz, currency): (DateTime<Utc>, String, String) = sqlx::query_as("select now(), timezone, base_currency from orgs where id = cur_org()").fetch_one(&mut *tx.c).await?; let c = open(tx).await?; let mut from = vec![];
    for t in uses::report_tables(name) { if !crate::insight::ontology::readable(tx, t) { continue; } let q = Query { source: t.to_string(), measure: Measure { agg: Agg::Count, field: None }, group_by: vec![], filter: json!({}), limit: None, sort: None, include_subitems: false, path: vec![] }; let (rows, fresh, _) = behind(tx, &q).await?; from.push(json!({"source": t, "name": table_name(t), "rows": rows, "fresh_at": fresh, "all": records_at(t, &json!({}))})); }
    let span = match (result["from"].as_str(), result["to"].as_str()) { (Some(a), Some(z)) => format!(", {a} to {z}"), _ => String::new() }; let cols: Vec<&str> = result["columns"].as_array().into_iter().flatten().filter_map(|c| c["label"].as_str()).collect();
    let tables: Vec<String> = uses::report_tables(name).iter().map(|s| s.to_string()).collect();
    Ok(json!({"id": hash("ev_", &format!("{}{}{}{}", tx.who.org, a.again.0, a.again.1, a.again.2)), "fingerprint": hash("", &result["rows"].to_string()), "kind": a.kind, "title": a.title, "report": name, "definition": format!("{title}{span}. {} Columns: {}.", result["how"].as_str().unwrap_or_default(), cols.join(", ")), "sources": from, "rows": result["rows"].as_array().map_or(0, Vec::len), "as_of": now, "fresh_at": from.iter().filter_map(|f| f["fresh_at"].as_str()).max(), "timezone": tz, "currency": currency,
        "rules": c.iter().flat_map(|c| &c.notes).filter(|n| matches!(n.kind.as_str(), "rule" | "caution") && (n.about == "org" || tables.iter().any(|t| n.about == *t || n.about.starts_with(&format!("{t}."))))).take(20).map(|n| json!({"kind": n.kind, "text": line(&n.body), "about": n.about_name})).collect::<Vec<_>>(),
        "recheck": {"method": a.again.0, "path": a.again.1, "body": a.again.2}}))
}
/// A title for a question nobody named.
pub fn titled(q: &Query) -> String { let s = if q.source.starts_with("board:") { "items".into() } else { table_name(&q.source).to_lowercase() }; match (&q.measure.field, q.measure.agg) { (_, Agg::Count) | (None, _) => format!("Number of {s}"), (Some(f), a) => format!("{} of {s}: {a:?}", humanise(f)).replace("CountDistinct", "different values").replace("Sum", "total").replace("Avg", "average").replace("Median", "median").replace("Min", "lowest").replace("Max", "highest") } }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn periods() { let d = |s: &str| s.parse::<NaiveDate>().unwrap(); for (v, b, a, z) in [("2026-12", "month", "2026-12-01", "2027-01-01"), ("2026-Q4", "quarter", "2026-10-01", "2027-01-01"), ("2026", "year", "2026-01-01", "2027-01-01"), ("2026-12-21", "week", "2026-12-21", "2026-12-28"), ("2026-12-31", "day", "2026-12-31", "2027-01-01")] { assert_eq!(period(v, b), Some((d(a), d(z))), "{v}"); } }
}
