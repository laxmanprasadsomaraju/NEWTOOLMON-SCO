//! `keystead graph …`
use crate::{Res, client::Client, show};
use clap::Subcommand;
use keystead_core::tools::encode;
use serde_json::Value;

#[derive(Subcommand)] pub enum Graph {
    /// What a record is connected to: `keystead graph show company <id>`
    Show { r#type: String, id: String, /// Steps outward, 1 to 3
        #[arg(long, default_value_t = 1)] depth: u8, /// Only these, separated by commas: deal,project,invoice. `all` includes set-up records
        #[arg(long)] kinds: Option<String>, /// Records in the answer, at most 500
        #[arg(long)] limit: Option<u32>, /// How many of each connection
        #[arg(long)] each: Option<u32> },
    /// How two records are connected: `keystead graph path item:<id> company:<id>`
    Path { from: String, to: String, /// Most steps, 1 to 6
        #[arg(long)] max: Option<u8>, #[arg(long)] kinds: Option<String> },
    /// Find a record to start from
    Find { #[arg(required = true)] words: Vec<String>, #[arg(long)] kinds: Option<String>, #[arg(long)] limit: Option<u32> },
    /// What changed last and what ties it together
    Recent { #[arg(long)] kinds: Option<String>, #[arg(long)] limit: Option<u32> },
}
fn query(p: &[(&str, Option<String>)]) -> String { let q: Vec<String> = p.iter().filter_map(|(k, v)| Some(format!("{k}={}", encode(v.as_ref()?)))).collect(); if q.is_empty() { String::new() } else { format!("?{}", q.join("&")) } }
fn nodes(v: &Value) -> &[Value] { v["nodes"].as_array().map_or(&[], Vec::as_slice) }
fn name(v: &Value, id: &Value) -> String { nodes(v).iter().find(|n| n["id"] == *id).map(|n| format!("{} ({})", show::cell(&n["title"]), show::cell(&n["type"]))).unwrap_or_default() }
fn head(h: &[&str]) -> Vec<String> { h.iter().map(|s| s.to_string()).collect() }
fn records(v: &Value) { if nodes(v).is_empty() { return show::out("Nothing found."); } show::table(&head(&["type", "title", "detail", "id"]), &nodes(v).iter().map(|n| ["type", "title", "detail", "id"].iter().map(|k| show::cell(&n[*k])).collect()).collect::<Vec<_>>()); }
fn edges(v: &Value) {
    let e = v["edges"].as_array().cloned().unwrap_or_default(); if e.is_empty() { return show::out("Nothing is connected to it."); }
    show::table(&head(&["from", "connection", "to", "source"]), &e.iter().map(|e| vec![name(v, &e["from"]), show::cell(&e["name"]), name(v, &e["to"]), format!("{}.{}", show::cell(&e["source"]["type"]), show::cell(&e["source"]["field"]))]).collect::<Vec<_>>());
    for m in v["more"].as_array().into_iter().flatten() { eprintln!("{} more {} of {} ({})", m["count"], show::cell(&m["label"]).to_lowercase(), name(v, &m["id"]), show::cell(&m["name"])); }
}
pub async fn run(c: &Client, cmd: Graph, js: bool) -> Res<()> {
    let num = |n: Option<u32>| n.map(|n| n.to_string());
    let (path, list) = match cmd {
        Graph::Show { r#type, id, depth, kinds, limit, each } => (format!("/graph/{}/{}{}", encode(&r#type), encode(&id), query(&[("depth", Some(depth.to_string())), ("kinds", kinds), ("limit", num(limit)), ("each", num(each))])), false),
        Graph::Path { from, to, max, kinds } => (format!("/graph/path{}", query(&[("from", Some(from)), ("to", Some(to)), ("max", max.map(|m| m.to_string())), ("kinds", kinds)])), false),
        Graph::Find { words, kinds, limit } => (format!("/graph/search{}", query(&[("q", Some(words.join(" "))), ("kinds", kinds), ("limit", num(limit))])), true),
        Graph::Recent { kinds, limit } => (format!("/graph{}", query(&[("kinds", kinds), ("limit", num(limit))])), true),
    };
    let v = c.get(&path).await?; if js { show::json(&v); return Ok(()); }
    if v["found"] == false { show::out(if v["complete"] == true { "They aren't connected within that many steps." } else { "No connection found, but there was too much to look through all of it. Narrow it with --kinds." }); return Ok(()); }
    if v["found"] == true && v["steps"] == 0 { show::out("That's the same record."); return Ok(()); }
    if list { records(&v) } else { edges(&v) } Ok(())
}
