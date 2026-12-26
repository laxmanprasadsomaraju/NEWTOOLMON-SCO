//! Talking to a model provider. Every request goes through [`crate::egress`], so an address somebody entered can't reach the
//! server's own network. What a provider says about an error is never passed on as it is: it can repeat part of the key.
use crate::{ctx::App, egress::{self, Lane, Req}, error::Error};
use anthropic::{Client, ClientBuilder, error::{ApiErrorKind, CallError, StreamError}, transport::{Body, TransportError, client_fn, http}, types::{messages::{ContentBlock, MessageCreateParams, MessageParam, StopReason}, models::ModelListParams}};
use futures::StreamExt;
use reqwest::Method;
use rust_decimal::Decimal;
use serde_json::{Value, json};
use std::{collections::BTreeMap, time::Duration};

/// Key, name, usual address, whether it can do without a key.
pub const PROVIDERS: &[(&str, &str, &str, bool)] = &[("anthropic", "Anthropic", "https://api.anthropic.com", false), ("openai", "OpenAI", "https://api.openai.com/v1", false), ("mistral", "Mistral", "https://api.mistral.ai/v1", false), ("other", "Another address", "", true)];
/// US dollars per million tokens read, written and read again from the provider's memory. Shown and editable: prices change.
const PRICES: &[(&str, &str, &str, &str)] = &[("claude-opus-5-6", "4", "20", "0.2"), ("claude-opus-5-5", "4", "20", "0.4"), ("claude-sonnet-5-6", "2", "10", "0.1"), ("claude-haiku-5-5", "0.1", "0.5", "0.01"), ("claude-fable-5-2", "8", "40", "0.8"), ("claude-haiku-4-5", "1", "5", "0.1")];
pub fn price(model: &str) -> Option<[Decimal; 3]> { PRICES.iter().find(|p| p.0 == model).map(|p| [p.1, p.2, p.3].map(|x| x.parse().unwrap_or_default())) }

#[derive(Clone, sqlx::FromRow)]
pub struct Connection { pub id: uuid::Uuid, pub user_id: Option<uuid::Uuid>, pub provider: String, pub address: String, /** Sealed. */ pub secret: Option<String>, pub model: String, pub limits: Value, pub price_in: Option<Decimal>, pub price_out: Option<Decimal>, pub price_cached: Option<Decimal>, pub tested: bool }
impl Connection {
    pub const COLS: &str = "id, user_id, provider, address, secret, model, limits, price_in, price_out, price_cached, tested_at is not null as tested";
    pub fn name(&self) -> &'static str { PROVIDERS.iter().find(|p| p.0 == self.provider).map_or("", |p| p.1) }
    pub fn host(&self) -> String { url::Url::parse(&self.address).ok().and_then(|u| u.host_str().map(Into::into)).unwrap_or_default() }
    /// What this much use costs, if a price is known. Writing to the provider's memory costs a quarter more than reading.
    pub fn cost(&self, u: &Usage) -> Option<Decimal> {
        let (i, o) = (self.price_in?, self.price_out?); let c = self.price_cached.unwrap_or(i); let n = |x: i64| Decimal::from(x);
        Some((n(u.input) * i + n(u.stored) * i * Decimal::new(125, 2) + n(u.cached) * c + n(u.output) * o) / Decimal::from(1_000_000))
    }
}
#[derive(Debug, Default, Clone, Copy)] pub struct Usage { pub input: i64, /** Written to the provider's memory. */ pub stored: i64, pub cached: i64, pub output: i64, /** The provider didn't say, so it was worked out from the length. */ pub estimated: bool }
impl Usage { pub fn read(&self) -> i64 { self.input + self.stored + self.cached } }

#[derive(Debug, Clone)] pub struct Call { pub id: String, pub name: String, /** `Err`: what came isn't JSON. */ pub args: Result<Value, String> }
/// One turn of the exchange. `Theirs` goes back exactly as it came.
#[derive(Debug, Clone)] pub enum Turn { Ours(String), Theirs(Value), Results(Vec<(String, String, bool)>) }
#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum Stop { End, Tools, Length, Refused }
#[derive(Debug)] pub struct Reply { pub text: String, pub calls: Vec<Call>, pub stop: Stop, pub usage: Usage, pub raw: Value }
#[derive(Debug, Clone)] pub struct Trouble { pub code: &'static str, pub message: String }
impl From<Trouble> for Error { fn from(t: Trouble) -> Self { Error::Bad(t.message) } }
fn trouble(code: &'static str, m: impl Into<String>) -> Trouble { Trouble { code, message: m.into() } }

pub struct Ask<'a> { pub system: &'a str, pub tools: &'a [Value], pub turns: &'a [Turn], pub max_out: i64, pub time: Duration, /** No more tools: it has to answer now. */ pub last: bool }

