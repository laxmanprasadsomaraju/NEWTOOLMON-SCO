mod common;
#[path = "common/biz.rs"] mod biz;
use axum::http::Method;
use biz::id;
use common::{boot, enc};
use common::Leaks as _;
use serde_json::{Value, json};

#[tokio::test]
async fn one_timer_per_person() {
    let t = boot().await; let c = t.company("Globex").await;
    let b = t.board("Work", &[], &[("Ship it", json!({}))]).await; let item = t.item("Ship it").await;
    let p = t.post("/r/projects", json!({"name": "Site", "company_id": c["id"], "board_id": b})).await;
    assert!(t.get("/time/current").await.is_null()); t.fails(Method::POST, "/time/stop", Value::Null, 409).await;
    let a = t.post("/time/start", json!({"note": "first"})).await;
    let e = t.post(&format!("/items/{item}/timer/start"), Value::Null).await;
    assert_eq!((&e["project_id"], &e["company_id"]), (&p["id"], &c["id"])); // from the item's board
    assert_eq!(t.reload("time_entries", &a).await["running"], false);
    t.fails(Method::PATCH, &format!("/r/time_entries/{}", id(&e)), json!({"minutes": 5}), 409).await;
    let mut set = tokio::task::JoinSet::new(); for _ in 0..6 { let t = t.fork(); set.spawn(async move { t.post("/time/start", Value::Null).await; }); } set.join_all().await;
    assert_eq!(t.get(&format!("/r/time_entries?filter={}", enc(json!({"field": "running", "op": "eq", "value": true})))).await["total"], 1);
    assert_eq!(t.post("/time/stop", Value::Null).await["running"], false);
    t.fails(Method::POST, &format!("/items/{}/timer/start", uuid::Uuid::new_v4()), Value::Null, 404).await;
    let ev = t.get("/r/time_entries").await["total"].as_i64().unwrap(); assert_eq!(ev, 8);
}

#[tokio::test]
async fn rates_come_from_the_most_specific_source() {
    let t = boot().await; let c = t.company("Globex").await;
    let role = t.get("/r/job_roles").await["data"].as_array().unwrap().iter().find(|r| r["name"] == "Developer").unwrap().clone();
    let wt = t.get("/r/work_types").await["data"].as_array().unwrap().iter().find(|r| r["name"] == "Delivery").unwrap().clone();
    let profile = t.get("/r/people_profiles").await["data"][0].clone();
    let p = t.post("/r/projects", json!({"name": "Site", "company_id": c["id"]})).await;
    let rate = async |want: f64| { let e = t.post("/r/time_entries", json!({"project_id": p["id"], "work_type_id": wt["id"], "minutes": 60})).await; num!(e["bill_rate"], want); e };
    rate(0.0).await;
    t.patch(&format!("/r/people_profiles/{}", id(&profile)), json!({"job_role_id": role["id"]})).await; let first = rate(130.0).await; num!(first["cost_rate"], 65);
    t.patch(&format!("/r/people_profiles/{}", id(&profile)), json!({"bill_rate": 140, "cost_rate": 70})).await; rate(140.0).await;
    let std = t.post("/r/rate_cards", json!({"name": "Standard", "is_default": true})).await;
    t.post("/r/rates", json!({"rate_card_id": std["id"], "hourly": 150})).await; rate(150.0).await;
    t.post("/r/rates", json!({"rate_card_id": std["id"], "work_type_id": wt["id"], "hourly": 151})).await; rate(151.0).await;
    t.post("/r/rates", json!({"rate_card_id": std["id"], "job_role_id": role["id"], "hourly": 152})).await; rate(152.0).await;
    t.post("/r/rates", json!({"rate_card_id": std["id"], "user_id": t.user, "hourly": 153})).await; rate(153.0).await;
    let own = t.post("/r/rate_cards", json!({"name": "Globex", "company_id": c["id"]})).await;
    t.post("/r/rates", json!({"rate_card_id": own["id"], "hourly": 160})).await; rate(160.0).await;
    t.post("/r/project_members", json!({"project_id": p["id"], "user_id": t.user, "bill_rate": 170})).await; let last = rate(170.0).await; num!(last["cost_rate"], 70);
    num!(t.reload("time_entries", &first).await["bill_rate"], 130); // snapshots don't move
    t.fails(Method::PATCH, &format!("/r/time_entries/{}", id(&first)), json!({"bill_rate": 1}), 422).await;
}

