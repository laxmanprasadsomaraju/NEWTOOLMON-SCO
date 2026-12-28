//! The records behind a number: any figure from `POST /query` or a built-in report, opened down to the rows it counts.
//! Always within the reader's rights, and the rows add up to the figure that was clicked.
use super::{fields::{Field, Label, Source, decorate, label_sql}, query::{self, Agg, Group, Query, Step}};
use crate::{business::util::org, ctx::{App, Ctx, Tx}, error::{Error, Result, bad, field}, sqlfilter::{self, Ty}};
use axum::{Json, Router, response::{IntoResponse, Response}, routing::post};
use keystead_core::{filter::Filter, matching};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::{Postgres, QueryBuilder};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/query/drill", post(query_h)) }

/// What to show of the records found: shared by questions and built-in reports.
#[derive(Debug, Clone, Default, Deserialize)] #[serde(default)]
pub struct Ask {
    /// The groups opened so far, outermost first.
    pub path: Vec<Step>,
    pub filter: Value, pub q: Option<String>, pub columns: Vec<String>,
    /// Comma-separated fields, `-` for largest first. `amount` is the record's share of the figure.
    pub sort: Option<String>, pub limit: Option<i64>, pub offset: Option<i64>,
    /// Opens one level instead of listing records.
    pub group_by: Option<Group>, pub format: Option<String>,
    /// Which figure was clicked when there are several: `value_2`, or `sum:minutes`.
    pub measure: Option<String>,
    /// How a report or widget keeps its records laid out. Holds wherever nothing else is asked; what the reader may not see is left out.
    pub records: Option<Value>,
    /// More rows than a page has, for what is shown whole.
    #[serde(skip)] pub most: i64,
}
#[derive(Deserialize)] struct Body { #[serde(default)] query: Option<Query>, /** The widget it was opened from: the question is worked out from there, with the dashboard's locks. */ #[serde(default)] on: Option<super::locks::On>, #[serde(flatten)] ask: Ask }

/// Rows to page through: named fields over a FROM clause that `base` writes, `where` included.
pub struct Table<'a> {
    pub fields: Vec<(String, Field)>, /** Shown when nobody chose. */ pub preset: Vec<String>,
    /// Extra figures per row: (key, label, format, SQL).
    pub amounts: Vec<(&'static str, String, &'static str, String)>,
    /// SQL for the kind and id of the record a row opens.
    pub record: (String, String), pub sort: &'a str,
}
impl Table<'_> {
    pub fn field(&self, key: &str) -> Option<&Field> { self.fields.iter().find(|f| f.0 == key).map(|f| &f.1) }
}

pub fn kind_of(f: &Field) -> &'static str { match (f.target.ty, &f.label) { (Ty::List, _) => "list", (_, Label::Options(_) | Label::Words) => "option", (Ty::Num, _) => "number", (Ty::Date | Ty::Datetime, _) => "date", (Ty::Bool, _) => "yes_no", (Ty::Uuid, Label::People) => "person", (Ty::Uuid, _) => "record", _ => "text" } }
/// How a field is described to whoever builds a question: what it is, what it can do, and its choices.
pub fn describe(key: &str, f: &Field) -> Value {
    let kind = kind_of(f); let mut v = json!({"key": key, "label": f.name, "kind": kind});
    if let Some(x) = f.format { v["format"] = x.into(); }
    v["group"] = json!(!matches!(kind, "number") && !(kind == "record" && matches!(f.label, Label::None))); v["sum"] = json!(kind == "number"); if key.starts_with(super::formulas::WITHIN) { v["formula"] = json!(true); }
    match &f.label { Label::Row(t) => v["of"] = json!(t), Label::People => v["of"] = json!("users"), Label::Options(o) => v["options"] = Value::Array(o.as_array().into_iter().flatten().map(|o| json!({"value": o["id"], "label": o["label"], "color": o["color"]})).collect()), _ => {} }
    v
}
/// Text the reader typed, looked for in every field that holds text.
fn searching(fields: &[(String, Field)], q: Option<&str>) -> Value {
    match q.map(str::trim).filter(|q| !q.is_empty()) { None => json!({}), Some(q) => json!({"or": fields.iter().filter(|(_, f)| f.target.ty == Ty::Text && !matches!(f.label, Label::Options(_))).map(|(k, _)| json!({"field": k, "op": "contains", "value": q})).collect::<Vec<_>>()}) }
}
pub fn both(a: &Value, b: &Value) -> Value { let some = |v: &Value| v.as_object().is_some_and(|m| !m.is_empty()); match (some(a), some(b)) { (true, true) => json!({"and": [a, b]}), (true, _) => a.clone(), (_, true) => b.clone(), _ => json!({}) } }
/// The reader's own filter and search as one.
pub fn narrowed(fields: &[(String, Field)], ask: &Ask) -> Result<Value> {
    if !(ask.filter.is_null() || ask.filter.is_object()) { return field("filter", "Send the filter as an object"); }
    Ok(both(&ask.filter, &searching(fields, ask.q.as_deref())))
}

