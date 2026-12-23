//! Money and dates that went quietly wrong once.
mod common; mod kit;
use axum::http::{Method, StatusCode};
use common::boot;
use kit::*;
use serde_json::{Value, json};

fn num(v: &Value) -> f64 { v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())).unwrap_or_else(|| panic!("not a number: {v}")) }
async fn project(t: &common::T, currency: Option<&str>, rate: f64) -> Value {
    let c = t.post("/r/companies", json!({"name": "Globex"})).await; let p = t.post("/r/projects", json!({"name": "Site", "company_id": c["id"], "billing": "time_materials", "currency": currency})).await;
    t.post("/r/project_members", json!({"project_id": p["id"], "user_id": t.user, "bill_rate": rate})).await; p
}

#[tokio::test]
async fn work_is_invoiced_at_the_rate_that_was_agreed() {
    let t = boot().await; let base = t.get("/auth/me").await["org"]["base_currency"].as_str().unwrap().to_string(); let cur = if base == "SEK" { "NOK" } else { "SEK" };
    for (d, r) in [("2026-01-01", 0.0913), ("2026-06-10", 0.0957)] { t.post("/r/exchange_rates", json!({"currency": cur, "date": d, "rate": r})).await; }
    let p = project(&t, Some(cur), 1995.0).await;
    for (d, m) in [("2026-03-01", 600), ("2026-06-11", 300)] { t.post("/r/time_entries", json!({"project_id": p["id"], "date": d, "minutes": m})).await; }
    let d = t.post("/invoices/from-work", json!({"project_id": p["id"]})).await; let f = t.get(&format!("/documents/{}/full", d["id"].as_str().unwrap())).await;
    assert_eq!(f["lines"].as_array().unwrap().len(), 1, "one agreed rate, one line: {}", f["lines"]); assert_eq!((num(&f["lines"][0]["unit_price"]), num(&f["document"]["subtotal"])), (1995.0, 29925.0));
}

#[tokio::test]
async fn ten_minutes_cost_a_sixth_of_an_hour() {
    let t = boot().await; let p = project(&t, None, 150.0).await; t.post("/r/time_entries", json!({"project_id": p["id"], "date": "2026-03-01", "minutes": 10})).await;
    let d = t.post("/invoices/from-work", json!({"project_id": p["id"]})).await; assert_eq!(num(&d["subtotal"]), 25.0);
}

#[tokio::test]
async fn two_people_editing_lines_are_told() {
    let t = boot().await; let c = t.post("/r/companies", json!({"name": "Globex"})).await; let d = t.post("/r/documents", json!({"kind": "quote", "company_id": c["id"]})).await; let id = d["id"].as_str().unwrap();
    let f = t.put(&format!("/documents/{id}/lines"), json!([{"name": "Work", "quantity": 1, "unit_price": 99}])).await; let (seen, line) = (f["lines_version"].as_str().unwrap().to_string(), f["lines"][0]["id"].clone());
    let put = async |v: &str, price: f64| raw(&t, Method::PUT, &format!("/documents/{id}/lines"), &[("cookie", &t.cookie), ("x-keystead", "1"), ("if-match", v)], json!([{"id": line, "name": "Work", "quantity": 1, "unit_price": price}])).await;
    // Editing the document itself is not editing its lines.
    t.patch(&format!("/r/documents/{id}"), json!({"title": "New title", "discount_pct": 10})).await;
    let (s, _, v) = put(&seen, 500.0).await; assert!(s.is_success(), "{v}"); assert_ne!(v["lines_version"], json!(seen)); assert_eq!(put(&seen, 1.0).await.0, StatusCode::CONFLICT);
    assert_eq!(num(&t.get(&format!("/documents/{id}/full")).await["lines"][0]["unit_price"]), 500.0);
}

#[tokio::test]
async fn a_later_due_date_ends_overdue() {
    let t = boot().await; let c = t.post("/r/companies", json!({"name": "Globex"})).await; let d = t.post("/r/documents", json!({"kind": "invoice", "company_id": c["id"], "issue_date": "2026-01-01", "due_date": "2026-01-15"})).await; let id = d["id"].as_str().unwrap();
    t.put(&format!("/documents/{id}/lines"), json!([{"name": "Work", "quantity": 1, "unit_price": 100, "tax_rate": 0}])).await; t.post(&format!("/documents/{id}/send"), json!({"silent": true})).await;
    let p = format!("/r/documents/{id}"); t.patch(&p, json!({"due_date": "2026-01-10"})).await; assert_eq!(t.get(&p).await["status"], "overdue"); t.patch(&p, json!({"due_date": "2099-03-01"})).await; assert_eq!(t.get(&p).await["status"], "sent");
    t.post("/r/payments", json!({"document_id": id, "amount": 40, "date": "2026-01-20"})).await; t.patch(&p, json!({"due_date": "2099-04-01"})).await; assert_eq!(t.get(&p).await["status"], "partially_paid");
}

#[tokio::test]
async fn a_moved_entry_changes_day() {
    let t = boot().await; let e = t.post("/r/time_entries", json!({"started_at": "2026-03-02T10:00:00Z", "ended_at": "2026-03-02T11:00:00Z"})).await; let p = format!("/r/time_entries/{}", e["id"].as_str().unwrap()); assert_eq!(e["date"], "2026-03-02");
    let e = t.patch(&p, json!({"started_at": "2026-03-03T10:00:00Z", "ended_at": "2026-03-03T11:30:00Z"})).await; assert_eq!((&e["date"], &e["minutes"]), (&json!("2026-03-03"), &json!(90)));
}

#[tokio::test]
async fn repeats_keep_their_spacing_and_month_ends() {
    let t = boot().await; let b = board(&t, "main").await;
    let r = t.post("/r/recurring_rules", json!({"kind": "item", "name": "Close", "template": {"board_id": b.id, "name": "Close"}, "rrule": {"freq": "monthly"}, "next_run": "2030-01-31"})).await; assert_eq!(r["rrule"]["day"], 31);
    let a = auto(&t, &b, json!({"type": "every", "unit": "day", "interval": 3, "at": "09:00"}), json!([{"type": "create_item", "name": "x"}])).await; let id = a["id"].as_str().unwrap();
    // The slot was this morning and the worker is only now getting to it.
    sql(&t, &format!("update automations set next_run_at = (org_date(now() - interval '1 day') + time '09:00') at time zone (select timezone from orgs where id = cur_org()) where id = '{id}'")).await; let was = one(&t, &format!("select extract(epoch from next_run_at) as at from automations where id = '{id}'")).await;
    run(&t).await; let now = one(&t, &format!("select extract(epoch from next_run_at) as at from automations where id = '{id}'")).await; assert_eq!((num(&now["at"]) - num(&was["at"])) / 86400.0, 3.0);
}
