//! Data from elsewhere meets what is already here: matched, asked about, and never added twice.
mod common; mod kit;
use axum::{body::Body, http::Request};
use common::{T, boot};
use serde_json::{Value, json};
use tower::ServiceExt;

async fn file(t: &T, name: &str, csv: &str) -> Value {
    let b = format!("--X\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\nContent-Type: text/csv\r\n\r\n{csv}\r\n--X--\r\n");
    let req = Request::post("/api/v1/import/analyze").header("cookie", &t.cookie).header("x-keystead", "1").header("content-type", "multipart/form-data; boundary=X").body(Body::from(b)).unwrap();
    let res = t.router.clone().oneshot(req).await.unwrap(); let v: Value = serde_json::from_slice(&axum::body::to_bytes(res.into_body(), 1 << 26).await.unwrap()).unwrap(); assert_eq!(v["status"], "draft", "{v}"); v
}
fn id(j: &Value) -> &str { j["job_id"].as_str().unwrap() }
async fn preview(t: &T, j: &Value, m: &Value) -> Value { t.post(&format!("/import/{}/preview", id(j)), json!({"mapping": m})).await["tables"][0].take() }
async fn run(t: &T, j: &Value, m: &Value) -> Value {
    t.post(&format!("/import/{}/run", id(j)), json!({"mapping": m})).await;
    for _ in 0..1200 { let j = t.get(&format!("/import/{}", id(j))).await; if j["status"] != "running" { assert_eq!(j["status"], "done", "{j}"); return j; } tokio::time::sleep(std::time::Duration::from_millis(50)).await; } panic!("import never finished")
}
async fn add(t: &T, res: &str, v: Value) -> String { t.post(&format!("/r/{res}"), v).await["id"].as_str().unwrap().to_string() }
async fn all(t: &T, res: &str) -> Vec<Value> { t.get(&format!("/r/{res}?sort=created_at,name&limit=1000")).await["data"].as_array().unwrap().clone() }
fn n(v: &Value) -> [u64; 5] { ["rows", "new", "matched", "unsure", "in_file"].map(|k| v[k].as_u64().unwrap()) }
fn map(j: &Value, target: &str, extra: Value) -> Value { let mut m = json!({"target": target}); m.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone()); json!({"tables": {j["tables"][0]["name"].as_str().unwrap(): m}}) }

const CLIENTS: &str = "Name,Website,Phone,VAT number\n\
    Harbor Coffee,http://harbour.coffee/,0113 496 0000,\n\
    Bright Dental Ltd,,,\n\
    Northwind,northwind.example,,\n\
    \"Northwind, Inc.\",www.northwind.example,0113 496 1111,GB123456789\n\
    Globex,globex.example,,\n";

#[tokio::test]
async fn a_file_is_matched_before_anything_is_written() {
    let t = boot().await; assert_eq!(file(&t, "clients.csv", "Name,Website\nA,a.example\n").await["tables"][0]["suggested_target"], "companies"); assert_eq!(file(&t, "clients.csv", "Name,Status\nA,Open\n").await["tables"][0]["suggested_target"], "board");
    let h = add(&t, "companies", json!({"name": "Harbour Coffee Ltd", "website": "harbour.coffee", "notes": "Ours"})).await; let b = add(&t, "companies", json!({"name": "Bright Dental"})).await;
    let j = file(&t, "clients.csv", CLIENTS).await; let m = map(&j, "companies", json!({}));
    let p = preview(&t, &j, &m).await; assert_eq!(n(&p), [5, 2, 1, 1, 1], "{p}");
    assert_eq!((&p["matched_rows"][0]["candidates"][0]["id"], &p["matched_rows"][1]["candidates"][0]["row"]), (&json!(h), &json!(3)), "{p}"); let u = &p["unsure_rows"][0]; assert_eq!((&u["row"], &u["title"], &u["candidates"][0]["id"], &u["candidates"][0]["reasons"][0]["text"]), (&json!(2), &json!("Bright Dental Ltd"), &json!(b), &json!("Same name")));
    assert_eq!(all(&t, "companies").await.len(), 2, "nothing written yet");
    // The decision changes the count, and running does what the preview said.
    let mut m2 = map(&j, "companies", json!({"decisions": {"2": b}})); assert_eq!(n(&preview(&t, &j, &m2).await), [5, 2, 2, 0, 1]);
    let s = run(&t, &j, &m2).await; assert_eq!((&s["stats"]["created"], &s["stats"]["failed"]), (&json!(2), &json!(0)), "{s}");
    let c = all(&t, "companies").await; assert_eq!(c.iter().map(|c| c["name"].as_str().unwrap()).collect::<Vec<_>>(), ["Harbor Coffee", "Bright Dental Ltd", "Globex", "Northwind"]);
    assert_eq!((&c[0]["id"], &c[0]["notes"], &c[0]["phone"]), (&json!(h), &json!("Ours"), &json!("0113 496 0000"))); assert_eq!((&c[3]["phone"], &c[3]["vat_number"], &c[3]["website"]), (&json!("0113 496 1111"), &json!("GB123456789"), &json!("northwind.example")), "the second row filled the gaps of the first");
    // Once more, from the same job and from the file again: nothing new and nothing changed.
    for again in [j.clone(), file(&t, "clients.csv", CLIENTS).await] { m2 = map(&again, "companies", json!({})); assert_eq!(n(&preview(&t, &again, &m2).await), [5, 0, 5, 0, 0]); let s = run(&t, &again, &m2).await; assert_eq!((&s["stats"]["created"], &s["stats"]["updated"]), (&json!(0), &json!(0)), "{s}"); }
    assert_eq!(all(&t, "companies").await.len(), 4);
    // A rollback takes back what the import added, not what it found.
    t.post(&format!("/import/{}/rollback", id(&j)), json!({})).await; assert_eq!(all(&t, "companies").await.len(), 2);
}

