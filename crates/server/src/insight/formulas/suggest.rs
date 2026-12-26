//! Formulas worth having for a table, found by rules from its fields and links. Each is worked out before it is offered.
use super::{check::{self, Ask}, of_table};
use crate::{ctx::{App, Ctx, Tx}, error::Result, insight::{drill::{fields_of, kind_of}, fields::{Field, Source}}};
use axum::{Json, Router, extract::Query, routing::get};
use serde::Deserialize;
use serde_json::{Value, json};

pub fn routes() -> Router<App> { Router::new().route("/formulas/suggestions", get(suggest_h)) }
#[derive(Deserialize)] struct Of { source: String }
async fn suggest_h(ctx: Ctx, Query(q): Query<Of>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let l = suggestions(&mut tx, &q.source).await?; Ok(Json(json!({"data": l}))) }

struct Idea { name: String, formula: String, kind: Option<&'static str>, why: String }
pub async fn suggestions(tx: &mut Tx, source: &str) -> Result<Vec<Value>> {
    let src = Source::whole(tx, source, &[]).await?; let fields: Vec<(String, Field)> = fields_of(tx, &src).await?.into_iter().filter(|f| !f.0.starts_with(super::WITHIN) && !f.0.ends_with(".start")).collect(); let mut ideas = by_rule(&fields);
    // One step along each link: how long the client has been one, how far into the project something happened.
    if let Some(day) = first(&fields, &["date", "issue_date", "start_date", "starts_at"]) { for (k, f) in &fields { if !matches!(src.link(tx, k), Some("projects")) { continue; } let far = format!("{k}.start_date"); ideas.push(Idea { name: format!("Days into the {}", f.name.to_lowercase()), formula: format!("DATE_DIFF({{{far}}}, {{{day}}}, \"days\")"), kind: None, why: format!("From the start of the {} to {}", f.name.to_lowercase(), fields.iter().find(|x| x.0 == day).map(|x| x.1.name.to_lowercase()).unwrap_or_default()) }); break; } }
    let have = of_table(tx, source).await?; let mut out = vec![];
    for i in ideas { if out.len() >= 8 { break; } let a = Ask { source: source.into(), formula: i.formula, key: None, name: Some(i.name.clone()), kind: i.kind.map(Into::into), formulas: vec![], filter: Value::Null, examples: false }; let Ok(f) = check::look(tx, &a, false).await? else { continue }; if have.iter().any(|h| h.formula == f.def.formula) { continue; }
        out.push(json!({"name": i.name, "formula": f.def.formula, "shown": f.said["shown"], "kind": f.said["kind"], "level": f.said["level"], "why": i.why})); } Ok(out)
}
fn first(fields: &[(String, Field)], keys: &[&str]) -> Option<String> { keys.iter().find(|k| fields.iter().any(|f| f.0 == **k)).map(|k| k.to_string()) }
/// The first number whose name says one of these words, best word first.
fn number<'a>(fields: &'a [(String, Field)], money: bool, words: &[&str], not: &[&str]) -> Option<&'a (String, Field)> { words.iter().find_map(|w| fields.iter().find(|(k, f)| { let said = format!("{} {}", k.to_lowercase(), f.name.to_lowercase()); kind_of(f) == "number" && (!money || f.format == Some("money")) && f.format != Some("percent") && said.split(|c: char| !c.is_alphanumeric()).any(|x| x == *w) && !not.iter().any(|n| said.contains(n)) })) }
fn by_rule(fields: &[(String, Field)]) -> Vec<Idea> {
    let mut l = vec![]; let has = |k: &str| fields.iter().any(|f| f.0 == k); let name = |k: &str| fields.iter().find(|f| f.0 == k).map(|f| f.1.name.to_lowercase()).unwrap_or_default(); let mut say = |name: &str, formula: String, kind, why: String| l.push(Idea { name: name.into(), formula, kind, why });
    let income = number(fields, true, &["revenue", "value", "price", "total", "subtotal", "budget", "fee", "amount"], &["cost", "tax", "rate"]); let cost = number(fields, true, &["cost", "costs", "expenses", "spend"], &["rate"]);
    if let (Some((a, f)), Some((b, g))) = (income, cost) { say("Margin", format!("(SUM({{{a}}}) - SUM({{{b}}})) / SUM({{{a}}})"), Some("percent"), format!("What is left of {} after {}", f.name.to_lowercase(), g.name.to_lowercase())); say("Profit", format!("{{{a}}} - {{{b}}}"), Some("money"), format!("{} less {}", f.name, g.name.to_lowercase())); }
    if let Some((m, _)) = number(fields, false, &["minutes", "hours", "time"], &[]) {
        if has("billable") { say("Billable share", format!("SUMIF({{billable}}, {{{m}}}) / SUM({{{m}}})"), Some("percent"), "How much of the time can be billed".into()); }
        if let Some((a, f)) = income { let per = if m.contains("minutes") { format!("(SUM({{{m}}}) / 60)") } else { format!("SUM({{{m}}})") }; say("Average rate per hour", format!("SUM({{{a}}}) / {per}"), Some("money"), format!("{} for each hour", f.name)); }
    }
    let due = first(fields, &["due_date", "due", "expected_close", "end_date"]).or_else(|| fields.iter().find(|f| kind_of(&f.1) == "date" && f.1.name.to_lowercase().contains("due")).map(|f| f.0.clone()));
    if let Some(d) = &due { let open = if has("done") { "AND(NOT({done}), " } else { "AND(" }; say("Days overdue", format!("IF({open}{{{d}}} < TODAY()), DATE_DIFF({{{d}}}, TODAY(), \"days\"), 0)"), Some("number"), format!("Days since {}, 0 while there is time", name(d))); say("Days left", format!("DATE_DIFF(TODAY(), {{{d}}}, \"days\")"), Some("number"), format!("Days until {}", name(d))); }
    let start = first(fields, &["start_date", "starts_at", "issue_date"]); if let (Some(a), Some(z)) = (&start, first(fields, &["end_date", "due_date", "ends_at"])) { say("Duration in days", format!("DATE_DIFF({{{a}}}, {{{z}}}, \"days\")"), Some("number"), format!("From {} to {}", name(a), name(&z))); }
    // Two amounts where one is planned and the other used.
    if let (Some((p, f)), Some((u, g))) = (number(fields, false, &["budget", "estimate", "estimated", "planned", "cap"], &[]), number(fields, false, &["spent", "used", "actual", "logged", "invoiced"], &[])) && p != u && f.format == g.format { say("Used of plan", format!("SUM({{{u}}}) / SUM({{{p}}})"), Some("percent"), format!("{} against {}", g.name, f.name.to_lowercase())); }
    if let Some((k, f)) = fields.iter().find(|(_, f)| match &f.label { crate::insight::fields::Label::Options(o) => o.as_array().is_some_and(|l| l.iter().any(|o| matches!(o["id"].as_str(), Some("won")) || o["label"].as_str().is_some_and(|x| x.eq_ignore_ascii_case("done")))), crate::insight::fields::Label::Words => false, _ => false }) { let won = match &f.label { crate::insight::fields::Label::Options(o) => o.as_array().into_iter().flatten().find(|o| o["id"] == "won" || o["label"].as_str().is_some_and(|x| x.eq_ignore_ascii_case("done"))).and_then(|o| o["label"].as_str()).unwrap_or_default().replace('"', ""), _ => String::new() }; say(&format!("Share {}", won.to_lowercase()), format!("COUNTIF({{{k}}} = \"{won}\") / COUNT_RECORDS()"), Some("percent"), format!("How many of all records are {}", won.to_lowercase())); }
    if has("created_at") { say("Age in days", "DATE_DIFF({created_at}, TODAY(), \"days\")".into(), Some("number"), "Days since it was made".into()); }
    l
}