#[tokio::test]
async fn members_never_see_rates_or_other_peoples_time() {
    let t = boot().await; let (m, k) = (t.member("mia", "member", &[]).await, t.member("kai", "member", &[]).await);
    t.sql("update job_roles set bill_rate = 111, cost_rate = 55").await;
    t.sql(&format!("insert into people_profiles (user_id, bill_rate, cost_rate) values ('{}', 99, 44)", m.user)).await;
    let p = t.post("/r/projects", json!({"name": "Site", "budget_amount": 5000})).await;
    let e = m.post("/r/time_entries", json!({"minutes": 60, "project_id": p["id"]})).await;
    let secret = |v: &Value| { let s = v.to_string(); assert!(!s.contains("bill_rate") && !s.contains("cost_rate") && !s.contains("budget_amount") && !s.leaks("5000"), "{s}"); };
    secret(&e); secret(&m.get("/r/time_entries").await); secret(&m.get("/r/projects").await); secret(&m.get("/schema").await); secret(&m.get("/people").await); secret(&m.get("/ontology").await);
    secret(&m.get(&format!("/projects/{}/financials", id(&p))).await); secret(&m.get("/reports/time").await); secret(&m.get("/time/week").await);
    num!(t.reload("time_entries", &e).await["bill_rate"], 99);
    let path = format!("/r/time_entries/{}", id(&e));
    assert_eq!(k.get("/r/time_entries").await["total"], 0);
    for (me, b) in [(Method::GET, Value::Null), (Method::PATCH, json!({"minutes": 1})), (Method::DELETE, Value::Null)] { k.fails(me, &path, b, 404).await; }
    for q in ["sort=bill_rate".to_string(), format!("filter={}", enc(json!({"field": "bill_rate", "op": "gt", "value": 50}))), format!("filter={}", enc(json!({"field": "cost_rate", "op": "gt", "value": 50})))] { let s = m.req(Method::GET, &format!("/r/time_entries?{q}"), Value::Null).await; assert!(s.0.is_client_error(), "{q} {}", s.1); }
    for q in [json!({"agg": "sum", "field": "bill_rate"}), json!({"agg": "max", "field": "cost_rate"})] { m.fails(Method::POST, "/query", json!({"source": "time_entries", "measure": q}), 400).await; }
    num!(k.post("/query", json!({"source": "time_entries", "measure": {"agg": "sum", "field": "minutes"}})).await["rows"][0]["value"], 0);
    num!(m.post("/query", json!({"source": "time_entries", "measure": {"agg": "sum", "field": "minutes"}})).await["rows"][0]["value"], 60);
    k.fails(Method::GET, &format!("/time/week?user_id={}", m.user), Value::Null, 403).await; k.fails(Method::GET, &format!("/reports/time?user_id={}", m.user), Value::Null, 403).await;
    assert!(k.get("/reports/time").await["rows"].as_array().unwrap().is_empty());
    m.fails(Method::GET, "/r/rates", Value::Null, 403).await; m.fails(Method::POST, "/query", json!({"source": "documents", "measure": {"agg": "count"}}), 403).await;
    for r in ["profitability", "receivables-aging", "team-performance"] { m.fails(Method::GET, &format!("/reports/{r}"), Value::Null, 403).await; }
    secret(&m.get(&format!("/graph/project/{}?depth=2", id(&p))).await);
    // Events carry what was written, so they have to be clean as well.
    let mut tx = t.system().await; let ev: Vec<Value> = sqlx::query_scalar("select data from events").fetch_all(&mut *tx.c).await.unwrap();
    for e in ev { let s = e.to_string(); assert!(!s.contains("bill_rate") && !s.contains("budget_amount"), "{s}"); }
}

