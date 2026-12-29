//! Who earns what on which sales, settled once, and put right afterwards.
mod common; mod kit;
#[path = "common/biz.rs"] mod biz;
use axum::http::Method;
use biz::id;
use chrono::Days;
use common::{T, boot};
use serde_json::{Value, json};

struct World { ann: T, bob: T, client: Value, deal: Value }
async fn world(t: &T) -> World {
    let (ann, bob) = (t.member("ann", "member", &[]).await, t.member("bob", "manager", &["finance:write"]).await); let client = t.company("Globex").await; t.patch(&format!("/r/companies/{}", id(&client)), json!({"owner_id": bob.user})).await;
    let deal = t.post("/r/deals", json!({"name": "Relaunch", "company_id": client["id"], "owner_id": ann.user})).await; World { ann, bob, client, deal }
}
async fn sold(t: &T, w: &World, net: f64) -> Value { let d = t.doc("invoice", &w.client, &[("Work", 1.0, net, 20.0)]).await; t.patch(&format!("/r/documents/{}", id(&d)), json!({"deal_id": w.deal["id"]})).await; t.act(&d, "send", json!({"silent": true})).await }
async fn rule(t: &T, more: Value) -> Value { let day = t.today().await - Days::new(30); let mut b = json!({"name": "Sales", "rate": 10, "starts_on": day}); b.as_object_mut().unwrap().extend(more.as_object().unwrap().clone()); t.post("/commission/rules", b).await }
async fn open(t: &T, who: &T) -> Value { let v = t.get(&format!("/commission?user_id={}", who.user)).await; v["data"].as_array().unwrap().first().map_or(json!(0), |p| p["total"].clone()) }
async fn settle(t: &T, who: &T) -> Value { t.post("/commission/statements", json!({"user_id": who.user})).await }

#[tokio::test]
async fn it_is_earned_when_the_client_pays_and_settled_once() {
    let t = boot().await; let w = world(&t).await; rule(&t, json!({})).await; let d = sold(&t, &w, 1000.0).await; num!(open(&t, &w.ann).await, 0); let pay = |a: f64| json!({"amount": a});
    // Tax is not a sale: 600 of 1,200 is half of the 1,000.
    let first = t.act(&d, "payments", pay(600.0)).await["payment"].clone(); num!(open(&t, &w.ann).await, 50); let s = settle(&t, &w.ann).await; num!(s["total"], 50); assert_eq!(s["lines"][0]["kind"], "payment"); num!(open(&t, &w.ann).await, 0); t.fails(Method::POST, "/commission/statements", json!({"user_id": w.ann.user}), 409).await;
    // The rest is paid, the first payment bounces: both on the next statement, the old one stays.
    t.act(&d, "payments", pay(600.0)).await; t.req(Method::DELETE, &format!("/r/payments/{}", id(&first)), Value::Null).await; num!(open(&t, &w.ann).await, 0);
    let v = t.get(&format!("/commission?user_id={}", w.ann.user)).await; let mut kinds: Vec<_> = v["data"][0]["entries"].as_array().unwrap().iter().map(|e| (e["kind"].as_str().unwrap(), biz::n(&e["amount"]) as i64)).collect(); kinds.sort(); assert_eq!(kinds, [("correction", -50), ("payment", 50)]);
    let two = settle(&t, &w.ann).await; assert_eq!(two["lines"].as_array().unwrap().len(), 2); assert_eq!(t.get(&format!("/commission/statements/{}", id(&s))).await["total"], s["total"]); assert_eq!(t.get(&format!("/commission?user_id={}", w.ann.user)).await["data"], json!([]));
    // Taken back while unpaid, it is open again; once paid it stays.
    t.req(Method::DELETE, &format!("/commission/statements/{}", id(&two)), Value::Null).await; assert_eq!(t.get(&format!("/commission?user_id={}", w.ann.user)).await["data"][0]["entries"].as_array().unwrap().len(), 2);
    t.patch(&format!("/commission/statements/{}", id(&s)), json!({"paid_on": t.today().await})).await; t.fails(Method::DELETE, &format!("/commission/statements/{}", id(&s)), Value::Null, 409).await;
}

