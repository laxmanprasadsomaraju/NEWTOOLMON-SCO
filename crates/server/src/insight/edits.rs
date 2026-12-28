//! Changing a part of a dashboard or saved report without sending the whole, for people who do it by chat or script.
use super::{dashboards::{self, need}, versions};
use crate::{crud, ctx::{App, Ctx, Tx}, error::{Result, bad, field}, platform};
use axum::{Json, Router, extract::Path, http::StatusCode, routing::{patch, post}};
use keystead_core::caps::Access;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/dashboards/{id}/parts", patch(parts_h)).route("/dashboards/{id}/duplicate", post(copy_h)).route("/saved_reports", post(report_h)).route("/saved_reports/{id}", patch(edit_h)) }

/// Lays `with` over `on`, key by key; null takes a key away. Lists are replaced.
fn over(on: &mut Value, with: &Value) {
    let Some(w) = with.as_object() else { *on = with.clone(); return }; if !on.is_object() { *on = json!({}); } let m = on.as_object_mut().unwrap();
    for (k, v) in w { if v.is_null() { m.remove(k); } else if v.is_object() && m.get(k).is_some_and(Value::is_object) { over(m.get_mut(k).unwrap(), v); } else { m.insert(k.clone(), v.clone()); } }
}
/// Short forms are spelled out first, so `{"query": {"measure": "sum:value"}}` replaces the measure and nothing else.
fn settings(old: &Value, new: &Value) -> Value {
    let mut n = new.as_object().cloned().unwrap_or_default(); let named = |k: &str| n.get("query").is_some_and(|q| q.get(k).is_some()); let several = named("measures"); let measured = named("measure") && !several; dashboards::spell_out(&mut n); let mut n = Value::Object(n); if !measured && let Some(q) = n.get_mut("query").and_then(Value::as_object_mut) { q.remove("measure"); }
    let mut out = old.clone(); for p in ["/query/measure", "/query/measures", "/query/filter", "/query/having", "/filter", "/content", "/second/measure", "/third/measure"] { if n.pointer(p).is_some_and(|v| !v.is_null()) && let Some((a, k)) = p.rsplit_once('/') && let Some(m) = out.pointer_mut(a).and_then(Value::as_object_mut) { m.remove(k); } }
    // One figure in place of several: the list goes, or it would win.
    if measured && let Some(q) = out.get_mut("query").and_then(Value::as_object_mut) { q.remove("measures"); }
    over(&mut out, &n); out
}
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Parts { #[serde(default)] name: Option<String>, #[serde(default)] description: Value, #[serde(default)] look: Value, #[serde(default)] refresh: Value, #[serde(default)] icon: Value, #[serde(default)] filters: Value, #[serde(default)] start_with: Value, #[serde(default)] change: Vec<Value>, #[serde(default)] add: Vec<Value>, #[serde(default)] remove: Vec<Uuid> }
async fn parts_h(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Parts>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; need(&mut tx, id, "edit").await?; let (d, now) = dashboards::load(&mut tx, id).await?; let full = dashboards::definition(&mut tx, id).await?;
    let known = |i: &str| now.iter().find(|w| w["id"] == i); let listed = || now.iter().map(|w| format!("{} ({})", w["id"].as_str().unwrap_or_default(), w["title"].as_str().filter(|t| !t.is_empty()).or(w["type"].as_str()).unwrap_or_default())).take(30).collect::<Vec<_>>().join(", ");
    // Only what changes is checked: a widget that broke for another reason must not stand in the way.
    let mut spec = json!({"name": b.name.as_deref().map_or(d["name"].clone(), Value::from), "filters": full["filters"], "widgets": []}); for (k, v) in [("filters", &b.filters), ("start_with", &b.start_with), ("look", &b.look), ("refresh", &b.refresh), ("icon", &b.icon)] { if !v.is_null() { spec[k] = v.clone(); } }
    if !b.look.is_null() { let mut l = d["settings"]["look"].clone(); over(&mut l, &b.look); spec["look"] = l; }
    let mut ids = vec![]; for (i, c) in b.change.iter().enumerate() {
        let at = c["id"].as_str().unwrap_or_default(); if ids.contains(&at) { return field("change", format!("{at} is named twice")); } let Some(w) = known(at) else { return field("change", format!("change[{i}].id: there is no widget `{at}` here. There are {}", listed())) }; ids.push(at);
        let mut n = full["widgets"].as_array().into_iter().flatten().find(|x| x["id"] == at).cloned().unwrap_or_else(|| w.clone()); let kind = c["type"].as_str().filter(|t| *t != w["type"]);
        for (k, v) in c.as_object().into_iter().flatten() { if k == "settings" { n["settings"] = settings(&n["settings"], v); } else if k == "filters" { let mut f = n["filters"].clone(); over(&mut f, v); n["filters"] = f; } else { n[k] = v.clone(); } }
        // Another kind of widget takes other settings; those it can't use would only be refused.
        if let Some(t) = kind { dashboards::fitting(t, &mut n["settings"]); }
        if n["filters"].is_null() { n.as_object_mut().unwrap().remove("filters"); } spec["widgets"].as_array_mut().unwrap().push(n);
    }
    let changes = b.change.len(); spec["widgets"].as_array_mut().unwrap().extend(b.add.iter().cloned().map(|mut w| { if let Some(m) = w.as_object_mut() { m.remove("id"); } w }));
    if now.len() + b.add.len() > 60 + b.remove.len() { return field("add", "Use at most 60 widgets on one dashboard"); }
    if let Some(r) = b.remove.iter().find(|r| known(&r.to_string()).is_none()) { return field("remove", format!("There is no widget `{r}` here. There are {}", listed())); }
    if b.remove.iter().any(|r| ids.contains(&r.to_string().as_str())) { return field("remove", "A widget can be changed or removed, not both"); }
    let c = dashboards::check(&mut tx, &spec).await?; dashboards::refuse_as(&c.problems, |at| match at.strip_prefix("widgets[").and_then(|r| r.split_once(']')) { Some((n, rest)) => { let n: usize = n.parse().unwrap_or_default(); if n < changes { format!("change[{n}]{rest}") } else { format!("add[{}]{rest}", n - changes) } } None => at.to_string() })?;
    let mut head = Map::new(); if let Some(n) = b.name { head.insert("name".into(), n.into()); }
    if !b.description.is_null() { head.insert("description".into(), b.description); }
    let mut set = d["settings"].clone(); if !set.is_object() { set = json!({}); } for (given, key) in [(&b.filters, "controls"), (&b.start_with, "filters"), (&b.look, "look"), (&b.refresh, "refresh"), (&b.icon, "icon")] { if !given.is_null() { set[key] = c.head["settings"][key].clone(); } } if set != d["settings"] { head.insert("settings".into(), set); }
    if !head.is_empty() { crud::update(&mut tx, crud::resource("dashboards")?, id, Value::Object(head)).await?; }
    let r = crud::resource("widgets")?; for i in &b.remove { crud::delete(&mut tx, r, *i).await?; }
    // Where everything stands: what was named keeps its place, the rest makes room, new ones go below.
    let gone: Vec<String> = b.remove.iter().map(Uuid::to_string).collect(); let placed = |x: &Value| x["x"].is_i64() || x["y"].is_i64(); let mut all: Vec<(Option<usize>, Value, bool)> = now.iter().filter(|w| !gone.iter().any(|g| w["id"] == g.as_str()) && !ids.iter().any(|i| w["id"] == *i)).map(|w| (None, w.clone(), false)).collect();
    for (i, w) in c.widgets.iter().enumerate() { let given = if i < changes { &b.change[i] } else { &b.add[i - changes] }; let mut w = w.clone(); if i < changes { w["id"] = given["id"].clone(); } else if !placed(given) { w["x"] = Value::Null; w["y"] = Value::Null; } all.push((Some(i), w, placed(given) || ["w", "h"].iter().any(|k| given[*k].is_i64()))); }
    let mut boxes: Vec<Value> = all.iter().map(|a| a.1.clone()).collect(); dashboards::place(&mut boxes); settle(&mut boxes, &all.iter().map(|a| a.2).collect::<Vec<_>>()); let mut made = vec![];
    for ((which, old, _), new) in all.iter().zip(boxes) { let spot = |w: &Value| json!({"x": w["x"], "y": w["y"], "w": w["w"], "h": w["h"]});
        match which { None => if spot(old) != spot(&new) { crud::update(&mut tx, r, old["id"].as_str().and_then(|i| i.parse().ok()).unwrap_or_default(), spot(&new)).await?; }
            Some(i) if *i < changes => { let mut n = new; let wid: Uuid = n["id"].as_str().and_then(|i| i.parse().ok()).unwrap_or_default(); n.as_object_mut().unwrap().remove("id"); crud::update(&mut tx, r, wid, n).await?; }
            Some(_) => { let mut n = new; n["dashboard_id"] = json!(id); made.push(crud::insert(&mut tx, r, n).await?["id"].clone()); } } }
    let out = dashboards::definition(&mut tx, id).await?; tx.commit().await?; Ok(Json(json!({"id": id, "added": made, "definition": out})))
}
/// Pushes down whatever is in the way of the widgets that were given their place.
fn settle(w: &mut [Value], fixed: &[bool]) {
    let n = |v: &Value, k: &str| v[k].as_i64().unwrap_or(0); let hit = |a: &Value, b: &Value| n(a, "x") < n(b, "x") + n(b, "w") && n(b, "x") < n(a, "x") + n(a, "w") && n(a, "y") < n(b, "y") + n(b, "h") && n(b, "y") < n(a, "y") + n(a, "h");
    let mut order: Vec<usize> = (0..w.len()).collect(); order.sort_by_key(|i| (!fixed[*i], n(&w[*i], "y"), n(&w[*i], "x"))); let mut down: Vec<usize> = vec![];
    for i in order { while let Some(j) = down.iter().find(|j| hit(&w[i], &w[**j])) { let y = n(&w[*j], "y") + n(&w[*j], "h"); w[i]["y"] = y.into(); } down.push(i); }
}
#[derive(Deserialize, Default)] struct Copy { #[serde(default)] name: Option<String> }
/// A copy is the caller's own and private until they share it.
async fn copy_h(ctx: Ctx, Path(id): Path<Uuid>, b: Option<Json<Copy>>) -> Result<(StatusCode, Json<Value>)> {
    let mut tx = ctx.tx().await?; tx.who.need_on(crud::resource("dashboards")?, Access::Write)?; let (d, widgets) = dashboards::load(&mut tx, id).await?; let name = b.and_then(|b| b.0.name).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| format!("{} copy", d["name"].as_str().unwrap_or_default()));
    let new = crud::insert(&mut tx, crud::resource("dashboards")?, json!({"name": name, "description": d["description"], "visibility": "private", "settings": d["settings"]})).await?; let to: Uuid = new["id"].as_str().and_then(|i| i.parse().ok()).unwrap_or_default();
    let mut left = 0; for mut w in widgets {
        // A linked report the copier may not open stays behind, and a picture comes along, so the copy doesn't lean on the original.
        let mut shown = w.clone(); super::linked::real(&mut tx, &mut shown).await?; if super::linked::gone(&shown) { left += 1; continue; }
        if let Some(f) = w["settings"]["file_id"].as_str().and_then(|f| f.parse::<Uuid>().ok()) { let own = sqlx::query_scalar::<_, Uuid>("insert into files (object_type, object_id, name, mime, size, storage_key, sha256) select object_type, $3, name, mime, size, storage_key, sha256 from files where id = $1 and object_type = 'dashboard' and object_id = $2 and deleted_at is null returning id").bind(f).bind(id).bind(to).fetch_optional(&mut *tx.c).await?;
            match own { Some(n) => w["settings"]["file_id"] = json!(n), None if !crate::boards::files::may_open(&mut tx, f).await? => { left += 1; continue; } None => {} } }
        w.as_object_mut().unwrap().remove("id"); w["dashboard_id"] = json!(to); crud::insert(&mut tx, crud::resource("widgets")?, w).await?; }
    tx.commit().await?; Ok((StatusCode::CREATED, Json(json!({"id": to, "name": name, "visibility": "private", "left_out": left, "url": platform::mail::absolute(&platform::path_of("dashboard", to, None))}))))
}

