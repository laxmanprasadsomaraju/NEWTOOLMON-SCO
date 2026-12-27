//! Dashboards and reports as files: PDF, Excel, CSV and pictures, made here from the same figures and looks the page shows, so
//! the app, the API, MCP, the CLI and the schedule all hand out the same thing. Worked out with the rights of whoever asks.
pub mod make;
use super::{dashboards::{self, Shape}, fields::{Label, Source, decorate, label_sql}, saved};
use crate::{agreements::paper, boards::files, business::util::org, crud, ctx::{App, Ctx, Tx, hash_token, new_token}, error::{Error, Result, bad, field, not_found}, platform::mail, security};
use axum::{Json, Router, body::Body, extract::{Path, Query}, http::{HeaderValue, StatusCode, header}, response::{IntoResponse, Response}, routing::{get, post}};
use base64::{Engine, engine::general_purpose::STANDARD};
use keystead_charts::{Widget, figures::long_day};
use make::{Format, Orientation, Part}; pub use make::{Content, Sheet};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/exports", post(export_h)).route("/exports/{id}", get(fetch_h)) }

/// How long a link to a file works, and the largest file one can be made for.
const MINUTES: i32 = 15; const LARGEST: usize = 25 * 1024 * 1024; /** What fits in an answer to an agent. */ const INLINE: usize = 220_000;
/// Drawing takes a core for a moment; more at once would slow everybody down.
static ROOM: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

