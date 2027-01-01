//! Links and outside mails show a page with the rights of whoever made them. What others changed on it since shows once that person says so, or when it comes to the
//! same with the rights of everyone who changed it. Whatever can't be told counts as different.
use super::{access, dashboards::{self, Figures, Preview}, export::{self, Ask, Content, Sheet}, formulas::kept, linked};
use crate::{agents::{Agent, later}, ctx::{App, Ctx, Tx, Who}, error::{Error, Result, not_found}, platform::{self, notify::{self, Notice}}};
use axum::{Json, Router, extract::Path, routing::{get, post}};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::{collections::{BTreeMap, BTreeSet, HashMap, HashSet}, future::Future, pin::Pin};
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new().route("/share-links/{id}/waiting", get(link_waiting)).route("/share-links/{id}/confirm", post(link_confirm))
        .route("/dashboard-schedules/{id}/waiting", get(mail_waiting)).route("/dashboard-schedules/{id}/confirm", post(mail_confirm))
}
pub const NOT_HERE: &str = "This part isn’t available here";
/// More people than this on one part are not worked out one by one.
const MOST: usize = 3;
/// The words over a file that say what it is narrowed to are looked at like a part of their own.
const HEAD: Uuid = Uuid::nil();

#[derive(Clone, Copy, PartialEq)] pub enum Way { Link, Mail }
impl Way {
    fn table(self) -> &'static str { match self { Way::Link => "share_links", Way::Mail => "dashboard_schedules" } }
    /// What an agent's mark on it is filed under.
    fn mark(self) -> &'static str { match self { Way::Link => "share_link", Way::Mail => "dashboard_schedule" } }
}
/// Who somebody was when they changed a page: themselves, or an agent of theirs.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)] pub struct Author { user: Option<Uuid>, agent: Option<Uuid> }
/// One link or mail, and what whoever made it stands by.
pub struct Stand { way: Way, id: Uuid, kind: String, page: Uuid, by: Option<Uuid>, agent: Option<Uuid>, stood: Value, held: Option<Value> }
/// Who changed each page since, and up to which version.
#[derive(Default)] pub struct Since { of: BTreeMap<Uuid, BTreeSet<Author>>, up_to: Value, links: HashMap<Uuid, Uuid>, /** The metric and kept formulas each part is worked out with. */ formulas: HashMap<Uuid, Vec<Uuid>> }
impl Since {
    pub fn nobody(&self) -> bool { self.of.is_empty() }
    fn all(&self) -> BTreeSet<Author> { self.of.values().flatten().copied().collect() }
    /// Those whose changes a part may come from: everyone on the page, on the report it follows, and on the metric and formulas behind it.
    fn on(&self, page: Uuid, part: Uuid) -> BTreeSet<Author> { [Some(&page), self.links.get(&part)].into_iter().flatten().chain(self.formulas.get(&part).into_iter().flatten()).filter_map(|p| self.of.get(p)).flatten().copied().collect() }
}

