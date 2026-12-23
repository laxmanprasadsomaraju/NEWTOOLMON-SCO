//! Rules that span modules: closed workspaces, people's own expenses, and offers that win deals.
mod common; mod kit;
use axum::http::{Method, StatusCode};
use common::boot;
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