#[derive(Deserialize, Default)] #[serde(default, deny_unknown_fields)]
pub struct Ask {
    /// dashboard, report (a saved one) or draft (one that isn't kept: `type` and `settings`).
    pub what: String, pub id: Option<Uuid>, pub name: String, #[serde(rename = "type")] pub kind: String, pub settings: Value,
    /** As on the page: what the person sees now. Left out: what it opens with. */ pub filters: Value, /** Only these widgets of a dashboard. */ pub widgets: Vec<Uuid>,
    pub format: String, pub paper: String, pub orientation: String, pub theme: String, /** file, link or base64. */ #[serde(rename = "as")] pub how: String,
}
fn one<'a>(name: &str, v: &'a str, of: &[&'a str]) -> Result<&'a str> { if v.is_empty() { return Ok(of[0]); }
if of.contains(&v) { Ok(v) } else { Err(Error::Field { field: name.into(), message: format!("Choose one of {}", of.join(", ")) }) } }

async fn export_h(ctx: Ctx, Json(b): Json<Ask>) -> Result<Response> {
    ctx.may("exports")?; let how = one("as", &b.how, &["file", "link", "base64"])?.to_string(); let made = options(&b)?;
    ctx.app.limits.take("export", &ctx.user.to_string(), 30, 60)?;
    let mut tx = ctx.tx().await?; let sheet = gather(&mut tx, &b).await?;
    security::log::add(&mut tx, "exported", if b.what == "dashboard" { "dashboard" } else { "saved_report" }, b.id, &sheet.name, json!({"format": made.format.ext(), "as": how, "filters": sheet.filters.iter().map(|f| f.0.clone()).collect::<Vec<_>>()}));
    tx.commit().await?; let f = draw(sheet, made).await?;
    if how == "file" { return respond(f.name, f.mime, f.bytes); }
    if how == "base64" { if f.bytes.len() > INLINE { return bad(format!("This file has {} KB, too much for an answer. Ask for it with \"as\": \"link\"", f.bytes.len() / 1024)); } return Ok(Json(json!({"name": f.name, "mime": f.mime, "size": f.bytes.len(), "base64": STANDARD.encode(&f.bytes)})).into_response()); }
    if f.bytes.len() > LARGEST { return bad("This file is too large for a link. Export fewer widgets, or a shorter period."); }
    let mut tx = ctx.tx().await?; let key = new_token("");
    // Only the latest few stay, so nobody fills the disk with them.
    sqlx::query("delete from export_files where user_id = cur_user() and key_hash is not null and (expires_at < now() or id not in (select id from export_files where user_id = cur_user() and key_hash is not null order by created_at desc limit 9))").execute(&mut *tx.c).await?;
    let (id, until): (Uuid, chrono::DateTime<chrono::Utc>) = sqlx::query_as("insert into export_files (key_hash, name, mime, body, expires_at) values ($1, $2, $3, $4, now() + make_interval(mins => $5)) returning id, expires_at").bind(hash_token(&key)).bind(&f.name).bind(f.mime).bind(&f.bytes).bind(MINUTES).fetch_one(&mut *tx.c).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({"id": id, "name": f.name, "mime": f.mime, "size": f.bytes.len(), "url": mail::absolute(&format!("/api/v1/exports/{id}?key={key}")), "expires_at": until, "note": format!("Works for {MINUTES} minutes and only for you, signed in to Keystead or with your token.")}))).into_response())
}
#[derive(Deserialize)] struct Key { #[serde(default)] key: String }
/// The file behind a link. Only for the person it was made for, whoever else has the address.
async fn fetch_h(ctx: Ctx, Path(id): Path<Uuid>, Query(k): Query<Key>) -> Result<Response> {
    ctx.may("exports")?; let mut tx = ctx.tx().await?;
    let row: Option<(String, String, Vec<u8>)> = sqlx::query_as("update export_files set taken = taken + 1 where id = $1 and key_hash = $2 and user_id = cur_user() and expires_at > now() and taken < 10 returning name, mime, body").bind(id).bind(hash_token(&k.key)).fetch_optional(&mut *tx.c).await?;
    let (name, mime, body) = row.ok_or_else(|| not_found("File"))?; tx.commit().await?; respond(name, &mime, body)
}
fn respond(name: String, mime: &str, bytes: Vec<u8>) -> Result<Response> {
    let mut r = Response::new(Body::from(bytes)); for (k, v) in [(header::CONTENT_TYPE, mime.to_string()), (header::CONTENT_DISPOSITION, files::disposition(true, &name)), (header::CACHE_CONTROL, "private, no-store".into()), (header::REFERRER_POLICY, "no-referrer".into()), (header::CONTENT_SECURITY_POLICY, "default-src 'none'; style-src 'unsafe-inline'; sandbox".into())] { r.headers_mut().insert(k, HeaderValue::from_str(&v).map_err(|e| Error::Internal(e.into()))?); } Ok(r)
}
/// Puts a file by for the mail it goes with. Nobody can fetch it: it has no key.
pub async fn keep(tx: &mut Tx, f: &File, by: Uuid) -> Result<Uuid> { if f.bytes.len() > LARGEST { return bad("This file is too large for a mail"); } Ok(sqlx::query_scalar("insert into export_files (user_id, name, mime, body, expires_at) values ($1, $2, $3, $4, now() + interval '9 days') returning id").bind(by).bind(&f.name).bind(f.mime).bind(&f.bytes).fetch_one(&mut *tx.c).await?) }
/// Clears files nobody can fetch any more.
pub async fn sweep(c: &mut sqlx::PgConnection) -> Result<()> { sqlx::query("delete from export_files where expires_at < now()").execute(c).await?; Ok(()) }

