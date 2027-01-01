//! Rooms: one page for a client with the proposal, files, links and next steps. The link opens the room, never someone's
//! signature: people sign through their own link.
use super::{access, freeze, paper, plain::{self, Get}, public, rules::own_room, settings};
use crate::{auth, boards::files, business::util, ctx::{App, Ctx, Tx, Who, hash_token, new_token}, error::{Error, Result, field, not_found}, platform::limits::Client};
use axum::{Json, extract::{Path, Query, State}, http::{HeaderMap, HeaderValue, StatusCode, header}, response::{IntoResponse, Response}};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

// ── for the team ──

#[derive(Default, Deserialize)] #[serde(default)] pub struct Share { password: Option<String>, expires_at: Option<DateTime<Utc>> }
/// Always a new address. Without `password` the old password stays; an empty one removes it.
pub async fn share_h(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Share>) -> Result<Json<Value>> {
    ctx.may("links")?; if b.expires_at.is_some_and(|t| t <= Utc::now()) { return field("expires_at", "Pick a time in the future"); }
    let set = b.password.is_some(); let hash = match b.password.filter(|p| !p.is_empty()) { Some(p) if p.chars().count() < 6 || p.len() > 256 => return field("password", "Use 6 characters or more"), Some(p) => Some(auth::hash_secret(p).await?), None => None };
    let mut tx = ctx.tx().await?; own_room(&mut tx, Some(id)).await?; let token = new_token("");
    let protected: bool = sqlx::query_scalar("insert into room_links (room_id, token_hash, password_hash, expires_at) values ($1, $2, $3, $4) on conflict (room_id) do update set token_hash = excluded.token_hash, password_hash = case when $5 then excluded.password_hash else room_links.password_hash end, expires_at = excluded.expires_at, attempts = 0, grant_hash = null, created_at = now() returning password_hash is not null")
        .bind(id).bind(hash_token(&token)).bind(hash).bind(b.expires_at).bind(set).fetch_one(&mut *tx.c).await?;
    log(&mut tx, "shared", id).await?; tx.commit().await?; Ok(Json(json!({"url": format!("{}/room/{token}", ctx.app.cfg.public_url.trim_end_matches('/')), "has_password": protected, "expires_at": b.expires_at})))
}
pub async fn unshare_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> { let mut tx = ctx.tx().await?; own_room(&mut tx, Some(id)).await?; sqlx::query("delete from room_links where room_id = $1").bind(id).execute(&mut *tx.c).await?; log(&mut tx, "unshared", id).await?; tx.commit().await?; Ok(StatusCode::NO_CONTENT) }
async fn log(tx: &mut Tx, verb: &str, id: Uuid) -> Result<()> { let t: String = sqlx::query_scalar("select name from rooms where id = $1").bind(id).fetch_one(&mut *tx.c).await?; crate::platform::audit(tx, verb, "room", id, &t, json!({})).await.map(|_| ()) }
pub async fn activity_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; crate::crud::fetch(&mut tx, crate::crud::resource("rooms")?, id).await?;
    let share: Option<Value> = sqlx::query_scalar("select jsonb_build_object('has_password', password_hash is not null, 'expires_at', expires_at, 'created_at', created_at, 'locked', attempts >= 50) from room_links where room_id = $1").bind(id).fetch_optional(&mut *tx.c).await?;
    // Entries about agreements the caller can't see are hidden by the join, and so is what happened to them.
    let events: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', v.id, 'kind', v.kind, 'entry_id', v.entry_id, 'entry_title', e.title, 'name', v.name, 'email', v.email, 'body', v.body, 'ms', v.ms, 'at', v.at) from room_events v left join room_entries e on e.id = v.entry_id where v.room_id = $1 and (v.entry_id is null or e.id is not null) order by v.at desc limit 500").bind(id).fetch_all(&mut *tx.c).await?;
    let sum: Value = sqlx::query_scalar("select jsonb_build_object('opened', count(*) filter (where kind = 'opened'), 'last_at', max(at), 'comments', count(*) filter (where kind = 'commented'), 'visitors', count(distinct coalesce(email, name)) filter (where coalesce(email, name) is not null)) from room_events where room_id = $1").bind(id).fetch_one(&mut *tx.c).await?;
    Ok(Json(json!({"share": share, "summary": sum, "events": events})))
}
#[derive(Deserialize)] pub struct Reply { body: String, #[serde(default)] entry_id: Option<Uuid> }
pub async fn reply_h(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Reply>) -> Result<(StatusCode, Json<Value>)> {
    let mut tx = ctx.tx().await?; own_room(&mut tx, Some(id)).await?; let (name, email): (String, String) = sqlx::query_as("select name, email from users where id = $1").bind(ctx.user).fetch_one(&mut *tx.c).await?;
    let v = comment(&mut tx, id, b.entry_id, &b.body, Some(&name), Some(&email), None).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(v)))
}
async fn comment(tx: &mut Tx, room: Uuid, entry: Option<Uuid>, body: &str, name: Option<&str>, email: Option<&str>, ip: Option<&str>) -> Result<Value> {
    let body = body.trim(); if body.is_empty() || body.chars().count() > 5000 { return field("body", "Write between 1 and 5000 characters"); }
    in_room(tx, room, entry).await?;
    Ok(sqlx::query_scalar("insert into room_events (room_id, entry_id, kind, name, email, ip, body) values ($1, $2, 'commented', $3, $4, $5, $6) returning jsonb_build_object('id', id, 'author', name, 'body', body, 'at', at, 'entry_id', entry_id)").bind(room).bind(entry).bind(name).bind(email).bind(ip).bind(body).fetch_one(&mut *tx.c).await?)
}
async fn in_room(tx: &mut Tx, room: Uuid, entry: Option<Uuid>) -> Result<()> {
    let Some(e) = entry else { return Ok(()) }; let ok: bool = sqlx::query_scalar("select exists (select 1 from room_entries where id = $1 and room_id = $2 and deleted_at is null)").bind(e).bind(room).fetch_one(&mut *tx.c).await?;
    if ok { Ok(()) } else { Err(not_found("entry")) }
}

