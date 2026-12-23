//! The public page and how requests are answered.
mod common; mod kit;
use axum::http::{Method, StatusCode};
use common::{T, boot};
use kit::*;
use serde_json::{Value, json};

const ANN: &str = "ann@client.test";
async fn call(t: &T, m: Method, p: &str, b: Value) -> (StatusCode, Value) { let (s, _, v) = raw(t, m, p, &[], b).await; (s, v) }
async fn page(t: &T) -> String { format!("/public/privacy/{}", one(t, "select slug from orgs where id = cur_org()").await["slug"].as_str().unwrap()) }
async fn ask(t: &T, kind: &str, email: &str) -> String { let (s, v) = call(t, Method::POST, &page(t).await, json!({"email": email, "kind": kind, "place": "EU"})).await; assert_eq!(s, StatusCode::ACCEPTED, "{v}"); v["token"].as_str().unwrap().into() }
/// The code from the newest mail to this address.
async fn code(t: &T, email: &str) -> String { one(t, &format!("select substring(body_text from 'Your code: ([0-9]+)') c from email_outbox where to_email = '{email}' and subject like 'Your code%' order by created_at desc")).await["c"].as_str().unwrap().into() }
async fn confirmed(t: &T, kind: &str) -> (String, String) {
    let token = ask(t, kind, ANN).await; let c = code(t, ANN).await;
    let (s, v) = call(t, Method::POST, &format!("/public/privacy/requests/{token}/confirm"), json!({"code": c})).await; assert_eq!((s, &v["status"]), (StatusCode::OK, &json!("open")), "{v}");
    let id = one(t, "select id from privacy_requests where status = 'open' order by created_at desc").await["id"].as_str().unwrap().to_string();
    (token, id)
}
async fn contact(t: &T) -> String { t.post("/r/contacts", json!({"first_name": "Ann", "last_name": "Lee", "email": ANN, "marketing_consent": true})).await["id"].as_str().unwrap().into() }

#[tokio::test]
async fn known_and_unknown_addresses_look_the_same() {
    let t = boot().await; contact(&t).await;
    assert_eq!(call(&t, Method::GET, &page(&t).await, Value::Null).await.1["organisation"], "Acme");
    let (a, b) = (ask(&t, "access", ANN).await, ask(&t, "access", "nobody@nowhere.test").await);
    let seen = async |k: &str| call(&t, Method::GET, &format!("/public/privacy/requests/{k}"), Value::Null).await;
    assert_eq!(seen(&a).await, seen(&b).await); assert_eq!(seen(&a).await.1, json!({"organisation": "Acme", "status": "unconfirmed"}));
    assert_eq!(one(&t, "select count(*) n from email_outbox where subject like 'Your code%'").await["n"], 2, "both get a code");
    for k in [&a, &b] {
        for (p, body) in [("confirm", json!({"code": "x"})), ("download", json!({"code": "x"}))] { assert_eq!(call(&t, Method::POST, &format!("/public/privacy/requests/{k}/{p}"), body).await.0, StatusCode::UNPROCESSABLE_ENTITY); }
    }
    // Neither the admins' mail list nor the audit trail shows the code.
    assert!(!t.get("/org/outbox").await.to_string().contains(&code(&t, ANN).await));
}

