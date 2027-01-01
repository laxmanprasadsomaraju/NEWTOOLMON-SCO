//! Files. Bytes live under DATA_DIR by their hash; rows say what each upload is attached to, and
//! whoever may open that thing may open the file.
use super::{compute::titles, items, model::*};
use crate::{ctx::{App, Ctx, Tx}, egress, error::{Error, Result, bad, field, not_found}, events::{self, Ev}};
use axum::{Json, body::Body, extract::{Multipart, Path, Query, Request, multipart::Field}, http::{HeaderValue, StatusCode, header}, response::Response};
use keystead_core::{caps::Access, columns::ColumnType as T, registry};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::{Path as FsPath, PathBuf};
use tokio::io::AsyncWriteExt;
use tower::ServiceExt;
use uuid::Uuid;

pub const MAX_BYTES: usize = 100 * 1024 * 1024;
pub const FILE: &str = "to_jsonb(f) - 'org_id' - 'custom' - 'deleted_at' - 'storage_key' || jsonb_build_object('url', '/api/v1/files/' || f.id || '/content')";
/// Types a browser shows without running anything. Everything else downloads.
const INLINE: &[&str] = &["image/png", "image/jpeg", "image/gif", "image/webp", "image/avif", "application/pdf", "video/mp4", "video/webm", "audio/mpeg", "audio/ogg", "audio/wav", "audio/webm", "audio/m4a", "text/plain"];

fn io(e: std::io::Error) -> Error { Error::Internal(e.into()) }
fn clean_name(n: &str) -> String { let n: String = n.rsplit(['/', '\\']).next().unwrap_or("").chars().filter(|c| !c.is_control()).take(200).collect(); let n = n.trim().trim_matches('.').trim(); if n.is_empty() { "file".into() } else { n.into() } }
/// RFC 6266: a plain name for old clients, the real one percent-encoded.
pub fn disposition(download: bool, name: &str) -> String {
    let plain: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || " ._-()".contains(c) { c } else { '_' }).collect();
    let full: String = name.bytes().map(|b| if b.is_ascii_alphanumeric() || b"._-".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    format!("{}; filename=\"{plain}\"; filename*=UTF-8''{full}", if download { "attachment" } else { "inline" })
}

