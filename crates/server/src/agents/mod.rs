//! Agents: helpers that work for a person within limits of their own.
//!
//! Three checks stand behind each other. [`gate`] sees every call before its handler does, REST and MCP alike, and compares what
//! the call needs (`keystead_core::agents::needs`) with what the agent may do. [`Who::can`](crate::ctx::Who::can) and row security
//! narrow what the person may do to what the agent may see. [`check_event`] and the outbox look at what is really being changed or
//! sent, so a call that turns out to do more than it said is stopped and undone.
pub mod later;
mod manage;
mod preview;
mod requests;
pub use requests::run_due;
pub(crate) use manage::assistant;

use crate::{wire::once, ctx::{App, Ctx, Tx, Who, resolve}, error::{Error, Result}, platform::limits::Client};
use axum::{Json, Router, body::{Body, to_bytes}, extract::{Request, State}, http::{HeaderValue, Method, StatusCode, header}, middleware::Next, response::{IntoResponse, Response}};
use chrono::{DateTime, Utc};
use keystead_core::{agents::{self as core, Level, Need, Rules, Say, Verdict}, caps::{Access, Module}, tools::{self, Tool}};
use serde_json::{Value, json};
use std::{sync::Arc, time::Instant};
use uuid::Uuid;

pub fn routes() -> Router<App> { manage::routes().merge(requests::routes()) }
pub fn spawn(app: &App) {
    let app = app.clone();
    tokio::spawn(async move { loop { if let Err(e) = run_due(&app).await { tracing::error!(error = ?e, "agents"); } tokio::time::sleep(std::time::Duration::from_secs(600)).await; } });
}

/// An agent as it stands for one call or one background step.
#[derive(Debug, Clone)]
pub struct Agent {
    pub id: Uuid, pub name: String, /** Whose behalf, by name. */ pub person: String, pub approver: Uuid, pub rules: Rules, pub expires_at: Option<DateTime<Utc>>,
    /// The acts somebody said yes to for this one call.
    pub approved: Option<Approved>,
    /// The one inside the product. What is beyond its limits it may ask its person for, see [`Rules::lifted`].
    pub assistant: bool,
}
#[derive(Debug, Clone)] pub struct Approved { pub request: Uuid, pub acts: Vec<String> }

type Row = (String, String, Uuid, Value, String, Option<DateTime<Utc>>, bool);
impl Agent {
    pub async fn load(app: &App, org: Uuid, id: Uuid, approved: Option<Approved>) -> Result<Arc<Agent>> {
        let mut tx = Tx::begin(&app.pool, Who::system(org, "system")).await?; Self::read(&mut tx, id, approved).await
    }
    pub async fn read(tx: &mut Tx, id: Uuid, approved: Option<Approved>) -> Result<Arc<Agent>> {
        let row: Option<Row> = sqlx::query_as("select a.name, u.name, coalesce(a.approver_id, a.user_id), a.rules, case when a.expires_at <= now() then 'expired' else a.status end, a.expires_at, a.assistant from agents a join users u on u.id = a.user_id where a.id = $1 and a.deleted_at is null").bind(id).fetch_optional(&mut *tx.c).await?;
        let (name, person, approver, rules, status, expires_at, assistant) = row.ok_or(Error::Unauthorized)?;
        let off = |code, why: &str| Err(Error::Agent { code, status: 403, message: format!("The agent “{name}” {why}. {person} can change that under Settings → Agents.") });
        match status.as_str() { "active" => {} "paused" => return off("agent_paused", "is paused"), "expired" => return off("agent_ended", "has reached its end date"), _ => return off("agent_ended", "was ended") }
        if sqlx::query_scalar::<_, bool>("select exists(select 1 from org_stops where org_id = cur_org() and kind = 'agents')").fetch_one(&mut *tx.c).await? { return Err(Error::Agent { code: "stopped", status: 403, message: "All agents are switched off for now. An owner can switch them back on.".into() }); }
        // Rules nobody can read are no rules to go by.
        let rules: Rules = serde_json::from_value(rules).map_err(|e| anyhow::anyhow!("rules of agent {id}: {e}"))?;
        // Somebody said yes to this one call, so it isn't held back by the limits it asked to go beyond.
        let rules = match (assistant, &approved) { (false, _) => rules, (true, None) => rules.careful(), (true, Some(_)) => rules.careful().lifted() };
        Ok(Arc::new(Agent { id, name, person, approver, rules, expires_at, approved, assistant }))
    }
    /// A refusal in words both the agent and whoever reads its log can use.
    pub fn no(&self, why: String) -> Error { Error::Agent { code: "agent_not_allowed", status: 403, message: format!("{why} {} can change what “{}” may do under Settings → Agents.", self.person, self.name) } }
    pub fn act(&self, act: &'static str) -> Result<()> {
        match self.rules.say(act) { Say::Yes => Ok(()), Say::Ask if self.approved.as_ref().is_some_and(|a| a.acts.iter().any(|x| x == act)) => Ok(()), Say::Ask => Err(Error::Ask(act)), Say::No => Err(self.no(format!("This agent isn't allowed to do that. It would need “{}”.", core::act_label(act)))) }
    }
    /// Counts what a transaction changed, before it is kept.
    pub async fn charge(&self, tx: &mut Tx) -> Result<()> {
        let max = self.rules.daily_changes; let n = tx.changes;
        let ok = max.is_none_or(|m| i64::from(n) <= m) && sqlx::query(&format!("insert into agent_days (agent_id, day, changes) values ($1, {TODAY}, $2) on conflict (agent_id, day) do update set changes = agent_days.changes + $2 where $3::bigint is null or agent_days.changes + $2 <= $3")).bind(self.id).bind(n).bind(max).execute(&mut *tx.c).await?.rows_affected() == 1;
        if ok { Ok(()) } else { Err(self.spent(format!("change more than {} records a day", max.unwrap_or(0)))) }
    }
    fn spent(&self, what: String) -> Error { Error::Agent { code: "daily_limit", status: 429, message: format!("“{}” may not {what}. It can go on tomorrow, or {} can raise the limit under Settings → Agents.", self.name, self.person) } }
}
const TODAY: &str = "(now() at time zone (select timezone from orgs where id = cur_org()))::date";

