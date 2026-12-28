//! Formulas for reports: try one, keep one for a table, change it, see where it is used.
use crate::{client::{Client, Res, usage}, query, show, tools::encode};
use clap::Subcommand;
use reqwest::Method;
use serde_json::{Value, json};

#[derive(Subcommand)] pub enum Formulas {
    /// Every function, with what goes in and an example
    Functions,
    /// Does it work? Says what is wrong and where, or its answer for a few records: `keystead formula check projects "DATE_DIFF({start_date}, {due_date}, \"days\")"`
    Check { source: String, formula: String, /// text, number, percent, money, time, date or yes_no
        #[arg(long)] kind: Option<String>, #[arg(long)] name: Option<String>, /// The key of the formula this is to replace
        #[arg(long)] key: Option<String>, /// Another formula it reads, key=formula. Repeat
        #[arg(long)] formula_too: Vec<String>, /// Only these records as examples, JSON or @file
        #[arg(long)] filter: Option<String>, /// Without answers for a few records
        #[arg(long)] no_examples: bool },
    /// Formulas worth having for a table
    Suggest { source: String },
    /// Write one from a sentence, with the organisation's assistant
    Describe { source: String, words: String },
    /// Formulas kept for tables, or for one
    List { source: Option<String> },
    /// One kept formula and where it is used
    Show { id: String },
    /// Keep a formula for every report on its table
    Keep { source: String, name: String, formula: String, #[arg(long)] kind: Option<String>, /// What reports call it; made from the name if left out
        #[arg(long)] key: Option<String>, #[arg(long)] description: Option<String>, /// Who may change it besides you and admins: ids, or `me`. Everybody who builds reports if left out
        #[arg(long)] editors: Option<String> },
    /// Change a kept formula everywhere
    Change { id: String, #[arg(long)] name: Option<String>, #[arg(long)] formula: Option<String>, #[arg(long)] kind: Option<String>, #[arg(long)] description: Option<String>, /// Ids, `me` or `all`
        #[arg(long)] editors: Option<String>, /// Although it is used
        #[arg(long)] anyway: bool },
    /// Take a kept formula away
    Delete { id: String, /// Although it is used
        #[arg(long)] anyway: bool },
}
/// `margin:percent=SUM({a}) / SUM({b})`: a formula of one question.
pub fn def(s: &str) -> Res<Value> {
    let Some((head, f)) = s.split_once('=') else { return usage(format!("`{s}` isn't key=formula")) }; let (key, kind) = head.split_once(':').map_or((head, None), |(k, t)| (k, Some(t)));
    let mut v = json!({"key": key.trim(), "formula": f.trim()}); if let Some(k) = kind { v["kind"] = k.trim().into(); } Ok(v)
}
fn who(s: &str) -> Value { match s { "all" => Value::Null, "me" => json!([]), l => l.split(',').map(str::trim).filter(|x| !x.is_empty()).collect() } }
fn with(l: Vec<(&str, Option<Value>)>) -> Value { l.into_iter().filter_map(|(k, v)| Some((k.to_string(), v?))).collect::<serde_json::Map<_, _>>().into() }

pub async fn run(c: &Client, cmd: Formulas, raw: bool) -> Res<()> {
    let list = |v: &Value, keys: &[&str]| if raw { show::json(v); } else { show::any(v, &keys.iter().map(|k| k.to_string()).collect::<Vec<_>>()); };
    match cmd {
        Formulas::Functions => { let v = c.get("/formulas/functions").await?; if raw { show::json(&v); } else { list(&v["functions"], &["name", "does", "example"]); } }
        Formulas::Check { source, formula, kind, name, key, formula_too, filter, no_examples } => {
            let more = formula_too.iter().map(|f| def(f)).collect::<Res<Vec<_>>>()?; let filter = filter.map(|f| crate::json_arg(&f)).transpose()?;
            let v = c.post("/formulas/check", &with(vec![("source", Some(source.into())), ("formula", Some(formula.clone().into())), ("kind", kind.map(Into::into)), ("name", name.map(Into::into)), ("key", key.map(Into::into)), ("formulas", (!more.is_empty()).then(|| more.into())), ("filter", filter), ("examples", no_examples.then(|| false.into()))])).await?;
            if raw { show::json(&v); } else if v["ok"] == false { let at = v["at"]["from"].as_u64().unwrap_or(0) as usize; show::out(&format!("{formula}\n{}^\n{}", " ".repeat(at), show::cell(&v["message"]))); } else {
                show::out(&format!("{}\n{}\nKind of answer: {}", show::cell(&v["shown"]), show::cell(&v["level_said"]), show::cell(&v["kind"]))); if let Some(b) = v.get("better") { show::out(&format!("Better: {}", show::cell(&b["shown"]))); }
                let e = &v["examples"]; if let Some(l) = e["columns"].as_array() { let cols: Vec<&str> = l.iter().filter_map(|x| x["key"].as_str()).collect(); show::table(&l.iter().map(|x| show::cell(&x["label"]).to_uppercase()).collect::<Vec<_>>(), &e["rows"].as_array().into_iter().flatten().map(|r| cols.iter().map(|k| { let n = &r[format!("{k}_label")]; show::cell(if n.is_null() { &r[*k] } else { n }) }).collect()).collect::<Vec<_>>()); } else if e.is_object() { show::out(&format!("Altogether: {}", show::cell(&e["all"]))); } }
        }
        Formulas::Suggest { source } => { let v = c.get(&format!("/formulas/suggestions{}", query(&[("source", Some(source))]))).await?; list(&v["data"], &["name", "shown", "kind", "why"]); }
        Formulas::Describe { source, words } => { let v = c.post("/formulas/describe", &json!({"source": source, "words": words})).await?; list(&v, &[]); }
        Formulas::List { source } => { let v = c.get(&format!("/formulas{}", query(&[("source", source)]))).await?; list(&v["data"], &["id", "source", "key", "name", "shown", "level"]); }
        Formulas::Show { id } => list(&c.get(&format!("/formulas/{}", encode(&id))).await?, &[]),
        Formulas::Keep { source, name, formula, kind, key, description, editors } => list(&c.post("/formulas", &with(vec![("source", Some(source.into())), ("name", Some(name.into())), ("formula", Some(formula.into())), ("kind", kind.map(Into::into)), ("key", key.map(Into::into)), ("description", description.map(Into::into)), ("editors", editors.map(|e| who(&e)))])).await?, &[]),
        Formulas::Change { id, name, formula, kind, description, editors, anyway } => list(&c.send(c.request(Method::PATCH, &format!("/formulas/{}", encode(&id))).json(&with(vec![("name", name.map(Into::into)), ("formula", formula.map(Into::into)), ("kind", kind.map(Into::into)), ("description", description.map(Into::into)), ("editors", editors.map(|e| who(&e))), ("anyway", anyway.then(|| true.into()))]))).await?, &[]),
        Formulas::Delete { id, anyway } => { c.send(c.request(Method::DELETE, &format!("/formulas/{}{}", encode(&id), if anyway { "?anyway=true" } else { "" }))).await?; }
    }
    Ok(())
}
#[cfg(test)]
mod tests { #[test] fn a_formula_in_one_argument() { assert_eq!(super::def("share:percent=SUM({a}) / SUM({b}) = 1").unwrap(), serde_json::json!({"key": "share", "kind": "percent", "formula": "SUM({a}) / SUM({b}) = 1"})); assert!(super::def("x").is_err()); } }
