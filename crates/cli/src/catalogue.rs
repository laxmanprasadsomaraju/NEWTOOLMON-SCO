//! `keystead catalogue …`
use crate::{Fail, Res, client::Client, show, write_file};
use clap::{Subcommand, ValueEnum};
use keystead_core::tools::encode;
use reqwest::Method;
use serde_json::{Map, Value, json};
use std::path::PathBuf;

#[derive(Clone, Copy, ValueEnum)] pub enum Kind { Description, Rule, Caution, Example, Term }
#[derive(Clone, Copy, ValueEnum)] pub enum Format { Markdown, Json, Csv, Osi, Dbt, Openmetadata, Atlas, Unity }
fn word<T: ValueEnum>(v: T) -> String { v.to_possible_value().map(|p| p.get_name().to_string()).unwrap_or_default() }

#[derive(Subcommand)] pub enum Catalogue {
    /// Every table with its size and what one row is
    Show,
    /// One table with its fields: `keystead catalogue table deals`
    Table { r#ref: String },
    /// What matters for a question, ready for an AI prompt
    Find { #[arg(required = true)] words: Vec<String>, /// Longest answer
        #[arg(long)] max_chars: Option<u32> },
    /// What is worth describing first
    Gaps { #[arg(long)] r#ref: Option<String>, #[arg(long)] limit: Option<u32> },
    /// What fills a table, field or metric and what relies on it
    Lineage { r#ref: String },
    /// Say what something is: `keystead catalogue describe deals.value "Before tax"`. Without a text it shows a draft
    Describe { about: String, text: Option<String> },
    /// Add a rule, caution, word or example question
    Note { kind: Kind, /// The text
        text: Option<String>, /// Table, field or metric; the whole organisation without it
        #[arg(long)] about: Option<String>, /// The word, or the question
        #[arg(long)] title: Option<String>, /// Other words for it, separated by commas
        #[arg(long)] also: Option<String>, /// For an example: the query as JSON
        #[arg(long)] query: Option<String> },
    /// What people wrote, with ids
    Notes { #[arg(long)] about: Option<String>, #[arg(long)] kind: Option<Kind> },
    /// Remove a note
    Remove { id: String },
    /// Stand behind a description as it is now
    Certify { about: String, /// Take it back
        #[arg(long)] undo: bool },
    /// Every change to what is written
    History { #[arg(long)] about: Option<String>, #[arg(long)] limit: Option<u32> },
    /// Bring back what was there before a change
    Restore { change: String },
    /// Take it elsewhere
    Export { #[arg(long, default_value = "markdown")] format: Format, /// Tables separated by commas, `used` or `all`
        #[arg(long)] tables: Option<String>, /// Write to this file
        #[arg(short, long)] out: Option<PathBuf> },
    /// Bring in a glossary, catalogue or context file. Shows what would happen until you add --yes
    Import { file: PathBuf, /// Do it
        #[arg(long)] yes: bool, /// Also change texts that differ: `all`, or numbers separated by commas
        #[arg(long)] replace: Option<String>, /// For unclear rows: 12=deals.value
        #[arg(long)] choose: Vec<String> },
}
fn at<'a>(v: &'a Value, k: &str) -> &'a [Value] { v[k].as_array().map_or(&[], Vec::as_slice) }
fn query(p: &[(&str, Option<String>)]) -> String { let q: Vec<String> = p.iter().filter_map(|(k, v)| Some(format!("{k}={}", encode(v.as_ref()?)))).collect(); if q.is_empty() { String::new() } else { format!("?{}", q.join("&")) } }
fn table(l: &[Value], cols: &[&str]) { if l.is_empty() { return show::out("Nothing found."); } show::table(&cols.iter().map(|s| s.to_string()).collect::<Vec<_>>(), &l.iter().map(|r| cols.iter().map(|k| show::cell(&r[*k])).collect()).collect::<Vec<_>>()); }
/// Text people wrote, line by line.
fn text(s: &str) { for l in s.lines() { show::out(&show::clean(l)); } }

pub async fn run(c: &Client, cmd: Catalogue, js: bool) -> Res<()> {
    let num = |n: Option<u32>| n.map(|n| n.to_string());
    match cmd {
        Catalogue::Show => { let v = c.get("/context").await?; if js { show::json(&v) } else { table(at(&v, "tables"), &["name", "ref", "rows", "row", "about"]) } }
        Catalogue::Table { r#ref } => { let v = c.get(&format!("/context/table?ref={}", encode(&r#ref))).await?; if js { show::json(&v) } else { show::out(&format!("{}: {}", show::cell(&v["name"]), show::cell(&v["about"]))); table(at(&v, "fields"), &["key", "name", "type", "filled", "meaning"]); for n in at(&v, "notes").iter().filter(|n| n["kind"] == "rule" || n["kind"] == "caution") { show::out(&format!("{}: {}", show::cell(&n["kind"]), show::cell(&n["body"]))); } } }
        Catalogue::Find { words, max_chars } => { let v = c.get(&format!("/context/find{}", query(&[("q", Some(words.join(" "))), ("max_chars", num(max_chars))]))).await?; if js { show::json(&v) } else { text(v["text"].as_str().unwrap_or("Nothing found.")) } }
        Catalogue::Gaps { r#ref, limit } => { let v = c.get(&format!("/context/gaps{}", query(&[("ref", r#ref), ("limit", num(limit))]))).await?; if js { show::json(&v) } else { table(at(&v, "data"), &["title", "why", "ref", "draft"]) } }
        Catalogue::Lineage { r#ref } => { let v = c.get(&format!("/context/lineage?ref={}", encode(&r#ref))).await?; if js { show::json(&v) } else { show::out("Filled by"); table(at(&v, "filled_by"), &["kind", "name", "how"]); show::out("Used by"); table(at(&v, "used_by"), &["kind", "name", "url"]); } }
        Catalogue::Describe { about, text: None } => { let v = c.get(&format!("/context/suggest?about={}", encode(&about))).await?; if js { show::json(&v) } else { text(v["body"].as_str().unwrap_or_default()); eprintln!("A draft, {}. Nothing was saved.", show::cell(&v["because"]).to_lowercase()); } }
        Catalogue::Describe { about, text: Some(t) } => { let v = c.post("/context-notes", &json!({"about": about, "kind": "description", "body": t})).await?; if js { show::json(&v) } else { show::out(&format!("Saved for {}.", show::cell(&v["about_name"]))) } }
        Catalogue::Note { kind, text, about, title, also, query } => {
            let mut b = Map::from_iter([("kind".into(), json!(word(kind)))]); for (k, v) in [("body", text), ("about", about), ("title", title)] { if let Some(v) = v { b.insert(k.into(), v.into()); } }
            if let Some(a) = also { b.insert("synonyms".into(), json!(a.split(',').map(str::trim).collect::<Vec<_>>())); } if let Some(q) = query { b.insert("query".into(), serde_json::from_str(&q).map_err(|e| Fail::Usage(format!("--query isn't JSON: {e}")))?); }
            let v = c.post("/context-notes", &Value::Object(b)).await?; if js { show::json(&v) } else { show::out(&format!("Saved as {}.", show::cell(&v["id"]))) }
        }
        Catalogue::Notes { about, kind } => { let v = c.get(&format!("/context-notes{}", query(&[("about", about), ("kind", kind.map(word))]))).await?; if js { show::json(&v) } else { table(at(&v, "data"), &["kind", "about_name", "title", "body", "id"]) } }
        Catalogue::Remove { id } => { let v = c.send(c.request(Method::DELETE, &format!("/context-notes/{}", encode(&id)))).await?; if js { show::json(&v) } else { show::out("Removed. `keystead catalogue history` can bring it back.") } }
        Catalogue::Certify { about, undo } => { let v = c.post("/context-notes/certify", &json!({"about": about, "certified": !undo})).await?; if js { show::json(&v) } else { show::out(if undo { "Taken back." } else { "Certified." }) } }
        Catalogue::History { about, limit } => { let v = c.get(&format!("/context/history{}", query(&[("about", about), ("limit", num(limit))]))).await?; if js { show::json(&v) } else { let l: Vec<Value> = at(&v, "data").iter().map(|h| json!({"when": h["at"], "who": h["by"], "what": h["action"], "about": h["about_name"], "before": h["before"]["body"], "after": h["after"]["body"], "id": h["id"]})).collect(); table(&l, &["when", "who", "what", "about", "before", "after", "id"]) } }
        Catalogue::Restore { change } => { let v = c.post(&format!("/context-history/{}/restore", encode(&change)), &json!({})).await?; if js { show::json(&v) } else { show::out("Brought back.") } }
        Catalogue::Export { format, tables, out } => { let v = c.get(&format!("/context/export{}", query(&[("format", Some(word(format))), ("tables", tables)]))).await?; let t = v["content"].as_str().unwrap_or_default(); match out { Some(p) => { write_file(&p, t.as_bytes())?; eprintln!("Wrote {}", p.display()); } None if js => show::json(&v), None => text(t) } }
        Catalogue::Import { file, yes, replace, choose } => {
            let content = std::fs::read_to_string(&file).map_err(|e| Fail::Usage(format!("Can't read {}: {e}", file.display())))?; let name = file.file_name().map(|n| n.to_string_lossy().into_owned());
            let replace = match replace.as_deref() { None => Value::Null, Some("all") => "all".into(), Some(l) => json!(l.split(',').map(|n| n.trim().parse::<u64>().map_err(|_| Fail::Usage(format!("`{n}` isn't a number")))).collect::<Res<Vec<_>>>()?) };
            let choices: Map<String, Value> = choose.iter().map(|c| c.split_once('=').map(|(n, r)| (n.trim().to_string(), json!(r.trim()))).ok_or_else(|| Fail::Usage(format!("Write --choose number=reference, not `{c}`")))).collect::<Res<_>>()?;
            let v = c.post("/context/import", &json!({"content": content, "name": name, "dry_run": !yes, "replace": replace, "choices": choices})).await?; if js { show::json(&v); return Ok(()); }
            let l: Vec<Value> = at(&v, "rows").iter().filter(|r| r["action"] != "same").cloned().collect(); if l.is_empty() { show::out("Everything in it is already here."); } else { table(&l, &["n", "action", "what", "name", "here", "now", "then", "why"]); }
            if yes { show::out(&format!("{} added, {} changed.", v["done"]["added"], v["done"]["changed"])); } else { eprintln!("Nothing was changed. Add --yes to do it{}.", if v["counts"]["change"].as_i64().unwrap_or(0) > 0 { ", and --replace to change texts that differ" } else { "" }); }
        }
    }
    Ok(())
}