#[tokio::test]
async fn every_choice_does_what_it_says() {
    for (mode, extra, created, names) in [("skip", json!({}), 3, 5), ("create", json!({}), 5, 7), ("ask", json!({}), 2, 4), ("ask", json!({"1": "skip", "2": "create", "4": "row:3"}), 3, 5), ("update", json!({"1": "create", "4": "create"}), 5, 7)] {
        let t = boot().await; let h = add(&t, "companies", json!({"name": "Harbour Coffee Ltd", "website": "harbour.coffee"})).await; add(&t, "companies", json!({"name": "Bright Dental"})).await;
        let j = file(&t, "clients.csv", CLIENTS).await; let m = map(&j, "companies", json!({"existing": mode, "decisions": extra})); let p = preview(&t, &j, &m).await; let s = run(&t, &j, &m).await;
        assert_eq!((s["stats"]["created"].as_u64(), all(&t, "companies").await.len()), (Some(created), names), "{mode} {extra}: {p}\n{s}");
        if mode != "create" { assert_eq!(t.get(&format!("/r/companies/{h}")).await["name"], "Harbour Coffee Ltd", "{mode}"); }
        let unsure = if mode == "ask" { 0 } else { p["unsure"].as_u64().unwrap() }; assert_eq!(p["new"].as_u64().unwrap() + unsure, created, "{mode}: the preview promised that: {p}");
        // And never twice.
        let s = run(&t, &j, &m).await; assert_eq!(s["stats"]["created"], 0, "{mode}"); assert_eq!(all(&t, "companies").await.len(), names);
    }
    let t = boot().await; let j = file(&t, "clients.csv", CLIENTS).await;
    for bad in [json!({"decisions": {"9": "create"}}), json!({"decisions": {"2": "row:3"}}), json!({"decisions": {"2": "maybe"}})] { let (s, _) = t.req(axum::http::Method::POST, &format!("/import/{}/preview", id(&j)), json!({"mapping": map(&j, "companies", bad)})).await; assert_eq!(s, 422); }
}

#[tokio::test]
async fn contacts_find_their_company_whatever_its_legal_form() {
    let t = boot().await; let c = add(&t, "companies", json!({"name": "Harbour Coffee"})).await; let a = add(&t, "contacts", json!({"first_name": "Ann", "last_name": "Lee", "company_id": c, "email": "ann@harbour.coffee"})).await;
    let j = file(&t, "people.csv", "First name,Last name,Email,Company\nAnn,Lee,ANN@harbour.coffee,Harbour Coffee Ltd.\nAnn,Lee,,Harbour Coffee Ltd\nBo,Diaz,bo@else.example,Elsewhere\n").await; let m = map(&j, "contacts", json!({}));
    let p = preview(&t, &j, &m).await; assert_eq!(n(&p), [3, 1, 1, 1, 0], "{p}"); assert_eq!(p["unsure_rows"][0]["candidates"][0]["id"], json!(a));
    let s = run(&t, &j, &m).await; assert_eq!(s["stats"]["created"], 2, "{s}"); assert!(s["errors"].to_string().contains("isn't certain"));
    assert_eq!(all(&t, "companies").await.len(), 2); assert!(all(&t, "contacts").await.iter().filter(|x| x["first_name"] == "Ann").all(|x| x["company_id"] == json!(c)));
}

