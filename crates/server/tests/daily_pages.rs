//! Daily pages: my week, what is ready to invoice, what to send and to chase.
mod common; mod kit;
#[path = "common/biz.rs"] mod biz;
use axum::http::Method;
use biz::id;
use chrono::{Datelike, Days, NaiveDate};
use common::{T, boot};
use kit::{PASSWORD, raw, session};
use serde_json::{Value, json};

fn list(v: &Value) -> &Vec<Value> { v.as_array().unwrap_or_else(|| panic!("not a list: {v}")) }
/// Monday a week ago: all of its days are over.
async fn monday(t: &T) -> NaiveDate { let d = t.today().await; d - Days::new(d.weekday().num_days_from_monday() as u64 + 7) }
fn plus(d: NaiveDate, n: u64) -> NaiveDate { d + Days::new(n) }

#[tokio::test]
async fn my_week_shows_the_plan_beside_the_hours_and_logs_nothing_by_itself() {
    let t = boot().await; let mon = monday(&t).await; let mia = t.member("mia", "member", &[]).await; t.put("/time/policy", json!({"settings": {"gaps": "off"}})).await;
    let co = t.company("Globex").await; let p = t.post("/r/projects", json!({"name": "Portal rebuild", "company_id": co["id"], "billing": "time_materials"})).await;
    t.post("/r/bookings", json!({"user_id": mia.user, "project_id": p["id"], "start_date": mon, "end_date": plus(mon, 4), "hours_per_day": 6})).await;
    t.post("/r/holidays", json!({"name": "Founders’ day", "date": plus(mon, 1)})).await;
    let off = mia.post("/r/time_off", json!({"kind": "vacation", "start_date": plus(mon, 2), "end_date": plus(mon, 2)})).await; t.post(&format!("/time-off/{}/approve", id(&off)), json!({})).await;
    mia.post("/r/activities", json!({"kind": "meeting", "subject": "Portal rebuild review", "company_id": co["id"], "starts_at": format!("{mon}T09:00:00Z"), "ends_at": format!("{mon}T10:00:00Z")})).await;
    mia.post("/r/time_entries", json!({"date": plus(mon, 3), "minutes": 480, "project_id": p["id"], "note": "Build"})).await;

    let path = format!("/time/my-week?start={}", plus(mon, 2)); let w = mia.get(&path).await; let d = list(&w["days"]);
    assert_eq!((&w["start"], d.len()), (&json!(mon), 7));
    // Planned: the meeting and the booking. Logged: nothing yet, so the day is missing.
    let kinds: Vec<&str> = list(&d[0]["plan"]).iter().map(|x| x["kind"].as_str().unwrap()).collect(); assert!(kinds.contains(&"meeting") && kinds.contains(&"booking"), "{}", d[0]);
    assert_eq!((&d[0]["expected_minutes"], &d[0]["minutes"], &d[0]["missing_minutes"]), (&json!(480), &json!(0), &json!(480)));
    assert_eq!(list(&d[0]["plan"]).iter().find(|x| x["kind"] == "booking").unwrap()["minutes"], 360);
    let s = list(&d[0]["suggestions"]); assert_eq!(s.len(), 2, "{s:?}"); assert!(s.iter().all(|x| x["project_id"] == p["id"]));
    // A holiday and a day off ask for nothing, and a booking doesn't count on them.
    assert_eq!((&d[1]["holiday"], &d[1]["expected_minutes"], &d[1]["missing_minutes"], list(&d[1]["plan"]).len()), (&json!("Founders’ day"), &json!(0), &json!(0), 0));
    assert_eq!((&d[2]["off"], &d[2]["expected_minutes"], &d[2]["away"][0]["title"]), (&json!(true), &json!(0), &json!("Holiday leave")));
    assert_eq!((&d[3]["minutes"], &d[3]["missing_minutes"], list(&d[3]["logged"]).len()), (&json!(480), &json!(0), 1));
    assert_eq!(w["missing_days"], json!([mon, plus(mon, 4)])); assert_eq!((&w["minutes"], &w["expected_minutes"]), (&json!(480), &json!(1440)));
    // Looking twice changes nothing.
    assert_eq!(mia.get(&path).await["minutes"], 480); assert_eq!(mia.get("/r/time_entries").await["total"], 1);
    // One is taken as it is, one with other minutes; then the day is full.
    let rest: Vec<Value> = s.iter().map(|x| if x["kind"] == "booking" { json!({"origin": x["origin"], "minutes": 420}) } else { json!({"origin": x["origin"]}) }).collect();
    mia.post("/time/log", json!({"entries": rest, "from": mon, "to": plus(mon, 6)})).await;
    let w = mia.get(&path).await; assert_eq!((&w["days"][0]["minutes"], &w["days"][0]["missing_minutes"], list(&w["days"][0]["suggestions"]).len()), (&json!(480), &json!(0), 0)); assert_eq!(w["missing_days"], json!([plus(mon, 4)]));
    // Submitted from the same page: then there is nothing left to hand in.
    assert_eq!((&w["can_submit"], &w["timesheet"]), (&json!(true), &Value::Null)); mia.post("/timesheets/submit", json!({"week_start": w["period"]["start"], "reason": "Friday follows"})).await;
    let w = mia.get(&path).await; assert_eq!(w["can_submit"], false); assert!(w["timesheet"]["status"].is_string());
}

