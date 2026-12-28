//! Building a dashboard: saved reports that stay linked, ready-made widgets, pictures, and filters readers can't change. And ways to get round them.
mod common;
#[path = "common/biz.rs"] mod biz;
#[path = "common/sign.rs"] mod sign;
use axum::{body::Body, http::{Method, Request}};
use biz::id;
use common::{T, boot};
use common::Leaks as _;
use serde_json::{Value, json};
use tower::ServiceExt;

struct Shop { t: T, a: Value, b: Value }
/// Two clients: 1200 with one, 300 with the other.
async fn shop() -> Shop { let t = boot().await; let (a, b) = (t.company("Harbour").await, t.company("Quiet client").await); for (n, c, v) in [("One", &a, 1200), ("Two", &b, 300)] { t.post("/r/deals", json!({"name": n, "value": v, "company_id": c["id"], "source": "Web"})).await; } Shop { t, a, b } }
/// The first file in a zip.
fn first(b: Vec<u8>) -> String { let mut z = zip::ZipArchive::new(std::io::Cursor::new(b)).unwrap(); std::io::read_to_string(z.by_index(0).unwrap()).unwrap() }
fn total(field: &str) -> Value { json!({"query": {"source": "deals", "measure": format!("sum:{field}")}}) }
fn value(w: &Value) -> f64 { biz::n(&w["data"]["rows"][0]["value"]) }
async fn figures(t: &T, d: &str, f: Value) -> Value { t.post(&format!("/dashboards/{d}/figures"), json!({"filters": f})).await["widgets"].take() }

