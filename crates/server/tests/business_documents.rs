mod common;
#[path = "common/biz.rs"] mod biz;
use axum::http::Method;
use biz::id;
use common::boot;
use serde_json::{Value, json};

#[tokio::test]
async fn totals_follow_lines_exactly() {
    let t = boot().await; let c = t.company("Globex").await;
    let q = t.doc("quote", &c, &[("Design", 3.0, 33.335, 21.0), ("Build", 1.0, 100.0, 0.0)]).await;
    assert!(q["number"].as_str().unwrap().starts_with("Q-")); // offers are numbered at once
    num!(q["subtotal"], 200.01); num!(q["tax_total"], 21.0); num!(q["total"], 221.01); num!(q["total_base"], 221.01);
    let p = format!("/r/documents/{}", id(&q));
    let v = t.patch(&p, json!({"discount_pct": 10})).await; num!(v["subtotal"], 180.01); // 200.01 less 10%
    t.fails(Method::PATCH, &p, json!({"total": 5}), 422).await;
    // Optional lines count only when chosen.
    t.post("/r/document_lines", json!({"document_id": q["id"], "name": "Extra", "quantity": 1, "unit_price": 50, "optional": true, "selected": false})).await;
    num!(t.reload("documents", &q).await["subtotal"], 180.01);
    t.act(&q, "send", json!({"silent": true})).await;
    let extra = t.get(&format!("/documents/{}/full", id(&q))).await["lines"].as_array().unwrap().iter().find(|l| l["name"] == "Extra").unwrap()["id"].clone();
    let v = t.act(&q, "accept", json!({"name": "Ada", "line_ids": [extra]})).await;
    assert_eq!((v["status"].as_str(), v["accepted_by_name"].as_str()), (Some("accepted"), Some("Ada"))); num!(v["subtotal"], 225.01);
}

#[tokio::test]
async fn invoices_are_final_once_issued() {
    let t = boot().await; let c = t.company("Globex").await; let year = t.today().await.format("%Y").to_string();
    let i = t.doc("invoice", &c, &[("Work", 10.0, 100.0, 20.0)]).await;
    assert!(i["number"].is_null()); assert_eq!(i["due_date"], json!(t.today().await + chrono::Days::new(14)));
    let p = format!("/r/documents/{}", id(&i));
    t.fails(Method::PATCH, &p, json!({"number": "MINE"}), 422).await;
    for s in ["paid", "overdue", "accepted", "received", "viewed"] { t.fails(Method::PATCH, &p, json!({"status": s}), 409).await; }
    t.refuse(&i, "payments", json!({"amount": 5}), 409).await;
    let i = t.patch(&p, json!({"status": "sent"})).await; // the generic route obeys the same rules as /send
    assert_eq!(i["number"], format!("INV-{year}-0001"));
    let line = t.get(&format!("/documents/{}/full", id(&i))).await["lines"][0].clone();
    let lp = format!("/r/document_lines/{}", id(&line));
    t.fails(Method::PATCH, &p, json!({"title": "x"}), 409).await; t.fails(Method::PATCH, &p, json!({"currency": "SEK"}), 409).await;
    t.fails(Method::PATCH, &lp, json!({"quantity": 1}), 409).await; t.fails(Method::DELETE, &lp, Value::Null, 409).await;
    t.fails(Method::POST, "/r/document_lines", json!({"document_id": i["id"], "name": "Sneaky"}), 409).await;
    t.fails(Method::PUT, &format!("/documents/{}/lines", id(&i)), json!([]), 409).await;
    t.fails(Method::DELETE, &p, Value::Null, 409).await; t.fails(Method::PATCH, &p, json!({"status": "draft"}), 409).await;
    t.patch(&p, json!({"owner_id": t.user})).await; // still assignable
    let v = t.act(&i, "void", json!({"reason": "typo"})).await; assert_eq!(v["status"], "void"); num!(v["balance"], 0);
    let j = t.doc("invoice", &c, &[("Work", 1.0, 1.0, 0.0)]).await;
    assert_eq!(t.act(&j, "send", Value::Null).await["number"], format!("INV-{year}-0002"));
}

#[tokio::test]
async fn numbers_are_gap_free_under_concurrency() {
    let t = boot().await; let c = t.company("Globex").await;
    let mut set = tokio::task::JoinSet::new();
    for n in 0..12 {
        let d = t.doc("invoice", &c, &[("Work", 1.0, 1.0, 0.0)]).await; let t = t.fork();
        // Every third one is refused halfway; that must not burn a number.
        set.spawn(async move { if n % 3 == 0 { t.put(&format!("/documents/{}/lines", id(&d)), json!([])).await; t.refuse(&d, "send", Value::Null, 422).await; None } else { Some(t.act(&d, "send", json!({"silent": true})).await["number"].as_str().unwrap()[9..].parse::<u32>().unwrap()) } });
    }
    let mut got: Vec<u32> = set.join_all().await.into_iter().flatten().collect(); got.sort();
    assert_eq!(got, (1..=8).collect::<Vec<_>>());
}

