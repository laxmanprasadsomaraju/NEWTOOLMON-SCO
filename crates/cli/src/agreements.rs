//! `keystead agreements …`
#![allow(clippy::possible_missing_else)] // guards read best one per phrase, on one line
use crate::{Fail, Res, ask, client::Client, list, show, write_file};
use clap::Subcommand;
use keystead_core::tools::encode;
use reqwest::Method;
use serde_json::{Value, json};
use std::io::IsTerminal;

#[derive(Subcommand)] pub enum Agreements {
    /// List agreements
    List { /// draft, sent, completed, …
        #[arg(long)] status: Option<String>, #[arg(long, short)] q: Option<String>, #[arg(long, default_value_t = 50)] limit: u32 },
    /// Show one with its recipients
    Show { id: String },
    /// What is missing before it can be sent
    Check { id: String },
    /// Send it for signature. Asks first
    Send { id: String, #[arg(long)] message: Option<String>, /// Don't ask
        #[arg(long, short)] yes: bool },
    /// Remind those whose turn it is. Asks first
    Remind { id: String, /// Don't ask
        #[arg(long, short)] yes: bool },
    /// Stop it: all links die
    Void { id: String, #[arg(long)] reason: String },
    /// Check that nothing changed since signing. Exits with an error if something did
    Verify { id: String },
    /// Save the signed copy, the certificate or a preview
    Download { id: String, #[arg(long, default_value = "signed", value_parser = ["signed", "certificate", "preview"])] what: String, #[arg(long, short)] output: std::path::PathBuf },
}

/// Mails to other people go out only after a yes.
async fn sure(c: &Client, path: &str, what: &str, yes: bool) -> Res<()> {
    if yes { return Ok(()); }
    if !std::io::stdin().is_terminal() { return Err(Fail::Usage(format!("This mails people. Add --yes to {what} without being asked."))); }
    let v = c.get(&format!("{path}/full")).await?; let to: Vec<String> = v["recipients"].as_array().into_iter().flatten().map(|r| format!("{} <{}>", r["name"].as_str().unwrap_or(""), r["email"].as_str().unwrap_or("no address"))).collect();
    eprintln!("“{}” goes to {}.", v["agreement"]["title"].as_str().unwrap_or(""), to.join(", "));
    if matches!(ask(&format!("Really {what}? (yes/no)"), false)?.to_lowercase().as_str(), "y" | "yes") { Ok(()) } else { Err(Fail::Usage("Nothing was sent.".into())) }
}
pub async fn run(c: &Client, cmd: Agreements, as_json: bool) -> Res<()> {
    let print = |v: &Value, f: &[&str]| if as_json { show::json(v) } else { show::any(v, &f.iter().map(|s| s.to_string()).collect::<Vec<_>>()) };
    let at = |id: &str| format!("/agreements/{}", encode(id));
    match cmd {
        Agreements::List { status, q, limit } => {
            let mut p = format!("/r/agreements?limit={limit}&sort=-created_at"); if let Some(s) = status { p += &format!("&filter={}", encode(&json!({"field": "status", "op": "eq", "value": s}).to_string())); } if let Some(q) = q { p += &format!("&q={}", encode(&q)); }
            print(&c.get(&p).await?, &["number", "title", "kind", "status", "expires_at", "id"]);
        }
        Agreements::Show { id } => { let v = c.get(&format!("{}/full", at(&id))).await?; if as_json { show::json(&v); return Ok(()); } let a = &v["agreement"]; show::record(&json!({"number": a["number"], "title": a["title"], "status": a["status"], "sent_at": a["sent_at"], "expires_at": a["expires_at"], "completed_at": a["completed_at"]})); print(&json!({"data": v["recipients"]}), &["name", "email", "role", "sign_order", "status", "signed_at"]); }
        Agreements::Check { id } => { let v = c.get(&format!("{}/check", at(&id))).await?; if as_json { show::json(&v); return Ok(()); } show::out(if v["ready"] == true { "Ready to send." } else { "Not ready to send." }); for p in list(&v["problems"]) { show::out(&format!("- {}", p["message"].as_str().unwrap_or(""))); } for f in list(&v["fit"]) { show::out(&format!("- {} [{}] {}", f["severity"].as_str().unwrap_or(""), f["place"].as_str().unwrap_or(""), f["text"].as_str().unwrap_or(""))); } }
        Agreements::Send { id, message, yes } => { sure(c, &at(&id), "send it", yes).await?; let mut b = json!({}); if let Some(m) = message { b["message"] = m.into(); } let v = c.post(&format!("{}/send", at(&id)), &b).await?; if as_json { show::json(&v) } else { show::out("Sent.") } }
        Agreements::Remind { id, yes } => { sure(c, &at(&id), "remind them", yes).await?; let v = c.post(&format!("{}/remind", at(&id)), &json!({})).await?; if as_json { show::json(&v) } else { show::out("Reminded.") } }
        Agreements::Void { id, reason } => { let v = c.post(&format!("{}/void", at(&id)), &json!({"reason": reason})).await?; if as_json { show::json(&v) } else { show::out("Stopped. Its links no longer work.") } }
        Agreements::Verify { id } => {
            let v = c.get(&format!("{}/verify", at(&id))).await?; if as_json { show::json(&v) } else { show::out(if v["valid"] == true { "Nothing changed since it was signed." } else { "Something doesn't match." }); for p in list(&v["problems"]) { show::out(&format!("- {}", p.as_str().unwrap_or(""))); } }
            if v["valid"] != true { return Err(Fail::Usage("The evidence doesn't hold.".into())); }
        }
        Agreements::Download { id, what, output } => { let b = c.bytes(c.request(Method::GET, &format!("{}/{what}.pdf", at(&id)))).await?; write_file(&output, &b)?; eprintln!("Saved {} ({} KB)", output.display(), b.len().div_ceil(1024)); }
    }
    Ok(())
}
