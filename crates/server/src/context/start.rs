//! A start for a company that has written nothing down yet. A few answers, or a text somebody already has, become a context
//! file like any other: it is shown against what is here, and nothing in it counts as agreed until a person says so.
use super::{catalogue::Catalogue, find::line, outside::{KINDS, key_of, kind_of}};
use crate::{ctx::{App, Ctx}, error::{Error, Result, field}};
use axum::{Json, Router, routing::get};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::LazyLock};

static IDEAS: LazyLock<Value> = LazyLock::new(|| serde_json::from_str(include_str!("start.json")).expect("the ideas we ship are valid JSON"));
pub fn routes() -> Router<App> { Router::new().route("/context/start", get(ideas_h).post(start_h)) }

#[derive(Debug, Clone, Default, Deserialize)] #[serde(default, deny_unknown_fields)]
pub struct Answers {
    /** One of `businesses`. */ pub business: Option<String>, pub does: String, pub serves: String,
    /** What people here call it, by table: `{"companies": "Members"}`. */ pub names: BTreeMap<String, String>,
    pub systems: Vec<System>, /** Keys of `figures`. */ pub figures: Vec<String>, /** Figures we don't know, in their words. */ pub own_figures: Vec<String>, pub words: Vec<Word>, pub rules: Vec<Rule>,
}
#[derive(Debug, Clone, Default, Deserialize)] #[serde(default)] pub struct Word { pub word: String, pub means: String, pub also: Vec<String> }
#[derive(Debug, Clone, Default, Deserialize)] #[serde(default)] pub struct Rule { pub text: String, pub about: Option<String> }
#[derive(Debug, Clone, Default, Deserialize)] #[serde(default)] pub struct System { pub key: Option<String>, pub name: String, pub kind: Option<String>, pub about: String, pub tables: Vec<Outside> }
#[derive(Debug, Clone, Default, Deserialize)] #[serde(default)] pub struct Outside { pub name: String, pub about: String, pub fields: Vec<Part> }
#[derive(Debug, Clone, Default, Deserialize)] #[serde(default)] pub struct Part { pub name: String, pub kind: String, pub about: String }

fn l<'a>(v: &'a Value, k: &str) -> impl Iterator<Item = &'a Value> { v[k].as_array().into_iter().flatten() }
/// One line, no longer than a place for it.
fn short(t: &str, max: usize) -> String { line(&t.replace('\0', "")).trim().chars().take(max).collect::<String>().trim_end().to_string() }
fn list(t: &str) -> Vec<String> { t.split([',', ';', '/']).map(|x| short(x, 80)).filter(|x| !x.is_empty()).take(30).collect() }
pub fn may(c: &Catalogue) -> Result<()> { if c.writes { Ok(()) } else { Err(Error::Forbidden("You need the right to change the data model for this. Ask an administrator".into())) } }

