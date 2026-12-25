//! Invoices and quotes as files, in the organisation's own designs, and the mail that carries them.
mod common;
#[path = "common/biz.rs"] mod biz;
use axum::{body::Body, http::{Method, Request, StatusCode}};
use biz::{id, uid};
use common::{T, boot};
use serde_json::{Value, json};
use std::io::{Read, Write};
use tower::ServiceExt;

async fn raw(t: &T, m: Method, path: &str, body: Value) -> (StatusCode, String, Vec<u8>) {
    let r = Request::builder().method(m).uri(format!("/api/v1{path}")).header("cookie", &t.cookie).header("x-keystead", "1").header("content-type", "application/json");
    let res = t.router.clone().oneshot(r.body(if body.is_null() { Body::empty() } else { Body::from(body.to_string()) }).unwrap()).await.unwrap();
    let how = res.headers().get("content-disposition").map(|h| h.to_str().unwrap().to_string()).unwrap_or_default();
    (res.status(), how, axum::body::to_bytes(res.into_body(), 1 << 26).await.unwrap().to_vec())
}
/// What an independent reader (poppler) finds in the file.
fn words(pdf: &[u8]) -> String {
    assert!(pdf.starts_with(b"%PDF"), "{}", String::from_utf8_lossy(&pdf[..pdf.len().min(300)]));
    let mut c = std::process::Command::new("pdftotext").args(["-layout", "-", "-"]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().expect("poppler is needed for these tests");
    c.stdin.take().unwrap().write_all(pdf).unwrap(); String::from_utf8(c.wait_with_output().unwrap().stdout).unwrap()
}
async fn pdf(t: &T, d: &Value, q: &str) -> String { let (s, _, b) = raw(t, Method::GET, &format!("/documents/{}/file{q}", id(d)), Value::Null).await; assert_eq!(s, StatusCode::OK, "{}", String::from_utf8_lossy(&b)); words(&b) }
async fn design(t: &T, name: &str) -> Value { t.get("/r/document_designs?limit=50").await["data"].as_array().unwrap().iter().find(|d| d["name"] == name).unwrap_or_else(|| panic!("no design {name}")).clone() }

#[tokio::test]
async fn the_same_invoice_as_pdf_word_and_web() {
    let t = boot().await; let c = t.company("Globex & <Sons>").await; let i = t.doc("invoice", &c, &[("Workshops", 10.0, 120.0, 20.0), ("Travel", 1.0, 96.0, 10.0)]).await;
    t.sql(&format!("update document_lines set unit_cost = 77.77 where document_id = '{}'", id(&i))).await;
    let text = pdf(&t, &i, "").await;
    for w in ["Invoice", "Draft", "Globex & <Sons>", "Workshops", "1,200.00", "Tax 20", "240.00", "Tax 10", "9.60", "1,545.60"] { assert!(text.contains(w), "{w} is missing: {text}"); }
    assert!(!text.contains("77.77"), "what it cost us must never show");
    let (_, how, html) = raw(&t, Method::GET, &format!("/documents/{}/file?format=html", id(&i)), Value::Null).await; let html = String::from_utf8(html).unwrap();
    assert!(how.starts_with("attachment") && html.contains("Globex &amp; &lt;Sons&gt;") && html.contains("1,545.60") && !html.contains("77.77"));
    let (_, how, docx) = raw(&t, Method::GET, &format!("/documents/{}/file?format=docx", id(&i)), Value::Null).await; assert!(how.contains(".docx"));
    let mut xml = String::new(); zip::ZipArchive::new(std::io::Cursor::new(docx)).unwrap().by_name("word/document.xml").unwrap().read_to_string(&mut xml).unwrap(); assert!(xml.contains("1,545.60") && xml.contains("Workshops") && !xml.contains("77.77"));
    assert_eq!(raw(&t, Method::GET, &format!("/documents/{}/file?format=exe", id(&i)), Value::Null).await.0, StatusCode::BAD_REQUEST);
    // Only people who may see money, and only their own organisation.
    let m = t.member("mel", "member", &[]).await; assert_eq!(raw(&m, Method::GET, &format!("/documents/{}/file", id(&i)), Value::Null).await.0, StatusCode::FORBIDDEN);
    assert_eq!(raw(&m, Method::POST, "/document-designs/preview", json!({"design": {}})).await.0, StatusCode::FORBIDDEN);
    let mut o = t.fork(); o.signup("other@example.com", "Other").await; assert_eq!(raw(&o, Method::GET, &format!("/documents/{}/file", id(&i)), Value::Null).await.0, StatusCode::NOT_FOUND);
    assert_eq!(o.get("/r/document_designs").await["total"], 6, "a new organisation starts with ready-made designs");
}

#[tokio::test]
async fn own_design_words_and_texts() {
    let t = boot().await; let c = t.company("Globex").await;
    let own = json!({"type": "doc", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "Dear {{company.name}}, for {{document.total}}"}]}]});
    let d = t.post("/r/document_designs", json!({"name": "German", "before": own, "settings": {"layout": "letter", "language": "de", "columns": ["amount"], "words": {"subtotal": "Netto"}, "show": {"bank": false}}})).await;
    let i = t.doc("invoice", &c, &[("Beratung", 10.0, 120.0, 19.0)]).await; let p = format!("/r/documents/{}", id(&i)); t.patch(&p, json!({"design_id": d["id"]})).await;
    let text = pdf(&t, &i, "").await; for w in ["Rechnung", "Entwurf", "Dear Globex, for 1.428,00", "Netto", "Gesamtbetrag", "USt. 19"] { assert!(text.contains(w), "{w} is missing: {text}"); } assert!(!text.contains("Einzelpreis"));
    for (k, bad) in [("settings", json!({"columns": ["unit_cost"]})), ("settings", json!({"layout": "x"})), ("before", json!({"type": "paragraph"})), ("kinds", json!(["letter"]))] { t.fails(Method::POST, "/r/document_designs", json!({"name": "Bad", k: bad}), 422).await; }
    // What a client has doesn't change when the design does; what is still a draft does.
    let other = t.doc("invoice", &c, &[("Beratung", 1.0, 1.0, 0.0)]).await; t.patch(&format!("/r/documents/{}", id(&other)), json!({"design_id": d["id"]})).await;
    t.act(&i, "send", json!({"silent": true})).await; t.patch(&format!("/r/document_designs/{}", id(&d)), json!({"settings": {"layout": "modern", "language": "fr"}})).await;
    assert!(pdf(&t, &i, "").await.contains("Rechnung")); assert!(pdf(&t, &other, "").await.contains("Facture")); t.fails(Method::PATCH, &p, json!({"design_id": null}), 409).await;
    // Another design can be tried on it without changing it.
    let modern = design(&t, "Modern").await; assert!(pdf(&t, &i, &format!("?design_id={}", id(&modern))).await.contains("Amount")); assert_eq!(raw(&t, Method::GET, &format!("/documents/{}/file?design_id={}", id(&i), id(&c)), Value::Null).await.0, StatusCode::NOT_FOUND);
    // A quote moved back to draft follows its design again.
    let q = t.doc("quote", &c, &[("Beratung", 1.0, 1.0, 0.0)]).await; t.patch(&format!("/r/documents/{}", id(&q)), json!({"design_id": d["id"]})).await; t.act(&q, "send", json!({"silent": true})).await; t.patch(&format!("/r/documents/{}", id(&q)), json!({"status": "draft"})).await;
    t.patch(&format!("/r/document_designs/{}", id(&d)), json!({"settings": {"language": "es"}})).await; assert!(pdf(&t, &q, "").await.contains("Presupuesto"));
    // One default at a time, and an example for a design that isn't saved.
    t.patch(&format!("/r/document_designs/{}", id(&d)), json!({"is_default": true})).await; assert_eq!(design(&t, "Classic").await["is_default"], false);
    let before = t.get("/r/companies").await["total"].clone(); let (s, _, b) = raw(&t, Method::POST, "/document-designs/preview", json!({"design": {"settings": {"layout": "compact", "hours": "entries"}}})).await; let text = words(&b);
    assert!(s.is_success() && text.contains("Harbour & Sons") && text.contains("Hours in detail"), "{text}"); assert_eq!(t.get("/r/companies").await["total"], before, "the example leaves nothing behind");
    assert_eq!(raw(&t, Method::POST, "/document-designs/preview", json!({"document_id": i["id"], "design": {"settings": {"layout": "odd"}}})).await.0, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn mail_carries_the_file() {
    let t = boot().await; let c = t.company("Globex").await; let k = t.post("/r/contacts", json!({"first_name": "Ada", "last_name": "Example", "company_id": c["id"], "email": "ada@client.example"})).await;
    let i = t.doc("invoice", &c, &[("Work", 1.0, 100.0, 0.0)]).await; t.patch(&format!("/r/documents/{}", id(&i)), json!({"contact_id": k["id"]})).await;
    let l = t.get(&format!("/documents/{}/letter", id(&i))).await; assert_eq!(l["to"], "ada@client.example"); assert!(l["message"].as_str().unwrap().starts_with("Hello Ada,")); assert_eq!(l["missing"], json!(["document.number"])); assert_eq!(l["subject"], "Invoice [number] from Acme");
    t.refuse(&i, "send", json!({"cc": ["nonsense"]}), 422).await; assert_eq!(t.reload("documents", &i).await["status"], "draft", "a refused mail leaves the invoice as it was");
    let v = t.act(&i, "send", json!({"cc": ["boss@client.example", " "], "bcc": ["books@acme.example"], "subject": "Your invoice", "message": "As agreed in [number].", "exact": true, "attach": ["pdf", "docx"]})).await; let number = v["number"].as_str().unwrap().to_string();
    type Row = (String, Vec<String>, Vec<String>, String, String, Vec<uuid::Uuid>);
    let mut tx = t.system().await; let m: Row = sqlx::query_as("select to_email, cc, bcc, subject, body_text, file_ids from email_outbox where related_id = $1").bind(uid(id(&i))).fetch_one(&mut *tx.c).await.unwrap();
    assert_eq!((m.0.as_str(), m.1, m.2, m.3.as_str(), m.5.len()), ("ada@client.example", vec!["boss@client.example".to_string()], vec!["books@acme.example".to_string()], "Your invoice", 2)); assert!(m.4.contains(&format!("As agreed in {number}.")) && !m.4.contains("Total:"));
    let files = t.get(&format!("/files?object_type=document&object_id={}", id(&i))).await; let names: Vec<&str> = files["data"].as_array().unwrap().iter().map(|f| f["name"].as_str().unwrap()).collect(); assert!(names.contains(&format!("{number} Globex.pdf").as_str()), "{names:?}");
    let (_, _, b) = raw(&t, Method::GET, &format!("/files/{}/content", m.5[0]), Value::Null).await; let text = words(&b); assert!(text.contains(&number) && !text.contains("Draft"), "what is attached is the invoice as issued: {text}");
    // Nobody is given an address: the design's own words go out, with the figures filled in.
    let r = t.act(&i, "remind", json!({"attach": []})).await; assert_eq!(r["emailed_to"], "ada@client.example");
    let b: String = sqlx::query_scalar("select body_text from email_outbox where related_id = $1 order by created_at desc limit 1").bind(uid(id(&i))).fetch_one(&mut *tx.c).await.unwrap(); assert!(b.contains("Hello Ada,") && b.contains("100.00") && b.contains(&number), "{b}");
    // Whoever has the link can take the file with them, if they know the password.
    let s = t.post("/share-links", json!({"object_type": "document", "object_id": i["id"], "password": "open sesame"})).await; let path = format!("/public/share/{}/file", s["url"].as_str().unwrap().rsplit('/').next().unwrap());
    assert_eq!(raw(&t, Method::POST, &path, json!({})).await.0, StatusCode::UNPROCESSABLE_ENTITY); let (s, how, b) = raw(&t, Method::POST, &path, json!({"password": "open sesame"})).await; assert!(s.is_success() && how.starts_with("attachment") && words(&b).contains(&number));
}

#[tokio::test]
async fn hours_of_several_projects_on_one_invoice() {
    let t = boot().await; let c = t.company("Globex").await; let other = t.company("Initech").await;
    let mut ps = vec![]; for (n, c) in [("Alpha", &c), ("Beta", &c), ("Gamma", &other)] { ps.push(t.post("/r/projects", json!({"name": n, "company_id": c["id"], "billing": "time_materials"})).await); }
    for (p, note, m) in [(0, "Kick-off", 90), (0, "Report", 30), (1, "Review", 60), (2, "Other client", 60)] { t.post("/r/time_entries", json!({"project_id": ps[p]["id"], "minutes": m, "note": note, "billable": true, "date": t.today().await})).await; }
    t.sql("update time_entries set bill_rate = 100").await;
    let ids = |v: &[usize]| v.iter().map(|i| ps[*i]["id"].clone()).collect::<Vec<_>>();
    t.fails(Method::POST, "/invoices/from-work", json!({"project_ids": ids(&[0, 2])}), 422).await; t.fails(Method::POST, "/invoices/from-work", json!({}), 422).await;
    let d = design(&t, "Hours in detail").await; let i = t.post("/invoices/from-work", json!({"project_ids": ids(&[0, 1]), "group_by": "entry", "design_id": d["id"]})).await;
    assert_eq!((i["total"].as_f64(), &i["project_id"], i["title"].as_str()), (Some(300.0), &Value::Null, Some("Alpha, Beta")));
    let ls = t.get(&format!("/documents/{}/full", id(&i))).await["lines"].clone(); let got: Vec<_> = ls.as_array().unwrap().iter().map(|l| (l["section"].as_str().unwrap(), l["name"].as_str().unwrap())).collect();
    assert_eq!(got, [("Alpha", "Kick-off"), ("Alpha", "Report"), ("Beta", "Review")]); assert!(ls[0]["description"].as_str().unwrap().ends_with("· Owner"));
    let text = pdf(&t, &i, "").await; for w in ["Alpha", "200.00", "Beta", "Hours in detail", "Kick-off", "1.50", "3.00"] { assert!(text.contains(w), "{w} is missing: {text}"); }
    // One project still works as before, and nothing is billed twice.
    t.fails(Method::POST, "/invoices/from-work", json!({"project_id": ps[0]["id"]}), 409).await; assert_eq!(t.post("/invoices/from-work", json!({"project_id": ps[2]["id"], "group_by": "none"})).await["total"].as_f64(), Some(100.0));
}
