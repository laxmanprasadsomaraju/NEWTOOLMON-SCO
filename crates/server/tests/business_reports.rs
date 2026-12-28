mod common;
#[path = "common/biz.rs"] mod biz;
use axum::http::Method;
use biz::id;
use common::boot;
use serde_json::{Value, json};

use chrono::{Datelike, Days};
use common::T;

/// One project with 10 h at 100 (cost 40), a 50 expense, a 200 bill and an invoice for 600 of which 100 is paid.
async fn busy(t: &T) -> (Value, Value) {
    let c = t.company("Globex").await; let today = t.today().await;
    t.patch(&format!("/r/people_profiles/{}", id(&t.get("/r/people_profiles").await["data"][0])), json!({"cost_rate": 40, "bill_rate": 100})).await;
    let p = t.post("/r/projects", json!({"name": "Site", "company_id": c["id"], "billing": "time_materials", "budget_hours": 20, "budget_amount": 2000, "manager_id": t.user})).await;
    t.post("/r/time_entries", json!({"project_id": p["id"], "minutes": 360, "date": today})).await; t.post("/r/time_entries", json!({"project_id": p["id"], "minutes": 60, "date": today, "billable": false})).await;
    let e = t.post("/r/expenses", json!({"name": "Train", "project_id": p["id"], "amount": 50, "date": today})).await; for s in ["submitted", "approved"] { t.patch(&format!("/r/expenses/{}", id(&e)), json!({"status": s})).await; }
    let s = t.company("Printer").await; let b = t.doc("bill", &s, &[("Flyers", 1.0, 200.0, 0.0)]).await; t.patch(&format!("/r/documents/{}", id(&b)), json!({"project_id": p["id"]})).await; t.act(&b, "mark-received", Value::Null).await;
    let i = t.post("/invoices/from-work", json!({"project_id": p["id"]})).await; t.act(&i, "send", Value::Null).await; t.act(&i, "payments", json!({"amount": 100})).await;
    t.post("/r/time_entries", json!({"project_id": p["id"], "minutes": 240, "date": today})).await;
    (c, p)
}

#[tokio::test]
async fn every_report_runs_with_every_grouping() {
    let t = boot().await; busy(&t).await;
    let all = t.get("/reports").await; assert_eq!(all.as_array().unwrap().len(), 20);
    for r in all.as_array().unwrap() {
        let name = r["name"].as_str().unwrap();
        for g in r["group_bys"].as_array().unwrap() {
            let v = t.get(&format!("/reports/{name}?group_by={}", g.as_str().unwrap())).await; assert_eq!(v["group_by"], *g);
            for row in v["rows"].as_array().unwrap() { for c in v["columns"].as_array().unwrap() { assert!(row.get(c["key"].as_str().unwrap()).is_some(), "{name}/{g}: {c} missing in {row}"); } }
        }
        let some = uuid::Uuid::new_v4(); t.get(&format!("/reports/{name}?project_id={some}&company_id={some}&user_id={some}&from=2026-01-01&to=2026-06-30")).await;
        t.fails(Method::GET, &format!("/reports/{name}?group_by=nope;drop"), Value::Null, 422).await;
    }
    t.fails(Method::GET, "/reports/nope", Value::Null, 404).await;
}

