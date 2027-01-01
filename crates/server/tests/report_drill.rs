//! Clicking a figure shows the records behind it, and they add up to what was clicked.
mod common;
#[path = "common/biz.rs"] mod biz;
use axum::http::Method;
use biz::{id, n};
use chrono::{Days, Months};
use common::{T, boot};
use serde_json::{Value, json};

/// Work, money and sales of every kind: odd minutes, two people, three ways of billing, credit, late and foreign invoices.
async fn world(t: &T) -> (Value, Value, T) {
    let (a, b) = (t.company("Globex").await, t.company("Initech").await); let today = t.today().await; let before = |m: u32| today.checked_sub_months(Months::new(m)).unwrap();
    let me = t.get("/r/people_profiles").await["data"][0].clone(); t.patch(&format!("/r/people_profiles/{}", id(&me)), json!({"cost_rate": 40, "bill_rate": 100, "billable_target": 75})).await;
    let ann = t.member("ann", "member", &[]).await; t.post("/r/people_profiles", json!({"user_id": ann.user, "cost_rate": 33, "bill_rate": 87, "weekly_hours": 31})).await;
    let team = t.post("/r/teams", json!({"name": "Studio"})).await; t.sql(&format!("insert into team_members (team_id, user_id) values ('{}', '{}')", id(&team), ann.user)).await;
    let kind = t.post("/r/work_types", json!({"name": "Design"})).await;
    let site = t.post("/r/projects", json!({"name": "Site", "company_id": a["id"], "billing": "time_materials", "budget_hours": 20, "manager_id": t.user})).await;
    let app = t.post("/r/projects", json!({"name": "App", "company_id": a["id"], "billing": "fixed", "budget_hours": 30, "budget_amount": 5000, "due_date": today + Days::new(40)})).await;
    let care = t.post("/r/projects", json!({"name": "Care", "company_id": b["id"], "billing": "retainer", "budget_hours": 5})).await;
    let phase = t.post("/r/project_phases", json!({"project_id": app["id"], "name": "Build", "budget_hours": 12, "budget_amount": 1500})).await;
    for (i, (p, m)) in [(&site, 0), (&app, 0), (&site, 1), (&app, 1), (&care, 0), (&app, 2)].into_iter().enumerate() {
        t.post("/r/time_entries", json!({"project_id": p["id"], "minutes": 67 + 41 * i, "date": before(m), "work_type_id": if i % 2 == 0 { kind["id"].clone() } else { Value::Null }, "phase_id": if i == 1 { phase["id"].clone() } else { Value::Null }})).await;
        ann.post("/r/time_entries", json!({"project_id": p["id"], "minutes": 7 + 13 * i, "date": before(m), "billable": i % 3 != 0})).await;
    }
    ann.post("/r/time_entries", json!({"minutes": 25, "date": today, "billable": false})).await;
    for (name, p, amount) in [("Train", &site, 50.0), ("Hotel", &app, 120.35)] { let e = t.post("/r/expenses", json!({"name": name, "project_id": p["id"], "amount": amount, "date": today, "supplier_id": b["id"]})).await; for s in ["submitted", "approved"] { t.patch(&format!("/r/expenses/{}", id(&e)), json!({"status": s})).await; } }
    let s = t.company("Printer").await;
    let bill = t.doc("bill", &s, &[("Flyers", 1.0, 200.0, 20.0)]).await; t.patch(&format!("/r/documents/{}", id(&bill)), json!({"project_id": site["id"]})).await; t.act(&bill, "mark-received", Value::Null).await;
    let po = t.doc("purchase_order", &s, &[("Paper", 3.0, 33.33, 0.0)]).await; t.act(&po, "send", Value::Null).await;
    let work = t.post("/invoices/from-work", json!({"project_id": site["id"]})).await; t.act(&work, "send", Value::Null).await; t.act(&work, "payments", json!({"amount": 100})).await;
    let part = t.doc("invoice", &a, &[("First half", 1.0, 2500.0, 20.0)]).await; t.patch(&format!("/r/documents/{}", id(&part)), json!({"project_id": app["id"], "issue_date": before(3), "due_date": before(2)})).await; t.act(&part, "send", Value::Null).await;
    let loose = t.doc("invoice", &b, &[("Advice", 2.0, 77.77, 0.0)]).await; t.act(&loose, "send", Value::Null).await;
    let credit = t.doc("credit_note", &b, &[("Sorry", 1.0, 20.0, 0.0)]).await; t.act(&credit, "send", Value::Null).await;
    t.doc("invoice", &b, &[("Next month", 1.0, 310.0, 0.0)]).await;
    let quote = t.doc("quote", &b, &[("Rebrand", 1.0, 900.0, 0.0)]).await; t.act(&quote, "send", Value::Null).await; t.act(&quote, "accept", Value::Null).await;
    t.post("/r/retainers", json!({"name": "Hosting", "company_id": b["id"], "period": "month", "start_date": before(1), "amount": 99.5, "hours": 1})).await;
    let st = t.get("/r/deal_stages").await["data"].as_array().unwrap().clone(); let stage = |n: &str| st.iter().find(|s| s["name"] == n).unwrap()["id"].clone();
    for (i, (name, v, s)) in [("A", 1000, "Lead"), ("B", 3333, "Proposal"), ("C", 500, "Won"), ("D", 700, "Lost"), ("E", 250, "Won")].into_iter().enumerate() { t.post("/r/deals", json!({"name": name, "value": v, "stage_id": stage(s), "company_id": if i % 2 == 0 { a["id"].clone() } else { b["id"].clone() }, "owner_id": t.user, "source": if i == 0 { json!("Referral") } else { Value::Null }, "expected_close": today + Days::new(10 * i as u64)})).await; }
    for (metric, scope, user) in [("invoiced", "company", Value::Null), ("paid", "company", Value::Null), ("sales", "user", json!(t.user)), ("won_deals", "company", Value::Null), ("hours", "user", json!(ann.user)), ("billable_hours", "company", Value::Null), ("work_value", "company", Value::Null)] {
        t.post("/r/budget_targets", json!({"scope": scope, "user_id": user, "metric": metric, "period_start": before(5), "period_end": today + Days::new(30), "amount": 1200})).await;
    }
    t.sql(&format!("insert into time_off (user_id, start_date, end_date, status) values ('{}', current_date - 7, current_date - 1, 'approved')", ann.user)).await;
    (site, app, ann)
}
fn close(a: &Value, b: &Value) -> bool { match (a.is_null(), b.is_null()) { (true, true) => true, (false, false) => (n(a) - n(b)).abs() < 0.005, (x, _) => { let v = if x { b } else { a }; n(v).abs() < 0.005 } } }

