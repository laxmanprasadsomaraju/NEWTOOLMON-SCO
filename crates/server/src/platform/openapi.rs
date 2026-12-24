//! OpenAPI 3.1, derived: resources come from the registry, everything else from the contract in `docs/API.md`.
use crate::ctx::App;
use axum::{Json, Router, routing::get};
use keystead_core::registry::{Kind, REGISTRY};
use serde_json::{Map, Value, json};
use std::sync::LazyLock;

pub fn routes() -> Router<App> { Router::new().route("/openapi.json", get(|| async { Json(DOC.clone()) })).route("/operations", get(find)) }

const CONTRACT: &str = include_str!("../../../../docs/API.md");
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
        row.insert("_labels".into(), json!({"type": "object", "additionalProperties": {"type": "string"}, "description": "Display names of referenced rows"}));
        let required: Vec<&str> = r.fields.iter().filter(|f| f.required && !f.readonly).map(|f| f.name).collect();
        schemas.insert(name.clone(), json!({"type": "object", "properties": row}));
        schemas.insert(format!("{name}Input"), json!({"type": "object", "properties": write, "description": format!("Required on create: {}", if required.is_empty() { "nothing".into() } else { required.join(", ") })}));
        let (one, input) = (json!({"$ref": format!("#/components/schemas/{name}")}), json!({"$ref": format!("#/components/schemas/{name}Input")}));
        let (base, tag) = (format!("/r/{}", r.key), r.label);
        tags.push(tag.into());
        let mut op = operation("GET", &base, tag, &format!("List {}", r.label.to_lowercase()));
        query(&mut op, "filter", json!({"type": "string"}), "JSON filter AST"); query(&mut op, "q", json!({"type": "string"}), "Text search"); query(&mut op, "sort", json!({"type": "string"}), "Comma-separated fields, - for descending");
        query(&mut op, "limit", json!({"type": "integer", "maximum": 1000, "default": 100}), "Page size"); query(&mut op, "offset", json!({"type": "integer", "default": 0}), "Rows to skip"); query(&mut op, "trashed", json!({"type": "boolean"}), "List deleted rows instead");
        ok(&mut op, "200", json!({"type": "object", "required": ["data", "total"], "properties": {"data": {"type": "array", "items": one}, "total": {"type": "integer"}}})); put(&mut paths, &base, "GET", op);
        let mut op = operation("POST", &base, tag, &format!("Create a {}", r.singular.replace('_', " "))); accepts(&mut op, json!({"allOf": [input], "required": required})); ok(&mut op, "201", one.clone()); put(&mut paths, &base, "POST", op);
        let item = format!("{base}/{{id}}");
        let mut op = operation("GET", &item, tag, "Get one"); ok(&mut op, "200", one.clone()); put(&mut paths, &item, "GET", op);
        let mut op = operation("PATCH", &item, tag, "Change some fields"); accepts(&mut op, input.clone()); ok(&mut op, "200", one.clone()); put(&mut paths, &item, "PATCH", op);
        let mut op = operation("DELETE", &item, tag, "Move to trash"); ok(&mut op, "204", Value::Null); put(&mut paths, &item, "DELETE", op);
        let restore = format!("{item}/restore");
        let mut op = operation("POST", &restore, tag, "Restore from trash"); ok(&mut op, "200", one.clone()); put(&mut paths, &restore, "POST", op);
        let bulk = format!("{base}/bulk");
        let mut op = operation("POST", &bulk, tag, "Create, update and delete in one transaction");
        accepts(&mut op, json!({"type": "object", "properties": {"create": {"type": "array", "items": input}, "update": {"type": "array", "items": {"allOf": [input], "required": ["id"], "properties": {"id": {"type": "string", "format": "uuid"}}}}, "delete": {"type": "array", "items": {"type": "string", "format": "uuid"}}}}));
        ok(&mut op, "200", json!({"type": "object"})); put(&mut paths, &bulk, "POST", op);
    }
    for o in parse(CONTRACT) {
        if o.path.starts_with("/r/") { continue; }
        let mut op = operation(&o.method, &o.path, &o.tag, &format!("{} {}", o.method, o.path));
        for q in &o.query { query(&mut op, q, json!({"type": "string"}), ""); }
        if let Some(b) = &o.body { accepts(&mut op, json!({"description": b})); }
        if o.path == "/files" && o.method == "POST" { op["requestBody"] = json!({"required": true, "content": {"multipart/form-data": {"schema": {"type": "object", "properties": {"file": {"type": "string", "format": "binary"}}}}}}); }
        ok(&mut op, "2XX", json!({}));
        let open = ["/public/", "/auth/register", "/auth/login", "/auth/forgot", "/auth/reset", "/auth/invite/", "/openapi.json", "/health"].iter().any(|p| o.path.starts_with(p));
        if open { op["security"] = json!([]); }
        if !tags.contains(&o.tag) { tags.push(o.tag.clone()); }
        put(&mut paths, &o.path, &o.method, op);
    }
    json!({
        "openapi": "3.1.0",
        "info": {"title": "Keystead API", "version": env!("CARGO_PKG_VERSION"), "license": {"name": "Apache-2.0", "identifier": "Apache-2.0"}, "description": "Work management, CRM, projects, time and finance on one data model."},
        "servers": [{"url": "/api/v1"}], "security": [{"bearer": []}, {"session": []}],
        "tags": tags.iter().map(|t| json!({"name": t})).collect::<Vec<_>>(), "paths": paths,
        "components": {
            "schemas": schemas,
            "responses": {"Error": {"description": "Something was wrong", "content": {"application/json": {"schema": {"type": "object", "required": ["error"], "properties": {"error": {"type": "object", "required": ["code", "message"], "properties": {"code": {"type": "string"}, "message": {"type": "string"}, "field": {"type": ["string", "null"]}}}}}}}}},
            "securitySchemes": {"bearer": {"type": "http", "scheme": "bearer"}, "session": {"type": "apiKey", "in": "cookie", "name": "ks_session", "description": "Writes also need the header x-keystead: 1"}}
        }
    })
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
}
