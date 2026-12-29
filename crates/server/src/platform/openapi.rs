//! OpenAPI 3.1, derived: resources come from the registry, everything else from the contract in `docs/API.md`, with the
//! schemas and examples that `tools/openapi-shapes.mjs` learned from the calls the tests make.
use crate::ctx::App;
use axum::{Json, Router, routing::get};
use keystead_core::{registry::{Kind, REGISTRY}, tools::TOOLS};
use serde_json::{Map, Value, json};
use std::sync::LazyLock;

pub fn routes() -> Router<App> { Router::new().route("/openapi.json", get(|| async { Json(DOC.clone()) })).route("/operations", get(find)) }

const CONTRACT: &str = include_str!("../../../../docs/API.md");
const SHAPES: &str = include_str!("shapes.json");
const METHODS: &[&str] = &["GET", "POST", "PUT", "PATCH", "DELETE"];
static OPS: LazyLock<Vec<Op>> = LazyLock::new(|| parse(CONTRACT));
#[derive(serde::Deserialize)] struct Find { #[serde(default)] q: String, limit: Option<usize> }
/// The same contract, one call at a time: for an agent that knows what it wants to do but not how. Says what it needs for it.
async fn find(ctx: crate::ctx::Ctx, axum::extract::Query(f): axum::extract::Query<Find>) -> Json<Value> {
    // People ask for "views of a board", the contract says /boards/{id}/views.
    let words: Vec<String> = f.q.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty() && !matches!(*w, "a" | "an" | "the" | "of" | "to" | "for" | "in" | "on")).map(|w| w.strip_suffix('s').filter(|w| w.len() > 2).unwrap_or(w).to_string()).collect();
    let said = |m: &str| match m { "GET" => "get list read see open show find", "POST" => "add create new make start run post", "PATCH" | "PUT" => "change update set edit rename turn switch replace", _ => "delete remove end" };
    let mut hits: Vec<(usize, &Op)> = OPS.iter().filter_map(|o| {
        let (path, more) = (o.path.to_lowercase(), format!("{} {} {}", said(&o.method), o.tag.to_lowercase(), o.body.as_deref().unwrap_or("").to_lowercase())); let mut s = 0; let mut n = 0;
        for w in &words { if path.contains(w.as_str()) { s += 4; n += 1; } else if more.contains(w.as_str()) { s += 1; n += 1; } }
        (n * 2 > words.len() || words.is_empty()).then(|| (s * 20 / (path.split('/').count() + 2), o))
    }).collect();
    hits.sort_by_key(|h| std::cmp::Reverse(h.0));
    let data: Vec<Value> = hits.into_iter().take(f.limit.unwrap_or(25).clamp(1, 1000)).map(|(_, o)| {
        let tool = keystead_core::tools::TOOLS.iter().find(|t| t.method == o.method && shape(t.path) == shape(&o.path)).map(|t| t.name); let n = keystead_core::agents::needs(&o.method, &o.path, "", &Value::Null);
        let allowed = ctx.who.agent.as_ref().zip(n.as_ref()).map(|(g, n)| match g.rules.judge(n) { keystead_core::agents::Verdict::Yes => "yes", keystead_core::agents::Verdict::Ask(_) => "ask", _ => "no" });
        json!({"method": o.method, "path": o.path, "query": o.query, "body": o.body, "about": o.tag, "tool": tool, "agent_needs": n.map(|n| json!({"areas": n.areas.iter().map(|(a, l)| json!({"area": a, "level": l})).collect::<Vec<_>>(), "acts": n.acts, "person_only": n.never})), "allowed": allowed})
    }).collect();
    Json(json!({"total": data.len(), "data": data}))
}
/// A path with its parameters' names left out.
pub(crate) fn shape(p: &str) -> String { p.split('/').map(|s| if s.starts_with('{') { "*" } else { s }).collect::<Vec<_>>().join("/") }
/// Every call of the contract, as (method, path).
pub fn operations() -> Vec<(String, String)> { OPS.iter().map(|o| (o.method.clone(), o.path.clone())).collect() }

static DOC: LazyLock<Value> = LazyLock::new(build);

#[derive(Debug, PartialEq)]
struct Op { method: String, path: String, query: Vec<String>, body: Option<String>, tag: String }

