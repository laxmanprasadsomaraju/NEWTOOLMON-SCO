//! Turns a source value into exactly what a board cell or a resource field accepts.
//! Sources send plain text or loosely typed JSON; anything that doesn't fit is an `Err` naming the value.
use crate::{ctx::Tx, error::Result};
use chrono::Timelike;
use keystead_core::{infer::{self, Format}, registry::Kind};
use serde_json::{Value, json};
use std::collections::HashMap;
use uuid::Uuid;

/// Plain text of any source value.
pub fn text(v: &Value) -> String {
    match v {
        Value::Null => String::new(), Value::String(s) => s.trim().to_string(), Value::Bool(b) => if *b { "Yes".into() } else { "No".into() }, Value::Number(n) => n.to_string(),
        Value::Array(a) => a.iter().map(text).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "),
        Value::Object(m) => {
            if let (Some(a), Some(b)) = (m.get("start"), m.get("end")) { return format!("{} - {}", text(a), text(b)); }
            if let Some(d) = m.get("date") { return [text(d), m.get("time").map(text).unwrap_or_default()].join(" ").trim().to_string(); }
            ["label", "name", "text", "email", "address", "url", "id"].iter().find_map(|k| m.get(*k)).map(text).unwrap_or_default()
        }
    }
}
pub fn is_blank(v: &Value) -> bool { match v { Value::Null => true, Value::String(s) => s.trim().is_empty(), Value::Array(a) => a.is_empty(), Value::Object(m) => m.is_empty(), _ => false } }

/// The option labels in a value; `multiple` splits text on commas. Objects may carry `{label, color, done}`.
pub fn labels(v: &Value, multiple: bool) -> Vec<Value> {
    match v {
        Value::Array(a) => a.iter().flat_map(|x| labels(x, false)).collect(),
        Value::Object(m) if m.get("label").is_some_and(|l| !is_blank(l)) => vec![v.clone()],
        _ => { let t = text(v); if t.is_empty() { vec![] } else if multiple { infer::list(&t).into_iter().map(|l| json!({"label": l})).collect() } else { vec![json!({"label": t})] } }
    }
}

/// Members of the organisation by email, and by name where the name is unique.
#[derive(Clone, Default)]
pub struct People { by: HashMap<String, Option<Uuid>>, names: HashMap<Uuid, String> }
impl People {
    pub async fn load(tx: &mut Tx) -> Result<People> {
        let rows: Vec<(Uuid, String, String)> = sqlx::query_as("select u.id, u.email, u.name from memberships m join users u on u.id = m.user_id where m.org_id = cur_org() and m.active").fetch_all(&mut *tx.c).await?;
        let mut p = People::default();
        for (id, email, name) in rows {
            p.by.insert(email.to_lowercase(), Some(id)); let n = name.trim().to_lowercase();
            p.by.entry(n).and_modify(|x| if *x != Some(id) { *x = None; }).or_insert(Some(id));
            p.names.insert(id, name);
        }
        Ok(p)
    }
    /// The user's own choices from the mapping win. Only members of this organisation are accepted.
    pub fn choose(&mut self, chosen: &HashMap<String, Option<Uuid>>) { for (k, v) in chosen { if v.is_none_or(|id| self.names.contains_key(&id)) { self.by.insert(k.trim().to_lowercase(), *v); } } }
    pub fn find(&self, s: &str) -> Option<Uuid> { self.by.get(&s.trim().to_lowercase()).copied().flatten() }
    pub fn name(&self, id: Uuid) -> &str { self.names.get(&id).map(String::as_str).unwrap_or_default() }
    /// Each person named in a value: what the source calls them and who that is here.
    pub fn read(&self, v: &Value) -> Vec<(String, Option<Uuid>)> {
        match v {
            Value::Array(a) => a.iter().flat_map(|x| self.read(x)).collect(),
            Value::Object(m) => {
                let (e, n) = (m.get("email").map(text).unwrap_or_default(), m.get("name").map(text).unwrap_or_default());
                let shown = if e.is_empty() { n.clone() } else { e.clone() };
                if shown.is_empty() { vec![] } else { vec![(shown, self.find(&e).or_else(|| self.find(&n)))] }
            }
            // "Doe, Jane" is one person if we know her; otherwise commas separate people.
            _ => { let t = text(v); if t.is_empty() { vec![] } else if let Some(id) = self.find(&t) { vec![(t, Some(id))] } else { infer::list(&t).into_iter().map(|p| { let id = self.find(&p); (p, id) }).collect() } }
        }
    }
}

