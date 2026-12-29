//! Links that open one object to people without an account. What leaves here is built field by field: a column added to a
//! table later stays private until someone lists it.
use super::limits::Client;
use crate::{business, auth, insight::stand::{self, NOT_HERE, Way, What}, ctx::{App, Ctx, Tx, Who, new_token}, error::{Error, Result, field, not_found}, events::{self, Ev}};
use axum::{Json, Router, extract::{Path, Query, State}, http::StatusCode, routing::{delete, get, post}};
use base64::Engine as _;
use chrono::{DateTime, Utc};
use keystead_core::{bank::{iban, scan}, filter::Filter, filter_eval};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new().route("/share-links", get(list).post(create)).route("/share-links/{id}", delete(revoke))
        .route("/public/share/{token}", post(open)).route("/public/share/{token}/frame", get(frame_h)).route("/public/share/{token}/file", post(file_h)).route("/public/share/{token}/decision", post(decide))
}
fn url(app: &App, token: &str) -> String { format!("{}/s/{token}", app.cfg.public_url.trim_end_matches('/')) }

pub(super) async fn decides(tx: &mut Tx, kind: &str, id: Uuid) -> Result<()> { match kind { "dashboard" => crate::insight::dashboards::need(tx, id, "share").await, "saved_report" => crate::insight::access::need(tx, crate::insight::access::Of::Report, id, "share").await, _ => Ok(()) } }
#[derive(Deserialize)] struct ListQ { object_type: String, object_id: Uuid }
async fn list(ctx: Ctx, Query(q): Query<ListQ>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    // The list contains working links, so seeing it takes the same right as making one.
    super::can_edit(&mut tx, &q.object_type, q.object_id).await?; decides(&mut tx, &q.object_type, q.object_id).await?;
    let mut rows: Vec<Value> = sqlx::query_scalar("select to_jsonb(s) - 'org_id' - 'custom' - 'password_hash' - 'deleted_at' - 'stood' - 'held' || jsonb_build_object('waiting', held is not null) || jsonb_build_object('has_password', password_hash is not null, 'url', $3 || token) from share_links s where object_type = $1 and object_id = $2 and deleted_at is null order by created_at desc")
        .bind(&q.object_type).bind(q.object_id).bind(url(&ctx.app, "")).fetch_all(&mut *tx.c).await?;
    if matches!(q.object_type.as_str(), "dashboard" | "saved_report") { for r in &mut rows { let Some(id) = r["id"].as_str().and_then(|i| i.parse().ok()) else { continue }; r["changed_by"] = stand::changed_by(&mut tx, Way::Link, id).await?.into(); } }
    Ok(Json(json!({"total": rows.len(), "data": rows})))
}
#[derive(Deserialize)] struct NewLink { object_type: String, object_id: Uuid, #[serde(default)] access: Option<String>, #[serde(default)] password: Option<String>, #[serde(default)] expires_at: Option<DateTime<Utc>>, #[serde(default)] view_id: Option<Uuid>, /** The part people can read, before the random one. */ #[serde(default)] name: Option<String>, /** Websites whose pages may show it. */ #[serde(default)] embed: Vec<String> }
/// `https://example.com`, as a browser compares it. One exact address each, never a pattern: nobody can say who gets a subdomain later.
fn site(s: &str) -> Option<String> {
    let s = s.trim().to_lowercase(); let h = s.strip_prefix("https://").unwrap_or(&s); let h = h.strip_suffix('/').unwrap_or(h); let (host, port) = h.split_once(':').map_or((h, None), |(a, b)| (a, Some(b))); if port.is_some_and(|p| p.parse::<u16>().is_err()) { return None; }
    let good = host.len() <= 200 && host.contains('.') && host.split('.').all(|l| !l.is_empty() && l.len() <= 63 && !l.starts_with('-') && !l.ends_with('-') && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')) && !host.chars().all(|c| c.is_ascii_digit() || c == '.');
    good.then(|| format!("https://{h}"))
}
async fn create(ctx: Ctx, Json(b): Json<NewLink>) -> Result<(StatusCode, Json<Value>)> {
    if !matches!(b.object_type.as_str(), "document" | "doc" | "dashboard" | "board" | "saved_report") { return field("object_type", "Only documents, docs, dashboards, saved reports and boards can be shared"); }
    if ctx.who.role == "guest" { return Err(Error::Forbidden("Guests can't create public links".into())); }
    ctx.may("links")?;
    let access = b.access.unwrap_or_else(|| "view".into());
    if !(access == "view" || (access == "approve" && b.object_type == "document")) { return field("access", "Access must be view, or approve for a document"); }
    if b.expires_at.is_some_and(|t| t <= Utc::now()) { return field("expires_at", "Pick a time in the future"); }
    let password = b.password.filter(|p| !p.is_empty());
    if password.as_ref().is_some_and(|p| p.chars().count() < 4 || p.len() > 256) { return field("password", "Use 4 characters or more"); }
    if !b.embed.is_empty() && !matches!(b.object_type.as_str(), "dashboard" | "saved_report") { return field("embed", "Only dashboards and reports can be shown inside other websites"); }
    if b.embed.len() > 20 { return field("embed", "Name at most 20 websites"); }
    let mut embed = vec![]; for s in &b.embed { match site(s) { Some(x) => if !embed.contains(&x) { embed.push(x) }, None => return field("embed", format!("“{}” isn’t a website. Write it like https://www.example.com", s.trim())) } }
    let name = crate::insight::addresses::readable(b.name.as_deref().unwrap_or_default());
    let mut tx = ctx.tx().await?;
    super::can_edit(&mut tx, &b.object_type, b.object_id).await?;
    if b.object_type == "document" && business::approval::private(&mut tx, b.object_id).await? { return Err(Error::Conflict("This has to be approved before anybody outside sees it".into())); }
    // Only those who decide who sees a dashboard or report may show it to the world.
    decides(&mut tx, &b.object_type, b.object_id).await?;
    if let Some(v) = b.view_id {
        let ok: bool = sqlx::query_scalar("select exists(select 1 from views where id = $1 and board_id = $2 and deleted_at is null)").bind(v).bind(b.object_id).fetch_one(&mut *tx.c).await?;
        if !ok { return field("view_id", "That view isn't on this board"); }
    }
    let hash = match password { Some(p) => Some(auth::hash_secret(p).await?), None => None };
    let token = new_token(&if name.is_empty() { String::new() } else { format!("{name}-") });
    let stood = stand::now(&mut tx, &b.object_type, b.object_id).await?;
    let id: Uuid = sqlx::query_scalar("insert into share_links (object_type, object_id, token, password_hash, access, expires_at, view_id, embed, stood) values ($1,$2,$3,$4,$5,$6,$7,$8,$9) returning id")
        .bind(&b.object_type).bind(b.object_id).bind(&token).bind(hash).bind(&access).bind(b.expires_at).bind(b.view_id).bind(&embed).bind(stood).fetch_one(&mut *tx.c).await?;
    crate::agents::later::mark(&mut tx, "share_link", id).await?;
    log(&mut tx, "shared", &b.object_type, b.object_id, json!({"link_id": id, "access": access, "embed": embed})).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({"id": id, "url": url(&ctx.app, &token), "token": token, "access": access, "embed": embed}))))
}
async fn revoke(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> {
    let mut tx = ctx.tx().await?;
    let row: Option<(String, Uuid)> = sqlx::query_as("select object_type, object_id from share_links where id = $1 and deleted_at is null for update").bind(id).fetch_optional(&mut *tx.c).await?;
    let (kind, object) = row.ok_or_else(|| not_found("Link"))?;
    super::can_edit(&mut tx, &kind, object).await?;
    sqlx::query("update share_links set deleted_at = now() where id = $1").bind(id).execute(&mut *tx.c).await?;
    log(&mut tx, "unshared", &kind, object, json!({"link_id": id})).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
async fn log(tx: &mut Tx, verb: &str, kind: &str, id: Uuid, data: Value) -> Result<()> {
    let title = super::title_of(tx, kind, id).await?;
    crate::security::log::add(tx, verb, kind, Some(id), &title, data.clone());
    events::emit(tx, Ev { verb, object_type: kind, object_id: id, board_id: (kind == "board").then_some(id), title: Some(&title), data }).await?;
    Ok(())
}

// ── without an account ──
struct Link { id: Uuid, kind: String, object: Uuid, access: String, view: Option<Uuid>, decided: bool }
/// Finds the link in whichever organisation it belongs to, checks its password, and opens a transaction there.
async fn resolve(app: &App, client: &Client, token: &str, password: Option<String>) -> Result<(Tx, Link)> {
    app.limits.take("share", &client.ip, 120, 60)?;
    type Row = (Uuid, Uuid, String, Uuid, String, Option<String>, Option<Uuid>, bool);
    let row: Option<Row> = { let mut c = Tx::all_orgs(&app.pool).await?; sqlx::query_as("select org_id, id, object_type, object_id, access, password_hash, view_id, decided_at is not null from share_links where token = $1 and deleted_at is null and org_gate(org_id, null)->>'links' <> 'nobody' and (expires_at is null or expires_at > now())").bind(token).fetch_optional(&mut *c).await? };
    let (org, id, kind, object, access, hash, view, decided) = row.ok_or_else(|| not_found("Link"))?;
    if hash.is_some() {
        let Some(p) = password.filter(|p| !p.is_empty()) else { return field("password", "This link is protected. Enter its password.") };
        let key = format!("{id}:{}", client.ip);
        app.limits.take("share-password", &key, 10, 900)?;
        if !auth::verify_password(p, hash).await? { return field("password", "That password is incorrect"); }
        app.limits.refund("share-password", &key);
    }
    let mut tx = Tx::begin(&app.pool, Who::system(org, "system")).await?;
    // A link an agent made is closed while the agent is off.
    if !super::visible(&mut tx, &kind, object).await? || crate::agents::later::stopped(&mut tx, "share_link", id).await? { return Err(not_found("Link")); }
    if kind == "document" && business::approval::private(&mut tx, object).await? { return Err(not_found("Link")); }
    Ok((tx, Link { id, kind, object, access, view, decided }))
}

#[derive(Deserialize, Default)] struct Open { #[serde(default)] password: Option<String>, /** Shown inside another website. */ #[serde(default)] embedded: bool }
/// Which websites may show this link's page. The web app puts them in that page's header; no link and no website look the same.
async fn frame_h(State(app): State<App>, Path(token): Path<String>) -> Result<Json<Value>> {
    let mut c = Tx::all_orgs(&app.pool).await?; let l: Option<Vec<String>> = sqlx::query_scalar("select embed from share_links where token = $1 and deleted_at is null and object_type in ('dashboard', 'saved_report') and org_gate(org_id, null)->>'links' <> 'nobody' and not org_gate(org_id, null)->'stops' ? 'outside' and (expires_at is null or expires_at > now())").bind(token).fetch_optional(&mut *c).await?;
    Ok(Json(json!({"sites": l.unwrap_or_default()})))
}
async fn open(State(app): State<App>, client: Client, Path(token): Path<String>, body: Option<Json<Open>>) -> Result<Json<Value>> {
    let b = body.map(|b| b.0).unwrap_or_default(); let (mut tx, link) = resolve(&app, &client, &token, b.password).await?;
    if matches!(link.kind.as_str(), "dashboard" | "saved_report") { crate::insight::opens::by_link(&mut tx, &link.kind, link.object, link.id, b.embedded).await?; }
    sqlx::query("update share_links set views = views + 1 where id = $1").bind(link.id).execute(&mut *tx.c).await?;
    let object = match link.kind.as_str() {
        "document" => { business::documents::mark_viewed(&mut tx, link.object).await?; document(&mut tx, link.object).await? }
        "doc" => sqlx::query_scalar("select jsonb_build_object('title', title, 'icon', icon, 'cover', cover, 'kind', kind, 'content', content, 'updated_at', updated_at) from docs where id = $1").bind(link.object).fetch_one(&mut *tx.c).await?,
        "dashboard" => shared_dashboard(&mut tx, &app, link.id, link.object).await?,
        "saved_report" => shared_report(&mut tx, link.id, link.object).await?,
        _ => board(&mut tx, link.object, link.view).await?,
    };
    let org: Value = sqlx::query_scalar("select jsonb_build_object('name', name, 'logo', settings->'branding'->'logo', 'color', settings->'branding'->'color') from orgs where id = cur_org()").fetch_one(&mut *tx.c).await?;
    tx.commit().await?;
    Ok(Json(json!({"object_type": link.kind, "access": link.access, "decided": link.decided, "org": org, "object": object})))
}

/// The document as a PDF, for whoever has the link.
async fn file_h(State(app): State<App>, client: Client, Path(token): Path<String>, body: Option<Json<Open>>) -> Result<axum::response::Response> {
    app.limits.take("share-file", &client.ip, 30, 60)?;
    let (mut tx, link) = resolve(&app, &client, &token, body.map(|b| b.0).unwrap_or_default().password).await?;
    if link.kind != "document" { return Err(not_found("file")); }
    let d = business::documents::load(&mut tx, link.object).await?; let x = business::designs::design_of(&mut tx, &d, None).await?;
    business::designs::respond(business::designs::make(&mut tx, &app, &d, &x, business::designs::Format::Pdf).await?, true)
}

/// A dashboard with its figures, worked out with the rights of whoever made the link and never more. Names of fields and filters stay inside.
async fn shared_dashboard(tx: &mut Tx, app: &App, link: Uuid, id: Uuid) -> Result<Value> {
    let mut out: Value = sqlx::query_scalar("select jsonb_build_object('dashboard', jsonb_build_object('id', d.id, 'name', d.name, 'description', d.description, 'look', d.settings->'look', 'currency', (select o.base_currency from orgs o where o.id = d.org_id)), 'widgets', coalesce((select jsonb_agg(jsonb_build_object('id', w.id, 'type', w.type, 'title', w.title, 'settings', w.settings, 'x', w.x, 'y', w.y, 'w', w.w, 'h', w.h) order by w.y, w.x) from widgets w where w.dashboard_id = d.id and w.deleted_at is null), '[]')) from dashboards d where d.id = $1").bind(id).fetch_one(&mut *tx.c).await?;
    let by: Option<Uuid> = sqlx::query_scalar("select created_by from share_links where id = $1").bind(link).fetch_one(&mut *tx.c).await?;
    // A linked report shows what whoever made the link may open, and says nothing else about itself.
    for w in out["widgets"].as_array_mut().into_iter().flatten() { if crate::insight::linked::is_link(&w["settings"]) { w["settings"] = json!({}); w["note"] = NOT_HERE.into(); } }
    let who = crate::agents::later::behind_if_on(tx, by, "share_link", link).await?; let Some(who) = who else { pictures(tx, app, id, &mut out).await?; only_shown(&mut out); return Ok(out) };
    let me = super::become_who(tx, who).await?; sqlx::query("savepoint shared_figures").execute(&mut *tx.c).await?; let got = crate::insight::dashboards::figures(tx, id, Default::default()).await; if got.is_err() { sqlx::query("rollback to savepoint shared_figures").execute(&mut *tx.c).await?; } super::become_who(tx, me).await?;
    let figures = match got { Ok(f) => f, Err(e) if e.parts().0.is_server_error() => return Err(e), Err(_) => { only_shown(&mut out); return Ok(out) } };
    let s = stand::of(tx, Way::Link, link).await?; let since = stand::since(tx, &s).await?; let waits = if since.nobody() { Default::default() } else { stand::waits(tx, &s, &since, What::Dashboard(id), &stand::of_figures(&figures)).await? }; stand::tell(tx, &s, &since, waits.len()).await?;
    for w in out["widgets"].as_array_mut().into_iter().flatten() { if stand::is_out(w, &waits) { w["settings"] = json!({}); w["note"] = NOT_HERE.into(); continue; } let Some(f) = figures["widgets"].as_array().into_iter().flatten().find(|f| f["id"] == w["id"]) else { continue }; if f["linked"]["name"].is_string() { w.as_object_mut().unwrap().remove("note"); for k in ["type", "title", "settings"] { w[k] = f[k].clone(); } } for k in ["data", "before", "trend", "slots"] { w[k] = f[k].clone(); } for r in w["data"]["rows"].as_array_mut().into_iter().flatten().filter_map(Value::as_object_mut) { r.remove("_record"); } }
    pictures(tx, app, id, &mut out).await?; colours_and_views(tx, &mut out).await?; only_shown(&mut out);
    Ok(out)
}
/// A visitor can't open files, so pictures that belong to this very dashboard come along. Any other file stays inside.
async fn pictures(tx: &mut Tx, app: &App, id: Uuid, out: &mut Value) -> Result<()> {
    const MOST: i64 = 3 * 1024 * 1024; let mut left = 4 * MOST;
    for w in out["widgets"].as_array_mut().into_iter().flatten().filter(|w| w["type"] == "image") {
        let Some(f) = w["settings"].as_object_mut().and_then(|s| s.remove("file_id")) else { continue }; let Some(f) = f.as_str().and_then(|f| f.parse::<Uuid>().ok()) else { continue };
        let row: Option<(String, i64)> = sqlx::query_as("select mime, size from files where id = $1 and object_type = 'dashboard' and object_id = $2 and deleted_at is null and mime in ('image/png', 'image/jpeg', 'image/gif', 'image/webp', 'image/avif')").bind(f).bind(id).fetch_optional(&mut *tx.c).await?;
        match row { Some((mime, size)) if size <= MOST && size <= left => { left -= size; let b = crate::boards::files::bytes(tx, app, f).await?; use base64::Engine; w["settings"]["src"] = format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(b)).into(); } _ => w["note"] = NOT_HERE.into() }
    }
    Ok(())
}
/// A saved report as a page with one widget.
async fn shared_report(tx: &mut Tx, link: Uuid, id: Uuid) -> Result<Value> {
    let r: Value = sqlx::query_scalar("select jsonb_build_object('name', name, 'description', description, 'type', type, 'settings', settings, 'currency', (select base_currency from orgs where id = org_id)) from saved_reports where id = $1").bind(id).fetch_one(&mut *tx.c).await?;
    let mut w = json!({"id": id, "type": r["type"], "title": r["name"], "settings": r["settings"], "x": 0, "y": 0, "w": 12, "h": 7}); let by: Option<Uuid> = sqlx::query_scalar("select created_by from share_links where id = $1").bind(link).fetch_one(&mut *tx.c).await?;
    if let Some(who) = crate::agents::later::behind_if_on(tx, by, "share_link", link).await? {
        let me = super::become_who(tx, who).await?; sqlx::query("savepoint shared_figures").execute(&mut *tx.c).await?; let got = stand::report(tx, id).await;
        if got.is_err() { sqlx::query("rollback to savepoint shared_figures").execute(&mut *tx.c).await?; } super::become_who(tx, me).await?;
        match got {
            Ok(Some(a)) => {
                let s = stand::of(tx, Way::Link, link).await?; let since = stand::since(tx, &s).await?; let waits = if since.nobody() { Default::default() } else { stand::waits(tx, &s, &since, What::Report(id), &stand::of_answer(id, &a)).await? }; stand::tell(tx, &s, &since, waits.len()).await?;
                if waits.is_empty() { for k in ["data", "before", "trend", "slots"] { w[k] = a[k].clone(); } for r in w["data"]["rows"].as_array_mut().into_iter().flatten().filter_map(Value::as_object_mut) { r.remove("_record"); } } else { w["settings"] = json!({}); w["note"] = NOT_HERE.into(); }
            }
            Err(e) if e.parts().0.is_server_error() => return Err(e), _ => {}
        }
    }
    let mut out = json!({"dashboard": {"id": id, "name": r["name"], "description": r["description"], "currency": r["currency"], "look": null}, "widgets": [w]}); colours_and_views(tx, &mut out).await?; only_shown(&mut out); Ok(out)
}
/// A visitor can't look up the organisation's palettes, and gets no rows or columns a table was set to leave out.
async fn colours_and_views(tx: &mut Tx, out: &mut Value) -> Result<()> {
    let brands = crate::insight::look::brands(tx).await?; crate::insight::look::with_brand(&mut out["dashboard"]["look"], &brands);
    for w in out["widgets"].as_array_mut().into_iter().flatten() {
        if !w["settings"].is_object() { continue; } crate::insight::look::with_brand(&mut w["settings"]["look"], &brands); let mut x = keystead_charts::Widget { kind: w["type"].as_str().unwrap_or_default().into(), settings: w["settings"].take(), data: w["data"].take(), before: w["before"].take(), trend: w["trend"].take(), ..Default::default() };
        keystead_charts::figures::only_shown(&mut x); w["settings"] = x.settings; w["data"] = x.data; w["before"] = x.before; w["trend"] = x.trend;
    }
    Ok(())
}
/// What a figure is narrowed to stays inside: it can name clients and people a visitor never sees. So does how it is worked out.
fn without_filters(v: &mut Value) { match v { Value::Object(m) => { for k in ["filter", "filters", "reach", "controls", "second_filter", "having", "names", "records", "formulas", "report_id"] { m.remove(k); } m.iter_mut().filter(|(k, _)| *k != "look").for_each(|(_, x)| without_filters(x)); } Value::Array(l) => l.iter_mut().for_each(without_filters), _ => {} } }
/// Every text in the figures a visitor gets.
fn texts(v: &Value, out: &mut std::collections::HashSet<String>) {
    match v {
        Value::String(s) => { out.insert(s.clone()); }
        Value::Number(_) | Value::Bool(_) => { out.insert(v.to_string()); }
        Value::Array(l) => l.iter().for_each(|x| texts(x, out)),
        Value::Object(m) => m.values().for_each(|x| texts(x, out)),
        Value::Null => {}
    }
}
/// Colours are kept per value, also for values a filter leaves out. A visitor learns only of the values they see: the others keep their place without their name.
fn only_shown(out: &mut Value) {
    let mut all = std::collections::HashSet::new();
    for w in out["widgets"].as_array_mut().into_iter().flatten() {
        if let Some(s) = w["settings"].as_object_mut() { s.remove("change"); }
        without_filters(&mut w["settings"]); let mut seen = std::collections::HashSet::new(); for k in ["data", "before", "trend"] { texts(&w[k], &mut seen); }
        for (i, v) in w["slots"].as_array_mut().into_iter().flatten().enumerate() { let known = match &*v { Value::Null => true, Value::String(s) => seen.contains(s), o => seen.contains(&o.to_string()) }; if !known { *v = Value::String(format!("hidden {i}")); } }
        for k in ["values", "series"] { if let Some(m) = w.pointer_mut(&format!("/settings/look/{k}")).and_then(Value::as_object_mut) { m.retain(|k, _| seen.contains(k)); } }
        if let Some(o) = w.pointer_mut("/settings/look/order").and_then(Value::as_array_mut) { o.retain(|v| match v { Value::Null => true, Value::String(s) => seen.contains(s), o => seen.contains(&o.to_string()) }); }
        all.extend(seen);
    }
    if let Some(m) = out.pointer_mut("/dashboard/look/values").and_then(Value::as_object_mut) { m.retain(|k, _| all.contains(k)); }
}

/// The customer's copy of a quote or invoice: no unit costs, margins, hours, owners or internal references.
pub async fn document(tx: &mut Tx, id: Uuid) -> Result<Value> {
    let mut v: Value = sqlx::query_scalar("select jsonb_build_object(
        'document', jsonb_build_object('id', d.id, 'kind', d.kind, 'number', d.number, 'title', d.title, 'status', d.status, 'issue_date', d.issue_date, 'due_date', d.due_date, 'currency', d.currency, 'discount_pct', d.discount_pct, 'subtotal', d.subtotal, 'tax_total', d.tax_total, 'total', d.total, 'paid_total', d.paid_total, 'balance', d.balance, 'intro', d.intro, 'terms', d.terms, 'reference', d.reference, 'client_order', coalesce(d.kept_order, (select o.number from client_orders o where o.id = d.client_order_id)), 'accepted_at', d.accepted_at, 'accepted_by_name', d.accepted_by_name),
        'lines', coalesce((select jsonb_agg(jsonb_build_object('id', l.id, 'section', l.section, 'name', l.name, 'description', l.description, 'quantity', l.quantity, 'unit', l.unit, 'unit_price', l.unit_price, 'discount_pct', l.discount_pct, 'tax_rate', l.tax_rate, 'amount', l.amount, 'tax_amount', l.tax_amount, 'optional', l.optional, 'selected', l.selected) order by l.position, l.created_at) from document_lines l where l.document_id = d.id and l.deleted_at is null), '[]'),
        'company', (select jsonb_build_object('name', c.name, 'address', c.address, 'vat_number', c.vat_number) || jsonb_strip_nulls(jsonb_build_object('name', d.kept_company->'name', 'address', d.kept_company->'address')) || case when d.kept_company is null then '{}' else jsonb_build_object('vat_number', d.kept_company->'vat_number') end from companies c where c.id = d.company_id),
        'contact', (select jsonb_build_object('name', c.name, 'email', c.email) from contacts c where c.id = d.contact_id),
        'org', (select jsonb_build_object('name', o.name, 'address', o.settings->'branding'->'address', 'vat_number', o.settings->'branding'->'vat_number', 'bank_details', o.settings->'branding'->'bank_details') from orgs o where o.id = d.org_id), 'pay', case when d.kind in ('invoice', 'prepayment_invoice') and d.number is not null and d.status <> 'void' and d.balance > 0 then (select to_jsonb(p) from pay_into(d.currency) p) end) from documents d where d.id = $1").bind(id).fetch_one(&mut *tx.c).await?;
    let pay = pay(&v); v["pay"] = pay.unwrap_or_default(); Ok(v)
}
/// The transfer that settles an invoice, filled in, with the code a banking app reads. Nothing when the payment details
/// somebody wrote name another account: the paper and the code must never disagree.
fn pay(v: &Value) -> Option<Value> {
    let (p, d) = (&v["pay"], &v["document"]); let text = |v: &Value| v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string); let account = text(&p["iban"])?;
    if text(&v["org"]["bank_details"]).is_some_and(|t| scan::contradicts(&t, &account)) { return None; }
    let (to, bic, about, amount) = (text(&p["holder"]).or_else(|| text(&v["org"]["name"]))?, text(&p["bic"]), text(&d["number"])?, d["balance"].to_string().trim_matches('"').parse::<rust_decimal::Decimal>().ok()?);
    let code = scan::pay(&to, &account, bic.as_deref(), amount, d["currency"].as_str()?, &about).and_then(|c| keystead_paper::code_png(&c).ok()).map(|png| base64::engine::general_purpose::STANDARD.encode(png));
    Some(json!({"to": to, "iban": iban::grouped(&account), "bic": bic, "amount": d["balance"], "currency": d["currency"], "about": about, "code": code}))
}

