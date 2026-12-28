//! Values changed where a report shows them: by whom, in which reports, on which record, and taken back.
mod common;
#[path = "common/biz.rs"] mod biz;
#[path = "common/sign.rs"] mod sign;
use axum::{body::Body, http::{Method, Request}};
use biz::id;
use common::{T, boot};
use common::Leaks as _;
use serde_json::{Value, json};
use tower::ServiceExt;

struct Desk { t: T, a: Value, b: Value, one: String, two: String }
async fn desk() -> Desk { let t = boot().await; let (a, b) = (t.company("Harbour").await, t.company("Quiet client").await); let mut l = vec![]; for (n, c, v) in [("One", &a, 1200), ("Two", &b, 300)] { l.push(id(&t.post("/r/deals", json!({"name": n, "value": v, "company_id": c["id"]})).await).to_string()); } Desk { two: l.pop().unwrap(), one: l.pop().unwrap(), t, a, b } }
fn list(change: Value) -> Value { let mut s = json!({"query": {"source": "deals", "measures": [{"field": "name"}, {"field": "value"}, {"field": "company_id.industry"}]}}); if !change.is_null() { s["change"] = change; } s }

#[tokio::test]
async fn a_value_goes_to_its_record_and_comes_back() {
    let Desk { t, a, one, two, .. } = desk().await;
    let look = t.post("/query/changeable", json!({"source": "deals", "fields": ["name", "value", "company_id", "company_id.industry", "created_at"], "ids": [one, two]})).await; let f = &look["fields"];
    assert_eq!((&f["value"]["can"], &f["company_id.industry"]["table"], &f["company_id.industry"]["through"], &f["created_at"]["can"]), (&json!(true), &json!("companies"), &json!(true), &json!(false)), "{look}"); assert!(f["created_at"]["why"].as_str().unwrap().contains("Keystead"));
    assert_eq!(look["rows"][&one]["company_id.industry"]["id"], a["id"], "{look}"); assert_eq!(look["rows"][&one]["company_id.industry"]["of"], "Harbour"); assert_eq!(biz::n(&look["rows"][&one]["value"]["value"]), 1200.0);
    // Text as pasted from a spreadsheet is read like everywhere else.
    let r = t.post("/r/deals/values", json!({"update": [{"id": one, "value": "1,500.50"}, {"id": two, "value": "a lot"}], "was": [{"id": one, "value": 1200}]})).await; assert_eq!(r["changed"].as_array().unwrap().len(), 1, "{r}"); assert_eq!(r["left"][0]["id"], json!(two)); assert_eq!(biz::n(&t.get(&format!("/r/deals/{one}")).await["value"]), 1500.5);
    let back = t.post("/r/deals/values", r["undo"].clone()).await; assert_eq!(back["changed"].as_array().unwrap().len(), 1, "{back}"); assert_eq!(biz::n(&t.get(&format!("/r/deals/{one}")).await["value"]), 1200.0);
    // Somebody was faster: theirs stays, and the answer says what it is.
    t.patch(&format!("/r/deals/{one}"), json!({"value": 9})).await; for body in [json!({"update": [{"id": one, "value": 7}], "was": [{"id": one, "value": 1200}]}), back["undo"].clone()] { let r = t.post("/r/deals/values", body).await; assert_eq!((&r["left"][0]["code"], biz::n(&r["left"][0]["now"]["value"])), (&json!("changed"), 9.0), "{r}"); }
    // Tried first, nothing is written.
    let r = t.post("/r/deals/values", json!({"update": [{"id": one, "value": 7}], "dry_run": true})).await; assert_eq!((r["changed"].as_array().unwrap().len(), &r["undo"]), (1, &Value::Null)); assert_eq!(biz::n(&t.get(&format!("/r/deals/{one}")).await["value"]), 9.0);
    // The linked record, seen at once in the report and in its own context.
    t.post("/r/companies/values", json!({"update": [{"id": a["id"], "industry": "Shipping"}]})).await; let q = t.post("/query", list(Value::Null)["query"].clone()).await; assert!(q.to_string().contains("Shipping"), "{q}");
    for b in [json!({"update": []}), json!({"update": [{"id": one}]}), json!({"update": [{"value": 1}]}), json!({"update": [{"id": one, "value": 1}, {"id": one, "name": "x"}]})] { t.fails(Method::POST, "/r/deals/values", b, 422).await; }
}