// ── for the client ──

#[derive(sqlx::FromRow)] struct Room { id: Uuid, name: String, welcome: Option<String>, owner_id: Option<Uuid>, allow_download: bool, watermark: bool, expires_at: Option<DateTime<Utc>>, #[sqlx(default)] status: String }
struct Visit { tx: Tx, room: Room, unlocked: bool, hash: Option<String>, ip: Option<String> }
fn jar(id: Uuid) -> String { format!("ks_room_{}", id.simple()) }
async fn enter(app: &App, client: &Client, h: &HeaderMap, token: &str) -> Result<Visit> {
    app.limits.take("room", &client.ip, 600, 900)?; let hash = hash_token(token);
    let mut c = Tx::all_orgs(&app.pool).await?; let org: Option<Uuid> = sqlx::query_scalar("select org_id from room_links where token_hash = $1 and org_gate(org_id, null)->>'links' <> 'nobody'").bind(&hash).fetch_optional(&mut *c).await?; drop(c);
    let Some(org) = org else { app.limits.take("room_unknown", &client.ip, 30, 900)?; return Err(not_found("room")) };
    let mut tx = Tx::begin(&app.pool, Who::system(org, "form")).await?;
    type L = (Uuid, Option<String>, Option<DateTime<Utc>>, Option<String>, Option<DateTime<Utc>>);
    let (id, pass, until, grant, grant_until): L = sqlx::query_as("select room_id, password_hash, expires_at, grant_hash, grant_expires_at from room_links where token_hash = $1").bind(&hash).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("room"))?;
    let mut room: Room = sqlx::query_as("select * from rooms where id = $1 and deleted_at is null").bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("room"))?;
    room.expires_at = [room.expires_at, until].into_iter().flatten().min();
    if room.status == "closed" || room.expires_at.is_some_and(|t| t <= Utc::now()) { return Err(Error::Conflict("This room is closed. Ask the sender for a new link.".into())); }
    let given = h.get("x-room-grant").and_then(|v| v.to_str().ok()).map(str::to_string).or_else(|| public::cookie(h, &app.cfg.cookie(&jar(id), false)));
    let unlocked = pass.is_none() || (given.is_some_and(|g| grant.as_deref() == Some(&hash_token(&g))) && grant_until.is_some_and(|t| t > Utc::now()));
    let keep = settings::load(&mut tx).await?.keep_ip; Ok(Visit { tx, room, unlocked, hash: pass, ip: settings::keep_ip(&keep, &client.ip) })
}
impl Visit { fn need(&self) -> Result<()> { if self.unlocked { Ok(()) } else { Err(Error::Forbidden("Enter the room's password first".into())) } } }

