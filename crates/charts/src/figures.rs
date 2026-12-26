//! Turns the engine's answer for a widget into rows, series and a table. The web app does the same in `lib/widgets.ts`.
use crate::{arrange::{self, arrange}, look::{key_of, written}};
use chrono::{Datelike, Days, Months, NaiveDate};
use serde_json::{Map, Value, json};
use std::collections::HashMap;

/// One widget or report, with everything needed to draw it.
#[derive(Clone, Default)] pub struct Widget { pub kind: String, pub title: String, pub settings: Value, pub data: Value, pub before: Value, pub trend: Value, pub slots: Value, /** What the dashboard sets for all its charts. */ pub page: Value, pub currency: String, pub week_start: u32, pub dark: bool, /** What the reader did with its table, as in the web app's `TableView`. */ pub view: Value }
#[derive(Clone, Debug, Default, PartialEq)] pub struct Row { pub label: String, pub raw: Value, pub color: Option<String>, /** How many groups were put together. */ pub other: Option<u64>, pub vals: HashMap<String, f64> }
impl Row { pub fn get(&self, k: &str) -> f64 { self.vals.get(k).copied().unwrap_or(0.0) } pub fn key(&self) -> String { key_of(&self.raw) } }
#[derive(Clone, Debug, Default, PartialEq)] pub struct Series { pub key: String, pub label: String, pub color: Option<String>, pub raw: Option<Value>, /** Dashed and pale, for comparison. */ pub faint: bool, pub line: bool }

pub fn num(v: &Value) -> f64 { v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())).unwrap_or(0.0) }
pub fn human(s: &str) -> String { let s = s.strip_suffix("_id").unwrap_or(s).replace(['_', '-'], " "); let mut c = s.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() }
pub fn is_num(f: Option<&str>) -> bool { matches!(f, Some("money" | "number" | "percent" | "hours" | "minutes")) }
/// The first day of a period's key: `2026`, `2026-Q2`, `2026-04`, `2026-04-01`.
pub fn day(k: &str) -> Option<NaiveDate> {
    let b = k.as_bytes(); if b.len() < 4 || !b[..4].iter().all(u8::is_ascii_digit) { return None; } let y = k[..4].parse().ok()?;
    match k.len() { 4 => NaiveDate::from_ymd_opt(y, 1, 1), 7 if b[5] == b'Q' => NaiveDate::from_ymd_opt(y, (k[6..].parse::<u32>().ok()?.checked_sub(1)?) * 3 + 1, 1), 7 => format!("{k}-01").parse().ok(), n if n >= 10 => k.get(..10)?.parse().ok(), _ => None }
}
pub fn bucket_label(v: &str, b: &str) -> String {
    let Some(d) = day(v) else { return v.into() };
    if v.len() == 7 && v.as_bytes()[5] == b'Q' { return format!("Q{} {}", &v[6..], &v[2..4]); }
    match b { "day" | "week" => d.format("%-d %b").to_string(), "month" => d.format("%b %y").to_string(), "quarter" => format!("Q{} {}", d.month0() / 3 + 1, d.format("%y")), _ => d.format("%Y").to_string() }
}
pub fn long_day(v: &str) -> String { day(v).map_or_else(|| v.into(), |d| d.format("%-d %b %Y").to_string()) }

fn columns(data: &Value, all: bool) -> &[Value] { (if all && data["all_columns"].is_array() { &data["all_columns"] } else { &data["columns"] }).as_array().map_or(&[], Vec::as_slice) }
pub fn measure_key(data: &Value) -> String { let c = columns(data, true); if c.is_empty() || c.iter().any(|x| x["key"] == "value") { "value".into() } else { key_of(&c[c.len() - 1]["key"]) } }
pub fn total(data: &Value) -> f64 { let k = measure_key(data); match data["rows"].as_array() { Some(r) => r.iter().map(|x| num(&x[&k])).sum(), None => num(&data["value"]) } }
const BUCKETS: [&str; 5] = ["day", "week", "month", "quarter", "year"];