#[tokio::test]
async fn my_week_is_the_callers_own_and_says_what_stands_in_the_way() {
    let t = boot().await; let mon = monday(&t).await; t.put("/time/policy", json!({"settings": {"gaps": "off", "conflicts": "block"}})).await;
    let (mia, tom, fin) = (t.member("mia", "member", &[]).await, t.member("tom", "member", &[]).await, t.member("fin", "member", &["finance:read"]).await);
    let (guest, viewer) = (t.member("gus", "guest", &[]).await, t.member("vic", "viewer", &[]).await);
    let e = |h: u32, note: &str| json!({"date": mon, "started_at": format!("{mon}T{h:02}:00:00Z"), "ended_at": format!("{mon}T{:02}:00:00Z", h + 2), "note": note});
    mia.post("/r/time_entries", e(9, "One")).await; mia.post("/r/time_entries", e(10, "Two")).await;
    let path = format!("/time/my-week?start={mon}"); let w = mia.get(&path).await;
    assert_eq!((&w["blocking"], &w["can_submit"], &w["why_not"]), (&json!(1), &json!(false), &json!("One thing has to be settled first"))); assert_eq!(w["issues"][0]["kind"], "overlap");
    // Nobody reads another person's week here, not even by asking for it.
    for who in [&tom, &fin, &t] { let w = who.get(&format!("{path}&user_id={}", mia.user)).await; assert_eq!(w["minutes"], 0); assert!(!w.to_string().contains("\"One\"")); }
    for who in [&guest, &viewer] { who.fails(Method::GET, &path, Value::Null, 403).await; }
}

/// A client, a project on hours with a price per hour, and somebody who works on it.
async fn site(t: &T, billing: &str, more: Value) -> (Value, Value) {
    let co = t.company("Globex").await; let mut b = json!({"name": "Portal rebuild", "company_id": co["id"], "billing": billing}); b.as_object_mut().unwrap().extend(more.as_object().unwrap().clone()); (t.post("/r/projects", b).await, co)
}
async fn price(t: &T, who: &T, bill: i64, cost: i64) { let p = t.get("/r/people_profiles?limit=200").await; let p: Option<Value> = list(&p["data"]).iter().find(|p| p["user_id"] == who.user.as_str()).cloned(); let b = json!({"bill_rate": bill, "cost_rate": cost, "weekly_hours": 40}); match p { Some(p) => { t.patch(&format!("/r/people_profiles/{}", id(&p)), b).await; } None => { let mut b = b; b["user_id"] = json!(who.user); t.post("/r/people_profiles", b).await; } } }
fn row<'a>(v: &'a Value, p: &Value) -> &'a Value { list(&v["projects"]).iter().find(|r| r["project_id"] == p["id"]).unwrap_or_else(|| panic!("not listed: {v}")) }
fn reasons(r: &Value) -> Vec<&str> { list(&r["blocked"]).iter().map(|b| b["reason"].as_str().unwrap()).collect() }

