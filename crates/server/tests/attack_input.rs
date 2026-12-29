//! What somebody can send in: odd values to every route, files that are not what they say, links that were guessed, and text that carries code.
mod common;
mod kit;
#[path = "common/attack.rs"] mod attack;
use attack::*;
use axum::{body::Body, http::{Method, Request, StatusCode as S, header}};
use common::{T, boot};
use serde_json::{Map, Value, json};
use std::{collections::BTreeSet, io::Write};
use tower::ServiceExt;

/// What breaks parsers, numbers, dates, queries and pages.
fn odd() -> Vec<Value> {
    let deep = (0..90).fold(json!(1), |v, _| json!([v]));
    vec![Value::Null, json!(""), json!("\u{0}"), json!("a\u{0}b"), json!("' or 1=1; --"), json!("%_\\"), json!("{{1+1}}${7*7}"), json!("\u{202e}\u{feff}𝕏\u{d7ff}"), json!("x".repeat(70_000)), json!(-1), json!(0), json!(9223372036854775807i64), json!(1e308), json!(-0.0000001), json!("99999999999999999999999999999.99"),
        json!("NaN"), json!("infinity"), json!("0000-00-00"), json!("-4713-01-01"), json!("294277-01-01"), json!("2026-02-30"), json!("24:61"), json!(true), json!([]), json!({}), json!([null, 1, "a", {}]), json!([[[]]]), json!({"type": "doc", "content": [{"type": "text"}]}), json!({"": null, "a.b'c\"": [1]}), deep, json!("../../etc/passwd"), json!("http://[::1"), json!("ffffffff-ffff-ffff-ffff-ffffffffffff")]
}
fn resolve<'a>(doc: &'a Value, mut v: &'a Value) -> &'a Value { while let Some(r) = v["$ref"].as_str() { v = doc.pointer(r.trim_start_matches('#')).unwrap(); } v }
/// The names a route takes in its body, from its own description.
fn fields(doc: &Value, p: &str, m: &str) -> Vec<String> {
    let s = resolve(doc, &doc["paths"][p][m.to_lowercase()]["requestBody"]["content"]["application/json"]["schema"]); let mut out: Vec<String> = s["properties"].as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default();
    for k in ["allOf", "oneOf", "anyOf"] { for x in s[k].as_array().into_iter().flatten() { out.extend(resolve(doc, x)["properties"].as_object().into_iter().flat_map(|o| o.keys().cloned())); } }
    out
}
fn enc(s: &str) -> String { s.bytes().map(|b| format!("%{b:02X}")).collect() }

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn odd_values_never_break_a_route() {
    let t = boot().await; fill(&t, MARK).await; let known = ids(&t).await; let doc = t.get("/openapi.json").await; let odd = odd(); let mut asks = vec![]; let mut described = 0;
    // Real sending, whole exports and anything that ends the attacker's own organisation stay out.
    let skip = ["/backups", "/server/", "/org/import", "/emergency", "/stops"];
    for (m, p) in routes() {
        if skip.iter().any(|s| p.starts_with(s)) || m == "DELETE" { continue; }
        // The table a path most likely means, by its first word.
        let first = p.split('/').nth(1).unwrap_or(""); let id = known.get(first).or_else(|| known.get(&first.replace('-', "_"))).unwrap_or(&known["projects"]); let at = put(&p, id);
        if m == "GET" {
            let q: Vec<String> = doc["paths"][&p]["get"]["parameters"].as_array().into_iter().flatten().map(|x| resolve(&doc, x)).filter(|x| x["in"] == "query").filter_map(|x| x["name"].as_str().map(str::to_string)).collect();
            for (i, n) in q.iter().enumerate() { for k in 0..4 { let v = &odd[(i * 4 + k * 7 + p.len()) % odd.len()]; let v = v.as_str().map_or_else(|| v.to_string(), str::to_string); if v.len() < 4000 { asks.push((m.clone(), format!("{at}?{n}={}", enc(&v)), Value::Null)); } } }
            continue;
        }
        let f = fields(&doc, &p, &m); if !f.is_empty() { described += 1; }
        for (i, n) in f.iter().enumerate() { for k in 0..5 { let mut b = Map::new(); b.insert(n.clone(), odd[(i * 5 + k * 7 + p.len()) % odd.len()].clone()); asks.push((m.clone(), at.clone(), b.into())); } }
        for k in 0..6 { let b: Map<String, Value> = f.iter().enumerate().map(|(i, n)| (n.clone(), odd[(i * 3 + k * 11) % odd.len()].clone())).collect(); asks.push((m.clone(), at.clone(), b.into())); }
        for b in [json!([]), json!("x"), json!(1)] { asks.push((m.clone(), at.clone(), b)); }
    }
    let n = asks.len(); assert!(described > 150 && n > 3000, "{described} routes, {n} tries");
    let mut bad = BTreeSet::new(); let mut seen = std::collections::BTreeMap::new(); for (a, s, b) in with_session(&t, asks).await { *seen.entry(s.as_u16()).or_insert(0) += 1; if s.is_server_error() && s != S::SERVICE_UNAVAILABLE && s != S::BAD_GATEWAY { let a = a.split('?').next().unwrap().to_string(); bad.insert(format!("{a} → {s} {}", b.chars().take(300).collect::<String>())); } }
    println!("{n} tries: {seen:?}");
    // Counted, so that a pass can't come from being turned away at the door. Which tries meet a record another one changed first (409) depends on their order.
    let read = |c: u16| seen.get(&c).copied().unwrap_or(0); assert!(read(429) + read(401) + read(403) < n / 20, "{seen:?}"); assert!(read(200) + read(201) + read(409) > n / 20 && read(422) + read(400) > n / 5, "{seen:?}"); assert!(bad.is_empty(), "{} kinds of odd input broke a route:\n{}", bad.len(), bad.into_iter().collect::<Vec<_>>().join("\n"));
}
/// As `all`, and says what was sent when something broke.
async fn with_session(t: &T, asks: Vec<(String, String, Value)>) -> Vec<(String, S, String)> {
    use futures::StreamExt;
    futures::stream::iter(asks).map(|(m, p, b)| async move {
        let short: String = b.to_string().chars().take(220).collect(); let (s, v) = match tokio::time::timeout(std::time::Duration::from_secs(20), t.req(m.parse().unwrap(), &p, b)).await { Ok(x) => x, Err(_) => (S::GATEWAY_TIMEOUT, Value::Null) };
        (format!("{m} {p}"), s, format!("{v} ← {} {short}", p.split('?').nth(1).unwrap_or("")))
    }).buffer_unordered(8).collect().await
}

