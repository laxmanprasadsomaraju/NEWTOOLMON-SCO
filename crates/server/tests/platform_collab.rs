mod common; mod kit;
use axum::{body::Body, http::{Method, Request, StatusCode}};
use common::{T, boot};
use common::Leaks as _;
use futures::StreamExt;
use kit::*;
use serde_json::{Value, json};
use std::time::Duration;
use tower::ServiceExt;

#[tokio::test]
async fn comments_are_clean_seen_by_the_right_people_and_reach_them() {
    let t = boot().await; let b = board(&t, "main").await; let p = board(&t, "private").await; let ann = join(&t, "ann@example.com", "member").await; let view = join(&t, "v@example.com", "viewer").await;
    let i = item(&t, &b, json!({"name": "Card"})).await; let h = item(&t, &p, json!({"name": "Hidden"})).await;
    let body = |href: &str| json!({"type": "doc", "content": [{"type": "paragraph", "attrs": {"onclick": "evil()"}, "content": [{"type": "text", "text": "see", "marks": [{"type": "link", "attrs": {"href": href}}]}, {"type": "mention", "attrs": {"id": ann.user, "label": "Ann"}}]}]});
    for bad in [body("javascript:alert(1)"), json!({"type": "doc", "content": [{"type": "script", "content": [{"type": "text", "text": "x"}]}]})] { let (s, v) = t.req(Method::POST, "/updates", json!({"object_type": "item", "object_id": i, "body": bad})).await; assert!(s.is_client_error() || !(v.to_string().contains("javascript:") || v.to_string().contains("script")), "{v}"); }
    let before = ann.get("/notifications").await["unread"].as_i64().unwrap(); if before > 0 { ann.post("/notifications/read", json!({"all": true})).await; }
    let u = t.post("/updates", json!({"object_type": "item", "object_id": i, "body": body("https://ok.test/")})).await; let s = u.to_string(); assert!(!s.contains("onclick"), "{s}");
    let uid = u["id"].as_str().unwrap().to_string(); assert!(t.post("/updates", json!({"object_type": "item", "object_id": i, "parent_id": uid, "body": body("https://ok.test/")})).await.to_string().contains("https://ok.test/"));
    let n = ann.get("/notifications").await; assert_eq!((&n["unread"], &n["data"][0]["kind"]), (&json!(2), &json!("mention")));
    // Mentioning someone doesn't let them in, and doesn't tell them.
    t.post("/updates", json!({"object_type": "item", "object_id": h, "body_text": "hey", "mentions": [ann.user]})).await; assert_eq!(ann.get("/notifications").await["unread"], 2);
    for (m, path, b) in [(Method::GET, format!("/updates?object_type=item&object_id={h}"), Value::Null), (Method::POST, "/updates".into(), json!({"object_type": "item", "object_id": h, "body_text": "x"}))] { assert_eq!(ann.req(m, &path, b).await.0, StatusCode::NOT_FOUND); }
    assert_eq!(view.req(Method::POST, "/updates", json!({"object_type": "item", "object_id": i, "body_text": "x"})).await.0, StatusCode::FORBIDDEN);
    assert!(ann.req(Method::PATCH, &format!("/updates/{uid}"), json!({"body_text": "mine now"})).await.0.is_client_error());
    ann.put(&format!("/updates/{uid}/reactions/%F0%9F%91%8D"), json!({})).await; let l = t.get(&format!("/updates?object_type=item&object_id={i}")).await; let row = l["data"].as_array().unwrap().iter().find(|r| r["id"] == json!(uid)).unwrap().clone(); assert_eq!(row["reactions"][0]["user_ids"], json!([ann.user]));
    let todo = t.post("/updates", json!({"object_type": "item", "object_id": i, "body_text": "please check", "assigned_to": ann.user})).await; assert_eq!(ann.get("/updates?assigned_to=me").await["data"].as_array().unwrap().len(), 1);
    ann.post(&format!("/updates/{}/resolve", todo["id"].as_str().unwrap()), json!({})).await; t.post(&format!("/updates/{uid}/pin"), json!({})).await;

    let nid = n["data"][0]["id"].as_str().unwrap().to_string(); ann.post(&format!("/notifications/{nid}/snooze"), json!({"until": chrono::Utc::now() + chrono::TimeDelta::hours(1)})).await; assert_eq!(ann.get("/notifications?snoozed=true").await["data"].as_array().unwrap().len(), 1);
    assert_eq!(t.req(Method::POST, &format!("/notifications/{nid}/archive"), json!({})).await.0, StatusCode::NOT_FOUND, "not yours"); ann.post("/notifications/read", json!({"all": true})).await; assert_eq!(ann.get("/notifications").await["unread"], 0);
    // Access withdrawn later: the content goes.
    sql(&t, &format!("update boards set visibility = 'private' where id = '{}'", b.id)).await; let s = ann.get("/notifications").await.to_string(); assert!(!s.contains("Card"), "{s}");
}

