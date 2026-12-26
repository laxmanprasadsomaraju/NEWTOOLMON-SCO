//! Filters a reader sees but can't change. The value is the one the dashboard starts with; whatever anybody sends for a locked filter gives way to it,
//! on the page, in files, mails, links, opened figures and the API alike. A lock says what a dashboard shows. It takes nobody's right to look at the same records elsewhere.
use super::{dashboards::{self, Figures, need}, linked};
use crate::{ctx::Tx, error::{Error, Result, not_found}};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

/// Puts the dashboard's own value in place of what was sent, for each filter that is locked. Both sides may name filters by key.
pub fn hold(filters: &mut Value, controls: &Value, stored: &Value) {
    if !controls.as_array().is_some_and(|l| l.iter().any(|c| c["locked"] == true)) { return; }
    let mut own = if stored.is_object() { stored.clone() } else { json!({}) }; dashboards::by_key(&mut own, controls); if !filters.is_object() { *filters = json!({}); } let f = filters.as_object_mut().unwrap();
    let put = |f: &mut Map<String, Value>, own: &Value, k: &str| if own[k].is_null() { f.remove(k); } else { f.insert(k.into(), own[k].clone()); };
    for c in controls.as_array().into_iter().flatten().filter(|c| c["locked"] == true) {
        let key = c["key"].as_str().unwrap_or_default(); match key { "period" => for k in ["period", "from", "to"] { put(f, &own, k); }, "people" => put(f, &own, "users"), "project" => put(f, &own, "project_id"), _ => {} }
        let mut more = f.get("more").and_then(Value::as_object).cloned().unwrap_or_default(); put(&mut more, &own["more"], key); if more.is_empty() { f.remove("more"); } else { f.insert("more".into(), more.into()); }
    }
}
/// A widget somebody opened a figure of. The question comes from here, not from what the browser remembers.
#[derive(Deserialize, Debug, Clone)] pub struct On { pub dashboard: Uuid, pub widget: Uuid, #[serde(default)] pub filters: Value }
pub async fn asked(tx: &mut Tx, on: &On) -> Result<Value> {
    need(tx, on.dashboard, "view").await?; let (d, all) = dashboards::load(tx, on.dashboard).await?; let mut w = all.into_iter().find(|w| w["id"] == on.widget.to_string().as_str()).ok_or_else(|| not_found("Widget"))?;
    linked::real(tx, &mut w).await?; if linked::gone(&w) { return Err(not_found("Report")); }
    let b = Figures { filters: on.filters.clone(), widgets: vec![on.widget] }; let (mut filters, controls) = dashboards::choices(&d, b.filters);
    // What was clicked in this very chart narrows the others, not itself.
    if let Some(l) = filters["cross"].as_array_mut() { l.retain(|c| c["from"].is_null() || c["from"] != w["id"]); }
    let k = dashboards::kind(w["type"].as_str().unwrap_or_default()).ok_or_else(|| not_found("Widget"))?; let mut s = w["settings"].as_object().cloned().unwrap_or_default(); dashboards::spell_out(&mut s);
    let mut ask = dashboards::answer(tx, k, &s, &filters, &controls, true, &Value::Null).await?["ask"].take();
    // It was only tried with one row; what it asks has the limit it was given.
    if let Some(q) = ask.get_mut("query").and_then(Value::as_object_mut) { match s.get("query").and_then(|q| q.get("limit")) { Some(l) => { q.insert("limit".into(), l.clone()); } None => { q.remove("limit"); } } }
    if ask.is_null() { return Err(Error::Bad("There are no records behind this widget".into())); } Ok(ask)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn a_locked_filter_keeps_its_value() {
        let c = json!([{"key": "period", "kind": "period", "locked": true}, {"key": "people", "kind": "person", "locked": true}, {"key": "project", "kind": "record", "of": "projects", "locked": true}, {"key": "client", "kind": "record", "of": "companies", "locked": true}, {"key": "stage", "kind": "choice"}]);
        let own = json!({"period": "this_month", "client": ["a"]});
        let mut f = json!({"period": "custom", "from": "2020-01-01", "to": "2030-01-01", "users": ["x"], "project_id": "p", "more": {"client": ["b"], "project": ["q"], "stage": ["won"]}}); hold(&mut f, &c, &own);
        assert_eq!(f, json!({"period": "this_month", "more": {"client": ["a"], "stage": ["won"]}}));
        let mut f = Value::Null; hold(&mut f, &c, &own); assert_eq!(f, json!({"period": "this_month", "more": {"client": ["a"]}}));
        // Nothing chosen and locked: it stays with everything.
        let mut f = json!({"users": ["x"]}); hold(&mut f, &json!([{"key": "people", "kind": "person", "locked": true}]), &Value::Null); assert_eq!(f, json!({}));
        let mut f = json!({"users": ["x"]}); hold(&mut f, &json!([{"key": "people", "kind": "person"}]), &Value::Null); assert_eq!(f, json!({"users": ["x"]}));
    }
}