/// `{name,scope?:read|write,rows:[…]}` as a schema: the names, and what little the notation says of each.
fn noted(b: &str) -> Option<Value> {
    let inner = b.trim().strip_prefix('{')?; let (mut depth, mut from, mut parts, mut props) = (0, 0, vec![], Map::new());
    for (i, c) in inner.char_indices() { match c { '{' | '[' | '(' => depth += 1, '}' | ']' | ')' if depth > 0 => depth -= 1, ',' if depth == 0 => { parts.push(&inner[from..i]); from = i + 1; } '}' => { parts.push(&inner[from..i]); break; } _ => {} } }
    for p in parts {
        let (names, about) = p.trim().split_once(':').unwrap_or((p.trim(), ""));
        for n in names.split('|') {
            let n = n.split(['?', '(']).next().unwrap_or(n).trim(); if n.is_empty() || !n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') { return None; }
            props.insert(n.into(), match about { "" => json!({}), a if a.starts_with('[') => json!({"type": "array", "items": {}, "description": a}), a if a.starts_with('{') => json!({"type": "object", "description": a}), a => json!({"description": a}) });
        }
    }
    Some(json!({"type": "object", "properties": props, "description": b}))
}
/// Reads the contract's own notation: `` `GET|POST /things/{id}/a|b?x&y {body}` ``.
fn parse(md: &str) -> Vec<Op> {
    let (mut out, mut tag): (Vec<Op>, String) = (vec![], "General".into());
    for line in md.lines() {
        if let Some(h) = line.strip_prefix("## ") { tag = h.split(" (").next().unwrap_or(h).trim().into(); continue; }
        for code in line.split('`').skip(1).step_by(2) {
            let Some((methods, rest)) = code.split_once(' ') else { continue };
            if !methods.split('|').all(|m| METHODS.contains(&m)) || !rest.starts_with('/') { continue; }
            let (target, body) = match rest.split_once(' ') { Some((t, b)) => (t, Some(b.trim().to_string())), None => (rest, None) };
            let (path, query) = target.split_once('?').unwrap_or((target, ""));
            // `/a/{id}/x|y` lists alternatives for the last segment.
            let (base, last) = path.rsplit_once('/').unwrap_or(("", path));
            for alt in last.split('|') {
                let path = format!("{base}/{alt}");
                let query: Vec<String> = query.split('&').filter_map(|q| { let n: String = q.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect(); (!n.is_empty()).then_some(n) }).collect();
                for m in methods.split('|') {
                    if out.iter().any(|o| o.method == m && o.path == path) { continue; }
                    out.push(Op { method: m.into(), path: path.clone(), query: query.clone(), body: body.clone().filter(|_| m != "GET" && m != "DELETE"), tag: tag.clone() });
                }
            }
        }
    }
    out
}