#[tokio::test]
async fn a_code_can_be_tried_five_times_and_used_once() {
    let t = boot().await; let token = ask(&t, "access", ANN).await; let right = code(&t, ANN).await; let wrong = if right == "000000" { "000001" } else { "000000" };
    let go = async |c: &str| call(&t, Method::POST, &format!("/public/privacy/requests/{token}/confirm"), json!({"code": c})).await.0;
    for _ in 0..5 { assert_eq!(go(wrong).await, StatusCode::UNPROCESSABLE_ENTITY); }
    assert_eq!(go(&right).await, StatusCode::UNPROCESSABLE_ENTITY, "used up");
    assert_eq!(call(&t, Method::POST, &format!("/public/privacy/requests/{token}/code"), json!({})).await.0, StatusCode::ACCEPTED);
    let next = code(&t, ANN).await; sql(&t, "update privacy_codes set code_expires_at = now() - interval '1 second'").await; assert_eq!(go(&next).await, StatusCode::UNPROCESSABLE_ENTITY, "expired");
    sql(&t, "update privacy_codes set code_expires_at = now() + interval '1 minute'").await; assert_eq!(go(&next).await, StatusCode::OK); assert_eq!(go(&next).await, StatusCode::UNPROCESSABLE_ENTITY, "works once");
    // Mail to one address is limited.
    for _ in 0..3 { ask(&t, "access", ANN).await; } assert_eq!(call(&t, Method::POST, &page(&t).await, json!({"email": ANN, "kind": "access"})).await.0, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn a_copy_needs_an_answer_and_a_fresh_code() {
    let t = boot().await; contact(&t).await; let (token, id) = confirmed(&t, "access").await;
    let download = async |k: &str, c: &str| call(&t, Method::POST, &format!("/public/privacy/requests/{k}/download"), json!({"code": c})).await;
    call(&t, Method::POST, &format!("/public/privacy/requests/{token}/code"), json!({})).await;
    assert_eq!(download(&token, &code(&t, ANN).await).await.0, StatusCode::BAD_REQUEST, "nothing before it is answered");
    t.post(&format!("/privacy/requests/{id}/carry-out"), json!({})).await;
    let link = one(&t, "select body_text b from email_outbox where body_text like '%Get your data%'").await["b"].as_str().unwrap().to_string();
    let fresh = link.split("request=").nth(1).unwrap().trim().to_string();
    assert_eq!(call(&t, Method::GET, &format!("/public/privacy/requests/{fresh}"), Value::Null).await.1["copy_ready"], true);
    assert_eq!(download(&fresh, "123456").await.0, StatusCode::UNPROCESSABLE_ENTITY, "the link alone opens nothing");
    call(&t, Method::POST, &format!("/public/privacy/requests/{fresh}/code"), json!({})).await;
    let (s, v) = download(&fresh, &code(&t, ANN).await).await; assert!(s.is_success() && v.to_string().contains("Lee"), "{v}");
    sql(&t, "update privacy_requests set copy_until = now() - interval '1 day'").await;
    call(&t, Method::POST, &format!("/public/privacy/requests/{fresh}/code"), json!({})).await;
    assert_eq!(download(&fresh, &code(&t, ANN).await).await.0, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn an_erase_request_ends_without_the_address() {
    let t = boot().await; let c = contact(&t).await; let (token, id) = confirmed(&t, "erase").await;
    assert_eq!(t.req(Method::POST, &format!("/privacy/requests/{id}/carry-out"), json!({})).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    t.post(&format!("/privacy/requests/{id}/carry-out"), json!({"confirm": true})).await;
    assert_eq!(t.get(&format!("/r/contacts/{c}")).await["name"], "Removed person");
    let r = t.get(&format!("/r/privacy_requests/{id}")).await; assert!(r["subject_email"].is_null() && r["status"] == "done", "{r}");
    assert_eq!(call(&t, Method::GET, &format!("/public/privacy/requests/{token}"), Value::Null).await.1["status"], "done");
    let left = one(&t, &format!("select (select count(*) from email_outbox where to_email = '{ANN}' and not forget) o, (select count(*) from email_outbox where to_email = '{ANN}') m, (select count(*) from privacy_codes where email is not null) c")).await;
    assert_eq!(left, json!({"o": 0, "m": 1, "c": 0}), "only the closing mail, which goes once sent");
    assert_eq!(t.req(Method::POST, &format!("/privacy/requests/{id}/carry-out"), json!({"confirm": true})).await.0, StatusCode::CONFLICT);
}

#[tokio::test]
async fn staff_enter_requests_and_due_dates_follow_the_place() {
    let t = boot().await;
    let mk = async |b: Value| t.post("/r/privacy_requests", b).await;
    let base = json!({"kind": "access", "subject_email": "Ann@Client.test", "received_on": "2026-01-10"});
    let with = |p: Value| { let mut b = base.clone(); b.as_object_mut().unwrap().extend(p.as_object().unwrap().clone()); b };
    let r = mk(base.clone()).await; assert_eq!((r["due_date"].as_str(), r["subject_email"].as_str(), r["status"].as_str()), (Some("2026-02-09"), Some(ANN), Some("open")));
    assert_eq!(mk(with(json!({"place": "IN"}))).await["due_date"], "2026-04-10"); assert_eq!(mk(with(json!({"due_date": "2026-01-20"}))).await["due_date"], "2026-01-20");
    let id = r["id"].as_str().unwrap();
    assert_eq!(t.patch(&format!("/r/privacy_requests/{id}"), json!({"place": "IN"})).await["due_date"], "2026-04-10"); assert_eq!(t.patch(&format!("/r/privacy_requests/{id}"), json!({"due_date": "2026-03-01"})).await["due_date"], "2026-03-01");
    assert!(t.req(Method::POST, "/r/privacy_requests", with(json!({"place": "Mars"}))).await.0.is_client_error());
    // Correcting and refusing both need words for the person.
    assert_eq!(t.req(Method::POST, &format!("/privacy/requests/{id}/refuse"), json!({"reason": " "})).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    t.req(Method::POST, &format!("/privacy/requests/{id}/refuse"), json!({"reason": "We can't tell who you are"})).await;
    let after = t.get(&format!("/r/privacy_requests/{id}")).await; assert_eq!((after["status"].as_str(), after["decision"].as_str()), (Some("refused"), Some("We can't tell who you are")));
}

#[tokio::test]
async fn the_form_can_be_closed_and_forgotten_requests_go() {
    let t = boot().await; let token = ask(&t, "access", ANN).await;
    assert_eq!(t.get("/r/privacy_requests?filter=%7B%22field%22%3A%22status%22%2C%22op%22%3A%22eq%22%2C%22value%22%3A%22open%22%7D").await["total"], 0);
    sql(&t, "update privacy_requests set created_at = now() - interval '8 days'").await; keystead_server::privacy::run_due(&t.app).await.unwrap();
    assert_eq!(call(&t, Method::GET, &format!("/public/privacy/requests/{token}"), Value::Null).await.0, StatusCode::NOT_FOUND);
    t.patch("/org", json!({"settings": {"privacy": {"form": false}}})).await;
    assert_eq!(call(&t, Method::GET, &page(&t).await, Value::Null).await.1["open"], false);
    assert_eq!(call(&t, Method::POST, &page(&t).await, json!({"email": ANN, "kind": "access"})).await.0, StatusCode::NOT_FOUND);
}
