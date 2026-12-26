//! What whoever builds a report asks: which tables there are, what each holds and links to, and whether a question works.
use super::{dashboards::{self, SOURCES}, drill::{describe, kind_of}, fields::{Known, Source}, formulas::WITHIN};
use crate::{crud, ctx::{App, Ctx}, error::Result, platform};
use axum::{Json, Router, extract::{Path, Query}, http::StatusCode, routing::{get, post}};
use keystead_core::{caps::Access, registry};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/query/sources", get(sources_h)).route("/query/fields", get(fields_h)).route("/query/check", post(check_h)).route("/saved_reports/{id}/duplicate", post(copy_h)) }

/// Every table the reader can ask, those in their own reports and charts first.
async fn sources_h(ctx: Ctx) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    let used: Vec<String> = sqlx::query_scalar("select s from (select coalesce(settings->'query'->>'source', settings->>'source') as s, updated_at from saved_reports where created_by = cur_user() and deleted_at is null union all select coalesce(settings->'query'->>'source', settings->>'source'), updated_at from widgets where created_by = cur_user() and deleted_at is null) x where s is not null group by s order by count(*) desc, max(updated_at) desc limit 20").fetch_all(&mut *tx.c).await?;
    let mut all = vec![json!({"key": "tasks", "label": "Tasks on every board", "icon": "circle-check-big", "kind": "record"})];
    all.extend(SOURCES.iter().filter_map(|s| registry::get(s)).filter(|r| crud::may_read(&tx.who, r).is_ok()).map(|r| json!({"key": r.key, "label": r.label, "icon": r.icon, "kind": "record"})));
    let boards: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('key', 'board:' || b.id, 'label', b.name, 'icon', b.icon, 'color', b.color, 'kind', 'board') from boards b where b.deleted_at is null and b.archived_at is null and board_access(b.id) <> 'none' order by b.name limit 500").fetch_all(&mut *tx.c).await?; all.extend(boards);
    let mut often: Vec<Value> = used.iter().filter(|u| all.iter().any(|a| a["key"] == u.as_str())).take(5).map(|u| json!(u)).collect();
    for u in ["projects", "time_entries", "documents", "deals", "tasks"] { if often.len() < 5 && !often.iter().any(|o| o == u) && all.iter().any(|a| a["key"] == u) { often.push(json!(u)); } }
    Ok(Json(json!({"often": often, "sources": all})))
}
#[derive(Deserialize)] struct Of { source: String, #[serde(default)] via: Option<String> }
/// The fields of a table, or with `via` those of the table a link leads to, named the way a question names them.
async fn fields_h(ctx: Ctx, Query(q): Query<Of>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let via = q.via.filter(|v| !v.is_empty()); let (table, known) = Source::known(&mut tx, &q.source, via.as_deref()).await?;
    let title = registry::get(&table).map(|r| r.title); let one = |k: &Known| { let mut v = describe(&k.key, &k.field); v["name"] = json!(k.name); if let Some(l) = &k.link { v["link"] = json!({"to": l, "label": registry::get(l).map(|r| r.label)}); }
        // Where one click puts it: a number is shown, a name stands for its record, the rest divides.
        v["place"] = json!(match kind_of(&k.field) { "number" => "show", "text" => "show", _ if v["group"] == false => "show", _ => "group" }); v["usual"] = json!(match v["kind"].as_str() { Some("number") if k.field.format == Some("percent") => "avg", Some("number") => "sum", _ => "count" }); if v["kind"] == "date" { v["bucket"] = json!("month"); }
        if title == Some(k.key.rsplit('.').next().unwrap_or_default()) { v["title"] = json!(true); } v };
    let mut fields: Vec<Value> = known.iter().map(one).collect();
    if via.is_none() { let src = Source::whole(&mut tx, &q.source, &[]).await?; let mut l: Vec<(&String, &String)> = src.worked.names.iter().filter(|(k, _)| src.worked.total(&format!("{WITHIN}{k}"))).collect(); l.sort_by_key(|x| x.1.to_lowercase()); fields.extend(l.into_iter().map(|(k, n)| json!({"key": format!("{WITHIN}{k}"), "label": n, "name": n, "kind": "number", "formula": true, "level": "totals", "group": false, "sum": false, "place": "show", "usual": "formula"}))); }
    Ok(Json(json!({"source": q.source, "via": via, "table": table, "label": registry::get(&table).map(|r| r.label), "fields": fields})))
}
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Try { #[serde(default)] query: Value, #[serde(default, rename = "type")] kind: Option<String>, #[serde(default)] settings: Value }
/// What is wrong with a question or a whole report and what would be right, and how it would be kept.
async fn check_h(ctx: Ctx, Json(b): Json<Try>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let mut s = if b.settings.is_object() { b.settings } else { json!({}) }; if !b.query.is_null() { s["query"] = b.query; } let kind = b.kind.unwrap_or_else(|| "table".into()); let bare = s["look"].is_null() && s["records"].is_null();
    if !s["records"].is_null() { super::records::Records::read("records", &s["records"])?; }
    let c = dashboards::check(&mut tx, &json!({"name": "Check", "widgets": [{"type": kind, "title": "Check", "settings": s}]})).await?;
    let problems: Vec<Value> = c.problems.iter().map(|p| json!({"at": p.at.strip_prefix("widgets[0].settings.").or(p.at.strip_prefix("widgets[0].")).unwrap_or(&p.at), "message": p.message, "choices": p.choices})).collect(); let full = c.widgets.first().map(|w| w["settings"].clone()).unwrap_or_default();
    Ok(Json(json!({"ok": problems.is_empty(), "problems": problems, "type": kind, "query": full["query"], "settings": if bare { Value::Null } else { full }})))
}
#[derive(Deserialize, Default)] struct Copy { #[serde(default)] name: Option<String> }
/// A copy with everything that belongs to the report: its question, look and arrangement of records. It is the caller's own, private, and mailed to nobody.
async fn copy_h(ctx: Ctx, Path(id): Path<Uuid>, b: Option<Json<Copy>>) -> Result<(StatusCode, Json<Value>)> {
    let mut tx = ctx.tx().await?; let r = crud::resource("saved_reports")?; tx.who.need_on(r, Access::Write)?; let old = crud::fetch(&mut tx, r, id).await?; let name = b.and_then(|b| b.0.name).map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("{} copy", old["name"].as_str().unwrap_or_default()));
    let new = crud::insert(&mut tx, r, json!({"name": name, "description": old["description"], "type": old["type"], "settings": old["settings"], "visibility": "private"})).await?; let to: Uuid = new["id"].as_str().and_then(|i| i.parse().ok()).unwrap_or_default(); tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({"id": to, "name": name, "visibility": "private", "url": platform::mail::absolute(&platform::path_of("saved_report", to, None))}))))
}
