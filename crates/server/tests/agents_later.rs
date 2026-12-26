//! What an agent sets up to happen later keeps its limits, and nothing outside them shows through any door.
mod common;
mod kit;
use axum::http::Method;
use common::{T, boot};
use keystead_server::agents::{behind, later};
use kit::*;
use serde_json::{Value, json};

async fn rules(t: &T, r: Value) -> (String, String) {
    let a = t.post("/agents", json!({"name": "Helper", "rules": r})).await; let id = a["id"].as_str().unwrap().to_string();
    let k = t.post(&format!("/agents/{id}/key"), json!({})).await; (id, k["key"].as_str().unwrap().to_string())
}
async fn with(t: &T, key: &str, m: Method, path: &str, more: &[(&str, &str)], body: Value) -> (u16, Value) { let a = format!("Bearer {key}"); let mut h = vec![("authorization", a.as_str())]; h.extend(more); let (s, _, v) = raw(t, m, path, &h, body).await; (s.as_u16(), v) }
async fn get(t: &T, key: &str, path: &str) -> (u16, Value) { with(t, key, Method::GET, path, &[], Value::Null).await }
async fn post(t: &T, key: &str, path: &str, body: Value) -> (u16, Value) { with(t, key, Method::POST, path, &[], body).await }
async fn new(t: &T, r: &str, body: Value) -> String { t.post(&format!("/r/{r}"), body).await["id"].as_str().unwrap().into() }
fn csv(n: usize) -> String { let mut s = "name\n".to_string(); for i in 0..n { s += &format!("Firm {i}\n"); } s }
async fn settle(t: &T) { while keystead_server::bulk::work(&t.app).await.unwrap() {} }

#[tokio::test]
async fn a_load_goes_on_with_the_limits_of_the_agent_that_started_it() {
    let t = boot().await; let (id, k) = rules(&t, json!({"areas": {"crm": "create"}, "acts": {"bulk": "yes"}, "daily_changes": 30})).await;
    assert_eq!(post(&t, &k, "/bulk/jobs", json!({"target": "projects", "data": csv(2)})).await.0, 403); assert_eq!(post(&t, &k, "/bulk/jobs", json!({"target": "companies", "operation": "upsert", "match_on": ["name"], "data": csv(2)})).await.0, 403);
    let (s, j) = post(&t, &k, "/bulk/jobs", json!({"target": "companies", "data": csv(20)})).await; assert_eq!(s, 202, "{j}"); settle(&t).await; let job = j["id"].as_str().unwrap().to_string();
    assert_eq!(get(&t, &k, &format!("/bulk/jobs/{job}")).await.1["created"], 20); assert_eq!(t.get("/r/companies").await["total"], 20);
    // Switched off between asking and working, which is also what a restart looks like: nothing is written, and it can go on later.
    let (_, j) = post(&t, &k, "/bulk/jobs", json!({"target": "companies", "data": csv(3)})).await; let job = j["id"].as_str().unwrap().to_string(); t.patch(&format!("/agents/{id}"), json!({"status": "paused"})).await; settle(&t).await;
    let v = t.get(&format!("/bulk/jobs/{job}")).await; assert_eq!(v["status"], "failed", "{v}"); assert!(v["message"].as_str().unwrap().contains("is paused"), "{v}"); assert_eq!(t.get("/r/companies").await["total"], 20);
    t.patch(&format!("/agents/{id}"), json!({"status": "active"})).await; assert_eq!(post(&t, &k, &format!("/bulk/jobs/{job}/run"), json!({})).await.0, 202); settle(&t).await; assert_eq!(t.get("/r/companies").await["total"], 23);
    // More rows than a day allows: none of them.
    let (_, j) = post(&t, &k, "/bulk/jobs", json!({"target": "companies", "data": csv(8)})).await; settle(&t).await; let v = t.get(&format!("/bulk/jobs/{}", j["id"].as_str().unwrap())).await; assert!(v["message"].as_str().unwrap().contains("30 records a day"), "{v}"); assert_eq!(t.get("/r/companies").await["total"], 23);
    // Limits tightened while it waits. Its person's own jobs, and what was wrong with their rows, are none of its business.
    let own = t.post("/bulk/jobs", json!({"target": "companies", "data": "name,email\n,x\n"})).await["id"].as_str().unwrap().to_string(); settle(&t).await; for p in ["", "/rejected"] { assert_eq!(get(&t, &k, &format!("/bulk/jobs/{own}{p}")).await.0, 404); }
    assert!(!get(&t, &k, "/bulk/jobs").await.1.to_string().contains(&own));
    t.patch(&format!("/agents/{id}"), json!({"rules": {"areas": {"crm": "create"}, "acts": {"bulk": "yes"}}})).await; let (_, j) = post(&t, &k, "/bulk/jobs", json!({"target": "companies", "data": csv(4)})).await; t.patch(&format!("/agents/{id}"), json!({"rules": {"areas": {"crm": "view"}, "acts": {"bulk": "yes"}}})).await; settle(&t).await;
    assert_eq!(t.get(&format!("/bulk/jobs/{}", j["id"].as_str().unwrap())).await["status"], "failed"); assert_eq!(t.get("/r/companies").await["total"], 23);
}