/// One page of rows as objects, with labels, `amount`s and `_record`. `base` pushes everything from FROM on.
pub async fn page(tx: &mut Tx, t: &Table<'_>, ask: &Ask, base: &(dyn Fn(&mut QueryBuilder<'_, Postgres>, &Tx) -> Result<()> + Sync)) -> Result<(Vec<Value>, i64, Vec<Value>)> {
    let csv = ask.format.as_deref() == Some("csv");
    let names: Vec<&String> = if ask.columns.is_empty() { t.preset.iter().filter(|c| t.field(c).is_some()).collect() } else { ask.columns.iter().filter(|c| !t.amounts.iter().any(|a| a.0 == *c)).collect() };
    if names.len() > 40 { return field("columns", "Choose at most 40 columns"); }
    let mut cols = vec![]; for n in names { cols.push((n, t.field(n).ok_or_else(|| Error::Field { field: "columns".into(), message: format!("Unknown field `{n}`") })?)); }
    let shown = |tx: &Tx, f: &Field| if f.target.ty == Ty::List { label_sql(tx, &f.label, "e.v").map(|l| format!("(select string_agg({l}, ', ') from jsonb_array_elements_text(coalesce({}, '[]')) e(v))", f.target.expr)) } else { label_sql(tx, &f.label, &f.target.expr) };
    let mut parts = vec![format!("to_jsonb({}::text)", t.record.0), format!("to_jsonb({}::text)", t.record.1)];
    parts.extend(t.amounts.iter().map(|a| format!("to_jsonb({})", a.3)));
    for (_, f) in &cols { parts.push(format!("to_jsonb({})", f.target.expr)); parts.push(shown(tx, f).map_or("null::jsonb".into(), |l| format!("to_jsonb({l})"))); }
    let select = parts.chunks(80).map(|c| format!("jsonb_build_array({})", c.join(", "))).collect::<Vec<_>>().join(" || ");

    let mut c = QueryBuilder::new("select count(*)"); base(&mut c, tx)?;
    crate::sqlfilter::room(c.sql().len())?; let count: i64 = c.build_query_scalar().fetch_one(&mut *tx.c).await?;
    let mut b = QueryBuilder::new(format!("select {select}")); base(&mut b, tx)?; b.push(" order by ");
    for s in ask.sort.as_deref().filter(|s| !s.is_empty()).unwrap_or(t.sort).split(',') {
        let s = query::Sort::Name(s.trim().into()); let (n, desc, first) = s.parts();
        let e = match (t.amounts.iter().find(|a| a.0 == n), t.field(n)) { (Some(a), _) => a.3.clone(), (_, Some(f)) => shown(tx, f).unwrap_or_else(|| f.target.expr.clone()), _ => return field("sort", format!("Unknown field `{n}`")) };
        b.push(format!("{e} {}, ", query::order(desc, first))); crate::sqlfilter::room(b.sql().len())?;
    }
    b.push(format!("{} limit ", t.record.1)); b.push_bind(ask.limit.unwrap_or(if csv { 20_000 } else { 50 }).clamp(1, if csv { 20_000 } else { ask.most.max(500) })); b.push(" offset "); b.push_bind(ask.offset.unwrap_or(0).max(0));
    let found: Vec<Value> = b.build_query_scalar().fetch_all(&mut *tx.c).await?;
    let n = t.amounts.len();
    let rows = found.into_iter().map(|mut r| {
        let mut m = Map::new();
        m.insert("_record".into(), if r[1].is_null() || r[0].is_null() { Value::Null } else { json!({"type": r[0].take(), "id": r[1].take()}) });
        for (i, a) in t.amounts.iter().enumerate() { m.insert(a.0.into(), r[2 + i].take()); }
        for (i, (k, f)) in cols.iter().enumerate() {
            m.insert(k.to_string(), r[2 + n + 2 * i].take()); let l = r[3 + n + 2 * i].take();
            if !l.is_null() { m.insert(format!("{k}_label"), l); }
            if f.target.ty == Ty::List { if let Label::Options(o) = &f.label { let of = |v: &Value| o.as_array().into_iter().flatten().find(|o| o["id"] == *v).map_or(v.clone(), |o| o["label"].clone()); let l = m[*k].as_array().into_iter().flatten().filter_map(|v| of(v).as_str().map(String::from)).collect::<Vec<_>>().join(", "); m.insert(format!("{k}_label"), l.into()); } }
            else if !m[*k].is_null() && !matches!(f.label, Label::None) { decorate(&mut m, k, &f.label); }
        }
        Value::Object(m)
    }).collect();
    let mut columns: Vec<Value> = cols.iter().map(|(k, f)| { let mut v = describe(k, f); v.as_object_mut().unwrap().remove("options"); v }).collect();
    columns.extend(t.amounts.iter().map(|a| json!({"key": a.0, "label": a.1, "kind": "number", "format": a.2, "sum": true})));
    Ok((rows, count, columns))
}

