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
