//! The client portal: one view of what was shared, and no way to anything else.
mod common; mod kit;
#[path = "common/biz.rs"] mod biz;
#[path = "common/sign.rs"] mod sign;
use axum::http::{Method, StatusCode};
use common::{T, boot};
use kit::*;
use serde_json::{Value, json};

fn id(v: &Value) -> &str { v["id"].as_str().unwrap() }
async fn status(t: &T, m: &str, p: &str, b: Value) -> StatusCode { t.req(m.parse().unwrap(), p, b).await.0 }
async fn enter(t: &T, company: &Value, body: Value) -> T {
    let inv = t.post(&format!("/companies/{}/portal/people", id(company)), body).await; let token = inv["url"].as_str().unwrap().rsplit('/').next().unwrap().to_string();
    let (s, h, v) = raw(t, Method::POST, &format!("/auth/invite/{token}"), &[], json!({"name": inv["email"].as_str().unwrap().split('@').next().unwrap(), "password": PASSWORD})).await; assert!(s.is_success(), "{v}");
    T { cookie: session(&h), user: v["user_id"].as_str().unwrap().into(), ..t.fork() }
}
struct Client { company: Value, project: Value, board: Board, quote: Value }
async fn client(t: &T, name: &str) -> Client {
    let company = t.post("/r/companies", json!({"name": name, "notes": "slow payer"})).await; let board = board(t, "private").await;
    let project = t.post("/r/projects", json!({"name": format!("{name} site"), "company_id": company["id"], "board_id": board.id, "manager_id": t.user, "budget_hours": 40, "budget_amount": 9000, "description": "margin is thin"})).await;
    let quote = t.post("/r/documents", json!({"kind": "quote", "company_id": company["id"], "project_id": project["id"]})).await; t.put(&format!("/documents/{}/lines", id(&quote)), json!([{"name": "Design", "quantity": 2, "unit_price": 500, "unit_cost": 123, "tax_rate": 0}])).await;
    Client { company, project, board, quote }
}
async fn upload(t: &T, path: &str, name: &str) -> (StatusCode, Value) {
    let body = format!("--x\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\n\r\nhello\r\n--x--\r\n");
    let req = axum::http::Request::builder().method("POST").uri(format!("/api/v1{path}")).header("cookie", &t.cookie).header("x-keystead", "1").header("content-type", "multipart/form-data; boundary=x").body(axum::body::Body::from(body)).unwrap();
    let r = tower::ServiceExt::oneshot(keystead_server::router(t.app.clone()), req).await.unwrap(); let s = r.status(); let b = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap(); (s, serde_json::from_slice(&b).unwrap_or_default())
}