/// Turns the answer into a spreadsheet when that is what was asked for.
pub fn answer(v: Value, ask: &Ask, name: &str) -> Result<Response> {
    match ask.format.as_deref() {
        None | Some("json") => Ok(Json(v).into_response()),
        Some("csv") => {
            let label = |r: &Value, k: &str| { let l = &r[format!("{k}_label")]; if l.is_null() { if r[k].as_array().is_some_and(Vec::is_empty) { Value::Null } else { r[k].clone() } } else { l.clone() } };
            let rows: Vec<Value> = v["rows"].as_array().into_iter().flatten().map(|r| Value::Object(v["columns"].as_array().into_iter().flatten().filter_map(|c| c["key"].as_str()).map(|k| (k.to_string(), label(r, k))).collect())).collect();
            Ok(crate::business::reports::csv_response(name, &json!({"columns": v["columns"], "rows": rows})))
        }
        _ => field("format", "Use json or csv"),
    }
}

/// Everything that can be asked about the source, in the order people expect.
pub async fn fields_of(tx: &mut Tx, src: &Source) -> Result<Vec<(String, Field)>> { let names = src.names(tx).await?; Ok(names.into_iter().filter_map(|n| src.field(tx, &n).map(|f| (n, f))).collect()) }

/// What the reader opened, in words: `[{field, label, value, value_label}]`.
async fn trail(tx: &mut Tx, src: &Source, path: &[Step]) -> Result<Vec<Value>> {
    let mut out = vec![];
    for s in path {
        let f = src.field(tx, &s.field).ok_or_else(|| Error::Bad(format!("Unknown field `{}`", s.field)))?;
        let mut m = Map::from_iter([("v".to_string(), s.value.clone())]);
        if let Some(id) = s.value.as_str().and_then(|v| v.parse::<Uuid>().ok()) && let Some(l) = label_sql(tx, &f.label, &format!("'{id}'::uuid")) { let l: Option<String> = sqlx::query_scalar(&format!("select {l}")).fetch_one(&mut *tx.c).await?; m.insert("v_label".into(), json!(l)); }
        decorate(&mut m, "v", &f.label);
        let said = m.get("v_label").filter(|l| !l.is_null()).cloned().unwrap_or_else(|| if s.value.is_null() { "Empty".into() } else { s.value.clone() });
        out.push(json!({"field": s.field, "bucket": s.bucket, "label": f.name, "value": s.value, "value_label": said}));
    }
    Ok(out)
}