#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Report { #[serde(default)] name: Option<String>, #[serde(default)] description: Value, #[serde(default, rename = "type")] kind: Option<String>, #[serde(default)] settings: Value, #[serde(default)] filters: Value, #[serde(default)] visibility: Option<String>, #[serde(default)] everyone: Option<String>, #[serde(default)] every: Option<String>, #[serde(default)] recipients: Option<Vec<Uuid>>, #[serde(default)] attach: Option<String> }
impl Report {
    fn rest(&self, to: &mut Map<String, Value>) { if !self.description.is_null() { to.insert("description".into(), self.description.clone()); } for (k, v) in [("visibility", self.visibility.as_deref()), ("everyone", self.everyone.as_deref()), ("every", self.every.as_deref()), ("attach", self.attach.as_deref())] { if let Some(v) = v { to.insert(k.into(), v.into()); } } if let Some(r) = &self.recipients { to.insert("recipients".into(), json!(r)); } }
}
/// Held to what a widget is held to, and tried once, so a report that is kept also opens.
async fn sound(tx: &mut Tx, name: &str, kind: &str, set: &Value, filters: &Value) -> Result<Value> {
    let mut s = set.clone(); let start = s.as_object_mut().and_then(|m| m.remove("filters")); let c = dashboards::check(tx, &json!({"name": name, "widgets": [{"type": kind, "title": name, "settings": s}], "start_with": if filters.is_null() { start.unwrap_or_default() } else { filters.clone() }})).await?;
    dashboards::refuse_as(&c.problems, |at| at.strip_prefix("widgets[0].").unwrap_or(at).replace("start_with", "filters"))?; let mut s = c.widgets.first().map(|w| w["settings"].clone()).unwrap_or_default(); let f = &c.head["settings"]["filters"]; if f.is_object() { s["filters"] = f.clone(); } Ok(s)
}
fn answer(r: &Value) -> Value { let id: Uuid = r["id"].as_str().and_then(|i| i.parse().ok()).unwrap_or_default(); json!({"id": id, "name": r["name"], "description": r["description"], "type": r["type"], "settings": r["settings"], "visibility": r["visibility"], "everyone": r["everyone"], "every": r["every"], "recipients": r["recipients"], "attach": r["attach"], "url": platform::mail::absolute(&platform::path_of("saved_report", id, None))}) }
async fn report_h(ctx: Ctx, Json(b): Json<Report>) -> Result<(StatusCode, Json<Value>)> { let mut tx = ctx.tx().await?; let v = keep(&mut tx, b).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(v))) }
pub async fn make(tx: &mut Tx, b: Value) -> Result<Value> { keep(tx, serde_json::from_value(b).map_err(|e| crate::error::Error::Bad(format!("This isn't a report: {e}")))?).await }
async fn keep(tx: &mut Tx, b: Report) -> Result<Value> {
    let name = b.name.clone().unwrap_or_default(); if name.trim().is_empty() { return field("name", "Give the report a name"); } let kind = b.kind.clone().unwrap_or_default(); if !b.settings.is_object() { return field("settings", "Say what it shows, as in the settings of a dashboard widget"); }
    let s = sound(tx, name.trim(), &kind, &b.settings, &b.filters).await?; let mut row = Map::from_iter([("name".to_string(), name.trim().into()), ("type".into(), kind.into()), ("settings".into(), s), ("visibility".into(), "private".into())]); b.rest(&mut row);
    let r = crud::insert(tx, crud::resource("saved_reports")?, Value::Object(row)).await?; Ok(answer(&r))
}
async fn edit_h(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Report>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let res = crud::resource("saved_reports")?; let old = crud::fetch(&mut tx, res, id).await?; let mut row = Map::new(); if let Some(n) = &b.name { row.insert("name".into(), n.trim().into()); }
    if !b.settings.is_null() || !b.filters.is_null() || b.kind.is_some() {
        let was = old["type"].as_str().unwrap_or_default(); let kind = b.kind.as_deref().unwrap_or(was); let mut s = if b.settings.is_null() { old["settings"].clone() } else { settings(&old["settings"], &b.settings) }; if kind != was { dashboards::fitting(kind, &mut s); }
        row.insert("settings".into(), sound(&mut tx, b.name.as_deref().or(old["name"].as_str()).unwrap_or("Report"), kind, &s, &b.filters).await?); row.insert("type".into(), kind.into());
    }
    b.rest(&mut row); if row.is_empty() { return bad("Say what to change: name, description, type, settings, filters, visibility, every, recipients or attach"); }
    let r = crud::update(&mut tx, res, id, Value::Object(row)).await?; versions::touch(&mut tx, "saved_report", id); tx.commit().await?; Ok(Json(answer(&r)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn parts_are_laid_over_the_old() {
        let old = json!({"query": {"source": "deals", "measure": {"agg": "sum", "field": "value"}, "group_by": [{"field": "status"}], "filter": {"field": "a", "op": "eq", "value": 1}}, "look": {"palette": "sea", "values": {"won": "#0a0"}}});
        assert_eq!(settings(&old, &json!({"query": {"measure": "count"}}))["query"]["measure"], json!({"agg": "count"})); let s = settings(&old, &json!({"look": {"palette": null, "values": {"lost": "#a00"}}})); assert_eq!(s["look"], json!({"values": {"won": "#0a0", "lost": "#a00"}})); assert_eq!(s["query"], old["query"]);
        assert_eq!(settings(&old, &json!({"query": {"filter": {"and": []}}}))["query"]["filter"], json!({"and": []})); assert!(settings(&old, &json!({"query": {"filter": null}}))["query"].get("filter").is_none());
    }
    #[test] fn the_rest_makes_room() {
        let mut w = vec![json!({"x": 0, "y": 0, "w": 6, "h": 4}), json!({"x": 6, "y": 0, "w": 6, "h": 4}), json!({"x": 0, "y": 0, "w": 6, "h": 2})]; settle(&mut w, &[false, false, true]); assert_eq!((w[2]["y"].as_i64(), w[0]["y"].as_i64(), w[1]["y"].as_i64()), (Some(0), Some(2), Some(0)));
    }
}
