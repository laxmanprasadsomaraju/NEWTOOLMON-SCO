//! Where to click. Every control in the web app carries a permanent `data-action`; `tools/ui-ids.mjs` writes them all down in
//! `ui-map.json`, and this answers an agent that knows what it wants to do but not where.
use crate::ctx::{App, Ctx};
use crate::error::Result;
use axum::{Json, Router, extract::Query, routing::get};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::LazyLock;

pub fn routes() -> Router<App> { Router::new().route("/ui-map", get(find)) }

#[derive(Debug, Serialize, Deserialize)] struct Control { id: String, kind: String, label: String, pages: Vec<String> }
static MAP: LazyLock<Vec<Control>> = LazyLock::new(|| serde_json::from_str(include_str!("../ui-map.json")).expect("tools/ui-ids.mjs writes valid JSON"));

#[derive(Deserialize)] struct Ask { #[serde(default)] q: String, page: Option<String>, limit: Option<usize> }
/// `/projects/0b1c…?tab=x` is the page `/projects/[id]`.
fn on(page: &str, pattern: &str) -> bool {
    let cut = |p: &str| p.split(['?', '#']).next().unwrap_or("").trim_matches('/').split('/').map(str::to_string).collect::<Vec<_>>(); let (a, b) = (cut(page), cut(pattern));
    a.len() == b.len() && a.iter().zip(&b).all(|(x, y)| x == y || y.starts_with('['))
}
fn search(ask: &Ask) -> Vec<&'static Control> {
    let words: Vec<String> = ask.q.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(Into::into).collect();
    let mut hits: Vec<(usize, &Control)> = MAP.iter().filter(|c| ask.page.as_deref().is_none_or(|p| c.pages.iter().any(|x| x == "*" || on(p, x)))).filter_map(|c| {
        let (id, label) = (c.id.to_lowercase(), c.label.to_lowercase()); if id == ask.q { return Some((1000, c)); }
        // Words in the label count most; every word has to be somewhere.
        let mut score = 0; for w in &words { score += if label.split(' ').any(|x| x == w) { 4 } else if label.contains(w.as_str()) { 3 } else if id.contains(w.as_str()) { 2 } else { return None }; }
        Some((score * 10 + usize::from(!c.pages.iter().any(|p| p == "*")) * 5 + 4usize.saturating_sub(label.split(' ').count()), c))
    }).collect();
    hits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.id.cmp(&b.1.id))); hits.into_iter().map(|h| h.1).take(ask.limit.unwrap_or(25).clamp(1, 5000)).collect()
}
async fn find(_: Ctx, Query(ask): Query<Ask>) -> Result<Json<Value>> {
    let data: Vec<Value> = search(&ask).into_iter().map(|c| json!({"id": c.id, "kind": c.kind, "label": c.label, "pages": c.pages, "selector": format!("[data-action=\"{}\"]", c.id)})).collect();
    Ok(Json(json!({"data": data, "hint": "One of many rows: put [data-item=\"<record id>\"] in front. The options of a choice are <id>.option with a data-value; a dialog has <id>.confirm, .cancel and .close."})))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ids(q: &str, page: Option<&str>) -> Vec<&'static str> { search(&Ask { q: q.into(), page: page.map(Into::into), limit: None }).iter().map(|c| c.id.as_str()).collect() }
    #[test] fn finds_controls_by_what_they_do_and_where_they_are() {
        assert!(ids("save report", None).first().is_some_and(|i| i.starts_with("reports.")), "{:?}", ids("save report", None));
        assert!(ids("save report", Some("/planner")).is_empty()); assert!(!ids("save report", Some("/reports/saved/0b1c?x=1")).is_empty()); assert!(ids("zebra crossing", None).is_empty());
        let first = &MAP[0].id; assert_eq!(ids(first, None)[0], first);
    }
    #[test] fn ids_are_used_once() { let mut all: Vec<&str> = MAP.iter().map(|c| c.id.as_str()).collect(); let n = all.len(); all.sort_unstable(); all.dedup(); assert_eq!(all.len(), n); assert!(n > 1500); }
}