/// The second check: what an event says is being done, against what the agent may do.
/// For people it holds the line between changing and deleting, which most handlers don't tell apart.
pub fn check_event(tx: &mut Tx, verb: &str, object_type: &str) -> Result<()> {
    if tx.who.system { return Ok(()); }
    let need = core::event_needs(verb, object_type);
    let Some(g) = tx.who.agent.clone() else {
        if let Some((_, Level::Delete)) = need {
            let m = crate::platform::resource_for(object_type).map(|r| r.module).or(matches!(object_type, "item" | "board" | "group" | "column" | "view" | "form" | "automation").then_some(Module::Work));
            if let Some(m) = m && tx.who.can(m, Access::Write) && !tx.who.can(m, Access::Full) { return Err(Error::Forbidden(format!("You can add and change here, but not delete. That needs full access to {}", m.key()))); }
        }
        return Ok(());
    };
    if verb == "shared" { tx.who.act("share")?; }
    if let Some((area, level)) = need {
        tx.changes += 1;
        if let Verdict::No(why) = g.rules.judge(&Need { areas: vec![(area, level)], ..Default::default() }) { return Err(g.no(why)); }
        if level == Level::Delete { tx.who.act("delete")?; }
        if matches!(object_type, "member" | "invite" | "bundle" | "team" | "agent") { tx.who.act("access")?; }
    }
    Ok(())
}

/// The person behind something that runs by itself, with the limits of the agent that set it up, if one did.
pub async fn behind(tx: &mut Tx, user: Option<Uuid>, agent: Option<Uuid>) -> Result<Option<Who>> {
    let Some(mut who) = (match user { Some(u) => crate::platform::member(tx, u).await?, None => None }) else { return Ok(None) };
    if let Some(a) = agent { who.agent = Some(Agent::read(tx, a, None).await?); }
    Ok(Some(who))
}
/// May an automation an agent set up take this step? Steps on the board itself run as the system, so they are weighed here.
pub async fn may_step(tx: &mut Tx, agent: Uuid, step: &Value) -> Result<()> {
    let g = Agent::read(tx, agent, None).await?; let ty = step["type"].as_str().unwrap_or("");
    let (area, level, act): (&str, Level, Option<&'static str>) = match ty {
        "delete_item" => ("work", Level::Delete, Some("delete")), "create_item" | "create_subitem" | "duplicate_item" | "create_doc" | "post_update" => ("work", Level::Create, None), "start_timer" | "stop_timer" => ("time", Level::Create, None),
        "send_email" => ("work", Level::View, Some("send")), "call_webhook" => ("work", Level::View, Some("share")), "remind_invoice" => ("finance", Level::Change, Some("send")),
        "create_record" | "update_record" => (crate::platform::resource_for(step["resource"].as_str().unwrap_or("")).and_then(|r| core::area_of(r.key)).unwrap_or("any"), if ty == "create_record" { Level::Create } else { Level::Change }, None),
        "notify" | "approval" | "wait" | "wait_until" | "wait_for" | "branch" | "for_each" | "stop" | "find" => return Ok(()), _ => ("work", Level::Change, None) };
    // Nobody is there to ask while it runs. A person who publishes it themselves has said yes.
    let ask = |e: Error| match e { Error::Ask(a) => g.no(format!("An agent set this up, and it has to ask before “{}”. Publish it yourself to allow it.", core::act_label(a))), e => e };
    if let Verdict::No(why) = g.rules.judge(&Need { areas: vec![(core::AREAS.iter().map(|a| a.0).find(|a| *a == area).unwrap_or("any"), level)], ..Default::default() }) { return Err(g.no(why)); }
    if let Some(a) = act { g.act(a).map_err(ask)?; }
    Ok(())
}