#[tokio::test]
async fn two_at_once_never_overwrite_each_other() {
    let Desk { t, one, .. } = desk().await; let put = async |v: i64| t.post("/r/deals/values", json!({"update": [{"id": one, "value": v}], "was": [{"id": one, "value": 1200}]})).await;
    let (a, b) = tokio::join!(put(1), put(2)); let n = |r: &Value| r["changed"].as_array().unwrap().len(); assert_eq!(n(&a) + n(&b), 1, "{a} {b}"); let won = if n(&a) == 1 { 1.0 } else { 2.0 }; assert_eq!(biz::n(&t.get(&format!("/r/deals/{one}")).await["value"]), won);
}

#[tokio::test]
async fn a_report_only_takes_away_and_history_names_it() {
    let Desk { t, one, .. } = desk().await; let bob = t.member("bob", "member", &["crm:write"]).await;
    let make = async |change: Value| id(&t.post("/saved_reports", json!({"name": "Deals", "type": "table", "visibility": "main", "everyone": "view", "settings": list(change)})).await).to_string();
    let put = async |who: &T, r: &str, mut f: Value| { f["id"] = json!(one); who.req(Method::POST, "/r/deals/values", json!({"update": [f], "in": {"report": r}})).await };
    // Left out: whoever may change the report can, a reader can't.
    let plain = make(Value::Null).await; assert_eq!(put(&t, &plain, json!({"value": 5})).await.0, 200); assert_eq!(put(&bob, &plain, json!({"value": 6})).await.0, 403); let l = bob.post("/query/changeable", json!({"source": "deals", "fields": ["value"], "in": {"report": plain}})).await; assert_eq!((&l["on"], &l["fields"]["value"]["can"]), (&json!(false), &json!(false)), "{l}");
    let off = make(json!({"on": false})).await; assert_eq!(put(&t, &off, json!({"value": 5})).await.0, 403);
    let some = make(json!({"on": true, "fields": ["value"]})).await; let (s, r) = put(&bob, &some, json!({"value": 7})).await; assert_eq!((s.as_u16(), r["changed"].as_array().unwrap().len()), (200, 1), "{r}"); let (_, r) = put(&bob, &some, json!({"name": "x"})).await; assert_eq!(r["left"].as_array().unwrap().len(), 1, "{r}");
    let e: Value = sqlx::query_scalar("select data from events where verb = 'updated' and object_id = $1::uuid order by id desc limit 1").bind(&one).fetch_one(&mut *t.system().await.c).await.unwrap(); assert_eq!(e["in"], json!({"type": "saved_report", "id": some}));
    // A widget that follows the report has the report's rule, also for somebody who may change the dashboard.
    let d = t.post("/dashboards/build", json!({"name": "D", "visibility": "main", "everyone": "edit", "widgets": [{"settings": {"report_id": off}}, {"type": "table", "settings": list(json!({"on": true}))}]})).await; let w = t.get(&format!("/dashboards/{}/definition", id(&d))).await["widgets"].take(); let at = |i: usize| json!({"dashboard": d["id"], "widget": w[i]["id"]});
    let (x, y) = if w[0]["settings"]["report_id"].is_null() { (at(1), at(0)) } else { (at(0), at(1)) }; let b = |at: Value| json!({"update": [{"id": one, "value": 8}], "in": at}); assert_eq!(bob.req(Method::POST, "/r/deals/values", b(x)).await.0, 403); assert_eq!(bob.post("/r/deals/values", b(y)).await["changed"].as_array().unwrap().len(), 1);
    t.fails(Method::PATCH, &format!("/saved_reports/{some}"), json!({"settings": {"change": {"on": "yes"}}}), 422).await;
}

