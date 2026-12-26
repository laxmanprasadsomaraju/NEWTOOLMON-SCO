//! `keystead ask` and `keystead assistant …`: questions about your data, answered with their sources.
use crate::{Res, client::{Client, Fail}, list, show};
use clap::Subcommand;
use reqwest::Method;
use serde_json::{Map, Value, json};
use std::{io::Write, time::Duration};

#[derive(Subcommand)] pub enum Assistant {
    /// Is it on, who reads the questions, and what was used this month
    Status,
    /// Your conversations, or those with some words in them
    Chats { words: Vec<String> },
    /// Read one conversation
    Show { chat: String },
    /// Give a conversation another name
    Rename { chat: String, name: String },
    /// Delete a conversation for good
    Forget { chat: String },
    /// What a source of an answer says now, e.g. `keystead assistant source <answer> 1`
    Source { answer: String, n: u32 },
    /// Keep a dashboard or report an answer showed. The first is 0
    Keep { answer: String, #[arg(default_value_t = 0)] n: u32 },
    /// Admins: who asked, which tools ran and what it cost
    Usage { #[arg(long)] all: bool, #[arg(long, default_value_t = 50)] limit: u32 },
    /// Admins: settings as name=value, e.g. `enabled=true person_tokens=2000000 month_cost=none`
    Set { #[arg(required = true)] values: Vec<String> },
    /// Connect a provider: anthropic, openai, mistral or other. The key is asked for, or read from stdin
    Connect { provider: String, /// The server, for `other`, usually ending in /v1
        #[arg(long)] address: Option<String>, #[arg(long)] model: Option<String>, /// Dollars per million tokens read
        #[arg(long)] price_in: Option<String>, /// Dollars per million tokens written
        #[arg(long)] price_out: Option<String>, /// The server needs no key
        #[arg(long)] no_key: bool, /// A key of your own instead of the organisation's
        #[arg(long)] mine: bool },
    /// Does the connection work? Sends one short sentence and no data
    Test { #[arg(long)] mine: bool },
    /// Models this key can use
    Models { #[arg(long)] mine: bool },
    /// Take the key away for good
    Disconnect { #[arg(long)] mine: bool },
}
/// Text of an answer for a terminal, line by line, without anything that could steer it.
fn text(s: &str) -> String { s.split('\n').map(show::clean).collect::<Vec<_>>().join("\n") }
fn write(s: &str) { let mut o = std::io::stdout(); let _ = o.write_all(text(s).as_bytes()); let _ = o.flush(); }
fn after(v: &Value) {
    let s = list(&v["sources"]); let s: Vec<&Value> = s.iter().filter(|s| s["cited"] == true).collect();
    if !s.is_empty() { show::out("\nSources"); for s in s { show::out(&format!("  [S{}] {}", s["n"], show::cell(&s["title"]))); } }
    for (i, c) in list(&v["cards"]).iter().enumerate() { show::out(&match c["kind"].as_str() {
        Some("request") => format!("\nWaits for your yes in the app: {} ({})", show::cell(&c["name"]), show::cell(&c["id"])), Some("done") => format!("\nDone: {}", show::cell(&c["name"])),
        _ if c["kept"] == true => format!("\nKept: {} ({})", show::cell(&c["name"]), show::cell(&c["id"])),
        _ => format!("\nShown, not kept yet: {}. Keep it with `keystead assistant keep {} {i}`", show::cell(&c["name"]), show::cell(&v["id"])) }); }
    for c in list(&v["checks"]) { eprintln!("Check: {} {}", show::cell(&c["text"]), match c["kind"].as_str() { Some("figure") => "is in none of the sources", Some("source") => "is a source that doesn't exist", _ => "leads to a record it didn't look at" }); }
}
fn ended(v: &Value) -> Res<()> { match v["status"].as_str() { Some("failed" | "limit") => Err(Fail::Api(show::cell(&v["error"]))), _ => Ok(()) } }

/// Asks, and writes the answer as it comes. Ctrl-C stops the assistant too.
pub async fn ask(c: &Client, question: String, chat: Option<String>, raw: bool) -> Res<()> {
    let v = c.post("/assistant/ask", &json!({"question": question, "chat_id": chat, "wait": false})).await?; let id = v["id"].as_str().unwrap_or_default().to_string();
    let (mut shown, mut doing) = (String::new(), String::new());
    let v = loop {
        tokio::select! { _ = tokio::time::sleep(Duration::from_millis(400)) => {}, _ = tokio::signal::ctrl_c() => { c.post(&format!("/assistant/turns/{id}/stop"), &json!({})).await?; return Err(Fail::Api("Stopped".into())); } }
        let v = c.get(&format!("/assistant/turns/{id}")).await?; let a = v["answer"].as_str().unwrap_or_default().to_string();
        if !raw {
            if let Some(d) = v["doing"].as_str().filter(|d| *d != doing) { eprintln!("{}", show::clean(d)); doing = d.into(); }
            match a.strip_prefix(shown.as_str()) { Some(more) => write(more), None => write(&format!("\n{a}")) } shown = a;
        }
        if v["status"] != "running" { break v; }
    };
    if raw { show::json(&v); } else { show::out(""); after(&v); eprintln!("\nGo on with: keystead ask --chat {} …", show::cell(&v["chat_id"])); }
    ended(&v)
}
fn mine(m: bool) -> &'static str { if m { "?mine=true" } else { "" } }
fn number(s: &Option<String>, what: &str) -> Res<Value> { match s { None => Ok(Value::Null), Some(s) => s.parse::<serde_json::Number>().map(Value::Number).map_err(|_| Fail::Usage(format!("{what} needs a number, such as 2.50"))) } }
fn status(v: &Value) {
    show::out(if v["ready"] == true { "On" } else if v["enabled"] == true { "On, but not connected" } else { "Off" });
    let s = &v["sends_to"]; if s.is_object() { show::out(&format!("Questions go to {} at {} ({}), with {} key", show::cell(&s["provider"]), show::cell(&s["host"]), show::cell(&s["model"]), if s["own_key"] == true { "your own" } else { "the organisation's" })); }
    show::out(&format!("Used by you this month: {} tokens, ${}", v["used"]["tokens"], show::cell(&v["used"]["cost"])));
    if v["everyone"].is_object() { show::out(&format!("Used by everybody: {} tokens, ${}", v["everyone"]["tokens"], show::cell(&v["everyone"]["cost"]))); }
    if let Some(m) = v["settings"].as_object() { for (k, v) in m { show::out(&format!("  {k:<18}{}", if v.is_null() { "no limit".into() } else { show::cell(v) })); } }
}

pub async fn run(c: &Client, cmd: Assistant, raw: bool) -> Res<()> {
    let table = |v: &Value, k: &[&str]| if raw { show::json(v) } else { show::any(&v["data"], &k.iter().map(|k| k.to_string()).collect::<Vec<_>>()) };
    match cmd {
        Assistant::Status => { let v = c.get("/assistant/settings").await?; if raw { show::json(&v); } else { status(&v); } }
        Assistant::Chats { words } => table(&c.get(&format!("/assistant/chats?q={}", keystead_core::tools::encode(&words.join(" ")))).await?, &["id", "title", "questions", "last_at"]),
        Assistant::Show { chat } => { let v = c.get(&format!("/assistant/chats/{chat}")).await?; if raw { show::json(&v); } else { for t in list(&v["turns"]) { show::out(&format!("> {}\n", text(t["question"].as_str().unwrap_or_default()))); show::out(&text(t["answer"].as_str().unwrap_or_default())); after(&t); show::out(""); } } }
        Assistant::Rename { chat, name } => { let v = c.send(c.request(Method::PATCH, &format!("/assistant/chats/{chat}")).json(&json!({"title": name}))).await?; if raw { show::json(&v); } else { show::out("Renamed"); } }
        Assistant::Forget { chat } => { c.send(c.request(Method::DELETE, &format!("/assistant/chats/{chat}"))).await?; show::out("Deleted"); }
        Assistant::Source { answer, n } => { let v = c.get(&format!("/assistant/turns/{answer}/sources/{n}")).await?; if raw { show::json(&v); } else { show::out(&format!("{} ({} {})", show::cell(&v["title"]), show::cell(&v["tool"]), v["args"])); show::json(&v["data"]); } }
        Assistant::Keep { answer, n } => { let v = c.post(&format!("/assistant/turns/{answer}/cards/{n}/keep"), &json!({})).await?; if raw { show::json(&v); } else { show::out(&format!("Kept at {}", show::cell(&v["path"]))); } }
        Assistant::Usage { all, limit } => { let v = c.get(&format!("/assistant/uses?limit={limit}&all={all}")).await?; if raw { show::json(&v); } else { let k = |k: &[&str]| k.iter().map(|k| k.to_string()).collect::<Vec<_>>(); show::any(&v["people"], &k(&["user_name", "questions", "tokens", "cost"])); show::out(""); show::any(&v["data"], &k(&["at", "user_name", "model", "steps", "cost", "outcome"])); } }
        Assistant::Set { values } => {
            let mut b = Map::new(); for p in &values { let (k, v) = p.split_once('=').ok_or_else(|| Fail::Usage(format!("Write `{p}` as name=value")))?; b.insert(k.into(), match v { "none" | "" => Value::Null, v => serde_json::from_str(v).unwrap_or_else(|_| v.into()) }); }
            let v = c.send(c.request(Method::PATCH, "/assistant/settings").json(&b)).await?; if raw { show::json(&v); } else { status(&v); }
        }
        Assistant::Connect { provider, address, model, price_in, price_out, no_key, mine } => {
            let key = if no_key { None } else { Some(crate::ask("Key", true)?) };
            let mut b = json!({"provider": provider, "mine": mine}); for (k, v) in [("address", address.map(Value::from)), ("model", model.map(Value::from)), ("key", key.filter(|k| !k.is_empty()).map(Value::from))] { if let Some(v) = v { b[k] = v; } }
            for (k, v) in [("price_in", number(&price_in, "--price-in")?), ("price_out", number(&price_out, "--price-out")?)] { if !v.is_null() { b[k] = v; } }
            let v = c.send(c.request(Method::PUT, "/assistant/connection").json(&b)).await?; if raw { show::json(&v); } else { show::out(&format!("Saved. Nothing was sent. Try it with `keystead assistant test{}`", if mine { " --mine" } else { "" })); }
        }
        Assistant::Test { mine } => { let v = c.post("/assistant/connection/test", &json!({"mine": mine})).await?; if raw { show::json(&v); }
        if v["ok"] != true { return Err(Fail::Api(show::cell(&v["error"]))); }
        if !raw { show::out(&format!("{} answers", show::cell(&v["model"]))); } }
        Assistant::Models { mine: m } => table(&c.get(&format!("/assistant/connection/models{}", mine(m))).await?, &["id", "name"]),
        Assistant::Disconnect { mine: m } => { c.send(c.request(Method::DELETE, &format!("/assistant/connection{}", mine(m)))).await?; show::out("The key is gone"); }
    }
    Ok(())
}
