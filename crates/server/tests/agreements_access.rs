//! Who sees what, in every way out of the system; drafting, approval, readiness, templates and context.
mod common;
#[path = "common/biz.rs"] mod biz;
#[path = "common/sign.rs"] mod sign;
use axum::{body::Body, http::{Method, Request}};
use biz::{id, uid};
use common::{T, boot, enc};
use common::Leaks as _;
use futures::StreamExt;
use serde_json::{Value, json};
use sign::person;
use tower::ServiceExt;

fn at(a: &Value, rest: &str) -> String { format!("/agreements/{}{rest}", id(&a["agreement"])) }
async fn mcp(t: &T, tool: &str, args: Value) -> Value {
    let r = Request::post("/api/v1/mcp").header("cookie", &t.cookie).header("x-keystead", "1").header("content-type", "application/json").header("accept", "application/json, text/event-stream").body(Body::from(json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": tool, "arguments": args}}).to_string())).unwrap();
    let r = t.router.clone().oneshot(r).await.unwrap(); let b = axum::body::to_bytes(r.into_body(), 1 << 24).await.unwrap(); serde_json::from_slice(&b).unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&b)))
}

/// Every way someone could learn of an agreement; returns those that mention the word.
async fn leaks(t: &T, a: &Value, company: &Value, word: &str) -> Vec<String> {
    let aid = id(&a["agreement"]); let cid = id(company); let mut out = vec![];
    let rel = |r: &str| format!("/r/{r}?filter={}", enc(json!({"field": "agreement_id", "op": "eq", "value": aid})));
    let mut gets = vec![format!("/r/agreements/{aid}"), "/r/agreements".into(), format!("/r/agreements?filter={}", enc(json!({"field": "title", "op": "contains", "value": word}))), rel("agreement_recipients"), rel("agreement_fields"), rel("obligations"), "/r/obligations".into(), at(a, "/full"), at(a, "/events"), at(a, "/verify"), at(a, "/versions/1"), at(a, "/preview.pdf"), at(a, "/check"),
        format!("/search?q={word}"), format!("/graph/company/{cid}"), format!("/graph/agreement/{aid}"), format!("/context/company/{cid}"), format!("/context/agreement/{aid}"), "/events".into(), format!("/events?object_type=agreement&object_id={aid}"), format!("/files?object_type=agreement&object_id={aid}"), format!("/updates?object_type=agreement&object_id={aid}"), "/trash".into()];
    if let Some(f) = a["versions"][0]["pdf_file_id"].as_str() { gets.push(format!("/files/{f}/content")); }
    for p in gets { let r = t.bytes(&p).await; if String::from_utf8_lossy(&r.bytes).contains(word) || (p.ends_with(".pdf") || p.contains("/content")) && r.status == 200 { out.push(p); } }
    let (_, q) = t.req(Method::POST, "/query", json!({"source": "agreements", "measure": {"agg": "count"}, "group_by": [{"field": "title"}]})).await; if q.to_string().contains(word) { out.push("/query".into()); }
    let (_, q) = t.req(Method::POST, "/query", json!({"source": "agreement_recipients", "measure": {"agg": "count"}, "group_by": [{"field": "name"}]})).await; if q.to_string().contains(word) { out.push("/query recipients".into()); }
    for (tool, args) in [("get_agreement", json!({"id": aid})), ("get_context", json!({"type": "company", "id": cid})), ("list_records", json!({"resource": "agreements"})), ("get_record", json!({"resource": "agreements", "id": aid})), ("search", json!({"q": word})), ("traverse_graph", json!({"type": "company", "id": cid}))] { if mcp(t, tool, args).await.to_string().contains(word) { out.push(format!("mcp {tool}")); } }
    out
}

