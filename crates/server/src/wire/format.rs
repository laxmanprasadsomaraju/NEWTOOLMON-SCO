//! One answer, five formats. Tables come from the rows of a list; a single record is a table of one row.
use crate::{boards::export::{quote, safe}, error::{Error, Result}};
use axum::http::{HeaderMap, header};
use rust_xlsxwriter::{ExcelDateTime, Format as Style, Workbook};
use serde_json::{Map, Value};
use std::fmt::Write;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Format { #[default] Json, Csv, Ndjson, Xml, Xlsx }
impl Format {
    pub fn named(s: &str) -> Option<Format> { Some(match s.to_lowercase().as_str() { "json" => Format::Json, "csv" => Format::Csv, "ndjson" | "jsonl" => Format::Ndjson, "xml" => Format::Xml, "xlsx" | "excel" => Format::Xlsx, _ => return None }) }
    pub fn mime(self) -> &'static str { match self { Format::Json => "application/json", Format::Csv => "text/csv; charset=utf-8", Format::Ndjson => "application/x-ndjson", Format::Xml => "application/xml; charset=utf-8", Format::Xlsx => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" } }
    pub fn ext(self) -> &'static str { match self { Format::Json => "json", Format::Csv => "csv", Format::Ndjson => "ndjson", Format::Xml => "xml", Format::Xlsx => "xlsx" } }
    /// The best format in `Accept`. Anything we don't speak gets JSON, as it always has; so do browsers, which list XML out of habit.
    pub fn accepted(h: &HeaderMap) -> Format {
        let Some(a) = h.get(header::ACCEPT).and_then(|h| h.to_str().ok()) else { return Format::Json };
        if a.contains("text/html") { return Format::Json; }
        let mut best = (0.0, Format::Json);
        for part in a.split(',') {
            let mut it = part.split(';').map(str::trim); let mime = it.next().unwrap_or_default().to_lowercase();
            let q: f32 = it.find_map(|p| p.strip_prefix("q=")?.parse().ok()).unwrap_or(1.0);
            let f = match mime.as_str() { "application/json" | "*/*" | "application/*" => Format::Json, "text/csv" => Format::Csv, "application/x-ndjson" | "application/ndjson" | "application/jsonl" | "application/x-jsonlines" => Format::Ndjson, "application/xml" | "text/xml" => Format::Xml, "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" => Format::Xlsx, _ => continue };
            if q > best.0 { best = (q, f); }
        }
        best.1
    }
}

/// The rows of an answer: a list, the `data` or `rows` of an envelope, or the one record it is.
pub fn rows(v: &Value) -> Vec<&Value> {
    match v { Value::Array(a) => a.iter().collect(), Value::Object(m) => match m.get("data").or_else(|| m.get("rows")).or_else(|| m.get("results")) { Some(Value::Array(a)) => a.iter().collect(), _ => vec![v] }, Value::Null => vec![], v => vec![v] }
}
/// `{"custom": {"a": 1}}` becomes the column `custom.a`. The name of a linked record stands next to its id as `company_id.label`.
pub fn flatten(v: &Value) -> Vec<(String, Value)> {
    fn go(at: &str, v: &Value, out: &mut Vec<(String, Value)>) {
        match v {
            Value::Object(m) if !m.is_empty() => for (k, v) in m { if k == "_labels" { continue; } go(&if at.is_empty() { k.clone() } else { format!("{at}.{k}") }, v, out); },
            Value::Object(_) => {}
            Value::Array(a) if a.iter().all(|x| !x.is_object() && !x.is_array()) => out.push((at.into(), Value::String(a.iter().map(plain).collect::<Vec<_>>().join("; ")))),
            v => out.push((at.into(), v.clone())),
        }
        if at.is_empty() && let Some(l) = v.get("_labels").and_then(Value::as_object) { for (k, t) in l { let i = out.iter().position(|x| x.0 == *k).map_or(out.len(), |i| i + 1); out.insert(i, (format!("{k}.label"), t.clone())); } }
    }
    let mut out = vec![]; if v.is_object() { go("", v, &mut out); } else { out.push(("value".into(), v.clone())); }
    out
}
pub fn plain(v: &Value) -> String { match v { Value::Null => String::new(), Value::String(s) => s.clone(), v => v.to_string() } }

/// Header and rows over the union of all columns, in the order they first appear.
pub fn grid(rows: &[&Value]) -> (Vec<String>, Vec<Vec<Value>>) {
    let flat: Vec<Vec<(String, Value)>> = rows.iter().map(|r| flatten(r)).collect();
    let mut head: Vec<String> = vec![]; let mut at: std::collections::HashMap<String, usize> = Default::default();
    // A column that only later rows have goes behind the one it follows there.
    for r in &flat { let mut prev: Option<usize> = None; for (k, _) in r { match at.get(k) { Some(i) => prev = Some(*i), None => { let i = prev.map_or(0, |p| p + 1).min(head.len()); head.insert(i, k.clone()); for (n, h) in head.iter().enumerate().skip(i) { at.insert(h.clone(), n); } prev = Some(i); } } } }
    let table = flat.into_iter().map(|r| { let mut out = vec![Value::Null; head.len()]; for (k, v) in r { out[at[&k]] = v; } out }).collect();
    (head, table)
}
pub fn csv_line(cells: impl Iterator<Item = String>) -> String { let mut s = cells.map(|c| quote(&c)).collect::<Vec<_>>().join(","); s.push_str("\r\n"); s }
/// Only text can be mistaken for a formula; numbers stay as they are.
pub fn csv_cell(v: &Value) -> String { match v { Value::String(s) => safe(s), v => plain(v) } }

pub fn write(v: &Value, f: Format) -> Result<Vec<u8>> {
    Ok(match f {
        Format::Json => serde_json::to_vec(v).map_err(anyhow::Error::from)?,
        Format::Ndjson => { let mut o = String::new(); for r in rows(v) { let _ = writeln!(o, "{r}"); } o.into_bytes() }
        Format::Csv => { let (h, t) = grid(&rows(v)); let mut o = csv_line(h.iter().map(|h| safe(h))); for r in t { o += &csv_line(r.iter().map(csv_cell)); } o.into_bytes() }
        Format::Xml => { let mut o = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n"); xml(&mut o, "response", v); o.into_bytes() }
        Format::Xlsx => { let (h, t) = grid(&rows(v)); xlsx(&h, &t)? }
    })
}

/// Element names keep letters, digits, `_`, `-` and `.`; what a name can't hold is in its `name` attribute.
pub fn xml(o: &mut String, name: &str, v: &Value) {
    let mut tag: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.') { c } else { '_' }).collect();
    if !tag.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') { tag.insert(0, '_'); }
    let _ = write!(o, "<{tag}"); if tag != name { let _ = write!(o, " name=\"{}\"", esc(name)); }
    match v {
        Value::Null => { o.push_str(" nil=\"true\"/>"); return; }
        Value::Object(m) => { o.push('>'); for (k, v) in m { xml(o, k, v); } }
        Value::Array(a) => { o.push_str(" type=\"list\">"); for x in a { xml(o, "item", x); } }
        v => { o.push('>'); o.push_str(&esc(&plain(v))); }
    }
    let _ = write!(o, "</{tag}>");
}
pub fn esc(s: &str) -> String { let mut o = String::with_capacity(s.len()); for c in s.chars() { match c { '&' => o.push_str("&amp;"), '<' => o.push_str("&lt;"), '>' => o.push_str("&gt;"), '"' => o.push_str("&quot;"), '\r' => o.push_str("&#13;"), c if (c < ' ' && c != '\n' && c != '\t') || matches!(c, '\u{fffe}' | '\u{ffff}') => {} c => o.push(c) } } o }

pub fn xlsx(head: &[String], rows: &[Vec<Value>]) -> Result<Vec<u8>> {
    let e = |e: rust_xlsxwriter::XlsxError| Error::Internal(e.into());
    let (bold, date) = (Style::new().set_bold(), Style::new().set_num_format("yyyy-mm-dd")); let mut w = Workbook::new(); let s = w.add_worksheet();
    for (x, h) in head.iter().enumerate() { s.write_string_with_format(0, x as u16, h, &bold).map_err(e)?; }
    for (y, r) in rows.iter().enumerate() { for (x, v) in r.iter().enumerate() { sheet_cell(s, y as u32 + 1, x as u16, v, &date).map_err(e)?; } }
    s.set_freeze_panes(1, 0).map_err(e)?; w.save_to_buffer().map_err(e)
}
pub fn sheet_cell(s: &mut rust_xlsxwriter::Worksheet, y: u32, x: u16, v: &Value, date: &Style) -> std::result::Result<(), rust_xlsxwriter::XlsxError> {
    match v {
        Value::Null => {} Value::Bool(b) => { s.write_boolean(y, x, *b)?; } Value::Number(n) => { s.write_number(y, x, n.as_f64().unwrap_or(0.0))?; }
        Value::String(t) if t.is_empty() => {}
        Value::String(t) => match (t.len() == 10).then(|| t.parse::<chrono::NaiveDate>().ok()).flatten().and_then(|d| ExcelDateTime::parse_from_str(&d.to_string()).ok()) { Some(d) => { s.write_datetime_with_format(y, x, &d, date)?; } None => { s.write_string(y, x, t.chars().take(32_000).collect::<String>())?; } },
        v => { s.write_string(y, x, v.to_string().chars().take(32_000).collect::<String>())?; }
    }
    Ok(())
}
/// The object a flattened row came from. A name standing next to its id is only there to be read.
pub fn nest(cells: Vec<(String, Value)>) -> Map<String, Value> {
    let mut out = Map::new(); let ids: std::collections::HashSet<String> = cells.iter().map(|c| format!("{}.label", c.0)).collect();
    for (k, v) in cells {
        if ids.contains(&k) { continue; }
        match k.split_once('.') { Some((a, b)) if !a.is_empty() && !b.is_empty() => { let e = out.entry(a).or_insert_with(|| Value::Object(Map::new())); if !e.is_object() { *e = Value::Object(Map::new()); } e[b] = v; } _ => { out.insert(k, v); } }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*; use serde_json::json;
    fn accept(a: &str) -> Format { let mut h = HeaderMap::new(); h.insert("accept", a.parse().unwrap()); Format::accepted(&h) }
    #[test]
    fn the_accept_header_decides() {
        for (a, f) in [("text/csv", Format::Csv), ("application/json;q=0.5, text/csv", Format::Csv), ("*/*", Format::Json), ("text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8", Format::Json), ("text/plain", Format::Json), ("application/xml", Format::Xml), ("text/csv;q=0", Format::Json)] { assert_eq!(accept(a), f, "{a}"); }
    }
    #[test]
    fn a_list_becomes_a_table() {
        let v = json!({"data": [{"id": "1", "company_id": "c", "tags": ["a", "b"], "_labels": {"company_id": "Acme, Inc"}}, {"id": "2", "custom": {"size": 3}, "note": "=1+1"}], "total": 2});
        let s = String::from_utf8(write(&v, Format::Csv).unwrap()).unwrap();
        assert_eq!(s, "id,custom.size,note,company_id,company_id.label,tags\r\n1,,,c,\"Acme, Inc\",a; b\r\n2,3,'=1+1,,,\r\n");
        assert_eq!(String::from_utf8(write(&v, Format::Ndjson).unwrap()).unwrap().lines().count(), 2);
        let x = String::from_utf8(write(&json!({"a b": "1<2", "n": null, "l": [1]}), Format::Xml).unwrap()).unwrap();
        assert!(x.ends_with("<response><a_b name=\"a b\">1&lt;2</a_b><n nil=\"true\"/><l type=\"list\"><item>1</item></l></response>"), "{x}");
        assert!(write(&v, Format::Xlsx).unwrap().starts_with(b"PK"));
    }
}
