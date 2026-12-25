//! Moving everything at once: files of any size in as background jobs, whole lists out as streams.
//!
//! A job is made, its file sent in as many pieces as the line needs, and run. It writes a few thousand rows per
//! transaction and notes how far it got, so it survives restarts; rows that can't be taken are kept with the reason.
pub mod dump; pub mod load; pub mod read;
use crate::{ctx::{App, Ctx, Tx, Who}, crud, error::{Error, Result, bad, field, not_found}, wire};
use axum::{Json, Router, body::Body, extract::{Path, Query, RawQuery}, http::{HeaderMap, StatusCode, header}, response::{IntoResponse, Response}, routing::{get, post, put}};
use futures::StreamExt;
use crate::agents::later;
use keystead_core::registry::{Kind, REGISTRY};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::{collections::HashMap, path::PathBuf, sync::OnceLock, time::Duration};
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

/// The largest file one job takes.
const LARGEST: u64 = 5 * 1024 * 1024 * 1024;

pub fn routes() -> Router<App> {
    Router::new().route("/bulk/jobs", get(list_h).post(create_h)).route("/bulk/jobs/{id}", get(get_h)).route("/bulk/jobs/{id}/data", put(data_h)).route("/bulk/jobs/{id}/run", post(run_h))
        .route("/bulk/jobs/{id}/cancel", post(cancel_h)).route("/bulk/jobs/{id}/undo", post(undo_h)).route("/bulk/jobs/{id}/rejected", get(rejected_h)).route("/bulk/import", post(import_h))
}
pub fn path(app: &App, id: Uuid) -> PathBuf { PathBuf::from(&app.cfg.data_dir).join("bulk").join(id.to_string()) }

#[derive(sqlx::FromRow, Clone)]
pub struct Job { pub id: Uuid, pub target: String, pub board_id: Option<Uuid>, pub name: Option<String>, pub format: String, pub operation: String, pub options: Value, pub status: String, pub seen: i64, pub seed: i64, pub created_by: Option<Uuid> }
const JOB: &str = "id, target, board_id, name, format, operation, options, status, seen, seed, created_by";
impl Job {
    pub fn text(&self, k: &str) -> Option<String> { self.options[k].as_str().map(str::trim).filter(|s| !s.is_empty()).map(Into::into) }
    pub fn list(&self, k: &str) -> Vec<String> { match &self.options[k] { Value::Array(a) => a.iter().filter_map(|v| v.as_str().map(Into::into)).collect(), Value::String(s) => s.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(), _ => vec![] } }
    /// Dates and authors from the file. Only admins may write in a colleague's name.
    pub fn history(&self, who: &Who) -> bool { self.options["history"] != false && who.admin().is_ok() }
}

/// The name its agent's mark goes by.
const KIND: &str = "bulk_job";

/// How far down a chain of references a table stands: whatever it points to is written before it.
pub fn order(name: &str) -> usize {
    static RANK: OnceLock<HashMap<&'static str, usize>> = OnceLock::new();
    fn rank(k: &'static str, on: &mut Vec<&'static str>, out: &mut HashMap<&'static str, usize>) -> usize {
        if let Some(n) = out.get(k) { return *n; } let Some(r) = crud::resource(k).ok() else { return 0 }; if on.contains(&k) { return 0; }
        on.push(k); let n = r.fields.iter().filter_map(|f| match f.kind { Kind::Ref(t) if t != k => Some(rank(t, on, out)), _ => None }).max().unwrap_or(0) + 1; on.pop(); if on.is_empty() { out.insert(k, n); } n
    }
    let all = RANK.get_or_init(|| { let mut out = HashMap::new(); for r in REGISTRY.iter() { rank(r.key, &mut vec![], &mut out); } out });
    called(name).and_then(|k| all.get(k).copied()).unwrap_or(1000)
}
/// `Companies`, `company` and `time-entries` are tables here.
fn called(name: &str) -> Option<&'static str> { let n = wire::accept::norm(name); REGISTRY.iter().find(|r| [r.key, r.singular, r.label].iter().any(|k| wire::accept::norm(k) == n)).map(|r| r.key) }
/// Where the rows of a file go.
pub fn target_of(job: &Job, part: &str) -> Result<(String, Option<Uuid>)> {
    if let Some(b) = job.board_id { return Ok(("items".into(), Some(b))); }
    if job.target != "all" { return Ok((job.target.clone(), None)); }
    match called(part) { Some(k) => Ok((k.into(), None)), None => bad(format!("“{part}” is no list here. Name each file in the zip after its list, such as companies.csv, projects.csv or time_entries.csv")) }
}