/// An upload on disk that no row points at yet. Dropped unkept, it removes itself.
pub struct Staged { tmp: PathBuf, pub name: String, mime: String, size: i64, sha: String }
impl Drop for Staged { fn drop(&mut self) { let _ = std::fs::remove_file(&self.tmp); } }
/// Writes an upload to disk piece by piece, counting and hashing on the way, and has it checked for viruses.
struct Writer<'a> { app: &'a App, s: Staged, out: tokio::fs::File, h: Sha256, max: usize }
impl<'a> Writer<'a> {
    async fn new(app: &'a App, name: &str, max: usize) -> Result<Writer<'a>> {
        let name = clean_name(name);
        // The extension decides the type; what the uploader claims is not trusted.
        let mime = mime_guess::from_path(&name).first_raw().unwrap_or("application/octet-stream").to_string();
        let dir = FsPath::new(&app.cfg.data_dir).join("files").join("tmp"); tokio::fs::create_dir_all(&dir).await.map_err(io)?;
        let s = Staged { tmp: dir.join(Uuid::new_v4().simple().to_string()), name, mime, size: 0, sha: String::new() };
        let out = tokio::fs::File::create(&s.tmp).await.map_err(io)?; Ok(Writer { app, s, out, h: Sha256::new(), max })
    }
    async fn add(&mut self, c: &[u8]) -> Result<()> {
        self.s.size += c.len() as i64; if self.s.size > self.max as i64 { return too_big(self.max); }
        self.h.update(c); self.out.write_all(c).await.map_err(io)
    }
    async fn done(self) -> Result<Staged> {
        let Writer { app, mut s, out, h, .. } = self;
        out.sync_all().await.map_err(io)?; if s.size == 0 { return field("file", "This file is empty"); }
        if app.cfg.virus_scanner.is_some() { crate::scan::look(app, tokio::fs::File::open(&s.tmp).await.map_err(io)?, &s.name).await?; }
        s.sha = hex::encode(h.finalize()); Ok(s)
    }
}
fn too_big<T>(max: usize) -> Result<T> { field("file", format!("Files can be at most {} MB", max / 1024 / 1024)) }
pub async fn stage(app: &App, mut f: Field<'_>, max: usize) -> Result<Staged> {
    let mut w = Writer::new(app, f.file_name().unwrap_or("file"), max).await?;
    while let Some(c) = f.chunk().await.map_err(|e| Error::Bad(format!("The upload was interrupted: {}", e.body_text())))? { w.add(&c).await?; }
    w.done().await
}
/// Downloads a file from an address another service gave us. A `file` error means trying again won't help.
pub async fn stage_url(app: &App, url: &str, name: &str, max: usize) -> Result<Staged> {
    let mut r = egress::Req::new(reqwest::Method::GET, url); r.timeout = std::time::Duration::from_secs(900);
    let mut res = egress::open(app, r).await?;
    if !res.status().is_success() { return bad(format!("The other server answered {}", res.status().as_u16())); }
    if res.content_length().is_some_and(|n| n > max as u64) { return too_big(max); }
    let mut w = Writer::new(app, name, max).await?;
    while let Some(c) = res.chunk().await.map_err(egress::failed)? { w.add(&c).await?; }
    w.done().await
}
pub struct On<'a> { pub object_type: Option<&'a str>, pub object_id: Option<Uuid>, pub column_key: Option<&'a str>, pub replaces: Option<Uuid> }
/// Keeps a staged upload and attaches it. Access must already be checked.
pub async fn keep(tx: &mut Tx, app: &App, s: Staged, on: On<'_>) -> Result<Uuid> {
    let key = format!("{}/{}", &s.sha[..2], s.sha); let to = FsPath::new(&app.cfg.data_dir).join("files").join(&key);
    // Taking the row back first makes the cleanup job, which holds it while it deletes, finish before we look.
    sqlx::query("delete from file_orphans where storage_key = $1").bind(&key).execute(&mut *tx.c).await?;
    if !tokio::fs::try_exists(&to).await.map_err(io)? { if let Some(d) = to.parent() { tokio::fs::create_dir_all(d).await.map_err(io)?; } tokio::fs::rename(&s.tmp, &to).await.map_err(io)?; }
    Ok(sqlx::query_scalar("insert into files (object_type, object_id, column_key, name, mime, size, storage_key, sha256, replaces_id, version) values ($1,$2,$3,$4,$5,$6,$7,$8,$9, coalesce((select version + 1 from files where id = $9), 1)) returning id")
        .bind(on.object_type).bind(on.object_id).bind(on.column_key).bind(&s.name).bind(&s.mime).bind(s.size).bind(key).bind(&s.sha).bind(on.replaces).fetch_one(&mut *tx.c).await?)
}

/// Checks the caller may read (or change) files on something. Returns its board, if it has one, and its title.
pub async fn access(tx: &mut Tx, ty: &str, id: Uuid, column: Option<&str>, write: bool) -> Result<(Option<Uuid>, String)> {
    let gone = || not_found(if registry::REGISTRY.iter().any(|r| r.singular == ty) || matches!(ty, "item" | "board" | "update" | "user") { ty } else { "object" });
    match ty {
        "item" => {
            let b = items::board_for(tx, id).await?; let r = Row::find(tx, id, false).await?;
            if let Some(k) = column { let Some(c) = b.col(r.parent_id.is_some(), k).filter(|c| c.visible && c.ty == T::File) else { return field("column_key", "This item has no such file column") }; if write && c.locked { b.need_owner()?; } }
            if write { b.need_item(tx, &r).await?; } Ok((Some(b.id), r.name))
        }
        "board" => { let b = Board::load(tx, id).await?; if write { b.need_items()?; } Ok((Some(id), b.name)) }
        "update" => { // files in a comment follow what the comment is on
            let u: Option<(String, Uuid, Option<Uuid>)> = sqlx::query_as("select object_type, object_id, created_by from updates where id = $1 and deleted_at is null").bind(id).fetch_optional(&mut *tx.c).await?;
            let (t, o, by) = u.ok_or_else(gone)?; if t == "update" { return Err(gone()); } if write && by != tx.who.user { return Err(Error::Forbidden("You can only change files on your own updates".into())); }
            Box::pin(access(tx, &t, o, None, false)).await
        }
        "user" => { if write && Some(id) != tx.who.user { tx.who.admin()?; } Ok((None, titles(tx, "users", &[id]).await?.remove(&id).ok_or_else(gone)?)) }
        "onboarding_plan" => { if write { crate::business::onboarding::may_attach(tx, ty, id).await?; } else { tx.who.need(keystead_core::caps::Module::Onboarding, Access::Read)?; if !crate::platform::visible(tx, ty, id).await? { return Err(gone()); } } Ok((None, crate::platform::title_of(tx, ty, id).await?)) }
        "onboarding_step" | "onboarding_upload" => { if !crate::platform::visible(tx, ty, id).await? { return Err(gone()); } if write { crate::business::onboarding::may_attach(tx, ty, id).await?; } Ok((None, crate::platform::title_of(tx, "onboarding_step", id).await?)) }
        "agreement" if write => { let a = crate::agreements::access::edit(tx, id).await?; crate::agreements::access::need_draft(&a)?; Ok((None, a.title)) }
        "agreement" => { let a = crate::agreements::access::load(tx, id).await?; crate::agreements::freeze::need_money(tx, &a)?; Ok((None, a.title)) } // its files show the quote's prices
        _ => { let r = registry::REGISTRY.iter().find(|r| r.singular == ty || r.key == ty).ok_or_else(gone)?; let t = titles(tx, r.key, &[id]).await?.remove(&id).ok_or_else(gone)?; if write { tx.who.need_on(r, Access::Write)?; } Ok((None, t)) }
    }
}
/// Stores bytes made by the server, or already checked by it: for viruses too, see `scan::look`. Access must already be checked.
pub async fn store(tx: &mut Tx, app: &App, bytes: &[u8], name: &str, mime: &str, on: On<'_>) -> Result<Uuid> {
    let sha = hex::encode(Sha256::digest(bytes)); let dir = FsPath::new(&app.cfg.data_dir).join("files").join("tmp"); tokio::fs::create_dir_all(&dir).await.map_err(io)?;
    let s = Staged { tmp: dir.join(Uuid::new_v4().simple().to_string()), name: clean_name(name), mime: mime.into(), size: bytes.len() as i64, sha };
    let mut out = tokio::fs::File::create(&s.tmp).await.map_err(io)?; out.write_all(bytes).await.map_err(io)?; out.sync_all().await.map_err(io)?;
    keep(tx, app, s, on).await
}
/// A file's bytes, without a check who asks. Fails if they no longer match what was stored.
pub async fn bytes(tx: &mut Tx, app: &App, id: Uuid) -> Result<Vec<u8>> {
    let (key, sha): (String, Option<String>) = sqlx::query_as("select storage_key, sha256 from files where id = $1").bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("file"))?;
    let b = tokio::fs::read(FsPath::new(&app.cfg.data_dir).join("files").join(key)).await.map_err(io)?;
    if sha.is_some_and(|s| s != hex::encode(Sha256::digest(&b))) { return Err(Error::Conflict("The stored file was changed outside Keystead".into())); }
    Ok(b)
}
#[derive(sqlx::FromRow)] struct File { id: Uuid, object_type: Option<String>, object_id: Option<Uuid>, column_key: Option<String>, name: String, mime: String, storage_key: String, created_by: Option<Uuid> }
/// A file the caller may use. Unattached files belong to whoever uploaded them, or to a record naming them.
async fn open(tx: &mut Tx, id: Uuid, write: bool) -> Result<(File, Option<Uuid>)> {
    let f: File = sqlx::query_as("select id, object_type, object_id, column_key, name, mime, storage_key, created_by from files where id = $1 and deleted_at is null").bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("file"))?;
    let board = match (&f.object_type, f.object_id) {
        (Some(t), Some(_)) if t == "onboarding_plan" && !write => if crate::business::onboarding::shows_file(tx, id).await? { None } else { return Err(not_found("file")) },
        (Some(t), Some(o)) => access(tx, t, o, f.column_key.as_deref(), write).await.map_err(|e| if matches!(e, Error::NotFound(_) | Error::Field { .. }) { not_found("file") } else { e })?.0,
        _ => {
            let mine = tx.who.manages() || (f.created_by.is_some() && f.created_by == tx.who.user);
            if !mine { let on: Option<Uuid> = sqlx::query_scalar("select id from expenses where file_id = $1 and deleted_at is null limit 1").bind(id).fetch_optional(&mut *tx.c).await?; let ok = match on { Some(e) if !write => titles(tx, "expenses", &[e]).await?.contains_key(&e), _ => false } || (!write && f.mime.starts_with("image/") && crate::agreements::content::shows_picture(tx, id).await?); if !ok { return Err(not_found("file")); } }
            None
        }
    };
    Ok((f, board))
}
/// Whether the caller can open a file, and so may point others to it.
pub async fn may_open(tx: &mut Tx, id: Uuid) -> Result<bool> { match Box::pin(open(tx, id, false)).await { Ok(_) => Ok(true), Err(Error::NotFound(_) | Error::Forbidden(_)) => Ok(false), Err(e) => Err(e) } }
async fn shown(tx: &mut Tx, id: Uuid) -> Result<Value> { Ok(sqlx::query_scalar(&format!("select {FILE} from files f where id = $1")).bind(id).fetch_one(&mut *tx.c).await?) }