#[tokio::test]
async fn nobody_reaches_further_through_a_report() {
    let Desk { t, a, b, one, two } = desk().await; let r = id(&t.post("/saved_reports", json!({"name": "Deals", "type": "table", "visibility": "main", "everyone": "view", "settings": list(json!({"on": true}))})).await).to_string();
    let within = json!({"report": r}); let body = |i: &str| json!({"update": [{"id": i, "value": 1}], "in": within}); let kept = async |i: &str, v: f64| assert_eq!(biz::n(&t.get(&format!("/r/deals/{i}")).await["value"]), v);
    // Looks only; one client only; a guest; another organisation.
    let look = t.member("look", "custom", &["crm:read", "work:read"]).await; assert_eq!(look.req(Method::POST, "/r/deals/values", body(&one)).await.0, 403); let l = look.post("/query/changeable", json!({"source": "deals", "fields": ["value"], "ids": [one], "in": within})).await; assert_eq!(l["fields"]["value"]["can"], false, "{l}");
    let bundle = t.post("/org/bundles", json!({"name": "Harbour only", "reach": "assigned", "company_ids": [a["id"]], "grants": ["crm:write", "work:write"]})).await; let bob = t.member("bob", "custom", &[]).await; t.put(&format!("/org/members/{}/bundles", bob.user), json!({"bundle_ids": [bundle["id"]]})).await;
    let v = bob.post("/r/deals/values", body(&two)).await; assert_eq!((v["left"].as_array().unwrap().len(), v["changed"].as_array().unwrap().len()), (1, 0), "{v}"); kept(&two, 300.0).await; let l = bob.post("/query/changeable", json!({"source": "deals", "fields": ["value", "company_id.industry"], "ids": [one, two], "in": within})).await; assert!(!l.to_string().leaks("300") && !l.to_string().contains(id(&b)) && l["rows"][&one]["value"]["value"].is_number(), "{l}");
    assert_eq!(bob.post("/r/deals/values", body(&one)).await["changed"].as_array().unwrap().len(), 1);
    let guest = t.member("guest", "guest", &[]).await; assert!(!guest.req(Method::POST, "/r/deals/values", body(&one)).await.0.is_success());
    let mut far = t.fork(); far.signup("far@example.com", "Elsewhere").await; assert_eq!(far.req(Method::POST, "/r/deals/values", body(&one)).await.0, 404); let v = far.post("/r/deals/values", json!({"update": [{"id": two, "value": 1}]})).await; assert_eq!(v["changed"], json!([])); kept(&two, 300.0).await;
    // An agent for one area and one client.
    let v = t.post("/agents", json!({"name": "Helper", "rules": {"areas": {"reports": "view", "crm": "change"}, "companies": [a["id"]]}})).await; let key = t.post(&format!("/agents/{}/key", id(&v)), json!({})).await; let key = key["token"].as_str().or(key["key"].as_str()).unwrap().to_string();
    let call = async |path: String, b: Value| { let r = Request::post(format!("/api/v1{path}")).header("authorization", format!("Bearer {key}")).header("content-type", "application/json").body(Body::from(b.to_string())).unwrap(); t.router.clone().oneshot(r).await.unwrap().status().as_u16() };
    call("/r/deals/values".into(), json!({"update": [{"id": two, "value": 1}]})).await; kept(&two, 300.0).await; assert_eq!(call("/r/deals/values".into(), json!({"update": [{"id": one, "value": 44}]})).await, 200); kept(&one, 44.0).await; assert_eq!(call("/r/time_entries/values".into(), json!({"update": [{"id": one, "minutes": 1}]})).await, 403);
    // One that asks before it changes many waits for a yes, and nothing happened yet.
    let mut more = vec![one.clone()]; for i in 0..10 { more.push(id(&t.post("/r/deals", json!({"name": format!("More {i}"), "value": 3, "company_id": a["id"]})).await).to_string()); } let v = t.post("/agents", json!({"name": "Careful", "rules": {"areas": {"crm": "change"}, "acts": {"bulk": "ask"}}})).await; let key = t.post(&format!("/agents/{}/key", id(&v)), json!({})).await; let key = key["token"].as_str().or(key["key"].as_str()).unwrap().to_string();
    let r = Request::post("/api/v1/r/deals/values").header("authorization", format!("Bearer {key}")).header("content-type", "application/json").body(Body::from(json!({"update": more.iter().map(|i| json!({"id": i, "value": 5})).collect::<Vec<_>>()}).to_string())).unwrap(); assert_eq!(t.router.clone().oneshot(r).await.unwrap().status().as_u16(), 202); kept(&one, 44.0).await; kept(&more[1], 3.0).await;
}

