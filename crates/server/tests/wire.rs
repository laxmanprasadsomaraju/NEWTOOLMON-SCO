//! The outside of the API: formats in and out, forgiving input, paging, syncing, versions and repeats.
mod common; mod kit;
use axum::{body::Body, http::{HeaderMap, Method, Request, StatusCode}};
use common::{T, boot, enc};
use serde_json::{Value, json};
use tower::ServiceExt;

async fn send(t: &T, m: Method, path: &str, head: &[(&str, &str)], body: &str) -> (StatusCode, HeaderMap, String) {
    let mut r = Request::builder().method(m).uri(format!("/api/v1{path}")).header("cookie", &t.cookie).header("x-keystead", "1");
    for (k, v) in head { r = r.header(*k, *v); }
    let res = t.router.clone().oneshot(r.body(Body::from(body.to_string())).unwrap()).await.unwrap();
    let (s, h) = (res.status(), res.headers().clone());
    (s, h, String::from_utf8_lossy(&axum::body::to_bytes(res.into_body(), 1 << 26).await.unwrap()).into_owned())
}
fn js(s: &str) -> Value { serde_json::from_str(s).unwrap_or_else(|e| panic!("{e}: {s}")) }
fn id(v: &Value) -> String { v["id"].as_str().unwrap_or_else(|| panic!("no id: {v}")).into() }
async fn refused(t: &T, path: &str, b: Value, at: &str, says: &str) { let (s, v) = t.req(Method::POST, path, b).await; assert_eq!((s, v["error"]["field"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some(at)), "{v}"); let m = v["error"]["message"].as_str().unwrap(); assert!(m.contains(says), "{m}"); }

#[tokio::test]
async fn one_list_in_every_format() {
    let t = boot().await;
    t.post("/r/companies", json!({"name": "Acme, Inc", "tags": ["a", "b"], "owner_id": t.user})).await; t.post("/r/companies", json!({"name": "=cmd()", "payment_terms_days": 14})).await;
    let (_, h, c) = send(&t, Method::GET, "/r/companies?format=csv", &[], "").await;
    assert!(h["content-type"].to_str().unwrap().starts_with("text/csv")); assert_eq!(h["x-total-count"], "2");
    let mut r = csv::Reader::from_reader(c.as_bytes()); let head = r.headers().unwrap().clone(); let rows: Vec<_> = r.records().map(Result::unwrap).collect(); let at = |n: &str| head.iter().position(|h| h == n).unwrap_or_else(|| panic!("{n} in {head:?}"));
    let acme = rows.iter().find(|r| &r[at("name")] == "Acme, Inc").unwrap(); assert_eq!((&acme[at("tags")], &acme[at("owner_id.label")]), ("a; b", "Owner")); assert!(rows.iter().any(|r| &r[at("name")] == "'=cmd()"));
    let (_, h, n) = send(&t, Method::GET, "/r/companies", &[("accept", "application/x-ndjson")], "").await; assert_eq!(h["content-type"], "application/x-ndjson"); assert_eq!(n.lines().map(js).count(), 2);
    let (_, _, x) = send(&t, Method::GET, "/r/companies", &[("accept", "application/xml")], "").await; assert!(x.starts_with("<?xml") && x.contains("<name>Acme, Inc</name>"), "{x}");
    let (_, h, x) = send(&t, Method::GET, "/r/companies?format=xlsx", &[], "").await; assert!(x.starts_with("PK") && h["content-type"].to_str().unwrap().contains("spreadsheetml"));
    // Whoever asks for nothing special gets what they always got.
    for a in ["*/*", "text/html,application/xml;q=0.9,*/*;q=0.8", "text/plain"] { let (_, h, b) = send(&t, Method::GET, "/r/companies", &[("accept", a)], "").await; assert_eq!(h["content-type"], "application/json", "{a}"); assert_eq!(js(&b)["total"], 2); }
    let (s, _, b) = send(&t, Method::GET, "/r/companies?format=yaml", &[], "").await; assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY); assert!(b.contains("ndjson"));
    let (_, _, q) = send(&t, Method::POST, "/query?format=csv", &[("content-type", "application/json")], &json!({"source": "companies", "measure": {"agg": "count"}}).to_string()).await; assert!(!q.starts_with('{') && q.contains('2'), "{q}");
    // Errors keep their one shape in every format.
    let (s, _, b) = send(&t, Method::GET, "/r/nope?format=csv", &[], "").await; assert_eq!((s, js(&b)["error"]["code"].as_str()), (StatusCode::NOT_FOUND, Some("not_found")));
}