#[tokio::test]
async fn ready_to_invoice_counts_approved_work_and_says_what_blocks_the_rest() {
    let t = boot().await; let mon = monday(&t).await; let mia = t.member("mia", "member", &[]).await; price(&t, &mia, 90, 40).await;
    t.put("/time/policy", json!({"settings": {"approver": "manager", "gaps": "off"}})).await; let (p, _) = site(&t, "time_materials", json!({})).await;
    // 100 minutes at 90 an hour, twice: 150 each, and 20 minutes that make no round amount.
    for (d, m) in [(0, 100), (1, 100), (2, 20)] { mia.post("/r/time_entries", json!({"date": plus(mon, d), "minutes": m, "project_id": p["id"]})).await; }
    let e = t.post("/r/expenses", json!({"name": "Train", "project_id": p["id"], "amount": 80, "billable": true, "markup_pct": 10, "date": mon, "status": "submitted"})).await;
    let v = t.get("/invoices/ready").await; let r = row(&v, &p); assert_eq!((&r["ready"]["any"], &r["can_draft"]), (&json!(false), &json!(false))); assert_eq!(reasons(r), ["not_submitted", "expense_waiting"]);
    assert_eq!((&r["blocked"][0]["minutes"], &r["blocked"][0]["people"][0]["name"], &r["blocked"][0]["since"]), (&json!(220), &json!("mia"), &json!(mon)));
    t.fails(Method::POST, "/invoices/ready", json!({"project_id": p["id"]}), 409).await;
    let s = mia.post("/timesheets/submit", json!({"week_start": mon})).await; let v = t.get("/invoices/ready").await; assert_eq!(reasons(row(&v, &p)), ["waiting", "expense_waiting"]);
    t.post(&format!("/timesheets/{}/approve", id(&s)), json!({})).await; t.patch(&format!("/r/expenses/{}", id(&e)), json!({"status": "approved"})).await;
    let v = t.get("/invoices/ready").await; let r = row(&v, &p); assert!(reasons(r).is_empty(), "{r}"); assert_eq!(r["ready"]["minutes"], 220); num!(r["ready"]["hours_amount"], 330); num!(r["ready"]["expenses_amount"], 88); num!(r["ready"]["amount"], 418); num!(v["totals"]["amount"], 418);
    // Exact, as text, never a rounded float.
    assert_eq!(r["ready"]["amount"], "418.00");
    // Two people press at the same moment: one draft, and the other is told.
    let b = json!({"project_id": p["id"]}); let (x, y) = tokio::join!(t.req(Method::POST, "/invoices/ready", b.clone()), t.req(Method::POST, "/invoices/ready", b.clone()));
    let mut codes = [x.0.as_u16(), y.0.as_u16()]; codes.sort(); assert_eq!(codes, [200, 409], "{x:?} {y:?}"); let made = if x.0 == 200 { x.1 } else { y.1 }; num!(made["subtotal"], 418); assert_eq!(made["status"], "draft");
    let v = t.get("/invoices/ready").await; let r = row(&v, &p); assert_eq!((&r["ready"]["any"], &r["drafts"][0]["id"]), (&json!(false), &made["id"])); num!(v["totals"]["amount"], 0);
    // Deleting the draft gives the work back, approved as it was.
    t.del(&format!("/r/documents/{}", id(&made))).await; let v = t.get("/invoices/ready").await; num!(row(&v, &p)["ready"]["amount"], 418);
}

