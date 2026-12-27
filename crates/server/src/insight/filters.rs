//! Which field of a widget a filter of the dashboard goes by. The widget's own field comes first; a filter set up to follow links
//! also finds the client behind the project of an hour. Older filters don't follow links by themselves, so no figure changes.
use super::{dashboards::{self, date_of, person_of}, drill::fields_of, fields::{Field, Label, Source}};
use crate::{ctx::{App, Ctx, Tx}, error::Result};
use axum::{Json, Router, extract::Path, routing::post};
use keystead_core::registry;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/dashboards/{id}/filters/match", post(match_h)) }

/// Where a filter lands on a source: the field someone chose, or the obvious one. `None`: it doesn't apply.
pub fn lands<'a>(c: &Value, reach: &'a Value, s: &'a Map<String, Value>, src: &str, fields: &'a [(String, Field)]) -> Option<&'a str> {
    let known = |n: &'a str| fields.iter().any(|f| f.0 == n).then_some(n); let own = &reach[c["key"].as_str()?];
    if *own == json!(false) { return None; }
    if let Some(n) = own.as_str() { return known(n); }
    let said = |k: &str| s.get(k).and_then(Value::as_str);
    match c["kind"].as_str()? {
        "period" => said("date_field").or_else(|| date_of(fields)), "person" => said("person_field").or_else(|| person_of(fields)),
        "record" => { let of = c["of"].as_str()?; if src == of { return known("id").or(Some("id")); } fields.iter().find(|f| matches!(&f.1.label, Label::Row(t) if t == of)).map(|f| f.0.as_str()) }
        "choice" => { let f = c["field"].as_str()?; let on = c["source"].as_str(); if on.is_some_and(|o| o != src) { return None; } fields.iter().find(|x| x.0 == f).map(|x| x.0.as_str()) }
        _ => None,
    }
}
/// Every way from a table to the records or the field a filter is about, the shortest first, two links at most.
async fn ways(tx: &mut Tx, src: &str, c: &Value) -> Result<Vec<String>> {
    let (to, field) = match c["kind"].as_str() { Some("record") => (c["of"].as_str().unwrap_or_default().to_string(), None), Some("choice") => (c["source"].as_str().unwrap_or_default().to_string(), c["field"].as_str()), _ => return Ok(vec![]) };
    let mut out = vec![]; let mut from: Vec<Option<String>> = vec![None];
    for deep in 0..=2 {
        let mut next = vec![];
        for via in from { let (_, known) = Source::known(tx, src, via.as_deref()).await?;
            for k in known { let Some(l) = k.link else { continue }; if l == to { match field { None if deep > 0 => out.push(k.key.clone()), None => {} Some(f) => out.push(format!("{}.{f}", k.key)) } } else if deep < 2 { next.push(Some(k.key)); } } }
        if !out.is_empty() { break; } from = next;
    }
    Ok(out)
}
/// Where a filter that follows links lands when the table itself has nothing to go by.
pub async fn through(tx: &mut Tx, src: &str, c: &Value) -> Result<Option<String>> { if c["links"] != true || src.is_empty() { return Ok(None); } Ok(ways(tx, src, c).await?.into_iter().next()) }

