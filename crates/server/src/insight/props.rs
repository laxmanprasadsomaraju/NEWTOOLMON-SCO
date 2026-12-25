//! A property of an object type and the board column that holds it: two spellings of one field.
#![allow(clippy::possible_missing_else)] // guards read best one per phrase, on one line
use crate::{boards::{column::RESERVED, lookup, model::{Column, ids}}, ctx::Tx, error::Result};
use keystead_core::{columns::{self, ColumnType as T}, formula::Formula, registry};
use serde_json::{Map, Value, json};
use uuid::Uuid;

const HUES: &[&str] = &["#0091ff", "#30a46c", "#f5a524", "#8e4ec6", "#e5484d", "#12a594", "#e93d82", "#8b8d98"];
type R<X> = std::result::Result<X, String>;
pub fn s<'a>(v: &'a Value, k: &str) -> &'a str { v[k].as_str().unwrap_or("") }

/// Key of the column that holds a property. `None` for the name, which every item has.
pub fn column_key(p: &Value) -> Option<String> { let k = s(p, "key"); if k == "name" { return None; } let k = if RESERVED.contains(&k) { format!("{k}_value") } else { k.to_string() }; columns::valid_key(&k).then_some(k) }
pub fn column_name(p: &Value) -> String { s(p, "name").replace(['{', '}', '#'], "").trim().to_string() }
/// Worked out from other fields, so placed after them.
pub fn computed(p: &Value) -> bool { matches!(s(p, "type"), "lookup" | "formula" | "rollup") }