#[tokio::test]
async fn a_sale_counts_once_whatever_changes_later() {
    let t = boot().await; let w = world(&t).await; let r = rule(&t, json!({"earned": "invoiced"})).await; let d = sold(&t, &w, 1000.0).await; num!(open(&t, &w.ann).await, 100); settle(&t, &w.ann).await;
    // Another owner, another rate, another moment: this invoice is done.
    t.patch(&format!("/r/deals/{}", id(&w.deal)), json!({"owner_id": w.bob.user})).await; t.put(&format!("/commission/rules/{}", id(&r)), json!({"name": "Sales", "rate": 20, "earned": "paid", "starts_on": r["starts_on"]})).await; t.act(&d, "payments", json!({"amount": 1200})).await;
    assert_eq!(t.get("/commission").await["data"], json!([])); let e = sold(&t, &w, 500.0).await; t.act(&e, "payments", json!({"amount": 600})).await; num!(open(&t, &w.bob).await, 100);
    // A voided invoice is taken off again at the rate it was settled with.
    t.patch(&format!("/r/deals/{}", id(&w.deal)), json!({"owner_id": w.ann.user})).await; t.put(&format!("/commission/rules/{}", id(&r)), json!({"name": "Sales", "rate": 10, "earned": "invoiced", "starts_on": r["starts_on"]})).await; let f = sold(&t, &w, 300.0).await; settle(&t, &w.ann).await; t.act(&f, "void", json!({"reason": "Wrong client"})).await; num!(open(&t, &w.ann).await, -30);
}

#[tokio::test]
async fn the_personal_rule_wins_and_roles_add_up() {
    let t = boot().await; let w = world(&t).await; rule(&t, json!({"earned": "invoiced"})).await; rule(&t, json!({"name": "Ann", "user_id": w.ann.user, "rate": "12.5", "earned": "invoiced", "of": "margin"})).await; rule(&t, json!({"name": "Care", "who": "client_owner", "rate": 2, "earned": "invoiced"})).await;
    let old = t.today().await - Days::new(60); rule(&t, json!({"name": "Over", "rate": 90, "earned": "invoiced", "starts_on": old, "ends_on": old})).await; sold(&t, &w, 1000.0).await; num!(open(&t, &w.ann).await, 125); num!(open(&t, &w.bob).await, 20); num!(t.get("/commission").await["total"], 145);
    let ends = t.today().await - Days::new(1); assert_eq!(t.get(&format!("/commission?to={ends}")).await["data"], json!([]));
    for (b, f) in [(json!({"name": " ", "rate": 5}), "name"), (json!({"name": "x", "rate": 0}), "rate"), (json!({"name": "x", "rate": 101}), "rate"), (json!({"name": "x", "rate": 5, "who": "everyone"}), "who"), (json!({"name": "x", "rate": 5, "starts_on": "2026-02-01", "ends_on": "2026-01-01"}), "ends_on"), (json!({"name": "x", "rate": 5, "user_id": t.org}), "user_id")] { assert_eq!(t.fails(Method::POST, "/commission/rules", b, 422).await["error"]["field"], f); }
}

#[tokio::test]
async fn people_see_their_own_and_nobody_settles_for_themselves() {
    let t = boot().await; let w = world(&t).await; rule(&t, json!({"earned": "invoiced"})).await; rule(&t, json!({"name": "Care", "who": "client_owner", "rate": 2, "earned": "invoiced"})).await; sold(&t, &w, 1000.0).await;
    w.ann.fails(Method::GET, "/commission", Value::Null, 403).await; w.ann.fails(Method::GET, "/commission/rules", Value::Null, 403).await; w.ann.fails(Method::POST, "/commission/statements", json!({"user_id": w.ann.user}), 403).await;
    w.bob.fails(Method::POST, "/commission/statements", json!({"user_id": w.bob.user}), 403).await; w.bob.fails(Method::POST, "/commission/rules", json!({"name": "Me", "rate": 50, "user_id": w.bob.user}), 403).await;
    w.bob.fails(Method::POST, "/commission/statements", json!({"user_id": w.ann.user, "total": 99}), 409).await; let a = w.bob.post("/commission/statements", json!({"user_id": w.ann.user, "total": 100})).await; let b = settle(&t, &w.bob).await; w.bob.fails(Method::PATCH, &format!("/commission/statements/{}", id(&b)), json!({"paid_on": t.today().await}), 403).await;
    let mine = w.ann.get("/commission/statements").await; assert_eq!((mine["data"].as_array().unwrap().len(), mine["data"][0]["id"].clone(), mine["everybody"].clone()), (1, a["id"].clone(), json!(false))); assert_eq!(w.ann.get(&format!("/commission/statements?user_id={}", w.bob.user)).await["data"][0]["id"], a["id"]);
    w.ann.fails(Method::GET, &format!("/commission/statements/{}", id(&b)), Value::Null, 404).await; w.ann.fails(Method::GET, &format!("/commission/statements/{}/file", id(&b)), Value::Null, 404).await; assert_eq!(w.ann.get(&format!("/commission/statements/{}", id(&a))).await["lines"].as_array().unwrap().len(), 1);
    assert!(w.ann.get("/notifications").await.to_string().contains("Your commission statement is ready"));
}
