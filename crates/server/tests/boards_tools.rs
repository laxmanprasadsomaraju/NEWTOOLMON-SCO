//! Timelines, sprints, exports, files, forms, search and my work.
mod common;
use axum::{body::Body, http::{Method, Request}};
use chrono::{Days, Utc};
use common::{T, boot};
use serde_json::{Value, json};
use tower::ServiceExt;

fn s(v: &Value) -> &str { v.as_str().unwrap() }
async fn board(t: &T, body: Value) -> String { s(&t.post("/boards", body).await["id"]).to_string() }
async fn item(t: &T, b: &str, name: &str, cells: Value) -> Value { t.post(&format!("/boards/{b}/items"), json!({"name": name, "cells": cells})).await }
struct Raw { status: u16, headers: axum::http::HeaderMap, body: Vec<u8> }
async fn raw(t: &T, m: Method, p: &str, kind: &str, body: Vec<u8>, signed: bool) -> Raw {
    let mut r = Request::builder().method(m).uri(format!("/api/v1{p}")); if signed { r = r.header("cookie", &t.cookie).header("x-keystead", "1"); }
    if !kind.is_empty() { r = r.header("content-type", kind); }
    let res = t.router.clone().oneshot(r.body(Body::from(body)).unwrap()).await.unwrap(); Raw { status: res.status().as_u16(), headers: res.headers().clone(), body: axum::body::to_bytes(res.into_body(), 1 << 28).await.unwrap().to_vec() }
}
const FORM: &str = "multipart/form-data; boundary=XX";
fn parts(l: &[(&str, Option<&str>, &str)]) -> Vec<u8> { let mut o = String::new(); for (k, f, v) in l { o += &format!("--XX\r\ncontent-disposition: form-data; name=\"{k}\"{}\r\n\r\n{v}\r\n", f.map(|f| format!("; filename=\"{f}\"")).unwrap_or_default()); } (o + "--XX--\r\n").into_bytes() }
fn js(r: &Raw) -> Value { serde_json::from_slice(&r.body).unwrap_or(Value::Null) }