#[derive(Deserialize)]
struct New { target: Option<String>, into: Option<String>, board_id: Option<Uuid>, name: Option<String>, format: Option<String>, operation: Option<String>, /** The file itself, for callers who hold it as text: the job starts at once. */ data: Option<String>, #[serde(flatten)] rest: Map<String, Value> }
const OPTIONS: &[&str] = &["source", "match_on", "mapping", "date_order", "decimal", "create_missing", "history", "sheet"];
async fn create(ctx: &Ctx, n: New) -> Result<Job> {
    if let Some(k) = n.rest.keys().find(|k| !OPTIONS.contains(&k.as_str())) { return field(k, format!("Unknown option `{k}`. There are target, board_id, name, format, operation, {}", OPTIONS.join(", "))); }
    let target = match (n.target.or(n.into), n.board_id) { (_, Some(_)) => "items".into(), (Some(t), None) if t == "all" => t, (Some(t), None) if t == "items" => return field("board_id", "Items go onto a board. Say which with `board_id`"), (Some(t), None) => match called(&t) { Some(k) => k.to_string(), None => return field("target", format!("There is no list `{t}`. See GET /schema for all of them, or send `board_id`")) }, (None, None) => return field("target", "Say where the rows go: `target` with a list such as companies, or `board_id`") };
    let operation = n.operation.unwrap_or_else(|| "create".into()); if !matches!(operation.as_str(), "create" | "update" | "upsert") { return field("operation", "`operation` is create, update or upsert"); }
    let format = match n.format.as_deref().map(str::to_lowercase).filter(|f| !f.is_empty()) { None => String::new(), Some(f) => match read::format(&f) { Some(f) => f.into(), None => return field("format", "`format` is csv, ndjson, json, xlsx or zip") } };
    let mut rest = n.rest; for k in ["create_missing", "history"] { if let Some(v) = rest.get(k).and_then(Value::as_str) { let on = v == "true" || v == "1"; rest.insert(k.into(), on.into()); } }
    let s = |k: &str| rest.get(k).and_then(Value::as_str).map(str::to_string); wire::reading_of(s("date_order").as_deref(), s("decimal").as_deref())?;
    if rest.get("mapping").is_some_and(|m| !m.is_object() && !m.is_null()) { return field("mapping", "`mapping` goes from a column of the file to a field, such as {\"Client\": \"company_id\"}"); }
    load::may(&ctx.who, &target)?; let mut tx = ctx.tx().await?;
    if rest.get("history") == Some(&json!(true)) && ctx.who.admin().is_err() { return Err(Error::Forbidden("Only admins can keep the dates and authors of a file".into())); }
    if let Some(b) = n.board_id { let b = crate::boards::model::Board::load(&mut tx, b).await?; b.need_items()?; if rest.get("create_missing") == Some(&json!(true)) { b.need_structure()?; } }
    let open: i64 = sqlx::query_scalar("select count(*) from bulk_jobs where status = 'open' and created_by = cur_user()").fetch_one(&mut *tx.c).await?; if open >= 50 { return Err(Error::Conflict("50 of your jobs are waiting for their file. Cancel some first.".into())); }
    let seed = rand::random::<i64>();
    let j: Job = sqlx::query_as(&format!("insert into bulk_jobs (target, board_id, name, format, operation, options, seed) values ($1,$2,left($3, 200),$4,$5,$6,$7) returning {JOB}")).bind(&target).bind(n.board_id).bind(n.name).bind(format).bind(operation).bind(Value::Object(rest)).bind(seed).fetch_one(&mut *tx.c).await?;
    later::mark(&mut tx, KIND, j.id).await?; tx.commit().await?; Ok(j)
}
/// Jobs are for whoever started them, and admins.
async fn load(tx: &mut Tx, id: Uuid, lock: bool) -> Result<Job> {
    let j: Job = sqlx::query_as(&format!("select {JOB} from bulk_jobs where id = $1 and deleted_at is null{}", if lock { " for update" } else { "" })).bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("job"))?;
    if j.created_by != tx.who.user && tx.who.admin().is_err() { return Err(not_found("job")); }
    // Files and rejected rows can hold what an agent may not see, so it is shown its own jobs only.
    if let Some(g) = tx.who.agent.clone() && later::of(tx, KIND, id).await?.map(|m| m.0) != Some(g.id) { return Err(not_found("job")); } Ok(j)
}
async fn view(tx: &mut Tx, id: Option<Uuid>) -> Result<Vec<Value>> {
    let all = tx.who.admin().is_ok();
    Ok(sqlx::query_scalar("select jsonb_build_object('id', id, 'target', target, 'board_id', board_id, 'name', name, 'format', nullif(format, ''), 'operation', operation, 'options', options - 'undone_to' - 'kept' - 'head', 'status', status, 'bytes', bytes, 'progress', case when status in ('done', 'undone') then 1 when bytes = 0 then 0 else round(least(read::numeric / bytes, 0.99), 3) end,
        'rows', seen, 'created', created, 'updated', updated, 'unchanged', unchanged, 'rejected', rejected, 'rows_per_second', case when seconds > 0 then round((seen / seconds)::numeric) end, 'message', message, 'created_by', created_by, 'created_at', created_at, 'started_at', started_at, 'finished_at', finished_at)
        from bulk_jobs where deleted_at is null and ($1::uuid is null or id = $1) and ($2 or created_by = cur_user()) and (cur_agent() is null or exists (select 1 from agent_marks m where m.kind = 'bulk_job' and m.object_id = bulk_jobs.id and m.agent_id = cur_agent())) order by created_at desc, id limit 200").bind(id).bind(all).fetch_all(&mut *tx.c).await?)
}
async fn one(ctx: &Ctx, id: Uuid) -> Result<Value> { let mut tx = ctx.tx().await?; view(&mut tx, Some(id)).await?.pop().ok_or_else(|| not_found("job")) }
async fn list_h(ctx: Ctx) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let data = view(&mut tx, None).await?; Ok(Json(json!({"total": data.len(), "data": data}))) }
async fn get_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { Ok(Json(one(&ctx, id).await?)) }
async fn create_h(ctx: Ctx, Json(mut n): Json<New>) -> Result<(StatusCode, Json<Value>)> { let data = n.data.take(); let j = create(&ctx, n).await?; if let Some(d) = data { return begin(&ctx, j.id, Body::from(d)).await; } Ok((StatusCode::CREATED, Json(one(&ctx, j.id).await?))) }

