//! Points for deals, contacts and companies.
mod common; mod kit;
use axum::http::{Method, StatusCode as S};
use common::T;
use kit::{join, one, sql};
use serde_json::{Value, json};

async fn add(t: &T, r: &str, v: Value) -> String { t.post(&format!("/r/{r}"), v).await["id"].as_str().unwrap().into() }
async fn score(t: &T, r: &str, id: &str) -> Value { t.get(&format!("/r/{r}/{id}")).await["score"].clone() }

#[tokio::test]
async fn rules_give_points_with_reasons() {
    let mut t = common::boot().await; t.signup("owner@corp.example", "Corp").await;
    let c = add(&t, "companies", json!({"name": "Quay", "kind": "client", "industry": "Shipping"})).await; let a = add(&t, "deals", json!({"name": "Big", "company_id": c, "value": 90000})).await; let b = add(&t, "deals", json!({"name": "Small", "value": 100})).await;
    assert_eq!(score(&t, "deals", &a).await, Value::Null); let before = one(&t, "select max(updated_at) as m from deals").await["m"].clone();
    let big = json!({"resource": "deals", "name": "Worth it", "points": 30, "filter": {"field": "value", "op": "gte", "value": 50000}}); assert_eq!(t.post("/scores/check", big.clone()).await["matches"], 1); let id = t.post("/scores/rules", big.clone()).await["id"].as_str().unwrap().to_string();
    t.post("/scores/rules", json!({"resource": "deals", "about": "company", "name": "Our trade", "points": 20, "filter": {"field": "industry", "op": "eq", "value": "Shipping"}})).await;
    t.post("/scores/rules", json!({"resource": "deals", "name": "Gone quiet", "points": -10, "signal": "any", "days": 30, "absent": true})).await;
    assert_eq!((score(&t, "deals", &a).await, score(&t, "deals", &b).await), (json!(40), json!(-10))); let w = t.get(&format!("/scores/deals/{a}")).await; assert_eq!(w["because"][0]["name"], "Worth it", "{w}"); assert_eq!(w["because"].as_array().unwrap().len(), 3);
    // Points aren't a change of the record, and lists sort and filter by them.
    assert_eq!(one(&t, "select max(updated_at) as m from deals").await["m"], before); let l = t.get("/r/deals?sort=-score&filter=%7B%22field%22:%22score%22,%22op%22:%22gt%22,%22value%22:0%7D").await; assert_eq!((l["total"].as_i64(), l["data"][0]["name"].as_str()), (Some(1), Some("Big")));
    // Nobody writes a score by hand.
    t.req(Method::PATCH, &format!("/r/deals/{a}"), json!({"score": 99})).await; assert_eq!(score(&t, "deals", &a).await, json!(40));
    t.post("/r/activities", json!({"kind": "call", "subject": "Hello", "deal_id": a, "starts_at": "2026-01-01T10:00:00Z"})).await; sql(&t, "update activities set starts_at = now() - interval '1 day'").await; sql(&t, "update score_rules set checked_at = now() - interval '1 hour'").await; keystead_server::business::scores::run_due(&t.app).await.unwrap(); assert_eq!(score(&t, "deals", &a).await, json!(50));
    // A closed deal keeps its score, a rule taken away takes its points along, and without rules there is no score.
    sql(&t, "update deals set closed_at = now() where name = 'Small'").await; t.del(&format!("/scores/rules/{id}")).await; assert_eq!((score(&t, "deals", &a).await, score(&t, "deals", &b).await), (json!(20), json!(-10)));
    for r in t.get("/scores/rules").await["data"].as_array().unwrap() { t.del(&format!("/scores/rules/{}", r["id"].as_str().unwrap())).await; } assert_eq!(score(&t, "deals", &a).await, Value::Null);
}

#[tokio::test]
async fn managers_set_rules_and_a_broken_one_says_so() {
    let mut t = common::boot().await; t.signup("owner@corp.example", "Corp").await; let c = add(&t, "contacts", json!({"first_name": "Ada", "marketing_consent": true})).await;
    let r = |x: Value| { let mut v = json!({"resource": "contacts", "name": "R", "points": 5, "filter": {"field": "marketing_consent", "op": "eq", "value": true}}); for (k, y) in x.as_object().unwrap() { v[k] = y.clone(); } v };
    let eve = join(&t, "eve@corp.example", "member").await; assert_eq!(eve.req(Method::POST, "/scores/rules", r(json!({}))).await.0, S::FORBIDDEN);
    for bad in [json!({"points": 0}), json!({"points": 101}), json!({"filter": {}}), json!({"filter": null}), json!({"signal": "any", "days": 5}), json!({"filter": null, "signal": "any"}), json!({"about": "contact"}), json!({"resource": "invoices"})] { assert_eq!(t.req(Method::POST, "/scores/rules", r(bad.clone())).await.0, S::UNPROCESSABLE_ENTITY, "{bad}"); }
    assert_eq!(t.req(Method::POST, "/scores/rules", r(json!({"filter": {"field": "nonsense", "op": "eq", "value": 1}}))).await.0, S::BAD_REQUEST);
    t.post("/scores/rules", r(json!({}))).await; t.post("/scores/rules", r(json!({"name": "Breaks later"}))).await; assert_eq!(score(&t, "contacts", &c).await, json!(10));
    sql(&t, "update score_rules set filter = '{\"field\":\"custom.gone\",\"op\":\"eq\",\"value\":1}', checked_at = null where name = 'Breaks later'").await; keystead_server::business::scores::run_due(&t.app).await.unwrap(); assert_eq!(score(&t, "contacts", &c).await, json!(5));
    // Another company's rules and scores stay theirs.
    let mut o = common::boot().await; o.signup("o@other.example", "Other").await; assert_eq!(o.get("/scores/rules").await["data"], json!([])); assert_eq!(o.req(Method::GET, &format!("/scores/contacts/{c}"), Value::Null).await.0, S::NOT_FOUND);
}