#[tokio::test]
async fn activity_hides_what_the_reader_may_not_see() {
    let t = boot().await; let b = board(&t, "main").await; let p = board(&t, "private").await; let ann = join(&t, "ann@example.com", "member").await;
    sql(&t, &format!("update columns set view_restricted_to = array['{}']::uuid[] where key = 'points'", t.user)).await;
    let i = item(&t, &b, json!({"name": "Open", "cells": {"points": 31337}})).await; set(&t, i, json!({"points": 31338, "status": "done"})).await; let h = item(&t, &p, json!({"name": "Topsecret"})).await;
    let s = ann.get("/events?limit=200").await.to_string(); assert!(s.contains("Open") && s.contains("cells.status") && !s.leaks("3133") && !s.contains("Topsecret"), "{s}");
    assert_eq!(ann.req(Method::GET, &format!("/events?object_type=item&object_id={h}"), Value::Null).await.0, StatusCode::NOT_FOUND); assert_eq!(ann.req(Method::GET, &format!("/events?board_id={}", p.id), Value::Null).await.0, StatusCode::NOT_FOUND);
    // Restricted values never enter the log, so not even the owner finds them there; that they changed is recorded.
    let own = t.get(&format!("/events?object_type=item&object_id={i}")).await.to_string(); assert!(own.contains("cells.points") && !own.leaks("3133"), "{own}"); assert_eq!(t.get("/events?limit=2").await["data"].as_array().unwrap().len(), 2);
}

async fn listen(t: &T) -> impl futures::Stream<Item = String> {
    let r = Request::get("/api/v1/events/stream").header("cookie", &t.cookie).body(Body::empty()).unwrap(); let res = t.router.clone().oneshot(r).await.unwrap(); assert_eq!(res.status(), 200);
    Box::pin(res.into_body().into_data_stream().map(|c| String::from_utf8_lossy(&c.unwrap()).to_string()))
}
async fn until(s: &mut (impl futures::Stream<Item = String> + Unpin), what: &str) -> String { let mut all = String::new(); tokio::time::timeout(Duration::from_secs(20), async { while !all.contains(what) { match s.next().await { Some(c) => all.push_str(&c), None => break } } }).await.unwrap_or_else(|_| panic!("no {what} in {all}")); all }
#[tokio::test]
async fn realtime_is_filtered_per_person_and_ends_with_the_session() {
    let t = boot().await; keystead_server::spawn_workers(&t.app); let b = board(&t, "main").await; let p = board(&t, "private").await; let ann = join(&t, "ann@example.com", "member").await; let mut else_ = t.fork(); else_.signup("else@example.com", "Other").await;
    tokio::time::sleep(Duration::from_millis(1500)).await; let mut s = listen(&ann).await;
    let hidden = item(&t, &p, json!({"name": "h"})).await; else_.post("/r/companies", json!({"name": "foreign"})).await; t.post("/updates", json!({"object_type": "board", "object_id": p.id, "body_text": "psst"})).await; let shown = item(&t, &b, json!({"name": "s"})).await;
    let got = until(&mut s, &shown.to_string()).await; assert!(!got.contains(&hidden.to_string()) && !got.contains("company") && !got.contains(&p.id.to_string()) && !got.contains(&t.org), "{got}");
    t.post("/updates", json!({"object_type": "item", "object_id": shown, "body_text": "x", "mentions": [ann.user]})).await; assert!(until(&mut s, "notified").await.contains("notification"));
    ann.post("/auth/logout", json!({})).await; tokio::time::timeout(Duration::from_secs(60), async { while s.next().await.is_some() {} }).await.expect("stream ends after logout");
}