/// Brings a property into its one stored form and refuses what no column could hold. `old` is how it was, so renamed choices keep their ids.
pub fn normalize(p: &Value, old: Option<&Value>) -> R<Value> {
    let Some(m) = p.as_object() else { return Err("Each property needs key, name and type".into()) };
    if s(p, "key").is_empty() || s(p, "name").trim().is_empty() || s(p, "type").is_empty() { return Err("Each property needs key, name and type".into()); }
    if s(p, "name").chars().count() > 200 { return Err("Names can have at most 200 characters".into()); }
    let mut p = Value::Object(m.iter().filter(|(_, v)| !v.is_null()).map(|(k, v)| (k.clone(), v.clone())).collect()); let name = s(&p, "name").trim().to_string(); p["name"] = name.clone().into();
    // Column types have plain names here; what a column keeps in its settings sits on the property itself.
    if let Some((ty, extra)) = match s(&p, "type") { "long_text" => Some(("long", json!({}))), "number" => Some(("num", json!({}))), "checkbox" => Some(("bool", json!({}))), "status" => Some(("enum", json!({}))), "dropdown" => Some(("enum", if p["settings"]["multiple"] == true || p["multiple"] == true { json!({"multiple": true}) } else { json!({"column": "dropdown"}) })), "mirror" => Some(("lookup", json!({}))), _ => None } {
        let set = p["settings"].as_object().cloned().unwrap_or_default(); for (k, v) in set { let k = match k.as_str() { "relation_column" => "through", "source_column" => "field", k => k }.to_string(); if p[&k].is_null() { p[&k] = v; } }
        for (k, v) in extra.as_object().into_iter().flatten() { p[k] = v.clone(); } p["type"] = ty.into(); if let Some(m) = p.as_object_mut() { m.shift_remove("settings"); }
    }
    let at = |e: String| format!("{name}: {e}");
    match s(&p, "type").to_string().as_str() {
        "enum" => {
            let listed = |v: &Value| v["options"].as_array().filter(|o| !o.is_empty()).cloned();
            let labels = |o: &[Value]| o.iter().map(|x| x["label"].as_str().unwrap_or(s(x, "id")).to_string()).collect::<Vec<_>>();
            let want: Vec<String> = p["of"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
            let was = old.and_then(listed); let given = listed(&p);
            let picked = match given { Some(o) if was.as_ref() != Some(&o) || want.is_empty() || want == labels(&o) => o, o => reconcile(&want, &was.or(o).unwrap_or_default()) };
            let set = columns::normalize_settings(T::Dropdown, &json!({"options": picked})).map_err(at)?;
            p["of"] = json!(labels(columns::options(&set))); p["options"] = set["options"].clone();
        }
        "record" => { if s(&p, "of").is_empty() { p["of"] = "companies".into(); } let r = s(&p, "of"); if registry::title_of(r).is_none() || r == "items" { return Err(at(format!("there are no records called `{r}`"))); } }
        "object" => if s(&p, "of").is_empty() { return Err(at("say which type it links to in `of`".into())); },
        "formula" => { let e = s(&p, "expression"); if !e.trim().is_empty() { Formula::parse(e).map_err(at)?; } }
        t if SEMANTIC.contains(&t) => {}
        t => if T::parse(t).is_none() { return Err(at(format!("there is no field type `{t}`"))); },
    }
    if let Some((ty, set)) = shape(&p) {
        let set = columns::normalize_settings(ty, &set).map_err(at)?;
        if !p["default"].is_null() { p["default"] = set["default"].clone(); }
        if matches!(ty, T::Relation | T::Record) && p["required"] == true && set["on_delete"] == "clear" { return Err(at("a required link can't be cleared when its record is deleted".into())); }
    }
    Ok(p)
}
const SEMANTIC: &[&str] = &["text", "long", "num", "pct", "money", "date", "datetime", "bool", "tags", "enum", "people", "file", "link", "email", "phone", "location", "rating", "record", "object", "lookup", "formula"];
/// A new list of labels against the choices that were there: same words keep their id, and a word changed in its place renames.
fn reconcile(want: &[String], was: &[Value]) -> Vec<Value> {
    let same = |o: &Value, l: &str| s(o, "label").trim().to_lowercase() == l.to_lowercase(); let mut out: Vec<Value> = vec![];
    for (i, l) in want.iter().enumerate() {
        if out.iter().any(|o| same(o, l)) { continue; }
        let mut o = match was.iter().find(|o| same(o, l)) { Some(o) => o.clone(), None => match was.get(i).filter(|o| was.len() == want.len() && !want.iter().any(|w| same(o, w))) { Some(o) => o.clone(), None => { let mut o = json!({"color": HUES[out.len() % HUES.len()]}); let id = columns::slug(l); if !id.is_empty() && !was.iter().chain(&out).any(|x| s(x, "id") == id) { o["id"] = id.into(); } o } } };
        o["label"] = l.clone().into(); o["position"] = out.len().into(); out.push(o);
    }
    out
}

/// Column type and the settings the property decides. Everything else about a column is the board's own.
/// Boards of a linked type are filled in by [`settings`].
fn shape(p: &Value) -> Option<(T, Value)> {
    let mut o = Map::new(); let mut take = |keys: &[(&str, &str)]| for (from, to) in keys { if !p[*from].is_null() { o.insert((*to).into(), p[*from].clone()); } };
    let range: &[(&str, &str)] = &[("min", "min"), ("max", "max"), ("unit", "unit"), ("decimals", "decimals")]; let rule: &[(&str, &str)] = &[("pattern", "pattern"), ("hint", "pattern_hint")]; take(&[("default", "default")]);
    let ty = match s(p, "type") {
        "text" => { take(rule); T::Text } "long" => { take(rule); T::LongText } "link" => { take(rule); T::Link } "email" => { take(rule); T::Email } "phone" => { take(rule); T::Phone }
        "num" | "money" => { take(range); T::Number } "pct" => { take(range); o.insert("unit".into(), "%".into()); T::Number }
        t @ ("date" | "datetime") => { take(&range[..2]); o.insert("with_time".into(), (t == "datetime").into()); T::Date }
        "bool" => T::Checkbox, "tags" => T::Tags, "location" => T::Location, "file" => T::File, "rating" => { take(&[("max", "max")]); T::Rating }
        "people" => { o.insert("multiple".into(), (p["multiple"] == true).into()); T::People }
        "enum" => { take(&[("options", "options")]); if p["multiple"] == true { o.insert("multiple".into(), true.into()); T::Dropdown } else if p["column"] == "dropdown" { T::Dropdown } else { T::Status } }
        "record" => { take(&[("of", "resource"), ("on_delete", "on_delete")]); o.insert("multiple".into(), (p["multiple"] == true).into()); T::Record }
        "object" => { take(&[("on_delete", "on_delete")]); o.insert("multiple".into(), (p["multiple"] == true).into()); T::Relation }
        "lookup" => { take(&[("through", "relation_column"), ("field", "source_column"), ("agg", "agg"), ("filter", "filter")]); if let Some(k) = o.get("relation_column").and_then(Value::as_str).filter(|k| RESERVED.contains(k)).map(|k| format!("{k}_value")) { o.insert("relation_column".into(), k.into()); } T::Mirror }
        "formula" => { take(&[("expression", "expression"), ("format", "format")]); T::Formula }
        t => { let ty = T::parse(t)?; for (k, v) in p["settings"].as_object().into_iter().flatten() { o.insert(k.clone(), v.clone()); } ty }
    };
    Some((ty, Value::Object(o)))
}
/// [`shape`] with what only the organisation knows. `None` while the type it links to has no board yet: the column joins later.
pub async fn settings(tx: &mut Tx, p: &Value) -> Result<Option<(T, Value)>> {
    let Some((ty, mut set)) = shape(p) else { return Ok(None) };
    if s(p, "type") == "money" && s(p, "unit").is_empty() { set["unit"] = currency(tx).await?.into(); }
    if s(p, "type") == "object" { let b = lookup::boards_of(tx, s(p, "of")).await?; if b.is_empty() { return Ok(None); } set["board_ids"] = json!(b); }
    Ok(Some((ty, set)))
}
/// The column that holds a property, as it is first made.
pub async fn as_column(tx: &mut Tx, p: &Value) -> Result<Option<Value>> {
    let (Some(key), name) = (column_key(p), column_name(p)) else { return Ok(None) }; if name.is_empty() { return Ok(None); }
    let Some((ty, mut set)) = settings(tx, p).await? else { return Ok(None) };
    if ty == T::Number { set["footer"] = if s(p, "type") == "pct" { "avg" } else { "sum" }.into(); set["unit_position"] = if s(p, "type") == "money" { "left" } else { "right" }.into(); }
    let fixed = ty.readonly();
    Ok(Some(json!({"key": key, "name": name, "type": ty.key(), "settings": set, "required": p["required"] == true && !fixed, "uniq": p["unique"] == true && !fixed, "description": p["description"]})))
}
async fn currency(tx: &mut Tx) -> Result<String> { Ok(sqlx::query_scalar("select base_currency from orgs where id = cur_org()").fetch_one(&mut *tx.c).await?) }

/// What a column says about the property it holds, without the key.
pub async fn from_column(tx: &mut Tx, c: &Column) -> Result<Value> {
    let set = &c.settings; let mut p = json!({"name": c.name});
    fn copy(set: &Value, p: &mut Value, keys: &[(&str, &str)]) { for (from, to) in keys { let v = &set[*from]; if !v.is_null() && *v != "" && *v != false { p[*to] = v.clone(); } } }
    macro_rules! take { ($k:expr) => { copy(set, &mut p, $k) } }
    let rule: &[(&str, &str)] = &[("pattern", "pattern"), ("pattern_hint", "hint")]; take!(&[("default", "default")]);
    let ty = match c.ty {
        T::Text => { take!(rule); "text" } T::LongText => { take!(rule); "long" } T::Link => { take!(rule); "link" } T::Email => { take!(rule); "email" } T::Phone => { take!(rule); "phone" }
        T::Number => {
            take!(&[("min", "min"), ("max", "max"), ("decimals", "decimals")]); let u = s(set, "unit");
            if u == "%" { "pct" } else if u.len() == 3 && u.bytes().all(|b| b.is_ascii_uppercase()) { if u != currency(tx).await? { take!(&[("unit", "unit")]); } "money" } else { take!(&[("unit", "unit")]); "num" }
        }
        T::Date => { take!(&[("min", "min"), ("max", "max")]); if set["with_time"] == true { "datetime" } else { "date" } }
        T::Checkbox => "bool", T::Tags => "tags", T::Location => "location", T::File => "file", T::Rating => { if set["max"] != 5 { take!(&[("max", "max")]); } "rating" } T::People => { if set["multiple"] != false { p["multiple"] = true.into(); } "people" }
        T::Status | T::Dropdown => { take!(&[("options", "options"), ("multiple", "multiple")]); if c.ty == T::Dropdown && set["multiple"] != true { p["column"] = "dropdown".into(); } p["of"] = columns::options(set).iter().map(|o| o["label"].clone()).collect(); "enum" }
        T::Record => { take!(&[("resource", "of"), ("on_delete", "on_delete")]); if set["multiple"] != false { p["multiple"] = true.into(); } "record" }
        T::Relation => match home_type(tx, &ids(&set["board_ids"])).await? {
            Some(k) => { take!(&[("on_delete", "on_delete")]); if set["multiple"] != false { p["multiple"] = true.into(); } p["of"] = k.into(); "object" }
            None => { p["settings"] = json!({"board_ids": set["board_ids"], "multiple": set["multiple"], "on_delete": set["on_delete"]}); "relation" }
        },
        T::Mirror => { take!(&[("relation_column", "through"), ("source_column", "field"), ("filter", "filter")]); p["agg"] = if s(set, "agg").is_empty() { json!("list") } else { set["agg"].clone() }; "lookup" }
        T::Formula => { p["expression"] = set["expression"].clone(); if set["format"] != "auto" { take!(&[("format", "format")]); } "formula" }
        t => { let mut x = set.clone(); if let Some(m) = x.as_object_mut() { m.shift_remove("default"); m.shift_remove("footer"); } if x.as_object().is_some_and(|m| !m.is_empty()) { p["settings"] = x; } t.key() }
    };
    p["type"] = ty.into(); if c.required { p["required"] = true.into(); } if c.uniq { p["unique"] = true.into(); } if let Some(d) = c.description.as_deref().filter(|d| !d.is_empty()) { p["description"] = d.into(); }
    Ok(p)
}
/// The one type whose records these boards hold, or the broadest when they hold kinds of it.
async fn home_type(tx: &mut Tx, boards: &[Uuid]) -> Result<Option<String>> {
    if boards.is_empty() { return Ok(None); }
    let l: Vec<Option<String>> = sqlx::query_scalar("select o.key from unnest($1::uuid[]) x(id) left join boards b on b.id = x.id left join object_types o on o.id = b.object_type_id and o.deleted_at is null").bind(boards).fetch_all(&mut *tx.c).await?;
    let Some(l) = l.into_iter().collect::<Option<std::collections::BTreeSet<String>>>() else { return Ok(None) };
    for k in &l { let mut all = true; for o in &l { all = all && super::links::ancestry(tx, o).await?.contains(k); } if all { return Ok(Some(k.clone())); } }
    Ok(None)
}

/// Every top-level key that differs between two properties; a key that went away is null.
pub fn difference(a: &Value, b: &Value) -> Map<String, Value> {
    let (x, y) = (a.as_object().cloned().unwrap_or_default(), b.as_object().cloned().unwrap_or_default());
    let mut out: Map<String, Value> = y.iter().filter(|(k, v)| x.get(*k) != Some(v)).map(|(k, v)| (k.clone(), v.clone())).collect();
    for k in x.keys().filter(|k| !y.contains_key(*k)) { out.insert(k.clone(), Value::Null); } out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn choices_keep_their_ids() {
        let n = |of: Value, old: Option<&Value>| { let mut p = old.cloned().unwrap_or(json!({"key": "s", "name": "S", "type": "enum"})); p["of"] = of; normalize(&p, old).unwrap() };
        let id = |p: &Value| p["options"].as_array().unwrap().iter().map(|o| s(o, "id").to_string()).collect::<Vec<_>>();
        let a = n(json!(["In use", "Sold", "in use", " "]), None); assert_eq!((id(&a), &a["of"]), (vec!["in_use".to_string(), "sold".into()], &json!(["In use", "Sold"])));
        let b = n(json!(["In use", "Scrapped"]), Some(&a)); assert_eq!(id(&b), ["in_use", "sold"], "renamed in its place"); assert_eq!(b["options"][1]["label"], "Scrapped");
        let c = n(json!(["New", "In use", "Scrapped"]), Some(&b)); assert_eq!(id(&c), ["new", "in_use", "sold"]); assert_eq!(id(&n(json!(["日本"]), None)), ["option"]);
    }
    #[test]
    fn columns_and_unknown_types() {
        let p = normalize(&json!({"key": "x", "name": "X", "type": "mirror", "settings": {"relation_column": "car", "source_column": "price", "agg": "sum"}}), None).unwrap(); assert_eq!((s(&p, "type"), s(&p, "through"), s(&p, "field")), ("lookup", "car", "price"));
        for bad in [json!({"key": "x", "name": "X", "type": "blob"}), json!({"key": "x", "name": " ", "type": "text"}), json!({"key": "x", "name": "X", "type": "num", "min": 5, "max": 1}), json!({"key": "x", "name": "X", "type": "record", "of": "pg_user"}), json!({"key": "x", "name": "X", "type": "record", "required": true, "on_delete": "clear"}), json!({"key": "x", "name": "X", "type": "formula", "expression": "1+"})] { assert!(normalize(&bad, None).is_err(), "{bad}"); }
        assert_eq!(difference(&json!({"a": 1, "b": 2}), &json!({"a": 1, "c": 3})), json!({"c": 3, "b": null}).as_object().unwrap().clone());
    }
}
