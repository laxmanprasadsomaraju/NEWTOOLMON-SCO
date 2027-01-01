mod common;
#[path = "common/biz.rs"] mod biz;
use axum::http::Method;
use biz::id;
use common::boot;
use serde_json::{Value, json};

use chrono::{Days, NaiveDate};
use keystead_server::business::jobs::run_due;

#[tokio::test]
async fn planner_counts_bookings_tasks_and_absence() {
    let t = boot().await; let m = t.member("mia", "member", &[]).await;
    let mon = |n: u64| (NaiveDate::from_ymd_opt(2026, 3, 2).unwrap() + Days::new(n)).to_string();
    t.sql(&format!("insert into people_profiles (user_id, weekly_hours) values ('{}', 40)", m.user)).await;
    t.board("Tasks", &[("who", "people", json!({})), ("when", "timeline", json!({})), ("est", "number", json!({"unit": "h"})), ("state", "status", json!({"options": [{"id": "done", "label": "Done", "done": true}]}))], &[
        ("Open", json!({"who": [{"type": "user", "id": m.user}], "when": {"start": mon(0), "end": mon(4)}, "est": 10})), ("Finished", json!({"who": [{"type": "user", "id": m.user}], "when": {"start": mon(0), "end": mon(4)}, "est": 10, "state": "done"}))]).await;
    t.post("/r/bookings", json!({"user_id": m.user, "start_date": mon(0), "end_date": mon(6), "hours_per_day": 4})).await;
    t.post("/r/bookings", json!({"start_date": mon(0), "end_date": mon(1), "hours_per_day": 2})).await;
    t.post("/r/holidays", json!({"name": "Day off", "date": mon(1)})).await;
    let off = m.post("/r/time_off", json!({"kind": "sick", "note": "flu", "start_date": mon(2), "end_date": mon(2)})).await;
    m.fails(Method::POST, &format!("/time-off/{}/approve", id(&off)), Value::Null, 403).await; m.fails(Method::PATCH, &format!("/r/time_off/{}", id(&off)), json!({"status": "approved"}), 403).await;
    t.post(&format!("/time-off/{}/approve", id(&off)), Value::Null).await;
    let path = format!("/planner?from={}&to={}", mon(0), mon(6));
    let v = t.get(&path).await; let p = v["people"].as_array().unwrap().iter().find(|p| p["user"]["id"] == *m.user).unwrap(); let d = |n| &p["days"][mon(n)];
    num!(d(0)["capacity"], 8); num!(d(0)["booked"], 4); num!(d(1)["capacity"], 0); num!(d(2)["capacity"], 0); num!(d(2)["time_off"], 8); num!(d(5)["capacity"], 0); num!(d(5)["booked"], 0); num!(d(0)["tasks"], 2.5); // over the four days that aren't a holiday
   
    assert_eq!(v["unassigned"].as_array().unwrap().len(), 1); assert_eq!(v["holidays"].as_array().unwrap().len(), 1);
    let other = t.member("kai", "member", &[]).await.get(&path).await.to_string(); assert!(!other.contains("flu") && !other.contains("sick"), "{other}");
    t.fails(Method::POST, "/r/bookings", json!({"start_date": mon(3), "end_date": mon(1)}), 422).await;
}

