//! `keystead values …`: what can be changed in the lines of a report, changing one or many, and taking it back.
use crate::{Res, client::Client, json_arg, show};
use keystead_core::tools::encode;
use serde_json::{Map, Value, json};

#[derive(clap::Args)] pub struct Place { /// The saved report they stand in, which history then names
    #[arg(long)] report: Option<String>, /// The dashboard they stand on, together with --widget
    #[arg(long, requires = "widget")] dashboard: Option<String>, #[arg(long, requires = "dashboard")] widget: Option<String> }
impl Place { fn json(self) -> Value { let mut m = Map::new(); for (k, v) in [("report", self.report), ("dashboard", self.dashboard), ("widget", self.widget)] { if let Some(v) = v { m.insert(k.into(), v.into()); } } m.into() } }
#[derive(clap::Subcommand)] pub enum Values {
    /// Which fields can be changed, and why others can't: `keystead values fields deals value company_id.industry`
    Fields { source: String, #[arg(required = true)] fields: Vec<String>, #[command(flatten)] at: Place },
    /// Give records new values: `keystead values set deals <id> <id> --set value=1500 --set stage=won`. For a board: `board:<id>`
    Set { table: String, #[arg(required = true)] ids: Vec<String>, #[arg(long = "set", value_name = "FIELD=VALUE", required = true)] set: Vec<String>, #[command(flatten)] at: Place, /// Only say what would change
        #[arg(long)] dry_run: bool },
    /// Take a change back, or make it again: give what `set --json` answered, as JSON, @file or - for standard input
    Undo { table: String, answer: String },
}
fn path(table: &str) -> String { match table.strip_prefix("board:") { Some(b) => format!("/boards/{}/items/values", encode(b)), None => format!("/r/{}/values", encode(table)) } }
fn told(v: &Value) {
    let n = crate::list(&v["changed"]).len(); show::out(&format!("{n} {}{}.", if v["dry_run"] == true { "would change" } else { "changed" }, match v["unchanged"].as_i64() { Some(k) if k > 0 => format!(", {k} had this value already"), _ => String::new() }));
    for l in crate::list(&v["left"]) { show::out(&format!("- {}: {}", show::cell(&l["id"]), show::cell(&l["reason"]))); }
}
pub async fn run(c: &Client, cmd: Values, raw: bool) -> Res<()> {
    match cmd {
        Values::Fields { source, fields, at } => {
            let v = c.post("/query/changeable", &json!({"source": source, "fields": fields, "in": at.json()})).await?; if raw { show::json(&v); return Ok(()); }
            for f in &fields { let x = &v["fields"][f]; show::out(&if x["can"] == true { format!("{f}: can be changed{}", if x["through"] == true { format!(", in {}", show::cell(&x["table"])) } else { String::new() }) } else { format!("{f}: {}", show::cell(&x["why"])) }); }
        }
        Values::Set { table, ids, set, at, dry_run } => {
            let mut one = Map::new(); for s in &set { let (k, v) = crate::dashboards::pair(s)?; one.insert(k.into(), if v.is_empty() { Value::Null } else { serde_json::from_str(v).unwrap_or_else(|_| json!(v)) }); }
            let update: Vec<Value> = ids.iter().map(|i| { let mut m = one.clone(); m.insert("id".into(), json!(i)); m.into() }).collect(); let v = c.post(&path(&table), &json!({"update": update, "in": at.json(), "dry_run": dry_run})).await?; if raw { show::json(&v); } else { told(&v); }
        }
        Values::Undo { table, answer } => { let v = json_arg(&answer)?; let u = if v["undo"].is_object() { &v["undo"] } else { &v }; let v = c.post(&path(&table), u).await?; if raw { show::json(&v); } else { told(&v); } }
    }
    Ok(())
}
