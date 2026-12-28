//! Being put on work and finding it again; kinds of things an organisation adds itself; taking everything along.
mod common; mod kit;
#[path = "common/biz.rs"] mod biz;
use axum::{body::Body, http::{Method, Request, StatusCode}};
use common::{T, boot, enc};
use kit::*;
use serde_json::{Value, json};
use std::io::Read;
use tower::ServiceExt;

async fn bytes(t: &T, path: &str) -> (StatusCode, Vec<u8>) {
    let r = t.router.clone().oneshot(Request::get(format!("/api/v1{path}")).header("cookie", &t.cookie).body(Body::empty()).unwrap()).await.unwrap();
    let s = r.status(); (s, axum::body::to_bytes(r.into_body(), 1 << 26).await.unwrap().to_vec())
}
async fn names(t: &T, filter: Value) -> Vec<String> { let v = t.get(&format!("/r/projects?sort=name&filter={}", enc(filter))).await; v["data"].as_array().unwrap().iter().map(|r| r["name"].as_str().unwrap().into()).collect() }
fn cond(f: &str, op: &str, v: impl Into<Value>) -> Value { json!({"field": f, "op": op, "value": v.into()}) }

#[tokio::test(flavor = "multi_thread")]
async fn people_put_on_a_project_hear_of_it_and_find_it() {
    let t = boot().await; let ann = join(&t, "ann@example.com", "member").await; let bob = join(&t, "bob@example.com", "member").await;
    let ws = t.get("/r/workspaces").await["data"][0]["id"].clone();
    let board = t.post("/boards", json!({"name": "Site", "workspace_id": ws, "template": "project_plan"})).await; let full = t.get(&format!("/boards/{}", board["id"].as_str().unwrap())).await;
    let design = t.post("/r/job_roles", json!({"name": "Designer"})).await; let write = t.post("/r/job_roles", json!({"name": "Writer"})).await;
    let p = |n: &str, b: Value| { let mut v = json!({"name": n, "status": "active"}); if !b.is_null() { v["board_id"] = b; } v };
    let site = t.post("/r/projects", p("Site", board["id"].clone())).await; let app = t.post("/r/projects", p("App", Value::Null)).await; t.post("/r/projects", p("Other", Value::Null)).await;
    let seat = t.post("/r/project_members", json!({"project_id": app["id"], "user_id": ann.user, "job_role_id": design["id"]})).await;
    t.post("/r/project_members", json!({"project_id": app["id"], "user_id": bob.user, "job_role_id": write["id"]})).await;
    run(&t).await;
    let n = ann.get("/notifications").await; let n = n["data"].as_array().unwrap(); assert_eq!(n.len(), 1, "{n:?}");
    assert_eq!((&n[0]["title"], &n[0]["url"], &n[0]["kind"]), (&json!("Owner put you on App as Designer"), &json!(format!("/projects/{}", app["id"].as_str().unwrap())), &json!("assigned")));

    let mine = cond("mine", "eq", true);
    assert_eq!(names(&ann, mine.clone()).await, ["App"]); assert_eq!(names(&ann, json!({})).await.len(), 3); assert!(names(&t, mine.clone()).await.is_empty());
    let role = |r: &Value| cond("my_roles", "contains", r["id"].clone());
    assert_eq!(names(&ann, role(&design)).await, ["App"]); assert!(names(&ann, role(&write)).await.is_empty(), "someone else's role isn't mine");
    assert_eq!(names(&t, cond("roles", "contains", write["id"].clone())).await, ["App"]); assert_eq!(names(&t, cond("people", "contains", bob.user.clone())).await, ["App"]);
    // Work on its board makes a project someone's too, until it is taken away.
    let item = t.post(&format!("/boards/{}/items", board["id"].as_str().unwrap()), json!({"group_id": full["groups"][0]["id"], "name": "Photos", "cells": {"owner": [{"kind": "user", "id": ann.user}]}})).await;
    assert_eq!(names(&ann, mine.clone()).await, ["App", "Site"]);
    t.del(&format!("/items/{}", item["id"].as_str().unwrap())).await; assert_eq!(names(&ann, mine.clone()).await, ["App"]);
    t.del(&format!("/r/project_members/{}", seat["id"].as_str().unwrap())).await; assert!(names(&ann, mine.clone()).await.is_empty());
    t.patch(&format!("/r/projects/{}", site["id"].as_str().unwrap()), json!({"manager_id": ann.user})).await; assert_eq!(names(&ann, mine).await, ["Site"]);
    // Nobody is told about what they did themselves.
    t.post("/r/project_members", json!({"project_id": app["id"], "user_id": t.user})).await; run(&t).await; assert_eq!(t.get("/notifications").await["data"], json!([]));
}