impl Widget {
    fn metric(&self) -> bool { self.settings["metric"].is_string() }
    pub fn groups(&self) -> Vec<String> {
        if self.metric() { return if self.settings["metric_group"].is_string() { columns(&self.data, false).iter().filter_map(|c| c["key"].as_str()).filter(|k| *k != "value" && !k.ends_with("_label") && !k.ends_with("_color")).take(1).map(String::from).collect() } else { vec![] }; }
        self.settings["query"]["group_by"].as_array().into_iter().flatten().filter_map(|g| g["field"].as_str().map(String::from)).collect()
    }
    /// Periods the first grouping goes by.
    pub fn bucket(&self) -> Option<&str> { if self.metric() { let g = self.settings["metric_group"].as_str()?; let g = g.rsplit(':').next()?; BUCKETS.into_iter().find(|b| *b == g) } else { self.settings["query"]["group_by"][0]["bucket"].as_str() } }
    fn bucket_of(&self, field: &str) -> Option<&str> { if self.metric() { return self.bucket(); } self.settings["query"]["group_by"].as_array()?.iter().find(|g| g["field"] == field)?["bucket"].as_str() }
    pub fn head(&self, g: &str) -> String { columns(&self.data, false).iter().chain(columns(&self.data, true)).find(|c| c["key"] == g).and_then(|c| c["label"].as_str()).map_or_else(|| human(g), String::from) }
    pub fn label(&self, field: &str, r: &Value) -> String {
        let v = &r[field]; let l = &r[format!("{field}_label")]; if let Some(l) = l.as_str().filter(|l| !l.is_empty()) { return l.into(); }
        match v { Value::Null => format!("No {}", self.head(field).to_lowercase()), Value::String(s) if s.is_empty() => format!("No {}", self.head(field).to_lowercase()), Value::Bool(b) => if *b { "Yes" } else { "No" }.into(), v => { let s = key_of(v); match self.bucket_of(field) { Some(b) => bucket_label(&s, b), None => s } } }
    }
    pub fn adds(&self) -> bool { matches!(self.settings["query"]["measure"]["agg"].as_str(), None | Some("count" | "sum")) }
    /// Money, percent… The widget's own choice wins, then what the engine says of the field.
    pub fn format(&self) -> String {
        let s = &self.settings; if let Some(f) = s["look"]["number"]["format"].as_str().or(s["format"].as_str()) { return f.into(); }
        if matches!(s["query"]["measure"]["agg"].as_str(), Some("count" | "count_distinct")) { return "number".into(); }
        let k = measure_key(&self.data); columns(&self.data, true).iter().find(|c| c["key"] == k.as_str()).and_then(|c| c["format"].as_str()).or(self.data["format"].as_str()).unwrap_or("number").into()
    }
    /// The figures of a histogram or box plot are those of the measured field.
    pub fn spread_format(&self) -> String { let s = &self.settings; s["look"]["number"]["format"].as_str().or(s["format"].as_str()).or(self.data["spread"]["format"].as_str()).map_or_else(|| self.format(), String::from) }
    pub fn also(&self, k: &str) -> Option<HashMap<String, f64>> { let g = self.groups().into_iter().next()?; Some(self.data[k].as_array()?.iter().map(|x| (key_of(&x[&g]), num(&x["value"]))).collect()) }
    pub fn name_of(&self, k: &str) -> String { let s = &self.settings[k]; s["label"].as_str().filter(|l| !l.is_empty()).map(String::from).or_else(|| self.data[format!("{k}_label")].as_str().map(String::from)).unwrap_or_else(|| human(s["measure"]["field"].as_str().or(s["measure"]["agg"].as_str()).unwrap_or(k))) }
    /// What a second or third figure is written as. A count is a plain number.
    pub fn also_format(&self, k: &str) -> Option<String> { self.data[format!("{k}_format")].as_str().map(String::from) }
    /// Search, filters, order and grouping of the table: as the reader has it, else as it was kept.
    pub fn table_view(&self) -> &Value { if self.view.is_object() { &self.view } else { &self.settings["look"]["table"] } }
    pub fn first_name(&self) -> String { self.settings["label"].as_str().filter(|l| !l.is_empty()).map(String::from).unwrap_or_else(|| self.head(&measure_key(&self.data))) }
    /// Rows with what they were before; groups that are gone now have changed too.
    pub fn with_before(&self) -> Vec<Value> {
        let rows = self.data["rows"].as_array().cloned().unwrap_or_default(); let (Some(prev), Some(g)) = (self.before["rows"].as_array(), self.groups().into_iter().next()) else { return rows }; let (v0, v1) = (measure_key(&self.data), measure_key(&self.before)); let id = |r: &Value| key_of(&r[&g]);
        let was: HashMap<String, f64> = prev.iter().map(|r| (id(r), num(&r[&v1]))).collect(); let here: Vec<String> = rows.iter().map(id).collect();
        let mut out: Vec<Value> = rows.into_iter().map(|mut r| { r["before"] = json!(was.get(&id(&r)).copied().unwrap_or(0.0)); r }).collect();
        out.extend(prev.iter().filter(|r| !here.contains(&id(r))).map(|r| { let mut n = r.clone(); n["before"] = json!(num(&r[&v1])); n[&v0] = json!(0); n })); out
    }
}