#[derive(Deserialize)] struct DataQ { #[serde(default)] offset: u64 }
async fn data_h(ctx: Ctx, Path(id): Path<Uuid>, Query(q): Query<DataQ>, body: Body) -> Result<Json<Value>> { store(&ctx, id, q.offset, body).await?; Ok(Json(one(&ctx, id).await?)) }
/// Refuses more once the organisation's files that are still here fill its space. Asked of the disk, so files on their way in count too.
async fn room(ctx: &Ctx, id: Uuid) -> Result<()> {
    let mut tx = ctx.tx().await?; if load(&mut tx, id, false).await?.status != "open" { return Err(Error::Conflict("This job was cancelled".into())); }
    let ids: Vec<Uuid> = sqlx::query_scalar("select id from bulk_jobs where status not in ('done', 'undone')").fetch_all(&mut *tx.c).await?; drop(tx);
    let mut n = 0; for i in ids { if let Ok(m) = tokio::fs::metadata(path(&ctx.app, i)).await { n += m.len(); } }
    let most = ctx.app.cfg.import_space;
    if n >= most { return Err(Error::Conflict(format!("Your organisation's files that aren't loaded yet take up {:.1} GB, and {:.1} GB is the most. Wait for one to finish, or cancel one that isn't needed and hasn't started. Stopped ones go after 7 days.", n as f64 / (1u64 << 30) as f64, most as f64 / (1u64 << 30) as f64))); }
    Ok(())
}
const ROOM_EVERY: u64 = 64 << 20;
/// Adds to the file from `offset`, which must be where it ends. After a broken line, the job's `bytes` says where to go on.
async fn store(ctx: &Ctx, id: Uuid, offset: u64, body: Body) -> Result<()> {
    { let mut tx = ctx.tx().await?; if load(&mut tx, id, false).await?.status != "open" { return Err(Error::Conflict("This job has its file already. Make a new job for another one.".into())); }
        // Whoever is asked says yes to this file, not to what might be added to it since.
        if ctx.who.agent.is_some() && sqlx::query_scalar::<_, bool>("select exists (select 1 from agent_requests where status in ('pending', 'approved', 'running') and path like '%/bulk/jobs/' || $1::text || '/run%')").bind(id.to_string()).fetch_one(&mut *tx.c).await? { return Err(Error::Conflict("Somebody has been asked about this file. Wait for the answer, or take the request back to change it.".into())); } }
    let to = path(&ctx.app, id); let io = |e: std::io::Error| if e.kind() == std::io::ErrorKind::StorageFull { Error::Conflict("The server's disk is full".into()) } else { Error::Internal(e.into()) };
    if let Some(d) = to.parent() { tokio::fs::create_dir_all(d).await.map_err(io)?; }
    let f = std::fs::OpenOptions::new().create(true).append(true).open(&to).map_err(io)?; if f.try_lock().is_err() { return Err(Error::Conflict("This file is still being received on another connection".into())); }
    let mut n = f.metadata().map_err(io)?.len(); if n != offset { return Err(Error::Conflict(format!("{n} bytes are here. Go on with offset={n}"))); }
    let mut f = tokio::fs::File::from_std(f); let mut body = body.into_data_stream(); let mut end = Ok(()); let mut ask = n; // the disk is asked before the first byte and then every 64 MB
    while let Some(c) = body.next().await { let c = match c { Ok(c) => c, Err(_) => { end = bad("The connection broke. Ask the job how much arrived and go on from there"); break; } }; if n >= ask { if let Err(e) = room(ctx, id).await { end = Err(e); break; } ask = n + ROOM_EVERY; } n += c.len() as u64; if n > LARGEST { end = bad("A file can have at most 5 GB. Split it, or send it as a zip."); break; }
    if let Err(e) = f.write_all(&c).await { end = Err(io(e)); break; } }
    f.flush().await.map_err(io)?; let n = f.metadata().await.map_err(io)?.len();
    let mut tx = ctx.tx().await?; sqlx::query("update bulk_jobs set bytes = $2 where id = $1 and status = 'open'").bind(id).bind(n as i64).execute(&mut *tx.c).await?; tx.commit().await?; end
}

