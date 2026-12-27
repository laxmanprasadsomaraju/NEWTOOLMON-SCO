//! Ready-made widgets to put on a dashboard: every one from the ready-made dashboards, once, that the reader may see.
use super::{dashboards, gallery};
use crate::{ctx::{App, Ctx}, error::Result};
use axum::{Json, Router, extract::Query, routing::get};
use serde::Deserialize;
use serde_json::{Value, json};

pub fn routes() -> Router<App> { Router::new().route("/dashboards/ready-widgets", get(list_h)) }

#[derive(Deserialize)] struct Q { #[serde(default)] q: String, #[serde(default)] area: String }
async fn list_h(ctx: Ctx, Query(b): Query<Q>) -> Result<Json<Value>> {
    let tx = ctx.tx().await?; let (mut out, mut areas): (Vec<Value>, Vec<String>) = (vec![], vec![]); let words = b.q.to_lowercase();
    for (area, from, mut w) in gallery::widgets(&tx) {
        let title = w["title"].as_str().unwrap_or_default().trim().to_string(); if title.is_empty() || w["type"] == "text" { continue; }
        if !areas.contains(&area) { areas.push(area.clone()); }
        let k = dashboards::kind(w["type"].as_str().unwrap_or_default()); let (wide, high) = (w["w"].as_i64().or(k.map(|k| k.w)), w["h"].as_i64().or(k.map(|k| k.h)));
        // Its own filter fields belong to the dashboard it came from.
        if let Some(m) = w.as_object_mut() { m.remove("filters"); } dashboards::full(std::slice::from_mut(&mut w));
        if out.iter().any(|o| o["title"] == title.as_str() || (o["type"] == w["type"] && o["settings"] == w["settings"])) { continue; }
        let text = format!("{title} {area} {from} {}", k.map_or("", |k| k.label)).to_lowercase(); if !(b.area.is_empty() || b.area == area) || !words.split_whitespace().all(|x| text.contains(x)) { continue; }
        out.push(json!({"title": title, "type": w["type"], "kind": k.map(|k| k.label), "area": area, "from": from, "settings": w["settings"], "w": wide, "h": high}));
    }
    Ok(Json(json!({"widgets": out, "areas": areas})))
}