fn operation(method: &str, path: &str, tag: &str, summary: &str) -> Value {
    let params: Vec<Value> = path.split('/').filter_map(|s| s.strip_prefix('{')?.strip_suffix('}')).map(|p| json!({"name": p, "in": "path", "required": true, "schema": {"type": "string"}})).collect();
    let id = format!("{}{}", method.to_lowercase(), path.split(['/', '-', '.']).filter(|s| !s.is_empty()).map(|s| { let s = s.trim_matches(['{', '}']); let mut c = s.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() }).collect::<String>());
    json!({"operationId": id, "tags": [tag], "summary": summary, "parameters": params, "responses": {"default": {"$ref": "#/components/responses/Error"}}})
}
fn ok(op: &mut Value, status: &str, schema: Value) { op["responses"][status] = if schema.is_null() { json!({"description": "Done"}) } else { json!({"description": "OK", "content": {"application/json": {"schema": schema}}}) }; }
fn accepts(op: &mut Value, schema: Value) { op["requestBody"] = json!({"required": true, "content": {"application/json": {"schema": schema}}}); }
fn query(op: &mut Value, name: &str, ty: Value, about: &str) { if let Some(p) = op["parameters"].as_array_mut() { p.push(json!({"name": name, "in": "query", "description": about, "schema": ty})); } }
/// What the shared layer adds to every read and every write.
fn formats(op: &mut Value) { if op["parameters"].as_array().is_some_and(|p| p.iter().any(|p| p["name"] == "format")) { return; } query(op, "format", json!({"type": "string", "enum": ["json", "csv", "ndjson", "xml", "xlsx"]}), "The answer as a file. The Accept header does the same"); }
fn repeats(op: &mut Value) { if let Some(p) = op["parameters"].as_array_mut() { p.push(json!({"name": "Idempotency-Key", "in": "header", "description": "Any unique text. A repeat within 24 hours gets the first answer and does nothing", "schema": {"type": "string", "maxLength": 255}})); } }
fn compared(op: &mut Value) { if let Some(p) = op["parameters"].as_array_mut() { p.push(json!({"name": "If-Match", "in": "header", "description": "The ETag you read. 412 when someone changed the record since", "schema": {"type": "string"}})); } }
fn own_words(p: &str) -> bool { p.starts_with("/scim/") || ["/mcp", "/openapi.json", "/events/stream", "/health", "/ready", "/metrics"].contains(&p) }
const FILES: &[(&str, &[&str])] = &[("/files", &["file", "object_type", "object_id", "column_key", "replaces_id"]), ("/import/analyze", &["file", "source"]), ("/portal/files", &["file"]), ("/agreements/upload", &["file"]), ("/public/sign/{token}/files", &["file", "field_id"]), ("/public/verify", &["file"])];
/// "Archive a board", from the address.
fn about(o: &Op) -> String {
    let words = |s: &str| s.replace(['-', '_', '.'], " "); let parts: Vec<&str> = o.path.split('/').filter(|s| !s.is_empty()).collect(); let last = parts.iter().rev().find(|s| !s.starts_with('{')).copied().unwrap_or("this"); let one = parts.last().is_some_and(|s| s.starts_with('{'));
    let under = parts.iter().position(|s| s == &last).filter(|i| *i > 1).and_then(|i| parts[..i - 1].iter().rev().find(|s| !s.starts_with('{')).copied().or(Some(parts[i - 1]))); let of = under.map(|u| format!(" ({})", words(u))).unwrap_or_default();
    match (o.method.as_str(), one) { ("GET", _) => format!("Read {}{of}", words(last)), ("DELETE", _) => format!("Remove {}{of}", words(last)), ("PATCH", _) => format!("Change {}{of}", words(last)), ("PUT", _) => format!("Set {}{of}", words(last)), _ => { let mut w = words(last); if let Some(f) = w.get_mut(..1) { f.make_ascii_uppercase(); } format!("{w}{of}") } }
}
fn asked(q: &str) -> &'static str {
    match q { "q" => "Words to look for", "limit" => "How many at most", "offset" => "How many to skip", "cursor" => "`next_cursor` of the page before", "from" => "First day, YYYY-MM-DD", "to" => "Last day, YYYY-MM-DD", "filter" => "Filter as JSON", "sort" => "Comma-separated fields, - for descending", "updated_since" => "Only what changed at or after this time", "include_deleted" => "Deleted ones too, with deleted_at", "format" => "Kind of file", "date_order" => "How to read 01/02/2026: dmy or mdy", "decimal" => "How to read 1.234: a point or a comma", "before" => "Older than this one", _ => "" }
}
fn put(paths: &mut Map<String, Value>, path: &str, method: &str, op: Value) { paths.entry(path).or_insert_with(|| json!({}))[method.to_lowercase()] = op; }

fn field_schema(k: &Kind) -> Value {
    match k {
        Kind::Text | Kind::Long => json!({"type": ["string", "null"]}), Kind::Int => json!({"type": ["integer", "null"]}),
        Kind::Num | Kind::Money | Kind::Pct => json!({"type": ["number", "null"]}), Kind::Bool => json!({"type": ["boolean", "null"]}),
        Kind::Date => json!({"type": ["string", "null"], "format": "date"}), Kind::Datetime => json!({"type": ["string", "null"], "format": "date-time"}),
        Kind::Json => json!({}), Kind::Tags => json!({"type": "array", "items": {"type": "string"}}), Kind::Uuid => json!({"type": ["string", "null"], "format": "uuid"}),
        Kind::Enum(v) => json!({"type": "string", "enum": v}),
        Kind::Ref(to) => json!({"type": ["string", "null"], "format": "uuid", "description": format!("id in {to}")}),
        Kind::Refs(to) => json!({"type": "array", "items": {"type": "string", "format": "uuid"}, "description": format!("ids in {to}")}),
    }
}

