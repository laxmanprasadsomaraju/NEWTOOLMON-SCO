//! `keystead dashboards …`
use crate::{Fail, Res, client::Client, json_arg, list, show};
use clap::Subcommand;
use keystead_core::tools::encode;
use reqwest::Method;
use serde_json::{Map, Value, json};

#[derive(Subcommand)] pub enum Dashboards {
    /// Dashboards you can open
    List,
    /// Ready-made ones, per area and per kind of person
    Templates { /// Words to look for
        q: Option<String> },
    /// Widget types, settings, sources and reports a dashboard can hold; with a source, its fields
    Catalog { source: Option<String> },
    /// What each widget shows now: `keystead dashboards read <id> --set period=last_month --set client=<id>`
    Read { id: String, #[arg(long = "set", value_name = "FILTER=VALUE")] set: Vec<String> },
    /// The whole dashboard as JSON, to change and send back or to copy elsewhere
    Export { id: String },
    /// The dashboard as a file: `keystead dashboards save <id> --format xlsx --set period=last_month`
    Save { id: String, #[command(flatten)] how: Paper, #[arg(long = "set", value_name = "FILTER=VALUE")] set: Vec<String> },
    /// Say what is wrong with a definition, without making anything: `keystead dashboards check @board.json`
    Check { definition: String },
    /// Make one: `--template executive`, or a definition as JSON, @file or - for standard input
    Create { definition: Option<String>, #[arg(long)] template: Option<String>, #[arg(long)] name: Option<String>, /// Only for you
        #[arg(long)] private: bool },
    /// Replace one with a new definition
    Replace { id: String, definition: String },
    /// Who may open it. Change it with `--everyone view`, `--private`, `--person <id>=edit`, `--team <id>=view`
    Access { id: String, #[command(flatten)] to: share::To },
    /// Put a saved report on it. It follows the report; `--copy` makes it a widget of its own
    AddReport { id: String, report: String, #[arg(long)] copy: bool, #[arg(long)] title: Option<String> },
    /// Turn a linked report into a widget of its own
    Unlink { id: String, widget: String },
    /// What others changed since a public link was made, which people outside don't see yet. `--mail` for a schedule's id
    Waiting { link: String, #[arg(long)] mail: bool },
    /// Show a public link's page as it is now, with the figures you may see. `--mail` for a schedule's id
    Confirm { link: String, #[arg(long)] mail: bool },
    /// Ready-made single widgets
    Widgets { /// Words to look for
        q: Option<String> },
    /// Your own copy
    Duplicate { id: String, #[arg(long)] name: Option<String> },
    /// Who opened it, how often and when last
    Opens { id: String },
}

/// What kind of file, and where it goes.
#[derive(clap::Args)] pub struct Paper { #[arg(long, default_value = "pdf", value_parser = ["pdf", "xlsx", "csv", "png", "svg"])] format: String, #[arg(long, value_parser = ["auto", "portrait", "landscape"])] orientation: Option<String>, #[arg(long, value_parser = ["a4", "letter"])] paper: Option<String>, #[arg(long, value_parser = ["light", "dark"])] theme: Option<String>, /// File to write; its own name in this folder if left out
    #[arg(long, short)] output: Option<std::path::PathBuf> }
/// Has the server make the file and writes it down.
pub async fn save(c: &Client, mut b: Value, how: Paper, raw: bool) -> Res<()> {
    b["format"] = json!(how.format); for (k, v) in [("orientation", how.orientation), ("paper", how.paper), ("theme", how.theme)] { if let Some(v) = v { b[k] = json!(v); } }
    let zip = how.format == "csv" && b["what"] == "dashboard"; let bytes = c.bytes(c.request(Method::POST, "/exports").json(&b)).await?; let path = how.output.unwrap_or_else(|| format!("{}-{}.{}", b["what"].as_str().unwrap_or("export"), b["id"].as_str().unwrap_or("draft").chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect::<String>(), if zip { "zip" } else { &how.format }).into());
    std::fs::write(&path, &bytes).map_err(|e| Fail::Usage(format!("Can't write {}: {e}", path.display())))?; if raw { show::json(&json!({"file": path, "size": bytes.len()})); } else { show::out(&format!("Saved {} ({} KB).", path.display(), bytes.len().div_ceil(1024))); } Ok(())
}
/// Filters given as `name=value,value`.
pub fn choices(set: &[String]) -> Res<Map<String, Value>> { let mut f = Map::new(); for s in set { let (k, v) = pair(s)?; f.insert(k.into(), if k == "period" { json!(v) } else { json!(v.split(',').collect::<Vec<_>>()) }); } Ok(f) }

pub fn pair(s: &str) -> Res<(&str, &str)> { s.split_once('=').ok_or_else(|| Fail::Usage(format!("`{s}` isn't name=value"))) }
fn print(v: &Value, f: &[String]) { show::any(v, f) }
async fn put(c: &Client, path: &str, b: &Value) -> Res<Value> { c.send(c.request(Method::PUT, path).json(b)).await }
pub async fn run(c: &Client, cmd: Dashboards, raw: bool) -> Res<()> {
    let at = |id: &str, p: &str| format!("/dashboards/{}{p}", encode(id));
    match cmd {
        Dashboards::List => if raw { show::json(&c.get("/r/dashboards?limit=200").await?) } else { print(&c.get("/r/dashboards?limit=200").await?, &["name", "description", "visibility", "id"].map(String::from)) },
        Dashboards::Templates { q } => { let v = c.get(&format!("/dashboards/gallery{}", q.map(|q| format!("?q={}", encode(&q))).unwrap_or_default())).await?; if raw { show::json(&v); } else { print(&v["dashboards"], &["key", "name", "about", "for"].map(String::from)); } }
        Dashboards::Catalog { source } => { let v = c.get(&format!("/dashboards/catalog{}", source.as_ref().map(|s| format!("?source={}", encode(s))).unwrap_or_default())).await?; if raw || source.is_none() { show::json(&v); } else { print(&v["fields"], &["key", "label", "kind", "of"].map(String::from)); } }
        Dashboards::Read { id, set } => {
            let f = choices(&set)?;
            let v = c.post(&at(&id, "/figures"), &if f.is_empty() { json!({}) } else { json!({"filters": f}) }).await?; if raw { show::json(&v); return Ok(()); }
            for w in list(&v["widgets"]) {
                show::out(&format!("\n{}", show::cell(&w["title"]))); if let Some(e) = w["error"].as_str() { show::out(&show::clean(e)); continue; }
                let rows = list(&w["data"]["rows"]); if rows.is_empty() { show::out(if w["data"].is_null() { "Shown in the app." } else { "Nothing to show." }); continue; }
                let cols: Vec<String> = list(&w["data"]["columns"]).iter().filter_map(|c| c["key"].as_str().map(String::from)).collect();
                show::table(&cols, &rows.iter().take(20).map(|r| cols.iter().map(|k| { let l = &r[format!("{k}_label")]; show::cell(if l.is_null() { &r[k] } else { l }) }).collect()).collect::<Vec<_>>());
            }
        }
        Dashboards::Export { id } => show::json(&c.get(&at(&id, "/definition")).await?),
        Dashboards::Save { id, how, set } => { let f = choices(&set)?; let mut b = json!({"what": "dashboard", "id": id}); if !f.is_empty() { b["filters"] = json!(f); } save(c, b, how, raw).await?; }
        Dashboards::Check { definition } => { let v = c.post("/dashboards/check", &json_arg(&definition)?).await?; if raw { show::json(&v); } else if v["ok"] == true { show::out("Nothing wrong with it."); } else { for p in list(&v["problems"]) { show::out(&format!("{}: {}", show::cell(&p["at"]), show::cell(&p["message"]))); } return Err(Fail::Usage("Nothing was made.".into())); } }
        Dashboards::Create { definition, template, name, private } => {
            let mut b = match definition { Some(d) => json_arg(&d)?, None if template.is_some() => json!({}), None => return Err(Fail::Usage("Give a definition or --template. See `keystead dashboards templates`.".into())) }; if !b.is_object() { return Err(Fail::Usage("A definition is a JSON object.".into())); }
            if let Some(t) = template { b["template"] = json!(t); }
            if let Some(n) = name { b["name"] = json!(n); }
            if private { b["visibility"] = json!("private"); }
            let v = c.post("/dashboards/build", &b).await?; if raw { show::json(&v); } else { show::out(&format!("Made. {}", show::cell(&v["url"]))); }
        }
        Dashboards::Replace { id, definition } => { let v = put(c, &at(&id, "/definition"), &json_arg(&definition)?).await?; if raw { show::json(&v); } else { show::out("Replaced."); } }
        Dashboards::Access { id, to } => share::run(c, &at(&id, "/access"), to).await?,
        Dashboards::AddReport { id, report, copy, title } => { let v = c.post(&at(&id, "/reports"), &json!({"report_id": report, "linked": !copy, "title": title})).await?; if raw { show::json(&v); } else { show::out(&format!("Added “{}”.", show::cell(&v["report"]))); if let Some(n) = v["note"].as_str() { show::out(n); } } }
        Dashboards::Unlink { id, widget } => { let v = c.post(&at(&id, &format!("/widgets/{}/unlink", encode(&widget))), &json!({})).await?; if raw { show::json(&v); } else { show::out("It no longer follows the report."); } }
        Dashboards::Waiting { link, mail } => { let v = c.get(&format!("/{}/{}/waiting", if mail { "dashboard-schedules" } else { "share-links" }, encode(&link))).await?; if raw { show::json(&v); } else { let l = crate::list(&v["parts"]); if l.is_empty() { show::out("Nothing waits."); } else { show::out(&format!("Changed by {}. Not shown outside yet:", crate::list(&v["changed_by"]).iter().map(|p| show::cell(&p["name"])).collect::<Vec<_>>().join(", "))); for p in l { show::out(&format!("- {}", show::cell(&p["title"]))); } } } }
        Dashboards::Confirm { link, mail } => { let v = c.post(&format!("/{}/{}/confirm", if mail { "dashboard-schedules" } else { "share-links" }, encode(&link)), &json!({})).await?; if raw { show::json(&v); } else { show::out("People outside see it as it is now, with the figures you may see."); } }
        Dashboards::Widgets { q } => { let v = c.get(&format!("/dashboards/ready-widgets?q={}", encode(&q.unwrap_or_default()))).await?; if raw { show::json(&v); } else { print(&v["widgets"], &["title", "kind", "area"].map(String::from)); } }
        Dashboards::Duplicate { id, name } => { let v = c.post(&at(&id, "/duplicate"), &json!({"name": name})).await?; if raw { show::json(&v); } else { show::out(&format!("Made. {}", show::cell(&v["url"]))); } }
        Dashboards::Opens { id } => { let v = c.get(&at(&id, "/opens")).await?; if raw { show::json(&v); } else { print(&v["people"], &["name", "times", "last_at"].map(String::from)); } }
    }
    Ok(())
}
/// Who may open a page or folder: shown, or changed when something is given.
pub mod share {
    use super::*;
    #[derive(clap::Args)] pub struct To { #[arg(long, value_parser = ["view", "edit", "share"])] pub everyone: Option<String>, #[arg(long)] pub private: bool, #[arg(long, value_name = "ID=LEVEL")] pub person: Vec<String>, #[arg(long, value_name = "ID=LEVEL")] pub team: Vec<String> }
    pub async fn run(c: &Client, path: &str, t: To) -> Res<()> {
        let mut b = Map::new(); if let Some(e) = t.everyone { b.insert("everyone".into(), json!(e)); b.insert("visibility".into(), json!("main")); }
        if t.private { b.insert("visibility".into(), json!("private")); }
        if !t.person.is_empty() || !t.team.is_empty() { let mut l = vec![]; for (k, all) in [("user_id", &t.person), ("team_id", &t.team)] { for p in all { let (i, lv) = pair(p)?; l.push(json!({k: i, "level": lv})); } } b.insert("people".into(), json!(l)); }
        let v = if b.is_empty() { c.get(path).await? } else { put(c, path, &Value::Object(b)).await? }; show::json(&v); Ok(())
    }
}