#[tokio::test(flavor = "multi_thread")]
async fn own_objects_get_a_place_and_grow() {
    let t = boot().await; let id = |v: &Value| v["id"].as_str().unwrap().to_string();
    let site = t.post("/r/object_types", json!({"key": "site", "name": "Site", "properties": [{"key": "city", "name": "City", "type": "text"}]})).await;
    let car = t.post("/r/object_types", json!({"key": "vehicle", "name": "Vehicle", "plural": "Vehicles", "icon": "car", "properties": [
        {"key": "name", "name": "Name", "type": "text"}, {"key": "plate", "name": "Plate", "type": "text", "required": true}, {"key": "state", "name": "State", "type": "enum", "of": ["In use", "In repair", "In use"]}, {"key": "position", "name": "Position", "type": "num"},
        {"key": "service", "name": "Next service", "type": "date"}, {"key": "driver", "name": "Driver", "type": "people"}, {"key": "client", "name": "Client", "type": "record", "of": "companies"}, {"key": "home", "name": "Home site", "type": "object", "of": "site"}]})).await;
    let van = t.post("/r/object_types", json!({"key": "van", "name": "Van", "parent_key": "vehicle", "properties": [{"key": "load", "name": "Load", "type": "num"}]})).await;
    let b = t.post(&format!("/object-types/{}/board", id(&car)), json!({})).await; let at = format!("/boards/{}", id(&b));
    let full = t.get(&at).await; assert_eq!((&full["board"]["name"], &full["board"]["item_name"]), (&json!("Vehicles"), &json!("Vehicle")));
    let types = |f: &Value| f["columns"].as_array().unwrap().iter().filter(|c| c["scope"] == "item").map(|c| format!("{}:{}", c["key"].as_str().unwrap(), c["type"].as_str().unwrap())).collect::<Vec<_>>();
    assert_eq!(types(&full), ["plate:text", "state:status", "position_value:number", "service:date", "driver:people", "client:record"], "a link waits until the other object has a place");
    let state = full["columns"].as_array().unwrap().iter().find(|c| c["key"] == "state").unwrap().clone(); assert_eq!(state["settings"]["options"].as_array().unwrap().len(), 2);
    assert_eq!(full["views"].as_array().unwrap().iter().map(|v| v["type"].as_str().unwrap()).collect::<Vec<_>>(), ["table", "kanban", "calendar"]);
    // Records are ordinary items: the API, filters and exports work at once.
    t.post(&format!("/boards/{}/items", b["id"].as_str().unwrap()), json!({"group_id": full["groups"][0]["id"], "name": "Van 7", "cells": {"plate": "ZH 1", "state": state["settings"]["options"][1]["id"]}})).await;
    let homes = t.post(&format!("/object-types/{}/board", id(&site)), json!({"name": "Depots"})).await;
    let full = t.get(&at).await; let link = full["columns"].as_array().unwrap().iter().find(|c| c["key"] == "home").expect("the waiting link joined").clone(); assert_eq!((&link["type"], &link["settings"]["board_ids"]), (&json!("relation"), &json!([homes["id"]])));
    // A kind of it inherits; a property added to the parent reaches both; one that was removed by hand stays away.
    let vb = t.post(&format!("/object-types/{}/board", id(&van)), json!({})).await; let van_at = format!("/boards/{}", id(&vb)); assert!(types(&t.get(&van_at).await).contains(&"plate:text".to_string()));
    t.del(&format!("/columns/{}", state["id"].as_str().unwrap())).await;
    let mut props = car["properties"].as_array().unwrap().clone(); props.retain(|p| p["key"] != "plate"); props.push(json!({"key": "colour", "name": "Colour", "type": "text"}));
    t.patch(&format!("/r/object_types/{}", id(&car)), json!({"properties": props})).await;
    let now = types(&t.get(&at).await); assert!(now.contains(&"colour:text".into()) && now.contains(&"plate:text".into()) && !now.contains(&"state:status".into()), "{now:?}"); assert!(types(&t.get(&van_at).await).contains(&"colour:text".to_string()));
    let o = t.get("/ontology").await; assert_eq!(o["objects"].as_array().unwrap().iter().find(|x| x["key"] == "vehicle").unwrap()["count"], 1);
    let guest = join(&t, "eve@example.com", "viewer").await; assert_eq!(guest.req(Method::POST, &format!("/object-types/{}/board", id(&car)), json!({})).await.0, StatusCode::FORBIDDEN);
    assert_eq!(t.req(Method::POST, &format!("/object-types/{}/board", uuid::Uuid::new_v4()), json!({})).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread")]
async fn everything_leaves_in_one_archive() {
    let t = boot().await; let ws = t.get("/r/workspaces").await["data"][0]["id"].clone();
    t.post("/r/companies", json!({"name": "=Harbour, Ltd"})).await;
    for _ in 0..2 { t.post("/boards", json!({"name": "Plan / Q1", "workspace_id": ws})).await; }
    let body = "--X\r\nContent-Disposition: form-data; name=\"file\"; filename=\"../Offer ü.txt\"\r\nContent-Type: text/plain\r\n\r\nhello\r\n--X--\r\n";
    let r = t.router.clone().oneshot(Request::post("/api/v1/files").header("cookie", &t.cookie).header("x-keystead", "1").header("content-type", "multipart/form-data; boundary=X").body(Body::from(body)).unwrap()).await.unwrap(); assert!(r.status().is_success());
    // Browsers ask for compression, and the stream has to end cleanly under it too.
    let r = t.router.clone().oneshot(Request::get("/api/v1/org/export?format=zip").header("cookie", &t.cookie).header("accept-encoding", "gzip").body(Body::empty()).unwrap()).await.unwrap(); assert!(axum::body::to_bytes(r.into_body(), 1 << 26).await.unwrap().len() > 1000);
    let (s, b) = bytes(&t, "/org/export?format=zip").await; assert_eq!(s, StatusCode::OK);
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(b)).unwrap(); let names: Vec<String> = z.file_names().map(|n| n.unwrap().into_owned()).collect();
    assert!(names.iter().all(|n| !n.contains("..") && !n.starts_with('/'))); assert_eq!(names.iter().filter(|n| n.starts_with("boards/Plan _ Q1")).count(), 2, "{names:?}"); assert!(!names.contains(&"missing.txt".to_string()) && names.contains(&"tables/files.csv".to_string()));
    let mut read = |n: &str| { let mut s = String::new(); z.by_name(n).unwrap().read_to_string(&mut s).unwrap(); s };
    assert_eq!(read(names.iter().find(|n| n.starts_with("files/")).unwrap()), "hello"); assert!(read("tables/companies.csv").contains("\"'=Harbour, Ltd\""));
    let all: Value = serde_json::from_str(&read("everything.json")).unwrap(); assert_eq!(all["format"], "keystead-export"); assert_eq!(all["data"]["companies"].as_array().unwrap().len(), 1); let text = all.to_string(); assert!(!text.contains("password_hash") && !text.contains("storage_key"));
    // A backup token opens the export and nothing else; no other token opens it.
    let made = |scope: &'static str| json!({"name": scope, "scope": scope}); let call = |token: String, path: &'static str| { let r = t.router.clone(); async move { r.oneshot(Request::get(format!("/api/v1{path}")).header("authorization", format!("Bearer {token}")).body(Body::empty()).unwrap()).await.unwrap().status() } };
    let key = |v: Value| v["token"].as_str().unwrap().to_string(); let (backup, write) = (key(t.post("/auth/tokens", made("backup")).await), key(t.post("/auth/tokens", made("write")).await));
    assert_eq!((call(backup.clone(), "/org/export?format=zip").await, call(backup.clone(), "/boards").await, call(backup, "/auth/me").await, call(write, "/org/export").await), (StatusCode::OK, StatusCode::FORBIDDEN, StatusCode::FORBIDDEN, StatusCode::FORBIDDEN));
    let adm = join(&t, "adm@example.com", "admin").await; assert_eq!(adm.req(Method::POST, "/auth/tokens", made("backup")).await.0, StatusCode::UNPROCESSABLE_ENTITY); assert_eq!(bytes(&adm, "/org/export?format=zip").await.0, StatusCode::FORBIDDEN);
    assert_eq!(bytes(&t, "/org/export?format=rar").await.0, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_calendar_address_shows_one_persons_work() {
    let t = boot().await; let ann = join(&t, "ann@example.com", "member").await; let ws = t.get("/r/workspaces").await["data"][0]["id"].clone();
    let b = t.post("/boards", json!({"name": "Work", "workspace_id": ws})).await; let g = t.get(&format!("/boards/{}", b["id"].as_str().unwrap())).await["groups"][0]["id"].clone();
    for (n, u) in [("Ann, first", &ann.user), ("Not hers", &t.user)] { t.post(&format!("/boards/{}/items", b["id"].as_str().unwrap()), json!({"group_id": g, "name": n, "cells": {"owner": [{"kind": "user", "id": u}], "due_date": {"date": "2031-03-31"}}})).await; }
    assert_eq!(ann.get("/calendar-feed").await["on"], false);
    let path = |v: &Value| v["url"].as_str().unwrap().split("/api/v1").nth(1).unwrap().to_string();
    let first = path(&ann.post("/calendar-feed", json!({})).await); let out = T { cookie: String::new(), ..t.fork() };
    let (s, body) = bytes(&out, &first).await; let text = String::from_utf8(body).unwrap(); assert_eq!(s, StatusCode::OK);
    assert!(text.contains("SUMMARY:Ann\\, first\r\n") && text.contains("DTSTART;VALUE=DATE:20310331\r\n") && !text.contains("Not hers"), "{text}"); assert!(ann.get("/calendar-feed").await["read_at"].is_string());
    let second = path(&ann.post("/calendar-feed", json!({})).await); assert_eq!(bytes(&out, &first).await.0, StatusCode::NOT_FOUND, "a new address ends the old one"); assert_eq!(bytes(&out, &second).await.0, StatusCode::OK);
    t.patch(&format!("/org/members/{}", ann.user), json!({"active": false})).await; assert_eq!(bytes(&out, &second).await.0, StatusCode::NOT_FOUND, "gone with the person");
    t.patch(&format!("/org/members/{}", ann.user), json!({"active": true})).await; let ann = T { cookie: ann.cookie.clone(), ..ann };
    if ann.req(Method::DELETE, "/calendar-feed", Value::Null).await.0.is_success() { assert_eq!(bytes(&out, &second).await.0, StatusCode::NOT_FOUND); }
}

#[tokio::test(flavor = "multi_thread")]
async fn colleagues_see_a_status_until_it_ends() {
    let t = boot().await; let ann = join(&t, "ann@example.com", "member").await; let me = &ann.user;
    let seen = |v: Value| v.as_array().unwrap().iter().find(|m| m["user_id"] == **me).unwrap().clone();
    ann.patch("/auth/me", json!({"settings": {"status": {"kind": "busy", "note": "Budget", "until": "2099-01-01T00:00:00Z"}}})).await; assert_eq!(seen(t.get("/org/members").await)["status"]["note"], "Budget");
    ann.patch("/auth/me", json!({"settings": {"status": {"kind": "busy", "until": "2020-01-01T00:00:00Z"}}})).await; assert!(seen(t.get("/org/members").await)["status"].is_null());
    for bad in [json!({"kind": "asleep"}), json!({"kind": "busy", "until": "soon"}), json!({"kind": "busy", "note": "x".repeat(81)}), json!("busy")] { assert_eq!(ann.req(Method::PATCH, "/auth/me", json!({"settings": {"status": bad}})).await.0, StatusCode::UNPROCESSABLE_ENTITY); }
    ann.patch("/auth/me", json!({"settings": {"status": null}})).await;
    let day = |n: i64| (chrono::Utc::now().date_naive() + chrono::Duration::days(n)).to_string();
    let off = ann.post("/r/time_off", json!({"kind": "vacation", "start_date": day(-1), "end_date": day(2)})).await; assert!(seen(t.get("/org/members").await)["away_until"].is_null(), "only once it is approved");
    t.patch(&format!("/r/time_off/{}", off["id"].as_str().unwrap()), json!({"status": "approved"})).await; assert_eq!(seen(t.get("/org/members").await)["away_until"], day(2));
}

/// A task needs a name and nothing else: place, person and date find their columns.
#[tokio::test]
async fn a_task_from_its_name_alone() {
    let t = boot().await; let ann = join(&t, "ann@example.com", "member").await; let guest = join(&t, "guest@client.example", "guest").await; let ws = t.get("/r/workspaces").await["data"][0]["id"].clone();
    let (s, v) = t.req(Method::POST, "/tasks", json!({"name": "Too early"})).await; assert_eq!((s, &v["error"]["field"]), (StatusCode::UNPROCESSABLE_ENTITY, &json!("board_id")), "{v}");
    let b = t.post("/boards", json!({"name": "Plain", "workspace_id": ws, "template": "blank"})).await; t.post("/boards", json!({"name": "Other", "workspace_id": ws, "template": "blank"})).await;
    // Two places and none used yet: it asks instead of guessing.
    t.fails(Method::POST, "/tasks", json!({"name": "Where?"}), 422).await;
    let a = t.post("/boards", json!({"name": "Site", "workspace_id": ws, "template": "project_plan"})).await; let co = t.post("/r/companies", json!({"name": "Harbour"})).await; let p = t.post("/r/projects", json!({"name": "Site", "status": "active", "board_id": a["id"], "company_id": co["id"]})).await; let bare = t.post("/r/projects", json!({"name": "No board"})).await;
    let v = t.post("/tasks", json!({"name": "  Send the draft ", "project_id": p["id"], "due": "2031-03-03"})).await; assert_eq!((&v["name"], &v["board_id"], &v["people"]), (&json!("Send the draft"), &a["id"], &json!([t.user])), "{v}");
    let w = t.get("/my-work").await; assert!(w["buckets"]["later"].as_array().unwrap().iter().any(|i| i["id"] == v["id"] && i["date"].as_str().is_some_and(|d| d.starts_with("2031-03-03"))), "{w}");
    let l = t.get("/tasks/places").await; assert_eq!((&l["data"][0]["board_id"], &l["data"][0]["project"]["client"], &l["data"][0]["date"]), (&a["id"], &json!("Harbour"), &json!(true)), "{l}");
    // Said nothing about where: the same place as last time. Somebody else hears that it is theirs.
    let v = t.post("/tasks", json!({"name": "Call them", "people": [ann.user]})).await; assert_eq!(v["board_id"], a["id"]); run(&t).await; assert!(ann.get("/notifications").await.to_string().contains("Call them")); assert!(ann.get("/my-work").await.to_string().contains("Call them"));
    let v = t.post("/tasks", json!({"name": "Nobody yet", "people": []})).await; assert_eq!(v["people"], json!([]));
    for bad in [json!({"name": " "}), json!({"name": "x", "project_id": bare["id"]}), json!({"name": "x", "board_id": b["id"], "due": "2031-03-03"})] { t.fails(Method::POST, "/tasks", bad, 422).await; }
    t.fails(Method::POST, "/tasks", json!({"name": "x", "board_id": "00000000-0000-4000-8000-000000000001"}), 404).await; t.fails(Method::POST, "/tasks", json!({"name": "x", "when": "now"}), 400).await;
    // Somebody from outside without work rights neither sees the places nor adds to them.
    guest.fails(Method::GET, "/tasks/places", Value::Null, 403).await; guest.fails(Method::POST, "/tasks", json!({"name": "x", "board_id": a["id"]}), 403).await;
}