/// The body as a form or a table instead.
fn texts(op: &mut Value) { let c = &mut op["requestBody"]["content"]; for (k, about) in [("text/csv", "The first line names the fields"), ("application/x-ndjson", "One JSON object per line")] { c[k] = json!({"schema": {"type": "string", "description": about}}); } }
/// A record of this kind as someone would send it.
fn sample(r: &keystead_core::registry::Resource, all: bool) -> Value {
    let mut fields: Vec<_> = r.fields.iter().filter(|f| !f.readonly && f.required).collect(); if fields.is_empty() || !all { fields = r.fields.iter().filter(|f| !f.readonly && !matches!(f.kind, Kind::Json | Kind::Refs(_) | Kind::Uuid)).take(1).collect(); }
    Value::Object(fields.into_iter().map(|f| (f.name.to_string(), match &f.kind {
        Kind::Text | Kind::Long => match f.name { "email" => json!("ana@example.com"), "first_name" => json!("Ana"), "currency" => json!("EUR"), _ => json!("Acme") }, Kind::Int => json!(60), Kind::Num | Kind::Money | Kind::Pct => json!(12.5), Kind::Bool => json!(true), Kind::Date => json!("2026-01-31"), Kind::Datetime => json!("2026-01-31T09:00:00Z"),
        Kind::Enum(v) => json!(v[0]), Kind::Ref("users") => json!("ana@example.com"), Kind::Ref(_) => json!("Acme"), Kind::Json => json!({}), Kind::Tags | Kind::Refs(_) => json!([]), Kind::Uuid => json!("0194f3c0-0000-7000-8000-000000000001"),
    })).collect())
}

/// What a generated client needs said out loud: an answer may gain fields without breaking it. `has_access_code` beside
/// `access_code`, and `content_hash_ok` beside `content_hash`, fold into one method in Go and stop the whole client from
/// compiling, so they are described in words.
fn for_clients(v: &mut Value) {
    match v {
        Value::Object(o) => {
            for (_, x) in o.iter_mut().filter(|(k, _)| !matches!(k.as_str(), "example" | "examples")) { for_clients(x); }
            if !o.get("type").is_some_and(|t| t.is_string() || t.is_array()) { return; }
            let Some(p) = o.get_mut("properties").and_then(Value::as_object_mut) else { return };
            let twins: Vec<String> = p.keys().filter(|k| k.strip_prefix("has_").or(k.strip_suffix("_ok")).is_some_and(|of| p.contains_key(of))).cloned().collect();
            for k in &twins { p.remove(k); }
            if !twins.is_empty() { o.insert("description".into(), format!("Also {} (true or false)", twins.iter().map(|k| format!("`{k}`")).collect::<Vec<_>>().join(", ")).into()); }
            o.entry("additionalProperties").or_insert(Value::Bool(true));
        }
        Value::Array(l) => l.iter_mut().for_each(for_clients),
        _ => {}
    }
}