#[tokio::test]
async fn private_agreements_stay_private_everywhere() {
    let t = boot().await; let c = t.company("Globex").await; keystead_server::spawn_workers(&t.app);
    let (ann, bob) = (t.member("ann", "member", &[]).await, t.member("bob", "member", &[]).await); let viewer = t.member("vic", "viewer", &[]).await; let guest = t.member("gus", "guest", &[]).await;
    let mut other = t.fork(); other.signup("else@example.com", "Other").await;
    // Someone listens live before anything happens.
    let r = Request::get("/api/v1/events/stream").header("cookie", &bob.cookie).body(Body::empty()).unwrap(); let mut live = bob.router.clone().oneshot(r).await.unwrap().into_body().into_data_stream();
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    let mut p = person("Zebra", 1); p["email"] = json!("zebra@sign.example"); let a = ann.sent(json!({"title": "Zebra secret", "company_id": c["id"]}), &[p]).await; assert_eq!(a["agreement"]["owner_id"], json!(ann.user));
    ann.post("/r/obligations", json!({"agreement_id": a["agreement"]["id"], "title": "Zebra duty"})).await;
    // The stream names records by id; a public one afterwards shows that everything before it was delivered or held back.
    let last = id(&t.post("/r/companies", json!({"name": "Last"})).await).to_string(); let mut heard = String::new();
    tokio::time::timeout(std::time::Duration::from_secs(60), async { while !heard.contains(&last) { heard += &String::from_utf8_lossy(&live.next().await.unwrap().unwrap()); } }).await.unwrap_or_else(|_| panic!("nothing was delivered"));
    assert!(!heard.contains("Zebra") && !heard.contains(id(&a["agreement"])), "live events: {heard}"); drop(live);
    let own = leaks(&ann, &a, &c, "Zebra").await; assert!(own.len() > 20, "the check itself has to find things: {own:?}");
    for (who, m) in [("a colleague", &bob), ("a viewer", &viewer), ("a guest", &guest), ("another organisation", &other)] { let l = leaks(m, &a, &c, "Zebra").await; assert!(l.is_empty(), "{who} sees it through {l:?}"); }
    // Nor can they act on it, or point their own records at it.
    for (m, path, body) in [(Method::POST, "/void", json!({"reason": "x"})), (Method::POST, "/remind", json!({})), (Method::POST, "/duplicate", json!({})), (Method::PUT, "/recipients", json!([])), (Method::POST, "/save-as-template", json!({}))] { bob.fails(m, &at(&a, path), body, 404).await; }
    let room = bob.post("/r/rooms", json!({"name": "Bob's"})).await; bob.fails(Method::POST, "/r/room_entries", json!({"room_id": room["id"], "kind": "agreement", "ref_id": a["agreement"]["id"]}), 422).await;
    // A manager sees it; so does a collaborator, and everyone once it's for the team.
    assert!(leaks(&t, &a, &c, "Zebra").await.len() > 20);
    ann.patch(&format!("/r/agreements/{}", id(&a["agreement"])), json!({"collaborator_ids": [bob.user]})).await; assert!(leaks(&bob, &a, &c, "Zebra").await.len() > 20);
    ann.patch(&format!("/r/agreements/{}", id(&a["agreement"])), json!({"visibility": "team"})).await; assert!(leaks(&viewer, &a, &c, "Zebra").await.len() > 10); viewer.fails(Method::POST, &at(&a, "/void"), json!({"reason": "x"}), 403).await; assert!(leaks(&guest, &a, &c, "Zebra").await.is_empty());
    assert!(leaks(&other, &a, &c, "Zebra").await.is_empty());
}

#[tokio::test]
async fn being_asked_to_sign_shows_the_document_not_the_work_on_it() {
    let t = boot().await; let ann = t.member("ann", "member", &[]).await; let mut p = person("Ann", 1); p["user_id"] = json!(ann.user); let a = t.sent(json!({}), &[p, person("Bob", 2)]).await;
    let v = ann.get(&at(&a, "/full")).await; assert!(v["events"].as_array().unwrap().is_empty()); assert!(!v.to_string().contains("bob@sign.example")); assert_eq!(v["can"]["sign"], true); assert_eq!(v["can"]["void"], false);
    ann.fails(Method::POST, &at(&a, "/void"), json!({"reason": "x"}), 403).await; ann.fails(Method::GET, &at(&a, "/check"), Value::Null, 403).await;
    let s = ann.get("/agreements/summary").await; assert_eq!(s["waiting_on_me"].as_array().map_or(s["waiting_on_me"].as_i64(), |a| Some(a.len() as i64)), Some(1), "{s}");
}