#[tokio::test]
async fn a_client_sees_their_shared_projects_and_nothing_else() {
    let t = boot().await; let (a, b) = (client(&t, "Acme").await, client(&t, "Bolt").await);
    let i = item(&t, &a.board, json!({"name": "Homepage"})).await; let secret = item(&t, &a.board, json!({"name": "Fire the client"})).await;
    let ana = enter(&t, &a.company, json!({"email": "ana@acme.test"})).await; let bo = enter(&t, &b.company, json!({"email": "bo@bolt.test", "finance": true})).await;
    assert_eq!(ana.get("/portal").await["projects"], json!([]), "nothing is shared until someone shares it");
    let pa = format!("/projects/{}/portal", id(&a.project)); let mine = format!("/portal/projects/{}", id(&a.project));
    t.put(&pa, json!({"shares": ["tasks"]})).await; t.put(&format!("/items/{secret}/portal"), json!({"hidden": true})).await;
    let v = ana.get(&mine).await; assert_eq!((v["tasks"].as_array().unwrap().len(), &v["tasks"][0]["name"], &v["hours"], &v["documents"]), (1, &json!("Homepage"), &Value::Null, &json!([])), "{v}");
    for word in ["margin is thin", "slow payer", "Fire the client", "9000", "budget_amount", "off_track", "Bolt"] { assert!(!v.to_string().contains(word), "{word}: {v}"); }
    assert_eq!(t.get(&format!("{pa}/preview")).await["tasks"], v["tasks"], "the preview shows what they get");
    // The other client, unshared projects, and the product itself.
    assert_eq!(status(&bo, "GET", &mine, Value::Null).await, StatusCode::NOT_FOUND); assert!(!bo.get("/portal").await.to_string().contains("Acme site"));
    for p in [format!("/r/projects/{}", id(&a.project)), "/r/companies".into(), format!("/boards/{}", a.board.id), format!("/items/{i}"), pa.clone(), format!("/companies/{}/portal/people", id(&a.company)), "/r/documents".into(), "/reports/profitability".into(), "/r/portal_people".into()] { assert!(status(&ana, "GET", &p, Value::Null).await.is_client_error(), "{p}"); }
    assert!(!ana.get("/org/members").await.to_string().contains("bolt"), "one client doesn't learn who the others are"); assert!(!ana.get("/org/members").await.to_string().contains("\"bo\""));
    assert_eq!(ana.get("/org/members").await.as_array().unwrap().len(), 1, "nor who works here, beyond the people in their project");
    t.patch("/org", json!({"settings": {"bank": "DE00 1234", "branding": {"color": "#123456"}}})).await;
    for p in ["/org", "/auth/me"] { let v = ana.get(p).await.to_string(); assert!(!v.contains("DE00 1234") && v.contains("#123456"), "{p}: {v}"); } assert!(t.get("/org").await.to_string().contains("DE00 1234"));
    assert!(!ana.get("/search?q=a").await.to_string().contains("Acme site"));
    // Taking it back works at once.
    t.put(&pa, json!({"shares": null})).await; assert_eq!(status(&ana, "GET", &mine, Value::Null).await, StatusCode::NOT_FOUND);
    t.put(&pa, json!({"shares": ["tasks"]})).await; t.del(&format!("/companies/{}/portal/people/{}", id(&a.company), ana.user)).await; assert_eq!(status(&ana, "GET", "/portal", Value::Null).await, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn quotes_are_accepted_in_the_portal_by_those_allowed() {
    let t = boot().await; let a = client(&t, "Acme").await; let b = client(&t, "Bolt").await; let q = format!("/portal/documents/{}", id(&a.quote));
    let boss = enter(&t, &a.company, json!({"email": "boss@acme.test", "finance": true, "decide": true})).await; let clerk = enter(&t, &a.company, json!({"email": "clerk@acme.test", "finance": true})).await; let dev = enter(&t, &a.company, json!({"email": "dev@acme.test", "decide": true})).await; let bo = enter(&t, &b.company, json!({"email": "bo@bolt.test", "finance": true, "decide": true})).await;
    assert_eq!(status(&boss, "GET", &q, Value::Null).await, StatusCode::NOT_FOUND, "drafts stay ours"); t.post(&format!("/documents/{}/send", id(&a.quote)), json!({"silent": true})).await;
    let v = clerk.get(&q).await; assert_eq!((&v["access"], v["object"]["document"]["total"].to_string().trim_matches('"').parse::<f64>().unwrap()), (&json!("view"), 1000.0)); assert!(!v.to_string().contains("unit_cost") && !v.to_string().contains(":123"), "{v}");
    for (who, s) in [(&clerk, StatusCode::FORBIDDEN), (&dev, StatusCode::NOT_FOUND), (&bo, StatusCode::NOT_FOUND)] { assert_eq!(status(who, "POST", &format!("{q}/decision"), json!({"decision": "accepted"})).await, s); }
    assert_eq!(boss.get("/portal").await["documents"][0]["waiting"], true); boss.post(&format!("{q}/decision"), json!({"decision": "accepted"})).await; assert_eq!(t.get(&format!("/r/documents/{}", id(&a.quote))).await["status"], "accepted");
    assert_eq!(status(&boss, "POST", &format!("{q}/decision"), json!({"decision": "declined"})).await, StatusCode::CONFLICT);
}

#[tokio::test]
async fn messages_and_files_stay_in_their_project() {
    let t = boot().await; let (a, b) = (client(&t, "Acme").await, client(&t, "Bolt").await); let ana = enter(&t, &a.company, json!({"email": "ana@acme.test"})).await; let bo = enter(&t, &b.company, json!({"email": "bo@bolt.test"})).await;
    let (ours, theirs) = (format!("/projects/{}/portal", id(&a.project)), format!("/portal/projects/{}", id(&a.project)));
    t.put(&ours, json!({"shares": ["tasks"]})).await; assert_eq!(status(&ana, "POST", &format!("{theirs}/messages"), json!({"body": "Hi"})).await, StatusCode::FORBIDDEN); assert_eq!(status(&t, "POST", &format!("{ours}/messages"), json!({"body": "Hi"})).await, StatusCode::CONFLICT);
    t.put(&ours, json!({"shares": ["messages"]})).await; t.put(&format!("/projects/{}/portal", id(&b.project)), json!({"shares": ["messages"]})).await;
    let (s, f) = upload(&ana, "/portal/files", "brief.pdf").await; assert!(s.is_success(), "{f}"); ana.post(&format!("{theirs}/messages"), json!({"body": "Our brief", "file_ids": [f["id"]]})).await;
    let got = t.get(&ours).await; assert_eq!((&got["messages"][0]["body"], &got["messages"][0]["files"][0]["name"]), (&json!("Our brief"), &json!("brief.pdf"))); assert_eq!(t.get(&format!("/files?object_type=project&object_id={}", id(&a.project))).await["total"], 1);
    assert!(t.get("/notifications").await.to_string().contains("wrote about Acme site"));
    let url = format!("/portal/files/{}", id(&f)); assert_eq!(status(&bo, "GET", &url, Value::Null).await, StatusCode::NOT_FOUND); assert!(status(&ana, "GET", &url, Value::Null).await.is_success());
    // Naming someone else's file doesn't hand it over, and an internal file isn't served.
    assert!(status(&bo, "POST", &format!("/portal/projects/{}/messages", id(&b.project)), json!({"file_ids": [f["id"]]})).await.is_client_error());
    let (_, inner) = upload(&t, "/files", "costs.txt").await; assert!(status(&ana, "POST", &format!("{theirs}/messages"), json!({"file_ids": [inner["id"]]})).await.is_client_error()); assert_eq!(status(&ana, "GET", &format!("/portal/files/{}", id(&inner)), Value::Null).await, StatusCode::NOT_FOUND);
    t.post(&format!("{ours}/messages"), json!({"body": "Here you go", "file_ids": [inner["id"]]})).await; assert!(status(&ana, "GET", &format!("/portal/files/{}", id(&inner)), Value::Null).await.is_success());
    assert_eq!(one(&t, "select count(*) as n from email_outbox where subject like '%wrote about Acme site'").await["n"], 1);
}

#[tokio::test]
async fn only_managers_open_the_door() {
    let t = boot().await; let a = client(&t, "Acme").await; let b = client(&t, "Bolt").await; let ann = join(&t, "ann@example.com", "member").await; let p = format!("/companies/{}/portal/people", id(&a.company));
    assert_eq!(status(&ann, "POST", &p, json!({"email": "x@acme.test"})).await, StatusCode::FORBIDDEN); assert_eq!(status(&ann, "PUT", &format!("/projects/{}/portal", id(&a.project)), json!({"shares": []})).await, StatusCode::FORBIDDEN);
    assert!(status(&t, "POST", &p, json!({"email": "ann@example.com"})).await.is_client_error(), "colleagues aren't clients"); assert!(status(&t, "POST", &p, json!({"email": "x@acme.test", "project_ids": [b.project["id"]]})).await.is_client_error());
    let mgr = join(&t, "mia@example.com", "manager").await; let x = enter(&mgr, &a.company, json!({"email": "x@acme.test", "project_ids": [a.project["id"]]})).await;
    let other = t.post("/r/projects", json!({"name": "Second", "company_id": a.company["id"]})).await; for q in [&a.project, &other] { t.put(&format!("/projects/{}/portal", id(q)), json!({"shares": ["budget"]})).await; }
    let v = x.get("/portal").await; assert_eq!(v["projects"].as_array().unwrap().len(), 1, "{v}"); assert_eq!(status(&x, "GET", &format!("/portal/projects/{}", id(&other)), Value::Null).await, StatusCode::NOT_FOUND);
    // The same person may be a client of two companies.
    t.post(&format!("/companies/{}/portal/people", id(&b.company)), json!({"email": "x@acme.test"})).await; t.put(&format!("/projects/{}/portal", id(&b.project)), json!({"shares": []})).await; assert_eq!(x.get("/portal").await["projects"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn an_outsider_finds_everything_shared_with_them_in_one_place() {
    let t = boot().await; let a = client(&t, "Acme").await; let i = item(&t, &a.board, json!({"name": "Homepage"})).await;
    assert_eq!(t.get(&format!("/items/{i}/portal")).await, json!({"shared": false, "hidden": false}));
    t.put(&format!("/projects/{}/portal", id(&a.project)), json!({"shares": ["tasks"]})).await; assert_eq!(t.get(&format!("/items/{i}/portal")).await["shared"], true);
    let ana = enter(&t, &a.company, json!({"email": "ana@acme.test"})).await; assert_eq!(ana.get("/portal").await["boards"], json!([]), "seeing a project is not being on its board");
    { let me = t.get("/auth/me").await["user"]["id"].clone(); t.put(&format!("/boards/{}/members", a.board.id), json!([{"user_id": me, "access": "owner"}, {"user_id": ana.user, "access": "editor"}])).await; }
    let v = ana.get("/portal").await; assert_eq!((&v["boards"][0]["name"].is_string(), &v["boards"][0]["items"], v["projects"].as_array().unwrap().len()), (&true, &json!(1), 1), "{v}");
}

#[tokio::test]
async fn what_waits_for_a_clients_signature_is_in_their_portal() {
    let t = boot().await; let (a, b) = (client(&t, "Acme").await, client(&t, "Bolt").await);
    let ana = enter(&t, &a.company, json!({"email": "ana@sign.example"})).await; let bo = enter(&t, &b.company, json!({"email": "bo@sign.example"})).await;
    let draft = t.draft(json!({"title": "Still a draft", "company_id": a.company["id"]}), &[sign::person("Ana", 1)]).await;
    assert_eq!(ana.get("/portal").await["agreements"], json!([]), "a draft is nobody's business yet"); let at = |x: &Value| format!("/portal/agreements/{}/link", id(&x["agreement"]));
    assert!(status(&ana, "POST", &at(&draft), json!({})).await.is_client_error());
    let sent = t.sent(json!({"title": "Terms", "company_id": a.company["id"]}), &[sign::person("Ana", 1)]).await;
    let v = ana.get("/portal").await; assert_eq!((&v["agreements"][0]["title"], &v["agreements"][0]["waiting"], v["agreements"].as_array().unwrap().len()), (&json!("Terms"), &json!(true), 1), "{v}");
    let url = ana.post(&at(&sent), json!({})).await["url"].as_str().unwrap().to_string(); assert_eq!(t.req(Method::GET, &format!("/public/sign/{}", url.rsplit('/').next().unwrap()), Value::Null).await.0, StatusCode::OK);
    // Being a client of someone else, or knowing the id, opens nothing.
    assert_eq!(bo.get("/portal").await["agreements"], json!([])); assert_eq!(status(&bo, "POST", &at(&sent), json!({})).await, StatusCode::FORBIDDEN);
}

/// What an invoice says about the company is entered once, checked, and a change of where the money goes is noticed.
#[tokio::test]
async fn company_details_reach_the_papers() {
    let t = boot().await; let ada = join(&t, "ada@example.com", "admin").await; let max = join(&t, "max@example.com", "member").await;
    let png = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
    let put = |b: Value| json!({"settings": {"branding": b}});
    t.patch("/org", put(json!({"address": {"street": "Quay 4", "city": "Hamburg"}, "vat_number": "DE1", "logo": png, "color": "#1a6b4f"}))).await;
    let o = t.patch("/org", put(json!({"bank_details": "Northlight\nIBAN DE02 1203 0000 0000 2020 51", "color": null}))).await; let b = &o["settings"]["branding"];
    assert_eq!((&b["vat_number"], &b["logo"], b.get("color")), (&json!("DE1"), &json!(png), None), "the rest stays");
    assert!(ada.get("/notifications").await.to_string().contains("payment details on your invoices were changed")); assert!(!max.get("/notifications").await.to_string().contains("payment details"));
    let log = t.get("/org/audit?object_type=org").await.to_string(); assert!(log.contains("IBAN DE02") && !log.contains("iVBOR"), "the log has the change, not the picture");
    for (k, bad) in [("color", json!("red;}")), ("logo", json!("https://evil.example/x.png")), ("logo", json!("data:image/svg+xml;base64,PHN2Zz4=")), ("logo", json!("data:image/png;base64,AAAA")), ("bank_details", json!("x".repeat(1001))), ("address", json!({"planet": "Mars"})), ("html", json!("<b>"))] {
        let (s, v) = t.req(Method::PATCH, "/org", put(json!({k: bad}))).await; assert_eq!((s, v["error"]["field"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some(format!("settings.branding.{k}").as_str())), "{v}");
    }
    assert_eq!(max.req(Method::PATCH, "/org", put(json!({"bank_details": "mine"}))).await.0, StatusCode::FORBIDDEN);
    let c = t.company("Acme").await; let i = t.doc("invoice", &c, &[("Work", 1.0, 100.0, 0.0)]).await; let html = String::from_utf8(t.bytes(&format!("/documents/{}/file?format=html", kit::id(&i["id"]))).await.bytes).unwrap();
    for x in ["Quay 4", "DE1", "IBAN DE02"] { assert!(html.contains(x), "{x}"); }
}