/// The figures of a question that asks for several: `value`, `value_2` and on.
pub fn asked(data: &Value) -> Vec<&Value> { columns(data, true).iter().filter(|c| c["agg"].is_string()).collect() }
/// Turns grouped rows into chart rows. Several figures of one grouping become a series each.
///  A second grouping becomes one series per value, biggest first, with the tail folded into "Other".
pub fn to_chart(data: &Value, groups: &[String], label: &dyn Fn(&str, &Value) -> String, most: usize) -> (Vec<Row>, Vec<Series>) {
    let v = measure_key(data); let rows = data["rows"].as_array().map_or(&[][..], Vec::as_slice); let Some(a) = groups.first() else { return (vec![], vec![]) }; let color = |g: &str, x: &Value| x[format!("{g}_color")].as_str().map(String::from);
    let Some(b) = groups.get(1) else {
        let all = asked(data); if all.len() > 1 { let keys: Vec<&str> = all.iter().filter_map(|c| c["key"].as_str()).collect(); let named = |k: &str| columns(data, false).iter().find(|c| c["key"] == k).and_then(|c| c["label"].as_str()).unwrap_or(k).to_string();
            return (rows.iter().map(|x| Row { label: label(a, x), raw: x[a].clone(), color: None, other: x["_other"].as_u64().filter(|n| *n > 0), vals: keys.iter().map(|k| (k.to_string(), num(&x[*k]))).collect() }).collect(), keys.iter().map(|k| Series { key: k.to_string(), label: named(k), raw: Some(json!(k)), ..Default::default() }).collect()); }
        return (rows.iter().map(|x| Row { label: label(a, x), raw: x[a].clone(), color: color(a, x), other: x["_other"].as_u64().filter(|n| *n > 0), vals: HashMap::from([("value".into(), num(&x[&v]))]) }).collect(),
            vec![Series { key: "value".into(), label: columns(data, false).iter().find(|c| c["key"] == v.as_str()).and_then(|c| c["label"].as_str()).unwrap_or("Value").into(), ..Default::default() }]) };
    let mut sums: Vec<(String, Series, f64)> = vec![];
    for x in rows { let k = key_of(&x[b]); let n = num(&x[&v]).abs(); match sums.iter_mut().find(|s| s.0 == k) { Some(s) => s.2 += n, None => sums.push((k, Series { label: label(b, x), raw: Some(x[b].clone()), color: color(b, x), ..Default::default() }, n)) } }
    sums.sort_by(|p, q| q.2.total_cmp(&p.2)); let tail = sums.len() > most; if tail { sums.truncate(most.max(1) - 1); } for (i, s) in sums.iter_mut().enumerate() { s.1.key = format!("s{i}"); }
    let mut out: Vec<(String, Row)> = vec![];
    for x in rows {
        let k = if x["_other"].is_null() { key_of(&x[a]) } else { "\u{0}other".into() }; let s = { let y = key_of(&x[b]); sums.iter().find(|s| s.0 == y).map_or("other", |s| &s.1.key).to_string() };
        let i = out.iter().position(|o| o.0 == k).unwrap_or_else(|| { out.push((k, Row { label: label(a, x), raw: x[a].clone(), other: x["_other"].as_u64(), ..Default::default() })); out.len() - 1 }); *out[i].1.vals.entry(s).or_insert(0.0) += num(&x[&v]);
    }
    let mut series: Vec<Series> = sums.into_iter().map(|s| s.1).collect(); if tail { series.push(Series { key: "other".into(), label: "Other".into(), color: Some(crate::look::OTHER.into()), ..Default::default() }); }
    (out.into_iter().map(|o| o.1).collect(), series)
}
/// Adds the missing days, weeks or months between the first and the last: a stretch with nothing in it still belongs on the axis.
pub fn fill_time(rows: Vec<Row>, b: &str, zero: &[(String, f64)]) -> Vec<Row> {
    let mut keys: Vec<String> = rows.iter().filter_map(|r| r.raw.as_str().map(String::from)).collect(); keys.sort(); if keys.len() < 2 { return rows; } let (Some(mut d), Some(end)) = (day(&keys[0]), day(&keys[keys.len() - 1])) else { return rows };
    let key = |d: NaiveDate| match b { "month" => d.format("%Y-%m").to_string(), "quarter" => format!("{}-Q{}", d.year(), d.month0() / 3 + 1), "year" => d.year().to_string(), _ => d.to_string() };
    let (mut by, mut out): (HashMap<String, Row>, Vec<Row>) = (HashMap::new(), vec![]); for r in rows { match r.raw.as_str() { Some(k) => { by.insert(k.into(), r); } None => out.push(r) } }
    for _ in 0..5000 { if d > end { break; } let k = key(d); out.push(by.remove(&k).unwrap_or_else(|| Row { label: bucket_label(&k, b), raw: json!(k), vals: zero.iter().cloned().collect(), ..Default::default() }));
        let Some(n) = (match b { "day" => d.checked_add_days(Days::new(1)), "week" => d.checked_add_days(Days::new(7)), b => d.with_day(1).and_then(|d| d.checked_add_months(Months::new(match b { "month" => 1, "quarter" => 3, _ => 12 }))) }) else { break }; d = n; }
    // Beyond a year a day alone says too little.
    if matches!(b, "day" | "week") && day(&keys[0]).is_some_and(|a| (end - a).num_days() > 366) { for r in &mut out { if let Some(d) = r.raw.as_str().and_then(day) { r.label = d.format("%-d %b %y").to_string(); } } }
    out
}