#[tokio::test]
async fn a_yes_to_a_load_is_for_the_file_that_was_shown() {
    let t = boot().await; let (_, k) = rules(&t, json!({"areas": {"crm": "create"}, "acts": {"bulk": "ask"}})).await;
    let (_, j) = post(&t, &k, "/bulk/jobs", json!({"target": "companies", "name": "firms.csv"})).await; let job = j["id"].as_str().unwrap().to_string(); let file = csv(2);
    let send = async |at: usize, body: &str| { use tower::ServiceExt; let r = axum::http::Request::put(format!("/api/v1/bulk/jobs/{job}/data?offset={at}")).header("authorization", format!("Bearer {k}")).header("content-type", "text/csv").body(axum::body::Body::from(body.to_string())).unwrap(); t.router.clone().oneshot(r).await.unwrap().status().as_u16() };
    assert_eq!(send(0, &file).await, 200); let (s, v) = post(&t, &k, &format!("/bulk/jobs/{job}/run"), json!({})).await; assert_eq!((s, &v["approval"]["summary"]), (202, &json!("Load “firms.csv” into Companies")), "{v}");
    assert_eq!(send(file.len(), "Firm X\n").await, 409, "nothing is added behind the question"); settle(&t).await; assert_eq!(t.get("/r/companies").await["total"], 0);
    let r = v["approval"]["id"].as_str().unwrap().to_string(); assert!(t.get(&format!("/agent-requests/{r}")).await["preview"].to_string().contains("Firm 0")); let v = t.post(&format!("/agent-requests/{r}/decide"), json!({"decision": "approve"})).await; assert_eq!(v["status"], "done", "{v}"); settle(&t).await; assert_eq!(t.get("/r/companies").await["total"], 2);
}

