//! Dashboards and reports as files: the same figures, names and rights as on the page, and links that open for one person only.
mod common;
#[path = "common/biz.rs"] mod biz;
use axum::{body::Body, http::{Method, Request, header}};
use biz::id;
use common::{T, boot};
use common::Leaks as _;
use serde_json::{Value, json};
use std::io::Read;
use tower::ServiceExt;

/// Status, headers' type and name, and the bytes.
async fn raw(t: &T, m: Method, path: &str, b: Value) -> (u16, String, String, Vec<u8>) {
    let r = Request::builder().method(m).uri(format!("/api/v1{path}")).header(header::COOKIE, &t.cookie).header("x-keystead", "1").header(header::CONTENT_TYPE, "application/json").body(if b.is_null() { Body::empty() } else { Body::from(b.to_string()) }).unwrap();
    let r = t.router.clone().oneshot(r).await.unwrap(); let h = |k| r.headers().get(k).and_then(|v| v.to_str().ok()).unwrap_or_default().to_string(); let (s, ty, name) = (r.status().as_u16(), h(header::CONTENT_TYPE), h(header::CONTENT_DISPOSITION)); (s, ty, name, axum::body::to_bytes(r.into_body(), usize::MAX).await.unwrap().to_vec())
}
async fn file(t: &T, b: Value) -> Vec<u8> { let (s, _, _, v) = raw(t, Method::POST, "/exports", b.clone()).await; assert_eq!(s, 200, "{b}: {}", String::from_utf8_lossy(&v)); if let Ok(dir) = std::env::var("PICTURES") { std::fs::write(format!("{dir}/{}-{}.{}", b["what"].as_str().unwrap(), b["orientation"].as_str().unwrap_or("x"), if v.starts_with(b"PK") && b["format"] == "csv" { "zip" } else { b["format"].as_str().unwrap() }), &v).unwrap(); } v }
fn unzip(b: &[u8]) -> Vec<(String, String)> { let mut z = zip::ZipArchive::new(std::io::Cursor::new(b)).unwrap(); (0..z.len()).map(|i| { let mut f = z.by_index(i).unwrap(); let mut s = String::new(); f.read_to_string(&mut s).unwrap(); (f.name().unwrap().to_string(), s) }).collect() }

/// A page with charts, a list, notes and something no file can show.
async fn page(t: &T) -> (Value, Value, Value) {
    let (a, b) = (t.company("Harbour & Sons").await, t.company("=Initech").await); for (n, c, v, d) in [("One", &a, 1200.5, "2026-03-02"), ("Two", &a, 300.0, "2026-04-20"), ("Three", &b, 2000.0, "2026-04-20")] { t.post("/r/deals", json!({"name": n, "value": v, "company_id": c["id"], "expected_close": d, "source": "Web"})).await; }
    let q = |m: &str, g: &[&str]| json!({"query": {"source": "deals", "measure": m, "group_by": g}});
    let d = t.post("/dashboards/build", json!({"name": "Sales / Q2", "description": "How we are doing", "filters": [{"key": "client", "kind": "record", "of": "companies", "label": "Client"}, {"key": "from", "kind": "choice", "source": "deals", "field": "source", "label": "Source"}], "widgets": [
        {"type": "number", "title": "Value", "settings": q("sum:value", &[]), "w": 4, "h": 2}, {"type": "bar", "title": "By client", "settings": q("sum:value", &["company_id"]), "w": 8, "h": 4}, {"type": "line", "title": "By month", "settings": q("sum:value", &["expected_close:month"]), "w": 6, "h": 4}, {"type": "pivot", "title": "Both", "settings": q("sum:value", &["company_id", "expected_close:month"]), "w": 6, "h": 4},
        {"type": "list", "title": "Deals", "settings": {"source": "deals", "columns": ["name", "value", "expected_close"]}, "w": 12, "h": 4}, {"type": "text", "settings": {"text": "# Notes\nAsk =Initech about May."}, "w": 6, "h": 3}, {"type": "embed", "title": "Map", "settings": {"url": "https://example.com"}, "w": 6, "h": 3}]})).await; (d, a, b)
}