#[tokio::test]
async fn prices_need_finance() {
    let t = boot().await; let c = t.company("Globex").await; let q = t.doc("quote", &c, &[("Secret work", 1.0, 4321.0, 0.0)]).await; let a = t.post(&format!("/agreements/from-document/{}", id(&q)), json!({})).await;
    t.patch(&format!("/r/agreements/{}", id(&a["agreement"])), json!({"visibility": "team"})).await; let m = t.member("max", "member", &[]).await;
    let v = m.get(&at(&a, "/full")).await; assert!(v["document"].is_null() && !v.to_string().leaks("4321") && !v.to_string().contains("Secret work")); m.fails(Method::GET, &at(&a, "/preview.pdf"), Value::Null, 403).await; m.fails(Method::POST, &at(&a, "/send"), json!({}), 403).await; m.fails(Method::GET, &format!("/files?object_type=agreement&object_id={}", id(&a["agreement"])), Value::Null, 403).await;
    m.fails(Method::POST, "/r/agreements", json!({"title": "x", "document_id": q["id"]}), 403).await; m.fails(Method::POST, &format!("/agreements/from-document/{}", id(&q)), json!({}), 403).await;
    let ctx = m.get(&format!("/context/company/{}", id(&c))).await; assert!(ctx.get("money").is_none() && !ctx.to_string().leaks("4321")); let ctx = t.get(&format!("/context/company/{}", id(&c))).await; assert!(ctx["money"]["currency"].is_string());
}

#[tokio::test]
async fn approval_covers_exactly_what_was_approved() {
    let t = boot().await; let boss = t.member("boss", "manager", &[]).await; let ann = t.member("ann", "member", &[]).await; let a = ann.draft(json!({}), &[person("Ada", 1)]).await;
    ann.post(&at(&a, "/request-approval"), json!({"approver_ids": [boss.user], "note": "ok?"})).await; ann.fails(Method::POST, &at(&a, "/send"), json!({}), 409).await; ann.fails(Method::POST, &at(&a, "/approve"), json!({}), 403).await;
    ann.fails(Method::PATCH, &format!("/r/agreements/{}", id(&a["agreement"])), json!({"title": "Changed"}), 409).await; ann.fails(Method::PUT, &at(&a, "/recipients"), json!([]), 409).await;
    assert_eq!(boss.post(&at(&a, "/reject"), json!({"note": "No"})).await["agreement"]["status"], "draft"); ann.post(&at(&a, "/request-approval"), json!({"approver_ids": [boss.user]})).await; assert_eq!(boss.post(&at(&a, "/approve"), json!({})).await["agreement"]["status"], "approved");
    assert_eq!(ann.post(&at(&a, "/send"), json!({})).await["agreement"]["status"], "sent");
}

#[tokio::test]
async fn readiness_blocks_sending() {
    let t = boot().await; let a = t.draft(json!({"content": {"type": "doc", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "Dear {{company.name}}, {{custom.price}} and {{nonsense}}"}, {"type": "field", "attrs": {"id": "s0"}}, {"type": "field", "attrs": {"id": "n0"}}]}]}}), &[person("Ada", 1)]).await;
    let v = t.get(&at(&a, "/check")).await; assert_eq!(v["ready"], false); let p = v["problems"].to_string(); for w in ["company.name", "custom.price", "nonsense"] { assert!(p.contains(w), "{p}"); }
    let e = t.fails(Method::POST, &at(&a, "/send"), json!({}), 409).await; assert!(e.to_string().contains("custom.price")); assert!(t.mailed("Ada").await.is_none());
    let c = t.company("Globex").await; let aid = id(&a["agreement"]).to_string(); t.patch(&format!("/r/agreements/{aid}"), json!({"company_id": c["id"], "variables": {"price": "10 € <script>"}, "content": {"type": "doc", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "Dear {{company.name}}, {{custom.price}}"}, {"type": "field", "attrs": {"id": "s0"}}, {"type": "field", "attrs": {"id": "n0"}}]}]}})).await;
    // The stronger levels are never pretended.
    t.patch(&format!("/r/agreements/{aid}"), json!({"signature_level": "qualified"})).await; let v = t.get(&at(&a, "/check")).await; assert_eq!(v["problems"][0]["code"], "provider"); t.fails(Method::POST, &at(&a, "/send"), json!({}), 409).await; t.patch(&format!("/r/agreements/{aid}"), json!({"signature_level": "simple"})).await;
    // What the place's law says: wills are stopped, and a manager's reason is written down.
    t.patch(&format!("/r/agreements/{aid}"), json!({"document_type": "will", "governing_law": "IN"})).await; let v = t.get(&at(&a, "/check")).await; assert_eq!((v["ready"].clone(), v["fit"][0]["severity"].clone()), (json!(false), json!("stop"))); t.fails(Method::POST, &at(&a, "/send"), json!({}), 409).await;
    let v = t.post(&at(&a, "/send"), json!({"override_reason": "A sample for training"})).await; assert_eq!(v["agreement"]["status"], "sent"); assert_eq!(t.logged(&a, "fit_overridden").await, 1);
    // A place without rules is reported as such, and never as fine.
    let b = t.draft(json!({"governing_law": "BR"}), &[person("Bob", 1)]).await; let v = t.get(&at(&b, "/check")).await; let f = v["fit"].as_array().unwrap(); assert!(f.len() >= 2 && f.iter().all(|f| f["text"].as_str().unwrap().starts_with("Not checked") && f["checked"].is_null()), "{f:?}"); assert_eq!(v["ready"], true);
    assert!(t.get("/jurisdictions").await["places"].as_object().unwrap().len() > 15);
}

