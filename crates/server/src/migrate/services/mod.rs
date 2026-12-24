//! Live imports from other tools' public APIs. Each service turns its records into tables; this file holds what they
//! share: the source list, pinned hosts, retries and paging limits. Credentials live in [`Client`] only, in memory.
pub mod asana; mod clickup; mod monday; mod scoro;

use super::Stage;
use crate::{ctx::App, error::{Error, Result, bad, field}};
use reqwest::{RequestBuilder, Response, StatusCode};
use serde_json::{Map, Value, json};
use std::{collections::HashMap, sync::{Arc, LazyLock, Mutex}, time::Duration};
use uuid::Uuid;

const MAX_RESPONSE: usize = 50 * 1024 * 1024;

pub fn sources() -> Vec<Value> {
    let file = |key: &str, label: &str, accept: &str, help: &str| json!({"key": key, "label": label, "kind": "file", "accept": accept, "help": help, "description": help});
    let api = |key: &str, label: &str, help: &str, fields: Value| json!({"key": key, "label": label, "kind": "api", "help": help, "description": help, "fields": fields});
    let secret = |name: &str, label: &str, help: &str| json!({"name": name, "label": label, "type": "password", "required": true, "help": help});
    let text = |name: &str, label: &str, help: &str| json!({"name": name, "label": label, "type": "text", "required": true, "help": help});
    let mut all = vec![
        file("csv", "CSV", ".csv,.tsv,.txt", "Any table with a header row"), file("xlsx", "Excel", ".xlsx", "Every sheet becomes a table"), file("json", "JSON", ".json", "A list of records"),
        file("trello", "Trello", ".json", "Board menu → Print, export and share → Export as JSON"), file("jira", "Jira", ".csv", "Issue navigator → Export → CSV (all fields)"), file("notion", "Notion", ".csv", "Database menu → Export → CSV"),
        api("monday", "monday.com", "Boards, groups, columns, items, subitems, updates and files", json!([secret("token", "API token", "Profile picture → Developers → API access tokens")])),
        file("monday_excel", "monday.com (Excel export)", ".xlsx", "Board menu → Export board to Excel"),
        api("clickup", "ClickUp", "Lists, tasks, subtasks, custom fields, comments and time", json!([secret("token", "Personal API token", "Settings → Apps → API token, starts with pk_")])),
        file("clickup_csv", "ClickUp (CSV export)", ".csv", "List view → Export"),
        api("asana", "Asana", "Projects, sections, tasks, subtasks, custom fields and comments", json!([secret("token", "Personal access token", "My settings → Apps → Developer apps")])),
        file("asana_file", "Asana (CSV or JSON export)", ".csv,.json", "Project menu → Export/Print"),
        api("scoro", "Scoro", "Companies, contacts, products, projects, tasks, quotes, invoices and time entries", json!([text("subdomain", "Site name", "The part before .scoro.com"), text("company_account_id", "Company account ID", "Settings → External connections → API"), secret("api_key", "API key", "On the same page")])),
    ];
    // Which services hand over their files as well.
    for s in &mut all { if s["kind"] == "api" { s["files"] = (s["key"] == "monday").into(); } }
    all
}

enum Service { Monday, Clickup, Asana, Scoro }
pub struct Client { http: reqwest::Client, service: Service, base: String, creds: Map<String, Value>, comments: bool, files: bool }

/// Connections of imports that still have files to copy. Copying starts only after the person has confirmed, and credentials
/// are never stored, so they wait in memory and are dropped after [`HOLD`] or a restart, whichever comes first.
static HELD: LazyLock<Mutex<HashMap<Uuid, Arc<Client>>>> = LazyLock::new(Default::default);
const HOLD: Duration = Duration::from_secs(2 * 3600);
fn held_map() -> std::sync::MutexGuard<'static, HashMap<Uuid, Arc<Client>>> { HELD.lock().unwrap_or_else(|e| e.into_inner()) }
pub fn hold(job: Uuid, c: Client) { held_map().insert(job, Arc::new(c)); tokio::spawn(async move { tokio::time::sleep(HOLD).await; release(job); }); }
pub fn held(job: Uuid) -> Option<Arc<Client>> { held_map().get(&job).cloned() }
pub fn release(job: Uuid) { held_map().remove(&job); }

