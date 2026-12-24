//! People from outside on a board: what they see, what they can add, and how they ask for more.
mod common; mod kit;
use axum::http::StatusCode;
use common::{T, boot};
use kit::*;
use serde_json::{Value, json};

async fn code(t: &T, m: &str, p: &str, b: Value) -> StatusCode { t.req(m.parse().unwrap(), p, b).await.0 }
async fn names(t: &T, b: &Board) -> Vec<String> { let v = t.post(&format!("/boards/{}/items/query", b.id), json!({"limit": 100})).await; let mut n: Vec<String> = v["data"].as_array().unwrap().iter().map(|x| x["name"].as_str().unwrap().into()).collect(); n.sort(); n }
async fn accept(t: &T, url: &str, email: &str) -> T {
    let token = url.rsplit('/').next().unwrap(); let (s, h, v) = raw(t, "POST".parse().unwrap(), &format!("/auth/invite/{token}"), &[], json!({"name": email, "password": PASSWORD})).await; assert!(s.is_success(), "{v}");
    T { cookie: session(&h), user: v["user_id"].as_str().unwrap().into(), ..t.fork() }
}
async fn people(t: &T, b: &Board) -> String { let v = t.post(&format!("/boards/{}/columns", b.id), json!({"name": "Helpers", "type": "people"})).await; v["key"].as_str().unwrap().into() }

