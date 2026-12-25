//! Request bodies that aren't JSON: forms, CSV and one JSON object per line. Records and items take them; every other route says what it wants.
use super::{MAX_BODY, format::nest, param};
use crate::error::{Error, Result, bad};
use axum::{body::{Body, to_bytes}, extract::Request, http::{HeaderValue, Method, Uri, header}};
use serde_json::{Map, Value, json};

const MAX_ROWS: usize = 1000;

/// Whether a path takes one record (`false`) or many (`true`).
fn takes(m: &Method, path: &str) -> Option<bool> {
    let p: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    match (m.as_str(), &p[..]) {
        ("POST", ["r", _]) | ("POST", ["boards", _, "items"]) => Some(false),
        ("POST", ["r", _, "bulk"]) | ("POST", ["boards", _, "items", "bulk"]) => Some(true),
        ("PATCH", ["r", _, _]) | ("PATCH", ["items", _]) | ("PUT", ["r", _, "external", _, _]) | ("PUT", ["boards", _, "items", "external", _, _]) => Some(false),
        _ => None,
    }
}

/// The same request with a JSON body, and whether its values are all text.
pub async fn to_json(req: Request) -> Result<(Request, bool)> {
    let path = req.uri().path().strip_prefix("/api/v1").unwrap_or(req.uri().path()).to_string();
    let Some(many) = takes(req.method(), &path) else { return Ok((req, false)) };
    let kind = req.headers().get(header::CONTENT_TYPE).and_then(|h| h.to_str().ok()).unwrap_or_default().split(';').next().unwrap_or_default().trim().to_lowercase();
    let kind = match kind.as_str() { "application/x-www-form-urlencoded" => 'f', "text/csv" => 'c', "application/x-ndjson" | "application/ndjson" | "application/jsonl" | "application/x-jsonlines" => 'n', "application/json" if !many && req.method() == Method::POST => 'j', _ => return Ok((req, false)) };
    let query = req.uri().query().unwrap_or_default().to_string();
    let (mut parts, body) = req.into_parts();
    let bytes = to_bytes(body, MAX_BODY.min(10 * 1024 * 1024)).await.map_err(|_| Error::Bad("The request body can have at most 10 MB. Larger files go through POST /bulk/jobs".into()))?;
    if kind == 'j' && bytes.iter().find(|b| !b.is_ascii_whitespace()) != Some(&b'[') { return Ok((Request::from_parts(parts, Body::from(bytes)), false)); }
    let text = || std::str::from_utf8(&bytes).map(|s| s.trim_start_matches('\u{feff}')).map_err(|_| Error::Bad("The request body must be UTF-8 text".into()));
    let v = match kind {
        'f' => { if many { return bad("Send CSV, NDJSON or JSON here; a form holds one record"); } Value::Object(form(&bytes)) }
        'c' => Value::Array(csv(text()?, !path.contains("/items"))?),
        'j' => serde_json::from_slice(&bytes).map_err(|e| Error::Bad(format!("The request body isn't JSON: {e}")))?,
        _ => { let mut a = vec![]; for (i, l) in text()?.lines().enumerate() { if l.trim().is_empty() { continue; } a.push(serde_json::from_str(l).map_err(|e| Error::Bad(format!("Line {} isn't JSON: {e}", i + 1)))?); } Value::Array(a) }
    };
    let v = match v {
        Value::Array(a) => {
            if a.is_empty() { return bad("There are no rows in this body"); }
            if a.len() > MAX_ROWS { return bad(format!("At most {MAX_ROWS} rows per call. Larger files go through POST /bulk/jobs, which has no such limit")); }
            if !many && parts.method != Method::POST { return bad("Send one record, as JSON or a form"); }
            if !many { let to = format!("{}/bulk{}{query}", parts.uri.path(), if query.is_empty() { "" } else { "?" }); parts.uri = to.parse::<Uri>().map_err(anyhow::Error::from)?; }
            let mode = param(&query, "mode").unwrap_or_else(|| "create".into());
            if !matches!(mode.as_str(), "create" | "update" | "upsert") { return crate::error::field("mode", "`mode` is create, update or upsert"); }
            let mut b = json!({mode: a}); if let Some(s) = param(&query, "source") { b["source"] = s.into(); }
            if let Some(m) = param(&query, "match_on") { b["match_on"] = m.split(',').map(str::trim).collect(); }
            if param(&query, "partial").is_some_and(|p| p == "true" || p == "1") { b["partial"] = true.into(); }
            b
        }
        v => v,
    };
    parts.headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json")); parts.headers.remove(header::CONTENT_LENGTH);
    Ok((Request::from_parts(parts, Body::from(serde_json::to_vec(&v).map_err(anyhow::Error::from)?)), matches!(kind, 'f' | 'c')))
}

