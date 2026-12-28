//! Money of a consulting company: agreed maximums, billing plans, client orders, approval rules and the role grid.
mod common; mod kit;
#[path = "common/biz.rs"] mod biz;
use axum::http::Method;
use biz::id;
use chrono::{Datelike, Days, NaiveDate};
use common::{T, boot};
use common::Leaks as _;
use kit::{PASSWORD, raw, session};
use serde_json::{Value, json};

fn list(v: &Value) -> &Vec<Value> { v.as_array().unwrap_or_else(|| panic!("not a list: {v}")) }
fn plus(d: NaiveDate, n: u64) -> NaiveDate { d + Days::new(n) }
/// Monday a week ago: all of its days are over.
async fn monday(t: &T) -> NaiveDate { let d = t.today().await; d - Days::new(d.weekday().num_days_from_monday() as u64 + 7) }
async fn site(t: &T, billing: &str, more: Value) -> (Value, Value) {
    let co = t.company("Globex").await; let mut b = json!({"name": "Portal rebuild", "company_id": co["id"], "billing": billing}); b.as_object_mut().unwrap().extend(more.as_object().unwrap().clone()); (t.post("/r/projects", b).await, co)
}
async fn price(t: &T, who: &T, bill: Value, cost: i64) { t.post("/r/people_profiles", json!({"user_id": who.user, "bill_rate": bill, "cost_rate": cost, "weekly_hours": 40})).await; }
/// Approved work: (days after the Monday, minutes, phase).
async fn worked(t: &T, who: &T, p: &Value, on: &[(u64, i64, Option<&Value>)]) {
    let mon = monday(t).await; for (d, m, ph) in on { who.post("/r/time_entries", json!({"date": plus(mon, *d), "minutes": m, "project_id": p["id"], "phase_id": ph.map(|p| p["id"].clone())})).await; }
    t.sql(&format!("update time_entries set status = 'approved' where project_id = '{}' and status = 'confirmed'", id(p))).await;
}
async fn portal(t: &T, company: &Value) -> T {
    let inv = t.post(&format!("/companies/{}/portal/people", id(company)), json!({"email": "ana@globex.test", "finance": true})).await; let token = inv["url"].as_str().unwrap().rsplit('/').next().unwrap().to_string();
    let (s, h, v) = raw(t, Method::POST, &format!("/auth/invite/{token}"), &[], json!({"name": "Ana", "password": PASSWORD})).await; assert!(s.is_success(), "{v}"); T { cookie: session(&h), user: v["user_id"].as_str().unwrap().into(), ..t.fork() }
}
async fn ready_of(t: &T, p: &Value) -> Value { list(&t.get(&format!("/invoices/ready?project_id={}", id(p))).await["projects"]).first().cloned().unwrap_or(Value::Null) }
async fn gone(t: &T, table: &str, v: &Value) { let (s, b) = t.req(Method::DELETE, &format!("/r/{table}/{}", id(v)), Value::Null).await; assert!(s.is_success(), "{b}"); t.sql("update time_entries set status = 'approved' where status = 'confirmed'").await; }
async fn page(t: &T, path: &str) -> String {
    use tower::ServiceExt; let r = axum::http::Request::builder().uri(format!("/api/v1{path}")).header("cookie", &t.cookie).body(axum::body::Body::empty()).unwrap(); let r = t.router.clone().oneshot(r).await.unwrap(); assert!(r.status().is_success()); String::from_utf8(axum::body::to_bytes(r.into_body(), 50_000_000).await.unwrap().to_vec()).unwrap()
}
fn says(v: &Value, what: &str) { assert!(v.to_string().contains(what), "should say “{what}”: {v}"); }

// ───────────── agreed maximums ─────────────

#[tokio::test]
async fn a_maximum_shows_what_is_left_and_holds_back_what_does_not_fit() {
    let t = boot().await; let mia = t.member("mia", "member", &[]).await; price(&t, &mia, json!(100), 40).await; let (p, _) = site(&t, "time_materials", json!({"cap_amount": 1000})).await; let path = format!("/projects/{}/cap", id(&p));
    let v = t.get(&path).await; assert_eq!(v["capped"], true); num!(v["left"], 1000); assert!(v["runs_out_on"].is_null()); assert_eq!(v["levels"], json!([75, 90, 100]));
    worked(&t, &mia, &p, &[(0, 480, None), (1, 60, None), (2, 90, None)]).await;
    // 1,050 is worked. The first nine hours fit, the last hour and a half don't.
    let v = t.get(&path).await; num!(v["used"], 1050); num!(v["left"], -50); num!(v["used_pct"], 105); assert_eq!(v["level"], 100); assert_eq!(v["runs_out_on"], json!(t.today().await));
    let r = ready_of(&t, &p).await; num!(r["ready"]["amount"], 900); let over = list(&r["blocked"]).iter().find(|b| b["reason"] == "over_cap").unwrap().clone(); num!(over["amount"], 150); num!(over["left"], 1000);
    let d = t.post("/invoices/ready", json!({"project_id": p["id"]})).await; num!(d["subtotal"], 900);
    let v = t.get(&path).await; num!(v["drafts"], 900); num!(v["open"], 150); num!(v["used"], 1050);
    says(&t.fails(Method::POST, "/invoices/ready", json!({"project_id": p["id"]}), 409).await, "Nothing more fits"); let r = ready_of(&t, &p).await; assert_eq!(r["can_draft"], false);
    // Take off what is past it, or bill all of it: both have to be said.
    let d2 = t.post("/invoices/ready", json!({"project_id": p["id"], "over_cap": "deduct"})).await; num!(d2["subtotal"], 100); gone(&t, "documents", &d2).await;
    let d3 = t.post("/invoices/ready", json!({"project_id": p["id"], "over_cap": "bill"})).await; num!(d3["subtotal"], 150); assert_eq!(d3["allow_over"], true); t.act(&d, "send", json!({"silent": true})).await; t.act(&d3, "send", json!({"silent": true})).await;
    num!(t.get(&path).await["invoiced"], 1050);
    // A credit note gives the room back once it is issued.
    let c = t.act(&d3, "convert", json!({"to": "credit_note"})).await; num!(t.get(&path).await["invoiced"], 1050); t.act(&c, "send", json!({"silent": true})).await; num!(t.get(&path).await["invoiced"], 900);
}

#[tokio::test]
async fn nobody_goes_over_by_accident_however_the_invoice_was_made() {
    let t = boot().await; let mia = t.member("mia", "member", &[]).await; price(&t, &mia, json!("33.33"), 10).await; let (p, co) = site(&t, "time_materials", json!({"cap_amount": "100.00"})).await;
    let typed = |net: f64| { let (t, p, co) = (&t, &p, &co); async move { let d = t.post("/r/documents", json!({"kind": "invoice", "company_id": co["id"], "project_id": p["id"]})).await; t.put(&format!("/documents/{}/lines", id(&d)), json!([{"name": "Work", "quantity": 1, "unit_price": net, "tax_rate": 20}])).await["document"].clone() } };
    let (a, b) = (typed(60.0).await, typed(60.0).await); let (pa, pb) = (format!("/documents/{}/send", id(&a)), format!("/documents/{}/send", id(&b)));
    // Both fit alone. Pressed at the same moment, one goes out and the other says why not.
    let (x, y) = tokio::join!(t.req(Method::POST, &pa, json!({"silent": true})), t.req(Method::POST, &pb, json!({"silent": true}))); assert_eq!([x.0.is_success(), y.0.is_success()].iter().filter(|x| **x).count(), 1, "{x:?} {y:?}");
    let (late, why) = if x.0.is_success() { (&b, &y.1) } else { (&a, &x.1) }; says(why, "20.00 USD over the agreed maximum"); says(why, "allow_over");
    t.fails(Method::PATCH, &format!("/r/documents/{}", id(late)), json!({"status": "sent"}), 422).await;
    t.patch(&format!("/r/documents/{}", id(late)), json!({"allow_over": true})).await; t.act(late, "send", json!({"silent": true})).await;
    // Two people turning the same hours into invoices: the work and the room are taken once.
    let (p2, _) = site(&t, "time_materials", json!({"name": "Second", "cap_amount": "100.00"})).await; worked(&t, &mia, &p2, &[(0, 60, None), (1, 60, None), (2, 60, None), (3, 60, None)]).await;
    let ask = || t.req(Method::POST, "/invoices/ready", json!({"project_id": p2["id"]})); let (x, y) = tokio::join!(ask(), ask()); let made: Vec<&Value> = [&x, &y].iter().filter(|r| r.0.is_success()).map(|r| &r.1).collect(); assert_eq!(made.len(), 1); num!(made[0]["subtotal"], 99.99);
}

