//! Finding, exporting and erasing one person.
mod common; mod kit;
use axum::http::{Method, StatusCode};
use common::{T, boot};
use keystead_server::platform::mail::{self, Mail};
use kit::*;
use serde_json::{Value, json};

const ANN: &str = "ann@client.test";
/// Ann Lee is a client contact named all over the place; Bob Stone is someone else.
struct World { t: T, ann: String, bob: String, company: String, item: String, invoice: String }
async fn world() -> World {
    let t = boot().await; let b = board(&t, "main").await;
    let company = t.post("/r/companies", json!({"name": "Client Ltd", "kind": "client", "notes": "Ask Ann Lee or ANN@client.test"})).await["id"].as_str().unwrap().to_string();
    let ann = t.post("/r/contacts", json!({"first_name": "Ann", "last_name": "Lee", "email": ANN, "phone": "+45 12 34 56 78", "company_id": company, "birthday": "1980-02-03", "notes": "Prefers calls. Works with Bob Stone"})).await["id"].as_str().unwrap().to_string();
    let bob = t.post("/r/contacts", json!({"first_name": "Bob", "last_name": "Stone", "email": "joann@client.test", "company_id": company})).await["id"].as_str().unwrap().to_string();
    t.post("/r/activities", json!({"kind": "call", "subject": "Call with Ann", "body": "She was ill", "contact_id": ann, "company_id": company})).await;
    let item = item_named(&t, &b, "Send papers to Ann Lee").await;
    t.post("/updates", json!({"object_type": "item", "object_id": item, "body": {"type": "doc", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "Write to ann@client.test, not joann@client.test"}]}]}})).await;
    t.post("/updates", json!({"object_type": "contact", "object_id": ann, "body": {"type": "doc", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "Rude on the phone"}]}]}})).await;
    let doc = |status: &str| json!({"kind": "invoice", "company_id": company, "contact_id": ann, "title": format!("For Ann Lee ({status})")});
    let invoice = t.post("/r/documents", doc("issued")).await["id"].as_str().unwrap().to_string();
    sql(&t, &format!("update documents set status = 'sent', issue_date = current_date, number = 'INV-1' where id = '{invoice}'")).await;
    t.post("/r/documents", doc("draft")).await;
    let mut x = tx(&t).await;
    mail::queue(&mut x, Mail { to: ANN, subject: "Hello Ann Lee", heading: "Hi", body: "Private words", ..Default::default() }).await.unwrap();
    mail::queue(&mut x, Mail { to: "joann@client.test", subject: "About Ann Lee", heading: "Hi", body: "Ann Lee called", ..Default::default() }).await.unwrap();
    x.commit().await.unwrap();
    World { t, ann, bob, company, item, invoice }
}
async fn item_named(t: &T, b: &Board, name: &str) -> String { t.post(&format!("/boards/{}/items", b.id), json!({"group_id": b.g1, "name": name})).await["id"].as_str().unwrap().to_string() }
/// Everything the organisation has, as one text.
async fn dump(t: &T) -> String {
    let mut x = tx(t).await; let mut out = String::new();
    let tables: Vec<String> = sqlx::query_scalar("select relname::text from pg_class where relnamespace = 'core'::regnamespace and relkind = 'r' and relname <> '_sqlx_migrations' order by relname").fetch_all(&mut *x.c).await.unwrap();
    for name in tables { let rows: Option<Value> = sqlx::query_scalar(&format!("select jsonb_agg(t order by t::text) from {name} t")).fetch_one(&mut *x.c).await.unwrap(); if let Some(r) = rows { out.push_str(&format!("\n{name}: {r}")); } }
    out
}
fn lines_with(d: &str, needle: &str) -> Vec<String> { d.lines().filter(|l| l.to_lowercase().contains(&needle.to_lowercase())).map(|l| l.split(':').next().unwrap().to_string()).collect() }