#[tokio::test]
async fn a_guest_sees_what_they_are_on_and_nothing_else() {
    let t = boot().await; let b = board(&t, "private").await; let who = people(&t, &b).await; let one = item(&t, &b, json!({"name": "Mine"})).await; let secret = item(&t, &b, json!({"name": "Secret"})).await; let part = item(&t, &b, json!({"name": "Part", "parent_id": one})).await;
    t.post("/updates", json!({"object_type": "item", "object_id": secret, "body_text": "hush"})).await; t.post("/updates", json!({"object_type": "board", "object_id": b.id, "body_text": "board talk"})).await;
    let i = t.post(&format!("/boards/{}/guests", b.id), json!({"email": "gil@outside.example"})).await; assert_eq!(t.get(&format!("/boards/{}/guests", b.id)).await["data"][0]["scope"], "assigned");
    let gil = accept(&t, i["url"].as_str().unwrap(), "gil@outside.example").await;
    assert!(names(&gil, &b).await.is_empty()); assert_eq!(code(&gil, "GET", &format!("/items/{one}"), Value::Null).await, StatusCode::NOT_FOUND);
    set(&t, one, json!({who.clone(): [{"id": gil.user}]})).await; run(&t).await;
    assert_eq!(names(&gil, &b).await, ["Mine"]); assert_eq!(code(&gil, "GET", &format!("/items/{part}"), Value::Null).await, StatusCode::OK, "its subitems too");
    assert!(gil.get("/notifications").await["data"].as_array().unwrap().iter().any(|n| n["kind"] == "assigned" && n["object_id"] == json!(one)));
    assert!(gil.get("/my-work").await.to_string().contains("Mine")); assert_eq!(gil.get("/portal").await["boards"][0]["items"], 1);
    // Nothing about the rest shows through: not by id, comments, activity, files, search or export.
    for p in [format!("/items/{secret}"), format!("/updates?object_type=item&object_id={secret}")] { assert_eq!(code(&gil, "GET", &p, Value::Null).await, StatusCode::NOT_FOUND, "{p}"); }
    for p in [format!("/boards/{}", b.id), format!("/boards/{}/summary", b.id), format!("/events?board_id={}", b.id), "/search?q=Secret".into(), "/my-work".into(), format!("/updates?object_type=board&object_id={}", b.id), format!("/boards/{}/files", b.id)] {
        let (s, v) = gil.req("GET".parse().unwrap(), &p, Value::Null).await; assert!(!v.to_string().contains("Secret") && !v.to_string().contains("hush") && !v.to_string().contains("board talk"), "{p} {s} {v}");
    }
    // They do their part: change it, talk about it, add to it. Not the board.
    gil.patch(&format!("/items/{one}"), json!({"name": "Mine, started"})).await; gil.post("/updates", json!({"object_type": "item", "object_id": one, "body_text": "See https://example.com/plan"})).await;
    let new = gil.post(&format!("/boards/{}/items", b.id), json!({"name": "From outside"})).await; assert_eq!(names(&gil, &b).await, ["From outside", "Mine, started"]); assert!(new["id"].is_string());
    assert!(code(&gil, "POST", &format!("/boards/{}/columns", b.id), json!({"name": "X", "type": "text"})).await.is_client_error()); assert!(code(&gil, "PATCH", &format!("/items/{secret}"), json!({"name": "Got you"})).await.is_client_error());
    assert!(code(&gil, "POST", &format!("/boards/{}/guests", b.id), json!({"email": "pal@outside.example"})).await.is_client_error());
    // Tagging shows them one more. Taking them off the board takes all of it.
    t.post("/updates", json!({"object_type": "item", "object_id": secret, "body_text": "@gil look", "mentions": [gil.user]})).await; assert_eq!(code(&gil, "GET", &format!("/items/{secret}"), Value::Null).await, StatusCode::OK);
    assert!(gil.get("/notifications").await["data"].as_array().unwrap().iter().any(|n| n["kind"] == "mention"));
    let list: Vec<Value> = t.get(&format!("/boards/{}", b.id)).await["members"].as_array().unwrap().iter().filter(|m| m["user_id"] != json!(gil.user)).map(|m| json!({"user_id": m["user_id"], "access": m["access"]})).collect();
    t.req("PUT".parse().unwrap(), &format!("/boards/{}/members", b.id), json!(list)).await; for i in [one, secret] { assert_eq!(code(&gil, "GET", &format!("/items/{i}"), Value::Null).await, StatusCode::NOT_FOUND); }
}
#[tokio::test]
async fn asking_for_access() {
    let t = boot().await; let pm = join(&t, "pm@example.com", "manager").await; let other = join(&t, "other@example.com", "manager").await; let b = board(&t, "private").await; let a = item(&t, &b, json!({"name": "Alpha"})).await; item(&t, &b, json!({"name": "Beta"})).await;
    let p = t.post("/r/projects", json!({"name": "Site", "manager_id": pm.user, "board_id": b.id})).await; let b2 = board(&t, "private").await;
    let i = t.post(&format!("/boards/{}/guests", b2.id), json!({"email": "gil@outside.example"})).await; let gil = accept(&t, i["url"].as_str().unwrap(), "gil@outside.example").await;
    // The same answer for what exists and what doesn't.
    let ask = async |k: &str, id: Value| gil.post("/access-requests", json!({"object_type": k, "object_id": id, "note": "I have the photos"})).await; assert_eq!(ask("item", json!(uuid::Uuid::new_v4())).await, ask("item", json!(a)).await); ask("item", json!(a)).await;
    let of = async |x: &T| x.get("/access-requests?status=open").await["data"].as_array().unwrap().clone(); assert_eq!((of(&pm).await.len(), of(&other).await.len(), of(&gil).await.len()), (1, 0, 0));
    let r = of(&pm).await[0].clone(); assert_eq!((&r["title"], &r["note"]), (&json!("Alpha"), &json!("I have the photos"))); assert!(pm.get("/notifications").await["data"].to_string().contains("asks for access to Alpha"));
    let at = format!("/access-requests/{}/decide", r["id"].as_str().unwrap()); assert_eq!(code(&other, "POST", &at, json!({"grant": true})).await, StatusCode::NOT_FOUND); assert_eq!(code(&gil, "POST", &at, json!({"grant": true})).await, StatusCode::NOT_FOUND);
    pm.post(&at, json!({"grant": true, "access": "editor"})).await; assert_eq!(names(&gil, &b).await, ["Alpha"]); assert_eq!(code(&pm, "POST", &at, json!({"grant": false})).await, StatusCode::CONFLICT);
    assert!(gil.get("/notifications").await["data"].to_string().contains("You now have access to Alpha"));
    // The whole project, if its manager says so.
    ask("project", p["id"].clone()).await; let r = of(&pm).await[0].clone(); pm.post(&format!("/access-requests/{}/decide", r["id"].as_str().unwrap()), json!({"grant": true, "scope": "all", "access": "viewer"})).await; assert_eq!(names(&gil, &b).await, ["Alpha", "Beta"]);
    // Declined is declined, and says nothing about what it was.
    let c = board(&t, "private").await; ask("board", json!(c.id)).await; let r = of(&t).await[0].clone(); t.post(&format!("/access-requests/{}/decide", r["id"].as_str().unwrap()), json!({"grant": false})).await; assert_eq!(code(&gil, "GET", &format!("/boards/{}", c.id), Value::Null).await, StatusCode::NOT_FOUND);
}
#[tokio::test]
async fn invitations_add_up_and_can_be_taken_back() {
    let t = boot().await; let (a, b) = (board(&t, "private").await, board(&t, "private").await); let x = item(&t, &a, json!({"name": "Shown"})).await; item(&t, &a, json!({"name": "Hidden"})).await; item(&t, &b, json!({"name": "All"})).await;
    let mail = |s: &str| json!({"email": "ida@outside.example", "scope": s}); let mut first = mail("assigned"); first["item_ids"] = json!([x]); t.post(&format!("/boards/{}/guests", a.id), first).await;
    let i = t.post(&format!("/boards/{}/guests", b.id), mail("all")).await; let ida = accept(&t, i["url"].as_str().unwrap(), "ida@outside.example").await; assert_eq!((names(&ida, &a).await, names(&ida, &b).await), (vec!["Shown".to_string()], vec!["All".to_string()]));
    let i = t.post(&format!("/boards/{}/guests", a.id), json!({"email": "no@outside.example"})).await; let id = i["id"].as_str().unwrap(); t.del(&format!("/boards/{}/guests/{id}", a.id)).await; assert_eq!(t.get(&format!("/boards/{}/guests", a.id)).await["data"], json!([]));
    let me = join(&t, "mo@example.com", "member").await; assert!(code(&t, "PUT", &format!("/boards/{}/members", a.id), json!([{"user_id": me.user, "scope": "assigned"}])).await.is_client_error());
}