#[tokio::test]
async fn past_the_maximum_it_is_not_billed_or_needs_a_yes() {
    let t = boot().await; let mia = t.member("mia", "member", &[]).await; price(&t, &mia, json!(100), 40).await; let (p, co) = site(&t, "time_materials", json!({"cap_amount": 1000, "cap_then": "not_billable"})).await; worked(&t, &mia, &p, &[(0, 480, None), (1, 480, None)]).await;
    let r = ready_of(&t, &p).await; num!(r["ready"]["amount"], 1000); t.fails(Method::POST, "/invoices/ready", json!({"project_id": p["id"], "over_cap": "bill"}), 422).await;
    let d = t.post("/invoices/ready", json!({"project_id": p["id"]})).await; num!(d["subtotal"], 1000); let full = t.get(&format!("/documents/{}/full", id(&d))).await; says(&full["lines"], "Over the agreed maximum, not charged"); num!(list(&full["lines"]).last().unwrap()["amount"], -600); num!(full["document"]["cost_total"], 640);
    t.act(&d, "send", json!({"silent": true})).await; num!(ready_of(&t, &p).await["ready"]["amount"], 0); num!(t.get(&format!("/projects/{}/financials", id(&p))).await["revenue"], 1000);
    // It can't be let through one by one either.
    let x = t.post("/r/documents", json!({"kind": "invoice", "company_id": co["id"], "project_id": p["id"], "allow_over": true})).await; t.put(&format!("/documents/{}/lines", id(&x)), json!([{"name": "More", "quantity": 1, "unit_price": 1}])).await; t.refuse(&x, "send", json!({"silent": true}), 422).await;
    // Work that is booked past the maximum costs money and brings none.
    let next = t.today().await + Days::new(7 - u64::from(t.today().await.weekday().num_days_from_monday())); t.post("/r/bookings", json!({"user_id": mia.user, "project_id": p["id"], "start_date": next, "end_date": next, "hours_per_day": 8})).await;
    let e = t.get(&format!("/projects/{}/expected", id(&p))).await; let f = |k: &str| list(&e["figures"]).iter().find(|f| f["key"] == k).unwrap()["value"].clone(); num!(f("revenue_end"), 1000); num!(f("cost_end"), 960);
    let dr = t.post("/reports/expected/drill", json!({"report": {"project_id": p["id"]}, "column": "revenue_end", "path": [{"field": "project", "value": p["id"]}]})).await; num!(dr["value"], 1000); says(&dr, "past the agreed maximum");

    let (p, _) = site(&t, "time_materials", json!({"name": "Asks", "cap_amount": 500, "cap_then": "approval"})).await; worked(&t, &mia, &p, &[(0, 480, None)]).await; let d = t.post("/invoices/ready", json!({"project_id": p["id"], "over_cap": "bill"})).await; num!(d["subtotal"], 800);
    says(&t.refuse(&d, "send", json!({"silent": true}), 409).await, "approve"); let bo = t.member("bo", "manager", &[]).await; t.act(&d, "request-approval", json!({"approver_ids": [bo.user]})).await; bo.act(&d, "approve", json!({})).await; t.act(&d, "send", json!({"silent": true})).await;
}

#[tokio::test]
async fn phases_have_a_maximum_of_their_own_and_several_projects_share_an_invoice() {
    let t = boot().await; let mia = t.member("mia", "member", &[]).await; price(&t, &mia, json!(100), 40).await; let (p, co) = site(&t, "time_materials", json!({"cap_amount": 1000})).await;
    let ph = |n: &'static str, cap: Value| { let (t, p) = (&t, &p); async move { t.post("/r/project_phases", json!({"project_id": p["id"], "name": n, "cap_amount": cap})).await } }; let (a, b) = (ph("Concept", json!(300)).await, ph("Build", Value::Null).await);
    worked(&t, &mia, &p, &[(0, 120, Some(&a)), (1, 120, Some(&a)), (2, 180, Some(&b))]).await; let v = t.get(&format!("/projects/{}/cap", id(&p))).await; num!(v["phases"][0]["used"], 400); num!(v["used_pct"], 70);
    let d = t.post("/invoices/ready", json!({"project_id": p["id"]})).await; num!(d["subtotal"], 500); let full = t.get(&format!("/documents/{}/full", id(&d))).await; assert_eq!(full["lines"][0]["section"], "Build"); assert_eq!(full["lines"][1]["phase_id"], a["id"]);
    gone(&t, "documents", &d).await; let d = t.post("/invoices/ready", json!({"project_id": p["id"], "over_cap": "deduct"})).await; num!(d["subtotal"], 600); gone(&t, "documents", &d).await;
    let p2 = t.post("/r/projects", json!({"name": "Support", "company_id": co["id"], "billing": "time_materials", "cap_amount": 100})).await; worked(&t, &mia, &p2, &[(3, 60, None), (4, 60, None)]).await;
    let d = t.post("/invoices/from-work", json!({"project_ids": [p["id"], p2["id"]]})).await; num!(d["subtotal"], 600); num!(t.get(&format!("/projects/{}/cap", id(&p2))).await["drafts"], 100); num!(t.get(&format!("/projects/{}/cap", id(&p))).await["drafts"], 500); t.act(&d, "send", json!({"silent": true})).await;
}

#[tokio::test]
async fn warnings_name_the_level_and_no_amounts() {
    let t = boot().await; let mia = t.member("mia", "member", &[]).await; price(&t, &mia, json!(100), 40).await; let pam = t.member("pam", "member", &[]).await; let (p, co) = site(&t, "time_materials", json!({"cap_amount": 1000, "manager_id": pam.user})).await; let path = format!("/projects/{}/cap", id(&p));
    // Whoever runs the project chooses the levels, and nothing else.
    assert_eq!(pam.put(&path, json!({"levels": [50, 80, 50]})).await["levels"], json!([50, 80])); pam.fails(Method::PUT, &path, json!({"amount": 5000}), 403).await; pam.fails(Method::PUT, &path, json!({"then": "warn"}), 403).await; mia.fails(Method::PUT, &path, json!({"levels": [10]}), 403).await;
    worked(&t, &mia, &p, &[(0, 330, None)]).await; let due = || keystead_server::business::caps::warn_due(&t.app); assert_eq!(due().await.unwrap(), 1); assert_eq!(due().await.unwrap(), 0);
    let n = pam.get("/notifications?limit=5").await; says(&n, "55% of the agreed maximum is used"); for x in ["1000", "550", "EUR"] { assert!(!n["data"][0]["title"].to_string().contains(x) && !n["data"][0]["body"].to_string().contains(x)); }
    worked(&t, &mia, &p, &[(1, 180, None)]).await; assert_eq!(due().await.unwrap(), 1); says(&pam.get("/notifications?limit=5").await, "85%");
    // Without rights to money: how full it is, never the sums.
    let v = pam.get(&path).await; num!(v["used_pct"], 85); assert_eq!(v["can_warn"], true); assert_eq!(v["can_change"], false); for k in ["cap", "used", "left", "pace", "currency", "invoiced"] { assert!(v.get(k).is_none(), "{k}"); } assert!(pam.get(&format!("/r/projects/{}", id(&p))).await.get("cap_amount").is_none());
    let (guest, ana) = (t.member("gus", "guest", &[]).await, portal(&t, &co).await); for w in [&guest, &ana] { assert!(w.req(Method::GET, &path, Value::Null).await.0.is_client_error()); }
    let mut other = t.fork(); other.signup("elsewhere@x.test", "Elsewhere").await; other.fails(Method::GET, &path, Value::Null, 404).await;
    let fin = t.member("fin", "member", &["finance:read"]).await; num!(fin.get(&path).await["left"], 150); fin.fails(Method::PUT, &path, json!({"amount": 1}), 403).await;
    assert_eq!(t.put(&path, json!({"amount": null, "expenses": true})).await["capped"], false); t.fails(Method::PUT, &path, json!({"amount": -1}), 422).await; t.fails(Method::PUT, &path, json!({"levels": [0]}), 422).await;
}