/// The question with only the figure that was clicked. Plain rows have none, so theirs are counted.
fn one(q: &Query, pick: Option<&str>) -> Result<Query> {
    if q.measures.is_empty() { return Ok(q.clone()); }
    if q.plain() { return Ok(Query { measures: vec![], measure: Default::default(), sort: None, ..q.clone() }); }
    let said = |m: &query::Shown| { let a = m.agg.unwrap_or_default().key(); m.field.as_ref().map_or(a.to_string(), |f| format!("{a}:{f}")) };
    let i = match pick { None => 0, Some(p) => (0..q.measures.len()).find(|i| query::key(*i) == p || said(&q.measures[*i]) == p).ok_or_else(|| Error::Field { field: "measure".into(), message: format!("This question has no figure `{p}`") })? }; let m = q.measures[i].clone();
    Ok(Query { measure: query::Measure { agg: m.agg.unwrap_or_default(), field: m.field.clone() }, measures: vec![m], sort: None, ..q.clone() })
}
async fn query_h(ctx: Ctx, Json(b): Json<Body>) -> Result<Response> { let mut tx = ctx.tx().await?; let q = match (&b.on, b.query) { (Some(on), _) => serde_json::from_value(super::locks::asked(&mut tx, on).await?["query"].take()).map_err(|_| Error::Bad("This widget opens as a business report. Ask for /reports/{name}/drill".into()))?, (None, Some(q)) => q, _ => return field("query", "Say which question, or in `on` which widget of a dashboard") }; let v = query_drill(&mut tx, &q, &b.ask).await?; answer(v, &b.ask, "records") }

