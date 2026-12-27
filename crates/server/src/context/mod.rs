//! The context catalogue: what the organisation's data is, in words, for people and agents. It is worked out from what is
//! there on every request, so nobody has to write it down first or keep it up to date; people only add what can't be known.
pub mod bring; pub mod catalogue; pub mod evidence; pub mod exchange; pub mod find; pub mod gaps; pub mod notes; pub mod outside; pub mod profile; pub mod start; pub mod uses; pub mod words;
use crate::{ctx::{App, Ctx}, error::{Result, field}};
use axum::{Json, Router, extract::{DefaultBodyLimit, Query}, routing::{get, patch, post}};
use catalogue::Catalogue;
use serde::Deserialize;
use serde_json::{Value, json};

pub fn routes() -> Router<App> {
    Router::new().route("/context", get(all_h)).route("/context/table", get(table_h)).route("/context/find", get(find_h)).route("/context/gaps", get(gaps_h)).route("/context/lineage", get(lineage_h)).route("/context/suggest", get(suggest_h)).route("/context/history", get(notes::history_h))
        .route("/context/export", get(exchange::export_h)).route("/context/import", post(exchange::import_h).layer(DefaultBodyLimit::max(6 << 20)))
        .route("/context-notes", get(notes::list_h).post(notes::add_h)).route("/context-notes/certify", post(notes::certify_h)).route("/context-notes/{id}", patch(notes::change_h).delete(notes::remove_h)).route("/context-history/{id}/restore", post(notes::restore_h)).merge(outside::routes()).merge(start::routes()).route("/context/many", post(notes::many_h))
}

#[derive(Deserialize)] struct AllQ { detail: Option<String> }
async fn all_h(ctx: Ctx, Query(q): Query<AllQ>) -> Result<Json<Value>> {
    let full = match q.detail.as_deref() { None | Some("short") => false, Some("full") => true, _ => return field("detail", "Use short or full") };
    let mut tx = ctx.tx().await?; let mut c = Catalogue::load(&mut tx).await?; profile::sizes(&mut tx, &mut c).await?;
    if full { for i in 0..c.tables.len() { if c.tables[i].rows.unwrap_or(0) > 0 { profile::fields(&mut tx, &mut c.tables[i]).await?; } } }
    c.tables.sort_by(|a, b| b.weight.cmp(&a.weight).then_with(|| b.rows.cmp(&a.rows)).then_with(|| a.name.cmp(&b.name))); Ok(Json(c.json(full)))
}
#[derive(Deserialize)] struct RefQ { #[serde(rename = "ref")] at: String }
/// One table with its fields measured, what links to it, what people wrote about it and what uses it.
async fn table_h(ctx: Ctx, Query(q): Query<RefQ>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let mut c = Catalogue::load(&mut tx).await?; let at = q.at.split_once('.').map_or(q.at.as_str(), |x| x.0).to_string(); c.need(&at)?; profile::sizes(&mut tx, &mut c).await?;
    let i = c.tables.iter().position(|t| t.at == at).ok_or_else(|| crate::error::not_found("table"))?; let measured = profile::fields(&mut tx, &mut c.tables[i]).await?;
    let changed = uses::changed_by(&mut tx, &c.tables[i]).await?; let t = &c.tables[i]; let mut v = json!(t); v["measured"] = measured;
    v["links"] = c.links.iter().filter(|l| l.from == at || l.to == at).map(|l| { let mut v = json!(l); let other = if l.from == at { &l.to } else { &l.from }; v["other"] = other.clone().into(); v["other_name"] = json!(c.name(other)); v["out"] = (l.from == at).into(); if l.id.is_some() { v["said"] = outside::said(&c, l, &at).into(); } v }).collect();
    v["notes"] = c.notes.iter().filter(|n| n.about == at || n.about.starts_with(&format!("{at}."))).map(notes::Note::view).collect(); v["metrics"] = c.metrics.iter().filter(|m| Some(&m.source) == t.source.as_ref()).map(|m| json!(m)).collect();
    v["filled_by"] = json!(c.flows.iter().filter(|f| f.table == at).chain(&changed).collect::<Vec<_>>()); v["used_by"] = json!(c.uses.iter().filter(|u| u.touches(&at)).collect::<Vec<_>>()); Ok(Json(v))
}
#[derive(Deserialize)] struct FindQ { q: String, limit: Option<usize>, max_chars: Option<usize> }
async fn find_h(ctx: Ctx, Query(q): Query<FindQ>) -> Result<Json<Value>> {
    let ask = q.q.trim(); if ask.is_empty() { return field("q", "Write a question or a few words"); }
                if ask.len() > 2000 { return field("q", "Keep the question under 2000 characters"); }
    let mut tx = ctx.tx().await?; let mut c = Catalogue::load(&mut tx).await?; profile::sizes(&mut tx, &mut c).await?; let f = find::search(&mut tx, &c, ask).await?;
    Ok(Json(find::answer(&c, ask, f, q.limit.unwrap_or(4).clamp(1, 20), q.max_chars.unwrap_or(6000).clamp(500, 40_000))))
}
#[derive(Deserialize)] struct GapsQ { limit: Option<usize>, kind: Option<String>, #[serde(rename = "ref")] at: Option<String> }
async fn gaps_h(ctx: Ctx, Query(q): Query<GapsQ>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let mut c = Catalogue::load(&mut tx).await?; profile::sizes(&mut tx, &mut c).await?;
    for at in profile::worth(&c) { if let Some(i) = c.tables.iter().position(|t| t.at == at) { profile::fields(&mut tx, &mut c.tables[i]).await?; } }
    let mut l = gaps::find(&c); let mut kinds = serde_json::Map::new(); for g in &l { let e = kinds.entry(g["kind"].as_str().unwrap_or_default()).or_insert(json!(0)); *e = json!(e.as_i64().unwrap_or(0) + 1); }
    if let Some(k) = &q.kind { l.retain(|g| g["kind"] == **k); }
                if let Some(a) = &q.at { c.need(a)?; l.retain(|g| g["ref"].as_str().is_some_and(|r| r == a || r.starts_with(&format!("{a}.")))); }
    let total = l.len(); let described = c.tables.iter().filter(|t| t.about.is_some()).count(); Ok(Json(json!({"total": total, "kinds": kinds, "tables": c.tables.len(), "tables_described": described, "data": gaps::with_drafts(&c, l, q.limit.unwrap_or(50).clamp(1, 500))})))
}
async fn lineage_h(ctx: Ctx, Query(q): Query<RefQ>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let c = Catalogue::load(&mut tx).await?; c.need(&q.at)?; let changed = match c.table(q.at.split_once('.').map_or(q.at.as_str(), |x| x.0)) { Some(t) => uses::changed_by(&mut tx, &t.clone()).await?, None => vec![] };
    Ok(Json(uses::lineage(&c, &q.at, &changed)))
}
#[derive(Deserialize)] struct AboutQ { about: String }
async fn suggest_h(ctx: Ctx, Query(q): Query<AboutQ>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let c = Catalogue::load(&mut tx).await?; c.need(&q.about)?; Ok(Json(notes::suggest(&c, &q.about, c.table(&q.about)).ok_or_else(|| crate::error::not_found("table or field"))?)) }