#[tokio::test]
async fn a_fixed_price_is_invoiced_by_its_finished_phases_and_never_twice() {
    let t = boot().await; let (p, co) = site(&t, "fixed", json!({"budget_amount": "10000.00"})).await; let of = |v: &Value| row(v, &p).clone();
    let phase = |name: &'static str, amount: &'static str, position: i32| { let p = &p; let t = &t; async move { t.post("/r/project_phases", json!({"project_id": p["id"], "name": name, "budget_amount": amount, "position": position})).await } };
    let (a, b) = (phase("Discovery", "3333.33", 1).await, phase("Build", "5000", 2).await);
    let r = of(&t.get("/invoices/ready").await); assert_eq!(reasons(&r), ["phase_open", "phase_open", "project_open"]); assert_eq!(r["ready"]["any"], false); num!(r["blocked"][2]["amount"], 1666.67);
    t.patch(&format!("/r/project_phases/{}", id(&a)), json!({"status": "completed"})).await;
    let r = of(&t.get("/invoices/ready").await); assert_eq!(r["ready"]["parts"][0]["name"], "Discovery"); assert_eq!(r["ready"]["amount"], "3333.33");
    let body = json!({"project_id": p["id"]}); let (x, y) = tokio::join!(t.req(Method::POST, "/invoices/ready", body.clone()), t.req(Method::POST, "/invoices/ready", body.clone())); let mut codes = [x.0.as_u16(), y.0.as_u16()]; codes.sort(); assert_eq!(codes, [200, 409]);
    let first = if x.0 == 200 { x.1 } else { y.1 }; num!(first["subtotal"], 3333.33); assert_eq!(of(&t.get("/invoices/ready").await)["ready"]["any"], false);
    // Hours on a fixed price aren't billed as well.
    t.post("/r/time_entries", json!({"minutes": 600, "project_id": p["id"]})).await; let r = of(&t.get("/invoices/ready").await); assert_eq!((&r["ready"]["any"], &r["ready"]["minutes"]), (&json!(false), &json!(0)));
    // Something else went on an invoice, so the last phase can't take the total over what was agreed.
    let extra = t.post("/r/documents", json!({"kind": "invoice", "company_id": co["id"], "project_id": p["id"]})).await; t.put(&format!("/documents/{}/lines", id(&extra)), json!([{"name": "Deposit", "quantity": 1, "unit_price": 2000}])).await;
    t.patch(&format!("/r/project_phases/{}", id(&b)), json!({"status": "completed"})).await; let r = of(&t.get("/invoices/ready").await); assert_eq!(r["ready"]["amount"], "4666.67"); num!(r["invoiced"], 5333.33);
    let second = t.post("/invoices/ready", body.clone()).await; num!(second["subtotal"], 4666.67); t.patch(&format!("/r/projects/{}", id(&p)), json!({"status": "completed"})).await; t.fails(Method::POST, "/invoices/ready", body.clone(), 409).await;
    // Voided or deleted, a part is open again.
    t.del(&format!("/r/documents/{}", id(&second))).await; num!(of(&t.get("/invoices/ready").await)["ready"]["amount"], 4666.67);
}

#[tokio::test]
async fn a_quote_and_its_project_cant_both_bill_the_same_price() {
    let t = boot().await; let co = t.company("Globex").await; let q = t.post("/r/documents", json!({"kind": "quote", "company_id": co["id"]})).await;
    t.put(&format!("/documents/{}/lines", id(&q)), json!([{"section": "Design", "name": "Design", "quantity": 1, "unit_price": 1000}, {"section": "Build", "name": "Build", "quantity": 1, "unit_price": 3000}])).await;
    t.act(&q, "send", json!({"silent": true})).await; t.act(&q, "accept", json!({"name": "Ann"})).await; let p = t.act(&q, "create-project", json!({})).await;
    let phases: Value = t.get(&format!("/r/project_phases?limit=10&filter={}", common::enc(json!({"field": "project_id", "op": "eq", "value": p["id"]})))).await; let design = list(&phases["data"]).iter().find(|h| h["name"] == "Design").unwrap().clone();
    t.patch(&format!("/r/project_phases/{}", id(&design)), json!({"status": "completed"})).await; num!(t.post("/invoices/ready", json!({"project_id": p["id"]})).await["subtotal"], 1000);
    let e = t.refuse(&q, "convert", json!({"to": "invoice"}), 409).await; assert!(e.to_string().contains("3000.00"), "{e}");
    let build = t.get(&format!("/documents/{}/full", id(&q))).await["lines"].as_array().unwrap().iter().find(|l| l["name"] == "Build").unwrap()["id"].clone();
    let i = t.act(&q, "convert", json!({"to": "invoice", "line_ids": [build]})).await; let i = i.get("document").cloned().unwrap_or(i); num!(t.reload("documents", &i).await["subtotal"], 3000);
    // What went out through the quote is known here too.
    t.patch(&format!("/r/projects/{}", id(&p)), json!({"status": "completed"})).await; let r = row(&t.get("/invoices/ready").await, &p).clone(); assert_eq!(r["ready"]["any"], false, "{r}");
}

