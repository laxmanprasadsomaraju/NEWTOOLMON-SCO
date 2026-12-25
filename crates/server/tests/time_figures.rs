//! The figures made from time, against sums done by hand. March 2026: the 2nd is a Monday.
mod common;
#[path = "common/biz.rs"] mod biz;
use axum::http::Method;
use biz::{id, n};
use common::{T, boot};
use serde_json::{Value, json};

fn fig(v: &Value, k: &str) -> f64 { let f = v["figures"].as_array().unwrap().iter().find(|f| f["key"] == k).unwrap_or_else(|| panic!("no {k} in {v}")); assert!(f["definition"].as_str().unwrap().len() > 20 && !f["formula"].as_str().unwrap().is_empty()); f["value"].as_f64().unwrap_or(-1.0) }
fn is(v: &Value, want: &[(&str, f64)]) { for (k, w) in want { assert!((fig(v, k) - w).abs() < 1e-9, "{k} = {}, by hand {w}\n{v}", fig(v, k)); } }
async fn profile(t: &T, user: &str, set: &str) { t.sql(&format!("insert into people_profiles (user_id) values ('{user}') on conflict (org_id, user_id) do nothing; update people_profiles set {set} where user_id = '{user}'")).await; }

#[tokio::test]
async fn a_week_with_a_holiday_and_a_day_off() {
    let t = boot().await; let m = t.member("mia", "member", &[]).await; profile(&t, &m.user, "weekly_hours = 40, bill_rate = 100, cost_rate = 40").await; let c = t.company("Globex").await; let p = t.post("/r/projects", json!({"name": "Site", "company_id": c["id"]})).await;
    // Agreed 5 × 8 = 40 h. Tuesday is a holiday (8 h), Thursday afternoon is off (4 h). Available: 28 h.
    t.post("/r/holidays", json!({"name": "Fair", "date": "2026-03-03"})).await; t.sql(&format!("insert into time_off (user_id, start_date, end_date, half_day, status) values ('{0}', '2026-03-05', '2026-03-05', true, 'approved'), ('{0}', '2026-03-06', '2026-03-06', false, 'requested')", m.user)).await;
    // Logged 8 + 8 + 5 = 21 h, of them 8 + 6 = 14 h billable. Planned time doesn't count.
    for (d, h, b) in [("02", 8, true), ("04", 6, true), ("04", 2, false), ("05", 5, false)] { m.post("/r/time_entries", json!({"date": format!("2026-03-{d}"), "minutes": h * 60, "billable": b, "project_id": p["id"]})).await; } m.post("/r/time_entries", json!({"date": "2026-03-06", "minutes": 480, "status": "planned"})).await;
    // Booked Monday to Friday, 6 h a day: 6 + 0 + 6 + 3 + 6 = 21 h. Tentative on Friday: 2 h.
    t.post("/r/bookings", json!({"user_id": m.user, "project_id": p["id"], "start_date": "2026-03-02", "end_date": "2026-03-06", "hours_per_day": 6})).await; t.post("/r/bookings", json!({"user_id": m.user, "start_date": "2026-03-06", "end_date": "2026-03-08", "hours_per_day": 2, "tentative": true})).await;
    let path = format!("/time/figures?from=2026-03-02&to=2026-03-08&user_id={}", m.user); let v = t.get(&path).await;
    // 21/28 = 75 %, 14/28 = 50 %, 14/21 = 66.67 %; worth 14 × 100, cost 21 × 40, margin 560 of 1400; 1400/21 = 66.67 an hour.
    is(&v, &[("contracted", 40.0), ("holidays", 8.0), ("time_off", 4.0), ("capacity", 28.0), ("logged", 21.0), ("billable", 14.0), ("planned", 21.0), ("tentative", 2.0), ("plan_done", 100.0), ("utilization", 75.0), ("billable_utilization", 50.0), ("billable_share", 66.67), ("overtime", 0.0), ("work_value", 1400.0), ("cost", 840.0), ("margin", 560.0), ("margin_pct", 40.0), ("effective_rate", 66.67)]);
    // Divided by agreed hours instead: 21/40 and 14/40.
    is(&t.get(&format!("{path}&basis=contracted")).await, &[("utilization", 52.5), ("billable_utilization", 35.0)]);
    let own = m.get("/time/figures?from=2026-03-02&to=2026-03-08").await; is(&own, &[("utilization", 75.0)]); assert!(!own.to_string().contains("margin")); m.fails(Method::GET, "/time/figures?everyone=true", Value::Null, 403).await; m.fails(Method::GET, &format!("/time/figures?user_id={}", t.user), Value::Null, 403).await;
    let r = t.get(&format!("/reports/utilization?from=2026-03-02&to=2026-03-08&user_id={}", m.user)).await; num!(r["rows"][0]["utilization_pct"], 75); num!(r["rows"][0]["capacity_hours"], 28); let r = t.get(&format!("/reports/utilization?from=2026-03-02&to=2026-03-08&basis=contracted&user_id={}", m.user)).await; num!(r["rows"][0]["utilization_pct"], 52.5);
}