#[derive(Clone, Debug)] pub struct Node { pub raw: Value, pub label: String, pub sum: f64, id: String }
#[derive(Clone, Debug)] pub struct Grid { pub rows: Vec<Node>, pub cols: Vec<Node>, at: HashMap<(String, String), f64> }
impl Grid { pub fn at(&self, r: usize, c: usize) -> Option<f64> { self.at.get(&(self.rows[r].id.clone(), self.cols[c].id.clone())).copied() } }
/// Two groupings as a table of values, biggest first unless they are dates.
pub fn to_grid(w: &Widget, most: usize) -> Grid {
    let g = w.groups(); let v = measure_key(&w.data); let l = &w.settings["look"]; let kept = l["top"].is_number() || l["order"].as_array().is_some_and(|o| !o.is_empty()) || l["sort"].as_str().is_some_and(|s| s != "auto"); let rows = w.data["rows"].as_array().cloned().unwrap_or_default();
    let id = |r: &Value, first: bool| if first && !r["_other"].is_null() { "\u{0}other".to_string() } else { key_of(&r[&g[usize::from(!first)]]) };
    let side = |first: bool| { let f = &g[usize::from(!first)]; let mut m: Vec<Node> = vec![]; for r in &rows { let k = id(r, first); let n = num(&r[&v]); match m.iter_mut().find(|x| x.id == k) { Some(x) => x.sum += n, None => m.push(Node { raw: r[f].clone(), label: w.label(f, r), sum: n, id: k }) } }
        if first && kept { m.truncate(most); } else if m.iter().all(|x| day(&x.id).is_some()) { m.sort_by(|a, b| a.id.cmp(&b.id)); let n = m.len().saturating_sub(most); m.drain(..n); } else { m.sort_by(|a, b| b.sum.total_cmp(&a.sum)); m.truncate(most); } m };
    Grid { rows: side(true), cols: side(false), at: rows.iter().map(|r| ((id(r, true), id(r, false)), num(&r[&v]))).collect() }
}