/// Checks credentials' shape and pins the host. Only tests and development may point a service at a local address.
pub fn client(app: &App, source: &str, creds: &Map<String, Value>, opts: &Map<String, Value>) -> Result<Client> {
    let need = |k: &str| match creds.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty() && s.len() < 2000 && s.bytes().all(|b| b.is_ascii_graphic())) { Some(s) => Ok(s.to_string()), None => field(k, "This is missing or contains characters it can't have") };
    let (service, base) = match source {
        "monday" => { need("token")?; (Service::Monday, "https://api.monday.com".into()) }
        "clickup" => { need("token")?; (Service::Clickup, "https://api.clickup.com".into()) }
        "asana" => { need("token")?; (Service::Asana, "https://app.asana.com".into()) }
        "scoro" => {
            need("api_key")?; need("company_account_id")?; let s = need("subdomain")?; let s = s.trim_start_matches("https://").split('.').next().unwrap_or_default().to_lowercase();
            if s.is_empty() || !s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') { return field("subdomain", "Enter just the part before .scoro.com"); }
            (Service::Scoro, format!("https://{s}.scoro.com"))
        }
        _ => return field("source", "Unknown source. GET /import/sources lists them."),
    };
    let local = opts.get("base_url").and_then(Value::as_str).filter(|_| app.cfg.allow_private_egress).filter(|u| reqwest::Url::parse(u).is_ok_and(|u| u.host_str() == Some("127.0.0.1")));
    let creds = creds.iter().filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.trim().into()))).collect();
    Ok(Client { http: app.http.clone(), service, base: local.map(Into::into).unwrap_or(base), creds, comments: opts.get("include_comments") != Some(&Value::Bool(false)), files: opts.get("include_files") != Some(&Value::Bool(false)) })
}

impl Client {
    pub async fn pull(&self, st: &mut Stage) -> Result<()> {
        match self.service { Service::Monday => monday::pull(self, st).await, Service::Clickup => clickup::pull(self, st).await, Service::Asana => asana::pull(self, st).await, Service::Scoro => scoro::pull(self, st).await }
    }
    /// Fresh addresses for attachments, by their id. Ones the service no longer has are missing.
    pub async fn file_links(&self, ids: &[&str]) -> Result<HashMap<String, String>> {
        match self.service { Service::Monday => monday::file_links(self, ids).await, _ => Ok(HashMap::new()) }
    }
    fn cred(&self, k: &str) -> &str { self.creds.get(k).and_then(Value::as_str).unwrap_or_default() }

