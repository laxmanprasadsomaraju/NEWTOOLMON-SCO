//! Rich text arrives as an editor document (nested `{type, attrs, content, marks, text}`). It is stored as structure,
//! never as HTML, and only node types and attributes on this list survive.
use crate::error::{Error, Result, bad};
use serde_json::{Map, Value, json};

const NODES: &[&str] = &["doc", "paragraph", "text", "heading", "bulletList", "orderedList", "listItem", "taskList", "taskItem", "blockquote", "codeBlock", "horizontalRule", "hardBreak", "mention", "emoji", "image", "table", "tableRow", "tableHeader", "tableCell", "callout"];
const MARKS: &[&str] = &["bold", "italic", "strike", "underline", "code", "link", "highlight", "subscript", "superscript", "textStyle"];
const ATTRS: &[&str] = &["level", "start", "checked", "language", "id", "label", "kind", "name", "src", "alt", "title", "href", "color", "colspan", "rowspan", "colwidth", "textAlign", "width", "height", "icon", "variant", "clause_id", "locked"];
const MAX_DEPTH: usize = 24;
const MAX_BYTES: usize = 200_000;

/// http(s), mailto, tel, or a path on this site. Browsers ignore control characters and case in schemes, so those are stripped first.
pub fn safe_url(u: &str) -> bool {
    let u: String = u.chars().filter(|c| !c.is_control() && !c.is_whitespace()).collect::<String>().to_lowercase();
    if u.starts_with("//") || u.starts_with("/\\") || u.starts_with('\\') { return false; }
    u.starts_with('/') || u.starts_with('#') || ["https://", "http://", "mailto:", "tel:"].iter().any(|p| u.starts_with(p))
}

/// Returns the cleaned document, or says what is wrong with it.
pub fn sanitize(v: &Value) -> Result<Value> { sanitize_with(v, &[], MAX_BYTES) }
/// As [`sanitize`], for editors that also know the node types in `extra`.
pub fn sanitize_with(v: &Value, extra: &[&str], max_bytes: usize) -> Result<Value> {
    if v.to_string().len() > max_bytes { return bad("That text is too long"); }
    let out = node(v, 0, extra)?;
    if out["type"] != "doc" { return bad("Rich text must be a document"); }
    Ok(out)
}
fn attrs(v: Option<&Value>) -> Result<Option<Value>> {
    let Some(Value::Object(m)) = v else { return Ok(None) };
    let mut out = Map::new();
    for (k, v) in m {
        // Unknown attributes are dropped, not rejected: editors add bookkeeping ones freely.
        let scalar = !v.is_object() && (k == "colwidth" || !v.is_array());
        if !ATTRS.contains(&k.as_str()) || !scalar || v.is_null() { continue; }
        if matches!(k.as_str(), "href" | "src") && !v.as_str().is_some_and(safe_url) { return bad("Links must start with http://, https://, mailto: or tel:"); }
        if k == "color" && !v.as_str().is_some_and(|c| c.len() <= 32 && c.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '#' | '-' | '(' | ')' | ',' | ' ' | '.' | '%'))) { continue; }
        out.insert(k.clone(), v.clone());
    }
    Ok((!out.is_empty()).then_some(Value::Object(out)))
}
fn node(v: &Value, depth: usize, extra: &[&str]) -> Result<Value> {
    if depth > MAX_DEPTH { return bad("Rich text is nested too deeply"); }
    let ty = v.get("type").and_then(Value::as_str).ok_or_else(|| Error::Bad("Rich text node without a type".into()))?;
    if !NODES.contains(&ty) && !extra.contains(&ty) { return bad(format!("Rich text can't contain `{}`", ty.chars().take(40).collect::<String>())); }
    let mut out = json!({"type": ty});
    if ty == "text" {
        out["text"] = v.get("text").and_then(Value::as_str).filter(|s| !s.is_empty()).ok_or_else(|| Error::Bad("Empty text node".into()))?.into();
        if let Some(ms) = v.get("marks").and_then(Value::as_array) {
            let mut marks = vec![];
            for m in ms {
                let t = m.get("type").and_then(Value::as_str).filter(|t| MARKS.contains(t)).ok_or_else(|| Error::Bad("Unknown text formatting".into()))?;
                let mut mark = json!({"type": t});
                if let Some(a) = attrs(m.get("attrs"))? { mark["attrs"] = a; }
                if t == "link" && mark["attrs"]["href"].is_null() { continue; }
                marks.push(mark);
            }
            if !marks.is_empty() { out["marks"] = marks.into(); }
        }
        return Ok(out);
    }
    if let Some(a) = attrs(v.get("attrs"))? { out["attrs"] = a; }
    match v.get("content") {
        None | Some(Value::Null) => {}
        Some(Value::Array(c)) => out["content"] = c.iter().map(|n| node(n, depth + 1, extra)).collect::<Result<Vec<_>>>()?.into(),
        Some(_) => return bad("Rich text content must be a list"),
    }
    Ok(out)
}

