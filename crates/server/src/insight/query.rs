//! `POST /query`: figures grouped up to three ways, or plain rows, over any resource or board and what its records link to.
//! Field names are looked up in a whitelist of SQL expressions and values are always bound.
use super::{formulas::{self, Def}, drill::{Table, page}, fields::{Field, Label, Source, decorate, label_sql}};
use crate::{business::util::org, context::evidence, ctx::{App, Ctx, Tx}, error::{Error, Result, bad}, sqlfilter::{self, Target, Ty}};
use axum::{Json, Router, routing::post};
use keystead_core::{filter::Filter, matching};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::QueryBuilder;

pub fn routes() -> Router<App> { Router::new().route("/query", post(query_h)) }

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq)] #[serde(rename_all = "snake_case")] pub enum Agg { #[default] Count, Sum, Avg, Min, Max, Median, CountDistinct, /** A formula that adds up by itself. */ Formula }
impl Agg {
    pub fn key(self) -> &'static str { match self { Agg::Count => "count", Agg::Sum => "sum", Agg::Avg => "avg", Agg::Min => "min", Agg::Max => "max", Agg::Median => "median", Agg::CountDistinct => "count_distinct", Agg::Formula => "formula" } }
    fn of(k: &str) -> Option<Agg> { serde_json::from_value(json!(k)).ok() }
}
#[derive(Debug, Clone, Default, Deserialize)] pub struct Measure { pub agg: Agg, #[serde(default)] pub field: Option<String> }
/// Names shown instead of values, in this report only: `{"won": "Signed"}`. Nothing at all is written as `""`.
pub type Names = Map<String, Value>;
/// One thing shown. Without `agg` it is the field itself, and once something is grouped its sum, or how many have it.
#[derive(Debug, Clone, Default, Deserialize)] #[serde(from = "Said")]
pub struct Shown { pub agg: Option<Agg>, pub field: Option<String>, pub label: Option<String>, pub format: Option<String>, pub names: Names }
#[derive(Deserialize)] #[serde(untagged)] enum Said { Short(String), Full { #[serde(default)] agg: Option<Agg>, #[serde(default)] field: Option<String>, #[serde(default)] label: Option<String>, #[serde(default)] format: Option<String>, #[serde(default)] names: Option<Names> } }
impl From<Said> for Shown {
    fn from(s: Said) -> Shown {
        match s {
            Said::Full { agg, field, label, format, names } => { let some = |s: Option<String>| s.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()); Shown { agg, field: some(field), label: some(label), format: some(format), names: names.unwrap_or_default() } }
            // `sum:minutes`, `count`, or a field by itself.
            Said::Short(t) => match t.split_once(':').and_then(|(a, f)| Some((Agg::of(a)?, f))) { Some((a, f)) => Shown { agg: Some(a), field: Some(f.into()), ..Default::default() }, None if t == "count" => Shown { agg: Some(Agg::Count), ..Default::default() }, None => Shown { field: Some(t), ..Default::default() } },
        }
    }
}
#[derive(Debug, Clone, Deserialize)] #[serde(untagged)] pub enum Group { Full { field: String, #[serde(default)] bucket: Option<String>, #[serde(default)] label: Option<String>, #[serde(default)] names: Option<Names> }, Name(String) }
impl Group {
    /// The field and the period it is grouped by.
    pub fn parts(&self) -> (&str, Option<&str>) { match self { Group::Full { field, bucket, .. } => (field, bucket.as_deref()), Group::Name(n) => match n.split_once(':') { Some((f, b)) => (f, Some(b).filter(|b| !b.is_empty())), None => (n, None) } } }
    fn label(&self) -> Option<&str> { match self { Group::Full { label, .. } => label.as_deref().map(str::trim).filter(|l| !l.is_empty()), _ => None } }
    fn names(&self) -> Option<&Names> { match self { Group::Full { names, .. } => names.as_ref().filter(|n| !n.is_empty()), _ => None } }
}
/// `{field, desc, empty: "first" | "last"}`, or in short `-value` and `-value:first`.
/// A list, or one text as in the records behind a figure: `-value,name`.
fn sorts<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<Vec<Sort>>, D::Error> {
    #[derive(Deserialize)] #[serde(untagged)] enum Either { Text(String), List(Vec<Sort>) }
    Ok(Option::<Either>::deserialize(d)?.map(|e| match e { Either::List(l) => l, Either::Text(t) => t.split(',').map(str::trim).filter(|x| !x.is_empty()).map(|x| Sort::Name(x.into())).collect() }))
}
#[derive(Debug, Clone, Deserialize)] #[serde(untagged)] pub enum Sort { Full { field: String, #[serde(default)] desc: bool, #[serde(default)] empty: Option<Empty> }, Name(String) }
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)] #[serde(rename_all = "snake_case")] pub enum Empty { First, Last }
impl Sort {
    /// (field, largest first, empty ones first).
    pub fn parts(&self) -> (&str, bool, bool) {
        match self { Sort::Full { field, desc, empty } => (field, *desc, *empty == Some(Empty::First)), Sort::Name(n) => { let (n, desc) = n.strip_prefix('-').map_or((n.as_str(), false), |n| (n, true)); match n.strip_suffix(":first") { Some(n) => (n, desc, true), None => (n.strip_suffix(":last").unwrap_or(n), desc, false) } } }
    }
    fn short(&self) -> String { let (f, desc, first) = self.parts(); format!("{}{f}{}", if desc { "-" } else { "" }, if first { ":first" } else { "" }) }
}
pub fn order(desc: bool, first: bool) -> &'static str { match (desc, first) { (true, true) => "desc nulls first", (true, _) => "desc nulls last", (_, true) => "asc nulls first", _ => "asc nulls last" } }
/// One opened group: rows where the field, or its period, has exactly this value.
#[derive(Debug, Clone, Deserialize)] pub struct Step { #[serde(alias = "by")] pub field: String, #[serde(default)] pub bucket: Option<String>, #[serde(default)] pub value: Value }
#[derive(Debug, Clone, Default, Deserialize)] #[serde(try_from = "Raw")]
pub struct Query {
    pub source: String, /** The first figure, for everything that knows one. */ pub measure: Measure, /** What is shown, in order. Empty: just `measure`, answered as before there were several. */ pub measures: Vec<Shown>,
    pub group_by: Vec<Group>, pub filter: Value, /** A filter on what comes out: `sum:minutes` over 100. */ pub having: Value, pub limit: Option<i64>, pub sort: Option<Vec<Sort>>, pub include_subitems: bool, /** Also a line per outer group, and one for everything. */ pub subtotals: bool, /** Groups already opened, see `drill.rs`. */ pub path: Vec<Step>, /** Formulas of this question, asked for as `formula.<key>`. */ pub formulas: Vec<Def>,
}
#[derive(Deserialize)]
struct Raw { source: String, #[serde(default)] measure: Option<Measure>, #[serde(default)] measures: Option<Vec<Shown>>, #[serde(default)] group_by: Vec<Group>, #[serde(default)] filter: Value, #[serde(default)] having: Value, #[serde(default)] limit: Option<i64>, #[serde(default, deserialize_with = "sorts")] sort: Option<Vec<Sort>>, #[serde(default)] include_subitems: bool, #[serde(default)] subtotals: bool, #[serde(default)] path: Vec<Step>, #[serde(default)] formulas: Option<Vec<Def>> }
impl TryFrom<Raw> for Query {
    type Error = String;
    fn try_from(r: Raw) -> std::result::Result<Query, String> {
        let formulas = r.formulas.unwrap_or_default(); formulas::sound(&formulas)?; let measures = r.measures.unwrap_or_default(); if measures.len() > MOST { return Err(format!("Show at most {MOST} fields")); }
        let measure = match measures.first() { Some(m) => Measure { agg: m.agg.unwrap_or_default(), field: m.field.clone() }, None => r.measure.ok_or("missing field `measure`")? };
        Ok(Query { source: r.source, measure, measures, group_by: r.group_by, filter: r.filter, having: r.having, limit: r.limit, sort: r.sort, include_subitems: r.include_subitems, subtotals: r.subtotals, path: r.path, formulas })
    }
}
const MOST: usize = 40;
impl Query {
    /// Rows as they are: nothing grouped and nothing added up.
    pub fn plain(&self) -> bool { !self.measures.is_empty() && self.group_by.is_empty() && self.measures.iter().all(|m| m.agg.is_none()) }
    /// Every field it names, and the ones whose numbers it needs.
    pub fn asked(&self, filter: &Filter) -> (Vec<String>, Vec<String>) {
        let own = [self.measure.field.clone()]; let shown: Vec<(Option<Agg>, &String)> = if self.measures.is_empty() { own.iter().flatten().map(|f| (Some(self.measure.agg), f)).collect() } else { self.measures.iter().filter_map(|m| Some((m.agg, m.field.as_ref()?))).collect() };
        let sums = shown.iter().filter(|s| s.0.is_some_and(|a| !matches!(a, Agg::CountDistinct | Agg::Formula))).map(|s| s.1.clone()).collect();
        let sorted: Vec<String> = if self.plain() { self.sort.iter().flatten().map(|s| s.parts().0.to_string()).collect() } else { vec![] };
        (self.group_by.iter().map(|g| g.parts().0).chain(shown.iter().map(|s| s.1.as_str())).chain(matching::fields(filter)).chain(self.path.iter().map(|s| s.field.as_str())).map(String::from).chain(sorted).collect(), sums)
    }
    /// With every formula that adds up by itself marked as one, because it is never shown per record.
    pub async fn ready(&self, tx: &mut Tx) -> Result<Query> {
        let mut q = self.clone(); let names: Vec<String> = q.measures.iter().filter_map(|m| m.field.clone()).chain(q.measure.field.clone()).filter(|n| n.starts_with(formulas::WITHIN)).collect(); if names.is_empty() { return Ok(q); }
        let set = formulas::gather(tx, &q.source, &names, &q.formulas, false).await?; let fits = |n: &str, a: Option<Agg>| match a { None | Some(Agg::Formula) => Ok(()), Some(a) => bad(format!("`{n}` is worked out on totals already, so it can't be measured with {}", a.key())) };
        for m in &mut q.measures { if let Some(n) = m.field.clone().filter(|n| set.total(n)) { fits(&n, m.agg)?; m.agg = Some(Agg::Formula); } }
        if let Some(m) = q.measures.first() { q.measure.agg = m.agg.unwrap_or_default(); } else if let Some(n) = q.measure.field.clone().filter(|n| set.total(n)) { fits(&n, Some(q.measure.agg).filter(|a| *a != Agg::Count))?; q.measure.agg = Agg::Formula; } Ok(q)
    }
    /// The same question with every `agg` said.
    pub async fn settled(&self, tx: &mut Tx) -> Result<Query> {
        let mut q = self.ready(tx).await?; if q.plain() || q.measures.iter().all(|m| m.agg.is_some()) { return Ok(q); }
        let names: Vec<String> = q.measures.iter().filter_map(|m| m.field.clone()).collect(); let src = Source::open_with(tx, &q.source, &names, &[], &q.formulas).await?;
        for m in q.measures.iter_mut().filter(|m| m.agg.is_none()) { let Some(n) = &m.field else { m.agg = Some(Agg::Count); continue }; let f = src.field(tx, n).ok_or_else(|| Error::Bad(format!("Unknown field `{n}`")))?; m.agg = Some(match f.target.ty { Ty::Num if f.format == Some("percent") => Agg::Avg, Ty::Num => Agg::Sum, _ => Agg::Count }); }
        if let Some(m) = q.measures.first() { q.measure = Measure { agg: m.agg.unwrap_or_default(), field: m.field.clone() }; } Ok(q)
    }
}
/// What a figure is called in the answer: `value`, `value_2`, `value_3`.
pub fn key(i: usize) -> String { if i == 0 { "value".into() } else { format!("value_{}", i + 1) } }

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

/// One figure, ready to be asked for.
struct Figure { shown: Shown, /** What it needs of each record, as `m0`, or `m0_0`, `m0_1`. */ picks: Vec<(String, String)>, sql: String, ty: Ty, label: String, format: String }
impl Figure {
    /// `old`: asked for as `measure`, where a count is of records whatever field stands beside it.
    fn new(src: &Source, tx: &Tx, m: Shown, i: usize, old: bool, lits: &mut Vec<String>) -> Result<Figure> {
        if m.agg == Some(Agg::Formula) { let n = m.field.as_deref().unwrap_or_default(); let (name, f, picks) = src.worked.over(tx, src, n, &format!("m{i}"), lits)?; return Ok(Figure { label: m.label.clone().unwrap_or(name), format: m.format.clone().unwrap_or_else(|| f.format.unwrap_or("text").into()), picks: picks.into_iter().enumerate().map(|(k, p)| (format!("m{i}_{k}"), p)).collect(), sql: f.target.expr, ty: f.target.ty, shown: m }); }
        let agg = m.agg.unwrap_or_default(); let field = match (&m.field, agg) { (_, Agg::Count) if old => None, (Some(f), _) => Some(src.field(tx, f).ok_or_else(|| Error::Bad(format!("Unknown field `{f}`")))?), (None, Agg::Count) => None, (None, _) => return bad("This measure needs a field") };
        if agg == Agg::Sum && let (Some(n), Some(f)) = (&m.field, &field) && n.starts_with(formulas::WITHIN) && f.format == Some("percent") { return bad(format!("Percentages can't be added up. Use the average of `{n}`, or a formula that divides totals")); }
        let (ty, v) = (field.as_ref().map(|f| f.target.ty), format!("m{i}"));
        let (sql, out) = match (agg, ty) {
            (Agg::Count, None) => ("count(*)".to_string(), Ty::Num), (Agg::Count, Some(Ty::List)) => (format!("count(*) filter (where coalesce({v}, '[]'::jsonb) <> '[]'::jsonb)"), Ty::Num), (Agg::Count, Some(Ty::Text)) => (format!("count(nullif({v}, ''))"), Ty::Num), (Agg::Count, Some(Ty::Bool)) => (format!("count(*) filter (where {v})"), Ty::Num), (Agg::Count, _) => (format!("count({v})"), Ty::Num),
            (Agg::CountDistinct, t) if t != Some(Ty::List) => (format!("count(distinct {v})"), Ty::Num),
            (Agg::Sum, Some(Ty::Num)) => (format!("coalesce(sum({v}), 0)"), Ty::Num), (Agg::Avg, Some(Ty::Num)) => (format!("round(avg({v}), 4)"), Ty::Num), (Agg::Median, Some(Ty::Num)) => (format!("round((percentile_cont(0.5) within group (order by {v}))::numeric, 4)"), Ty::Num),
            (Agg::Min, Some(t @ (Ty::Num | Ty::Date | Ty::Datetime))) => (format!("min({v})"), t), (Agg::Max, Some(t @ (Ty::Num | Ty::Date | Ty::Datetime))) => (format!("max({v})"), t),
            _ if old => return bad("That measure doesn't work on this field"), _ => return bad(format!("`{}` can't be measured with {}", m.field.as_deref().unwrap_or_default(), agg.key())),
        };
        let (label, format) = match (&field, agg) { (None, _) => ("Count".to_string(), "number"), (Some(f), Agg::Count) => (format!("{} filled in", f.name), "number"), (Some(f), Agg::CountDistinct) => (format!("Distinct {}", f.name.to_lowercase()), "number"), (Some(f), Agg::Sum) if !old && f.name.to_lowercase().starts_with("total") => (f.name.clone(), f.format.unwrap_or("number")), (Some(f), a) => (format!("{} {}", match a { Agg::Sum => "Total", Agg::Avg => "Average", Agg::Min => "Lowest", Agg::Max => "Highest", Agg::Formula => "", _ => "Median" }, if f.format == Some("minutes") { "time".to_string() } else { f.name.to_lowercase() }), f.format.unwrap_or("number")) };
        Ok(Figure { label: m.label.clone().unwrap_or(label), format: m.format.clone().unwrap_or_else(|| format.into()), shown: m, picks: vec![(v, field.map_or("1".into(), |f| f.target.expr))], sql, ty: out })
    }
    fn is(&self, name: &str) -> bool { let agg = self.shown.agg.unwrap_or_default().key(); match &self.shown.field { Some(f) => name.split_once(':') == Some((agg, f)), None => name == agg } }
}
/// Puts the reader's own word in place of a value's.
fn rename(m: &mut Map<String, Value>, key: &str, names: &Names) { let k = match &m[key] { Value::Null => String::new(), Value::String(s) => s.clone(), v => v.to_string() }; if let Some(n) = names.get(&k).and_then(Value::as_str).filter(|n| !n.trim().is_empty()) { m.insert(format!("{key}_label"), n.into()); } }

pub async fn run(tx: &mut Tx, q: &Query) -> Result<Value> {
    let q = &q.ready(tx).await?; if q.plain() { return rows(tx, q).await; }
    let q = &q.settled(tx).await?;
    let filter = Filter::parse(&q.filter).map_err(Error::Bad)?; let (asked, sums) = q.asked(&filter); let having = Filter::parse(&q.having).map_err(Error::Bad)?;
    let src = Source::open_with(tx, &q.source, &asked, &sums, &q.formulas).await?; let filter = src.meant(filter);
    let week_start = org(tx).await?.week_start;
    if q.group_by.len() > 3 { return bad("Group by at most three fields"); }

    let (mut groups, mut joins): (Vec<(String, Field, String)>, String) = Default::default();
    for (i, g) in q.group_by.iter().enumerate() { let (name, bucket) = g.parts(); groups.push(group(&src, tx, name, bucket, i, &mut joins, week_start)?); }
    let old = q.measures.is_empty(); let shown = if old { vec![Shown { agg: Some(q.measure.agg), field: q.measure.field.clone(), ..Default::default() }] } else { q.measures.clone() };
    let mut lits: Vec<String> = vec![]; let mut size = 0; let figures: Vec<Figure> = shown.into_iter().enumerate().map(|(i, m)| { let f = Figure::new(&src, tx, m, i, old, &mut lits)?; size += f.sql.len() + f.picks.iter().map(|p| p.1.len()).sum::<usize>(); sqlfilter::room(size)?; Ok(f) }).collect::<Result<_>>()?;
    if groups.iter().enumerate().any(|(i, g)| g.0 == "value" || groups[..i].iter().any(|h| h.0 == g.0)) { return bad("Group by each field once"); }
    // A figure by its place, by what it is, or by its field when only one is of that field.
    let figure = |n: &str| (0..figures.len()).find(|i| key(*i) == n).or_else(|| figures.iter().position(|f| f.is(n))).or_else(|| { let mut l = figures.iter().enumerate().filter(|f| f.1.shown.field.as_deref() == Some(n)); match (l.next(), l.next()) { (Some(f), None) => Some(f.0), _ => None } });

    let picks: Vec<String> = groups.iter().enumerate().map(|(i, g)| format!("{} as g{i}", g.2)).chain(figures.iter().flat_map(|f| f.picks.iter().map(|(c, e)| format!("{e} as {c}")))).collect();
    let keys: Vec<String> = (0..groups.len()).map(|i| format!("g{i}")).collect(); let vals: Vec<String> = figures.iter().enumerate().map(|(i, f)| format!("{} as v{i}", f.sql)).collect(); let n = groups.len();
    let base = |tx: &Tx, only: &str| -> Result<QueryBuilder<'static, sqlx::Postgres>> {
        let mut b = QueryBuilder::new("with "); if !lits.is_empty() { b.push("fq as materialized (select ").push_bind(lits.clone()).push("::text[] as v), "); }
        // Without groups, and with a formula that needs nothing of the records, nothing is picked.
        b.push(format!("s as {only}(select {}", if picks.is_empty() { "1 as one".into() } else { picks.join(", ") })); src.push_from(&mut b, tx, &joins, q.include_subitems);
        b.push(" and "); sqlfilter::push(&mut b, &filter, &|n| src.compared(tx, n))?; push_path(&mut b, &src, tx, &q.path, week_start)?;
        b.push(format!("), a as (select {} from s{})", keys.iter().chain(&vals).cloned().collect::<Vec<_>>().join(", "), if keys.is_empty() { String::new() } else { format!(" group by {}", keys.join(", ")) })); sqlfilter::room(b.sql().len())?; Ok(b)
    };
    let cut = having != Filter::ALL;
    let kept = |b: &mut QueryBuilder<'static, sqlx::Postgres>, tx: &Tx| -> Result<()> {
        // Periods and unfolded lists are text by now.
        let plain = |i: usize| if matches!(groups[i].1.target.ty, Ty::List | Ty::Date | Ty::Datetime) { Ty::Text } else { groups[i].1.target.ty };
        if cut { b.push(" where "); sqlfilter::push(b, &having, &|n| groups.iter().position(|g| g.0 == n).map(|i| Target { expr: format!("g{i}"), ty: plain(i) }).or_else(|| figure(n).map(|i| Target { expr: format!("v{i}"), ty: figures[i].ty })))?; }
        b.push(" order by ");
        for s in q.sort.iter().flatten() {
            let (name, desc, first) = s.parts();
            let col = match (groups.iter().position(|g| g.0 == name), figure(name)) { (Some(i), _) => label_sql(tx, &groups[i].1.label, &format!("g{i}")).unwrap_or_else(|| format!("g{i}")), (_, Some(i)) => format!("v{i}"), _ => return bad(format!("Sort by `value` or a grouped field, not `{name}`")) };
            b.push(format!("{col} {}, ", order(desc, first)));
        }
        // Without a sort, periods run in time order and everything else by size.
        if q.sort.as_ref().is_none_or(Vec::is_empty) { for (i, g) in groups.iter().enumerate() { if matches!(g.1.target.ty, Ty::Date | Ty::Datetime) { b.push(format!("g{i} nulls last, ")); } } b.push("v0 desc nulls last, "); }
        b.push(keys.iter().map(|k| format!("{k} nulls last, ")).collect::<String>()).push("1 limit "); b.push_bind(q.limit.unwrap_or(1000).clamp(1, 5000)); Ok(())
    };
    let f = figures.len(); let each: Vec<String> = (0..f).map(|i| format!("v{i}")).collect();
    let mut b = base(tx, "")?; b.push(format!(" select jsonb_build_array({}", each.iter().chain(&keys).cloned().collect::<Vec<_>>().join(", ")));
    for (i, g) in groups.iter().enumerate() { b.push(", ").push(label_sql(tx, &g.1.label, &format!("g{i}")).unwrap_or_else(|| "null::text".into())); }
    b.push(") from a"); kept(&mut b, tx)?;
    let found: Vec<Value> = b.build_query_scalar().fetch_all(&mut *tx.c).await?;

    let rows: Vec<Value> = found.into_iter().map(|mut r| {
        let mut m = Map::new();
        for (i, g) in groups.iter().enumerate() {
            m.insert(g.0.clone(), r[f + i].take());
            if !matches!(g.1.label, Label::None) { m.insert(format!("{}_label", g.0), r[f + n + i].take()); decorate(&mut m, &g.0, &g.1.label); }
            if let Some(names) = q.group_by[i].names() { rename(&mut m, &g.0, names); }
        }
        for i in 0..f { m.insert(key(i), r[i].take()); } Value::Object(m)
    }).collect();
    let mut columns: Vec<Value> = groups.iter().zip(&q.group_by).map(|(g, said)| { let mut c = json!({"key": g.0, "label": said.label().unwrap_or(&g.1.name)}); if let Some(f) = g.1.format { c["format"] = f.into(); } c }).collect();
    columns.extend(figures.iter().enumerate().map(|(i, f)| { let mut c = json!({"key": key(i), "label": f.label, "format": f.format}); if !old { c["agg"] = f.shown.agg.unwrap_or_default().key().into(); if let Some(n) = &f.shown.field { c["field"] = n.as_str().into(); } } c }));
    let mut out = json!({"columns": columns, "rows": rows}); if !q.subtotals || n == 0 { return Ok(out); }

    // Worked out from the records of the lines shown, because an average of averages would be wrong.
    let full = out["rows"].as_array().is_some_and(|r| r.len() as i64 >= q.limit.unwrap_or(1000).clamp(1, 5000)); let some = cut || full; let mut b = base(tx, if some { "materialized " } else { "" })?;
    let from = if some { b.push(", k as (select * from a"); kept(&mut b, tx)?; let same = |t: &str| format!("jsonb_build_array({})", (0..n).map(|i| format!("{t}.g{i}")).collect::<Vec<_>>().join(", ")); b.push(format!("), u as (select s.* from s join k on {} = {})", same("s"), same("k"))); "u" } else { "s" };
    let sets = (0..n).map(|l| format!("({})", keys[..l].join(", "))).collect::<Vec<_>>().join(", "); let known = &keys[..n - 1];
    // How many of the groups a line is about. The last one never is.
    let level = if known.is_empty() { "0".into() } else { format!("{} - ({})", n - 1, known.iter().map(|k| format!("grouping({k})")).collect::<Vec<_>>().join(" + ")) };
    b.push(format!(", z as (select {level} as l, {} from {from} group by grouping sets ({sets})) select jsonb_build_array(l, {}) from z order by l", known.iter().chain(&vals).cloned().collect::<Vec<_>>().join(", "), known.iter().chain(&each).cloned().collect::<Vec<_>>().join(", ")));
    let lines: Vec<Value> = b.build_query_scalar().fetch_all(&mut *tx.c).await?; let rows = out["rows"].as_array().cloned().unwrap_or_default();
    out["subtotals"] = lines.into_iter().map(|mut r| {
        let l = r[0].as_u64().unwrap_or(0) as usize; let mut m = Map::from_iter([("_level".to_string(), json!(l))]);
        for (i, g) in groups.iter().take(l).enumerate() { let v = r[1 + i].take(); for part in ["label", "color"] { let k = format!("{}_{part}", g.0); if let Some(x) = rows.iter().find(|r| r[&g.0] == v).map(|r| &r[&k]).filter(|x| !x.is_null()) { m.insert(k, x.clone()); } } m.insert(g.0.clone(), v); }
        for i in 0..f { m.insert(key(i), r[n + i].take()); } Value::Object(m)
    }).collect(); Ok(out)
}
/// Rows as they are, with the columns that were chosen: `{columns, rows, count}`, each row with the record it opens.
async fn rows(tx: &mut Tx, q: &Query) -> Result<Value> {
    let filter = Filter::parse(&q.filter).map_err(Error::Bad)?; if Filter::parse(&q.having).map_err(Error::Bad)? != Filter::ALL { return bad("`having` filters figures. Without any, use `filter`"); }
    let src = Source::open_with(tx, &q.source, &q.asked(&filter).0, &[], &q.formulas).await?; let filter = src.meant(filter); let week = org(tx).await?.week_start; let mut fields: Vec<(String, Field)> = vec![]; let mut size = 0;
    for m in &q.measures { let n = m.field.as_deref().ok_or_else(|| Error::Bad("Name the field to show".into()))?; if fields.iter().any(|f| f.0 == n) { return bad(format!("`{n}` is shown twice")); } let mut f = src.field(tx, n).ok_or_else(|| Error::Bad(format!("Unknown field `{n}`")))?; if let Some(l) = &m.label { f.name = l.clone(); } size += f.target.expr.len(); sqlfilter::room(size)?; fields.push((n.into(), f)); }
    let shown: Vec<String> = fields.iter().map(|f| f.0.clone()).collect(); let sort: Vec<String> = q.sort.iter().flatten().map(Sort::short).collect();
    for n in q.sort.iter().flatten().map(|s| s.parts().0) { if !fields.iter().any(|f| f.0 == n) { let f = src.field(tx, n).ok_or_else(|| Error::Bad(format!("Unknown field `{n}`")))?; fields.push((n.into(), f)); } }
    fields.push(("created_at".into(), src.field(tx, "created_at").ok_or_else(|| Error::Bad("Unknown field `created_at`".into()))?));
    let t = Table { fields, preset: shown.clone(), amounts: vec![], record: (format!("'{}'", src.record()), "t.id".into()), sort: "-created_at" };
    let ask = super::drill::Ask { columns: shown, sort: Some(sort.join(",")), limit: Some(q.limit.unwrap_or(1000)), most: 5000, ..Default::default() };
    let (mut rows, count, mut columns) = page(tx, &t, &ask, &|b, tx| { src.push_from(b, tx, "", q.include_subitems); b.push(" and "); sqlfilter::push(b, &filter, &|n| src.compared(tx, n))?; push_path(b, &src, tx, &q.path, week) }).await?;
    for (m, c) in q.measures.iter().zip(&mut columns) { if let Some(f) = &m.format { c["format"] = json!(f); }
    if !m.names.is_empty() { let n = m.field.as_deref().unwrap_or_default(); for r in rows.iter_mut().filter_map(Value::as_object_mut) { rename(r, n, &m.names); } } }
    Ok(json!({"columns": columns, "rows": rows, "count": count, "plain": true}))
}

