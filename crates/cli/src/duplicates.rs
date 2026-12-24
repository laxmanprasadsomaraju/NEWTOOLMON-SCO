//! `keystead duplicates …`
use crate::{Fail, Res, ask, client::Client, json_arg, list, show};
use clap::Subcommand;
use keystead_core::tools::encode;
use serde_json::{Value, json};
use std::io::IsTerminal;

#[derive(Subcommand)] pub enum Duplicates {
    /// Pairs that look like the same record, surest first
    List { /// companies, contacts, products, deals or projects
        resource: Option<String>, #[arg(long, value_parser = ["certain", "likely", "possible"])] level: Option<String>, /// Those marked as different
        #[arg(long)] dismissed: bool, #[arg(long, default_value_t = 50)] limit: u32 },
    /// Compare what changed since the last time. Also happens every day
    Scan { /// Compare every record again (admins)
        #[arg(long)] all: bool },
    /// Is there one already? `keystead duplicates check companies name=Globex website=globex.example`
    Check { resource: String, #[command(flatten)] data: crate::DataArgs },
    /// Merge one record into another. Shows what happens and asks first
    Merge { resource: String, /// Id of the record that stays
        keep: String, /// Id of the one that goes into it
        remove: String, /// Fields to set, as JSON or @file, where the suggestion isn't right
        #[arg(long)] values: Option<String>, /// Only show what would happen
        #[arg(long)] preview: bool, /// Don't ask
        #[arg(long, short)] yes: bool },
    /// Merge every certain pair into the more complete record. Asks first
    MergeCertain { resource: String, /// Don't ask
        #[arg(long, short)] yes: bool },
    /// Merges made, and until when they can be undone
    Merges { resource: Option<String> },
    /// Undo a merge (30 days)
    Undo { id: String },
    /// Two records are different: don't report the pair again
    Dismiss { id: String },
    /// Report a dismissed pair again
    Reopen { id: String },
}

fn sure(what: &str, yes: bool) -> Res<()> {
    if yes { return Ok(()); }
    if !std::io::stdin().is_terminal() { return Err(Fail::Usage("Add --yes to merge without being asked.".into())); }
    if matches!(ask(&format!("{what} [y/N]"), false)?.to_lowercase().as_str(), "y" | "yes") { Ok(()) } else { Err(Fail::Usage("Nothing was merged.".into())) }
}
fn why(v: &Value) -> String { v["reasons"].as_array().into_iter().flatten().map(|r| show::cell(&r["text"])).collect::<Vec<_>>().join(", ") }
fn plan(v: &Value) {
    eprintln!("“{}” goes into “{}”.", show::cell(&v["remove"]["title"]), show::cell(&v["keep"]["title"]));
    for f in v["fields"].as_array().into_iter().flatten().filter(|f| f["result"] != f["keep"]) { eprintln!("  {}: {}", show::cell(&f["field"]), show::cell(&f["result"])); }
    let moved: Vec<String> = v["moved"].as_array().into_iter().flatten().map(|m| format!("{} {}", m["count"], show::cell(&m["label"]).to_lowercase())).collect(); if !moved.is_empty() { eprintln!("  Moves: {}", moved.join(", ")); }
    for w in v["warnings"].as_array().into_iter().flatten() { eprintln!("  Note: {}", show::cell(w)); }
}

pub async fn run(c: &Client, cmd: Duplicates, js: bool) -> Res<()> {
    let head = |h: &[&str]| h.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    match cmd {
        Duplicates::List { resource, level, dismissed, limit } => {
            let mut p = format!("/duplicates?limit={limit}"); for (k, v) in [("resource", resource), ("level", level), ("status", dismissed.then(|| "dismissed".into()))] { if let Some(v) = v { p += &format!("&{k}={}", encode(&v)); } }
            let v = c.get(&p).await?; if js { show::json(&v); return Ok(()); }
            show::table(&head(&["level", "first", "second", "why", "first id", "second id", "pair"]), &list(&v).iter().map(|p| vec![show::cell(&p["level"]), show::cell(&p["a"]["title"]), show::cell(&p["b"]["title"]), why(p), show::cell(&p["a"]["id"]), show::cell(&p["b"]["id"]), show::cell(&p["id"])]).collect::<Vec<_>>());
            if v["total"].as_u64() > Some(list(&v).len() as u64) { eprintln!("{} in all. Show more with --limit.", v["total"]); }
        }
        Duplicates::Scan { all } => { let v = c.post("/duplicates/scan", &json!({"all": all})).await?; if js { show::json(&v) } else { show::out(&if v["done"] == true { format!("Checked {} changed records. See `keystead duplicates list`.", v["checked"]) } else { format!("Checking {} records. This goes on by itself.", v["checked"]) }) } }
        Duplicates::Check { resource, data } => {
            let v = c.post("/duplicates/check", &json!({"resource": resource, "data": crate::fields(c, &resource, &data).await?})).await?; if js { show::json(&v); return Ok(()); }
            let m = v["matches"].as_array().cloned().unwrap_or_default(); if m.is_empty() { show::out("Nothing like it."); return Ok(()); }
            show::table(&head(&["level", "record", "why", "id"]), &m.iter().map(|m| vec![show::cell(&m["level"]), show::cell(&m["title"]), why(m), show::cell(&m["id"])]).collect::<Vec<_>>());
        }
        Duplicates::Merge { resource, keep, remove, values, preview, yes } => {
            let b = json!({"resource": resource, "keep": keep, "remove": remove, "values": values.as_deref().map(json_arg).transpose()?.unwrap_or_else(|| json!({}))});
            if preview || !yes {
                let v = c.post("/duplicates/merge-preview", &b).await?; if preview && js { show::json(&v); return Ok(()); }
                plan(&v); let stop: Vec<String> = v["blockers"].as_array().into_iter().flatten().map(show::cell).collect(); if !stop.is_empty() { return Err(Fail::Api(stop.join(" "))); }
                if preview { return Ok(()); }
                sure("Merge them?", false)?;
            }
            let v = c.post("/duplicates/merge", &b).await?; if js { show::json(&v) } else { show::out(&format!("Merged into “{}”. Undo with: keystead duplicates undo {}", show::cell(&v["keep"]["title"]), show::cell(&v["merge_id"]))) }
        }
        Duplicates::MergeCertain { resource, yes } => {
            let s = c.get("/duplicates/summary").await?; let n = list(&s).iter().find(|x| x["resource"] == resource.as_str()).map_or(0, |x| x["certain"].as_u64().unwrap_or(0));
            if n > 0 { sure(&format!("Merge {n} certain pair{} of {resource}?", if n == 1 { "" } else { "s" }), yes)?; }
            let v = c.post("/duplicates/merge-certain", &json!({"resource": resource})).await?; if js { show::json(&v); return Ok(()); }
            show::out(&format!("Merged {}, refused {}, left {}.", list(&v["merged"]).len(), list(&v["refused"]).len(), v["left"])); for r in list(&v["refused"]) { eprintln!("  {}: {}", show::cell(&r["title"]), show::cell(&r["message"])); }
        }
        Duplicates::Merges { resource } => {
            let v = c.get(&resource.map_or("/duplicates/merges".into(), |r| format!("/duplicates/merges?resource={}", encode(&r)))).await?; if js { show::json(&v); return Ok(()); }
            show::table(&head(&["merged", "into", "by", "at", "undo until", "id"]), &list(&v).iter().map(|m| vec![show::cell(&m["title"]), show::cell(&m["into"]["title"]), show::cell(&m["by"]), show::cell(&m["created_at"]), if m["undone_at"].is_null() { show::cell(&m["undo_until"]) } else { "undone".into() }, show::cell(&m["id"])]).collect::<Vec<_>>());
        }
        Duplicates::Undo { id } => { let v = c.post(&format!("/duplicates/merges/{}/undo", encode(&id)), &json!({})).await?; if js { show::json(&v) } else { show::out(format!("Restored {}. {}", show::cell(&v["restored"]), show::cell(&v["note"])).trim()) } }
        Duplicates::Dismiss { id } => { let v = c.post(&format!("/duplicates/{}/dismiss", encode(&id)), &json!({})).await?; if js { show::json(&v) } else { show::out("Won't be reported again.") } }
        Duplicates::Reopen { id } => { let v = c.post(&format!("/duplicates/{}/reopen", encode(&id)), &json!({})).await?; if js { show::json(&v) } else { show::out("Reported again.") } }
    }
    Ok(())
}
