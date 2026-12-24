//! `keystead workflows|approvals|alerts …`
use crate::{Fail, Res, client::Client, json_arg, show};
use clap::Subcommand;
use keystead_core::tools::encode;
use reqwest::Method;
use serde_json::{Value, json};

#[derive(Subcommand)] pub enum Workflows {
    /// List automations and workflows
    List { /// Board id
        #[arg(long)] board: Option<String> },
    /// What to start from: `keystead workflows create "Kickoff" --template won_deal`
    Templates,
    /// Make a draft from a template or a file
    Create { name: String, #[arg(long)] template: Option<String>, /// JSON draft, @file, or - for standard input
        #[arg(long)] draft: Option<String>, /// Board id
        #[arg(long)] board: Option<String>, #[arg(long)] folder: Option<String> },
    /// Print the draft, or what is published
    Show { id: String },
    /// Replace the draft: `keystead workflows edit <id> @flow.json`
    Edit { id: String, draft: String },
    /// List what is wrong. Exits with an error if something is
    Check { id: String },
    /// Go through it with a real item or record and undo everything
    Test { id: String, #[arg(long)] item: Option<String>, #[arg(long)] record: Option<String>, /// JSON, @file or -
        #[arg(long)] payload: Option<String>, /// step=approved, step=declined or step=timeout
        #[arg(long)] assume: Vec<String> },
    /// Make the draft live and switch it on
    Publish { id: String, #[arg(long)] note: Option<String> },
    /// Earlier versions
    Versions { id: String, /// Bring this one back as a draft
        #[arg(long)] restore: Option<u32> },
    /// Switch on
    On { id: String }, /// Switch off. Open runs hold
    Off { id: String },
    /// What ran, newest first
    Runs { /// Only this workflow
        id: Option<String>, #[arg(long)] status: Option<String>, #[arg(long, default_value_t = 50)] limit: u32 },
    /// One run step by step
    Run { run: u64 },
    /// Go on from the step that failed
    Retry { run: u64 },
    /// Stop a run that is waiting
    Cancel { run: u64 },
}
#[derive(Subcommand)] pub enum Approvals {
    /// What waits for you
    List { #[arg(long)] decided: bool },
    /// Say yes
    Approve { id: String, #[arg(long)] note: Option<String> },
    /// Say no
    Decline { id: String, #[arg(long)] note: Option<String> },
}
#[derive(Subcommand)] pub enum Alerts {
    /// Your alerts and the shared ones you get
    List,
    /// Make one: `keystead alerts create "Budgets" threshold --settings '{"measure":{"type":"project_budget"},"op":"above","value":80}'`
    Create { name: String, #[arg(value_parser = ["change", "threshold", "summary"])] kind: String, /// JSON, @file or -
        #[arg(long)] settings: String, /// Also by email
        #[arg(long)] email: bool },
    /// Remove one
    Delete { id: String },
}

fn print(v: &Value, f: &[&str], as_json: bool) { if as_json { show::json(v) } else { show::any(v, &f.iter().map(|s| s.to_string()).collect::<Vec<_>>()) } }
fn say(v: &Value, text: &str, as_json: bool) { if as_json { show::json(v) } else { show::out(text) } }
async fn patch(c: &Client, path: &str, b: &Value) -> Res<Value> { c.send(c.request(Method::PATCH, path).json(b)).await }
fn steps(v: &Value) -> String {
    let mark = |s: &str| match s { "ok" => "done   ", "failed" => "FAILED ", "waiting" => "waiting", _ => "skipped" };
    v["steps"].as_array().into_iter().flatten().map(|s| format!("{}  {}  {}", mark(s["status"].as_str().unwrap_or("")), s["path"].as_str().unwrap_or(""), s["summary"].as_str().unwrap_or(""))).collect::<Vec<_>>().join("\n")
}
pub async fn run(c: &Client, cmd: Workflows, as_json: bool) -> Res<()> {
    let at = |id: &str| format!("/automations/{}", encode(id));
    match cmd {
        Workflows::List { board } => print(&c.get(&format!("/automations{}", board.map(|b| format!("?board_id={}", encode(&b))).unwrap_or_default())).await?, &["name", "kind", "folder", "enabled", "version", "last_error", "id"], as_json),
        Workflows::Templates => print(&json!({"data": c.get("/automations/catalog").await?["templates"]}), &["key", "category", "name", "description"], as_json),
        Workflows::Create { name, template, draft, board, folder } => {
            let mut b = json!({"name": name, "kind": "workflow", "template": template, "board_id": board, "folder": folder}); if let Some(d) = draft { b["draft"] = json_arg(&d)?; }
            let v = c.post("/automations", &b).await?; say(&v, &format!("Draft {} made. Check it with `keystead workflows check {0}`.", v["id"].as_str().unwrap_or("")), as_json);
        }
        Workflows::Show { id } => { let v = c.get(&at(&id)).await?; show::json(&if v["draft"].is_object() { v["draft"].clone() } else if v["kind"] == "workflow" { json!({"triggers": v["triggers"], "conditions": v["conditions"], "flow": v["flow"], "settings": v["settings"]}) } else { v }); }
        Workflows::Edit { id, draft } => { let v = patch(c, &at(&id), &json!({"draft": json_arg(&draft)?})).await?; say(&v, "Draft saved. What is published keeps running.", as_json); }
        Workflows::Check { id } => {
            let v = c.post(&format!("{}/validate", at(&id)), &json!({})).await?; let p = v["problems"].as_array().cloned().unwrap_or_default();
            say(&v, &if p.is_empty() { "Ready to publish.".to_string() } else { p.iter().map(|p| format!("{}: {}", p["step"].as_str().unwrap_or("workflow"), p["message"].as_str().unwrap_or(""))).collect::<Vec<_>>().join("\n") }, as_json);
            if !p.is_empty() { return Err(Fail::Usage(format!("{} to fix", p.len()))); }
        }
        Workflows::Test { id, item, record, payload, assume } => {
            let mut a = json!({}); for s in &assume { let (k, v) = s.split_once('=').ok_or_else(|| Fail::Usage("Use --assume step=approved".into()))?; a[k] = v.into(); }
            let mut b = json!({"item_id": item, "record_id": record, "assume": a}); if let Some(p) = payload { b["payload"] = json_arg(&p)?; }
            let v = c.post(&format!("{}/test", at(&id)), &b).await?; say(&v, &format!("{}{}", if v["matched"] == true { "" } else { "The conditions don't match, so it would not start. If it did:\n" }, steps(&v)), as_json);
        }
        Workflows::Publish { id, note } => { let v = c.post(&format!("{}/publish", at(&id)), &json!({"note": note})).await?; say(&v, &format!("Version {} is live.{}", v["version"], v["hook_url"].as_str().map(|u| format!(" Its address, shown once: {u}")).unwrap_or_default()), as_json); }
        Workflows::Versions { id, restore: Some(n) } => { let v = c.post(&format!("{}/versions/{n}/restore", at(&id)), &json!({})).await?; say(&v, &format!("Version {n} is back as a draft."), as_json); }
        Workflows::Versions { id, restore: None } => print(&c.get(&format!("{}/versions", at(&id))).await?, &["version", "published_at", "published_by_name", "note", "open_runs"], as_json),
        Workflows::On { id } => { let v = patch(c, &at(&id), &json!({"enabled": true})).await?; say(&v, "On.", as_json); }
        Workflows::Off { id } => { let v = patch(c, &at(&id), &json!({"enabled": false})).await?; say(&v, "Off. Open runs hold until it is on again.", as_json); }
        Workflows::Runs { id, status, limit } => {
            let mut p = format!("/automation-runs?limit={limit}"); for (k, v) in [("automation_id", id), ("status", status)] { if let Some(v) = v { p += &format!("&{k}={}", encode(&v)); } }
            print(&c.get(&p).await?, &["id", "automation", "title", "status", "created_at", "error"], as_json);
        }
        Workflows::Run { run } => { let v = c.get(&format!("/automation-runs/{run}")).await?; say(&v, &format!("{}: {}\n{}", v["automation"].as_str().unwrap_or(""), v["status"].as_str().unwrap_or(""), steps(&v)), as_json); }
        Workflows::Retry { run } => { let v = c.post(&format!("/automation-runs/{run}/retry"), &json!({})).await?; say(&v, "Going on from the step that failed.", as_json); }
        Workflows::Cancel { run } => { let v = c.post(&format!("/automation-runs/{run}/cancel"), &json!({})).await?; say(&v, "Cancelled.", as_json); }
    }
    Ok(())
}
pub async fn approvals(c: &Client, cmd: Approvals, as_json: bool) -> Res<()> {
    let (id, decision, note) = match cmd {
        Approvals::List { decided } => { print(&c.get(&format!("/workflow-approvals?status={}", if decided { "decided" } else { "pending" })).await?, &["title", "message", "status", "due_at", "id"], as_json); return Ok(()); }
        Approvals::Approve { id, note } => (id, "approved", note), Approvals::Decline { id, note } => (id, "declined", note),
    };
    let v = c.post(&format!("/workflow-approvals/{}/decide", encode(&id)), &json!({"decision": decision, "note": note})).await?;
    say(&v, if decision == "approved" { "Approved." } else { "Declined." }, as_json);
    Ok(())
}
pub async fn alerts(c: &Client, cmd: Alerts, as_json: bool) -> Res<()> {
    match cmd {
        Alerts::List => print(&c.get("/alerts").await?, &["name", "kind", "enabled", "shared", "sent", "last_sent_at", "id"], as_json),
        Alerts::Create { name, kind, settings, email } => { let v = c.post("/alerts", &json!({"name": name, "kind": kind, "settings": json_arg(&settings)?, "channels": {"inbox": true, "email": email}})).await?; say(&v, "Alert made.", as_json); }
        Alerts::Delete { id } => { c.send(c.request(Method::DELETE, &format!("/alerts/{}", encode(&id)))).await?; say(&json!({"deleted": true}), "Removed.", as_json); }
    }
    Ok(())
}