#[tokio::test]
async fn every_figure_of_every_report_opens_to_records_that_add_up() {
    let t = boot().await; world(&t).await; let mut opened = 0; let mut wrong = vec![]; let today = t.today().await; let from = today.checked_sub_months(Months::new(2)).unwrap();
    for r in t.get("/reports").await.as_array().unwrap() {
        let name = r["name"].as_str().unwrap(); assert!(r["how"].as_str().is_some_and(|h| h.len() > 20 && h.ends_with('.')), "{name} doesn't say how it is worked out");
        for g in r["group_bys"].as_array().unwrap().iter().map(|g| g.as_str().unwrap()) {
            let mut asked = json!({"group_by": g}); if !matches!(name, "wip" | "quoted-vs-actual" | "receivables-aging" | "sales-pipeline" | "revenue-forecast") { asked["from"] = json!(from); }
            if name == "cash-flow" || name == "sales-performance" { asked["to"] = json!(today + Days::new(35)); }
            let q = asked.as_object().unwrap().iter().map(|(k, v)| format!("{k}={}", v.as_str().unwrap())).collect::<Vec<_>>().join("&");
            let v = t.get(&format!("/reports/{name}?{q}")).await; let rows = v["rows"].as_array().unwrap(); assert!(!rows.is_empty(), "{name} by {g} is empty");
            for c in v["columns"].as_array().unwrap() {
                let (col, numeric) = (c["key"].as_str().unwrap(), matches!(c["format"].as_str(), Some("money" | "hours" | "number" | "percent")));
                if c["drill"] != true { assert!(!numeric || matches!(col, "target_pct" | "progress_pct"), "{name}.{col} can't be opened"); continue; }
                let mut cells: Vec<(Value, Value)> = rows.iter().take(3).chain(rows.last()).map(|r| (json!([{"field": if name == "targets" { "target" } else { g }, "value": r["id"]}]), r[col].clone())).collect();
                if let Some(total) = v["totals"].get(col) { cells.push((json!([]), total.clone())); }
                for (path, want) in cells {
                    let d = t.post(&format!("/reports/{name}/drill"), json!({"report": asked, "column": col, "path": path, "limit": 500})).await; opened += 1;
                    if !close(&d["value"], &want) { wrong.push(format!("{name} by {g}, {col} at {path}: shows {want}, records make {}", d["value"])); }
                    let list = d["rows"].as_array().unwrap(); assert_eq!(d["count"].as_u64().unwrap() as usize, list.len());
                    if d["adds_up"] == true { let sum: f64 = list.iter().map(|r| n(&r["amount"])).sum(); if !close(&json!(sum), &want) { wrong.push(format!("{name} by {g}, {col} at {path}: shows {want}, the list adds up to {sum}")); } }
                    if !want.is_null() && n(&want) != 0.0 { assert!(!list.is_empty(), "{name} by {g}, {col} at {path}: nothing behind {want}"); }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{} of {opened} figures don't match:\n{}", wrong.len(), wrong.join("\n")); assert!(opened > 500, "only {opened}");
}

#[tokio::test]
async fn a_level_can_be_opened_grouped_filtered_and_exported() {
    let t = boot().await; let (site, _, _) = world(&t).await; let ask = |b: Value| { let t = &t; async move { t.post("/reports/profitability/drill", b).await } };
    // Client, then project, then person, then the entries themselves. Each level adds up to the one above.
    // Said with its dates: on its own a report shows this year, which in January holds hardly anything.
    let today = t.today().await; let from = today.checked_sub_months(Months::new(3)).unwrap();
    let r = t.get(&format!("/reports/profitability?group_by=company&from={from}&to={today}")).await; let globex = r["rows"].as_array().unwrap().iter().find(|r| r["name"] == "Globex").unwrap().clone();
    let one = json!({"report": {"group_by": "company", "from": from, "to": today}, "column": "labor_cost", "path": [{"field": "company", "value": globex["id"]}]});
    let mut by = one.clone(); by["group_by"] = json!("project"); let p = ask(by).await; assert_eq!(p["trail"][0]["value_label"], "Globex"); num!(p["rows"].as_array().unwrap().iter().map(|r| n(&r["value"])).sum::<f64>().into_v(), n(&globex["labor_cost"]));
    let mut deeper = one.clone(); deeper["path"].as_array_mut().unwrap().push(json!({"field": "project", "value": site["id"]})); let mut users = deeper.clone(); users["group_by"] = json!("user");
    let u = ask(users).await; assert_eq!(u["rows"].as_array().unwrap().len(), 2); assert_eq!(u["trail"][1]["value_label"], "Site"); assert!(u["groups"].as_array().unwrap().iter().all(|g| g["key"] != "company"));
    // Any field of the record can be shown, sorted on and filtered by.
    let mut last = deeper.clone(); last["path"].as_array_mut().unwrap().push(json!({"field": "user", "value": t.user})); last["columns"] = json!(["date", "minutes", "work_type_id", "billable"]); last["sort"] = json!("-minutes");
    let e = ask(last.clone()).await; let rows = e["rows"].as_array().unwrap(); assert!(n(&rows[0]["minutes"]) >= n(&rows[1]["minutes"])); assert_eq!(rows[0]["_record"]["type"], "time_entries"); assert!(e["fields"].as_array().unwrap().iter().any(|f| f["key"] == "note"));
    last["filter"] = json!({"field": "minutes", "op": "gt", "value": n(&rows[1]["minutes"])}); let f = ask(last.clone()).await; assert_eq!(f["count"], 1); assert!(n(&f["value"]) < n(&e["value"]));
    last["filter"] = json!({"field": "nope", "op": "eq", "value": 1}); t.fails(Method::POST, "/reports/profitability/drill", last.clone(), 400).await;
    t.fails(Method::POST, "/reports/profitability/drill", json!({"column": "nope"}), 422).await; t.fails(Method::POST, "/reports/profitability/drill", json!({"path": [{"field": "stage", "value": null}]}), 400).await;
    t.fails(Method::POST, "/reports/targets/drill", json!({}), 422).await;
}
trait IntoV { fn into_v(self) -> Value; } impl IntoV for f64 { fn into_v(self) -> Value { json!(self) } }

#[tokio::test]
async fn people_only_open_what_they_may_see() {
    let t = boot().await; let (_, _, ann) = world(&t).await;
    ann.fails(Method::POST, "/reports/profitability/drill", json!({}), 403).await;
    // Her own time, whoever she asks for, and no rates.
    let d = ann.post("/reports/time/drill", json!({"column": "hours", "limit": 500})).await; assert!(d["rows"].as_array().unwrap().iter().all(|r| r["user_id"] == json!(ann.user))); assert!(d["fields"].as_array().unwrap().iter().all(|f| f["key"] != "bill_rate" && f["key"] != "cost_rate"));
    ann.fails(Method::POST, "/reports/time/drill", json!({"column": "value"}), 422).await; ann.fails(Method::POST, "/reports/time/drill", json!({"report": {"user_id": t.user}}), 403).await;
    ann.fails(Method::POST, "/reports/time/drill", json!({"filter": {"field": "bill_rate", "op": "gt", "value": 1}}), 400).await;
    // Finance without sales sees what the pipeline adds, not whose deals they are.
    let fin = t.member("fin", "custom", &["finance:write", "projects:read"]).await; let d = fin.post("/reports/revenue-forecast/drill", json!({"column": "pipeline"})).await;
    assert!(n(&d["value"]) > 0.0); assert!(d["rows"].as_array().unwrap().iter().all(|r| r["name"] == "Not shown" && r["_record"].is_null()), "{d}");
}

#[tokio::test]
async fn any_question_opens_to_its_records() {
    let t = boot().await; let (_, _, ann) = world(&t).await;
    for (q, buckets) in [(json!({"source": "time_entries", "measure": {"agg": "sum", "field": "minutes"}, "group_by": ["project_id", "date:month"]}), true), (json!({"source": "deals", "measure": {"agg": "count"}, "group_by": ["stage_id"]}), false), (json!({"source": "documents", "measure": {"agg": "sum", "field": "total_base"}, "group_by": ["issue_date:quarter", "kind"], "filter": {"field": "kind", "op": "ne", "value": "quote"}}), true), (json!({"source": "deals", "measure": {"agg": "avg", "field": "value"}, "group_by": ["source"]}), false)] {
        for row in t.post("/query", q.clone()).await["rows"].as_array().unwrap() {
            let path: Vec<Value> = q["group_by"].as_array().unwrap().iter().map(|g| { let (f, b) = g.as_str().unwrap().split_once(':').map_or((g.as_str().unwrap(), None), |(f, b)| (f, Some(b))); json!({"field": f, "bucket": b, "value": row[f]}) }).collect();
            let d = t.post("/query/drill", json!({"query": q, "path": path, "limit": 500})).await; assert!(close(&d["value"], &row["value"]), "{q} {path:?}: {} and {}", d["value"], row["value"]); assert_eq!(d["trail"].as_array().unwrap().len(), path.len()); assert!(d["count"].as_i64().unwrap() > 0);
            if d["adds_up"] == true && q["measure"]["agg"] == "sum" { let sum: f64 = d["rows"].as_array().unwrap().iter().map(|r| n(&r["amount"])).sum(); assert!(close(&json!(sum), &row["value"])); } else if q["measure"]["agg"] == "count" { assert_eq!(d["count"], row["value"]); }
        }
        let _ = buckets;
    }
    // Lists: an item belongs to everyone on it.
    let b = t.board("Tasks", &[("who", "people", json!({})), ("state", "status", json!({"options": [{"id": "s1", "label": "Doing", "color": "#123456"}]}))], &[("One", json!({"who": [{"id": t.user}, {"id": ann.user}], "state": "s1"})), ("Two", json!({"who": [{"id": t.user}]})), ("Three", json!({}))]).await;
    let q = json!({"source": format!("board:{b}"), "measure": {"agg": "count"}, "group_by": ["who"]}); for (who, count) in [(json!(t.user), 2), (json!(ann.user), 1), (Value::Null, 1)] { let d = t.post("/query/drill", json!({"query": q, "path": [{"field": "who", "value": who}], "columns": ["name", "who", "state"]})).await; assert_eq!(d["count"], count); num!(d["value"], count); }
    let d = t.post("/query/drill", json!({"query": q, "path": [{"field": "who", "value": t.user}], "group_by": "state"})).await; assert_eq!(d["rows"].as_array().unwrap().len(), 2, "{d}");
    let d = t.post("/query/drill", json!({"query": q, "q": "tw"})).await; assert_eq!(d["count"], 1); assert_eq!(d["rows"][0]["name"], "Two");
    // A formula is a field like any other: the total opens to its rows, and a group of it to the right ones.
    let b = t.board("Sums", &[("est", "number", json!({})), ("twice", "formula", json!({"expression": "{est} * 2"}))], &[("A", json!({"est": 2})), ("B", json!({"est": 3})), ("C", json!({"est": 3}))]).await; let from = format!("board:{b}");
    let q = json!({"source": from, "measure": {"agg": "sum", "field": "twice"}}); let d = t.post("/query/drill", json!({"query": q})).await; num!(d["value"], 16); assert_eq!(d["rows"].as_array().unwrap().iter().map(|r| n(&r["amount"])).sum::<f64>(), 16.0, "{d}");
    let d = t.post("/query/drill", json!({"query": {"source": from, "measure": {"agg": "count"}}, "path": [{"field": "twice", "value": 6}], "columns": ["name", "twice"]})).await; assert_eq!(d["count"], 2, "{d}"); num!(d["value"], 2);
    let c = t.post("/dashboards/check", json!({"name": "Sums", "widgets": [{"type": "number", "title": "Twice", "settings": {"query": q}}]})).await; assert_eq!(c["ok"], true, "{c}");
    // Someone who can't read deals can't open them either.
    t.member("out", "custom", &["work:read"]).await.fails(Method::POST, "/query/drill", json!({"query": {"source": "deals", "measure": {"agg": "count"}}}), 403).await;
}

/// Shares of agreed hours open to agreed hours, and shares of available hours to available ones.
#[tokio::test]
async fn both_ways_to_measure_open_to_their_own_hours() {
    let t = boot().await; let (from, to) = ("2026-03-02", "2026-03-08"); t.post("/r/holidays", json!({"name": "Founders' day", "date": "2026-03-04"})).await;
    t.post("/r/time_entries", json!({"minutes": 600, "date": "2026-03-03"})).await;
    let mut seen = vec![];
    for basis in ["available", "contracted"] {
        let v = t.get(&format!("/reports/utilization?from={from}&to={to}&basis={basis}")).await; let row = &v["rows"][0];
        for col in ["capacity_hours", "utilization_pct"] { let d = t.post("/reports/utilization/drill", json!({"report": {"from": from, "to": to, "basis": basis}, "column": col, "path": [{"field": "user", "value": row["id"]}], "limit": 100})).await; assert!(close(&d["value"], &row[col]), "{basis} {col}: {} and {}", d["value"], row[col]); }
        seen.push(n(&row["capacity_hours"]));
    }
    assert_eq!(seen, [32.0, 40.0]);
}
