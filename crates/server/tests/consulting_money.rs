//! Money of a consulting company: agreed maximums, billing plans, client orders, approval rules and the role grid.
mod common; mod kit;
#[path = "common/biz.rs"] mod biz;
use axum::http::Method;
use biz::id;
use chrono::{Datelike, Days, NaiveDate};
use common::{T, boot};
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
    mia.fails(Method::POST, &format!("/billing-parts/{k}/reached"), json!({}), 403).await; let v = pam.post(&format!("/billing-parts/{k}/reached"), json!({})).await; assert_eq!(v["parts"][0]["state"], "ready"); assert!(!v.to_string().contains("900"), "{v}"); pam.fails(Method::PUT, &path, json!({"parts": []}), 403).await; pam.fails(Method::GET, "/r/billing_parts", Value::Null, 403).await;
    assert!(!pam.get(&format!("/invoices/ready?project_id={}", id(&p))).await.to_string().contains("900")); let ana = portal(&t, &co).await; assert!(ana.req(Method::GET, &path, Value::Null).await.0.is_client_error()); let v = pam.post(&format!("/billing-parts/{k}/reached"), json!({"reached": false})).await; assert_eq!(v["parts"][0]["state"], "later");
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