#[tokio::test]
async fn templates_make_ready_agreements() {
    let t = boot().await; let c = t.company("Globex").await; let l = t.get("/r/agreement_templates?limit=50").await; let all = l["data"].as_array().unwrap(); assert_eq!(all.len(), 6);
    for x in all { assert_eq!(x["builtin"], true); assert!(x["description"].as_str().unwrap().contains("lawyer") || x["category"] == "Forms", "{x}"); t.fails(Method::PATCH, &format!("/r/agreement_templates/{}", id(x)), json!({"name": "x"}), 409).await; }
    let nda = all.iter().find(|x| x["kind"] == "nda" || x["name"] == "Mutual NDA").unwrap();
    t.fails(Method::POST, "/agreements/from-template", json!({"template_id": nda["id"], "recipients": [{"role_key": "nobody", "name": "x"}]}), 422).await;
    let a = t.post("/agreements/from-template", json!({"template_id": nda["id"], "company_id": c["id"], "recipients": [{"role_key": "client", "name": "Ada", "email": "ada@sign.example"}], "values": {"purpose": "a project", "years": 2, "law": "Germany"}})).await;
    assert_eq!(a["agreement"]["document_type"], "nda"); assert_eq!(a["recipients"].as_array().unwrap().len(), 2); assert_eq!(a["recipients"][0]["user_id"], json!(t.user)); assert_eq!(t.get(&at(&a, "/check")).await["problems"], json!([]));
    let d = t.post(&at(&a, "/duplicate"), json!({})).await; assert_ne!(d["agreement"]["id"], a["agreement"]["id"]); assert_eq!(d["fields"].as_array().unwrap().len(), a["fields"].as_array().unwrap().len()); assert_eq!(t.get(&at(&d, "/check")).await["problems"], json!([]));
    let s = t.post(&at(&a, "/save-as-template"), json!({"name": "Ours"})).await; assert_eq!((s["name"].as_str(), s["builtin"].as_bool()), (Some("Ours"), Some(false))); assert!(!s.to_string().contains("ada@sign.example"), "templates keep roles, not people");
    let r = t.bytes(&at(&a, "/preview.pdf")).await; assert!(r.status == 200 && r.bytes.starts_with(b"%PDF"));
}