#[tokio::test]
async fn finding_covers_mentions_and_nobody_else() {
    let w = world().await; let t = &w.t;
    let f = t.post("/privacy/find", json!({"email": " Ann@Client.test "})).await;
    let of = |n: &str| f["tables"].as_array().unwrap().iter().find(|x| x["table"] == n).cloned().unwrap_or(Value::Null);
    assert_eq!((&of("contacts")["about"], &of("companies")["mentions"], &of("items")["mentions"], &of("activities")["about"], &of("documents")["linked"]), (&json!(1), &json!(1), &json!(1), &json!(1), &json!(2)), "{f}");
    assert_eq!(f["names"], json!(["Ann Lee"])); assert_eq!(of("email_outbox")["about"], 1);
    let none = t.post("/privacy/find", json!({"email": "nobody@nowhere.test"})).await; assert_eq!(none["found"], false, "{none}");
}

#[tokio::test]
async fn the_copy_has_their_data_and_none_of_others() {
    let w = world().await; let t = &w.t;
    let e = t.post("/privacy/export", json!({"email": ANN})).await; let s = e.to_string();
    for has in ["Ann", "1980-02-03", "+45 12 34 56 78", "She was ill", "Rude on the phone", "Private words", "Send papers to Ann Lee", "Prefers calls", "Client Ltd"] { assert!(s.contains(has), "{has} is missing: {s}"); }
    for not in ["Bob Stone", "joann@", "owner@example.com", w.bob.as_str(), t.user.as_str(), "storage_key", "email_hash", "password"] { assert!(!s.contains(not), "{not} leaked: {s}"); }
    let (_, h, _) = raw(t, Method::POST, "/privacy/export", &[("cookie", &t.cookie), ("x-keystead", "1")], json!({"email": ANN, "format": "html"})).await;
    assert!(h["content-type"].to_str().unwrap().starts_with("text/html") && h["content-disposition"].to_str().unwrap().contains("attachment"), "{h:?}");
}

#[tokio::test]
async fn erasing_clears_every_copy_and_keeps_what_a_rule_protects() {
    let w = world().await; let t = &w.t;
    let before = dump(t).await;
    let preview = t.post("/privacy/erase-preview", json!({"email": ANN})).await;
    assert_eq!(lines_with(&dump(t).await, ANN), lines_with(&before, ANN), "a preview changes nothing");
    assert_eq!(preview["stays"][0]["count"], 1, "the issued invoice: {preview}"); assert!(preview["stays"][0]["until"].is_string());
    assert_eq!(t.req(Method::POST, "/privacy/erase", json!({"email": ANN})).await.0, StatusCode::UNPROCESSABLE_ENTITY, "needs confirm");
    let done = t.post("/privacy/erase", json!({"email": ANN, "confirm": true})).await;
    assert_eq!((&done["goes"], &done["stays"]), (&preview["goes"], &preview["stays"]), "the preview told the truth");

    let d = dump(t).await;
    let mails: Vec<String> = d.lines().filter(|l| l.replace("joann@client.test", "").to_lowercase().contains(ANN)).map(|l| l.split(':').next().unwrap().into()).collect(); assert!(mails.is_empty(), "address left in {mails:?}");
    assert_eq!(lines_with(&d, "Ann Lee"), ["documents"], "only on the invoice that has to be kept");
    for gone in ["12 34 56 78", "1980-02-03", "She was ill", "Rude on the phone", "Private words", "Prefers calls"] { assert!(lines_with(&d, gone).is_empty(), "{gone} left in {:?}", lines_with(&d, gone)); }
    let inv = t.get(&format!("/r/documents/{}", w.invoice)).await; assert_eq!((inv["title"].as_str(), inv["kept_contact"].as_str()), (Some("For Ann Lee (issued)"), Some("Ann Lee")), "{inv}");
    assert_eq!(t.get(&format!("/r/contacts/{}", w.ann)).await["name"], "Removed person");
    assert_eq!(t.get(&format!("/r/companies/{}", w.company)).await["notes"], "Ask Removed person or Removed person");
    assert!(d.contains("Write to Removed person, not joann@client.test") && d.contains("Bob"), "others are untouched");
    assert_eq!(one(t, &format!("select name from items where id = '{}'", w.item)).await["name"], "Send papers to Removed person");
    assert_eq!(t.post("/privacy/find", json!({"email": ANN})).await["found"], false);
}