// ── inside calls ──
/// Marks a request made inside the server as coming from an agent. Never read from anything a client sends.
#[derive(Clone)] pub struct ActAs { pub org: Uuid, pub agent: Uuid, pub client: Client, pub approved: Option<Approved> }
/// The gate's answer to who is calling, handed on to the handler.
#[derive(Clone)] pub struct Gated { pub ctx: Ctx, pub at: Instant }

/// Runs one tool as this agent, for its person, with every limit and question that applies. For assistants inside the product:
/// `org` and `agent` have to come from the caller's own session. A 202 with `approval` means a person has been asked.
pub async fn run_tool(app: &App, org: Uuid, agent: Uuid, client: Client, tool: &str, args: &Value) -> Result<(StatusCode, Value)> {
    let t = tools::get(tool).ok_or_else(|| Error::NotFound(format!("Tool `{tool}`")))?;
    let c = t.call(args).map_err(Error::Bad)?;
    let (st, _, bytes) = inside(app, ActAs { org, agent, client, approved: None }, c.method, &c.path, c.body.map(|b| b.to_string())).await?;
    Ok((st, serde_json::from_slice(&bytes).unwrap_or(Value::Null)))
}
/// The tools an agent can use right now, for whoever offers them to it.
pub fn tools_for(who: &Who) -> Vec<&'static Tool> {
    let Some(g) = &who.agent else { return tools::TOOLS.iter().collect() };
    tools::TOOLS.iter().filter(|t| {
        if g.rules.tools.as_ref().is_some_and(|l| !l.iter().any(|x| x == t.name)) && !ALWAYS.contains(&t.name) { return false; }
        if t.name == "call_api" { return true; }
        core::needs(t.method, t.path, "", &sample(t)).is_some_and(|n| !matches!(if g.assistant { reach(&g.rules, &n) } else { g.rules.judge(&n) }, Verdict::No(_)) && beyond(who, &n).is_none())
    }).collect()
}
/// What tells one use of a call from another is in the body; a tool that always sends the same says so here.
fn sample(t: &Tool) -> Value { match t.name { "create_workflow" => json!({"kind": "workflow"}), "create_automation" => json!({}), "update_workflow_draft" => json!({"draft": {}}), _ => Value::Null } }
const ALWAYS: &[&str] = &["whoami", "get_agent_request", "list_agent_requests", "withdraw_agent_request", "request_more_access"];

/// The first thing a call needs that the person doesn't have themselves. Only areas where rights are that simple.
fn beyond(who: &Who, n: &Need) -> Option<&'static str> {
    n.areas.iter().find_map(|(area, level)| { let m = Module::ALL.iter().find(|m| m.key() == *area && !matches!(m, Module::Admin | Module::Privacy))?; (!who.person_can(*m, level.access())).then(|| core::area_label(area)) })
}

