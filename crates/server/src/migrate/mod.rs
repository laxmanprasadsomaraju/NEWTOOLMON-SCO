//! Moving in from other systems: analyse a file or a live account, let the user adjust the mapping, then import.
//!
//! Every source is parsed into the same [`Table`]s and [`Row`]s, staged in `import_rows`, and written by
//! [`run`]. A new source therefore only has to produce tables. `external_ids` makes re-runs update and rollback possible.
mod bundle; pub(crate) mod ext; pub(crate) mod files; mod run; mod services; mod suggest; pub mod twins; pub(crate) mod values;

use crate::{ctx::{App, Ctx, Tx, Who}, error::{Error, Result, bad, field, not_found}};
use axum::{Json, Router, extract::{DefaultBodyLimit, FromRequest, Multipart, Path, Query, Request}, http::{StatusCode, header}, response::IntoResponse, routing::{get, post}};
use keystead_core::{caps::{Access, Module}, infer::Format};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::time::Duration;
use uuid::Uuid;

const MAX_FILE: usize = 50 * 1024 * 1024;
pub(crate) const MAX_ROWS: usize = 200_000;
pub(crate) const MAX_COLUMNS: usize = 500;

/// One column of a source table. `target` is what we suggest doing with it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Col {
    pub key: String, pub name: String,
    /// Board column type; `""` until inferred.
    #[serde(default)] pub ty: String,
    #[serde(default)] pub target: String,
    #[serde(default)] pub settings: Value,
    /// Only on subitems. Other columns serve subitems too when rows have parents.
    #[serde(default)] pub sub: bool,
    #[serde(default)] pub format: Format,
    #[serde(default)] pub sample: Vec<String>,
}
impl Col {
    fn new(key: impl Into<String>, name: impl Into<String>, ty: &str, target: &str) -> Col { Col { key: key.into(), name: name.into(), ty: ty.into(), target: target.into(), ..Default::default() } }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Table {
    /// Stable id in the source, so importing again finds the same board.
    pub key: String, pub name: String,
    /// `board`, `skip` or a resource key.
    pub target: String,
    pub cols: Vec<Col>,
    /// Groups in display order: `{id?, name, color?}`.
    #[serde(default)] pub groups: Vec<Value>,
    /// `{id, name}` of the source workspace, recreated here.
    #[serde(default)] pub workspace: Value,
    #[serde(default)] pub item_name: Option<String>,
    /// Row ids are unique across the whole source, not just this table.
    #[serde(default)] pub global_ids: bool,
    #[serde(default)] pub rows: usize,
    /// Attachments that can be copied from the source.
    #[serde(default)] pub files: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Row { pub cells: Map<String, Value>, #[serde(default, skip_serializing_if = "Vec::is_empty")] pub comments: Vec<Comment>, #[serde(default, skip_serializing_if = "Vec::is_empty")] pub files: Vec<Attachment> }
/// A file the source holds, in the column with key `col`, on the comment with id `comment`, or on the row itself. Only its id
/// is staged: addresses expire, so they are asked for when the file is copied.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Attachment { pub id: String, pub name: String, #[serde(default)] pub col: Option<String>, #[serde(default)] pub comment: Option<String> }
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Comment { pub id: String, pub author: String, pub text: String, #[serde(default)] pub at: Option<String>, #[serde(default)] pub parent: Option<String> }

/// Collects parsed tables and writes rows to the staging table in batches.
pub struct Stage { app: App, who: Who, job: Uuid, pub tables: Vec<Table>, buf: Vec<(i32, i32, Value)>, total: usize, beat: std::time::Instant }
impl Stage {
    fn new(app: App, who: Who, job: Uuid) -> Self { Stage { app, who, job, tables: vec![], buf: vec![], total: 0, beat: std::time::Instant::now() } }
    pub fn table(&mut self, mut t: Table) -> Result<usize> {
        if t.cols.len() > MAX_COLUMNS { return bad(format!("“{}” has more than {MAX_COLUMNS} columns", t.name)); }
        if t.name.trim().is_empty() { t.name = "Untitled".into(); }
        t.name = t.name.trim().chars().take(200).collect();
        // The mapping refers to tables by name, so names must differ.
        let base = t.name.clone(); let mut n = 2;
        while self.tables.iter().any(|x| x.name == t.name) { t.name = format!("{base} ({n})"); n += 1; }
        self.tables.push(t); Ok(self.tables.len() - 1)
    }
    pub async fn row(&mut self, table: usize, r: Row) -> Result<()> {
        self.total += 1;
        if self.total > MAX_ROWS { return bad(format!("An import can have at most {MAX_ROWS} rows. Split it and import the parts one by one.")); }
        let t = &mut self.tables[table];
        for c in &mut t.cols {
            if c.sample.len() < 3 && let Some(v) = r.cells.get(&c.key) { let s: String = values::text(v).chars().take(80).collect(); if !s.is_empty() && !c.sample.contains(&s) { c.sample.push(s); } }
        }
        t.files += r.files.len();
        // Postgres can't hold NUL.
        let mut v = serde_json::to_value(&r).map_err(anyhow::Error::from)?; scrub(&mut v);
        self.buf.push((table as i32, t.rows as i32, v)); t.rows += 1;
        if self.buf.len() >= 500 || self.beat.elapsed().as_secs() > 30 { self.flush().await?; }
        Ok(())
    }
    pub async fn flush(&mut self) -> Result<()> {
        let mut tx = Tx::begin(&self.app.pool, self.who.clone()).await?;
        self.beat = std::time::Instant::now();
        let (mut t, mut n, mut d) = (vec![], vec![], vec![]);
        for (a, b, c) in self.buf.drain(..) { t.push(a); n.push(b); d.push(c); }
        sqlx::query("insert into import_rows (job_id, table_no, row_no, data) select $1, * from unnest($2::int[], $3::int[], $4::jsonb[])").bind(self.job).bind(t).bind(n).bind(d).execute(&mut *tx.c).await?;
        sqlx::query("update import_jobs set stats = jsonb_build_object('fetched', $2::int, 'total', $2::int) where id = $1").bind(self.job).bind(self.total as i32).execute(&mut *tx.c).await?;
        tx.commit().await
    }
}
pub(crate) fn scrub(v: &mut Value) {
    match v {
        Value::String(s) if s.contains('\0') => *s = s.replace('\0', ""),
        Value::Array(a) => a.iter_mut().for_each(scrub),
        Value::Object(m) => { if m.keys().any(|k| k.contains('\0')) { *m = std::mem::take(m).into_iter().map(|(k, v)| (k.replace('\0', ""), v)).collect(); } m.values_mut().for_each(scrub) }
        _ => {}
    }
}

pub fn routes() -> Router<App> {
    Router::new()
        .route("/import", get(list_h))
        .route("/import/sources", get(|_: Ctx| async { Json(json!(services::sources())) }))
        .route("/import/analyze", post(analyze_h).layer(DefaultBodyLimit::max(MAX_FILE + 1024 * 1024)))
        .route("/import/bundle", post(bundle::bundle_h).layer(DefaultBodyLimit::max(MAX_FILE)))
        .route("/import/{id}", get(get_h))
        .route("/import/{id}/suggest", post(suggest_h))
        .route("/import/{id}/preview", post(preview_h).layer(DefaultBodyLimit::max(MAX_FILE)))
        .route("/import/{id}/run", post(run_h))
        .route("/import/{id}/rollback", post(rollback_h))
}

/// What the wizard needs, without internal column details.
fn view(j: &Value) -> Value {
    let tables: Vec<Table> = serde_json::from_value(j["tables"].clone()).unwrap_or_default();
    json!({"id": j["id"], "job_id": j["id"], "source": j["source"], "name": j["name"], "kind": j["kind"], "status": j["status"], "mapping": j["mapping"], "stats": j["stats"], "errors": j["errors"], "people": j["people"], "created_at": j["created_at"], "created_by": j["created_by"], "finished_at": j["finished_at"],
        "tables": tables.iter().map(|t| json!({"name": t.name, "rows": t.rows, "files": t.files, "suggested_target": t.target, "columns": t.cols.iter().map(|c| json!({"name": c.name, "sample": c.sample, "suggested_type": c.ty, "suggested_target": c.target})).collect::<Vec<_>>()})).collect::<Vec<_>>()})
}

/// A job is visible to whoever started it and to admins. One whose server died mid-way reads as failed.
async fn load(tx: &mut Tx, id: Uuid) -> Result<Value> {
    sqlx::query("update import_jobs set status = 'failed', finished_at = now(), errors = errors || '[{\"severity\":\"error\",\"message\":\"The import was interrupted. Run it again to continue where it stopped.\"}]' where id = $1 and status in ('analyzing','running') and updated_at < now() - interval '10 minutes'").bind(id).execute(&mut *tx.c).await?;
    sqlx::query_scalar("select to_jsonb(j) from import_jobs j where id = $1 and deleted_at is null and (created_by = cur_user() or $2)").bind(id).bind(tx.who.admin().is_ok()).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Import"))
}

#[derive(Deserialize)] struct ListQ { limit: Option<i64> }
async fn list_h(ctx: Ctx, Query(q): Query<ListQ>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    let rows: Vec<Value> = sqlx::query_scalar("select to_jsonb(j) - 'tables' - 'people' - 'mapping' - 'org_id' from import_jobs j where deleted_at is null and (created_by = cur_user() or $1) order by created_at desc limit $2").bind(tx.who.admin().is_ok()).bind(q.limit.unwrap_or(50).clamp(1, 500)).fetch_all(&mut *tx.c).await?;
    Ok(Json(json!({"data": rows, "total": rows.len()})))
}
async fn get_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let j = load(&mut tx, id).await?; tx.commit().await?; Ok(Json(view(&j))) }

#[derive(Deserialize)] struct ApiBody { source: String, #[serde(default)] credentials: Map<String, Value>, #[serde(default)] options: Map<String, Value> }

async fn analyze_h(ctx: Ctx, req: Request) -> Result<impl IntoResponse> {
    ctx.who.need(Module::Work, Access::Write)?;
    let multipart = req.headers().get(header::CONTENT_TYPE).and_then(|h| h.to_str().ok()).is_some_and(|h| h.starts_with("multipart/form-data"));
    let who = Who { source: "import", ..ctx.who.clone() };
    let (source, name, input) = if multipart {
        let mut m = Multipart::from_request(req, &()).await.map_err(|e| Error::Bad(e.body_text()))?;
        let (mut file, mut source) = (None, None);
        while let Some(f) = m.next_field().await.map_err(|e| Error::Bad(e.body_text()))? {
            match f.name() {
                Some("file") => { let n = f.file_name().unwrap_or("import").to_string(); let b = f.bytes().await.map_err(|e| if e.status() == StatusCode::PAYLOAD_TOO_LARGE { Error::Field { field: "file".into(), message: "Files can be up to 50 MB".into() } } else { Error::Bad(e.body_text()) })?; file = Some((n, b)); }
                Some("source") => source = Some(f.text().await.map_err(|e| Error::Bad(e.body_text()))?),
                _ => {}
            }
        }
        let Some((n, b)) = file else { return field("file", "Choose a file") };
        if b.is_empty() { return field("file", "That file is empty"); }
        if let Some(s) = source.as_deref().filter(|s| !s.is_empty()) && !services::sources().iter().any(|x| x["key"] == s && x["kind"] == "file") { return field("source", "Unknown file source"); }
        let source = files::detect(&n, &b, source.filter(|s| !s.is_empty()));
        (source, n, Input::File(b.to_vec()))
    } else {
        let Json(b) = Json::<ApiBody>::from_request(req, &()).await.map_err(|e| Error::Bad(e.body_text()))?;
        let client = services::client(&ctx.app, &b.source, &b.credentials, &b.options)?;
        (b.source, "Live import".to_string(), Input::Api(client))
    };
    let kind = if matches!(input, Input::File(_)) { "file" } else { "api" };
    let mut tx = Tx::begin(&ctx.app.pool, who.clone()).await?;
    // Staged rows are only useful for a while; tidy up on the way in rather than with a worker.
    sqlx::query("delete from import_rows where job_id in (select id from import_jobs where created_at < now() - interval '7 days')").execute(&mut *tx.c).await?;
    let job: Uuid = sqlx::query_scalar("insert into import_jobs (source, name, kind, status) values ($1,$2,$3,'analyzing') returning id").bind(&source).bind(name.chars().take(200).collect::<String>()).bind(kind).fetch_one(&mut *tx.c).await?;
    tx.commit().await?;
    let app = ctx.app.clone();
    let task = tokio::spawn(supervise(app.clone(), who.clone(), job, async move {
        let mut st = Stage::new(app.clone(), who.clone(), job);
        match input {
            Input::File(b) => {
                let n = name.clone();
                let (source, parsed) = tokio::task::spawn_blocking(move || files::parse(&source, &n, &b)).await.map_err(anyhow::Error::from)??;
                let mut tx = Tx::begin(&app.pool, who.clone()).await?; sqlx::query("update import_jobs set source = $2 where id = $1").bind(job).bind(source).execute(&mut *tx.c).await?; tx.commit().await?;
                for (t, rows) in parsed { let i = st.table(t)?; for r in rows { st.row(i, r).await?; } }
            }
            Input::Api(c) => { c.pull(&mut st).await?; if st.tables.iter().any(|t| t.files > 0) { services::hold(job, c); } }
        }
        st.flush().await?;
        suggest::finish(&app, who, job, st.tables).await
    }));
    // Files and small accounts are ready at once; big ones carry on in the background and are polled.
    if let Ok(Ok(Err(e))) = tokio::time::timeout(Duration::from_secs(20), task).await { return Err(e); }
    let mut tx = ctx.tx().await?;
    Ok(Json(view(&load(&mut tx, job).await?)))
}
enum Input { File(Vec<u8>), Api(services::Client) }

/// Runs a job's work and records failure, including a panic, so no job is left hanging.
async fn supervise(app: App, who: Who, job: Uuid, work: impl Future<Output = Result<()>> + Send + 'static) -> Result<()> {
    let mut task = tokio::spawn(work); let mut beat = tokio::time::interval(Duration::from_secs(60)); beat.tick().await;
    let res = loop {
        tokio::select! {
            r = &mut task => break r.unwrap_or_else(|e| Err(Error::Internal(anyhow::anyhow!("import task: {e}")))),
            // Fetching a large account can go minutes without a row; `load` must not take that for a crash.
            _ = beat.tick() => { let mut tx = Tx::begin(&app.pool, who.clone()).await?; sqlx::query("update import_jobs set updated_at = now() where id = $1").bind(job).execute(&mut *tx.c).await?; tx.commit().await?; }
        }
    };
    if let Err(e) = &res {
        let (st, _, message, _) = e.parts();
        if st.is_server_error() { tracing::error!(error = ?e, %job, "import failed"); }
        let mut tx = Tx::begin(&app.pool, who).await?;
        sqlx::query("update import_jobs set status = 'failed', finished_at = now(), errors = errors || $2 where id = $1").bind(job).bind(json!([{"severity": "error", "message": message}])).execute(&mut *tx.c).await?;
        tx.commit().await?;
    }
    res
}

#[derive(Deserialize)] struct SuggestBody { table: String, target: String, #[serde(default)] board_id: Option<Uuid> }
async fn suggest_h(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<SuggestBody>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    let j = load(&mut tx, id).await?;
    let tables: Vec<Table> = serde_json::from_value(j["tables"].clone()).map_err(anyhow::Error::from)?;
    let Some(t) = tables.iter().find(|t| t.name == b.table) else { return field("table", "This import has no such table") };
    let to = suggest::columns(&mut tx, t, &b.target, b.board_id).await?;
    Ok(Json(json!({"columns": t.cols.iter().zip(to).map(|(c, to)| { let mut v = json!({"target": to}); if to == "new" { v["type"] = c.ty.clone().into(); } (c.name.clone(), v) }).collect::<Map<_, _>>()})))
}

/// Counts what a run with this mapping would create and match, and writes nothing.
async fn preview_h(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<RunBody>) -> Result<Json<Value>> {
    ctx.who.need(Module::Work, Access::Write)?;
    let mut tx = Tx::begin(&ctx.app.pool, Who { source: "import", ..ctx.who.clone() }).await?;
    let j = load(&mut tx, id).await?; let plans = run::plan(&mut tx, &j, &b.mapping).await?;
    if !sqlx::query_scalar::<_, bool>("select exists(select 1 from import_rows where job_id = $1)").bind(id).fetch_one(&mut *tx.c).await? { return Err(Error::Conflict("The file of this import has expired. Upload it again.".into())); }
    Ok(Json(twins::preview(&mut tx, id, j["source"].as_str().unwrap_or_default(), &plans).await?))
}

#[derive(Deserialize)] struct RunBody { #[serde(default)] mapping: run::Mapping }
async fn run_h(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<RunBody>) -> Result<impl IntoResponse> {
    ctx.who.need(Module::Work, Access::Write)?;
    let who = Who { source: "import", ..ctx.who.clone() };
    let mut tx = Tx::begin(&ctx.app.pool, who.clone()).await?;
    let j = load(&mut tx, id).await?;
    // Bad mappings are reported here, while the user is still looking at the form.
    let plans = run::plan(&mut tx, &j, &b.mapping).await?;
    let started: Option<Uuid> = sqlx::query_scalar("update import_jobs set status = 'running', finished_at = null, errors = '[]', mapping = $2, stats = jsonb_build_object('total', $3::int, 'processed', 0, 'created', 0, 'updated', 0, 'skipped', 0, 'failed', 0, 'warnings', 0)
        where id = $1 and status in ('draft','done','failed') and exists (select 1 from import_rows where job_id = $1) returning id")
        .bind(id).bind(json!(b.mapping)).bind(plans.iter().map(|p| p.table.rows as i32).sum::<i32>()).fetch_optional(&mut *tx.c).await?;
    if started.is_none() { return Err(Error::Conflict("This import can't be run now: it is still working, was rolled back, or its file has expired. Upload it again.".into())); }
    tx.commit().await?;
    let app = ctx.app.clone(); let source = j["source"].as_str().unwrap_or_default().to_string();
    tokio::spawn(supervise(app.clone(), who.clone(), id, run::execute(app, who, id, source, b.mapping, plans)));
    Ok((StatusCode::ACCEPTED, Json(json!({"job_id": id}))))
}

async fn rollback_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    ctx.who.need(Module::Work, Access::Write)?;
    let mut tx = Tx::begin(&ctx.app.pool, Who { source: "import", ..ctx.who.clone() }).await?;
    let j = load(&mut tx, id).await?;
    if !matches!(j["status"].as_str(), Some("done" | "failed")) { return Err(Error::Conflict("Only a finished import can be rolled back".into())); }
    let out = run::rollback(&mut tx, id).await?;
    tx.commit().await?;
    Ok(Json(out))
}
