//! Ready-made dashboards, one per area of work and per kind of person. They are ordinary definitions kept in `gallery.json`.
//! What the reader may not see is left out, both from the preview and from the dashboard that is made.
use super::dashboards::{kind, open_to};
use crate::{ctx::{App, Ctx, Tx}, error::{Result, not_found}};
use axum::{Json, Router, extract::{Path, Query}, routing::get};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::LazyLock;

pub fn routes() -> Router<App> { Router::new().route("/dashboards/gallery", get(list_h)).route("/dashboards/gallery/{key}", get(one_h)) }

static GALLERY: LazyLock<Vec<Value>> = LazyLock::new(|| serde_json::from_str(include_str!("gallery.json")).expect("gallery.json is valid"));
/// The widgets the reader may see. When most of it would be missing, it isn't offered at all.
fn seen_by(tx: &Tx, t: &Value) -> Vec<Value> {
    let all = t["widgets"].as_array().map(Vec::as_slice).unwrap_or_default(); let mut seen: Vec<Value> = all.iter().filter(|w| open_to(tx, w)).cloned().collect(); let real = |l: &[Value]| l.iter().filter(|w| w["type"] != "text").count(); if real(&seen) * 3 < real(all) { return vec![]; }
    // A heading with nothing under it goes too.
    let mut i = seen.len(); while i > 0 { i -= 1; if seen[i]["type"] == "text" && seen.get(i + 1).is_none_or(|n| n["type"] == "text") { seen.remove(i); } } seen
}
/// Every widget of every ready-made dashboard that the reader may see: (area, dashboard, widget).
pub fn widgets(tx: &Tx) -> Vec<(String, String, Value)> { let text = |v: &Value| v.as_str().unwrap_or_default().to_string(); GALLERY.iter().flat_map(|t| seen_by(tx, t).into_iter().map(move |w| (text(&t["area"]), text(&t["name"]), w))).collect() }
/// Gives every widget its size and place, then closes the holes that left-out ones leave: a row fills the width and is one height.
fn laid(w: &mut [Value]) {
    for w in w.iter_mut() { let k = kind(w["type"].as_str().unwrap_or_default()); if w["w"].is_null() { w["w"] = json!(k.map(|k| k.w)); }
        if w["h"].is_null() { w["h"] = json!(k.map(|k| k.h)); } }
    super::dashboards::place(w); let n = |v: &Value| v.as_i64().unwrap_or(0); let mut i = 0;
    while i < w.len() { let y = n(&w[i]["y"]); let end = i + w[i..].iter().take_while(|x| n(&x["y"]) == y).count(); let high = w[i..end].iter().map(|x| n(&x["h"])).max().unwrap_or(1); for x in &mut w[i..end] { x["h"] = high.into(); } let last = &mut w[end - 1]; last["w"] = (12 - n(&last["x"])).into(); i = end; }
}
/// The definition as the reader would get it. Nothing left to see: it isn't there for them.
pub async fn open(tx: &mut Tx, key: &str) -> Result<Value> {
    let t = GALLERY.iter().find(|t| t["key"] == key).ok_or_else(|| not_found("Ready-made dashboard"))?; let mut widgets = seen_by(tx, t); laid(&mut widgets); if widgets.is_empty() { return Err(not_found("Ready-made dashboard")); }
    let mut out = json!({"name": t["name"], "description": t["about"], "widgets": widgets}); for k in ["filters", "start_with", "icon"] { if !t[k].is_null() { out[k] = t[k].clone(); } } Ok(out)
}
#[derive(Deserialize)] struct ListQ { q: Option<String>, area: Option<String>, persona: Option<String> }
async fn list_h(ctx: Ctx, Query(l): Query<ListQ>) -> Result<Json<Value>> {
    let tx = ctx.tx().await?; let q = l.q.unwrap_or_default().to_lowercase(); let has = |t: &Value, k: &str, v: &Option<String>| v.as_ref().is_none_or(|v| t[k].as_array().is_some_and(|a| a.iter().any(|x| x == v.as_str())) || t[k] == v.as_str());
    let found: Vec<Value> = GALLERY.iter().filter(|t| has(t, "area", &l.area) && has(t, "for", &l.persona)).filter_map(|t| {
        let w = seen_by(&tx, t); if w.is_empty() { return None; } let all = t["widgets"].as_array().map_or(0, Vec::len);
        let text = format!("{} {} {} {} {}", t["name"], t["about"], t["area"], t["for"], w.iter().map(|w| w["title"].to_string()).collect::<String>()).to_lowercase(); if !q.split_whitespace().all(|x| text.contains(x)) { return None; }
        let sketch: Vec<Value> = { let mut p: Vec<Value> = w.iter().map(|w| json!({"type": w["type"], "title": w["title"], "w": w["w"], "h": w["h"]})).collect(); laid(&mut p); p };
        Some(json!({"key": t["key"], "name": t["name"], "about": t["about"], "area": t["area"], "for": t["for"], "icon": t["icon"], "widgets": sketch, "left_out": all - w.len()}))
    }).collect();
    let pick = |k: &str| { let mut out: Vec<String> = vec![]; for v in GALLERY.iter().flat_map(|t| t[k].as_array().cloned().unwrap_or_else(|| vec![t[k].clone()])).filter_map(|v| v.as_str().map(String::from)) { if !out.contains(&v) { out.push(v); } } out };
    Ok(Json(json!({"dashboards": found, "areas": pick("area"), "personas": pick("for")})))
}
async fn one_h(ctx: Ctx, Path(key): Path<String>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let mut d = open(&mut tx, &key).await?; if let Some(w) = d["widgets"].as_array_mut() { super::dashboards::full(w); } Ok(Json(d)) }