/// Written with each version, in the same turn, so numbers follow each other. Where widgets stand is nobody's figures, so moving them isn't noted.
pub async fn changed(tx: &mut Tx, kind: &str, id: Uuid, n: i32) -> Result<()> {
    let agent = tx.who.agent.as_ref().map(|a| a.id); let done = sqlx::query("update report_authors set n = $5 where object_type = $1 and object_id = $2 and user_id is not distinct from $3 and agent_id is not distinct from $4").bind(kind).bind(id).bind(tx.who.user).bind(agent).bind(n).execute(&mut *tx.c).await?.rows_affected();
    if done == 0 { sqlx::query("insert into report_authors (object_type, object_id, user_id, agent_id, n) values ($1, $2, $3, $4, $5)").bind(kind).bind(id).bind(tx.who.user).bind(agent).bind(n).execute(&mut *tx.c).await?; } Ok(())
}
/// The reports a dashboard's widgets follow: widget and report.
async fn follows(tx: &mut Tx, kind: &str, page: Uuid) -> Result<Vec<(Uuid, Uuid)>> {
    if kind != "dashboard" { return Ok(vec![]); }
    Ok(sqlx::query_as("select id, (settings->>'report_id')::uuid from widgets where dashboard_id = $1 and deleted_at is null and pg_input_is_valid(settings->>'report_id', 'uuid')").bind(page).fetch_all(&mut *tx.c).await?)
}
/// The metric and the kept formulas behind each part of a page, with their version. Formulas are named by it, by the report it follows, by the metric or by the page's filters, and some read others in turn.
/// Only as far as `tx` may look, so whoever has to know all of them asks as the system.
async fn formulas(tx: &mut Tx, kind: &str, page: Uuid) -> Result<HashMap<Uuid, Vec<(Uuid, i32)>>> {
    let sql = match kind {
        "dashboard" => "select w.id, w.settings, d.settings, r.settings from widgets w join dashboards d on d.id = w.dashboard_id left join saved_reports r on r.id = case when pg_input_is_valid(w.settings->>'report_id', 'uuid') then (w.settings->>'report_id')::uuid end and r.deleted_at is null and report_access(r.id) <> 'none' where w.dashboard_id = $1 and w.deleted_at is null",
        "saved_report" => "select id, settings, null::jsonb, null::jsonb from saved_reports where id = $1", _ => return Ok(HashMap::new()) };
    let parts: Vec<(Uuid, Value, Option<Value>, Option<Value>)> = sqlx::query_as(sql).bind(page).fetch_all(&mut *tx.c).await?; let mut out: HashMap<Uuid, Vec<(Uuid, i32)>> = HashMap::new(); let mut all: Vec<(Uuid, i32)> = vec![];
    for (id, own, around, report) in parts {
        let said = report.unwrap_or(own); let metric: Option<Value> = match said["metric"].as_str() { Some(m) => sqlx::query_scalar("select to_jsonb(m) from metrics m where key = $1 and deleted_at is null").bind(m).fetch_optional(&mut *tx.c).await?, None => None };
        let Some(source) = [&said["query"]["source"], &said["source"]].into_iter().chain(metric.as_ref().map(|m| &m["source"])).find_map(|s| s.as_str()).map(String::from) else { continue };
        let mut l = kept::behind(tx, &source, &json!([said, around, metric])).await?;
        if let Some(m) = metric.as_ref().and_then(|m| uid(&m["id"])) { l.push((m, sqlx::query_scalar("select coalesce(max(n), 0) from formula_authors where formula_id = $1").bind(m).fetch_one(&mut *tx.c).await?)); } all.extend(l.iter().copied()); if !l.is_empty() { out.insert(id, l); }
    }
    if kind == "dashboard" && !all.is_empty() { all.sort(); all.dedup(); out.insert(HEAD, all); } Ok(out)
}
/// The latest version of the page and of each report, metric and kept formula on it that the caller may open: what somebody stands by who makes a link now.
pub async fn now(tx: &mut Tx, kind: &str, page: Uuid) -> Result<Value> {
    if !matches!(kind, "dashboard" | "saved_report") { return Ok(json!({})); }
    let l: Vec<Uuid> = follows(tx, kind, page).await?.into_iter().map(|x| x.1).collect();
    let l: Vec<(Uuid, i32)> = sqlx::query_as("select object_id, max(n) from report_versions where object_type = $1 and object_id = $2 or object_type = 'saved_report' and object_id = any($3) and report_access(object_id) <> 'none' group by 1").bind(kind).bind(page).bind(l).fetch_all(&mut *tx.c).await?;
    let used = formulas(tx, kind, page).await?; Ok(Value::Object(l.into_iter().chain(used.into_values().flatten()).map(|(i, n)| (i.to_string(), n.into())).collect()))
}
pub async fn of(tx: &mut Tx, way: Way, id: Uuid) -> Result<Stand> {
    type R = (String, Uuid, Option<Uuid>, Value, Option<Value>);
    let sql = match way { Way::Link => "select object_type, object_id, created_by, stood, held from share_links where id = $1", Way::Mail => "select 'dashboard', dashboard_id, user_id, stood, held from dashboard_schedules where id = $1" };
    let (kind, page, by, stood, held): R = sqlx::query_as(sql).bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Link"))?; let agent = later::of(tx, way.mark(), id).await?.map(|a| a.0);
    Ok(Stand { way, id, kind, page, by, agent, stood, held })
}
/// Others who changed the page, a report on it, or a metric or formula behind it since. The one cost of a page nobody else changed.
pub async fn since(tx: &mut Tx, s: &Stand) -> Result<Since> {
    let links: HashMap<Uuid, Uuid> = follows(tx, &s.kind, s.page).await?.into_iter().collect(); let reports: Vec<Uuid> = links.values().copied().collect();
    let mut l: Vec<(Uuid, Option<Uuid>, Option<Uuid>, i32)> = sqlx::query_as("select object_id, user_id, agent_id, n from report_authors where object_type = $1 and object_id = $2 or object_type = 'saved_report' and object_id = any($3)").bind(&s.kind).bind(s.page).bind(reports).fetch_all(&mut *tx.c).await?;
    // Seen with the engine's own eyes: a formula its maker can't open is still one that others changed.
    let (kind, page) = (s.kind.clone(), s.page); let (used, more) = inside(tx, |tx| Box::pin(async move { let used = formulas(tx, &kind, page).await?; let mut ids: Vec<Uuid> = used.values().flatten().map(|x| x.0).collect(); ids.sort(); ids.dedup();
        let l: Vec<(Uuid, Option<Uuid>, Option<Uuid>, i32)> = if ids.is_empty() { vec![] } else { sqlx::query_as("select formula_id, user_id, agent_id, n from formula_authors where formula_id = any($1)").bind(ids).fetch_all(&mut *tx.c).await? }; Ok((used, l)) })).await?; l.extend(more);
    let mut up_to = Map::new(); let mut out = Since { links, formulas: used.into_iter().map(|(p, l)| (p, l.into_iter().map(|x| x.0).collect())).collect(), ..Default::default() };
    // Changing it oneself is standing by it. An agent doesn't do that for its person.
    let mut from: HashMap<Uuid, i64> = HashMap::new(); for (p, u, a, n) in &l { let e = from.entry(*p).or_insert_with(|| s.stood[p.to_string()].as_i64().unwrap_or(0)); if u.is_some() && *u == s.by && a.is_none() { *e = (*e).max(*n as i64); } }
    for (p, user, agent, n) in l {
        if n as i64 <= from[&p] || user.is_some() && user == s.by && (agent.is_none() || agent == s.agent) { continue; }
        out.of.entry(p).or_default().insert(Author { user, agent }); let k = p.to_string(); let most = up_to.get(&k).and_then(Value::as_i64).unwrap_or(0).max(n as i64); up_to.insert(k, most.into());
    }
    out.up_to = up_to.into(); Ok(out)
}

