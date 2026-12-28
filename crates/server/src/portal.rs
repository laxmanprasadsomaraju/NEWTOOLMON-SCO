//! The client portal. Two rules keep it safe: someone's own `portal_people` row decides which company they belong to, and what leaves
//! here is picked field by field, so a column added later stays private until somebody lists it.
use crate::{boards::{files, model::{Board, ROW, Row}}, business, crud, ctx::{App, Ctx, Tx, Who}, error::{Error, Result, field, not_found}, events::{self, Ev}, platform::{self, notify}};
use axum::{Json, Router, extract::{Multipart, Path, Query, Request}, http::StatusCode, response::Response, routing::{delete, get, post, put}};
use keystead_core::{caps::{Access, Module}, columns::ColumnType as T, value::parse_date};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new()
        // For clients.
        .route("/portal", get(home)).route("/portal/projects/{id}", get(project)).route("/portal/projects/{id}/messages", post(client_message))
        .route("/portal/documents/{id}", get(document)).route("/portal/documents/{id}/decision", post(decide)).route("/portal/files", post(upload).layer(axum::extract::DefaultBodyLimit::max(files::MAX_BYTES + 1024 * 1024))).route("/portal/files/{id}", get(file)).route("/portal/statement", get(statement)).route("/portal/statement/file", get(statement_file))
        // For the team.
        .route("/projects/{id}/portal", get(settings).put(share)).route("/projects/{id}/portal/preview", get(preview)).route("/projects/{id}/portal/messages", post(team_message))
        .route("/companies/{id}/portal/people", get(people).post(invite)).route("/companies/{id}/portal/people/{user_id}", put(change).delete(remove)).route("/items/{id}/portal", get(item_shown).put(hide_item))
        .route("/portal/agreements/{id}/link", post(agreement_link))
        .route("/companies/{id}/portal/invites/{invite_id}", delete(withdraw))
}

const SENT: &str = "d.deleted_at is null and d.kind in ('quote','order','contract','invoice','prepayment_invoice','credit_note') and d.status not in ('draft','pending_approval','approved','void')";

#[derive(Debug, Clone, sqlx::FromRow)] struct Seat { company_id: Uuid, finance: bool, decide: bool, project_ids: Option<Vec<Uuid>> }
impl Seat { fn covers(&self, project: Uuid) -> bool { self.project_ids.as_ref().is_none_or(|p| p.contains(&project)) } }

/// The caller's seats, and a transaction with the organisation's own rights. Nothing but the seats says what may be read with it.
async fn enter(ctx: &Ctx) -> Result<(Tx, Vec<Seat>)> { let (tx, seats) = seated(ctx).await?; if seats.is_empty() { return Err(Error::Forbidden("You don't have a client portal here".into())); } Ok((tx, seats)) }
async fn seated(ctx: &Ctx) -> Result<(Tx, Vec<Seat>)> {
    let mut tx = ctx.tx().await?;
    let seats: Vec<Seat> = sqlx::query_as("select p.company_id, p.finance, p.decide, p.project_ids from portal_people p where p.user_id = cur_user()").fetch_all(&mut *tx.c).await?;
    let sys = Who { user: Some(ctx.user), ..Who::system(ctx.who.org, "portal") }; platform::become_who(&mut tx, sys).await?;
    let seats = { let live: Vec<Uuid> = sqlx::query_scalar("select id from companies where deleted_at is null and id = any($1)").bind(seats.iter().map(|s| s.company_id).collect::<Vec<_>>()).fetch_all(&mut *tx.c).await?; seats.into_iter().filter(|s| live.contains(&s.company_id)).collect() };
    Ok((tx, seats))
}

const PROJECT: &str = "select p.id, p.company_id, p.portal, p.board_id, p.name, jsonb_build_object('id', p.id, 'name', p.name, 'number', p.number, 'status', p.status, 'status_label', (select jsonb_build_object('name', s.name, 'color', s.color) from project_statuses s where s.id = p.status_id), 'start_date', p.start_date, 'due_date', p.due_date, 'color', p.color, 'company', c.name,
    'manager', (select jsonb_build_object('name', u.name, 'color', u.color, 'avatar_url', u.avatar_url, 'title', u.title) from users u where u.id = p.manager_id)) as shown from projects p join companies c on c.id = p.company_id where p.deleted_at is null and p.portal is not null";
#[derive(sqlx::FromRow)] struct Shared { id: Uuid, company_id: Uuid, portal: Vec<String>, board_id: Option<Uuid>, name: String, shown: Value }
impl Shared { fn has(&self, part: &str) -> bool { self.portal.iter().any(|p| p == part) } }
async fn shared(tx: &mut Tx, seats: &[Seat], id: Uuid) -> Result<Shared> {
    let p: Option<Shared> = sqlx::query_as(&format!("{PROJECT} and p.id = $1")).bind(id).fetch_optional(&mut *tx.c).await?;
    p.filter(|p| seats.iter().any(|s| s.company_id == p.company_id && s.covers(p.id))).ok_or_else(|| not_found("Project"))
}