#[tokio::test]
async fn a_repeated_request_is_answered_again_only_while_it_would_still_be_allowed() {
    let t = boot().await; let (id, k) = rules(&t, json!({"areas": {"crm": "delete"}, "acts": {"delete": "ask"}})).await; let key = [("idempotency-key", "one")]; let b = json!({"name": "Acme Ltd"});
    let (s, a) = with(&t, &k, Method::POST, "/r/companies", &key, b.clone()).await; assert_eq!(s, 201, "{a}"); let (s, c) = with(&t, &k, Method::POST, "/r/companies", &key, b.clone()).await; assert_eq!((s, &a["id"]), (201, &c["id"])); assert_eq!(t.get("/r/companies").await["total"], 1);
    // The same key in its person's hand, or another agent's, is another key.
    let (_, k2) = rules(&t, json!({"areas": {"crm": "create"}})).await; let (_, d) = with(&t, &k2, Method::POST, "/r/companies", &key, b.clone()).await; assert_ne!(a["id"], d["id"]);
    let path = format!("/r/companies/{}", a["id"].as_str().unwrap()); let two = [("idempotency-key", "two")]; let (s, x) = with(&t, &k, Method::DELETE, &path, &two, Value::Null).await; assert_eq!(s, 202, "{x}");
    t.post(&format!("/agent-requests/{}/decide", x["approval"]["id"].as_str().unwrap()), json!({"decision": "decline"})).await; let (_, y) = with(&t, &k, Method::DELETE, &path, &two, Value::Null).await; assert_eq!(x["approval"]["id"], y["approval"]["id"], "the same key never asks twice");
    t.patch(&format!("/agents/{id}"), json!({"rules": {"areas": {"crm": "view"}}})).await; assert_eq!(with(&t, &k, Method::POST, "/r/companies", &key, b.clone()).await.0, 403); t.patch(&format!("/agents/{id}"), json!({"status": "paused"})).await; assert_eq!(with(&t, &k, Method::POST, "/r/companies", &key, b).await.0, 403);
}

#[tokio::test]
async fn webhooks_schedules_and_links_stand_still_with_their_agent() {
    let t = boot().await; let web = sink().await;
    let hid = new(&t, "companies", json!({"name": "Hidden Ltd"})).await; let c = new(&t, "companies", json!({"name": "Open Ltd"})).await; let pc = new(&t, "projects", json!({"name": "Open work", "company_id": c})).await; new(&t, "projects", json!({"name": "Hidden work", "company_id": hid})).await;
    let b = board(&t, "main").await; let all = json!({"automation": "delete", "crm": "change", "work": "delete", "projects": "view", "finance": "change", "reports": "change", "time": "view"}); let acts = json!({"automation": "yes", "share": "yes", "money": "yes", "delete": "yes"});
    let (id, k) = rules(&t, json!({"areas": all, "acts": acts, "projects": [pc], "boards": [b.id]})).await;
    let (s, h) = post(&t, &k, "/webhooks", json!({"url": format!("{}/x", web.url), "events": ["item.created"], "board_id": b.id})).await; assert_eq!(s, 201, "{h}");
    let (s, r) = post(&t, &k, "/r/recurring_rules", json!({"name": "Weekly", "kind": "item", "template": {"board_id": b.id, "name": "Check"}, "rrule": {"freq": "daily"}, "next_run": "2020-01-01"})).await; assert_eq!(s, 201, "{r}");
    let n = async || one(&t, "select count(*) n from webhook_deliveries").await["n"].as_i64().unwrap(); let items = async || one(&t, "select count(*) n from items where name = 'Check'").await["n"].as_i64().unwrap();
    t.patch(&format!("/agents/{id}"), json!({"status": "paused"})).await; item(&t, &b, json!({"name": "One", "group_id": b.g1})).await; run(&t).await; assert_eq!((n().await, items().await), (0, 0));
    t.patch(&format!("/agents/{id}"), json!({"status": "active"})).await; item(&t, &b, json!({"name": "Two", "group_id": b.g1})).await; run(&t).await; assert_eq!(n().await, 1);
    // Whoever it acts for later is the person within the agent's limits; a new name alone doesn't lift them, taking it over does.
    let user = Some(t.user.parse().unwrap()); let hook: uuid::Uuid = h["id"].as_str().unwrap().parse().unwrap(); let agent = async || { let mut x = tx(&t).await; later::behind(&mut x, user, "webhook", hook).await.unwrap().unwrap().agent.map(|g| g.id.to_string()) };
    assert_eq!(agent().await, Some(id.clone())); t.patch(&format!("/webhooks/{hook}"), json!({"active": false})).await; assert_eq!(agent().await, Some(id.clone())); t.patch(&format!("/webhooks/{hook}"), json!({"active": true})).await; assert_eq!(agent().await, None);
    let mut x = tx(&t).await; assert!(behind(&mut x, user, Some(id.parse().unwrap())).await.unwrap().is_some()); drop(x); t.del(&format!("/agents/{id}")).await; let mut x = tx(&t).await; assert!(later::stopped(&mut x, "recurring_rules", r["id"].as_str().unwrap().parse().unwrap()).await.unwrap());
}

