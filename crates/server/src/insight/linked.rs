//! Saved reports on a dashboard. A widget that is linked holds the report's id and nothing else, so changes to the report follow by themselves.
//! It is always read with the rights of whoever looks: somebody who may not open the report learns neither its name nor what it shows.
use super::dashboards::{self, kind, need};
use crate::{boards::files, business::util::Body, crud, ctx::{App, Ctx, Tx}, error::{Error, Result, field, not_found}};
use axum::{Json, Router, extract::Path, http::StatusCode, routing::post};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/dashboards/{id}/reports", post(add_h)).route("/dashboards/{id}/widgets/{widget}/unlink", post(unlink_h)) }

/// The same words whether it is gone or closed, so nobody can tell which.
pub const GONE: &str = "This report was deleted or isn’t open to you";
pub fn id_of(settings: &Value) -> Option<Uuid> { settings["report_id"].as_str()?.parse().ok() }
pub fn is_link(settings: &Value) -> bool { !settings["report_id"].is_null() }
pub fn gone(w: &Value) -> bool { w["linked"]["gone"] == true }

/// The report behind a link, when the reader may open it.
async fn report(tx: &mut Tx, settings: &Value) -> Result<Option<Value>> {
    let Some(id) = id_of(settings) else { return Ok(None) };
    match crud::fetch(tx, crud::resource("saved_reports")?, id).await { Ok(r) => Ok(Some(r)), Err(e) if e.parts().0.is_server_error() => Err(e), Err(_) => Ok(None) }
}
/// Puts what a linked widget shows in place of the link: kind, settings and, unless it has its own, the title. `linked` says where it came from.
/// The period and people a report starts with stay behind: on a dashboard its filters decide.
pub async fn real(tx: &mut Tx, w: &mut Value) -> Result<()> {
    if !is_link(&w["settings"]) { return Ok(()); } let id = w["settings"]["report_id"].take(); let reach = w["settings"]["reach"].take();
    let Some(mut r) = report(tx, &json!({"report_id": id})).await? else { w["settings"] = json!({}); w["linked"] = json!({"id": id, "gone": true}); return Ok(()) };
    let mut s = r["settings"].take(); if let Some(m) = s.as_object_mut() { m.remove("filters"); m.remove("reach"); m.remove("report_id"); if !reach.is_null() { m.insert("reach".into(), reach); } }
    w["type"] = r["type"].take(); w["settings"] = s; w["linked"] = json!({"id": id, "name": r["name"]}); if w["title"].as_str().is_none_or(|t| t.trim().is_empty()) { w["title"] = r["name"].take(); } Ok(())
}
/// What a widget may point at: only what whoever writes it may open. Something that was there already stays, so an unrelated change isn't refused.
pub async fn before_widget(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    let Some(s) = b.get("settings").cloned() else { return Ok(()) }; let was = |k: &str| old.map(|o| o["settings"][k].clone()).unwrap_or_default();
    if is_link(&s) {
        let found = report(tx, &s).await?; if found.is_none() && was("report_id") != s["report_id"] { return field("settings", GONE); }
        let mut only = json!({"report_id": s["report_id"]}); if s["reach"].is_object() { only["reach"] = s["reach"].clone(); } b.insert("settings".into(), only);
        if let Some(r) = found { b.insert("type".into(), r["type"].clone()); }
    }
    if let Some(f) = s["file_id"].as_str() && was("file_id") != f { let ok = match f.parse() { Ok(i) => files::may_open(tx, i).await?, Err(_) => false }; if !ok { return field("settings", "Choose a picture you may open"); } }
    Ok(())
}