fn num(v: &Value, f: Format) -> Result<Value, String> {
    if v.is_number() { return Ok(v.clone()); }
    let t = text(v); let (n, _) = infer::number(&t, f).ok_or_else(|| format!("“{}” is not a number", short(&t)))?;
    n.normalize().to_string().parse::<serde_json::Number>().map(Value::Number).map_err(|_| format!("“{}” is not a number", short(&t)))
}
fn day(v: &Value, f: Format) -> Result<(chrono::NaiveDate, Option<chrono::NaiveTime>), String> { let t = text(v); infer::date(&t, f).ok_or_else(|| format!("“{}” is not a date", short(&t))) }
pub fn short(s: &str) -> String { let mut o: String = s.chars().take(60).collect(); if o.len() < s.len() { o.push('…'); } o }

/// Column types the importer can fill. Everything else is computed or needs an upload.
pub const CELL_TYPES: &[&str] = &["text", "long_text", "email", "phone", "link", "number", "rating", "progress", "status", "dropdown", "tags", "checkbox", "date", "timeline", "week", "hour", "people", "country", "location", "color", "timezone", "relation", "dependency", "record"];

/// A board cell of type `ty`, for every type that needs no lookups (options, people and links are resolved by the caller).
pub fn cell(ty: &str, v: &Value, f: Format) -> Result<Value, String> {
    let t = text(v); let no = |what: &str| Err(format!("“{}” is not {what}", short(&t)));
    Ok(match ty {
        "text" | "timezone" => t.into(),
        // Descriptions from JSON sources keep their line breaks.
        "long_text" => v.as_str().map(|s| s.trim().to_string()).unwrap_or(t).into(),
        "email" | "phone" | "link" => {
            let key = if ty == "link" { "url" } else { ty };
            let raw = v.get(key).map(text).unwrap_or_else(|| t.clone());
            if ty == "email" && !infer::is_email(&raw) { return no("an email address"); }
            if ty == "link" && !infer::is_url(&raw) { return no("a link"); }
            match v.get("text").map(text) { Some(label) if !label.is_empty() && label != raw => json!({"text": label, key: raw}), _ => raw.into() }
        }
        "number" | "rating" | "progress" => num(v, f)?,
        "checkbox" => match v { Value::Bool(b) => json!(b), _ => match infer::boolean(&t) { Some(b) => json!(b), None => return no("yes or no") } },
        "date" => { let (d, time) = day(v, f)?; match time.filter(|t| t.num_seconds_from_midnight() > 0) { Some(t) => json!({"date": d, "time": t.format("%H:%M").to_string()}), None => json!({"date": d}) } }
        "timeline" | "week" => {
            let (a, b) = match (v.get("start"), v.get("end")) { (Some(a), Some(b)) => (day(a, f)?.0, day(b, f)?.0), _ => match infer::range(&t, f) { Some(r) => r, None => { let d = day(v, f)?.0; (d, d) } } };
            if a > b { return Err(format!("“{}” ends before it starts", short(&t))); }
            json!({"start": a, "end": b})
        }
        "hour" => match infer::date(&format!("2000-01-01 {t}"), f).and_then(|d| d.1) { Some(t) => t.format("%H:%M").to_string().into(), None => return no("a time") },
        "country" => if t.len() == 2 && t.bytes().all(|b| b.is_ascii_alphabetic()) { t.to_uppercase().into() } else { return no("a two-letter country code") },
        "location" => match v { Value::Object(m) if m.contains_key("lat") => v.clone(), _ => json!({"address": t}) },
        "color" => if t.len() == 7 && t.starts_with('#') && t[1..].bytes().all(|b| b.is_ascii_hexdigit()) { t.to_lowercase().into() } else { return no("a colour like #30a46c") },
        o => return Err(format!("{o} columns can't be imported")),
    })
}

