//! The same thing asked many times in the same moment, by impatient people, repeated deliveries and somebody who hopes to slip in between a check and what follows.
mod common;
mod kit;
#[path = "common/biz.rs"] mod biz;
use axum::http::Method;
use common::{T, boot};
use futures::future::join_all;
use serde_json::{Value, json};
use std::collections::BTreeSet;

async fn at_once(t: &T, n: usize, m: Method, path: &str, body: Value) -> Vec<(u16, Value)> { join_all((0..n).map(|_| { let (m, b) = (m.clone(), body.clone()); async move { let (s, v) = t.req(m, path, b).await; (s.as_u16(), v) } })).await }
/// How many went through, and that the others were told so in an orderly way.
fn won(l: &[(u16, Value)]) -> usize { for (s, v) in l { assert!(*s < 500, "{s} {v}"); } l.iter().filter(|(s, _)| *s < 300).count() }
fn id(v: &Value) -> &str { v["id"].as_str().unwrap() }
async fn count(t: &T, q: &str) -> i64 { kit::one(t, q).await["n"].as_i64().unwrap() }

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_invoice_gets_one_number_and_is_paid_once() {
    let t = boot().await; let c = t.company("Harbour").await; let line = [("Work", 1.0, 1000.0, 0.0)];
    let mut l = vec![]; for _ in 0..8 { l.push(t.doc("invoice", &c, &line).await); }
    // Eight different ones: eight numbers in a row, no gap.
    let got = join_all(l.iter().map(|d| t.act(d, "send", json!({})))).await; assert_eq!(got.len(), 8); let mut numbers = vec![]; for d in &l { numbers.push(t.reload("documents", d).await["number"].as_str().unwrap().to_string()); }
    let digits: BTreeSet<i64> = numbers.iter().map(|n| n.chars().rev().take_while(char::is_ascii_digit).collect::<String>().chars().rev().collect::<String>().parse().unwrap()).collect(); assert_eq!((digits.len(), digits.last().unwrap() - digits.first().unwrap()), (8, 7), "{numbers:?}");
    // One of them, sent by six hands: still one number, and the next one follows it.
    let d = t.doc("invoice", &c, &line).await; let got = at_once(&t, 6, Method::POST, &format!("/documents/{}/send", id(&d)), json!({})).await; assert!(won(&got) >= 1, "{got:?}"); let n = t.reload("documents", &d).await["number"].clone(); let e = t.doc("invoice", &c, &line).await; t.act(&e, "send", json!({})).await; let next = t.reload("documents", &e).await["number"].clone(); let num = |v: &Value| v.as_str().unwrap().chars().rev().take_while(char::is_ascii_digit).collect::<String>().chars().rev().collect::<String>().parse::<i64>().unwrap(); assert_eq!(num(&next), num(&n) + 1, "{n} {next}");
    // The whole amount, booked by six clicks: a repeated request carries the same key and happens once. Without one a client may well pay twice, and that is booked as it is.
    let path = format!("/documents/{}/payments", id(&d)); let got = join_all((0..6).map(|_| { let (t, path) = (&t, &path); async move { let (s, _, v) = kit::raw(t, Method::POST, path, &[("cookie", &t.cookie), ("x-keystead", "1"), ("idempotency-key", "one-payment")], json!({"amount": 1000})).await; (s.as_u16(), v) } })).await;
    assert!(won(&got) >= 1, "{got:?}"); let sum = kit::one(&t, &format!("select count(*) n, sum(amount)::float8 a from payments where document_id = '{}'", id(&d))).await; assert_eq!((sum["n"].as_i64(), sum["a"].as_f64()), (Some(1), Some(1000.0)), "{got:?}"); assert_eq!(t.reload("documents", &d).await["status"], "paid");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_quote_becomes_one_project_and_is_accepted_once() {
    let t = boot().await; let c = t.company("Harbour").await; let q = t.doc("quote", &c, &[("Work", 10.0, 100.0, 0.0)]).await; t.act(&q, "send", json!({})).await;
    let got = at_once(&t, 6, Method::POST, &format!("/documents/{}/accept", id(&q)), json!({})).await; assert_eq!(won(&got), 1, "{got:?}"); assert_eq!(t.reload("documents", &q).await["status"], "accepted");
    let got = at_once(&t, 6, Method::POST, &format!("/documents/{}/create-project", id(&q)), json!({})).await; won(&got); assert_eq!(count(&t, "select count(*) n from projects where deleted_at is null").await, 1, "{got:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn doors_that_open_once_open_once() {
    let t = boot().await;
    // One invitation, six people with the link.
    let inv = t.post("/org/invites", json!({"email": "new@example.com", "role": "member"})).await; let token = inv["url"].as_str().unwrap().rsplit('/').next().unwrap().to_string();
    let got = join_all((0..6).map(|i| { let t = &t; let p = format!("/auth/invite/{token}"); async move { let (s, _, v) = kit::raw(t, Method::POST, &p, &[], json!({"name": format!("New {i}"), "password": kit::PASSWORD})).await; (s.as_u16(), v) } })).await;
    assert_eq!(won(&got), 1, "{got:?}"); assert_eq!(count(&t, "select count(*) n from memberships").await, 2);
    // Two owners take each other's place in the same moment: one owner stays.
    let other = t.member("second", "owner", &[]).await; let less = json!({"role": "member"}); let (pa, pb) = (format!("/org/members/{}", other.user), format!("/org/members/{}", t.user)); let (a, b) = tokio::join!(t.req(Method::PATCH, &pa, less.clone()), other.req(Method::PATCH, &pb, less.clone()));
    assert!(a.0.as_u16() < 500 && b.0.as_u16() < 500, "{a:?} {b:?}"); assert!(count(&t, "select count(*) n from memberships where role = 'owner' and active").await >= 1, "{a:?} {b:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_timer_and_one_week() {
    let t = boot().await; let got = at_once(&t, 6, Method::POST, "/time/start", json!({"note": "Work"})).await; assert!(won(&got) >= 1, "{got:?}"); assert_eq!(count(&t, "select count(*) n from time_entries where running and deleted_at is null").await, 1);
    let got = at_once(&t, 6, Method::POST, "/time/stop", Value::Null).await; assert!(won(&got) >= 1, "{got:?}"); assert_eq!(count(&t, "select count(*) n from time_entries where running").await, 0);
    let day = t.get("/time/week").await["days"][0]["date"].clone(); let got = at_once(&t, 6, Method::POST, "/timesheets/submit", json!({"week_start": day, "reason": "Open"})).await; for (s, v) in &got { assert!(*s < 500, "{s} {v}"); } assert!(won(&got) >= 1, "{got:?}"); assert!(count(&t, "select count(*) n from timesheets").await == 1, "{got:?}");
}
