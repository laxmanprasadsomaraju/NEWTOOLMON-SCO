//! Asking and answering. A question is answered in the background and written down as it goes, so the page can be closed, any
//! server can show it, and stopping it is a mark on the row.
use super::{evidence::{self, Seen}, provider::{self, Ask, Connection, Reply, Stop, Trouble, Turn, Usage}, settings::{self, Settings, chosen, count, member, room, system}, tools};
use crate::{agents, ctx::{App, Ctx, Tx, Who}, error::{Error, Result, field, not_found}, platform::{self, limits::Client}};
use axum::{Json, Router, extract::{FromRequestParts, Path, State}, http::{StatusCode, request::Parts}, response::{IntoResponse, sse::{Event, KeepAlive, Sse}}, routing::{get, post}};
use keystead_core::tools::Effect;
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{sync::{Arc, Mutex}, time::{Duration, Instant}};
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new().route("/assistant/ask", post(ask)).route("/assistant/turns/{id}", get(one)).route("/assistant/turns/{id}/stream", get(stream)).route("/assistant/turns/{id}/stop", post(stop)).route("/assistant/turns/{id}/sources/{n}", get(source)).route("/assistant/turns/{id}/cards/{n}/keep", post(keep))
}
/// More than this in one result would crowd out the rest. It is refused with advice, never cut: half a list looks like a whole one.
const RESULT: usize = 60_000;
/// A question may put this many requests in front of its person.
const ASKS: usize = 5;
const SHOW: &str = "jsonb_build_object('id', t.id, 'chat_id', t.chat_id, 'question', t.question, 'page', t.page, 'answer', t.answer, 'sources', t.sources, 'cards', t.cards, 'checks', t.checks, 'status', t.status, 'doing', t.doing, 'error', t.error, 'model', t.model, 'created_at', t.created_at, 'finished_at', t.finished_at)";
pub fn show_sql() -> &'static str { SHOW }

