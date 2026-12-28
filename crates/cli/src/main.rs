//! `keystead`: the API from a terminal, a script or an agent.
mod agents; mod agreements; mod assistant; mod automate; mod banking; mod catalogue; mod charts; mod client; mod dashboards; mod pages; mod duplicates; mod formulas; mod graph; mod import; mod leave; mod mcp; mod show; mod values;
use clap::{Args, CommandFactory, Parser, Subcommand};
use client::{Client, Fail, Res, Saved, usage};
use keystead_core::tools::{self, Effect, TOOLS, encode};
use reqwest::Method;
use serde_json::{Map, Value, json};
use std::io::{IsTerminal, Read, Write};

#[derive(Parser)]
#[command(name = "keystead", version, about = "Boards, CRM, projects, time and finance from the command line", after_help = "Exit codes: 0 ok, 1 the server refused, 2 wrong usage, 3 not signed in, 4 not found, 5 no connection, 6 waiting for a person's yes.\nEnvironment: KEYSTEAD_URL, KEYSTEAD_TOKEN, KEYSTEAD_CONFIG_DIR.")]
struct Cli { /// Print the API's answer as JSON
    #[arg(long, global = true)] json: bool, #[command(subcommand)] cmd: Cmd }

#[derive(Subcommand)]
enum Cmd {
    /// Save a server address and access token (create one under Settings → API)
    Login { /// Server address, e.g. https://work.example.com
        #[arg(long)] url: Option<String> },
    /// Forget the saved token
    Logout,
    /// Who the token belongs to
    Whoami,
    /// List records: `keystead list deals --filter '{"field":"value","op":"gt","value":1000}'`
    List { resource: String, #[command(flatten)] q: ListArgs },
    /// Show one record
    Get { resource: String, id: String },
    /// Create a record: `keystead create companies name=Globex kind=client`
    Create { resource: String, #[command(flatten)] data: DataArgs },
    /// Change a record
    Update { resource: String, id: String, #[command(flatten)] data: DataArgs },
    /// Delete a record. It can be restored from the trash
    Delete { resource: String, id: String },
    /// Record types, or the fields of one
    Schema { resource: Option<String> },
    /// List boards, or show one board's groups and columns
    Boards { /// Board name or id
        board: Option<String> },
    /// Work with board items
    Items { #[command(subcommand)] cmd: Items },
    /// Contracts, proposals and other documents to sign
    Agreements { #[command(subcommand)] cmd: agreements::Agreements },
    /// Automations and workflows, and what they did
    Workflows { #[command(subcommand)] cmd: automate::Workflows },
    /// Decisions workflows are waiting for
    Approvals { #[command(subcommand)] cmd: automate::Approvals },
    /// "Tell me when…"
    Alerts { #[command(subcommand)] cmd: automate::Alerts },
    /// Find and merge records that are there twice
    Duplicates { #[command(subcommand)] cmd: duplicates::Duplicates },
    /// Everything connected to a record: `keystead context company <id>`
    Context { r#type: String, id: String },
    /// What the organisation's data is and means: tables, fields, metrics, words
    Catalogue { #[command(subcommand)] cmd: catalogue::Catalogue },
    /// Records and what connects them
    Graph { #[command(subcommand)] cmd: graph::Graph },
    /// Bank statements: take them in and book what their lines pay for
    Bank { #[command(subcommand)] cmd: banking::Bank },
    /// Pay suppliers and staff: prepare a run, have it approved, take the file to the bank
    Payments { #[command(subcommand)] cmd: banking::Payments },
    /// A client's statement of account
    Statement(banking::Statement),
    /// Tax collected and paid by rate, to hand to an accountant
    Tax(banking::Tax),
    /// Claim a drive, or days away
    Mileage(banking::Mileage),
    /// Track time
    Time { #[command(subcommand)] cmd: Time },
    /// Find anything by name or content
    Search { #[arg(required = true)] words: Vec<String>, /// Comma-separated: item,company,project…
        #[arg(long)] types: Option<String> },
    /// What is assigned to you, by when it is due
    MyWork,
    /// Add a task: keystead task "Send the draft" --due 2026-03-01
    Task { name: String, /** Id of the project it belongs to. */ #[arg(long)] project: Option<String>, /** Id of a board, instead of a project. */ #[arg(long)] board: Option<String>, /** The day it is due, YYYY-MM-DD. */ #[arg(long)] due: Option<String>, /** User ids of who does it; you when left out. */ #[arg(long = "for", value_name = "USER")] people: Vec<String> },
    /// Ask about your data in your own words: `keystead ask which invoices are overdue`
    Ask { #[arg(required = true)] question: Vec<String>, /// Go on with a conversation
        #[arg(long)] chat: Option<String> },
    /// The assistant: conversations, sources, use, and its connection to a provider
    Assistant { #[command(subcommand)] cmd: assistant::Assistant },
    /// Agents: helpers with limits of their own, what they did and what they ask
    Agents { #[command(subcommand)] cmd: agents::Agents },
    /// What is switched off for now in an emergency. An owner switches it in the app
    Stops,
    /// The running version, backups, practice restores and updates. For owners
    Server,
    /// Somebody leaves: what they have here, and with --yes the end of all of it at once
    #[command(after_help = "keystead leave ann@example.com\nkeystead leave ann@example.com --to bob@example.com --yes")]
    Leave { /// Name, address or id
        who: String, /// The colleague who takes over open work, scheduled mails and automations
        #[arg(long)] to: Option<String>, /// Also take them off the member list
        #[arg(long)] remove: bool, /// Do it. Without this nothing changes
        #[arg(long)] yes: bool },
    /// Charts: which ones suit some data, what stands out in it, how they can look
    Charts { #[command(subcommand)] cmd: charts::Charts },
    /// Dashboards and reports in one list, their folders and who may open them
    Pages { #[command(subcommand)] cmd: pages::Pages },
    /// Values in the lines of a report: which can be changed, changing one or many, taking it back
    Values { #[command(subcommand)] cmd: values::Values },
    /// Dashboards: read, make from a template or a definition, share
    Dashboards { #[command(subcommand)] cmd: dashboards::Dashboards },
    /// Run a report: `keystead report profitability --from 2026-01-01 --group-by project`
    Report { name: String, #[arg(long)] from: Option<String>, #[arg(long)] to: Option<String>, #[arg(long)] group_by: Option<String>, #[arg(long)] project: Option<String>, #[arg(long)] company: Option<String>, #[arg(long)] user: Option<String>, /// Show the records behind this figure, by its key: `--behind margin`
        #[arg(long)] behind: Option<String>, /// Open one group first: `--open month=2026-03`. Repeat to go deeper
        #[arg(long, value_name = "FIELD=VALUE")] open: Vec<String> },
    /// Tables to ask, or the fields of one: `keystead fields time_entries --via project_id`
    Fields { /// Record type, or board:<id>; all tables if left out
        source: Option<String>, /// A link to follow, such as project_id.company_id
        #[arg(long)] via: Option<String> },
    /// Formulas for reports: try one, keep one for a table, see where it is used
    Formula { #[command(subcommand)] cmd: formulas::Formulas },
    /// Figures or records: `keystead query time_entries --show sum:minutes --show count --by project_id.company_id`
    Query { /// Record type, or board:<id>
        source: String, /// A figure or field, such as sum:minutes, count or name. Repeat for several; without --by, plain fields list the records
        #[arg(long)] show: Vec<String>, #[arg(long, default_value = "count")] agg: String, #[arg(long)] field: Option<String>, /// field, or field:month (day, week, month, quarter, year)
        #[arg(long)] by: Vec<String>, #[arg(long)] filter: Option<String>, /// Filter on the figures, JSON or @file
        #[arg(long)] having: Option<String>, /// Field or figure, - for largest first. Repeat
        #[arg(long, allow_hyphen_values = true)] sort: Vec<String>, #[arg(long)] subtotals: bool, #[arg(long)] limit: Option<u32>, /// A formula of this question, key[:kind]=formula, used as formula.key. Repeat
        #[arg(long)] formula: Vec<String> },
    /// Bring data in from a file or another tool
    #[command(args_conflicts_with_subcommands = true, arg_required_else_help = true, after_help = import::EXAMPLES)]
    Import { #[command(subcommand)] cmd: Option<import::Import>, #[command(flatten)] load: import::Load },
    /// Save a list, a board or everything in the organisation to a file: `keystead export companies -o companies.csv`
    Export { /// Record type, e.g. companies; the whole organisation if left out
        #[arg(conflicts_with = "board")] resource: Option<String>, /// Board name or id
        #[arg(long)] board: Option<String>, /// Taken from the file name if left out
        #[arg(long, value_parser = ["json", "csv", "ndjson", "xml", "xlsx", "zip"])] format: Option<String>, /// Filter JSON, or @file
        #[arg(long)] filter: Option<String>, /// Comma-separated fields, - for descending
        #[arg(long)] sort: Option<String>, /// File to write; standard output if left out
        #[arg(long, short)] output: Option<std::path::PathBuf> },
    /// List the tools agents can use, or show one
    Tools { name: Option<String> },
    /// Run a tool: `keystead call search --args '{"q":"globex"}'`
    Call { tool: String, /// JSON arguments, @file, or - for standard input
        #[arg(long, default_value = "{}")] args: String },
    /// Serve the tools to an agent over standard input and output (Model Context Protocol)
    Mcp,
    /// Print shell completions
    Completions { shell: clap_complete::Shell },
}
#[derive(Args)] struct ListArgs { /// JSON filter
    #[arg(long)] filter: Option<String>, /// Text to look for
    #[arg(long, short)] q: Option<String>, /// Fields, `-` prefix for descending: -created_at,name
    #[arg(long, allow_hyphen_values = true)] sort: Option<String>, #[arg(long, default_value_t = 50)] limit: u32, #[arg(long, default_value_t = 0)] offset: u32, /// Deleted records
    #[arg(long)] trashed: bool, /// Columns to show, comma-separated
    #[arg(long, value_delimiter = ',')] fields: Vec<String> }
#[derive(Args)] pub struct DataArgs { /// field=value pairs; custom.key=value for custom fields; field= clears
    set: Vec<String>, /// JSON object, @file, or - for standard input
    #[arg(long)] data: Option<String> }
#[derive(Subcommand)] enum Items {
    /// List a board's items
    List { board: String, #[arg(long)] filter: Option<String>, #[arg(long, short)] q: Option<String>, #[arg(long)] group: Option<String>, #[arg(long, default_value_t = 50)] limit: u32, #[arg(long, default_value_t = 0)] offset: u32, #[arg(long, value_delimiter = ',')] fields: Vec<String> },
    /// Add an item: `keystead items create Website "Fix header" status=Doing due_date=2026-02-01`
    Create { board: String, name: String, /// column=value pairs: labels for status, emails for people
        set: Vec<String>, #[arg(long)] group: Option<String>, /// Parent item id, to add a subitem
        #[arg(long)] parent: Option<String> },
    /// Change an item: `keystead items update <id> status=Done`
    Update { id: String, set: Vec<String>, #[arg(long)] name: Option<String>, #[arg(long)] group: Option<String> },
}
#[derive(Subcommand)] enum Time {
    /// Start a timer
    Start { #[arg(long)] item: Option<String>, #[arg(long)] project: Option<String>, #[arg(long)] note: Option<String> }, /// Stop the running timer
    Stop, /// Show the running timer
    Status,
    /// Log time: `keystead time log 1h30m --project <id> --note "Review"`
    Log { /// 90, 90m, 1.5h, 1h30m or 1:30
        duration: String, #[arg(long)] item: Option<String>, #[arg(long)] project: Option<String>, #[arg(long)] note: Option<String>, /// YYYY-MM-DD, today if left out
        #[arg(long)] date: Option<String>, #[arg(long)] non_billable: bool },
}

#[tokio::main]
async fn main() -> std::process::ExitCode {
    let cli = Cli::parse();
    match run(cli).await { Ok(()) => 0.into(), Err(e) => { eprintln!("error: {}", show::clean(e.message())); e.code().into() } }
}

/// JSON given inline, as `@file` or `-` for standard input.
pub fn json_arg(s: &str) -> Res<Value> {
    let text = match s { "-" => { let mut b = String::new(); std::io::stdin().read_to_string(&mut b).map_err(|e| Fail::Usage(e.to_string()))?; b } _ => match s.strip_prefix('@') { Some(f) => std::fs::read_to_string(f).map_err(|e| Fail::Usage(format!("Can't read {f}: {e}")))?, None => s.into() } };
    serde_json::from_str(&text).map_err(|e| Fail::Usage(format!("Not valid JSON: {e}")))
}
fn query(q: &[(&str, Option<String>)]) -> String { let s: Vec<String> = q.iter().filter_map(|(k, v)| v.as_ref().map(|v| format!("{k}={}", encode(v)))).collect(); if s.is_empty() { String::new() } else { format!("?{}", s.join("&")) } }
fn split(s: &str) -> Res<(&str, &str)> { s.split_once('=').ok_or_else(|| Fail::Usage(format!("`{s}` isn't field=value"))) }

/// Values typed on a command line are text; the schema says what each field wants ("01" stays "01" in a phone number).
pub async fn fields(c: &Client, resource: &str, d: &DataArgs) -> Res<Value> {
    let mut o = match &d.data { Some(j) => match json_arg(j)? { Value::Object(m) => m, _ => return usage("--data must be a JSON object") }, None => Map::new() };
    if o.is_empty() && d.set.is_empty() { return usage("Nothing to set. Give field=value pairs or --data."); }
    if d.set.is_empty() { return Ok(o.into()); }
    let schema = c.get("/schema").await?; let r = schema["resources"].as_array().into_iter().flatten().find(|r| r["key"] == resource).ok_or_else(|| Fail::NotFound(format!("No record type `{resource}`. See `keystead schema`.")))?;
    for s in &d.set {
        let (k, v) = split(s)?;
        if let Some(k) = k.strip_prefix("custom.") { let v = serde_json::from_str(v).unwrap_or_else(|_| json!(v)); if !o.get("custom").is_some_and(Value::is_object) { o.insert("custom".into(), json!({})); } o["custom"][k] = v; continue; }
        let f = r["fields"].as_array().into_iter().flatten().find(|f| f["name"] == k).ok_or_else(|| Fail::Usage(format!("{resource} have no field `{k}`. See `keystead schema {resource}`.")))?;
        let v = if v.is_empty() { Value::Null } else { match f["type"].as_str().unwrap_or_default() {
            "int" | "num" | "money" | "pct" | "bool" | "json" => serde_json::from_str(match v { "yes" => "true", "no" => "false", v => v }).map_err(|_| Fail::Usage(format!("`{v}` isn't a valid value for {k}")))?, "tags" | "refs" => json!(v.split(',').map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>()), _ => json!(v) } };
        o.insert(k.into(), v);
    }
    Ok(o.into())
}

pub fn list(v: &Value) -> Vec<Value> { v.as_array().or(v["data"].as_array()).cloned().unwrap_or_default() }
/// A board by id or by name, whichever was typed.
pub async fn board(c: &Client, s: &str) -> Res<String> {
    let all = list(&c.get("/boards").await?); let id = |b: &Value| b["id"].as_str().unwrap_or_default().to_string();
    if let Some(b) = all.iter().find(|b| b["id"] == s) { return Ok(id(b)); }
    let hits: Vec<&Value> = all.iter().filter(|b| b["name"].as_str().is_some_and(|n| n.to_lowercase() == s.to_lowercase())).collect();
    match hits[..] { [b] => Ok(id(b)), [] => Err(Fail::NotFound(format!("No board called “{s}”. See `keystead boards`."))), _ => usage(format!("Several boards are called “{s}”. Use the id: {}", hits.iter().map(|b| id(b)).collect::<Vec<_>>().join(", "))) }
}
fn group(b: &Value, s: &str) -> Res<Value> { b["groups"].as_array().into_iter().flatten().find(|g| g["id"] == s || g["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(s))).map(|g| g["id"].clone()).ok_or_else(|| Fail::NotFound(format!("The board has no group “{s}”"))) }
/// `status=Done` → the option's id, `owner=a@b.c` → the person, by each column's type.
async fn cells(c: &Client, b: &Value, set: &[String], sub: bool) -> Res<Value> {
    let mut o = Map::new(); let mut people: Option<Vec<Value>> = None;
    for s in set {
        let (k, v) = split(s)?; let same = |x: &Value| x.as_str().is_some_and(|x| x.eq_ignore_ascii_case(k));
        let col = b["columns"].as_array().into_iter().flatten().filter(|c| (c["scope"] == "subitem") == sub).find(|c| same(&c["key"]) || same(&c["name"])).ok_or_else(|| Fail::Usage(format!("The board has no column “{k}”. See `keystead boards <board>`.")))?;
        let key = col["key"].as_str().unwrap_or(k).to_string(); if v.is_empty() { o.insert(key, Value::Null); continue; }
        let parts: Vec<&str> = v.split(',').map(str::trim).filter(|s| !s.is_empty()).collect(); let many = col["type"] == "tags" || col["settings"]["multiple"] == true;
        let opt = |l: &str| col["settings"]["options"].as_array().into_iter().flatten().find(|o| o["id"] == l || o["label"].as_str().is_some_and(|x| x.eq_ignore_ascii_case(l))).map(|o| o["id"].clone()).ok_or_else(|| Fail::Usage(format!("“{l}” isn't an option of {k}. Options: {}", col["settings"]["options"].as_array().into_iter().flatten().filter_map(|o| o["label"].as_str()).collect::<Vec<_>>().join(", "))));
        let val = match col["type"].as_str().unwrap_or_default() {
            "status" | "dropdown" | "tags" => if many { Value::Array(parts.iter().map(|p| opt(p)).collect::<Res<_>>()?) } else { opt(v)? },
            "number" | "rating" | "progress" => v.parse::<f64>().map(|n| json!(n)).map_err(|_| Fail::Usage(format!("{k} needs a number")))?, "checkbox" => match v { "yes" | "true" | "1" => json!(true), "no" | "false" | "0" => json!(false), _ => return usage(format!("{k} needs yes or no")) },
            "date" => match v.split_once([' ', 'T']) { Some((d, t)) => json!({"date": d, "time": t}), None => json!({"date": v}) },
            "timeline" | "week" => { let Some((a, b)) = v.split_once("..") else { return usage(format!("{k} needs start..end")) }; json!({"start": a, "end": b}) }
            "people" => {
                if people.is_none() { people = Some(list(&c.get("/org/members").await?)); }
                Value::Array(parts.iter().map(|p| people.iter().flatten().find(|m| ["user_id", "email", "name"].iter().any(|k| m[*k].as_str().is_some_and(|x| x.eq_ignore_ascii_case(p)))).map(|m| json!({"id": m["user_id"], "kind": "user"})).ok_or_else(|| Fail::NotFound(format!("Nobody here is called “{p}”")))).collect::<Res<_>>()?)
            }
            "relation" | "record" | "vote" => json!(parts), "dependency" => json!(parts.iter().map(|p| json!({"id": p, "type": "FS", "lag": 0})).collect::<Vec<_>>()), "location" => json!({"address": v}), _ => json!(v),
        };
        o.insert(key, val);
    }
    Ok(o.into())
}
fn minutes(s: &str) -> Res<i64> {
    let t = s.trim().to_lowercase(); let bad = || Fail::Usage(format!("`{s}` isn't a duration. Try 90m, 1.5h, 1h30m or 1:30."));
    let n = if let Some((h, m)) = t.split_once(':') { h.parse::<f64>().map_err(|_| bad())? * 60.0 + m.parse::<f64>().map_err(|_| bad())? } else if let Some((h, m)) = t.split_once('h') { let m = m.trim_end_matches("min").trim_end_matches('m').trim(); h.trim().parse::<f64>().map_err(|_| bad())? * 60.0 + if m.is_empty() { 0.0 } else { m.parse().map_err(|_| bad())? } } else { t.trim_end_matches("min").trim_end_matches('m').trim().parse::<f64>().map_err(|_| bad())? };
    if (1.0..=1440.0).contains(&n) { Ok(n.round() as i64) } else { usage("Log between one minute and 24 hours at a time") }
}
/// Reads a line, without echo for secrets.
pub fn ask(label: &str, secret: bool) -> Res<String> {
    let io = |e: std::io::Error| Fail::Usage(e.to_string());
    if !std::io::stdin().is_terminal() { let mut s = String::new(); std::io::stdin().read_line(&mut s).map_err(io)?; return Ok(s.trim().into()); }
    if secret { return rpassword::prompt_password(format!("{label}: ")).map(|s| s.trim().into()).map_err(io); }
    eprint!("{label}: "); let _ = std::io::stderr().flush(); let mut s = String::new(); std::io::stdin().read_line(&mut s).map_err(io)?; Ok(s.trim().into())
}
pub fn write_file(path: &std::path::Path, b: &[u8]) -> Res<()> { std::fs::write(path, b).map_err(|e| Fail::Usage(format!("Can't write {}: {e}", path.display()))) }

async fn run(cli: Cli) -> Res<()> {
    let print = |v: &Value, f: &[String]| if cli.json { show::json(v) } else { show::any(v, f) };
    let rid = |r: &str, id: &str| format!("/r/{}/{}", encode(r), encode(id));
    // These need no connection.
    match &cli.cmd {
        Cmd::Completions { shell } => { let mut b = vec![]; clap_complete::generate(*shell, &mut Cli::command(), "keystead", &mut b); let _ = std::io::stdout().write_all(&b); return Ok(()); }
        Cmd::Login { url } => {
            let url = match url { Some(u) => u.clone(), None => match std::env::var("KEYSTEAD_URL") { Ok(u) => u, Err(_) => ask("Server address", false)? } }; let url = client::base(&url)?;
            let c = Client::new(&url, &ask("Access token", true)?)?; let me = c.get("/auth/me").await?; let path = client::save(&Saved { url: url.clone(), token: c.token })?;
            show::out(&format!("Signed in to {url} as {}. Saved to {}.", show::cell(&me["user"]["email"]), path.display())); return Ok(());
        }
        Cmd::Logout => { return match std::fs::remove_file(client::config_path()?) { Ok(()) => { show::out("Signed out. The token still works elsewhere until you revoke it under Settings → API."); Ok(()) } Err(e) if e.kind() == std::io::ErrorKind::NotFound => { show::out("You weren't signed in."); Ok(()) } Err(e) => usage(e.to_string()) }; }
        Cmd::Tools { name } => {
            let effect = |t: &tools::Tool| match t.effect { Effect::Read => "read", Effect::Write => "write", Effect::Destructive => "destructive" };
            let full = |t: &tools::Tool| json!({"name": t.name, "title": t.title, "description": t.description, "effect": effect(t), "inputSchema": t.input_schema()});
            match name { Some(n) => { let t = tools::get(n).ok_or_else(|| Fail::NotFound(format!("No tool `{n}`. See `keystead tools`.")))?; show::json(&full(t)); } None if cli.json => show::json(&TOOLS.iter().map(full).collect()), None => show::table(&["tool".into(), "effect".into(), "what it does".into()], &TOOLS.iter().map(|t| vec![t.name.into(), effect(t).into(), t.title.into()]).collect::<Vec<_>>()) } return Ok(());
        }
        _ => {}
    }
    let c = Client::connect()?;
    match cli.cmd {
        Cmd::Completions { .. } | Cmd::Login { .. } | Cmd::Logout | Cmd::Tools { .. } => {}
        Cmd::Whoami => { let v = c.get("/auth/me").await?; if cli.json { show::json(&v) } else { show::record(&json!({"name": v["user"]["name"], "email": v["user"]["email"], "organisation": v["org"]["name"], "role": v["role"], "server": c.url.trim_end_matches("/api/v1")})) } }
        Cmd::List { resource, q } => { if let Some(f) = &q.filter { serde_json::from_str::<Value>(f).map_err(|e| Fail::Usage(format!("--filter isn't JSON: {e}")))?; } let v = c.get(&format!("/r/{}{}", encode(&resource), query(&[("filter", q.filter), ("q", q.q), ("sort", q.sort), ("limit", Some(q.limit.to_string())), ("offset", Some(q.offset.to_string())), ("trashed", q.trashed.then(|| "true".into()))]))).await?; print(&v, &q.fields); }
        Cmd::Get { resource, id } => print(&c.get(&rid(&resource, &id)).await?, &[]),
        Cmd::Create { resource, data } => { let b = fields(&c, &resource, &data).await?; print(&c.post(&format!("/r/{}", encode(&resource)), &b).await?, &[]) }
        Cmd::Update { resource, id, data } => { let b = fields(&c, &resource, &data).await?; print(&c.send(c.request(Method::PATCH, &rid(&resource, &id)).json(&b)).await?, &[]) }
        Cmd::Delete { resource, id } => { c.send(c.request(Method::DELETE, &rid(&resource, &id))).await?; if cli.json { show::json(&json!({"deleted": id})) } else { show::out("Deleted.") } }
        Cmd::Schema { resource } => {
            let v = c.get("/schema").await?; let rs = v["resources"].as_array().cloned().unwrap_or_default();
            match resource {
                None => if cli.json { show::json(&v) } else { show::table(&["record type".into(), "label".into(), "module".into(), "can write".into()], &rs.iter().map(|r| ["key", "label", "module", "can_write"].iter().map(|k| show::cell(&r[*k])).collect()).collect::<Vec<_>>()) },
                Some(k) => { let r = rs.iter().find(|r| r["key"] == k.as_str()).ok_or_else(|| Fail::NotFound(format!("No record type `{k}`")))?; if cli.json { show::json(r) } else { show::table(&["field".into(), "type".into(), "of".into(), "note".into()], &r["fields"].as_array().into_iter().flatten().map(|f| vec![show::cell(&f["name"]), show::cell(&f["type"]), show::cell(&f["of"]), if f["required"] == true { "required" } else if f["readonly"] == true { "read-only" } else { "" }.into()]).collect::<Vec<_>>()) } }
            }
        }
        Cmd::Boards { board: None } => print(&c.get("/boards").await?, &[]),
        Cmd::Boards { board: Some(b) } => {
            let v = c.get(&format!("/boards/{}", board(&c, &b).await?)).await?; if cli.json { show::json(&v); return Ok(()); }
            show::out(&format!("{}  {}\n\nGroups: {}\n", show::cell(&v["board"]["name"]), show::cell(&v["board"]["id"]), show::cell(&v["groups"].as_array().into_iter().flatten().map(|g| g["name"].clone()).collect())));
            show::table(&["column".into(), "key".into(), "type".into(), "options".into()], &v["columns"].as_array().into_iter().flatten().map(|c| vec![show::cell(&c["name"]), show::cell(&c["key"]), show::cell(&c["type"]), c["settings"]["options"].as_array().into_iter().flatten().map(|o| show::cell(&o["label"])).collect::<Vec<_>>().join(", ")]).collect::<Vec<_>>());
        }
        Cmd::Items { cmd } => match cmd {
            Items::List { board: b, filter, q, group: g, limit, offset, fields } => {
                let id = board(&c, &b).await?; let b = c.get(&format!("/boards/{id}")).await?; let mut body = json!({"limit": limit, "offset": offset}); if let Some(f) = filter { body["filter"] = json_arg(&f)?; }
                if let Some(q) = q { body["q"] = q.into(); }
                if let Some(g) = g { body["group_id"] = group(&b, &g)?; }
                let v = c.post(&format!("/boards/{id}/items/query"), &body).await?; if cli.json { show::json(&v); return Ok(()); }
                // Cells become columns, options their labels.
                let labels: std::collections::HashMap<&str, &Value> = b["columns"].as_array().into_iter().flatten().flat_map(|c| c["settings"]["options"].as_array().into_iter().flatten()).filter_map(|o| Some((o["id"].as_str()?, &o["label"]))).collect();
                let label = |v: &Value| v.as_str().and_then(|s| labels.get(s)).map_or(v.clone(), |l| (*l).clone());
                let rows: Vec<Value> = list(&v).iter().map(|i| { let mut o = json!({"name": i["name"]}); if i["key"].is_string() { o["key"] = i["key"].clone(); } for m in ["cells", "computed"] { for (k, v) in i[m].as_object().into_iter().flatten() { o[k] = if let Value::Array(a) = v { a.iter().map(label).collect() } else { label(v) }; } } o["id"] = i["id"].clone(); o }).collect();
                print(&json!({"data": rows, "total": v["total"]}), &fields);
            }
            Items::Create { board: b, name, set, group: g, parent } => {
                let id = board(&c, &b).await?; let b = c.get(&format!("/boards/{id}")).await?; let mut body = json!({"name": name, "cells": cells(&c, &b, &set, parent.is_some()).await?}); if let Some(g) = g { body["group_id"] = group(&b, &g)?; }
                if let Some(p) = parent { body["parent_id"] = p.into(); }
                print(&c.post(&format!("/boards/{id}/items"), &body).await?, &[]);
            }
            Items::Update { id, set, name, group: g } => {
                if set.is_empty() && name.is_none() && g.is_none() { return usage("Nothing to change"); }
                let path = format!("/items/{}", encode(&id)); let i = c.get(&path).await?; let b = c.get(&format!("/boards/{}", encode(i["board_id"].as_str().unwrap_or_default()))).await?;
                let mut body = json!({}); if !set.is_empty() { body["cells"] = cells(&c, &b, &set, !i["parent_id"].is_null()).await?; }
                if let Some(n) = name { body["name"] = n.into(); }
                if let Some(g) = g { body["group_id"] = group(&b, &g)?; }
                print(&c.send(c.request(Method::PATCH, &path).json(&body)).await?, &[]);
            }
        },
        Cmd::Ask { question, chat } => assistant::ask(&c, question.join(" "), chat, cli.json).await?,
        Cmd::Assistant { cmd } => assistant::run(&c, cmd, cli.json).await?,
        Cmd::Stops => { let v = c.get("/org/stops").await?; if cli.json { show::json(&v) } else if list(&v["on"]).is_empty() { show::out("Nothing is switched off.") } else { show::any(&v["on"], &["kind", "project", "started_by", "started_at", "note"].map(String::from)) } }
        Cmd::Server => { let v = c.get("/org/server").await?; if cli.json { show::json(&v) } else { let at = |r: &serde_json::Value| if r.is_null() { "never".to_string() } else { format!("{}{}", show::cell(&r["finished_at"]), if r["ok"] == true { "" } else { ", failed" }) };
            show::record(&json!({"version": v["version"], "newest": v["look"]["newest"], "last_backup": at(&v["backup"]["last"]), "last_good_backup": at(&v["backup"]["good"]), "backup_is_late": v["backup"]["late"], "practice_restore": at(&v["practice"]), "last_update": at(&v["update"])})) } }
        Cmd::Leave { who, to, remove, yes } => leave::run(&c, &who, to.as_deref(), remove, yes, cli.json).await?,
        Cmd::Agents { cmd } => agents::run(&c, cmd, cli.json).await?,
        Cmd::Charts { cmd } => charts::run(&c, cmd, cli.json).await?,
        Cmd::Catalogue { cmd } => catalogue::run(&c, cmd, cli.json).await?,
        Cmd::Graph { cmd } => graph::run(&c, cmd, cli.json).await?,
        Cmd::Bank { cmd } => banking::bank(&c, cmd, cli.json).await?, Cmd::Payments { cmd } => banking::payments(&c, cmd, cli.json).await?, Cmd::Statement(s) => banking::statement(&c, s, cli.json).await?, Cmd::Tax(t) => banking::tax(&c, t, cli.json).await?, Cmd::Mileage(m) => banking::mileage(&c, m, cli.json).await?,
        Cmd::Pages { cmd } => pages::run(&c, cmd, cli.json).await?,
        Cmd::Values { cmd } => values::run(&c, cmd, cli.json).await?,
        Cmd::Dashboards { cmd } => dashboards::run(&c, cmd, cli.json).await?,
        Cmd::Duplicates { cmd } => duplicates::run(&c, cmd, cli.json).await?,
        Cmd::Agreements { cmd } => agreements::run(&c, cmd, cli.json).await?,
        Cmd::Workflows { cmd } => automate::run(&c, cmd, cli.json).await?,
        Cmd::Approvals { cmd } => automate::approvals(&c, cmd, cli.json).await?,
        Cmd::Alerts { cmd } => automate::alerts(&c, cmd, cli.json).await?,
        Cmd::Context { r#type, id } => show::json(&c.get(&format!("/context/{}/{}", encode(&r#type), encode(&id))).await?),
        Cmd::Time { cmd } => {
            let mut b = Map::new(); let mut add = |k: &str, v: Option<String>| if let Some(v) = v { b.insert(k.into(), v.into()); };
            let v = match cmd {
                Time::Start { item, project, note } => { add("item_id", item); add("project_id", project); add("note", note); c.post("/time/start", &b.into()).await? } Time::Stop => c.post("/time/stop", &json!({})).await?,
                Time::Status => { let v = c.get("/time/current").await?; if v.is_null() && !cli.json { show::out("No timer is running."); return Ok(()); } v }
                Time::Log { duration, item, project, note, date, non_billable } => { let m = minutes(&duration)?; add("item_id", item); add("project_id", project); add("note", note); add("date", Some(date.unwrap_or_else(|| chrono::Local::now().format("%Y-%m-%d").to_string()))); b.insert("minutes".into(), m.into()); if non_billable { b.insert("billable".into(), false.into()); } c.post("/r/time_entries", &b.into()).await? }
            }; print(&v, &[]);
        }
        Cmd::Search { words, types } => print(&c.get(&format!("/search{}", query(&[("q", Some(words.join(" "))), ("types", types)]))).await?, &[]),
        Cmd::Task { name, project, board, due, people } => { let mut b = json!({"name": name}); for (k, v) in [("project_id", project), ("board_id", board), ("due", due)] { if let Some(v) = v { b[k] = json!(v); } } if !people.is_empty() { b["people"] = json!(people); } let v = c.post("/tasks", &b).await?; if cli.json { show::json(&v); } else { show::out(&format!("Added {} to {}", v["name"].as_str().unwrap_or_default(), v["board_name"].as_str().unwrap_or_default())); } }
        Cmd::MyWork => { let v = c.get("/my-work").await?; if cli.json { show::json(&v); return Ok(()); } let mut any = false; for (k, rows) in v["buckets"].as_object().into_iter().flatten() { if let Some(a) = rows.as_array().filter(|a| !a.is_empty()) { any = true; show::out(&format!("{} ({})", k.replace('_', " ").to_uppercase(), a.len())); for i in a { show::out(&format!("  {}  {}", show::cell(&i["id"]), show::cell(i.get("name").unwrap_or(&i["title"])))); } } } if !any { show::out("Nothing is assigned to you."); } }
        Cmd::Report { name, from, to, group_by, project, company, user, behind, open } if behind.is_some() || !open.is_empty() => {
            let mut path = vec![]; for o in &open { let (f, v) = split(o)?; let (f, b) = f.split_once(':').map_or((f, None), |(f, b)| (f, Some(b))); path.push(json!({"field": f, "bucket": b, "value": if v.is_empty() { Value::Null } else { json!(v) }})); }
            let v = c.post(&format!("/reports/{}/drill", encode(&name)), &json!({"report": {"from": from, "to": to, "group_by": group_by, "project_id": project, "company_id": company, "user_id": user}, "column": behind, "path": path})).await?;
            if cli.json { show::json(&v); } else { show::out(&format!("{}: {}, from {} records\n", show::cell(&v["value_label"]), show::cell(&v["value"]), v["count"]));
                let (keys, heads): (Vec<&str>, Vec<String>) = v["columns"].as_array().into_iter().flatten().filter_map(|x| Some((x["key"].as_str()?, show::cell(&x["label"]).to_uppercase()))).unzip();
                show::table(&heads, &v["rows"].as_array().into_iter().flatten().map(|r| keys.iter().map(|k| { let l = &r[format!("{k}_label")]; show::cell(if l.is_null() { &r[*k] } else { l }) }).collect()).collect::<Vec<_>>()); }
        }
        Cmd::Report { name, from, to, group_by, project, company, user, .. } => print(&c.get(&format!("/reports/{}{}", encode(&name), query(&[("from", from), ("to", to), ("group_by", group_by), ("project_id", project), ("company_id", company), ("user_id", user)]))).await?, &[]),
        Cmd::Fields { source: None, .. } => { let v = c.get("/query/sources").await?; if cli.json { show::json(&v); } else { print(&v["sources"], &["key".into(), "label".into(), "kind".into()]); } }
        Cmd::Fields { source, via } => { let v = c.get(&format!("/query/fields{}", query(&[("source", source), ("via", via)]))).await?; if cli.json { show::json(&v); } else { print(&v["fields"], &["key".into(), "label".into(), "kind".into()]); } }
        Cmd::Formula { cmd } => formulas::run(&c, cmd, cli.json).await?,
        Cmd::Query { source, show, agg, field, by, filter, having, sort, subtotals, limit, formula } => {
            if show.is_empty() && agg != "count" && field.is_none() { return usage(format!("--agg {agg} needs --field")); }
            let mut b = json!({"source": source, "measure": {"agg": agg}, "group_by": by.iter().map(|g| match g.split_once(':') { Some((f, k)) => json!({"field": f, "bucket": k}), None => json!({"field": g}) }).collect::<Vec<_>>()}); if let Some(f) = field { b["measure"]["field"] = f.into(); }
            if !show.is_empty() { b["measures"] = json!(show); }
            if let Some(h) = having { b["having"] = json_arg(&h)?; }
            if !sort.is_empty() { b["sort"] = json!(sort); }
            if !formula.is_empty() { b["formulas"] = formula.iter().map(|f| formulas::def(f)).collect::<Res<Vec<_>>>()?.into(); }
            if subtotals { b["subtotals"] = true.into(); }
            if let Some(f) = filter { b["filter"] = json_arg(&f)?; }
            if let Some(l) = limit { b["limit"] = l.into(); }
            print(&c.post("/query", &b).await?, &[]);
        }
        Cmd::Import { cmd: Some(cmd), .. } => import::run(&c, cmd, cli.json).await?, Cmd::Import { load, .. } => import::load(&c, load, cli.json).await?,
        Cmd::Export { resource, board: b, format, filter, sort, output } => {
            let format = format.or_else(|| { let e = output.as_ref()?.extension()?.to_str()?.to_lowercase(); ["json", "csv", "ndjson", "xml", "xlsx", "zip"].contains(&e.as_str()).then_some(e) }).unwrap_or_else(|| "json".into());
            let mut path = match (&resource, b) { (None, None) if format == "json" || format == "zip" => format!("/org/export?format={format}"), (None, None) => return usage("The whole organisation exports as json or zip. Name a record type or a --board for the other formats."), _ if format == "zip" => return usage("zip is for the whole organisation"), (Some(r), _) => format!("/r/{}/export?format={format}", encode(r)), (None, Some(b)) => format!("/boards/{}/export?format={format}", board(&c, &b).await?) };
            if let Some(f) = filter { path += &format!("&filter={}", encode(&json_arg(&f)?.to_string())); }
            if let Some(s) = sort { path += &format!("&sort={}", encode(&s)); }
            if output.is_none() && (format == "xlsx" || format == "zip") && std::io::stdout().is_terminal() { return usage(format!("Say where to save it, such as -o file.{format}")); }
            let n = import::save(&c, &path, output.as_deref()).await?; if let Some(p) = output { eprintln!("Saved {} ({})", p.display(), import::size(n)); }
        }
        Cmd::Call { tool, args } => {
            let t = tools::get(&tool).ok_or_else(|| Fail::NotFound(format!("No tool `{tool}`. See `keystead tools`.")))?; let call = t.call(&json_arg(&args)?).map_err(Fail::Usage)?;
            let mut r = c.request(Method::from_bytes(call.method.as_bytes()).map_err(|e| Fail::Usage(e.to_string()))?, &call.path); if let Some(b) = &call.body { r = r.json(b); } print(&c.send(r).await?, &[]);
        }
        Cmd::Mcp => mcp::serve(c).await,
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    #[test] fn cli_is_consistent() { <super::Cli as clap::CommandFactory>::command().debug_assert(); }
    #[test] fn durations() { for (s, m) in [("90", 90), ("90m", 90), ("1.5h", 90), ("1h30m", 90), ("1h 30min", 90), ("1:30", 90), ("2h", 120)] { assert_eq!(super::minutes(s).ok(), Some(m), "{s}"); } for s in ["", "x", "0", "-1h", "1h99999", "nan", "inf"] { assert!(super::minutes(s).is_err(), "{s}"); } }
}