#[tokio::test]
async fn project_money_agrees_everywhere() {
    let t = boot().await; let (_, p) = busy(&t).await;
    let f = t.get(&format!("/projects/{}/financials", id(&p))).await;
    num!(f["actual_hours"], 11); num!(f["billable_hours"], 10); num!(f["labor_cost"], 440); num!(f["expenses"], 50); num!(f["bills"], 200); num!(f["invoiced"], 600); num!(f["budget_used_pct"], 55);
    let r = t.get("/reports/profitability").await; let row = &r["rows"][0];
    num!(row["revenue"], 1000); num!(row["cost"], 690); num!(row["margin"], 310); num!(row["margin_pct"], 31); num!(r["totals"]["margin_pct"], 31); num!(f["margin"], 310);
    let r = t.get("/reports/wip").await; num!(r["rows"][0]["wip"], 400);
    let r = t.get("/reports/revenue-recognition").await; num!(r["totals"]["recognised"], 1000); num!(r["totals"]["invoiced"], 600);
    let r = t.get("/reports/receivables-aging").await; num!(r["totals"]["total"], 500); num!(r["rows"][0]["current"], 500);
    let late = t.today().await + Days::new(14 + 45); let r = t.get(&format!("/reports/receivables-aging?to={late}")).await; num!(r["rows"][0]["d60"], 500);
    let r = t.get("/reports/supplier-costs").await; num!(r["totals"]["cost"], 250);
    let r = t.get("/reports/cash-flow").await; num!(r["totals"]["received"], 100); num!(r["totals"]["paid"], 50); num!(r["totals"]["expected_in"], 500); num!(r["totals"]["expected_out"], 200);
    let r = t.get("/reports/detailed-financial?group_by=type").await; num!(r["totals"]["income"], 600); num!(r["totals"]["cost"], 690);
    let r = t.get("/reports/billable").await; num!(r["rows"][0]["value"], 1000); num!(r["rows"][0]["billable_pct"], 90.91);
    let r = t.get("/reports/time?group_by=project").await; assert_eq!(r["rows"][0]["name"], "Site"); num!(r["totals"]["hours"], 11);
    let r = t.get("/reports/quoted-vs-actual").await; num!(r["rows"][0]["quoted_hours"], 20); num!(r["rows"][0]["hours_used_pct"], 55);
    let r = t.get("/reports/revenue-forecast").await; num!(r["totals"]["invoiced"], 600);
}

#[tokio::test]
async fn utilisation_pipeline_and_targets() {
    let t = boot().await; busy(&t).await; let y = t.today().await.year();
    let r = t.get("/reports/utilization?from=2026-03-02&to=2026-03-08").await; num!(r["rows"][0]["capacity_hours"], 40); num!(r["rows"][0]["billable_hours"], 0);
    t.post("/r/time_entries", json!({"date": "2026-03-03", "minutes": 1200})).await;
    let r = t.get("/reports/utilization?from=2026-03-02&to=2026-03-08").await; num!(r["rows"][0]["utilization_pct"], 50); num!(r["totals"]["utilization_pct"], 50);
    let st = t.get("/r/deal_stages").await["data"].as_array().unwrap().clone(); let stage = |n: &str| st.iter().find(|s| s["name"] == n).unwrap()["id"].clone();
    for (n, v, s) in [("A", 1000, "Lead"), ("B", 3000, "Proposal"), ("C", 500, "Won"), ("D", 700, "Lost")] { t.post("/r/deals", json!({"name": n, "value": v, "stage_id": stage(s)})).await; }
    let r = t.get("/reports/sales-pipeline").await; num!(r["totals"]["value"], 4000); num!(r["totals"]["weighted"], 1750); assert_eq!(r["rows"][0]["name"], "Lead");
    let r = t.get("/reports/sales-performance").await; num!(r["totals"]["won_value"], 500); num!(r["totals"]["win_rate"], 50);
    t.post("/r/budget_targets", json!({"scope": "company", "metric": "invoiced", "period_start": format!("{y}-01-01"), "period_end": format!("{y}-12-31"), "amount": 1200})).await;
    t.post("/r/budget_targets", json!({"scope": "user", "user_id": t.user, "metric": "sales", "period_start": format!("{y}-01-01"), "period_end": format!("{y}-12-31"), "amount": 1000})).await;
    let r = t.get("/reports/targets").await; let a = |m: &str| r["rows"].as_array().unwrap().iter().find(|x| x["metric"] == m).unwrap()["attainment_pct"].clone(); num!(a("invoiced"), 50); num!(a("sales"), 50);
    t.fails(Method::POST, "/r/budget_targets", json!({"metric": "nonsense", "period_start": "2026-01-01", "period_end": "2026-12-31", "amount": 1}), 422).await;
    // Deals are open to sales without finance access.
    t.member("sal", "member", &["finance:none"]).await.get("/reports/sales-pipeline").await;
}