#[tokio::test]
async fn an_agent_asks_for_more_and_only_its_person_gives_it() {
    let t = boot().await; let m = join(&t, "mia@example.com", "manager").await; let c = new(&t, "companies", json!({"name": "Acme Ltd"})).await; let (id, k) = rules(&m, json!({"areas": {"crm": "view"}})).await;
    assert_eq!(post(&t, &k, "/agent-requests", json!({"why": "to help", "areas": {"crm": "view"}})).await.0, 422); assert_eq!(post(&t, &k, "/agent-requests", json!({"areas": {"crm": "change"}})).await.0, 422);
    let (s, r) = post(&t, &k, "/agent-requests", json!({"why": "to correct addresses", "areas": {"crm": "change"}, "acts": {"send": "ask"}})).await; assert_eq!((s, &r["status"]), (202, &json!("pending")), "{r}"); let r = format!("/agent-requests/{}", r["id"].as_str().unwrap());
    assert_eq!(post(&t, &k, "/agent-requests", json!({"why": "more", "areas": {"work": "view"}})).await.0, 409); assert_eq!(post(&t, &k, &format!("{r}/decide"), json!({"decision": "approve"})).await.0, 403);
    // An admin may look, and even an owner can't give in somebody else's name.
    assert_eq!(t.req(Method::POST, &format!("{r}/decide"), json!({"decision": "approve"})).await.0, 404); assert_eq!(with(&t, &k, Method::PATCH, &format!("/r/companies/{c}"), &[], json!({"industry": "Retail"})).await.0, 403);
    let v = m.get(&r).await; assert!(v["preview"].to_string().contains("look, add and change") && v["can_decide"] == true, "{v}"); assert_eq!(m.post(&format!("{r}/decide"), json!({"decision": "approve"})).await["status"], "done");
    assert_eq!(with(&t, &k, Method::PATCH, &format!("/r/companies/{c}"), &[], json!({"industry": "Retail"})).await.0, 200); let v = m.get(&format!("/agents/{id}")).await; assert_eq!((&v["rules"]["acts"]["send"], &v["rules"]["areas"]["work"]), (&json!("ask"), &Value::Null));
    // What the person lacks themselves they can't give: the limit is wider, the right is not there.
    let (_, r) = post(&t, &k, "/agent-requests", json!({"why": "settings", "areas": {"settings": "change"}, "acts": {"settings": "yes"}})).await; m.post(&format!("/agent-requests/{}/decide", r["id"].as_str().unwrap()), json!({"decision": "approve"})).await; assert_eq!(with(&t, &k, Method::PATCH, "/org", &[], json!({"name": "Mine"})).await.0, 403);
    // Its eyes: only what is there for it.
    let v = m.get(&format!("/agents/{id}/sees")).await; assert_eq!((&v["sees"]["companies"]["total"], &v["sees"]["projects"]["total"]), (&json!(1), &json!(0)), "{v}"); let v = m.post("/agents/check", json!({"rules": {"areas": {"projects": "view"}}, "sees": true})).await; assert_eq!(v["sees"]["companies"]["total"], 0, "{v}");
}

