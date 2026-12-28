mod common; mod kit;
use axum::http::{Method, StatusCode};
use common::boot;
use common::Leaks as _;
use kit::*;
use serde_json::{Value, json};
use std::sync::Arc;

#[tokio::test]
async fn deliveries_are_signed_filtered_and_retried() {
    let t = boot().await; let b = board(&t, "main").await; let web = sink().await; run(&t).await;
    let h = t.post("/webhooks", json!({"url": web.url, "events": ["company.*", "item.created"]})).await; let (id, secret) = (h["id"].as_str().unwrap().to_string(), h["secret"].as_str().unwrap().to_string());
    assert!(t.get("/webhooks").await["data"][0].get("secret").is_none());
    t.post("/r/companies", json!({"name": "Globex"})).await; let i = item(&t, &b, json!({"name": "x"})).await; set(&t, i, json!({"points": 1})).await; run(&t).await;
    { let got = web.got.lock().unwrap(); assert_eq!(got.len(), 2, "item.updated isn't subscribed");
      let (head, body) = got.iter().find(|g| g.0["x-keystead-event"] == "company.created").expect("both are sent at once, so either may arrive first"); let sig = head["x-keystead-signature"].to_str().unwrap(); let ts: i64 = sig[2..].split(',').next().unwrap().parse().unwrap();
      assert_eq!(sig, keystead_server::automation::webhooks::sign(&secret, ts, body).unwrap()); assert_ne!(sig, keystead_server::automation::webhooks::sign("other", ts, body).unwrap());
      let v: Value = serde_json::from_slice(body).unwrap(); assert_eq!((&v["type"], &v["object"]["title"], &v["data"]["after"]["name"]), (&json!("company.created"), &json!("Globex"), &json!("Globex"))); assert_eq!(head["x-keystead-event"], "company.created"); }
    assert_eq!(t.post(&format!("/webhooks/{id}/test"), json!({})).await["ok"], true);

    *web.status.lock().unwrap() = 302; // not followed, not a success
    t.post("/r/companies", json!({"name": "Two"})).await; run(&t).await; let n = web.got.lock().unwrap().len(); run(&t).await; assert_eq!(web.got.lock().unwrap().len(), n, "waits before trying again");
    let d = t.get(&format!("/webhooks/{id}/deliveries")).await["data"][0].clone(); assert_eq!((&d["status"], &d["attempts"], &d["delivered_at"]), (&json!(302), &json!(1), &Value::Null));
    *web.status.lock().unwrap() = 500;
    for _ in 0..9 { sql(&t, "update webhook_deliveries set next_attempt_at = now() where next_attempt_at is not null").await; run(&t).await; }
    let d = t.get(&format!("/webhooks/{id}/deliveries")).await["data"][0].clone(); assert_eq!((&d["attempts"], &d["next_attempt_at"]), (&json!(8), &Value::Null));
    sql(&t, "update webhooks set failures = 19").await; t.post("/r/companies", json!({"name": "Three"})).await; run(&t).await;
    let w = t.get("/webhooks").await["data"][0].clone(); assert_eq!((&w["active"], &w["failures"]), (&json!(false), &json!(20)));
    assert_eq!(t.get("/notifications").await["data"][0]["title"], "A webhook was switched off");
    *web.status.lock().unwrap() = 200; assert_eq!(t.patch(&format!("/webhooks/{id}"), json!({"active": true})).await["failures"], 0);
}

#[tokio::test]
async fn webhooks_carry_only_what_their_creator_may_see() {
    let t = boot().await; let b = board(&t, "main").await; let p = board(&t, "private").await; let ann = join(&t, "ann@example.com", "member").await; let web = sink().await; run(&t).await;
    assert_eq!(ann.req(Method::POST, "/webhooks", json!({"url": web.url})).await.0, StatusCode::FORBIDDEN, "organisation-wide is for admins");
    assert_eq!(ann.req(Method::POST, "/webhooks", json!({"url": web.url, "board_id": p.id})).await.0, StatusCode::NOT_FOUND);
    assert_eq!(ann.req(Method::POST, "/webhooks", json!({"url": web.url, "events": ["bad"], "board_id": b.id})).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    let h = ann.post("/webhooks", json!({"url": web.url, "board_id": b.id})).await;
    sql(&t, &format!("update columns set view_restricted_to = array['{}']::uuid[] where key = 'points'", t.user)).await;
    let i = item(&t, &b, json!({"name": "x", "cells": {"points": 4242, "status": "todo"}})).await; item(&t, &p, json!({"name": "topsecret"})).await; run(&t).await;
    { let got = web.got.lock().unwrap(); assert_eq!(got.len(), 1); let s = String::from_utf8_lossy(&got[0].1).to_string(); assert!(s.contains("todo") && !s.leaks("4242"), "{s}"); }
    t.del(&format!("/org/members/{}", ann.user)).await; run(&t).await; let n = web.got.lock().unwrap().len(); set(&t, i, json!({"status": "done"})).await; run(&t).await; assert_eq!(web.got.lock().unwrap().len(), n);
    let mut other = t.fork(); other.signup("else@example.com", "Other").await; assert_eq!(other.req(Method::GET, &format!("/webhooks/{}/deliveries", h["id"].as_str().unwrap()), Value::Null).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn private_networks_are_out_of_reach() {
    let mut t = boot().await; let web = sink().await;
    let mut cfg = (*t.app.cfg).clone(); cfg.allow_private_egress = false; t.app.cfg = Arc::new(cfg); t.router = keystead_server::router(t.app.clone());
    for u in [web.url.as_str(), "http://localhost:5432/", "http://169.254.169.254/latest/meta-data", "http://[::1]/", "http://[::ffff:10.0.0.1]/", "http://2130706433/", "http://db.internal/", "ftp://example.com/", "http://user:pw@example.com/"] { assert_eq!(t.req(Method::POST, "/webhooks", json!({"url": u})).await.0, StatusCode::UNPROCESSABLE_ENTITY, "{u}"); }
    // An address saved before the rule applied is still refused when it is used.
    sql(&t, &format!("insert into webhook_deliveries (url, payload) values ('{}', '{{}}')", web.url)).await; run(&t).await;
    assert!(web.got.lock().unwrap().is_empty()); assert!(one(&t, "select error from webhook_deliveries").await["error"].as_str().unwrap().contains("private network"));
}