/// Types whose value is computed from, or points at, things outside this board.
const NOT_SHARED: &[&str] = &["relation", "record", "dependency", "mirror", "rollup", "formula", "file", "doc", "button", "time_tracking", "vote", "created_log", "updated_log"];
async fn board(tx: &mut Tx, id: Uuid, view: Option<Uuid>) -> Result<Value> {
    let view: Option<Value> = match view {
        Some(v) => Some(sqlx::query_scalar("select jsonb_build_object('id', id, 'name', name, 'type', type, 'settings', settings) from views where id = $1 and deleted_at is null").bind(v).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Link"))?),
        None => None,
    };
    let settings = view.as_ref().map(|v| v["settings"].clone()).unwrap_or_default();
    let hidden: Vec<String> = serde_json::from_value(settings["hidden_columns"].clone()).unwrap_or_default();
    let columns: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', id, 'key', key, 'name', name, 'type', type, 'settings', settings, 'width', width, 'position', position, 'scope', scope) from columns where board_id = $1 and deleted_at is null and not hidden and view_restricted_to is null and type <> all($2) and key <> all($3) order by position").bind(id).bind(NOT_SHARED).bind(&hidden).fetch_all(&mut *tx.c).await?;
    let keys: Vec<&str> = columns.iter().filter_map(|c| c["key"].as_str()).collect();
    // Restricted values are gone before filtering: which rows match would give them away.
    let secret: Vec<String> = sqlx::query_scalar("select key from columns where board_id = $1 and cardinality(view_restricted_to) > 0").bind(id).fetch_all(&mut *tx.c).await?;
    let rows: Vec<Value> = sqlx::query_scalar("select to_jsonb(i) || jsonb_build_object('cells', i.cells - $2::text[]) || jsonb_build_object('key', b.key_prefix || '-' || i.seq) from items i join boards b on b.id = i.board_id where i.board_id = $1 and i.deleted_at is null and i.archived_at is null order by i.position, i.id limit 2000").bind(id).bind(&secret).fetch_all(&mut *tx.c).await?;
    // A shared view shares what the view shows; if its filter can't be read, that is nothing.
    let filter = Filter::parse(&settings["filter"]).map_err(|_| not_found("Link"))?;
    let (_, today) = super::local_day(tx).await?;
    let mut shown: Vec<Value> = vec![];
    for i in &rows { if i["parent_id"].is_null() && filter_eval::matches(&filter, &|k| filter_eval::item_field(i, k), today).unwrap_or(false) { shown.push(i.clone()); } }
    let parents: std::collections::HashSet<String> = shown.iter().filter_map(|i| i["id"].as_str().map(str::to_string)).collect();
    shown.extend(rows.iter().filter(|i| i["parent_id"].as_str().is_some_and(|p| parents.contains(p))).cloned());
    let items: Vec<Value> = shown.iter().map(|i| {
        let cells: Map<String, Value> = i["cells"].as_object().into_iter().flatten().filter(|(k, _)| keys.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect();
        json!({"id": i["id"], "group_id": i["group_id"], "parent_id": i["parent_id"], "name": i["name"], "key": i["key"], "position": i["position"], "cells": cells, "computed": {}})
    }).collect();
    let mut refs: Vec<(String, String)> = vec![];
    for c in columns.iter().filter(|c| c["type"] == "people") { for i in &items { for p in i["cells"][c["key"].as_str().unwrap_or("")].as_array().into_iter().flatten() { if let Some(u) = p["id"].as_str() { refs.push((p["kind"].as_str().unwrap_or("user").into(), u.into())); } } } }
    let ids: Vec<Uuid> = refs.iter().filter_map(|r| r.1.parse().ok()).collect();
    let people: Value = sqlx::query_scalar("select coalesce(jsonb_agg(p), '[]') from (select jsonb_build_object('id', u.id, 'name', u.name, 'color', u.color) p from users u join memberships m on m.user_id = u.id and m.org_id = cur_org() where u.id = any($1) union all select jsonb_build_object('id', id, 'name', name, 'color', color) from teams where id = any($1)) x").bind(ids).fetch_one(&mut *tx.c).await?;
    let mut out: Value = sqlx::query_scalar("select jsonb_build_object('board', jsonb_build_object('id', id, 'name', name, 'description', description, 'icon', icon, 'color', color, 'item_name', item_name), 'groups', coalesce((select jsonb_agg(jsonb_build_object('id', g.id, 'name', g.name, 'color', g.color, 'position', g.position) order by g.position) from groups g where g.board_id = b.id and g.deleted_at is null and g.archived_at is null), '[]')) from boards b where id = $1").bind(id).fetch_one(&mut *tx.c).await?;
    let views: Vec<Value> = view.into_iter().map(|mut v| { if let Some(s) = v["settings"].as_object_mut() { s.remove("filter"); s.remove("color_rules"); } v }).collect();
    out["columns"] = columns.into(); out["items"] = items.into(); out["people"] = people; out["views"] = views.into(); out["labels"] = json!({});
    Ok(out)
}

#[derive(Deserialize)] struct Decision { decision: String, #[serde(default)] name: String, #[serde(default)] password: Option<String>, #[serde(default)] line_ids: Option<Vec<Uuid>> }
async fn decide(State(app): State<App>, client: Client, Path(token): Path<String>, Json(b): Json<Decision>) -> Result<Json<Value>> {
    if !matches!(b.decision.as_str(), "accepted" | "declined") { return field("decision", "Decision must be accepted or declined"); }
    let name = b.name.trim();
    if name.is_empty() || name.len() > 200 { return field("name", "Enter your full name"); }
    let (mut tx, link) = resolve(&app, &client, &token, b.password).await?;
    if link.kind != "document" || link.access != "approve" { return Err(Error::Forbidden("This link is for viewing only".into())); }
    business::documents::public_decision(&mut tx, link.object, &b.decision, Some(name), b.line_ids.as_deref()).await?;
    sqlx::query("update share_links set decided_at = now() where id = $1").bind(link.id).execute(&mut *tx.c).await?;
    let v = document(&mut tx, link.object).await?;
    tx.commit().await?;
    Ok(Json(json!({"decision": b.decision, "object": v})))
}

#[cfg(test)]
mod tests {
    #[test] fn websites_for_embedding() {
        for (a, b) in [("https://Www.Example.com/", Some("https://www.example.com")), ("example.com", Some("https://example.com")), ("*.example.com", None), ("https://*.example.com", None), ("https://*", None), ("https://example.com:8443", Some("https://example.com:8443")), ("*", None), ("https://*", None), ("*.com", None), ("http://example.com", None), ("https://example.com/page", None), ("example.com; script-src *", None), ("https://a.com 'self'", None), ("10.0.0.1", None), ("localhost", None)] { assert_eq!(super::site(a).as_deref(), b, "{a}"); }
    }
}
