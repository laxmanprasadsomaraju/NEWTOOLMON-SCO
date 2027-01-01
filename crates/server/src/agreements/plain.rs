//! Reading an agreement whole, and editing its parts.
use super::{access::{self, Agreement}, evidence, fields, freeze, paper};
use crate::{boards::files, crud, ctx::{Ctx, Tx}, error::{Error, Result, bad, field, not_found}, platform::richtext};
use axum::{Json, body::Body, extract::{Multipart, Path, Query}, http::{HeaderValue, StatusCode, header}, response::Response};
use keystead_core::caps::{Access, Module};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub const MAX_FILE: usize = 25 * 1024 * 1024;

/// People who work on an agreement see how signing goes; someone who is only asked to sign sees what a signer sees.
pub fn insider(tx: &Tx, a: &Agreement) -> bool { let me = tx.who.user; tx.who.manages() || a.visibility == "team" || (me.is_some() && (a.owner_id == me || a.created_by == me)) || me.is_some_and(|m| a.collaborator_ids.contains(&m)) }

pub async fn full(tx: &mut Tx, id: Uuid) -> Result<Value> {
    let a = access::load(tx, id).await?; let inside = insider(tx, &a); let change = access::may_change(tx, &a);
    let row = crud::fetch(tx, crud::resource("agreements")?, id).await?;
    let mut rs: Vec<Value> = sqlx::query_scalar("select to_jsonb(r) - 'org_id' - 'custom' - 'deleted_at' || jsonb_build_object('has_access_code', exists (select 1 from agreement_codes c where c.recipient_id = r.id)) from agreement_recipients r where agreement_id = $1 and deleted_at is null order by sign_order, position, created_at, id").bind(id).fetch_all(&mut *tx.c).await?;
    if !inside { for r in &mut rs { if r["user_id"] != json!(tx.who.user) { for k in ["email", "phone", "consent", "signature", "decline_reason"] { r[k] = Value::Null; } } } }
    let fs: Vec<Value> = sqlx::query_scalar("select to_jsonb(f) - 'org_id' - 'custom' - 'deleted_at' from agreement_fields f where agreement_id = $1 and deleted_at is null order by position, created_at, id").bind(id).fetch_all(&mut *tx.c).await?;
    let document = if a.document_id.is_some() && tx.who.can(Module::Finance, Access::Read) {
        // Once sent, what counts is what was sent.
        if a.version > 0 && a.status != "draft" { freeze::version(tx, id, a.version).await?.snapshot["document"].take() } else { freeze::draft(tx, &a, true).await?.quote.unwrap_or_default() }
    } else { Value::Null };
    let approvals: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', p.id, 'approver_id', p.approver_id, 'approver_name', u.name, 'status', p.status, 'note', p.note, 'decided_at', p.decided_at) from approvals p join users u on u.id = p.approver_id where object_type = 'agreement' and object_id = $1 and p.deleted_at is null order by p.created_at, u.name").bind(id).fetch_all(&mut *tx.c).await?;
    let versions: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('version', version, 'sent_at', sent_at, 'content_hash', content_hash, 'pdf_sha256', pdf_sha256, 'created_by', created_by) from agreement_versions where agreement_id = $1 order by version desc").bind(id).fetch_all(&mut *tx.c).await?;
    let (events, views): (Vec<Value>, Vec<Value>) = if inside { (evidence::list(tx, id).await?, sqlx::query_scalar("select jsonb_build_object('recipient_id', recipient_id, 'at', at, 'pages', pages) from agreement_views where agreement_id = $1 order by at").bind(id).fetch_all(&mut *tx.c).await?) } else { (vec![], vec![]) };
    let mine = approvals.iter().any(|p| p["approver_id"] == json!(tx.who.user) && p["status"] == "pending");
    let s = a.status.as_str(); let sell = a.document_id.is_none() || tx.who.can(Module::Finance, Access::Write);
    Ok(json!({"agreement": row, "recipients": rs, "fields": fs, "document": document, "approvals": approvals, "events": events, "versions": versions, "views": views, "can": {
        "edit": change && s == "draft", "send": change && sell && matches!(s, "draft" | "approved"), "approve": mine && s == "pending_approval", "request_approval": change && s == "draft", "remind": change && a.out() && !a.overdue(),
        "void": change && (a.out() || matches!(s, "pending_approval" | "approved")), "extend": change && a.out(), "revise": change && !matches!(s, "draft" | "completed"), "delete": change && !a.out() && s != "completed", "override": change && tx.who.manages(),
        "sign": rs_mine(tx, id).await? }}))
}
async fn rs_mine(tx: &mut Tx, id: Uuid) -> Result<bool> { Ok(sqlx::query_scalar("select exists (select 1 from agreement_recipients where agreement_id = $1 and user_id = cur_user() and status in ('sent','viewed') and role in ('signer','approver') and deleted_at is null)").bind(id).fetch_one(&mut *tx.c).await?) }