/// What is worked out again: the parts asked for, each with everything that leaves the house.
pub enum What<'a> { Dashboard(Uuid), Report(Uuid), File(&'a Ask) }
type Parts = HashMap<Uuid, Value>;
fn uid(v: &Value) -> Option<Uuid> { v.as_str()?.parse().ok() }
fn bare(mut data: Value) -> Value { for r in data["rows"].as_array_mut().into_iter().flatten().filter_map(Value::as_object_mut) { r.remove("_record"); } data }
pub fn of_figures(v: &Value) -> Parts { v["widgets"].as_array().into_iter().flatten().filter(|f| !linked::gone(f)).filter_map(|f| Some((uid(&f["id"])?, json!([f["type"], f["title"], f["settings"], bare(f["data"].clone()), f["before"], f["trend"], f["slots"]])))).collect() }
pub fn of_answer(id: Uuid, a: &Value) -> Parts { HashMap::from([(id, json!([bare(a["data"].clone()), a["before"], a["trend"], a["slots"]]))]) }
pub fn of_sheet(s: &Sheet) -> Parts {
    s.parts.iter().map(|p| (p.id, json!([p.title, p.said, match &p.content { Content::Nothing => Value::Null, Content::Words(v) => json!(["words", v]), Content::Big(a, b) => json!(["big", a, b]), Content::Said(t) => json!(["said", t]), Content::Figures(w) => json!([w.kind, w.settings, bare(w.data.clone()), w.before, w.trend, w.slots]) }]))).chain([(HEAD, json!(s.filters))]).collect()
}
/// The page as whoever `tx` is now would get it.
async fn worked(tx: &mut Tx, what: &What<'_>, parts: &[Uuid]) -> Result<Parts> {
    Ok(match what {
        What::Dashboard(id) => of_figures(&dashboards::figures(tx, *id, Figures { widgets: parts.to_vec(), ..Default::default() }).await?),
        What::Report(id) => of_answer(*id, &report(tx, *id).await?.ok_or_else(|| not_found("Report"))?),
        What::File(a) => of_sheet(&export::gather(tx, &Ask { what: a.what.clone(), id: a.id, filters: a.filters.clone(), format: a.format.clone(), widgets: parts.iter().copied().filter(|p| *p != HEAD).collect(), ..Default::default() }).await?),
    })
}
/// A saved report by itself, if the one asking may open it.
pub async fn report(tx: &mut Tx, id: Uuid) -> Result<Option<Value>> {
    if !platform::visible(tx, "saved_report", id).await? { return Ok(None); } let (kind, settings): (String, Value) = sqlx::query_as("select type, settings from saved_reports where id = $1").bind(id).fetch_one(&mut *tx.c).await?; let filters = settings["filters"].clone();
    Ok(Some(dashboards::preview(tx, Preview { kind, settings, filters, ..Default::default() }).await?))
}
/// The same with the rights of one author. Nothing when they are gone, may not open it, or anything else goes wrong.
async fn worked_as(tx: &mut Tx, a: Author, what: &What<'_>, parts: &[Uuid]) -> Result<Parts> {
    let Some(mut who) = (match a.user { Some(u) => platform::member(tx, u).await?, None => None }) else { return Ok(Parts::new()) };
    who.agent = match a.agent { Some(g) => match Agent::read(tx, g, None).await { Ok(g) => Some(g), Err(_) => return Ok(Parts::new()) }, None => None };
    let me = platform::become_who(tx, who).await?; sqlx::query("savepoint as_author").execute(&mut *tx.c).await?; let got = worked(tx, what, parts).await;
    if got.is_err() { sqlx::query("rollback to savepoint as_author").execute(&mut *tx.c).await?; } platform::become_who(tx, me).await?;
    if let Err(e) = &got && e.parts().0.is_server_error() { tracing::warn!(error = ?e, "a shared page couldn't be worked out for one of its authors"); } Ok(got.unwrap_or_default())
}
/// The parts that wait for whoever made the link or mail. `base` is what it shows with their rights.
pub async fn waits(tx: &mut Tx, s: &Stand, since: &Since, what: What<'_>, base: &Parts) -> Result<HashSet<Uuid>> {
    let mut out = HashSet::new(); if since.nobody() { return Ok(out); } let mut ask: BTreeMap<Author, Vec<Uuid>> = BTreeMap::new();
    // Once something waited, what is changed after that waits too, whatever it says.
    let later = s.held.as_ref().is_some_and(|h| *h != since.up_to);
    for p in base.keys() { let l = since.on(s.page, *p); if l.is_empty() { continue; }
        if later || l.len() > MOST || l.iter().any(|a| a.user.is_none()) { out.insert(*p); } else { for a in l { ask.entry(a).or_default().push(*p); } } }
    for (a, l) in ask {
        let l: Vec<Uuid> = l.into_iter().filter(|p| !out.contains(p)).collect(); if l.is_empty() { continue; }
        let theirs = worked_as(tx, a, &what, &l).await?; out.extend(l.into_iter().filter(|p| theirs.get(p) != base.get(p)));
    }
    Ok(out)
}
/// Keeps that something waits, and tells whoever made it, once for each page.
pub async fn tell(tx: &mut Tx, s: &Stand, since: &Since, waiting: usize) -> Result<()> {
    if waiting == 0 || s.held.is_some() { return Ok(()); }
    let told: bool = sqlx::query_scalar("select exists(select 1 from share_links where object_type = $1 and object_id = $2 and created_by is not distinct from $3 and held is not null and deleted_at is null) or $1 = 'dashboard' and exists(select 1 from dashboard_schedules where dashboard_id = $2 and user_id is not distinct from $3 and held is not null and deleted_at is null)").bind(&s.kind).bind(s.page).bind(s.by).fetch_one(&mut *tx.c).await?;
    sqlx::query(&format!("update {} set held = $2 where id = $1", s.way.table())).bind(s.id).bind(&since.up_to).execute(&mut *tx.c).await?; let Some(by) = s.by.filter(|_| !told) else { return Ok(()) };
    let name = platform::title_of(tx, &s.kind, s.page).await?; let who = names(tx, since).await?; let who = who.iter().filter_map(|w| w["name"].as_str()).collect::<Vec<_>>().join(", "); let (title, body) = (format!("Changes to “{name}” wait for you"), format!("{} changed it after you shared it. People outside don’t see {} until you choose “Show as it is now” {}.", if who.is_empty() { "Someone" } else { &who }, if waiting == 1 { "one part".into() } else { format!("{waiting} parts") }, if s.way == Way::Link { "under Share" } else { "under Email this dashboard" }));
    notify::notify(tx, &[by], Notice { kind: "share", title: &title, body: Some(&body), object_type: &s.kind, object_id: s.page }).await?; Ok(())
}
async fn names(tx: &mut Tx, since: &Since) -> Result<Vec<Value>> {
    let mut out = vec![]; for a in since.all() { out.push(sqlx::query_scalar("select jsonb_build_object('id', $1::uuid, 'name', (select name from users where id = $1), 'agent', (select name from agents where id = $2))").bind(a.user).bind(a.agent).fetch_one(&mut *tx.c).await?); } Ok(out)
}
/// Runs something with the engine's own eyes, for a caller whose right to it was looked at before.
async fn inside<T>(tx: &mut Tx, f: impl for<'a> FnOnce(&'a mut Tx) -> Pin<Box<dyn Future<Output = Result<T>> + Send + 'a>>) -> Result<T> { let me = platform::become_who(tx, Who::system(tx.who.org, tx.who.source)).await?; let r = f(tx).await?; platform::become_who(tx, me).await?; Ok(r) }
/// Who changed the page since, for the lists of links and mails.
pub async fn changed_by(tx: &mut Tx, way: Way, id: Uuid) -> Result<Vec<Value>> { inside(tx, |tx| Box::pin(async move { let s = of(tx, way, id).await?; let l = since(tx, &s).await?; names(tx, &l).await })).await }