pub async fn query_drill(tx: &mut Tx, q: &Query, ask: &Ask) -> Result<Value> {
    if ask.path.len() + q.path.len() > 12 { return bad("That is as deep as it goes"); }
    let q = &one(&q.settled(tx).await?, ask.measure.as_deref())?; let mut also = q.asked(&Filter::parse(&q.filter).map_err(Error::Bad)?).0; also.extend(matching::fields(&Filter::parse(&ask.filter).map_err(Error::Bad)?).into_iter().map(String::from)); also.extend(ask.path.iter().map(|s| s.field.clone())); also.extend(ask.group_by.iter().map(|g| g.parts().0.to_string())); also.extend(ask.columns.iter().cloned()); also.extend(ask.sort.iter().flat_map(|s| s.split(',')).map(|s| query::Sort::Name(s.trim().into()).parts().0.to_string()));
    if let Some(r) = &ask.records { also.extend(super::records::Records::read("records", r)?.names()); }
    let src = Source::whole_with(tx, &q.source, &also, &q.formulas).await?; let fields = fields_of(tx, &src).await?; let ask = &super::records::laid(ask, &|n| src.field(tx, n).is_some())?; let week_start = org(tx).await?.week_start;
    let mut within = q.clone(); within.having = Value::Null; within.subtotals = false;
    // Records without the field aren't among those that have it.
    if let (Agg::Count, Some(m)) = (q.measure.agg, q.measures.first()) && let Some(n) = &m.field && let Some(f) = src.field(tx, n) { within.filter = both(&within.filter, &if f.target.ty == Ty::Bool { json!({"field": n, "op": "eq", "value": true}) } else { json!({"field": n, "op": "not_empty"}) }); } within.path.extend(ask.path.iter().cloned()); within.filter = both(&within.filter, &narrowed(&fields, ask)?); within.group_by = vec![]; within.sort = None; within.limit = None;
    let whole = query::run(tx, &within).await?; let value = whole["rows"][0]["value"].clone(); let measure = whole["columns"][0].clone();
    let trail = trail(tx, &src, &within.path).await?;
    let mut out = json!({"source": q.source, "value": value, "value_label": measure["label"], "format": measure["format"], "adds_up": matches!(q.measure.agg, Agg::Count | Agg::Sum), "trail": trail, "fields": fields.iter().map(|(k, f)| describe(k, f)).collect::<Vec<_>>()});
    if let Some(g) = &ask.group_by {
        within.group_by = vec![g.clone()]; within.limit = ask.limit.or(Some(500)); within.sort = ask.sort.as_deref().filter(|s| !s.is_empty()).map(|s| s.split(',').map(|s| query::Sort::Name(s.trim().replace("amount", "value"))).collect());
        let g = query::run(tx, &within).await?; out["count"] = json!(g["rows"].as_array().map_or(0, Vec::len)); out["rows"] = g["rows"].clone(); out["columns"] = g["columns"].clone(); return Ok(out);
    }
    let amount = match &q.measure.field { Some(f) if !matches!(q.measure.agg, Agg::Count | Agg::Formula) => { let f = src.field(tx, f).ok_or_else(|| Error::Bad(format!("Unknown field `{f}`")))?; Some((f.name.clone(), f.format.unwrap_or("number"), f.target.expr, f.target.ty)) } _ => None };
    let title = src.title();
    let mut preset = vec![title.to_string()];
    for s in within.path.iter().map(|s| &s.field) { if !preset.contains(s) { preset.push(s.clone()); } }
    let useful = |k: &str, f: &Field| !matches!(k, "id" | "created_by" | "updated_at" | "created_at" | "position" | "parent_id" | "custom") && !k.ends_with(".start") && !matches!(kind_of(f), "yes_no");
    // What a formula on totals adds up stands beside the records, so the answer can be followed.
    if q.measure.agg == Agg::Formula && let Some(n) = &q.measure.field { let set = super::formulas::gather(tx, &q.source, std::slice::from_ref(n), &q.formulas, false).await?; for r in set.refs { if preset.len() < 6 && !preset.contains(&r) && fields.iter().any(|f| f.0 == r) { preset.push(r); } } }
    for k in [super::dashboards::date_of(&fields), super::dashboards::person_of(&fields)].into_iter().flatten().filter(|k| *k != "created_at" && *k != "created_by") { if !preset.iter().any(|p| p == k) { preset.push(k.into()); } }
    for (k, f) in &fields { if preset.len() >= 7 { break; }
        if useful(k, f) && !preset.contains(k) && q.measure.field.as_ref() != Some(k) { preset.push(k.clone()); } }
    let kind = src.record();
    let t = Table { fields, preset, amounts: amount.into_iter().filter(|a| a.3 == Ty::Num).map(|a| ("amount", a.0, a.1, a.2)).collect(), record: (format!("'{kind}'"), "t.id".into()), sort: if matches!(q.measure.agg, Agg::Count | Agg::CountDistinct | Agg::Formula) || q.measure.field.is_none() { "-updated_at" } else { "-amount" } };
    let sort = if t.amounts.is_empty() && t.sort == "-amount" { "-updated_at" } else { t.sort }; let t = Table { sort, ..t };
    let filter = src.meant(Filter::parse(&within.filter).map_err(Error::Bad)?);
    let (rows, count, mut columns) = page(tx, &t, ask, &|b, tx| { src.push_from(b, tx, "", q.include_subitems); b.push(" and "); sqlfilter::push(b, &filter, &|n| src.compared(tx, n))?; query::push_path(b, &src, tx, &within.path, week_start) }).await?;
    // The amount is a field of the record, so it can be changed as that field.
    for c in columns.iter_mut().filter(|c| c["key"] == "amount") { c["field"] = json!(q.measure.field); }
    out["rows"] = json!(rows); out["count"] = json!(count); out["columns"] = json!(columns);
    Ok(out)
}
