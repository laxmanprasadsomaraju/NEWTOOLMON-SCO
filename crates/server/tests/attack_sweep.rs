//! Tries every route there is as somebody who has no business there, so that a route added tomorrow is tried too.
//! What is looked for: an answer without signing in, a word or an id of another organisation in an answer, a change to its data, and a crash.
mod common;
mod kit;
#[path = "common/attack.rs"] mod attack;
use attack::*;
use axum::http::{Method, StatusCode as S};
use common::boot;
use keystead_core::registry::{Kind, REGISTRY};
use kit::join;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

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
    assert_eq!(doors.iter().map(String::as_str).collect::<Vec<_>>(), ["/auth/forgot", "/auth/invite/{token}", "/auth/login", "/auth/passkey", "/auth/register", "/auth/reset", "/auth/sso/callback", "/auth/sso/discover", "/auth/sso/start", "/charts/look", "/health", "/mailboxes/callback", "/openapi.json", "/ready"]);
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