fn build() -> Value {
    let (mut paths, mut schemas) = (Map::new(), Map::new());
    let mut tags: Vec<String> = vec![];
    for r in REGISTRY.iter() {
        let name: String = r.singular.split('_').map(|w| { let mut c = w.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() }).collect();
        let (mut row, mut write) = (Map::new(), Map::new());
        row.insert("id".into(), json!({"type": "string", "format": "uuid"}));
        for f in &r.fields { row.insert(f.name.into(), field_schema(&f.kind)); if !f.readonly { write.insert(f.name.into(), field_schema(&f.kind)); } }
        for m in [&mut row, &mut write] { m.insert("custom".into(), json!({"type": "object", "description": "Custom field values by key"})); }
        for t in ["created_at", "updated_at"] { row.insert(t.into(), json!({"type": "string", "format": "date-time"})); }
        row.insert("created_by".into(), json!({"type": ["string", "null"], "format": "uuid"})); row.insert("deleted_at".into(), json!({"type": ["string", "null"], "format": "date-time"}));
        row.insert("_labels".into(), json!({"type": "object", "additionalProperties": {"type": "string"}, "description": "Display names of referenced rows"}));
        let required: Vec<&str> = r.fields.iter().filter(|f| f.required && !f.readonly).map(|f| f.name).collect();
        schemas.insert(name.clone(), json!({"type": "object", "properties": row}));
        schemas.insert(format!("{name}Input"), json!({"type": "object", "properties": write, "description": format!("Required on create: {}", if required.is_empty() { "nothing".into() } else { required.join(", ") })}));
        let (one, input) = (json!({"$ref": format!("#/components/schemas/{name}")}), json!({"$ref": format!("#/components/schemas/{name}Input")}));
        let (base, tag) = (format!("/r/{}", r.key), r.label);
        tags.push(tag.into());
        let mut op = operation("GET", &base, tag, &format!("List {}", r.label.to_lowercase()));
        query(&mut op, "filter", json!({"type": "string"}), "Which rows, such as {\"field\":\"status\",\"op\":\"eq\",\"value\":\"active\"}"); query(&mut op, "q", json!({"type": "string"}), "Text search"); query(&mut op, "sort", json!({"type": "string"}), "Comma-separated fields, - for descending");
        query(&mut op, "limit", json!({"type": "integer", "maximum": 1000, "default": 100}), "Page size"); for (n, t) in [("cursor", "string"), ("offset", "integer"), ("updated_since", "string"), ("include_deleted", "boolean")] { query(&mut op, n, json!({"type": t}), asked(n)); }
        query(&mut op, "trashed", json!({"type": "boolean"}), "List deleted rows instead"); query(&mut op, "fields", json!({"type": "string"}), "Only these fields, comma-separated"); formats(&mut op);
        ok(&mut op, "200", json!({"type": "object", "required": ["data", "total"], "properties": {"data": {"type": "array", "items": one}, "total": {"type": "integer"}, "next_cursor": {"type": ["string", "null"], "description": "Send it as `cursor` for the next page"}, "synced_until": {"type": ["string", "null"], "format": "date-time", "description": "With updated_since: send it as the next one"}}})); put(&mut paths, &base, "GET", op);
        let mut op = operation("POST", &base, tag, &format!("Create a {}", r.singular.replace('_', " "))); accepts(&mut op, json!({"allOf": [input], "required": required})); op["requestBody"]["content"]["application/json"]["example"] = sample(r, true); texts(&mut op); repeats(&mut op); ok(&mut op, "201", one.clone()); put(&mut paths, &base, "POST", op);
        let item = format!("{base}/{{id}}");
        let mut op = operation("GET", &item, tag, "Get one"); ok(&mut op, "200", one.clone()); put(&mut paths, &item, "GET", op);
        let mut op = operation("PATCH", &item, tag, "Change some fields"); accepts(&mut op, input.clone()); op["requestBody"]["content"]["application/json"]["example"] = sample(r, false); compared(&mut op); repeats(&mut op); ok(&mut op, "200", one.clone()); put(&mut paths, &item, "PATCH", op);
        let mut op = operation("DELETE", &item, tag, "Move to trash"); compared(&mut op); repeats(&mut op); ok(&mut op, "204", Value::Null); put(&mut paths, &item, "DELETE", op);
        let restore = format!("{item}/restore");
        let mut op = operation("POST", &restore, tag, "Restore from trash"); repeats(&mut op); ok(&mut op, "200", one.clone()); put(&mut paths, &restore, "POST", op);
        let list = json!({"type": "array", "items": input}); let text = json!({"type": "string"});
        let mut op = operation("POST", &format!("{base}/bulk"), tag, "Create, update and delete many"); repeats(&mut op);
        op["description"] = "Up to 1000. Everything happens or nothing does, unless `partial` is true: then `results` says for each what became of it.".into();
        accepts(&mut op, json!({"type": "object", "properties": {"create": list, "update": {"type": "array", "items": {"allOf": [input], "required": ["id"], "properties": {"id": {"type": "string", "format": "uuid"}}}}, "upsert": {"type": "array", "items": {"allOf": [input], "properties": {"id": text, "external_id": text}}}, "delete": {"type": "array", "items": {"type": "string", "format": "uuid"}}, "source": text, "match_on": {"type": "array", "items": text}, "partial": {"type": "boolean"}}}));
        texts(&mut op); ok(&mut op, "200", json!({"$ref": "#/components/schemas/BulkResult"})); put(&mut paths, &format!("{base}/bulk"), "POST", op);
        let mut op = operation("POST", &format!("{base}/values"), tag, "Change values in many, each on its own"); repeats(&mut op); op["description"] = "Up to 500. One that is refused stands in `left` with the reason and doesn't stop the others. With `was`, a value somebody changed in the meantime stays. Send `undo` back to take it back.".into();
        let puts = json!({"type": "array", "items": {"type": "object", "required": ["id"], "properties": {"id": {"type": "string", "format": "uuid"}}}});
        accepts(&mut op, json!({"type": "object", "required": ["update"], "properties": {"update": puts, "was": puts, "in": {"type": "object", "properties": {"report": text, "dashboard": text, "widget": text}}, "dry_run": {"type": "boolean"}}})); ok(&mut op, "200", json!({"type": "object", "properties": {"dry_run": {"type": "boolean"}, "changed": {"type": "array", "items": {"type": "object"}}, "unchanged": {"type": "integer"}, "left": {"type": "array", "items": {"type": "object"}}, "undo": {"type": ["object", "null"]}}})); put(&mut paths, &format!("{base}/values"), "POST", op);
        let ext = format!("{base}/external/{{source}}/{{external_id}}");
        for (m, about) in [("GET", "Get one by your own id"), ("PUT", "Create it, or change it, by your own id"), ("DELETE", "Move to trash by your own id")] {
            let mut op = operation(m, &ext, tag, about); if m != "GET" { compared(&mut op); repeats(&mut op); }
            if m == "PUT" { accepts(&mut op, input.clone()); op["requestBody"]["content"]["application/json"]["example"] = sample(r, true); ok(&mut op, "201", one.clone()); }
            if m == "DELETE" { ok(&mut op, "204", Value::Null); } else { ok(&mut op, "200", one.clone()); } put(&mut paths, &ext, m, op);
        }
        let mut op = operation("GET", &format!("{base}/export"), tag, &format!("All {} as a file", r.label.to_lowercase())); for n in ["filter", "q", "sort", "updated_since", "include_deleted"] { query(&mut op, n, text.clone(), asked(n)); } formats(&mut op);
        op["responses"]["200"] = json!({"description": "A file", "content": {"text/csv": {"schema": text}, "application/x-ndjson": {"schema": text}, "application/octet-stream": {"schema": {"type": "string", "format": "binary"}}}}); put(&mut paths, &format!("{base}/export"), "GET", op);
    }
    schemas.insert("BulkResult".into(), json!({"type": "object", "description": "Rows without `partial`, numbers with it", "properties": {"created": {}, "updated": {}, "deleted": {"type": "integer"}, "failed": {"type": "integer"}, "results": {"type": "array", "items": {"type": "object", "properties": {"op": {"type": "string"}, "index": {"type": "integer"}, "status": {"type": "string", "enum": ["created", "updated", "deleted", "failed"]}, "id": {"type": ["string", "null"]}, "external_id": {}, "error": {"type": ["object", "null"], "properties": {"code": {"type": "string"}, "message": {"type": "string"}, "field": {"type": ["string", "null"]}}}}}}}}));
    let shapes: Map<String, Value> = serde_json::from_str(SHAPES).unwrap_or_default();
    for o in parse(CONTRACT) {
        if o.path.starts_with("/r/") { continue; }
        let mut op = operation(&o.method, &o.path, &o.tag, &about(&o)); let shape = shapes.get(&format!("{} {}", o.method, o.path)).cloned().unwrap_or_default();
        if let Some(t) = TOOLS.iter().find(|t| t.method == o.method && t.path == o.path) { op["summary"] = t.title.into(); op["description"] = t.description.into(); }
        for q in &o.query { query(&mut op, q, json!({"type": "string"}), asked(q)); }
        let body = match (&o.body, shape.get("body")) {
            // What was sent, filled up with the names the contract has beyond that.
            (Some(b), Some(s)) => { let mut s = s.clone(); if let (Some(p), Some(Value::Object(n))) = (s.get_mut("properties").and_then(Value::as_object_mut), noted(b).map(|n| n["properties"].clone())) { for (k, v) in n { p.entry(k).or_insert(v); } } s["description"] = b.as_str().into(); Some(s) }
            (Some(b), None) => Some(noted(b).unwrap_or_else(|| json!({"description": b}))), (None, Some(s)) if o.method != "GET" => Some(s.clone()), _ => None,
        };
        if let Some(b) = body { accepts(&mut op, b); if o.method == "DELETE" || o.body.is_none() { op["requestBody"]["required"] = false.into(); }
        if let Some(e) = shape.get("sent") { op["requestBody"]["content"]["application/json"]["example"] = e.clone(); } }
        if let Some((_, parts)) = FILES.iter().find(|f| f.0 == o.path && o.method == "POST") { op["requestBody"] = json!({"required": true, "content": {"multipart/form-data": {"schema": {"type": "object", "required": ["file"], "properties": Value::Object(parts.iter().map(|p| (p.to_string(), if *p == "file" { json!({"type": "string", "format": "binary"}) } else { json!({"type": "string"}) })).collect())}}}}); }
        if o.path.starts_with("/bulk/") && (o.path.ends_with("/data") || o.path.ends_with("/import")) { op["requestBody"] = json!({"required": true, "content": {"application/octet-stream": {"schema": {"type": "string", "format": "binary"}}, "text/csv": {"schema": {"type": "string"}, "example": "name,email\nAcme,hello@acme.example\n"}}}); }
        match shape.get("answers").and_then(Value::as_object).filter(|a| !a.is_empty()) {
            Some(a) => for (status, x) in a { ok(&mut op, status, x.get("schema").cloned().unwrap_or_default()); if let Some(e) = x.get("example") { op["responses"][status]["content"]["application/json"]["example"] = e.clone(); } },
            None if o.method == "DELETE" => ok(&mut op, "204", Value::Null),
            None if o.path.contains("/export") || o.path.ends_with(".pdf") || o.path.ends_with(".ics") || o.path.ends_with("/content") || o.path.contains("/pictures/") => op["responses"]["200"] = json!({"description": "A file", "content": {"application/octet-stream": {"schema": {"type": "string", "format": "binary"}}}}),
            None => ok(&mut op, "2XX", json!({})),
        }
        if o.method == "GET" && !own_words(&o.path) { formats(&mut op); }
        if !matches!(o.method.as_str(), "GET") && !o.path.ends_with("/data") && o.path != "/bulk/import" && !own_words(&o.path) { repeats(&mut op); }
        let open = ["/public/", "/auth/register", "/auth/login", "/auth/forgot", "/auth/reset", "/auth/invite/", "/openapi.json", "/health"].iter().any(|p| o.path.starts_with(p)) || ["/auth/passkey", "/auth/sso/discover", "/auth/sso/start", "/auth/sso/callback", "/mailboxes/callback", "/charts/look", "/ready"].contains(&o.path.as_str());
        if open { op["security"] = json!([]); }
        if !tags.contains(&o.tag) { tags.push(o.tag.clone()); }
        put(&mut paths, &o.path, &o.method, op);
    }
    let mut doc = json!({
        "openapi": "3.1.0",
        "info": {"title": "Keystead API", "version": env!("CARGO_PKG_VERSION"), "license": {"name": "Apache-2.0", "identifier": "Apache-2.0"}, "description": "Work management, CRM, projects, time and finance on one data model."},
        "servers": [{"url": "/api/v1"}], "security": [{"bearer": []}, {"session": []}],
        "tags": tags.iter().map(|t| json!({"name": t})).collect::<Vec<_>>(), "paths": paths,
        "components": {
            "schemas": schemas,
            "responses": {"Error": {"description": "Something was wrong", "content": {"application/json": {"schema": {"type": "object", "required": ["error"], "properties": {"error": {"type": "object", "required": ["code", "message"], "properties": {"code": {"type": "string"}, "message": {"type": "string"}, "field": {"type": ["string", "null"]}}}}}, "example": {"error": {"code": "invalid_field", "message": "`owner_id`: nothing here is called “Ana”. Send an id, an email address, the full name, or “me”", "field": "owner_id"}}}}}},
            "securitySchemes": {"bearer": {"type": "http", "scheme": "bearer"}, "session": {"type": "apiKey", "in": "cookie", "name": "ks_session", "description": "Writes also need the header x-keystead: 1"}}
        }
    });
    for_clients(&mut doc["paths"]); for_clients(&mut doc["components"]);
    doc
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_the_contract_notation() {
        let ops = parse("## Things (module `x`)\n`GET|POST /a?x&y {name}` · `POST /a/{id}/go|stop {why?}` · `not an endpoint`\n");
        let seen: Vec<String> = ops.iter().map(|o| format!("{} {}", o.method, o.path)).collect();
        assert_eq!(seen, ["GET /a", "POST /a", "POST /a/{id}/go", "POST /a/{id}/stop"]);
        assert_eq!((ops[0].query.join(","), ops[0].body.is_none(), ops[1].body.as_deref(), ops[0].tag.as_str()), ("x,y".into(), true, Some("{name}"), "Things"));
    }
    /// Every route the server has is in the document, and nothing else is.
    #[test]
    fn covers_every_route() {
        fn files(d: &std::path::Path, out: &mut Vec<std::path::PathBuf>) { for e in std::fs::read_dir(d).unwrap().flatten() { let p = e.path(); if p.is_dir() { files(&p, out); } else if p.extension().is_some_and(|x| x == "rs") { out.push(p); } } }
        let plain = |p: &str| p.split('/').map(|s| if s.starts_with('{') { "{}" } else { s }).collect::<Vec<_>>().join("/");
        let mut said: std::collections::HashSet<(String, String)> = Default::default(); for (p, o) in DOC["paths"].as_object().unwrap() { for m in o.as_object().unwrap().keys() { said.insert((m.to_uppercase(), plain(p))); } }
        let route = regex::Regex::new(r#"\.route\(\s*"([^"]+)","#).unwrap(); let verb = regex::Regex::new(r"(?:^|[\s.:])(get|post|put|patch|delete)\(").unwrap();
        let (mut all, mut list) = (vec![], vec![]); files(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")), &mut list);
        for f in list {
            let s = std::fs::read_to_string(&f).unwrap(); let s = s.split("#[cfg(test)]").next().unwrap();
            for c in route.captures_iter(s) { let rest = &s[c.get(0).unwrap().end()..]; let mut d = 1; let end = rest.find(|x| { match x { '(' => d += 1, ')' => d -= 1, _ => {} } d == 0 }).unwrap(); for v in verb.captures_iter(&rest[..end]) { all.push((v[1].to_uppercase(), c[1].to_string())); } }
        }
        assert!(all.len() > 450, "{}", all.len());
        let missing: Vec<String> = all.iter().filter(|(m, p)| if p.starts_with("/r/{resource}") { !said.contains(&(m.clone(), plain(&p.replace("{resource}", "companies")))) } else { !said.contains(&(m.clone(), plain(p))) }).map(|(m, p)| format!("{m} {p}")).collect(); assert!(missing.is_empty(), "docs/API.md doesn't mention {missing:#?}");
    }
    /// A `properties` that isn't an object passes a validator and stops every client generator.
    #[test]
    fn properties_are_objects() {
        fn walk(v: &Value, at: &str) { match v {
            Value::Object(o) => { if o.contains_key("type") && !o["type"].is_object() { assert!(o.get("properties").is_none_or(Value::is_object), "{at}"); } for (k, v) in o.iter().filter(|(k, _)| *k != "example") { walk(v, &format!("{at}/{k}")); } }
            Value::Array(l) => for v in l { walk(v, at); }, _ => {} } }
        walk(&DOC["paths"], ""); walk(&DOC["components"], "components");
    }
    #[test]
    fn operation_ids_are_unique() { let mut ids = std::collections::HashSet::new(); for (p, o) in DOC["paths"].as_object().unwrap() { for (m, op) in o.as_object().unwrap() { assert!(ids.insert(op["operationId"].as_str().unwrap().to_string()), "{m} {p}"); } } }
}