// ───────────── a price paid in parts ─────────────

async fn plan(t: &T, p: &Value, parts: Value) -> Value { t.put(&format!("/projects/{}/billing-plan", id(p)), json!({"parts": parts})).await }
fn part<'a>(v: &'a Value, name: &str) -> &'a Value { list(&v["parts"]).iter().find(|p| p["name"] == name).unwrap_or_else(|| panic!("no part {name}: {v}")) }

#[tokio::test]
async fn a_part_of_the_price_is_invoiced_once_it_is_reached_and_only_once() {
    let t = boot().await; let (p, _) = site(&t, "fixed", json!({"budget_amount": "1000.01"})).await; let ph = t.post("/r/project_phases", json!({"project_id": p["id"], "name": "Design"})).await; let path = format!("/projects/{}/billing-plan", id(&p));
    let v = plan(&t, &p, json!([{"name": "Deposit", "percent": "33.33"}, {"name": "Design approved", "percent": "33.33", "phase_id": ph["id"]}, {"name": "Go-live", "percent": "33.34", "due_on": plus(t.today().await, 5)}])).await;
    num!(part(&v, "Deposit")["worth"], 333.30); num!(part(&v, "Go-live")["worth"], 333.41); num!(v["planned"], 1000.01); assert!(list(&v["parts"]).iter().all(|p| p["state"] == "later"));
    assert_eq!(ready_of(&t, &p).await["can_draft"], false); says(&ready_of(&t, &p).await["blocked"], "Design approved can be invoiced when Design is completed");
    let v = t.post(&format!("/billing-parts/{}/reached", id(part(&v, "Deposit"))), json!({})).await; assert_eq!(part(&v, "Deposit")["state"], "ready"); let deposit = part(&v, "Deposit")["id"].clone();
    // Two people at once: one draft.
    let ask = || t.req(Method::POST, "/invoices/ready", json!({"project_id": p["id"], "part_ids": [deposit]})); let (x, y) = tokio::join!(ask(), ask()); let made: Vec<Value> = [x, y].into_iter().filter(|r| r.0.is_success()).map(|r| r.1).collect(); assert_eq!(made.len(), 1); num!(made[0]["subtotal"], 333.30);
    assert_eq!(part(&t.get(&path).await, "Deposit")["state"], "drafted"); t.act(&made[0], "send", json!({"silent": true})).await; let v = t.get(&path).await; assert_eq!(part(&v, "Deposit")["state"], "invoiced"); num!(v["invoiced"], 333.30);
    // A copy of the invoice bills the same part, so it can't go out.
    let copy = t.act(&made[0], "duplicate", json!({})).await; says(&t.refuse(&copy, "send", json!({"silent": true}), 422).await, "was invoiced already"); gone(&t, "documents", &copy).await;
    // An issued credit note opens the part again, by what it gives back.
    let c = t.act(&made[0], "convert", json!({"to": "credit_note", "percent": 50})).await; assert_eq!(part(&t.get(&path).await, "Deposit")["state"], "invoiced"); t.act(&c, "send", json!({"silent": true})).await; let v = t.get(&path).await; assert_eq!(part(&v, "Deposit")["state"], "ready"); num!(part(&v, "Deposit")["left"], 166.65);
    t.patch(&format!("/r/project_phases/{}", id(&ph)), json!({"status": "completed"})).await; let r = ready_of(&t, &p).await; num!(r["ready"]["amount"], 499.95); let d = t.post("/invoices/ready", json!({"project_id": p["id"]})).await; num!(d["subtotal"], 499.95); t.act(&d, "send", json!({"silent": true})).await;
    t.fails(Method::POST, "/invoices/ready", json!({"project_id": p["id"]}), 409).await; t.patch(&format!("/r/projects/{}", id(&p)), json!({"status": "completed"})).await; let d = t.post("/invoices/ready", json!({"project_id": p["id"]})).await; num!(d["subtotal"], 333.41); num!(t.get(&path).await["invoiced"], 1000.01);
}

#[tokio::test]
async fn a_deposit_from_the_quote_counts_and_the_plan_stays_sound() {
    let t = boot().await; let co = t.company("Globex").await; let q = t.doc("quote", &co, &[("Work", 1.0, 1000.0, 20.0)]).await; let q = t.act(&q, "send", json!({"silent": true})).await; t.act(&q, "accept", json!({})).await; let p = t.act(&q, "create-project", json!({})).await; let path = format!("/projects/{}/billing-plan", id(&p));
    let v = plan(&t, &p, json!([{"name": "Deposit", "amount": 300}, {"name": "Rest", "amount": 700, "due_on": t.today().await}])).await;
    let bad = |parts: Value| { let (t, path) = (&t, &path); async move { t.fails(Method::PUT, path, json!({"parts": parts}), 422).await } };
    says(&bad(json!([{"name": "All", "amount": 1001}])).await, "more than was agreed"); says(&bad(json!([{"name": "A", "percent": 60}, {"name": "B", "percent": 60}])).await, "more than 100"); bad(json!([{"name": "A", "percent": 60, "amount": 5}])).await; bad(json!([{"name": "A", "amount": 0}])).await; bad(json!([{"name": " ", "amount": 5}])).await;
    let pre = t.act(&q, "convert", json!({"to": "prepayment_invoice", "percent": 40})).await; t.act(&pre, "send", json!({"silent": true})).await;
    // 400 were billed from the quote: the deposit is done and a hundred of the rest.
    let now = t.get(&path).await; assert_eq!(part(&now, "Deposit")["state"], "invoiced"); num!(part(&now, "Rest")["left"], 600); let d = t.post("/invoices/ready", json!({"project_id": p["id"]})).await; num!(d["subtotal"], 600);
    says(&t.refuse(&q, "convert", json!({"to": "invoice"}), 409).await, "invoiced from the project already");
    says(&t.fails(Method::PUT, &path, json!({"parts": []}), 409).await, "on an invoice"); assert_eq!(list(&t.get(&path).await["parts"]).len(), 2); t.fails(Method::DELETE, &format!("/r/billing_parts/{}", id(part(&v, "Rest"))), Value::Null, 409).await;
    let ph = t.post("/r/project_phases", json!({"project_id": site(&t, "fixed", json!({})).await.0["id"], "name": "Elsewhere"})).await; t.fails(Method::POST, "/r/billing_parts", json!({"project_id": p["id"], "name": "X", "amount": 1, "phase_id": ph["id"]}), 422).await;
    let (tm, _) = site(&t, "time_materials", json!({})).await; t.fails(Method::POST, "/r/billing_parts", json!({"project_id": tm["id"], "name": "X", "amount": 1}), 422).await;
}

#[tokio::test]
async fn whoever_runs_the_project_marks_parts_without_seeing_money() {
    let t = boot().await; let pam = t.member("pam", "member", &[]).await; let mia = t.member("mia", "member", &[]).await; let (p, co) = site(&t, "fixed", json!({"budget_amount": 900, "manager_id": pam.user})).await; let v = plan(&t, &p, json!([{"name": "Kick-off", "amount": 900}])).await; let k = part(&v, "Kick-off")["id"].as_str().unwrap().to_string(); let path = format!("/projects/{}/billing-plan", id(&p));
    mia.fails(Method::POST, &format!("/billing-parts/{k}/reached"), json!({}), 403).await; let v = pam.post(&format!("/billing-parts/{k}/reached"), json!({})).await; assert_eq!(v["parts"][0]["state"], "ready"); assert!(!v.to_string().contains("900.0"), "{v}"); pam.fails(Method::PUT, &path, json!({"parts": []}), 403).await; pam.fails(Method::GET, "/r/billing_parts", Value::Null, 403).await;
    assert!(!pam.get(&format!("/invoices/ready?project_id={}", id(&p))).await.to_string().contains("900.0")); let ana = portal(&t, &co).await; assert!(ana.req(Method::GET, &path, Value::Null).await.0.is_client_error()); let v = pam.post(&format!("/billing-parts/{k}/reached"), json!({"reached": false})).await; assert_eq!(v["parts"][0]["state"], "later");
}

// ───────────── orders clients send ─────────────

