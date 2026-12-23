//! Many people at once: bulk sending, public forms, rooms.
mod common;
#[path = "common/biz.rs"] mod biz;
#[path = "common/sign.rs"] mod sign;
use axum::{body::Body, http::{Method, Request, header}};
use biz::id;
use common::{T, boot};
use serde_json::{Value, json};
use sign::Reply;
use tower::ServiceExt;

async fn template(t: &T, name: &str) -> Value { t.get("/r/agreement_templates?limit=50").await["data"].as_array().unwrap().iter().find(|x| x["name"] == name).unwrap().clone() }
/// A visitor without an account.
async fn anon(t: &T, m: Method, path: &str, grant: Option<&str>, body: Value) -> Reply {
    let mut r = Request::builder().method(m).uri(format!("/api/v1/public{path}")).header("content-type", "application/json"); if let Some(g) = grant { r = r.header("x-room-grant", g); }
    let r = t.router.clone().oneshot(r.body(if body.is_null() { Body::empty() } else { Body::from(body.to_string()) }).unwrap()).await.unwrap(); let cookie = r.headers().get(header::SET_COOKIE).map(|h| h.to_str().unwrap().to_string());
    Reply { status: r.status(), cookie, bytes: axum::body::to_bytes(r.into_body(), 1 << 24).await.unwrap().to_vec() }
}

#[tokio::test]
async fn bulk_send_reports_per_row() {
    let t = boot().await; let x = template(&t, "Media release").await; let p = format!("/agreement-templates/{}/bulk-send", id(&x));
    let row = |n: &str, e: &str, v: Value| json!({"recipients": [{"role_key": "person", "name": n, "email": e}], "values": v}); let good = json!({"occasion": "the fair", "use": "our website"});
    let rows = json!([row("Ada", "ada@sign.example", good.clone()), row("Bob", "not an address", good.clone()), row("Cat", "cat@sign.example", json!({"occasion": "the fair"})), row("Dan", "dan@sign.example", good)]);
    let v = t.post(&p, json!({"rows": rows, "dry_run": true})).await; let ok = |v: &Value| v["results"].as_array().unwrap().iter().map(|r| r["ok"].as_bool().unwrap()).collect::<Vec<_>>(); assert_eq!(ok(&v), [true, false, false, true], "{v}"); assert_eq!(t.get("/r/agreements").await["total"], 0); assert!(t.mailed("Ada").await.is_none());
    let v = t.post(&p, json!({"rows": rows})).await; assert_eq!(ok(&v), [true, false, false, true]); assert_eq!(v["sent"], 2); assert!(v["results"][2]["problems"].to_string().contains("custom.use")); assert_eq!(t.get("/r/agreements").await["total"], 2); assert!(t.mailed("Ada").await.is_some() && t.mailed("Cat").await.is_none());
    // The answer got lost and the request comes again: nobody gets a second copy, and a corrected row still goes out.
    let key = uuid::Uuid::new_v4(); let one = t.post(&p, json!({"rows": rows, "request_id": key})).await; assert_eq!(one["sent"], 2); let mails = t.mail_count("Ada").await;
    let mut fixed = rows.clone(); fixed[1]["recipients"][0]["email"] = json!("bob@sign.example"); let two = t.post(&p, json!({"rows": fixed, "request_id": key})).await;
    assert_eq!((ok(&two), &two["sent"], &two["results"][0]["agreement_id"]), (vec![true, true, false, true], &json!(1), &one["results"][0]["agreement_id"]), "{two}"); assert_eq!(t.mail_count("Ada").await, mails); assert_eq!(t.get("/r/agreements").await["total"], 5);
    t.fails(Method::POST, &p, json!({"rows": []}), 422).await; let v = t.member("vic", "viewer", &[]).await; v.fails(Method::POST, &p, json!({"rows": rows}), 403).await;
}

