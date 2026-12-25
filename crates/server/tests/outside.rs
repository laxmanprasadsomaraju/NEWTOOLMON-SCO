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

/// Links and lookups cross boards, so they must stop where a guest's sight stops: on both sides, over several links, in sums, filters, questions and exports.
#[tokio::test]
async fn nothing_travels_along_links_to_a_guest() {
    let t = boot().await; let b = board(&t, "private").await; let helpers = people(&t, &b).await; let secret_co = t.post("/r/companies", json!({"name": "Hidden Client Ltd", "phone": "555-HIDDEN"})).await;
    let types = json!([{"key": "car", "name": "Car", "fields": [{"key": "plate", "name": "Plate", "type": "text"}, {"key": "client", "name": "Client", "type": "record", "of": "companies"}, {"key": "phone", "name": "Phone", "type": "lookup", "through": "client", "field": "phone"},
            {"key": "cost", "name": "Cost", "type": "lookup", "through": "service.car", "field": "price", "agg": "sum"}, {"key": "jobs", "name": "Jobs", "type": "lookup", "through": "service.car", "field": "name", "agg": "list"}, {"key": "many", "name": "Many", "type": "lookup", "through": "service.car", "field": "name", "agg": "count"}, {"key": "twice", "name": "Twice", "type": "formula", "expression": "{Cost} * 2"}]},
        {"key": "service", "name": "Service", "fields": [{"key": "car", "name": "Car", "type": "object", "of": "car"}, {"key": "price", "name": "Price", "type": "num"}, {"key": "who", "name": "Who", "type": "people"}, {"key": "plate", "name": "Plate", "type": "lookup", "through": "car", "field": "plate"}, {"key": "carjobs", "name": "Car jobs", "type": "lookup", "through": "car", "field": "jobs"}, {"key": "tel", "name": "Tel", "type": "lookup", "through": "car", "field": "phone"}]}]);
    t.post("/model", json!({"document": {"types": types}})).await;
    let boards = t.get("/boards").await; let boards = boards["data"].as_array().or(boards.as_array()).unwrap().clone(); let of = |n: &str| boards.iter().find(|x| x["name"].as_str().is_some_and(|y| y.starts_with(n))).unwrap_or_else(|| panic!("{n} in {boards:?}"))["id"].as_str().unwrap().to_string(); let (cars, serv) = (of("Car"), of("Service"));
    for x in [&cars, &serv] { t.patch(&format!("/boards/{x}"), json!({"visibility": "private"})).await; }
    let add = async |b: &str, name: &str, cells: Value| t.post(&format!("/boards/{b}/items"), json!({"name": name, "cells": cells})).await["id"].as_str().unwrap().to_string();
    let open = add(&cars, "Open van", json!({"plate": "OPEN 1", "client": [secret_co["id"]]})).await; let dark = add(&cars, "Dark van", json!({"plate": "DARK 9"})).await;
    let mine = add(&serv, "Shown job", json!({"car": [open], "price": 10})).await; let other = add(&serv, "Buried job", json!({"car": [open], "price": 7013579})).await; let across = add(&serv, "Across job", json!({"car": [dark], "price": 5})).await;
    // One guest, on both boards, for what they are on: one car by being shown it, two services.
    let i = t.post(&format!("/boards/{}/guests", b.id), json!({"email": "gil@outside.example"})).await; let gil = accept(&t, i["url"].as_str().unwrap(), "gil@outside.example").await; let _ = helpers;
    t.post(&format!("/boards/{cars}/guests"), json!({"email": "gil@outside.example", "item_ids": [open]})).await; t.post(&format!("/boards/{serv}/guests"), json!({"email": "gil@outside.example"})).await;
    for x in [&mine, &across] { t.patch(&format!("/items/{x}"), json!({"cells": {"who": [{"id": gil.user}]}})).await; }
    let list = async |t: &T, b: &str, f: Value| t.post(&format!("/boards/{b}/items/query"), json!({"filter": f, "limit": 100})).await;
    let own = list(&t, &cars, Value::Null).await; let own = own["data"].as_array().unwrap().iter().find(|x| x["name"] == "Open van").unwrap().clone(); assert_eq!(own["computed"]["cost"].to_string().trim_matches('"').parse::<f64>().unwrap(), 7013589.0);
    let v = list(&gil, &cars, Value::Null).await; let c = &v["data"][0]["computed"]; assert_eq!(v["data"].as_array().unwrap().len(), 1, "{v}");
    let num = |v: &Value| v.to_string().trim_matches('"').parse::<f64>().unwrap(); assert_eq!((num(&c["cost"]), num(&c["many"]), num(&c["twice"]), c["jobs"].as_array().unwrap().len()), (10.0, 1.0, 20.0, 1), "{c}");
    let words = ["Buried", "Dark van", "DARK 9", "7013579", "7013589", "Hidden Client", "555-HIDDEN"]; let clean = |at: &str, v: &str| for w in words { assert!(!v.contains(w), "{at} shows {w}: {v}"); };
    clean("cars", &v.to_string()); clean("services", &list(&gil, &serv, Value::Null).await.to_string());
    for x in [&open, &mine, &across] { clean("item", &gil.get(&format!("/items/{x}")).await.to_string()); }
    for x in [&dark, &other] { assert_eq!(code(&gil, "GET", &format!("/items/{x}"), Value::Null).await, StatusCode::NOT_FOUND); }
    // Nor may a filter be used to feel for it.
    for f in [json!({"field": "cost", "op": "gt", "value": 100}), json!({"field": "many", "op": "gt", "value": 1}), json!({"field": "twice", "op": "gt", "value": 100})] { assert_eq!(list(&t, &cars, f.clone()).await["data"].as_array().unwrap().len(), 1, "{f}"); assert!(list(&gil, &cars, f.clone()).await["data"].as_array().unwrap().is_empty(), "{f}"); }
    assert!(list(&gil, &serv, json!({"field": "plate", "op": "contains", "value": "DARK"})).await["data"].as_array().unwrap().is_empty());
    for p in ["/r/links".into(), "/ontology".into(), "/model".into(), "/boards".into(), format!("/boards/{cars}"), format!("/boards/{cars}/summary"), format!("/boards/{serv}/summary"), format!("/boards/{cars}/export?format=csv"), format!("/boards/{serv}/export?format=csv"), format!("/graph/item/{open}"), format!("/graph/item/{mine}")] {
        let r = axum::http::Request::builder().uri(format!("/api/v1{p}")).header("cookie", &gil.cookie).body(axum::body::Body::empty()).unwrap(); let r = tower::ServiceExt::oneshot(gil.router.clone(), r).await.unwrap(); let s = r.status();
        let v = String::from_utf8_lossy(&axum::body::to_bytes(r.into_body(), 1 << 24).await.unwrap()).into_owned(); assert!(s.is_success() || s == 403 || s == 404, "{p} {s} {v}"); clean(&p, &v);
    }
    for (q, open) in [(json!({"source": format!("board:{cars}"), "measure": {"agg": "sum", "field": "cost"}}), 10.0), (json!({"source": format!("board:{serv}"), "measure": {"agg": "sum", "field": "price"}, "group_by": [{"field": "plate"}]}), 15.0)] {
        let (s, v) = gil.req("POST".parse().unwrap(), "/query", q).await; if s.is_success() { clean("query", &v.to_string()); assert_eq!(v["rows"].as_array().unwrap().iter().map(|r| num(&r["value"])).sum::<f64>(), open, "{v}"); } else { assert_eq!(s, 403, "{v}"); }
    }
}
