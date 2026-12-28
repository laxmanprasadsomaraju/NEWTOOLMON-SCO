//! How a chart or table is drawn: one description, checked here and the same for the page, the API, MCP and the CLI.
//! What changes the figures themselves (order, the largest ones, the names of columns) is done here too, so a chart, its table, a mail and an agent all see the same.
use super::{drill::both, query::{self, Query}, saved};
use crate::{business::reports, ctx::Tx, error::{Error, Result}};
use chrono::NaiveDate;
use serde_json::{Map, Value, json};

/// What a setting takes.
#[derive(Clone, Copy)] pub enum Takes { Text(usize), Yes, Number, Whole(i64, i64), One(&'static [&'static str]), Color, Colors(usize), ColorOf, Rules, Columns, List, Palette, View }
use Takes::*;
type Row = (&'static str, Takes, &'static str);
pub const PALETTES: &[(&str, &str, &str)] = &[("standard", "Standard", "Six colours, the ones charts have always had"), ("vivid", "Vivid", "Eight clear colours"), ("calm", "Calm", "Eight muted colours"), ("earth", "Earth", "Eight warm, natural colours"), ("strong", "Strong", "Eight colours far apart, for screens at a distance"), ("one", "One colour", "Shades of one colour, for steps that have an order"), ("own", "Your own", "The colours in `own`")];
const PALETTE_KEYS: &[&str] = &["standard", "vivid", "calm", "earth", "strong", "one", "own"];
/// Every setting of a look: where it is, what it takes, what it does.
pub const LOOK: &[Row] = &[
    ("title", Text(200), "Title above the chart, instead of the widget's own"), ("subtitle", Text(300), "A line under the title"), ("note", Text(600), "A note under the chart"), ("align", One(&["left", "center", "right"]), "Where title, subtitle and note stand"),
    ("palette", Palette, "The set of colours to take from, or `brand:<key>` for one your organisation has defined"), ("own", Colors(12), "Your own colours, as #rrggbb, for the palette `own`"), ("color", Color, "One colour for a chart with one series"),
    ("color_by", One(&["auto", "one", "group", "status", "rules"]), "auto: colours only where they tell something; one: a single colour; group: one per bar; status: the colours of the status itself; rules: from `rules`"),
    ("series", ColorOf, "A colour per series: {value of the second grouping, or a column's key: \"#rrggbb\"}"), ("values", ColorOf, "A colour per bar or slice: {value of the first grouping: \"#rrggbb\"}"), ("rules", Rules, "Colours that depend on the figure: [{op, value, to, color, label}]. The first that fits counts"),
    ("labels.show", One(&["auto", "all", "ends", "largest", "off"]), "Which marks carry a label; ends: first and last; largest: only the top one"), ("labels.value", Yes, "Show the figure"), ("labels.share", Yes, "Show the share of the whole"), ("labels.name", Yes, "Show the name"), ("labels.place", One(&["auto", "end", "inside", "base", "center"]), "Where on the mark"), ("labels.size", One(&["small", "normal", "large"]), "Size of the label"),
    ("number.format", One(&["number", "money", "percent", "minutes", "hours"]), "How figures are written"), ("number.decimals", Whole(0, 4), "Digits after the point"), ("number.compact", Yes, "Short figures, such as 1.2M; false: in full"), ("number.prefix", Text(8), "Before the figure"), ("number.suffix", Text(16), "After the figure"),
    ("legend.place", One(&["auto", "top", "bottom", "left", "right", "off"]), "Where the legend stands"), ("legend.align", One(&["left", "center", "right"]), "How it is aligned above or below"),
    ("group_axis.show", Yes, "Show the axis with the groups"), ("group_axis.title", Text(80), "Its title"), ("group_axis.angle", One(&["auto", "flat", "slanted", "upright"]), "How its names are turned"), ("group_axis.grid", Yes, "Lines from this axis"),
    ("value_axis.show", Yes, "Show the axis with the figures"), ("value_axis.title", Text(80), "Its title"), ("value_axis.grid", Yes, "Lines from this axis"), ("value_axis.min", Number, "Where it starts. Lines and dots only: bars always start at zero"), ("value_axis.max", Number, "Where it ends"), ("value_axis.scale", One(&["linear", "log"]), "log: equal steps for equal factors, for lines and dots"),
    ("sort", One(&["auto", "value", "-value", "name", "-name"]), "Order of the groups, `-` for largest or last first"), ("order", List, "An order of your own: values of the first grouping. The rest follow"), ("top", Whole(1, 100), "Only this many of the largest groups"), ("rest", One(&["other", "hide"]), "What becomes of the others: together as Other, or left out"), ("most_series", Whole(2, 12), "How many series before the rest become Other"),
    ("curve", One(&["straight", "smooth", "steps"]), "How a line runs between points"), ("points", Yes, "A dot on every point of a line"), ("gaps", One(&["zero", "gap", "join"]), "Periods without anything: as zero, as a gap, or joined"), ("totals", Yes, "The total above every stacked bar"), ("bars", One(&["thin", "normal", "wide"]), "How wide bars are"), ("corners", One(&["round", "square"]), "The end of a bar"), ("bins", Whole(3, 60), "Number of steps in a histogram"),
    ("columns", Columns, "Columns of a table, in this order: [{key, label, hide, width, align, format, decimals, total, bars, rules}]. A new label changes only this report"), ("density", One(&["compact", "normal", "roomy"]), "Space between rows"),
    ("table", View, "What its table opens with: {q: words to find, filters: {column: {any: [values], from, to}}, sort: [column, or -column for largest first], group: column with subtotals, hide: [columns], pin: how many first columns stay in place}"),
];
const COLUMN: &[Row] = &[("label", Text(120), "Its name in this report"), ("hide", Yes, "Leave it out"), ("width", Whole(40, 800), "Width in pixels"), ("align", One(&["left", "center", "right"]), "Alignment"), ("format", One(&["number", "money", "percent", "minutes", "hours", "text"]), "How figures are written"), ("decimals", Whole(0, 4), "Digits after the point"), ("total", One(&["auto", "sum", "avg", "min", "max", "none"]), "What stands under it"), ("bars", Yes, "A small bar behind each figure"), ("rules", Rules, "Colours that depend on the figure")];
const OPS: &[&str] = &["gt", "gte", "lt", "lte", "eq", "between"];
/// What a whole dashboard can set for its widgets. A widget's own look wins.
pub const PAGE: &[Row] = &[("palette", Palette, "The palette of every chart that has none of its own"), ("own", Colors(12), "Your own colours for the palette `own`"), ("values", ColorOf, "Fixed colours across the dashboard: {value: \"#rrggbb\"}"), ("density", One(&["compact", "normal", "roomy"]), "Space around widgets and between rows"), ("titles", One(&["left", "center"]), "Where widget titles stand"), ("frames", One(&["lines", "none", "shadow"]), "The edge around widgets")];