#[derive(Deserialize, Default)] #[serde(default, deny_unknown_fields)] struct Try { filters: Option<Value> }
/// Every filter against every widget: the field it goes by, how that was found, what else would do, or why it can't apply.
async fn match_h(ctx: Ctx, Path(id): Path<Uuid>, b: Option<Json<Try>>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let (dash, widgets) = dashboards::load(&mut tx, id).await?; let list = b.and_then(|b| b.0.filters).filter(Value::is_array).or_else(|| dash["settings"]["controls"].is_array().then(|| dash["settings"]["controls"].clone())).unwrap_or_else(dashboards::usual); let mut out = vec![]; let mut shown = widgets; for w in &mut shown { super::linked::real(&mut tx, w).await?; }
    for c in list.as_array().into_iter().flatten().take(20) {
        let mut rows = vec![]; let (key, kind) = (c["key"].as_str().unwrap_or_default(), c["kind"].as_str().unwrap_or_default());
        for w in &shown {
            if super::linked::gone(w) { rows.push(json!({"id": w["id"], "type": w["type"], "title": w["title"], "source": "", "how": "none", "why": super::linked::GONE})); continue; }
            let s = w["settings"].as_object().cloned().unwrap_or_default(); let t = w["type"].as_str().unwrap_or_default(); let reach = s.get("reach").cloned().unwrap_or_default(); let own = &reach[key];
            let metric = match s.get("metric").and_then(Value::as_str) { Some(m) => sqlx::query_scalar::<_, String>("select source from metrics where key = $1 and deleted_at is null").bind(m).fetch_optional(&mut *tx.c).await?, None => None };
            let src = metric.or_else(|| dashboards::source_of(&s).map(String::from)).unwrap_or_default(); let mut row = json!({"id": w["id"], "title": w["title"], "type": t, "source": src});
            let say = |row: &mut Value, how: &str, why: String| { row["how"] = how.into(); if !why.is_empty() { row["why"] = why.into(); } };
            if t == "report" { let takes = matches!(kind, "period" | "person") || (kind == "record" && matches!(c["of"].as_str(), Some("projects" | "companies"))); say(&mut row, if *own == json!(false) { "left_out" } else if takes { "itself" } else { "none" }, if takes { String::new() } else { "A ready-made report takes a period, a person, a project and a client".into() }); rows.push(row); continue; }
            if src.is_empty() { say(&mut row, "none", "It shows no records that could be filtered".into()); rows.push(row); continue; }
            let table = registry::get(&src).map_or_else(|| if src == "tasks" { "Tasks".to_string() } else { "This board".into() }, |r| r.label.to_string()); row["table"] = json!(table);
            let opened = Source::whole_with(&mut tx, &src, &dashboards::names_in(&reach), &super::formulas::within(&json!(s))).await; let Ok(opened) = opened else { say(&mut row, "none", "You can't open the data of this widget".into()); rows.push(row); continue };
            let fields = fields_of(&mut tx, &opened).await?; let fits = |f: &Field| match kind { "period" => super::drill::kind_of(f) == "date", "person" => matches!(f.label, Label::People) || matches!(&f.label, Label::Row(t) if t == "users"), "record" => matches!(&f.label, Label::Row(t) if Some(t.as_str()) == c["of"].as_str()), _ => false };
            let mut choices: Vec<Value> = fields.iter().filter(|f| !f.0.contains('.') || f.0.starts_with("custom.")).filter(|f| fits(&f.1) || (kind == "choice" && c["field"] == f.0.as_str() && c["source"].as_str().is_none_or(|s| s == src))).map(|f| json!({"key": f.0, "label": f.1.name})).collect(); if kind == "record" && c["of"] == src.as_str() { choices.insert(0, json!({"key": "id", "label": "Itself"})); }
            let far = ways(&mut tx, &src, c).await?; let named = Source::open(&mut tx, &src, &far, &[]).await?; choices.extend(far.iter().filter_map(|n| Some(json!({"key": n, "label": named.field(&tx, n)?.name, "links": true}))));
            let at = match lands(c, &reach, &s, &src, &fields) { Some(a) => Some((a.to_string(), if own.is_string() { "chosen" } else { "own" })), None if own.is_null() => through(&mut tx, &src, c).await?.map(|a| (a, "link")), None => None };
            match at {
                Some((a, how)) => { let label = if a == "id" { "Itself".to_string() } else { fields.iter().find(|f| f.0 == a).map(|f| f.1.name.clone()).or_else(|| named.field(&tx, &a).map(|f| f.name)).unwrap_or_else(|| a.clone()) }; row["field"] = json!(a); row["label"] = json!(label); say(&mut row, how, String::new()); }
                None if *own == json!(false) => say(&mut row, "left_out", "Left out in its settings".into()),
                None => { let what = match kind { "period" => "date", "person" => "person", "choice" => "field like this", _ => "record of this kind" }; say(&mut row, "none", if choices.is_empty() { format!("{table} has no {what} to go by") } else { "It could go by a linked field. Choose one".to_string() }); }
            }
            row["choices"] = json!(choices); rows.push(row);
        }
        out.push(json!({"key": key, "label": c["label"], "kind": kind, "widgets": rows}));
    }
    Ok(Json(json!({"filters": out})))
}