async fn show(v: &mut Visit) -> Result<Value> {
    let org = public::org(&mut v.tx).await?; let r = &v.room;
    if !v.unlocked { return Ok(json!({"locked": true, "org": org, "room": {"name": r.name}})); }
    type E = (Uuid, String, Option<Uuid>, String, Option<String>, Option<String>, Option<chrono::NaiveDate>, bool);
    let rows: Vec<E> = sqlx::query_as("select id, kind, ref_id, title, url, body, due_date, done from room_entries where room_id = $1 and deleted_at is null order by position, created_at, id").bind(r.id).fetch_all(&mut *v.tx.c).await?; let mut entries = vec![];
    for (id, kind, rid, title, url, body, due, done) in rows {
        let mut e = json!({"id": id, "kind": kind, "title": title, "url": url, "body": body, "due_date": due, "done": done});
        match (kind.as_str(), rid) {
            // Drafts are not for clients, and neither is anything that was deleted since.
            ("agreement", Some(i)) => { let Ok(a) = access::load(&mut v.tx, i).await else { continue }; if a.version == 0 || matches!(a.status.as_str(), "draft" | "pending_approval" | "approved" | "voided") { continue; } e["status"] = a.status.clone().into(); e["file_url"] = format!("files/{id}").into(); }
            ("document", Some(i)) => { let s: Option<String> = sqlx::query_scalar("select status from documents where id = $1 and deleted_at is null").bind(i).fetch_optional(&mut *v.tx.c).await?; if !s.is_some_and(|s| !matches!(s.as_str(), "draft" | "pending_approval" | "approved" | "void")) { continue; } e["document"] = crate::platform::share::document(&mut v.tx, i).await?; }
            ("file", Some(i)) => { let f: Option<(String, i64)> = sqlx::query_as("select mime, size from files where id = $1 and deleted_at is null").bind(i).fetch_optional(&mut *v.tx.c).await?; let Some((mime, size)) = f else { continue }; e["mime"] = mime.into(); e["size"] = size.into(); e["file_url"] = format!("files/{id}").into(); }
            _ => {}
        }
        entries.push(e);
    }
    let comments: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', id, 'author', coalesce(name, 'Visitor'), 'body', body, 'at', at, 'entry_id', entry_id) from (select * from room_events where room_id = $1 and kind = 'commented' order by at desc limit 200) x order by at").bind(r.id).fetch_all(&mut *v.tx.c).await?;
    Ok(json!({"locked": false, "org": org, "room": {"name": r.name, "welcome": r.welcome, "allow_download": r.allow_download, "watermark": r.watermark, "expires_at": r.expires_at}, "entries": entries, "comments": comments}))
}
pub async fn get_h(State(app): State<App>, client: Client, h: HeaderMap, Path(token): Path<String>) -> Result<Json<Value>> { let mut v = enter(&app, &client, &h, &token).await?; Ok(Json(show(&mut v).await?)) }
#[derive(Deserialize)] pub struct Password { password: String }
pub async fn unlock_h(State(app): State<App>, client: Client, h: HeaderMap, Path(token): Path<String>, Json(b): Json<Password>) -> Result<Response> {
    let mut v = enter(&app, &client, &h, &token).await?; if v.unlocked { return Ok(Json(show(&mut v).await?).into_response()); }
    // Per visitor first, so that one person guessing doesn't lock out everyone; then for the link as a whole.
    let key = format!("{}:{}", v.room.id, client.ip); app.limits.take("room_password", &key, 5, 900)?;
    let tries: Option<i32> = sqlx::query_scalar("update room_links set attempts = attempts + 1 where room_id = $1 and attempts < 50 returning attempts").bind(v.room.id).fetch_optional(&mut *v.tx.c).await?;
    if tries.is_none() { return Err(Error::Conflict("Too many wrong passwords. Ask the sender for a new link.".into())); }
    if !auth::verify_password(b.password, v.hash.clone()).await? { v.tx.commit().await?; return field("password", "That password is incorrect"); }
    app.limits.refund("room_password", &key);
    // Several people use one link, so whoever unlocks later mustn't throw the others out.
    let fixed = grant_for(&app, v.room.id, v.hash.as_deref().unwrap_or(""));
    sqlx::query("update room_links set attempts = 0, grant_hash = $2, grant_expires_at = now() + interval '12 hours' where room_id = $1").bind(v.room.id).bind(hash_token(&fixed)).execute(&mut *v.tx.c).await?;
    v.unlocked = true; let mut out = show(&mut v).await?; out["grant"] = fixed.clone().into(); let id = v.room.id; v.tx.commit().await?;
    let set = format!("{}={fixed}; Path=/api/v1/public/rooms; HttpOnly; SameSite=Strict; Max-Age=43200{}", app.cfg.cookie(&jar(id), false), if app.cfg.secure_cookies { "; Secure" } else { "" });
    let mut r = Json(out).into_response(); r.headers_mut().insert(header::SET_COOKIE, HeaderValue::from_str(&set).map_err(|e| Error::Internal(e.into()))?); Ok(r)
}
/// The same for everyone who knows the password, and different as soon as it changes.
fn grant_for(app: &App, room: Uuid, hash: &str) -> String { use sha2::Digest; let mut h = sha2::Sha256::new(); h.update(b"room grant"); h.update(app.key); h.update(room.as_bytes()); h.update(hash.as_bytes()); format!("rg_{}", hex::encode(h.finalize())) }