#[tokio::test]
async fn mail_public_links_and_old_versions_wait_for_a_person_and_stop_with_the_agent() {
    let t = boot().await; let wide = json!({"reports": "delete", "crm": "view", "work": "view", "finance": "view", "projects": "view", "time": "view"}); let acts = json!({"export": "yes", "automation": "yes", "send": "ask", "share": "ask", "delete": "ask", "access": "yes"});
    let c = new(&t, "companies", json!({"name": "Open Ltd"})).await; let z = new(&t, "companies", json!({"name": "Hidden Ltd"})).await; for (n, x) in [("One", &c), ("Two", &z)] { new(&t, "deals", json!({"name": n, "value": 5, "company_id": x})).await; }
    let (id, k) = rules(&t, json!({"areas": wide, "acts": acts})).await; let widget = json!([{"type": "bar", "title": "By client", "settings": {"query": {"source": "deals", "measure": "sum:value", "group_by": ["company_id"]}}}]);
    let (s, d) = post(&t, &k, "/dashboards/build", json!({"name": "Sales", "visibility": "main", "widgets": widget})).await; assert!(s < 300, "{d}"); let d = d["id"].as_str().unwrap().to_string(); let at = format!("/dashboards/{d}/schedules");
    let yes = async |v: &Value| t.post(&format!("/agent-requests/{}/decide", v["approval"]["id"].as_str().unwrap()), json!({"decision": "approve"})).await;
    // To people outside: every address stands in the question. Inside, this agent may do it alone.
    let (s, v) = post(&t, &k, &at, json!({"every": "week", "outside": ["ann@else.example", "bob@else.example"]})).await; assert_eq!((s, &v["approval"]["acts"]), (202, &json!(["send"])), "{v}"); let shown = t.get(&format!("/agent-requests/{}", v["approval"]["id"].as_str().unwrap())).await; assert!(shown["title"] == "Email “Sales” every week" && shown["preview"].to_string().contains("ann@else.example, bob@else.example"), "{shown}");
    let done = yes(&v).await; assert_eq!(done["status"], "done", "{done}"); let plan = t.get(&at).await["data"][0].clone(); assert_eq!(plan["outside"].as_array().unwrap().len(), 2, "{plan}");
    let (s, v) = post(&t, &k, &at, json!({"every": "day", "recipients": [t.user]})).await; assert_eq!(s, 201, "{v}");
    let run = async || { sql(&t, "update dashboard_schedules set next_at = now() - interval '1 minute'").await; keystead_server::insight::schedules::run_due(&t.app).await.unwrap() }; let said = async || t.get(&at).await["data"].to_string(); let status = async |x: &str| { t.patch(&format!("/agents/{id}"), json!({"status": x})).await; };
    assert_eq!(run().await, 3); status("paused").await; assert_eq!(run().await, 0, "switched off"); assert!(said().await.contains("Not sent.") && said().await.contains("paused")); status("active").await; assert_eq!(run().await, 3);
    // The right it was set up with has to be there each time, and so does the yes.
    let mut less = acts.clone(); less["export"] = "no".into(); t.patch(&format!("/agents/{id}"), json!({"rules": {"areas": wide, "acts": less}})).await; assert_eq!(run().await, 0, "may no longer export"); let mut less = acts.clone(); less["automation"] = "ask".into(); t.patch(&format!("/agents/{id}"), json!({"rules": {"areas": wide, "acts": less}})).await; assert_eq!(run().await, 0); assert!(said().await.contains("has to ask"));
    t.patch(&format!("/agents/{id}"), json!({"rules": {"areas": wide, "acts": acts}})).await; assert_eq!(run().await, 3);
    // Saved by a person it is theirs, and goes out without the agent.
    let mine = plan["id"].as_str().unwrap(); t.put(&format!("/dashboard-schedules/{mine}"), json!({"every": "week", "outside": ["ann@else.example"]})).await;
    // Links, also for other websites, need a yes and close with the agent.
    let (s, v) = post(&t, &k, "/share-links", json!({"object_type": "dashboard", "object_id": d, "embed": ["https://shop.example.com"]})).await; assert_eq!((s, &v["approval"]["acts"]), (202, &json!(["share"])), "{v}"); let shown = t.get(&format!("/agent-requests/{}", v["approval"]["id"].as_str().unwrap())).await; assert!(shown.to_string().contains("other websites") && shown.to_string().contains("shop.example.com"), "{shown}"); assert_eq!(yes(&v).await["status"], "done");
    let token = one(&t, "select token from share_links").await["token"].as_str().unwrap().to_string(); let open = async || t.req(Method::POST, &format!("/public/share/{token}"), json!({})).await; let (s, v) = open().await; assert!(s == 200 && v.to_string().contains("Open Ltd"), "{v}");
    let (s, r) = post(&t, &k, "/saved_reports", json!({"name": "Kept", "type": "bar", "settings": widget[0]["settings"]})).await; assert_eq!(s, 201, "{r}"); let (_, v) = post(&t, &k, "/share-links", json!({"object_type": "saved_report", "object_id": r["id"]})).await; yes(&v).await; let two = one(&t, "select token from share_links where object_type = 'saved_report'").await["token"].as_str().unwrap().to_string(); let report = async || t.req(Method::POST, &format!("/public/share/{two}"), json!({})).await.1.to_string(); assert!(report().await.contains("Hidden Ltd"));
    // Going back to an old version shows what it would undo, and history names the agent.
    assert_eq!(with(&t, &k, Method::PATCH, &format!("/dashboards/{d}/parts"), &[], json!({"name": "Sales now"})).await.0, 200); let l = get(&t, &k, &format!("/history/dashboard/{d}")).await.1; assert_eq!((&l["data"][0]["source"], &l["data"][0]["through"]), (&json!("agent"), &json!("Helper")), "{l}");
    let (s, v) = post(&t, &k, &format!("/history/dashboard/{d}/1/restore"), json!({})).await; assert_eq!(s, 202, "{v}"); let shown = t.get(&format!("/agent-requests/{}", v["approval"]["id"].as_str().unwrap())).await; assert!(shown["title"].as_str().unwrap().starts_with("Go back to version 1") && shown["preview"].to_string().contains("Renamed"), "{shown}"); assert_eq!(t.get(&format!("/r/dashboards/{d}")).await["name"], "Sales now"); assert_eq!(yes(&v).await["status"], "done"); assert_eq!(t.get(&format!("/r/dashboards/{d}")).await["name"], "Sales");
    // Sharing taken away closes its links; given back, they open again.
    let mut less = acts.clone(); less["share"] = "no".into(); t.patch(&format!("/agents/{id}"), json!({"rules": {"areas": wide, "acts": less}})).await; assert_eq!(open().await.0, 404); less.as_object_mut().unwrap().remove("share"); t.patch(&format!("/agents/{id}"), json!({"rules": {"areas": wide, "acts": less}})).await; assert_eq!(open().await.0, 404); t.patch(&format!("/agents/{id}"), json!({"rules": {"areas": wide, "acts": acts}})).await; assert_eq!(open().await.0, 200);
    // Narrowed to one client, everything it left behind is narrowed too. Ended, it is closed.
    t.patch(&format!("/agents/{id}"), json!({"rules": {"areas": wide, "acts": acts, "companies": [c]}})).await; let v = report().await; assert!(v.contains("Open Ltd") && !v.contains("Hidden Ltd"), "{v}"); let v = open().await.1.to_string(); assert!(!v.contains("Hidden Ltd"), "{v}");
    t.del(&format!("/agents/{id}")).await; assert_eq!(open().await.0, 404); assert_eq!(run().await, 1, "only the one a person took over");
}