pub(crate) async fn inside(app: &App, act: ActAs, method: &str, path: &str, body: Option<String>) -> Result<(StatusCode, axum::http::HeaderMap, axum::body::Bytes)> {
    let api = app.api.get().ok_or_else(|| anyhow::anyhow!("the API isn't up yet"))?.clone();
    let mut r = Request::builder().method(Method::from_bytes(method.as_bytes()).map_err(anyhow::Error::from)?).uri(path);
    if body.is_some() { r = r.header(header::CONTENT_TYPE, "application/json"); }
    let mut r = r.body(body.map_or_else(Body::empty, Body::from)).map_err(anyhow::Error::from)?;
    r.extensions_mut().insert(act);
    if let Some(p) = crate::security::peer() { r.extensions_mut().insert(p); }
    let res = tower::ServiceExt::oneshot(api, r).await.map_err(|e| anyhow::anyhow!("{e}"))?;
    let (p, b) = res.into_parts();
    Ok((p.status, p.headers, to_bytes(b, MAX_BODY).await.map_err(|_| Error::Bad("The answer is too large".into()))?))
}
const MAX_BODY: usize = 50 * 1024 * 1024;

// ── the gate ──
struct Note<'a> { method: &'a str, path: &'a str, outcome: &'static str, status: StatusCode, why: Option<String>, ms: i32, request: Option<Uuid> }
async fn note(app: &App, who: &Who, n: Note<'_>) -> Result<()> {
    let Some(g) = &who.agent else { return Ok(()) }; let mut tx = Tx::begin(&app.pool, Who::system(who.org, "system")).await?;
    // The query can hold anything somebody searched for; the path only names what was opened.
    let path: String = n.path.split('?').next().unwrap_or("").chars().take(300).collect();
    sqlx::query("insert into agent_calls (agent_id, method, path, outcome, status, note, ms, request_id) values ($1,$2,$3,$4,$5,$6,$7,$8)").bind(g.id).bind(n.method).bind(path).bind(n.outcome).bind(n.status.as_u16() as i32).bind(n.why.map(|w| w.chars().take(500).collect::<String>())).bind(n.ms).bind(n.request).execute(&mut *tx.c).await?;
    tx.commit().await
}