#[tokio::test]
async fn a_hold_wins_and_nothing_is_half_erased() {
    let w = world().await; let t = &w.t;
    let hold = t.post("/r/legal_holds", json!({"name": "Dispute 7", "person_email": ANN})).await;
    let before = dump(t).await;
    let (s, v) = t.req(Method::POST, "/privacy/erase", json!({"email": ANN, "confirm": true})).await;
    assert!(s == StatusCode::CONFLICT && v.to_string().contains("Dispute 7"), "{v}"); assert_eq!(dump(t).await, before);
    t.del(&format!("/r/legal_holds/{}", hold["id"].as_str().unwrap())).await;
    // A hold on one record keeps that record as it is, and the rest goes.
    t.post("/r/legal_holds", json!({"name": "Papers", "object_type": "item", "object_id": w.item})).await;
    let r = t.post("/privacy/erase", json!({"email": ANN, "confirm": true})).await; assert!(r["stays"].to_string().contains("legal hold"), "{r}");
    assert_eq!(one(t, &format!("select name from items where id = '{}'", w.item)).await["name"], "Send papers to Ann Lee");
    assert_eq!(t.get(&format!("/r/contacts/{}", w.ann)).await["name"], "Removed person");
}

#[tokio::test]
async fn a_former_member_is_replaced_but_a_current_one_is_not() {
    let t = boot().await; let b = board(&t, "main").await; let m = join(&t, "kim@example.com", "member").await;
    sql(&t, &format!("update users set name = 'Kim Dahl' where id = '{}'", m.user)).await;
    let i = m.post(&format!("/boards/{}/items", b.id), json!({"group_id": b.g1, "name": "Plan", "cells": {"owner": [m.user]}})).await;
    m.post("/updates", json!({"object_type": "item", "object_id": i["id"], "body": {"type": "doc", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "Done"}]}]}})).await;
    let (s, _) = t.req(Method::POST, "/privacy/erase", json!({"email": "kim@example.com", "confirm": true})).await; assert_eq!(s, StatusCode::CONFLICT);
    t.del(&format!("/org/members/{}", m.user)).await;
    t.post("/privacy/erase", json!({"email": "kim@example.com", "confirm": true})).await;
    let d = dump(&t).await; for left in ["kim@example.com", "Kim Dahl", m.user.as_str()] { assert!(lines_with(&d, left).is_empty(), "{left} in {:?}", lines_with(&d, left)); }
    assert!(d.contains("\"Done\"") && one(&t, "select 1 as o, (select name from users where id = (cells->'owner'->0->>'id')::uuid) as n from items").await["n"] == "Removed person");
    assert_eq!(m.req(Method::GET, "/auth/me", Value::Null).await.0, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_shared_name_is_left_alone() {
    let w = world().await; let t = &w.t;
    t.post("/r/contacts", json!({"first_name": "Ann", "last_name": "Lee", "email": "other@else.test"})).await;
    let r = t.post("/privacy/erase", json!({"email": ANN, "confirm": true})).await; assert!(r["notes"].to_string().contains("same name"), "{r}");
    assert_eq!(one(t, &format!("select name from items where id = '{}'", w.item)).await["name"], "Send papers to Ann Lee");
    assert_eq!(t.get("/r/contacts?limit=50").await["data"].as_array().unwrap().iter().filter(|c| c["name"] == "Ann Lee").count(), 1);
}

#[tokio::test]
async fn admins_only_and_within_one_organisation() {
    let w = world().await; let t = &w.t;
    let manager = join(t, "max@example.com", "manager").await;
    let mut other = t.fork(); other.signup("x@other.test", "Other").await;
    let body = json!({"email": ANN, "confirm": true});
    for p in ["/privacy/find", "/privacy/export", "/privacy/erase-preview", "/privacy/erase", "/privacy/restrictions"] { assert_eq!(manager.req(Method::POST, p, body.clone()).await.0, StatusCode::FORBIDDEN, "{p}"); }
    for p in ["/privacy/restrictions", "/privacy/breaches", "/privacy/options", "/privacy/services", "/privacy/register.csv", "/r/privacy_requests", "/r/legal_holds", "/r/suppressions", "/r/breaches"] { assert_eq!(manager.req(Method::GET, p, Value::Null).await.0, StatusCode::FORBIDDEN, "{p}"); }
    let (s, _) = t.req(Method::PATCH, &format!("/org/members/{}", manager.user), json!({"grants": ["privacy:write"]})).await; assert!(s.is_client_error(), "no grant opens it");
    assert_eq!(other.post("/privacy/find", json!({"email": ANN})).await["found"], false);
    other.post("/privacy/erase", body).await;
    assert_eq!(t.get(&format!("/r/contacts/{}", w.ann)).await["email"], ANN);
    // Someone known to another organisation only looks like nobody.
    assert_eq!(other.post("/privacy/find", json!({"email": "max@example.com"})).await["found"], false);
}

#[tokio::test]
async fn agents_need_to_confirm() {
    let w = world().await; let t = &w.t;
    let call = async |name: &str, args: Value| t.post("/mcp", json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": args}})).await;
    assert!(call("find_person", json!({"email": ANN})).await.to_string().contains("contacts"));
    assert!(call("preview_erase", json!({"email": ANN})).await.to_string().contains("goes"));
    for a in [json!({"email": ANN}), json!({"email": ANN, "confirm": false})] { assert!(call("erase_person", a).await.to_string().contains("confirm")); }
    assert_eq!(t.get(&format!("/r/contacts/{}", w.ann)).await["email"], ANN);
    let r = call("erase_person", json!({"email": ANN, "confirm": true})).await; assert!(r.to_string().contains("goes"), "{r}");
    assert_eq!(t.get(&format!("/r/contacts/{}", w.ann)).await["name"], "Removed person");
}

#[tokio::test]
async fn the_content_admin_copy_is_covered() {
    let w = world().await; let t = &w.t; let max = join(t, "max@example.com", "member").await; let org = one(t, "select id from orgs limit 1").await["id"].as_str().unwrap().to_string();
    // As Payload's own migration makes it.
    sql(t, "create schema payload").await; sql(t, "create table payload.users (id serial primary key, core_id varchar not null, org_id varchar not null, email varchar not null, name varchar, role varchar, updated_at timestamptz not null default now(), created_at timestamptz not null default now())").await;
    for (id, o, e) in [(max.user.to_string(), org.clone(), "max@example.com"), (max.user.to_string(), uuid::Uuid::new_v4().to_string(), "max@example.com"), (t.user.to_string(), org, "someone@example.com")] { sql(t, &format!("insert into payload.users (core_id, org_id, email, name) values ('{id}', '{o}', '{e}', 'Content copy')")).await; }
    let me = json!({"email": "max@example.com"}); t.del(&format!("/org/members/{}", max.user)).await;
    assert!(t.post("/privacy/find", me.clone()).await.to_string().contains("Content admin accounts")); assert!(t.post("/privacy/export", me).await.to_string().contains("Content copy"));
    assert!(t.post("/privacy/erase-preview", json!({"email": "max@example.com"})).await["goes"].to_string().contains("Content admin accounts")); assert_eq!(one(t, "select count(*) n from payload.users").await["n"], 3);
    t.post("/privacy/erase", json!({"email": "max@example.com", "confirm": true})).await;
    assert_eq!(one(t, "select count(*) n, count(*) filter (where email = 'someone@example.com') other from payload.users").await, json!({"n": 2, "other": 1}), "another organisation's copy and other people stay");
}