#[tokio::test]
async fn payments_settle_documents() {
    let t = boot().await; let c = t.company("Globex").await;
    let i = t.doc("invoice", &c, &[("Work", 1.0, 100.0, 0.0)]).await; t.act(&i, "send", Value::Null).await;
    let v = t.act(&i, "payments", json!({"amount": 40, "method": "bank"})).await;
    assert_eq!(v["status"], "partially_paid"); num!(v["balance"], 60);
    t.refuse(&i, "payments", json!({"amount": 60.01}), 422).await; t.refuse(&i, "payments", json!({"amount": 0}), 422).await; t.refuse(&i, "payments", json!({"amount": -41}), 422).await;
    t.refuse(&i, "void", Value::Null, 409).await;
    let p = v["payment"].clone();
    assert_eq!(t.act(&i, "payments", json!({"amount": "60.00"})).await["status"], "paid");
    t.fails(Method::PATCH, &format!("/r/payments/{}", id(&p)), json!({"amount": 41}), 422).await;
    t.del(&format!("/r/payments/{}", id(&p))).await;
    let v = t.reload("documents", &i).await; assert_eq!(v["status"], "partially_paid"); num!(v["paid_total"], 60);
    t.post(&format!("/r/payments/{}/restore", id(&p)), Value::Null).await; assert_eq!(t.reload("documents", &i).await["status"], "paid");
    // Ten people paying 30 of 100 at once: three get through.
    let i = t.doc("invoice", &c, &[("Work", 1.0, 100.0, 0.0)]).await; t.act(&i, "send", Value::Null).await;
    let mut set = tokio::task::JoinSet::new();
    for _ in 0..10 { let (t, i) = (t.fork(), i.clone()); set.spawn(async move { t.req(Method::POST, &format!("/documents/{}/payments", id(&i)), json!({"amount": 30})).await.0.as_u16() }); }
    let r = set.join_all().await; assert_eq!((r.iter().filter(|s| **s == 200).count(), r.iter().filter(|s| **s == 422).count()), (3, 7));
    num!(t.reload("documents", &i).await["paid_total"], 90);
}

#[tokio::test]
async fn overdue_is_found_by_the_worker() {
    let t = boot().await; let c = t.company("Globex").await;
    let i = t.doc("invoice", &c, &[("Work", 1.0, 100.0, 0.0)]).await;
    t.patch(&format!("/r/documents/{}", id(&i)), json!({"issue_date": "2025-01-01", "due_date": "2025-01-15"})).await; t.act(&i, "send", Value::Null).await;
    // A supplier's bill waits for us from the moment it is approved.
    let b = t.doc("bill", &c, &[("Print", 1.0, 40.0, 0.0)]).await; t.patch(&format!("/r/documents/{}", id(&b)), json!({"issue_date": "2025-01-01", "due_date": "2025-01-15"})).await; t.patch(&format!("/r/documents/{}", id(&b)), json!({"status": "approved"})).await;
    assert_eq!(keystead_server::business::jobs::run_due(&t.app).await.unwrap().overdue, 2); assert_eq!(t.reload("documents", &b).await["status"], "overdue");
    assert_eq!(keystead_server::business::jobs::run_due(&t.app).await.unwrap().overdue, 0);
    assert_eq!(t.reload("documents", &i).await["status"], "overdue");
    assert_eq!(t.act(&i, "remind", Value::Null).await["emailed_to"], "pay@client.example");
    assert_eq!(t.act(&i, "payments", json!({"amount": 100})).await["status"], "paid"); t.refuse(&i, "remind", Value::Null, 409).await;
}

