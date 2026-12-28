//! Rules that span modules: closed workspaces, people's own expenses, and offers that win deals.
mod common; mod kit;
use axum::http::{Method, StatusCode};
use common::boot;
use common::Leaks as _;
use kit::*;
use serde_json::json;

#[tokio::test]
async fn closed_workspaces_hide_what_they_hold() {
    let t = boot().await; let ann = join(&t, "ann@example.com", "member").await;
    let w = t.post("/r/workspaces", json!({"name": "Boardroom", "visibility": "closed"})).await; let ws = w["id"].as_str().unwrap().to_string();
    let f = t.post("/r/folders", json!({"name": "Hushfolder", "workspace_id": ws})).await; let d = t.post("/r/docs", json!({"title": "Hushdoc", "workspace_id": ws})).await; t.post("/r/dashboards", json!({"name": "Hushdash", "workspace_id": ws})).await;
    let gone = t.post("/r/docs", json!({"title": "Hushgone", "workspace_id": ws})).await; t.req(Method::DELETE, &format!("/r/docs/{}", gone["id"].as_str().unwrap()), json!(null)).await;
    for p in ["/r/workspaces", "/r/folders", "/r/docs", "/r/dashboards", "/search?q=Hush", "/trash", "/events?limit=200"] { let s = ann.get(p).await.to_string(); assert!(!s.contains("Hush") && !s.contains("Boardroom"), "{p}: {s}"); assert!(t.get(p).await.to_string().contains(if p == "/r/workspaces" { "Boardroom" } else { "Hush" }), "{p}"); }
    for p in [format!("/r/docs/{}", d["id"].as_str().unwrap()), format!("/r/folders/{}", f["id"].as_str().unwrap())] { assert_eq!(ann.req(Method::GET, &p, json!(null)).await.0, StatusCode::NOT_FOUND); }
    assert_eq!(ann.req(Method::POST, "/r/docs", json!({"title": "Sneak", "workspace_id": ws})).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    sql(&t, &format!("insert into workspace_members (org_id, workspace_id, user_id) select org_id, '{ws}', '{}' from workspaces where id = '{ws}'", ann.user)).await;
    assert!(ann.get("/r/docs").await.to_string().contains("Hushdoc"));
}

#[tokio::test]
async fn members_claim_their_own_expenses() {
    let t = boot().await; let ann = join(&t, "ann@example.com", "member").await; let bob = join(&t, "bob@example.com", "member").await;
    let e = ann.post("/r/expenses", json!({"name": "Train", "amount": 40})).await; let p = format!("/r/expenses/{}", e["id"].as_str().unwrap()); assert_eq!(e["user_id"], json!(ann.user));
    assert_eq!(bob.get("/r/expenses").await["total"], 0); assert_eq!(bob.req(Method::GET, &p, json!(null)).await.0, StatusCode::NOT_FOUND);
    assert!(ann.req(Method::POST, "/r/expenses", json!({"name": "For Bob", "amount": 1, "user_id": bob.user})).await.0.is_client_error());
    assert!(ann.req(Method::PATCH, &p, json!({"status": "approved"})).await.0.is_client_error()); ann.patch(&p, json!({"status": "submitted"})).await;
    assert_eq!(ann.req(Method::PATCH, &p, json!({"amount": 4000})).await.0, StatusCode::CONFLICT); assert_eq!(ann.req(Method::DELETE, &p, json!(null)).await.0, StatusCode::CONFLICT);
    t.patch(&p, json!({"status": "approved"})).await; for b in [json!({"amount": 4000}), json!({"status": "draft"}), json!({"status": "draft", "amount": 4000})] { assert!(ann.req(Method::PATCH, &p, b).await.0.is_client_error()); }
    assert_eq!(ann.get(&p).await["amount"], json!(40.0)); let view = join(&t, "vi@example.com", "viewer").await; assert_eq!(view.req(Method::GET, "/r/expenses", json!(null)).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn an_accepted_quote_wins_its_deal() {
    let t = boot().await; let c = t.post("/r/companies", json!({"name": "Globex"})).await; let d = t.post("/r/deals", json!({"name": "Site", "company_id": c["id"], "value": 100})).await;
    let q = t.post("/r/documents", json!({"kind": "quote", "company_id": c["id"], "deal_id": d["id"]})).await; let id = q["id"].as_str().unwrap();
    t.put(&format!("/documents/{id}/lines"), json!([{"name": "Work", "quantity": 1, "unit_price": 100}])).await; t.post(&format!("/documents/{id}/send"), json!({"silent": true})).await; t.post(&format!("/documents/{id}/accept"), json!({"name": "Mo"})).await;
    let d = t.get(&format!("/r/deals/{}", d["id"].as_str().unwrap())).await; assert_eq!((&d["_labels"]["stage_id"], &d["probability"]), (&json!("Won"), &json!(100))); assert!(!d["closed_at"].is_null());
}

/// A board with a column only the owner sees, one item holding a value there, and Ann who can edit the board.
async fn secretive(t: &common::T, ann: &common::T) -> (String, String, String) {
    let b = t.post("/boards", json!({"name": "Pay", "workspace_id": t.get("/r/workspaces").await["data"][0]["id"]})).await; let b = b["board"]["id"].as_str().or(b["id"].as_str()).unwrap().to_string();
    for (n, ty) in [("Salary", "number"), ("Leaves", "date"), ("Papers", "file")] { t.post(&format!("/boards/{b}/columns"), json!({"name": n, "type": ty, "key": n.to_lowercase(), "view_restricted_to": [t.user]})).await; }
    let i = t.post(&format!("/boards/{b}/items"), json!({"name": "Bo", "cells": {"salary": 91234, "leaves": {"date": "2027-03-01"}}})).await; let _ = ann; (b, i["id"].as_str().unwrap().into(), t.user.clone())
}

#[tokio::test]
async fn hidden_values_stay_hidden_when_things_move() {
    let t = boot().await; let ann = join(&t, "ann@example.com", "member").await; let (b, i, _) = secretive(&t, &ann).await;
    let ws = t.get("/r/workspaces").await["data"][0]["id"].clone(); let mine = async |n: &str, only: serde_json::Value| { let m = ann.post("/boards", json!({"name": n, "workspace_id": ws})).await; let m = m["board"]["id"].as_str().or(m["id"].as_str()).unwrap().to_string(); for (k, ty) in [("salary", "number"), ("papers", "file")] { ann.post(&format!("/boards/{m}/columns"), json!({"name": k, "type": ty, "key": k, "view_restricted_to": only})).await; } m };
    assert_eq!(ann.req(Method::POST, &format!("/boards/{b}/baselines"), json!({"name": "Peek"})).await.0, StatusCode::FORBIDDEN);
    // Restricting the target to herself must not help Ann either.
    for only in [json!(null), json!([ann.user])] {
        let to = mine("Mine", only).await; let c = t.post(&format!("/items/{i}/duplicate"), json!({})).await; let c = c["id"].as_str().unwrap().to_string();
        ann.post(&format!("/items/{c}/move"), json!({"board_id": to})).await; let s = ann.get(&format!("/items/{c}")).await; assert!(!s.to_string().leaks("91234"), "{s}");
    }
    // A rule Ann writes carries no more than Ann could.
    let to = mine("Robot", json!([ann.user])).await; let c = t.post(&format!("/items/{i}/duplicate"), json!({})).await; let c = c["id"].as_str().unwrap().to_string();
    ann.post("/automations", json!({"board_id": b, "name": "Take", "trigger": {"type": "item_updated"}, "actions": [{"type": "move_to_board", "board_id": to}]})).await;
    t.patch(&format!("/items/{c}"), json!({"name": "Bo B"})).await; run(&t).await; let v = one(&t, &format!("select * from items where id = '{c}'")).await; assert_eq!(v["board_id"], json!(to), "the rule ran"); assert!(!v["cells"].to_string().leaks("91234"), "{v}");
    let c = t.post(&format!("/items/{i}/duplicate"), json!({})).await; let c = c["id"].as_str().unwrap();
    sql(&t, &format!("insert into files (org_id, object_type, object_id, column_key, name, mime, size, storage_key, sha256) select org_id, 'item', id, 'papers', 'contract.pdf', 'application/pdf', 1, 'k', 's' from items where id = '{c}'")).await;
    let r = one(&t, "select * from automations").await; t.patch(&format!("/items/{c}"), json!({"name": "Bo C"})).await; run(&t).await;
    assert_eq!(one(&t, &format!("select * from items where id = '{c}'")).await["board_id"], json!(b), "a rule can't carry hidden files away"); assert_eq!(runs(&t, &r).await[0]["status"], "failed");
        let to = mine("Files", json!([ann.user])).await; assert_eq!(ann.req(Method::POST, &format!("/items/{c}/move"), json!({"board_id": to})).await.0, StatusCode::CONFLICT);
}

#[tokio::test]
async fn shared_views_do_not_answer_questions_about_hidden_values() {
    let t = boot().await; let ann = join(&t, "ann@example.com", "member").await; let (b, ..) = secretive(&t, &ann).await;
    for (op, v) in [("gt", 91233), ("lt", 91235)] {
        let view = ann.post(&format!("/boards/{b}/views"), json!({"name": "Peek", "type": "table", "personal": true, "settings": {"filter": {"field": "salary", "op": op, "value": v}}})).await;
        let (s, l) = ann.req(Method::POST, "/share-links", json!({"object_type": "board", "object_id": b, "view_id": view["id"]})).await; if s.is_client_error() { continue; }
        let token = l["token"].as_str().unwrap(); let got = t.post(&format!("/public/share/{token}"), json!({})).await; assert_eq!(got["object"]["items"].as_array().map(Vec::len), Some(0), "{got}");
    }
}

#[tokio::test]
async fn records_hanging_off_private_boards_are_private() {
    let t = boot().await; let ann = join(&t, "ann@example.com", "member").await; let ws = t.get("/r/workspaces").await["data"][0]["id"].clone();
    let b = t.post("/boards", json!({"name": "Quiet", "workspace_id": ws, "visibility": "private"})).await; let b = b["board"]["id"].as_str().or(b["id"].as_str()).unwrap().to_string();
    let (x, y) = (t.post(&format!("/boards/{b}/items"), json!({"name": "X"})).await, t.post(&format!("/boards/{b}/items"), json!({"name": "Y"})).await);
    t.post("/r/recurring_rules", json!({"kind": "item", "name": "Hushrule", "template": {"board_id": b, "name": "Hushtask"}, "rrule": {"freq": "daily"}, "next_run": "2030-01-01"})).await; t.post("/r/docs", json!({"title": "Hushdoc", "object_type": "board", "object_id": b})).await;
    sql(&t, &format!("insert into links (org_id, type_key, from_type, from_id, to_type, to_id) select org_id, 'relates', 'item', '{}', 'item', id from items where id = '{}'", x["id"].as_str().unwrap(), y["id"].as_str().unwrap())).await;
    for p in ["/r/recurring_rules", "/r/docs", "/r/links"] { assert_eq!(ann.get(p).await["total"], 0, "{p}"); assert_eq!(t.get(p).await["total"], 1, "{p}"); }
    // Pointing a claim at someone's file doesn't open it.
    sql(&t, &format!("insert into files (org_id, id, name, mime, size, storage_key, sha256, created_by) select id, '11111111-1111-1111-1111-111111111111', 'pay.pdf', 'application/pdf', 1, 'k', 's', '{}' from orgs", t.user)).await;
    assert!(ann.req(Method::POST, "/r/expenses", json!({"name": "E", "amount": 1, "file_id": "11111111-1111-1111-1111-111111111111"})).await.0.is_client_error());
    let g = join(&t, "guest@example.com", "guest").await; sql(&t, &format!("insert into board_members (org_id, board_id, user_id, access) select org_id, id, '{}', 'viewer' from boards where id = '{b}'", g.user)).await; let s = g.get(&format!("/boards/{b}")).await.to_string(); assert!(s.contains("Quiet") && !s.contains("owner@example.com"), "{s}");
}

#[tokio::test]
async fn admins_do_not_read_private_boards_through_the_outbox() {
    let t = boot().await; let adm = join(&t, "adm@example.com", "admin").await; let ws = t.get("/r/workspaces").await["data"][0]["id"].clone();
    let b = t.post("/boards", json!({"name": "Quiet", "workspace_id": ws, "visibility": "private"})).await; let b = b["board"]["id"].as_str().or(b["id"].as_str()).unwrap().to_string(); let x = t.post(&format!("/boards/{b}/items"), json!({"name": "Hush"})).await;
    sql(&t, &format!("insert into email_outbox (org_id, to_email, subject, body_text, related_type, related_id) select org_id, 'x@example.com', 'Hush', 'Hush', 'item', id from items where id = '{}'", x["id"].as_str().unwrap())).await;
    assert!(!adm.get("/org/outbox").await.to_string().contains("Hush")); assert!(t.get("/org/outbox").await.to_string().contains("Hush"));
}