pub async fn full_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; Ok(Json(full(&mut tx, id).await?)) }
async fn put(ctx: Ctx, id: Uuid, rows: Vec<Value>, people: bool) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let a = access::edit(&mut tx, id).await?; access::need_draft(&a)?;
    if people { fields::put_recipients(&mut tx, &a, rows).await?; } else { fields::put_fields(&mut tx, &a, rows).await?; }
    access::announce(&mut tx, &a, if people { "recipients_changed" } else { "fields_changed" }, json!({})).await?;
    let v = full(&mut tx, id).await?; tx.commit().await?; Ok(Json(v))
}
pub async fn put_recipients_h(ctx: Ctx, Path(id): Path<Uuid>, Json(rows): Json<Vec<Value>>) -> Result<Json<Value>> { put(ctx, id, rows, true).await }
pub async fn put_fields_h(ctx: Ctx, Path(id): Path<Uuid>, Json(rows): Json<Vec<Value>>) -> Result<Json<Value>> { put(ctx, id, rows, false).await }

pub async fn check_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let a = access::load(&mut tx, id).await?; if !insider(&tx, &a) { return Err(Error::Forbidden("Only people working on this agreement can check it".into())); } Ok(Json(freeze::check(&mut tx, &ctx.app, &a).await?.json())) }

// ── files ──

pub fn pdf(bytes: Vec<u8>, name: &str, download: bool) -> Result<Response> {
    let mut r = Response::new(Body::from(bytes));
    for (k, v) in [(header::CONTENT_TYPE, "application/pdf".to_string()), (header::CONTENT_DISPOSITION, files::disposition(download, name)), (header::CACHE_CONTROL, "private, no-store".into()), (header::CONTENT_SECURITY_POLICY, "default-src 'none'; object-src 'self'; style-src 'unsafe-inline'".into()), (header::REFERRER_POLICY, "no-referrer".into())] { r.headers_mut().insert(k, HeaderValue::from_str(&v).map_err(|e| Error::Internal(e.into()))?); }
    Ok(r)
}
pub fn file_name(a: &Agreement, what: &str) -> String { format!("{}{}.pdf", a.title.chars().take(80).collect::<String>(), what) }
#[derive(Default, Deserialize)] #[serde(default)] pub struct Get { pub download: Option<String> }
impl Get { pub fn yes(&self) -> bool { self.download.as_deref().is_some_and(|d| d != "0" && d != "false") } }
pub async fn preview_h(ctx: Ctx, Path(id): Path<Uuid>, Query(q): Query<Get>) -> Result<Response> {
    ctx.app.limits.take("agreement_preview", &ctx.user.to_string(), 60, 60)?;
    let mut tx = ctx.tx().await?; let a = access::load(&mut tx, id).await?; freeze::need_money(&tx, &a)?;
    let bytes = if a.version > 0 && a.status != "draft" { let f = freeze::version(&mut tx, id, a.version).await?.pdf_file_id.ok_or_else(|| not_found("file"))?; files::bytes(&mut tx, &ctx.app, f).await? }
        else { let d = freeze::draft(&mut tx, &a, true).await?; freeze::pdf(&mut tx, &ctx.app, &a, &d, Some("Draft")).await?.pdf };
    pdf(bytes, &file_name(&a, " (preview)"), q.yes())
}
async fn finished(ctx: Ctx, id: Uuid, certificate: bool, download: bool) -> Result<Response> {
    let mut tx = ctx.tx().await?; let a = access::load(&mut tx, id).await?; if !certificate { freeze::need_money(&tx, &a)?; } else if !insider(&tx, &a) { return Err(Error::Forbidden("Open it with your own signing link".into())); }
    let Some(f) = (if certificate { a.certificate_file_id } else { a.signed_file_id }) else { return Err(Error::Conflict(if a.status == "completed" { "The signed copy is being made. Try again in a moment." } else { "Not everyone has signed yet" }.into())) };
    pdf(files::bytes(&mut tx, &ctx.app, f).await?, &file_name(&a, if certificate { " - certificate" } else { " - signed" }), download)
}
pub async fn signed_h(ctx: Ctx, Path(id): Path<Uuid>, Query(q): Query<Get>) -> Result<Response> { finished(ctx, id, false, q.yes()).await }
pub async fn certificate_h(ctx: Ctx, Path(id): Path<Uuid>, Query(q): Query<Get>) -> Result<Response> { finished(ctx, id, true, q.yes()).await }