#[tokio::test]
async fn timesheets_lock_the_week() {
    let t = boot().await; let m = t.member("mia", "member", &[]).await;
    let e = m.post("/r/time_entries", json!({"date": "2026-03-04", "minutes": 90})).await; let p = format!("/r/time_entries/{}", id(&e));
    let w = m.get("/time/week?start=2026-03-04").await; assert_eq!(w["rows"][0]["days"]["2026-03-04"]["minutes"], 90); assert!(w["timesheet"].is_null());
    let s = m.post("/timesheets/submit", json!({"week_start": "2026-03-04"})).await; assert_eq!((s["status"].as_str(), &s["week_start"]), (Some("submitted"), &w["start"]));
    m.fails(Method::POST, &format!("/timesheets/{}/approve", id(&s)), Value::Null, 403).await;
    m.patch(&p, json!({"minutes": 100})).await; assert_eq!(m.reload("timesheets", &s).await["status"], "open"); // changed, so no longer what was submitted
    t.fails(Method::POST, &format!("/timesheets/{}/approve", id(&s)), Value::Null, 409).await;
    m.post("/timesheets/submit", json!({"week_start": "2026-03-04"})).await;
    assert_eq!(t.post(&format!("/timesheets/{}/approve", id(&s)), Value::Null).await["status"], "approved");
    m.fails(Method::PATCH, &p, json!({"minutes": 1}), 409).await; m.fails(Method::DELETE, &p, Value::Null, 409).await; t.fails(Method::PATCH, &p, json!({"note": "x"}), 409).await;
    m.fails(Method::POST, "/r/time_entries", json!({"date": "2026-03-05", "minutes": 5}), 409).await;
    t.post(&format!("/timesheets/{}/reject", id(&s)), json!({"note": "split it"})).await; m.patch(&p, json!({"minutes": 80})).await;
    m.fails(Method::PATCH, &p, json!({"status": "approved"}), 409).await;
}

#[tokio::test]
async fn invoiced_and_locked_time_cannot_change() {
    let t = boot().await; let c = t.company("Globex").await;
    let p = t.post("/r/projects", json!({"name": "Site", "company_id": c["id"]})).await;
    t.post("/r/project_members", json!({"project_id": p["id"], "user_id": t.user, "bill_rate": 90})).await;
    let e = t.post("/r/time_entries", json!({"project_id": p["id"], "minutes": 50, "date": "2026-03-04"})).await;
    t.post("/r/time_entries", json!({"project_id": p["id"], "minutes": 60, "date": "2026-03-04", "billable": false})).await;
    let body = json!({"project_id": p["id"], "from": "2026-03-01", "to": "2026-03-31"});
    let (a, b) = tokio::join!(t.req(Method::POST, "/invoices/from-work", body.clone()), t.req(Method::POST, "/invoices/from-work", body.clone()));
    let mut s = [a.0.as_u16(), b.0.as_u16()]; s.sort(); assert_eq!(s, [200, 409]);
    let i = if a.0.is_success() { a.1 } else { b.1 }; num!(i["subtotal"], 75);
    let path = format!("/r/time_entries/{}", id(&e));
    t.fails(Method::PATCH, &path, json!({"minutes": 1}), 409).await; t.fails(Method::DELETE, &path, Value::Null, 409).await;
    t.del(&format!("/r/documents/{}", id(&i))).await; assert_eq!(t.reload("time_entries", &e).await["status"], "confirmed");
    t.sql("update orgs set time_locked_until = '2026-03-31' where id = cur_org()").await;
    t.fails(Method::PATCH, &path, json!({"minutes": 1}), 409).await; t.fails(Method::POST, "/r/time_entries", json!({"date": "2026-03-31", "minutes": 5}), 409).await;
    t.post("/r/time_entries", json!({"date": "2026-04-01", "minutes": 5})).await;
}

#[tokio::test]
async fn deals_and_projects_keep_their_story_straight() {
    let t = boot().await; let st = t.get("/r/deal_stages").await["data"].as_array().unwrap().clone(); let stage = |n: &str| st.iter().find(|s| s["name"] == n).unwrap()["id"].clone();
    let d = t.post("/r/deals", json!({"name": "Big one", "value": 1000})).await; assert_eq!((&d["stage_id"], d["probability"].as_i64()), (&stage("Lead"), Some(10)));
    let p = format!("/r/deals/{}", id(&d));
    let w = t.patch(&p, json!({"stage_id": stage("Won")})).await; assert_eq!(w["probability"], 100); assert!(!w["closed_at"].is_null());
    let o = t.patch(&p, json!({"stage_id": stage("Proposal")})).await; assert!(o["closed_at"].is_null()); assert_eq!(o["probability"], 55);
    t.fails(Method::DELETE, &format!("/r/deal_stages/{}", stage("Proposal").as_str().unwrap()), Value::Null, 409).await;
    let a = t.post("/r/projects", json!({"name": "A"})).await; let b = t.post("/r/projects", json!({"name": "B"})).await; assert_ne!(a["number"], b["number"]);
    let v = t.patch(&format!("/r/projects/{}", id(&a)), json!({"status": "completed"})).await; assert!(!v["completed_at"].is_null());
    t.fails(Method::PATCH, &format!("/r/projects/{}", id(&a)), json!({"start_date": "2026-02-01", "due_date": "2026-01-01"}), 422).await;
}
