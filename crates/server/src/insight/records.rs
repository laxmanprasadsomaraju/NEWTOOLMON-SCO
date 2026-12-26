//! How the records behind a figure are laid out: which columns, in which order, sorted and narrowed how. A report or widget keeps
//! its own under `records`; a new one starts with what its maker kept last for that table, else with the organisation's.
use super::{dashboards::{self, need}, drill::{Ask, both}, fields::Source, query::Sort, versions};
use crate::{business::util::Body, crud, ctx::{App, Ctx, Tx}, error::{Error, Result, bad, field}};
use axum::{Json, Router, extract::{Path, Query}, routing::{get, post, put}};
use keystead_core::{caps::Access, filter::{Filter, spelled}, matching};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/query/records", get(show_h).put(mine_h)).route("/query/records/default", put(default_h)).route("/dashboards/{id}/records", post(all_h)) }

/// `sort` is a list of fields with commas, `-` for largest first.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)] #[serde(default, deny_unknown_fields)]
pub struct Records { #[serde(skip_serializing_if = "Vec::is_empty")] pub columns: Vec<String>, #[serde(skip_serializing_if = "Option::is_none")] pub sort: Option<String>, #[serde(skip_serializing_if = "blank")] pub filter: Value }
fn blank(v: &Value) -> bool { v.is_null() || v.as_object().is_some_and(|m| m.is_empty()) }
fn sorts(s: Option<&str>) -> impl Iterator<Item = &str> { s.unwrap_or_default().split(',').map(str::trim).filter(|s| !s.is_empty()) }
fn sorted_by(s: &str) -> String { Sort::Name(s.into()).parts().0.to_string() }

impl Records {
    /// In the full form, or what is wrong with it.
    pub fn read(at: &str, v: &Value) -> Result<Records> {
        let wrong = |m: String| Error::Field { field: at.into(), message: m }; if v.is_null() { return Ok(Records::default()); }
        let mut r: Records = serde_json::from_value(v.clone()).map_err(|e| wrong(format!("Send {{columns, sort, filter}}: {e}")))?;
        if r.columns.len() > 40 { return Err(wrong("Choose at most 40 columns".into())); }
        if v.to_string().len() > 20_000 { return Err(wrong("That is too much to keep".into())); }
        let mut seen = std::collections::HashSet::new(); r.columns.retain(|c| !c.trim().is_empty() && seen.insert(c.clone())); r.filter = spelled(&r.filter).map_err(wrong)?; Filter::parse(&r.filter).map_err(|m| Error::Field { field: at.into(), message: m })?; Ok(r)
    }
    pub fn names(&self) -> Vec<String> { let mut l = self.columns.clone(); l.extend(sorts(self.sort.as_deref()).map(sorted_by)); if let Ok(f) = Filter::parse(&self.filter) { l.extend(matching::fields(&f).into_iter().map(String::from)); } l }
    /// Only what the reader knows. What is left out is left out without a word: even that it exists is not theirs to learn.
    pub fn known(&self, know: &dyn Fn(&str) -> bool) -> Records {
        let sort = sorts(self.sort.as_deref()).filter(|s| { let n = sorted_by(s); n == "amount" || know(&n) }).collect::<Vec<_>>().join(",");
        Records { columns: self.columns.iter().filter(|c| *c == "amount" || know(c)).cloned().collect(), sort: Some(sort).filter(|s| !s.is_empty()), filter: Filter::parse(&self.filter).ok().and_then(|f| seen(f, know)).and_then(|f| serde_json::to_value(f).ok()).unwrap_or(Value::Null) }
    }
}
/// A condition on a field the reader doesn't know goes; an "or" that needs one goes whole, or it would leave out what it meant to keep.
fn seen(f: Filter, know: &dyn Fn(&str) -> bool) -> Option<Filter> { match f { Filter::And { and } => { let l: Vec<Filter> = and.into_iter().filter_map(|f| seen(f, know)).collect(); (!l.is_empty()).then_some(Filter::And { and: l }) } f => matching::fields(&f).iter().all(|n| know(n)).then_some(f) } }

/// The question with the kept arrangement filled in wherever the reader chose nothing themselves.
pub fn laid(ask: &Ask, know: &dyn Fn(&str) -> bool) -> Result<Ask> {
    let mut a = ask.clone(); let Some(r) = a.records.take() else { return Ok(a) }; let r = Records::read("records", &r)?.known(know);
    // Split into groups there are no columns yet, but the same records count.
    if a.group_by.is_some() { a.filter = both(&r.filter, &a.filter); return Ok(a); }
    if a.columns.is_empty() { a.columns = r.columns; }
    if a.sort.as_deref().is_none_or(str::is_empty) { a.sort = r.sort; } a.filter = both(&r.filter, &a.filter); Ok(a)
}
/// What a report or widget asks, as the table its records come from: a source, or `report:<name>`.
pub fn table_of(s: &Value) -> Option<String> { let q = &s["query"]; if let Some(n) = q["source"].as_str().or(s["source"].as_str()) { return Some(n.into()); } s["report"]["name"].as_str().map(|n| format!("report:{n}")) }
async fn known_in(tx: &mut Tx, source: &str, r: &Records) -> Result<Records> {
    if source.starts_with("report:") { return Ok(r.clone()); } let src = Source::whole(tx, source, &r.names()).await?; Ok(r.known(&|n| src.field(tx, n).is_some()))
}
async fn kept(tx: &mut Tx, source: &str, everyone: bool) -> Result<Option<Records>> {
    let v: Option<Value> = sqlx::query_scalar("select view from record_views where source = $1 and user_id is not distinct from case when $2 then null else cur_user() end and deleted_at is null").bind(source).bind(everyone).fetch_optional(&mut *tx.c).await?; Ok(v.and_then(|v| serde_json::from_value(v).ok()))
}
async fn keep(tx: &mut Tx, source: &str, everyone: bool, r: Option<&Records>) -> Result<()> {
    if !everyone && tx.who.user.is_none() { return Ok(()); } let Some(r) = r else { sqlx::query("delete from record_views where source = $1 and user_id is not distinct from case when $2 then null else cur_user() end").bind(source).bind(everyone).execute(&mut *tx.c).await?; return Ok(()) };
    sqlx::query("insert into record_views (user_id, source, view) values (case when $2 then null else cur_user() end, $1, $3) on conflict (org_id, source, coalesce(user_id, '00000000-0000-0000-0000-000000000000')) do update set view = excluded.view, updated_at = now()").bind(source).bind(everyone).bind(json!(r)).execute(&mut *tx.c).await?; Ok(())
}

/// Before a report or widget is written. A new one starts with the last arrangement for its table; a changed one becomes the last;
/// another table starts afresh. What the writer may not see in the old one stays where it was.
pub async fn before_write(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    let Some(s) = b.get("settings").filter(|s| s.is_object()) else { return Ok(()) }; let Some(source) = table_of(s) else { return Ok(()) }; let was = old.map(|o| o["settings"].clone()).unwrap_or_default(); let same = table_of(&was).as_deref() == Some(source.as_str());
    let given = if s["records"].is_null() { None } else { Some(Records::read("settings.records", &s["records"])?) }; let before: Option<Records> = if same { serde_json::from_value(was["records"].clone()).ok() } else { None };
    let now = match (given, before) {
        (Some(g), Some(w)) if g != w => { let g = with_hidden(tx, &source, g, &w).await?; keep(tx, &source, false, Some(&g)).await?; Some(g) }
        (None, Some(w)) => Some(with_hidden(tx, &source, Records::default(), &w).await?),
        (Some(g), None) if old.is_some() && same => { keep(tx, &source, false, Some(&g)).await?; Some(g) }
        (Some(g), _) if old.is_some() && !same && serde_json::from_value::<Records>(was["records"].clone()).ok() == Some(g.clone()) => first(tx, &source).await?,
        (None, _) if old.is_none() || !same => first(tx, &source).await?,
        (g, _) => g,
    };
    let s = b.get_mut("settings").and_then(Value::as_object_mut).unwrap(); match now { Some(r) if r != Records::default() => { s.insert("records".into(), json!(r)); } _ => { s.remove("records"); } } Ok(())
}
async fn first(tx: &mut Tx, source: &str) -> Result<Option<Records>> { Ok(match kept(tx, source, false).await? { Some(r) => Some(r), None => kept(tx, source, true).await? }) }
async fn with_hidden(tx: &mut Tx, source: &str, mut new: Records, old: &Records) -> Result<Records> {
    let see = known_in(tx, source, old).await?; if see == *old { return Ok(new); }
    for c in &old.columns { if !see.columns.contains(c) && !new.columns.contains(c) && new.columns.len() < 40 { new.columns.push(c.clone()); } }
    let lost: Vec<&str> = sorts(old.sort.as_deref()).filter(|s| !sorts(see.sort.as_deref()).chain(sorts(new.sort.as_deref())).any(|x| x == *s)).collect(); if !lost.is_empty() { new.sort = Some(sorts(new.sort.as_deref()).chain(lost).collect::<Vec<_>>().join(",")); }
    if see.filter != old.filter { let gone: Vec<Value> = match Filter::parse(&old.filter) { Ok(Filter::And { and }) => and.into_iter().filter(|f| { let v = serde_json::to_value(f).unwrap_or_default(); !(v == see.filter || see.filter["and"].as_array().is_some_and(|l| l.contains(&v))) }).filter_map(|f| serde_json::to_value(f).ok()).collect(), _ => vec![old.filter.clone()] }; for f in gone { let there = new.filter == f || new.filter["and"].as_array().is_some_and(|l| l.contains(&f)); if !there { new.filter = both(&new.filter, &f); } } }
    Ok(new)
}

#[derive(Deserialize)] struct Of { source: String }
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Put { source: String, records: Value }
/// Whether the reader may ask this table at all.
async fn open(tx: &mut Tx, source: &str) -> Result<()> {
    if let Some(n) = source.strip_prefix("report:") { if !crate::business::reports::readable(tx).iter().any(|r| r.0 == n) { return bad(format!("There is no report `{n}` you can open")); } return Ok(()); } Source::open(tx, source, &[], &[]).await.map(|_| ())
}
async fn show_h(ctx: Ctx, Query(q): Query<Of>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; open(&mut tx, &q.source).await?; let mut out = json!({"source": q.source}); let mut start = None;
    for (key, everyone) in [("mine", false), ("organisation", true)] { let r = match kept(&mut tx, &q.source, everyone).await? { Some(r) => Some(known_in(&mut tx, &q.source, &r).await?), None => None }; start = start.or(r.clone()); out[key] = json!(r); } out["starts_with"] = json!(start); Ok(Json(out))
}
async fn lay(tx: &mut Tx, b: &Put, everyone: bool) -> Result<Json<Value>> {
    open(tx, &b.source).await?; let r = if b.records.is_null() { None } else { Some(named(tx, &b.source, Records::read("records", &b.records)?).await?) }; keep(tx, &b.source, everyone, r.as_ref()).await?; Ok(Json(json!({"source": b.source, "records": r})))
}
/// Every name has to be a field, or a typing error would be kept without a word.
async fn named(tx: &mut Tx, source: &str, r: Records) -> Result<Records> {
    if source.starts_with("report:") { return Ok(r); } let src = Source::whole(tx, source, &r.names()).await?; if let Some(n) = r.names().iter().find(|n| *n != "amount" && src.field(tx, n).is_none()) { return field("records", format!("Unknown field `{n}`")); } Ok(r)
}
async fn mine_h(ctx: Ctx, Json(b): Json<Put>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let v = lay(&mut tx, &b, false).await?; tx.commit().await?; Ok(v) }
async fn default_h(ctx: Ctx, Json(b): Json<Put>) -> Result<Json<Value>> { ctx.who.admin()?; let mut tx = ctx.tx().await?; let v = lay(&mut tx, &b, true).await?; crate::platform::audit(&mut tx, "updated", "org", ctx.who.org, "Records behind figures", json!({"changes": {"records": b.source}})).await?; tx.commit().await?; Ok(v) }
/// One arrangement for every widget of a dashboard on the same table: one step, and one version to go back over.
async fn all_h(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Put>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; need(&mut tx, id, "edit").await?; let r = named(&mut tx, &b.source, Records::read("records", &b.records)?).await?; let (_, widgets) = dashboards::load(&mut tx, id).await?; let res = crud::resource("widgets")?; tx.who.need_on(res, Access::Write)?; let mut changed = vec![];
    for w in widgets.iter().filter(|w| table_of(&w["settings"]).as_deref() == Some(b.source.as_str())) { let mut s = w["settings"].clone(); if b.records.is_null() { s["records"] = json!({}); } else { s["records"] = json!(r); }
    if s["records"] == w["settings"]["records"] { continue; } crud::update(&mut tx, res, w["id"].as_str().and_then(|i| i.parse().ok()).unwrap_or_default(), json!({"settings": s})).await?; changed.push(w["id"].clone()); }
    versions::touch(&mut tx, "dashboard", id); tx.commit().await?; Ok(Json(json!({"id": id, "source": b.source, "changed": changed, "records": r})))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn what_a_reader_may_not_see_goes_without_a_word() {
        let r = Records::read("records", &json!({"columns": ["name", "budget", "name", "company_id.owner_id"], "sort": "-budget,name", "filter": {"and": [{"field": "budget", "op": "gt", "value": 5}, {"field": "name", "op": "not_empty"}]}})).unwrap(); let k = r.known(&|n| n != "budget");
        assert_eq!(k.columns, ["name", "company_id.owner_id"]); assert_eq!(k.sort.as_deref(), Some("name")); assert_eq!(k.filter, json!({"and": [{"field": "name", "op": "not_empty", "value": null}]}));
        let r = Records::read("records", &json!({"filter": {"where": [{"field": "a", "op": "empty"}, {"field": "budget", "op": "empty"}], "logic": "A or B"}})).unwrap(); assert_eq!(r.known(&|n| n != "budget").filter, Value::Null); assert!(Records::read("records", &json!({"colums": []})).is_err());
    }
}