#[tokio::test]
async fn dates_shift_along_dependencies() {
    let t = boot().await; let b = board(&t, json!({"name": "P", "template": "blank"})).await; t.post(&format!("/boards/{b}/groups"), json!({"name": "G"})).await; for (n, k) in [("When", "timeline"), ("After", "dependency")] { t.post(&format!("/boards/{b}/columns"), json!({"name": n, "type": k})).await; }
    t.patch(&format!("/boards/{b}"), json!({"settings": {"dependency_mode": "flexible"}})).await;
    let a = item(&t, &b, "a", json!({"when": {"start": "2026-03-02", "end": "2026-03-04"}})).await; let c = item(&t, &b, "c", json!({"when": {"start": "2026-03-05", "end": "2026-03-06"}, "after": [{"id": a["id"]}]})).await; let d = item(&t, &b, "d", json!({"when": {"start": "2026-03-02", "end": "2026-03-02"}})).await;
    let ap = format!("/items/{}", s(&a["id"])); let cp = format!("/items/{}", s(&c["id"]));
    t.patch(&ap, json!({"cells": {"when": {"start": "2026-03-02", "end": "2026-03-10"}}})).await; assert_eq!(t.get(&cp).await["cells"]["when"], json!({"start": "2026-03-11", "end": "2026-03-12"}));
    let (st, v) = t.req(Method::PATCH, &ap, json!({"cells": {"after": [{"id": c["id"]}]}})).await; assert_eq!((st.as_u16(), v["error"]["field"].as_str()), (422, Some("after")));
    let sc = t.get(&format!("/boards/{b}/schedule")).await; let of = |i: &Value| sc["items"].as_array().unwrap().iter().find(|x| x["id"] == i["id"]).unwrap().clone(); assert_eq!(of(&a)["critical"], true); assert_eq!(of(&d)["critical"], false); assert_eq!(sc["edges"][0], json!({"from": a["id"], "to": c["id"], "type": "FS", "lag": 0}));
    let bl = t.post(&format!("/boards/{b}/baselines"), json!({"name": "v1"})).await; assert_eq!(bl["snapshot"]["items"].as_array().unwrap().len(), 3); assert_eq!(t.get(&format!("/boards/{b}/baselines")).await["total"], 1);
}
#[tokio::test]
async fn a_sprint_from_start_to_finish() {
    let t = boot().await; let b = board(&t, json!({"name": "Dev", "template": "sprint", "with_items": false})).await; let mut i = vec![]; for (n, p) in [("a", 5), ("b", 3), ("c", 2)] { i.push(item(&t, &b, n, json!({"story_points": p, "status": "ready"})).await["id"].clone()); }
    let sp = t.post("/r/sprints", json!({"name": "S1", "board_id": b})).await; let s2 = t.post("/r/sprints", json!({"name": "S2", "board_id": b})).await; let p = format!("/sprints/{}", s(&sp["id"]));
    t.put(&format!("{p}/items"), json!({"add": i})).await; assert_eq!(t.post(&format!("{p}/start"), json!({})).await["stats"]["committed"], 10); assert_eq!(t.req(Method::POST, &format!("/sprints/{}/start", s(&s2["id"])), json!({})).await.0.as_u16(), 409);
    t.patch(&format!("/items/{}", s(&i[0])), json!({"cells": {"status": "in_progress"}})).await; t.patch(&format!("/items/{}", s(&i[0])), json!({"cells": {"status": "done"}})).await;
    let r = t.get(&format!("{p}/report")).await; assert_eq!(r["days"].as_array().unwrap().len(), 14); assert_eq!((r["days"][0]["remaining"].clone(), r["days"][0]["completed"].clone(), r["days"][0]["scope"].clone(), r["days"][13]["ideal"].clone()), (json!(5), json!(5), json!(10), json!(0)));
    let f = t.post(&format!("/boards/{b}/items/query"), json!({"filter": {"field": "sprint_id", "op": "eq", "value": sp["id"]}})).await; assert_eq!(f["total"], 3);
    let e = t.post(&format!("{p}/complete"), json!({"move_open_to": s2["id"]})).await; assert_eq!((e["state"].as_str(), &e["stats"]["completed"]), (Some("completed"), &json!(5))); let r = t.get(&format!("/sprints/{}/report", s(&s2["id"]))).await; assert_eq!(r["item_ids"].as_array().unwrap().len(), 2); assert_eq!(r["velocity"][0], json!({"id": sp["id"], "name": "S1", "committed": 10, "completed": 5}));
    let ts = t.get(&format!("/boards/{b}/reports/time-in-status")).await; assert!(ts["rows"].as_array().unwrap().iter().any(|r| r["status"] == "ready" && r["items"] == 3)); let cf = t.get(&format!("/boards/{b}/reports/cumulative-flow")).await; assert_eq!(cf["rows"].as_array().unwrap().last().unwrap()["done"], 1); let ct = t.get(&format!("/boards/{b}/reports/cycle-time")).await; assert_eq!(ct["rows"].as_array().unwrap().len(), 1); assert!(!ct["median"].is_null());
    let mut o = t.fork(); o.signup("x@example.com", "Rival").await; assert!(!o.req(Method::POST, "/r/sprints", json!({"name": "x", "board_id": b})).await.0.is_success());
}
#[tokio::test]
async fn exports_are_safe_to_open() {
    let t = boot().await; let b = board(&t, json!({"name": "Ex/port"})).await; t.post(&format!("/boards/{b}/columns"), json!({"name": "Amount", "type": "number"})).await; let i = item(&t, &b, "=HYPERLINK(\"http://x\")", json!({"amount": -5.5, "owner": [{"id": t.user, "kind": "user"}]})).await; t.post(&format!("/boards/{b}/items"), json!({"name": "kid, one", "parent_id": i["id"]})).await;
    let r = raw(&t, Method::GET, &format!("/boards/{b}/export?format=csv"), "", vec![], true).await; let c = String::from_utf8(r.body).unwrap(); let l: Vec<&str> = c.lines().collect();
    assert!(l[1].contains("\"'=HYPERLINK(\"\"http://x\"\")\""), "{c}"); assert!(l[1].contains(",-5.5") && l[1].contains("Owner")); assert!(l[2].contains("\"kid, one\"")); assert!(r.headers["content-disposition"].to_str().unwrap().contains("Ex_port.csv"));
    let x = raw(&t, Method::GET, &format!("/boards/{b}/export?format=xlsx"), "", vec![], true).await; assert_eq!(&x.body[..2], b"PK"); assert_eq!(t.get(&format!("/boards/{b}/export?format=json")).await["items"].as_array().unwrap().len(), 2); assert_eq!(raw(&t, Method::GET, &format!("/boards/{b}/export?format=exe"), "", vec![], true).await.status, 400);
}
#[tokio::test]
async fn files_upload_version_and_stay_private() {
    let t = boot().await; let b = board(&t, json!({"name": "F", "visibility": "private"})).await; t.post(&format!("/boards/{b}/columns"), json!({"name": "Docs", "type": "file"})).await; let i = item(&t, &b, "x", json!({})).await; let id = s(&i["id"]);
    let up = |name: &'static str, body: &'static str, extra: Vec<(&'static str, String)>| { let t = &t; async move { let mut l = vec![("object_type", None, "item"), ("object_id", None, id), ("column_key", None, "docs"), ("file", Some(name), body)]; l.extend(extra.iter().map(|(k, v)| (*k, None, v.as_str()))); let r = raw(t, Method::POST, "/files", FORM, parts(&l), true).await; assert_eq!(r.status, 201, "{}", js(&r)); js(&r) } };
    let h = up("../../evil.html", "<script>1</script>", vec![]).await; assert_eq!(h["name"], "evil.html"); assert!(h.get("storage_key").is_none());
    let r = raw(&t, Method::GET, &format!("/files/{}/content", s(&h["id"])), "", vec![], true).await; assert_eq!(r.body, b"<script>1</script>"); assert!(r.headers["content-disposition"].to_str().unwrap().starts_with("attachment")); assert!(r.headers["content-security-policy"].to_str().unwrap().contains("sandbox")); assert_eq!(r.headers["x-content-type-options"], "nosniff");
    let p = up("a.txt", "one", vec![]).await; let q = up("a.txt", "two", vec![("replaces_id", s(&p["id"]).into())]).await; assert_eq!(q["version"], 2); assert!(raw(&t, Method::GET, &format!("/files/{}/content", s(&q["id"])), "", vec![], true).await.headers["content-disposition"].to_str().unwrap().starts_with("inline"));
    let l = t.get(&format!("/files?board_id={b}")).await; assert_eq!(l["total"], 2); assert_eq!(l["data"][0]["versions"][0]["id"], p["id"]); assert_eq!(l["data"][0]["item_name"], "x"); assert_eq!(t.get(&format!("/files?object_type=item&object_id={id}")).await["total"], 2);
    assert_eq!(t.get(&format!("/items/{id}")).await["computed"]["docs"].as_array().unwrap().len(), 2);
    assert_eq!(t.patch(&format!("/files/{}", s(&q["id"])), json!({"approved": true, "annotations": [{"x": 1}]})).await["approved"], true);
    let mut o = t.fork(); o.signup("x@example.com", "Rival").await; assert_eq!(raw(&o, Method::GET, &format!("/files/{}/content", s(&q["id"])), "", vec![], true).await.status, 404); assert_eq!(raw(&t, Method::GET, &format!("/files/{}/content", s(&q["id"])), "", vec![], false).await.status, 401);
    t.del(&format!("/files/{}", s(&q["id"]))).await; assert_eq!(t.get(&format!("/files?board_id={b}")).await["total"], 1, "older versions go too");
}
#[tokio::test]
async fn large_uploads_pass_only_on_the_files_route() {
    let t = boot().await; let big = "x".repeat(11 * 1024 * 1024); let r = raw(&t, Method::POST, "/files", FORM, parts(&[("file", Some("big.bin"), &big)]), true).await; assert_eq!(r.status, 201); assert_eq!(js(&r)["size"], big.len());
    assert_eq!(raw(&t, Method::POST, "/boards", "application/json", format!("{{\"name\":\"{big}\"}}").into_bytes(), true).await.status, 413);
}
#[tokio::test]
async fn public_forms_show_and_accept_only_what_is_asked() {
    let t = boot().await; let b = board(&t, json!({"name": "Intake"})).await; for c in [json!({"name": "Email", "type": "email"}), json!({"name": "Budget", "type": "number", "view_restricted_to": [t.user]}), json!({"name": "Plan", "type": "dropdown", "settings": {"options": [{"id": "pro", "label": "Pro"}, {"id": "free", "label": "Free"}]}}), json!({"name": "Seats", "type": "number"}), json!({"name": "CV", "type": "file"})] { t.post(&format!("/boards/{b}/columns"), c).await; }
    let bad = t.req(Method::POST, &format!("/boards/{b}/forms"), json!({"title": "T", "settings": {"fields": [{"column": "budget"}]}})).await; assert_eq!(bad.0.as_u16(), 422); assert_eq!(t.req(Method::POST, &format!("/boards/{b}/forms"), json!({"title": "T", "settings": {"fields": [{"column": "owner"}]}})).await.0.as_u16(), 422);
    let f = t.post(&format!("/boards/{b}/forms"), json!({"title": "Join", "settings": {"success_message": "Thanks", "fields": [{"column": "email", "required": true}, {"column": "plan"}, {"column": "seats", "required": true, "show_if": {"field": "plan", "op": "eq", "value": "pro"}}, {"column": "cv"}]}})).await; let p = format!("/public/forms/{}", s(&f["token"]));
    let g = js(&raw(&t, Method::GET, &p, "", vec![], false).await); assert_eq!(g["org_name"], "Acme"); let k: Vec<&str> = g["columns"].as_array().unwrap().iter().map(|c| s(&c["key"])).collect(); assert_eq!(k, ["name", "email", "plan", "seats", "cv"]); assert!(!g.to_string().contains("udget")); assert!(!g.to_string().contains(&b));
    let send = |a: Value| { let (t, p) = (&t, &p); async move { let r = raw(t, Method::POST, p, "application/json", json!({"answers": a}).to_string().into_bytes(), false).await; (r.status, js(&r)) } };
    assert_eq!(send(json!({"name": "A"})).await.1["error"]["field"], "email"); assert_eq!(send(json!({"name": "A", "email": "a@b.co", "status": "done"})).await.0, 422); assert_eq!(send(json!({"name": "A", "email": "a@b.co", "plan": "pro"})).await.1["error"]["field"], "seats");
    assert_eq!(send(json!({"name": "Bot", "email": "a@b.co", "_hp": "x"})).await.0, 201); let ok = send(json!({"name": "Ann", "email": "ann@b.co", "plan": "free"})).await; assert_eq!((ok.0, ok.1["message"].as_str()), (201, Some("Thanks")));
    let r = raw(&t, Method::POST, &p, FORM, parts(&[("cv", Some("cv.pdf"), "%PDF"), ("answers", None, "{\"name\":\"Bo\",\"email\":\"bo@b.co\"}")]), false).await; assert_eq!(r.status, 201, "{}", js(&r));
    let q = t.post(&format!("/boards/{b}/items/query"), json!({})).await; assert_eq!(q["total"], 2); assert_eq!(q["data"][1]["computed"]["cv"][0]["name"], "cv.pdf"); assert_eq!(t.get(&format!("/boards/{b}/forms")).await["data"][0]["submissions"], 2);
    let mut c = keystead_server::ctx::Tx::all_orgs(&t.app.pool).await.unwrap(); let n: i64 = sqlx::query_scalar("select count(*) from events where source = 'form' and verb = 'created' and object_type = 'item'").fetch_one(&mut *c).await.unwrap(); assert_eq!(n, 2); drop(c);
    t.patch(&format!("/forms/{}", s(&f["id"])), json!({"active": false})).await; assert_eq!(raw(&t, Method::GET, &p, "", vec![], false).await.status, 404);
}
#[tokio::test]
async fn forms_slow_down_scripts() { let t = boot().await; let b = board(&t, json!({"name": "I"})).await; let f = t.post(&format!("/boards/{b}/forms"), json!({"title": "J"})).await; let p = format!("/public/forms/{}", s(&f["token"])); let mut last = 0; for _ in 0..125 { last = raw(&t, Method::POST, &p, "application/json", b"{}".to_vec(), false).await.status; } assert_eq!(last, 429); }
#[tokio::test]
async fn search_reaches_everything_the_caller_may_open() {
    let t = boot().await; let b = board(&t, json!({"name": "Falcon board", "visibility": "private"})).await; t.post(&format!("/boards/{b}/columns"), json!({"name": "Note", "type": "text"})).await; let i = item(&t, &b, "Launch Falcon", json!({})).await; item(&t, &b, "Other", json!({"note": "falcon inside"})).await;
    t.post("/r/companies", json!({"name": "Falcon Ltd"})).await; t.post("/r/contacts", json!({"first_name": "Fal", "last_name": "Con"})).await; t.post("/r/projects", json!({"name": "Falcon rollout"})).await; t.post("/r/docs", json!({"title": "Falcon notes"})).await;
    let r = t.get("/search?q=falcon").await; let k: Vec<&str> = r["results"].as_array().unwrap().iter().map(|x| s(&x["type"])).collect(); for w in ["item", "board", "company", "project", "doc"] { assert!(k.contains(&w), "{w}: {r}"); } assert_eq!(k.iter().filter(|x| **x == "item").count(), 2);
    assert_eq!(t.get("/search?q=fal%20con&types=contacts").await["results"].as_array().unwrap().len(), 1); assert_eq!(t.get(&format!("/search?q={}", s(&i["key"]))).await["results"][0]["id"], i["id"]); assert_eq!(t.get("/search?q=%25%25").await["results"], json!([]));
    let mut o = t.fork(); o.signup("x@example.com", "Rival").await; assert_eq!(o.get("/search?q=falcon").await["results"], json!([]));
}
#[tokio::test]
async fn my_work_sorts_into_days() {
    let t = boot().await; let b = board(&t, json!({"name": "W"})).await; let me = json!([{"id": t.user, "kind": "user"}]); let d = |n: i64| { let x = Utc::now().date_naive(); json!({"date": if n < 0 { x - Days::new(n.unsigned_abs()) } else { x + Days::new(n as u64) }}) };
    for (n, c) in [("late", json!({"owner": me, "due_date": d(-3)})), ("now", json!({"owner": me, "due_date": d(0)})), ("far", json!({"owner": me, "due_date": d(40)})), ("loose", json!({"owner": me})), ("finished", json!({"owner": me, "due_date": d(-3), "status": "done"})), ("theirs", json!({"due_date": d(0)}))] { item(&t, &b, n, c).await; }
    let r = t.get("/my-work").await; assert_eq!(r["total"], 4); for (k, n) in [("overdue", "late"), ("today", "now"), ("later", "far"), ("no_date", "loose")] { assert_eq!(r["buckets"][k][0]["name"], n, "{k}"); } assert_eq!(r["buckets"]["today"][0]["board_name"], "W"); assert_eq!(r["buckets"]["today"][0]["status"]["column"], "status");
}
/// Speed target from the design: 5,000 items in under 150 ms. Run with `--release -- --ignored`.
#[tokio::test] #[ignore = "timing; run in release"]
async fn five_thousand_items_are_quick() {
    let t = boot().await; let b = board(&t, json!({"name": "Big"})).await; for c in [json!({"name": "Points", "type": "number"}), json!({"name": "Twice", "type": "formula", "settings": {"expression": "{Points} * 2 + LEN({Name})"}}), json!({"name": "Spent", "type": "time_tracking"}), json!({"name": "Done", "type": "rollup", "settings": {"source_column": "status", "agg": "percent_done"}})] { t.post(&format!("/boards/{b}/columns"), c).await; }
    let mut c = keystead_server::ctx::Tx::all_orgs(&t.app.pool).await.unwrap(); sqlx::query("insert into items (org_id, board_id, group_id, name, seq, position, cells) select b.org_id, b.id, (select id from groups where board_id = b.id), 'Item ' || n, n, n, jsonb_build_object('points', n % 13, 'status', case when n % 3 = 0 then 'done' else 'to_do' end, 'due_date', jsonb_build_object('date', '2026-03-01')) from boards b, generate_series(1, 5000) n where b.id = $1").bind(uuid::Uuid::parse_str(&b).unwrap()).execute(&mut *c).await.unwrap(); c.commit().await.unwrap();
    for q in [json!({"limit": 5000}), json!({"limit": 5000, "filter": {"field": "twice", "op": "gt", "value": 0}, "sort": [{"field": "twice", "desc": true}]})] { let mut best = u128::MAX; for _ in 0..5 { let n = std::time::Instant::now(); let r = raw(&t, Method::POST, &format!("/boards/{b}/items/query"), "application/json", q.to_string().into_bytes(), true).await; best = best.min(n.elapsed().as_millis()); assert_eq!(js(&r)["data"].as_array().unwrap().len(), 5000); } println!("{best} ms"); assert!(best < 150, "{best} ms"); }
}