async fn bill(t: &T, co: &Value, p: Option<&Value>, net: f64, more: Value) -> Value {
    let mut b = json!({"kind": "invoice", "company_id": co["id"], "project_id": p.map(|p| p["id"].clone())}); b.as_object_mut().unwrap().extend(more.as_object().unwrap().clone()); let d = t.post("/r/documents", b).await; t.put(&format!("/documents/{}/lines", id(&d)), json!([{"name": "Work", "quantity": 1, "unit_price": net, "tax_rate": 20}])).await["document"].clone()
}

#[tokio::test]
async fn invoices_draw_from_a_clients_order_and_never_past_it_by_accident() {
    let t = boot().await; let (p, co) = site(&t, "time_materials", json!({})).await; let p2 = t.post("/r/projects", json!({"name": "Support", "company_id": co["id"], "billing": "time_materials"})).await; let today = t.today().await;
    let o = t.post("/r/client_orders", json!({"company_id": co["id"], "number": " 4500-17 ", "amount": 1000, "end_date": plus(today, 60), "project_ids": [p["id"], p2["id"]]})).await; assert_eq!(o["number"], "4500-17"); let of = |o: &Value| { let (t, path) = (&t, format!("/client-orders?id={}", id(o))); async move { t.get(&path).await["data"][0].clone() } };
    let a = bill(&t, &co, Some(&p), 700.0, json!({"client_order_id": o["id"]})).await; let b = bill(&t, &co, Some(&p2), 700.0, json!({"client_order_id": o["id"]})).await; num!(of(&o).await["drafts"], 1400); num!(of(&o).await["left"], 1000);
    let (pa, pb) = (format!("/documents/{}/send", id(&a)), format!("/documents/{}/send", id(&b))); let (x, y) = tokio::join!(t.req(Method::POST, &pa, json!({"silent": true})), t.req(Method::POST, &pb, json!({"silent": true}))); assert_eq!([x.0.is_success(), y.0.is_success()].iter().filter(|x| **x).count(), 1);
    let (sent, late, why) = if x.0.is_success() { (&a, &b, &y.1) } else { (&b, &a, &x.1) }; says(why, "400.00 USD over order 4500-17"); let checks = t.get(&format!("/documents/{}/full", id(late))).await["checks"].clone(); assert_eq!(checks[0]["kind"], "over_order");
    // Prices with tax don't count; a credit note gives back.
    num!(of(&o).await["drawn"], 700); let c = t.act(sent, "convert", json!({"to": "credit_note"})).await; assert_eq!(c["client_order_id"], o["id"]); t.act(&c, "send", json!({"silent": true})).await; num!(of(&o).await["drawn"], 0); t.act(late, "send", json!({"silent": true})).await; num!(of(&o).await["left"], 300); assert_eq!(list(&of(&o).await["documents"]).len(), 3);
    let more = bill(&t, &co, Some(&p), 400.0, json!({"client_order_id": o["id"]})).await; t.refuse(&more, "send", json!({"silent": true}), 422).await; t.patch(&format!("/r/documents/{}", id(&more)), json!({"allow_over": true})).await; t.act(&more, "send", json!({"silent": true})).await; num!(of(&o).await["left"], -100);
    // Its number is on what the client gets, and stays as it was.
    t.patch(&format!("/r/client_orders/{}", id(&o)), json!({"number": "4500-18"})).await; let link = t.post("/share-links", json!({"object_type": "document", "object_id": late["id"]})).await; let shown = t.fork().post(&format!("/public/share/{}", link["token"].as_str().unwrap()), json!({})).await; assert_eq!(shown["object"]["document"]["client_order"], "4500-17");
    let html = page(&t, &format!("/documents/{}/file?format=html", id(late))).await; assert!(html.contains("4500-17") && !html.contains("4500-18"));
    t.fails(Method::DELETE, &format!("/r/client_orders/{}", id(&o)), Value::Null, 409).await; t.fails(Method::PATCH, &format!("/r/client_orders/{}", id(&o)), json!({"currency": "GBP"}), 409).await;
}

#[tokio::test]
async fn new_invoices_find_their_order_and_owners_hear_in_time() {
    let t = boot().await; let mia = t.member("mia", "member", &[]).await; price(&t, &mia, json!(100), 40).await; let (p, co) = site(&t, "time_materials", json!({})).await; let today = t.today().await; let fin = t.member("fin", "member", &["finance:write"]).await;
    let mk = |n: &'static str, amount: i64, more: Value| { let (fin, co) = (&fin, &co); async move { let mut b = json!({"company_id": co["id"], "number": n, "amount": amount}); b.as_object_mut().unwrap().extend(more.as_object().unwrap().clone()); fin.post("/r/client_orders", b).await } };
    mk("OLD", 5000, json!({"end_date": today - Days::new(1)})).await; mk("SMALL", 100, json!({"end_date": plus(today, 3), "project_ids": [p["id"]]})).await; let right = mk("RIGHT", 900, json!({"end_date": plus(today, 10), "project_ids": [p["id"]]})).await; mk("ALL", 9000, json!({})).await;
    worked(&t, &mia, &p, &[(0, 480, None)]).await; let d = t.post("/invoices/ready", json!({"project_id": p["id"]})).await; assert_eq!(d["client_order_id"], right["id"], "the earliest with room for 800");
    let due = || keystead_server::business::orders::warn_due(&t.app); due().await.unwrap(); let n = fin.get("/notifications?limit=20").await; says(&n, "Order RIGHT of Globex: 88% is used"); says(&n, "Order RIGHT of Globex ends on"); assert!(!n.to_string().contains("Order OLD of Globex ends")); assert_eq!(due().await.unwrap(), 0);
    // Late, closed, or somebody else's.
    let late = bill(&t, &co, None, 10.0, json!({"client_order_id": right["id"], "issue_date": plus(today, 20)})).await; says(&t.refuse(&late, "send", json!({"silent": true}), 422).await, "ended on"); t.patch(&format!("/r/client_orders/{}", id(&right)), json!({"status": "closed"})).await; t.fails(Method::POST, "/r/documents", json!({"kind": "invoice", "company_id": co["id"], "client_order_id": right["id"]}), 422).await;
    let other = t.company("Initech").await; t.fails(Method::POST, "/r/documents", json!({"kind": "invoice", "company_id": other["id"], "client_order_id": right["id"]}), 422).await; t.fails(Method::POST, "/r/client_orders", json!({"company_id": other["id"], "number": "X", "amount": 1, "project_ids": [p["id"]]}), 422).await; t.fails(Method::POST, "/r/client_orders", json!({"company_id": co["id"], "number": "all", "amount": 1}), 422).await; t.fails(Method::POST, "/r/client_orders", json!({"company_id": co["id"], "number": "Y", "amount": 1, "start_date": today, "end_date": today - Days::new(1)}), 422).await;
    // Another currency is counted at the rate of the invoice's day.
    t.post("/r/exchange_rates", json!({"currency": "EUR", "date": today - Days::new(30), "rate": 2})).await; let e = mk("EUR", 100, json!({"currency": "EUR"})).await; bill(&t, &co, None, 50.0, json!({"client_order_id": e["id"], "currency": "USD"})).await; num!(t.get(&format!("/client-orders?id={}", id(&e))).await["data"][0]["drafts"], 25);
    mia.fails(Method::GET, "/client-orders", Value::Null, 403).await;
}

// ───────────── who has to approve ─────────────

async fn rule(t: &T, more: Value) -> Value { let mut b = json!({"name": "Big discounts"}); b.as_object_mut().unwrap().extend(more.as_object().unwrap().clone()); t.post("/r/approval_rules", b).await }
async fn quote(t: &T, co: &Value, price: f64, cost: f64, line_off: f64) -> Value { let d = t.post("/r/documents", json!({"kind": "quote", "company_id": co["id"], "title": "Offer"})).await; t.put(&format!("/documents/{}/lines", id(&d)), json!([{"name": "Work", "quantity": 1, "unit_price": price, "unit_cost": cost, "discount_pct": line_off, "tax_rate": 0}])).await["document"].clone() }
const SILENT: &str = r#"{"silent":true}"#;
fn silent() -> Value { serde_json::from_str(SILENT).unwrap() }