/// `mapping` here settles what a refused heading asked, without sending the file again.
#[derive(Deserialize, Default)] struct Run { mapping: Option<Map<String, Value>> }
async fn run_h(ctx: Ctx, Path(id): Path<Uuid>, body: Option<Json<Run>>) -> Result<(StatusCode, Json<Value>)> {
    if let Some(m) = body.and_then(|b| b.0.mapping) {
        let mut tx = ctx.tx().await?; let j = load(&mut tx, id, true).await?; if j.seen > 0 || matches!(j.status.as_str(), "queued" | "running") { return Err(Error::Conflict("This job has begun with the mapping it has. Make a new one to change it.".into())); }
        sqlx::query("update bulk_jobs set options = options || jsonb_build_object('mapping', coalesce(nullif(options->'mapping', 'null'), '{}') || $2) where id = $1").bind(id).bind(Value::Object(m)).execute(&mut *tx.c).await?; tx.commit().await?;
    }
    let cols = start(&ctx, id).await?; let mut v = one(&ctx, id).await?; v["columns"] = cols; Ok((StatusCode::ACCEPTED, Json(v))) }
/// Looks at the heading before anything starts, so a wrong column is reported while someone is still there to read it.
async fn start(ctx: &Ctx, id: Uuid) -> Result<Value> {
    let mut tx = ctx.tx().await?; let mut j = load(&mut tx, id, true).await?; load::may(&ctx.who, &j.target)?;
    if !matches!(j.status.as_str(), "open" | "failed" | "cancelled") { return Err(Error::Conflict(match j.status.as_str() { "done" => "This job has finished. Make a new one to send a file again.", "undone" | "undoing" => "This job was undone. Make a new one.", _ => "This job is already on its way." }.into())); }
    let file = path(&ctx.app, id); if !file.exists() { return Err(Error::Conflict(if j.status == "open" { "Send the file first, with PUT /bulk/jobs/{id}/data" } else { "The file of this job is gone. Make a new job." }.into())); }
    if j.format.is_empty() { let (f, n) = (file.clone(), j.name.clone().unwrap_or_default()); j.format = tokio::task::spawn_blocking(move || read::detect(&f, &n)).await.map_err(anyhow::Error::from)??.into(); }
    if j.target == "all" && j.format != "zip" { return field("target", "`all` is for a zip with one file per list. For a single file, name its list"); }
    let head = std::sync::Arc::new(std::sync::OnceLock::new()); let mut rx = read::open(read::Source { path: file, format: j.format.clone(), sheet: j.text("sheet"), nested: j.board_id.is_none(), skip: 0, read: Default::default(), head: head.clone() });
    let Some(first) = rx.recv().await.transpose()?.filter(|b| !b.is_empty()) else { return bad("There are no rows in this file") }; drop(rx);
    let (target, _) = target_of(&j, &first[0].part)?; let cols = load::headings(&mut tx, &j, &target, &first[0]).await?;
    sqlx::query("update bulk_jobs set status = 'queued', format = $2, message = null, finished_at = null, options = options || jsonb_build_object('head', $3::text[]) where id = $1").bind(id).bind(&j.format).bind(head.get().cloned().unwrap_or_default()).execute(&mut *tx.c).await?;
    later::mark(&mut tx, KIND, id).await?; tx.commit().await?; Ok(cols.into())
}
/// Everything in one request, for files a line can carry in one go: the options in the address, the file as the body.
async fn import_h(ctx: Ctx, RawQuery(q): RawQuery, h: HeaderMap, body: Body) -> Result<(StatusCode, Json<Value>)> {
    let mut m: Map<String, Value> = url::form_urlencoded::parse(q.unwrap_or_default().as_bytes()).map(|(k, v)| (k.into_owned(), Value::String(v.into_owned()))).collect();
    if let Some(Value::String(s)) = m.get("mapping") { let v: Value = serde_json::from_str(s).map_err(|_| Error::Field { field: "mapping".into(), message: "`mapping` is JSON, such as {\"Client\": \"company_id\"}".into() })?; m.insert("mapping".into(), v); }
    if !m.contains_key("format") && let Some(f) = match h.get(header::CONTENT_TYPE).and_then(|h| h.to_str().ok()).unwrap_or_default().split(';').next().unwrap_or_default().trim() { "text/csv" => Some("csv"), "application/x-ndjson" | "application/ndjson" | "application/jsonl" => Some("ndjson"), "application/zip" => Some("zip"), _ => None } { m.insert("format".into(), f.into()); }
    let n: New = serde_json::from_value(m.into()).map_err(|e| Error::Bad(format!("The address isn't right: {e}")))?;
    let j = create(&ctx, n).await?;
    begin(&ctx, j.id, body).await
}
async fn begin(ctx: &Ctx, id: Uuid, body: Body) -> Result<(StatusCode, Json<Value>)> {
    let done = async { store(ctx, id, 0, body).await?; start(ctx, id).await }.await;
    let cols = match done { Ok(c) => c, Err(e) => { drop_job(ctx, id).await?; return Err(e); } };
    let mut v = one(ctx, id).await?; v["columns"] = cols; Ok((StatusCode::ACCEPTED, Json(v)))
}
async fn drop_job(ctx: &Ctx, id: Uuid) -> Result<()> { let _ = tokio::fs::remove_file(path(&ctx.app, id)).await; let mut tx = ctx.tx().await?; sqlx::query("delete from bulk_jobs where id = $1").bind(id).execute(&mut *tx.c).await?; tx.commit().await }

