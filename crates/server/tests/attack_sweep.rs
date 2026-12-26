//! Tries every route there is as somebody who has no business there, so that a route added tomorrow is tried too.
//! What is looked for: an answer without signing in, a word or an id of another organisation in an answer, a change to its data, and a crash.
mod common;
mod kit;
use axum::http::{Method, StatusCode as S};
use common::{T, boot};
use futures::StreamExt;
use keystead_core::registry::{Kind, REGISTRY};
use kit::join;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

/// In every text the organisation under attack writes.
const MARK: &str = "zqsecret";
/// Never answers by itself (streams), or would end the attacker's own session or organisation in the middle.
const LEAVE: &[&str] = &["GET /events/stream", "GET /assistant/turns/{id}/stream", "POST /auth/logout", "POST /auth/switch-org", "DELETE /auth/sessions", "DELETE /org"];

/// A bit of everything, written through the API.
async fn fill(t: &T, mark: &str) {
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
async fn ids(t: &T) -> BTreeMap<String, String> {
    let mut x = keystead_server::ctx::Tx::all_orgs(&t.app.pool).await.unwrap(); let mut out = BTreeMap::new();
    let tables: Vec<String> = sqlx::query_scalar("select c.relname::text from pg_class c join pg_attribute a on a.attrelid = c.oid and a.attname = 'org_id' join pg_attribute i on i.attrelid = c.oid and i.attname = 'id' and i.atttypid = 'uuid'::regtype where c.relnamespace = 'core'::regnamespace and c.relkind = 'r' order by 1").fetch_all(&mut *x).await.unwrap();
    for n in tables { if let Some(id) = sqlx::query_scalar::<_, Uuid>(&format!("select id from {n} where org_id = $1 order by id limit 1")).bind(t.org.parse::<Uuid>().unwrap()).fetch_optional(&mut *x).await.unwrap() { out.insert(n, id.to_string()); } }
    out
}
/// Everything the organisation has, in short, to see whether anything moved.
async fn state(t: &T) -> BTreeMap<String, String> {
    let mut x = keystead_server::ctx::Tx::all_orgs(&t.app.pool).await.unwrap(); let mut out = BTreeMap::new();
    let tables: Vec<String> = sqlx::query_scalar("select c.relname::text from pg_class c join pg_attribute a on a.attrelid = c.oid and a.attname = 'org_id' where c.relnamespace = 'core'::regnamespace and c.relkind = 'r' order by 1").fetch_all(&mut *x).await.unwrap();
    for n in tables { let v: String = sqlx::query_scalar(&format!("select count(*) || ' ' || coalesce(md5(string_agg(x::text, '|' order by x::text)), '') from {n} x where org_id = $1")).bind(t.org.parse::<Uuid>().unwrap()).fetch_one(&mut *x).await.unwrap(); out.insert(n, v); }
    out
}
fn put(path: &str, id: &str) -> String { path.split('/').map(|s| if s == "{resource}" || s == "{key}" || s == "{type}" { "companies" } else if s == "{source}" || s == "{external_id}" || s == "{slug}" || s == "{name}" || s == "{column}" { "name" } else if s == "{n}" || s == "{version}" { "1" } else if s.starts_with('{') { id } else { s }).collect::<Vec<_>>().join("/") }
fn takes(path: &str) -> bool { path.contains('{') }
/// Runs many requests at once. Answers: what was asked, the status, the body as text.
async fn all(t: &T, asks: Vec<(String, String, Value)>) -> Vec<(String, S, String)> {
    futures::stream::iter(asks).map(|(m, p, b)| async move {
        let r = tokio::time::timeout(std::time::Duration::from_secs(20), t.req(m.parse().unwrap(), &p, b)).await;
        match r { Ok((s, v)) => (format!("{m} {p}"), s, v.to_string()), Err(_) => (format!("{m} {p}"), S::GATEWAY_TIMEOUT, String::new()) }
    }).buffer_unordered(8).collect().await
}
fn routes() -> Vec<(String, String)> { let l = keystead_server::platform::openapi::operations(); assert!(l.len() > 400, "{}", l.len()); l.into_iter().filter(|(m, p)| !LEAVE.contains(&format!("{m} {p}").as_str())).collect() }

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn nothing_opens_without_signing_in() {
    let t = boot().await; fill(&t, MARK).await; let known = ids(&t).await; let before = state(&t).await; let mut nobody = t.fork(); nobody.cookie = String::new();
    let doc = t.get("/openapi.json").await; let open = |m: &str, p: &str| doc["paths"][p][m.to_lowercase()]["security"] == json!([]);
    let some = known["projects"].clone();
    let asks: Vec<_> = routes().into_iter().filter(|(m, p)| !open(m, p) && p != "/metrics").map(|(m, p)| { let b = if m == "GET" || m == "DELETE" { Value::Null } else { json!({}) }; (m, put(&p, &some), b) }).collect(); let n = asks.len();
    // Has a token of its own, and says it isn't there while none is set.
    assert_eq!(nobody.req(Method::GET, "/metrics", Value::Null).await.0, S::NOT_FOUND);
    let bad: Vec<String> = all(&nobody, asks).await.into_iter().filter(|(_, s, _)| *s != S::UNAUTHORIZED).map(|(a, s, b)| format!("{a} → {s} {}", b.chars().take(160).collect::<String>())).collect();
    assert!(bad.is_empty(), "{} of {n} answered somebody who isn't signed in:\n{}", bad.len(), bad.join("\n"));
    // Which ones are open is decided here, not by accident. A new public route has to be added on purpose.
    let doors: BTreeSet<String> = routes().into_iter().filter(|(m, p)| open(m, p)).map(|(_, p)| p).filter(|p| !p.starts_with("/public/")).collect();
    assert_eq!(doors.iter().map(String::as_str).collect::<Vec<_>>(), ["/auth/forgot", "/auth/invite/{token}", "/auth/login", "/auth/passkey", "/auth/register", "/auth/reset", "/auth/sso/callback", "/auth/sso/discover", "/auth/sso/start", "/charts/look", "/health", "/openapi.json", "/ready"]);
    assert_eq!(before, state(&t).await);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn another_organisation_gets_nothing_from_any_route() {
    let t = boot().await; fill(&t, MARK).await; let mut thief = t.fork(); thief.signup("thief@example.com", "Rival").await; fill(&thief, "own").await;
    let known = ids(&t).await; assert!(known.len() > 40, "{}", known.len()); let before = state(&t).await; let mut asks = vec![];
    for (m, p) in routes() {
        let b = if m == "GET" || m == "DELETE" { Value::Null } else { json!({}) };
        if !takes(&p) { asks.push((m, p, b)); continue; }
        // Which table a route means isn't written anywhere, so it gets one id of each.
        for id in known.values() { asks.push((m.clone(), put(&p, id), b.clone())); }
    }
    for (table, id) in &known { if REGISTRY.iter().any(|r| r.key == table) { asks.push(("GET".into(), format!("/r/{table}/{id}"), Value::Null)); asks.push(("PATCH".into(), format!("/r/{table}/{id}"), json!({"name": "taken", "title": "taken"}))); asks.push(("DELETE".into(), format!("/r/{table}/{id}"), Value::Null)); } }
    let n = asks.len(); let got = all(&thief, asks).await; let mut bad = vec![]; let mut count: BTreeMap<u16, usize> = BTreeMap::new();
    for (a, s, b) in &got {
        *count.entry(s.as_u16()).or_default() += 1; let found = known.iter().find(|(_, id)| b.contains(id.as_str()) && !a.contains(id.as_str())).map(|(t, _)| t.as_str());
        if b.contains(MARK) || found.is_some() || s.is_server_error() { bad.push(format!("{a} → {s} {found:?} {}", b.chars().take(200).collect::<String>())); }
    }
    assert!(bad.is_empty(), "{} of {n}:\n{}", bad.len(), bad.iter().take(40).cloned().collect::<Vec<_>>().join("\n"));
    // The attack has to be a real one: signed in all along (user sync has a key of its own), and mostly past the limits on how often.
    let out: Vec<_> = got.iter().filter(|(a, s, _)| *s == S::UNAUTHORIZED && !a.contains(" /scim/")).collect(); assert!(out.is_empty(), "{out:?}"); assert!(count.get(&429).copied().unwrap_or(0) * 5 < n, "{count:?}"); println!("{n} tries: {count:?}");
    let after = state(&t).await; let moved: Vec<_> = before.iter().filter(|(k, v)| after.get(*k) != Some(v)).map(|(k, _)| k).collect(); assert!(moved.is_empty(), "changed from outside: {moved:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn no_field_points_into_another_organisation() {
    let t = boot().await; fill(&t, MARK).await; let mut thief = t.fork(); thief.signup("thief@example.com", "Rival").await; fill(&thief, "own").await; let (theirs, own) = (ids(&t).await, ids(&thief).await); let mut asks = vec![];
    for r in REGISTRY.iter() { let Some(mine) = own.get(r.key) else { continue }; for f in &r.fields {
        let one = match &f.kind { Kind::Ref(to) => theirs.get(*to).or((*to == "users").then_some(&t.user)).map(|i| json!(i)), Kind::Refs(to) => theirs.get(*to).or((*to == "users").then_some(&t.user)).map(|i| json!([i])), _ => None };
        if let Some(v) = one { asks.push(("PATCH".to_string(), format!("/r/{}/{mine}", r.key), json!({f.name: v}))); }
    } }
    let n = asks.len(); assert!(n > 40, "{n}"); let mut bad = vec![];
    for (m, p, b) in asks { let (s, v) = thief.req(m.parse().unwrap(), &p, b.clone()).await; if s.is_success() || s.is_server_error() || v.to_string().contains(MARK) { bad.push(format!("{p} {b} → {s} {}", v.to_string().chars().take(200).collect::<String>())); } }
    assert!(bad.is_empty(), "{} of {n}:\n{}", bad.len(), bad.join("\n"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_guest_without_an_invitation_to_anything_sees_nothing() {
    let t = boot().await; fill(&t, MARK).await; let known = ids(&t).await; let guest = join(&t, "guest@example.com", "guest").await; let before = state(&t).await; let mut asks = vec![];
    for (m, p) in routes() { if m != "GET" { continue; }
        if !takes(&p) { asks.push((m, p, Value::Null)); continue; } for id in known.values() { asks.push((m.clone(), put(&p, id), Value::Null)); } }
    for (table, id) in &known { if REGISTRY.iter().any(|r| r.key == table) { for m in ["GET", "PATCH", "DELETE"] { asks.push((m.into(), format!("/r/{table}/{id}"), if m == "PATCH" { json!({"name": "taken", "title": "taken"}) } else { Value::Null })); } } }
    for r in REGISTRY.iter() { asks.push(("GET".into(), format!("/r/{}", r.key), Value::Null)); }
    let n = asks.len(); let bad: Vec<String> = all(&guest, asks).await.into_iter().filter(|(_, s, b)| b.contains(MARK) || s.is_server_error()).map(|(a, s, b)| format!("{a} → {s} {}", b.chars().take(200).collect::<String>())).collect();
    assert!(bad.is_empty(), "{} of {n}:\n{}", bad.len(), bad.iter().take(40).cloned().collect::<Vec<_>>().join("\n"));
    let after = state(&t).await; for k in ["companies", "projects", "documents", "items", "deals", "docs", "agreements", "dashboards", "saved_reports"] { assert_eq!(before[k], after[k], "{k}"); }
}

#[tokio::test]
async fn lists_of_links_only_take_what_exists() {
    let t = boot().await; let mut other = t.fork(); other.signup("other@example.com", "Rival").await; let m = join(&t, "m@example.com", "member").await;
    for bad in [json!([other.user]), json!([m.user, other.user]), json!([Uuid::new_v4()]), json!(["nobody"])] { let (s, v) = t.req(Method::POST, "/r/activities", json!({"kind": "meeting", "subject": "Kick-off", "attendee_ids": bad})).await; assert_eq!(s, S::UNPROCESSABLE_ENTITY, "{v}"); assert_eq!(v["error"]["field"], "attendee_ids"); }
    let a = t.post("/r/activities", json!({"kind": "meeting", "subject": "Kick-off", "attendee_ids": [m.user]})).await; let at = format!("/r/activities/{}", a["id"].as_str().unwrap());
    assert_eq!(t.req(Method::PATCH, &at, json!({"attendee_ids": [m.user, other.user]})).await.0, S::UNPROCESSABLE_ENTITY);
    // Something from before that no longer exists doesn't stop the next change.
    let gone = Uuid::new_v4(); kit::sql(&t, &format!("update activities set attendee_ids = attendee_ids || '{gone}'::uuid where id = '{}'", a["id"].as_str().unwrap())).await;
    assert_eq!(t.patch(&at, json!({"attendee_ids": [m.user, gone, t.user]})).await["attendee_ids"].as_array().unwrap().len(), 3);
}
