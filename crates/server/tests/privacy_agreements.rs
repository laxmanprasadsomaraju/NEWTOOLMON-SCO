//! What erasing and retention do to signed agreements.
mod common; mod kit;
#[path = "common/biz.rs"] mod biz;
#[path = "common/sign.rs"] mod sign;
use axum::http::{Method, StatusCode};
use biz::id;
use common::{T, boot};
use kit::{one, sql};
use serde_json::{Value, json};
use sign::person;

async fn signed(t: &T) -> (Value, String) {
    let mut ada = person("Ada Lovelace", 1); ada["email"] = json!("ada@sign.example"); ada["phone"] = json!("+45 11 22 33 44");
    let a = t.sent(json!({}), &[ada, person("Bob", 1)]).await; let path = format!("/agreements/{}", id(&a["agreement"]));
    let link = async |i: usize| t.signer(t.post(&format!("{path}/recipients/{}/link", id(&a["recipients"][i])), json!({})).await["url"].as_str().unwrap());
    link(0).await.sign().await; link(1).await.sign().await; t.jobs().await; t.jobs().await;
    assert_eq!(t.get(&format!("{path}/verify")).await["valid"], true); (a, path)
}
async fn evidence(t: &T) -> String { one(t, "select jsonb_agg(e.personal) p, (select jsonb_agg(r) from agreement_recipients r) r, (select jsonb_agg(p) from agreement_progress p) g from agreement_events e").await.to_string() }

#[tokio::test]
async fn a_rule_keeps_the_signature_and_without_one_the_proof_still_holds() {
    let t = boot().await; let (_, path) = signed(&t).await; let before = evidence(&t).await; assert!(before.contains("Ada Lovelace") && before.contains("ada@sign.example"));
    let erase = async || t.post("/privacy/erase", json!({"email": "ada@sign.example", "confirm": true})).await;
    let r = erase().await; assert!(r["stays"].to_string().contains("Signed agreements"), "{r}"); assert_eq!(evidence(&t).await, before);
    // A hold does the same, and so does nothing at all once both are gone.
    let rule = one(&t, "select id from retention_rules where object_type = 'agreements'").await["id"].as_str().unwrap().to_string(); t.del(&format!("/r/retention_rules/{rule}")).await;
    let hold = t.post("/r/legal_holds", json!({"name": "Case", "object_type": "agreement", "object_id": path.rsplit('/').next().unwrap()})).await; erase().await; assert_eq!(evidence(&t).await, before); t.del(&format!("/r/legal_holds/{}", hold["id"].as_str().unwrap())).await;

    let r = erase().await; assert!(r["stays"].to_string().contains("signed file"), "{r}");
    let e = evidence(&t).await; for gone in ["Ada Lovelace", "ada@sign.example", "11 22 33 44"] { assert!(!e.contains(gone), "{gone}: {e}"); } assert!(e.contains("bob@sign.example"), "others stay");
    let v = t.get(&format!("{path}/verify")).await; assert_eq!((&v["valid"], &v["content_hash_ok"]), (&json!(true), &json!(true)), "{v}");
    // The check isn't blind: a changed answer of someone else still shows.
    sql(&t, "update agreement_fields set value = '\"changed\"' where recipient_id = (select id from agreement_recipients where name = 'Bob')").await; assert_eq!(t.get(&format!("{path}/verify")).await["valid"], false);
}

#[tokio::test]
async fn retention_removes_old_agreements_as_a_whole() {
    let t = boot().await; let (a, path) = signed(&t).await; let (_, running) = signed(&t).await;
    sql(&t, "update agreements set completed_at = now() - interval '11 years'").await; sql(&t, &format!("update agreements set auto_renew = true where id = '{}'", running.rsplit('/').next().unwrap())).await;
    let rule = one(&t, "select id from retention_rules where object_type = 'agreements'").await["id"].as_str().unwrap().to_string();
    keystead_server::privacy::run_due(&t.app).await.unwrap(); t.get(&format!("{path}/full")).await;
    assert_eq!(t.post(&format!("/privacy/retention/{rule}/preview"), json!({})).await["count"], 1); t.patch(&format!("/r/retention_rules/{rule}"), json!({"active": true})).await;
    // A hold on one signer keeps the whole agreement.
    let hold = t.post("/r/legal_holds", json!({"name": "Case", "person_email": "ada@sign.example"})).await; keystead_server::privacy::run_due(&t.app).await.unwrap(); t.get(&format!("{path}/full")).await; t.del(&format!("/r/legal_holds/{}", hold["id"].as_str().unwrap())).await; sql(&t, "update retention_rules set last_run_at = null").await;
    keystead_server::privacy::run_due(&t.app).await.unwrap();
    assert_eq!(t.req(Method::GET, &format!("{path}/full"), Value::Null).await.0, StatusCode::NOT_FOUND); t.get(&format!("{running}/full")).await;
    let g = id(&a["agreement"]); assert_eq!(one(&t, &format!("select (select count(*) from agreement_events where agreement_id = '{g}') e, (select count(*) from files where object_id = '{g}') f")).await, json!({"e": 0, "f": 0}));
}
