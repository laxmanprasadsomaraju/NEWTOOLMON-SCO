//! Files in as jobs, lists out as streams.
mod common; mod kit;
use axum::{body::Body, http::{Method, Request, StatusCode as S}};
use common::{T, boot};
use serde_json::{Value, json};
use tower::ServiceExt;

async fn call(t: &T, m: Method, path: &str, kind: &str, body: impl Into<Body>) -> (S, Vec<u8>) {
    let r = Request::builder().method(m).uri(format!("/api/v1{path}")).header("cookie", &t.cookie).header("x-keystead", "1").header("content-type", kind).body(body.into()).unwrap();
    let r = t.router.clone().oneshot(r).await.unwrap(); (r.status(), axum::body::to_bytes(r.into_body(), 1 << 28).await.unwrap().to_vec())
}
fn js(b: &[u8]) -> Value { serde_json::from_slice(b).unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(b))) }
/// Sends a file in one request and waits for it to be written.
async fn import(t: &T, q: &str, body: impl Into<Body>) -> Value {
    let (s, b) = call(t, Method::POST, &format!("/bulk/import?{q}"), "application/octet-stream", body).await; let v = js(&b); assert_eq!(s, S::ACCEPTED, "{v}");
    settle(t).await; t.get(&format!("/bulk/jobs/{}", v["id"].as_str().unwrap())).await
}
async fn settle(t: &T) { while keystead_server::bulk::work(&t.app).await.unwrap() {} }
fn counts(j: &Value) -> [i64; 4] { ["created", "updated", "unchanged", "rejected"].map(|k| j[k].as_i64().unwrap_or_else(|| panic!("{j}"))) }

#[tokio::test]
async fn a_file_of_clients_with_its_past_and_its_mistakes() {
    let t = boot().await; let sam = kit::join(&t, "sam@example.com", "member").await;
    let csv = "Name;VAT number;Owner;Credit limit;Created at;Created by;Status note\nAcme;DE1;sam@example.com;1.234,50;2019-03-01;sam@example.com;x\nBolt;;nobody@example.com;;;;x\n;DE3;;;;;x\nCove;;;5;01/02/2020;;x\nDune;;;7;;;x\n";
    // A column nobody knows is said at once, not row by row.
    let (s, b) = call(&t, Method::POST, "/bulk/import?target=companies", "text/csv", csv).await; let v = js(&b); assert_eq!((s, v["error"]["field"].as_str()), (S::UNPROCESSABLE_ENTITY, Some("Status note"))); assert_eq!(t.get("/bulk/jobs").await["total"], 0);
    let m = common::enc(json!({"Status note": "skip"})); let j = import(&t, &format!("target=companies&mapping={m}"), csv).await;
    assert_eq!((j["status"].as_str(), counts(&j), &j["progress"]), (Some("done"), [2, 0, 0, 3], &json!(1)), "{j}");
    let l = t.get("/r/companies?sort=name").await; let a = &l["data"][0]; assert_eq!((&a["name"], &a["owner_id"], a["credit_limit"].as_f64(), &a["created_by"], a["created_at"].as_str().unwrap().starts_with("2019-03-01T00:00")), (&json!("Acme"), &json!(sam.user), Some(1234.5), &json!(sam.user), true), "{a}");
    let e = kit::one(&t, "select * from events where object_type = 'company' and title = 'Acme'").await; assert_eq!((&e["verb"], &e["actor_id"], e["created_at"].as_str().unwrap().starts_with("2019-03-01"), e["processed_at"].is_string()), (&json!("created"), &json!(sam.user), true, true));
    let rej = format!("/bulk/jobs/{}/rejected", j["id"].as_str().unwrap()); let v = t.get(&rej).await; assert_eq!(v["data"].as_array().unwrap().iter().map(|r| (r["row"].as_i64().unwrap(), r["field"].as_str().unwrap())).collect::<Vec<_>>(), [(2, "owner_id"), (3, "name"), (4, "created_at")]); assert!(v["data"][2]["message"].as_str().unwrap().contains("2020-02-01 or 2020-01-02"), "{v}");
    // Downloaded, corrected, sent again.
    let (_, b) = call(&t, Method::GET, &format!("{rej}?format=csv"), "", "").await; let s = String::from_utf8(b).unwrap(); assert!(s.lines().next().unwrap().ends_with("_row,_field,_error"), "{s}");
    let fixed = s.replace("nobody@example.com", "sam@example.com").replace("\n,DE3", "\nEden,DE3").replace("01/02/2020", "2020-02-01");
    let j = import(&t, &format!("target=companies&mapping={m}"), fixed).await; assert_eq!(counts(&j), [3, 0, 0, 0], "{j} {}", t.get(&format!("/bulk/jobs/{}/rejected", j["id"].as_str().unwrap())).await); assert_eq!(t.get("/r/companies").await["total"], 5);
    // Only what this job made goes.
    let id = j["id"].as_str().unwrap(); t.post(&format!("/bulk/jobs/{id}/undo"), json!({})).await; settle(&t).await; assert_eq!(t.get(&format!("/bulk/jobs/{id}")).await["status"], "undone"); assert_eq!(t.get("/r/companies").await["total"], 2);
}

