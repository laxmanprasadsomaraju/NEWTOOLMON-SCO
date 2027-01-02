//! Forms: a public page that turns answers into items. Everything here that serves strangers shows
//! only what the form's owner put on it.
use super::{files, items, model::*};
use crate::{ctx::{App, Ctx, Tx, Who, new_token}, error::{Error, Result, bad, field, not_found}, events::{self, Ev}};
use axum::{Json, extract::{FromRequest, Multipart, Path, Request, State}, http::{HeaderMap, StatusCode, header}};
use keystead_core::{columns::{self, ColumnType as T}, filter::Filter, matching, value::Val};
use serde_json::{Map, Value, json};
use std::{collections::HashMap, sync::{LazyLock, Mutex}, time::{Duration, Instant}};
use subtle::ConstantTimeEq;
use uuid::Uuid;

pub const MAX_BYTES: usize = 50 * 1024 * 1024;
const MAX_FILE: usize = 20 * 1024 * 1024;
const FORM: &str = "to_jsonb(f) - 'org_id' - 'custom' - 'deleted_at'";

async fn one(tx: &mut Tx, id: Uuid) -> Result<Value> { Ok(sqlx::query_scalar(&format!("select {FORM} from forms f where id = $1")).bind(id).fetch_one(&mut *tx.c).await?) }
fn askable(c: &Column) -> bool { !c.sub && c.ty.public() && !c.is_restricted() }
/// Settings are checked when saved, so the public page never has to explain a broken form.
async fn check(tx: &mut Tx, b: &Board, s: &Value) -> Result<()> {
    if !s.is_object() || s.to_string().len() > 100_000 { return field("settings", "Form settings must be a reasonably small object"); }
    for f in s["fields"].as_array().into_iter().flatten() {
        let k = f["column"].as_str().unwrap_or(""); if k == "name" { continue; }
        let Some(c) = b.col(false, k).filter(|c| c.visible) else { return field("settings", format!("This board has no column `{}`", k.chars().take(60).collect::<String>())) };
        if !askable(c) { return field("settings", format!("{} can't be asked on a public form", c.name)); }
        Filter::parse(&f["show_if"]).or_else(|e| field("settings", e))?;
    }
    if !s["group_id"].is_null() { let Some(g) = uid(&s["group_id"]) else { return field("settings", "`group_id` must be an id") }; items::group_in(tx, b.id, g).await?; }
    if let Some(u) = s["redirect_url"].as_str().filter(|u| !u.is_empty()) && !u.starts_with("https://") && !u.starts_with("http://") { return field("settings", "The redirect must be a web address"); }
    Ok(())
}
async fn say(tx: &mut Tx, b: &Board, verb: &str, id: Uuid, title: &str) -> Result<()> { events::emit(tx, Ev { verb, object_type: "form", object_id: id, board_id: Some(b.id), title: Some(title), data: json!({}) }).await?; Ok(()) }
pub async fn list_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; Board::load(&mut tx, id).await?; let v: Vec<Value> = sqlx::query_scalar(&format!("select {FORM} from forms f where board_id = $1 and deleted_at is null order by created_at, id")).bind(id).fetch_all(&mut *tx.c).await?; Ok(Json(json!({"total": v.len(), "data": v}))) }
pub async fn create_h(ctx: Ctx, Path(id): Path<Uuid>, Json(body): Json<Value>) -> Result<(StatusCode, Json<Value>)> {
    let mut tx = ctx.tx().await?; let b = Board::load(&mut tx, id).await?; b.need_structure()?; let body = object(body)?;
    let title = text_of(&body, "title", 200)?.unwrap_or_else(|| b.name.clone()); let s = body.get("settings").filter(|s| !s.is_null()).cloned().unwrap_or_else(|| json!({})); check(&mut tx, &b, &s).await?;
    let new: Uuid = sqlx::query_scalar("insert into forms (board_id, title, description, token, settings, active) values ($1,$2,$3,$4,$5,$6) returning id").bind(id).bind(&title).bind(body.get("description").and_then(Value::as_str)).bind(new_token("f_")).bind(s).bind(bool_of(&body, "active")?.unwrap_or(true)).fetch_one(&mut *tx.c).await?;
    say(&mut tx, &b, "created", new, &title).await?; let v = one(&mut tx, new).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(v)))
}
async fn home(tx: &mut Tx, id: Uuid) -> Result<Board> { let b: Option<Uuid> = sqlx::query_scalar("select board_id from forms where id = $1 and deleted_at is null").bind(id).fetch_optional(&mut *tx.c).await?; let b = Board::load(tx, b.ok_or_else(|| not_found("form"))?).await.map_err(|_| not_found("form"))?; b.need_structure()?; Ok(b) }
pub async fn update_h(ctx: Ctx, Path(id): Path<Uuid>, Json(body): Json<Value>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let b = home(&mut tx, id).await?; let body = object(body)?; let s = body.get("settings").filter(|s| !s.is_null()); if let Some(s) = s { check(&mut tx, &b, s).await?; }
    let token = (body.get("reset_token") == Some(&Value::Bool(true))).then(|| new_token("f_"));
    sqlx::query("update forms set title = coalesce($2, title), description = case when $3 then $4 else description end, settings = coalesce($5, settings), active = coalesce($6, active), token = coalesce($7, token) where id = $1").bind(id).bind(text_of(&body, "title", 200)?).bind(body.contains_key("description")).bind(body.get("description").and_then(Value::as_str)).bind(s).bind(bool_of(&body, "active")?).bind(token).execute(&mut *tx.c).await?;
    let v = one(&mut tx, id).await?; say(&mut tx, &b, "updated", id, v["title"].as_str().unwrap_or("")).await?; tx.commit().await?; Ok(Json(v))
}
pub async fn delete_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> { let mut tx = ctx.tx().await?; let b = home(&mut tx, id).await?; let t: String = sqlx::query_scalar("update forms set deleted_at = now() where id = $1 returning title").bind(id).fetch_one(&mut *tx.c).await?; say(&mut tx, &b, "deleted", id, &t).await?; tx.commit().await?; Ok(StatusCode::NO_CONTENT) }

