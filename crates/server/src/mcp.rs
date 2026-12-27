//! Model Context Protocol over streamable HTTP at `POST /api/v1/mcp`: stateless, one JSON reply per request.
//!
//! Tools come from `keystead_core::tools`. Running one re-enters the API router with the caller's own
//! credentials, so an agent can do exactly what its token can do over REST, no more.
//!
//! Serves both protocol eras: the `initialize` handshake (2025-03-26 … 2025-11-25) and per-request
//! metadata (2026-07-28).
use crate::{ctx::{App, Ctx}, error::{Error, Result}};
use axum::{Json, Router, body::{Body, Bytes, to_bytes}, extract::{DefaultBodyLimit, FromRef, State}, http::{HeaderMap, HeaderName, Method, Request, StatusCode, header}, response::{IntoResponse, Response}, routing::post};
use base64::Engine;
use keystead_core::tools::{self, Effect};
use serde_json::{Value, json};
use tower::ServiceExt;

const MODERN: &str = "2026-07-28";
const LEGACY: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];
const META: &str = "io.modelcontextprotocol/";
/// Larger results would flood a model's context; the error says how to narrow them.
const MAX_RESULT: usize = 400_000;
const INSTRUCTIONS: &str = "Keystead runs an organisation's work and business: boards and items, CRM, projects, time, quotes, invoices and reporting on one connected data model. Start with whoami and search. Read get_board before touching items (cells use column keys and option ids) and get_schema before touching records. For a question about the data call find_context first: it names the right tables, metrics and rules. Prefer query_data or run_report to listing rows and counting; ask for evidence and cite its definition, count and records, and use traverse_graph to show how records are connected. If the data doesn't answer it, say so. Tables whose reference starts with `outside:` are kept in other systems and only described here: say that there is no live data from them, and never give or guess a figure from them. Destructive tools change or remove existing data; confirm bulk changes and anything sent outside the organisation with the user. What no tool covers, find_api and call_api do. If a call answers that a person has been asked, nothing has happened yet: say so, and look at the request later instead of trying again.";

#[derive(Clone, FromRef)]
struct Mcp { app: App, api: Router }

/// Adds `/mcp` next to `api`, which it calls into. Takes the finished API so it can reach every route, and the gate agents pass.
pub fn attach<L>(app: App, api: Router, gate: L) -> Router
where L: tower::Layer<axum::routing::Route> + Clone + Send + Sync + 'static, L::Service: tower::Service<Request<Body>> + Clone + Send + Sync + 'static, <L::Service as tower::Service<Request<Body>>>::Response: IntoResponse + 'static, <L::Service as tower::Service<Request<Body>>>::Error: Into<std::convert::Infallible> + 'static, <L::Service as tower::Service<Request<Body>>>::Future: Send + 'static {
    // Re-entered requests don't pass the outer layers, so the body limit is applied again here.
    let inner = api.clone().layer(DefaultBodyLimit::max(50 * 1024 * 1024));
    api.merge(Router::new().route("/mcp", post(handle)).with_state(Mcp { app, api: inner }).layer(gate))
}

struct Rpc { code: i64, message: String, data: Value, status: StatusCode }
type R<T> = std::result::Result<T, Rpc>;
fn err<T>(code: i64, message: impl Into<String>) -> R<T> { Err(Rpc { code, message: message.into(), data: Value::Null, status: StatusCode::OK }) }

async fn handle(State(s): State<Mcp>, ctx: Ctx, headers: HeaderMap, body: Bytes) -> Result<Response> {
    if let Some(o) = headers.get(header::ORIGIN) && !allowed_origin(o.to_str().unwrap_or(""), &ctx.app.cfg.public_url) { return Err(Error::Forbidden("This origin can't use the MCP endpoint".into())); }
    let Ok(msg) = serde_json::from_slice::<Value>(&body) else { return Ok((StatusCode::BAD_REQUEST, Json(error(Value::Null, -32700, "Request body is not valid JSON", Value::Null))).into_response()) };
    let version = headers.get("mcp-protocol-version").and_then(|v| v.to_str().ok());
    match msg {
        // Batches existed only in 2025-03-26, which had no version header.
        Value::Array(a) if version.is_none_or(|v| v == "2025-03-26") && !a.is_empty() && a.len() <= 50 => {
            let mut out = vec![];
            for m in a { if let Some((_, v)) = message(&s, &ctx, &headers, m).await { out.push(v); } }
            Ok(if out.is_empty() { StatusCode::ACCEPTED.into_response() } else { Json(out).into_response() })
        }
        Value::Object(_) => Ok(match message(&s, &ctx, &headers, msg).await { Some((st, v)) => (st, Json(v)).into_response(), None => StatusCode::ACCEPTED.into_response() }),
        _ => Ok((StatusCode::BAD_REQUEST, Json(error(Value::Null, -32600, "Send one JSON-RPC message", Value::Null))).into_response()),
    }
}