pub async fn upload_h(ctx: Ctx, mut form: Multipart) -> Result<(StatusCode, Json<Value>)> {
    let (mut file, mut ty, mut oid, mut col, mut replaces) = (None, None, None, None, None);
    let id = |k: &str, s: String| Uuid::parse_str(s.trim()).map_err(|_| Error::Field { field: k.into(), message: format!("`{k}` must be an id") });
    while let Some(f) = form.next_field().await.map_err(|e| Error::Bad(e.body_text()))? {
        let k = f.name().unwrap_or("").to_string();
        if k == "file" { if file.is_some() { return bad("Send one file at a time"); } file = Some(stage(&ctx.app, f, MAX_BYTES).await?); continue; }
        let v = f.text().await.map_err(|e| Error::Bad(e.body_text()))?; if v.trim().is_empty() { continue; }
        match k.as_str() { "object_type" => ty = Some(v), "object_id" => oid = Some(id(&k, v)?), "column_key" => col = Some(v), "replaces_id" => replaces = Some(id(&k, v)?), _ => {} }
    }
    let Some(s) = file else { return field("file", "Attach a file") }; let mut tx = ctx.tx().await?;
    if let Some(r) = replaces { let (old, _) = open(&mut tx, r, true).await?; if ty.is_none() { (ty, oid, col) = (old.object_type, old.object_id, old.column_key); } else if ty != old.object_type || oid != old.object_id { return field("replaces_id", "A new version must be on the same thing"); } }
    let (board, title) = match (&ty, oid) { (Some(t), Some(o)) => { let (b, n) = access(&mut tx, t, o, col.as_deref(), true).await?; (b, Some(n)) } (None, None) => { if tx.who.role == "guest" { return field("object_type", "Say what this file is for"); } (None, None) } _ => return field("object_id", "Send object_type and object_id together") };
    let name = s.name.clone(); let new = keep(&mut tx, &ctx.app, s, On { object_type: ty.as_deref(), object_id: oid, column_key: col.as_deref(), replaces }).await?;
    if let (Some(t), Some(o)) = (&ty, oid) { let hidden = hidden_col(&mut tx, board, t, o, col.as_deref()).await?; events::emit(&mut tx, Ev { verb: "file_added", object_type: t, object_id: o, board_id: board, title: title.as_deref(), data: json!({"file_id": new, "name": if hidden { Value::Null } else { name.into() }, "column_key": col}) }).await?; }
    let v = shown(&mut tx, new).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(v)))
}
/// Whether a file sits in a column limited to some people, whose file names stay out of the event log.
async fn hidden_col(tx: &mut Tx, board: Option<Uuid>, ty: &str, item: Uuid, key: Option<&str>) -> Result<bool> { let (Some(b), Some(k), "item") = (board, key, ty) else { return Ok(false) }; Ok(sqlx::query_scalar("select coalesce(bool_or(cardinality(c.view_restricted_to) > 0), false) from columns c join items i on i.id = $3 and (i.parent_id is not null) = (c.scope = 'subitem') where c.board_id = $1 and c.key = $2 and c.deleted_at is null").bind(b).bind(k).bind(item).fetch_one(&mut *tx.c).await?) }