#[tokio::test]
async fn every_way_out_respects_the_rules() {
    let t = boot().await; let co = t.company("Globex").await; let boss = t.member("boss", "manager", &[]).await; let clerk = t.member("clerk", "member", &["finance:write", "agreements:write"]).await;
    let r = rule(&t, json!({"kinds": ["quote", "invoice"], "discount_over": 10})).await; clerk.fails(Method::POST, "/r/approval_rules", json!({"name": "Mine"}), 403).await;
    let fine = quote(&clerk, &co, 100.0, 10.0, 10.0).await; clerk.act(&fine, "send", silent()).await;
    let q = quote(&clerk, &co, 100.0, 10.0, 10.1).await; let at = format!("/r/documents/{}", id(&q)); says(&clerk.refuse(&q, "send", silent(), 409).await, "Big discounts"); let full = clerk.get(&format!("/documents/{}/full", id(&q))).await; assert_eq!(full["approval"]["needed"], true); assert_eq!(full["approval"]["reasons"][0]["text"], "Big discounts");
    let tried = clerk.get(&format!("/approval-rules/{}/check", id(&r))).await; assert_eq!((tried["looked_at"].clone(), tried["total"].clone(), tried["data"][0]["id"].clone()), (json!(2), json!(1), q["id"].clone()));
    // The API, a manager in a hurry, a bulk change, a link, a signing request.
    for (who, m, path, b) in [(&clerk, Method::PATCH, at.clone(), json!({"status": "sent"})), (&t, Method::PATCH, at.clone(), json!({"status": "approved"})), (&boss, Method::POST, format!("/documents/{}/approve", id(&q)), json!({})), (&clerk, Method::PATCH, at.clone(), json!({"status": "accepted"})), (&clerk, Method::POST, "/share-links".into(), json!({"object_type": "document", "object_id": q["id"]}))] { assert_eq!(who.req(m.clone(), &path, b).await.0, 409, "{m} {path}"); }
    let (_, bulk) = clerk.req(Method::POST, "/r/documents/bulk", json!({"update": [{"id": q["id"], "status": "sent"}]})).await; assert_eq!(t.reload("documents", &q).await["status"], "draft", "{bulk}");
    let a = clerk.post(&format!("/agreements/from-document/{}", id(&q)), json!({})).await; let aid = id(&a["agreement"]).to_string(); let mut r = a["recipients"].clone(); r[0]["name"] = json!("Ada"); r[0]["email"] = json!("ada@sign.example"); clerk.put(&format!("/agreements/{aid}/recipients"), r).await; let (s, v) = clerk.req(Method::POST, &format!("/agreements/{aid}/send"), json!({})).await; assert!(s.is_client_error(), "{v}"); says(&v, "approved first"); assert_eq!(t.reload("documents", &q).await["status"], "draft");
    // A discount that comes along with the new status counts as well.
    let sly = quote(&clerk, &co, 100.0, 10.0, 0.0).await; says(&clerk.fails(Method::PATCH, &format!("/r/documents/{}", id(&sly)), json!({"discount_pct": 50, "status": "sent"}), 409).await, "Big discounts"); let taken = quote(&clerk, &co, 100.0, 10.0, 0.0).await; t.put(&format!("/documents/{}/lines", id(&taken)), json!([{"name": "Work", "quantity": 1, "unit_price": 100}, {"name": "Goodwill", "quantity": 1, "unit_price": -20}])).await; clerk.refuse(&taken, "send", silent(), 409).await;
    // A token of the clerk, and an automation.
    let tok = clerk.post("/auth/tokens", json!({"name": "agent", "scope": "write"})).await; let (s, _, v) = raw(&t, Method::PATCH, &at, &[("authorization", &format!("Bearer {}", tok["token"].as_str().unwrap()))], json!({"status": "sent"})).await; assert_eq!(s, 409, "{v}");
    // A schedule asks instead of sending.
    let today = t.today().await; let mk = json!({"kind": "document", "name": "Monthly", "rrule": {"freq": "monthly"}, "next_run": today, "template": {"kind": "invoice", "company_id": co["id"], "issue": true, "discount_pct": 20, "lines": [{"name": "Hosting", "quantity": 1, "unit_price": 100}]}}); clerk.post("/r/recurring_rules", mk).await; keystead_server::business::jobs::run_due(&t.app).await.unwrap();
    let made = t.get("/r/documents?filter=%7B%22field%22%3A%22kind%22%2C%22op%22%3A%22eq%22%2C%22value%22%3A%22invoice%22%7D").await; assert_eq!(made["data"][0]["status"], "pending_approval", "{made}"); assert!(list(&boss.get("/approvals").await["data"]).iter().any(|d| d["id"] == made["data"][0]["id"]));
    // Once somebody agreed it goes out, and the link works.
    clerk.act(&q, "request-approval", json!({})).await; boss.act(&q, "approve", json!({})).await; clerk.act(&q, "send", silent()).await; let link = clerk.post("/share-links", json!({"object_type": "document", "object_id": q["id"]})).await; let open = format!("/public/share/{}", link["token"].as_str().unwrap()); t.post(&open, json!({})).await;
    // Changing it means asking again, and the old link is closed meanwhile.
    clerk.patch(&at, json!({"status": "draft"})).await; clerk.patch(&at, json!({"title": "Better offer"})).await; t.fails(Method::POST, &open, json!({}), 404).await; clerk.refuse(&q, "send", silent(), 409).await;
}

#[tokio::test]
async fn steps_all_or_any_and_never_your_own() {
    let t = boot().await; let co = t.company("Globex").await; let m = |n: &'static str| { let t = &t; async move { t.member(n, "member", &["finance:write"]).await } }; let (ann, bob, cat, dan) = (m("ann").await, m("bob").await, m("cat").await, m("dan").await); let boss = t.member("boss", "manager", &[]).await;
    rule(&t, json!({"name": "Low margin", "margin_under": 30, "steps": [{"approver_ids": [ann.user, bob.user], "need": "all"}, {"approver_ids": [cat.user, dan.user], "need": "any"}]})).await; rule(&t, json!({"name": "Large", "total_over": 5000, "company_id": co["id"], "steps": [{"approver_ids": [cat.user]}]})).await;
    let other = t.company("Initech").await; let big = quote(&dan, &other, 9000.0, 1.0, 0.0).await; dan.act(&big, "send", silent()).await;
    let q = quote(&dan, &co, 6000.0, 5000.0, 0.0).await; dan.act(&q, "request-approval", json!({"note": "Please"})).await;
    // Cat is asked for the total now, and for the margin only once Ann and Bob agreed. Dan wrote it.
    let ids = |v: &Value, w: &T| list(&v["data"]).iter().any(|d| d["id"] == q["id"]) as u8 + (w.user.is_empty() as u8); for (w, n) in [(&ann, 1), (&bob, 1), (&cat, 1), (&dan, 0), (&boss, 0)] { assert_eq!(ids(&w.get("/approvals").await, w), n); }
    dan.refuse(&q, "approve", json!({}), 403).await; boss.refuse(&q, "approve", json!({}), 403).await; cat.act(&q, "approve", json!({})).await; ann.act(&q, "approve", json!({"note": "ok"})).await; assert_eq!(t.reload("documents", &q).await["status"], "pending_approval"); cat.refuse(&q, "approve", json!({}), 403).await;
    let rows = t.get(&format!("/documents/{}/full", id(&q))).await["approvals"].clone(); assert!(list(&rows).iter().any(|a| a["status"] == "waiting" && a["approver_id"] == json!(cat.user) && a["why"] == "Low margin")); assert!(!list(&rows).iter().any(|a| a["approver_id"] == json!(dan.user)));
    bob.act(&q, "approve", json!({})).await; assert_eq!(cat.act(&q, "approve", json!({})).await["status"], "approved"); dan.act(&q, "send", silent()).await;
    // One no sends it back, and everybody is asked afresh.
    let q = quote(&dan, &co, 100.0, 90.0, 0.0).await; dan.act(&q, "request-approval", json!({})).await; ann.act(&q, "approve", json!({})).await; bob.act(&q, "decline", json!({"note": "Too low"})).await; assert_eq!(t.reload("documents", &q).await["status"], "draft"); dan.act(&q, "request-approval", json!({})).await; ann.act(&q, "approve", json!({})).await; assert_eq!(t.reload("documents", &q).await["status"], "pending_approval");
    // The owner can't sign either; with nobody left from the step, another manager can.
    let mine = quote(&dan, &co, 100.0, 90.0, 0.0).await; t.patch(&format!("/r/documents/{}", id(&mine)), json!({"owner_id": ann.user})).await; dan.act(&mine, "request-approval", json!({})).await; ann.refuse(&mine, "approve", json!({}), 403).await; dan.fails(Method::POST, &format!("/documents/{}/request-approval", id(&quote(&dan, &co, 100.0, 1.0, 0.0).await)), json!({"approver_ids": [dan.user]}), 422).await;
    let own = quote(&cat, &co, 9000.0, 1.0, 0.0).await; cat.act(&own, "request-approval", json!({})).await; assert_eq!(boss.act(&own, "approve", json!({})).await["status"], "approved");
    // A rule made later also counts, and only for what isn't signed.
    rule(&t, json!({"name": "Everything", "kinds": ["quote"], "steps": [{"approver_ids": [bob.user]}]})).await; says(&cat.refuse(&own, "send", silent(), 409).await, "Everything"); cat.act(&own, "request-approval", json!({})).await; boss.refuse(&own, "approve", json!({}), 403).await; bob.act(&own, "approve", json!({})).await; cat.act(&own, "send", silent()).await;
    // What people read never says how low the margin is.
    for w in [&ann, &bob, &cat] { let n = w.get("/notifications?limit=50").await.to_string(); assert!(!n.leaks("5000") && !n.contains("16.6"), "{n}"); }
    let alone = boot().await; let co = alone.company("Solo").await; rule(&alone, json!({"name": "All"})).await; let q = quote(&alone, &co, 1.0, 0.0, 0.0).await; says(&alone.refuse(&q, "request-approval", json!({}), 409).await, "Nobody else");
}