#[tokio::test]
async fn part_time_joiners_and_leavers() {
    let t = boot().await; let (a, b, c) = (t.member("ann", "member", &[]).await, t.member("ben", "member", &[]).await, t.member("cat", "member", &[]).await); let team = t.post("/r/teams", json!({"name": "Studio"})).await;
    for u in [&a, &b, &c] { t.sql(&format!("insert into team_members (team_id, user_id) values ('{}', '{}')", id(&team), u.user)).await; }
    // Ann: Monday to Wednesday 6 h; from the 16th Monday and Tuesday 8 h. 2–29 March: 18 + 18 + 16 + 16 = 68 h.
    t.post("/r/work_schedules", json!({"user_id": a.user, "starts_on": "2026-01-01", "hours": [6, 6, 6, 0, 0, 0, 0]})).await; t.post("/r/work_schedules", json!({"user_id": a.user, "starts_on": "2026-03-16", "hours": [8, 8, 0, 0, 0, 0, 0]})).await; t.fails(Method::POST, "/r/work_schedules", json!({"user_id": a.user, "starts_on": "2026-04-01", "hours": [8]}), 422).await;
    // Ben starts on Wednesday the 11th: 3 + 5 + 5 days = 104 h. Cat leaves on Tuesday the 17th: 5 + 5 + 2 days = 96 h.
    profile(&t, &b.user, "weekly_hours = 40, start_date = '2026-03-11'").await; profile(&t, &c.user, "weekly_hours = 40, end_date = '2026-03-17'").await; c.post("/r/time_entries", json!({"date": "2026-03-17", "minutes": 480})).await; t.patch(&format!("/org/members/{}", c.user), json!({"active": false})).await;
    let v = t.get(&format!("/time/figures?from=2026-03-02&to=2026-03-29&team_id={}", id(&team))).await; let who = |n: &str| v["people"].as_array().unwrap().iter().find(|p| p["name"] == n).unwrap_or_else(|| panic!("{n} missing: {v}")).clone();
    num!(who("ann")["capacity"], 68); num!(who("ben")["capacity"], 104); num!(who("cat")["capacity"], 96); num!(who("cat")["utilization"], 8.33); is(&v, &[("capacity", 268.0), ("logged", 8.0), ("utilization", 2.99)]);
    // Whoever is switched off today stops counting tomorrow, and counts again when they come back.
    t.patch(&format!("/org/members/{}", b.user), json!({"active": false})).await; let end: Option<chrono::NaiveDate> = { let mut x = t.system().await; sqlx::query_scalar(&format!("select end_date from people_profiles where user_id = '{}'", b.user)).fetch_one(&mut *x.c).await.unwrap() }; assert_eq!(end, Some(t.today().await)); t.patch(&format!("/org/members/{}", b.user), json!({"active": true})).await; let end: Option<chrono::NaiveDate> = { let mut x = t.system().await; sqlx::query_scalar(&format!("select end_date from people_profiles where user_id = '{}'", b.user)).fetch_one(&mut *x.c).await.unwrap() }; assert_eq!(end, None);
}

