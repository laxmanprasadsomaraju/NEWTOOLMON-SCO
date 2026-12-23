//! Restriction, the do-not-contact list, retention, breaches and the register.
mod common; mod kit;
use axum::http::{Method, StatusCode};
use common::{T, boot};
use keystead_server::{platform::mail::{self, Mail, Purpose}, privacy};
use kit::*;
use serde_json::{Value, json};

const ANN: &str = "ann@client.test";
async fn contact(t: &T, first: &str, email: &str) -> String { t.post("/r/contacts", json!({"first_name": first, "last_name": "Lee", "email": email, "marketing_consent": true})).await["id"].as_str().unwrap().into() }
async fn queue(t: &T, purpose: Purpose) -> String { let mut x = tx(t).await; let id = mail::queue(&mut x, Mail { to: "Ann@client.test", subject: "S", heading: "H", body: "words", purpose, ..Default::default() }).await.unwrap(); x.commit().await.unwrap(); id.to_string() }
async fn status(t: &T, id: &str) -> Value { one(t, &format!("select status, body_text b from email_outbox where id = '{id}'")).await }

#[tokio::test]
async fn restriction_blocks_edits_mail_and_automations_until_lifted() {
    let t = boot().await; let b = board(&t, "main").await; let c = contact(&t, "Ann", ANN).await; let web = sink().await;
    let i = t.post(&format!("/boards/{}/items", b.id), json!({"group_id": b.g1, "name": "Call Ann Lee"})).await["id"].as_str().unwrap().to_string();
    auto(&t, &b, json!({"type": "status_changed"}), json!([{"type": "create_item", "name": "Follow-up"}])).await;
    t.post("/webhooks", json!({"url": web.url})).await; run(&t).await;
    let r = t.post("/privacy/restrictions", json!({"email": ANN, "reason": "Asked"})).await; assert_eq!(r["records"], 2, "{r}"); run(&t).await;
    let (s, v) = t.req(Method::PATCH, &format!("/r/contacts/{c}"), json!({"notes": "x"})).await; assert!(s == StatusCode::CONFLICT && v["error"]["code"] == "restricted", "{v}");
    assert_eq!(t.req(Method::DELETE, &format!("/r/contacts/{c}"), Value::Null).await.0, StatusCode::CONFLICT);
    assert_eq!(t.req(Method::PATCH, &format!("/items/{i}"), json!({"cells": {"status": "done"}})).await.0, StatusCode::CONFLICT);
    assert_eq!(status(&t, &queue(&t, Purpose::Transactional).await).await, json!({"status": "suppressed", "b": ""})); assert_eq!(status(&t, &queue(&t, Purpose::Essential).await).await["status"], "queued");
    // An event that reaches the automations anyway does nothing.
    let n = one(&t, "select count(*) n from webhook_deliveries").await["n"].clone();
    sql(&t, &format!("insert into events (verb, object_type, object_id, board_id, title, data) values ('updated', 'item', '{i}', '{}', 'Call Ann Lee', '{{\"changes\": {{\"cells.status\": {{\"from\": null, \"to\": \"done\"}}}}}}')", b.id)).await; run(&t).await;
    assert_eq!(one(&t, "select count(*) n from webhook_deliveries").await["n"], n); assert_eq!(one(&t, "select count(*) n from items").await["n"], 1);
    let list = t.get("/privacy/restrictions").await; let id = list["data"][0]["id"].as_str().unwrap();
    t.del(&format!("/privacy/restrictions/{id}")).await;
    t.patch(&format!("/r/contacts/{c}"), json!({"notes": "x"})).await; assert_eq!(status(&t, &queue(&t, Purpose::Other).await).await["status"], "queued");
}

#[tokio::test]
async fn the_list_stops_everything_but_transactional_mail() {
    let t = boot().await; let c = contact(&t, "Ann", ANN).await; let waiting = queue(&t, Purpose::Other).await;
    let id = t.post("/r/privacy_requests", json!({"kind": "object", "subject_email": ANN})).await["id"].as_str().unwrap().to_string();
    t.post(&format!("/privacy/requests/{id}/carry-out"), json!({})).await;
    assert_eq!(t.get(&format!("/r/contacts/{c}")).await["marketing_consent"], false);
    assert_eq!(status(&t, &queue(&t, Purpose::Other).await).await["status"], "suppressed"); assert_eq!(status(&t, &queue(&t, Purpose::Transactional).await).await["status"], "queued");
    // What was already waiting is checked again before it leaves.
    let mut cfg = (*t.app.cfg).clone(); cfg.smtp_url = Some("smtp://127.0.0.1:1".into()); let app = keystead_server::ctx::App { cfg: cfg.into(), ..t.app.clone() }; mail::run_due(&app).await.unwrap();
    assert_eq!(status(&t, &waiting).await, json!({"status": "suppressed", "b": ""}));
    // Only this organisation's list counts.
    let mut other = t.fork(); other.signup("x@other.test", "Other").await; assert_eq!(status(&other, &queue(&other, Purpose::Other).await).await["status"], "queued");
    // Erasing removes the address, not the objection.
    t.post("/privacy/erase", json!({"email": ANN, "confirm": true})).await; assert!(one(&t, "select email from suppressions").await["email"].is_null());
    assert_eq!(status(&t, &queue(&t, Purpose::Other).await).await["status"], "suppressed");
}

#[tokio::test]
async fn automated_mail_respects_the_list() {
    let t = boot().await; let b = board(&t, "main").await;
    t.post("/r/suppressions", json!({"email": "Ann@Client.test", "reason": "manual"})).await;
    auto(&t, &b, json!({"type": "item_created"}), json!([{"type": "send_email", "to": ANN, "subject": "Hi", "body": "Offer"}])).await; run(&t).await;
    t.post(&format!("/boards/{}/items", b.id), json!({"group_id": b.g1, "name": "x"})).await; run(&t).await;
    assert_eq!(one(&t, "select status, body_text b from email_outbox").await, json!({"status": "suppressed", "b": ""}));
}

