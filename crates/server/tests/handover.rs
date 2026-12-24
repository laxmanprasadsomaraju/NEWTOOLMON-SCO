//! Handing one person's open work to another.
mod common; mod kit;
use axum::http::StatusCode;
use common::boot;
use kit::*;
use serde_json::{Value, json};

#[tokio::test]
async fn open_work_moves_and_history_stays() {
    let t = boot().await; let ann = join(&t, "ann@example.com", "member").await; let bob = join(&t, "bob@example.com", "manager").await; let b = board(&t, "main").await;
    let full = t.get(&format!("/boards/{}", b.id)).await; let cols = full["columns"].as_array().unwrap(); let who = cols.iter().find(|c| c["type"] == "people").map(|c| c["key"].as_str().unwrap().to_string());
    let who = match who { Some(k) => k, None => t.post(&format!("/boards/{}/columns", b.id), json!({"name": "Who", "type": "people"})).await["key"].as_str().unwrap().to_string() };
    let open = item(&t, &b, json!({"name": "Open", "cells": {who.clone(): [{"id": ann.user}]}})).await; let both = item(&t, &b, json!({"name": "Both", "cells": {who.clone(): [{"id": ann.user}, {"id": bob.user}]}})).await;
    let p = t.post("/r/projects", json!({"name": "Live", "manager_id": ann.user, "status": "active"})).await; let old = t.post("/r/projects", json!({"name": "Done", "manager_id": ann.user, "status": "completed"})).await;
    t.post("/r/companies", json!({"name": "Client", "owner_id": ann.user})).await; run(&t).await;
    let at = format!("/org/members/{}/open-work", ann.user); let v = t.get(&at).await; assert_eq!((&v["total"], &v["on_private_boards"]), (&json!(4), &json!(0)), "{v}");
    assert_eq!(bob.req("GET".parse().unwrap(), &at, Value::Null).await.0, StatusCode::FORBIDDEN);
    let give = format!("/org/members/{}/hand-over", ann.user); let refused = async |b: Value| t.req("POST".parse().unwrap(), &give, b).await.0.is_client_error();
    assert!(refused(json!({"to": ann.user})).await); assert!(refused(json!({"to": uuid::Uuid::new_v4()})).await); assert!(refused(json!({"to": bob.user, "kinds": ["passwords"]})).await);
    let before = bob.get("/notifications").await["data"].as_array().unwrap().len();
    // Also once she is gone from the building.
    t.patch(&format!("/org/members/{}", ann.user), json!({"active": false})).await;
    let r = t.post(&give, json!({"to": bob.user, "kinds": ["items", "projects"]})).await; assert_eq!((&r["total"], &r["left"]), (&json!(3), &json!([])), "{r}"); run(&t).await;
    let ids = |v: Value| v["cells"][&who].as_array().unwrap().iter().map(|x| x["id"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(ids(read(&t, open).await), std::slice::from_ref(&bob.user)); assert_eq!(ids(read(&t, both).await), std::slice::from_ref(&bob.user), "once, not twice");
    let of = async |x: &Value| t.get(&format!("/r/projects/{}", x["id"].as_str().unwrap())).await["manager_id"].clone(); assert_eq!((of(&p).await, of(&old).await), (json!(bob.user), json!(ann.user)));
    assert_eq!(t.get(&at).await["work"], json!([{"kind": "companies", "label": "Companies", "count": 1}]));
    assert_eq!(bob.get("/notifications").await["data"].as_array().unwrap().len(), before + 1, "one notice for all of it");
}
