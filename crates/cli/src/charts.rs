//! `keystead charts …`
use crate::{Res, client::Client, json_arg, list, show};
use clap::Subcommand;
use serde_json::{Value, json};

#[derive(Subcommand)] pub enum Charts {
    /// Which charts suit it, best first: `keystead charts suggest deals`, or a question as JSON, @file or -
    Suggest { data: String, #[arg(long)] period: Option<String> },
    /// What stands out in a widget given as JSON {type, settings}: `keystead charts findings @chart.json`
    Findings { chart: String, #[arg(long)] period: Option<String> },
    /// The figures of a widget given as JSON {type, settings}, without making it
    Preview { chart: String, #[arg(long)] period: Option<String> },
    /// Every setting of a chart's look: colours, labels, axes, columns
    Look,
}
fn asked(text: &str, period: Option<String>) -> Res<Value> { let mut b = json_arg(text)?; if let Some(p) = period { b["filters"] = json!({"period": p}); } Ok(b) }
pub async fn run(c: &Client, cmd: Charts, raw: bool) -> Res<()> {
    let columns = |k: &[&str]| k.iter().map(|k| k.to_string()).collect::<Vec<_>>();
    match cmd {
        Charts::Suggest { data, period } => {
            let mut b = if data.starts_with(['{', '@']) || data == "-" { json!({"query": json_arg(&data)?}) } else { json!({"source": data}) };
            if let Some(p) = period { b["filters"] = json!({"period": p}); }
            let v = c.post("/charts/suggest", &b).await?; if raw { show::json(&v); return Ok(()); }
            if let Some(n) = v["none"].as_str() { show::out(n); return Ok(()); }
            show::any(&v["charts"], &columns(&["type", "title", "why"])); if !list(&v["poor"]).is_empty() { show::out("\nFits badly"); show::any(&v["poor"], &columns(&["type", "why"])); }
        }
        Charts::Findings { chart, period } => {
            let v = c.post("/charts/findings", &asked(&chart, period)?).await?; if raw { show::json(&v); return Ok(()); }
            if let Some(w) = v["why"].as_str() { show::out(&show::clean(w)); }
            for f in list(&v["findings"]) { show::out(&show::cell(&f["text"])); }
            if let Some(w) = v["caution"].as_str() { show::out(&format!("\n{w}")); }
        }
        Charts::Preview { chart, period } => show::json(&c.post("/dashboards/preview", &asked(&chart, period)?).await?),
        Charts::Look => { let v = c.get("/charts/look").await?; if raw { show::json(&v); } else { show::any(&v["settings"], &columns(&["key", "kind", "choices", "about"])); } }
    }
    Ok(())
}