#[derive(Deserialize)] pub struct ListQ { object_type: Option<String>, object_id: Option<Uuid>, board_id: Option<Uuid> }
/// Files on one thing, or on every item of a board. Superseded versions are listed under the newest.
pub async fn list_h(ctx: Ctx, Query(q): Query<ListQ>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    let only = format!("{FILE} || jsonb_build_object('created_by_name', (select name from users where id = f.created_by), 'versions', (with recursive v as (select p.id, p.name, p.version, p.created_at, p.replaces_id from files p where p.id = f.replaces_id union all select p.id, p.name, p.version, p.created_at, p.replaces_id from files p join v on p.id = v.replaces_id) select coalesce(jsonb_agg(jsonb_build_object('id', v.id, 'name', v.name, 'version', v.version, 'created_at', v.created_at) order by v.version desc), '[]') from v)");
    let latest = "f.deleted_at is null and not exists (select 1 from files n where n.replaces_id = f.id and n.deleted_at is null)";
    let v: Vec<Value> = match (&q.object_type, q.object_id, q.board_id) {
        (Some(t), Some(o), _) => {
            let (board, _) = access(&mut tx, t, o, None, false).await?; let hidden = match board { Some(b) if t == "item" => hidden_keys(&Board::load(&mut tx, b).await?), _ => vec![] };
            sqlx::query_scalar(&format!("select {only}) from files f where f.object_type = $1 and f.object_id = $2 and {latest} and not (coalesce(column_key, '') = any($3)) order by created_at desc, id")).bind(t).bind(o).bind(hidden).fetch_all(&mut *tx.c).await?
        }
        (_, _, Some(b)) => { let b = Board::load(&mut tx, b).await?; sqlx::query_scalar(&format!("select {only}, 'item_name', i.name) from files f left join items i on f.object_type = 'item' and i.id = f.object_id where {latest} and ((i.board_id = $1 and i.deleted_at is null) or (f.object_type = 'board' and f.object_id = $1)) and not (coalesce(column_key, '') = any($2)) order by f.created_at desc, f.id limit 2000")).bind(b.id).bind(hidden_keys(&b)).fetch_all(&mut *tx.c).await? }
        _ => return bad("Send object_type and object_id, or board_id"),
    };
    Ok(Json(json!({"total": v.len(), "data": v})))
}
fn hidden_keys(b: &Board) -> Vec<String> { b.cols.iter().filter(|c| !c.visible).map(|c| c.key.clone()).collect() }