#[tokio::test]
async fn an_export_rule_covers_every_way_to_get_a_file() {
    let t = boot().await; let m = kit::join(&t, "m@example.com", "member").await; t.post("/r/companies", json!({"name": "A"})).await;
    let (s, v) = t.req(Method::PATCH, "/org/security", json!({"exports": "admins"})).await;
    if !s.is_success() { panic!("policy route: {s} {v}"); }
    let (s, _, _) = send(&m, Method::GET, "/r/companies?format=csv", &[], "").await; assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _, _) = send(&m, Method::GET, "/r/companies", &[], "").await; assert_eq!(s, StatusCode::OK);
}

#[tokio::test]
async fn records_are_read_the_way_people_have_them() {
    let t = boot().await; let sam = kit::join(&t, "sam@example.com", "member").await;
    let acme = t.post("/r/companies", json!({"name": "Acme", "VAT number": "DE1", "paymentTermsDays": "30", "Owner": "sam@example.com", "creditLimit": "1.234,50", "kind": "Client", "Tags": "a, b"})).await;
    assert_eq!((&acme["vat_number"], &acme["payment_terms_days"], &acme["owner_id"], &json!(acme["credit_limit"].as_f64()), &acme["kind"], &acme["tags"]), (&json!("DE1"), &json!(30), &json!(sam.user), &json!(1234.5), &json!("client"), &json!(["a", "b"])));
    let p = t.post("/r/projects", json!({"name": "Site", "company": "acme", "Start date": "31/01/2026", "due_date": "3 Mar 2026", "manager": "me"})).await;
    assert_eq!((&p["company_id"], &p["start_date"], &p["due_date"], &p["manager_id"]), (&acme["id"], &json!("2026-01-31"), &json!("2026-03-03"), &json!(t.user)));
    let e = t.post("/r/time_entries", json!({"project": p["number"], "date": "2026-02-01", "minutes": "90", "billable": "yes"})).await; assert_eq!((&e["project_id"], &e["minutes"], &e["billable"]), (&p["id"], &json!(90), &json!(true)));
    // Two readings: refused, and the message says what settles it.
    refused(&t, "/r/projects", json!({"name": "X", "start_date": "03/04/2026"}), "start_date", "2026-04-03 or 2026-03-04").await;
    refused(&t, "/r/companies", json!({"name": "X", "credit_limit": "1,234"}), "credit_limit", "1234 or 1.234").await;
    refused(&t, "/r/companies", json!({"name": "X", "credit_limit": "$5"}), "credit_limit", "currency").await;
    assert_eq!(t.post("/r/projects?date_order=mdy", json!({"name": "X", "start_date": "03/04/2026"})).await["start_date"], "2026-03-04");
    assert_eq!(t.post("/r/companies?decimal=,", json!({"name": "Y", "credit_limit": "1.234"})).await["credit_limit"].as_f64(), Some(1234.0));
    t.post("/r/companies", json!({"name": "acme"})).await;
    // Written exactly the same settles it; written like neither does not.
    assert_eq!(t.post("/r/projects", json!({"name": "X", "company": "Acme"})).await["company_id"], acme["id"]);
    refused(&t, "/r/projects", json!({"name": "X", "company": "ACME"}), "company_id", "could be").await;
    refused(&t, "/r/projects", json!({"name": "X", "company": "Nobody Ltd"}), "company_id", "the exact name").await;
    refused(&t, "/r/companies", json!({"name": "X", "owner": "a", "owner_id": t.user}), "owner", "same field").await;
    refused(&t, "/r/companies", json!({"name": "X", "kind": "friend"}), "kind", "must be one of").await;
    refused(&t, "/r/projects", json!({"name": "X", "start_date": "31/02/2026"}), "start_date", "not a date").await;
    // A wall-clock time is the organisation's own.
    t.patch("/org", json!({"timezone": "Europe/Berlin"})).await;
    let e = t.post("/r/time_entries", json!({"started_at": "2026-07-01 09:00", "ended_at": "2026-07-01T08:30:00Z"})).await; assert_eq!(e["minutes"], 90);
    // Someone else's private data can't be named into view.
    let g = kit::join(&t, "g@example.com", "guest").await; let (s, v) = g.req(Method::POST, "/r/projects", json!({"name": "X", "company": "Nobody"})).await; assert!(s.is_client_error(), "{v}");
}