/// In words for whoever set the connection up, and for whoever only asked.
fn status(s: u16, code: &str) -> Trouble {
    match (s, code) {
        (_, "context_length_exceeded") => trouble("too_long", "This question needs more text than the model can read at once. Ask about less, or start a new conversation."),
        (_, "insufficient_quota") | (402, _) => trouble("no_credit", "The provider says the credit on this key is used up."),
        (401, _) => trouble("bad_key", "The provider doesn't accept this key."), (403, _) => trouble("bad_key", "The provider says this key may not do that."),
        (404, _) => trouble("not_there", "The provider doesn't know this model or this address."),
        (413, _) => trouble("too_long", "This question needs more text than the provider accepts. Ask about less, or start a new conversation."),
        (429, _) => trouble("busy", "The provider is limiting this key at the moment. Try again in a minute."), (400 | 422, _) => trouble("refused", "The provider couldn't read the request. The model may not support tools."),
        (300..=399, _) => trouble("not_there", "This address sends requests on to another one. Enter that one instead."), (500.., _) => trouble("down", "The provider has a problem at the moment. Try again later."), _ => trouble("odd", "The provider gave an answer that can't be used."),
    }
}
fn gone(e: &Error) -> Trouble { match e { Error::Field { message, .. } | Error::Bad(message) => trouble("not_there", message.clone()), _ => trouble("odd", "The provider couldn't be reached.") } }
fn key(app: &App, c: &Connection) -> Result<Option<String>, Trouble> { c.secret.as_deref().map(|s| crate::sealed::open(app, s)).transpose().map_err(|_| trouble("bad_key", "The stored key can't be read any more. Enter it again.")) }