/// The first place where a widget of this size fits, from the top left. `findSpace` in the web app does the same.
pub fn space(on: &[Value], w: i64, h: i64) -> (i64, i64) {
    let n = |v: &Value, k: &str| v[k].as_i64().unwrap_or(0); let end = on.iter().map(|b| n(b, "y") + n(b, "h")).max().unwrap_or(0);
    for y in 0..end { for x in 0..=(12 - w) { if !on.iter().any(|b| x < n(b, "x") + n(b, "w") && n(b, "x") < x + w && y < n(b, "y") + n(b, "h") && n(b, "y") < y + h) { return (x, y); } } } (0, end)
}
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Add { report_id: Uuid, /** false: a copy that goes its own way. */ #[serde(default = "yes")] linked: bool, #[serde(default)] title: Option<String>, #[serde(default)] x: Option<i64>, #[serde(default)] y: Option<i64>, #[serde(default)] w: Option<i64>, #[serde(default)] h: Option<i64> }
fn yes() -> bool { true }
async fn add_h(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Add>) -> Result<(StatusCode, Json<Value>)> {
    let mut tx = ctx.tx().await?; need(&mut tx, id, "edit").await?; let (d, on) = dashboards::load(&mut tx, id).await?; if on.len() >= 200 { return field("report_id", "This dashboard is full. Remove a widget first"); }
    let link = json!({"report_id": b.report_id}); let Some(r) = report(&mut tx, &link).await? else { return field("report_id", GONE) }; let k = kind(r["type"].as_str().unwrap_or_default()).ok_or_else(|| Error::Bad("This report can’t be shown on a dashboard".into()))?;
    let (w, h) = (b.w.unwrap_or(k.w).clamp(1, 12), b.h.unwrap_or(k.h).clamp(1, 40)); let (x, y) = match (b.x, b.y) { (Some(x), Some(y)) => (x.clamp(0, 12 - w), y.clamp(0, 10_000)), _ => space(&on, w, h) };
    let mut one = json!({"type": k.key, "title": b.title.as_deref().map(str::trim).filter(|t| !t.is_empty()), "settings": link}); let name = r["name"].clone(); if !b.linked { real(&mut tx, &mut one).await?; }
    let made = crud::insert(&mut tx, crud::resource("widgets")?, json!({"dashboard_id": id, "type": one["type"], "title": one["title"], "settings": one["settings"], "x": x, "y": y, "w": w, "h": h})).await?;
    // Whoever puts their own report on a page for all should know that the others see a gap.
    let note = (b.linked && r["visibility"] == "private" && d["visibility"] != "private").then_some("This report is private, so people it isn’t shared with see a note in its place. Share the report, or add it as a copy.");
    tx.commit().await?; Ok((StatusCode::CREATED, Json(json!({"id": made["id"], "report": name, "linked": b.linked, "x": x, "y": y, "w": w, "h": h, "note": note}))))
}
/// Turns a linked report into a widget of its own, as it looks now.
async fn unlink_h(ctx: Ctx, Path((id, widget)): Path<(Uuid, Uuid)>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; need(&mut tx, id, "edit").await?; let mut w = dashboards::load(&mut tx, id).await?.1.into_iter().find(|w| w["id"] == widget.to_string().as_str()).ok_or_else(|| not_found("Widget"))?;
    if !is_link(&w["settings"]) { return Err(Error::Conflict("This widget isn’t linked to a report".into())); } real(&mut tx, &mut w).await?; if gone(&w) { return Err(Error::Conflict(format!("{GONE}, so there is nothing to copy. Remove the widget, or ask whoever made it."))); }
    crud::update(&mut tx, crud::resource("widgets")?, widget, json!({"type": w["type"], "title": w["title"], "settings": w["settings"]})).await?; tx.commit().await?; Ok(Json(json!({"id": widget, "type": w["type"], "title": w["title"], "settings": w["settings"]})))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn the_first_gap_is_taken() {
        let on = [json!({"x": 0, "y": 0, "w": 6, "h": 4}), json!({"x": 6, "y": 0, "w": 6, "h": 2})];
        assert_eq!(space(&on, 6, 2), (6, 2)); assert_eq!(space(&on, 12, 2), (0, 4)); assert_eq!(space(&[], 4, 3), (0, 0));
    }
}