#[tokio::test]
async fn hours_get_their_rates_like_any_other() {
    let t = boot().await; let sam = kit::join(&t, "sam@example.com", "member").await;
    let c = t.post("/r/companies", json!({"name": "Acme"})).await; let p = t.post("/r/projects", json!({"name": "Site", "company_id": c["id"]})).await; let q = t.post("/r/projects", json!({"name": "Inside", "billing": "non_billable"})).await;
    kit::sql(&t, &format!("insert into people_profiles (user_id, bill_rate, cost_rate) values ('{}', 90, 40) on conflict (org_id, user_id) do update set bill_rate = 90, cost_rate = 40", sam.user)).await; let card = t.post("/r/rate_cards", json!({"name": "Std", "company_id": c["id"]})).await;
    let (s, v) = t.req(Method::POST, "/r/rates", json!({"rate_card_id": card["id"], "hourly": 120})).await; assert!(s.is_success(), "{v}");
    let csv = "Date,Person,Project,Minutes,Note\n2021-05-03,sam@example.com,Site,60,a\n2021-05-04,sam@example.com,Inside,\"30\",b\n2021-05-05,sam@example.com,,45,c\n";
    let j = import(&t, &format!("target=time_entries&mapping={}", common::enc(json!({"Person": "user_id"}))), csv).await; assert_eq!(counts(&j), [3, 0, 0, 0], "{j} {}", t.get(&format!("/bulk/jobs/{}/rejected", j["id"].as_str().unwrap())).await);
    for (day, project) in [("2021-05-03", &p["id"]), ("2021-05-04", &q["id"]), ("2021-05-05", &Value::Null)] {
        let one = t.post("/r/time_entries", json!({"date": day, "user_id": sam.user, "project_id": project, "minutes": 10})).await;
        let l = t.get(&format!("/r/time_entries?sort=created_at,id&filter={}", common::enc(json!({"field": "date", "op": "eq", "value": day})))).await; let many = l["data"].as_array().unwrap().iter().find(|x| x["id"] != one["id"]).unwrap();
        for k in ["bill_rate", "cost_rate", "company_id", "billable", "status", "project_id"] { assert_eq!(many[k], one[k], "{k} {day}"); }
    }
    t.patch("/org", json!({"time_locked_until": "2021-12-31"})).await; let j = import(&t, "target=time_entries", "date,minutes\n2021-05-03,60\n2022-05-03,60\n").await; assert_eq!(counts(&j), [1, 0, 0, 1], "{j}");
}