const ROUND: [f64; 4] = [1.0, 2.0, 2.5, 5.0];
/// Even steps from below the lowest to above the highest: (start, width, how many). Whole numbers get whole steps, minutes get steps of a clock.
fn steps(lo: f64, hi: f64, want: i64, whole: bool, minutes: bool) -> (f64, f64, i64) {
    let raw = ((hi - lo) / want as f64).max(1e-9); let mut w = if minutes { [5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 240.0, 480.0, 960.0, 2400.0].into_iter().find(|s| *s >= raw).unwrap_or((raw / 2400.0).ceil() * 2400.0) } else { let p = 10f64.powf(raw.log10().floor()); ROUND.iter().map(|r| r * p).find(|s| *s >= raw * 0.999).unwrap_or(10.0 * p) };
    if whole { w = w.ceil().max(1.0); } let start = (lo / w).floor() * w; (start, w, ((hi - start) / w).floor() as i64 + 1)
}
/// How single values are spread: how many fall into each step, or per group the lowest, the middle half and the highest.
pub async fn spread(tx: &mut Tx, q: &Query, histogram: bool, bins: Option<i64>) -> Result<Value> {
    let filter = Filter::parse(&q.filter).map_err(Error::Bad)?; let name = q.measure.field.as_deref().ok_or_else(|| Error::Bad("Choose the number whose values to spread out".into()))?; let by = if histogram { None } else { q.group_by.first().map(|g| { let (f, b) = g.parts(); (f.to_string(), b.map(String::from)) }) };
    let asked: Vec<String> = [Some(name.to_string()), by.as_ref().map(|b| b.0.clone())].into_iter().flatten().chain(matching::fields(&filter).into_iter().map(String::from)).chain(q.path.iter().map(|s| s.field.clone())).collect();
    let src = Source::open_with(tx, &q.source, &asked, &[name.to_string()], &q.formulas).await?; let filter = src.meant(filter); let week = org(tx).await?.week_start; let f = src.field(tx, name).ok_or_else(|| Error::Bad(format!("Unknown field `{name}`")))?; if f.target.ty != Ty::Num { return bad(format!("`{name}` isn't a number, so its values can't be spread out")); }
    let mut joins = String::new(); let g = match &by { Some((n, b)) => Some(group(&src, tx, n, b.as_deref(), 0, &mut joins, week)?), None => None };
    let base = |tx: &Tx| -> Result<QueryBuilder<'static, sqlx::Postgres>> { let mut s = QueryBuilder::new(format!("with s as (select ({})::text as g0, ({})::float8 as m", g.as_ref().map_or("null", |g| g.2.as_str()), f.target.expr)); src.push_from(&mut s, tx, &joins, q.include_subitems); s.push(" and "); sqlfilter::push(&mut s, &filter, &|n| src.compared(tx, n))?; push_path(&mut s, &src, tx, &q.path, week)?; s.push("), v as (select * from s where m is not null)"); sqlfilter::room(s.sql().len())?; Ok(s) };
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
        sqlfilter::room(b.sql().len())?; let f = src.field(tx, &s.field).ok_or_else(|| Error::Bad(format!("Unknown field `{}`", s.field)))?.target;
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