#[derive(Default, Deserialize)] #[serde(default)] pub struct Seen { entry_id: Option<Uuid>, ms: Option<i32>, name: Option<String>, email: Option<String> }
fn who(n: Option<String>, e: Option<String>) -> (Option<String>, Option<String>) { let cut = |s: String| Some(s.trim().chars().filter(|c| !c.is_control()).take(200).collect::<String>()).filter(|s| !s.is_empty()); (n.and_then(cut), e.and_then(cut).filter(|e| auth::valid_email(e))) }
pub async fn view_h(State(app): State<App>, client: Client, h: HeaderMap, Path(token): Path<String>, Json(b): Json<Seen>) -> Result<Json<Value>> {
    let mut v = enter(&app, &client, &h, &token).await?; v.need()?; in_room(&mut v.tx, v.room.id, b.entry_id).await?; let (n, e) = who(b.name, b.email);
    let first: bool = sqlx::query_scalar("select not exists (select 1 from room_events where room_id = $1)").bind(v.room.id).fetch_one(&mut *v.tx.c).await?;
    sqlx::query("insert into room_events (room_id, entry_id, kind, name, email, ip, agent, ms) values ($1, $2, $3, $4, $5, $6, $7, $8)").bind(v.room.id).bind(b.entry_id).bind(if b.entry_id.is_some() { "viewed" } else { "opened" }).bind(n).bind(e).bind(&v.ip).bind(client.agent.as_deref()).bind(b.ms.map(|m| m.clamp(0, 86_400_000))).execute(&mut *v.tx.c).await?;
    if first { tell(&mut v.tx, &v.room, &format!("{} was opened for the first time", v.room.name), None).await?; }
    v.tx.commit().await?; Ok(Json(json!({"ok": true})))
}
async fn tell(tx: &mut Tx, r: &Room, title: &str, body: Option<&str>) -> Result<()> { match r.owner_id { Some(o) => util::notify(tx, o, "decision", title, body, ("room", r.id), &format!("/rooms/{}", r.id)).await, None => Ok(()) } }
#[derive(Deserialize)] pub struct Say { body: String, name: String, #[serde(default)] email: Option<String>, #[serde(default)] entry_id: Option<Uuid> }
pub async fn comment_h(State(app): State<App>, client: Client, h: HeaderMap, Path(token): Path<String>, Json(b): Json<Say>) -> Result<(StatusCode, Json<Value>)> {
    app.limits.take("room_comment", &client.ip, 20, 600)?; let mut v = enter(&app, &client, &h, &token).await?; v.need()?;
    let (Some(n), e) = who(Some(b.name), b.email) else { return field("name", "Enter your name") };
    let ip = v.ip.clone(); let c = comment(&mut v.tx, v.room.id, b.entry_id, &b.body, Some(&n), e.as_deref(), ip.as_deref()).await?;
    tell(&mut v.tx, &v.room, &format!("{n} wrote in {}", v.room.name), Some(&b.body.chars().take(200).collect::<String>())).await?; v.tx.commit().await?; Ok((StatusCode::CREATED, Json(c)))
}
/// A file from the room. Only what is in the room can be reached, by its entry.
pub async fn file_h(State(app): State<App>, client: Client, h: HeaderMap, Path((token, entry)): Path<(String, Uuid)>, Query(q): Query<Get>) -> Result<Response> {
    let mut v = enter(&app, &client, &h, &token).await?; v.need()?;
    let shown = show(&mut v).await?; if !shown["entries"].as_array().is_some_and(|e| e.iter().any(|e| e["id"] == json!(entry) && e["file_url"].is_string())) { return Err(not_found("file")); }
    let (kind, rid): (String, Uuid) = sqlx::query_as("select kind, ref_id from room_entries where id = $1").bind(entry).fetch_one(&mut *v.tx.c).await?;
    let (id, name, mime, signed) = if kind == "agreement" {
        let a = access::load(&mut v.tx, rid).await?; let signed = a.signed_file_id.filter(|_| a.status == "completed");
        let f = match signed { Some(f) => f, None => freeze::version(&mut v.tx, a.id, a.version).await?.pdf_file_id.ok_or_else(|| not_found("file"))? }; (f, plain::file_name(&a, ""), "application/pdf".to_string(), signed.is_some())
    } else { let (n, m): (String, String) = sqlx::query_as("select name, mime from files where id = $1").bind(rid).fetch_one(&mut *v.tx.c).await?; (rid, n, m, false) };
    let inline = matches!(mime.as_str(), "application/pdf" | "image/png" | "image/jpeg" | "image/webp" | "image/gif"); let download = q.yes() || !inline;
    if download && !v.room.allow_download { return Err(Error::Forbidden("Downloads are switched off for this room".into())); }
    let mut bytes = files::bytes(&mut v.tx, &app, id).await?;
    // Anything written on a signed file would look like tampering, so those stay as they are.
    if v.room.watermark && mime == "application/pdf" && !signed && let Ok(i) = paper::inspect(bytes.clone()).await {
        let text = format!("{} · {}", v.room.name, Utc::now().format("%Y-%m-%d")); let marks = (1..=i.pages.len() as u32).map(|page| paper::Mark { page, x: 0.05, y: 0.965, w: 0.9, h: 0.02, ink: paper::Ink::Text(text.clone()), language: None }).collect(); bytes = paper::overlay(bytes, marks).await?;
    }
    sqlx::query("insert into room_events (room_id, entry_id, kind, ip, agent) values ($1, $2, $3, $4, $5)").bind(v.room.id).bind(entry).bind(if download { "downloaded" } else { "viewed" }).bind(&v.ip).bind(client.agent.as_deref()).execute(&mut *v.tx.c).await?; v.tx.commit().await?;
    let mut r = plain::pdf(bytes, &name, download)?; let m = if inline { mime } else { "application/octet-stream".into() }; r.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_str(&m).map_err(|e| Error::Internal(e.into()))?); r.headers_mut().insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff")); Ok(r)
}