#[derive(Deserialize)] pub struct ContentQ { download: Option<String> }
pub async fn content_h(ctx: Ctx, Path(id): Path<Uuid>, Query(q): Query<ContentQ>, req: Request) -> Result<Response> { let mut tx = ctx.tx().await?; let (f, _) = open(&mut tx, id, false).await?; drop(tx); serve(&ctx.app, &f, q.download.is_some_and(|d| d != "0" && d != "false"), req).await }
/// Sends a file whose reader has been checked by the caller.
pub async fn serve_as(tx: &mut Tx, app: &App, id: Uuid, download: bool, req: Request) -> Result<Response> {
    let f: File = sqlx::query_as("select id, object_type, object_id, column_key, name, mime, storage_key, created_by from files where id = $1 and deleted_at is null").bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("file"))?;
    serve(app, &f, download, req).await
}
async fn serve(app: &App, f: &File, download: bool, req: Request) -> Result<Response> {
    let path = FsPath::new(&app.cfg.data_dir).join("files").join(&f.storage_key);
    if !tokio::fs::try_exists(&path).await.map_err(io)? { return Err(not_found("file")); }
    let res = tower_http::services::ServeFile::new(path).oneshot(req).await.unwrap_or_else(|e| match e {}); let mut res = res.map(Body::new);
    let inline = !download && INLINE.contains(&f.mime.as_str()); let mime = if f.mime == "text/plain" { "text/plain; charset=utf-8" } else { &f.mime };
    for (k, v) in [(header::CONTENT_TYPE, mime.to_string()), (header::CONTENT_DISPOSITION, disposition(!inline, &f.name)), (header::CACHE_CONTROL, "private, no-cache".into())] { res.headers_mut().insert(k, HeaderValue::from_str(&v).map_err(|e| Error::Internal(e.into()))?); }
    // Even an inline type can't load or run anything of ours. PDFs need their viewer, which a sandbox blocks.
    res.headers_mut().insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(if f.mime == "application/pdf" { "default-src 'none'; object-src 'self'; style-src 'unsafe-inline'" } else { "default-src 'none'; img-src 'self'; media-src 'self'; style-src 'unsafe-inline'; sandbox" }));
    Ok(res)
}
pub async fn update_h(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Value>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let (f, board) = open(&mut tx, id, true).await?; let b = object(b)?;
    let approved = match b.get("approved") { None => None, Some(Value::Null) => Some(None), Some(Value::Bool(x)) => Some(Some(*x)), _ => return field("approved", "`approved` must be true, false or null") };
    let notes = b.get("annotations"); if notes.is_some_and(|a| !a.is_array() || a.to_string().len() > 500_000) { return field("annotations", "`annotations` must be a list"); }
    let name = text_of(&b, "name", 200)?.map(|n| clean_name(&n));
    // A new extension must not turn a download into something browsers open.
    let mime = name.as_ref().map(|n| mime_guess::from_path(n).first_raw().unwrap_or("application/octet-stream"));
    sqlx::query("update files set approved = case when $2 then $3 else approved end, annotations = coalesce($4, annotations), name = coalesce($5, name), mime = coalesce($6, mime) where id = $1").bind(id).bind(approved.is_some()).bind(approved.flatten()).bind(notes).bind(name).bind(mime).execute(&mut *tx.c).await?;
    if let (Some(a), Some(t), Some(o)) = (approved.flatten(), &f.object_type, f.object_id) { let hide = hidden_col(&mut tx, board, t, o, f.column_key.as_deref()).await?; events::emit(&mut tx, Ev { verb: if a { "file_approved" } else { "file_rejected" }, object_type: t, object_id: o, board_id: board, title: None, data: json!({"file_id": f.id, "name": if hide { Value::Null } else { f.name.clone().into() }}) }).await?; }
    let v = shown(&mut tx, id).await?; tx.commit().await?; Ok(Json(v))
}
pub async fn delete_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> {
    let mut tx = ctx.tx().await?; let (f, board) = open(&mut tx, id, true).await?;
    // Deleting removes the file with its history, so an older version doesn't reappear in its place.
    sqlx::query("with recursive v as (select id, replaces_id from files where id = $1 union select p.id, p.replaces_id from files p join v on p.id = v.replaces_id) update files set deleted_at = now() where id in (select id from v)").bind(id).execute(&mut *tx.c).await?;
    if let (Some(t), Some(o)) = (&f.object_type, f.object_id) { let hide = hidden_col(&mut tx, board, t, o, f.column_key.as_deref()).await?; events::emit(&mut tx, Ev { verb: "file_removed", object_type: t, object_id: o, board_id: board, title: None, data: json!({"file_id": f.id, "name": if hide { Value::Null } else { f.name.into() }}) }).await?; }
    tx.commit().await?; Ok(StatusCode::NO_CONTENT)
}