/// Every reading call there is, made by an agent limited to one client, looking for a trace of another.
#[tokio::test]
async fn nothing_of_another_client_shows_through_any_reading_call() {
    let t = boot().await; let word = "Zebra"; let mut ids: Vec<String> = vec![]; let today = one(&t, "select org_today() d").await["d"].as_str().unwrap().to_string();
    let c = new(&t, "companies", json!({"name": "Open Ltd"})).await; let mine = new(&t, "projects", json!({"name": "Open work", "company_id": c})).await;
    let z = new(&t, "companies", json!({"name": "Zebra GmbH", "custom": {}})).await; let person = new(&t, "contacts", json!({"first_name": "Zebra", "last_name": "Zebra", "email": "zebra@zebra.example", "company_id": z})).await; let p = new(&t, "projects", json!({"name": "Zebra site", "company_id": z, "status": "active"})).await;
    for (r, b) in [("deals", json!({"name": "Zebra deal", "company_id": z, "value": 10})), ("activities", json!({"kind": "meeting", "subject": "Zebra call", "company_id": z, "starts_at": format!("{today}T10:00:00Z"), "ends_at": format!("{today}T11:00:00Z")})), ("activities", json!({"kind": "note", "subject": "Zebra by contact", "body": "Zebra", "contact_id": person})), ("time_entries", json!({"project_id": p, "date": today, "minutes": 60, "note": "Zebra hours", "billable": true})), ("expenses", json!({"project_id": p, "date": today, "amount": 5, "note": "Zebra lunch"})),
        ("project_phases", json!({"project_id": p, "name": "Zebra phase"})), ("bookings", json!({"project_id": p, "user_id": t.user, "start_date": today, "end_date": today, "hours_per_day": 4, "note": "Zebra booking"})), ("documents", json!({"kind": "invoice", "title": "Zebra invoice", "company_id": z, "project_id": p})), ("documents", json!({"kind": "invoice", "title": "Zebra bare", "company_id": z})), ("retainers", json!({"name": "Zebra retainer", "company_id": z, "amount": 100, "hours": 5, "start_date": today, "period": "month"})), ("agreements", json!({"title": "Zebra contract", "company_id": z})), ("docs", json!({"title": "Zebra page"})), ("saved_reports", json!({"name": "Zebra numbers", "type": "time", "settings": {"filters": {"company_id": z}}})), ("recurring_rules", json!({"name": "Zebra rule", "kind": "document", "template": {"kind": "invoice", "company_id": z, "title": "Zebra", "lines": [{"name": "Zebra", "quantity": 1, "unit_price": 1}]}, "rrule": {"freq": "monthly"}, "next_run": "2099-01-01"})), ("risks", json!({"project_id": p, "title": "Zebra risk"})), ("rate_cards", json!({"name": "Zebra rates", "company_id": z}))] {
        let (s, v) = t.req(Method::POST, &format!("/r/{r}"), b).await; if s.is_success() { ids.push(v["id"].as_str().unwrap().into()); } else { println!("not made: {r} {v}"); } }
    // A dashboard that was about them once, sent to somebody of theirs. Its own words don't name them, so it may stay in sight.
    let d = new(&t, "dashboards", json!({"name": "Plain"})).await; ids.push(d.clone()); let w = new(&t, "widgets", json!({"dashboard_id": d, "type": "bar", "title": "Zebra bars", "settings": {"query": {"source": "deals", "measure": "count", "group_by": ["status"], "filter": {"field": "company_id", "op": "eq", "value": z}}}})).await; t.del(&format!("/r/widgets/{w}")).await; t.post(&format!("/dashboards/{d}/schedules"), json!({"every": "day", "recipients": [t.user], "note": "Zebra", "filters": {"company": [z]}})).await;
    let b = board(&t, "main").await; t.patch(&format!("/boards/{}", b.id), json!({"name": "Zebra board"})).await; let i = item(&t, &b, json!({"name": "Zebra task", "group_id": b.g1})).await; t.post("/updates", json!({"object_type": "item", "object_id": i, "body": json!({"type": "doc", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "Zebra comment"}]}]})})).await; t.post("/updates", json!({"object_type": "project", "object_id": p, "body": json!({"type": "doc", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "Zebra comment"}]}]})})).await;
    t.post("/share-links", json!({"object_type": "board", "object_id": b.id})).await; t.post("/automations", json!({"board_id": b.id, "name": "Zebra automation", "trigger": {"type": "item_created"}, "actions": [{"type": "notify", "to": [{"kind": "user", "id": t.user}], "message": "Zebra"}]})).await; t.post("/webhooks", json!({"url": "https://zebra.example/hook", "board_id": b.id})).await;
    ids.extend([z, person, p, i.to_string(), b.id.to_string()]);
    // Settings, access and privacy are about the organisation as a whole and stay with whoever isn't limited to clients.
    let areas = json!({"work": "view", "crm": "view", "projects": "view", "resourcing": "view", "time": "view", "finance": "view", "agreements": "view", "reports": "view", "ontology": "view", "automation": "view"}); let (agent, mut k) = rules(&t, json!({"areas": areas, "acts": {"export": "yes"}, "projects": [mine]})).await;
    // The contract itself is the same file for everybody. Its examples are recorded from tests like this one, so the word may be in it.
    let doc = t.get("/openapi.json").await; let mut paths: Vec<String> = doc["paths"].as_object().unwrap().iter().filter(|(_, v)| v.get("get").is_some()).map(|(p, _)| p.trim_start_matches("/api/v1").to_string()).filter(|p| p != "/events/stream" && p != "/openapi.json" && !p.starts_with("/public")).collect();
    paths.retain(|p| !p.starts_with("/r/")); let mut calls: Vec<String> = vec![]; for r in keystead_core::registry::REGISTRY.iter() { for x in ["", "/export?format=json", "?q=zebra"] { calls.push(format!("/r/{}{x}", r.key)); } for id in &ids { calls.push(format!("/r/{}/{id}", r.key)); } }
    let names = ["time", "utilisation", "profitability", "revenue", "receivables", "pipeline", "expenses", "capacity", "projects", "clients", "people"];
    for p in &paths { match p.matches('{').count() { 0 => { calls.push(p.clone()); calls.push(format!("{p}?q=zebra&at=projects&about=projects&from={today}&to={today}")); } 1 => { for v in ids.iter().map(String::as_str).chain(names) { let (a, b) = (p.find('{').unwrap(), p.find('}').unwrap()); calls.push(format!("{}{v}{}", &p[..a], &p[b + 1..])); } } _ => { for ty in ["company", "project", "item", "document", "deal", "contact", "board"] { for id in &ids { let mut q = String::new(); let mut n = 0; let mut in_ = false; for ch in p.chars() { match ch { '{' => { in_ = true; q += if n == 0 { ty } else { id }; n += 1; } '}' => in_ = false, c if !in_ => q.push(c), _ => {} } } calls.push(q); } } } } }
    sql(&t, "update agents set rules = rules || '{\"daily_calls\": null}'").await; let mut leaks = vec![]; let mut ok = 0;
    for (n, c) in calls.iter().enumerate() {
        // A key may make so many calls a minute.
        if n % 1000 == 999 { k = t.post(&format!("/agents/{agent}/key"), json!({})).await["key"].as_str().unwrap().into(); }
        let (s, v) = get(&t, &k, c).await; assert_ne!(s, 429, "{c} {v}"); assert_ne!(s, 500, "{c} {v}"); if s < 300 { ok += 1; } let text = v.to_string(); if text.to_lowercase().replace("q=zebra", "").replace("\"question\":\"zebra\"", "").replace("\"not_understood\":[\"zebra\"]", "").contains(&word.to_lowercase()) { let at = text.to_lowercase().find("zebra").unwrap(); leaks.push(format!("{s} {c}: …{}…", text.chars().skip(text[..at].chars().count().saturating_sub(80)).take(160).collect::<String>())); } }
    println!("{} calls, {ok} answered", calls.len()); leaks.sort(); assert!(leaks.is_empty(), "{} leaks\n{}", leaks.len(), leaks.join("\n"));
}
