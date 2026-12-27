//! Where to click. Every control in the web app carries a permanent `data-action`; `tools/ui-ids.mjs` writes them all down in
//! `ui-map.json` together with what each does, and this answers an agent that knows what it wants to do but not where, or how without the screen.
use crate::ctx::{App, Ctx};
use crate::error::Result;
use axum::{Json, Router, extract::Query, routing::get};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use keystead_core::tools::{TOOLS, Tool};
use std::{collections::HashMap, sync::LazyLock};

pub fn routes() -> Router<App> { Router::new().route("/ui-map", get(find)) }

#[derive(Debug, Serialize, Deserialize)] struct Control {
    id: String, kind: String, label: String, pages: Vec<String>,
    /// The API calls behind it, the controls that appear, the pages it leads to, the choices written in the code, and the button that saves a field.
    #[serde(default)] calls: Vec<String>, #[serde(default)] opens: Vec<String>, #[serde(default)] goes: Vec<String>, #[serde(default)] options: Vec<String>, #[serde(default)] saved_by: Vec<String>,
    /// It changes only what is shown, or, in words, why there is no call.
    #[serde(default)] screen_only: bool, why: Option<String>,
}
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
static AT: LazyLock<HashMap<&str, &Control>> = LazyLock::new(|| MAP.iter().map(|c| (c.id.as_str(), c)).collect());
/// The same thing without the screen: the call, and the tool that makes it. Every call can also be made with `call_api`.
fn without_screen(call: &str) -> Value {
    let (m, p) = call.split_once(' ').unwrap_or(("GET", call)); let fits = |t: &&Tool| t.method == m && like(t.path, p); let tool = TOOLS.iter().find(|t| fits(t) && t.path == p).or_else(|| TOOLS.iter().find(fits)).map_or("call_api", |t| t.name);
    json!({"method": m, "path": p, "tool": tool})
}
/// Two addresses with places left open, such as `/r/{resource}/{id}` and `/r/companies/{id}`.
pub fn like(a: &str, b: &str) -> bool { let (a, b): (Vec<&str>, Vec<&str>) = (a.split('/').collect(), b.split('/').collect()); a.len() == b.len() && a.iter().zip(&b).all(|(x, y)| x == y || x.starts_with('{') || y.starts_with('{')) }
/// Every call named in the map, for the check against the contract.
pub fn calls() -> Vec<(&'static str, &'static str)> { MAP.iter().flat_map(|c| c.calls.iter().map(|x| (c.id.as_str(), x.as_str()))).collect() }
fn shown(c: &Control, whole: bool) -> Value {
    let mut v = json!({"id": c.id, "kind": c.kind, "label": c.label, "pages": c.pages, "selector": format!("[data-action=\"{}\"]", c.id)}); let o = v.as_object_mut().expect("an object"); let brief = |ids: &[String]| ids.iter().map(|i| match AT.get(i.as_str()) { Some(x) => json!({"id": i, "kind": x.kind, "label": x.label}), None => json!({"id": i}) }).collect::<Vec<_>>();
    if !c.calls.is_empty() { o.insert("calls".into(), c.calls.iter().map(|x| without_screen(x)).collect()); }
    if !c.opens.is_empty() { o.insert("opens".into(), if whole { json!(brief(&c.opens)) } else { json!(c.opens.len()) }); }
    if !c.goes.is_empty() { o.insert("goes_to".into(), json!(c.goes)); }
    if !c.options.is_empty() { o.insert("options".into(), json!(c.options)); }
    if !c.saved_by.is_empty() { o.insert("saved_by".into(), json!(brief(&c.saved_by))); }
    if c.screen_only { o.insert("screen_only".into(), json!(true)); }
    if let Some(w) = &c.why { o.insert("why_no_call".into(), json!(w)); } v
}
async fn find(_: Ctx, Query(ask): Query<Ask>) -> Result<Json<Value>> {
    let hits = search(&ask); let whole = hits.len() <= 25; let data: Vec<Value> = hits.into_iter().map(|c| shown(c, whole)).collect();
    Ok(Json(json!({"data": data, "hint": "One of many rows: put [data-item=\"<record id>\"] in front. The options of a choice are <id>.option with a data-value; a dialog has <id>.confirm, .cancel and .close. `calls` do the same without the screen, with the tool named or with call_api; `opens` is what appears after a click, `saved_by` the button that saves a field. Ask with q set to an id for one of them."})))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ids(q: &str, page: Option<&str>) -> Vec<&'static str> { search(&Ask { q: q.into(), page: page.map(Into::into), limit: None }).iter().map(|c| c.id.as_str()).collect() }
    #[test] fn finds_controls_by_what_they_do_and_where_they_are() {
        assert!(ids("save report", None).first().is_some_and(|i| i.starts_with("reports.")), "{:?}", ids("save report", None));
        // Only the panel with the records behind a figure can open there, where values can be changed.
        assert!(ids("save report", Some("/planner")).iter().all(|i| i.starts_with("reports.drill.") || i.starts_with("reports.change."))); assert!(!ids("save report", Some("/reports/saved/0b1c?x=1")).is_empty()); assert!(ids("zebra crossing", None).is_empty());
        let first = &MAP[0].id; assert_eq!(ids(first, None)[0], first);
    }
    #[test] fn a_control_says_what_does_the_same() {
        let v = shown(AT["boards.group-row.duplicate"], true); assert!(v["calls"].as_array().unwrap().iter().any(|c| c["path"] == "/groups/{id}/duplicate"), "{v}");
        let menu = shown(AT["finance.document-page.more-actions"], true); assert!(menu["opens"].as_array().is_some_and(|o| o.len() > 2), "{menu}");
        for c in MAP.iter() { assert!(!c.calls.is_empty() || !c.opens.is_empty() || !c.goes.is_empty() || !c.saved_by.is_empty() || c.screen_only || c.why.is_some() || c.kind == "dialog", "{} says nothing", c.id); for x in c.opens.iter().chain(&c.saved_by) { assert!(AT.contains_key(x.as_str()), "{} names {x}", c.id); } }
    }
    #[test] fn ids_are_used_once() { let mut all: Vec<&str> = MAP.iter().map(|c| c.id.as_str()).collect(); let n = all.len(); all.sort_unstable(); all.dedup(); assert_eq!(all.len(), n); assert!(n > 1500); }
}
