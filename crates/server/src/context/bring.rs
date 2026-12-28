//! Tables of a file that aren't kept here: taken over as tables of another system, described only. They are made first,
//! inside the preview too, so rules, words and links about them find their place like those about our own tables.
use super::{catalogue::{Catalogue, Pair}, exchange::{Incoming, arr, extension, first, list, matching, s, slug, table_names}, outside::{self, LinkB, SystemB, TableB, key_of, kind_of}};
use crate::{ctx::Tx, error::Result, insight::fields::humanise};
use serde_json::{Value, json};
use std::collections::HashMap;

/// A table as a file has it, whole: also fields nobody explained.
#[derive(Clone, Debug, Default)]
pub struct Raw { pub name: String, at: Option<String>, text: String, row: Option<String>, fields: Vec<Value> }
/// One line of the preview: what, its name, its reference, where, and why.
pub struct Made { pub n: usize, pub what: &'static str, pub name: String, pub at: String, pub then: String, pub why: String }

/// The words we add to a description when it leaves in a format with one text for everything.
pub fn parted(t: &str) -> (String, Option<String>) { match t.split_once("One row is ") { Some((a, b)) => (a.trim().into(), b.split(". ").next().map(|r| r.trim_end_matches('.').to_string()).filter(|r| !r.is_empty())), None => (t.into(), None) } }
fn column(name: &str, key: Option<&str>, ty: &str, text: &str) -> Value { let mut v = json!({"key": key.map(String::from).unwrap_or_else(|| key_of(name)), "name": if name.contains([' ', '-']) || name.chars().any(char::is_uppercase) && !name.contains('_') { name.to_string() } else { humanise(name) }, "type": kind_of(ty)}); if !text.is_empty() { v["meaning"] = text.into(); } v }

pub fn read(v: &Value, found: &[Incoming]) -> Vec<Raw> {
    let v = if v["data"].is_array() { &v["data"] } else { v }; let mut out: Vec<Raw> = vec![]; let own = |t: &Value| t["ref"].as_str().map(String::from);
    if v["keystead_context"].is_number() {
        for t in arr(v, "tables").filter(|t| t["kind"] == "outside") { out.push(Raw { name: s(&t["name"]), at: own(t), text: s(&t["about"]), row: t["row"].as_str().map(Into::into), fields: arr(t, "fields").map(|f| { let mut o = json!({"key": f["key"], "name": f["name"], "type": f["kind"], "meaning": f["meaning"], "unit": f["unit"], "definition": f["worked_out"], "required": f["required"], "unique": f["unique"], "personal": f["personal"].as_bool().unwrap_or(false), "choices": f["choices"].as_array().map(|l| l.iter().map(|c| json!({"value": c["value"], "label": c["label"]})).collect::<Vec<_>>())}); if let Some(m) = o.as_object_mut() { m.retain(|_, x| !x.is_null()); } o }).collect() }); }
        return out;
    }
    let mut sets: Vec<&Value> = arr(v, "datasets").collect(); for m in arr(v, "semantic_model") { sets.extend(arr(m, "datasets")); }
    for d in sets { let (text, row) = parted(&s(&d["description"])); out.push(Raw { name: first(d, &["name"]), at: own(&extension(d)), text, row, fields: arr(d, "fields").map(|f| { let e = extension(f); column(&first(f, &["label", "name"]), Some(&key_of(&first(f, &["name", "label"]))), e["kind"].as_str().unwrap_or(if f["dimension"]["is_time"] == true { "date" } else if f["dimension"].is_null() && f["expression"].is_object() { "number" } else { "text" }), &s(&f["description"])) }).collect() }); }
    for t in arr(v, "models") { let (text, row) = parted(&s(&t["description"])); out.push(Raw { name: first(t, &["name"]), at: t["config"]["meta"]["keystead_ref"].as_str().map(Into::into), text, row, fields: arr(t, "columns").map(|c| column(&first(c, &["name"]), None, first(c, &["data_type"]).as_str().pipe(|x| if x.is_empty() { c["config"]["meta"]["keystead_kind"].as_str().unwrap_or("text") } else { x }), &s(&c["description"]))).collect() }); }
    let one = [v.clone()]; let tables: Vec<&Value> = match v.as_array() { Some(l) => l.iter().collect(), None if v["tables"].is_array() => arr(v, "tables").collect(), None if v["columns"].is_array() => one.iter().collect(), None => vec![] };
    for t in tables.into_iter().filter(|t| t["columns"].is_array()) { let (text, row) = parted(&first(t, &["comment", "description"])); out.push(Raw { name: first(t, &["name", "displayName"]), at: t["properties"]["keystead_ref"].as_str().map(Into::into), text, row, fields: arr(t, "columns").map(|c| column(&first(c, &["displayName", "name"]), Some(&key_of(&first(c, &["name"]))), &first(c, &["type_name", "type_text", "dataType", "dataTypeDisplay"]), &first(c, &["comment", "description"]))).collect() }); }
    // Lists of tables and fields, and formats that say less.
    for i in found { match i.kind { "table" => if !out.iter().any(|r| r.name == i.name) { let (text, row) = parted(&i.text); out.push(Raw { name: i.name.clone(), at: i.at.clone(), text, row, fields: vec![] }); },
        "field" if i.kept.is_none() => { let Some(t) = i.table.clone().filter(|t| !t.is_empty()) else { continue }; let p = match out.iter().position(|r| r.name == t) { Some(p) => p, None => { out.push(Raw { name: t, ..Default::default() }); out.len() - 1 } }; let k = key_of(&i.name); if !out[p].fields.iter().any(|f| f["key"] == *k || f["name"] == *i.name) { out[p].fields.push(column(&i.name, None, "text", &i.text)); } }, _ => {} } }
    out.retain(|r| !r.name.is_empty()); for r in &mut out { let mut seen: Vec<String> = vec![]; r.fields.retain(|f| { let k = f["key"].as_str().unwrap_or_default().to_string(); let new = !seen.contains(&k); seen.push(k); new }); r.fields.truncate(500); } out
}
trait Pipe: Sized { fn pipe<T>(self, f: impl FnOnce(Self) -> T) -> T { f(self) } } impl Pipe for &str {}

/// What a column holds, going by the first rows. Nothing of them is kept.
fn kind_in(c: &crate::migrate::Col, rows: &[crate::migrate::Row]) -> String {
    if !c.ty.is_empty() { return c.ty.clone(); }
    let v: Vec<String> = rows.iter().take(200).filter_map(|r| r.cells.get(&c.key)).map(crate::migrate::values::text).collect(); let v: Vec<&str> = v.iter().map(String::as_str).collect();
    [false, true].iter().map(|m| keystead_core::infer::infer(&c.name, &v, *m, &|_| false).ty).find(|t| *t != "text").unwrap_or("text").into()
}
/// The first line of a list, with the kind of value under each heading. The values themselves are only looked at.
pub fn header(name: &str, b: &[u8]) -> Result<Vec<Raw>> {
    let source = crate::migrate::files::detect(name, b, None); let (_, l) = crate::migrate::files::parse(&source, name, b)?;
    Ok(l.into_iter().filter(|t| !t.0.cols.is_empty()).map(|(t, rows)| Raw { name: t.name.clone(), fields: t.cols.iter().filter(|c| !c.name.trim().is_empty()).map(|c| { let mut v = column(&c.name, None, match kind_in(c, &rows).as_str() { "status" | "dropdown" => "choice", "checkbox" => "yes_no", "long_text" => "long", "people" => "text", "currency" | "money" => "money", "number" | "progress" => "number", "timeline" => "date", o => o }, ""); v["name"] = super::find::line(&c.name).chars().take(120).collect::<String>().into(); v }).collect(), ..Default::default() }).collect())
}

/// A table that says which system it is in isn't one of ours, even when ours goes by that name.
fn theirs(r: &Raw) -> bool { r.at.as_deref().is_some_and(|a| a.starts_with("outside:")) }
fn is_ours(c: &Catalogue, r: &Raw) -> bool { r.at.as_deref().is_some_and(|a| c.table(a).is_some()) || !theirs(r) && (c.table(&r.name).is_some() || { let (l, how) = matching(c.tables.iter(), &r.name, table_names); l.iter().any(|t| how == "same name" || r.fields.is_empty() || alike(t, r)) }) }
/// "Orders" of a shop aren't our orders because one of our tables goes by that word: half of its fields have to be there too.
fn alike(t: &super::catalogue::Table, r: &Raw) -> bool { r.fields.iter().filter(|f| t.fields.iter().any(|x| f["key"] == *x.key || f["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(&x.name)))).count() * 2 >= r.fields.len() }
/// Tables of the file that have no place here yet.
pub fn unknown(c: &Catalogue, l: &[Raw]) -> Vec<Value> { l.iter().filter(|r| !is_ours(c, r) && !r.at.as_deref().is_some_and(|a| a.starts_with("outside:"))).map(|r| json!({"name": r.name, "fields": r.fields.len()})).collect() }

/// Makes them, and says what was made. `skip` are the numbers somebody left out.
#[allow(clippy::too_many_arguments)]
pub async fn take(tx: &mut Tx, c: &Catalogue, v: &Value, l: &[Raw], found: &mut Vec<Incoming>, system: Option<&str>, from: &str, skip: &[usize]) -> Result<(Vec<Made>, HashMap<String, String>)> {
    let mut out: Vec<Made> = vec![]; let mut places: HashMap<String, String> = HashMap::new(); let mut systems: HashMap<String, Option<String>> = HashMap::new(); let mut n = 0; let known: Vec<&Value> = arr(v, "systems").collect();
    for r in l {
        let away = theirs(r); let theirs = r.at.as_deref().filter(|a| a.starts_with("outside:"));
        if is_ours(c, r) {
            // Fields that are new to a table outside are added to it. Ours only change in their own place.
            let t = r.at.as_deref().and_then(|a| c.table(a)).or_else(|| c.table(&r.name).filter(|_| !away)).or_else(|| { if away { return None; } let m = matching(c.tables.iter(), &r.name, table_names).0; (m.len() == 1).then(|| m[0]) }); let Some(t) = t.filter(|t| t.kind == "outside") else { continue };
            let new: Vec<Value> = r.fields.iter().filter(|f| !t.fields.iter().any(|x| f["key"] == *x.key || f["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(&x.name)))).cloned().collect(); if new.is_empty() || !c.writes { continue; } n += 1; let names = names(&new); if !skip.contains(&n) && let Some(id) = t.id { outside::change_table(tx, id, &t.at, &TableB { fields: new.clone(), ..Default::default() }, Some(from)).await?; }
            found.retain(|i| !(i.kind == "field" && i.table.as_deref() == Some(&r.name) && i.also.is_empty() && new.iter().any(|f| f["key"] == key_of(&i.name)))); out.push(Made { n, what: "fields", name: t.name.clone(), at: t.at.clone(), then: names, why: if new.len() == 1 { "A new field".into() } else { format!("{} new fields", new.len()) } }); continue;
        }
        let Some(want) = theirs.and_then(|a| a.split(':').nth(1)).map(String::from).or_else(|| system.map(String::from)) else { continue }; if !c.writes { continue; }
        // The system first: one we have, by key or name, or a new one with what the file says about it.
        if !systems.contains_key(&want) {
            let k = want.strip_prefix("system:").unwrap_or(&want).trim(); let said = known.iter().find(|x| x["key"] == k); let here = c.systems.iter().find(|x| x.key == k || x.name.eq_ignore_ascii_case(k)).map(|x| x.key.clone());
            let key = match here { Some(k) => Some(k), None => { n += 1; let name = said.map(|x| s(&x["name"])).unwrap_or_else(|| if theirs.is_some() { humanise(k) } else { k.to_string() }); let about = said.map(|x| s(&x["about"])).unwrap_or_default(); let key = if theirs.is_some() || said.is_some() { k.to_string() } else { key_of(&name) };
                let ok = !skip.contains(&n); if ok { outside::add_system(tx, &SystemB { key: Some(key.clone()), name: Some(name.clone()), kind: said.and_then(|x| x["kind"].as_str()).filter(|k| outside::KINDS.contains(k)).map(Into::into), link: said.and_then(|x| x["link"].as_str()).map(Into::into), about: Some(about.clone()), restricted: said.map(|x| x["restricted"] == true), owner_id: None }, Some(from)).await?; }
                out.push(Made { n, what: "system", name, at: format!("system:{key}"), then: about, why: "New, described only".into() }); ok.then_some(key) } }; systems.insert(want.clone(), key);
        }
        n += 1; let key = theirs.and_then(|a| a.splitn(3, ':').nth(2)).map(String::from).unwrap_or_else(|| key_of(&slug(&r.name))); let sys = systems[&want].clone(); let mut fields = r.fields.clone();
        // A figure of a table outside can't be worked out here, but how it is defined is worth knowing.
        for i in found.iter().filter(|i| i.kind == "metric" && i.metric.is_none() && i.table.as_deref() == Some(&r.name)) { if fields.len() < 500 && !fields.iter().any(|f| f["key"] == key_of(&i.name)) { fields.push(json!({"key": key_of(&i.name), "name": i.name, "type": "figure", "meaning": i.text, "definition": i.formula})); } }
        let name = if r.name.contains(' ') || r.at.is_some() && !r.name.contains('_') { r.name.clone() } else { humanise(r.name.rsplit('.').next().unwrap_or(&r.name)) }; let mut at = format!("outside:{}:{key}", sys.as_deref().unwrap_or("none"));
        if let Some(sys) = sys.filter(|_| !skip.contains(&n)) { at = outside::add_table(tx, &sys, &TableB { key: Some(key), name: Some(name.clone()), row: r.row.clone(), about: Some(r.text.clone()), fields: fields.clone(), ..Default::default() }, Some(from)).await?; }
        out.push(Made { n, what: "table", name, at: at.clone(), then: names(&fields), why: format!("Described only, with {} {}", fields.len(), if fields.len() == 1 { "field" } else { "fields" }) }); places.insert(r.name.clone(), at.clone());
        found.retain_mut(|i| { let mine = i.table.as_deref() == Some(&r.name); if i.kind == "table" && i.name == r.name { i.at = Some(at.clone()); i.text = String::new(); return !i.also.is_empty(); }
        if i.kind == "field" && mine { i.at = Some(format!("{at}.{}", key_of(&i.name))); i.text = String::new(); return !i.also.is_empty(); } !(i.kind == "metric" && mine && i.metric.is_none()) });
    }
    // Systems nobody has described a table of yet.
    for x in known { let (k, name) = (s(&x["key"]), s(&x["name"])); if !c.writes || k.is_empty() || name.is_empty() || systems.contains_key(&k) || c.systems.iter().any(|y| y.key == k || y.name.eq_ignore_ascii_case(&name)) { continue; } n += 1; systems.insert(k.clone(), None);
        if !skip.contains(&n) { outside::add_system(tx, &SystemB { key: Some(k.clone()), name: Some(name.clone()), kind: x["kind"].as_str().filter(|k| outside::KINDS.contains(k)).map(Into::into), link: x["link"].as_str().map(Into::into), about: Some(s(&x["about"])), restricted: Some(x["restricted"] == true), owner_id: None }, Some(from)).await?; } out.push(Made { n, what: "system", name, at: format!("system:{k}"), then: s(&x["about"]), why: "New, described only".into() }); }
    Ok((out, places))
}
/// What tells one link of a file from another, whatever else is left out.
pub fn mark(name: &str, at: &str, then: &str) -> String { format!("{name}|{at}|{then}") }
fn names(l: &[Value]) -> String { let mut s = l.iter().take(12).filter_map(|f| f["name"].as_str()).collect::<Vec<_>>().join(", "); if l.len() > 12 { s.push_str(&format!(" and {} more", l.len() - 12)); } s }

/// Links of the file with a table outside at one end.
pub async fn links(tx: &mut Tx, c: &Catalogue, v: &Value, places: &HashMap<String, String>, from: &str, skip: &[String], out: &mut Vec<Made>) -> Result<()> {
    let mut l: Vec<LinkB> = vec![]; let place = |n: &str| places.get(n).cloned().or_else(|| c.table(n).map(|t| t.at.clone())).or_else(|| { let m = matching(c.tables.iter(), n, table_names).0; (m.len() == 1).then(|| m[0].at.clone()) });
    if v["keystead_context"].is_number() { for x in arr(v, "links").filter(|x| x["id"].is_string()) { l.push(LinkB { from: s(&x["from"]), to: s(&x["to"]), name: x["name"].as_str().map(Into::into), same: x["same"].as_bool(), cardinality: x["cardinality"].as_str().map(Into::into), on: serde_json::from_value(x["on"].clone()).ok(), about: x["about"].as_str().map(Into::into) }); } }
    for m in arr(v, "semantic_model").chain(v["relationships"].is_array().then_some(v)) { for x in arr(m, "relationships") { let (Some(a), Some(z)) = (place(&s(&x["from"])), place(&s(&x["to"]))) else { continue }; let field = |at: &str, k: &str| c.table(at).and_then(|t| t.fields.iter().find(|f| f.key == k || f.key == key_of(k) || slug(&f.key) == k).map(|f| f.key.clone())); let on: Vec<Pair> = list(&x["from_columns"]).iter().zip(list(&x["to_columns"])).filter_map(|(f, t)| Some(Pair { from: field(&a, f)?, to: field(&z, &t)? })).collect(); let e = extension(x); l.push(LinkB { from: a, to: z, name: e["name"].as_str().or(x["name"].as_str()).map(|n| if e["name"].is_string() { n.into() } else { humanise(n) }), same: e["same"].as_bool(), cardinality: e["cardinality"].as_str().map(Into::into), on: Some(on), about: e["about"].as_str().map(Into::into) }); } }
    for mut b in l {
        let (Some(a), Some(z)) = (c.table(&b.from), c.table(&b.to)) else { continue }; if a.kind != "outside" && z.kind != "outside" || !c.writes || c.links.iter().any(|x| x.id.is_some() && x.from == b.from && x.to == b.to && b.name.as_ref().is_none_or(|n| n.eq_ignore_ascii_case(&x.name))) { continue; }
        if let Some(on) = &mut b.on { on.retain(|p| c.field(&format!("{}.{}", b.from, p.from)).is_some() && c.field(&format!("{}.{}", b.to, p.to)).is_some()); } let n = out.iter().map(|m| m.n).max().unwrap_or(0) + 1; let name = format!("{} → {}", a.name, z.name); let at = b.from.clone();
        let then = b.name.clone().unwrap_or_default(); if !skip.contains(&mark(&name, &at, &then)) { match outside::add_link(tx, c, &b, Some(from)).await { Ok(_) => {} Err(e) if e.parts().0 == axum::http::StatusCode::CONFLICT => continue, Err(e) => return Err(e) } } out.push(Made { n, what: "link", name, at, then, why: if b.same == Some(true) { "The same things".into() } else { "How they belong together".into() } });
    }
    Ok(())
}