#[tokio::test]
async fn custom_fields_by_name_and_label() {
    let t = boot().await;
    t.post("/r/custom_fields", json!({"resource": "companies", "key": "tier", "name": "Service tier", "type": "select", "settings": {"options": [{"id": "g", "label": "Gold"}, {"id": "s", "label": "Silver"}]}})).await;
    t.post("/r/custom_fields", json!({"resource": "companies", "key": "since", "name": "Client since", "type": "date"})).await;
    let c = t.post("/r/companies", json!({"name": "A", "Service tier": "gold", "custom": {"since": "31.12.2020"}})).await; assert_eq!(c["custom"], json!({"tier": "g", "since": "2020-12-31"}));
    let (s, _, b) = send(&t, Method::POST, "/r/companies", &[("content-type", "application/x-www-form-urlencoded")], "name=Form+Ltd&custom[tier]=Silver&tags=x&tags=y&payment_terms_days=&phone=%2B49+30").await;
    assert_eq!(s, StatusCode::CREATED, "{b}"); let v = js(&b); assert_eq!((&v["custom"], &v["tags"], &v["phone"]), (&json!({"tier": "s"}), &json!(["x", "y"]), &json!("+49 30")));
}

#[tokio::test]
async fn items_take_names_labels_and_tables() {
    let t = boot().await; kit::join(&t, "sam@example.com", "member").await; let b = kit::board(&t, "main").await; let path = format!("/boards/{}/items", b.id);
    let a = t.post(&path, json!({"name": "A", "Status": "Working", "owner": "sam@example.com", "due": "31/01/2026", "points": "1,5", "group": "Closed", "span": "2026-01-01..2026-01-05"})).await;
    assert_eq!((&a["cells"]["status"], &a["cells"]["due"]["date"], &a["cells"]["points"], &a["group_id"], &a["cells"]["span"]["end"]), (&json!("doing"), &json!("2026-01-31"), &json!(1.5), &json!(b.g2), &json!("2026-01-05"))); assert_eq!(a["cells"]["owner"][0]["kind"], "user");
    let l = t.post(&path, json!({"name": "B", "cells": {"link": a["key"], "deps": ["A"]}})).await; assert_eq!((&l["cells"]["link"][0], &l["cells"]["deps"][0]["id"]), (&a["id"], &a["id"]));
    let (s, v) = t.req(Method::POST, &path, json!({"name": "C", "status": "Nope"})).await; assert_eq!((s, v["error"]["field"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("status"))); assert!(v["error"]["message"].as_str().unwrap().contains("To do"));
    let (s, _, body) = send(&t, Method::POST, &path, &[("content-type", "text/csv")], "Name,Status,Points\nOne,Done,3\nTwo,To do,\n").await; assert_eq!(s, StatusCode::OK, "{body}"); assert_eq!(js(&body)["created"].as_array().unwrap().len(), 2);
    let (s, _, body) = send(&t, Method::POST, &path, &[("content-type", "text/csv")], "Name,Colour\nOne,red\n").await; assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY); assert!(body.contains("no column “Colour”"), "{body}");
    // What comes out as a table goes back in as one.
    let (_, _, c) = send(&t, Method::GET, &format!("{path}?format=csv"), &[], "").await; assert!(c.lines().next().unwrap().starts_with("id,Key,Group,Name,Parent,Status"), "{c}"); assert!(c.contains(",Working,") && c.contains(",sam,"), "{c}");
    let sheet: String = { let mut r = csv::Reader::from_reader(c.as_bytes()); let h = r.headers().unwrap().clone(); let keep: Vec<usize> = h.iter().enumerate().filter(|(_, n)| ["Group", "Name", "Status", "Owner", "Due", "Points"].contains(n)).map(|x| x.0).collect(); let mut w = csv::Writer::from_writer(vec![]); w.write_record(keep.iter().map(|i| &h[*i])).unwrap(); for x in r.records() { let x = x.unwrap(); w.write_record(keep.iter().map(|i| &x[*i])).unwrap(); } String::from_utf8(w.into_inner().unwrap()).unwrap() };
    let (s, _, body) = send(&t, Method::POST, &path, &[("content-type", "text/csv")], &sheet).await; assert_eq!(s, StatusCode::OK, "{body}"); assert_eq!(js(&body)["created"].as_array().unwrap().len(), 4);
}

