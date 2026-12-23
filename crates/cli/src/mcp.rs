//! `keystead mcp`: carries Model Context Protocol messages between an agent's pipes and the server's endpoint.
//! The server does the work, so tools, permissions and protocol versions are the same either way.
use crate::client::Client;
use base64::Engine;
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::{io::{AsyncBufReadExt, AsyncWriteExt, BufReader}, sync::{Mutex, Semaphore}, task::JoinSet};

pub async fn serve(c: Client) {
    let (c, out, slots) = (Arc::new(c), Arc::new(Mutex::new(tokio::io::stdout())), Arc::new(Semaphore::new(8)));
    let mut lines = BufReader::new(tokio::io::stdin()).lines(); let mut jobs = JoinSet::new();
    loop {
        let line = match lines.next_line().await { Ok(Some(l)) => l, Ok(None) => break, Err(e) => { eprintln!("keystead mcp: {e}"); break } }; if line.trim().is_empty() { continue; }
        while jobs.try_join_next().is_some() {}
        // Several calls may be in flight; replies carry ids, so order doesn't matter.
        let Ok(slot) = slots.clone().acquire_owned().await else { break }; let (c, out) = (c.clone(), out.clone());
        jobs.spawn(async move { let _slot = slot; if let Some(r) = forward(&c, &line).await { let mut o = out.lock().await; let _ = o.write_all(format!("{r}\n").as_bytes()).await; let _ = o.flush().await; } });
    }
    while jobs.join_next().await.is_some() {}
}
/// A header may hold plain visible ASCII; anything else travels encoded.
fn header(s: &str) -> String { if s.bytes().all(|b| b.is_ascii_graphic()) && !s.starts_with("=?") { s.into() } else { format!("=?base64?{}?=", base64::engine::general_purpose::STANDARD.encode(s)) } }

async fn forward(c: &Client, line: &str) -> Option<Value> {
    let error = |id: Value, code: i64, m: &str| json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": m}});
    let Ok(m) = serde_json::from_str::<Value>(line) else { return Some(error(Value::Null, -32700, "Not valid JSON")) };
    let id = m.get("id").cloned(); let mut r = c.request(reqwest::Method::POST, "/mcp").json(&m);
    if let Some(v) = m["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"].as_str() {
        r = r.header("mcp-protocol-version", header(v)); if let Some(x) = m["method"].as_str() { r = r.header("mcp-method", header(x)); }
        if let Some(n) = m["params"]["name"].as_str().or(m["params"]["uri"].as_str()) { r = r.header("mcp-name", header(n)); }
    }
    let answer: Result<Option<Value>, String> = async {
        let res = r.send().await.map_err(|e| crate::client::offline(&c.url, &e).message().to_string())?; let st = res.status(); let b = res.bytes().await.map_err(|_| "The connection broke".to_string())?; if b.is_empty() && st.is_success() { return Ok(None); }
        let v: Value = serde_json::from_slice(&b).map_err(|_| format!("The server answered {st}"))?;
        // Refusals from outside the protocol (expired token, no access) have the API's shape.
        if v["jsonrpc"] == "2.0" || v.is_array() { Ok(Some(v)) } else { Err(v["error"]["message"].as_str().map(String::from).unwrap_or_else(|| format!("The server answered {st}"))) }
    }.await;
    match answer { Ok(v) => v, Err(e) => { eprintln!("keystead mcp: {e}"); id.map(|i| error(i, -32603, &e)) } }
}