#[tokio::test]
async fn foreign_currency_is_fixed_at_issue() {
    let t = boot().await; let c = t.company("Globex").await;
    let base = t.get(&format!("/documents/{}/full", id(&t.doc("quote", &c, &[]).await))).await["org"]["base_currency"].as_str().unwrap().to_string();
    let cur = if base == "GBP" { "CHF" } else { "GBP" };
    let i = t.post("/r/documents", json!({"kind": "invoice", "company_id": c["id"], "currency": cur})).await;
    t.put(&format!("/documents/{}/lines", id(&i)), json!([{"name": "Work", "quantity": 1, "unit_price": 100}])).await;
    t.refuse(&i, "send", Value::Null, 422).await; // no rate yet
    t.post("/r/exchange_rates", json!({"currency": cur, "date": "2025-01-01", "rate": 1.25})).await;
    let v = t.act(&i, "send", Value::Null).await; num!(v["fx_rate"], 1.25); num!(v["total_base"], 125);
    t.post("/r/exchange_rates", json!({"currency": cur, "date": t.today().await, "rate": 2})).await;
    num!(t.reload("documents", &i).await["total_base"], 125);
    t.fails(Method::POST, "/r/exchange_rates", json!({"currency": base, "date": "2025-01-01", "rate": 2}), 422).await;
}

#[tokio::test]
async fn conversions_never_bill_twice() {
    let t = boot().await; let c = t.company("Globex").await;
    let q = t.doc("quote", &c, &[("Design", 1.0, 400.0, 0.0), ("Build", 1.0, 600.0, 0.0)]).await;
    t.refuse(&q, "convert", json!({"to": "invoice"}), 409).await;
    t.act(&q, "send", Value::Null).await; t.act(&q, "accept", Value::Null).await;
    t.refuse(&q, "convert", json!({"to": "bill"}), 422).await;
    let pre = t.act(&q, "convert", json!({"to": "prepayment_invoice", "percent": 30})).await; num!(pre["total"], 300);
    assert_eq!(pre["source_id"], q["id"]);
    t.refuse(&q, "convert", json!({"to": "invoice"}), 409).await; // the prepayment is still a draft
    t.act(&pre, "send", Value::Null).await;
    let half = t.act(&q, "convert", json!({"to": "invoice", "percent": 50})).await;
    let last = t.act(&q, "convert", json!({"to": "invoice"})).await;
    let sum = biz::n(&half["total"]) + biz::n(&last["total"]); assert!((sum - 700.0).abs() < 1e-6, "{half} {last}"); // 1000 less the 300 already invoiced
    t.refuse(&q, "convert", json!({"to": "invoice"}), 409).await;
    t.refuse(&q, "void", Value::Null, 409).await;
    // Dropping a draft frees what it held.
    t.del(&format!("/r/documents/{}", id(&last))).await;
    let again = t.act(&q, "convert", json!({"to": "invoice"})).await; num!(again["total"], biz::n(&last["total"]));
    // Two people converting at once can't both succeed.
    t.del(&format!("/r/documents/{}", id(&again))).await;
    let p = format!("/documents/{}/convert", id(&q));
    let (a, b) = tokio::join!(t.req(Method::POST, &p, json!({"to": "invoice"})), t.req(Method::POST, &p, json!({"to": "invoice"})));
    let mut s = [a.0.as_u16(), b.0.as_u16()]; s.sort(); assert_eq!(s, [200, 409]);
}

#[tokio::test]
async fn credit_notes_reverse_invoices() {
    let t = boot().await; let c = t.company("Globex").await;
    let i = t.doc("invoice", &c, &[("Work", 1.0, 100.0, 21.0)]).await; t.refuse(&i, "convert", json!({"to": "credit_note"}), 409).await;
    t.act(&i, "send", Value::Null).await; t.act(&i, "payments", json!({"amount": 21})).await;
    let n = t.act(&i, "convert", json!({"to": "credit_note"})).await; num!(n["total"], 121); num!(n["total_base"], -121);
    let n = t.act(&n, "send", Value::Null).await; assert!(n["number"].as_str().unwrap().starts_with("CN-")); num!(n["balance"], 21); // 100 settled the invoice, 21 is owed back
    let v = t.reload("documents", &i).await; assert_eq!(v["status"], "paid");
    let credit = t.get(&format!("/documents/{}/full", id(&i))).await["payments"].as_array().unwrap().iter().find(|p| p["method"] == "credit").unwrap().clone();
    t.fails(Method::DELETE, &format!("/r/payments/{}", id(&credit)), Value::Null, 409).await;
    t.refuse(&i, "convert", json!({"to": "credit_note"}), 409).await;
    t.act(&n, "void", Value::Null).await; num!(t.reload("documents", &i).await["balance"], 100);
}