#[tokio::test]
async fn somebody_stands_in_and_reminders_come() {
    let t = boot().await; let co = t.company("Globex").await; let m = |n: &'static str| { let t = &t; async move { t.member(n, "member", &["finance:write"]).await } }; let (ann, bob, dan) = (m("ann").await, m("bob").await, m("dan").await); let mia = t.member("mia", "member", &[]).await; let today = t.today().await; let run = || keystead_server::business::approval::run_due(&t.app);
    rule(&t, json!({"name": "All quotes", "kinds": ["quote"], "remind_days": 2, "steps": [{"approver_ids": [ann.user], "need": "all"}]})).await;
    ann.fails(Method::PUT, "/approvals/stand-ins", json!({"stand_in_id": mia.user}), 422).await; dan.fails(Method::PUT, "/approvals/stand-ins", json!({"user_id": ann.user, "stand_in_id": dan.user}), 403).await; ann.put("/approvals/stand-ins", json!({"stand_in_id": bob.user})).await;
    // Without days it follows approved time off.
    let a = quote(&dan, &co, 10.0, 0.0, 0.0).await; dan.act(&a, "request-approval", json!({})).await; bob.refuse(&a, "approve", json!({}), 403).await; let off = ann.post("/r/time_off", json!({"start_date": today, "end_date": today, "kind": "vacation"})).await; run().await.unwrap(); bob.refuse(&a, "approve", json!({}), 403).await;
    t.sql(&format!("update time_off set status = 'approved' where id = '{}'", id(&off))).await; run().await.unwrap(); let w = bob.get("/approvals").await; assert_eq!(w["data"][0]["instead_of"], "ann"); says(&bob.get("/notifications?limit=5").await, "for ann"); assert_eq!(bob.act(&a, "approve", json!({})).await["status"], "approved");
    let b = quote(&dan, &co, 10.0, 0.0, 0.0).await; dan.act(&b, "request-approval", json!({})).await; let rows = t.get(&format!("/documents/{}/full", id(&b))).await["approvals"].clone(); assert_eq!((rows[0]["approver_name"].as_str(), rows[0]["stand_in_for"].as_str()), (Some("bob"), Some("ann"))); assert_eq!(ann.act(&b, "approve", json!({})).await["status"], "approved", "back early");
    // A stand-in never decides on their own work.
    let c = quote(&bob, &co, 10.0, 0.0, 0.0).await; bob.act(&c, "request-approval", json!({})).await; bob.refuse(&c, "approve", json!({}), 403).await; assert_eq!(ann.get("/approvals").await["total"], 1);
    assert_eq!(run().await.unwrap(), 0); t.sql("update approvals set told_at = now() - interval '49 hours' where status = 'pending'").await; assert_eq!(run().await.unwrap(), 1); assert_eq!(run().await.unwrap(), 0); says(&ann.get("/notifications?limit=5").await, "Still waiting");
    ann.put("/approvals/stand-ins", json!({"stand_in_id": bob.user, "start_date": plus(today, 3), "end_date": plus(today, 9)})).await; assert_eq!(ann.get("/approvals/stand-ins").await["data"][0]["now"], false); assert_eq!(ann.put("/approvals/stand-ins", json!({})).await["total"], 0); mia.fails(Method::GET, "/approvals/stand-ins", Value::Null, 403).await;
}

#[tokio::test]
async fn agents_keep_to_their_rights_here_too() {
    let t = boot().await; let co = t.company("Globex").await; let other = t.company("Initech").await; t.member("boss", "manager", &[]).await; let boss = t.member("boss2", "manager", &[]).await;
    rule(&t, json!({"name": "Any quote", "kinds": ["quote"]})).await; rule(&t, json!({"name": "Only Initech", "company_id": other["id"]})).await; t.post("/r/client_orders", json!({"company_id": other["id"], "number": "PO-9", "amount": 10})).await; t.post("/r/client_orders", json!({"company_id": co["id"], "number": "PO-1", "amount": 10})).await;
    let mk = async |acts: Value| { let a = boss.post("/agents", json!({"name": "Helper", "rules": {"areas": {"finance": "change", "projects": "change", "crm": "view"}, "acts": acts, "companies": [co["id"]]}})).await; boss.post(&format!("/agents/{}/key", id(&a)), json!({})).await["key"].as_str().unwrap().to_string() };
    let k = mk(json!({"money": "yes"})).await; let by = async |k: &str, m: Method, p: &str, b: Value| { let (s, _, v) = raw(&t, m, p, &[("authorization", &format!("Bearer {k}"))], b).await; (s.as_u16(), v) };
    // It sees the orders of its client only, and can't answer, allow or change rules without that right.
    let (s, v) = by(&k, Method::GET, "/client-orders", Value::Null).await; assert_eq!((s, v["total"].clone()), (200, json!(1)), "{v}"); assert_eq!(by(&k, Method::GET, "/r/approval_rules", Value::Null).await.1["total"], 1);
    let q = quote(&t, &co, 100.0, 1.0, 0.0).await; let at = format!("/r/documents/{}", id(&q)); let (s, v) = by(&k, Method::PATCH, &at, json!({"status": "sent"})).await; assert_eq!(s, 409, "{v}");
    assert_eq!(by(&k, Method::POST, &format!("/documents/{}/request-approval", id(&q)), json!({})).await.0, 200);
    for (m, p, b) in [(Method::PATCH, at.as_str(), json!({"status": "approved"})), (Method::PATCH, at.as_str(), json!({"allow_over": true})), (Method::POST, &format!("/documents/{}/approve", id(&q)), json!({})), (Method::POST, "/r/approval_rules", json!({"name": "x"})), (Method::PUT, "/approvals/stand-ins", json!({}))] { let (s, v) = by(&k, m, p, b).await; assert_eq!(s, 403, "{p} {v}"); }
}

// ───────────── quotes worked out in hours ─────────────