/// `a=1`, `custom.size=3`, `custom[size]=3`; a name sent twice, or ending in `[]`, is a list.
fn form(b: &[u8]) -> Map<String, Value> {
    let mut out: Vec<(String, Value)> = vec![];
    for (k, v) in url::form_urlencoded::parse(b) {
        let (k, list) = match k.strip_suffix("[]") { Some(k) => (k.to_string(), true), None => (k.into_owned(), false) };
        let k = k.replace('[', ".").replace(']', ""); let v = Value::String(v.into_owned());
        match out.iter_mut().find(|x| x.0 == k) { Some((_, Value::Array(a))) => a.push(v), Some((_, old)) => *old = json!([old, v]), None => out.push((k, if list { json!([v]) } else { v })) }
    }
    nest(out)
}
/// Rows by header. An empty cell says nothing, so it is left out. A dot in the name of a board's column is just a dot.
fn csv(s: &str, nested: bool) -> Result<Vec<Value>> {
    let first = s.lines().next().unwrap_or_default(); let sep = [b',', b';', b'\t'].into_iter().max_by_key(|c| first.bytes().filter(|b| b == c).count()).unwrap_or(b',');
    let mut r = ::csv::ReaderBuilder::new().delimiter(sep).flexible(true).from_reader(s.as_bytes());
    let head: Vec<String> = r.headers().map_err(|e| Error::Bad(format!("The CSV can't be read: {e}")))?.iter().map(|h| h.trim().to_string()).collect();
    if head.iter().all(String::is_empty) { return bad("The first line of a CSV body names the fields"); }
    for (i, h) in head.iter().enumerate() { if !h.is_empty() && head[..i].contains(h) { return bad(format!("The column “{h}” is there twice")); } }
    let mut out = vec![];
    for (i, rec) in r.records().enumerate() {
        let rec = rec.map_err(|e| Error::Bad(format!("The CSV can't be read: {e}")))?;
        if rec.len() > head.len() && rec.iter().skip(head.len()).any(|c| !c.trim().is_empty()) { return bad(format!("Row {} has more cells than the header", i + 1)); }
        let cells: Vec<(String, Value)> = head.iter().zip(rec.iter()).filter(|(h, c)| !h.is_empty() && !c.trim().is_empty()).map(|(h, c)| (h.clone(), Value::String(unguard(c).into()))).collect();
        out.push(Value::Object(if nested { nest(cells) } else { cells.into_iter().collect() }));
        if out.len() > MAX_ROWS { break; }
    }
    Ok(out)
}
/// Our own CSV puts a quote before text a spreadsheet would run as a formula; coming back, it goes.
pub fn unguard(s: &str) -> &str { match s.strip_prefix('\'') { Some(r) if r.starts_with(['=', '+', '-', '@', '\t', '\r']) => r, _ => s } }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn forms_and_csv_become_records() {
        assert_eq!(Value::Object(form(b"name=A+B&custom[size]=3&custom.tier=x&tags=a&tags=b&ids[]=1")), json!({"name": "A B", "custom": {"size": "3", "tier": "x"}, "tags": ["a", "b"], "ids": ["1"]}));
        assert_eq!(csv("name;phone;custom.size\nA;'+49 1;\n\"B;C\";;2\n", true).unwrap(), vec![json!({"name": "A", "phone": "+49 1"}), json!({"name": "B;C", "custom": {"size": "2"}})]);
        assert!(csv("a,a\n1,2", true).is_err()); assert!(csv("a\n1,2", true).is_err());
    }
}