pub fn from_text(s: &str) -> Value {
    json!({"type": "doc", "content": s.split('\n').map(|l| if l.is_empty() { json!({"type": "paragraph"}) } else { json!({"type": "paragraph", "content": [{"type": "text", "text": l}]}) }).collect::<Vec<_>>()})
}
/// Plain text for search, previews and email.
pub fn to_text(v: &Value) -> String {
    fn walk(v: &Value, out: &mut String) {
        match v.get("type").and_then(Value::as_str) {
            Some("text") => out.push_str(v["text"].as_str().unwrap_or("")),
            Some("mention") => { out.push('@'); out.push_str(v["attrs"]["label"].as_str().unwrap_or("")); }
            Some("emoji") => out.push_str(v["attrs"]["name"].as_str().unwrap_or("")),
            Some("hardBreak") => out.push('\n'),
            _ => {}
        }
        for c in v.get("content").and_then(Value::as_array).into_iter().flatten() { walk(c, out); }
        if matches!(v.get("type").and_then(Value::as_str), Some("paragraph" | "heading" | "codeBlock" | "tableRow")) { out.push('\n'); }
    }
    let mut s = String::new(); walk(v, &mut s); s.trim().to_string()
}
/// Every mention as (kind, id).
pub fn mentions(v: &Value) -> Vec<(String, String)> {
    let mut out = vec![];
    if v["type"] == "mention" && let Some(id) = v["attrs"]["id"].as_str() { out.push((v["attrs"]["kind"].as_str().unwrap_or("user").to_string(), id.to_string())); }
    for c in v.get("content").and_then(Value::as_array).into_iter().flatten() { out.extend(mentions(c)); }
    out
}
/// Docs allow any block the editor knows, so only their links are policed. Returns the first unsafe one.
pub fn unsafe_link(v: &Value) -> Option<String> {
    match v {
        Value::Array(a) => a.iter().find_map(unsafe_link),
        Value::Object(m) => m.iter().find_map(|(k, v)| match v { Value::String(s) if matches!(k.as_str(), "href" | "src" | "url") && !s.is_empty() && !safe_url(s) => Some(s.chars().take(80).collect()), v => unsafe_link(v) }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn links_cannot_carry_script() {
        for bad in ["javascript:alert(1)", " java\nscript:alert(1)", "JAVASCRIPT:x", "data:text/html,x", "//evil.test", "/\\evil.test", "vbscript:x", "file:///etc/passwd"] { assert!(!safe_url(bad), "{bad}"); }
        for ok in ["https://a.test", "mailto:a@b.co", "/boards/1", "tel:+1", "#x"] { assert!(safe_url(ok), "{ok}"); }
        let doc = |href: &str| json!({"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"x","marks":[{"type":"link","attrs":{"href":href,"onclick":"evil()"}}]}]}]});
        assert!(sanitize(&doc("javascript:1")).is_err());
        assert!(!sanitize(&doc("https://a.test")).unwrap().to_string().contains("onclick"));
    }
    #[test]
    fn only_known_nodes() {
        assert!(sanitize(&json!({"type":"doc","content":[{"type":"iframe"}]})).is_err());
        assert!(sanitize(&json!({"type":"paragraph"})).is_err());
        let mut deep = json!({"type":"paragraph"}); for _ in 0..40 { deep = json!({"type":"blockquote","content":[deep]}); }
        assert!(sanitize(&json!({"type":"doc","content":[deep]})).is_err());
        let d = json!({"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"Hi "},{"type":"mention","attrs":{"id":"u1","label":"Ada"}}]}]});
        assert_eq!(to_text(&sanitize(&d).unwrap()), "Hi @Ada"); assert_eq!(mentions(&d), [("user".into(), "u1".into())]);
        assert_eq!(to_text(&from_text("a\n\nb")), "a\n\nb");
        assert!(unsafe_link(&json!({"a":[{"attrs":{"src":"javascript:1"}}]})).is_some());
    }
}