#[tokio::test]
async fn retention_waits_for_a_preview_and_a_switch_and_skips_holds() {
    let t = boot().await; let (old, held, new) = (contact(&t, "Old", "old@x.test").await, contact(&t, "Held", "held@x.test").await, contact(&t, "New", "new@x.test").await);
    let restricted = contact(&t, "Quiet", "quiet@x.test").await;
    sql(&t, "alter table contacts disable trigger user").await;
    sql(&t, &format!("update contacts set updated_at = now() - interval '3 years', created_at = now() - interval '3 years' where id <> '{new}'")).await;
    sql(&t, "alter table contacts enable trigger user").await;
    t.post("/r/legal_holds", json!({"name": "Case", "object_type": "contact", "object_id": held})).await; t.post("/privacy/restrictions", json!({"email": "quiet@x.test"})).await;
    let rule = json!({"name": "Old contacts", "object_type": "contacts", "counts_from": "last_activity", "months": 24});
    let mut on = rule.clone(); on["active"] = json!(true); assert_eq!(t.req(Method::POST, "/r/retention_rules", on).await.0, StatusCode::UNPROCESSABLE_ENTITY, "can't start switched on");
    let id = t.post("/r/retention_rules", rule).await["id"].as_str().unwrap().to_string(); let path = format!("/r/retention_rules/{id}");
    assert_eq!(t.req(Method::PATCH, &path, json!({"active": true})).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    let name = async |c: &str| t.get(&format!("/r/contacts/{c}")).await["first_name"].clone();
    let p = t.post(&format!("/privacy/retention/{id}/preview"), json!({})).await; assert_eq!((&p["count"], &p["sample"]), (&json!(1), &json!(["Old Lee"])), "{p}");
    privacy::run_due(&t.app).await.unwrap(); assert_eq!(name(&old).await, "Old", "a preview is not a switch");
    t.patch(&path, json!({"active": true})).await; assert_eq!(t.patch(&path, json!({"months": 12})).await["active"], false, "a changed rule needs a new preview");
    t.post(&format!("/privacy/retention/{id}/preview"), json!({})).await; t.patch(&path, json!({"active": true})).await;
    assert_eq!(privacy::run_due(&t.app).await.unwrap(), 1);
    assert_eq!((name(&old).await, name(&held).await, name(&new).await, name(&restricted).await), (json!("Removed person"), json!("Held"), json!("New"), json!("Quiet")));
    assert_eq!(privacy::run_due(&t.app).await.unwrap(), 0);
}

#[tokio::test]
async fn retention_of_logs_and_documents() {
    let t = boot().await; let c = contact(&t, "Ann", ANN).await;
    for n in 1..3 { let d = t.post("/r/documents", json!({"kind": "invoice", "title": format!("D{n}"), "contact_id": c})).await["id"].as_str().unwrap().to_string(); sql(&t, &format!("update documents set status = 'sent', issue_date = current_date - {} where id = '{d}'", n * 3000)).await; }
    sql(&t, "update events set created_at = now() - interval '2 years'").await;
    let first = one(&t, "select id from retention_rules where object_type = 'documents'").await["id"].as_str().unwrap().to_string();
    let ev = t.post("/r/retention_rules", json!({"name": "Log", "object_type": "events", "counts_from": "created", "months": 12, "action": "erase"})).await["id"].as_str().unwrap().to_string();
    assert!(t.req(Method::PATCH, &format!("/r/retention_rules/{first}"), json!({"action": "erase"})).await.0.is_client_error(), "documents stay, without the person");
    for id in [&first, &ev] { t.post(&format!("/privacy/retention/{id}/preview"), json!({})).await; t.patch(&format!("/r/retention_rules/{id}"), json!({"active": true})).await; }
    privacy::run_due(&t.app).await.unwrap();
    let r = one(&t, "select (select count(*) from events where created_at < now() - interval '1 year') e, (select jsonb_object_agg(title, contact_id is null) from documents) d").await;
    assert_eq!(r, json!({"e": 0, "d": {"D1": false, "D2": true}}));
}

#[tokio::test]
async fn breaches_show_clocks_and_the_register_starts_filled() {
    let t = boot().await;
    t.post("/r/breaches", json!({"title": "Lost laptop", "discovered_at": "2026-01-01T10:00:00Z", "places": ["EU", "SG", "JP"], "people_affected": 600})).await;
    assert!(t.req(Method::POST, "/r/breaches", json!({"title": "x", "discovered_at": "2026-01-01T10:00:00Z", "places": ["Mars"]})).await.0.is_client_error());
    let c = t.get("/privacy/breaches").await["data"][0]["clocks"].clone(); assert_eq!((c[0]["due"].as_str().unwrap(), c[0]["state"].as_str().unwrap(), c[2]["state"].as_str().unwrap()), ("2026-01-04T10:00:00Z", "overdue", "waiting"), "{c}");
    assert_eq!(t.get("/r/processing_activities").await["total"], 9);
    t.post("/r/processing_activities", json!({"name": "=1+1"})).await;
    let (_, h, _) = raw(&t, Method::GET, "/privacy/register.csv", &[("cookie", &t.cookie)], Value::Null).await; assert!(h["content-type"].to_str().unwrap().contains("csv"));
    let web = sink().await; t.post("/webhooks", json!({"url": web.url})).await; let s = t.get("/privacy/services").await; assert!(s["total"] == 1 && s["data"][0]["host"] == "127.0.0.1", "{s}");
}