#[tokio::test]
async fn a_linked_report_follows_and_tells_nobody_else_about_itself() {
    let Shop { t, a, .. } = shop().await; let r = t.post("/saved_reports", json!({"name": "Pipeline secret", "type": "number", "settings": total("value"), "filters": {"period": "this_month"}})).await; let rid = id(&r).to_string();
    let d = t.post("/dashboards/build", json!({"name": "Sales", "visibility": "main", "filters": [{"key": "client", "kind": "record", "of": "companies", "label": "Client"}], "widgets": []})).await; let d = id(&d).to_string();
    let w = t.post(&format!("/dashboards/{d}/reports"), json!({"report_id": rid})).await; assert!(w["note"].as_str().unwrap().contains("private")); let wid = id(&w).to_string();
    // Its own period stays behind, the dashboard's filters decide.
    let f = figures(&t, &d, json!({})).await; assert_eq!(value(&f[0]), 1500.0); assert_eq!((&f[0]["title"], &f[0]["linked"]["name"]), (&json!("Pipeline secret"), &json!("Pipeline secret"))); assert_eq!(value(&figures(&t, &d, json!({"client": [a["id"]]})).await[0]), 1200.0);
    // A copy goes its own way, the link follows.
    let c = t.post(&format!("/dashboards/{d}/reports"), json!({"report_id": rid, "linked": false})).await; assert_eq!((&c["x"], &c["y"]), (&json!(3), &json!(0)), "next to the first");
    t.patch(&format!("/saved_reports/{rid}"), json!({"type": "bar", "settings": {"query": {"measure": "count", "group_by": ["company_id"]}}})).await; let f = figures(&t, &d, json!({})).await; let by = |i: &str| f.as_array().unwrap().iter().find(|w| w["id"] == i).unwrap().clone();
    assert_eq!((&by(&wid)["type"], by(&wid)["data"]["rows"].as_array().unwrap().len()), (&json!("bar"), 2)); assert_eq!((&by(id(&c))["type"], value(&by(id(&c)))), (&json!("number"), 1500.0));
    // Somebody who may open the dashboard but not the report: neither name, nor question, nor figures, wherever they look.
    let ann = t.member("ann", "member", &["crm:write"]).await; let text = [figures(&ann, &d, json!({})).await.to_string(), ann.get(&format!("/dashboards/{d}/definition")).await.to_string(), ann.post(&format!("/dashboards/{d}/filters/match"), json!({})).await.to_string(), ann.get(&format!("/r/widgets?filter={}", common::enc(json!({"field": "id", "op": "eq", "value": wid})))).await.to_string()].concat();
    assert!(text.contains("isn’t open to you")); let own: Vec<&str> = text.matches("Pipeline secret").collect(); assert_eq!(own.len(), 3, "only the copy: with its figures, in the definition and among what a filter reaches: {text}");
    for (path, b) in [("/dashboards/preview", json!({"type": "bar", "settings": {"report_id": rid}})), ("/dashboards/preview", json!({"type": "bar", "dashboard_id": d, "widget": wid})), ("/query/drill", json!({"on": {"dashboard": d, "widget": wid}}))] { let (s, v) = ann.req(Method::POST, path, b).await; assert_eq!(s, 404, "{v}"); assert!(!v.to_string().contains("secret")); }
    // Nor can they put it on a dashboard of their own, by any way in, or copy what they can't see.
    let mine = ann.post("/dashboards/build", json!({"name": "Mine", "widgets": []})).await; let mine = id(&mine).to_string();
    let e = ann.fails(Method::POST, &format!("/dashboards/{mine}/reports"), json!({"report_id": rid}), 422).await; assert_eq!(e.to_string().replace(&rid, ""), ann.fails(Method::POST, &format!("/dashboards/{mine}/reports"), json!({"report_id": uuid::Uuid::new_v4()}), 422).await.to_string(), "gone and closed sound the same");
    ann.fails(Method::POST, "/r/widgets", json!({"dashboard_id": mine, "type": "bar", "settings": {"report_id": rid}}), 422).await; ann.fails(Method::PATCH, &format!("/dashboards/{mine}/parts"), json!({"add": [{"settings": {"report_id": rid}}]}), 422).await; ann.fails(Method::PUT, &format!("/dashboards/{mine}/definition"), json!({"name": "M", "widgets": [{"id": wid, "settings": {"report_id": rid}}]}), 422).await;
    ann.fails(Method::POST, "/saved_reports", json!({"name": "x", "type": "bar", "settings": {"report_id": rid}}), 422).await; ann.fails(Method::POST, &format!("/dashboards/{d}/widgets/{wid}/unlink"), json!({}), 409).await;
    let copy = ann.post(&format!("/dashboards/{d}/duplicate"), json!({})).await; assert_eq!(copy["left_out"], 1); assert_eq!(figures(&ann, id(&copy), json!({})).await.as_array().unwrap().len(), 1);
    // An editor who can't open it may still move and rename it.
    ann.patch(&format!("/dashboards/{d}/parts"), json!({"change": [{"id": wid, "title": "Renamed", "x": 6}]})).await; assert_eq!(by(&wid)["linked"]["id"], json!(rid)); assert_eq!(value(&figures(&t, &d, json!({})).await.as_array().unwrap().iter().find(|w| w["title"] == "Pipeline secret").unwrap().clone()), 1500.0);
    // Files show the gap in words; a link shows what whoever made it may open.
    let csv = ann.req(Method::POST, "/exports", json!({"what": "dashboard", "id": d, "format": "xlsx", "as": "base64"})).await; assert!(csv.0.is_success(), "{}", csv.1);
    let l = ann.req(Method::POST, "/share-links", json!({"object_type": "dashboard", "object_id": d})).await; assert_eq!(l.0, 403); let l = t.post("/share-links", json!({"object_type": "dashboard", "object_id": d})).await; let open = async || t.post(&format!("/public/share/{}", l["token"].as_str().unwrap()), json!({})).await; let v = open().await; assert!(v.to_string().contains("Harbour") && !v.to_string().contains("report_id") && !v.to_string().contains(&rid), "{v}");
    // Deleted: a note, for outsiders without a word on what it was.
    t.del(&format!("/r/saved_reports/{rid}")).await; let v = open().await; let w = v["object"]["widgets"].as_array().unwrap().iter().find(|w| w["id"] == wid.as_str()).unwrap().clone(); assert!(w["note"].is_string() && w["data"]["rows"].is_null() && !w.to_string().contains(&rid) && !w.to_string().contains("secret") && !w.to_string().contains("company_id"), "{w}");
    assert!(figures(&t, &d, json!({})).await.to_string().contains("was deleted")); t.post(&format!("/r/saved_reports/{rid}/restore"), json!({})).await;
    t.post(&format!("/dashboards/{d}/widgets/{wid}/unlink"), json!({})).await; t.del(&format!("/r/saved_reports/{rid}")).await; assert!(!figures(&t, &d, json!({})).await.to_string().contains("was deleted")); t.fails(Method::POST, &format!("/dashboards/{d}/widgets/{wid}/unlink"), json!({}), 409).await;
    let mut other = t.fork(); other.signup("else@example.com", "Other").await; let theirs = other.post("/dashboards/build", json!({"name": "M", "widgets": []})).await; other.fails(Method::POST, &format!("/dashboards/{}/reports", id(&theirs)), json!({"report_id": rid}), 422).await; other.fails(Method::POST, &format!("/dashboards/{d}/reports"), json!({"report_id": rid}), 404).await;
}