    /// Sends a request, waiting out rate limits and brief outages. `build` is called again for every attempt.
    async fn send(&self, build: impl Fn() -> RequestBuilder) -> Result<Value> {
        let mut last = String::new();
        for attempt in 0..8u32 {
            let backoff = Duration::from_millis(500 * 2u64.pow(attempt.min(6)));
            let res = match build().send().await { Ok(r) => r, Err(e) => { last = if e.is_timeout() { "it took too long to answer".into() } else { "it can't be reached".into() }; tokio::time::sleep(backoff).await; continue; } };
            let (status, wait) = (res.status(), wait_hint(&res));
            let body = match read(res).await { Ok(b) => b, Err(e) => { last = e; tokio::time::sleep(backoff).await; continue; } };
            let v: Value = serde_json::from_slice(&body).unwrap_or_default();
            // GraphQL services report limits inside a 200 or 4xx body.
            let hint = v["errors"][0]["extensions"]["retry_in_seconds"].as_u64().or(v["error_data"]["retry_in_seconds"].as_u64()).map(Duration::from_secs);
            // Waiting doesn't help a request that is too big; the caller has to ask for less.
            if too_heavy(&v) { return Ok(v); }
            if hint.is_some_and(|h| h > Duration::from_secs(600)) { return bad(format!("The service allows no more requests for now{}. Try again in {} hours, or use an export file.", self.reason(&v), hint.map_or(1, |h| h.as_secs().div_ceil(3600)))); }
            if status == StatusCode::TOO_MANY_REQUESTS || hint.is_some() { last = "it is limiting requests".into(); tokio::time::sleep(hint.or(wait).unwrap_or(backoff).min(Duration::from_secs(120))).await; continue; }
            if status.is_server_error() { last = format!("it answered {status}"); tokio::time::sleep(backoff).await; continue; }
            if matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) { return Err(Error::Field { field: "credentials".into(), message: "The service refused these credentials. Check that they are complete, active and allowed to read this data.".into() }); }
            if !status.is_success() { return bad(format!("The service rejected a request ({status}){}", self.reason(&v))); }
            return Ok(v);
        }
        bad(format!("The import stopped because {last}. Try again later."))
    }
    /// The service's own words, never containing what we sent it.
    fn reason(&self, v: &Value) -> String {
        let m = [&v["errors"][0]["message"], &v["err"], &v["error"], &v["messages"]["error"][0], &v["message"]].into_iter().find_map(Value::as_str).unwrap_or_default();
        let m = self.creds.values().filter_map(Value::as_str).fold(m.to_string(), |m, c| m.replace(c, "•••"));
        if m.is_empty() { String::new() } else { format!(": {}", super::values::short(&m)) }
    }
}
/// Did a GraphQL service refuse because one request asks for too much, rather than because there were too many?
fn too_heavy(v: &Value) -> bool {
    let x = &v["errors"][0]["extensions"]; let n = |k: &str| x[k].as_f64();
    let code = [&x["code"], &v["error_code"]].into_iter().find_map(Value::as_str).unwrap_or_default().to_uppercase();
    code.contains("MAX_COMPLEXITY") || code.contains("MAXCOMPLEXITY") || code.contains("DEPTH") || matches!((n("complexity"), n("complexity_budget_limit").or_else(|| n("maxComplexity"))), (Some(c), Some(l)) if c > l)
}
fn wait_hint(r: &Response) -> Option<Duration> {
    let h = |k: &str| r.headers().get(k).and_then(|v| v.to_str().ok()).and_then(|s| s.trim().parse::<i64>().ok());
    // A reset header is seconds to wait or, when it is that large, a Unix time.
    let s = h("retry-after").or_else(|| h("x-ratelimit-reset").map(|n| if n > 1_000_000_000 { n - chrono::Utc::now().timestamp() } else { n }))?;
    Some(Duration::from_secs(s.clamp(0, 3600) as u64))
}
async fn read(mut r: Response) -> std::result::Result<Vec<u8>, String> {
    let mut out = vec![];
    while let Some(c) = r.chunk().await.map_err(|_| "the connection broke".to_string())? { if out.len() + c.len() > MAX_RESPONSE { return Err("an answer was too large".into()); } out.extend_from_slice(&c); }
    Ok(out)
}

/// Id as text whether the service sends it as a number or a string.
fn id(v: &Value) -> String { match v { Value::String(s) => s.clone(), Value::Number(n) => n.to_string(), _ => String::new() } }
/// A link to a record in the same import, resolved to our id when rows are written.
fn reference(ty: &str, v: &Value) -> Value { let i = id(v); if i.is_empty() || i == "0" { Value::Null } else { json!({"$ref": {"type": ty, "id": i}}) } }
fn references(ty: &str, ids: Vec<String>) -> Value { if ids.is_empty() { Value::Null } else { json!({"$refs": ids.iter().map(|i| json!({"type": ty, "id": i})).collect::<Vec<_>>()}) } }
fn put(m: &mut Map<String, Value>, k: &str, v: Value) { if !super::values::is_blank(&v) { m.insert(k.into(), v); } }