#[tokio::test]
async fn a_public_form_ends_in_a_signed_agreement() {
    let t = boot().await; let x = template(&t, "Media release").await; let link = format!("/agreement-templates/{}/public-link", id(&x));
    let quote = template(&t, "Proposal").await; t.fails(Method::POST, &format!("/agreement-templates/{}/public-link", id(&quote)), json!({}), 409).await; let m = t.member("max", "member", &[]).await; m.fails(Method::POST, &link, json!({}), 403).await;
    let url = t.post(&link, json!({})).await["url"].as_str().unwrap().to_string(); let p = format!("/agreement-forms/{}", url.rsplit('/').next().unwrap());
    let f = anon(&t, Method::GET, &p, None, Value::Null).await.json(); assert_eq!(f["values"].as_array().unwrap().len(), 2); assert_eq!(f["values"][0]["label"], "Occasion"); assert_eq!(f["recipient"]["role_key"], "person");
    assert_eq!(anon(&t, Method::POST, &p, None, json!({"name": "Ada", "email": "ada@sign.example", "values": {"occasion": "x"}})).await.status, 422); assert_eq!(anon(&t, Method::POST, &p, None, json!({"name": "Ada", "email": "nope", "values": {}})).await.status, 422);
    let r = anon(&t, Method::POST, &p, None, json!({"name": "Ada", "email": "ada@sign.example", "values": {"occasion": "the {{org.name}} fair", "use": "web"}})).await; assert_eq!(r.status, 201, "{}", r.json()); assert_eq!(r.json(), json!({"ok": true, "sent_to": "ada@sign.example"}), "no link in the answer, only in the mail");
    let s = t.mailed("Ada").await.unwrap(); let v = s.get().await; assert!(v["agreement"]["content"].to_string().contains("the {{org.name}} fair"), "what visitors type is text"); s.view().await;
    let own: serde_json::Map<String, Value> = v["fields"].as_array().unwrap().iter().filter(|f| matches!(f["kind"].as_str(), Some("checkbox" | "text"))).map(|f| (id(f).to_string(), if f["kind"] == "checkbox" { json!(true) } else { json!("Main street 1") })).collect(); let b = s.body(own.into()).await; assert_eq!(s.ok(Method::POST, "/finish", b).await["state"], "completed");
    // Published again, the old address dies; withdrawn, both do.
    t.post(&link, json!({})).await; assert_eq!(anon(&t, Method::GET, &p, None, Value::Null).await.status, 404); t.del(&link).await;
}