#[tokio::test]
async fn pages_stay_right_while_rows_come_and_go() {
    let t = boot().await; for i in 0..7 { t.post("/r/companies", json!({"name": format!("C{i}"), "industry": if i % 2 == 0 { json!("x") } else { Value::Null }, "payment_terms_days": i % 3})).await; }
    for sort in ["name", "-industry,name", "industry,-payment_terms_days", "-created_at", "payment_terms_days"] {
        let all: Vec<String> = t.get(&format!("/r/companies?sort={sort}")).await["data"].as_array().unwrap().iter().map(id).collect();
        let (mut seen, mut cursor): (Vec<String>, Option<String>) = (vec![], None);
        loop { let v = t.get(&format!("/r/companies?sort={sort}&limit=2{}", cursor.map(|c| format!("&cursor={c}")).unwrap_or_default())).await; seen.extend(v["data"].as_array().unwrap().iter().map(id)); match v["next_cursor"].as_str() { Some(c) => cursor = Some(c.into()), None => break } }
        assert_eq!(seen, all, "{sort}");
    }
    let first = t.get("/r/companies?sort=name&limit=3").await; assert_eq!(first["total"], 7);
    t.post("/r/companies", json!({"name": "A first"})).await; t.del(&format!("/r/companies/{}", id(&first["data"][0]))).await;
    let next = t.get(&format!("/r/companies?sort=name&limit=3&cursor={}", first["next_cursor"].as_str().unwrap())).await; assert_eq!(next["data"][0]["name"], "C3"); assert!(next["total"].is_null());
    let (s, _) = t.req(Method::GET, &format!("/r/companies?sort=-name&cursor={}", first["next_cursor"].as_str().unwrap()), Value::Null).await; assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, _) = t.req(Method::GET, "/r/companies?cursor=junk", Value::Null).await; assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let b = kit::board(&t, "main").await; for i in 0..5 { t.post(&format!("/boards/{}/items", b.id), json!({"name": format!("I{i}")})).await; }
    let (mut names, mut c) = (vec![], String::new());
    loop { let v = t.get(&format!("/boards/{}/items?limit=2&cursor={c}", b.id)).await; names.extend(v["data"].as_array().unwrap().iter().map(|x| x["name"].as_str().unwrap().to_string())); match v["next_cursor"].as_str() { Some(n) => c = n.into(), None => break } }
    assert_eq!(names, ["I0", "I1", "I2", "I3", "I4"]);
    assert_eq!(t.get(&format!("/boards/{}/items?sort=-name&filter={}", b.id, enc(json!({"field": "name", "op": "ne", "value": "I4"})))).await["data"][0]["name"], "I3");
}