#[tokio::test]
async fn a_dashboard_becomes_every_kind_of_file() {
    let t = boot().await; let (d, a, _) = page(&t).await; let ask = |f: &str, more: Value| { let mut b = json!({"what": "dashboard", "id": d["id"], "format": f}); for (k, v) in more.as_object().unwrap() { b[k] = v.clone(); } b };
    for o in ["auto", "portrait", "landscape"] { let v = file(&t, ask("pdf", json!({"orientation": o}))).await; assert!(v.starts_with(b"%PDF") && v.len() > 5_000); }
    let (_, ty, name, _) = raw(&t, Method::POST, "/exports", ask("pdf", json!({}))).await; assert_eq!(ty, "application/pdf"); assert!(name.starts_with("attachment") && name.contains("Sales Q2 ") && !name.contains('/'), "{name}");
    let svg = String::from_utf8(file(&t, ask("svg", json!({"filters": {"client": [a["id"]], "from": ["Web"]}}))).await).unwrap(); for w in ["Sales / Q2", "Client: Harbour &amp; Sons", "Source: Web", "By client", "$1.5K", "Mar 26", "Notes", "Another web page"] { assert!(svg.contains(w), "{w} is missing"); } assert!(!svg.contains("Three") && !svg.contains("https://example.com"));
    let png = file(&t, ask("png", json!({"theme": "dark"}))).await; assert!(png.starts_with(b"\x89PNG"));
    let x = unzip(&file(&t, ask("xlsx", json!({}))).await); let of = |n: &str| x.iter().find(|f| f.0.ends_with(n)).unwrap_or_else(|| panic!("{n}")).1.clone(); let book = of("workbook.xml"); for n in ["Value", "By client", "By month", "Both", "Deals", "Filters"] { assert!(book.contains(&format!("name=\"{n}\"")), "{n}: {book}"); }
    assert!(of("sheet2.xml").contains("<v>1500.5</v>")); assert!(!x.iter().any(|f| f.1.contains("<f>")), "a formula got in"); assert!(of("sheet5.xml").contains("<v>46083</v>"), "a date is no date: {}", of("sheet5.xml")); assert!(of("sharedStrings.xml").contains("Harbour &amp; Sons"));
    let c = unzip(&file(&t, ask("csv", json!({}))).await); let by = &c.iter().find(|f| f.0 == "By client.csv").unwrap().1; assert!(by.contains("'=Initech,2000") && by.contains("Harbour & Sons,1500.5"), "{by}"); assert!(c.iter().any(|f| f.0 == "Filters.csv"));
    let w = d["definition"]["widgets"][1]["id"].clone(); let one = unzip(&file(&t, ask("csv", json!({"widgets": [w]}))).await); assert_eq!(one.len(), 2);
    for (b, says) in [(ask("doc", json!({})), "pdf"), (json!({"what": "x"}), "dashboard"), (json!({"what": "dashboard"}), "which"), (ask("pdf", json!({"widgets": [t.org]})), "None of these")] { let v = t.fails(Method::POST, "/exports", b, 422).await; assert!(v["error"]["message"].as_str().unwrap().contains(says), "{v}"); }
    let log = t.get("/org/audit-log").await; let e = log["data"].as_array().unwrap().iter().find(|e| e["action"] == "exported").unwrap_or_else(|| panic!("{log}")); assert_eq!(e["object_type"], "dashboard"); assert!(!e.to_string().contains("Harbour"), "names of clients stay out of the log");
}

#[tokio::test]
async fn a_report_can_be_saved_or_not() {
    let t = boot().await; page(&t).await; let set = json!({"query": {"source": "deals", "measure": {"agg": "sum", "field": "value"}, "group_by": [{"field": "company_id"}]}, "look": {"columns": [{"key": "company_id", "label": "Customer"}], "title": "Our own title"}});
    let r = t.post("/r/saved_reports", json!({"name": "By customer", "type": "bar", "settings": set})).await; let svg = String::from_utf8(file(&t, json!({"what": "report", "id": id(&r), "format": "svg"})).await).unwrap(); assert!(svg.contains("Our own title") && svg.contains("Harbour"));
    let c = String::from_utf8(file(&t, json!({"what": "draft", "type": "bar", "settings": set, "format": "csv"})).await).unwrap(); assert!(c.starts_with("\u{feff}Customer,"), "{c}"); assert!(file(&t, json!({"what": "draft", "name": "Mine", "type": "bar", "settings": set, "format": "pdf"})).await.starts_with(b"%PDF"));
    // Every ready-made report leaves by this same way, also those added later.
    let c = t.company("Ready").await; t.post("/r/projects", json!({"name": "Built", "company_id": c["id"], "status": "active", "budget_amount": 1000})).await; let l = t.get("/reports").await; let l: Vec<String> = l.as_array().or(l["data"].as_array()).unwrap().iter().map(|r| r["name"].as_str().unwrap().to_string()).collect(); assert!(l.iter().any(|n| n == "expected"));
    for n in l { let ask = |f: &str| json!({"what": "draft", "name": n, "type": "report", "settings": {"report": {"name": n}}, "format": f}); assert!(file(&t, ask("xlsx")).await.starts_with(b"PK"), "{n}"); if n == "expected" { assert!(file(&t, ask("pdf")).await.starts_with(b"%PDF")); } }
    t.fails(Method::POST, "/exports", json!({"what": "draft", "type": "bar", "settings": {"query": {"source": "deals"}, "look": {"palete": 1}}}), 422).await; t.fails(Method::POST, "/exports", json!({"what": "draft", "type": "nope", "settings": {}}), 422).await;
}