/// Tasks as a client sees them: name, state and date. No people, no custom columns, nothing from a column kept to some of the team.
async fn tasks(tx: &mut Tx, board: Uuid) -> Result<Vec<Value>> {
    let Ok(b) = Board::load(tx, board).await else { return Ok(vec![]) };
    let secret: Vec<String> = sqlx::query_scalar("select key from columns where board_id = $1 and deleted_at is null and (cardinality(view_restricted_to) > 0 or hidden)").bind(board).fetch_all(&mut *tx.c).await?;
    let rows: Vec<Row> = sqlx::query_as(&format!("select {ROW} from items t left join groups g on g.id = t.group_id where t.board_id = $1 and t.parent_id is null and t.deleted_at is null and t.archived_at is null and not exists (select 1 from portal_hidden_items h where h.item_id = t.id) order by g.position, t.position, t.id limit 1000")).bind(board).fetch_all(&mut *tx.c).await?;
    let groups: std::collections::HashMap<Uuid, String> = sqlx::query_as::<_, (Uuid, String)>("select id, name from groups where board_id = $1 and deleted_at is null").bind(board).fetch_all(&mut *tx.c).await?.into_iter().collect();
    let status = b.status(false, None).filter(|c| !secret.contains(&c.key)); let dates = b.dates(false).filter(|(s, _)| !secret.contains(&s.key));
    Ok(rows.iter().map(|r| {
        let label = status.map(|c| r.cell(&c.key).clone()).unwrap_or_default();
        let option = status.and_then(|c| c.settings["options"].as_array()).and_then(|o| o.iter().find(|o| o["id"] == label || o["label"] == label)).map(|o| json!({"label": o["label"], "color": o["color"]}));
        let due = dates.as_ref().and_then(|(s, e)| { let c = e.filter(|e| !secret.contains(&e.key)).unwrap_or(s); let v = r.cell(&c.key); (if c.ty == T::Timeline { &v["end"] } else { &v["date"] }).as_str().and_then(parse_date) });
        json!({"id": r.id, "name": r.name, "group": r.group_id.and_then(|g| groups.get(&g)), "status": option, "due": due, "done": status.is_some() && b.is_done(r)})
    }).collect())
}

async fn messages(tx: &mut Tx, project: Uuid) -> Result<Vec<Value>> {
    Ok(sqlx::query_scalar("select x from (select jsonb_build_object('id', m.id, 'body', m.body, 'from_client', m.from_client, 'created_at', m.created_at, 'author', jsonb_build_object('name', u.name, 'color', u.color, 'avatar_url', u.avatar_url),
        'files', coalesce((select jsonb_agg(jsonb_build_object('id', f.id, 'name', f.name, 'mime', f.mime, 'size', f.size, 'url', '/api/v1/portal/files/' || f.id) order by f.created_at) from files f where f.id = any(m.file_ids) and f.deleted_at is null), '[]')) x, m.created_at
        from portal_messages m left join users u on u.id = m.created_by where m.project_id = $1 and m.deleted_at is null order by m.created_at desc limit 300) t order by created_at").bind(project).fetch_all(&mut *tx.c).await?)
}