#[tokio::test]
async fn a_grid_of_weeks_uses_the_rates_of_each_week() {
    let t = boot().await; let co = t.company("Globex").await; let start = plus(monday(&t).await, 21); let turn = plus(start, 14); let fin = t.member("fin", "member", &["finance:write"]).await; let mia = t.member("mia", "member", &[]).await;
    let role = t.post("/r/job_roles", json!({"name": "Senior", "bill_rate": 100, "cost_rate": 60})).await; let card = async |from: Value, to: Value, hourly: i64| { let c = t.post("/r/rate_cards", json!({"name": format!("Card {hourly}"), "is_default": true, "valid_from": from, "valid_to": to})).await; t.post("/r/rates", json!({"rate_card_id": c["id"], "job_role_id": role["id"], "hourly": hourly})).await; c };
    let old = card(Value::Null, json!(turn - Days::new(1)), 120).await; card(json!(turn), Value::Null, 150).await; assert_eq!(t.reload("rate_cards", &old).await["is_default"], true, "one after the other"); t.fails(Method::PATCH, &format!("/r/rate_cards/{}", id(&old)), json!({"valid_from": turn}), 422).await;
    let q = fin.post("/r/documents", json!({"kind": "quote", "company_id": co["id"], "title": "Rollout", "discount_pct": 10})).await; let at = format!("/documents/{}/grid", id(&q)); let lines = format!("/documents/{}/lines", id(&q)); fin.put(&lines, json!([{"name": "Travel", "quantity": 1, "unit_price": 500, "tax_rate": 0}])).await;
    let grid = |hours: Value, version: Value| json!({"unit": "week", "start_date": plus(start, 2), "weeks": 4, "rows": [{"key": "a", "job_role_id": role["id"], "hours": hours}], "lines_version": version});
    let v = fin.put(&at, grid(json!({"1": 10, "2": 10, "3": 10, "4": 10}), Value::Null)).await; assert_eq!(v["start_date"], json!(start), "weeks begin on Monday");
    assert_eq!((v["total"]["price"].clone(), v["total"]["cost"].clone(), v["total"]["margin"].clone(), v["total"]["margin_pct"].clone(), v["net"]["price"].clone()), (json!(5400), json!(2400), json!(3000), json!(55.56), json!(4860)), "{v}"); assert_eq!((v["columns"][0]["total"]["price"].clone(), v["columns"][2]["total"]["price"].clone(), v["lines_changed"].clone()), (json!(1200), json!(1500), json!(false)));
    let full = fin.get(&format!("/documents/{}/full", id(&q))).await; let ls = list(&full["lines"]).clone(); assert_eq!(ls.iter().map(|l| (l["name"].as_str().unwrap(), l["quantity"].to_string(), l["unit_price"].to_string())).collect::<Vec<_>>(), [("Travel", "1.0".into(), "500.0".into()), ("Senior", "20.0".into(), "120.0".into()), ("Senior", "20.0".into(), "150.0".into())]); assert_eq!(full["document"]["subtotal"], json!(5310.0));
    // Text given to a line stays when the hours change; other lines are left alone.
    let mut rows = ls.clone(); rows[1]["description"] = json!("On site"); let full = fin.put(&lines, json!(rows)).await; fin.fails(Method::PUT, &at, grid(json!({"1": 1}), v["lines_version"].clone()), 409).await;
    let v = fin.put(&at, grid(json!({"1": 7.5, "4": 0}), full["lines_version"].clone())).await; assert_eq!(v["total"]["price"], 900); let full = fin.get(&format!("/documents/{}/full", id(&q))).await; assert_eq!((list(&full["lines"]).len(), full["lines"][1]["description"].as_str(), full["lines"][1]["id"].clone()), (2, Some("On site"), ls[1]["id"].clone()));
    let mut by_hand = list(&full["lines"]).clone(); by_hand[1]["quantity"] = json!(8); fin.put(&lines, json!(by_hand)).await; assert_eq!(fin.get(&at).await["lines_changed"], true); let v = fin.put(&at, grid(json!({"1": 7.5}), Value::Null)).await; assert_eq!(v["lines_changed"], false);
    // New prices show at once on a draft, and never on what went out.
    t.sql("update rates set hourly = 130 where hourly = 120").await; let v = fin.get(&at).await; assert_eq!((v["rates_changed"].clone(), v["total"]["price"].clone()), (json!(true), json!(975))); fin.put(&at, grid(json!({"1": 7.5}), Value::Null)).await; fin.act(&q, "send", silent()).await; t.sql("update rates set hourly = 990 where hourly = 130").await; let v = fin.get(&at).await; assert_eq!((v["total"]["price"].clone(), v["can_change"].clone()), (json!(975), json!(false))); fin.fails(Method::PUT, &at, grid(json!({}), Value::Null), 409).await;
    // Nobody without finance gets to see any of it.
    mia.fails(Method::GET, &at, Value::Null, 403).await; let link = fin.post("/share-links", json!({"object_type": "document", "object_id": q["id"]})).await; let shown = t.post(&format!("/public/share/{}", link["token"].as_str().unwrap()), json!({})).await.to_string(); assert!(!shown.contains("grid") && !shown.contains("unit_cost") && !shown.contains("margin"), "{shown}");
    assert!(fin.get(&format!("/r/documents/{}", id(&q))).await.get("grid").is_none());
    let copy = fin.act(&q, "duplicate", json!({})).await; let v = fin.get(&format!("/documents/{}/grid", id(&copy))).await; assert_eq!((v["rows"][0]["hours"]["1"].clone(), v["rates_changed"].clone()), (json!(7.5), json!(true)));
    let v = fin.put(&format!("/documents/{}/grid", id(&copy)), json!({"unit": "week", "rows": []})).await; assert_eq!(v["unit"], Value::Null); assert_eq!(list(&fin.get(&format!("/documents/{}/full", id(&copy))).await["lines"]).len(), 1);
}

#[tokio::test]
async fn a_won_grid_becomes_phases_bookings_and_budget() {
    let t = boot().await; let co = t.company("Globex").await; let start = plus(monday(&t).await, 14); let role = t.post("/r/job_roles", json!({"name": "Engineer", "bill_rate": 100, "cost_rate": 50})).await; let ann = t.member("ann", "member", &[]).await; t.post("/r/people_profiles", json!({"user_id": ann.user, "bill_rate": 80, "cost_rate": 40})).await; let fin = t.member("fin", "member", &["finance:write", "projects:write"]).await;
    let q = t.post("/r/documents", json!({"kind": "quote", "company_id": co["id"], "title": "Build"})).await; let at = format!("/documents/{}/grid", id(&q));
    let body = |days: bool| json!({"unit": "phase", "columns": [{"key": "d", "name": "Design", "start_date": days.then_some(start), "end_date": days.then_some(plus(start, 4))}, {"key": "b", "name": "Build", "start_date": plus(start, 7), "end_date": plus(start, 18)}], "rows": [{"job_role_id": role["id"], "hours": {"d": 20, "b": 160}}, {"user_id": ann.user, "price": 90, "hours": {"d": 10}}]});
    t.fails(Method::PUT, &at, json!({"unit": "phase", "columns": [{"name": "A"}], "rows": [{"job_role_id": role["id"], "user_id": ann.user}]}), 422).await; let v = t.put(&at, body(false)).await; assert_eq!((v["total"]["price"].clone(), v["total"]["cost"].clone()), (json!(18900), json!(9400)), "{v}"); t.act(&q, "send", silent()).await; t.act(&q, "accept", json!({"name": "Ada"})).await;
    let go = format!("/documents/{}/create-project", id(&q)); let shift = plus(start, 7); let b = json!({"with_bookings": true, "start_date": shift, "billing": "time_materials", "maximum": true}); t.fails(Method::POST, &go, b.clone(), 409).await; assert!(t.reload("documents", &q).await["project_id"].is_null(), "nothing half done");
    t.sql(&format!("update documents set grid = jsonb_set(jsonb_set(grid, '{{columns,0,start_date}}', '\"{start}\"'), '{{columns,0,end_date}}', '\"{}\"') where id = '{}'", plus(start, 4), id(&q))).await;
    fin.fails(Method::POST, &go, b.clone(), 403).await; let p = t.post(&go, b).await; assert_eq!((p["billing"].as_str(), p["start_date"].clone(), p["cap_amount"].clone(), p["budget_hours"].clone()), (Some("time_materials"), json!(shift), json!(18900.0), json!(190.0)), "{p}"); assert_eq!(p["due_date"], json!(plus(start, 25)));
    let ph = t.get("/r/project_phases?sort=position").await; assert_eq!((ph["data"][0]["name"].as_str(), ph["data"][0]["start_date"].clone(), ph["data"][1]["due_date"].clone(), ph["data"][1]["budget_amount"].clone()), (Some("Design"), json!(shift), json!(plus(start, 25)), json!(16000.0)));
    // 160 hours in ten working days are two people; everything moved a week.
    let bk = t.get("/r/bookings?sort=start_date").await; let of = |f: &str, v: Value| list(&bk["data"]).iter().filter(|b| b[f] == v).cloned().collect::<Vec<_>>(); let (roles, anns) = (of("job_role_id", role["id"].clone()), of("user_id", json!(ann.user))); assert_eq!((roles.len(), anns.len()), (3, 1), "{bk}");
    assert_eq!((roles[0]["start_date"].clone(), roles[0]["hours_per_day"].clone(), roles[1]["hours_per_day"].clone(), roles[1]["end_date"].clone(), anns[0]["hours_per_day"].clone()), (json!(shift), json!(4), json!(8), json!(plus(start, 25)), json!(2)));
    let m = t.get("/r/project_members").await; let m = list(&m["data"]).iter().find(|m| m["user_id"] == json!(ann.user)).unwrap().clone(); assert_eq!(m["bill_rate"], 90.0); let cap = t.get(&format!("/projects/{}/cap", id(&p))).await; assert_eq!(cap["cap"], "18900.00");
}