#[tokio::test]
async fn a_board_comes_back_as_it_left() {
    let t = boot().await; let sam = kit::join(&t, "sam@example.com", "member").await; let b = kit::board(&t, "main").await; let p = format!("/boards/{}/items", b.id);
    let a = t.post(&p, json!({"name": "A", "Status": "Done", "Owner": "sam@example.com", "Points": 2.5, "Due": "2026-01-31", "group": "Closed"})).await; t.post(&p, json!({"name": "Under", "parent_id": a["id"]})).await; t.post(&p, json!({"name": "B", "Deps": ["A"]})).await;
    let (s, csv) = call(&t, Method::GET, &format!("/boards/{}/export?format=csv", b.id), "", "").await; assert_eq!(s, S::OK); let text = String::from_utf8(csv.clone()).unwrap(); assert_eq!(text.lines().count(), 4, "{text}");
    let c = kit::board(&t, "main").await; let j = import(&t, &format!("board_id={}", c.id), csv).await; assert_eq!(counts(&j), [3, 0, 0, 0], "{text} {j} {}", t.get(&format!("/bulk/jobs/{}/rejected", j["id"].as_str().unwrap())).await);
    let v = t.post(&format!("/boards/{}/items/query", c.id), json!({"include_subitems": true})).await; let d = v["data"].as_array().unwrap(); let at = |n: &str| d.iter().find(|x| x["name"] == n).unwrap();
    assert_eq!((&at("A")["cells"]["status"], &at("A")["cells"]["owner"][0]["id"], &at("A")["cells"]["points"], &at("A")["cells"]["due"]["date"], &at("A")["group_id"]), (&json!("done"), &json!(sam.user), &json!(2.5), &json!("2026-01-31"), &json!(c.g2))); assert_eq!(at("Under")["parent_id"], at("A")["id"]); assert_eq!(at("B")["cells"]["deps"][0]["id"], at("A")["id"]);
    // Everything from the file, choices and groups included, when asked for; nothing invented when not.
    let more = "Name,Group,Status\nN,Later,Waiting\n"; let j = import(&t, &format!("board_id={}", c.id), more).await; assert_eq!(counts(&j), [0, 0, 0, 1]);
    let j = import(&t, &format!("board_id={}&create_missing=true", c.id), more).await; assert_eq!(counts(&j), [1, 0, 0, 0], "{j}"); let v = t.get(&format!("/boards/{}/items?sort=-seq&limit=1&format=json", c.id)).await; assert_eq!(v["data"][0]["cells"]["status"], "waiting");
    // New items by hand go on after the last number and place.
    let n = t.post(&format!("/boards/{}/items", c.id), json!({"name": "Next"})).await; assert_eq!(n["seq"], 5);
    for f in ["xlsx", "ndjson", "xml", "json"] { let (s, b) = call(&t, Method::GET, &format!("/boards/{}/export?format={f}", c.id), "", "").await; assert!(s == S::OK && b.len() > 100, "{f}"); if f == "json" { assert_eq!(js(&b)["items"].as_array().unwrap().len(), 5); }
    if f == "xlsx" { let d = kit::board(&t, "main").await; let j = import(&t, &format!("board_id={}&create_missing=true", d.id), b).await; assert_eq!((j["format"].as_str(), counts(&j)), (Some("xlsx"), [5, 0, 0, 0]), "{j} {}", t.get(&format!("/bulk/jobs/{}/rejected", j["id"].as_str().unwrap())).await); } }
}

#[tokio::test]
async fn sent_again_nothing_doubles() {
    let t = boot().await; let csv = "external_id,name,phone\nC1,Acme,1\nC2,Bolt,2\nC3,Cove,3\n"; let q = "target=companies&operation=upsert&source=erp";
    assert_eq!(counts(&import(&t, q, csv).await), [3, 0, 0, 0]); assert_eq!(counts(&import(&t, q, csv).await), [0, 0, 3, 0]);
    assert_eq!(counts(&import(&t, q, "external_id,name,phone\nC1,Acme,9\nC2,Bolt,2\nC4,Dune,4\nC4,Dune,5\n").await), [1, 2, 1, 0]); assert_eq!(t.get("/r/companies/external/erp/C1").await["phone"], "9"); assert_eq!(t.get("/r/companies/external/erp/C4").await["phone"], "5");
    assert_eq!(counts(&import(&t, "target=companies&source=erp", "external_id,name\nC1,Acme\n").await), [0, 0, 0, 1]); assert_eq!(counts(&import(&t, "target=companies&operation=upsert&match_on=name", "name,phone\nACME,7\n,8\n").await), [0, 1, 0, 1]); assert_eq!(counts(&import(&t, "target=companies&operation=update&match_on=name", "name,phone\nNobody,7\n").await), [0, 0, 0, 1]);
    let b = kit::board(&t, "main").await; let q = format!("board_id={}&operation=upsert&source=x", b.id); let nd = "{\"external_id\":\"1\",\"name\":\"One\",\"Points\":1}\n{\"external_id\":\"2\",\"name\":\"Two\"}\nnot json\n";
    let j = import(&t, &q, nd).await; assert_eq!((j["format"].as_str(), counts(&j)), (Some("ndjson"), [2, 0, 0, 1])); assert_eq!(counts(&import(&t, &q, "{\"external_id\":\"1\",\"Points\":4}\n").await), [0, 1, 0, 0]);
}