#[tokio::test]
async fn a_locked_filter_holds_for_everyone_everywhere() {
    let Shop { t, a, b } = shop().await; let filters = json!([{"key": "client", "kind": "record", "of": "companies", "label": "Client", "about": "Only the harbour", "locked": true}, {"key": "from", "kind": "choice", "field": "source", "label": "Source"}]);
    let n = |title: &str| json!({"type": "number", "title": title, "settings": total("value")}); let d = t.post("/dashboards/build", json!({"name": "Harbour", "visibility": "main", "everyone": "view", "filters": filters, "start_with": {"client": [a["id"]]}, "widgets": [n("Value"), {"type": "list", "title": "Deals", "settings": {"source": "deals", "columns": ["value"]}}, {"type": "report", "title": "Forecast", "settings": {"report": {"name": "sales-pipeline", "view": "table"}}}]})).await;
    let def = &d["definition"]; let d = id(&d).to_string(); let w: Vec<String> = def["widgets"].as_array().unwrap().iter().map(|w| w["id"].as_str().unwrap().to_string()).collect(); assert_eq!((&def["filters"][0]["locked"], &def["filters"][0]["about"]), (&json!(true), &json!("Only the harbour")));
    let ann = t.member("ann", "member", &["crm:write"]).await; let other = b["id"].clone();
    for f in [json!({}), json!({"client": [other]}), json!({"more": {"client": [other]}}), json!({"more": {"client": []}}), json!({"client": null}), json!({"more": null}), json!({"client": [other], "more": {"client": [other]}})] {
        for who in [&t, &ann] { let g = figures(who, &d, f.clone()).await; assert_eq!(value(&g[0]), 1200.0, "{f}"); assert_eq!(g[1]["data"]["total"], 1, "{f}"); }
        let p = json!({"type": "number", "settings": total("value"), "filters": f, "controls": [], "dashboard_id": d, "widget": w[0]}); assert_eq!(value(&ann.post("/dashboards/preview", p.clone()).await), 1200.0, "{f}"); assert_eq!(value(&t.post("/dashboards/preview", p).await), 1200.0, "{f}");
        let g = ann.post("/query/drill", json!({"on": {"dashboard": d, "widget": w[0], "filters": f}, "query": {"source": "deals", "measure": {"agg": "count"}}})).await; assert_eq!((biz::n(&g["value"]), &g["count"]), (1200.0, &json!(1)), "{f}");
        let x = ann.post("/exports", json!({"what": "dashboard", "id": d, "format": "csv", "widgets": [w[1]], "as": "base64", "filters": f})).await; let csv = first(base64::Engine::decode(&base64::engine::general_purpose::STANDARD, x["base64"].as_str().unwrap()).unwrap()); assert!(csv.contains("One") && !csv.contains("Two"), "{f}: {csv}");
    }
    // A reader can't leave the widget out of the filter, ask another question under its name, or take the lock off.
    let sly = json!({"type": "number", "settings": {"query": total("value")["query"], "reach": {"client": false}}, "filters": {}, "dashboard_id": d, "widget": w[0]}); assert_eq!(value(&ann.post("/dashboards/preview", sly.clone()).await), 1200.0); let mut no = sly; no.as_object_mut().unwrap().remove("widget"); ann.fails(Method::POST, "/dashboards/preview", no, 404).await;
    ann.fails(Method::PATCH, &format!("/dashboards/{d}/parts"), json!({"filters": []}), 403).await; ann.fails(Method::PATCH, &format!("/r/dashboards/{d}"), json!({"settings": {}}), 403).await;
    // Other filters go on working, and a click in a chart only narrows further.
    assert_eq!(biz::n(&figures(&ann, &d, json!({"from": ["Post"]})).await[0]["data"]["rows"][0]["value"]), 0.0); let cross = json!({"cross": [{"key": "c", "source": "deals", "field": "company_id", "value": other}]}); assert_eq!(value(&figures(&ann, &d, cross).await[0]), 0.0);
    // A link always shows what the dashboard starts with.
    let l = t.post("/share-links", json!({"object_type": "dashboard", "object_id": d})).await; let v = t.post(&format!("/public/share/{}", l["token"].as_str().unwrap()), json!({"filters": {"client": [other]}})).await.to_string(); assert!(v.contains("1200") && !v.leaks("1500") && !v.contains("Two"));
    // Whoever changes the dashboard changes the value.
    t.patch(&format!("/dashboards/{d}/parts"), json!({"start_with": {"client": [other]}})).await; assert_eq!(value(&figures(&ann, &d, json!({"client": [a["id"]]})).await[0]), 300.0);
    let mut else_ = t.fork(); else_.signup("else@example.com", "Other").await; else_.fails(Method::POST, "/query/drill", json!({"on": {"dashboard": d, "widget": w[0]}}), 404).await; else_.fails(Method::POST, "/dashboards/preview", json!({"type": "number", "dashboard_id": d, "widget": w[0]}), 404).await;
    let g = t.member("gus", "guest", &[]).await; assert!(!g.req(Method::POST, "/query/drill", json!({"on": {"dashboard": d, "widget": w[0]}})).await.0.is_success());
    for (bad, at) in [(json!({"locked": "yes"}), "locked"), (json!({"about": "x".repeat(301)}), "about")] { let mut f = json!({"key": "p", "kind": "period", "label": "P"}); f.as_object_mut().unwrap().extend(bad.as_object().unwrap().clone()); assert!(t.post("/dashboards/check", json!({"name": "x", "filters": [f]})).await["problems"][0]["at"].as_str().unwrap().ends_with(at)); }
}

