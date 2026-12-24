//! `keystead import`: the same steps as the wizard, for terminals and scripts.
use crate::{ask, board, client::{Client, Fail, Res, usage}, json_arg, show};
use clap::{Args, Subcommand};
use keystead_core::tools::encode;
use reqwest::{Method, multipart::{Form, Part}};
use serde_json::{Value, json};
use std::{io::IsTerminal, path::PathBuf, time::Duration};

#[derive(Subcommand)]
pub enum Import {
    /// Import a CSV, Excel or JSON file, or another tool's export
    File { path: PathBuf, /// Where the file came from (see `import sources`); detected if left out
        #[arg(long)] source: Option<String>, #[command(flatten)] go: Go },
    /// Pull everything from another tool's API. Asks for credentials, which are used for this import only and never stored
    Service { /// See `import sources`
        name: String, #[arg(long)] no_comments: bool, /// Leave attachments where they are
        #[arg(long)] no_files: bool, #[command(flatten)] go: Go },
    /// Create and update records from a bundle file (see docs/MIGRATING.md)
    Bundle { path: PathBuf, /// When a record is already here under another id; replaces `existing` in the file
        #[arg(long, value_parser = ["update", "skip", "create", "ask"])] existing: Option<String>, /// Check everything, change nothing
        #[arg(long)] dry_run: bool },
    /// What can be imported
    Sources, /// Earlier imports
    List, /// Progress and problems of one import
    Status { id: String }, /// Remove what an import created
    Rollback { id: String },
}
#[derive(Args)]
pub struct Go { /// Import into this board (name or id)
    #[arg(long, conflicts_with_all = ["into", "mapping"])] board: Option<String>, /// Import as this record type, e.g. contacts
    #[arg(long, conflicts_with = "mapping")] into: Option<String>, /// Mapping JSON, or @file
    #[arg(long)] mapping: Option<String>, /// When a record already exists: update it, skip the row, create another, or leave it out until you decide
    #[arg(long, value_parser = ["update", "skip", "create", "ask"])] existing: Option<String>, /// Show what would be imported, then stop
    #[arg(long)] preview: bool, /// Don't ask for confirmation
    #[arg(long, short)] yes: bool }

pub async fn run(c: &Client, cmd: Import, js: bool) -> Res<()> {
    let read = |p: &PathBuf| std::fs::read(p).map_err(|e| Fail::Usage(format!("Can't read {}: {e}", p.display())));
    match cmd {
        Import::Sources => { let v = c.get("/import/sources").await?; if js { show::json(&v) } else { show::table(&["source".into(), "kind".into(), "what".into(), "how to get it".into()], &v.as_array().into_iter().flatten().map(|s| ["key", "kind", "label", "help"].iter().map(|k| show::cell(&s[*k])).collect()).collect::<Vec<_>>()) } }
        Import::List => { let v = c.get("/import").await?; if js { show::json(&v) } else { show::any(&v, &["name".into(), "source".into(), "status".into(), "created_at".into(), "id".into()]) } }
        Import::Status { id } => { let v = c.get(&format!("/import/{}", encode(&id))).await?; if js { show::json(&v) } else { report(&v) } }
        Import::Rollback { id } => { let v = c.post(&format!("/import/{}/rollback", encode(&id)), &json!({})).await?; if js { show::json(&v) } else { show::out(&format!("Removed: {}. Kept because others use them: {}.", counts(&v["deleted"]), v["kept"])) } }
        Import::Bundle { path, existing, dry_run } => {
            let mut b: Value = serde_json::from_slice(&read(&path)?).map_err(|e| Fail::Usage(format!("Not valid JSON: {e}")))?; if dry_run && b.is_object() { b["dry_run"] = true.into(); }
            if let Some(e) = existing.filter(|_| b.is_object()) { b["existing"] = e.into(); }
            let v = c.post("/import/bundle", &b).await?; if js { show::json(&v) } else { show::out(&format!("{}Created {}, updated {}, unchanged {}, failed {}.", if dry_run { "Dry run. " } else { "" }, v["created"], v["updated"], v["unchanged"], v["failed"])); for e in v["errors"].as_array().into_iter().flatten() { eprintln!("  {} {}: {}", show::cell(&e["type"]), show::cell(&e["external_id"]), show::cell(&e["message"])); }
                for u in v["unsure"].as_array().into_iter().flatten() { eprintln!("  {} {} looks like {} ({}){}", show::cell(&u["type"]), show::cell(&u["external_id"]), show::cell(&u["candidates"][0]["title"]), show::cell(&u["candidates"][0]["id"]), if u["written"] == true { ", added as new" } else { ", left out. Set \"match\" on it to decide" }); } }
            if v["failed"].as_u64() != Some(0) { return Err(Fail::Api("Some records failed".into())); }
        }
        Import::File { path, source, go } => {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(); let mut f = Form::new(); if let Some(s) = source { f = f.text("source", s); }
            let f = f.part("file", Part::bytes(read(&path)?).file_name(name)); let j = c.send(c.request(Method::POST, "/import/analyze").multipart(f)).await?; proceed(c, j, go, js).await?;
        }
        Import::Service { name, no_comments, no_files, go } => {
            let all = c.get("/import/sources").await?; let s = all.as_array().into_iter().flatten().find(|s| s["key"] == name.as_str() && s["kind"] == "api").ok_or_else(|| Fail::NotFound(format!("No service `{name}`. See `keystead import sources`.")))?;
            let mut creds = json!({});
            for f in s["fields"].as_array().into_iter().flatten() {
                let k = f["name"].as_str().unwrap_or_default();
                // Environment or prompt, never an argument: those end up in shell history and process lists.
                creds[k] = match std::env::var(format!("KEYSTEAD_IMPORT_{}", k.to_uppercase())) { Ok(v) if !v.is_empty() => v, _ => ask(&format!("{} ({})", show::cell(&f["label"]), show::cell(&f["help"])), f["type"] == "password")? }.into();
            }
            let j = c.post("/import/analyze", &json!({"source": name, "credentials": creds, "options": {"include_comments": !no_comments, "include_files": !no_files}})).await?; proceed(c, j, go, js).await?;
        }
    }
    Ok(())
}
fn counts(v: &Value) -> String { let s: Vec<String> = v.as_object().into_iter().flatten().map(|(k, n)| format!("{n} {k}")).collect(); if s.is_empty() { "nothing".into() } else { s.join(", ") } }

/// Polls until the job leaves `busy`. A dropped connection doesn't stop the import, so a few are forgiven.
async fn wait(c: &Client, mut j: Value, busy: &str) -> Res<Value> {
    let id = encode(j["job_id"].as_str().or(j["id"].as_str()).unwrap_or_default()); let (mut lost, mut pause) = (0, 150);
    while j["status"] == busy || j["status"].is_null() {
        if std::io::stderr().is_terminal() { let s = &j["stats"]; eprint!("\r{busy}… {}   ", s.get("processed").or(s.get("fetched")).map(Value::to_string).unwrap_or_default()); }
        tokio::time::sleep(Duration::from_millis(pause)).await; pause = (pause * 3 / 2).min(2000);
        match c.get(&format!("/import/{id}")).await { Ok(v) => { j = v; lost = 0; } Err(Fail::Network(m)) => { lost += 1; if lost > 10 { return Err(Fail::Network(format!("{m}. The import carries on; see `keystead import status {id}`."))); } } Err(e) => return Err(e) }
    }
    if std::io::stderr().is_terminal() { eprint!("\r{:40}\r", ""); } Ok(j)
}
async fn proceed(c: &Client, j: Value, go: Go, js: bool) -> Res<()> {
    let j = wait(c, j, "analyzing").await?; let id = j["job_id"].as_str().unwrap_or_default().to_string();
    if j["status"] == "failed" { return Err(Fail::Api(show::cell(&j["errors"][0]["message"]))); }
    let tables = j["tables"].as_array().cloned().unwrap_or_default();
    let mapping = if let Some(m) = &go.mapping { json_arg(m)? } else if go.board.is_some() || go.into.is_some() {
        let mut t = json!({"target": go.into.as_deref().unwrap_or("board")}); if let Some(b) = &go.board { t["board_id"] = board(c, b).await?.into(); }
        json!({"tables": tables.iter().filter(|t| t["rows"] != 0).filter_map(|x| Some((x["name"].as_str()?.to_string(), t.clone()))).collect::<serde_json::Map<_, _>>()})
    } else { json!({}) };
    if !js { for t in &tables {
        let name = show::cell(&t["name"]); let to = mapping["tables"][t["name"].as_str().unwrap_or_default()]["target"].as_str().or(t["suggested_target"].as_str()).unwrap_or_default().to_string();
        eprintln!("{name}: {} rows → {}", t["rows"], if to == "board" { "a board" } else { &to });
        if go.preview { let s = c.post(&format!("/import/{id}/suggest"), &json!({"table": t["name"], "target": to, "board_id": mapping["tables"][t["name"].as_str().unwrap_or_default()]["board_id"]})).await?; show::table(&["column".into(), "type".into(), "becomes".into(), "example".into()], &t["columns"].as_array().into_iter().flatten().map(|k| vec![show::cell(&k["name"]), show::cell(&k["suggested_type"]), show::cell(&s["columns"][k["name"].as_str().unwrap_or_default()]["target"]), show::cell(&k["sample"][0])]).collect::<Vec<_>>()); show::out(""); }
    } }
    // A choice for every table that has none of its own; tables left to the suggestion have to be named to carry it.
    let mut mapping = mapping;
    if let Some(e) = &go.existing {
        if mapping["tables"].is_null() { mapping["tables"] = tables.iter().filter(|t| t["rows"] != 0).filter_map(|t| Some((t["name"].as_str()?.to_string(), json!({"target": t["suggested_target"]})))).collect::<serde_json::Map<_, _>>().into(); }
        for t in mapping["tables"].as_object_mut().into_iter().flatten() { if t.1["existing"].is_null() && t.1["target"] != "skip" { t.1["existing"] = e.clone().into(); } }
    }
    let found = if go.preview || !js { c.post(&format!("/import/{id}/preview"), &json!({"mapping": mapping})).await? } else { Value::Null };
    if !js { for t in found["tables"].as_array().into_iter().flatten() {
        eprintln!("{}: {} new, {} already here, {} unsure, {} twice in the file", show::cell(&t["name"]), t["new"], t["matched"], t["unsure"], t["in_file"]);
        for u in t["unsure_rows"].as_array().into_iter().flatten().take(20) { let k = &u["candidates"][0]; eprintln!("  row {} “{}” looks like “{}” ({})", u["row"], show::cell(&u["title"]), show::cell(&k["title"]), if k["row"].is_null() { show::cell(&k["id"]) } else { format!("row:{}", k["row"]) }); }
    } }
    if go.preview { if js { let mut j = j; j["preview"] = found["tables"].clone(); show::json(&j); } else { eprintln!("Nothing imported yet. Run again without --preview, or adjust with --mapping."); } return Ok(()); }
    if !go.yes && std::io::stdin().is_terminal() && !matches!(ask("Import? [y/N]", false)?.to_lowercase().as_str(), "y" | "yes") { return usage("Cancelled"); }
    c.post(&format!("/import/{id}/run"), &json!({"mapping": mapping})).await?; let v = wait(c, json!({"id": id, "status": "running"}), "running").await?;
    if js { show::json(&v) } else { report(&v) }
    if v["status"] != "done" || v["stats"]["failed"].as_u64().unwrap_or(0) > 0 { return Err(Fail::Api("Not everything was imported. Fix the rows above and run it again: what is already in won't be duplicated.".into())); } Ok(())
}
fn report(v: &Value) {
    let s = &v["stats"]; let n = |k: &str| s[k].as_u64().unwrap_or(0); show::out(&format!("{} ({}): created {}, updated {}, unchanged {}, failed {}.", show::cell(&v["name"]), show::cell(&v["status"]), n("created"), n("updated"), n("skipped"), n("failed")));
    if n("files_total") > 0 { show::out(&format!("Files copied: {} of {}.", n("files"), n("files_total"))); }
    let e = v["errors"].as_array().cloned().unwrap_or_default(); for e in e.iter().take(20) { eprintln!("  {}: {} row {}{}: {}", show::cell(&e["severity"]), show::cell(&e["table"]), show::cell(&e["row"]), e["column"].as_str().map(|c| format!(", {}", show::clean(c))).unwrap_or_default(), show::cell(&e["message"])); }
    if e.len() > 20 { eprintln!("  … and {} more (--json shows them all)", e.len() - 20); } show::out(&format!("Undo with: keystead import rollback {}", show::cell(&v["id"])));
}