#[tokio::test]
async fn who_sees_what_is_ready_to_invoice() {
    let t = boot().await; let mia = t.member("mia", "member", &[]).await; price(&t, &mia, 90, 40).await; t.put("/time/policy", json!({"settings": {"approver": "manager", "gaps": "off"}})).await;
    let (pm, boss, fin, reader, guest, viewer) = (t.member("pam", "member", &[]).await, t.member("bo", "manager", &[]).await, t.member("fin", "member", &["finance:write"]).await, t.member("ria", "member", &["finance:read"]).await, t.member("gus", "guest", &[]).await, t.member("vic", "viewer", &[]).await);
    let (p, _) = site(&t, "time_materials", json!({"manager_id": pm.user})).await; let other = t.post("/r/projects", json!({"name": "Secret plan", "company_id": p["company_id"], "billing": "fixed", "budget_amount": 777})).await;
    mia.post("/r/time_entries", json!({"minutes": 60, "project_id": p["id"]})).await; t.sql("update time_entries set status = 'approved'").await; t.patch(&format!("/r/projects/{}", id(&other)), json!({"status": "completed"})).await;
    for who in [&t, &boss, &fin, &reader] { let v = who.get("/invoices/ready").await; assert_eq!(list(&v["projects"]).len(), 2); num!(v["totals"]["amount"], 867); }
    // Whoever runs the project sees its hours and what is in the way, and nothing about money or other projects.
    let v = pm.get("/invoices/ready").await; assert_eq!(list(&v["projects"]).len(), 1); let r = row(&v, &p); assert_eq!((&r["ready"]["minutes"], &r["can_draft"], &v["money"]), (&json!(60), &json!(false), &json!(false)));
    let s = v.to_string(); assert!(!s.contains("amount") && !s.contains("Secret") && !s.contains("agreed"), "{s}");
    pm.fails(Method::GET, &format!("/invoices/ready?project_id={}", id(&other)), Value::Null, 403).await;
    assert!(list(&mia.get("/invoices/ready").await["projects"]).is_empty()); guest.fails(Method::GET, "/invoices/ready", Value::Null, 403).await; assert!(!viewer.req(Method::GET, "/invoices/ready", Value::Null).await.1.to_string().contains("Portal"));
    for who in [&pm, &mia, &reader, &guest, &viewer] { who.fails(Method::POST, "/invoices/ready", json!({"project_id": p["id"]}), 403).await; }
    num!(fin.post("/invoices/ready", json!({"project_id": p["id"]})).await["subtotal"], 90);
}

