//! Named, reusable measures. A metric is a stored query, so it obeys the asker's permissions, not its author's.
use super::query::{Group, Measure, Query, run};
use crate::{business::util::*, context::evidence, ctx::{App, Ctx, Tx}, error::{Error, Result, bad, field, not_found}};
use axum::{Json, Router, extract::{Path, Query as Params}, routing::get};
use chrono::NaiveDate;
use keystead_core::caps::{Access, Module};
use serde::Deserialize;
use serde_json::{Value, json};

pub fn routes() -> Router<App> { Router::new().route("/metrics/{key}/value", get(value_h)) }

/// `measure` is `{agg, field?, date_field?}`; `date_field` is what `from` and `to` apply to.
pub async fn before_write(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    if text(b, "key").is_some_and(|k| !slug(k)) { return field("key", "Use lower-case letters, digits and underscores"); }
    if !["source", "measure", "dimensions", "filter"].iter().any(|k| changes(b, old, k)) { return Ok(()); }
    // Running it is the check: whatever would fail later fails now.
    let get = |k: &str| after(b, old, k).clone();
    let (source, measure, filter) = (get("source").as_str().unwrap_or_default().to_string(), get("measure"), get("filter"));
    let m: Measure = serde_json::from_value(measure.clone()).map_err(|_| Error::Field { field: "measure".into(), message: "Use {agg, field, date_field}".into() })?;
    let dims: Vec<String> = serde_json::from_value(get("dimensions")).unwrap_or_default();
    if dims.len() > 12 { return field("dimensions", "Use at most 12 dimensions"); }
    let named = |f: &'static str| move |e: Error| match e { Error::Bad(m) => Error::Field { field: f.into(), message: m }, e => e };
    let q = |group: Vec<Group>| Query { source: source.clone(), measure: m.clone(), group_by: group, filter: filter.clone(), limit: Some(1), sort: None, include_subitems: false, path: vec![] };
    run(tx, &q(vec![])).await.map_err(named("measure"))?;
    for d in dims.into_iter().chain(measure["date_field"].as_str().map(|d| format!("{d}:month"))) { run(tx, &q(vec![Group::Name(d)])).await.map_err(named("dimensions"))?; }
    Ok(())
}
pub fn slug(k: &str) -> bool { !k.is_empty() && k.len() <= 63 && k.starts_with(|c: char| c.is_ascii_lowercase()) && k.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') }

#[derive(Deserialize)] struct Q { group_by: Option<String>, from: Option<NaiveDate>, to: Option<NaiveDate>, #[serde(default)] evidence: bool }
async fn value_h(ctx: Ctx, Path(key): Path<String>, Params(p): Params<Q>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Ontology, Access::Read)?;
    type Row = (String, String, Value, Vec<String>, Value, String);
    let (name, source, measure, dims, filter, format): Row = sqlx::query_as("select name, source, measure, dimensions, filter, format from metrics where key = $1 and deleted_at is null").bind(&key).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("metric"))?;
    let dated = measure["date_field"].as_str();
    let mut parts = if filter == json!({}) || filter.is_null() { vec![] } else { vec![filter] };
    if p.from.is_some() || p.to.is_some() {
        let Some(d) = dated else { return bad("This metric has no date to limit") };
        // Inclusive of the whole last day, also for timestamps.
        if let Some(f) = p.from { parts.push(json!({"field": d, "op": "gte", "value": f})); }
        if let Some(t) = p.to { parts.push(json!({"field": d, "op": "lt", "value": t.succ_opt().unwrap_or(t)})); }
    }
    let mut group_by = vec![];
    for g in p.group_by.iter().flat_map(|g| g.split(',')).map(str::trim).filter(|g| !g.is_empty()) {
        // `month` alone means the metric's own date, by month.
        let g = if matches!(g, "day" | "week" | "month" | "quarter" | "year") { format!("{}:{g}", dated.ok_or_else(|| Error::Bad("This metric has no date to group by".into()))?) } else { g.to_string() };
        let name = g.split(':').next().unwrap_or_default();
        if !dims.iter().any(|d| d == name) && dated != Some(name) { return bad(format!("Group this metric by {}", dims.join(", "))); }
        group_by.push(Group::Name(g));
    }
    let grouped = !group_by.is_empty();
    let m: Measure = serde_json::from_value(measure.clone()).map_err(|e| Error::Bad(format!("This metric's measure is invalid: {e}")))?;
    let q = Query { source, measure: m, group_by, filter: if parts.is_empty() { json!({}) } else { json!({"and": parts}) }, limit: None, sort: None, include_subitems: false, path: vec![] }; let mut v = run(&mut tx, &q).await?;
    if p.evidence {
        let with: String = url::form_urlencoded::Serializer::new(String::new()).extend_pairs([("group_by", p.group_by.clone()), ("from", p.from.map(|d| d.to_string())), ("to", p.to.map(|d| d.to_string()))].into_iter().filter_map(|(k, v)| Some((k, v?)))).append_pair("evidence", "true").finish();
        v["evidence"] = evidence::of_query(&mut tx, &q, &v, evidence::About { kind: "metric", title: name, metric: Some(&key), again: ("GET", format!("/metrics/{key}/value?{with}"), Value::Null) }).await?;
    }
    if !grouped { let mut o = json!({"key": key, "value": v["rows"][0]["value"], "format": format}); if p.evidence { o["evidence"] = v["evidence"].take(); } return Ok(Json(o)); }
    if let Some(c) = v["columns"].as_array_mut().and_then(|c| c.last_mut()) { c["format"] = format.into(); }
    Ok(Json(v))
}