/// What the questions offer, with what is here already.
async fn ideas_h(ctx: Ctx) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let c = Catalogue::load(&mut tx).await?; may(&c)?;
    let names: Vec<Value> = l(&IDEAS, "names").filter_map(|n| { let t = c.table(n["ref"].as_str()?)?; Some(json!({"ref": t.at, "name": t.name, "asks": n["asks"], "ideas": n["ideas"], "also": t.also})) }).collect();
    let systems: Vec<Value> = l(&IDEAS, "systems").map(|s| json!({"key": s["key"], "name": s["name"], "about": s["about"], "tables": l(s, "tables").map(|t| t["name"].clone()).collect::<Vec<_>>(), "here": c.system(&format!("system:{}", s["key"].as_str().unwrap_or_default())).is_some()})).collect();
    let figures: Vec<Value> = l(&IDEAS, "figures").filter_map(|f| { let k = f["key"].as_str()?; if let Some(m) = c.metric(k) { return Some(json!({"key": k, "name": m.name, "about": m.about, "here": true})); }
        let source = f["metric"]["source"].as_str()?; c.table(source)?; Some(json!({"key": k, "name": f["name"], "about": f["about"], "here": false})) }).collect();
    let begun = c.notes.iter().any(|n| n.kind != "description") || !c.systems.is_empty();
    Ok(Json(json!({"begun": begun, "businesses": l(&IDEAS, "businesses").map(|b| json!({"key": b["key"], "name": b["name"], "does": b["does"], "tables": b["tables"]})).collect::<Vec<_>>(), "names": names, "systems": systems, "figures": figures})))
}
async fn start_h(ctx: Ctx, Json(a): Json<Answers>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let c = Catalogue::load(&mut tx).await?; may(&c)?;
    if let Some(b) = &a.business && !l(&IDEAS, "businesses").any(|x| x["key"] == **b) { return field("business", "Choose one of the list"); }
    file(&c, &a, "the guided start").map(Json)
}
/// `{name, content}` as `POST /context/import` takes it.
pub fn file(c: &Catalogue, a: &Answers, name: &str) -> Result<Value> {
    let v = document(c, a); if ["words", "rules", "systems", "tables", "metrics"].iter().all(|k| v[*k].as_array().is_none_or(Vec::is_empty)) { return Err(Error::Bad("There is nothing to write down yet. Answer at least one question.".into())); }
    Ok(json!({"name": name, "format": "json", "content": serde_json::to_string_pretty(&v).unwrap_or_default()}))
}
/// The answers as a context file. What is longer than its place is cut, and there is a limit to everything.
pub fn document(c: &Catalogue, a: &Answers) -> Value {
    let (mut words, mut rules, mut tables, mut systems, mut metrics, mut links): (Vec<Value>, Vec<Value>, Vec<Value>, Vec<Value>, Vec<Value>, Vec<Value>) = Default::default(); let mut seen: Vec<String> = vec![];
    let mut word = |w: &str, means: &str, also: &[String]| { let w = short(w, 200); let means = short(means, 2000); if w.is_empty() || means.is_empty() || words.len() >= 300 || seen.contains(&w.to_lowercase()) { return; } seen.push(w.to_lowercase()); words.push(json!({"word": w, "means": means, "also": also.iter().map(|x| short(x, 80)).filter(|x| !x.is_empty()).take(30).collect::<Vec<_>>(), "about": "org", "note_id": "start"})); };
    let stop = |t: &str| { let t = t.trim(); if t.is_empty() || t.ends_with(['.', '!', '?']) { t.to_string() } else { format!("{t}.") } };
    let kind = a.business.as_deref().and_then(|b| l(&IDEAS, "businesses").find(|x| x["key"] == *b)).cloned().unwrap_or_default();
    let does = if a.does.trim().is_empty() { kind["does"].as_str().unwrap_or_default().to_string() } else { stop(&short(&a.does, 1000)) }; let serves = short(&a.serves, 500);
    if !does.is_empty() || !serves.is_empty() { word(&c.org.name, &format!("{does}{}{}", if does.is_empty() || serves.is_empty() { "" } else { " " }, if serves.is_empty() { String::new() } else { stop(&format!("Works for: {serves}")) }), &[]); }
    for w in l(&kind, "words") { word(w["word"].as_str().unwrap_or_default(), w["means"].as_str().unwrap_or_default(), &l(w, "also").filter_map(|x| x.as_str().map(Into::into)).collect::<Vec<_>>()); }
    for w in &a.words { word(&w.word, &w.means, &w.also); }
    let own: Vec<Rule> = l(&kind, "rules").map(|r| Rule { text: r["text"].as_str().unwrap_or_default().into(), about: r["about"].as_str().map(Into::into) }).chain(a.rules.iter().cloned()).collect();
    for r in own.iter().take(200) { let t = stop(&short(&r.text, 2000)); if !t.is_empty() { rules.push(json!({"kind": "rule", "about": r.about.as_deref().filter(|x| c.name(x).is_some()).unwrap_or("org"), "text": t})); } }
    // Other names of what we have: only what isn't its name or known already.
    for (at, said) in a.names.iter().take(200) { let Some(t) = c.table(at).filter(|t| t.at == *at && t.kind != "outside") else { continue }; let new: Vec<String> = list(said).into_iter().filter(|n| { let n = n.to_lowercase(); n != t.name.to_lowercase() && !t.also.iter().any(|x| x.to_lowercase() == n) }).collect(); if new.is_empty() { continue; }
        tables.push(json!({"ref": t.at, "name": t.name, "kind": t.kind, "also": t.also.iter().map(|x| x.to_string()).chain(new).collect::<Vec<_>>()})); }
    for s in a.systems.iter().take(50) {
        let idea = s.key.as_deref().and_then(|k| l(&IDEAS, "systems").find(|x| x["key"] == *k)).cloned().unwrap_or_default(); let name = short(if s.name.trim().is_empty() { idea["name"].as_str().unwrap_or_default() } else { &s.name }, 120); if name.is_empty() { continue; }
        let key = key_of(&name); if key.is_empty() || systems.iter().any(|x| x["key"] == *key) { continue; }
        let about = if s.about.trim().is_empty() { idea["about"].as_str().unwrap_or_default().to_string() } else { short(&s.about, 1000) }; let sort = s.kind.as_deref().or(idea["kind"].as_str()).filter(|k| KINDS.contains(k)).unwrap_or("other");
        systems.push(json!({"key": key, "name": name, "kind": sort, "about": about, "restricted": idea["restricted"] == true || matches!(sort, "payroll" | "hr")}));
        for t in l(&idea, "tables") { let k = t["key"].as_str().unwrap_or_default(); let at = format!("outside:{key}:{k}"); if let Some(same) = t["same"].as_str().and_then(|x| c.table(x)) { links.push(json!({"id": "start", "from": at, "to": same.at, "name": same.name, "same": true})); }
            tables.push(json!({"kind": "outside", "ref": at, "name": t["name"], "row": t["row"], "about": t["about"], "about_from": "import", "fields": l(t, "fields").map(|f| json!({"key": f["key"], "ref": format!("{at}.{}", f["key"].as_str().unwrap_or_default()), "name": f["name"], "kind": f["type"], "meaning": f["meaning"], "meaning_from": "import", "personal": f["personal"] == true})).collect::<Vec<_>>()})); }
        for t in s.tables.iter().take(40) { let n = short(&t.name, 120); let k = key_of(&n); let at = format!("outside:{key}:{k}"); if k.is_empty() || tables.iter().any(|x| x["ref"] == *at) { continue; } let mut had: Vec<String> = vec![];
            let fields: Vec<Value> = t.fields.iter().take(80).filter_map(|f| { let n = short(&f.name, 120); let k = key_of(&n); if k.is_empty() || had.contains(&k) { return None; } had.push(k.clone()); Some(json!({"key": k, "ref": format!("{at}.{k}"), "name": n, "kind": kind_of(&f.kind), "meaning": short(&f.about, 500), "meaning_from": "import"})) }).collect();
            tables.push(json!({"kind": "outside", "ref": at, "name": n, "about": short(&t.about, 1000), "about_from": "import", "fields": fields})); }
    }
    let mut first: Vec<String> = vec![];
    for k in a.figures.iter().take(50) { if let Some(m) = c.metric(k) { first.push(m.name.clone()); continue; } let Some(f) = l(&IDEAS, "figures").find(|f| f["key"] == **k && f["metric"].is_object()) else { continue }; let m = &f["metric"]; if !m["source"].as_str().is_some_and(|s| c.table(s).is_some()) { continue; }
        first.push(f["name"].as_str().unwrap_or_default().into()); metrics.push(json!({"ref": format!("metric:{k}"), "key": k, "name": f["name"], "about": f["about"], "also": f["also"], "source": m["source"], "measure": m["measure"], "dimensions": m["dimensions"], "filter": m["filter"], "format": m["format"]})); }
    for f in a.own_figures.iter().take(50) { let n = short(f, 120); if n.is_empty() { continue; } first.push(n.clone()); let w = &mut words; if !w.iter().any(|x| x["word"].as_str().is_some_and(|x| x.eq_ignore_ascii_case(&n))) { w.push(json!({"word": n, "means": "A figure we look at. How it is worked out hasn't been written down yet.", "also": [], "about": "org", "note_id": "start"})); } }
    if !first.is_empty() { rules.push(json!({"kind": "rule", "about": "org", "text": format!("The figures we look at first: {}.", first.join(", "))})); }
    json!({"keystead_context": 1, "systems": systems, "tables": tables, "links": links, "metrics": metrics, "words": words, "rules": rules})
}

