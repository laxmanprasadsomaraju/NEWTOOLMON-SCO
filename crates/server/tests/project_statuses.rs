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
#[tokio::test]
async fn reports_say_the_own_name_and_count_the_built_in_one() {
    let t = boot().await; let ask = |f: serde_json::Value| json!({"source": "projects", "measure": {"agg": "sum", "field": "budget_hours"}, "group_by": ["status"], "filter": f});
    let make = |name: &str, more: serde_json::Value| { let mut p = json!({"name": name, "budget_hours": 10}); p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone()); p };
    t.post("/r/projects", make("Plain", json!({"status": "active"}))).await; t.post("/r/projects", make("Held", json!({"status": "on_hold"}))).await;
    // Without own statuses nothing changes.
    let v = t.post("/query", ask(json!({}))).await; assert!(v["rows"].as_array().unwrap().iter().any(|r| r["status"] == "on_hold" && r["status_label"] == "On hold"), "{v}");
    let s = t.post("/r/project_statuses", json!({"name": "In review", "color": "#8a4fd0", "counts_as": "active"})).await; let sid = s["id"].as_str().unwrap();
    t.post("/r/projects", make("Mine", json!({"status_id": sid, "budget_hours": 7}))).await;
    let v = t.post("/query", ask(json!({}))).await; let rows = v["rows"].as_array().unwrap(); assert_eq!(rows.len(), 3, "{v}");
    let mine = rows.iter().find(|r| r["status"] == sid).unwrap(); assert_eq!((&mine["status_label"], &mine["status_color"], mine["value"].as_f64()), (&json!("In review"), &json!("#8a4fd0"), Some(7.0)));
    assert!(rows.iter().any(|r| r["status"] == "active" && r["status_label"] == "Active"));
    // The built-in one finds everything that counts as it, the own one only itself, and leaving out works the same way.
    for (f, want) in [(json!({"field": "status", "op": "eq", "value": "active"}), 17.0), (json!({"field": "status", "op": "eq", "value": sid}), 7.0), (json!({"field": "status", "op": "in", "value": [sid, "on_hold"]}), 17.0), (json!({"field": "status", "op": "ne", "value": sid}), 20.0), (json!({"not": {"field": "status", "op": "in", "value": ["active"]}}), 10.0), (json!({"and": [{"field": "status", "op": "not_in", "value": [sid, "on_hold"]}]}), 10.0)] {
        let mut q = ask(f.clone()); q["group_by"] = json!([]); assert_eq!(t.post("/query", q.clone()).await["rows"][0]["value"].as_f64(), Some(want), "{f}");
        assert_eq!(t.post("/query/drill", json!({"query": q})).await["value"].as_f64(), Some(want), "{f}");
    }
    // Every group opens to the projects it was made of.
    for r in rows { let mut q = ask(json!({})); q["group_by"] = json!([]); let d = t.post("/query/drill", json!({"query": q, "path": [{"field": "status", "value": r["status"]}]})).await; assert_eq!((d["value"].as_f64(), &d["count"], &d["trail"][0]["value_label"]), (r["value"].as_f64(), &json!(1), &r["status_label"]), "{d}"); }
}