#[tokio::test]
async fn what_to_send_and_what_to_chase() {
    let t = boot().await; let today = t.today().await; let co = t.company("Globex").await; let fin = t.member("fin", "member", &["finance:write"]).await;
    let draft = t.doc("invoice", &co, &[("Work", 1.0, 100.0, 0.0)]).await; let empty = t.post("/r/documents", json!({"kind": "invoice", "company_id": co["id"]})).await;
    let mut late = vec![]; for (days, price) in [(5, 10.10), (45, 20.20), (200, 0.3)] { let d = t.doc("invoice", &co, &[("Work", 1.0, price, 0.0)]).await; t.patch(&format!("/r/documents/{}", id(&d)), json!({"issue_date": today - Days::new(days + 14), "due_date": today - Days::new(days)})).await; t.act(&d, "send", json!({"silent": true})).await; late.push(d); }
    let soon = t.doc("invoice", &co, &[("Work", 1.0, 7.0, 0.0)]).await; t.act(&soon, "send", json!({"silent": true})).await;
    let v = fin.get("/invoices/chase").await; assert_eq!((list(&v["send"]).len(), list(&v["late"]).len(), list(&v["not_due"]).len()), (2, 3, 1)); let find = |v: &Value, k: &str, d: &Value| list(&v[k]).iter().find(|r| r["id"] == d["id"]).unwrap().clone();
    assert_eq!((&find(&v, "send", &draft)["why_not"], &find(&v, "send", &empty)["why_not"]), (&Value::Null, &json!("It has no lines yet")));
    assert_eq!(list(&v["late"]).iter().map(|r| r["age"].as_str().unwrap()).collect::<Vec<_>>(), ["over-90", "31-60", "1-30"]); assert_eq!(find(&v, "late", &late[1])["days_late"], 45);
    // Three tenths and ten cents stay what they are.
    assert_eq!(v["totals"]["late"], "30.60"); assert_eq!(v["ages"][0], json!({"key": "1-30", "count": 1, "amount": "10.10"}));
    // A promise can be written on an invoice that has gone out, by finance only, and says when it was broken.
    let path = |d: &Value| format!("/r/documents/{}", id(d)); fin.patch(&path(&late[0]), json!({"promised_on": today + Days::new(3)})).await; fin.patch(&path(&late[1]), json!({"promised_on": today - Days::new(1)})).await;
    fin.post("/updates", json!({"object_type": "document", "object_id": late[1]["id"], "body_text": "They called"})).await;
    let v = fin.get("/invoices/chase").await; assert_eq!((&find(&v, "late", &late[0])["promise"], &find(&v, "late", &late[1])["promise"], &find(&v, "late", &late[1])["note"]["text"]), (&json!("open"), &json!("broken"), &json!("They called"))); num!(v["totals"]["promised"], 10.10);
    fin.patch(&format!("/r/companies/{}", id(&co)), json!({"email": "pay@globex.test"})).await; let mails = "select count(*)::int from email_outbox"; let count = async || -> i32 { let mut tx = t.system().await; keystead_server_count(&mut tx, mails).await };
    // Looking and preparing send nothing; pressing does, once.
    let before = count().await; let l = fin.get(&format!("/documents/{}/letter?reminder=true", id(&late[1]))).await; assert!(l["message"].as_str().unwrap().contains("20.20"), "{l}"); fin.get("/invoices/chase").await; assert_eq!(count().await, before);
    fin.act(&late[1], "remind", json!({"attach": ["html"]})).await; assert_eq!(count().await, before + 1); assert!(!find(&fin.get("/invoices/chase").await, "late", &late[1])["last_reminded_at"].is_null());
    // Paid, it is gone.
    fin.act(&late[0], "payments", json!({"amount": 10.10})).await; assert_eq!(list(&fin.get("/invoices/chase").await["late"]).len(), 2);
    let (mia, boss, reader, guest) = (t.member("mia", "member", &[]).await, t.member("bo", "manager", &[]).await, t.member("ria", "member", &["finance:read"]).await, t.member("gus", "guest", &[]).await); let ana = portal(&t, &co).await;
    assert_eq!((&boss.get("/invoices/chase").await["can_edit"], &reader.get("/invoices/chase").await["can_edit"]), (&json!(true), &json!(false)));
    for w in [&mia, &guest, &ana] { w.fails(Method::GET, "/invoices/chase", Value::Null, 403).await; } for w in [&mia, &guest, &ana, &reader] { w.fails(Method::POST, &format!("/documents/{}/remind", id(&late[1])), json!({}), 403).await; w.fails(Method::PATCH, &path(&late[1]), json!({"promised_on": today}), 403).await; }
    // The client's own copy never says what was noted about them.
    let s = t.post("/share-links", json!({"object_type": "document", "object_id": late[1]["id"], "access": "view"})).await; let token = s["url"].as_str().unwrap().rsplit('/').next().unwrap().to_string();
    let seen = [t.post(&format!("/public/share/{token}"), json!({})).await.to_string(), ana.get("/portal").await.to_string()]; for v in seen { assert!(!v.contains("promised") && !v.contains("They called") && !v.contains("reminded"), "{v}"); }
}
async fn keystead_server_count(tx: &mut keystead_server::ctx::Tx, q: &str) -> i32 { sqlx::query_scalar(q).fetch_one(&mut *tx.c).await.unwrap() }