#[tokio::test]
async fn overtime_midnight_and_time_zones() {
    let t = boot().await; t.sql(&format!("update users set timezone = 'America/New_York' where id = '{}'", t.user)).await; t.put("/time/policy", json!({"settings": {}})).await;
    // 21:00 to 01:00 in New York on 2 March is 02:00 to 06:00 UTC on the 3rd: three hours on Monday, one on Tuesday.
    let v = t.post("/time/log", json!({"entries": [{"started_at": "2026-03-03T02:00:00Z", "ended_at": "2026-03-03T06:00:00Z"}]})).await; assert_eq!(v["logged"].as_array().unwrap().iter().map(|e| (e["date"].as_str().unwrap(), e["minutes"].as_i64().unwrap())).collect::<Vec<_>>(), [("2026-03-02", 180), ("2026-03-03", 60)]);
    // One made directly keeps the day it began on there.
    assert_eq!(t.post("/r/time_entries", json!({"started_at": "2026-03-05T03:00:00Z", "ended_at": "2026-03-05T04:00:00Z"})).await["date"], "2026-03-04");
    // Clocks go forward on the 8th in New York: 00:00 to 04:00 there is three hours.
    let v = t.post("/time/log", json!({"entries": [{"started_at": "2026-03-08T05:00:00Z", "ended_at": "2026-03-08T08:00:00Z"}]})).await; assert_eq!((v["logged"].as_array().unwrap().len(), &v["logged"][0]["minutes"]), (1, &json!(180)));
    // Week one: 3 + 1 + 1 + 3 + 36 = 44 h against 40: 4 h over. Week two: 30 h, which doesn't make up for it.
    t.post("/r/time_entries", json!({"date": "2026-03-06", "minutes": 36 * 60})).await; t.post("/r/time_entries", json!({"date": "2026-03-10", "minutes": 1800})).await;
    let path = format!("/time/figures?from=2026-03-02&to=2026-03-15&user_id={}", t.user); is(&t.get(&path).await, &[("logged", 74.0), ("capacity", 80.0), ("overtime", 4.0)]);
    // By the day: 28 h over on the 6th, 3 h on the Sunday, 22 h on the 10th.
    t.put("/time/policy", json!({"settings": {"overtime": "day"}})).await; is(&t.get(&path).await, &[("overtime", 53.0)]);
}

#[tokio::test]
async fn invoiced_work_in_two_currencies() {
    let t = boot().await; let c = t.company("Globex").await; let base = t.get("/auth/me").await["org"]["base_currency"].as_str().unwrap_or("EUR").to_string(); let other = if base == "USD" { "EUR" } else { "USD" };
    profile(&t, &t.user, "weekly_hours = 40, bill_rate = 100, cost_rate = 50").await; let p = t.post("/r/projects", json!({"name": "Site", "company_id": c["id"], "billing": "time_materials", "status": "active"})).await;
    // 10 h and 5 h billable at 100: worth 1500. One more hour isn't billable: 16 h cost 800.
    for (d, m, b) in [("2026-03-02", 600, true), ("2026-03-09", 300, true), ("2026-03-09", 60, false)] { t.post("/r/time_entries", json!({"date": d, "minutes": m, "billable": b, "project_id": p["id"]})).await; }
    // The first ten hours go on an invoice with a tenth off, in a currency of which one is worth half of ours.
    t.post("/r/exchange_rates", json!({"currency": other, "date": "2026-01-01", "rate": 0.5})).await;
    let d = t.post("/invoices/from-work", json!({"project_id": p["id"], "from": "2026-03-01", "to": "2026-03-08"})).await; let d = d.get("document").cloned().unwrap_or(d); t.patch(&format!("/r/documents/{}", id(&d)), json!({"discount_pct": 10})).await; let r = t.req(Method::POST, &format!("/documents/{}/send", id(&d)), json!({"to": "pay@client.example"})).await; assert!(r.0.is_success(), "{}", r.1);
    let path = format!("/time/figures?from=2026-03-01&to=2026-03-31&project_id={}", id(&p)); let v = t.get(&path).await;
    // Invoiced 900 of 1000 = 90 %; of all 1500 it is 60 %. 1500 ÷ 16 = 93.75 an hour. Margin 1500 − 800 = 700.
    is(&v, &[("work_value", 1500.0), ("invoiced", 900.0), ("realization", 90.0), ("effective_rate", 93.75), ("cost", 800.0), ("margin", 700.0), ("margin_pct", 46.67)]); assert!(v["figures"].as_array().unwrap().iter().all(|f| f["key"] != "capacity"));
    t.put("/time/policy", json!({"settings": {"realization": "all"}})).await; is(&t.get(&path).await, &[("realization", 60.0)]);
    // An expense in the other currency counts at its rate: 200 → 100.
    let e = t.post("/r/expenses", json!({"name": "Fonts", "project_id": p["id"], "amount": 200, "currency": other, "date": "2026-03-10", "status": "approved", "billable": false})).await; num!(e["amount_base"], 100); let v = t.get(&path).await; is(&v, &[("cost", 900.0), ("margin", 600.0)]); let _ = n(&json!(1));
}