#[tokio::test]
async fn a_zip_of_lists_in_the_order_they_need() {
    use std::io::Write; let t = boot().await; let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    for (n, c) in [("a/projects.csv", "name,company\nSite,Acme\n"), ("a/time_entries.csv", "date,project,minutes\n2022-01-03,Site,30\n"), ("a/companies.csv", "name\nAcme\n")] { z.start_file(n, zip::write::SimpleFileOptions::default()).unwrap(); z.write_all(c.as_bytes()).unwrap(); }
    let z = z.finish().unwrap().into_inner(); let j = import(&t, "target=all", z).await; assert_eq!((j["format"].as_str(), counts(&j)), (Some("zip"), [3, 0, 0, 0]), "{j} {}", t.get(&format!("/bulk/jobs/{}/rejected", j["id"].as_str().unwrap())).await);
    assert_eq!(t.get("/r/projects").await["data"][0]["_labels"]["company_id"], "Acme");
    let id = j["id"].as_str().unwrap(); t.post(&format!("/bulk/jobs/{id}/undo"), json!({})).await; settle(&t).await; assert_eq!((t.get("/r/projects").await["total"].clone(), t.get("/r/companies").await["total"].clone(), t.get("/r/time_entries").await["total"].clone()), (json!(0), json!(0), json!(0)));
}

#[tokio::test]
async fn a_heading_nobody_knows_is_settled_without_sending_the_file_again() {
    let t = boot().await; let id = t.post("/bulk/jobs", json!({"target": "companies", "name": "c.csv", "mapping": {"Who": "name"}})).await["id"].as_str().unwrap().to_string(); let run = format!("/bulk/jobs/{id}/run");
    call(&t, Method::PUT, &format!("/bulk/jobs/{id}/data"), "text/csv", "Who,Pays after,Old code\nAcme,45,X\n".to_string()).await;
    let (s, v) = t.req(Method::POST, &run, json!({})).await; assert_eq!((s, &v["error"]["field"]), (S::UNPROCESSABLE_ENTITY, &json!("Pays after")));
    let (s, v) = t.req(Method::POST, &run, json!({"mapping": {"Pays after": "payment_terms_days"}})).await; assert_eq!((s, &v["error"]["field"]), (S::UNPROCESSABLE_ENTITY, &json!("Old code")));
    let v = t.post(&run, json!({"mapping": {"Old code": "skip"}})).await; assert_eq!(v["columns"], json!([{"column": "Who", "field": "name"}, {"column": "Pays after", "field": "payment_terms_days"}, {"column": "Old code", "field": "skip"}]));
    assert_eq!(t.req(Method::POST, &run, json!({"mapping": {"Who": "notes"}})).await.0, S::CONFLICT); settle(&t).await;
    let c = &t.get("/r/companies").await["data"][0]; assert_eq!((&c["name"], &c["payment_terms_days"]), (&json!("Acme"), &json!(45)));
}

#[tokio::test]
async fn a_job_in_pieces_goes_on_where_it_stopped() {
    let t = boot().await; let j = t.post("/bulk/jobs", json!({"target": "contacts", "name": "people.csv"})).await; let id = j["id"].as_str().unwrap().to_string(); let data = format!("/bulk/jobs/{id}/data");
    let mut csv = String::from("first_name,email\n"); for i in 0..5000 { csv += &format!("P{i},p{i}@example.com\n"); } let (a, b) = csv.split_at(30_000);
    assert_eq!(call(&t, Method::PUT, &data, "text/csv", a.to_string()).await.0, S::OK); let (s, v) = call(&t, Method::PUT, &data, "text/csv", b.to_string()).await; assert_eq!(s, S::CONFLICT); assert!(String::from_utf8_lossy(&v).contains("offset=30000"));
    assert_eq!(js(&call(&t, Method::PUT, &format!("{data}?offset=30000"), "text/csv", b.to_string()).await.1)["bytes"], csv.len());
    t.post(&format!("/bulk/jobs/{id}/run"), json!({})).await; assert_eq!(t.req(Method::POST, &format!("/bulk/jobs/{id}/run"), json!({})).await.0, S::CONFLICT);
    // A server that stopped after the first rows: another takes the job over, and no row is there twice.
    kit::sql(&t, &format!("update bulk_jobs set seen = 2000, created = 2000 where id = '{id}'")).await; settle(&t).await;
    let v = t.get(&format!("/bulk/jobs/{id}")).await; assert_eq!((v["status"].as_str(), &v["rows"], counts(&v)), (Some("done"), &json!(5000), [5000, 0, 0, 0])); assert_eq!(t.get("/r/contacts").await["total"], 3000);
    let (_, l) = call(&t, Method::GET, "/r/contacts/export?format=ndjson&sort=email", "", "").await; assert_eq!(l.iter().filter(|b| **b == b'\n').count(), 3000);
    let (_, x) = call(&t, Method::GET, "/r/contacts/export?format=xlsx", "", "").await; assert!(x.starts_with(b"PK"));
}