#[tokio::test]
async fn whoever_has_a_doc_open_is_shown_to_those_who_may_see_it() {
    let t = boot().await; keystead_server::spawn_workers(&t.app); let (ann, bob) = (join(&t, "ann@example.com", "member").await, join(&t, "bob@example.com", "member").await); let mut far = t.fork(); far.signup("far@example.com", "Other").await;
    let open = t.post("/r/docs", json!({"title": "Open"})).await["id"].as_str().unwrap().to_string(); let own = ann.post("/r/docs", json!({"title": "Diary", "visibility": "private"})).await["id"].as_str().unwrap().to_string(); let tab = "5f0c1b9e-3f0b-4d0e-9d57-0a4c6f7f7c11";
    tokio::time::sleep(Duration::from_millis(1500)).await; let (mut b, mut f) = (listen(&bob).await, listen(&far).await); let before = t.get("/events?limit=200").await["data"].as_array().unwrap().len();
    ann.post(&format!("/docs/{own}/here"), json!({"tab": tab})).await; ann.post(&format!("/docs/{open}/here"), json!({"tab": tab, "version": 1, "anchor": 3, "head": 9})).await;
    let got = until(&mut b, &open).await; assert!(got.contains("\"here\"") && got.contains("\"head\":9") && got.contains(&ann.user) && !got.contains(&own) && !got.contains("example.com"), "{got}");
    for (who, doc) in [(&bob, &own), (&far, &open)] { assert_eq!(who.req(Method::POST, &format!("/docs/{doc}/here"), json!({"tab": tab})).await.0, StatusCode::NOT_FOUND); } assert_eq!(t.req(Method::POST, &format!("/docs/{open}/here"), json!({"tab": "me"})).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    far.post("/r/docs", json!({"title": "Mark"})).await; let there = until(&mut f, "created").await; assert!(!there.contains(&open), "{there}");
    assert_eq!(t.get("/events?limit=200").await["data"].as_array().unwrap().len(), before, "nothing is kept");
}
#[tokio::test]
async fn docs_keep_history_and_refuse_stale_writes() {
    let t = boot().await; let d = t.post("/r/docs", json!({"title": "One", "content": {"type": "doc", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "first words"}]}]}})).await; let p = format!("/r/docs/{}", d["id"].as_str().unwrap());
    let save = async |v: Option<&str>, title: &str| { let mut h = vec![("cookie", t.cookie.as_str()), ("x-keystead", "1")]; if let Some(v) = v { h.push(("if-match", v)); } let (s, _, b) = raw(&t, Method::PATCH, &p, &h, json!({"title": title})).await; (s.as_u16(), b["version"].clone()) };
    assert_eq!(save(Some("1"), "Two").await, (200, json!(2))); assert_eq!(save(Some("1"), "Lost").await.0, 409); assert_eq!(save(Some("\"2\""), "Three").await, (200, json!(3))); assert_eq!(save(Some("junk"), "x").await.0, 409); assert_eq!(save(None, "Four").await, (200, json!(4)));
    let v = t.get(&p.replace("/r/docs", "/docs").to_string().add("/versions")).await; assert_eq!((v["total"].clone(), &v["data"][0]["title"]), (json!(1), &json!("One")), "one snapshot per few minutes");
    let r = t.post(&p.replace("/r/docs", "/docs").add("/versions/1/restore"), json!({})).await; assert_eq!((&r["title"], &r["version"]), (&json!("One"), &json!(5))); assert_eq!(t.get(&p.replace("/r/docs", "/docs").add("/versions")).await["total"], 2);
    // The log says that the text changed; the words stay in the doc and its versions.
    t.patch(&p, json!({"content": {"type": "doc", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "zebra"}]}]}})).await; let log = t.get(&format!("/events?object_type=doc&object_id={}", d["id"].as_str().unwrap())).await; assert!(log["data"][0]["data"]["changes"].get("content").is_some() && !log.to_string().contains("zebra") && !log.to_string().contains("first words"), "{log}");
    assert_eq!(t.req(Method::PATCH, &p, json!({"content": {"type": "doc", "content": [{"type": "text", "text": "x", "marks": [{"type": "link", "attrs": {"href": "javascript:x"}}]}]}})).await.0, StatusCode::UNPROCESSABLE_ENTITY);
}
use std::ops::Add;