/// A resource field, for every kind but references.
pub fn field(kind: &Kind, v: &Value, f: Format) -> Result<Value, String> {
    let t = text(v);
    Ok(match kind {
        Kind::Text => t.into(), Kind::Long => v.as_str().map(|s| s.trim().to_string()).unwrap_or(t).into(),
        Kind::Num | Kind::Money | Kind::Pct => num(v, f)?,
        Kind::Int => match num(v, f)?.as_f64().map(f64::round) { Some(n) if n.abs() < 2e9 => json!(n as i64), _ => return Err(format!("“{}” is too large", short(&t))) },
        Kind::Date => json!(day(v, f)?.0),
        Kind::Datetime => { if chrono::DateTime::parse_from_rfc3339(&t).is_ok() { t.into() } else { let (d, time) = day(v, f)?; d.and_time(time.unwrap_or_default()).and_utc().to_rfc3339().into() } }
        Kind::Bool => match v { Value::Bool(b) => json!(b), _ => json!(infer::boolean(&t).ok_or_else(|| format!("“{}” is not yes or no", short(&t)))?) },
        Kind::Enum(o) => { let s = infer::slug(&t); json!(o.iter().find(|x| **x == s || x.replace('_', "") == s.replace('_', "")).ok_or_else(|| format!("“{}” is not one of {}", short(&t), o.join(", ")))?) }
        Kind::Tags => json!(labels(v, true).iter().map(|l| text(&l["label"])).collect::<Vec<_>>()),
        Kind::Json => match v { Value::Object(_) | Value::Array(_) => v.clone(), _ => json!({"text": t}) },
        Kind::Uuid | Kind::Ref(_) | Kind::Refs(_) => return Err("Links are resolved separately".into()),
    })
}

/// Our rich-text document for plain text, one paragraph per line.
pub fn rich(t: &str) -> Value {
    json!({"type": "doc", "content": t.lines().map(|l| if l.trim().is_empty() { json!({"type": "paragraph"}) } else { json!({"type": "paragraph", "content": [{"type": "text", "text": l}]}) }).collect::<Vec<_>>()})
}

/// Any colour a source may use (`#abc`, `#aabbcc`, `done-green`) as `#rrggbb`; `None` when it can't be read.
pub fn hex(v: &Value) -> Option<String> {
    let c = v.as_str()?.trim().to_lowercase();
    if let Some(h) = c.strip_prefix('#') {
        if !h.bytes().all(|b| b.is_ascii_hexdigit()) { return None; }
        return match h.len() { 6 => Some(c), 3 => Some(h.chars().fold("#".into(), |s, x| format!("{s}{x}{x}"))), _ => None };
    }
    [("green", "#30a46c"), ("red", "#e5484d"), ("orange", "#f76b15"), ("yellow", "#ffc53d"), ("purple", "#8e4ec6"), ("indigo", "#5b5bd6"), ("blue", "#0091ff"), ("pink", "#e93d82"), ("teal", "#12a594"), ("brown", "#ad7f58"), ("black", "#1c2024"), ("gray", "#8b8d98"), ("grey", "#8b8d98")]
        .iter().find(|(n, _)| c.contains(n)).map(|(_, h)| h.to_string())
}
#[cfg(test)]
mod colour_tests {
    #[test]
    fn colours_are_normalised() {
        for (from, to) in [("#FFF", Some("#ffffff")), ("#00C875", Some("#00c875")), ("done-green", Some("#30a46c")), ("#12", None), ("#é1", None), ("sunset", None)] { assert_eq!(super::hex(&from.into()).as_deref(), to, "{from}"); }
    }
}