#[tokio::test]
async fn a_link_opens_for_one_person_and_a_while() {
    let t = boot().await; let (d, ..) = page(&t).await; let ann = t.member("ann", "admin", &[]).await; let ask = json!({"what": "dashboard", "id": d["id"], "format": "xlsx", "as": "link"});
    let (s, _, _, b) = raw(&t, Method::POST, "/exports", ask.clone()).await; assert_eq!(s, 201); let l: Value = serde_json::from_slice(&b).unwrap(); let path = l["url"].as_str().unwrap().split("/api/v1").nth(1).unwrap().to_string();
    let (s, ty, _, v) = raw(&t, Method::GET, &path, Value::Null).await; assert_eq!((s, v.starts_with(b"PK")), (200, true)); assert!(ty.contains("spreadsheet"));
    assert_eq!(raw(&ann, Method::GET, &path, Value::Null).await.0, 404, "somebody else opened it"); assert_eq!(raw(&t, Method::GET, path.split('?').next().unwrap(), Value::Null).await.0, 404); assert_eq!(raw(&t, Method::GET, &format!("{}x", path), Value::Null).await.0, 404);
    t.sql("update export_files set expires_at = now() - interval '1 second'").await; assert_eq!(raw(&t, Method::GET, &path, Value::Null).await.0, 404); keystead_server::security::run_due(&t.app).await.unwrap(); let left: i64 = sqlx::query_scalar("select count(*) from export_files").fetch_one(&mut *t.system().await.c).await.unwrap(); assert_eq!(left, 0);
    let v = t.post("/exports", json!({"what": "dashboard", "id": d["id"], "format": "svg", "as": "base64"})).await; assert!(v["base64"].as_str().unwrap().len() > 100);
}

#[tokio::test]
async fn a_file_holds_what_its_reader_may_see() {
    let t = boot().await; let (d, a, _) = page(&t).await; t.patch(&format!("/r/dashboards/{}", id(&d)), json!({"visibility": "main"})).await;
    // Somebody without access to sales gets the page without its figures, and no names through the filter.
    let bob = t.member("bob", "custom", &["work:write"]).await; let b = json!({"what": "dashboard", "id": d["id"], "format": "svg", "filters": {"client": [a["id"]]}}); let (s, _, _, v) = raw(&bob, Method::POST, "/exports", b).await; assert_eq!(s, 200); let v = String::from_utf8(v).unwrap(); assert!(!v.contains("Harbour") && !v.contains("1.5K") && !v.leaks("1500"), "a figure got out");
    t.patch(&format!("/r/dashboards/{}", id(&d)), json!({"visibility": "private"})).await; assert_eq!(raw(&bob, Method::POST, "/exports", json!({"what": "dashboard", "id": d["id"]})).await.0, 404);
    t.patch("/org/security", json!({"exports": "admins"})).await; let r = raw(&bob, Method::POST, "/exports", json!({"what": "draft", "type": "text", "settings": {"text": "Hi"}})).await; assert_eq!(r.0, 403, "{}", String::from_utf8_lossy(&r.3));
}