#[tokio::test]
async fn a_copy_hears_of_changes_and_deletions() {
    let t = boot().await; let a = t.post("/r/companies", json!({"name": "A"})).await; let c = t.post("/r/companies", json!({"name": "B"})).await; t.post("/r/companies", json!({"name": "C"})).await;
    let since = t.get("/r/companies?updated_since=2020-01-01").await; assert_eq!(since["data"].as_array().unwrap().len(), 3); let mark = since["synced_until"].as_str().unwrap().to_string();
    t.patch(&format!("/r/companies/{}", id(&a)), json!({"name": "A2"})).await; t.del(&format!("/r/companies/{}", id(&c))).await;
    let v = t.get(&format!("/r/companies?updated_since={mark}&include_deleted=true")).await; let d = v["data"].as_array().unwrap(); assert_eq!(d.iter().map(|x| (x["name"].as_str().unwrap(), x["deleted_at"].is_null())).collect::<Vec<_>>(), [("A2", true), ("B", false)]);
    assert_eq!(t.get(&format!("/r/companies?updated_since={mark}")).await["data"].as_array().unwrap().len(), 1);
    let b = kit::board(&t, "main").await; let p = format!("/boards/{}/items", b.id); let x = t.post(&p, json!({"name": "X"})).await; let y = t.post(&p, json!({"name": "Y"})).await;
    let mark = t.get(&format!("{p}?updated_since=2020-01-01")).await["synced_until"].as_str().unwrap().to_string();
    t.del(&format!("/items/{}", id(&x))).await; t.post(&format!("/items/{}/archive", id(&y)), json!({})).await;
    let v = t.get(&format!("{p}?updated_since={mark}&include_deleted=true")).await; assert_eq!(v["data"].as_array().unwrap().iter().map(|x| (x["name"].as_str().unwrap(), x["deleted_at"].is_null(), x["archived_at"].is_null())).collect::<Vec<_>>(), [("X", false, true), ("Y", true, false)]);
}