#[tokio::test]
async fn items_tasks_and_locked_records() {
    let t = boot().await; let b = t.board("Work", &[("status", "status", json!({})), ("who", "people", json!({})), ("due", "date", json!({})), ("cost", "number", json!({}))], &[("Draw", json!({"cost": 4}))]).await; let item = t.item("Draw").await;
    // A task list doesn't know the board: the answer says where each value stands.
    let l = t.post("/query/changeable", json!({"source": "tasks", "fields": ["name", "due", "assignee", "overdue"], "ids": [item]})).await; let at = l["rows"][&item]["due"].clone(); assert_eq!((&at["table"], &at["field"], &l["fields"]["overdue"]["can"]), (&json!(format!("board:{b}")), &json!("due"), &json!(false)), "{l}");
    let r = t.post(&format!("/boards/{b}/items/values"), json!({"update": [{"id": item, "due": "2026-05-04", "cost": 9, "name": "Draw it"}], "was": [{"id": item, "due": at["value"], "cost": 4}]})).await; assert_eq!(r["changed"].as_array().unwrap().len(), 1, "{r}"); let r = t.post(&format!("/boards/{b}/items/values"), r["undo"].clone()).await; assert_eq!(r["changed"].as_array().unwrap().len(), 1, "{r}"); assert_eq!(t.get(&format!("/items/{item}")).await["name"], "Draw");
    // A record of another board isn't reached through this one.
    let c = t.board("Else", &[], &[]).await; let r = t.post(&format!("/boards/{c}/items/values"), json!({"update": [{"id": item, "name": "x"}]})).await; assert_eq!(r["left"].as_array().unwrap().len(), 1, "{r}");
    // Hours that were approved stay as they are; the others in the same call change.
    let e = async |n: &str| id(&t.post("/r/time_entries", json!({"minutes": 60, "note": n, "date": "2026-05-04"})).await).to_string(); let (x, y) = (e("one").await, e("two").await); t.sql(&format!("update time_entries set status = 'approved' where id = '{x}'")).await; let bob = t.member("bob", "member", &[]).await; let mine = id(&bob.post("/r/time_entries", json!({"minutes": 60, "date": "2026-05-04"})).await).to_string(); t.sql(&format!("update time_entries set status = 'approved' where id = '{mine}'")).await;
    let r = bob.post("/r/time_entries/values", json!({"update": [{"id": mine, "minutes": 90}, {"id": y, "minutes": 90}]})).await; assert_eq!(r["changed"], json!([]), "{r}"); let r = t.post("/r/time_entries/values", json!({"update": [{"id": y, "minutes": 90}]})).await; assert_eq!(r["changed"].as_array().unwrap().len(), 1, "{r}"); assert_eq!(t.get(&format!("/r/time_entries/{mine}")).await["minutes"], 60);
}