/// What waits in the outbox: to whom, the words, and the file that goes with it.
async fn outbox(t: &T) -> Vec<(String, String, Option<String>, Option<Vec<u8>>)> { sqlx::query_as("select o.to_email, o.body_text, e.name, e.body from email_outbox o left join export_files e on e.id = o.file_ids[1] order by o.to_email").fetch_all(&mut *t.system().await.c).await.unwrap() }
#[tokio::test]
async fn a_dashboard_goes_out_by_mail_with_each_readers_own_figures() {
    let t = boot().await; let (d, a, _) = page(&t).await; t.patch(&format!("/r/dashboards/{}", id(&d)), json!({"visibility": "main"})).await; let (ann, bob) = (t.member("ann", "manager", &[]).await, t.member("bob", "custom", &["work:write"]).await); let at = format!("/dashboards/{}/schedules", id(&d));
    let plan = json!({"every": "week", "weekday": 1, "hour": 6, "format": "xlsx", "filters": {"client": [a["id"]]}, "recipients": [t.user, bob.user], "outside": ["Client@Else.example"], "note": "Good morning"});
    let s = t.post(&at, plan.clone()).await; assert_eq!(s["outside"], json!(["client@else.example"])); assert!(s["next_at"].is_string());
    for (k, v, says) in [("every", json!("hour"), "day, week"), ("recipients", json!([t.org]), "in your team"), ("outside", json!(["nobody"]), "isn’t an email"), ("outside", json!(["ann@example.com"]), "has an account"), ("hour", json!(24), "hour")] { let mut b = plan.clone(); b[k] = v; let e = t.fails(Method::POST, &at, b, 422).await; assert!(e["error"]["message"].as_str().unwrap().contains(says), "{e}"); }
    // Whoever may only look can have it sent to people inside, and sees only their own schedules.
    let mut own = plan.clone(); own["outside"] = json!([]); own["recipients"] = json!([ann.user]); ann.post(&at, own).await; let mut out = plan.clone(); out["recipients"] = json!([]); assert_eq!(bob.req(Method::POST, &at, out).await.0, 403); assert_eq!(ann.get(&at).await["data"].as_array().unwrap().len(), 1 + (ann.get(&format!("/dashboards/{}/access", id(&d))).await["mine"] == "share") as usize); assert_eq!(t.get(&at).await["data"].as_array().unwrap().len(), 2);
    let run = || async { t.sql("update dashboard_schedules set next_at = now() - interval '1 minute'").await; keystead_server::insight::schedules::run_due(&t.app).await.unwrap() };
    assert_eq!(run().await, 4); assert_eq!(keystead_server::insight::schedules::run_due(&t.app).await.unwrap(), 0, "it goes out once"); let m = outbox(&t).await; assert_eq!(m.len(), 4, "{:?}", m.iter().map(|m| &m.0).collect::<Vec<_>>());
    let has = |to: &str, what: &str| { let m = m.iter().find(|m| m.0 == to).unwrap_or_else(|| panic!("{to}")); unzip(m.3.as_ref().unwrap()).iter().any(|f| f.1.contains(what)) }; assert!(has("client@else.example", "1500.5") && !has("bob@example.com", "1500.5") && !has("bob@example.com", "Harbour"), "figures by rights"); assert!(!has("client@else.example", "Three"), "the filter was lost");
    let c = m.iter().find(|m| m.0.starts_with("client")).unwrap(); assert!(c.1.contains("Good morning") && c.1.contains("Client: Harbour & Sons") && c.1.contains("set this up for you") && !c.1.contains("/dashboards/"), "{}", c.1);
    // The way out for someone without an account.
    let link = c.1.split("/unsubscribe/").nth(1).unwrap().split_whitespace().next().unwrap(); let i = t.get(&format!("/public/unsubscribe/{link}")).await; assert_eq!((i["outside"].as_bool(), i["source"].as_str()), (Some(true), Some("Sales / Q2"))); t.post(&format!("/public/unsubscribe/{link}"), json!({})).await; let l = t.get(&at).await; assert!(l["data"].as_array().unwrap().iter().all(|s| s["outside"] == json!([])));
    // Rights that went away count at the next run.
    t.put(&format!("/dashboard-schedules/{}", id(&s)), json!({"every": "day", "recipients": [], "outside": ["client@else.example"]})).await; t.patch("/org/security", json!({"links": "nobody"})).await; t.sql("delete from email_outbox").await; run().await; assert!(outbox(&t).await.iter().all(|m| !m.0.starts_with("client"))); let l = t.get(&at).await; let x = l["data"].as_array().unwrap().iter().find(|x| x["id"] == s["id"]).unwrap(); assert_eq!(x["enabled"], false); assert!(x["last_result"].as_str().unwrap().contains("taken off"));
    t.del(&format!("/dashboard-schedules/{}", id(&s))).await; assert_eq!(t.get(&at).await["data"].as_array().unwrap().len(), 1);
    // A saved report can carry its file too.
    let r = t.post("/r/saved_reports", json!({"name": "Mine", "type": "bar", "attach": "pdf", "settings": {"query": {"source": "deals", "measure": {"agg": "count"}, "group_by": [{"field": "company_id"}]}}})).await; t.sql("delete from email_outbox").await; t.post(&format!("/saved_reports/{}/send", id(&r)), json!({})).await; let m = outbox(&t).await; assert!(m[0].3.as_ref().unwrap().starts_with(b"%PDF"));
}