#[tokio::test]
async fn uploaded_pdfs_and_versions() {
    let t = boot().await; let a = t.draft(json!({"title": "One"}), &[person("Ada", 1)]).await; let pdf = t.bytes(&at(&a, "/preview.pdf")).await.bytes;
    let up = async |name: &str, b: &[u8]| { let (ty, b) = sign::form(&[("title", "Scan")], name, b); let r = Request::post("/api/v1/agreements/upload").header("cookie", &t.cookie).header("x-keystead", "1").header("content-type", ty).body(Body::from(b)).unwrap(); let r = t.router.clone().oneshot(r).await.unwrap(); (r.status().as_u16(), serde_json::from_slice::<Value>(&axum::body::to_bytes(r.into_body(), 1 << 24).await.unwrap()).unwrap_or_default()) };
    for bad in [&b"%PDF-1.7 nonsense"[..], b"<html>", b"", &pdf[..pdf.len() / 2]] { let (s, v) = up("x.pdf", bad).await; assert!((400..500).contains(&s), "{s} {v}"); }
    let (s, v) = up("x.pdf", &pdf).await; assert_eq!(s, 201, "{v}"); assert_eq!(v["agreement"]["format"], "pdf"); let p = person("Ann", 1); t.put(&at(&v, "/recipients"), json!([p])).await;
    t.put(&at(&v, "/fields"), json!([{"recipient_id": p["id"], "kind": "signature", "label": "Sign"}])).await; assert!(t.get(&at(&v, "/check")).await["problems"].to_string().contains("field_place"));
    t.put(&at(&v, "/fields"), json!([{"recipient_id": p["id"], "kind": "signature", "label": "Sign", "page": 1, "x": 0.1, "y": 0.7, "w": 0.3, "h": 0.08}])).await; t.post(&at(&v, "/send"), json!({})).await; t.mailed("Ann").await.unwrap().sign().await; t.jobs().await; let r = t.bytes(&at(&v, "/signed.pdf")).await; assert!(r.status == 200 && r.bytes.starts_with(&pdf), "the uploaded bytes stay as they were");
    // Anyone can check the sealed file, and a changed one fails.
    let check = async |b: &[u8]| { let (ty, b) = sign::form(&[], "x.pdf", b); let r = Request::post("/api/v1/public/verify").header("content-type", ty).body(Body::from(b)).unwrap(); let r = t.router.clone().oneshot(r).await.unwrap(); serde_json::from_slice::<Value>(&axum::body::to_bytes(r.into_body(), 1 << 24).await.unwrap()).unwrap() };
    let c = check(&r.bytes).await; assert_eq!((c["valid"].clone(), c["sealed"].clone()), (json!(true), json!(true)), "{c}"); let mut bad = r.bytes.clone(); let i = pdf.len() / 2; bad[i] ^= 1; assert_ne!(check(&bad).await["valid"], true); assert_eq!(check(&pdf).await["valid"], false);
    // Revising keeps the old version, shows the difference and kills the old link.
    let a = t.post(&at(&a, "/send"), json!({})).await; let old = t.mailed("Ada").await.unwrap(); t.post(&at(&a, "/revise"), json!({})).await; old.no(Method::GET, "", Value::Null, 404).await;
    let mut c = sign::doc(&["s0", "n0"]); c["content"][0]["content"][0]["text"] = json!("We disagree."); t.patch(&format!("/r/agreements/{}", id(&a["agreement"])), json!({"content": c})).await; t.post(&at(&a, "/send"), json!({})).await;
    let d = t.get(&at(&a, "/compare?from=1&to=2")).await.to_string(); assert!(d.contains("disagree"), "{d}"); assert!(t.get(&at(&a, "/versions/1")).await.to_string().contains("We agree"));
}

#[tokio::test]
async fn context_answers_for_people_and_agents_alike() {
    let t = boot().await; let c = t.company("Globex").await; let q = t.doc("quote", &c, &[("Work", 1.0, 100.0, 0.0)]).await; let a = t.sent(json!({"company_id": c["id"], "title": "Frame contract"}), &[person("Ada", 1)]).await;
    let v = t.get(&format!("/context/company/{}", id(&c))).await; assert_eq!(v["record"]["name"], "Globex"); assert_eq!(v["agreements"][0]["waiting_for"], json!(["Ada"])); assert!(v["links"].to_string().contains(id(&q))); assert!(v["open"].to_string().contains("Waiting for signatures")); assert!(v["recent"].to_string().contains("Frame contract")); assert!(v["actions"].as_array().unwrap().iter().all(|a| a["path"].is_string()));
    let m = mcp(&t, "get_context", json!({"type": "company", "id": c["id"]})).await; assert_eq!(m["result"]["structuredContent"]["record"], v["record"]);
    let v = t.get(&format!("/context/agreement/{}", id(&a["agreement"]))).await; let act = |n: &str| v["actions"].as_array().unwrap().iter().find(|a| a["name"] == n).unwrap().clone(); assert!(act("Remind them").get("why_not").is_none()); assert!(act("Download the signed copy")["why_not"].is_string());
    t.get(&format!("/context/document/{}", id(&q))).await; t.fails(Method::GET, &format!("/context/company/{}", uuid::Uuid::new_v4()), Value::Null, 404).await; t.fails(Method::GET, &format!("/context/nonsense/{}", id(&c)), Value::Null, 404).await;
    // An agent has to say that someone agreed.
    let d = t.draft(json!({}), &[person("Dan", 1)]).await; let r = mcp(&t, "send_agreement", json!({"id": d["agreement"]["id"]})).await; assert_eq!(r["result"]["isError"], true, "{r}"); assert!(t.mailed("Dan").await.is_none());
    let r = mcp(&t, "send_agreement", json!({"id": d["agreement"]["id"], "confirm": true})).await; assert_eq!(r["result"]["isError"], false, "{r}"); assert!(t.mailed("Dan").await.is_some());
}