#[tokio::test]
async fn a_business_report_opens_with_the_lock_too() {
    let t = boot().await; let a = t.company("Harbour").await; let (p, q) = (t.post("/r/projects", json!({"name": "Site", "company_id": a["id"]})).await, t.post("/r/projects", json!({"name": "App"})).await); let day = t.today().await; for (p, m) in [(&p, 60), (&q, 45)] { t.post("/r/time_entries", json!({"project_id": p["id"], "minutes": m, "date": day})).await; }
    let d = t.post("/dashboards/build", json!({"name": "Hours", "filters": [{"key": "project", "kind": "record", "of": "projects", "label": "Project", "locked": true}, {"key": "period", "kind": "period", "label": "Period"}], "start_with": {"project": [p["id"]], "period": "this_month"}, "widgets": [{"type": "report", "title": "Time", "settings": {"report": {"name": "time", "group_by": "project"}}}]})).await; let w = d["definition"]["widgets"][0]["id"].clone();
    let on = json!({"dashboard": d["id"], "widget": w, "filters": {"project_id": q["id"], "period": "this_month"}}); let v = t.post("/reports/time/drill", json!({"on": on, "report": {"project_id": q["id"]}, "column": "hours"})).await; assert_eq!(v["count"], 1); assert_eq!(biz::n(&v["value"]), 1.0, "{v}");
    t.fails(Method::POST, "/reports/wip/drill", json!({"on": on}), 422).await; t.fails(Method::POST, "/query/drill", json!({"on": on}), 400).await; t.fails(Method::POST, "/query/drill", json!({}), 422).await;
}