/// What a caller learns about a record that isn't theirs, over every general route: nothing.
async fn hidden(by: &impl AsyncFn(Method, String, Value) -> (u16, Value), table: &str, kind: &str, row: &str, word: &str) {
    let mut all = String::new();
    for p in [format!("/r/{table}"), format!("/r/{table}?q={word}"), format!("/events?object_type={kind}&limit=200"), "/events?limit=200".into(), format!("/search?q={word}"), format!("/graph/search?q={word}&kinds={kind}"), format!("/r/{table}?limit=200&fields=id")] { let (s, v) = by(Method::GET, p.clone(), Value::Null).await; assert!(s < 500, "{p} {v}"); all += &v.to_string(); }
    for p in [format!("/r/{table}/{row}"), format!("/events?object_type={kind}&object_id={row}"), format!("/history/{kind}/{row}"), format!("/graph/{kind}/{row}")] { let (s, v) = by(Method::GET, p.clone(), Value::Null).await; assert!((400..500).contains(&s), "{p} {s} {v}"); all += &v.to_string(); }
    let title = if table == "client_orders" { "number" } else { "name" }; let client = if table == "billing_parts" { "project_id.company_id.name" } else { "company_id.name" }; let q = |m: Value| json!({"source": table, "measures": m});
    for (p, b) in [("/query", q(json!([title, client]))), ("/query", { let mut v = q(json!(["count"])); v["group_by"] = json!([client, title]); v }), ("/query/drill", json!({"query": q(json!(["count"])), "columns": [title, client]})), ("/exports", json!({"what": "draft", "type": "table", "name": "x", "format": "csv", "as": "base64", "settings": {"query": q(json!([title, client]))}}))] { let (s, v) = by(Method::POST, p.into(), b).await; assert!(s < 500, "{p} {v}"); all += &v.to_string(); }
    let (_, v) = by(Method::POST, "/query".into(), json!({"source": table, "measures": ["count"], "filter": {"field": title, "op": "contains", "value": word}})).await; if v["rows"].is_array() { assert_eq!(v["rows"][0]["value"], 0, "{table} {v}"); }
    assert!(!all.contains(word) && !all.replace(&format!("/{row}"), "").contains(row), "{table}: {all}");
}
#[tokio::test]
async fn limits_hold_for_whoever_sends_it_and_say_nothing_of_what_they_may_not_see() {
    let t = boot().await; let (a, b) = (t.company("Globex").await, t.company("Initech").await); let boss = t.member("boss", "manager", &[]).await;
    let project = |name: &'static str, cap: Value| { let (t, b) = (&t, &b); async move { t.post("/r/projects", json!({"name": name, "company_id": b["id"], "billing": "time_materials", "cap_amount": cap})).await } }; let (seen, unseen) = (project("Shared", Value::Null).await, project("Zebrawork", json!(100)).await);
    let r = rule(&t, json!({"name": "Zebrarule", "company_id": b["id"], "kinds": ["quote"], "total_over": 1})).await; rule(&t, json!({"name": "For all", "discount_over": 90})).await; rule(&t, json!({"name": "For Globex", "company_id": a["id"], "discount_over": 90})).await; t.patch(&format!("/r/approval_rules/{}", id(&r)), json!({"total_over": 2})).await;
    let order = t.post("/r/client_orders", json!({"company_id": b["id"], "number": "Zebraorder", "amount": 77})).await; let part = { let f = t.post("/r/projects", json!({"name": "Fixed", "company_id": b["id"], "billing": "fixed"})).await; t.post("/r/billing_parts", json!({"project_id": f["id"], "name": "Zebrapart", "amount": 5})).await };
    // Both see one client, and one project of the other.
    let cy = t.member("cy", "member", &[]).await; let bundle = t.post("/org/bundles", json!({"name": "One client", "reach": "assigned", "company_ids": [a["id"]], "project_ids": [seen["id"]], "grants": ["crm:read", "projects:read", "finance:write", "ontology:read"]})).await; t.put(&format!("/org/members/{}/bundles", cy.user), json!({"bundle_ids": [bundle["id"]]})).await;
    let ag = boss.post("/agents", json!({"name": "Helper", "rules": {"areas": {"finance": "change", "projects": "view", "crm": "view", "reports": "view"}, "acts": {"money": "yes"}, "companies": [a["id"]], "projects": [seen["id"]]}})).await; let key = boss.post(&format!("/agents/{}/key", id(&ag)), json!({})).await["key"].as_str().unwrap().to_string();
    let person = async |m: Method, p: String, b: Value| { let (s, v) = cy.req(m, &p, b).await; (s.as_u16(), v) }; let agent = async |m: Method, p: String, b: Value| { let (s, _, v) = raw(&t, m, &p, &[("authorization", &format!("Bearer {key}"))], b).await; (s.as_u16(), v) };
    for (table, kind, row, word) in [("approval_rules", "approval_rule", &r, "Zebrarule"), ("client_orders", "client_order", &order, "Zebraorder"), ("billing_parts", "billing_part", &part, "Zebrapart")] { hidden(&person, table, kind, id(row), word).await; hidden(&agent, table, kind, id(row), word).await; }
    for by in ["person", "agent"] {
        let call = async |m: Method, p: String, b: Value| if by == "person" { person(m, p, b).await } else { agent(m, p, b).await };
        let (_, v) = call(Method::GET, "/r/approval_rules".into(), Value::Null).await; assert_eq!(v["total"], 2, "{by} {v}"); assert_eq!(call(Method::GET, format!("/approval-rules/{}/check", id(&r)), Value::Null).await.0, 404);
        let send = async |d: &Value| call(Method::PATCH, format!("/r/documents/{}", id(d)), json!({"status": "sent"})).await;
        // Seen through its project: the rule of its client still holds, and the page names it.
        let q = t.post("/r/documents", json!({"kind": "quote", "company_id": b["id"], "project_id": seen["id"], "title": "Offer"})).await; t.put(&format!("/documents/{}/lines", id(&q)), json!([{"name": "Work", "quantity": 1, "unit_price": 50}])).await;
        let (s, v) = send(&q).await; assert_eq!(s, 409, "{by} {v}"); says(&v, "Zebrarule"); let (s, v) = call(Method::GET, format!("/documents/{}/full", id(&q)), Value::Null).await; assert_eq!((s, &v["approval"]["needed"]), (200, &json!(true)), "{v}"); assert!(!v["approval"].to_string().contains("total_over"));
        // The same for a client's order and for the maximum of a project out of sight, without their figures.
        let i = bill(&t, &b, Some(&seen), 500.0, json!({"client_order_id": order["id"]})).await; let (s, v) = send(&i).await; assert_eq!(s, 422, "{by} {v}"); says(&v, "order"); assert!(!v.to_string().contains("Zebra") && !v.to_string().leaks("423"), "{v}");
        let i = bill(&t, &a, None, 500.0, json!({})).await; t.sql(&format!("update document_lines set project_id = '{}' where document_id = '{}'", id(&unseen), id(&i))).await; t.patch(&format!("/r/documents/{}", id(&i)), json!({"client_order_id": null})).await;
        let (s, v) = send(&i).await; assert_eq!(s, 422, "{by} {v}"); says(&v, "maximum of a project"); let (_, v) = call(Method::GET, format!("/documents/{}/full", id(&i)), Value::Null).await; says(&v["checks"], "over_cap"); assert!(!v["checks"].to_string().contains(id(&unseen)) && !v["checks"].to_string().contains("Zebrawork"), "{v}");
    }
    // Afterwards the limits on what they see are back in place.
    assert_eq!(cy.get("/r/companies").await["total"], t.get("/r/companies?q=Globex").await["total"].as_i64().unwrap() + 1);
}
