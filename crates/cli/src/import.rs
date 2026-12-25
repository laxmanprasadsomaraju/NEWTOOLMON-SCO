//! `keystead import`: the same steps as the wizard, for terminals and scripts.
use crate::{ask, board, client::{Client, Fail, Res, usage}, json_arg, show};
use clap::{Args, Subcommand};
use keystead_core::tools::encode;
use reqwest::{Method, multipart::{Form, Part}};
use serde_json::{Value, json};
use std::{io::{IsTerminal, Read, Seek, SeekFrom, Write}, path::{Path, PathBuf}, time::{Duration, Instant}};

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
    /// Files sent with `keystead import FILE`, with their progress
    Jobs, /// One of them: its counts, its rejected rows, or something to do with it
    Job { id: String, /// Save the rows that were rejected, with the reason beside each
        #[arg(long, value_name = "FILE")] rejected: Option<PathBuf>, /// Remove what it created
        #[arg(long, conflicts_with_all = ["cancel", "resume"])] undo: bool, /// Stop it
        #[arg(long)] cancel: bool, /// Go on where it stopped; with FILE, send the rest of it first
        #[arg(long, value_name = "FILE", num_args = 0..=1, conflicts_with = "cancel")] resume: Option<Option<PathBuf>> },
}
pub const EXAMPLES: &str = "Examples:\n  keystead import clients.csv --into companies\n  keystead import hours.csv --into time_entries --source oldtool --upsert\n  keystead import tasks.xlsx --board Roadmap --create-missing --rejected fix.csv\n  keystead import everything.zip --into all\n  keystead import file export.csv        the wizard's steps, with a suggested mapping";
/// A file of any size: sent in pieces, worked through on the server, thousands of rows a second.
#[derive(Args)]
pub struct Load { /// CSV, NDJSON, JSON, Excel, or a zip with one file per record type
    path: Option<PathBuf>, /// Record type, e.g. companies; `all` for a zip
    #[arg(long, conflicts_with = "board")] into: Option<String>, /// Board name or id: rows become items
    #[arg(long)] board: Option<String>, /// Change records that are here, add the others
    #[arg(long)] upsert: bool, /// Only change records that are here
    #[arg(long, conflicts_with = "upsert")] update: bool, /// System the ids in the column external_id come from; keep it the same every time
    #[arg(long)] source: Option<String>, /// Fields that say which record a row is, e.g. email
    #[arg(long, value_delimiter = ',')] match_on: Vec<String>, /// Which column goes where: --map "Client=company_id" or --map "Notes=skip"
    #[arg(long, value_name = "COLUMN=FIELD")] map: Vec<String>, /// How to read 03/04/2024
    #[arg(long, value_parser = ["dmy", "mdy"])] date_order: Option<String>, /// How to read 1.234
    #[arg(long, value_parser = [".", ","])] decimal: Option<String>, /// Sheet of an Excel file; the first if left out
    #[arg(long)] sheet: Option<String>, /// Boards: add groups and choices that aren't there
    #[arg(long)] create_missing: bool, /// Ignore created_at and created_by in the file
    #[arg(long)] no_history: bool, /// Save rejected rows here, to correct and import again
    #[arg(long, value_name = "FILE")] rejected: Option<PathBuf>, /// Return once the file is there
    #[arg(long)] no_wait: bool }

const PIECE: usize = 8 * 1024 * 1024;
pub fn size(n: u64) -> String { if n < 1_000_000 { format!("{} KB", n.div_ceil(1000)) } else { format!("{:.1} MB", n as f64 / 1e6) } }
fn progress(s: &str) { if std::io::stderr().is_terminal() { eprint!("\r{s:<70}"); } }
fn done() { if std::io::stderr().is_terminal() { eprint!("\r{:70}\r", ""); } }

pub async fn load(c: &Client, o: Load, js: bool) -> Res<()> {
    let Some(path) = &o.path else { return usage("Which file? `keystead import clients.csv --into companies`") };
    let f = std::fs::File::open(path).map_err(|e| Fail::Usage(format!("Can't read {}: {e}", path.display())))?;
    let mut b = json!({"name": path.file_name().map(|n| n.to_string_lossy()), "operation": if o.upsert { "upsert" } else if o.update { "update" } else { "create" }, "create_missing": o.create_missing});
    match (&o.into, &o.board) { (_, Some(x)) => b["board_id"] = board(c, x).await?.into(), (Some(t), None) => b["target"] = t.as_str().into(), _ => return usage("Say where the rows go: --into companies, or --board \"Roadmap\". For a suggested mapping, use `keystead import file`.") }
    for (k, v) in [("source", &o.source), ("date_order", &o.date_order), ("decimal", &o.decimal), ("sheet", &o.sheet)] { if let Some(v) = v { b[k] = v.as_str().into(); } }
    if !o.match_on.is_empty() { b["match_on"] = json!(o.match_on); }
    if o.no_history { b["history"] = false.into(); }
    if !o.map.is_empty() { let mut m = serde_json::Map::new(); for x in &o.map { let Some((k, v)) = x.rsplit_once('=') else { return usage(format!("--map is COLUMN=FIELD, not `{x}`")) }; m.insert(k.trim().into(), v.trim().into()); } b["mapping"] = m.into(); }
    let j = c.post("/bulk/jobs", &b).await?; let id = j["id"].as_str().unwrap_or_default().to_string();
    if let Err(e) = send(c, &id, f, 0).await { eprintln!("The file isn't all there yet. Go on with: keystead import job {id} --resume {}", path.display()); return Err(e); }
    if let Err(e) = c.post(&format!("/bulk/jobs/{id}/run"), &json!({})).await { let _ = c.post(&format!("/bulk/jobs/{id}/cancel"), &json!({})).await; return Err(e); }
    if o.no_wait { let v = c.get(&format!("/bulk/jobs/{id}")).await?; if js { show::json(&v) } else { show::out(&format!("On its way. Follow it with: keystead import job {id}")) } return Ok(()); }
    follow(c, &id, o.rejected.as_deref(), js).await
}
/// Sends the file from `at`. A piece that didn't arrive is sent again from where the server says it is.
async fn send(c: &Client, id: &str, mut f: std::fs::File, mut at: u64) -> Res<()> {
    let io = |e: std::io::Error| Fail::Usage(format!("Can't read the file: {e}")); let total = f.metadata().map_err(io)?.len(); let mut lost = 0;
    while at < total || total == 0 {
        f.seek(SeekFrom::Start(at)).map_err(io)?; let mut b = Vec::with_capacity(PIECE.min((total - at) as usize)); (&mut f).take(PIECE as u64).read_to_end(&mut b).map_err(io)?; if b.is_empty() { break; }
        match c.send(c.request(Method::PUT, &format!("/bulk/jobs/{id}/data?offset={at}")).header("content-type", "application/octet-stream").body(b)).await {
            Ok(v) => { at = v["bytes"].as_u64().unwrap_or(total); lost = 0; progress(&format!("Sending… {} of {}", size(at), size(total))); }
            Err(Fail::Network(m)) => { lost += 1; if lost > 8 { done(); return Err(Fail::Network(m)); } tokio::time::sleep(Duration::from_secs(1 << lost.min(5))).await; if let Ok(v) = c.get(&format!("/bulk/jobs/{id}")).await { at = v["bytes"].as_u64().unwrap_or(at); } }
            Err(e) => { done(); return Err(e); }
        }
    }
    done(); Ok(())
}
async fn follow(c: &Client, id: &str, rejected: Option<&Path>, js: bool) -> Res<()> {
    let (mut lost, mut pause) = (0, 100);
    let v = loop {
        match c.get(&format!("/bulk/jobs/{id}")).await {
            Ok(v) if !matches!(v["status"].as_str(), Some("queued" | "running" | "undoing")) => break v,
            Ok(v) => { lost = 0; progress(&format!("{:.0} %  {} rows{}", v["progress"].as_f64().unwrap_or(0.0) * 100.0, v["rows"], v["rows_per_second"].as_u64().map(|n| format!(", {n} a second")).unwrap_or_default())); }
            Err(Fail::Network(m)) => { lost += 1; if lost > 20 { done(); return Err(Fail::Network(format!("{m}. The import carries on; see `keystead import job {id}`."))); } }
            Err(e) => { done(); return Err(e); }
        }
        tokio::time::sleep(Duration::from_millis(pause)).await; pause = (pause * 3 / 2).min(1000);
    };
    done(); if js { show::json(&v) } else { told(&v) }
    if v["rejected"].as_u64().unwrap_or(0) > 0 {
        match rejected { Some(p) => { rows(c, id, p).await?; eprintln!("Correct them there and import that file the same way."); } None if !js => {
            let r = c.get(&format!("/bulk/jobs/{id}/rejected?limit=20")).await?; for x in r["data"].as_array().into_iter().flatten() { eprintln!("  row {}{}: {}", x["row"], x["field"].as_str().map(|f| format!(", {}", show::clean(f))).unwrap_or_default(), show::cell(&x["message"])); }
            eprintln!("Save them all, to correct and import again: keystead import job {id} --rejected fix.csv"); } _ => {} }
        return Err(Fail::Api("Some rows were rejected".into()));
    }
    if matches!(v["status"].as_str(), Some("done" | "undone")) { Ok(()) } else { Err(Fail::Api(v["message"].as_str().unwrap_or("It didn't finish").into())) }
}
async fn rows(c: &Client, id: &str, p: &Path) -> Res<()> {
    let f = match p.extension().and_then(|e| e.to_str()).map(str::to_lowercase).as_deref() { Some(e @ ("xlsx" | "ndjson" | "json" | "xml")) => e.to_string(), _ => "csv".into() };
    save(c, &format!("/bulk/jobs/{id}/rejected?format={f}"), Some(p)).await?; eprintln!("Rejected rows saved to {}", p.display()); Ok(())
}
fn told(v: &Value) { show::out(&format!("{} ({}): created {}, updated {}, unchanged {}, rejected {}{}.", v["name"].as_str().map(show::clean).unwrap_or_else(|| "Import".into()), show::cell(&v["status"]), v["created"], v["updated"], v["unchanged"], v["rejected"], v["rows_per_second"].as_u64().map(|n| format!(", {n} rows a second")).unwrap_or_default())); }

/// Writes an answer of any length to a file, which only appears once it is whole, or to standard output.
pub async fn save(c: &Client, path: &str, to: Option<&Path>) -> Res<u64> {
    let mut r = c.request(Method::GET, path).timeout(Duration::from_secs(24 * 3600)).send().await.map_err(|e| crate::client::offline(&c.url, &e))?;
    if !r.status().is_success() { return Err(c.refusal(r).await); }
    let tmp = to.map(|p| { let mut n = p.as_os_str().to_owned(); n.push(".part"); PathBuf::from(n) }); let io = |e: std::io::Error| Fail::Usage(format!("Can't write: {e}"));
    let mut f: Box<dyn Write> = match &tmp { Some(p) => Box::new(std::io::BufWriter::new(std::fs::File::create(p).map_err(io)?)), None => Box::new(std::io::stdout()) };
    let (mut n, mut last) = (0u64, Instant::now());
    let end = loop { match r.chunk().await { Ok(Some(b)) => { if let Err(e) = f.write_all(&b) { break Err(io(e)); } n += b.len() as u64; if to.is_some() && last.elapsed() > Duration::from_millis(200) { progress(&format!("Receiving… {}", size(n))); last = Instant::now(); } } Ok(None) => break f.flush().map_err(io), Err(_) => break Err(Fail::Network("The download broke off. Run it again.".into())) } };
    drop(f); done(); if let (Some(t), Some(p)) = (&tmp, to) { match end { Ok(()) => std::fs::rename(t, p).map_err(io)?, Err(e) => { let _ = std::fs::remove_file(t); return Err(e); } } } else { end? } Ok(n)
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
        Import::Jobs => { let v = c.get("/bulk/jobs").await?; if js { show::json(&v) } else { show::any(&v, &["name".into(), "target".into(), "status".into(), "rows".into(), "rejected".into(), "created_at".into(), "id".into()]) } }
        Import::Job { id, rejected, undo, cancel, resume } => {
            let id = encode(&id);
            if cancel { let v = c.post(&format!("/bulk/jobs/{id}/cancel"), &json!({})).await?; if js { show::json(&v) } else { told(&v) } return Ok(()); }
            if undo { c.post(&format!("/bulk/jobs/{id}/undo"), &json!({})).await?; return follow(c, &id, None, js).await; }
            if let Some(f) = resume {
                if let Some(p) = f { let at = c.get(&format!("/bulk/jobs/{id}")).await?["bytes"].as_u64().unwrap_or(0); send(c, &id, std::fs::File::open(&p).map_err(|e| Fail::Usage(format!("Can't read {}: {e}", p.display())))?, at).await?; }
                c.post(&format!("/bulk/jobs/{id}/run"), &json!({})).await?; return follow(c, &id, rejected.as_deref(), js).await;
            }
            if let Some(p) = rejected { return rows(c, &id, &p).await; }
            let v = c.get(&format!("/bulk/jobs/{id}")).await?; if js { show::json(&v) } else { told(&v); if let Some(m) = v["message"].as_str() { eprintln!("{}", show::clean(m)); } }
        }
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