#[tokio::test]
async fn a_link_changed_in_a_report_shows_everywhere_at_once() {
    let Desk { t, one, a, .. } = desk().await; let far = t.post("/r/companies", json!({"name": "Elsewhere"})).await; let old = a["name"].as_str().unwrap().to_string();
    let rid = id(&t.post("/saved_reports", json!({"name": "Who for", "type": "table", "visibility": "main", "settings": list(json!({"on": true}))})).await).to_string();
    let r = t.post("/r/deals/values", json!({"update": [{"id": one, "company_id": far["id"]}], "in": {"report": rid}})).await; assert_eq!(r["changed"].as_array().unwrap().len(), 1, "{r}");
    for p in [format!("/context/deal/{one}"), format!("/graph/deal/{one}")] { let v = t.get(&p).await; let v = format!("{}{}", v["links"], v["nodes"]); assert!(v.contains("Elsewhere") && !v.contains(&old), "{p}: {v}"); }
    let near = async |c: &Value| t.get(&format!("/graph/company/{}", id(c))).await.to_string().contains(&one); assert!(near(&far).await && !near(&a).await);
    let v = t.post("/query", json!({"source": "deals", "measure": {"agg": "count"}, "group_by": [{"field": "company_id"}], "evidence": true})).await; assert!(v["evidence"].to_string().contains("Elsewhere"), "{v}");
}

#[tokio::test]
async fn where_a_reports_figures_come_from_leads_on_to_the_dashboard() {
    let Desk { t, .. } = desk().await; let rid = id(&t.post("/saved_reports", json!({"name": "Followed", "type": "table", "visibility": "private", "settings": list(Value::Null)})).await).to_string();
    let d = id(&t.post("/dashboards/build", json!({"name": "Wall", "visibility": "main", "everyone": "view", "widgets": [{"settings": {"report_id": rid}}]})).await).to_string();
    let v = t.get("/context/lineage?ref=deals.value").await; let e = v["edges"].as_array().unwrap(); let has = |f: &str, to: &str, how: &str| e.iter().any(|x| x["from"].as_str().unwrap().contains(f) && x["to"].as_str().unwrap().contains(to) && x["how"] == how);
    assert!(has("deals", &rid, "used by") && has(&rid, &d, "shown on") && !has("deals", &d, "used by"), "{v}"); let l = t.get("/context/lineage?ref=deals").await; assert!(l["edges"].to_string().contains("shown on"), "{l}");
    // Somebody who can't open the report isn't told that it is there.
    let bob = t.member("bob", "member", &[]).await; let v = bob.get("/context/lineage?ref=deals.value").await.to_string(); assert!(!v.contains("Followed") && !v.contains(&rid), "{v}");
}

