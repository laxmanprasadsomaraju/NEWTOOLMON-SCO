//! An organisation's own project statuses, and who may add fields.
mod common; mod kit;
use axum::http::StatusCode;
use common::{boot, enc};
use kit::*;
use serde_json::json;

#[tokio::test]
async fn own_statuses_count_as_a_built_in_one() {
    let t = boot().await; let id = |v: &serde_json::Value| v["id"].as_str().unwrap().to_string();
    let s = t.post("/r/project_statuses", json!({"name": "Waiting for client", "color": "#8a4fd0", "counts_as": "on_hold"})).await; let sid = id(&s);
    let p = t.post("/r/projects", json!({"name": "Site", "status_id": sid})).await; let at = format!("/r/projects/{}", id(&p));
    assert_eq!((&p["status"], &p["_labels"]["status_id"]), (&json!("on_hold"), &json!("Waiting for client")));
    // Reports and filters that know only the built-in ones find it.
    assert_eq!(t.get(&format!("/r/projects?filter={}", enc(json!({"field": "status", "op": "eq", "value": "on_hold"})))).await["total"], 1);
    // Setting a built-in status drops the own one; saving the same one keeps it.
    assert_eq!(t.patch(&at, json!({"status": "on_hold"})).await["status_id"], json!(sid));
    assert_eq!(t.patch(&at, json!({"status": "active"})).await["status_id"], json!(null));
    t.patch(&at, json!({"status_id": sid})).await; assert_eq!(t.get(&at).await["status"], "on_hold");
    // Changing what it counts as moves its projects along, and they keep it.
    t.patch(&format!("/r/project_statuses/{sid}"), json!({"counts_as": "completed"})).await; let v = t.get(&at).await; assert_eq!((&v["status"], &v["status_id"]), (&json!("completed"), &json!(sid)));
    assert!(t.req("POST".parse().unwrap(), "/r/project_statuses", json!({"name": " waiting for CLIENT"})).await.0.is_client_error());
    assert!(t.req("POST".parse().unwrap(), "/r/project_statuses", json!({"name": "Odd", "color": "red;x"})).await.0.is_client_error());
    t.del(&format!("/r/project_statuses/{sid}")).await; let v = t.get(&at).await; assert_eq!((&v["status"], &v["status_id"]), (&json!("completed"), &json!(null)));
    let far = boot().await; assert_eq!(far.get("/r/project_statuses").await["total"], 0); assert!(far.req("POST".parse().unwrap(), "/r/projects", json!({"name": "X", "status_id": sid})).await.0.is_client_error());
}
#[tokio::test]
async fn managers_add_fields_and_admins_remove_them() {
    let t = boot().await; let m = join(&t, "mo@example.com", "manager").await; let u = join(&t, "uma@example.com", "member").await;
    let f = json!({"resource": "projects", "key": "region", "name": "Region", "type": "select", "settings": {"options": [{"id": "north", "label": "North", "color": "#2f7de1"}]}});
    assert_eq!(u.req("POST".parse().unwrap(), "/r/custom_fields", f.clone()).await.0, StatusCode::FORBIDDEN);
    let d = m.post("/r/custom_fields", f).await; let at = format!("/r/custom_fields/{}", d["id"].as_str().unwrap()); assert_eq!(d["settings"]["options"][0]["color"], "#2f7de1");
    m.patch(&at, json!({"name": "Area"})).await; assert_eq!(m.req("DELETE".parse().unwrap(), &at, json!(null)).await.0, StatusCode::FORBIDDEN);
    t.del(&at).await;
}