#[tokio::test]
async fn versions_keep_writers_apart() {
    let t = boot().await; let b = kit::board(&t, "main").await;
    let c = format!("/r/companies/{}", id(&t.post("/r/companies", json!({"name": "A"})).await)); let i = format!("/items/{}", id(&t.post(&format!("/boards/{}/items", b.id), json!({"name": "A"})).await));
    for p in [c, i] {
        let (_, h, _) = send(&t, Method::GET, &p, &[], "").await; let tag = h["etag"].to_str().unwrap().to_string();
        assert_eq!(send(&t, Method::GET, &p, &[("if-none-match", &tag)], "").await.0, StatusCode::NOT_MODIFIED);
        let j = ("content-type", "application/json");
        assert_eq!(send(&t, Method::PATCH, &p, &[j, ("if-match", &tag)], r#"{"name":"B"}"#).await.0, StatusCode::OK, "{p}");
        let (s, _, b) = send(&t, Method::PATCH, &p, &[j, ("if-match", &tag)], r#"{"name":"C"}"#).await; assert_eq!((s, js(&b)["error"]["code"].as_str()), (StatusCode::PRECONDITION_FAILED, Some("version_mismatch")));
        assert_eq!(send(&t, Method::DELETE, &p, &[("if-match", &tag)], "").await.0, StatusCode::PRECONDITION_FAILED);
        assert_eq!(send(&t, Method::GET, &p, &[("if-none-match", &tag)], "").await.0, StatusCode::OK); assert_eq!(send(&t, Method::DELETE, &p, &[("if-match", "*")], "").await.0, StatusCode::NO_CONTENT);
    }
}

#[tokio::test]
async fn a_repeated_request_happens_once() {
    let t = boot().await; let j = ("content-type", "application/json"); let k = ("idempotency-key", "k-1");
    let (s, _, a) = send(&t, Method::POST, "/r/companies", &[j, k], r#"{"name":"A"}"#).await; assert_eq!(s, StatusCode::CREATED);
    let (s, h, b) = send(&t, Method::POST, "/r/companies", &[j, k], r#"{"name":"A"}"#).await; assert_eq!((s, h["idempotency-replayed"].to_str().unwrap(), &a), (StatusCode::CREATED, "true", &b));
    let (s, _, _) = send(&t, Method::POST, "/r/companies", &[j, k], r#"{"name":"B"}"#).await; assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY); assert_eq!(t.get("/r/companies").await["total"], 1);
    // A refusal changed nothing, so the corrected request may use the key again.
    let k = ("idempotency-key", "k-2"); assert!(send(&t, Method::POST, "/r/companies", &[j, k], r#"{"nme":"B"}"#).await.0.is_client_error()); assert_eq!(send(&t, Method::POST, "/r/companies", &[j, k], r#"{"name":"B"}"#).await.0, StatusCode::CREATED);
    // Another person's key is another key, and nothing readable is stored.
    let m = kit::join(&t, "m@example.com", "manager").await; let (s, h, _) = send(&m, Method::POST, "/r/companies", &[j, ("idempotency-key", "k-1")], r#"{"name":"A"}"#).await; assert_eq!(s, StatusCode::CREATED); assert!(h.get("idempotency-replayed").is_none());
    let (_, _, tok) = send(&t, Method::POST, "/auth/tokens", &[j, ("idempotency-key", "k-3")], r#"{"name":"x"}"#).await; let secret = js(&tok)["token"].as_str().unwrap().to_string();
    let kept = kit::one(&t, "select answer from idempotency_keys where key = 'k-3'").await; assert!(kept["answer"].is_string() && !kept.to_string().contains(&secret));
}

/// The answer kept under a key is given only to a request that would be let in today.
#[tokio::test]
async fn a_kept_answer_is_not_a_way_in() {
    let mut t = boot().await; let mut c = (*t.app.cfg).clone(); c.proxy_secret = Some("pp".into()); t.app.cfg = std::sync::Arc::new(c); t.router = keystead_server::router(t.app.clone());
    let m = kit::join(&t, "m@example.com", "admin").await; let token = async |scope: &str| m.post("/auth/tokens", json!({"name": scope, "scope": scope})).await["token"].as_str().unwrap().to_string(); let (write, read) = (token("write").await, token("read").await);
    let ask = async |tok: &str, ip: &str| { let (s, h, _) = kit::raw(&m, Method::POST, "/r/companies", &[("authorization", &format!("Bearer {tok}")), ("idempotency-key", "k-9"), ("x-proxy-secret", "pp"), ("x-forwarded-for", ip)], json!({"name": "A"})).await; (s, h.contains_key("idempotency-replayed")) };
    assert_eq!(ask(&write, "203.0.113.5").await, (StatusCode::CREATED, false)); assert_eq!(ask(&write, "203.0.113.5").await, (StatusCode::CREATED, true));
    assert_eq!(ask(&read, "203.0.113.5").await, (StatusCode::FORBIDDEN, false));
    kit::sql(&t, "insert into org_security (org_id, ip_ranges) values (cur_org(), '{203.0.113.0/24}') on conflict (org_id) do update set ip_ranges = excluded.ip_ranges").await;
    assert_eq!(ask(&write, "198.51.100.1").await, (StatusCode::FORBIDDEN, false)); assert_eq!(ask(&write, "203.0.113.5").await, (StatusCode::CREATED, true));
    kit::sql(&t, &format!("update memberships set active = false where user_id = '{}'", m.user)).await; assert_eq!(ask(&write, "203.0.113.5").await, (StatusCode::UNAUTHORIZED, false));
}

#[tokio::test]
async fn records_by_the_id_of_another_system() {
    let t = boot().await; let p = "/r/companies/external/erp/C-17"; let (s, _) = t.req(Method::GET, p, Value::Null).await; assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, a) = t.req(Method::PUT, p, json!({"name": "Acme"})).await; assert_eq!(s, StatusCode::CREATED); let (s, b) = t.req(Method::PUT, p, json!({"phone": "1"})).await; assert_eq!((s, &b["id"], &b["name"]), (StatusCode::OK, &a["id"], &json!("Acme")));
    assert_eq!(t.get(p).await["phone"], "1"); assert_eq!(t.post("/r/projects", json!({"name": "P", "company": {"source": "erp", "external_id": "C-17"}})).await["company_id"], a["id"]); assert_eq!(t.post("/r/projects", json!({"name": "P", "company": "C-17"})).await["company_id"], a["id"]);
    let v = t.post("/r/companies/bulk", json!({"source": "erp", "partial": true, "match_on": ["email"], "upsert": [{"external_id": "C-17", "phone": "2"}, {"external_id": "C-18", "name": "New", "email": "x@y.zz"}, {"email": "X@Y.zz", "phone": "3"}, {"external_id": "C-19"}, {"name": "no key"}]})).await;
    assert_eq!((&v["created"], &v["updated"], &v["failed"]), (&json!(1), &json!(2), &json!(2)), "{v}"); assert_eq!((&v["results"][3]["status"], &v["results"][3]["error"]["field"], &v["results"][3]["index"]), (&json!("failed"), &json!("name"), &json!(3)));
    // Without `partial`, one bad record leaves everything as it was and is named.
    let (s, v) = t.req(Method::POST, "/r/companies/bulk", json!({"create": [{"name": "Z"}, {"name": ""}]})).await; assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY); assert!(v["error"]["message"].as_str().unwrap().starts_with("create[1]"), "{v}"); assert_eq!(t.get("/r/companies").await["total"], 2);
    let b = kit::board(&t, "main").await; let i = format!("/boards/{}/items", b.id); let (s, x) = t.req(Method::PUT, &format!("{i}/external/jira/T-1"), json!({"name": "One", "Status": "Done"})).await; assert_eq!((s, &x["cells"]["status"]), (StatusCode::CREATED, &json!("done")));
    let v = t.post(&format!("{i}/bulk"), json!({"source": "jira", "partial": true, "upsert": [{"external_id": "T-1", "points": 5}, {"external_id": "T-2", "name": "Two"}], "delete": [uuid::Uuid::nil()]})).await; assert_eq!((&v["created"], &v["updated"], &v["failed"]), (&json!(1), &json!(1), &json!(1)), "{v}");
    let (s, _, body) = send(&t, Method::POST, "/r/companies?mode=upsert&source=erp&partial=true", &[("content-type", "application/x-ndjson")], "{\"external_id\":\"C-17\",\"phone\":\"9\"}\n{\"external_id\":\"C-20\",\"name\":\"N\"}\n").await; assert_eq!(s, StatusCode::OK, "{body}"); assert_eq!(t.get(p).await["phone"], "9");
    // A viewer can read by outside id and nothing more.
    let w = kit::join(&t, "v@example.com", "viewer").await; assert_eq!(w.get(p).await["id"], a["id"]); assert_eq!(w.req(Method::PUT, p, json!({"phone": "0"})).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn tokens_see_their_limit() {
    let t = boot().await; let tok = t.post("/auth/tokens", json!({"name": "x"})).await["token"].as_str().unwrap().to_string(); let bearer = format!("Bearer {tok}");
    let (_, h, _) = send(&t, Method::GET, "/r/companies", &[("authorization", &bearer)], "").await; assert_eq!((h["ratelimit-limit"].to_str().unwrap(), h["ratelimit-remaining"].to_str().unwrap()), ("1200", "1199")); assert!(h.contains_key("ratelimit-reset"));
    let key = keystead_server::ctx::hash_token(tok.trim_start_matches("ks_pat_")); while t.app.limits.hit("api", &key, 1200, 60).0.is_some() {}
    let (s, h, b) = send(&t, Method::GET, "/r/companies", &[("authorization", &bearer)], "").await; assert_eq!((s, js(&b)["error"]["code"].as_str()), (StatusCode::TOO_MANY_REQUESTS, Some("rate_limited"))); assert!(h["retry-after"].to_str().unwrap().parse::<u64>().unwrap() <= 61);
}