/// One uploaded file, by content rather than by what it calls itself.
pub async fn one_file(form: &mut Multipart, max: usize) -> Result<(Option<(String, Vec<u8>)>, std::collections::HashMap<String, String>)> {
    let (mut file, mut rest) = (None, std::collections::HashMap::new());
    while let Some(mut f) = form.next_field().await.map_err(|e| Error::Bad(e.body_text()))? {
        let k = f.name().unwrap_or("").to_string();
        if k != "file" { let v = f.text().await.map_err(|e| Error::Bad(e.body_text()))?; if v.len() < 10_000 { rest.insert(k, v); } continue; }
        if file.is_some() { return bad("Send one file at a time"); }
        let name = f.file_name().unwrap_or("document.pdf").to_string(); let mut b = vec![];
        while let Some(c) = f.chunk().await.map_err(|e| Error::Bad(format!("The upload was interrupted: {}", e.body_text())))? { if b.len() + c.len() > max { return field("file", format!("Files can be at most {} MB", max >> 20)); } b.extend_from_slice(&c); }
        file = Some((name, b));
    }
    Ok((file, rest))
}
pub async fn upload_h(ctx: Ctx, mut form: Multipart) -> Result<(StatusCode, Json<Value>)> {
    ctx.who.need(Module::Agreements, Access::Write)?;
    let (Some((name, bytes)), rest) = one_file(&mut form, MAX_FILE).await? else { return field("file", "Attach a PDF") };
    crate::scan::look(&ctx.app, &bytes[..], &name).await?;
    let info = paper::inspect(bytes.clone()).await.map_err(|e| Error::Field { field: "file".into(), message: e.to_string() })?;
    let mut tx = ctx.tx().await?;
    let title = rest.get("title").map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).unwrap_or_else(|| name.trim_end_matches(".pdf").trim_end_matches(".PDF").to_string());
    let mut b = json!({"title": title, "format": "pdf"}); for k in ["kind", "document_type", "company_id", "contact_id", "deal_id", "project_id", "language"] { if let Some(v) = rest.get(k).filter(|v| !v.is_empty()) { b[k] = v.clone().into(); } }
    let row = crud::insert(&mut tx, crud::resource("agreements")?, b).await?; let id = crate::business::convert::id_of(&row)?;
    let f = files::store(&mut tx, &ctx.app, &bytes, &name, "application/pdf", files::On { object_type: Some("agreement"), object_id: Some(id), column_key: None, replaces: None }).await?;
    sqlx::query("update agreements set file_id = $2 where id = $1").bind(id).bind(f).execute(&mut *tx.c).await?;
    let mut v = full(&mut tx, id).await?; v["pdf"] = json!({"pages": info.pages, "fields": info.fields}); tx.commit().await?; Ok((StatusCode::CREATED, Json(v)))
}

// ── history ──