#[tokio::test]
async fn a_merged_record_is_still_known_to_its_source() {
    let t = boot().await; let b = |recs: Value| json!({"source": "Old CRM", "records": recs}); let two = b(json!([{"type": "company", "external_id": "1", "data": {"name": "Alpha", "phone": "0113 496 0000"}}, {"type": "company", "external_id": "2", "data": {"name": "Beta Works", "phone": "0113 496 2222"}}]));
    let r = t.post("/import/bundle", two.clone()).await; let of = |i: usize| r["ids"][i]["id"].clone(); t.post("/duplicates/merge", json!({"resource": "companies", "keep": of(0), "remove": of(1)})).await;
    let again = t.post("/import/bundle", two).await; assert_eq!((&again["created"], &again["updated"], &again["unchanged"]), (&json!(0), &json!(0), &json!(2)), "{again}"); assert_eq!(t.get(&format!("/r/companies/{}", of(0).as_str().unwrap())).await["name"], "Alpha");
}

#[tokio::test]
async fn bundles_match_and_say_what_is_unsure() {
    let t = boot().await; let c = add(&t, "companies", json!({"name": "Harbour Coffee Ltd", "website": "harbour.coffee"})).await; let d = add(&t, "companies", json!({"name": "Bright Dental"})).await;
    let recs = json!([{"type": "company", "external_id": "C1", "data": {"name": "Harbour Coffee", "website": "www.harbour.coffee", "phone": "0113 496 0000"}}, {"type": "company", "external_id": "C2", "data": {"name": "Bright Dental Inc"}}, {"type": "contact", "external_id": "P1", "data": {"first_name": "Ann", "last_name": "Lee", "email": "ann@x.example"}, "refs": {"company_id": {"type": "company", "external_id": "C1"}}}, {"type": "contact", "external_id": "P2", "data": {"first_name": "Ann", "last_name": "Lee", "email": "Ann@x.example", "position": "CEO"}}]);
    let send = async |existing: &str, dry: bool, recs: &Value| t.post("/import/bundle", json!({"source": format!("crm-{existing}"), "existing": existing, "dry_run": dry, "records": recs})).await;
    let v = send("ask", true, &recs).await; assert_eq!((&v["left_out"], v["unsure"].as_array().unwrap().len(), &v["unsure"][0]["index"], &v["unsure"][0]["candidates"][0]["id"]), (&json!(3), 3, &json!(0), &json!(c)), "{v}"); assert_eq!(all(&t, "contacts").await.len(), 0);
    let mut told = recs.clone(); told[1]["match"] = json!(d); let v = send("update", false, &told).await; assert_eq!((&v["created"], &v["updated"], &v["failed"], v["unsure"].as_array().unwrap().len()), (&json!(1), &json!(3), &json!(0), 0), "{v}");
    assert_eq!((v["ids"][0]["id"].clone(), v["ids"][1]["id"].clone(), v["ids"][3]["id"].clone()), (json!(c), json!(d), v["ids"][2]["id"].clone())); let k = all(&t, "contacts").await; assert_eq!((k.len(), &k[0]["position"], &k[0]["company_id"]), (1, &json!("CEO"), &json!(c)));
    let v = send("update", false, &recs).await; assert_eq!((&v["created"], &v["updated"]), (&json!(0), &json!(0)), "{v}");
    let v = send("create", false, &recs).await; assert_eq!(v["created"], 4, "{v}");
    let v = t.post("/import/bundle", json!({"source": "other", "existing": "skip", "records": [{"type": "company", "external_id": "x", "data": {"name": "Gone", "phone": "1"}, "match": "skip"}]})).await; assert_eq!((&v["left_out"], &v["created"]), (&json!(1), &json!(0)));
}