/// Browsers send Origin; accept only our own site (any port on loopback in development).
fn allowed_origin(origin: &str, public: &str) -> bool {
    let (Ok(o), Ok(p)) = (reqwest::Url::parse(origin), reqwest::Url::parse(public)) else { return false };
    let local = |u: &reqwest::Url| matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    o.origin() == p.origin() || (local(&o) && local(&p))
}
fn error(id: Value, code: i64, message: &str, data: Value) -> Value { let mut e = json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}); if !data.is_null() { e["error"]["data"] = data; } e }

/// `None` for notifications and responses, which get no reply.
async fn message(s: &Mcp, ctx: &Ctx, headers: &HeaderMap, m: Value) -> Option<(StatusCode, Value)> {
    let id = m.get("id").cloned().unwrap_or_default();
    let Some(method) = m.get("method").and_then(Value::as_str) else {
        if m.get("result").is_some() || m.get("error").is_some() { return None; }
        return Some((StatusCode::BAD_REQUEST, error(id, -32600, "Missing method", Value::Null)));
    };
    m.get("id")?;
    let params = m.get("params").cloned().unwrap_or_else(|| json!({}));
    let modern = match era(headers, method, &params) { Ok(x) => x, Err(e) => return Some((e.status, error(id, e.code, &e.message, e.data))) };
    Some(match dispatch(s, ctx, headers, method, &params, modern).await {
        Ok(mut r) => {
            if modern { r["resultType"] = "complete".into(); r["_meta"][format!("{META}serverInfo")] = server_info(); }
            (StatusCode::OK, json!({"jsonrpc": "2.0", "id": id, "result": r}))
        }
        Err(e) => (if modern && e.code == -32601 { StatusCode::NOT_FOUND } else { e.status }, error(id, e.code, &e.message, e.data)),
    })
}

/// True when the request carries per-request metadata. Checks the version and that mirrored headers agree with the body.
fn era(headers: &HeaderMap, method: &str, params: &Value) -> R<bool> {
    let get = |n: &str| headers.get(n).and_then(|v| v.to_str().ok()).map(|v| match v.strip_prefix("=?base64?").and_then(|x| x.strip_suffix("?=")) {
        Some(b) => base64::engine::general_purpose::STANDARD.decode(b).ok().and_then(|b| String::from_utf8(b).ok()).unwrap_or_default(), None => v.trim().to_string() });
    let declared = params["_meta"][format!("{META}protocolVersion")].as_str();
    let header = get("mcp-protocol-version");
    let reject = |code, message: String, data| Err(Rpc { code, message, data, status: StatusCode::BAD_REQUEST });
    let Some(v) = declared else {
        return match header.as_deref() { None => Ok(false), Some(h) if LEGACY.contains(&h) => Ok(false), Some(MODERN) => reject(-32020, format!("Header mismatch: _meta.{META}protocolVersion is missing"), Value::Null), Some(h) => reject(-32022, "Unsupported protocol version".into(), json!({"supported": supported(), "requested": h})) };
    };
    if header.as_deref() != Some(v) { return reject(-32020, "Header mismatch: MCP-Protocol-Version must equal the version in _meta".into(), Value::Null); }
    if v != MODERN { return reject(-32022, "Unsupported protocol version".into(), json!({"supported": supported(), "requested": v})); }
    if get("mcp-method").as_deref() != Some(method) { return reject(-32020, "Header mismatch: Mcp-Method must equal the method".into(), Value::Null); }
    let name = match method { "tools/call" | "prompts/get" => params["name"].as_str(), "resources/read" => params["uri"].as_str(), _ => return Ok(true) };
    if get("mcp-name").as_deref() != name { return reject(-32020, "Header mismatch: Mcp-Name must equal the name or uri".into(), Value::Null); }
    Ok(true)
}
fn supported() -> Vec<&'static str> { std::iter::once(MODERN).chain(LEGACY).collect() }
fn server_info() -> Value { json!({"name": "keystead", "title": "Keystead", "version": env!("CARGO_PKG_VERSION")}) }