#[tokio::test]
async fn the_add_panel_offers_what_the_reader_may_see() {
    let t = boot().await; let all = t.get("/dashboards/ready-widgets").await; let l = all["widgets"].as_array().unwrap(); assert!(l.len() >= 40 && !all["areas"].as_array().unwrap().is_empty()); let mut names: Vec<&str> = l.iter().map(|w| w["title"].as_str().unwrap()).collect(); names.sort(); let n = names.len(); names.dedup(); assert_eq!(n, names.len());
    // Every one of them can be put on a dashboard as it is.
    for some in l.chunks(50) { let widgets: Vec<Value> = some.iter().map(|w| json!({"type": w["type"], "title": w["title"], "settings": w["settings"]})).collect(); let c = t.post("/dashboards/check", json!({"name": "All", "widgets": widgets})).await; assert_eq!(c["ok"], true, "{}", c["problems"]); }
    let ann = t.member("ann", "member", &[]).await; let hers = ann.get("/dashboards/ready-widgets").await; assert!(hers["widgets"].as_array().unwrap().len() < l.len()); assert!(!hers.to_string().contains("\"source\":\"documents\"")); assert!(t.get("/dashboards/ready-widgets?q=zzzz").await["widgets"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn pictures_are_shown_to_whoever_sees_the_dashboard() {
    let t = boot().await; let d = t.post("/dashboards/build", json!({"name": "P", "visibility": "private", "widgets": []})).await; let d = id(&d).to_string(); let ann = t.member("ann", "member", &[]).await;
    let up = async |w: &T, on: Option<&str>| { let parts = on.map(|o| vec![("object_type", "dashboard"), ("object_id", o)]).unwrap_or_default(); let (ty, b) = sign::form(&parts, "x.png", &base64::Engine::decode(&base64::engine::general_purpose::STANDARD, sign::PIXEL.split(',').nth(1).unwrap()).unwrap()); let r = Request::post("/api/v1/files").header("cookie", &w.cookie).header("x-keystead", "1").header("content-type", ty).body(Body::from(b)).unwrap(); let r = w.router.clone().oneshot(r).await.unwrap(); let s = r.status().as_u16(); let v: Value = serde_json::from_slice(&axum::body::to_bytes(r.into_body(), 1 << 24).await.unwrap()).unwrap_or_default(); (s, v["id"].as_str().unwrap_or_default().to_string()) };
    assert_eq!(up(&ann, Some(&d)).await.0, 404); let (_, f) = up(&t, Some(&d)).await; let (_, loose) = up(&t, None).await; let see = async |w: &T, f: &str| w.req(Method::GET, &format!("/files/{f}/content"), Value::Null).await.0.as_u16();
    let add = |f: &str| json!({"add": [{"type": "image", "settings": {"file_id": f, "alt": "Our harbour", "fit": "cover"}}]}); t.patch(&format!("/dashboards/{d}/parts"), add(&f)).await; t.patch(&format!("/dashboards/{d}/parts"), add(&loose)).await; assert_eq!(see(&ann, &f).await, 404);
    let mine = ann.post("/dashboards/build", json!({"name": "M", "widgets": []})).await; let mine = id(&mine).to_string(); ann.fails(Method::PATCH, &format!("/dashboards/{mine}/parts"), add(&f), 422).await; ann.fails(Method::POST, "/r/widgets", json!({"dashboard_id": mine, "type": "image", "settings": {"file_id": f}}), 422).await;
    t.put(&format!("/dashboards/{d}/access"), json!({"visibility": "main"})).await; assert_eq!((see(&ann, &f).await, see(&ann, &loose).await), (200, 404));
    // The copy has its own picture. Visitors get the picture itself, but no file that isn't part of the dashboard.
    let c = ann.post(&format!("/dashboards/{d}/duplicate"), json!({})).await; let own = ann.get(&format!("/dashboards/{}/definition", id(&c))).await; assert!(own["widgets"].as_array().unwrap().iter().any(|w| w["settings"]["file_id"].is_string() && w["settings"]["file_id"] != f.as_str() && w["settings"]["file_id"] != loose.as_str()), "{own}");
    let l = t.post("/share-links", json!({"object_type": "dashboard", "object_id": d})).await; let v = t.post(&format!("/public/share/{}", l["token"].as_str().unwrap()), json!({})).await; assert_eq!(v.to_string().matches("data:image/png;base64").count(), 1, "{v}"); assert!(!v.to_string().contains(&f) && !v.to_string().contains(&loose));
    for (s, at) in [(json!({"url": "http://x.example/a.png"}), "url"), (json!({"url": "https://x.example/a.png", "fit": "round"}), "fit"), (json!({"file_id": "nope"}), "file_id")] { assert!(t.post("/dashboards/check", json!({"name": "x", "widgets": [{"type": "image", "settings": s}]})).await["problems"][0]["at"].as_str().unwrap().ends_with(at)); }
}

#[tokio::test]
async fn an_agent_with_narrower_rights_stays_inside_them() {
    let Shop { t, a, b } = shop().await; let q = json!({"query": {"source": "deals", "measure": "sum:value", "filter": {"field": "company_id", "op": "eq", "value": b["id"]}}}); let r = t.post("/saved_reports", json!({"name": "About the quiet one", "type": "number", "settings": q})).await;
    let d = t.post("/dashboards/build", json!({"name": "D", "widgets": [{"settings": {"report_id": r["id"]}}, {"type": "number", "title": "All", "settings": total("value")}]})).await; let d = id(&d).to_string();
    let agent = async |rules: Value| { let v = t.post("/agents", json!({"name": uuid::Uuid::new_v4().to_string(), "rules": rules})).await; let key = t.post(&format!("/agents/{}/key", id(&v)), json!({})).await; key["token"].as_str().or(key["key"].as_str()).unwrap().to_string() };
    let call = async |key: &str, path: &str, b: Value| { let r = Request::post(format!("/api/v1{path}")).header("authorization", format!("Bearer {key}")).header("content-type", "application/json").body(Body::from(b.to_string())).unwrap(); let r = t.router.clone().oneshot(r).await.unwrap(); let s = r.status().as_u16(); let v: Value = serde_json::from_slice(&axum::body::to_bytes(r.into_body(), 1 << 24).await.unwrap()).unwrap_or_default(); (s, v) };
    let look = agent(json!({"areas": {"reports": "view", "crm": "view"}, "companies": [a["id"]]})).await; let (s, v) = call(&look, &format!("/dashboards/{d}/figures"), json!({})).await; assert_eq!(s, 200, "{v}"); assert!(!v.to_string().contains("quiet one") && v.to_string().contains("1200") && !v.to_string().leaks("1500"), "{v}");
    for (p, b) in [(format!("/dashboards/{d}/reports"), json!({"report_id": r["id"]})), ("/report-folders".into(), json!({"name": "x"})), ("/pages/batch".into(), json!({"action": "delete", "items": [{"kind": "dashboard", "id": d}]}))] { assert_eq!(call(&look, &p, b).await.0, 403, "{p}"); }
    let none = agent(json!({"areas": {"crm": "view"}})).await; assert_eq!(call(&none, "/query/drill", json!({"on": {"dashboard": d, "widget": d}})).await.0, 403);
}