#[tokio::test]
async fn rooms_open_with_a_password_and_remember_visits() {
    let t = boot().await; let c = t.company("Globex").await; let r = t.post("/r/rooms", json!({"name": "Welcome", "company_id": c["id"], "welcome": "Hello", "allow_download": false, "watermark": true})).await; let rid = id(&r).to_string();
    let a = t.sent(json!({"title": "Contract"}), &[sign::person("Ada", 1)]).await; let draft = t.draft(json!({"title": "Unfinished"}), &[sign::person("Bob", 1)]).await; let q = t.doc("quote", &c, &[("Work", 1.0, 100.0, 0.0)]).await;
    for e in [json!({"kind": "note", "title": "First", "body": "Read this"}), json!({"kind": "link", "title": "Site", "url": "https://example.com"}), json!({"kind": "agreement", "ref_id": a["agreement"]["id"]}), json!({"kind": "agreement", "ref_id": draft["agreement"]["id"]}), json!({"kind": "document", "ref_id": q["id"]})] { let mut e = e; e["room_id"] = json!(rid); t.post("/r/room_entries", e).await; }
    t.fails(Method::POST, "/r/room_entries", json!({"room_id": rid, "kind": "link", "title": "x", "url": "javascript:alert(1)"}), 422).await;
    let v = t.put(&format!("/rooms/{rid}/share"), json!({"password": "open-sesame"})).await; let token = v["url"].as_str().unwrap().rsplit('/').next().unwrap().to_string(); let p = format!("/rooms/{token}");
    let v = anon(&t, Method::GET, &p, None, Value::Null).await.json(); assert_eq!(v["locked"], true); assert!(v.get("entries").is_none() && v["room"].get("welcome").is_none()); for (m, x) in [(Method::POST, "/view"), (Method::POST, "/comment")] { assert_eq!(anon(&t, m, &format!("{p}{x}"), None, json!({"name": "x", "body": "y"})).await.status, 403); }
    assert_eq!(anon(&t, Method::POST, &format!("{p}/unlock"), None, json!({"password": "wrong!"})).await.status, 422); let v = anon(&t, Method::POST, &format!("{p}/unlock"), None, json!({"password": "open-sesame"})).await; assert!(v.cookie.unwrap().contains("HttpOnly")); let g = serde_json::from_slice::<Value>(&v.bytes).unwrap()["grant"].as_str().unwrap().to_string();
    let v = anon(&t, Method::GET, &p, Some(&g), Value::Null).await.json(); let titles: Vec<&str> = v["entries"].as_array().unwrap().iter().map(|e| e["title"].as_str().unwrap()).collect(); assert_eq!(titles, ["First", "Site", "Contract"], "drafts stay out"); assert!(!v.to_string().contains("/sign/"), "a shared link never carries someone's signature");
    let e = v["entries"][2].clone(); let f = anon(&t, Method::GET, &format!("{p}/{}", e["file_url"].as_str().unwrap()), Some(&g), Value::Null).await; assert!(f.status == 200 && f.bytes.starts_with(b"%PDF")); assert_eq!(anon(&t, Method::GET, &format!("{p}/{}?download=1", e["file_url"].as_str().unwrap()), Some(&g), Value::Null).await.status, 403); assert_eq!(anon(&t, Method::GET, &format!("{p}/files/{}", uuid::Uuid::new_v4()), Some(&g), Value::Null).await.status, 404);
    assert_eq!(anon(&t, Method::POST, &format!("{p}/view"), Some(&g), json!({"entry_id": e["id"], "ms": 4000, "name": "Ada"})).await.status, 200); assert_eq!(anon(&t, Method::POST, &format!("{p}/comment"), Some(&g), json!({"name": "Ada", "body": "Looks good"})).await.status, 201);
    t.post(&format!("/rooms/{rid}/comments"), json!({"body": "Thank you"})).await; assert_eq!(anon(&t, Method::GET, &p, Some(&g), Value::Null).await.json()["comments"].as_array().unwrap().len(), 2);
    let act = t.get(&format!("/rooms/{rid}/activity")).await; assert_eq!(act["summary"]["comments"], 2); assert!(act["events"].as_array().unwrap().iter().any(|e| e["ms"] == 4000)); assert_eq!(act["share"]["has_password"], true); assert!(!act.to_string().contains(&token));
    let mut other = t.fork(); other.signup("else@example.com", "Other").await; other.fails(Method::GET, &format!("/rooms/{rid}/activity"), Value::Null, 404).await; other.fails(Method::PUT, &format!("/rooms/{rid}/share"), json!({}), 404).await;
    // Guessing stops, a new link starts over, and an expired or closed room is shut.
    for _ in 0..4 { anon(&t, Method::POST, &format!("{p}/unlock"), None, json!({"password": "guess!"})).await; } assert_eq!(anon(&t, Method::POST, &format!("{p}/unlock"), None, json!({"password": "open-sesame"})).await.status, 429);
    let v = t.put(&format!("/rooms/{rid}/share"), json!({"password": "", "expires_at": chrono::Utc::now() + chrono::Days::new(1)})).await; assert_eq!(v["has_password"], false); assert_eq!(anon(&t, Method::GET, &p, Some(&g), Value::Null).await.status, 404); let p = format!("/rooms/{}", v["url"].as_str().unwrap().rsplit('/').next().unwrap()); assert_eq!(anon(&t, Method::GET, &p, None, Value::Null).await.json()["locked"], false);
    t.sql(&format!("update room_links set expires_at = now() - interval '1 second' where room_id = '{rid}'")).await; assert_eq!(anon(&t, Method::GET, &p, None, Value::Null).await.status, 409); t.fails(Method::PUT, &format!("/rooms/{rid}/share"), json!({"expires_at": "2020-01-01T00:00:00Z"}), 422).await;
}