/// Everything about one project that its settings let a client see. The team's preview is this same function.
async fn view(tx: &mut Tx, p: &Shared, finance: bool) -> Result<Value> {
    let tasks = match p.board_id { Some(b) if p.has("tasks") => tasks(tx, b).await?, _ => vec![] };
    let phases: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', id, 'name', name, 'start_date', start_date, 'due_date', due_date) from project_phases where project_id = $1 and deleted_at is null order by position, start_date").bind(p.id).fetch_all(&mut *tx.c).await?;
    // Hours, never who, what they cost or what was left unbilled.
    let hours: Value = if p.has("time") || p.has("budget") { sqlx::query_scalar("select jsonb_build_object('used', round(coalesce((select sum(minutes) from time_entries where project_id = p.id and deleted_at is null and billable and status <> 'planned'), 0) / 60.0, 2), 'budget', case when $2 then p.budget_hours end) from projects p where p.id = $1").bind(p.id).bind(p.has("budget")).fetch_one(&mut *tx.c).await? } else { Value::Null };
    let time: Vec<Value> = if p.has("time") { sqlx::query_scalar("select jsonb_build_object('month', to_char(m, 'YYYY-MM'), 'hours', round(s / 60.0, 2)) from (select date_trunc('month', date) m, sum(minutes) s from time_entries where project_id = $1 and deleted_at is null and billable and status <> 'planned' group by 1) x order by m").bind(p.id).fetch_all(&mut *tx.c).await? } else { vec![] };
    let documents = if finance { documents(tx, "d.project_id = $1", p.id).await? } else { vec![] };
    let messages = if p.has("messages") { messages(tx, p.id).await? } else { vec![] };
    Ok(json!({"project": p.shown, "shares": p.portal, "tasks": tasks, "phases": phases, "hours": hours, "time": time, "documents": documents, "messages": messages}))
}
async fn documents(tx: &mut Tx, on: &str, id: Uuid) -> Result<Vec<Value>> {
    Ok(sqlx::query_scalar(&format!("select jsonb_build_object('id', d.id, 'kind', d.kind, 'number', d.number, 'title', d.title, 'status', case when d.status = 'viewed' then 'sent' else d.status end, 'issue_date', d.issue_date, 'due_date', d.due_date, 'currency', d.currency, 'total', d.total, 'balance', d.balance, 'project_id', d.project_id,
        'waiting', d.kind in ('quote','order','contract') and d.status in ('sent','viewed')) from documents d where {SENT} and {on} order by d.issue_date desc, d.created_at desc limit 500")).bind(id).fetch_all(&mut *tx.c).await?)
}

// ───────────── for clients ─────────────

async fn home(ctx: Ctx) -> Result<Json<Value>> {
    // Boards they were invited to, read with their own rights before anything else.
    let boards: Vec<Value> = { let mut tx = ctx.tx().await?; sqlx::query_scalar("select jsonb_build_object('id', b.id, 'name', b.name, 'icon', b.icon, 'color', b.color, 'items', (select count(*) from items i where i.board_id = b.id and i.parent_id is null and i.deleted_at is null and i.archived_at is null)) from boards b join board_members m on m.board_id = b.id and m.user_id = cur_user() where b.deleted_at is null order by b.name").fetch_all(&mut *tx.c).await? };
    let (mut tx, seats) = seated(&ctx).await?; let (mut projects, mut docs, mut companies) = (vec![], vec![], vec![]);
    // What they were asked to sign, or signed, under the address their invitation went to.
    let agreements: Vec<Value> = sqlx::query_scalar("select distinct on (a.id) jsonb_build_object('id', a.id, 'title', a.title, 'number', a.number, 'status', a.status, 'sent_at', r.sent_at, 'expires_at', a.expires_at, 'completed_at', a.completed_at, 'waiting', r.role in ('signer','approver') and r.status in ('sent','viewed') and a.status <> 'completed')
        from agreements a join agreement_recipients r on r.agreement_id = a.id and r.deleted_at is null join users u on u.id = $1 where a.deleted_at is null and r.sent_at is not null and (r.user_id = u.id or r.user_id is null and lower(r.email) = lower(u.email))
        and (a.status = 'completed' or a.status in ('sent','viewed','partially_signed') and (a.expires_at is null or a.expires_at > now())) order by a.id, r.status in ('sent','viewed') desc").bind(ctx.user).fetch_all(&mut *tx.c).await?;
    if seats.is_empty() && boards.is_empty() && agreements.is_empty() { return Err(Error::Forbidden("Nothing is shared with you here at the moment".into())); }
    for s in &seats {
        let all: Vec<Shared> = sqlx::query_as(&format!("{PROJECT} and p.company_id = $1 order by p.status = 'completed', p.due_date nulls last, p.name")).bind(s.company_id).fetch_all(&mut *tx.c).await?;
        for p in all.into_iter().filter(|p| s.covers(p.id)) {
            let t = match p.board_id { Some(b) if p.has("tasks") => tasks(&mut tx, b).await?, _ => vec![] }; let mut v = p.shown.clone();
            v["tasks_total"] = t.len().into(); v["tasks_done"] = t.iter().filter(|t| t["done"] == true).count().into(); v["next"] = t.iter().filter(|t| t["done"] != true && !t["due"].is_null()).min_by_key(|t| t["due"].as_str().unwrap_or("").to_string()).cloned().unwrap_or_default();
            v["last_message"] = if p.has("messages") { sqlx::query_scalar::<_, Value>("select jsonb_build_object('body', left(m.body, 200), 'created_at', m.created_at, 'from_client', m.from_client, 'author', u.name) from portal_messages m left join users u on u.id = m.created_by where m.project_id = $1 and m.deleted_at is null order by m.created_at desc limit 1").bind(p.id).fetch_optional(&mut *tx.c).await?.unwrap_or_default() } else { Value::Null };
            projects.push(v);
        }
        if s.finance { docs.extend(documents(&mut tx, "d.company_id = $1", s.company_id).await?.into_iter().filter(|d| s.project_ids.is_none() || d["project_id"].as_str().and_then(|p| p.parse().ok()).is_some_and(|p| s.covers(p))).map(|mut d| { d["can_decide"] = s.decide.into(); d })); }
        companies.push(sqlx::query_scalar::<_, Value>("select jsonb_build_object('id', id, 'name', name, 'finance', $2::bool) from companies where id = $1").bind(s.company_id).bind(s.finance).fetch_one(&mut *tx.c).await?);
    }
    sqlx::query("update portal_people set last_seen_at = now() where user_id = $1 and org_id = cur_org()").bind(ctx.user).execute(&mut *tx.c).await?;
    let org: Value = sqlx::query_scalar("select jsonb_build_object('name', name, 'logo', settings->'branding'->'logo', 'color', settings->'branding'->'color') from orgs where id = cur_org()").fetch_one(&mut *tx.c).await?;
    tx.commit().await?;
    Ok(Json(json!({"org": org, "companies": companies, "projects": projects, "documents": docs, "boards": boards, "agreements": agreements})))
}
/// Their own link to sign or read an agreement. Codes the sender asked for still apply.
async fn agreement_link(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let (mut tx, _) = seated(&ctx).await?; let email: String = sqlx::query_scalar("select email from users where id = $1").bind(ctx.user).fetch_one(&mut *tx.c).await?;
    let url = crate::agreements::send::own_link(&mut tx, id, ctx.user, Some(&email)).await?; tx.commit().await?; Ok(Json(json!({"url": url})))
}
async fn project(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let (mut tx, seats) = enter(&ctx).await?; let p = shared(&mut tx, &seats, id).await?;
    let finance = seats.iter().any(|s| s.company_id == p.company_id && s.finance); Ok(Json(view(&mut tx, &p, finance).await?))
}

async fn my_document(tx: &mut Tx, seats: &[Seat], id: Uuid) -> Result<Seat> {
    let row: Option<(Option<Uuid>, Option<Uuid>)> = sqlx::query_as(&format!("select d.company_id, d.project_id from documents d where d.id = $1 and {SENT}")).bind(id).fetch_optional(&mut *tx.c).await?;
    let (company, project) = row.ok_or_else(|| not_found("Document"))?;
    seats.iter().find(|s| s.finance && Some(s.company_id) == company && (s.project_ids.is_none() || project.is_some_and(|p| s.covers(p)))).cloned().ok_or_else(|| not_found("Document"))
}
async fn document(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let (mut tx, seats) = enter(&ctx).await?; let s = my_document(&mut tx, &seats, id).await?;
    business::documents::mark_viewed(&mut tx, id).await?; let v = platform::share::document(&mut tx, id).await?; tx.commit().await?;
    Ok(Json(json!({"access": if s.decide { "approve" } else { "view" }, "object": v})))
}
/// Their account with us: only for those who see invoices, and only for the projects they are kept to.
async fn account(ctx: &Ctx, company: Uuid, p: &business::client_statement::Period) -> Result<(Tx, Value)> {
    let (mut tx, seats) = enter(ctx).await?; let s = seats.iter().find(|s| s.finance && s.company_id == company).ok_or_else(|| not_found("Company"))?;
    let mut v = business::client_statement::statement(&mut tx, company, p, s.project_ids.as_deref()).await?;
    // What we noted on a payment stays with us.
    for a in v["accounts"].as_array_mut().into_iter().flatten() { for r in a["rows"].as_array_mut().into_iter().flatten() { if r["kind"] == "payment" { r["reference"] = Value::Null; } } } Ok((tx, v))
}
#[derive(Deserialize)] struct Account { company_id: Uuid, #[serde(default)] from: Option<chrono::NaiveDate>, #[serde(default)] to: Option<chrono::NaiveDate>, #[serde(default, rename = "as")] kind: Option<String> }
impl Account { fn period(&self) -> business::client_statement::Period { business::client_statement::Period { from: self.from, to: self.to, kind: self.kind.clone() } } }
async fn statement(ctx: Ctx, Query(q): Query<Account>) -> Result<Json<Value>> { Ok(Json(account(&ctx, q.company_id, &q.period()).await?.1)) }
async fn statement_file(ctx: Ctx, Query(q): Query<Account>) -> Result<Response> {
    let (mut tx, v) = account(&ctx, q.company_id, &q.period()).await?; let l = business::client_statement::listing(&mut tx, &v).await?; Ok(business::papers::send(business::papers::file(&mut tx, l, q.kind.as_deref().unwrap_or("pdf")).await?))
}
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Decision { decision: String, #[serde(default)] line_ids: Option<Vec<Uuid>> }
async fn decide(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Decision>) -> Result<Json<Value>> {
    let (mut tx, seats) = enter(&ctx).await?; let s = my_document(&mut tx, &seats, id).await?;
    if !s.decide { return Err(Error::Forbidden("Ask your contact there for the right to accept quotes".into())); }
    // Signed in, so the name on the decision is theirs and not something they typed.
    let name: String = sqlx::query_scalar("select name from users where id = $1").bind(ctx.user).fetch_one(&mut *tx.c).await?;
    business::documents::public_decision(&mut tx, id, &b.decision, Some(&name), b.line_ids.as_deref()).await?;
    let v = platform::share::document(&mut tx, id).await?; tx.commit().await?;
    Ok(Json(json!({"decision": b.decision, "object": v})))
}

#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Message { #[serde(default)] body: String, #[serde(default)] file_ids: Vec<Uuid> }
async fn post_message(tx: &mut Tx, user: Uuid, p: (Uuid, &str), b: Message, from_client: bool) -> Result<Value> {
    let body = b.body.trim(); let mut ids = b.file_ids; ids.sort(); ids.dedup();
    if body.is_empty() && ids.is_empty() { return field("body", "Write something, or attach a file"); }
    if body.chars().count() > 10_000 { return field("body", "Keep it under 10,000 characters"); }
    if ids.len() > 20 { return field("file_ids", "Attach up to 20 files at a time"); }
    // Only loose uploads of one's own: attaching by id must not publish somebody else's file.
    let own: i64 = sqlx::query_scalar("select count(*) from files where id = any($1) and created_by = $2 and object_type is null and deleted_at is null").bind(&ids).bind(user).fetch_one(&mut *tx.c).await?;
    if own != ids.len() as i64 { return field("file_ids", "Upload the file again to send it"); }
    let id: Uuid = sqlx::query_scalar("insert into portal_messages (project_id, body, file_ids, from_client, created_by) values ($1, $2, $3, $4, $5) returning id").bind(p.0).bind(body).bind(&ids).bind(from_client).bind(user).fetch_one(&mut *tx.c).await?;
    // From here on the files belong to the project, where the team finds them among its other files.
    sqlx::query("update files set object_type = 'project', object_id = $2 where id = any($1)").bind(&ids).bind(p.0).execute(&mut *tx.c).await?;
    events::emit(tx, Ev { verb: "client_message", object_type: "project", object_id: p.0, board_id: None, title: Some(p.1), data: json!({"message_id": id, "from_client": from_client, "files": ids.len()}) }).await?;
    Ok(json!({"id": id}))
}
async fn client_message(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Message>) -> Result<(StatusCode, Json<Value>)> {
    ctx.app.limits.take("portal-message", &ctx.user.to_string(), 60, 3600)?;
    let (mut tx, seats) = enter(&ctx).await?; let p = shared(&mut tx, &seats, id).await?;
    if !p.has("messages") { return Err(Error::Forbidden("Messages are off for this project".into())); }
    let text = b.body.trim().chars().take(200).collect::<String>(); let v = post_message(&mut tx, ctx.user, (p.id, &p.name), b, true).await?;
    let team: Vec<Uuid> = sqlx::query_scalar("select manager_id from projects where id = $1 and manager_id is not null union select invited_by from portal_people where user_id = $2 and invited_by is not null").bind(p.id).bind(ctx.user).fetch_all(&mut *tx.c).await?;
    let who: String = sqlx::query_scalar("select name from users where id = $1").bind(ctx.user).fetch_one(&mut *tx.c).await?;
    notify::notify_at(&mut tx, &team, notify::Notice { kind: "client_message", title: &format!("{who} wrote about {}", p.name), body: Some(&text), object_type: "project", object_id: p.id }, Some(&format!("/projects/{}?tab=client", p.id))).await?;
    tx.commit().await?; Ok((StatusCode::CREATED, Json(v)))
}
/// A loose upload; the message that carries it says which project it is for.
async fn upload(ctx: Ctx, mut form: Multipart) -> Result<(StatusCode, Json<Value>)> {
    ctx.app.limits.take("portal-upload", &ctx.user.to_string(), 100, 3600)?; { enter(&ctx).await?; }
    while let Some(f) = form.next_field().await.map_err(|e| Error::Bad(e.body_text()))? {
        if f.name() != Some("file") { continue; }
        let s = files::stage(&ctx.app, f, files::MAX_BYTES).await?; let mut tx = ctx.tx().await?;
        let id = files::keep(&mut tx, &ctx.app, s, files::On { object_type: None, object_id: None, column_key: None, replaces: None }).await?;
        let v: Value = sqlx::query_scalar("select jsonb_build_object('id', id, 'name', name, 'mime', mime, 'size', size, 'url', '/api/v1/portal/files/' || id) from files where id = $1").bind(id).fetch_one(&mut *tx.c).await?;
        tx.commit().await?; return Ok((StatusCode::CREATED, Json(v)));
    }
    field("file", "Attach a file")
}
#[derive(Deserialize)] struct Download { download: Option<String> }
async fn file(ctx: Ctx, Path(id): Path<Uuid>, Query(q): Query<Download>, req: Request) -> Result<Response> {
    let (mut tx, seats) = enter(&ctx).await?;
    let on: Vec<Uuid> = sqlx::query_scalar("select project_id from portal_messages where $1 = any(file_ids) and deleted_at is null").bind(id).fetch_all(&mut *tx.c).await?;
    let mut ok = sqlx::query_scalar("select exists(select 1 from files where id = $1 and created_by = $2 and object_type is null and deleted_at is null)").bind(id).bind(ctx.user).fetch_one(&mut *tx.c).await?;
    for p in on { ok = ok || shared(&mut tx, &seats, p).await.is_ok_and(|p| p.has("messages")); }
    if !ok { return Err(not_found("File")); }
    files::serve_as(&mut tx, &ctx.app, id, q.download.is_some_and(|d| d == "1" || d == "true"), req).await
}

// ───────────── for the team ─────────────

/// A project the caller may open, and change if `write`.
async fn ours(ctx: &Ctx, tx: &mut Tx, id: Uuid, write: bool) -> Result<Value> { ctx.who.need(Module::Projects, if write { Access::Write } else { Access::Read })?; crud::fetch(tx, crud::resource("projects")?, id).await }
async fn settings(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let p = ours(&ctx, &mut tx, id, false).await?;
    let shares: Option<Vec<String>> = sqlx::query_scalar("select portal from projects where id = $1").bind(id).fetch_one(&mut *tx.c).await?;
    let hidden: Vec<Uuid> = match p["board_id"].as_str().and_then(|b| b.parse::<Uuid>().ok()) { Some(b) if platform::visible(&mut tx, "board", b).await? => sqlx::query_scalar("select h.item_id from portal_hidden_items h join items i on i.id = h.item_id where i.board_id = $1").bind(b).fetch_all(&mut *tx.c).await?, _ => vec![] };
    let people = match p["company_id"].as_str().and_then(|c| c.parse().ok()) { Some(c) => seats_of(&mut tx, c).await?.into_iter().filter(|s| s["project_ids"].is_null() || s["project_ids"].as_array().is_some_and(|a| a.iter().any(|x| x == &json!(id)))).collect(), None => vec![] };
    let messages = messages(&mut tx, id).await?;
    Ok(Json(json!({"shares": shares, "company_id": p["company_id"], "people": people, "hidden_item_ids": hidden, "messages": messages})))
}
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Share { shares: Option<Vec<String>> }
async fn share(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Share>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let p = ours(&ctx, &mut tx, id, true).await?;
    if b.shares.is_some() && p["company_id"].is_null() { return field("shares", "Choose the project's client first"); }
    if let Some(x) = b.shares.iter().flatten().find(|x| !["tasks", "budget", "time", "messages"].contains(&x.as_str())) { return field("shares", format!("`{x}` can't be shared")); }
    if b.shares.iter().flatten().any(|x| x == "tasks") && let Some(board) = p["board_id"].as_str().and_then(|b| b.parse().ok()) { platform::need_board_editor(&mut tx, board).await?; }
    sqlx::query("update projects set portal = $2 where id = $1").bind(id).bind(&b.shares).execute(&mut *tx.c).await?;
    events::emit(&mut tx, Ev { verb: if b.shares.is_some() { "shared" } else { "unshared" }, object_type: "project", object_id: id, board_id: None, title: p["name"].as_str(), data: json!({"portal": b.shares}) }).await?;
    tx.commit().await?; Ok(Json(json!({"shares": b.shares})))
}
/// Exactly what a client would get, built by the same code.
async fn preview(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; ours(&ctx, &mut tx, id, true).await?; let finance = ctx.who.can(Module::Finance, Access::Read);
    let sys = Who::system(ctx.who.org, "portal"); platform::become_who(&mut tx, sys).await?;
    let p: Option<Shared> = sqlx::query_as(&format!("{PROJECT} and p.id = $1")).bind(id).fetch_optional(&mut *tx.c).await?;
    match p { Some(p) => Ok(Json(view(&mut tx, &p, finance).await?)), None => Err(Error::Conflict("This project isn't shared with its client yet".into())) }
}
async fn team_message(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Message>) -> Result<(StatusCode, Json<Value>)> {
    let mut tx = ctx.tx().await?; let p = ours(&ctx, &mut tx, id, false).await?; if ctx.who.views_only() { return Err(Error::Forbidden("You have view-only access here".into())); }
    let (shares, company): (Option<Vec<String>>, Option<Uuid>) = sqlx::query_as("select portal, company_id from projects where id = $1").bind(id).fetch_one(&mut *tx.c).await?;
    if !shares.is_some_and(|s| s.iter().any(|x| x == "messages")) { return Err(Error::Conflict("Turn on messages for this project first".into())); }
    let name = p["name"].as_str().unwrap_or("").to_string(); let text = b.body.trim().chars().take(200).collect::<String>();
    let v = post_message(&mut tx, ctx.user, (id, &name), b, false).await?;
    // Clients can't open the project itself, so they are told here and not through the usual visibility check.
    let clients: Vec<(Uuid, String)> = sqlx::query_as("select u.id, u.email from portal_people p join users u on u.id = p.user_id join memberships m on m.user_id = u.id and m.org_id = p.org_id and m.active where p.company_id = $1 and (p.project_ids is null or $2 = any(p.project_ids)) and u.id <> $3").bind(company).bind(id).bind(ctx.user).fetch_all(&mut *tx.c).await?;
    let (org, by): (String, String) = sqlx::query_as("select o.name, u.name from orgs o, users u where o.id = cur_org() and u.id = $1").bind(ctx.user).fetch_one(&mut *tx.c).await?;
    let url = format!("{}/portal/projects/{id}", ctx.app.cfg.public_url.trim_end_matches('/'));
    for (_, email) in clients { platform::mail::queue(&mut tx, platform::mail::Mail { to: &email, subject: &format!("{by} from {org} wrote about {name}"), heading: &name, body: if text.is_empty() { "You were sent a file." } else { &text }, button: Some(("Open and reply", &url)), table: None, sensitive: false, related: Some(("project", id)), purpose: platform::mail::Purpose::Transactional, ..Default::default() }).await?; }
    tx.commit().await?; Ok((StatusCode::CREATED, Json(v)))
}
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Hide { hidden: bool }
/// Whether an item is among the tasks a client sees now, so the switch is offered only where it does something.
async fn item_shown(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; platform::can_edit(&mut tx, "item", id).await?;
    Ok(Json(sqlx::query_scalar("select jsonb_build_object('shared', i.parent_id is null and exists (select 1 from projects p where p.board_id = i.board_id and p.deleted_at is null and 'tasks' = any(p.portal)), 'hidden', exists (select 1 from portal_hidden_items h where h.item_id = i.id)) from items i where i.id = $1").bind(id).fetch_one(&mut *tx.c).await?))
}
async fn hide_item(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Hide>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; platform::can_edit(&mut tx, "item", id).await?;
    if b.hidden { sqlx::query("insert into portal_hidden_items (item_id) values ($1) on conflict do nothing").bind(id).execute(&mut *tx.c).await?; } else { sqlx::query("delete from portal_hidden_items where item_id = $1").bind(id).execute(&mut *tx.c).await?; }
    tx.commit().await?; Ok(Json(json!({"id": id, "hidden": b.hidden})))
}

async fn seats_of(tx: &mut Tx, company: Uuid) -> Result<Vec<Value>> {
    Ok(sqlx::query_scalar("select jsonb_build_object('user_id', u.id, 'name', u.name, 'email', u.email, 'color', u.color, 'avatar_url', u.avatar_url, 'finance', p.finance, 'decide', p.decide, 'project_ids', p.project_ids, 'last_seen_at', p.last_seen_at, 'active', m.active) from portal_people p join users u on u.id = p.user_id join memberships m on m.user_id = u.id and m.org_id = p.org_id where p.company_id = $1 order by u.name").bind(company).fetch_all(&mut *tx.c).await?)
}
/// Letting outsiders in is for people who run things.
async fn company(ctx: &Ctx, tx: &mut Tx, id: Uuid, manage: bool) -> Result<Value> {
    ctx.who.need(Module::Crm, Access::Read)?; if manage && !ctx.who.manages() { return Err(Error::Forbidden("Only managers and admins can give clients access".into())); }
    crud::fetch(tx, crud::resource("companies")?, id).await
}
async fn people(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; company(&ctx, &mut tx, id, false).await?; let seats = seats_of(&mut tx, id).await?;
    let waiting: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', id, 'email', email, 'finance', portal->'finance', 'decide', portal->'decide', 'project_ids', portal->'project_ids', 'created_at', created_at, 'expired', expires_at < now()) from invites where org_id = cur_org() and accepted_at is null and portal->>'company_id' = $1 order by created_at desc").bind(id.to_string()).fetch_all(&mut *tx.c).await?;
    Ok(Json(json!({"data": seats, "waiting": waiting})))
}
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Invite { email: String, #[serde(default)] finance: bool, #[serde(default)] decide: bool, #[serde(default)] project_ids: Option<Vec<Uuid>> }
async fn check_projects(tx: &mut Tx, company: Uuid, ids: Option<&Vec<Uuid>>) -> Result<()> {
    let Some(ids) = ids else { return Ok(()) }; if ids.is_empty() || ids.len() > 500 { return field("project_ids", "Choose at least one project, or all of them"); }
    let n: i64 = sqlx::query_scalar("select count(distinct id) from projects where id = any($1) and company_id = $2 and deleted_at is null").bind(ids).bind(company).fetch_one(&mut *tx.c).await?;
    if n == ids.iter().collect::<std::collections::HashSet<_>>().len() as i64 { Ok(()) } else { field("project_ids", "One of those projects isn't this client's") }
}
async fn invite(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Invite>) -> Result<(StatusCode, Json<Value>)> {
    let mut tx = ctx.tx().await?; let c = company(&ctx, &mut tx, id, true).await?; check_projects(&mut tx, id, b.project_ids.as_ref()).await?;
    let email = b.email.trim().to_lowercase(); if !crate::auth::valid_email(&email) { return field("email", "Enter a valid email address"); }
    let decide = b.decide && b.finance;
    let member: Option<(Uuid, String, bool)> = sqlx::query_as("select u.id, m.role, m.active from memberships m join users u on u.id = m.user_id where m.org_id = cur_org() and lower(u.email) = $1").bind(&email).fetch_optional(&mut *tx.c).await?;
    if let Some((user, role, active)) = member {
        if role != "guest" { return field("email", "That person is on your team. Clients need an address of their own."); }
        if !active { return field("email", "That person's account is deactivated. Activate it in Members first."); }
        sqlx::query("insert into portal_people (user_id, company_id, finance, decide, project_ids) values ($1, $2, $3, $4, $5) on conflict (org_id, user_id, company_id) do update set finance = excluded.finance, decide = excluded.decide, project_ids = excluded.project_ids").bind(user).bind(id).bind(b.finance).bind(decide).bind(&b.project_ids).execute(&mut *tx.c).await?;
        platform::audit(&mut tx, "created", "portal_access", user, &email, json!({"company_id": id})).await?; tx.commit().await?;
        return Ok((StatusCode::CREATED, Json(json!({"user_id": user, "email": email}))));
    }
    let portal = json!({"company_id": id, "finance": b.finance, "decide": decide, "project_ids": b.project_ids});
    let v = platform::org::send_invite(&mut tx, &ctx, &email, "guest", &[], Some(portal), c["name"].as_str()).await?;
    tx.commit().await?; Ok((StatusCode::CREATED, Json(v)))
}
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Seating { finance: bool, decide: bool, project_ids: Option<Vec<Uuid>> }
async fn change(ctx: Ctx, Path((id, user)): Path<(Uuid, Uuid)>, Json(b): Json<Seating>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; company(&ctx, &mut tx, id, true).await?; check_projects(&mut tx, id, b.project_ids.as_ref()).await?;
    let n = sqlx::query("update portal_people set finance = $3, decide = $3 and $4, project_ids = $5 where company_id = $1 and user_id = $2 and org_id = cur_org()").bind(id).bind(user).bind(b.finance).bind(b.decide).bind(&b.project_ids).execute(&mut *tx.c).await?.rows_affected();
    if n == 0 { return Err(not_found("Person")); }
    platform::audit(&mut tx, "updated", "portal_access", user, "", json!({"company_id": id, "finance": b.finance, "decide": b.decide})).await?;
    let v = seats_of(&mut tx, id).await?; tx.commit().await?; Ok(Json(json!({"data": v})))
}
async fn remove(ctx: Ctx, Path((id, user)): Path<(Uuid, Uuid)>) -> Result<StatusCode> {
    let mut tx = ctx.tx().await?; company(&ctx, &mut tx, id, true).await?;
    let n = sqlx::query("delete from portal_people where company_id = $1 and user_id = $2 and org_id = cur_org()").bind(id).bind(user).execute(&mut *tx.c).await?.rows_affected(); if n == 0 { return Err(not_found("Person")); }
    platform::audit(&mut tx, "deleted", "portal_access", user, "", json!({"company_id": id})).await?; tx.commit().await?; Ok(StatusCode::NO_CONTENT)
}
async fn withdraw(ctx: Ctx, Path((id, invite)): Path<(Uuid, Uuid)>) -> Result<StatusCode> {
    let mut tx = ctx.tx().await?; company(&ctx, &mut tx, id, true).await?;
    let email: Option<String> = sqlx::query_scalar("delete from invites where id = $1 and org_id = cur_org() and accepted_at is null and portal->>'company_id' = $2 returning email").bind(invite).bind(id.to_string()).fetch_optional(&mut *tx.c).await?;
    let Some(email) = email else { return Err(not_found("Invitation")) };
    platform::audit(&mut tx, "deleted", "invite", invite, &email, json!({})).await?; tx.commit().await?; Ok(StatusCode::NO_CONTENT)
}
