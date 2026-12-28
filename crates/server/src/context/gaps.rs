//! What is missing, unclear or contradictory, the most valuable first, each with why it matters and what to do.
use super::{catalogue::{Catalogue, Field, Metric, Table}, notes};
use chrono::Utc;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};

fn gap(kind: &str, at: &str, name: &str, worth: i64, title: String, why: String, fix: &str) -> Value { json!({"kind": kind, "ref": at, "name": name, "worth": worth, "title": title, "why": why, "fix": fix}) }
/// People leave these to the text of a column; they need no explaining.
fn plain(f: &Field) -> bool { matches!(f.raw.as_str(), "button" | "auto_number" | "item_id" | "created_log" | "updated_log" | "color") || matches!(f.name.to_lowercase().as_str(), "name" | "notes" | "files" | "email" | "phone") }

pub fn find(c: &Catalogue) -> Vec<Value> {
    let mut out: Vec<Value> = vec![]; let real = |t: &&Table| t.kind != "type" || !t.boards.is_empty();
    let used = |t: &Table| if t.why.is_empty() { format!("{} rows", t.rows.unwrap_or(0)) } else { format!("It is {}", t.why.join(", ")) };
    for t in c.tables.iter().filter(real) {
        let rows = t.rows.unwrap_or(0); let size = ((rows.max(1) as f64).log10() * 5.0) as i64;
        if t.kind != "outside" && t.about.is_none() && (rows > 0 || t.weight > 0) { out.push(gap("no_description", &t.at, &t.name, 20 + t.weight / 2 + size, format!("“{}” isn't described", t.name), format!("{}, but nothing says what it is for", used(t)), "describe")); }
        if t.kind == "outside" {
            if t.about.is_none() { out.push(gap("no_description", &t.at, &t.name, 12, format!("“{}” in {} isn't described", t.name, t.place.as_deref().unwrap_or("another system")), "Nothing can be looked up there from here, so its description is all that people and agents have".into(), "describe")); }
            if !c.links.iter().any(|l| l.from == t.at || l.to == t.at) { out.push(gap("not_linked", &t.at, &t.name, 16, format!("“{}” in {} isn't connected to anything", t.name, t.place.as_deref().unwrap_or("another system")), "Say which table here holds the same things, or what it belongs to".into(), "open")); }
            if t.origin.is_some_and(|o| o != "people") && t.certified.is_none() && t.about.is_some() { out.push(gap("unconfirmed", &t.at, &t.name, 13, format!("Check “{}” in {}", t.name, t.place.as_deref().unwrap_or("another system")), if t.origin == Some("import") { "It came from a file and nobody here has confirmed it".into() } else { "An agent described it and nobody has confirmed it".into() }, "certify")); } continue;
        }
        if t.weight >= 40 && t.owner.is_none() && t.kind != "business" { out.push(gap("no_owner", &t.at, &t.name, 10 + t.weight / 3, format!("Nobody looks after “{}”", t.name), format!("{}, so someone should answer questions about it", used(t)), "owner")); }
        if t.certified.as_ref().is_some_and(|x| x["outdated"] == true) { out.push(gap("outdated_certificate", &t.at, &t.name, 25 + t.weight / 3, format!("The description of “{}” changed after it was certified", t.name), "What someone agreed to is no longer what it says".into(), "certify")); }
        if t.kind == "board" && rows > 0 && !t.why.is_empty() && let Some(d) = t.changed_at.map(|a| (Utc::now() - a).num_days()).filter(|d| *d > 90) { out.push(gap("stale", &t.at, &t.name, 25 + t.weight / 2, format!("“{}” hasn't changed for {d} days", t.name), format!("{}, so its figures may be out of date", used(t)), "open")); }
        for f in t.fields.iter().filter(|_| t.kind != "type") {
            let reach = f.used_by.len() as i64;
            if f.meaning.is_none() && !plain(f) && !f.sub && rows > 0 { out.push(gap("no_description", &f.at, &format!("{} › {}", t.name, f.name), 4 + t.weight / 6 + 7 * reach.min(6) + if f.worked_out.is_some() { 6 } else { 0 }, format!("“{}” of “{}” isn't explained", f.name, t.name), if reach > 0 { format!("Used by {}", f.used_by.iter().take(3).cloned().collect::<Vec<_>>().join("; ")) } else { "Nobody but its maker can be sure what it means".into() }, "describe")); }
            if let Some(p) = f.filled.filter(|p| *p < 5.0 && rows >= 20) && (reach > 0 || t.kind == "board" && !f.readonly && !plain(f)) { out.push(gap("empty_field", &f.at, &format!("{} › {}", t.name, f.name), 3 + 9 * reach.min(6), format!("“{}” of “{}” is almost never filled in", f.name, t.name), if reach > 0 { format!("Only {p}% of rows have it, yet it is used by {}", f.used_by.iter().take(3).cloned().collect::<Vec<_>>().join("; ")) } else { format!("Only {p}% of rows have it") }, "open")); }
            if f.certified.as_ref().is_some_and(|x| x["outdated"] == true) { out.push(gap("outdated_certificate", &f.at, &format!("{} › {}", t.name, f.name), 20 + 3 * reach, format!("The meaning of “{}” changed after it was certified", f.name), "What someone agreed to is no longer what it says".into(), "certify")); }
        }
    }
    // One name, two meanings: only where people named things themselves, and only when it can mislead.
    let mut by_name: BTreeMap<String, Vec<(&Table, &Field)>> = BTreeMap::new();
    for t in c.tables.iter().filter(|t| t.kind == "board") { for f in t.fields.iter().filter(|f| f.id.is_some() && !f.sub) { by_name.entry(f.name.trim().to_lowercase()).or_default().push((t, f)); } }
    for (_, l) in by_name.iter().filter(|(_, l)| l.len() > 1) {
        let (t, f) = l.iter().max_by_key(|(t, _)| t.weight).copied().unwrap_or(l[0]); let Some((o, g, how)) = l.iter().filter(|(o, _)| o.at != t.at).find_map(|(o, g)| Some((*o, *g, differs(f, g)?))) else { continue };
        let n = l.iter().filter(|(_, g)| differs(f, g).is_some()).count(); let mut v = gap("same_name", &f.at, &format!("{} › {}", t.name, f.name), 12 + t.weight.max(o.weight) / 3 + 3 * (f.used_by.len() + g.used_by.len()) as i64, format!("“{}” means different things on “{}” and “{}”", f.name, t.name, o.name), format!("{how}{}. An answer that mixes them would be wrong", if n > 1 { format!(", and so on {} more boards", n - 1) } else { String::new() }), "describe"); v["other"] = g.at.clone().into(); out.push(v);
    }
    for m in &c.metrics {
        if let Some(b) = &m.broken { out.push(gap("broken_metric", &m.at, &m.name, 60 + m.weight / 2, format!("“{}” can't be worked out", m.name), b.clone(), "metric")); }
        if m.about.is_none() { out.push(gap("no_description", &m.at, &m.name, 25 + m.weight / 2, format!("“{}” isn't described", m.name), if m.used_by.is_empty() { "A metric needs one agreed meaning".into() } else { format!("Used by {}", m.used_by.iter().take(3).cloned().collect::<Vec<_>>().join("; ")) }, "describe")); }
        if m.certified.is_none() && m.weight >= 15 { out.push(gap("not_certified", &m.at, &m.name, 10 + m.weight / 3, format!("Nobody has confirmed “{}”", m.name), format!("Used by {}", m.used_by.iter().take(3).cloned().collect::<Vec<_>>().join("; ")), "certify")); }
        if m.certified.as_ref().is_some_and(|x| x["outdated"] == true) { out.push(gap("outdated_certificate", &m.at, &m.name, 30 + m.weight / 3, format!("The description of “{}” changed after it was certified", m.name), "What someone agreed to is no longer what it says".into(), "certify")); }
    }
    for (i, a) in c.metrics.iter().enumerate() { for b in &c.metrics[i + 1..] { if let Some(why) = clash(a, b) { let mut v = gap("conflicting_metrics", &a.at, &a.name, 45 + a.weight.max(b.weight) / 2, format!("“{}” and “{}” {why}", a.name, b.name), format!("{}: {}. {}: {}", a.name, a.definition, b.name, b.definition), "metric"); v["other"] = b.at.clone().into(); out.push(v); } } }
    let mut words: HashMap<String, Vec<(String, String)>> = HashMap::new();
    for w in c.words() { if w["from"] == "business" { continue; }
                if let (Some(x), Some(at), Some(n)) = (w["word"].as_str(), w["about"].as_str(), w["about_name"].as_str()) { let l = words.entry(x.to_lowercase()).or_default(); if !l.iter().any(|y| y.0 == at) { l.push((at.into(), n.into())); } } }
    for (w, l) in words.into_iter().filter(|(_, l)| l.len() > 1) { let mut v = gap("word_twice", &l[0].0, &l[0].1, 22, format!("“{w}” stands for {}", l.iter().map(|x| format!("“{}”", x.1)).collect::<Vec<_>>().join(" and ")), "A question with this word could be answered in two ways".into(), "word"); v["other"] = l[1].0.clone().into(); out.push(v); }
    for n in c.notes.iter().filter(|n| n.unconfirmed()) { let mut v = gap("unconfirmed", &n.about, n.about_name.as_deref().unwrap_or(""), 14, format!("Check “{}”", n.title.clone().unwrap_or_else(|| n.body.chars().take(60).collect())), if n.origin == "import" { format!("It came from {} and nobody here has confirmed it", n.origin_name.as_deref().unwrap_or("an import")) } else { "An agent wrote it and nobody has confirmed it".into() }, "certify"); v["note_id"] = json!(n.id); out.push(v); }
    out.sort_by(|a, b| b["worth"].as_i64().cmp(&a["worth"].as_i64()).then_with(|| a["title"].as_str().cmp(&b["title"].as_str())));
    out
}
fn differs(a: &Field, b: &Field) -> Option<String> {
    if let (Some(x), Some(y)) = (&a.meaning, &b.meaning) { if !x.trim().eq_ignore_ascii_case(y.trim()) { return Some(format!("One is “{x}”, the other “{y}”")); } return None; }
    if a.ty != b.ty { return Some(format!("One is {}, the other {}", a.ty.to_lowercase(), b.ty.to_lowercase())); }
    if a.unit != b.unit { return Some(format!("One is in {}, the other in {}", a.unit.as_deref().unwrap_or("no unit"), b.unit.as_deref().unwrap_or("no unit"))); }
    if a.worked_out != b.worked_out && a.raw == "formula" && a.worked_out.as_ref().map(|s| s.replace(' ', "")) != b.worked_out.as_ref().map(|s| s.replace(' ', "")) { return Some("They are worked out differently".into()); }
    None
}
fn clash(a: &Metric, b: &Metric) -> Option<&'static str> {
    let ask = |m: &Metric| (m.source.clone(), m.measure["agg"].clone(), m.measure["field"].clone(), m.filter.clone()); let named = |m: &Metric| std::iter::once(m.name.to_lowercase()).chain(m.also.iter().map(|s| s.to_lowercase())).collect::<Vec<_>>();
    if ask(a) == ask(b) && a.measure["date_field"] == b.measure["date_field"] { return Some("are the same figure under two names"); }
    let (x, y) = (named(a), named(b)); (x.iter().any(|w| y.contains(w)) && ask(a) != ask(b)).then_some("go by the same name but are worked out differently")
}
/// The gaps with a first draft for those that need words.
pub fn with_drafts(c: &Catalogue, mut l: Vec<Value>, limit: usize) -> Vec<Value> { l.truncate(limit); for g in &mut l { if g["fix"] == "describe" && let Some(at) = g["ref"].as_str() && let Some(d) = notes::suggest(c, at, c.table(at)) { g["draft"] = d["body"].clone(); } } l }