/// Everything an agent asks of the API passes here first, whichever way it comes in.
pub async fn gate(State(app): State<App>, req: Request, next: Next) -> Response {
    let agent = req.extensions().get::<ActAs>().is_some() || req.headers().get(header::AUTHORIZATION).and_then(|h| h.to_str().ok()).is_some_and(|h| h.starts_with("Bearer ks_agt_"));
    if !agent {
        let (parts, body) = req.into_parts(); let mut again = parts.clone(); let res = next.run(Request::from_parts(parts, body)).await;
        // Somebody signed in who reaches for what isn't theirs is worth knowing about. Long parts of an address can be a secret link.
        let virus = res.extensions().get::<crate::scan::Virus>().cloned().filter(|_| !again.uri.path().contains("/public/"));
        if (virus.is_some() || res.status() == StatusCode::FORBIDDEN) && let Ok(ctx) = resolve(&mut again, &app).await {
            if let Some(v) = virus { if let Err(e) = crate::scan::note(&app, ctx.who.org, Some(ctx.user), &ctx.client, &v).await { tracing::error!(error = ?e, "security log"); } return res; }
            let path: Vec<&str> = again.uri.path().split('/').map(|p| if p.len() > 36 { "…" } else { p }).collect();
            crate::security::refused(&app, &ctx.who.org, ctx.user, &ctx.client, "rights", Some(format!("{} {}", again.method, path.join("/"))));
        }
        return res;
    }
    match pass(&app, req, next).await {
        Ok(r) => r,
        Err(e) => {
            let mut r = e.into_response();
            // How the protocol says "a valid key that isn't enough for this".
            if r.status() == StatusCode::FORBIDDEN { r.headers_mut().insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer error=\"insufficient_scope\"")); }
            r
        }
    }
}
async fn pass(app: &App, req: Request, next: Next) -> Result<Response> {
    let started = Instant::now(); let (mut parts, body) = req.into_parts();
    let ctx = resolve(&mut parts, app).await?;
    let Some(g) = ctx.who.agent.clone() else { return Err(Error::Unauthorized) };
    let path = parts.uri.path().to_string(); let path = path.strip_prefix("/api/v1").unwrap_or(&path).to_string();
    parts.extensions.insert(Gated { ctx: ctx.clone(), at: Instant::now() });
    // The protocol's own envelope. What it carries comes back through here as calls of their own.
    if path == "/mcp" { return Ok(next.run(Request::from_parts(parts, body)).await); }
    let query = parts.uri.query().unwrap_or("").to_string(); let full = if query.is_empty() { path.clone() } else { format!("{path}?{query}") };
    let method = if parts.method == Method::HEAD { "GET".to_string() } else { parts.method.to_string() };
    let bytes = if method == "GET" { Default::default() } else { to_bytes(body, MAX_BODY).await.map_err(|_| Error::Bad("The request is too large".into()))? };
    // Only JSON is weighed by what it holds. Anything else is weighed by where it goes.
    let is_json = parts.headers.get(header::CONTENT_TYPE).and_then(|h| h.to_str().ok()).is_some_and(|h| h.contains("json"));
    let value: Value = if is_json && !bytes.is_empty() { serde_json::from_slice(&bytes).map_err(|_| Error::Bad("The request body isn't valid JSON".into()))? } else { Value::Null };
    let done = |outcome, status, why, request| Note { method: &method, path: &path, outcome, status, why, ms: started.elapsed().as_millis() as i32, request };

    let request = g.approved.as_ref().map(|a| a.request);
    let verdict = async {
        spend(app, &ctx.who, &g).await?;
        let Some(mut need) = core::needs(&method, &path, &query, &value) else { return Err(g.no("This isn't something agents can do.".into())) };
        // Any list asked for as a file is an export.
        if crate::wire::hints().format != crate::wire::format::Format::Json && path.trim_matches('/') != "context/export" { ctx.may("exports")?; if !need.acts.contains(&"export") { need.acts.push("export"); } }
        if !listed(&g, &method, &path) { return Err(g.no("None of the tools this agent may use does this.".into())); }
        let v = if g.assistant && request.is_none() && !need.never { reach(&g.rules, &need) } else { g.rules.judge(&need) };
        if let Verdict::No(why) = &v { return Err(if need.never { Error::Agent { code: "person_only", status: 403, message: why.clone() } } else { g.no(why.clone()) }); }
        if let Some(what) = beyond(&ctx.who, &need) { return Err(Error::Agent { code: "forbidden", status: 403, message: format!("{} doesn't have this access to {} either, so an agent can't use it on their behalf.", g.person, what.to_lowercase()) }); }
        Ok(v)
    }.await;
    let asks = match verdict {
        Err(e) => { let (st, _, why, _) = e.parts(); note(app, &ctx.who, done("refused", st, Some(why), request)).await?; return Err(e); }
        Ok(Verdict::Ask(acts)) => acts.into_iter().filter(|a| g.act(a).is_err()).collect(), Ok(_) => vec![],
    };
    // A call repeated under the same key gets the first answer, but only while the agent may still make that call.
    let keyed = parts.headers.get("idempotency-key").map(|k| k.to_str().unwrap_or_default().to_string()).filter(|_| !matches!(method.as_str(), "GET" | "OPTIONS"));
    let (claim, req) = { let req = Request::from_parts(parts, Body::from(bytes.clone())); match keyed { None => (None, req), Some(k) => match once::start(app, k, req).await? { (once::Start::Go(c), r) => (Some(c), r), (once::Start::Replay(r), _) => { note(app, &ctx.who, done("ok", r.status(), Some("The same answer as before".into()), request)).await?; return Ok(*r); } } } };
    let res = asked_or_done(app, req, next, Call { ctx: &ctx, g: &g, method: &method, path: &path, full: &full, value: &value, bytes: &bytes, is_json, asks, request, started }).await.unwrap_or_else(IntoResponse::into_response);
    // Asking counts as the answer: the same key leads to the same request, never to a second one.
    Ok(match claim { Some(c) => once::finish(app, c, res).await, None => res })
}
struct Call<'a> { ctx: &'a Ctx, g: &'a Agent, method: &'a str, path: &'a str, full: &'a str, value: &'a Value, bytes: &'a axum::body::Bytes, is_json: bool, asks: Vec<&'static str>, request: Option<Uuid>, started: Instant }
/// The call is allowed as far as the rules go. Asks first where it has to, and otherwise lets it through.
async fn asked_or_done(app: &App, req: Request, next: Next, c: Call<'_>) -> Result<Response> {
    let Call { ctx, g, method, path, full, value, bytes, is_json, asks, request, started } = c; let (mut parts, body) = req.into_parts();
    let done = |outcome, status, why, request| Note { method, path, outcome, status, why, ms: started.elapsed().as_millis() as i32, request };
    let print = requests::fingerprint(method, full, bytes); let mut request = request;
    if !asks.is_empty() {
        match requests::granted(app, &ctx.who, &print).await? {
            // A download can't be handed over later, so the yes waits for the agent to call again.
            Some(r) => { request = Some(r.request); parts.extensions.insert(Gated { ctx: with(ctx, r), at: Instant::now() }); }
            None => {
                let body = (is_json && !bytes.is_empty()).then(|| String::from_utf8_lossy(bytes).to_string());
                let (id, v) = requests::ask(app, &ctx.who, method, full, value, body, &asks, &print, is_json || bytes.is_empty()).await?;
                note(app, &ctx.who, done("asked", StatusCode::ACCEPTED, v["approval"]["summary"].as_str().map(Into::into), Some(id))).await?;
                return Ok((StatusCode::ACCEPTED, Json(v)).into_response());
            }
        }
    }
    let res = next.run(Request::from_parts(parts, body)).await;
    if res.status().is_success() { note(app, &ctx.who, done("ok", res.status(), None, request)).await?; return Ok(res); }
    let (p, b) = res.into_parts(); let b = to_bytes(b, 1 << 20).await.unwrap_or_default(); let v: Value = serde_json::from_slice(&b).unwrap_or_default(); let (code, why) = (v["error"]["code"].as_str(), v["error"]["message"].as_str().map(String::from));
    // It turned out to do something that needs a yes. Nothing was kept; now it asks.
    if code == Some("needs_approval") && g.approved.is_none() && request.is_none() && let Some(act) = v["error"]["field"].as_str().and_then(|a| core::ACTS.iter().map(|x| x.0).find(|x| *x == a)) {
        let body = (is_json && !bytes.is_empty()).then(|| String::from_utf8_lossy(bytes).to_string());
        let (id, v) = requests::ask(app, &ctx.who, method, full, value, body, &[act], &print, is_json || bytes.is_empty()).await?;
        note(app, &ctx.who, done("asked", StatusCode::ACCEPTED, v["approval"]["summary"].as_str().map(Into::into), Some(id))).await?;
        return Ok((StatusCode::ACCEPTED, Json(v)).into_response());
    }
    note(app, &ctx.who, done(if matches!(code, Some("agent_not_allowed" | "daily_limit" | "needs_approval")) { "refused" } else { "failed" }, p.status, why, request)).await?;
    Ok(Response::from_parts(p, Body::from(b)))
}
fn with(ctx: &Ctx, a: Approved) -> Ctx { let mut c = ctx.clone(); if let Some(g) = &mut c.who.agent { Arc::make_mut(g).approved = Some(a); } c }
/// An assistant asks for what its limits don't cover, where another agent is refused.
fn reach(r: &Rules, n: &Need) -> Verdict {
    let v = r.judge(n); if !matches!(v, Verdict::No(_)) { return v; } let short = n.areas.iter().any(|(a, l)| !r.has(a, *l));
    match r.lifted().judge(n) { Verdict::No(_) => v, Verdict::Yes => Verdict::Ask(vec![core::CHANGE]), Verdict::Ask(mut a) => { if short { a.insert(0, core::CHANGE); } Verdict::Ask(a) } }
}
/// Counts the call, or says that today's are used up.
async fn spend(app: &App, who: &Who, g: &Agent) -> Result<()> {
    let max = g.rules.daily_calls; let mut tx = Tx::begin(&app.pool, Who::system(who.org, "system")).await?;
    sqlx::query("update agents set last_used_at = now() where id = $1 and (last_used_at is null or last_used_at < now() - interval '30 seconds')").bind(g.id).execute(&mut *tx.c).await?;
    let ok = max != Some(0) && sqlx::query(&format!("insert into agent_days (agent_id, day, calls) values ($1, {TODAY}, 1) on conflict (agent_id, day) do update set calls = agent_days.calls + 1 where $2::bigint is null or agent_days.calls < $2")).bind(g.id).bind(max).execute(&mut *tx.c).await?.rows_affected() == 1;
    tx.commit().await?;
    if ok { Ok(()) } else { Err(g.spent(format!("make more than {} calls a day", max.unwrap_or(0)))) }
}
/// Limited to some tools, an agent may make the calls those tools stand for, over whichever door.
fn listed(g: &Agent, method: &str, path: &str) -> bool {
    let Some(list) = &g.rules.tools else { return true };
    let fits = |t: &Tool| { let (a, b): (Vec<&str>, Vec<&str>) = (t.path.split('/').collect(), path.split('/').collect()); t.method == method && a.len() == b.len() && a.iter().zip(&b).all(|(p, s)| p.starts_with('{') || p == s) };
    list.iter().any(|n| n == "call_api") || tools::TOOLS.iter().any(|t| (list.iter().any(|n| n == t.name) || ALWAYS.contains(&t.name)) && fits(t))
}