async fn dispatch(s: &Mcp, ctx: &Ctx, headers: &HeaderMap, method: &str, p: &Value, modern: bool) -> R<Value> {
    let caps = json!({"tools": {}, "resources": {}, "prompts": {}});
    // Lists are the same for everyone and change only with a release.
    let cached = |mut v: Value, private: bool| { if modern { v["ttlMs"] = if private { 0 } else { 3_600_000 }.into(); v["cacheScope"] = if private { "private" } else { "public" }.into(); } v };
    Ok(match method {
        "initialize" if !modern => {
            let asked = p["protocolVersion"].as_str().unwrap_or_default();
            json!({"protocolVersion": LEGACY.iter().find(|v| **v == asked).unwrap_or(&LEGACY[0]), "capabilities": caps, "serverInfo": server_info(), "instructions": INSTRUCTIONS})
        }
        "ping" if !modern => json!({}),
        "server/discover" if modern => cached(json!({"supportedVersions": supported(), "capabilities": caps, "instructions": INSTRUCTIONS}), false),
        // An agent is shown what it may use, and that can change from one moment to the next.
        "tools/list" => cached(json!({"tools": crate::agents::tools_for(&ctx.who).into_iter().map(tool).collect::<Vec<_>>()}), ctx.who.agent.is_some()),
        "tools/call" => call_tool(s, headers, p).await?,
        "resources/list" => cached(json!({"resources": [
            {"uri": "keystead://context", "name": "context", "title": "What the data means", "description": "Tables, links, metrics, words and rules of the organisation, as you may see them", "mimeType": "application/json"},
            {"uri": "keystead://ontology", "name": "ontology", "title": "Business ontology", "description": "Object types, synonyms and how they link", "mimeType": "application/json"},
            {"uri": "keystead://schema", "name": "schema", "title": "Record types and fields", "description": "Every record type with its fields and your access", "mimeType": "application/json"}]}), false),
        "resources/templates/list" => cached(json!({"resourceTemplates": [
            {"uriTemplate": "keystead://context/{ref}", "name": "context-table", "title": "One table in full", "description": "Fields, meanings, links, rules and use of a table, e.g. deals", "mimeType": "application/json"},
            {"uriTemplate": "keystead://board/{id}", "name": "board", "title": "Board structure", "description": "Groups, columns and views of a board", "mimeType": "application/json"},
            {"uriTemplate": "keystead://record/{resource}/{id}", "name": "record", "title": "Record", "description": "One record of any type", "mimeType": "application/json"}]}), false),
        "resources/read" => {
            let uri = p["uri"].as_str().unwrap_or_default();
            let parts: Vec<&str> = uri.strip_prefix("keystead://").unwrap_or_default().split('/').collect();
            let safe = parts.iter().all(|x| !x.is_empty() && x.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'));
            let path = match parts[..] { ["context"] => "/context".to_string(), ["context", r] if r.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ':')) => format!("/context/table?ref={r}"), ["ontology"] => "/ontology".to_string(), ["schema"] => "/schema".into(), ["board", id] if safe => format!("/boards/{id}"), ["record", r, id] if safe => format!("/r/{r}/{id}"), _ => return err(if modern { -32602 } else { -32002 }, format!("Unknown resource `{uri}`")) };
            let (st, v) = reenter(s, headers, "GET", &path, None).await?;
            if !st.is_success() { return err(if modern { -32602 } else { -32002 }, explain(&v, st)); }
            cached(json!({"contents": [{"uri": uri, "mimeType": "application/json", "text": v.to_string()}]}), true)
        }
        "prompts/list" => cached(json!({"prompts": PROMPTS.iter().map(|x| json!({"name": x.0, "title": x.1, "description": x.2, "arguments": x.3.iter().map(|a| json!({"name": a.0, "description": a.1, "required": a.2})).collect::<Vec<_>>()})).collect::<Vec<_>>()}), false),
        "prompts/get" => {
            let name = p["name"].as_str().unwrap_or_default();
            let Some(x) = PROMPTS.iter().find(|x| x.0 == name) else { return err(-32602, format!("Unknown prompt `{name}`")) };
            let mut text = x.4.to_string();
            for (a, _, required) in x.3 {
                let v = p["arguments"][a].as_str().unwrap_or_default();
                if v.is_empty() && *required { return err(-32602, format!("Missing argument `{a}`")); }
                text = text.replace(&format!("{{{a}}}"), if v.is_empty() { "(not given)" } else { v });
            }
            json!({"description": x.2, "messages": [{"role": "user", "content": {"type": "text", "text": text}}]})
        }
        m => return err(-32601, format!("Method not found: {m}")),
    })
}

fn tool(t: &tools::Tool) -> Value {
    json!({"name": t.name, "title": t.title, "description": t.description, "inputSchema": t.input_schema(),
        "annotations": {"title": t.title, "readOnlyHint": t.effect == Effect::Read, "destructiveHint": t.effect == Effect::Destructive, "idempotentHint": t.idempotent, "openWorldHint": t.confirms()}})
}

