//! `keystead pages …`: dashboards and saved reports in one list, and the folders they lie in.
use crate::{Fail, Res, client::Client, dashboards::share, list, show};
use clap::Subcommand;
use keystead_core::tools::encode;
use reqwest::Method;
use serde_json::{Map, Value, json};

#[derive(Subcommand)] pub enum Pages {
    /// Dashboards and reports you can open: `keystead pages list --q margin --sort=-changed`
    List { #[arg(long, value_parser = ["dashboard", "saved_report"])] kind: Option<String>, #[arg(long)] q: Option<String>, /// A folder's id, or none
        #[arg(long)] folder: Option<String>, /// Who made it: a person's id, me or others
        #[arg(long)] by: Option<String>, #[arg(long, value_parser = ["private", "shared", "everyone"])] access: Option<String>, #[arg(long, default_value = "name")] sort: String, #[arg(long)] trashed: bool },
    /// Move them: `keystead pages move --to <folder> dashboard:<id> saved_report:<id>`; without --to, out of the folders
    Move { items: Vec<String>, #[arg(long)] to: Option<String>, /// Leave them where they are as well
        #[arg(long)] keep: bool },
    /// Move them to the trash
    Delete { items: Vec<String> },
    /// Bring them back from the trash
    Restore { items: Vec<String> },
    /// Folders you can look into
    Folders { #[arg(long)] trashed: bool },
    /// Make a folder: yours alone, or for everyone with --shared
    NewFolder { name: String, #[arg(long)] inside: Option<String>, #[arg(long)] shared: bool },
    /// Rename a folder, or put it into another one (`--inside top` for the top)
    ChangeFolder { id: String, #[arg(long)] name: Option<String>, #[arg(long)] inside: Option<String> },
    /// Move a folder to the trash. What lies in it stays
    DeleteFolder { id: String },
    /// Bring a folder back
    RestoreFolder { id: String },
    /// Who sees a folder. Change it with `--everyone view`, `--private`, `--person <id>=edit`, `--team <id>=view`
    FolderAccess { id: String, #[command(flatten)] to: share::To },
    /// Who may open a saved report, changed the same way
    ReportAccess { id: String, #[command(flatten)] to: share::To },
}
fn items(l: &[String]) -> Res<Value> { l.iter().map(|i| i.split_once(':').map(|(k, i)| json!({"kind": k, "id": i})).ok_or_else(|| Fail::Usage(format!("`{i}` isn't kind:id, such as dashboard:0192…")))).collect::<Res<Vec<_>>>().map(Value::from) }
async fn batch(c: &Client, b: Value, raw: bool) -> Res<()> { let v = c.post("/pages/batch", &b).await?; if raw { show::json(&v); return Ok(()); } show::out(&format!("Done: {}.", list(&v["done"]).len())); for r in list(&v["refused"]) { show::out(&format!("{}: {}", show::cell(&r["id"]), show::cell(&r["why"]))); } Ok(()) }
pub async fn run(c: &Client, cmd: Pages, raw: bool) -> Res<()> {
    let at = |id: &str, t: &str| format!("/report-folders/{}{t}", encode(id));
    match cmd {
        Pages::List { kind, q, folder, by, access, sort, trashed } => {
            let mut p = format!("/pages?limit=500&sort={}&trashed={trashed}", encode(&sort)); for (k, v) in [("kind", kind), ("q", q), ("folder", folder), ("by", by), ("access", access)] { if let Some(v) = v { p += &format!("&{k}={}", encode(&v)); } }
            let v = c.get(&p).await?; if raw { show::json(&v); } else { show::any(&v["data"], &["kind", "name", "by_name", "changed_at", "level", "id"].map(String::from)); }
        }
        Pages::Move { items: l, to, keep } => batch(c, json!({"action": "move", "items": items(&l)?, "folder_id": to, "keep": keep}), raw).await?,
        Pages::Delete { items: l } => batch(c, json!({"action": "delete", "items": items(&l)?}), raw).await?,
        Pages::Restore { items: l } => batch(c, json!({"action": "restore", "items": items(&l)?}), raw).await?,
        Pages::Folders { trashed } => { let v = c.get(&format!("/report-folders?trashed={trashed}")).await?; if raw { show::json(&v); } else { show::any(&v["folders"], &["name", "owner", "visibility", "count", "id"].map(String::from)); } }
        Pages::NewFolder { name, inside, shared } => { let mut b = json!({"name": name, "parent_id": inside}); if shared { b["visibility"] = json!("main"); } let v = c.post("/report-folders", &b).await?; if raw { show::json(&v); } else { show::out(&format!("Made. {}", show::cell(&v["id"]))); } }
        Pages::ChangeFolder { id, name, inside } => { let mut b = Map::new(); if let Some(n) = name { b.insert("name".into(), json!(n)); }
        if let Some(i) = inside { b.insert("parent_id".into(), if i == "top" { Value::Null } else { json!(i) }); } let v = c.send(c.request(Method::PATCH, &at(&id, "")).json(&b)).await?; if raw { show::json(&v); } else { show::out("Changed."); } }
        Pages::DeleteFolder { id } => { c.send(c.request(Method::DELETE, &at(&id, ""))).await?; show::out("Deleted. What was in it is still there."); }
        Pages::RestoreFolder { id } => { c.post(&at(&id, "/restore"), &json!({})).await?; show::out("Restored."); }
        Pages::FolderAccess { id, to } => share::run(c, &at(&id, "/access"), to).await?,
        Pages::ReportAccess { id, to } => share::run(c, &format!("/saved_reports/{}/access", encode(&id)), to).await?,
    }
    Ok(())
}