#[tokio::test]
async fn rights_hold_for_files_too() {
    let t = boot().await; let v = kit::join(&t, "v@example.com", "viewer").await; let m = kit::join(&t, "m@example.com", "member").await; let b = kit::board(&t, "main").await;
    assert_eq!(call(&v, Method::POST, "/bulk/import?target=companies", "text/csv", "name\nA\n").await.0, S::FORBIDDEN); assert!(call(&v, Method::POST, &format!("/bulk/import?board_id={}", b.id), "text/csv", "name\nA\n").await.0.is_client_error());
    let j = import(&t, "target=companies", "name\nA\n").await; let id = j["id"].as_str().unwrap(); assert_eq!(m.req(Method::GET, &format!("/bulk/jobs/{id}"), Value::Null).await.0, S::NOT_FOUND); assert_eq!(m.get("/bulk/jobs").await["total"], 0);
    // Someone who isn't an admin writes as themselves, now.
    let (s, b2) = call(&m, Method::POST, &format!("/bulk/import?board_id={}", b.id), "text/csv", "name,created by\nMine,Owner\n").await; if s == S::ACCEPTED { settle(&t).await; let l = t.get(&format!("/boards/{}/items", b.id)).await; assert_eq!(l["data"][0]["created_by"], json!(m.user)); } else { panic!("{}", String::from_utf8_lossy(&b2)); }
    let o = boot().await; assert_eq!(o.req(Method::GET, &format!("/bulk/jobs/{id}"), Value::Null).await.0, S::NOT_FOUND);
    // Time is one's own.
    let (s, _) = call(&m, Method::POST, "/bulk/import?target=time_entries", "text/csv", "date,minutes,user_id\n2026-01-05,30,m@example.com\n2026-01-05,30,v@example.com\n").await; assert_eq!(s, S::ACCEPTED); settle(&t).await; let j = m.get("/bulk/jobs").await["data"][0].clone(); assert_eq!(counts(&j), [1, 0, 0, 1], "{j}");
}

#[tokio::test]
async fn our_own_export_goes_in_again() {
    let t = boot().await; let c = t.post("/r/companies", json!({"name": "Acme", "tags": ["a", "b"], "notes": "x\ny, \"z\""})).await; t.post("/r/custom_fields", json!({"resource": "contacts", "name": "Shoe size", "key": "shoe", "type": "number"})).await;
    let p = t.post("/r/contacts", json!({"first_name": "=Ann", "email": "ann@example.com", "company_id": c["id"], "custom": {"shoe": 38.5}})).await;
    for f in ["csv", "xlsx", "ndjson", "json"] {
        for (list, was, keys) in [("companies", &c, vec!["name", "tags", "notes", "kind"]), ("contacts", &p, vec!["first_name", "email", "company_id", "custom"])] {
            let (s, b) = call(&t, Method::GET, &format!("/r/{list}/export?format={f}&filter={}", common::enc(json!({"field": "id", "op": "eq", "value": was["id"]}))), "", "").await; assert_eq!(s, S::OK, "{}", String::from_utf8_lossy(&b)); let j = import(&t, &format!("target={list}"), b).await;
            assert_eq!(counts(&j), [1, 0, 0, 0], "{f} {list} {}", t.get(&format!("/bulk/jobs/{}/rejected", j["id"].as_str().unwrap())).await);
            let n = t.get(&format!("/r/{list}?limit=1000")).await["data"].as_array().unwrap().iter().filter(|x| keys.iter().all(|k| x[k] == was[k]) && x["created_at"] == was["created_at"]).count(); assert!(n > 1, "{f} {list}: {}", t.get(&format!("/r/{list}")).await);
            t.post(&format!("/bulk/jobs/{}/undo", j["id"].as_str().unwrap()), json!({})).await; settle(&t).await;
        }
    }
}