// ── looking at it and saying yes ──
/// The page behind it, for those who may decide who sees it.
async fn may(ctx: &Ctx, tx: &mut Tx, way: Way, id: Uuid) -> Result<(String, Uuid)> {
    let row: Option<(String, Uuid)> = sqlx::query_as(match way { Way::Link => "select object_type, object_id from share_links where id = $1 and deleted_at is null and object_type in ('dashboard', 'saved_report')", Way::Mail => "select 'dashboard', dashboard_id from dashboard_schedules where id = $1 and deleted_at is null and outside <> '{}'" }).bind(id).fetch_optional(&mut *tx.c).await?;
    let (kind, page) = row.ok_or_else(|| not_found(if way == Way::Link { "Link" } else { "Schedule" }))?; if ctx.who.role == "guest" { return Err(not_found("Link")); }
    if kind == "dashboard" { dashboards::need(tx, page, "share").await?; } else { access::need(tx, access::Of::Report, page, "share").await?; } Ok((kind, page))
}
async fn waiting(ctx: Ctx, way: Way, id: Uuid) -> Result<Json<Value>> {
    ctx.app.limits.take("share-waiting", &ctx.user.to_string(), 60, 60)?; let mut tx = ctx.tx().await?; let (kind, page) = may(&ctx, &mut tx, way, id).await?; let as_of = now(&mut tx, &kind, page).await?;
    let (by, out) = inside(&mut tx, |tx| Box::pin(async move {
        let s = of(tx, way, id).await?; let l = since(tx, &s).await?; if l.nobody() { return Ok((vec![], HashSet::new())); }
        let ask; let what = match way { Way::Mail => { let (filters, format): (Option<Value>, String) = sqlx::query_as("select filters, format from dashboard_schedules where id = $1").bind(id).fetch_one(&mut *tx.c).await?; ask = Ask { what: "dashboard".into(), id: Some(s.page), filters: filters.unwrap_or_default(), format, ..Default::default() }; What::File(&ask) } Way::Link if s.kind == "dashboard" => What::Dashboard(s.page), Way::Link => What::Report(s.page) };
        let base = match later::behind_if_on(tx, s.by, way.mark(), id).await? { Some(w) => { let me = platform::become_who(tx, w).await?; sqlx::query("savepoint as_maker").execute(&mut *tx.c).await?; let got = worked(tx, &what, &[]).await; if got.is_err() { sqlx::query("rollback to savepoint as_maker").execute(&mut *tx.c).await?; } platform::become_who(tx, me).await?; got.unwrap_or_default() } None => Parts::new() };
        let held = waits(tx, &s, &l, what, &base).await?; Ok((names(tx, &l).await?, held))
    })).await?;
    let titles: Vec<(Uuid, String)> = if kind == "dashboard" { sqlx::query_as("select id, coalesce(nullif(title, ''), 'A part without a title') from widgets where dashboard_id = $1 and deleted_at is null order by y, x").bind(page).fetch_all(&mut *tx.c).await? } else { vec![(page, platform::title_of(&mut tx, &kind, page).await?)] };
    let mut parts: Vec<Value> = titles.into_iter().filter(|t| out.contains(&t.0)).map(|(i, t)| json!({"id": i, "title": t})).collect(); if out.contains(&HEAD) { parts.insert(0, json!({"id": null, "title": "What it is filtered by"})); }
    Ok(Json(json!({"changed_by": by, "parts": parts, "as_of": as_of})))
}
#[derive(Deserialize, Default)] #[serde(deny_unknown_fields)] struct Yes { /** `as_of` from what was looked at. Refused when something changed after that. */ #[serde(default)] as_of: Option<Value> }
/// Whoever says yes stands for the page as it is now, and what it shows follows their rights from here on.
async fn confirm(ctx: Ctx, way: Way, id: Uuid, b: Yes) -> Result<Json<Value>> {
    ctx.may("links")?; if way == Way::Mail { ctx.may("exports")?; } let mut tx = ctx.tx().await?; let (kind, page) = may(&ctx, &mut tx, way, id).await?;
    // Versions are written under these locks, so nothing slips in between looking and saying yes.
    let mut pages: Vec<Uuid> = follows(&mut tx, &kind, page).await?.into_iter().map(|x| x.1).chain([page]).collect(); pages.sort(); pages.dedup(); for p in pages { sqlx::query("select pg_advisory_xact_lock(hashtextextended($1::text, 32))").bind(p).execute(&mut *tx.c).await?; }
    let stood = now(&mut tx, &kind, page).await?; if b.as_of.is_some_and(|a| a != stood) { return Err(Error::Conflict("It was changed again just now. Look at it once more".into())); }
    sqlx::query(match way { Way::Link => "update share_links set created_by = cur_user(), stood = $2, held = null where id = $1", Way::Mail => "update dashboard_schedules set user_id = cur_user(), stood = $2, held = null where id = $1" }).bind(id).bind(&stood).execute(&mut *tx.c).await?; later::mark(&mut tx, way.mark(), id).await?;
    // It is the page they stand for, so their other links and mails of it follow. An agent speaks for the one it was asked about.
    if ctx.who.agent.is_none() {
        sqlx::query("update share_links s set stood = $3, held = null where object_type = $1 and object_id = $2 and created_by = cur_user() and deleted_at is null and not exists (select 1 from agent_marks m where m.kind = 'share_link' and m.object_id = s.id)").bind(&kind).bind(page).bind(&stood).execute(&mut *tx.c).await?;
        if kind == "dashboard" { sqlx::query("update dashboard_schedules s set stood = $2, held = null where dashboard_id = $1 and user_id = cur_user() and deleted_at is null and not exists (select 1 from agent_marks m where m.kind = 'dashboard_schedule' and m.object_id = s.id)").bind(page).bind(&stood).execute(&mut *tx.c).await?; }
    }
    let title = platform::title_of(&mut tx, &kind, page).await?; platform::audit(&mut tx, "confirmed", &kind, page, &title, match way { Way::Link => json!({"link_id": id}), Way::Mail => json!({"schedule_id": id}) }).await?;
    tx.commit().await?; Ok(Json(json!({"id": id, "as_of": stood})))
}
async fn link_waiting(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { waiting(ctx, Way::Link, id).await }
async fn mail_waiting(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { waiting(ctx, Way::Mail, id).await }
async fn link_confirm(ctx: Ctx, Path(id): Path<Uuid>, b: Option<Json<Yes>>) -> Result<Json<Value>> { confirm(ctx, Way::Link, id, b.map(|b| b.0).unwrap_or_default()).await }
async fn mail_confirm(ctx: Ctx, Path(id): Path<Uuid>, b: Option<Json<Yes>>) -> Result<Json<Value>> { confirm(ctx, Way::Mail, id, b.map(|b| b.0).unwrap_or_default()).await }

/// Takes out of a file what waits.
pub fn hold_back(s: &mut Sheet, out: &HashSet<Uuid>) {
    if out.contains(&HEAD) { s.filters.clear(); }
    for p in s.parts.iter_mut().filter(|p| out.contains(&p.id)) { if p.linked { p.title = "Report".into(); } p.content = Content::Said(format!("{NOT_HERE}.")); p.said.clear(); }
}
/// Whether this widget is one of them.
pub fn is_out(w: &Value, out: &HashSet<Uuid>) -> bool { uid(&w["id"]).is_some_and(|i| out.contains(&i)) }