pub async fn say(app: &App, c: &Connection, a: Ask<'_>, on_text: &mut (dyn FnMut(&str) + Send)) -> Result<Reply, Trouble> { if c.provider == "anthropic" { theirs(app, c, a, on_text).await } else { compatible(app, c, a, on_text).await } }

// ── Anthropic, through its own library ──
fn client(app: &App, c: &Connection, time: Duration) -> Result<Client, Trouble> {
    let app2 = app.clone();
    // Only what the interface needs goes along; the library would also tell the provider about this machine.
    let send = client_fn(move |r: http::Request<Body>, _| { let app = app2.clone(); async move {
        let (p, b) = r.into_parts(); let mut q = Req::new(Method::from_bytes(p.method.as_str().as_bytes()).map_err(TransportError::other)?, p.uri.to_string()); q.lane = Lane::Model; q.timeout = time;
        for (k, v) in &p.headers { let k = k.as_str(); if (matches!(k, "authorization" | "x-api-key" | "content-type" | "accept") || k.starts_with("anthropic-")) && let Ok(v) = v.to_str() { q = q.header(k, v); } }
        q.body = b.as_bytes().filter(|b| !b.is_empty()).map(|b| b.to_vec());
        let res = egress::open(&app, q).await.map_err(|e| { let m = gone(&e).message; TransportError::connect(m) })?;
        let mut out = http::Response::builder().status(res.status().as_u16()); for (k, v) in res.headers() { out = out.header(k.as_str(), v.as_bytes()); }
        out.body(Body::from_stream(res.bytes_stream())).map_err(TransportError::other)
    } });
    ClientBuilder::new().api_key(key(app, c)?.ok_or_else(|| trouble("bad_key", "Enter a key first."))?).base_url(c.address.as_str()).max_retries(1).http_client(send).build().map_err(|_| trouble("not_there", "This address or key can't be used."))
}
fn kind(k: ApiErrorKind) -> Trouble { use ApiErrorKind as K; status(match k { K::Authentication => 401, K::PaymentRequired => 402, K::PermissionDenied => 403, K::NotFound => 404, K::ContentTooLarge => 413, K::RateLimit => 429, K::BadRequest | K::UnprocessableEntity => 400, K::InternalServerError | K::NotImplemented | K::ServiceUnavailable | K::GatewayTimeout | K::Overloaded => 500, _ => 418 }, "") }
fn late() -> Trouble { trouble("late", "The provider took too long to answer.") }
fn lost(e: &(dyn std::error::Error + 'static)) -> Trouble { // What our own address check said, if that is what stopped it.
    let mut at = Some(e); while let Some(x) = at { let m = x.to_string(); if m.starts_with("That address") || m.starts_with("Use an address") || m.starts_with("Couldn't find") { return trouble("not_there", m); } at = x.source(); } trouble("down", "The connection to the provider was lost.") }
fn called(e: CallError) -> Trouble { match &e { CallError::Api(a) => kind(a.kind()), CallError::Timeout(_) => late(), CallError::Connection(c) => lost(c), CallError::Request(r) => lost(r), _ => status(418, "") } }
fn streamed(e: StreamError) -> Trouble { match &e { StreamError::Event(a) => kind(a.kind()), StreamError::Timeout(_) => late(), StreamError::Connection(c) => lost(c), _ => status(418, "") } }

async fn theirs(app: &App, c: &Connection, a: Ask<'_>, on_text: &mut (dyn FnMut(&str) + Send)) -> Result<Reply, Trouble> {
    let official = c.address.trim_end_matches('/') == PROVIDERS[0].2; let out = c.limits["max_out"].as_i64().unwrap_or(a.max_out).min(a.max_out);
    let messages: Vec<Value> = a.turns.iter().map(|t| match t { Turn::Ours(s) => json!({"role": "user", "content": s}), Turn::Theirs(v) => v.clone(), Turn::Results(l) => json!({"role": "user", "content": l.iter().map(|(id, text, bad)| json!({"type": "tool_result", "tool_use_id": id, "content": text, "is_error": bad})).collect::<Vec<_>>()}) }).collect();
    let tools: Vec<Value> = a.tools.iter().map(|t| { let mut t = json!({"name": t["name"], "description": t["description"], "input_schema": t["parameters"]}); if official { t["eager_input_streaming"] = true.into(); } t }).collect();
    let mut body = json!({"model": c.model, "max_tokens": out, "system": [{"type": "text", "text": a.system, "cache_control": {"type": "ephemeral"}}], "messages": messages, "cache_control": {"type": "ephemeral"}});
    if !tools.is_empty() { body["tools"] = tools.into(); if a.last { body["tool_choice"] = json!({"type": "none"}); } }
    if c.limits["adaptive"] == true { body["thinking"] = json!({"type": "adaptive"}); }
    let p: MessageCreateParams = serde_json::from_value(body).map_err(|e| { tracing::error!(error = %e, "assistant request"); status(400, "") })?;
    let mut s = client(app, c, a.time)?.messages().create_stream(&p).accumulate().await.map_err(called)?;
    while let Some(e) = s.try_next().await.map_err(streamed)? { if let Some(t) = e.text_delta() { on_text(t); } }
    let mut m = s.final_message().await.map_err(streamed)?;
    let u = &m.usage; let usage = Usage { input: u.input_tokens, stored: u.cache_creation_input_tokens.unwrap_or(0), cached: u.cache_read_input_tokens.unwrap_or(0), output: u.output_tokens, estimated: false };
    let stop = match &m.stop_reason { Some(StopReason::ToolUse) => Stop::Tools, Some(StopReason::MaxTokens | StopReason::ModelContextWindowExceeded) => Stop::Length, Some(StopReason::Refusal) => Stop::Refused, _ => Stop::End };
    let calls = if stop == Stop::Tools { m.tool_uses().map(|t| Call { id: t.id.clone(), name: t.name.clone(), args: t.parse_input::<Value>().map_err(|_| "The arguments weren't valid JSON".into()) }).collect() } else { vec![] };
    let text = m.text(); m.content.retain(|b| !matches!(b, ContentBlock::Text(t) if t.text.is_empty()));
    Ok(Reply { text, calls, stop, usage, raw: serde_json::to_value(MessageParam::from(m)).map_err(|_| status(418, ""))? })
}

// ── everything that speaks the chat completions interface ──
fn at(c: &Connection, path: &str) -> String { format!("{}{path}", c.address.trim_end_matches('/')) }
async fn compatible(app: &App, c: &Connection, a: Ask<'_>, on_text: &mut (dyn FnMut(&str) + Send)) -> Result<Reply, Trouble> {
    let mut messages = vec![json!({"role": "system", "content": a.system})];
    for t in a.turns { match t { Turn::Ours(s) => messages.push(json!({"role": "user", "content": s})), Turn::Theirs(v) => messages.push(v.clone()), Turn::Results(l) => messages.extend(l.iter().map(|(id, text, _)| json!({"role": "tool", "tool_call_id": id, "content": text}))) } }
    let out = c.limits["max_out"].as_i64().unwrap_or(a.max_out).min(a.max_out); let mut body = json!({"model": c.model, "stream": true, "messages": messages});
    body[if c.provider == "openai" { "max_completion_tokens" } else { "max_tokens" }] = out.into();
    if c.provider == "openai" { body["store"] = false.into(); }
    // Mistral always says at the end what was used; the others have to be asked.
    if c.provider != "mistral" { body["stream_options"] = json!({"include_usage": true}); }
    if !a.tools.is_empty() { body["tools"] = a.tools.iter().map(|t| json!({"type": "function", "function": t})).collect(); if a.last { body["tool_choice"] = "none".into(); } }
    let length = body.to_string().len();
    let post = |body: &Value| { let mut q = Req::new(Method::POST, at(c, "/chat/completions")).json(body).header("accept", "text/event-stream"); q.lane = Lane::Model; q.timeout = a.time; q };
    let key = key(app, c)?; let with = |q: Req| match &key { Some(k) => q.header("authorization", format!("Bearer {k}")), None => q };
    let mut res = egress::open(app, with(post(&body))).await.map_err(|e| gone(&e))?;
    // Some servers of one's own don't know this option. They are asked again without it.
    if res.status().as_u16() == 400 && c.provider == "other" { body.as_object_mut().map(|b| b.remove("stream_options")); res = egress::open(app, with(post(&body))).await.map_err(|e| gone(&e))?; }
    if !res.status().is_success() { let s = res.status().as_u16(); let mut b = vec![]; while let Ok(Some(x)) = res.chunk().await { b.extend_from_slice(&x); if b.len() > 65_536 { break; } } let v: Value = serde_json::from_slice(&b).unwrap_or_default(); return Err(status(s, v["error"]["code"].as_str().unwrap_or(""))); }
    let (mut text, mut calls, mut stop, mut usage, mut ended) = (String::new(), BTreeMap::<i64, (String, String, String)>::new(), None::<String>, None::<Usage>, false);
    let mut bytes = res.bytes_stream(); let mut rest: Vec<u8> = vec![]; let mut size = 0;
    'all: while let Some(b) = bytes.next().await {
        let b = b.map_err(|e| if e.is_timeout() { late() } else { trouble("down", "The connection to the provider was lost.") })?; size += b.len(); if size > 32 << 20 { return Err(status(418, "")); } rest.extend_from_slice(&b);
        while let Some(i) = rest.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = rest.drain(..=i).collect(); let line = String::from_utf8_lossy(&line); let Some(d) = line.trim().strip_prefix("data:").map(str::trim) else { continue };
            if d == "[DONE]" { ended = true; break 'all; }
            let Ok(v) = serde_json::from_str::<Value>(d) else { continue }; if v["error"].is_object() { return Err(status(v["error"]["status"].as_u64().unwrap_or(500) as u16, v["error"]["code"].as_str().unwrap_or(""))); }
            if let Some(i) = v["usage"]["prompt_tokens"].as_i64() { let cached = v["usage"]["prompt_tokens_details"]["cached_tokens"].as_i64().unwrap_or(0).min(i); usage = Some(Usage { input: i - cached, cached, output: v["usage"]["completion_tokens"].as_i64().unwrap_or(0), ..Default::default() }); }
            let ch = &v["choices"][0]; if let Some(f) = ch["finish_reason"].as_str() { stop = Some(f.into()); }
            match &ch["delta"]["content"] { Value::String(t) if !t.is_empty() => { text.push_str(t); on_text(t); } Value::Array(l) => for t in l.iter().filter_map(|x| x["text"].as_str()) { text.push_str(t); on_text(t); }, _ => {} }
            for (n, t) in ch["delta"]["tool_calls"].as_array().into_iter().flatten().enumerate() {
                let k = t["index"].as_i64().unwrap_or(n as i64); let e = calls.entry(k).or_default(); if let Some(i) = t["id"].as_str().filter(|i| !i.is_empty()) { e.0 = i.into(); }
                if let Some(n) = t["function"]["name"].as_str() { e.1.push_str(n); }
                match &t["function"]["arguments"] { Value::String(s) => e.2.push_str(s), v @ Value::Object(_) => e.2 = v.to_string(), _ => {} }
            }
        }
    }
    let Some(stop) = stop else { return Err(if ended { status(418, "") } else { trouble("down", "The connection to the provider was lost.") }) };
    let calls: Vec<(String, String, String)> = calls.into_values().enumerate().map(|(n, mut c)| { if c.0.is_empty() { c.0 = format!("call{n:05}"); } c }).filter(|c| !c.1.is_empty()).collect();
    // Four letters to a token is what the length of ordinary text comes to.
    let usage = usage.unwrap_or_else(|| Usage { input: length as i64 / 4, output: (text.len() + calls.iter().map(|c| c.2.len()).sum::<usize>()) as i64 / 4 + 1, estimated: true, ..Default::default() });
    let mut raw = json!({"role": "assistant", "content": text}); let run = matches!(stop.as_str(), "tool_calls" | "function_call" | "stop") && !calls.is_empty();
    if run { raw["tool_calls"] = calls.iter().map(|c| json!({"id": c.0, "type": "function", "function": {"name": c.1, "arguments": if c.2.trim().is_empty() { "{}" } else { &c.2 }}})).collect(); }
    Ok(Reply { text, stop: match stop.as_str() { _ if run => Stop::Tools, "length" | "model_length" => Stop::Length, "content_filter" => Stop::Refused, _ => Stop::End }, usage, raw,
        calls: if run { calls.into_iter().map(|c| Call { id: c.0, name: c.1, args: if c.2.trim().is_empty() { Ok(json!({})) } else { serde_json::from_str(&c.2).map_err(|_| "The arguments weren't valid JSON".into()) } }).collect() } else { vec![] } })
}

/// The models this key can use, with what is known about each.
pub async fn models(app: &App, c: &Connection) -> Result<Vec<Value>, Trouble> {
    let priced = |mut v: Value| { v["price"] = v["id"].as_str().and_then(price).map_or(Value::Null, |[i, o, k]| json!({"in": i, "out": o, "cached": k})); v }; let time = Duration::from_secs(20);
    if c.provider == "anthropic" {
        let page = client(app, c, time)?.models().list(ModelListParams::new().limit(1000)).await.map_err(called)?;
        return Ok(page.data.iter().map(|m| { let v = serde_json::to_value(m).unwrap_or_default(); priced(json!({"id": m.id, "name": m.display_name, "limits": {"max_in": m.max_input_tokens, "max_out": m.max_tokens, "adaptive": v["capabilities"]["thinking"]["types"]["adaptive"]["supported"] == true}})) }).collect());
    }
    let mut q = Req::new(Method::GET, at(c, "/models")); q.lane = Lane::Model; q.timeout = time; q.max_bytes = 8 << 20; if let Some(k) = key(app, c)? { q = q.header("authorization", format!("Bearer {k}")); }
    let r = egress::send(app, q).await.map_err(|e| gone(&e))?; let v: Value = serde_json::from_slice(&r.body).unwrap_or_default();
    if !(200..300).contains(&r.status) { return Err(status(r.status, v["error"]["code"].as_str().unwrap_or(""))); }
    let mut l: Vec<Value> = v["data"].as_array().or(v.as_array()).into_iter().flatten().filter(|m| m["capabilities"]["completion_chat"] != false && m["capabilities"]["function_calling"] != false).filter_map(|m| { let id = m["id"].as_str()?; Some(priced(json!({"id": id, "name": m["name"].as_str().unwrap_or(id), "limits": {"max_in": m["max_context_length"].as_i64().or(m["max_model_len"].as_i64())}}))) }).collect();
    l.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str())); Ok(l)
}