async fn call_tool(s: &Mcp, headers: &HeaderMap, p: &Value) -> R<Value> {
    let name = p["name"].as_str().unwrap_or_default();
    let Some(t) = tools::get(name) else { return err(-32602, format!("Unknown tool `{name}`")) };
    // Mistakes a model can fix are tool errors, which it sees, not protocol errors, which it may not.
    let failed = |m: String| json!({"content": [{"type": "text", "text": m}], "isError": true});
    let call = match t.call(&p["arguments"]) { Ok(c) => c, Err(m) => return Ok(failed(m)) };
    let (st, v) = reenter(s, headers, call.method, &call.path, call.body).await?;
    if !st.is_success() { return Ok(failed(explain(&v, st))); }
    // Not an error and not done either: a person has been asked.
    if st == StatusCode::ACCEPTED && !v["approval"].is_null() { return Ok(json!({"content": [{"type": "text", "text": format!("{} Request {}; look with get_agent_request.", v["message"].as_str().unwrap_or("Nothing has happened yet."), v["approval"]["id"].as_str().unwrap_or(""))}], "structuredContent": v, "isError": false})); }
    let v = if v.is_null() { json!({"ok": true}) } else { v };
    let text = v.to_string();
    if text.len() > MAX_RESULT { return Ok(failed(format!("The result is too large ({} KB). Narrow it with a filter, a smaller limit or an offset.", text.len() / 1024))); }
    Ok(json!({"content": [{"type": "text", "text": text}], "structuredContent": if v.is_object() { v } else { json!({"result": v}) }, "isError": false}))
}
fn explain(v: &Value, st: StatusCode) -> String {
    let e = &v["error"]; let m = e["message"].as_str().map(String::from).unwrap_or_else(|| format!("The request failed ({st})"));
    match e["field"].as_str() { Some(f) => format!("{m} (field: {f})"), None => m }
}

async fn reenter(s: &Mcp, headers: &HeaderMap, method: &str, path: &str, body: Option<Value>) -> R<(StatusCode, Value)> {
    let internal = |e: String| Rpc { code: -32603, message: e, data: Value::Null, status: StatusCode::OK };
    let mut r = Request::builder().method(Method::from_bytes(method.as_bytes()).map_err(|e| internal(e.to_string()))?).uri(path);
    for h in [header::AUTHORIZATION, header::COOKIE, HeaderName::from_static("x-keystead"), HeaderName::from_static("x-forwarded-for"), HeaderName::from_static("x-proxy-secret"), header::USER_AGENT] { for v in headers.get_all(&h) { r = r.header(&h, v); } }
    let body = match body { Some(b) => { r = r.header(header::CONTENT_TYPE, "application/json"); Body::from(b.to_string()) } None => Body::empty() };
    let mut r = r.body(body).map_err(|e| internal(e.to_string()))?;
    // The inner request comes from wherever this one did.
    if let Some(p) = crate::security::peer() { r.extensions_mut().insert(p); }
    let res = crate::security::as_agent(s.api.clone().oneshot(r)).await.map_err(|e| internal(e.to_string()))?;
    let st = res.status();
    let bytes = to_bytes(res.into_body(), 50 * 1024 * 1024).await.map_err(|_| internal("The result is too large".into()))?;
    Ok((st, serde_json::from_slice(&bytes).unwrap_or_else(|_| if bytes.is_empty() { Value::Null } else { json!({"error": {"message": String::from_utf8_lossy(&bytes)}}) })))
}

/// (name, title, description, arguments (name, description, required), text)
type Prompt = (&'static str, &'static str, &'static str, &'static [(&'static str, &'static str, bool)], &'static str);
const PROMPTS: &[Prompt] = &[
    ("weekly_review", "Weekly review", "What moved, what slipped and what needs a decision this week", &[],
        "Review my week in Keystead. Use my_work for overdue and upcoming items, list_notifications for anything waiting on me and get_activity on the boards involved. Report: what was finished, what slipped and why, what is due next week, and the two or three decisions I need to make. Don't change anything."),
    ("project_health", "Project health check", "Schedule, budget and risk for one project", &[("project", "Project name or id", true)],
        "Assess the project {project}. Find it with search, then use get_record, get_project_financials, traverse_graph and its board's items. Cover schedule (late and blocked work), budget (used against progress, margin), people (who is overbooked, via get_planner) and open risks. End with an overall rating and the single most useful next action. Don't change anything."),
    ("chase_invoices", "Chase unpaid invoices", "Who owes what, with a drafted reminder for each", &[("days_overdue", "Only invoices at least this many days late", false)],
        "Run the receivables-aging report and list invoices that are overdue by at least {days_overdue} days (any number if not given). For each, give company, amount, days late and contact, and draft a short polite reminder in the right tone for how late it is. Don't send anything; ask me which to send."),
    ("plan_work", "Break work into a plan", "Turn a goal into items on a board", &[("goal", "What should be achieved", true), ("board", "Board name or id", true)],
        "Plan this goal: {goal}. Read the board {board} with get_board and query_items to match its groups, columns and conventions. Propose items with owners, dates and dependencies, checking capacity with get_planner. Show me the plan as a table first. After I agree, create it with create_item."),
];
