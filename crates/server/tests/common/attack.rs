//! What the attacks from outside and from inside share: something to steal, every route there is, and whether anything moved.
#![allow(dead_code)]
use crate::common::T;
use crate::kit;
use axum::http::{Method, StatusCode as S};
use futures::StreamExt;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use uuid::Uuid;

/// In every text the organisation under attack writes.
pub const MARK: &str = "zqsecret";
/// Never answers by itself (streams), or would end the attacker's own session or organisation in the middle.
pub const LEAVE: &[&str] = &["GET /events/stream", "GET /assistant/turns/{id}/stream", "POST /auth/logout", "POST /auth/switch-org", "DELETE /auth/sessions", "DELETE /org"];

/// A bit of everything, written through the API.
pub async fn fill(t: &T, mark: &str) {
    let n = |s: &str| format!("{mark} {s}"); let i = |v: &Value| v["id"].as_str().unwrap().to_string();
    let c = i(&t.post("/r/companies", json!({"name": n("client"), "website": format!("https://{mark}.example")})).await); let p = i(&t.post("/r/projects", json!({"name": n("project"), "company_id": c, "budget_amount": 7777})).await);
    let k = i(&t.post("/r/contacts", json!({"first_name": n("contact"), "company_id": c, "email": format!("{mark}@client.example")})).await); let day = t.get("/time/week").await["days"][0]["date"].clone(); let mut wrong = vec![];
    for (r, b) in [("deals", json!({"name": n("deal"), "company_id": c, "value": 10})), ("project_phases", json!({"project_id": p, "name": n("phase")})), ("risks", json!({"project_id": p, "title": n("risk")})), ("docs", json!({"title": n("doc")})), ("goals", json!({"name": n("goal")})), ("products", json!({"name": n("product")})), ("tags", json!({"name": n("tag")})), ("teams", json!({"name": n("team")})),
        ("time_entries", json!({"project_id": p, "date": day, "minutes": 60, "note": n("note")})), ("activities", json!({"kind": "note", "subject": n("activity"), "company_id": c})), ("saved_reports", json!({"name": n("report"), "type": "bar", "settings": {"query": {"source": "deals", "measure": {"agg": "sum", "field": "value"}}}})), ("client_orders", json!({"company_id": c, "number": n("order"), "amount": 500})), ("approval_rules", json!({"name": n("rule"), "company_id": c, "total_over": 100})), ("agreements", json!({"title": n("agreement"), "company_id": c}))] {
        let (s, v) = t.req(Method::POST, &format!("/r/{r}"), b).await; if !s.is_success() { wrong.push(format!("{r}: {s} {v}")); }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    let d = i(&t.post("/r/documents", json!({"kind": "quote", "title": n("quote"), "company_id": c, "contact_id": k})).await); t.post("/r/document_lines", json!({"document_id": d, "name": n("line"), "quantity": 1, "unit_price": 100})).await;
    let b = i(&t.post("/r/dashboards", json!({"name": n("dashboard")})).await); t.post("/r/widgets", json!({"dashboard_id": b, "type": "text", "title": n("widget"), "settings": {"text": n("words")}})).await;
    let w = i(&t.post("/r/workspaces", json!({"name": n("workspace")})).await); t.post("/r/folders", json!({"workspace_id": w, "name": n("folder")})).await;
    let b = kit::board(t, "main").await; let item = kit::item(t, &b, json!({"name": n("item")})).await; t.post("/updates", json!({"object_type": "item", "object_id": item, "body_text": n("comment")})).await;
}
/// One id of the organisation from each of its tables.
pub async fn ids(t: &T) -> BTreeMap<String, String> {
    let mut x = keystead_server::ctx::Tx::all_orgs(&t.app.pool).await.unwrap(); let mut out = BTreeMap::new();
    let tables: Vec<String> = sqlx::query_scalar("select c.relname::text from pg_class c join pg_attribute a on a.attrelid = c.oid and a.attname = 'org_id' join pg_attribute i on i.attrelid = c.oid and i.attname = 'id' and i.atttypid = 'uuid'::regtype where c.relnamespace = 'core'::regnamespace and c.relkind = 'r' order by 1").fetch_all(&mut *x).await.unwrap();
    for n in tables { if let Some(id) = sqlx::query_scalar::<_, Uuid>(&format!("select id from {n} where org_id = $1 order by id limit 1")).bind(t.org.parse::<Uuid>().unwrap()).fetch_optional(&mut *x).await.unwrap() { out.insert(n, id.to_string()); } }
    out
}
/// Everything the organisation has, in short, to see whether anything moved.
pub async fn state(t: &T) -> BTreeMap<String, String> {
    let mut x = keystead_server::ctx::Tx::all_orgs(&t.app.pool).await.unwrap(); let mut out = BTreeMap::new();
    let tables: Vec<String> = sqlx::query_scalar("select c.relname::text from pg_class c join pg_attribute a on a.attrelid = c.oid and a.attname = 'org_id' where c.relnamespace = 'core'::regnamespace and c.relkind = 'r' order by 1").fetch_all(&mut *x).await.unwrap();
    for n in tables { let v: String = sqlx::query_scalar(&format!("select count(*) || ' ' || coalesce(md5(string_agg(x::text, '|' order by x::text)), '') from {n} x where org_id = $1")).bind(t.org.parse::<Uuid>().unwrap()).fetch_one(&mut *x).await.unwrap(); out.insert(n, v); }
    out
}
pub fn put(path: &str, id: &str) -> String { path.split('/').map(|s| if s == "{resource}" || s == "{key}" || s == "{type}" { "companies" } else if s == "{source}" || s == "{external_id}" || s == "{slug}" || s == "{name}" || s == "{column}" { "name" } else if s == "{n}" || s == "{version}" { "1" } else if s.starts_with('{') { id } else { s }).collect::<Vec<_>>().join("/") }
pub fn takes(path: &str) -> bool { path.contains('{') }
/// Runs many requests at once. Answers: what was asked, the status, the body as text.
pub async fn all(t: &T, asks: Vec<(String, String, Value)>) -> Vec<(String, S, String)> {
    futures::stream::iter(asks).map(|(m, p, b)| async move {
        let r = tokio::time::timeout(std::time::Duration::from_secs(20), t.req(m.parse().unwrap(), &p, b)).await;
        match r { Ok((s, v)) => (format!("{m} {p}"), s, v.to_string()), Err(_) => (format!("{m} {p}"), S::GATEWAY_TIMEOUT, String::new()) }
    }).buffer_unordered(8).collect().await
}
pub fn routes() -> Vec<(String, String)> { let l = keystead_server::platform::openapi::operations(); assert!(l.len() > 400, "{}", l.len()); l.into_iter().filter(|(m, p)| !LEAVE.contains(&format!("{m} {p}").as_str())).collect() }
/// The same with a key instead of a session. What each call takes from the limit per minute is given back, or most of them would never arrive.
pub async fn with_key(t: &T, key: &str, asks: Vec<(String, String, Value)>) -> Vec<(String, S, String)> {
    let auth = format!("Bearer {key}");
    futures::stream::iter(asks).map(|(m, p, b)| { let auth = &auth; async move {
        t.app.limits.refund("api", &keystead_server::ctx::hash_token(&auth[7..])); let head = [("authorization", auth.as_str())]; let r = tokio::time::timeout(std::time::Duration::from_secs(20), kit::raw(t, m.parse().unwrap(), &p, &head, b)).await;
        match r { Ok((s, _, v)) => (format!("{m} {p}"), s, v.to_string()), Err(_) => (format!("{m} {p}"), S::GATEWAY_TIMEOUT, String::new()) }
    } }).buffer_unordered(8).collect().await
}
/// Every route with every id, reading or changing.
pub fn asks(known: &BTreeMap<String, String>, reading: bool) -> Vec<(String, String, Value)> {
    let mut out = vec![];
    for (m, p) in routes() { if (m == "GET") != reading { continue; } let b = if m == "GET" || m == "DELETE" { Value::Null } else { json!({}) };
        if !takes(&p) { out.push((m, p, b)); continue; } for id in known.values() { out.push((m.clone(), put(&p, id), b.clone())); } }
    for r in keystead_core::registry::REGISTRY.iter() { if reading { out.push(("GET".into(), format!("/r/{}?limit=100", r.key), Value::Null)); } let Some(id) = known.get(r.key) else { continue }; let at = format!("/r/{}/{id}", r.key);
        if reading { out.push(("GET".into(), at, Value::Null)); } else { out.push(("PATCH".into(), at.clone(), json!({"name": "taken", "title": "taken", "subject": "taken"}))); out.push(("DELETE".into(), at, Value::Null)); } }
    out
}
