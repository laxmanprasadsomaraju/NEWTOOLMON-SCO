//! A model provider that says what a test tells it to, in both interfaces, and remembers what it was sent.
#![allow(dead_code)]
use axum::{Json, body::Body, http::{HeaderMap, StatusCode, Uri}, response::{IntoResponse, Response}};
use serde_json::{Value, json};
use std::{collections::VecDeque, sync::{Arc, Mutex}, time::Duration};

#[derive(Clone)] pub enum Do { Say(String), Call(Vec<(&'static str, Value)>), /** Text, then calls that use what came back before. */ Fail(u16, Value), /** A word every so many milliseconds. */ Slowly(String, u64), Refuse, TooLong(String) }
pub fn say(s: &str) -> Do { Do::Say(s.into()) }
pub fn call(name: &'static str, args: Value) -> Do { Do::Call(vec![(name, args)]) }
#[derive(Clone, Default)] pub struct Ai { pub url: String, pub plan: Arc<Mutex<VecDeque<Do>>>, pub got: Arc<Mutex<Vec<(String, HeaderMap, Value)>>> }
impl Ai {
    pub fn plan(&self, l: impl IntoIterator<Item = Do>) { *self.plan.lock().unwrap() = l.into_iter().collect(); }
    pub fn sent(&self) -> Vec<Value> { self.got.lock().unwrap().iter().filter(|g| g.0 != "/v1/models").map(|g| g.2.clone()).collect() }
    pub fn all(&self) -> String { self.got.lock().unwrap().iter().map(|g| g.2.to_string()).collect::<Vec<_>>().join("\n") }
    pub fn clear(&self) { self.got.lock().unwrap().clear(); }
}
pub async fn ai() -> Ai {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap(); let me = Ai { url: format!("http://127.0.0.1:{}", l.local_addr().unwrap().port()), ..Default::default() }; let it = me.clone();
    let app = axum::Router::new().fallback(move |u: Uri, h: HeaderMap, b: axum::body::Bytes| { let me = it.clone(); async move { answer(me, u, h, b).await } }); tokio::spawn(async move { axum::serve(l, app).await.unwrap() }); me
}
async fn answer(me: Ai, u: Uri, h: HeaderMap, b: axum::body::Bytes) -> Response {
    let v: Value = serde_json::from_slice(&b).unwrap_or_default(); me.got.lock().unwrap().push((u.path().into(), h.clone(), v.clone()));
    let key = h.get("authorization").and_then(|k| k.to_str().ok()).unwrap_or(""); if key.contains("wrong") { return (StatusCode::UNAUTHORIZED, Json(json!({"type": "error", "error": {"type": "authentication_error", "code": "invalid_api_key", "message": format!("Incorrect key provided: {key}")}}))).into_response(); }
    let ours = u.path().ends_with("/messages") || h.contains_key("anthropic-version");
    if u.path().ends_with("/models") {
        return Json(if ours { json!({"data": [{"type": "model", "id": "claude-opus-5-6", "display_name": "Opus", "created_at": "2026-01-01T00:00:00Z", "lifecycle": "active", "max_input_tokens": 1000000, "max_tokens": 128000}], "has_more": false, "first_id": "a", "last_id": "a"}) } else { json!({"object": "list", "data": [{"id": "small", "object": "model"}, {"id": "embed", "capabilities": {"completion_chat": false}}]}) }).into_response();
    }
    let next = me.plan.lock().unwrap().pop_front().unwrap_or(Do::Say("OK".into()));
    if let Do::Fail(s, v) = next { return (StatusCode::from_u16(s).unwrap(), Json(v)).into_response(); }
    let (words, calls, stop, wait) = match next { Do::Say(s) => (s, vec![], "end", 0), Do::Slowly(s, ms) => (s, vec![], "end", ms), Do::Call(c) => ("Let me look.".into(), c, "tools", 0), Do::Refuse => (String::new(), vec![], "refusal", 0), Do::TooLong(s) => (s, vec![], "long", 0), Do::Fail(..) => unreachable!() };
    let mut out: Vec<(String, u64)> = vec![]; let n = me.got.lock().unwrap().len(); let pieces: Vec<String> = words.split_inclusive(' ').map(String::from).collect();
    if ours {
        let mut ev = |v: Value, ms: u64| out.push((format!("event: {}\ndata: {v}\n\n", v["type"].as_str().unwrap()), ms));
        ev(json!({"type": "message_start", "message": {"id": format!("msg_{n}"), "type": "message", "role": "assistant", "model": v["model"], "content": [], "stop_reason": null, "stop_sequence": null, "usage": {"input_tokens": 1000, "output_tokens": 1, "cache_read_input_tokens": 500, "cache_creation_input_tokens": 0}}}), 0);
        let mut i = 0; if !words.is_empty() { ev(json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}), 0); for p in pieces { ev(json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": p}}), wait); } ev(json!({"type": "content_block_stop", "index": 0}), 0); i = 1; }
        for (k, (name, args)) in calls.iter().enumerate() { let j = i + k; ev(json!({"type": "content_block_start", "index": j, "content_block": {"type": "tool_use", "id": format!("toolu_{n}_{k}"), "name": name, "input": {}}}), 0); ev(json!({"type": "content_block_delta", "index": j, "delta": {"type": "input_json_delta", "partial_json": args.to_string()}}), 0); ev(json!({"type": "content_block_stop", "index": j}), 0); }
        ev(json!({"type": "message_delta", "delta": {"stop_reason": match stop { "end" => "end_turn", "tools" => "tool_use", "long" => "max_tokens", s => s }, "stop_sequence": null}, "usage": {"output_tokens": 100}}), 0); ev(json!({"type": "message_stop"}), 0);
    } else {
        let mut ev = |v: Value, ms: u64| out.push((format!("data: {v}\n\n"), ms)); let chunk = |d: Value, f: Value| json!({"id": "c", "object": "chat.completion.chunk", "model": v["model"], "choices": [{"index": 0, "delta": d, "finish_reason": f}]});
        for p in pieces { ev(chunk(json!({"content": p}), Value::Null), wait); }
        for (k, (name, args)) in calls.iter().enumerate() { let a = args.to_string(); let (x, y) = a.split_at(a.len() / 2); ev(chunk(json!({"tool_calls": [{"index": k, "id": format!("call_{n}_{k}"), "type": "function", "function": {"name": name, "arguments": x}}]}), Value::Null), 0); ev(chunk(json!({"tool_calls": [{"index": k, "function": {"arguments": y}}]}), Value::Null), 0); }
        ev(chunk(json!({}), match stop { "end" => "stop", "tools" => "tool_calls", "long" => "length", _ => "content_filter" }.into()), 0);
        if v["stream_options"]["include_usage"] == true { ev(json!({"id": "c", "choices": [], "usage": {"prompt_tokens": 1500, "completion_tokens": 100, "prompt_tokens_details": {"cached_tokens": 500}}}), 0); } out.push(("data: [DONE]\n\n".into(), 0));
    }
    let s = futures::stream::unfold(out.into_iter(), |mut l| async move { let (t, ms) = l.next()?; if ms > 0 { tokio::time::sleep(Duration::from_millis(ms)).await; } Some((Ok::<_, std::io::Error>(t), l)) });
    ([("content-type", "text/event-stream")], Body::from_stream(s)).into_response()
}