#[tokio::test]
async fn the_rules_of_a_record_hold_in_a_report_too() {
    let t = boot().await; let cols = [("code", "text", json!({})), ("rate", "number", json!({}))]; let b = t.board("Work", &cols, &[("A", json!({"code": "x", "rate": 1})), ("B", json!({"code": "y", "rate": 1}))]).await; let (x, y) = (t.item("A").await, t.item("B").await);
    t.sql(&format!("update columns set uniq = true, required = true where board_id = '{b}' and key = 'code'; update columns set locked = true where board_id = '{b}' and key = 'rate'")).await; let put = async |who: &T, u: Value| who.post(&format!("/boards/{b}/items/values"), json!({"update": u})).await;
    // Empty where something must stand, and taken by another; the rest of the call goes through.
    let r = put(&t, json!([{"id": x, "code": null}, {"id": y, "name": "Bee"}])).await; assert_eq!((&r["left"][0]["id"], r["changed"].as_array().unwrap().len()), (&json!(x), 1), "{r}"); let r = put(&t, json!([{"id": x, "code": "y"}])).await; assert_eq!((r["left"].as_array().unwrap().len(), &r["changed"]), (1, &json!([])), "{r}");
    let bob = t.member("bob", "member", &[]).await; let r = put(&bob, json!([{"id": x, "rate": 9}])).await; assert_eq!((r["left"].as_array().unwrap().len(), &r["changed"]), (1, &json!([])), "{r}"); assert_eq!(t.get(&format!("/items/{x}")).await["cells"], json!({"code": "x", "rate": 1}));
    // An invoice that went out says the same thing for good.
    let c = t.company("Harbour").await; let d = t.doc("invoice", &c, &[("Work", 1.0, 100.0, 0.0)]).await; t.act(&d, "send", json!({"silent": true})).await; let was = t.reload("documents", &d).await; let i = id(&d);
    for (f, v) in [("issue_date", json!("2020-01-01")), ("currency", json!("USD")), ("total", json!(1)), ("status", json!("paid"))] { let mut u = json!({"id": i}); u[f] = v; let (_, r) = t.req(Method::POST, "/r/documents/values", json!({"update": [u]})).await; assert!(r["changed"].as_array().is_none_or(Vec::is_empty), "{f}: {r}"); assert_eq!(t.reload("documents", &d).await[f], was[f], "{f}"); }
}

#[tokio::test]
async fn nothing_can_be_changed_through_a_public_link() {
    let Desk { t, one, .. } = desk().await; let d = t.post("/dashboards/build", json!({"name": "Out", "visibility": "main", "widgets": [{"type": "table", "settings": list(json!({"on": true}))}]})).await; let l = t.post("/share-links", json!({"object_type": "dashboard", "object_id": d["id"]})).await; let token = l["token"].as_str().unwrap();
    let v = t.post(&format!("/public/share/{token}"), json!({})).await["object"].to_string(); assert!(v.contains("One") && !v.contains(&one) && !v.contains("\"change\"") && !v.contains("_record"), "{v}");
    let call = async |path: &str, auth: Option<&str>, b: Value| { let mut r = Request::post(format!("/api/v1{path}")).header("content-type", "application/json").header("x-keystead", "1"); if let Some(a) = auth { r = r.header("authorization", format!("Bearer {a}")); } t.router.clone().oneshot(r.body(Body::from(b.to_string())).unwrap()).await.unwrap().status().as_u16() };
    for a in [None, Some(token)] { assert_eq!(call("/r/deals/values", a, json!({"update": [{"id": one, "value": 1}]})).await, 401); assert_eq!(call("/query/changeable", a, json!({"source": "deals", "fields": ["value"]})).await, 401); }
}

/// A formula column stands beside fields that can be changed. It says why it can't, and what it reads can.
#[tokio::test]
async fn a_formula_is_worked_out_and_follows() {
    let Desk { t, one, .. } = desk().await; let f = t.post("/formulas", json!({"source": "deals", "name": "Double", "formula": "{Value} * 2"})).await; assert_eq!(f["key"], "double", "{f}");
    let look = t.post("/query/changeable", json!({"source": "deals", "fields": ["name", "value", "formula.double"], "ids": [one]})).await; assert_eq!((&look["fields"]["value"]["can"], &look["fields"]["formula.double"]["can"]), (&json!(true), &json!(false)), "{look}"); assert!(look["fields"]["formula.double"]["why"].as_str().unwrap().contains("worked out"), "{look}");
    let r = t.post("/r/deals/values", json!({"update": [{"id": one, "formula.double": 5}]})).await; assert_eq!((r["changed"].as_array().unwrap().len(), r["left"].as_array().unwrap().len()), (0, 1), "{r}");
    t.post("/r/deals/values", json!({"update": [{"id": one, "value": 50}]})).await; let q = t.post("/query", json!({"source": "deals", "measures": [{"field": "name"}, {"field": "formula.double"}]})).await; assert!(q.to_string().contains("100"), "{q}");
}