pub async fn events_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let a = access::load(&mut tx, id).await?; if !insider(&tx, &a) { return Err(Error::Forbidden("Only people working on this agreement see its evidence".into())); }
    let v = evidence::list(&mut tx, id).await?; Ok(Json(json!({"total": v.len(), "data": v})))
}
pub async fn version_h(ctx: Ctx, Path((id, n)): Path<(Uuid, i32)>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let a = access::load(&mut tx, id).await?; freeze::need_money(&tx, &a)?; let v = freeze::version(&mut tx, id, n).await?;
    Ok(Json(json!({"version": n, "content_hash": v.content_hash, "pdf_sha256": v.pdf_sha256, "snapshot": v.snapshot})))
}
#[derive(Deserialize)] pub struct Compare { from: i32, #[serde(default)] to: Option<i32> }
pub async fn compare_h(ctx: Ctx, Path(id): Path<Uuid>, Query(q): Query<Compare>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let a = access::load(&mut tx, id).await?; freeze::need_money(&tx, &a)?;
    let old = lines(&freeze::version(&mut tx, id, q.from).await?.snapshot);
    // Without `to`, against the text as it is now.
    let new = match q.to { Some(n) => lines(&freeze::version(&mut tx, id, n).await?.snapshot), None => { let d = freeze::draft(&mut tx, &a, true).await?; lines(&json!({"content": d.content, "document": d.quote})) } };
    Ok(Json(json!({"from": q.from, "to": q.to, "lines": diff(&old, &new)})))
}
fn lines(s: &Value) -> Vec<String> {
    let mut out: Vec<String> = if s["content"].is_object() { richtext::to_text(&s["content"]).lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect() } else { vec![] };
    for l in s["document"]["lines"].as_array().into_iter().flatten() { out.push(format!("{} × {} — {}", l["quantity"].to_string().trim_matches('"'), l["name"].as_str().unwrap_or(""), l["amount"].to_string().trim_matches('"'))); }
    if !s["document"].is_null() { out.push(format!("Total {} {}", s["document"]["total"].to_string().trim_matches('"'), s["document"]["currency"].as_str().unwrap_or(""))); }
    out.truncate(3000); out
}
/// Longest common subsequence over lines: small documents, so the simple table is enough.
fn diff(a: &[String], b: &[String]) -> Vec<Value> {
    let mut t = vec![vec![0u16; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() { for j in (0..b.len()).rev() { t[i][j] = if a[i] == b[j] { t[i + 1][j + 1] + 1 } else { t[i + 1][j].max(t[i][j + 1]) }; } }
    let (mut i, mut j, mut out) = (0, 0, vec![]);
    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && a[i] == b[j] { out.push(json!({"op": "same", "text": a[i]})); i += 1; j += 1; }
        else if i < a.len() && (j == b.len() || t[i + 1][j] >= t[i][j + 1]) { out.push(json!({"op": "removed", "text": a[i]})); i += 1; }
        else { out.push(json!({"op": "added", "text": b[j]})); j += 1; }
    }
    out
}

pub async fn summary_h(ctx: Ctx) -> Result<Json<Value>> {
    ctx.who.need(Module::Agreements, Access::Read)?; let mut tx = ctx.tx().await?;
    // The database shows only what the caller may see, so counts can't give away more.
    let v: Value = sqlx::query_scalar("with a as (select * from agreements where deleted_at is null)
        select jsonb_build_object('by_status', coalesce((select jsonb_object_agg(status, n) from (select status, count(*) n from a group by status) s), '{}'),
          'waiting_on_me', coalesce((select jsonb_agg(jsonb_build_object('agreement_id', a.id, 'title', a.title, 'number', a.number, 'recipient_id', r.id, 'role', r.role, 'sent_at', r.sent_at, 'expires_at', a.expires_at) order by r.sent_at) from a join agreement_recipients r on r.agreement_id = a.id where a.status in ('sent','viewed','partially_signed') and (a.expires_at is null or a.expires_at > now()) and r.user_id = cur_user() and r.status in ('sent','viewed') and r.role in ('signer','approver') and r.deleted_at is null), '[]'),
          'to_approve', coalesce((select jsonb_agg(jsonb_build_object('agreement_id', a.id, 'title', a.title, 'number', a.number)) from a join approvals p on p.object_type = 'agreement' and p.object_id = a.id where a.status = 'pending_approval' and p.approver_id = cur_user() and p.status = 'pending' and p.deleted_at is null), '[]'),
          'waiting_on_others', (select count(*) from a where status in ('sent','viewed','partially_signed') and (a.owner_id = cur_user() or agreements_unrestricted())), 'expiring', (select count(*) from a where a.lifecycle = 'expiring'),
          'median_hours', (select round((percentile_cont(0.5) within group (order by extract(epoch from completed_at - sent_at)) / 3600)::numeric, 1)::float8 from a where status = 'completed'))").fetch_one(&mut *tx.c).await?;
    Ok(Json(v))
}

#[cfg(test)]
mod tests { use super::*; #[test] fn line_diff() { let s = |x: &str| x.split(' ').map(str::to_string).collect::<Vec<_>>(); let d = diff(&s("a b c"), &s("a x c")); assert_eq!(d.iter().map(|l| l["op"].as_str().unwrap()).collect::<Vec<_>>(), ["same", "removed", "added", "same"]); } }
