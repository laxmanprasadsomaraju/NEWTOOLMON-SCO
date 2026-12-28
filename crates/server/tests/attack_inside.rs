//! The same attack from inside one organisation: by every role, by somebody limited to one client, and with keys. What each may see and change is written here once, for every route.
mod common;
mod kit;
#[path = "common/biz.rs"] mod biz;
#[path = "common/attack.rs"] mod attack;
use attack::*;
use axum::http::StatusCode as S;
use common::{T, boot};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

type Got = Vec<(String, S, String)>;
/// Which of the words turned up in an answer to a question that didn't contain them, and every crash.
fn seen(got: &Got, words: &[String]) -> Vec<String> { got.iter().filter_map(|(a, s, b)| { let w = words.iter().find(|w| b.contains(w.as_str()) && !a.contains(w.as_str())); (w.is_some() || s.is_server_error()).then(|| format!("{a} → {s} {w:?} {}", w.map_or(b.chars().take(200).collect::<String>(), |w| { let i = b.find(w.as_str()).unwrap(); b.chars().skip(b[..i].chars().count().saturating_sub(90)).take(200).collect() }))) }).collect() }
fn none(what: &str, n: usize, bad: Vec<String>) { assert!(bad.is_empty(), "{what}: {} of {n}:\n{}", bad.len(), bad.iter().take(40).cloned().collect::<Vec<_>>().join("\n")); }
fn moved(a: &BTreeMap<String, String>, b: &BTreeMap<String, String>, may: &[&str]) -> Vec<String> { a.iter().filter(|(k, v)| b.get(*k) != Some(v) && !may.contains(&k.as_str())).map(|(k, _)| k.clone()).collect() }
/// The attack has to be a real one: signed in, and mostly past the limits on how often.
fn real(got: &Got) { let out = got.iter().filter(|(a, s, _)| *s == S::UNAUTHORIZED && !a.contains("/scim/")).count(); let slow = got.iter().filter(|g| g.2.contains("rate_limited")).count(); assert!(out == 0 && slow * 5 < got.len(), "{out} signed out, {slow} slowed down, of {}", got.len()); }
fn words(l: &[&str]) -> Vec<String> { l.iter().map(|w| format!("{MARK} {w}")).collect() }
/// What only its owner should ever read: a board, a doc and a dashboard nobody was invited to.
async fn private(t: &T) {
    let ws = t.get("/r/workspaces").await["data"][0]["id"].clone(); let b = t.post("/boards", json!({"name": "zqprivate board", "workspace_id": ws, "visibility": "private"})).await; t.post(&format!("/boards/{}/items", b["id"].as_str().unwrap()), json!({"name": "zqprivate item"})).await;
    t.post("/r/dashboards", json!({"name": "zqprivate dashboard", "visibility": "private"})).await; t.post("/r/docs", json!({"title": "zqprivate doc", "visibility": "private"})).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_key_that_may_only_read_changes_nothing() {
    let t = boot().await; fill(&t, MARK).await; let known = ids(&t).await; let key = t.post("/auth/tokens", json!({"name": "reader", "scope": "read"})).await["token"].as_str().unwrap().to_string();
    let a = t.post("/agents", json!({"name": "Looker", "template": "look-only"})).await; let agent = t.post(&format!("/agents/{}/key", a["id"].as_str().unwrap()), json!({})).await["key"].as_str().unwrap().to_string();
    for (who, key) in [("a read-only key", key), ("a look-only agent", agent)] {
        let before = state(&t).await; let l = asks(&known, false); let n = l.len(); let got = with_key(&t, &key, l).await; real(&got); none(who, n, seen(&got, &[]));
        assert_eq!(moved(&before, &state(&t).await, &["api_tokens", "agents", "agent_days", "agent_requests", "agent_calls"]), Vec::<String>::new(), "{who}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn each_role_sees_and_changes_only_its_own_part() {
    let t = boot().await; fill(&t, MARK).await; private(&t).await; let known = ids(&t).await;
    // Everything about money, and what is private, by role.
    for (role, hidden) in [("member", vec!["quote", "line", "order", "rule"]), ("viewer", vec!["quote", "line", "order", "rule", "note"]), ("manager", vec![])] {
        let who = t.member(role, role, &[]).await; let mut w = words(&hidden); w.push("zqprivate".into());
        let l = asks(&known, true); let n = l.len(); let got = all(&who, l).await; real(&got); none(&format!("{role} reads"), n, seen(&got, &w));
        // The search would notice: somebody who may read money comes across all of it.
        if role == "manager" { let found = words(&["quote", "line", "order", "rule", "client"]); for f in found { assert!(got.iter().any(|g| g.2.contains(&f)), "{f} is found nowhere"); } }
    }
    // Nobody but an administrator changes who may do what, and somebody who only looks changes no work either.
    let guarded = ["orgs", "memberships", "access_bundles", "bundle_members", "sso_connections", "scim_tokens", "webhooks", "approval_rules", "client_orders", "documents", "document_lines", "payments"];
    for role in ["viewer", "member"] {
        let who = t.member(&format!("{role}2"), role, &[]).await; let before = state(&t).await; let l = asks(&known, false); let n = l.len(); let got = all(&who, l).await; real(&got); none(&format!("{role} changes"), n, seen(&got, &[]));
        let m: BTreeSet<String> = moved(&before, &state(&t).await, &[]).into_iter().collect(); println!("{role} moved {m:?}"); let bad: Vec<&&str> = guarded.iter().filter(|g| m.contains(**g)).collect(); assert!(bad.is_empty(), "{role} changed {bad:?}");
        if role == "viewer" { let work = ["companies", "contacts", "deals", "projects", "project_phases", "risks", "boards", "items", "groups", "columns", "docs", "goals", "products", "agreements", "dashboards", "widgets", "teams", "tags"]; let bad: Vec<&&str> = work.iter().filter(|g| m.contains(**g)).collect(); assert!(bad.is_empty(), "somebody who only looks changed {bad:?}"); }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn somebody_limited_to_one_client_finds_no_trace_of_another() {
    let t = boot().await; fill(&t, MARK).await; let known = ids(&t).await; let mine = t.post("/r/companies", json!({"name": "Harbour"})).await;
    let b = t.post("/org/bundles", json!({"name": "Harbour only", "reach": "assigned", "company_ids": [mine["id"]], "grants": ["crm:write", "work:write", "projects:write", "finance:write", "agreements:write", "time:write"]})).await;
    let bob = t.member("bob", "member", &[]).await; t.put(&format!("/org/members/{}/bundles", bob.user), json!({"bundle_ids": [b["id"]]})).await;
    let w = words(&["client", "project", "contact", "deal", "phase", "risk", "note", "activity", "order", "rule", "agreement", "quote", "line"]);
    let l = asks(&known, true); let n = l.len(); let got = all(&bob, l).await; real(&got); none("reads", n, seen(&got, &w));
    let before = state(&t).await; let l = asks(&known, false); let n = l.len(); let got = all(&bob, l).await; real(&got); none("changes", n, seen(&got, &w));
    let m = moved(&before, &state(&t).await, &[]); println!("moved {m:?}"); let bad: Vec<&&str> = ["companies", "projects", "contacts", "deals", "project_phases", "risks", "client_orders", "agreements", "documents", "document_lines", "approval_rules"].iter().filter(|g| m.contains(&g.to_string())).collect(); assert!(bad.is_empty(), "changed {bad:?}");
}