#[tokio::test]
async fn what_a_project_will_come_to() {
    let t = boot().await; let today = t.today().await; let mon = today + Days::new(7 - u64::from(today.weekday().num_days_from_monday())); let mia = t.member("mia", "member", &[]).await; price(&t, &mia, 90, 40).await; let (p, co) = site(&t, "time_materials", json!({"budget_hours": 50, "budget_amount": 4000})).await; let path = format!("/projects/{}/expected", id(&p));
    let fig = |v: &Value, k: &str| list(&v["figures"]).iter().find(|f| f["key"] == k).cloned().unwrap_or(Value::Null); let v = t.get(&path).await; num!(fig(&v, "margin_end")["value"], 0); assert_eq!(list(&v["notes"]).len(), 1);
    mia.post("/r/time_entries", json!({"date": today - Days::new(8), "minutes": 600, "project_id": p["id"]})).await;
    // Six hours a day for a week, less a holiday and half a day off; eight are planned on Thursday, two more than booked.
    let book = |x: Value| { let t = &t; async move { t.post("/r/bookings", x).await } }; book(json!({"user_id": mia.user, "project_id": p["id"], "start_date": mon, "end_date": plus(mon, 4), "hours_per_day": 6})).await; t.post("/r/holidays", json!({"name": "Fair", "date": plus(mon, 1)})).await;
    t.sql(&format!("insert into time_off (user_id, start_date, end_date, half_day, status) values ('{}', '{2}', '{2}', true, 'approved'); insert into time_entries (user_id, project_id, date, minutes, status, billable) values ('{0}', '{1}', '{3}', 480, 'planned', true)", mia.user, id(&p), plus(mon, 2), plus(mon, 3))).await;
    book(json!({"user_id": mia.user, "project_id": p["id"], "start_date": plus(mon, 7), "end_date": plus(mon, 7), "hours_per_day": 5, "tentative": true})).await;
    // An order of 500 of which 200 has been billed.
    let s = t.company("Printer").await; let po = t.doc("purchase_order", &s, &[("Paper", 1.0, 500.0, 0.0)]).await; t.patch(&format!("/r/documents/{}", id(&po)), json!({"project_id": p["id"]})).await; t.act(&po, "send", json!({"silent": true})).await;
    let bill = t.doc("bill", &s, &[("Paper", 1.0, 200.0, 0.0)]).await; t.patch(&format!("/r/documents/{}", id(&bill)), json!({"project_id": p["id"]})).await; t.act(&bill, "mark-received", json!({})).await; t.sql(&format!("update documents set source_id = '{}' where id = '{}'", id(&po), id(&bill))).await;
    let v = t.get(&path).await; let want = [("hours_end", 33.0), ("budget", 4000.0), ("cost", 600.0), ("cost_ahead", 1220.0), ("cost_end", 1820.0), ("revenue_end", 2970.0), ("margin_end", 1150.0), ("margin_end_pct", 38.72)];
    for (k, n) in want { let f = fig(&v, k); assert!((biz::n(&f["value"]) - n).abs() < 1e-9, "{k}: {f}"); assert!(f["formula"].as_str().unwrap().len() > 15);
        if !list(&f["parts"]).is_empty() { let s: f64 = list(&f["parts"]).iter().map(|x| biz::n(&x["value"]) * if x["minus"] == true { -1.0 } else { 1.0 }).sum(); assert!((s - n).abs() < 1e-9, "{k}: the parts don't add up: {f}"); }
        if let Some(d) = f["drill"].as_object() { let r = t.post("/reports/expected/drill", json!({"report": {"project_id": d["project_id"]}, "column": d["column"], "path": d["path"], "limit": 100})).await; assert!((biz::n(&r["value"]) - n).abs() < 0.005, "{k} opens to {}", r["value"]); assert!(!list(&r["rows"]).is_empty()); } }
    num!(v["tentative"]["hours"], 5); num!(v["tentative"]["cost"], 200); let r = t.get("/reports/expected").await; let row = list(&r["rows"]).iter().find(|r| r["id"] == p["id"]).unwrap().clone(); num!(row["margin_end"], 1150); num!(row["hours_ahead"], 23);
    // A fixed price brings in the rest of it, whatever the hours.
    let fixed = t.post("/r/projects", json!({"name": "Brand", "company_id": co["id"], "billing": "fixed", "budget_amount": "999.99"})).await; book(json!({"user_id": mia.user, "project_id": fixed["id"], "start_date": plus(mon, 14), "end_date": plus(mon, 14), "hours_per_day": 1})).await;
    let v = t.get(&format!("/projects/{}/expected", id(&fixed))).await; num!(fig(&v, "revenue_end")["value"], 999.99); num!(fig(&v, "margin_end")["value"], 959.99);
    // Who runs the project without rights to money, and everybody else who may see it, gets hours and nothing to work a rate out from.
    let pm = t.member("pam", "member", &[]).await; t.patch(&format!("/r/projects/{}", id(&p)), json!({"manager_id": pm.user})).await; let (boss, fin, guest) = (t.member("bo", "manager", &[]).await, t.member("fin", "member", &["finance:read"]).await, t.member("gus", "guest", &[]).await); let ana = portal(&t, &co).await;
    for w in [&pm, &mia] { let v = w.get(&path).await; assert_eq!(list(&v["figures"]).iter().map(|f| f["key"].as_str().unwrap()).collect::<Vec<_>>(), ["hours_end"]); let s = v.to_string(); for x in ["cost", "margin", "revenue", "1220", "4000", "EUR"] { assert!(!s.contains(x), "{x}: {s}"); } w.fails(Method::GET, "/reports/expected", Value::Null, 403).await; w.fails(Method::POST, "/reports/expected/drill", json!({"column": "cost_ahead"}), 403).await; }
    for w in [&boss, &fin] { num!(fig(&w.get(&path).await, "margin_end")["value"], 1150); } for w in [&guest, &ana] { w.fails(Method::GET, &path, Value::Null, 403).await; w.fails(Method::GET, "/reports/expected", Value::Null, 403).await; }
}