#[tokio::test]
async fn shared_links_show_the_public_side_only() {
    let t = boot().await; let ann = join(&t, "ann@example.com", "member").await; let co = t.post("/r/companies", json!({"name": "Buyer", "notes": "slow payer"})).await;
    let d = t.post("/r/documents", json!({"kind": "quote", "title": "Offer", "currency": "EUR", "company_id": co["id"]})).await; let did = d["id"].as_str().unwrap().to_string();
    sql(&t, &format!("insert into document_lines (document_id, name, quantity, unit_price, unit_cost) values ('{did}', 'Design', 2, 100, 61.17)")).await; sql(&t, &format!("update documents set status = 'sent', owner_id = '{}' where id = '{did}'", ann.user)).await;
    let link = async |b: Value| { let v = t.post("/share-links", b).await; v["token"].as_str().unwrap().to_string() }; let open = async |tok: &str, b: Value| { let (s, _, v) = raw(&t, Method::POST, &format!("/public/share/{tok}"), &[], b).await; (s, v) };
    let look = link(json!({"object_type": "document", "object_id": did, "password": "open sesame"})).await; assert_eq!(open(&look, json!({})).await.0, StatusCode::UNPROCESSABLE_ENTITY); assert_eq!(open(&look, json!({"password": "nope"})).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, v) = open(&look, json!({"password": "open sesame"})).await; assert_eq!(s, 200, "{v}"); let txt = v.to_string(); assert!(txt.contains("Design") && !txt.contains("61.17") && !txt.contains("cost") && !txt.contains("margin") && !txt.contains("slow payer") && !txt.contains(&ann.user) && !txt.contains(&t.org), "{txt}");
    for _ in 0..12 { open(&look, json!({"password": "guess"})).await; } assert_eq!(open(&look, json!({"password": "open sesame"})).await.0, StatusCode::TOO_MANY_REQUESTS);
    let decide = async |tok: &str, b: Value| raw(&t, Method::POST, &format!("/public/share/{tok}/decision"), &[], b).await.0; let yes = json!({"decision": "accepted", "name": "Bea Buyer"});
    let plain = link(json!({"object_type": "document", "object_id": did})).await; assert_eq!(decide(&plain, yes.clone()).await, StatusCode::FORBIDDEN);
    let sign = link(json!({"object_type": "document", "object_id": did, "access": "approve"})).await; assert_eq!(decide(&sign, json!({"decision": "maybe", "name": "x"})).await, StatusCode::UNPROCESSABLE_ENTITY); assert_eq!(decide(&sign, yes.clone()).await, 200); assert_eq!(decide(&sign, yes).await, StatusCode::CONFLICT);
    let now = t.get(&format!("/r/documents/{did}")).await; assert_eq!((&now["status"], &now["accepted_by_name"]), (&json!("accepted"), &json!("Bea Buyer")));

    let b = board(&t, "main").await; item(&t, &b, json!({"name": "Shown", "cells": {"status": "todo", "points": 987654}})).await; item(&t, &b, json!({"name": "Filtered", "cells": {"status": "done"}})).await; sql(&t, &format!("update columns set view_restricted_to = array['{}']::uuid[] where key = 'points'", t.user)).await;
    sql(&t, &format!("insert into views (board_id, name, type, settings) values ('{}', 'Public', 'table', '{{\"filter\": {{\"field\": \"status\", \"op\": \"ne\", \"value\": \"done\"}}}}')", b.id)).await; let view = one(&t, "select id from views where name = 'Public'").await["id"].clone();
    let tok = link(json!({"object_type": "board", "object_id": b.id, "view_id": view})).await; let (_, v) = open(&tok, json!({})).await; let txt = v.to_string(); assert!(txt.contains("Shown") && !txt.contains("Filtered") && !txt.leaks("987654"), "{txt}");
    let p = board(&t, "private").await; assert_eq!(ann.req(Method::POST, "/share-links", json!({"object_type": "board", "object_id": p.id})).await.0, StatusCode::NOT_FOUND); assert_eq!(ann.req(Method::GET, &format!("/share-links?object_type=board&object_id={}", p.id), Value::Null).await.0, StatusCode::NOT_FOUND);
    let id = t.get(&format!("/share-links?object_type=board&object_id={}", b.id)).await["data"][0]["id"].as_str().unwrap().to_string(); t.del(&format!("/share-links/{id}")).await; assert_eq!(open(&tok, json!({})).await.0, StatusCode::NOT_FOUND);
    sql(&t, "update share_links set expires_at = now() - interval '1 second'").await; assert_eq!(open(&plain, json!({})).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn custom_fields_are_checked() {
    let t = boot().await; let f = async |k: &str, ty: &str, x: Value| { let mut b = json!({"resource": "companies", "key": k, "name": k, "type": ty}); b.as_object_mut().unwrap().extend(x.as_object().unwrap().clone()); t.req(Method::POST, "/r/custom_fields", b).await };
    for (k, ty) in [("n", "number"), ("d", "date"), ("c", "checkbox"), ("u", "url"), ("e", "email"), ("w", "user"), ("x", "text")] { let (s, v) = f(k, ty, json!({})).await; assert_eq!(s, StatusCode::CREATED, "{v}"); }
    assert!(f("s", "select", json!({"settings": {"options": [{"id": "a", "label": "A"}]}})).await.0.is_success()); assert!(f("m", "multi_select", json!({"settings": {"options": [{"id": "a", "label": "A"}, {"id": "b", "label": "B"}]}})).await.0.is_success()); assert_eq!(f("bad key!", "text", json!({})).await.0, 422); assert_eq!(f("q", "teleport", json!({})).await.0, 422);
    let mk = async |c: Value| t.req(Method::POST, "/r/companies", json!({"name": "X", "custom": c})).await.0;
    assert_eq!(mk(json!({"n": 5, "d": "2026-01-31", "c": true, "u": "https://x.test", "e": "a@b.co", "w": t.user, "x": "hi", "s": "a", "m": ["a", "b"]})).await, 201);
    for bad in [json!({"n": "five"}), json!({"d": "2026-02-31"}), json!({"c": "perhaps"}), json!({"u": "javascript:x"}), json!({"e": "nope"}), json!({"w": uuid::Uuid::new_v4()}), json!({"s": "z"}), json!({"m": ["a", "z"]}), json!({"ghost": 1})] { assert_eq!(mk(bad.clone()).await, 422, "{bad}"); }
    assert!(f("req", "text", json!({"required": true})).await.0.is_success()); assert_eq!(mk(json!({})).await, 422); assert_eq!(mk(json!({"req": "ok"})).await, 201);
}

#[tokio::test]
async fn the_contract_is_well_formed() {
    let t = boot().await; let d = t.get("/openapi.json").await; assert_eq!(d["openapi"], "3.1.0");
    // Described from what the tests recorded; a recording of a few tests must not take the place of the rest.
    let told: serde_json::Map<String, Value> = serde_json::from_str(include_str!("../src/platform/shapes.json")).unwrap(); assert!(told.len() > 450, "{} calls are described", told.len());
    let mut ids = std::collections::HashSet::new(); let paths = d["paths"].as_object().unwrap();
    for (p, ops) in paths { for (m, op) in ops.as_object().unwrap() { if m == "parameters" { continue; }
        assert!(op["responses"].as_object().is_some_and(|r| !r.is_empty()), "{m} {p}"); assert!(ids.insert(op["operationId"].as_str().unwrap_or_else(|| panic!("{m} {p}")).to_string()), "duplicate id at {m} {p}");
        let want: Vec<&str> = p.split('/').filter_map(|s| s.strip_prefix('{').and_then(|s| s.strip_suffix('}'))).collect(); let have: Vec<&str> = [&op["parameters"], &ops["parameters"]].iter().filter_map(|v| v.as_array()).flatten().filter(|x| x["in"] == "path").map(|x| { assert_eq!(x["required"], true); x["name"].as_str().unwrap() }).collect(); assert_eq!(want.iter().collect::<std::collections::BTreeSet<_>>(), have.iter().collect(), "{m} {p}"); } }
    fn refs(v: &Value, out: &mut Vec<String>) { match v { Value::Object(m) => for (k, x) in m { if k == "$ref" { out.push(x.as_str().unwrap().into()); } else { refs(x, out); } }, Value::Array(a) => a.iter().for_each(|x| refs(x, out)), _ => {} } }
    let mut r = vec![]; refs(&d, &mut r); assert!(!r.is_empty()); for x in r { assert!(d.pointer(x.strip_prefix('#').unwrap()).is_some(), "{x}"); }
    let known: Vec<String> = paths.keys().map(|p| p.trim_start_matches("/api/v1").split('/').map(|s| if s.starts_with('{') { "{}" } else { s }).collect::<Vec<_>>().join("/")).collect();
    for f in ["src/auth.rs", "src/platform/account.rs", "src/platform/org.rs", "src/platform/updates.rs", "src/platform/notify.rs", "src/platform/feed.rs", "src/platform/docs.rs", "src/platform/share.rs", "src/automation/mod.rs", "src/automation/webhooks.rs"] {
        let src = std::fs::read_to_string(format!("{}/{f}", env!("CARGO_MANIFEST_DIR"))).unwrap(); for part in src.split("route(\"").skip(1) { let p: String = part.split('"').next().unwrap().split('/').map(|s| if s.starts_with('{') { "{}" } else { s }).collect::<Vec<_>>().join("/"); assert!(known.contains(&p), "{f}: {p} is not in the contract"); } }
}

#[tokio::test]
async fn a_description_is_not_written_over_what_somebody_else_saved() {
    let t = common::boot().await; let mut t = t; t.signup("d@example.com", "D").await; let b = kit::board(&t, "main").await; let i = kit::item(&t, &b, json!({"name": "Task"})).await; let p = format!("/items/{i}/description"); let text = |s: &str| json!({"type": "doc", "content": [{"type": "paragraph", "content": [{"type": "text", "text": s}]}]});
    // From nothing, then on what is there; key order doesn't matter.
    let v = t.put(&p, json!({"content": text("one"), "was": null})).await; assert_eq!(v["description"], text("one")); t.put(&p, json!({"content": text("two"), "was": text("one")})).await;
    assert_eq!(t.req(Method::PUT, &p, json!({"content": text("mine"), "was": text("one")})).await.0, StatusCode::CONFLICT); assert_eq!(t.req(Method::PUT, &p, json!({"content": text("mine"), "was": null})).await.0, StatusCode::CONFLICT); assert_eq!(t.get(&format!("/items/{i}")).await["description"], text("two"));
    // Programs that don't say it write as before.
    t.put(&p, json!({"content": text("three")})).await;
}
