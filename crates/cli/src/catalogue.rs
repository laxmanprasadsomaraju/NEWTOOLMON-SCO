//! `keystead catalogue …`
use crate::{Fail, Res, client::Client, json_arg, show, write_file};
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
    /// Change up to 200 descriptions and notes together, all or nothing: `keystead catalogue many '[{"ref":"deals.value","body":"Before tax"}]' --yes`. Without --yes it only lists them
    Many { /// The changes as JSON, @file or - for standard input: [{ref or id, body?, synonyms?, owner_id?, title?, remove?}]
        changes: String, /// Do it
        #[arg(long)] yes: bool },
    /// The first context of a company, from answers or a text. Alone it shows what can be answered; with something to read it shows what would be written down until you add --yes
    Start { /// The answers as JSON, @file or - for standard input: {business?, does?, serves?, names?, systems?, figures?, own_figures?, words?, rules?}
        #[arg(conflicts_with = "text")] answers: Option<String>, /// A text to read instead, one `Word: meaning` or rule on each line
        #[arg(long)] text: Option<PathBuf>, /// Let the assistant read the text, with the key set up under Settings
        #[arg(long, requires = "text")] assistant: bool, /// Write the context file here, to look at or change before `keystead catalogue import`
        #[arg(short, long, conflicts_with = "yes")] out: Option<PathBuf>, /// Bring it in
        #[arg(long)] yes: bool },
    /// Remove a note
    Remove { id: String },
    /// Take back a certificate. Certifying is for people, in the app under Context
    Uncertify { about: String },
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
        #[arg(long)] yes: bool, /// Tables that aren't here become described tables of this system: its key, or a new name
        #[arg(long)] system: Option<String>, /// The file is a list (CSV or Excel) from that system: take only its headings
        #[arg(long, requires = "system")] header: bool, /// Also change texts that differ: `all`, or numbers separated by commas
        #[arg(long)] replace: Option<String>, /// For unclear rows: 12=deals.value
        #[arg(long)] choose: Vec<String> },
    /// Systems you use besides Keystead, described only: no data and no connection
    Systems,
    /// Describe a system
    System { name: String, #[arg(long, default_value = "other")] kind: String, #[arg(long)] about: Option<String>, /// Its address, without any password
        #[arg(long)] link: Option<String>, /// Only for people who may change the data model
        #[arg(long)] restricted: bool },
    /// Describe a table of a system: `keystead catalogue outside finance Invoices --field "Net amount:money" --field "Number"`
    Outside { system: String, name: String, #[arg(long)] row: Option<String>, #[arg(long)] about: Option<String>, /// name:type:meaning, once for each field
        #[arg(long)] field: Vec<String> },
    /// Say how two tables belong together: `keystead catalogue link outside:finance:customers companies --same --on vat_no=vat_number`
    Link { from: String, to: String, #[arg(long)] same: bool, #[arg(long)] name: Option<String>, /// Fields with equal values
        #[arg(long)] on: Vec<String> },
    /// Remove a system, a table outside (outside:…) or a link (its id)
    Forget { what: String, /// A system goes with all its tables
        #[arg(long)] anyway: bool },
}
fn at<'a>(v: &'a Value, k: &str) -> &'a [Value] { v[k].as_array().map_or(&[], Vec::as_slice) }
fn query(p: &[(&str, Option<String>)]) -> String { let q: Vec<String> = p.iter().filter_map(|(k, v)| Some(format!("{k}={}", encode(v.as_ref()?)))).collect(); if q.is_empty() { String::new() } else { format!("?{}", q.join("&")) } }
fn table(l: &[Value], cols: &[&str]) { if l.is_empty() { return show::out("Nothing found."); } show::table(&cols.iter().map(|s| s.to_string()).collect::<Vec<_>>(), &l.iter().map(|r| cols.iter().map(|k| show::cell(&r[*k])).collect()).collect::<Vec<_>>()); }
/// Text people wrote, line by line.
fn text(s: &str) { for l in s.lines() { show::out(&show::clean(l)); } }

/// What an import did, or would do.
fn brought(v: &Value, yes: bool, js: bool) {
    if js { show::json(v); return; }
    let l: Vec<Value> = at(v, "rows").iter().filter(|r| r["action"] != "same").cloned().collect(); if l.is_empty() { show::out("Everything in it is already here."); } else { table(&l, &["n", "action", "what", "name", "here", "now", "then", "why"]); }
    if yes { show::out(&format!("{} added, {} changed.", v["done"]["added"], v["done"]["changed"])); } else { eprintln!("Nothing was changed. Add --yes to do it{}.", if v["counts"]["change"].as_i64().unwrap_or(0) > 0 { ", and --replace to change texts that differ" } else { "" }); if let Some(l) = v["unknown"].as_array() { eprintln!("Not kept here: {}. Add --system <name> to describe them as tables of another system.", l.iter().filter_map(|x| x["name"].as_str()).take(10).collect::<Vec<_>>().join(", ")); } }
}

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
            if let Some(a) = also { b.insert("synonyms".into(), json!(a.split(',').map(str::trim).collect::<Vec<_>>())); }
                if let Some(q) = query { b.insert("query".into(), serde_json::from_str(&q).map_err(|e| Fail::Usage(format!("--query isn't JSON: {e}")))?); }
            let v = c.post("/context-notes", &Value::Object(b)).await?; if js { show::json(&v) } else { show::out(&format!("Saved as {}.", show::cell(&v["id"]))) }
        }
        Catalogue::Notes { about, kind } => { let v = c.get(&format!("/context-notes{}", query(&[("about", about), ("kind", kind.map(word))]))).await?; if js { show::json(&v) } else { table(at(&v, "data"), &["kind", "about_name", "title", "body", "id"]) } }
        Catalogue::Remove { id } => { let v = c.send(c.request(Method::DELETE, &format!("/context-notes/{}", encode(&id)))).await?; if js { show::json(&v) } else { show::out("Removed. `keystead catalogue history` can bring it back.") } }
        Catalogue::Uncertify { about } => { let v = c.post("/context-notes/certify", &json!({"about": about, "certified": false})).await?; if js { show::json(&v) } else { show::out("Taken back.") } }
        Catalogue::History { about, limit } => { let v = c.get(&format!("/context/history{}", query(&[("about", about), ("limit", num(limit))]))).await?; if js { show::json(&v) } else { let l: Vec<Value> = at(&v, "data").iter().map(|h| json!({"when": h["at"], "who": h["by"], "what": h["action"], "about": h["about_name"], "before": h["before"]["body"], "after": h["after"]["body"], "id": h["id"]})).collect(); table(&l, &["when", "who", "what", "about", "before", "after", "id"]) } }
        Catalogue::Restore { change } => { let v = c.post(&format!("/context-history/{}/restore", encode(&change)), &json!({})).await?; if js { show::json(&v) } else { show::out("Brought back.") } }
        Catalogue::Export { format, tables, out } => { let v = c.get(&format!("/context/export{}", query(&[("format", Some(word(format))), ("tables", tables)]))).await?; let t = v["content"].as_str().unwrap_or_default(); match out { Some(p) => { write_file(&p, t.as_bytes())?; eprintln!("Wrote {}", p.display()); } None if js => show::json(&v), None => text(t) } }
        Catalogue::Systems => { let v = c.get("/context/systems").await?; if js { show::json(&v) } else { table(at(&v, "data"), &["name", "key", "kind", "tables", "about"]) } }
        Catalogue::System { name, kind, about, link, restricted } => { let v = c.post("/context/systems", &json!({"name": name, "kind": kind, "about": about, "link": link, "restricted": restricted})).await?; if js { show::json(&v) } else { show::out(&format!("Saved as {}.", show::cell(&v["key"]))) } }
        Catalogue::Outside { system, name, row, about, field } => {
            let fields: Vec<Value> = field.iter().map(|f| { let mut p = f.splitn(3, ':').map(str::trim); let mut v = json!({"name": p.next()}); if let Some(t) = p.next().filter(|t| !t.is_empty()) { v["type"] = t.into(); }
            if let Some(m) = p.next() { v["meaning"] = m.into(); } v }).collect();
            let v = c.post("/context/outside", &json!({"system": system, "name": name, "row": row, "about": about, "fields": fields})).await?; if js { show::json(&v) } else { show::out(&format!("Saved as {}.", show::cell(&v["ref"]))) }
        }
        Catalogue::Link { from, to, same, name, on } => {
            let on: Vec<Value> = on.iter().map(|p| p.split_once('=').map(|(a, b)| json!({"from": a.trim(), "to": b.trim()})).ok_or_else(|| Fail::Usage(format!("Write --on field=field, not `{p}`")))).collect::<Res<_>>()?;
            let v = c.post("/context/links", &json!({"from": from, "to": to, "same": same, "name": name, "on": on})).await?; if js { show::json(&v) } else { show::out(&format!("{}: {}.", show::cell(&v["from"]), show::cell(&v["said"]))) }
        }
        Catalogue::Forget { what, anyway } => {
            let path = if what.starts_with("outside:") { format!("/context/outside/{}", encode(&what)) } else if what.len() == 36 && what.matches('-').count() == 4 { format!("/context/links/{}", encode(&what)) } else { format!("/context/systems/{}{}", encode(&what), if anyway { "?anyway=true" } else { "" }) };
            let v = c.send(c.request(Method::DELETE, &path)).await?; if js { show::json(&v) } else { show::out("Removed. `keystead catalogue history` can bring it back.") }
        }
        Catalogue::Import { file, yes, replace, choose, system, header } => {
            let bytes = std::fs::read(&file).map_err(|e| Fail::Usage(format!("Can't read {}: {e}", file.display())))?; if header && bytes.len() > 4 << 20 { return Err(Fail::Usage("Keep the file under 4 MB. A few rows are enough: only the headings are taken".into())); }
            let content = if header { Ok(String::new()) } else { String::from_utf8(bytes.clone()) }.map_err(|e| Fail::Usage(format!("Can't read {}: {e}", file.display())))?; let name = file.file_name().map(|n| n.to_string_lossy().into_owned());
            let replace = match replace.as_deref() { None => Value::Null, Some("all") => "all".into(), Some(l) => json!(l.split(',').map(|n| n.trim().parse::<u64>().map_err(|_| Fail::Usage(format!("`{n}` isn't a number")))).collect::<Res<Vec<_>>>()?) };
            let choices: Map<String, Value> = choose.iter().map(|c| c.split_once('=').map(|(n, r)| (n.trim().to_string(), json!(r.trim()))).ok_or_else(|| Fail::Usage(format!("Write --choose number=reference, not `{c}`")))).collect::<Res<_>>()?;
            let mut b = json!({"content": content, "name": name, "dry_run": !yes, "replace": replace, "choices": choices, "system": system}); if header { use base64::Engine; b["format"] = "header".into(); b["base64"] = base64::engine::general_purpose::STANDARD.encode(&bytes).into(); }
            brought(&c.post("/context/import", &b).await?, yes, js);
        }
        Catalogue::Many { changes, yes } => {
            let v = json_arg(&changes)?; let l = if v.is_array() { v } else { v["changes"].clone() }; let Some(n) = l.as_array().map(Vec::len) else { return Err(Fail::Usage("Send a list of changes: [{\"ref\":\"deals.value\",\"body\":\"Before tax\"}]".into())) };
            if !yes { if js { show::json(&json!({"changes": l, "changed": 0})); } else { table(at(&json!({"l": l}), "l"), &["ref", "id", "title", "body", "synonyms", "owner_id", "remove"]); } eprintln!("{n} to change. Nothing was changed. Add --yes to do it."); return Ok(()); }
            let v = c.post("/context/many", &json!({"changes": l})).await?; if js { show::json(&v) } else { show::out(&format!("{} changed. `keystead catalogue history` shows each of them.", v["changed"])) }
        }
        Catalogue::Start { answers: None, text: None, .. } => {
            let v = c.get("/context/start").await?; if js { show::json(&v); return Ok(()); }
            for (k, what) in [("businesses", "What you do (business)"), ("names", "What you may call differently (names)"), ("systems", "Other systems (systems)"), ("figures", "Figures (figures)")] { show::out(what); table(at(&v, k), match k { "names" => &["ref", "name", "ideas"], "businesses" => &["key", "name"], _ => &["key", "name", "about", "here"] }); }
            eprintln!("Answer what you can: keystead catalogue start '{{\"business\":\"consulting\",\"names\":{{\"companies\":\"Members\"}}}}'");
        }
        Catalogue::Start { answers, text: from, assistant, out, yes } => {
            let f = match from { Some(p) => { let t = std::fs::read_to_string(&p).map_err(|e| Fail::Usage(format!("Can't read {}: {e}", p.display())))?; c.post("/context/start/text", &json!({"text": t, "assistant": assistant})).await? } None => c.post("/context/start", &json_arg(answers.as_deref().unwrap_or_default())?).await? };
            if let Some(n) = f["left"].as_u64().filter(|n| *n > 0) { eprintln!("{n} {} neither a word with its meaning nor a rule.", if n == 1 { "line was" } else { "lines were" }); }
            if let Some(p) = out { write_file(&p, f["content"].as_str().unwrap_or_default().as_bytes())?; if js { show::json(&json!({"file": p})) } else { show::out(&format!("Written to {}. Nothing was changed here.", p.display())) } return Ok(()); }
            brought(&c.post("/context/import", &json!({"content": f["content"], "name": f["name"], "dry_run": !yes})).await?, yes, js);
        }
    }
    Ok(())
}