pub struct Wrong { pub at: String, pub message: String, pub from: Vec<&'static str>, pub got: Option<String> }
fn hex(v: &Value) -> bool { v.as_str().is_some_and(|s| s.len() == 7 && s.starts_with('#') && s[1..].chars().all(|c| c.is_ascii_hexdigit())) }
/// Everything that is wrong with a look, with where and what would be right.
pub fn check(at: &str, v: &Value, table: &'static [Row]) -> Vec<Wrong> {
    let mut out = vec![]; let Some(m) = v.as_object() else { if !v.is_null() { out.push(Wrong { at: at.into(), message: "Send it as an object".into(), from: vec![], got: None }); } return out };
    let tops: Vec<&'static str> = table.iter().map(|r| r.0.split('.').next().unwrap()).fold(vec![], |mut l, k| { if !l.contains(&k) { l.push(k); } l });
    for (k, v) in m {
        let here = format!("{at}.{k}"); if v.is_null() { continue; }
        if let Some(r) = table.iter().find(|r| r.0 == k) { one(&here, v, r.1, &mut out); }
        else if tops.contains(&k.as_str()) {
            let parts: Vec<&'static str> = table.iter().filter_map(|r| r.0.split_once('.').filter(|p| p.0 == k).map(|p| p.1)).collect(); let Some(inner) = v.as_object() else { out.push(Wrong { at: here, message: format!("Send it as an object with {}", parts.join(", ")), from: parts, got: None }); continue };
            for (p, v) in inner { match table.iter().find(|r| r.0.split_once('.') == Some((k.as_str(), p.as_str()))) { Some(r) => if !v.is_null() { one(&format!("{here}.{p}"), v, r.1, &mut out); }, None => out.push(Wrong { at: format!("{here}.{p}"), message: String::new(), from: parts.clone(), got: Some(p.clone()) }) } }
        } else { out.push(Wrong { at: here, message: String::new(), from: tops.clone(), got: Some(k.clone()) }); }
    }
    out
}
fn one(at: &str, v: &Value, t: Takes, out: &mut Vec<Wrong>) {
    let mut say = |at: String, m: String| out.push(Wrong { at, message: m, from: vec![], got: None });
    match t {
        Text(n) => if v.as_str().is_none_or(|s| s.chars().count() > n) { say(at.into(), format!("Send text of up to {n} characters")); },
        Yes => if !v.is_boolean() { say(at.into(), "Send true or false".into()); },
        Number => if !v.is_number() { say(at.into(), "Send a number".into()); },
        Whole(a, z) => if v.as_i64().is_none_or(|n| n < a || n > z) { say(at.into(), format!("Send a whole number from {a} to {z}")); },
        One(l) => if v.as_str().is_none_or(|s| !l.contains(&s)) { out.push(Wrong { at: at.into(), message: String::new(), from: l.to_vec(), got: Some(v.as_str().map_or_else(|| v.to_string(), String::from)) }); },
        Color => if !hex(v) { say(at.into(), "Send a colour as #rrggbb".into()); },
        Colors(n) => match v.as_array() { Some(l) if l.len() <= n => for (i, c) in l.iter().enumerate() { if !hex(c) { say(format!("{at}[{i}]"), "Send a colour as #rrggbb".into()); } }, _ => say(at.into(), format!("Send a list of up to {n} colours")) },
        ColorOf => match v.as_object() { Some(m) if m.len() <= 200 => for (k, c) in m { if !hex(c) { say(format!("{at}.{k}"), "Send a colour as #rrggbb".into()); } }, _ => say(at.into(), "Send up to 200 colours as {value: \"#rrggbb\"}".into()) },
        Palette => if v.as_str().is_none_or(|s| !PALETTE_KEYS.contains(&s) && !s.strip_prefix("brand:").is_some_and(brand_key)) { out.push(Wrong { at: at.into(), message: String::new(), from: PALETTE_KEYS.to_vec(), got: Some(v.as_str().map_or_else(|| v.to_string(), String::from)) }); },
        View => view(at, v, out),
        List => if v.as_array().is_none_or(|l| l.len() > 500 || l.iter().any(|x| x.is_object() || x.is_array())) { say(at.into(), "Send a list of up to 500 values".into()); },
        Rules => { let Some(l) = v.as_array().filter(|l| l.len() <= 20) else { return say(at.into(), "Send a list of up to 20 rules: [{op, value, color, label}]".into()) };
            for (i, r) in l.iter().enumerate() { let at = format!("{at}[{i}]"); let op = r["op"].as_str().unwrap_or_default();
                if !OPS.contains(&op) { out.push(Wrong { at: format!("{at}.op"), message: String::new(), from: OPS.to_vec(), got: Some(op.into()) }); }
                let mut say = |at: String, m: &str| out.push(Wrong { at, message: m.into(), from: vec![], got: None });
                if !r["value"].is_number() { say(format!("{at}.value"), "Send a number"); }
                if op == "between" && !r["to"].is_number() { say(format!("{at}.to"), "Say where it ends"); }
                if !hex(&r["color"]) { say(format!("{at}.color"), "Send a colour as #rrggbb"); }
                if !(r["label"].is_null() || r["label"].as_str().is_some_and(|s| s.chars().count() <= 60)) { say(format!("{at}.label"), "Send text of up to 60 characters"); } } }
        Columns => { let Some(l) = v.as_array().filter(|l| l.len() <= 100) else { return say(at.into(), "Send a list of up to 100 columns: [{key, label}]".into()) }; let mut seen: Vec<&str> = vec![];
            for (i, c) in l.iter().enumerate() { let at = format!("{at}[{i}]"); let k = c["key"].as_str().unwrap_or_default(); if k.is_empty() || seen.contains(&k) { out.push(Wrong { at: format!("{at}.key"), message: if k.is_empty() { "Name the column by its key".into() } else { format!("`{k}` is in the list twice") }, from: vec![], got: None }); } seen.push(k);
                let mut rest = c.clone(); if let Some(m) = rest.as_object_mut() { m.remove("key"); } out.extend(check(&at, &rest, COLUMN)); } }
    }
}
const VIEW: &[&str] = &["q", "filters", "sort", "group", "hide", "pin"];
/// What a table opens with.
fn view(at: &str, v: &Value, out: &mut Vec<Wrong>) {
    let mut say = |at: String, m: &str| out.push(Wrong { at, message: m.into(), from: vec![], got: None }); let Some(m) = v.as_object() else { return say(at.into(), "Send it as an object") }; let words = |v: &Value| v.as_array().is_some_and(|l| l.len() <= 100 && l.iter().all(Value::is_string)); let mut odd = vec![];
    for (k, v) in m { let here = format!("{at}.{k}"); if v.is_null() { continue; } match k.as_str() {
        "q" => if v.as_str().is_none_or(|s| s.chars().count() > 200) { say(here, "Send text of up to 200 characters"); }, "group" => if !v.is_string() { say(here, "Name one column by its key"); }, "pin" => if v.as_u64().is_none_or(|n| n > 5) { say(here, "Send a whole number from 0 to 5"); },
        "sort" => if !words(v) { say(here, "Send a list of columns, with - in front for largest first"); }, "hide" => if !words(v) { say(here, "Send a list of columns"); },
        "filters" => match v.as_object().filter(|m| m.len() <= 50) { None => say(here, "Send {column: {any: [values]}} or {column: {from, to}}"), Some(f) => for (c, f) in f { let plain = |v: &Value| v.is_null() || v.is_string() || v.is_number(); if !f.is_object() || !(f["any"].is_null() || f["any"].as_array().is_some_and(|l| l.len() <= 500 && l.iter().all(plain))) || !plain(&f["from"]) || !plain(&f["to"]) || ["has", "not"].iter().any(|k| !(f[*k].is_null() || f[*k].as_str().is_some_and(|w| w.len() <= 500))) || f.as_object().is_some_and(|m| m.keys().any(|k| !matches!(k.as_str(), "any" | "from" | "to" | "has" | "not"))) { say(format!("{here}.{c}"), "Send {any: [values]}, {has: words}, {not: words}, or {from, to} for numbers and dates"); } } },
        _ => odd.push(k.clone()) } }
    for k in odd { out.push(Wrong { at: format!("{at}.{k}"), message: String::new(), from: VIEW.to_vec(), got: Some(k) }); }
}
/// Views of tables as the page sends them along: by widget, or `report`.
pub fn views(at: &str, v: &Value) -> Vec<Wrong> { let mut out = vec![]; match v.as_object() { Some(m) if m.len() <= 200 => for (k, v) in m { view(&format!("{at}.{k}"), v, &mut out); }, _ if v.is_null() => {} _ => out.push(Wrong { at: at.into(), message: "Send {id of a widget: view}".into(), from: vec![], got: None }) } out }

// ── colours of the organisation ──

fn brand_key(k: &str) -> bool { !k.is_empty() && k.len() <= 40 && k.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') }
/// What admins keep as `settings.brand_palettes`: [{key, name, colors}].
pub fn check_brands(v: &Value) -> Result<()> {
    let wrong = |m: String| Err(Error::Field { field: "brand_palettes".into(), message: m }); if v.is_null() { return Ok(()); } let Some(l) = v.as_array().filter(|l| l.len() <= 12) else { return wrong("Send a list of up to 12 palettes: [{key, name, colors}]".into()) }; let mut keys = std::collections::HashSet::new();
    for (i, p) in l.iter().enumerate() { let n = i + 1; let name = p["name"].as_str().unwrap_or_default().trim(); if name.is_empty() || name.chars().count() > 60 { return wrong(format!("Give palette {n} a name of up to 60 characters")); }
        if !p["key"].as_str().is_some_and(|k| brand_key(k) && keys.insert(k.to_string())) { return wrong(format!("Give “{name}” a key of its own, of small letters, digits and -")); }
        if !p["colors"].as_array().is_some_and(|c| (1..=12).contains(&c.len()) && c.iter().all(hex)) { return wrong(format!("Give “{name}” 1 to 12 colours as #rrggbb")); }
        if p.as_object().is_some_and(|m| m.keys().any(|k| !matches!(k.as_str(), "key" | "name" | "colors"))) { return wrong(format!("“{name}” takes only key, name and colors")); } }
    Ok(())
}
pub async fn brands(tx: &mut Tx) -> Result<Value> { Ok(sqlx::query_scalar::<_, Option<Value>>("select settings->'brand_palettes' from orgs where id = cur_org()").fetch_optional(&mut *tx.c).await?.flatten().unwrap_or(Value::Null)) }
/// Puts the colours in place of the name, for whoever can't look the name up: a file, a visitor.
pub fn with_brand(look: &mut Value, brands: &Value) {
    let Some(k) = look["palette"].as_str().and_then(|p| p.strip_prefix("brand:")).map(String::from) else { return }; let found = brands.as_array().into_iter().flatten().find(|b| b["key"] == k.as_str()).map(|b| b["colors"].clone()); let Some(m) = look.as_object_mut() else { return };
    match found { Some(c) => { m.insert("palette".into(), json!("own")); m.insert("own".into(), c); } None => { m.remove("palette"); } }
}

/// Refuses a look that isn't right, naming the first thing that is wrong.
pub fn must(at: &str, v: &Value, table: &'static [Row]) -> Result<()> {
    match check(at, v, table).into_iter().next() { None => Ok(()), Some(w) => Err(Error::Field { message: format!("{}: {}", w.at, if w.from.is_empty() { w.message } else if let Some(g) = w.got { format!("There is no `{g}`. Choose from {}", w.from.join(", ")) } else { w.message }), field: at.into() }) }
}
/// The same tables, for whoever writes a look.
pub fn describe() -> Value {
    fn takes(t: Takes) -> Value { match t { Text(n) => json!({"kind": "text", "most": n}), Yes => json!({"kind": "yes_no"}), Number => json!({"kind": "number"}), Whole(a, z) => json!({"kind": "whole_number", "from": a, "to": z}), One(l) => json!({"kind": "choice", "choices": l}), Color => json!({"kind": "color"}), Colors(n) => json!({"kind": "colors", "most": n}), ColorOf => json!({"kind": "color_per_value"}), Rules => json!({"kind": "rules", "ops": OPS}), Columns => json!({"kind": "columns", "of_each": rows(COLUMN)}), List => json!({"kind": "values"}), Palette => json!({"kind": "choice", "choices": PALETTE_KEYS, "or": "brand:<key>"}), View => json!({"kind": "table_view", "of": VIEW}) } }
    fn rows(t: &'static [Row]) -> Value { t.iter().map(|r| { let mut v = takes(r.1); v["key"] = json!(r.0); v["about"] = json!(r.2); v }).collect() }
    json!({"how": "Give a widget or report `look` inside its settings, for example {\"palette\": \"vivid\", \"values\": {\"<id>\": \"#2f7de1\"}, \"labels\": {\"show\": \"all\", \"share\": true}, \"top\": 8}. A dot in a key means one object inside another. Everything left out is chosen for you.", "settings": rows(LOOK), "dashboard": rows(PAGE), "palettes": PALETTES.iter().map(|p| json!({"key": p.0, "label": p.1, "about": p.2})).collect::<Vec<_>>()})
}

// ── the parts that change the figures ──

pub fn adds(q: &Value) -> bool { let one = |m: &Value| matches!(m["agg"].as_str(), None | Some("count" | "sum")) && !(m["agg"].is_null() && m["field"].as_str().is_some_and(|f| f.starts_with(super::formulas::WITHIN))); one(&q["measure"]) && q["measures"].as_array().is_none_or(|l| l.iter().all(one)) }
/// The figures a row of an answer holds: `value`, `value_2` and on.
fn figures(r: &Value) -> Vec<String> { r.as_object().into_iter().flat_map(|m| m.keys()).filter(|k| *k == "value" || k.strip_prefix("value_").is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()))).cloned().collect() }
pub fn num(v: &Value) -> f64 { v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())).unwrap_or(0.0) }
/// A figure as JSON without a tail of binary dust.
pub fn tidy(n: f64) -> Value { let r = (n * 1e4).round() / 1e4; if r.fract() == 0.0 && r.abs() < 9e15 { json!(r as i64) } else { json!(r) } }
/// What a widget or report shows, in the order and with the names its look asks for.
pub async fn table(tx: &mut Tx, kind: &str, s: &Value, with: Vec<Value>, span: Option<(NaiveDate, NaiveDate)>, only: &reports::Only) -> Result<Value> {
    if matches!(kind, "histogram" | "box") && s["query"].is_object() {
        let mut q = s["query"].clone(); for w in &with { q["filter"] = both(&q["filter"], w); } let q: Query = serde_json::from_value(q).map_err(|e| Error::Bad(e.to_string()))?;
        let mut out = query::spread(tx, &q, kind == "histogram", s["look"]["bins"].as_i64()).await?; if let Some((a, z)) = span { out["from"] = json!(a); out["to"] = json!(z); } out["currency"] = json!(crate::business::util::org(tx).await?.base);
        if kind == "box" { arrange(tx, kind, s, &with, span, only, &mut out).await?; } else { columns(&s["look"], &mut out); } return Ok(out);
    }
    let mut out = saved::table(tx, s, with.clone(), span, only).await?; arrange(tx, kind, s, &with, span, only, &mut out).await?; Ok(out)
}
async fn arrange(tx: &mut Tx, kind: &str, s: &Value, with: &[Value], span: Option<(NaiveDate, NaiveDate)>, only: &reports::Only, out: &mut Value) -> Result<()> {
    let l = &s["look"]; if !l.is_object() { return Ok(()); }
    let report = s["report"].is_object(); let groups = s["query"]["group_by"].as_array().cloned().unwrap_or_default(); let dated = groups.first().is_some_and(|g| g["bucket"].is_string());
    let (key, label, value) = if report { let x = out["chart"]["x"].as_str().unwrap_or("name").to_string(); (if out["rows"][0].get("id").is_some() { "id".to_string() } else { x.clone() }, x, out["chart"]["series"][0]["key"].as_str().unwrap_or_default().to_string()) } else { let k = groups.first().and_then(|g| g["field"].as_str()).unwrap_or_default().to_string(); (k.clone(), format!("{k}_label"), "value".to_string()) };
    if !key.is_empty() && let Some(rows) = out["rows"].as_array_mut() {
        // Rows of one group stay together, whatever the second grouping says.
        let name = |r: &Value| if r[&label].is_null() { r[&key].clone() } else { r[&label].clone() }; let mut seen: Vec<(Value, String, f64)> = vec![];
        for r in rows.iter() { match seen.iter_mut().find(|x| x.0 == r[&key]) { Some(x) => x.2 += num(&r[&value]), None => { let n = name(r); seen.push((r[&key].clone(), n.as_str().map_or_else(|| n.to_string(), str::to_lowercase), num(&r[&value]))) } } }
        let top = l["top"].as_u64().map(|n| n as usize).filter(|n| !dated && *n < seen.len()); let keep = |seen: &[(Value, String, f64)], n: usize| { let mut a: Vec<_> = seen.to_vec(); a.sort_by(|a, b| b.2.abs().total_cmp(&a.2.abs())); a.into_iter().take(n).map(|x| x.0).collect::<Vec<_>>() }; let kept = top.map(|n| keep(&seen, n));
        match l["sort"].as_str() { Some("value") => seen.sort_by(|a, b| a.2.total_cmp(&b.2)), Some("-value") => seen.sort_by(|a, b| b.2.total_cmp(&a.2)), Some("name") => seen.sort_by(|a, b| if dated { a.0.as_str().cmp(&b.0.as_str()) } else { a.1.cmp(&b.1) }), Some("-name") => seen.sort_by(|a, b| if dated { b.0.as_str().cmp(&a.0.as_str()) } else { b.1.cmp(&a.1) }), _ => {} }
        if let Some(o) = l["order"].as_array().filter(|o| !o.is_empty()) { seen.sort_by_key(|x| o.iter().position(|v| *v == x.0).unwrap_or(usize::MAX)); }
        rows.sort_by_key(|r| seen.iter().position(|x| x.0 == r[&key]).unwrap_or(usize::MAX));
        if let Some(kept) = kept {
            let gone = seen.len() - kept.len(); let (stay, rest): (Vec<Value>, Vec<Value>) = std::mem::take(rows).into_iter().partition(|r| kept.contains(&r[&key])); *rows = stay; out["left"] = json!({"groups": gone});
            if !report && !matches!(kind, "change" | "box" | "scatter" | "combo") && l["rest"] != "hide" { let other = rest_of(tx, s, with, span, only, &groups, &kept, rest).await?; let rows = out["rows"].as_array_mut().unwrap(); for mut r in other { r[&key] = Value::Null; r[&label] = json!("Other"); r["_other"] = json!(gone); rows.push(r); } }
        }
    }
    columns(l, out); Ok(())
}
/// The groups that didn't make it, as one. Figures that can't be added up, such as averages, are worked out anew.
#[allow(clippy::too_many_arguments)]
async fn rest_of(tx: &mut Tx, s: &Value, with: &[Value], span: Option<(NaiveDate, NaiveDate)>, only: &reports::Only, groups: &[Value], kept: &[Value], rest: Vec<Value>) -> Result<Vec<Value>> {
    let second = groups.get(1).and_then(|g| g["field"].as_str());
    if adds(&s["query"]) {
        let mut out: Vec<Value> = vec![];
        for r in rest { let all = figures(&r); match out.iter_mut().find(|o| second.is_none_or(|k| o[k] == r[k])) { Some(o) => for k in &all { o[k] = tidy(num(&o[k]) + num(&r[k])); }, None => { let mut o = r; if let Some(m) = o.as_object_mut() { m.retain(|k, _| all.contains(k) || second.is_some_and(|s| k.starts_with(s))); } out.push(o); } } }
        return Ok(out);
    }
    let field = &groups[0]["field"]; let some: Vec<&Value> = kept.iter().filter(|v| !v.is_null()).collect(); let not = json!({"field": field, "op": "not_in", "value": some}); let empty = |op: &str| json!({"field": field, "op": op});
    let others = if kept.iter().any(Value::is_null) { json!({"and": [not, empty("not_empty")]}) } else { json!({"or": [not, empty("empty")]}) };
    let mut t = s.clone(); t["query"]["group_by"] = json!(&groups[1..]); t["query"]["filter"] = both(&s["query"]["filter"], &others); if let Some(q) = t["query"].as_object_mut() { for k in ["sort", "having", "subtotals"] { q.remove(k); } }
    Ok(saved::table(tx, &t, with.to_vec(), span, only).await?["rows"].as_array().cloned().unwrap_or_default())
}
/// Names, order and absence of columns. The field itself keeps its name everywhere else.
fn columns(l: &Value, out: &mut Value) {
    let Some(want) = l["columns"].as_array().filter(|w| !w.is_empty()) else { return }; let Some(all) = out["columns"].as_array().cloned() else { return }; out["all_columns"] = json!(all);
    let mut cols: Vec<Value> = vec![]; for w in want { if let Some(c) = all.iter().find(|c| c["key"] == w["key"]) { let mut c = c.clone(); if let Some(n) = w["label"].as_str().map(str::trim).filter(|n| !n.is_empty()) { c["label"] = json!(n); }
    if w["format"].is_string() { c["format"] = w["format"].clone(); }
    if w["hide"] != true { cols.push(c); } } }
    cols.extend(all.iter().filter(|c| !want.iter().any(|w| w["key"] == c["key"])).cloned()); if !cols.is_empty() { out["columns"] = json!(cols); }
}
/// Which values get which colour, whatever the filters leave over: the largest of the unfiltered question, in an order that doesn't follow their size.
pub async fn slots(tx: &mut Tx, kind: &str, s: &Value, data: &Value, narrowed: bool) -> Result<Value> {
    let groups = s["query"]["group_by"].as_array().cloned().unwrap_or_default(); let by_group = s["look"]["color_by"] == "group" || matches!(kind, "pie" | "donut" | "battery" | "treemap");
    let g = match groups.len() { 0 => return Ok(Value::Null), 1 if !by_group => return Ok(Value::Null), 1 => &groups[0], _ if matches!(kind, "treemap" | "sankey") => &groups[0], _ => &groups[1] }; if g["bucket"].is_string() { return Ok(Value::Null); }
    let key = g["field"].as_str().unwrap_or_default(); let own; let rows = if narrowed || data["left"].is_object() { let mut t = s.clone(); t["query"]["group_by"] = json!([g]); if let Some(q) = t["query"].as_object_mut() { for k in ["path", "sort", "having", "subtotals"] { q.remove(k); }
    if let Some(m) = q.get_mut("measures").and_then(Value::as_array_mut) { m.truncate(1); } q.insert("limit".into(), json!(200)); } own = saved::table(tx, &t, vec![], None, &reports::Only::default()).await?; &own["rows"] } else { &data["rows"] };
    let mut sums: Vec<(Value, f64)> = vec![]; for r in rows.as_array().into_iter().flatten() { match sums.iter_mut().find(|x| x.0 == r[key]) { Some(x) => x.1 += num(&r["value"]).abs(), None => sums.push((r[key].clone(), num(&r["value"]).abs())) } }
    sums.sort_by(|a, b| b.1.total_cmp(&a.1)); sums.truncate(8);
    // The first six have a place in every palette, the last two only in the larger ones.
    let mut late = sums.split_off(sums.len().min(6)); for l in [&mut sums, &mut late] { l.sort_by_key(|x| x.0.to_string()); } sums.append(&mut late); Ok(json!(sums.into_iter().map(|x| x.0).collect::<Vec<_>>()))
}
/// The look a dashboard gives its widgets, under each widget's own.
pub fn under(page: &Value, own: &Value) -> Value { let mut m: Map<String, Value> = page.as_object().cloned().unwrap_or_default(); m.retain(|k, _| matches!(k.as_str(), "palette" | "own" | "density")); m.extend(own.as_object().cloned().unwrap_or_default()); m.into() }

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn a_look_is_checked_where_it_is_wrong() {
        for (v, at, says) in [(json!({"palete": "vivid"}), "look.palete", ""), (json!({"palette": "neon"}), "look.palette", ""), (json!({"labels": {"shw": "all"}}), "look.labels.shw", ""), (json!({"labels": "all"}), "look.labels", "object"), (json!({"values": {"a": "red"}}), "look.values.a", "#rrggbb"), (json!({"top": 0}), "look.top", "1 to 100"), (json!({"rules": [{"op": "gt", "value": "x", "color": "#ff0000"}]}), "look.rules[0].value", "number"), (json!({"columns": [{"key": "a"}, {"key": "a"}]}), "look.columns[1].key", "twice"), (json!({"columns": [{"key": "a", "width": 5}]}), "look.columns[0].width", "40 to 800")] { let w = check("look", &v, LOOK); assert_eq!(w.len(), 1, "{v}"); assert_eq!(w[0].at, at); assert!(w[0].message.contains(says), "{}", w[0].message); }
        assert!(check("look", &json!({"palette": "brand:house-2", "table": {"q": "a", "sort": ["-value"], "filters": {"client": {"any": ["A", null]}, "value": {"from": 3}}, "group": "client", "pin": 1}}), LOOK).is_empty());
        for (v, at) in [(json!({"table": {"sorted": []}}), "look.table.sorted"), (json!({"table": {"filters": {"a": ["x"]}}}), "look.table.filters.a"), (json!({"palette": "brand:"}), "look.palette")] { assert_eq!(check("look", &v, LOOK)[0].at, at); }
        assert!(check_brands(&json!([{"key": "house", "name": "House", "colors": ["#112233"]}])).is_ok()); for v in [json!({}), json!([{"key": "House", "name": "x", "colors": ["#112233"]}]), json!([{"key": "a", "name": "x", "colors": []}]), json!([{"key": "a", "name": "x", "colors": ["#112233"]}, {"key": "a", "name": "y", "colors": ["#112233"]}])] { assert!(check_brands(&v).is_err(), "{v}"); }
        let mut l = json!({"palette": "brand:house"}); with_brand(&mut l, &json!([{"key": "house", "name": "House", "colors": ["#112233"]}])); assert_eq!(l, json!({"palette": "own", "own": ["#112233"]})); let mut l = json!({"palette": "brand:gone"}); with_brand(&mut l, &Value::Null); assert_eq!(l, json!({}));
        assert!(check("look", &json!({"palette": "own", "own": ["#112233"], "labels": {"show": "all", "share": true}, "columns": [{"key": "a", "label": "A", "rules": [{"op": "between", "value": 1, "to": 2, "color": "#00ff00", "label": "Fine"}]}], "value_axis": {"min": -3.5, "scale": "log"}, "top": null}), LOOK).is_empty());
    }
}
