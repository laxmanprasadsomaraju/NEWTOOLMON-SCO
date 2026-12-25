//! `keystead agents …`: helpers with limits of their own, and what they ask.
use crate::{Res, client::Client, json_arg, list, show};
use clap::Subcommand;
use reqwest::Method;
use serde_json::{Map, Value, json};

#[derive(Subcommand)] pub enum Agents {
    /// Your agents. --all shows everybody's, for admins
    List { #[arg(long)] all: bool, #[arg(long)] ended: bool },
    /// What one may do, in words
    Show { id: String },
    /// Ready-made jobs: `keystead agents templates invoice`
    Templates { words: Vec<String> },
    /// Set one up from a template or from limits given as JSON, @file or -
    New { name: String, #[arg(long, required_unless_present = "rules")] template: Option<String>, #[arg(long)] rules: Option<String>, /// Last day, e.g. 2026-12-31
        #[arg(long)] until: Option<String> },
    /// Change its name, limits or end
    Change { id: String, #[arg(long)] name: Option<String>, /// JSON, @file or -
        #[arg(long)] rules: Option<String>, #[arg(long)] until: Option<String> },
    /// Stop it for now. Everything it set up stands still too
    Pause { id: String },
    /// Let a paused one work again
    Resume { id: String },
    /// End it for good
    End { id: String },
    /// How many records it sees, and the first of them
    Sees { id: String },
    /// What it did, what was refused and what it asked
    Log { id: String, /// ok, failed, refused or asked
        #[arg(long)] outcome: Option<String>, #[arg(long, default_value_t = 50)] limit: u32 },
    /// What agents ask. A person answers in the app
    Requests { /// Also those already answered
        #[arg(long)] all: bool, /// One request, with what it would do
        id: Option<String> },
    /// Take back something you asked for
    Withdraw { id: String },
    /// As an agent: ask your person for wider limits, e.g. `--area crm=change --act send=ask --why "to answer leads"`
    AskMore { #[arg(long)] why: String, #[arg(long, value_name = "AREA=LEVEL")] area: Vec<String>, #[arg(long, value_name = "ACT=ask|yes")] act: Vec<String>, #[arg(long)] project: Vec<String>, #[arg(long)] company: Vec<String>, #[arg(long)] board: Vec<String> },
}
fn pairs(l: &[String]) -> Res<Value> { l.iter().map(|p| p.split_once('=').map(|(k, v)| (k.to_string(), json!(v))).ok_or_else(|| crate::client::Fail::Usage(format!("Write `{p}` as name=value")))).collect::<Res<Map<_, _>>>().map(Value::Object) }
fn day(d: &str) -> Value { if d.len() == 10 { json!(format!("{d}T23:59:59Z")) } else { json!(d) } }
fn join(v: &Value) -> String { list(v).iter().filter_map(|x| x.as_str().map(str::to_string)).collect::<Vec<_>>().join(", ") }
fn words(w: &Value) { for (k, l) in [("view", "Looks at"), ("create", "Adds to"), ("change", "Changes"), ("delete", "Deletes"), ("asks", "Asks first"), ("alone", "Without asking"), ("hidden", "Can't see")] { let t = join(&w[k]); if !t.is_empty() { show::out(&format!("  {l:<15}{t}")); } } }
fn one(v: &Value) { show::out(&format!("{} ({}), for {}", show::cell(&v["name"]), show::cell(&v["status"]), show::cell(&v["user_name"]))); words(&v["words"]); let l = join(&v["lacks"]); if !l.is_empty() { show::out(&format!("  You have less access yourself in {l}")); } }

async fn patch(c: &Client, id: &str, b: &Value) -> Res<Value> { c.send(c.request(Method::PATCH, &format!("/agents/{id}")).json(b)).await }

pub async fn run(c: &Client, cmd: Agents, raw: bool) -> Res<()> {
    let columns = |k: &[&str]| k.iter().map(|k| k.to_string()).collect::<Vec<_>>();
    let table = |v: &Value, k: &[&str]| if raw { show::json(v) } else { show::any(&v["data"], &columns(k)) };
    match cmd {
        Agents::List { all, ended } => table(&c.get(&format!("/agents?all={all}&ended={ended}")).await?, &["id", "name", "status", "user_name", "last_used_at", "expires_at"]),
        Agents::Show { id } => { let v = c.get(&format!("/agents/{id}")).await?; if raw { show::json(&v); } else { one(&v); } }
        Agents::Templates { words: w } => { let v = c.get(&format!("/agent-templates?q={}", keystead_core::tools::encode(&w.join(" ")))).await?; if raw { show::json(&v); } else { for t in list(&v["data"]) { show::out(&format!("{}  {}\n  {}", show::cell(&t["key"]), show::cell(&t["name"]), show::cell(&t["about"]))); words(&t["words"]); } } }
        Agents::New { name, template, rules, until } => {
            let mut b = json!({"name": name}); if let Some(t) = template { b["template"] = t.into(); }
            if let Some(r) = rules { b["rules"] = json_arg(&r)?; }
            if let Some(u) = until { b["expires_at"] = day(&u); }
            let v = c.post("/agents", &b).await?; if raw { show::json(&v); } else { one(&v); show::out(&format!("\nMake its key in the app: Settings → Agents, or {}", show::cell(&v["id"]))); }
        }
        Agents::Change { id, name, rules, until } => { let mut b = json!({}); if let Some(n) = name { b["name"] = n.into(); }
            if let Some(r) = rules { b["rules"] = json_arg(&r)?; }
            if let Some(u) = until { b["expires_at"] = day(&u); } let v = patch(c, &id, &b).await?; if raw { show::json(&v); } else { one(&v); } }
        Agents::Pause { id } => { let v = patch(c, &id, &json!({"status": "paused"})).await?; if raw { show::json(&v); } else { show::out("Paused"); } }
        Agents::Resume { id } => { let v = patch(c, &id, &json!({"status": "active"})).await?; if raw { show::json(&v); } else { show::out("Working again"); } }
        Agents::End { id } => { c.send(c.request(Method::DELETE, &format!("/agents/{id}"))).await?; show::out("Ended"); }
        Agents::Sees { id } => { let v = c.get(&format!("/agents/{id}/sees")).await?; if raw { show::json(&v); } else if let Some(m) = v["sees"].as_object() { for (k, s) in m { let first = list(&s["first"]).iter().map(|x| show::cell(&x["name"])).collect::<Vec<_>>().join(", "); show::out(&format!("{k:<14}{:>6}  {first}", show::cell(&s["total"]))); } } }
        Agents::Log { id, outcome, limit } => { let o = outcome.map(|o| format!("&outcome={}", keystead_core::tools::encode(&o))).unwrap_or_default(); table(&c.get(&format!("/agents/{id}/calls?limit={limit}{o}")).await?, &["at", "what", "outcome", "note"]) }
        Agents::Requests { all, id: None } => table(&c.get(if all { "/agent-requests" } else { "/agent-requests?status=pending" }).await?, &["id", "agent_name", "title", "status", "created_at"]),
        Agents::Requests { id: Some(id), .. } => { let v = c.get(&format!("/agent-requests/{id}")).await?; if raw { show::json(&v); } else { show::out(&format!("{} ({})", show::cell(&v["title"]), show::cell(&v["status"]))); show::any(&v["preview"], &columns(&["label", "from", "value"])); if !v["note"].is_null() { show::out(&show::cell(&v["note"])); } } }
        Agents::Withdraw { id } => { let v = c.post(&format!("/agent-requests/{id}/withdraw"), &json!({})).await?; if raw { show::json(&v); } else { show::out("Taken back"); } }
        Agents::AskMore { why, area, act, project, company, board } => { let v = c.post("/agent-requests", &json!({"why": why, "areas": pairs(&area)?, "acts": pairs(&act)?, "projects": project, "companies": company, "boards": board})).await?; if raw { show::json(&v); } else { show::out(&format!("Asked. See the answer with: keystead agents requests {}", show::cell(&v["id"]))); } }
    }
    Ok(())
}