#[tokio::test]
async fn csv_is_safe_to_open() {
    use tower::ServiceExt;
    let t = boot().await; let c = t.company("=HYPERLINK(\"http://x\",\"y\")").await; let i = t.doc("invoice", &c, &[("Work", 1.0, 600.0, 0.0)]).await; t.act(&i, "send", Value::Null).await;
    let res = t.router.clone().oneshot(axum::http::Request::get("/api/v1/reports/receivables-aging?format=csv").header("cookie", &t.cookie).body(axum::body::Body::empty()).unwrap()).await.unwrap();
    assert!(res.headers()["content-type"].to_str().unwrap().starts_with("text/csv")); assert!(res.headers()["content-disposition"].to_str().unwrap().contains("receivables-aging.csv"));
    let s = String::from_utf8(axum::body::to_bytes(res.into_body(), 1 << 20).await.unwrap().to_vec()).unwrap();
    let l: Vec<&str> = s.lines().collect(); assert!(l[0].starts_with("Client,Not due"), "{s}"); assert!(l[1].starts_with("\"'=HYPERLINK(\"\"http"), "{s}"); assert!(l[2].starts_with("Total,600"), "{s}");
}

/// March 2026: the 2nd is a Monday.
#[tokio::test]
async fn hours_ahead_planned_and_away() {
    let t = boot().await; let (m, k) = (t.member("mia", "member", &[]).await, t.member("kai", "member", &[]).await); let p = t.post("/r/projects", json!({"name": "Site"})).await; let at = "from=2026-03-02&to=2026-03-08";
    for (u, h, maybe) in [(&m, 6, false), (&m, 2, true), (&k, 10, false)] { t.post("/r/bookings", json!({"user_id": u.user, "project_id": p["id"], "start_date": "2026-03-02", "end_date": "2026-03-06", "hours_per_day": h, "tentative": maybe})).await; }
    t.sql(&format!("insert into time_off (user_id, kind, start_date, end_date, status) values ('{0}', 'vacation', '2026-03-05', '2026-03-08', 'approved'), ('{0}', 'other', '2026-03-10', '2026-03-10', 'requested')", m.user)).await;
    t.post("/r/time_entries", json!({"user_id": m.user, "project_id": p["id"], "date": "2026-03-02", "minutes": 300})).await;
    let v = t.get(&format!("/reports/availability?{at}&group_by=user")).await; let r = |v: &Value, n: &str| v["rows"].as_array().unwrap().iter().find(|r| r["name"].as_str().unwrap().to_lowercase().starts_with(n)).unwrap_or_else(|| panic!("{v}")).clone();
    // Three days of 8 h, 6 of them booked; two hours a day are only a maybe. Kai has more than there is.
    let mia = r(&v, "mia"); num!(mia["capacity_hours"], 24); num!(mia["booked_hours"], 18); num!(mia["free_hours"], 6); num!(mia["booked_pct"], 75); num!(mia["tentative_hours"], 6); num!(r(&v, "kai")["free_hours"], -10);
    let v = t.get(&format!("/reports/availability?{at}&group_by=user_week")).await; assert!(r(&v, "mia")["name"].as_str().unwrap().contains("week of 2026-03-02"), "{v}");
    let v = t.get(&format!("/reports/planned-vs-actual?{at}&group_by=user")).await; let mia = r(&v, "mia"); num!(mia["planned_hours"], 18); num!(mia["hours"], 5); num!(mia["over_hours"], -13);
    let v = t.get("/reports/time-away?from=2026-03-01&to=2026-03-31&group_by=type").await; num!(r(&v, "holiday")["days_off"], 2); num!(r(&v, "holiday")["hours_off"], 16); num!(v["totals"]["days_asked"], 1);
    // Each opens down to what it is made of.
    for (name, col, sum) in [("availability", "free_hours", -4 + 40), ("planned-vs-actual", "planned_hours", 68), ("time-away", "days_off", 2)] { let d = t.post(&format!("/reports/{name}/drill"), json!({"report": {"from": "2026-03-02", "to": "2026-03-08"}, "column": col})).await; num!(d["value"], sum); }
    // Somebody without the right to see others sees themselves.
    let v = k.get(&format!("/reports/availability?{at}&group_by=user")).await; assert_eq!(v["rows"].as_array().unwrap().len(), 1); let v = k.get("/reports/time-away?from=2026-03-01&to=2026-03-31").await; assert_eq!(v["rows"].as_array().unwrap().len(), 0, "{v}");
    assert!(t.get("/context/find?q=free%20hours%20ahead").await.to_string().contains("bookings")); assert!(t.get("/reports").await.as_array().unwrap().iter().any(|r| r["name"] == "availability" && r["how"].as_str().unwrap().contains("available less booked")));
}