/// A job that had begun or was in line can go on later, so its file stays. One that never started takes its file with it.
async fn cancel_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let j = load(&mut tx, id, true).await?;
    if !matches!(j.status.as_str(), "open" | "queued" | "running") { return Err(Error::Conflict("This job isn't running".into())); }
    let never = j.status == "open";
    sqlx::query("update bulk_jobs set status = 'cancelled', finished_at = now(), bytes = case when $2 then 0 else bytes end where id = $1").bind(id).bind(never).execute(&mut *tx.c).await?; tx.commit().await?;
    if never { let _ = tokio::fs::remove_file(path(&ctx.app, id)).await; } Ok(Json(one(&ctx, id).await?))
}
async fn undo_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<(StatusCode, Json<Value>)> {
    let mut tx = ctx.tx().await?; let j = load(&mut tx, id, true).await?; load::may(&ctx.who, &j.target)?;
    if !matches!(j.status.as_str(), "done" | "failed" | "cancelled") { return Err(Error::Conflict(if j.status.starts_with("undo") { "This job was undone already" } else { "Wait for the job to end, or cancel it" }.into())); }
    sqlx::query("update bulk_jobs set status = 'undoing', message = null where id = $1").bind(id).execute(&mut *tx.c).await?; later::mark(&mut tx, KIND, id).await?; tx.commit().await?; Ok((StatusCode::ACCEPTED, Json(one(&ctx, id).await?)))
}
#[derive(Deserialize)] struct RejQ { #[serde(default)] after: i64, limit: Option<i64> }
/// As JSON: each row, its number, and what was wrong. As a table: the rows as they came with the reason beside them, to correct and send again.
async fn rejected_h(ctx: Ctx, Path(id): Path<Uuid>, Query(q): Query<RejQ>) -> Result<Response> {
    type Row = (i64, Option<String>, String, Value); const ROWS: &str = "select row_no, field, message, data from bulk_rejects where job_id = $1 and row_no > $2 order by row_no limit $3";
    let f = wire::hints().format; let mut tx = ctx.tx().await?; let job = load(&mut tx, id, false).await?;
    if f == wire::format::Format::Json {
        let limit = q.limit.unwrap_or(1000).clamp(1, 10_000); let rows: Vec<Row> = sqlx::query_as(ROWS).bind(id).bind(q.after).bind(limit).fetch_all(&mut *tx.c).await?;
        let total: i64 = sqlx::query_scalar("select count(*) from bulk_rejects where job_id = $1").bind(id).fetch_one(&mut *tx.c).await?; let next = (rows.len() as i64 == limit).then(|| rows.last().map(|r| r.0)).flatten();
        let data: Vec<Value> = rows.into_iter().map(|(n, f, m, d)| json!({"row": n, "field": f, "message": m, "data": d})).collect(); return Ok(Json(json!({"data": data, "total": total, "next_after": next})).into_response());
    }
    let mut head = job.list("head"); let more: Vec<String> = sqlx::query_scalar("select distinct k from bulk_rejects, jsonb_object_keys(case when jsonb_typeof(data) = 'object' then data else '{}' end) k where job_id = $1 order by k").bind(id).fetch_all(&mut *tx.c).await?;
    head.retain(|h| more.contains(h) && !load::note(h)); for k in more { if !head.contains(&k) && !load::note(&k) { head.push(k); } } head.extend(["_row", "_field", "_error"].map(String::from));
    dump::stream(tx, f, "rejected", move |tx, out| Box::pin(async move {
        out.start(&head).await?; let mut at = q.after;
        loop {
            let rows: Vec<Row> = sqlx::query_as(ROWS).bind(id).bind(at).bind(dump::PAGE as i64).fetch_all(&mut *tx.c).await?; let Some(l) = rows.last() else { return Ok(()) }; at = l.0;
            out.rows(rows.into_iter().map(|(n, f, m, d)| head.iter().map(|h| match h.as_str() { "_row" => json!(n), "_field" => json!(f), "_error" => json!(m), h => d[h].clone() }).collect()).collect()).await?;
        }
    })).await
}