#[tokio::test]
async fn approval_needs_the_named_approver() {
    let t = boot().await; let c = t.company("Globex").await;
    let (boss, clerk, other) = (t.member("boss", "manager", &[]).await, t.member("clerk", "member", &["finance:write"]).await, t.member("other", "member", &[]).await);
    let i = clerk.doc("invoice", &c, &[("Work", 1.0, 100.0, 0.0)]).await;
    clerk.refuse(&i, "approve", Value::Null, 403).await;
    clerk.refuse(&i, "request-approval", json!({"approver_ids": [other.user]}), 422).await;
    clerk.act(&i, "request-approval", json!({"approver_ids": [boss.user], "note": "please"})).await;
    clerk.fails(Method::PATCH, &format!("/r/documents/{}", id(&i)), json!({"status": "approved"}), 409).await; clerk.refuse(&i, "send", Value::Null, 409).await;
    clerk.refuse(&i, "approve", Value::Null, 403).await;
    boss.act(&i, "decline", json!({"reason": "wrong price"})).await; assert_eq!(t.reload("documents", &i).await["status"], "draft");
    clerk.act(&i, "request-approval", json!({"approver_ids": [boss.user]})).await;
    assert_eq!(boss.act(&i, "approve", Value::Null).await["status"], "approved");
    assert_eq!(clerk.act(&i, "send", Value::Null).await["status"], "sent");
    other.fails(Method::GET, &format!("/documents/{}/full", id(&i)), Value::Null, 403).await; other.fails(Method::POST, "/r/documents", json!({"kind": "quote"}), 403).await;
}

#[tokio::test]
async fn purchase_orders_bills_and_expenses() {
    let t = boot().await; let (c, s) = (t.company("Globex").await, t.company("Printer").await);
    let q = t.post("/r/documents", json!({"kind": "quote", "company_id": c["id"]})).await;
    t.put(&format!("/documents/{}/lines", id(&q)), json!([{"name": "Flyers", "quantity": 2, "unit_price": 100, "unit_cost": 60, "supplier_id": s["id"]}, {"name": "Advice", "quantity": 1, "unit_price": 500}])).await;
    t.act(&q, "send", Value::Null).await; t.act(&q, "accept", Value::Null).await;
    let po = t.act(&q, "convert", json!({"to": "purchase_order"})).await; num!(po["total"], 120); assert_eq!(po["company_id"], s["id"]);
    t.act(&po, "send", Value::Null).await;
    let bill = t.act(&po, "convert", json!({"to": "bill"})).await; t.refuse(&bill, "send", Value::Null, 409).await;
    assert_eq!(t.act(&bill, "mark-received", Value::Null).await["status"], "received");
    assert_eq!(t.act(&bill, "payments", json!({"amount": 120})).await["status"], "paid");
    let p = t.post("/r/projects", json!({"name": "Site", "company_id": c["id"]})).await;
    let e = t.post("/r/expenses", json!({"name": "Train", "project_id": p["id"], "amount": 80, "billable": true, "markup_pct": 25})).await;
    t.patch(&format!("/r/expenses/{}", id(&e)), json!({"status": "submitted"})).await; t.patch(&format!("/r/expenses/{}", id(&e)), json!({"status": "approved"})).await;
    let i = t.post("/invoices/from-work", json!({"project_id": p["id"], "include_expenses": true})).await; num!(i["subtotal"], 100);
    t.fails(Method::POST, "/invoices/from-work", json!({"project_id": p["id"], "include_expenses": true}), 409).await;
}

#[tokio::test]
async fn quotes_become_projects() {
    let t = boot().await; let c = t.company("Globex").await;
    let q = t.post("/r/documents", json!({"kind": "quote", "company_id": c["id"], "title": "Website"})).await;
    t.put(&format!("/documents/{}/lines", id(&q)), json!([{"section": "Design", "name": "Wireframes", "quantity": 10, "unit": "h", "unit_price": 100, "hours": 10}, {"section": "Build", "name": "Frontend", "quantity": 20, "unit": "h", "unit_price": 100, "hours": 20}])).await;
    t.act(&q, "send", Value::Null).await; t.act(&q, "accept", Value::Null).await;
    let p = t.act(&q, "create-project", json!({"with_tasks": true})).await;
    assert_eq!(p["name"], "Website"); assert!(p["number"].as_str().unwrap().starts_with("PRJ-")); num!(p["budget_amount"], 3000); num!(p["budget_hours"], 30);
    let f = t.get(&format!("/projects/{}/financials", id(&p))).await; assert_eq!(f["phases"].as_array().unwrap().len(), 2); num!(f["quoted"], 3000);
    let r = t.post("/query", json!({"source": format!("board:{}", p["board_id"].as_str().unwrap()), "measure": {"agg": "count"}, "group_by": [{"field": "group_id"}]})).await;
    assert_eq!(r["rows"].as_array().unwrap().len(), 2, "{r}");
    t.refuse(&q, "create-project", Value::Null, 409).await;
}