// ── tables ──
#[derive(Clone, Debug, Default)] pub struct Col { pub key: String, pub label: String, pub format: Option<String>, pub numeric: bool, pub adds: bool, pub align: Option<String>, pub width: Option<f64>, pub decimals: Option<u64>, pub rules: Value, pub bars: bool, total: Option<String> }
/// Rows of real figures and dates with what stands under them. `kinds` marks headings of a level and subtotals.
#[derive(Clone, Debug, Default)] pub struct Table { pub cols: Vec<Col>, pub rows: Vec<Vec<Value>>, pub kinds: Vec<u8>, pub foot: Option<Vec<Value>>, /** Said under the table. */ pub note: Option<String>, pub number: Value, pub currency: String, /** Which of the engine's rows are left, in this order. */ pub from: Vec<usize> }
pub const PLAIN: u8 = 0; pub const LEVEL: u8 = 1; pub const UNDER: u8 = 2;
impl Table {
    pub fn text(&self, c: usize, v: &Value) -> String {
        let c = &self.cols[c]; if c.numeric { let n = match c.decimals { Some(d) => { let mut n = self.number.clone(); if !n.is_object() { n = json!({}); } n["decimals"] = json!(d); if let Some(m) = n.as_object_mut() { m.remove("format"); } n } None => self.number.clone() }; return if v.is_null() { String::new() } else { written(v, c.format.as_deref(), &self.currency, &n, false) }; }
        match v { Value::String(s) if c.format.as_deref() == Some("date") => long_day(s), Value::Null => String::new(), Value::Bool(b) => if *b { "Yes" } else { "No" }.into(), Value::Array(a) => a.iter().map(key_of).collect::<Vec<_>>().join(", "), v => key_of(v) }
    }
}
fn col(key: &str, label: impl Into<String>, format: Option<&str>) -> Col { Col { key: key.into(), label: label.into(), format: format.map(String::from), numeric: is_num(format), ..Default::default() } }
/// Order, names, formats, totals and absence of columns as the look says.
fn finish(w: &Widget, cols: Vec<Col>, rows: Vec<Map<String, Value>>, totals: Option<&Value>, note: Option<String>) -> Table {
    // What the reader did with the table comes before names and formats; the period behind a written one stands under `~key`.
    let t = w.table_view(); let keys: Vec<(&str, bool)> = cols.iter().map(|c| (c.key.as_str(), c.numeric)).collect(); let words = Table { cols: cols.clone(), currency: w.currency.clone(), ..Default::default() };
    let parts = arrange(&keys, rows.len(), &|k, i| rows[i].get(&format!("~{k}")).or(rows[i].get(k)).cloned().unwrap_or_default(), &|k, i| { let c = cols.iter().position(|c| c.key == k).unwrap_or(0); if cols[c].numeric { rows[i].get(k).map(key_of).unwrap_or_default() } else { words.text(c, rows[i].get(k).unwrap_or(&Value::Null)) } }, t);
    let said = arrange::in_words(t, &|k| { let own = w.settings["look"]["columns"].as_array().into_iter().flatten().find(|c| c["key"] == k).and_then(|c| c["label"].as_str()).filter(|l| !l.is_empty()).map(String::from); own.or_else(|| cols.iter().find(|c| c.key == k).map(|c| c.label.clone())) }); let note = if said.is_empty() { note } else { Some([note.unwrap_or_default(), said.join(" ")].join(" ").trim().to_string()) }; let totals = if arrange::narrows(t) { None } else { totals };
    let from: Vec<usize> = parts.iter().flat_map(|p| p.rows.iter().copied()).collect(); let grouped = parts.iter().any(|p| p.title.is_some()); let mut heads: Vec<(usize, String, usize)> = vec![]; let mut at = 0; for p in &parts { if let Some(n) = &p.title { heads.push((at, n.clone(), p.rows.len())); } at += p.rows.len(); } let mut rows: Vec<Option<Map<String, Value>>> = rows.into_iter().map(Some).collect(); let rows: Vec<Map<String, Value>> = parts.iter().flat_map(|p| p.rows.iter()).filter_map(|i| rows[*i].take()).collect();
    let l = &w.settings["look"]; let want = l["columns"].as_array().cloned().unwrap_or_default(); let find = |k: &str| want.iter().find(|c| c["key"] == k);
    let mut out: Vec<Col> = want.iter().flat_map(|x| cols.iter().filter(move |c| x["key"] == c.key.as_str()).cloned()).collect(); out.extend(cols.iter().filter(|c| find(&c.key).is_none()).cloned());
    let away = t["hide"].as_array().cloned().unwrap_or_default(); out.retain(|c| find(&c.key).is_none_or(|l| l["hide"] != true) && !away.iter().any(|h| *h == c.key.as_str())); if out.is_empty() { out = cols.clone(); }
    for c in &mut out { if let Some(l) = find(&c.key) { if let Some(n) = l["label"].as_str().filter(|n| !n.trim().is_empty()) { c.label = n.into(); }
    if let Some(f) = l["format"].as_str() { c.format = Some(f.into()); if f != "text" { c.numeric = true; } } c.align = l["align"].as_str().map(String::from); c.width = l["width"].as_f64(); c.decimals = l["decimals"].as_u64(); c.rules = l["rules"].clone(); c.bars = l["bars"] == true; c.total = l["total"].as_str().map(String::from); } }
    let under = |rows: &[Map<String, Value>], totals: Option<&Value>| -> Vec<Value> { out.iter().map(|c| { if !c.numeric { return Value::Null; } let v: Vec<f64> = rows.iter().filter_map(|r| r.get(&c.key)).filter(|v| !v.is_null() && *v != "").map(num).collect(); let sum: f64 = v.iter().sum();
        match c.total.as_deref().unwrap_or("auto") { "none" => Value::Null, "auto" => match totals { Some(t) => t[&c.key].clone(), None if c.adds => json!(sum), None => Value::Null }, _ if v.is_empty() => Value::Null, "sum" => json!(sum), "avg" => json!(sum / v.len() as f64), "min" => json!(v.iter().copied().fold(f64::INFINITY, f64::min)), _ => json!(v.iter().copied().fold(f64::NEG_INFINITY, f64::max)) } }).collect() };
    let foot = under(&rows, totals); let mut cut: Vec<(usize, Vec<Value>)> = heads.into_iter().map(|(a, name, n)| { let mut u = under(&rows[a..a + n], None); if let Some(f) = u.first_mut() { *f = if f.is_null() { json!(name) } else { f.clone() }; } (a, u) }).collect();
    let mut kinds = vec![]; let mut lines: Vec<Vec<Value>> = vec![]; cut.reverse(); for (i, mut r) in rows.into_iter().enumerate() { while cut.last().is_some_and(|c| c.0 == i) { lines.push(cut.pop().unwrap().1); kinds.push(LEVEL); } lines.push(out.iter().map(|c| r.remove(&c.key).unwrap_or(Value::Null)).collect()); kinds.push(if grouped { UNDER } else { PLAIN }); } let rows = lines;
    let mut foot = foot; let summed = foot.iter().any(|v| !v.is_null()); if summed && let (Some(f), Some(c)) = (foot.first_mut(), out.first()) && f.is_null() && !c.numeric { *f = json!("Total"); }
    Table { foot: summed.then_some(foot), cols: out, rows, kinds, note, from, number: l["number"].clone(), currency: w.currency.clone() }
}
/// The words a drill row or record shows for a field.
fn cell(r: &Value, k: &str) -> Value { let l = &r[format!("{k}_label")]; if l.is_null() { r[k].clone() } else { l.clone() } }
/// The figures of any widget as a table, or nothing when it has none (a text, a countdown).
pub fn table(w: &Widget) -> Option<Table> {
    let d = &w.data; let rows = d["rows"].as_array(); let map = |v: Value| v.as_object().cloned().unwrap_or_default();
    match w.kind.as_str() {
        "list" | "calendar" | "table" if w.kind != "table" || d["plain"] == true => {
            let cols = d["columns"].as_array()?.iter().map(|c| { let k = c["key"].as_str().unwrap_or_default(); let f = match c["kind"].as_str() { Some("number") => Some(c["format"].as_str().unwrap_or("number")), Some("date") => Some("date"), _ => None }; col(k, c["label"].as_str().unwrap_or(k), f) }).collect::<Vec<_>>();
            // Money and time add up, as long as all of it is here and in one currency.
            let mut cols = cols; if rows?.len() as u64 >= d["total"].as_u64().or(d["count"].as_u64()).unwrap_or(0) && rows?.iter().all(|r| r["currency"] == rows.unwrap()[0]["currency"]) { for c in &mut cols { c.adds = matches!(c.format.as_deref(), Some("money" | "minutes")); } }
            let list = rows?.iter().map(|r| cols.iter().map(|c| (c.key.clone(), if c.numeric || c.format.is_some() { r[&c.key].clone() } else { cell(r, &c.key) })).collect()).collect(); let (n, all) = (rows?.len(), d["total"].as_u64().or(d["count"].as_u64()).unwrap_or(0) as usize);
            return Some(finish(w, cols, list, None, (all > n).then(|| format!("The first {n} of {all} records.")))) }
        "report" => {
            let cols: Vec<Col> = columns(d, true).iter().map(|c| { let k = c["key"].as_str().unwrap_or_default(); let f = c["format"].as_str().filter(|f| is_num(Some(f)) || *f == "date"); Col { label: c["label"].as_str().unwrap_or(k).into(), ..col(k, "", f) } }).collect();
            let list = rows?.iter().map(|r| { let mut m: Map<String, Value> = cols.iter().map(|c| (c.key.clone(), if c.format.is_some() { r[&c.key].clone() } else { match r[&c.key].as_str() { Some(s) => json!(said(s)), None => r[&c.key].clone() } })).collect(); for c in cols.iter().filter(|c| c.format.is_none()) { if let Some(s) = r[&c.key].as_str().filter(|s| s.len() >= 7 && day(s).is_some()) { m.insert(format!("~{}", c.key), json!(s)); } } m }).collect(); return Some(finish(w, cols, list, Some(&d["totals"]), None)) }
        "goal" => { let list = d["key_results"].as_array()?.iter().map(|k| map(json!({"name": k["name"], "start": k["start"], "current": k["current"], "target": k["target"]}))).collect(); return Some(finish(w, vec![col("name", "Key result", None), col("start", "Start", Some("number")), col("current", "Now", Some("number")), col("target", "Target", Some("number"))], list, None, None)) }
        "number" | "progress" | "gauge" => { let f = w.format(); let mut r = map(json!({"name": w.title, "value": total(d)})); let mut cols = vec![col("name", "Figure", None), col("value", "Value", Some(&f))]; if w.before.is_object() { cols.push(col("before", "Before", Some(&f))); r.insert("before".into(), json!(total(&w.before))); }
        if let Some(t) = w.settings["target"].as_f64() { cols.push(col("target", "Target", Some(&f))); r.insert("target".into(), json!(t)); } return Some(finish(w, cols, vec![r], None, None)) }
        "histogram" => { let f = w.spread_format(); let mut n = col("value", "Records", Some("number")); n.adds = true; let list = rows?.iter().map(|r| map(json!({"from": r["from"], "to": r["to"], "value": r["value"]}))).collect(); return Some(finish(w, vec![col("from", "From", Some(&f)), col("to", "To", Some(&f)), n], list, None, None)) }
        "box" => { let g = w.groups().into_iter().next()?; let f = w.spread_format(); let mut cols = vec![col("label", w.head(&g), None), Col { adds: true, ..col("count", "Records", Some("number")) }]; for (k, l) in [("lowest", "Lowest"), ("q1", "A quarter below"), ("value", "Middle"), ("average", "Average"), ("q3", "A quarter above"), ("highest", "Highest")] { cols.push(col(k, l, Some(&f))); }
            let list = rows?.iter().map(|r| { let mut m = map(r.clone()); m.insert("label".into(), json!(w.label(&g, r))); m }).collect(); return Some(finish(w, cols, list, None, None)) }
        "pivot" => return pivot(w),
        "text" | "embed" | "image" | "countdown" | "gantt" | "workload" | "activity" => return None, _ => {}
    }
    let groups = w.groups(); let many = asked(d); if (groups.is_empty() && many.len() < 2) || rows?.is_empty() { return None; } let (v0, f, adds) = (measure_key(d), w.format(), w.adds()); let change = w.kind == "change" && w.before["rows"].is_array(); let both = if change { w.with_before() } else { rows?.clone() }; let (two, three) = (w.also("second"), w.also("third"));
    let value = match w.first_name() { x if x == "value" || x == "Value" => "Total".into(), x => x }; let mut cols: Vec<Col> = groups.iter().map(|g| { let b = w.bucket_of(g); col(g, w.head(g), (b == Some("day") || b == Some("week")).then_some("date")) }).collect(); cols.push(Col { adds, ..col(&v0, value, Some(&f)) });
    let more: Vec<(String, bool)> = if matches!(w.kind.as_str(), "combo" | "scatter") { vec![] } else { many.iter().skip(1).filter_map(|c| Some((c["key"].as_str()?.to_string(), matches!(c["agg"].as_str(), Some("count" | "sum"))))).collect() }; for (k, adds) in &more { cols.push(Col { adds: *adds, ..col(k, w.head(k), Some(columns(d, true).iter().find(|c| c["key"] == k.as_str()).and_then(|c| c["format"].as_str()).unwrap_or("number"))) }); }
    if two.is_some() { cols.push(col("second", w.name_of("second"), Some(w.also_format("second").as_deref().unwrap_or("number")))); }
    if three.is_some() { cols.push(col("third", w.name_of("third"), Some(w.also_format("third").as_deref().unwrap_or("number")))); }
    if change { for (k, l) in [("before", "Before"), ("change", "Change")] { cols.push(Col { adds, ..col(k, l, Some(&f)) }); } }
    let list = both.iter().map(|r| { let mut m = Map::new(); for g in &groups { m.insert(g.clone(), match r[g].as_str() { Some(s) if day(s).is_some() && s.len() == 10 && matches!(w.bucket_of(g), Some("day" | "week")) => json!(s), _ => json!(w.label(g, r)) }); } for g in &groups { if let Some(s) = r[g].as_str().filter(|_| w.bucket_of(g).is_some()) { m.insert(format!("~{g}"), json!(s)); } } m.insert(v0.clone(), if many.is_empty() { json!(num(&r[&v0])) } else { r[&v0].clone() }); for (k, _) in &more { m.insert(k.clone(), r[k].clone()); } let k = groups.first().map(|g| key_of(&r[g])).unwrap_or_default();
        if let Some(x) = &two { m.insert("second".into(), json!(x.get(&k).copied().unwrap_or(0.0))); }
        if let Some(x) = &three { m.insert("third".into(), json!(x.get(&k).copied().unwrap_or(0.0))); }
        if change { m.insert("before".into(), r["before"].clone()); m.insert("change".into(), json!(num(&r[&v0]) - num(&r["before"]))); } m }).collect();
    let mut t = finish(w, cols, list, None, None); if d["subtotals"].is_array() && w.view.is_null() && !arrange::narrows(w.table_view()) { under_levels(w, &groups, &mut t); } Some(t)
}
/// Puts the engine's own subtotals under the rows they stand for: right for averages too, which can't be added up here.
fn under_levels(w: &Widget, groups: &[String], t: &mut Table) {
    let subs = w.data["subtotals"].as_array().map_or(&[][..], Vec::as_slice); let rows = w.data["rows"].as_array().map_or(&[][..], Vec::as_slice); if t.kinds.iter().any(|k| *k != PLAIN) || t.from.len() != t.rows.len() { return; }
    let line = |s: &Value, name: String, at: usize| -> Vec<Value> { t.cols.iter().map(|c| if groups.get(at).is_some_and(|g| *g == c.key) { json!(name) } else if c.numeric && !groups.contains(&c.key) { s[&c.key].clone() } else { Value::Null }).collect() };
    let (mut out, mut kinds, mut from) = (vec![], vec![], vec![]);
    for (i, r) in t.rows.iter().enumerate() { out.push(r.clone()); kinds.push(PLAIN); from.push(t.from[i]); let now = &rows[t.from[i]]; let next = t.from.get(i + 1).map(|n| &rows[*n]);
        for level in (1..groups.len()).rev() { let ends = next.is_none_or(|n| groups[..level].iter().any(|g| n[g] != now[g])); if ends && let Some(s) = subs.iter().find(|s| s["_level"] == level && groups[..level].iter().all(|g| s[g] == now[g])) { out.push(line(s, format!("{} total", w.label(&groups[level - 1], now)), level - 1)); kinds.push(LEVEL); from.push(t.from[i]); } } }
    if let Some(s) = subs.iter().find(|s| s["_level"] == 0) { t.foot = Some(line(s, "Total".into(), 0)); } t.rows = out; t.kinds = kinds; t.from = from;
}
/// The engine's answer with only what the table shows, for readers who should not learn of the rest: a view's filters and hidden columns are more than decoration there.
pub fn only_shown(w: &mut Widget) {
    let view = w.table_view().clone(); let l = &w.settings["look"]["columns"]; let mut away: Vec<String> = view["hide"].as_array().into_iter().flatten().filter_map(|k| k.as_str().map(String::from)).collect(); away.extend(l.as_array().into_iter().flatten().filter(|c| c["hide"] == true).filter_map(|c| c["key"].as_str().map(String::from)));
    if !matches!(w.kind.as_str(), "table" | "list" | "report") { if let Some(m) = w.settings["look"].as_object_mut() { m.remove("table"); } return; }
    if arrange::narrows(&view) && let Some(t) = table(w) {
        let rows = w.data["rows"].as_array_mut().map(std::mem::take).unwrap_or_default(); let mut rows: Vec<Option<Value>> = rows.into_iter().map(Some).collect(); let kept: Vec<Value> = t.from.iter().filter_map(|i| rows.get_mut(*i)?.take()).collect(); let first = w.groups().into_iter().next(); let ids: Vec<String> = first.iter().flat_map(|g| kept.iter().map(move |r| key_of(&r[g]))).collect();
        w.data["total"] = json!(kept.len()); w.data["rows"] = json!(kept); if let Some(m) = w.data.as_object_mut() { m.remove("totals"); }
        if let Some(m) = w.data.as_object_mut() { m.remove("subtotals"); } for k in ["second", "third"] { if let (Some(g), Some(l)) = (&first, w.data[k].as_array_mut()) { l.retain(|r| ids.contains(&key_of(&r[g]))); } } w.before = Value::Null; w.trend = Value::Null;
    }
    let keep = view["group"].as_str().unwrap_or_default(); away.retain(|k| k != keep);
    for part in ["rows", "subtotals"] { for r in w.data.get_mut(part).and_then(Value::as_array_mut).into_iter().flatten().filter_map(Value::as_object_mut) { for k in &away { r.remove(k); r.remove(&format!("{k}_label")); r.remove(&format!("{k}_color")); } } }
    if let Some(t) = w.data["totals"].as_object_mut() { for k in &away { t.remove(k); } }
    for k in ["columns", "all_columns"] { if let Some(c) = w.data[k].as_array_mut() { c.retain(|c| !away.iter().any(|a| c["key"] == a.as_str())); } } if let Some(m) = w.settings["look"]["table"].as_object_mut() { for k in ["q", "filters", "hide"] { m.remove(k); } if let Some(s) = m.get_mut("sort").and_then(Value::as_array_mut) { s.retain(|s| !away.iter().any(|a| s.as_str().is_some_and(|s| s.trim_start_matches('-') == a))); } }
}
/// A word or period as people write it.
pub fn said(s: &str) -> String { match (s.len(), day(s)) { (7, Some(d)) => if s.as_bytes()[5] == b'Q' { format!("{} {}", &s[5..], &s[..4]) } else { d.format("%b %Y").to_string() }, (10, Some(d)) => d.format("%-d %b %Y").to_string(), _ if s.contains('_') && s.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') => human(s), _ => s.into() } }
/// Rows by columns. With three groupings the first two are rows, and every first one gets a subtotal.
fn pivot(w: &Widget) -> Option<Table> {
    let groups = w.groups(); if groups.len() < 2 { return None; } let (deep, last) = (groups.len() > 2, groups.len() - 1); let v0 = measure_key(&w.data); let l = &w.settings["look"]; let (f, adds) = (w.format(), w.adds()); let sums = adds && l["totals"] != false; let kept = l["top"].is_number() || l["order"].as_array().is_some_and(|o| !o.is_empty()) || l["sort"].as_str().is_some_and(|s| s != "auto");
    type Path = Vec<(String, String)>; let rows: Vec<(Path, f64)> = w.data["rows"].as_array()?.iter().map(|r| (groups.iter().map(|g| (key_of(&r[g]), w.label(g, r))).collect(), num(&r[&v0]))).collect(); if rows.is_empty() { return None; }
    let uniq = |i: usize, keep: &dyn Fn(&Path) -> bool| { let mut l: Vec<(String, String)> = vec![]; for (p, _) in rows.iter().filter(|r| keep(&r.0)) { if !l.iter().any(|x| x.0 == p[i].0) { l.push(p[i].clone()); } } l }; let dated = |l: &[(String, String)]| l.iter().any(|x| x.0.len() > 4 && day(&x.0).is_some());
    let add = |keep: &dyn Fn(&Path) -> bool| rows.iter().filter(|r| keep(&r.0)).map(|r| r.1).sum::<f64>(); let order = |mut l: Vec<(String, String)>, i: usize, keep: &dyn Fn(&Path) -> bool| { if kept { return l; }
    if dated(&l) { l.sort(); } else { l.sort_by(|a, b| add(&|p| keep(p) && p[i].0 == b.0).total_cmp(&add(&|p| keep(p) && p[i].0 == a.0))); } l };
    let mut across = uniq(last, &|_| true); if dated(&across) { across.sort(); } let lost = across.len().saturating_sub(60); across.truncate(60);
    let mut cols = vec![col("_name", groups[..last].iter().map(|g| w.head(g)).collect::<Vec<_>>().join(", "), None)]; cols.extend(across.iter().enumerate().map(|(i, c)| col(&format!("c{i}"), c.1.clone(), Some(&f)))); if sums { cols.push(col("_total", "Total", Some(&f))); }
    let line = |name: &str, keep: &dyn Fn(&Path) -> bool, figures: bool| { let mut r = vec![json!(name)]; for c in &across { let hit = rows.iter().any(|x| keep(&x.0) && x.0[last].0 == c.0); r.push(if hit && figures { json!(add(&|p| keep(p) && p[last].0 == c.0)) } else { Value::Null }); } if sums { r.push(json!(add(keep))); } r };
    let (mut out, mut kinds) = (vec![], vec![]);
    for t in order(uniq(0, &|_| true), 0, &|_| true) { let mine = |p: &Path| p[0].0 == t.0; out.push(line(&t.1, &mine, !deep || adds)); kinds.push(if deep { LEVEL } else { PLAIN }); if deep { for s in order(uniq(1, &mine), 1, &mine) { out.push(line(&s.1, &|p| p[0].0 == t.0 && p[1].0 == s.0, true)); kinds.push(UNDER); } } }
    let mut foot = line("Total", &|_| true, true); foot[0] = json!("Total"); for c in cols.iter_mut().skip(1) { c.rules = l["rules"].clone(); }
    Some(Table { cols, rows: out, kinds, from: vec![], foot: sums.then_some(foot), note: (lost > 0).then(|| format!("{lost} more columns are left out.")), number: l["number"].clone(), currency: w.currency.clone() })
}