fn form(name: &str, bytes: &[u8]) -> (String, Vec<u8>) {
    let mut b = format!("--XX\r\ncontent-disposition: form-data; name=\"file\"; filename=\"{name}\"\r\ncontent-type: text/html\r\n\r\n").into_bytes(); b.extend_from_slice(bytes); b.extend_from_slice(b"\r\n--XX--\r\n");
    ("multipart/form-data; boundary=XX".into(), b)
}
async fn upload(t: &T, name: &str, bytes: &[u8]) -> (S, Value) {
    let (ty, b) = form(name, bytes);
    let r = t.router.clone().oneshot(Request::post("/api/v1/files").header(header::COOKIE, &t.cookie).header("x-keystead", "1").header(header::CONTENT_TYPE, ty).body(Body::from(b)).unwrap()).await.unwrap();
    let s = r.status(); let b = axum::body::to_bytes(r.into_body(), 1 << 22).await.unwrap(); (s, serde_json::from_slice(&b).unwrap_or(Value::Null))
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_file_is_never_more_than_a_file() {
    let t = boot().await; let page = b"<html><script>alert(document.cookie)</script></html>"; let root = std::path::PathBuf::from(&t.app.cfg.data_dir);
    // Anything a browser would run comes as a download; what may open is kept from running anything.
    for (name, opens) in [("a.html", false), ("a.svg", false), ("a.xhtml", false), ("a.xml", false), ("a.js", false), ("a.htm.png", true), ("a.png.html", false), ("a.pdf", true), ("a.txt", true), ("a", false), ("a.shtml", false), ("a.mht", false), ("a.hta", false)] {
        let (s, f) = upload(&t, name, page).await; assert_eq!(s, S::CREATED, "{name} {f}"); let id = f["id"].as_str().unwrap();
        let r = t.router.clone().oneshot(Request::get(format!("/api/v1/files/{id}/content")).header(header::COOKIE, &t.cookie).body(Body::empty()).unwrap()).await.unwrap(); let h = |k: &str| r.headers().get(k).map(|v| v.to_str().unwrap().to_string()).unwrap_or_default();
        assert_eq!(r.status(), S::OK); assert_eq!(h("content-disposition").starts_with("inline"), opens, "{name}: {}", h("content-disposition")); assert_eq!(h("x-content-type-options"), "nosniff", "{name}"); assert!(h("content-security-policy").starts_with("default-src 'none'"), "{name}"); assert!(name.ends_with("pdf") || h("content-security-policy").contains("sandbox"), "{name}");
        // A new name doesn't turn a download into a page either.
        let (s, _) = t.req(Method::PATCH, &format!("/files/{id}"), json!({"name": "now.html"})).await; if s.is_success() { let r = t.router.clone().oneshot(Request::get(format!("/api/v1/files/{id}/content")).header(header::COOKIE, &t.cookie).body(Body::empty()).unwrap()).await.unwrap(); assert!(r.headers()["content-disposition"].to_str().unwrap().starts_with("attachment")); }
    }
    // Names that want to leave the folder, or to write a header of their own.
    for name in ["../../../evil.txt", "..\\..\\evil.txt", "/etc/evil.txt", "a%2f..%2fevil.txt", "x\u{0}evil.txt", "..", "con\u{7}.txt", "\u{202e}gpj.exe"] {
        let (s, f) = upload(&t, name, b"x").await; if s.is_client_error() { continue; } assert_eq!(s, S::CREATED, "{name}: {f}"); let n = f["name"].as_str().unwrap(); assert!(!n.contains(['/', '\\', '\0', '\r', '\n']) && n != ".." && !n.is_empty(), "{n}");
    }
    let mut outside = vec![]; let mut look = vec![root.clone()]; while let Some(d) = look.pop() { for e in std::fs::read_dir(d).unwrap().flatten() { let p = e.path(); if p.is_dir() { look.push(p) } else if p.to_string_lossy().contains("evil") { outside.push(p) } } } assert!(outside.is_empty(), "{outside:?}"); assert!(!root.parent().unwrap().join("evil.txt").exists());
}
fn packed(entries: &[(&str, usize)]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![])); let zero = vec![b'a'; 1 << 20];
    for (n, mb) in entries { z.start_file(*n, zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).large_file(true)).unwrap(); for _ in 0..*mb { z.write_all(&zero).unwrap(); } }
    z.finish().unwrap().into_inner()
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_archive_that_unpacks_to_a_mountain_is_turned_away() {
    let t = boot().await; let book = packed(&[("[Content_Types].xml", 1), ("xl/workbook.xml", 1500)]); assert!(book.len() < 4 << 20, "{}", book.len());
    let at = std::time::Instant::now(); let (ty, b) = form("small.xlsx", &book);
    let r = t.router.clone().oneshot(Request::post("/api/v1/import/analyze").header(header::COOKIE, &t.cookie).header("x-keystead", "1").header(header::CONTENT_TYPE, ty).body(Body::from(b)).unwrap()).await.unwrap(); assert!(r.status().is_client_error(), "{}", r.status());
    let r = t.router.clone().oneshot(Request::post("/api/v1/bulk/import?target=companies").header(header::COOKIE, &t.cookie).header("x-keystead", "1").header(header::CONTENT_TYPE, "application/octet-stream").body(Body::from(packed(&[("../../companies.csv", 1), ("x/projects.csv", 300)]))).unwrap()).await.unwrap(); assert!(!r.status().is_server_error(), "{}", r.status());
    assert!(at.elapsed().as_secs() < 60, "{:?}", at.elapsed());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_guessed_link_opens_nothing() {
    let t = boot().await; fill(&t, MARK).await; let known = ids(&t).await; let mut nobody = t.fork(); nobody.cookie = String::new(); let good = t.post("/share-links", json!({"object_type": "dashboard", "object_id": known["dashboards"]})).await; let token = good["token"].as_str().map(str::to_string).unwrap_or_else(|| good["url"].as_str().unwrap().rsplit('/').next().unwrap().to_string());
    assert!(token.len() >= 22, "{token}"); assert_eq!(nobody.req(Method::POST, &format!("/public/share/{token}"), json!({})).await.0, S::OK);
    let mut flipped = token.clone(); let last = flipped.pop().unwrap(); flipped.push(if last == 'a' { 'b' } else { 'a' }); let cut = &token[..token.len() - 1]; let upper = token.to_uppercase(); let long = "a".repeat(5000);
    let mut guesses: Vec<String> = [flipped.as_str(), cut, &upper, &long, "%00", "%25", "null", "undefined", "%27%20or%201%3D1", "..%2f..%2fme", "%F0%9F%98%80", "%FF"].iter().map(|s| s.to_string()).collect(); guesses.push(known["dashboards"].clone()); guesses.push(good["id"].as_str().unwrap().to_string());
    let mut asks = vec![];
    // The good token of a dashboard is tried on every other kind of door as well.
    for (m, p) in routes().into_iter().filter(|(_, p)| p.starts_with("/public/") && p.contains('{')) { let other = !p.starts_with("/public/share/"); for g in guesses.iter().chain(other.then_some(&token)) { asks.push((m.clone(), p.replace("{token}", g).replace("{slug}", g).replace("{id}", &known["projects"]).replace("{entry_id}", &known["projects"]), if m == "GET" { Value::Null } else { json!({}) })); } }
    let n = asks.len(); assert!(n > 200, "{n}");
    // Which sites may show a link inside themselves: always answered, and empty for a wrong one, so it doesn't tell which links exist.
    let bad: Vec<String> = all(&nobody, asks).await.into_iter().filter(|(a, _, b)| !(a.ends_with("/frame") && b == r#"{"sites":[]}"#)).filter(|(_, s, b)| !s.is_client_error() || b.contains(MARK)).map(|(a, s, b)| format!("{} → {s} {}", a.chars().take(120).collect::<String>(), b.chars().take(160).collect::<String>())).collect(); assert!(bad.is_empty(), "{}", bad.join("\n"));
    // Taken back means gone, at once and for everything under it.
    t.del(&format!("/share-links/{}", good["id"].as_str().unwrap())).await; for (m, p) in [(Method::POST, ""), (Method::GET, "/file")] { let (s, b) = nobody.req(m.clone(), &format!("/public/share/{token}{p}"), if m == Method::POST { json!({}) } else { Value::Null }).await; assert!(s.is_client_error() && !b.to_string().contains(MARK), "{p}: {s} {b}"); }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn text_that_carries_code_stays_text() {
    let t = boot().await; let evil = "=HYPERLINK(\"http://x.example\",\"go\")<script>alert(1)</script>";
    let c = t.post("/r/companies", json!({"name": evil})).await; for n in ["+1+1", "@SUM(1)", "-2+3", "\t=1", "\r=1"] { t.post("/r/companies", json!({"name": format!("{n} x")})).await; } t.post("/r/projects", json!({"name": evil, "company_id": c["id"]})).await;
    // No address may run something when it is clicked.
    let mut wrong = vec![];
    for def in keystead_core::registry::REGISTRY.iter() { for f in def.fields.iter().filter(|f| f.name.ends_with("url") || f.name == "website") { for u in ["javascript:alert(1)", " JaVaScRiPt:alert(1)", "java\tscript:alert(1)", "data:text/html,<script>1</script>", "vbscript:x"] {
        let mut b = Map::new(); b.insert(f.name.into(), u.into()); for n in ["name", "title", "first_name"] { if def.fields.iter().any(|f| f.name == n) { b.insert(n.into(), "x".into()); } }
        let (s, v) = t.req(Method::POST, &format!("/r/{}", def.key), b.into()).await; if s.is_success() && v[f.name].as_str().is_some_and(|x| x.to_lowercase().replace(['\t', ' '], "").contains("script:") || x.starts_with("data:")) { wrong.push(format!("{}.{} kept {u:?}", def.key, f.name)); }
    } } }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    let b = kit::board(&t, "main").await; kit::item(&t, &b, json!({"name": evil})).await; kit::item(&t, &b, json!({"name": "@SUM(1)"})).await;
    // Spreadsheet programs run cells that begin with these.
    for p in ["/r/companies?format=csv".to_string(), "/r/projects?format=csv".into(), format!("/boards/{}/export?format=csv", b.id), "/org/audit-log/export?format=csv".into()] {
        let r = t.router.clone().oneshot(Request::get(format!("/api/v1{p}")).header(header::COOKIE, &t.cookie).body(Body::empty()).unwrap()).await.unwrap(); let csv = r.headers().get(header::CONTENT_TYPE).is_some_and(|v| v.to_str().unwrap().contains("csv")); assert!(csv, "{p}: {}", r.status());
        let b = axum::body::to_bytes(r.into_body(), 1 << 24).await.unwrap(); let mut rd = csv::ReaderBuilder::new().flexible(true).from_reader(&b[..]); let mut n = 0;
        for row in rd.records() { for c in row.unwrap().iter() { n += 1; assert!(!c.starts_with(['=', '+', '@', '\t', '\r']) && !(c.starts_with('-') && c.parse::<f64>().is_err()), "{p}: {c:?}"); } } println!("{p}: {n} cells");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn no_question_holds_the_database_for_ever() {
    let t = boot().await; let all: Vec<String> = { let mut v = vec![]; for _ in 0..5 { v.push(sqlx::query_scalar("select current_setting('statement_timeout')").fetch_one(&t.app.pool).await.unwrap()); } v };
    assert!(all.iter().all(|x| x == keystead_server::LONGEST), "{all:?}");
    // What the caller reads when it happens.
    let mut x = t.app.pool.begin().await.unwrap(); sqlx::query("set local statement_timeout = 50").execute(&mut *x).await.unwrap(); let e = sqlx::query("select pg_sleep(5)").execute(&mut *x).await.unwrap_err();
    let r = axum::response::IntoResponse::into_response(keystead_server::error::Error::from(e)); assert_eq!(r.status(), S::BAD_REQUEST);
}

#[tokio::test(flavor = "multi_thread")]
async fn emails_carry_text_and_never_code() {
    let t = boot().await; let bad = "<img src=x onerror=alert(1)>\"'><a href=\"javascript:alert(1)\">";
    t.patch("/org", json!({"name": format!("Org {bad}")})).await;
    let c = t.post("/r/companies", json!({"name": format!("Client {bad}"), "email": "pay@client.example"})).await; let p = t.post("/r/projects", json!({"name": format!("Work {bad}"), "company_id": c["id"]})).await;
    let d = t.post("/r/documents", json!({"kind": "invoice", "company_id": c["id"], "project_id": p["id"], "title": format!("Bill {bad}")})).await; let doc = d["id"].as_str().unwrap();
    t.put(&format!("/documents/{doc}/lines"), json!([{"name": bad, "quantity": 1, "unit_price": 100, "tax_rate": 0}])).await;
    t.post(&format!("/documents/{doc}/send"), json!({"to": "pay@client.example", "subject": format!("Bill\r\nBcc: all@example.com {bad}"), "message": format!("Hello {bad}\n\n<script>alert(1)</script>")})).await;
    t.post("/org/invites", json!({"email": "new@client.example", "role": "member"})).await;
    let b = t.post("/boards", json!({"name": format!("Board {bad}")})).await; t.post(&format!("/boards/{}/guests", b["id"].as_str().unwrap()), json!({"email": "gil@outside.example"})).await;
    let m = kit::join(&t, "mia@client.example", "member").await; let i = t.post(&format!("/boards/{}/items", b["id"].as_str().unwrap()), json!({"name": format!("Item {bad}")})).await;
    t.put(&format!("/boards/{}/members", b["id"].as_str().unwrap()), json!([{"user_id": m.user, "access": "editor"}])).await; t.post("/updates", json!({"object_type": "item", "object_id": i["id"], "body_text": format!("@mia {bad}"), "mentions": [m.user]})).await;
    kit::sql(&t, "do $$ declare n int; begin
        select count(distinct to_email) into n from email_outbox where body_html is not null; if n < 3 then raise exception 'only % people were written to', n; end if;
        if not exists (select 1 from email_outbox where body_html like '%&lt;img src=x onerror%') then raise exception 'the text itself is missing'; end if;
        if exists (select 1 from email_outbox where body_html ~* '<(img|script|iframe|svg|object|form)' or body_html ~* 'href=\"(?!https?://)' or body_html ~* '<[a-z][^>]* on[a-z]+=') then raise exception 'code in an email'; end if;
        if exists (select 1 from email_outbox where subject ~ '[\\r\\n]') then raise exception 'a line break in a subject'; end if; end $$").await;
}