// ───────────── public side ─────────────
/// Counts per window, in this process. Enough to stop a script; a proxy handles floods.
static HITS: LazyLock<Mutex<HashMap<String, (Instant, u32)>>> = LazyLock::new(Default::default);
fn limit(key: String, max: u32, per: Duration) -> Result<()> {
    let mut m = HITS.lock().unwrap_or_else(|e| e.into_inner()); let now = Instant::now();
    if m.len() > 50_000 { m.retain(|_, v| now.duration_since(v.0) < per); }
    let e = m.entry(key).or_insert((now, 0)); if now.duration_since(e.0) >= per { *e = (now, 0); } e.1 += 1; if e.1 > max { Err(Error::TooMany(per.as_secs())) } else { Ok(()) }
}
/// The visitor's address, believed only when our own web server vouches for it.
fn visitor(app: &App, h: &HeaderMap) -> Option<String> { let ok = app.cfg.proxy_secret.as_deref().zip(h.get("x-proxy-secret").map(|v| v.as_bytes())).is_some_and(|(a, b)| a.as_bytes().ct_eq(b).into()); if !ok { return None; } h.get("x-forwarded-for")?.to_str().ok()?.rsplit(',').next().map(|s| s.trim().to_string()) }

struct Form { id: Uuid, title: String, description: Option<String>, settings: Value, org: String, b: Board }
/// The token alone finds the organisation; from there on, everything is scoped to it.
async fn find(app: &App, token: &str) -> Result<(Tx, Form)> {
    let mut any = Tx::all_orgs(&app.pool).await?; let org: Option<Uuid> = sqlx::query_scalar("select org_id from forms where token = $1 and active and deleted_at is null").bind(token).fetch_optional(&mut *any).await?; any.rollback().await?;
    let mut tx = Tx::begin(&app.pool, Who::system(org.ok_or_else(|| not_found("form"))?, "form")).await?;
    let (id, title, description, settings, board, org): (Uuid, String, Option<String>, Value, Uuid, String) = sqlx::query_as("select f.id, f.title, f.description, f.settings, f.board_id, o.name from forms f join orgs o on o.id = f.org_id where f.token = $1 and f.active and f.deleted_at is null").bind(token).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("form"))?;
    let b = Board::load(&mut tx, board).await.map_err(|_| not_found("form"))?; if b.archived { return Err(not_found("form")); }
    Ok((tx, Form { id, title, description, settings, org, b }))
}
struct Ask<'a> { c: Option<&'a Column>, required: bool, spec: Value }
impl Form {
    /// What the form asks, in order. Without a list it asks every suitable column.
    fn asks(&self) -> Vec<Ask<'_>> {
        let of = |c: &'_ Column, f: &Value| f["required"].as_bool().unwrap_or(false) || c.required;
        match self.settings["fields"].as_array().filter(|l| !l.is_empty()) {
            Some(l) => { let mut v: Vec<Ask> = l.iter().filter_map(|f| { let k = f["column"].as_str()?; if k == "name" { return Some(Ask { c: None, required: true, spec: f.clone() }); } let c = self.b.col(false, k).filter(|c| askable(c))?; Some(Ask { c: Some(c), required: of(c, f), spec: f.clone() }) }).collect(); if !v.iter().any(|a| a.c.is_none()) { v.insert(0, Ask { c: None, required: true, spec: Value::Null }); } v }
            None => std::iter::once(Ask { c: None, required: true, spec: Value::Null }).chain(self.b.scope(false).filter(|c| askable(c) && !c.hidden).map(|c| Ask { c: Some(c), required: c.required, spec: Value::Null })).collect(),
        }
    }
}
/// Only what's needed to draw the question: some settings name other boards or internal rules.
fn public_settings(c: &Column) -> Value { ["options", "multiple", "unit", "unit_position", "decimals", "max", "icon", "with_time", "min", "step"].iter().filter_map(|k| c.settings.get(*k).filter(|v| !v.is_null()).map(|v| (k.to_string(), v.clone()))).collect::<Map<_, _>>().into() }
pub async fn public_h(State(app): State<App>, Path(token): Path<String>, h: HeaderMap) -> Result<Json<Value>> {
    if let Some(ip) = visitor(&app, &h) { limit(format!("get:{ip}"), 120, Duration::from_secs(60))?; }
    let (_tx, f) = find(&app, &token).await?;
    let cols: Vec<Value> = f.asks().iter().map(|a| json!({"key": a.c.map_or("name", |c| &c.key), "name": a.c.map_or("Name", |c| &c.name), "label": a.spec["label"], "help": a.spec["help"], "type": a.c.map_or("text", |c| c.ty.key()), "settings": a.c.map_or(json!({}), public_settings), "required": a.required, "show_if": a.spec["show_if"]})).collect();
    let s: Map<String, Value> = ["button", "success_message", "accent", "redirect_url"].iter().filter_map(|k| f.settings.get(*k).map(|v| (k.to_string(), v.clone()))).collect();
    Ok(Json(json!({"title": f.title, "description": f.description, "settings": s, "columns": cols, "org_name": f.org})))
}
pub async fn submit_h(State(app): State<App>, client: crate::platform::limits::Client, Path(token): Path<String>, req: Request) -> Result<(StatusCode, Json<Value>)> {
    let ip = visitor(&app, req.headers()); limit(format!("post:{token}"), 120, Duration::from_secs(60))?; if let Some(ip) = ip { limit(format!("post:{token}:{ip}"), 10, Duration::from_secs(60))?; }
    let (mut tx, form) = find(&app, &token).await?; let asks = form.asks();
    let mut uploads: Vec<(String, files::Staged)> = vec![];
    let body: Value = if req.headers().get(header::CONTENT_TYPE).and_then(|h| h.to_str().ok()).is_some_and(|t| t.starts_with("multipart/form-data")) {
        let mut m = Multipart::from_request(req, &()).await.map_err(|e| Error::Bad(e.body_text()))?; let mut parsed = json!({});
        while let Some(p) = m.next_field().await.map_err(|e| Error::Bad(e.body_text()))? {
            let k = p.name().unwrap_or("").to_string();
            if p.file_name().is_some() { // only for questions that ask for files
                if p.file_name() == Some("") { continue; } if !asks.iter().any(|a| a.c.is_some_and(|c| c.key == k && c.ty == T::File)) { return bad("This form doesn't ask for that file"); } if uploads.len() >= 10 { return bad("Attach at most 10 files"); }
                uploads.push((k, crate::scan::tell(&app, tx.who.org, &client, files::stage(&app, p, MAX_FILE).await).await?));
            } else if k == "answers" { parsed = serde_json::from_str(&p.text().await.map_err(|e| Error::Bad(e.body_text()))?).map_err(|_| Error::Bad("`answers` must be JSON".into()))?; }
        }
        json!({"answers": parsed})
    } else { Json::<Value>::from_request(req, &()).await.map_err(|e| Error::Bad(e.body_text()))?.0 };
    let answers = object(body.get("answers").cloned().unwrap_or(Value::Null))?;
    let done = json!({"ok": true, "message": form.settings["success_message"], "redirect_url": form.settings["redirect_url"]});
    // People can't see this field, so only scripts fill it in. They get the usual thanks.
    if [answers.get("_hp").unwrap_or(&Value::Null), &body["_hp"]].iter().any(|v| !v.is_null() && v.as_str() != Some("")) { return Ok((StatusCode::CREATED, Json(done))); }
    if let Some(k) = answers.keys().find(|k| *k != "_hp" && !asks.iter().any(|a| a.c.map_or("name", |c| &c.key) == k.as_str())) { return field(k, "This form has no such question"); }
    let get = |k: &str| Some(match form.b.col(false, k).filter(|c| askable(c)) { Some(c) => answers.get(k).map(|v| columns::raw(c.ty, v, &c.settings)).unwrap_or(Val::Null), None => answers.get(k).and_then(Value::as_str).map(|s| Val::Str(s.into())).unwrap_or(Val::Null) });
    let today = Clock::load(&mut tx).await?.today(); let mut cells = Map::new(); let mut kept = vec![];
    for a in &asks {
        let Some(c) = a.c else { if !answers.get("name").and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty()) { return field("name", "Please answer this question"); } continue };
        let shown = Filter::parse(&a.spec["show_if"]).ok().and_then(|f| matching::matches(&f, &get, today).ok()).unwrap_or(true); if !shown { continue; }
        if c.ty == T::File { kept.push(c.key.as_str()); if a.required && !uploads.iter().any(|u| u.0 == c.key) { return field(&c.key, "Please attach a file"); } continue; }
        let v = answers.get(&c.key).cloned().unwrap_or(Value::Null); if a.required && (columns::is_blank(&v) || v == false) { return field(&c.key, "Please answer this question"); } if !v.is_null() && v != "" { cells.insert(c.key.clone(), v); }
    }
    let mut b = form.b.clone(); let group = uid(&form.settings["group_id"]); // a group deleted since falls back to the first
    let group = match group { Some(g) if items::group_in(&mut tx, b.id, g).await.is_ok() => Some(g), _ => None };
    let row = items::insert(&mut tx, &mut b, json!({"name": answers["name"], "group_id": group, "cells": cells})).await?;
    for (k, s) in uploads.into_iter().filter(|u| kept.contains(&u.0.as_str())) { let name = s.name.clone(); let id = files::keep(&mut tx, &app, s, files::On { object_type: Some("item"), object_id: Some(row.id), column_key: Some(&k), replaces: None }).await?; events::emit(&mut tx, Ev { verb: "file_added", object_type: "item", object_id: row.id, board_id: Some(b.id), title: Some(&row.name), data: json!({"file_id": id, "name": name, "column_key": k}) }).await?; }
    sqlx::query("update forms set submissions = submissions + 1 where id = $1").bind(form.id).execute(&mut *tx.c).await?;
    tx.commit().await?; Ok((StatusCode::CREATED, Json(done)))
}