#[tokio::test]
async fn a_table_goes_out_as_it_was_narrowed_and_visitors_get_no_more() {
    let t = boot().await; let (a, b) = (t.company("Harbour").await, t.company("Secret client").await); for (n, c, v) in [("One", &a, 1200), ("Two", &a, 300), ("Three", &b, 2000)] { t.post("/r/deals", json!({"name": n, "value": v, "company_id": c["id"], "source": "Web"})).await; }
    t.patch("/org", json!({"settings": {"brand_palettes": [{"key": "house", "name": "House", "colors": ["#0b5d8a", "#ffd400"]}]}})).await; let (s, e) = t.req(Method::PATCH, "/org", json!({"settings": {"brand_palettes": [{"key": "house", "name": "House", "colors": ["red"]}]}})).await; assert!(s == 422 && e["error"]["message"].as_str().unwrap().contains("#rrggbb"), "{e}");
    let q = |g: &str| json!({"source": "deals", "measure": "sum:value", "group_by": [g]});
    let d = t.post("/dashboards/build", json!({"name": "Views", "look": {"palette": "brand:house"}, "widgets": [{"type": "table", "title": "Clients", "settings": {"query": q("company_id"), "look": {"table": {"filters": {"company_id": {"any": ["Harbour"]}}}}}, "w": 6, "h": 4}, {"type": "bar", "title": "Bars", "settings": {"query": q("source")}, "w": 6, "h": 4}, {"type": "list", "title": "Deals", "settings": {"source": "deals", "columns": ["name", "value"], "look": {"table": {"hide": ["value"], "q": "t"}}}, "w": 12, "h": 4}]})).await; let d = json!({"id": d["id"], "widgets": t.get(&format!("/dashboards/{}/definition", id(&d))).await["widgets"]});
    // What was kept with the table counts in a file, and what the person has on screen counts more.
    let (table, list) = (id(&d["widgets"][0]).to_string(), id(&d["widgets"][2]).to_string()); let ask = |f: Value| json!({"what": "dashboard", "id": d["id"], "format": "csv", "filters": f}); let get = async |f: Value| -> String { let z = unzip(&file(&t, ask(f)).await); z.into_iter().map(|x| format!("{}:{}\n", x.0, x.1)).collect() };
    let v = get(json!({})).await; assert!(v.contains("Harbour") && !v.contains("Secret client") && v.contains("Two") && v.contains("Three") && !v.contains("One"), "{v}"); let v = get(json!({"tables": {(&table): {}, (&list): {"sort": ["-value"], "filters": {"value": {"from": 1000}}}}})).await; assert!(v.contains("Secret client") && v.contains("One") && !v.contains("Two"), "{v}"); assert!(v.find("Three").unwrap() < v.find("One").unwrap());
    let (s, _, _, e) = raw(&t, Method::POST, "/exports", ask(json!({"tables": {(&table): {"sorted": []}}}))).await; assert!(s == 422 && String::from_utf8_lossy(&e).contains("sort"), "{s}");
    let svg = String::from_utf8(file(&t, json!({"what": "dashboard", "id": d["id"], "format": "svg"})).await).unwrap(); assert!(svg.contains("#0b5d8a"), "the house colour is used");
    // Somebody outside learns nothing of rows, columns or colours that were left out.
    let l = t.post("/share-links", json!({"object_type": "dashboard", "object_id": d["id"]})).await; let v = t.post(&format!("/public/share/{}", l["token"].as_str().unwrap()), json!({})).await; let text = v.to_string(); assert!(!text.contains("Secret client") && !text.contains("brand:") && text.contains("#0b5d8a") && text.contains("Harbour"), "{text}"); assert!(!v["object"]["widgets"][2]["data"].to_string().leaks("300"), "a hidden column stays inside: {}", v["object"]["widgets"][2]["data"]);
    let c = t.get("/dashboards/catalog").await; assert_eq!(c["brand_palettes"][0]["palette"], "brand:house");
    t.put("/charts/palettes", json!({"palettes": [{"key": "house", "name": "House", "colors": ["#7a1fa2"]}]})).await; let svg = String::from_utf8(file(&t, json!({"what": "dashboard", "id": d["id"], "format": "svg"})).await).unwrap(); assert!(svg.contains("#7a1fa2"), "charts follow the palette"); assert_eq!(t.member("Meg", "manager", &[]).await.req(Method::PUT, "/charts/palettes", json!({"palettes": []})).await.0, 403);
}