#[tokio::test]
async fn retainers_roll_over_and_bill_themselves() {
    let t = boot().await; let c = t.company("Globex").await; let today = t.today().await;
    let p = t.post("/r/projects", json!({"name": "Care", "company_id": c["id"], "billing": "retainer"})).await;
    let start = today - Days::new(21); // three finished weeks and the current one
    let r = t.post("/r/retainers", json!({"name": "Care plan", "company_id": c["id"], "project_id": p["id"], "period": "week", "start_date": start, "hours": 10, "amount": 1000, "overage_rate": 120, "rollover": true, "rollover_cap": 3, "auto_invoice": true})).await;
    // Entered back when it began, so the finished weeks are this system's to bill.
    t.sql(&format!("update retainers set created_at = '{start}T12:00:00Z' where id = '{}'", id(&r))).await;
    for (day, h) in [(0, 5), (7, 15), (14, 10)] { t.post("/r/time_entries", json!({"project_id": p["id"], "date": start + Days::new(day), "minutes": h * 60})).await; }
    let u = t.get(&format!("/retainers/{}/usage", id(&r))).await; let ps = u["periods"].as_array().unwrap(); assert_eq!(ps.len(), 4);
    num!(ps[0]["remaining"], 5); num!(ps[1]["rolled_in"], 3); num!(ps[1]["overage"], 2); num!(ps[1]["overage_amount"], 240); num!(ps[2]["rolled_in"], 0); assert_eq!(u["current"]["id"], ps[3]["id"]);
    let (a, b) = tokio::join!(run_due(&t.app), run_due(&t.app)); assert_eq!(a.unwrap().retainer_invoices + b.unwrap().retainer_invoices, 1);
    assert_eq!(run_due(&t.app).await.unwrap().retainer_invoices, 0);
    let docs = t.get("/r/documents").await; assert_eq!(docs["total"], 1); num!(docs["data"][0]["subtotal"], 4240); assert_eq!(docs["data"][0]["status"], "draft");
    let v = t.post(&format!("/retainers/{}/generate-periods", id(&r)), json!({"through": today + Days::new(14)})).await; assert_eq!(v["created"], 2);
    assert_eq!(t.post(&format!("/retainers/{}/generate-periods", id(&r)), json!({"through": today + Days::new(14)})).await["created"], 0);
    t.fails(Method::PATCH, &format!("/r/retainers/{}", id(&r)), json!({"period": "month"}), 409).await;
}

#[tokio::test]
async fn recurring_documents_run_once_per_date() {
    let t = boot().await; let c = t.company("Globex").await; let today = t.today().await;
    let rule = |template: Value| json!({"kind": "document", "name": "Hosting", "rrule": {"freq": "daily", "interval": 1}, "next_run": today - Days::new(2), "template": template});
    let e = t.fails(Method::POST, "/r/recurring_rules", rule(json!({"kind": "invoice", "company_id": c["id"], "lines": []})), 422).await; assert!(e["error"]["field"].as_str().unwrap().starts_with("template"), "{e}");
    t.fails(Method::POST, "/r/recurring_rules", json!({"kind": "document", "name": "x", "rrule": {"freq": "hourly"}, "next_run": today, "template": {}}), 422).await;
    let r = t.post("/r/recurring_rules", rule(json!({"kind": "invoice", "company_id": c["id"], "issue": true, "lines": [{"name": "Hosting", "quantity": 1, "unit_price": 25}]}))).await;
    assert_eq!(t.get("/r/documents").await["total"], 0); // checking the template leaves nothing behind
    let (a, b) = tokio::join!(run_due(&t.app), run_due(&t.app)); assert_eq!(a.unwrap().documents + b.unwrap().documents, 3);
    let docs = t.get("/r/documents?sort=number").await; assert_eq!(docs["total"], 3);
    // Numbers run on within a year and begin again in the next.
    let (mut year, mut k) = (String::new(), 0); for d in docs["data"].as_array().unwrap() { let (y, no) = (&d["issue_date"].as_str().unwrap()[..4], d["number"].as_str().unwrap()); if y != year { (year, k) = (y.into(), 0); } k += 1; assert!(no.ends_with(&format!("{y}-{k:04}")), "{docs}"); }
    assert_eq!(t.reload("recurring_rules", &r).await["next_run"], json!(today + Days::new(1)));
    // A rule that can't work any more is paused, not retried forever.
    t.sql(&format!("update recurring_rules set next_run = org_today(), template = template || '{{\"currency\":\"SEK\"}}' where id = '{}'", id(&r))).await;
    assert_eq!(run_due(&t.app).await.unwrap().documents, 0); assert_eq!(t.reload("recurring_rules", &r).await["active"], false);
    let m = t.member("mia", "member", &[]).await; m.fails(Method::POST, "/r/recurring_rules", rule(json!({})), 403).await; assert_eq!(m.get("/r/recurring_rules").await["total"], 0);
}
