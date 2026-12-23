//! Tables for people. Scripts use `--json`, which is the API's answer untouched.
use serde_json::Value;
use std::io::Write;

/// Writes to stdout; a closed pipe (`| head`) is not an error.
pub fn out(s: &str) { let _ = writeln!(std::io::stdout(), "{s}"); }
pub fn json(v: &Value) { out(&serde_json::to_string_pretty(v).unwrap_or_default()); }

/// Record text comes from other people: control characters could rewrite the terminal.
pub fn clean(s: &str) -> String { s.chars().map(|c| if c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') { ' ' } else { c }).collect() }
pub fn cell(v: &Value) -> String {
    clean(&match v {
        Value::Null => String::new(), Value::String(s) => s.clone(), Value::Bool(b) => if *b { "yes" } else { "no" }.into(), Value::Array(a) => a.iter().map(cell).collect::<Vec<_>>().join(", "),
        Value::Object(m) => { if let (Some(a), Some(b)) = (m.get("start"), m.get("end")) { format!("{} – {}", cell(a), cell(b)) } else { ["date", "name", "label", "text", "url", "address", "id"].iter().find_map(|k| m.get(*k).filter(|v| !v.is_null())).map(cell).unwrap_or_else(|| v.to_string()) } }
        v => v.to_string(),
    })
}
const DULL: &[&str] = &["org_id", "created_by", "created_at", "updated_at", "deleted_at", "position", "color", "icon", "custom", "version", "seq", "settings"];

/// A record as shown: names instead of ids for its links, custom fields alongside the others.
fn flat(r: &Value) -> Vec<(String, String)> {
    let mut o = vec![];
    for (k, v) in r.as_object().into_iter().flatten() { if k.starts_with('_') { continue; }
    if k == "custom" { for (k, v) in v.as_object().into_iter().flatten() { o.push((k.clone(), cell(v))); } continue; } o.push((k.clone(), cell(r["_labels"].get(k).unwrap_or(v)))); }
    o
}
pub fn rows(rows: &[Value], fields: &[String]) {
    if rows.is_empty() { return out("Nothing found."); }
    let flat: Vec<Vec<(String, String)>> = rows.iter().map(flat).collect();
    let cols: Vec<String> = if !fields.is_empty() { fields.to_vec() } else {
        let mut c: Vec<String> = vec![]; for r in &flat { for (k, v) in r { if !v.is_empty() && v != "{}" && !DULL.contains(&k.as_str()) && k != "id" && !c.contains(k) { c.push(k.clone()); } } }
        // What a record is called comes first.
        c.sort_by_key(|k| !matches!(k.as_str(), "name" | "title" | "subject" | "number"));
        // The id goes last and always fits: it is what the next command needs.
        c.truncate(6); if flat.iter().any(|r| r.iter().any(|(k, _)| k == "id")) { c.push("id".into()); } c };
    table(&cols, &flat.iter().map(|r| cols.iter().map(|c| r.iter().find(|(k, _)| k == c).map(|(_, v)| v.clone()).unwrap_or_default()).collect()).collect::<Vec<_>>());
}
pub fn table(cols: &[String], rows: &[Vec<String>]) {
    let cut = |s: &str| if s.chars().count() > 40 { format!("{}…", s.chars().take(39).collect::<String>()) } else { s.to_string() };
    let rows: Vec<Vec<String>> = rows.iter().map(|r| r.iter().map(|c| cut(c)).collect()).collect(); let head: Vec<String> = cols.iter().map(|c| clean(&c.trim_end_matches("_id").replace('_', " ").to_uppercase())).collect();
    let w: Vec<usize> = (0..cols.len()).map(|i| rows.iter().filter_map(|r| r.get(i)).chain([&head[i]]).map(|s| s.chars().count()).max().unwrap_or(0)).collect();
    for r in std::iter::once(&head).chain(&rows) { out(r.iter().zip(&w).map(|(c, w)| format!("{c}{}", " ".repeat(w - c.chars().count()))).collect::<Vec<_>>().join("  ").trim_end()); }
}
pub fn record(r: &Value) { let f = flat(r); let w = f.iter().map(|x| x.0.chars().count()).max().unwrap_or(0); for (k, v) in f { if !v.is_empty() && v != "{}" { out(&format!("{k:w$}  {v}")); } } }
/// Whatever came back, in the most readable form its shape allows.
pub fn any(v: &Value, fields: &[String]) {
    match v {
        Value::Null => out("Done."), Value::Array(a) if a.iter().all(Value::is_object) => rows(a, fields),
        Value::Object(m) if m.get("columns").is_some_and(Value::is_array) && m.get("rows").is_some_and(Value::is_array) => {
            // Reports: rows are lists, or objects keyed by column.
            let cols: Vec<(String, String)> = m["columns"].as_array().into_iter().flatten().map(|c| { let k = c["key"].as_str().or(c.as_str()).unwrap_or_default().to_string(); (k.clone(), c["label"].as_str().map(String::from).unwrap_or(k)) }).collect();
            let get = |r: &Value| cols.iter().enumerate().map(|(i, (k, _))| cell(if r.is_array() { &r[i] } else { &r[k.as_str()] })).collect::<Vec<_>>();
            let mut rs: Vec<Vec<String>> = m["rows"].as_array().into_iter().flatten().map(get).collect(); if let Some(t) = m.get("totals").filter(|t| t.is_object() || t.is_array()) { rs.push(get(t)); }
            table(&cols.iter().map(|c| c.1.clone()).collect::<Vec<_>>(), &rs);
        }
        Value::Object(m) => match ["data", "results"].iter().find_map(|k| m.get(*k)).and_then(Value::as_array) { Some(a) => { rows(a, fields); if let Some(t) = m.get("total").and_then(Value::as_u64).filter(|t| *t > a.len() as u64) { eprintln!("Showing {} of {t}. Use --limit and --offset for more.", a.len()); } } None => record(v) },
        v => out(&cell(v)),
    }
}