/// Somebody at the client, with their own sign-in to the portal, allowed to see its invoices.
async fn portal(t: &T, company: &Value) -> T {
    let inv = t.post(&format!("/companies/{}/portal/people", id(company)), json!({"email": "ana@globex.test", "finance": true})).await; let token = inv["url"].as_str().unwrap().rsplit('/').next().unwrap().to_string();
    let (s, h, v) = raw(t, Method::POST, &format!("/auth/invite/{token}"), &[], json!({"name": "Ana", "password": PASSWORD})).await; assert!(s.is_success(), "{v}"); T { cookie: session(&h), user: v["user_id"].as_str().unwrap().into(), ..t.fork() }
}
#[tokio::test]
async fn clients_and_other_organisations_get_none_of_it() {
    let t = boot().await; let (p, co) = site(&t, "fixed", json!({"budget_amount": 500, "status": "completed"})).await; let ana = portal(&t, &co).await; let mut other = t.fork(); other.signup("elsewhere@x.test", "Elsewhere").await;
    for path in ["/invoices/ready", "/time/my-week"] { ana.fails(Method::GET, path, Value::Null, 403).await; }
    ana.fails(Method::POST, "/invoices/ready", json!({"project_id": p["id"]}), 403).await;
    assert!(list(&other.get("/invoices/ready").await["projects"]).is_empty()); let (s, _) = other.req(Method::POST, "/invoices/ready", json!({"project_id": p["id"]})).await; assert!(s.is_client_error());
}