/// Words and rules of a plain text, read without any help: `Word: what it means`, and sentences that say how something has to be done.
pub fn plain(text: &str) -> (Answers, usize) {
    let mut a = Answers::default(); let mut left = 0;
    for raw in text.lines() {
        let t = raw.trim().trim_start_matches(['#', '*', '-', '•', '>', ' ']).replace("**", ""); let t = t.trim(); if t.is_empty() { continue; } if raw.trim_start().starts_with('#') { continue; }
        let cut = [": ", " = ", " – ", " — ", " - ", " means "].iter().filter_map(|s| t.find(s).map(|i| (i, s.len()))).min();
        if let Some((i, n)) = cut { let (w, m) = (t[..i].trim(), t[i + n..].trim()); let (w, also) = match w.split_once('(') { Some((w, o)) => (w.trim(), list(o.trim_end_matches(')').trim_start_matches("also called ").trim_start_matches("also "))), None => (w, vec![]) };
            if !w.is_empty() && w.chars().count() <= 60 && w.split_whitespace().count() <= 6 && !m.is_empty() && !m.starts_with("//") { a.words.push(Word { word: w.into(), means: m.into(), also }); continue; } }
        let low = format!(" {} ", t.to_lowercase()); let says = [" always ", " never ", " must ", " only ", " don't ", " do not ", " may not ", " counts ", " count ", " has to ", " have to ", " except ", " not billable", " is billed "].iter().any(|w| low.contains(w));
        if says && t.chars().count() <= 600 { a.rules.push(Rule { text: t.into(), about: None }); } else { left += 1; }
    }
    (a, left)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_plain_text_gives_words_and_rules() {
        let (a, left) = plain("# How we talk\n- **Mandate** (also called case, file): Work for one client\nWrite-off = Time we don't invoice\nTravel is never billed.\nWe started in 2009.\nhttps://example.com/a");
        assert_eq!(a.words.iter().map(|w| (w.word.as_str(), w.means.as_str(), w.also.len())).collect::<Vec<_>>(), [("Mandate", "Work for one client", 2), ("Write-off", "Time we don't invoice", 0)]);
        assert_eq!((a.rules.len(), a.rules[0].text.as_str(), left), (1, "Travel is never billed.", 2));
    }
    #[test]
    fn what_we_ship_fits_its_places() {
        for s in l(&IDEAS, "systems") { assert!(KINDS.contains(&s["kind"].as_str().unwrap()), "{s}"); for t in l(s, "tables") { for f in l(t, "fields") { assert_eq!(kind_of(f["type"].as_str().unwrap()), f["type"].as_str().unwrap()); } } }
    }
}