pub struct Made { pub format: Format, pub letter: bool, pub orientation: Orientation, pub dark: bool }
pub fn options(b: &Ask) -> Result<Made> {
    Ok(Made { format: Format::of(one("format", &b.format, &["pdf", "xlsx", "csv", "png", "svg"])?), letter: one("paper", &b.paper, &["a4", "letter"])? == "letter", orientation: match one("orientation", &b.orientation, &["auto", "portrait", "landscape"])? { "portrait" => Orientation::Portrait, "landscape" => Orientation::Landscape, _ => Orientation::Auto }, dark: one("theme", &b.theme, &["light", "dark"])? == "dark" })
}
pub struct File { pub name: String, pub mime: &'static str, pub bytes: Vec<u8> }
pub async fn draw(s: Sheet, m: Made) -> Result<File> {
    let _turn = ROOM.acquire().await.map_err(|e| Error::Internal(e.into()))?;
    tokio::task::spawn_blocking(move || make::file(&s, &m)).await.map_err(|e| Error::Internal(e.into()))?
}

/// Everything the file will show, worked out as the caller of the transaction.
pub async fn gather(tx: &mut Tx, b: &Ask) -> Result<Sheet> {
    let o = org(tx).await?; let id = || b.id.ok_or_else(|| Error::Field { field: "id".into(), message: "Say which one, by its id".into() });
    let by = match tx.who.user { Some(u) => sqlx::query_scalar("select name from users where id = $1").bind(u).fetch_optional(&mut *tx.c).await?.unwrap_or_default(), None => String::new() };
    let mut s = Sheet { currency: o.base.clone(), week_start: o.week_start as u32, today: o.today, by, org: o.name.clone(), brand: paper::brand(tx).await?, ..Sheet::empty(o.today) }; let (list, mut filters, controls): (Vec<Value>, Value, Value);
    match b.what.as_str() {
        "dashboard" => {
            let (d, w) = dashboards::load(tx, id()?).await?; (filters, controls) = dashboards::choices(&d, b.filters.clone()); s.name = text(&d["name"]); s.about = text(&d["description"]); s.look = d["settings"]["look"].clone(); s.path = format!("/dashboards/{}", id()?);
            list = w.into_iter().filter(|w| b.widgets.is_empty() || w["id"].as_str().and_then(|i| i.parse().ok()).is_some_and(|i| b.widgets.contains(&i))).collect();
            if !b.widgets.is_empty() && list.is_empty() { return field("widgets", "None of these widgets is on this dashboard"); }
        }
        "report" => { let r = crud::fetch(tx, crud::resource("saved_reports")?, id()?).await?; controls = dashboards::usual(); filters = if b.filters.is_object() { b.filters.clone() } else { r["settings"]["filters"].clone() }; s.name = text(&r["name"]); s.about = text(&r["description"]); s.path = format!("/reports/saved/{}", id()?); s.single = true; list = vec![json!({"type": r["type"], "title": r["name"], "settings": r["settings"], "x": 0, "y": 0, "w": 12, "h": 6})]; }
        "draft" => {
            if dashboards::kind(&b.kind).is_none() { return field("type", "Send the widget type, one of those describe_dashboards lists"); }
            if !b.settings.is_object() || b.settings.to_string().len() > 60_000 { return field("settings", "Send the settings as an object of up to 60,000 characters"); }
            super::look::must("settings.look", &b.settings["look"], super::look::LOOK)?; controls = dashboards::usual(); filters = if b.filters.is_object() { b.filters.clone() } else { b.settings["filters"].clone() }; s.name = Some(b.name.trim().chars().take(200).collect::<String>()).filter(|n| !n.is_empty()).unwrap_or_else(|| "Report".into()); s.single = true;
            list = vec![json!({"type": b.kind, "title": s.name, "settings": b.settings, "x": 0, "y": 0, "w": 12, "h": 6})];
        }
        _ => return field("what", "Choose dashboard, report or draft"),
    }
    let brands = super::look::brands(tx).await?; super::look::with_brand(&mut s.look, &brands);
    if list.is_empty() { return bad("There is nothing on this dashboard yet, so there is nothing to export"); }
    if list.len() > 200 { return bad("Export at most 200 widgets at once. Name the ones you need in `widgets`"); }
    if let Some(w) = super::look::views("filters.tables", &filters["tables"]).into_iter().next() { return field("filters", format!("{}: {}", w.at, if w.message.is_empty() { format!("Choose from {}", w.from.join(", ")) } else { w.message })); }
    dashboards::by_key(&mut filters, &controls); s.filters = in_words(tx, &filters, &controls, &o).await?;
    for mut w in list { super::linked::real(tx, &mut w).await?; super::look::with_brand(&mut w["settings"]["look"], &brands); s.parts.push(part(tx, &w, &filters, &controls, &s).await?); }
    Ok(s)
}
fn text(v: &Value) -> String { v.as_str().unwrap_or_default().trim().into() }

async fn part(tx: &mut Tx, w: &Value, filters: &Value, controls: &Value, sheet: &Sheet) -> Result<Part> {
    let place = |k: &str, d: f64| w[k].as_f64().unwrap_or(d); let mut p = Part { id: w["id"].as_str().and_then(|i| i.parse().ok()).unwrap_or_default(), linked: !w["linked"].is_null(), x: place("x", 0.0), y: place("y", 0.0), w: place("w", 6.0).clamp(1.0, 12.0), h: place("h", 4.0).max(1.0), title: text(&w["title"]), ..Default::default() }; let kind = text(&w["type"]);
    if super::linked::gone(w) { if p.title.is_empty() { p.title = "Report".into(); } p.content = Content::Said(format!("{}.", super::linked::GONE)); return Ok(p); }
    let Some(k) = dashboards::kind(&kind) else { p.content = Content::Said("This kind of widget isn’t known here.".into()); return Ok(p) };
    let mut set = w["settings"].as_object().cloned().unwrap_or_default(); dashboards::spell_out(&mut set); if p.title.is_empty() && kind != "text" { p.title = k.label.into(); }
    match k.shape {
        Shape::Text => { p.content = Content::Words(set.get("content").cloned().unwrap_or_default()); return Ok(p) } Shape::Date => { p.content = match keystead_charts::draw::countdown(&Value::Object(set), sheet.today) { Some((big, under)) => Content::Big(big, under), None => Content::Said("No date is set.".into()) }; return Ok(p) }
        Shape::Url => { p.content = Content::Said("Another web page. Open the dashboard to see it.".into()); return Ok(p) } Shape::Picture => { let about = text(&w["settings"]["alt"]); p.content = Content::Said(if about.is_empty() { "A picture. Open the dashboard to see it.".into() } else { format!("Picture: {about}") }); return Ok(p) } Shape::Board | Shape::MaybeBoard | Shape::Planner => { p.content = Content::Said(format!("{} can’t be put in a file. Open the dashboard to see it.", k.label)); return Ok(p) } _ => {}
    }
    // On the page a list stops at what fits; a file has room for all that may be loaded at once.
    if k.shape == Shape::Records && !set.contains_key("limit") { set.insert("limit".into(), 500.into()); }
    // A chart that was clicked keeps showing everything, as on the page.
    let mut own = filters.clone(); if let Some(l) = own["cross"].as_array_mut() { l.retain(|c| c["from"].is_null() || c["from"] != w["id"]); }
    sqlx::query("savepoint export_widget").execute(&mut *tx.c).await?;
    let mut a = match dashboards::answer(tx, k, &set, &own, controls, false, &Value::Null).await { Ok(a) => a, Err(e) if e.parts().0.is_server_error() => return Err(e), Err(e) => { sqlx::query("rollback to savepoint export_widget").execute(&mut *tx.c).await?; p.content = Content::Said(e.parts().2); return Ok(p) } };
    let missed: Vec<String> = a["left_out"].as_array().into_iter().flatten().filter_map(|k| { let k = k.as_str()?; Some(controls.as_array()?.iter().find(|c| c["key"] == k).map_or("a selection".into(), |c| text(&c["label"]).to_lowercase())) }).collect(); if !missed.is_empty() { p.said.push(format!("Not filtered by {}.", missed.join(", "))); }
    if let (Some(n), Some(r)) = (a["data"]["total"].as_u64(), a["data"]["rows"].as_array()) && k.shape == Shape::Records && n as usize > r.len() { p.said.push(format!("The first {} of {n}.", r.len())); }
    let title = p.title.clone(); p.content = Content::Figures(Box::new(Widget { kind, title, settings: Value::Object(set), data: a["data"].take(), before: a["before"].take(), trend: a["trend"].take(), slots: a["slots"].take(), page: sheet.look.clone(), currency: sheet.currency.clone(), week_start: sheet.week_start, dark: false, view: filters["tables"][w["id"].as_str().unwrap_or("report")].clone() })); Ok(p)
}

const PERIODS: &[(&str, &str)] = &[("this_week", "This week"), ("last_week", "Last week"), ("this_month", "This month"), ("last_month", "Last month"), ("this_quarter", "This quarter"), ("last_quarter", "Last quarter"), ("this_year", "This year"), ("last_30", "Last 30 days"), ("last_90", "Last 90 days"), ("next_30", "Next 30 days")];
/// What was chosen, in words the reader may know: names they can't see stay out.
pub async fn in_words(tx: &mut Tx, f: &Value, controls: &Value, o: &crate::business::util::Org) -> Result<Vec<(String, String)>> {
    let mut out = vec![];
    for c in controls.as_array().into_iter().flatten() {
        let Some(v) = dashboards::chosen(c, f) else { continue }; let name = text(&c["label"]);
        if c["kind"] == "period" { let Some((a, z)) = saved::span(v, o.today, o.week_start) else { continue }; let days = format!("{} to {}", long_day(&a.to_string()), long_day(&z.to_string())); out.push((name, match PERIODS.iter().find(|p| v["period"] == p.0) { Some(p) => format!("{} ({days})", p.1), None => days })); continue; }
        let label = match c["kind"].as_str() { Some("person") => Label::People, Some("record") => Label::Row(text(&c["of"])), _ => match (c["source"].as_str(), c["field"].as_str()) { (Some(s), Some(k)) => label_of(tx, s, k).await?, _ => Label::None } };
        let l: Vec<Value> = v.as_array().cloned().unwrap_or_else(|| vec![v.clone()]); let mut names = vec![]; for x in l.iter().take(12) { names.push(if x == "me" { "Me".into() } else { named(tx, &label, x).await? }); } if l.len() > 12 { names.push(format!("and {} more", l.len() - 12)); } out.push((name, names.join(", ")));
    }
    for c in f["cross"].as_array().into_iter().flatten().take(8) { let (Some(s), Some(k)) = (c["source"].as_str(), c["field"].as_str()) else { continue }; let label = label_of(tx, s, k).await?; let v = match c["bucket"].as_str() { Some(b) => keystead_charts::figures::bucket_label(&keystead_charts::look::key_of(&c["value"]), b), None => named(tx, &label, &c["value"]).await? }; out.push(("Selected".into(), v)); }
    Ok(out)
}
async fn label_of(tx: &mut Tx, source: &str, name: &str) -> Result<Label> { match Source::open(tx, source, &[name.to_string()], &[]).await { Ok(s) => Ok(s.field(tx, name).map_or(Label::None, |f| f.label)), Err(e) if e.parts().0.is_server_error() => Err(e), Err(_) => Ok(Label::None) } }
async fn named(tx: &mut Tx, l: &Label, v: &Value) -> Result<String> {
    if v.is_null() { return Ok("None".into()); }
    if let Some(sql) = label_sql(tx, l, "$1") { let n: Option<String> = sqlx::query_scalar(&format!("select ({sql})::text")).bind(v.as_str().unwrap_or_default()).fetch_one(&mut *tx.c).await?; return Ok(n.unwrap_or_else(|| "Unavailable".into())); }
    let mut m = Map::from_iter([("v".to_string(), v.clone())]); decorate(&mut m, "v", l); Ok(keystead_charts::look::key_of(m.get("v_label").unwrap_or(v)))
}