/// A metric's name and what it is now, as the caller sees it.
pub async fn current(tx: &mut Tx, key: &str) -> Result<(String, Value)> {
    tx.who.need(Module::Ontology, Access::Read)?;
    let (name, source, measure, filter): (String, String, Value, Value) = sqlx::query_as("select name, source, measure, filter from metrics where key = $1 and deleted_at is null").bind(key).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("metric"))?;
    let measure: Measure = serde_json::from_value(measure).map_err(|e| Error::Bad(format!("This metric's measure is invalid: {e}")))?;
    let mut v = run(tx, &Query { source, measure, group_by: vec![], filter: if filter.is_null() { json!({}) } else { filter }, limit: None, sort: None, include_subitems: false, path: vec![] }).await?;
    Ok((name, v["rows"][0]["value"].take()))
}
/// Metrics every organisation starts with.
pub async fn seed(tx: &mut Tx) -> Result<()> {
    let issued = json!({"and": [{"field": "kind", "op": "in", "value": ["invoice", "prepayment_invoice", "credit_note"]}, {"field": "status", "op": "not_in", "value": ["draft", "pending_approval", "approved", "void"]}]});
    let open = json!({"and": [{"field": "closed_at", "op": "empty"}]});
    let won = json!({"and": [{"field": "closed_at", "op": "not_empty"}, {"field": "probability", "op": "eq", "value": 100}]});
    let lost = json!({"and": [{"field": "closed_at", "op": "not_empty"}, {"field": "probability", "op": "eq", "value": 0}]});
    let real = |extra: Vec<Value>| { let mut v = vec![json!({"field": "status", "op": "ne", "value": "planned"})]; v.extend(extra); json!({"and": v}) };
    let deal_dims: &[&str] = &["owner_id", "company_id", "stage_id", "source"]; let time_dims: &[&str] = &["user_id", "project_id", "company_id", "work_type_id"]; let doc_dims: &[&str] = &["company_id", "project_id", "owner_id", "kind"];
    type M<'a> = (&'a str, &'a str, &'a str, &'a str, Value, &'a [&'a str], Value, &'a str, &'a [&'a str]);
    let all: Vec<M> = vec![
        ("open_deals", "Open deals", "Deals that are neither won nor lost", "deals", json!({"agg": "count", "date_field": "expected_close"}), deal_dims, open.clone(), "number", &["opportunities", "pipeline count"]),
        ("pipeline_value", "Pipeline value", "Total value of open deals", "deals", json!({"agg": "sum", "field": "value_base", "date_field": "expected_close"}), deal_dims, open, "money", &["open pipeline"]),
        ("won_value", "Won value", "Value of deals won, by closing date", "deals", json!({"agg": "sum", "field": "value_base", "date_field": "closed_at"}), deal_dims, won.clone(), "money", &["sales", "bookings"]),
        ("won_deals", "Deals won", "Number of deals won, by closing date", "deals", json!({"agg": "count", "date_field": "closed_at"}), deal_dims, won.clone(), "number", &["new business"]),
        ("lost_deals", "Deals lost", "Number of deals lost, by closing date", "deals", json!({"agg": "count", "date_field": "closed_at"}), deal_dims, lost, "number", &[]),
        ("average_deal", "Average deal", "Average value of deals won", "deals", json!({"agg": "avg", "field": "value_base", "date_field": "closed_at"}), deal_dims, won, "money", &["deal size"]),
        ("active_clients", "Clients", "Companies that are clients", "companies", json!({"agg": "count", "date_field": "created_at"}), &["owner_id", "industry"], json!({"field": "kind", "op": "eq", "value": "client"}), "number", &["customers", "accounts"]),
        ("invoiced", "Invoiced", "Net amount of issued invoices less credit notes", "documents", json!({"agg": "sum", "field": "subtotal_base", "date_field": "issue_date"}), doc_dims, issued.clone(), "money", &["billings", "turnover"]),
        ("receivables", "Receivables", "What clients still owe, including tax", "documents", json!({"agg": "sum", "field": "balance_base", "date_field": "due_date"}), doc_dims, issued.clone(), "money", &["outstanding", "accounts receivable", "debtors"]),
        ("overdue_receivables", "Overdue receivables", "Unpaid invoices past their due date", "documents", json!({"agg": "sum", "field": "balance_base", "date_field": "due_date"}), doc_dims, json!({"and": [issued, {"field": "kind", "op": "ne", "value": "credit_note"}, {"field": "balance_base", "op": "gt", "value": 0}, {"field": "due_date", "op": "within", "value": "overdue"}]}), "money", &["late payments"]),
        ("quotes_accepted", "Accepted quotes", "Net value of accepted quotes", "documents", json!({"agg": "sum", "field": "subtotal_base", "date_field": "issue_date"}), doc_dims, json!({"and": [{"field": "kind", "op": "eq", "value": "quote"}, {"field": "status", "op": "in", "value": ["accepted", "closed"]}]}), "money", &["orders won"]),
        ("supplier_bills", "Supplier bills", "Net amount of bills received", "documents", json!({"agg": "sum", "field": "subtotal_base", "date_field": "issue_date"}), &["company_id", "project_id"], json!({"and": [{"field": "kind", "op": "eq", "value": "bill"}, {"field": "status", "op": "in", "value": ["received", "partially_paid", "paid", "overdue"]}]}), "money", &["purchases"]),
        ("expenses", "Expenses", "Expenses that were not rejected, before tax", "expenses", json!({"agg": "sum", "field": "amount_base", "date_field": "date"}), &["project_id", "user_id", "category", "supplier_id"], json!({"field": "status", "op": "in", "value": ["submitted", "approved", "reimbursed"]}), "money", &["spend"]),
        ("minutes_tracked", "Time tracked", "All time recorded", "time_entries", json!({"agg": "sum", "field": "minutes", "date_field": "date"}), time_dims, real(vec![]), "minutes", &["hours", "hours worked"]),
        ("billable_minutes", "Billable time", "Recorded time that can be billed", "time_entries", json!({"agg": "sum", "field": "minutes", "date_field": "date"}), time_dims, real(vec![json!({"field": "billable", "op": "eq", "value": true})]), "minutes", &["billable hours"]),
        ("active_projects", "Active projects", "Projects under way", "projects", json!({"agg": "count", "date_field": "start_date"}), &["company_id", "manager_id", "health", "billing"], json!({"field": "status", "op": "eq", "value": "active"}), "number", &["live projects"]),
        ("overdue_projects", "Overdue projects", "Unfinished projects past their due date", "projects", json!({"agg": "count", "date_field": "due_date"}), &["company_id", "manager_id", "health"], json!({"and": [{"field": "status", "op": "in", "value": ["planned", "active", "on_hold"]}, {"field": "due_date", "op": "within", "value": "overdue"}]}), "number", &["late projects"]),
        ("open_risks", "Open risks", "Risks and issues not yet closed", "risks", json!({"agg": "count", "date_field": "due_date"}), &["project_id", "owner_id", "kind", "severity"], json!({"field": "status", "op": "ne", "value": "closed"}), "number", &["issues"]),
    ];
    for (key, name, description, source, measure, dims, filter, format, synonyms) in all {
        sqlx::query("insert into metrics (key, name, description, source, measure, dimensions, filter, format, synonyms, certified) values ($1,$2,$3,$4,$5,$6,$7,$8,$9,true)").bind(key).bind(name).bind(description).bind(source).bind(measure).bind(dims).bind(filter).bind(format).bind(synonyms).execute(&mut *tx.c).await?;
    }
    Ok(())
}