// ───────────── the worker ─────────────

/// Takes one job that is waiting, or was left behind by a server that stopped, and sees it through. `false` when there is none.
pub async fn work(app: &App) -> Result<bool> {
    let mut c = Tx::all_orgs(&app.pool).await?;
    let open: Vec<(Uuid, Uuid)> = sqlx::query_as("select id, org_id from bulk_jobs where status in ('queued', 'running', 'undoing') order by created_at limit 100").fetch_all(&mut *c).await?; c.commit().await?;
    if open.is_empty() { return Ok(false); }
    // Whoever works on a job holds its lock on a connection of its own. When a server stops, however suddenly, the lock is gone and the next one goes on at once.
    let mut hold = app.pool.acquire().await?.detach(); let mut mine = None;
    for (id, org) in open { if sqlx::query_scalar::<_, bool>("select pg_try_advisory_lock(hashtextextended('bulk:' || $1::text, 0))").bind(id).fetch_one(&mut hold).await? { mine = Some((id, org)); break; } }
    let Some((id, org)) = mine else { return Ok(false) };
    let mut tx = Tx::begin(&app.pool, Who::system(org, "import")).await?;
    let status: Option<String> = sqlx::query_scalar("update bulk_jobs set status = case when status = 'undoing' then status else 'running' end, started_at = coalesce(started_at, now()) where id = $1 and status in ('queued', 'running', 'undoing') returning status").bind(id).fetch_optional(&mut *tx.c).await?;
    tx.commit().await?; let Some(status) = status else { return Ok(true) };
    let mut tx = Tx::begin(&app.pool, Who::system(org, "import")).await?;
    let job: Job = sqlx::query_as(&format!("select {JOB} from bulk_jobs where id = $1")).bind(id).fetch_one(&mut *tx.c).await?;
    let who = later::behind(&mut tx, job.created_by, KIND, id).await; drop(tx);
    let res = match who {
        Err(e) => Err(e), Ok(None) => bad("Whoever started this is no longer here"),
        Ok(Some(w)) => { let who = Who { source: "import", ..w }; let (a, j, undo) = (app.clone(), job.clone(), status == "undoing"); tokio::spawn(async move { if undo { while !load::undo(&a, &who, &j).await? {} Ok(()) } else { load::run(&a, who, &j).await } }).await.unwrap_or_else(|e| Err(Error::Internal(anyhow::anyhow!("bulk job: {e}")))) }
    };
    if let Err(e) = res {
        let (st, _, m, _) = e.parts(); if st.is_server_error() { tracing::error!(error = ?e, %id, "bulk job failed"); }
        let m = if st.is_server_error() { "Something went wrong here. Run it again: it goes on where it stopped.".into() } else { m };
        let mut tx = Tx::begin(&app.pool, Who::system(org, "import")).await?; sqlx::query("update bulk_jobs set status = 'failed', message = $2, finished_at = now() where id = $1 and status in ('running', 'undoing')").bind(id).bind(m).execute(&mut *tx.c).await?; tx.commit().await?;
    }
    let mut tx = Tx::begin(&app.pool, Who::system(org, "import")).await?; let s: String = sqlx::query_scalar("select status from bulk_jobs where id = $1").bind(id).fetch_one(&mut *tx.c).await?;
    if matches!(s.as_str(), "done" | "undone") { let _ = tokio::fs::remove_file(path(app, id)).await; }
    drop(hold); Ok(true)
}
/// Files and rejected rows aren't kept for ever: a week for files nobody ran, a month for rows to correct.
async fn tidy(app: &App) -> Result<()> {
    let mut c = Tx::all_orgs(&app.pool).await?;
    sqlx::query("delete from bulk_rejects r using bulk_jobs j where j.id = r.job_id and j.finished_at < now() - interval '30 days'").execute(&mut *c).await?;
    let old: Vec<Uuid> = sqlx::query_scalar("update bulk_jobs set status = case when status = 'open' then 'cancelled' else status end, finished_at = coalesce(finished_at, now()) where status in ('open', 'failed', 'cancelled') and updated_at < now() - interval '7 days' returning id").fetch_all(&mut *c).await?;
    c.commit().await?; for id in old { let _ = tokio::fs::remove_file(path(app, id)).await; } Ok(())
}
pub fn spawn(app: &App) {
    // Two at a time: a small file needn't wait for a big one, and people's own requests keep most of the machine.
    for n in 0..2 { let app = app.clone(); tokio::spawn(async move { let mut hours = tokio::time::Instant::now(); loop {
        match work(&app).await { Ok(true) => continue, Ok(false) => {} Err(e) => tracing::error!(error = ?e, "bulk worker") }
        if n == 0 && hours.elapsed() > Duration::from_secs(3600) { hours = tokio::time::Instant::now(); if let Err(e) = tidy(&app).await { tracing::error!(error = ?e, "bulk tidy"); } }
        tokio::time::sleep(Duration::from_secs(1)).await;
    } }); }
}