#[tokio::test]
async fn secrets_never_come_back() {
    let t = boot().await; let p = t.post("/r/signing_providers", json!({"name": "Trust", "base_url": "https://trust.example/csc/v2", "client_id": "me", "levels": ["qualified"]})).await; t.put(&format!("/signing-providers/{}/secret", id(&p)), json!({"client_secret": "hush-hush"})).await;
    t.put("/org/signing", json!({"sms": {"url": "https://sms.example/send", "secret": "quiet-please"}, "keep_ip": "short"})).await;
    let mut all = String::new(); for g in ["/r/signing_providers", "/org/signing", "/org/export", "/schema"] { all += &String::from_utf8_lossy(&t.bytes(g).await.bytes); } assert!(!all.contains("hush-hush") && !all.contains("quiet-please") && !all.contains("v1:"), "a secret came back");
    let mut tx = t.system().await; let raw: String = sqlx::query_scalar("select client_secret || (select sms_secret || identity from signing_settings) from signing_secrets").fetch_one(&mut *tx.c).await.unwrap(); assert!(!raw.contains("hush") && !raw.contains("quiet")); let _ = uid(&t.org);
    let m = t.member("max", "member", &[]).await; m.fails(Method::GET, "/org/signing", Value::Null, 403).await; m.fails(Method::PUT, &format!("/signing-providers/{}/secret", id(&p)), json!({"client_secret": "x"}), 403).await;
}

#[tokio::test]
async fn pictures_need_to_be_yours_to_show() {
    let t = boot().await; let m = t.member("max", "member", &[]).await; let up = async |w: &T| { let (ty, b) = sign::form(&[], "x.png", &base64::Engine::decode(&base64::engine::general_purpose::STANDARD, sign::PIXEL.split(',').nth(1).unwrap()).unwrap()); let r = Request::post("/api/v1/files").header("cookie", &w.cookie).header("x-keystead", "1").header("content-type", ty).body(Body::from(b)).unwrap(); let r = w.router.clone().oneshot(r).await.unwrap(); let v: Value = serde_json::from_slice(&axum::body::to_bytes(r.into_body(), 1 << 24).await.unwrap()).unwrap(); id(&v).to_string() };
    let (hers, his) = (up(&t).await, up(&m).await); let with = |f: &str| json!({"title": "x", "content": {"type": "doc", "content": [{"type": "image", "attrs": {"src": format!("/api/v1/files/{f}/content")}}]}});
    m.post("/r/agreements", with(&his)).await; m.fails(Method::POST, "/r/agreements", with(&hers), 422).await; m.fails(Method::POST, "/r/agreement_templates", json!({"name": "x", "content": with(&hers)["content"]}), 422).await;
    // Whoever may read the text sees its pictures, and nobody else.
    let see = async || { let r = Request::get(format!("/api/v1/files/{hers}/content")).header("cookie", &m.cookie).body(Body::empty()).unwrap(); m.router.clone().oneshot(r).await.unwrap().status().as_u16() };
    assert_eq!(see().await, 404); let a = t.post("/r/agreements", with(&hers)).await; assert_eq!(see().await, 404, "agreements start private, and so do their pictures");
    t.patch(&format!("/r/agreements/{}", id(&a)), json!({"visibility": "team"})).await; assert_eq!(see().await, 200);
    t.patch(&format!("/r/agreements/{}", id(&a)), json!({"visibility": "private"})).await; assert_eq!(see().await, 404, "a private agreement keeps its pictures private");
    t.fails(Method::GET, &format!("/public/sign/{}/pictures/{hers}", "x".repeat(43)), Value::Null, 404).await;
}

#[tokio::test]
async fn duties_recur_and_sent_agreements_are_kept() {
    let t = boot().await; let a = t.sent(json!({}), &[person("Ada", 1)]).await; let path = format!("/r/agreements/{}", id(&a["agreement"]));
    let o = t.post("/r/obligations", json!({"agreement_id": a["agreement"]["id"], "title": "Report", "due_date": "2027-01-31", "recurring": "monthly"})).await; let p = format!("/r/obligations/{}", id(&o));
    t.patch(&p, json!({"status": "done"})).await; t.patch(&p, json!({"status": "done"})).await; let l = t.get("/r/obligations?sort=due_date").await; assert_eq!(l["total"], 2, "one next duty, once"); assert_eq!((l["data"][1]["due_date"].as_str(), l["data"][1]["status"].as_str()), (Some("2027-02-28"), Some("open")));
    t.fails(Method::DELETE, &path, Value::Null, 409).await; t.post(&at(&a, "/void"), json!({"reason": "x"})).await; t.del(&path).await; assert_eq!(t.get("/r/obligations").await["total"], 0); t.fails(Method::GET, &at(&a, "/full"), Value::Null, 404).await;
}