#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Page { path: Option<String>, #[serde(rename = "type")] kind: Option<String>, id: Option<Uuid> }
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Question { question: String, chat_id: Option<Uuid>, page: Option<Page>, /** Answer only when it is finished. */ #[serde(default = "yes")] wait: bool }
fn yes() -> bool { true }
async fn ask(ctx: Ctx, Json(b): Json<Question>) -> Result<(StatusCode, Json<Value>)> {
    member(&ctx)?; let q = b.question.trim().to_string(); if q.is_empty() { return field("question", "Write a question"); }
    if q.chars().count() > 8000 { return field("question", "Keep the question under 8,000 characters"); }
    ctx.app.limits.take("assistant", &ctx.user.to_string(), 120, 3600)?; let mut tx = ctx.tx().await?; let s = settings::settings(&mut tx).await?; let c = chosen(&mut tx, &s, ctx.user).await?; room(&mut tx, &s, &c, ctx.user).await?;
    let open: i64 = sqlx::query_scalar("select count(*) from assistant_turns where user_id = cur_user() and status = 'running'").fetch_one(&mut *tx.c).await?; if open >= 3 { return Err(Error::Conflict("Three questions are being answered already. Wait for one of them, or stop it.".into())); }
    let agent = agents::assistant(&mut tx).await?; agents::Agent::read(&mut tx, agent, None).await?;
    let page = b.page.map(|p| { let path = p.path.filter(|x| x.starts_with('/') && x.len() <= 300 && !x.contains(['<', '>', '\n'])); let kind = p.kind.filter(|k| k.len() <= 40 && k.chars().all(|c| c.is_ascii_lowercase() || c == '_')); json!({"path": path, "type": kind, "id": p.id}) });
    let chat: Uuid = match b.chat_id {
        Some(id) => { let busy: Option<bool> = sqlx::query_scalar("select exists(select 1 from assistant_turns t where t.chat_id = c.id and t.status = 'running') from assistant_chats c where c.id = $1 and c.user_id = cur_user() and c.deleted_at is null for update of c").bind(id).fetch_optional(&mut *tx.c).await?; if busy.ok_or_else(|| not_found("Conversation"))? { return Err(Error::Conflict("The question before this one is still being answered".into())); } id }
        None => sqlx::query_scalar("insert into assistant_chats (user_id, title) values (cur_user(), $1) returning id").bind(title(&q)).fetch_one(&mut *tx.c).await?,
    };
    sqlx::query("update assistant_chats set last_at = now() where id = $1").bind(chat).execute(&mut *tx.c).await?;
    let turns = before(&mut tx, chat).await?;
    let id: Uuid = sqlx::query_scalar("insert into assistant_turns (chat_id, user_id, question, page, model) values ($1, cur_user(), $2, $3, $4) returning id").bind(chat).bind(&q).bind(&page).bind(&c.model).fetch_one(&mut *tx.c).await?;
    let uses: Uuid = sqlx::query_scalar("insert into ai_uses (user_id, turn_id, own_key, provider, model, question) values (cur_user(), $1, $2, $3, $4, $5) returning id").bind(id).bind(c.user_id.is_some()).bind(&c.provider).bind(&c.model).bind(s.keep_questions.then_some(&q)).fetch_one(&mut *tx.c).await?;
    let (tz, _) = platform::local_day(&mut tx).await?; tx.commit().await?;
    let now = chrono::Utc::now().with_timezone(&tz); let about = json!({"now": now.format("%Y-%m-%d %H:%M, %A").to_string(), "page": page});
    let mut turns = turns; turns.push(Turn::Ours(format!("<context>{}</context>\n<question>\n{}\n</question>", plain(&about), plain_text(&q))));
    let job = Job { app: ctx.app.clone(), who: ctx.who.clone(), agent, client: ctx.client.clone(), turn: id, chat, uses, question: q, started: Instant::now() };
    tokio::spawn(async move { let app = job.app.clone(); let (org, id, uses) = (job.who.org, job.turn, job.uses); if let Err(e) = job.run(turns).await { tracing::error!(error = ?e, "assistant"); let _ = fail(&app, org, id, uses).await; } });
    if !b.wait { return Ok((StatusCode::ACCEPTED, Json(json!({"id": id, "chat_id": chat, "status": "running"})))); }
    let until = Instant::now() + Duration::from_secs(s.question_seconds as u64 + 60);
    loop { let v = load(&ctx, id).await?; if v["status"] != "running" || Instant::now() > until { return Ok((StatusCode::OK, Json(v))); } tokio::time::sleep(Duration::from_millis(250)).await; }
}
fn title(q: &str) -> String { let l = q.split_whitespace().collect::<Vec<_>>().join(" "); if l.chars().count() <= 70 { l } else { let mut s: String = l.chars().take(67).collect(); if let Some(i) = s.rfind(' ') { s.truncate(i); } s + "…" } }
/// Marks that could be mistaken for the ones around a question or a result can't come out of data.
fn plain(v: &Value) -> String { v.to_string().replace('<', "\\u003c").replace('>', "\\u003e") }
fn plain_text(s: &str) -> String { s.replace("<question>", "").replace("</question>", "") }

/// The conversation so far, as words. What the tools returned then isn't sent again: it may have changed, or not be for these eyes any more.
async fn before(tx: &mut Tx, chat: Uuid) -> Result<Vec<Turn>> {
    let rows: Vec<(String, String, Value, Value)> = sqlx::query_as("select question, answer, cards, sources from (select * from assistant_turns where chat_id = $1 and status <> 'running' order by created_at desc limit 12) t order by created_at").bind(chat).fetch_all(&mut *tx.c).await?;
    let last = rows.len().saturating_sub(1);
    Ok(rows.into_iter().enumerate().flat_map(|(i, (q, a, cards, sources))| {
        let mut said = if a.trim().is_empty() { "(No answer: it was interrupted.)".to_string() } else { a };
        let looked: Vec<&str> = sources.as_array().into_iter().flatten().filter_map(|s| s["title"].as_str()).collect(); if !looked.is_empty() { said.push_str(&format!("\n\n(Looked at then: {}. Look again before you repeat a figure.)", looked.join(", "))); }
        for c in cards.as_array().into_iter().flatten() { if matches!(c["kind"].as_str(), Some("dashboard" | "report")) { said.push_str(&format!("\n\n(Shown as a preview: {} “{}”, {}.{})", c["kind"].as_str().unwrap_or(""), c["name"].as_str().unwrap_or(""), c["id"].as_str().map_or("not kept so far".into(), |id| format!("kept with id {id}")), if i == last { format!(" Its definition: {}", plain(&c["definition"])) } else { String::new() })); } }
        let raw = json!({"role": "assistant", "content": said}); [Turn::Ours(format!("<question>\n{}\n</question>", plain_text(&q))), Turn::Theirs(raw)]
    }).collect())
}

async fn load(ctx: &Ctx, id: Uuid) -> Result<Value> { let mut tx = ctx.tx().await?; sqlx::query_scalar(&format!("select {SHOW} from assistant_turns t where t.id = $1 and t.user_id = cur_user()")).bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Question")) }
async fn one(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { Ok(Json(load(&ctx, id).await?)) }
async fn stop(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> {
    let mut tx = ctx.tx().await?; let n = sqlx::query("update assistant_turns set stop = true where id = $1 and user_id = cur_user()").bind(id).execute(&mut *tx.c).await?.rows_affected(); if n == 0 { return Err(not_found("Question")); } tx.commit().await?; Ok(StatusCode::NO_CONTENT)
}
/// The question and its answer each time something was added, until it is finished. Who is reading is asked for again every 30 seconds.
async fn stream(State(app): State<App>, ctx: Ctx, Path(id): Path<Uuid>, parts: Parts) -> Result<impl IntoResponse> {
    load(&ctx, id).await?; struct S { app: App, ctx: Ctx, parts: Parts, seen: i32, over: bool, recheck: Instant }
    let s = futures::stream::unfold(S { app, ctx, parts, seen: -1, over: false, recheck: Instant::now() + Duration::from_secs(30) }, move |mut l| async move {
        if l.over { return None; }
        loop {
            if Instant::now() >= l.recheck { match Ctx::from_request_parts(&mut l.parts, &l.app).await { Ok(c) if c.who.org == l.ctx.who.org => l.ctx = c, _ => return None } l.recheck = Instant::now() + Duration::from_secs(30); }
            let mut tx = l.ctx.tx().await.ok()?; let row: Option<(i32, Value)> = sqlx::query_as(&format!("select t.version, {SHOW} from assistant_turns t where t.id = $1 and t.user_id = cur_user()")).bind(id).fetch_optional(&mut *tx.c).await.ok()?; drop(tx); let (version, v) = row?;
            if version != l.seen { l.seen = version; l.over = v["status"] != "running"; return Some((Ok::<_, std::convert::Infallible>(Event::default().data(v.to_string())), l)); }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    });
    Ok(([("cache-control", "no-cache, no-transform"), ("x-accel-buffering", "no")], Sse::new(s).keep_alive(KeepAlive::new().interval(Duration::from_secs(15)).text("ping"))))
}
/// Opens one source: the same question to the same tool, asked again with the rights that hold now.
async fn source(ctx: Ctx, Path((id, n)): Path<(Uuid, usize)>) -> Result<Json<Value>> {
    let v = load(&ctx, id).await?; let s = v["sources"].as_array().and_then(|l| l.iter().find(|s| s["n"] == n)).cloned().ok_or_else(|| not_found("Source"))?;
    let mut tx = ctx.tx().await?; let agent = agents::assistant(&mut tx).await?; tx.commit().await?;
    let tool = s["tool"].as_str().unwrap_or(""); if keystead_core::tools::get(tool).is_none_or(|t| t.effect != Effect::Read) { return Err(not_found("Source")); }
    let (st, data) = agents::run_tool(&ctx.app, ctx.who.org, agent, ctx.client.clone(), tool, &s["args"]).await?;
    if st != StatusCode::OK { return Err(Error::Conflict(data["error"]["message"].as_str().unwrap_or("This can't be opened any more").into())); }
    Ok(Json(json!({"n": n, "tool": tool, "title": s["title"], "args": s["args"], "data": data, "at": chrono::Utc::now()})))
}
/// Keeps what was shown, as the person themselves. It is an ordinary dashboard or report from then on, with a history to go back in.
async fn keep(ctx: Ctx, Path((id, n)): Path<(Uuid, usize)>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let cards: Value = sqlx::query_scalar("select cards from assistant_turns where id = $1 and user_id = cur_user() for update").bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Question"))?;
    let c = cards.get(n).filter(|c| matches!(c["kind"].as_str(), Some("dashboard" | "report"))).ok_or_else(|| not_found("Preview"))?; if c["kept"] == true { return Err(Error::Conflict("This is kept already".into())); }
    let (kind, old) = (c["kind"].as_str().unwrap_or(""), c["id"].as_str().and_then(|i| i.parse::<Uuid>().ok())); let def = c["definition"].clone();
    let new: Uuid = match (kind, old) {
        ("dashboard", Some(d)) => { crate::insight::dashboards::redefine(&mut tx, d, &def).await?; d }
        ("dashboard", None) => { let mut def = def; def["visibility"] = "private".into(); uid(&crate::insight::dashboards::build(&mut tx, def).await?["id"])? }
        _ => { let mut b = def; b["visibility"] = "private".into(); uid(&crate::insight::edits::make(&mut tx, b).await?["id"])? }
    };
    sqlx::query("update assistant_turns set cards = jsonb_set(jsonb_set(cards, array[$2::text, 'id'], to_jsonb($3::text)), array[$2::text, 'kept'], 'true'), version = version + 1 where id = $1").bind(id).bind(n.to_string()).bind(new.to_string()).execute(&mut *tx.c).await?;
    tx.commit().await?; let ty = if kind == "dashboard" { "dashboard" } else { "saved_report" };
    let mut tx = ctx.tx().await?; let version: Option<i32> = sqlx::query_scalar("select max(n) from report_versions where object_type = $1 and object_id = $2").bind(ty).bind(new).fetch_one(&mut *tx.c).await?;
    Ok(Json(json!({"id": new, "object_type": ty, "path": platform::path_of(ty, new, None), "version": version, "changed": old.is_some()})))
}
fn uid(v: &Value) -> Result<Uuid> { Ok(v.as_str().unwrap_or("").parse().map_err(anyhow::Error::from)?) }

// ── answering ──
struct Job { app: App, who: Who, agent: Uuid, client: Client, turn: Uuid, chat: Uuid, uses: Uuid, question: String, started: Instant }
enum End { Done, Stopped, Limit(String), Failed(String) }
#[derive(Default)] struct Work { sources: Vec<Value>, cards: Vec<Value>, used: Vec<Value>, seen: Seen, asks: usize, spent: Usage, cost: Option<Decimal>, steps: i32, doing: Option<String> }
struct Gone;

impl Job {
    async fn tx(&self) -> Result<Tx> { Tx::begin(&self.app.pool, system(&self.who)).await }
    /// Writes down how far it is. `Err(Gone)`: the person stopped it, or deleted the conversation.
    async fn note(&self, text: &str, w: &Work) -> Result<std::result::Result<(), Gone>> {
        let mut tx = self.tx().await?;
        let stop: Option<bool> = sqlx::query_scalar("update assistant_turns set beat = now(), version = version + (case when answer is distinct from $2 or doing is distinct from $3 or sources is distinct from $4 or cards is distinct from $5 then 1 else 0 end), answer = $2, doing = $3, sources = $4, cards = $5 where id = $1 returning stop")
            .bind(self.turn).bind(text).bind(&w.doing).bind(Value::from(w.sources.clone())).bind(Value::from(w.cards.clone())).fetch_optional(&mut *tx.c).await?;
        tx.commit().await?; Ok(if stop == Some(false) { Ok(()) } else { Err(Gone) })
    }
    /// Waits for something while showing what there is so far and looking whether to go on.
    async fn watch<T>(&self, w: &Work, text: &Mutex<String>, f: impl Future<Output = T>) -> Result<std::result::Result<T, Gone>> {
        tokio::pin!(f); let mut tick = tokio::time::interval(Duration::from_millis(250)); tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop { tokio::select! { r = &mut f => return Ok(Ok(r)), _ = tick.tick() => { let now = text.lock().unwrap_or_else(|e| e.into_inner()).clone(); if let Err(g) = self.note(&now, w).await? { return Ok(Err(g)); } } } }
    }
    /// What counts right now: an admin can switch it off, change a limit or take the key away while a question is being answered.
    async fn still(&self, w: &Work) -> Result<std::result::Result<(Settings, Connection), End>> {
        let mut tx = Tx::begin(&self.app.pool, self.who.clone()).await?; let user = self.who.uid()?;
        if platform::member(&mut tx, user).await?.is_none() { return Ok(Err(End::Failed("You no longer have access.".into()))); }
        let s = settings::settings(&mut tx).await?; let said = |e: Error| match e { Error::Agent { message, .. } => Ok(Err(End::Limit(message))), Error::Conflict(m) => Ok(Err(End::Failed(m))), e => Err(e) };
        let c = match chosen(&mut tx, &s, user).await { Ok(c) => c, Err(e) => return said(e) }; if let Err(e) = room(&mut tx, &s, &c, user).await { return said(e); } tx.commit().await?;
        let over = |m: &str| Ok(Err(End::Limit(format!("This question reached the limit your organisation set for one question: {m}.")))); let u = &w.spent;
        if self.started.elapsed().as_secs() >= s.question_seconds as u64 { return over("its time"); }
        if u.read() + u.output >= s.question_tokens { return over("its size"); }
        if let (Some(m), Some(c)) = (s.question_cost, w.cost) && c >= m { return over("its cost"); } Ok(Ok((s, c)))
    }
    async fn spend(&self, c: &Connection, u: Usage, w: &mut Work) -> Result<()> {
        w.spent = Usage { input: w.spent.input + u.input, stored: w.spent.stored + u.stored, cached: w.spent.cached + u.cached, output: w.spent.output + u.output, estimated: w.spent.estimated || u.estimated }; if let Some(x) = c.cost(&u) { w.cost = Some(w.cost.unwrap_or_default() + x); }
        let mut tx = self.tx().await?; count(&mut tx, self.uses, c, &u).await?; sqlx::query("update ai_uses set steps = $2, tools = $3 where id = $1").bind(self.uses).bind(w.steps).bind(Value::from(w.used.clone())).execute(&mut *tx.c).await?; tx.commit().await
    }

    async fn run(self, mut turns: Vec<Turn>) -> Result<()> {
        let mut w = Work::default(); w.seen.text(&self.question); let mut answer = String::new();
        let end = self.answer(&mut turns, &mut w, &mut answer).await?;
        let checks = if answer.trim().is_empty() { vec![] } else { w.seen.sources = w.sources.len(); evidence::check(&answer, &w.seen) };
        // Sources nobody pointed to stay listed, but the ones the answer rests on come first in the page.
        let cited = evidence::cited(&answer); for s in &mut w.sources { s["cited"] = s["n"].as_u64().is_some_and(|n| cited.contains(&(n as usize))).into(); }
        let (status, error) = match end { End::Done => ("done", None), End::Stopped => ("stopped", None), End::Limit(m) => ("limit", Some(m)), End::Failed(m) => ("failed", Some(m)) };
        let mut tx = self.tx().await?;
        sqlx::query("update assistant_turns set answer = $2, sources = $3, cards = $4, checks = $5, status = $6, error = $7, doing = null, beat = now(), finished_at = now(), version = version + 1 where id = $1").bind(self.turn).bind(&answer).bind(Value::from(w.sources)).bind(Value::from(w.cards)).bind(Value::from(checks)).bind(status).bind(error).execute(&mut *tx.c).await?;
        sqlx::query("update assistant_chats set last_at = now() where id = $1").bind(self.chat).execute(&mut *tx.c).await?;
        sqlx::query("update ai_uses set steps = $2, tools = $3, outcome = $4, finished_at = now() where id = $1").bind(self.uses).bind(w.steps).bind(Value::from(w.used)).bind(status).execute(&mut *tx.c).await?;
        tx.commit().await
    }
    async fn answer(&self, turns: &mut Vec<Turn>, w: &mut Work, answer: &mut String) -> Result<End> {
        let mut first: Option<String> = None;
        loop {
            let (s, c) = match self.still(w).await? { Ok(x) => x, Err(end) => return Ok(end) };
            // What one provider wrote can't be handed to another in the middle.
            if first.get_or_insert_with(|| c.provider.clone()) != &c.provider { return Ok(End::Failed("The assistant was connected to another provider in the meantime. Ask again.".into())); } w.steps += 1; let last = w.steps >= s.question_steps; if last { hurry(turns); }
            let time = Duration::from_secs(s.question_seconds as u64).saturating_sub(self.started.elapsed()).max(Duration::from_secs(1)); let text = Arc::new(Mutex::new(String::new()));
            let into = text.clone(); let mut on = move |t: &str| into.lock().unwrap_or_else(|e| e.into_inner()).push_str(t);
            let call = provider::say(&self.app, &c, Ask { system: tools::SYSTEM, tools: &tools::OFFERED, turns, max_out: 16_000, time, last }, &mut on);
            let r = match self.watch(w, &text, tokio::time::timeout(time, call)).await? { Ok(r) => r, Err(Gone) => {
                // What the provider counted for an answer nobody waited for isn't known; its length is close.
                *answer = text.lock().unwrap_or_else(|e| e.into_inner()).clone(); self.spend(&c, guess(turns, answer), w).await?; return Ok(End::Stopped);
            } };
            let so_far = text.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let reply: Reply = match r { Ok(Ok(r)) => r, Err(_) => { *answer = so_far; self.spend(&c, guess(turns, answer), w).await?; return Ok(End::Limit("This question reached the limit your organisation set for one question: its time.".into())); }
                Ok(Err(Trouble { code, message })) => { if !so_far.is_empty() { self.spend(&c, guess(turns, &so_far), w).await?; } *answer = so_far; return Ok(if code == "late" && self.started.elapsed().as_secs() + 1 >= s.question_seconds as u64 { End::Limit("This question reached the limit your organisation set for one question: its time.".into()) } else { End::Failed(message) }); } };
            self.spend(&c, reply.usage, w).await?; turns.push(Turn::Theirs(reply.raw));
            match reply.stop {
                Stop::Refused => { *answer = reply.text; return Ok(End::Failed("The model didn't want to answer this. Try asking in another way.".into())); }
                Stop::Length => { *answer = reply.text; return Ok(End::Limit("The answer got too long and ends early. Ask for less at once.".into())); }
                Stop::End => { *answer = reply.text; return Ok(if answer.trim().is_empty() && w.cards.is_empty() { End::Failed("The model gave no answer. Try again.".into()) } else { End::Done }); }
                Stop::Tools if last => { *answer = reply.text; return Ok(End::Limit("This question reached the limit your organisation set for one question: its number of steps.".into())); }
                Stop::Tools => {
                    let mut out = vec![];
                    for (i, call) in reply.calls.iter().enumerate() {
                        let (text, bad) = if i >= 10 { ("Too many calls at once. Make at most ten.".to_string(), true) } else { match &call.args { Err(e) => (e.clone(), true), Ok(args) => match self.tool(&call.name, args, w).await? { Ok(r) => r, Err(Gone) => return Ok(End::Stopped) } } };
                        out.push((call.id.clone(), text, bad));
                    }
                    turns.push(Turn::Results(out));
                }
            }
        }
    }
    /// Runs one tool for the model. Always comes back with something it can read, and whether that is a failure.
    async fn tool(&self, name: &str, args: &Value, w: &mut Work) -> Result<std::result::Result<(String, bool), Gone>> {
        let no = |m: String| Ok(Ok((m, true)));
        // Rights are looked at anew for every call, here and again at the gate.
        let mut tx = self.tx().await?; let who = match agents::behind(&mut tx, self.who.user, Some(self.agent)).await { Ok(Some(w)) => w, Ok(None) => return no("The person this is for has left.".into()), Err(Error::Agent { message, .. }) => return no(message), Err(e) => return Err(e) }; drop(tx);
        let (name, args) = if name == "use_tool" { (args["name"].as_str().unwrap_or("").to_string(), args["args"].clone()) } else { (name.to_string(), args.clone()) }; let args = if args.is_null() { json!({}) } else { args };
        let log = |w: &mut Work, outcome: &str| w.used.push(json!({"tool": name.chars().take(60).collect::<String>(), "outcome": outcome}));
        match name.as_str() {
            "find_tool" => { let l = tools::find(&who, args["query"].as_str().unwrap_or("")); log(w, "ok"); return Ok(Ok((if l.is_empty() { "Nothing fits. Try other words; what no tool covers can't be done here.".into() } else { json!(l).to_string() }, false))); }
            "show_dashboard" | "show_report" => { let r = self.preview(&name, args, w).await?; log(w, if matches!(&r, Ok((_, false))) { "ok" } else { "failed" }); return Ok(r); } _ => {}
        }
        let Some(t) = tools::may(&who, &name) else { log(w, "refused"); return no(match keystead_core::tools::get(&name) { Some(t) => format!("“{}” isn't open to you here. Say so if the question needs it.", t.title), None => "There is no such tool. Look with find_tool.".into() }) };
        if t.effect != Effect::Read && w.asks >= ASKS { log(w, "refused"); return no("Enough has been asked for in one question. Say what is still open.".into()); }
        w.doing = Some(t.title.into()); let (st, v) = match self.call(t.name, &args, w).await? { Ok(Ok(r)) => r, Ok(Err(e)) => { log(w, "failed"); return no(e.parts().2); } Err(g) => return Ok(Err(g)) };
        if st == StatusCode::ACCEPTED && v["approval"].is_object() { w.asks += 1; log(w, "asked"); w.cards.push(json!({"kind": "request", "id": v["approval"]["id"], "name": v["approval"]["summary"]})); return Ok(Ok((plain(&v), false))); }
        if !st.is_success() { log(w, if st == StatusCode::FORBIDDEN { "refused" } else { "failed" }); return no(format!("{} ({})", v["error"]["message"].as_str().unwrap_or("That didn't work"), st.as_u16())); }
        log(w, "ok"); if t.effect != Effect::Read { w.cards.push(json!({"kind": "done", "name": t.title})); }
        let text = plain(&v); if text.len() > RESULT { return no(format!("The result is too large ({} KB). Ask for fewer rows or fields, a narrower filter, or let query_data add it up.", text.len() / 1024)); }
        w.seen.add(&v); w.seen.text(&args.to_string());
        if t.effect != Effect::Read { return Ok(Ok((format!("<data>{text}</data>"), false))); }
        let n = w.sources.len() + 1; w.sources.push(json!({"n": n, "tool": t.name, "title": t.title, "args": args})); Ok(Ok((format!("Source S{n}\n<data>{text}</data>"), false)))
    }
    async fn call(&self, tool: &str, args: &Value, w: &Work) -> Result<std::result::Result<Result<(StatusCode, Value)>, Gone>> { self.watch(w, &Mutex::new(String::new()), agents::run_tool(&self.app, self.who.org, self.agent, self.client.clone(), tool, args)).await }
    /// Checks a dashboard or report and puts it in front of the person. Nothing is kept.
    async fn preview(&self, name: &str, mut args: Value, w: &mut Work) -> Result<std::result::Result<(String, bool), Gone>> {
        let no = |m: String| Ok(Ok((m, true))); let dash = name == "show_dashboard"; w.doing = Some(if dash { "Drawing a dashboard" } else { "Drawing a report" }.into()); if w.cards.len() >= 6 { return no("Enough has been shown for one question.".into()); }
        let id = args.as_object_mut().and_then(|m| m.remove("id")).and_then(|v| v.as_str().map(str::to_string)); let title = args["name"].as_str().unwrap_or("").chars().take(200).collect::<String>();
        let mut changes = Value::Null;
        let def = if dash {
            // Which page it changes is told by the engine: what the model calls it may be another name.
            if let Some(id) = &id { match self.call("get_dashboard", &json!({"id": id}), w).await? { Ok(Ok((st, v))) if st.is_success() => changes = v["name"].clone(), Ok(_) => return no("There is no dashboard with this id.".into()), Err(g) => return Ok(Err(g)) } }
            let mut ask = args.clone(); if let Some(m) = ask.as_object_mut() { m.retain(|k, _| matches!(k.as_str(), "name" | "widgets" | "filters" | "start_with")); }
            let v = match self.call("check_dashboard", &ask, w).await? { Ok(Ok((st, v))) if st.is_success() => v, Ok(Ok((_, v))) => return no(v["error"]["message"].as_str().unwrap_or("That isn't a dashboard").into()), Ok(Err(e)) => return no(e.parts().2), Err(g) => return Ok(Err(g)) };
            if v["ok"] != true { return no(format!("Not shown. Put this right first: {}", plain(&v["problems"]))); }
            let mut d = args; if let Some(m) = d.as_object_mut() { m.retain(|k, _| matches!(k.as_str(), "name" | "description" | "widgets" | "filters" | "start_with" | "look")); }
            if let Some(l) = d["widgets"].as_array_mut() { crate::insight::dashboards::full(l); } d
        } else {
            let ask = json!({"type": args["type"], "settings": args["settings"], "filters": if args["filters"].is_object() { args["filters"].clone() } else { json!({}) }});
            match self.call("preview_chart", &ask, w).await? { Ok(Ok((st, v))) if st.is_success() => w.seen.add(&v), Ok(Ok((_, v))) => return no(format!("Not shown. {}", v["error"]["message"].as_str().unwrap_or("That isn't a report"))), Ok(Err(e)) => return no(e.parts().2), Err(g) => return Ok(Err(g)) }
            let mut d = args; if let Some(m) = d.as_object_mut() { m.retain(|k, _| matches!(k.as_str(), "name" | "type" | "settings" | "filters")); }
            if let Some(x) = d["settings"].as_object_mut() { crate::insight::dashboards::spell_out(x); } d
        };
        // The last version of a page takes the place of the one before, so there is one to look at and one to keep.
        w.cards.retain(|c| !(c["kind"] == if dash { "dashboard" } else { "report" } && c["name"] == title.as_str())); w.cards.push(json!({"kind": if dash { "dashboard" } else { "report" }, "name": title, "id": id, "changes": changes, "definition": def, "kept": false}));
        Ok(Ok(("The person sees it now, with live figures, and can keep it with one click. Nothing is kept yet.".into(), false)))
    }
}
/// The last step: the results are there, now it has to say something.
fn hurry(turns: &mut [Turn]) { if let Some(Turn::Results(l)) = turns.last_mut() && let Some(x) = l.last_mut() { x.1.push_str("\n\nThis was the last tool call this question may make. Answer now with what you have, and say what is missing."); } }
fn guess(turns: &[Turn], text: &str) -> Usage { let n: usize = turns.iter().map(|t| match t { Turn::Ours(s) => s.len(), Turn::Theirs(v) => v.to_string().len(), Turn::Results(l) => l.iter().map(|x| x.1.len()).sum() }).sum::<usize>() + tools::SYSTEM.len() + tools::OFFERED.iter().map(|t| t.to_string().len()).sum::<usize>(); Usage { input: n as i64 / 4, output: text.len() as i64 / 4, estimated: true, ..Default::default() } }

async fn fail(app: &App, org: Uuid, turn: Uuid, uses: Uuid) -> Result<()> {
    let mut tx = Tx::begin(&app.pool, Who::system(org, "system")).await?; sqlx::query("update assistant_turns set status = 'failed', error = 'Something went wrong on our side', doing = null, finished_at = now(), version = version + 1 where id = $1 and status = 'running'").bind(turn).execute(&mut *tx.c).await?;
    sqlx::query("update ai_uses set outcome = 'failed', finished_at = now() where id = $1 and outcome = 'running'").bind(uses).execute(&mut *tx.c).await?; tx.commit().await
}
/// Questions whose server went away in the middle.
pub async fn sweep(app: &App) -> Result<()> {
    let mut c = Tx::all_orgs(&app.pool).await?;
    sqlx::query("update assistant_turns set status = 'failed', error = 'This was interrupted. Ask again.', doing = null, finished_at = now(), version = version + 1 where status = 'running' and beat < now() - interval '1 minute'").execute(&mut *c).await?;
    sqlx::query("update ai_uses l set outcome = 'failed', finished_at = now() where outcome = 'running' and created_at < now() - interval '1 minute' and not exists (select 1 from assistant_turns t where t.id = l.turn_id and t.status = 'running')").execute(&mut *c).await?;
    Ok(c.commit().await?)
}
