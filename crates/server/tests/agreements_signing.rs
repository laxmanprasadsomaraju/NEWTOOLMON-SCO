//! From sending to the signed copy: order, exactly-once completion, codes, refusing, evidence.
mod common;
#[path = "common/biz.rs"] mod biz;
#[path = "common/sign.rs"] mod sign;
use axum::http::Method;
use biz::{id, uid};
use common::boot;
use serde_json::{Value, json};
use sign::{PIXEL, form, person};

fn at(a: &Value, rest: &str) -> String { format!("/agreements/{}{rest}", id(&a["agreement"])) }
fn field<'a>(v: &'a Value, kind: &str) -> &'a Value { v["fields"].as_array().unwrap().iter().find(|f| f["kind"] == kind).unwrap() }

#[tokio::test]
async fn one_after_the_other() {
    let t = boot().await; let (ada, bob) = (person("Ada", 1), person("Bob", 2)); let cc = json!({"name": "Cy", "email": "cy@sign.example", "role": "cc", "sign_order": 3});
    let a = t.sent(json!({}), &[ada, bob, cc]).await; assert_eq!(a["agreement"]["status"], "sent"); assert!(a["agreement"]["content_hash"].is_string());
    assert!(t.mailed("Bob").await.is_none() && t.mailed("Cy").await.is_none(), "only the first is asked");
    // Even with a link in hand, it isn't Bob's turn.
    let bobs = t.signer(t.post(&at(&a, &format!("/recipients/{}/link", id(&a["recipients"][1]))), json!({})).await["url"].as_str().unwrap());
    let v = bobs.get().await; assert_eq!(v["state"], "waiting"); assert!(v["agreement"]["content"].is_null() && v["fields"].is_null()); bobs.no(Method::POST, "/finish", json!({"consent": true}), 409).await; bobs.no(Method::GET, "/file.pdf", Value::Null, 409).await;
    let ada = t.mailed("Ada").await.unwrap(); let v = ada.get().await; assert_eq!(v["state"], "open"); assert_eq!(v["fields"].as_array().unwrap().len(), 2, "only her own fields"); assert!(v["others"].as_array().unwrap().is_empty());
    // Bob's field is neither hers to see nor to fill.
    let his = a["fields"].as_array().unwrap().iter().find(|f| f["recipient_id"] == a["recipients"][1]["id"]).unwrap(); ada.no(Method::PUT, "/fields", json!({id(his): "x"}), 403).await;
    // Consent, reading and the wording come first.
    let b = ada.body(json!({})).await; ada.no(Method::POST, "/finish", b.clone(), 409).await; ada.view().await;
    let mut no = b.clone(); no["consent"] = json!(false); ada.no(Method::POST, "/finish", no, 422).await; let mut no = b.clone(); no["disclosure_version"] = json!(99); ada.no(Method::POST, "/finish", no, 422).await; let mut no = b.clone(); no["signature"] = Value::Null; ada.no(Method::POST, "/finish", no, 422).await;
    let note = id(field(&v, "text")).to_string(); ada.ok(Method::PUT, "/fields", json!({&note: "for Ada only"})).await;
    assert!(!t.agreement(&a).await.to_string().contains("for Ada only"), "unfinished answers stay with the signer");
    assert_eq!(ada.ok(Method::POST, "/finish", b.clone()).await["state"], "signed"); assert_eq!(ada.state().await, "signed"); ada.no(Method::POST, "/finish", b, 409).await;
    assert_eq!(t.agreement(&a).await["agreement"]["status"], "partially_signed");
    let bob = t.mailed("Bob").await.expect("Bob is asked now"); let v = bob.get().await; assert_eq!(v["state"], "open");
    assert!(v["others"].to_string().contains("for Ada only"), "finished answers show"); assert_eq!(bobs.state().await, "open", "his earlier link works too");
    assert_eq!(bob.sign().await["state"], "completed"); t.jobs().await; t.jobs().await;
    let f = t.agreement(&a).await; assert_eq!(f["agreement"]["status"], "completed"); assert!(f["agreement"]["signed_file_id"].is_string() && f["agreement"]["certificate_file_id"].is_string());
    assert_eq!((t.logged(&a, "completed").await, t.logged(&a, "sealed").await, t.logged(&a, "signed").await), (1, 1, 2));
    for p in ["Ada", "Bob", "Cy"] { let s = t.mailed(p).await.unwrap(); assert_eq!(s.state().await, "completed", "{p}"); let r = s.raw(Method::GET, "/signed.pdf", "x/y", vec![]).await; assert!(r.status == 200 && r.bytes.starts_with(b"%PDF"), "{p}"); assert!(s.raw(Method::GET, "/certificate.pdf", "x/y", vec![]).await.bytes.starts_with(b"%PDF")); }
    let c = &f["recipients"][0]["consent"]; assert!(c["version"].is_i64() && c["language"] == "en" && c["opened_document"] == true && c["text_sha256"].is_string());
    t.fails(Method::PATCH, &format!("/r/agreements/{}", id(&f["agreement"])), json!({"title": "x"}), 409).await; t.fails(Method::DELETE, &format!("/r/agreements/{}", id(&f["agreement"])), Value::Null, 409).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn finishing_at_the_same_moment_completes_once() {
    let t = boot().await; let c = t.company("Globex").await;
    for round in 0..6 {
        let q = t.doc("quote", &c, &[("Work", 1.0, 100.0, 0.0)]).await;
        let people: Vec<Value> = (0..5).map(|i| person(&format!("P{round}x{i}"), 1)).collect();
        let a = t.sent(json!({"document_id": q["id"]}), &people).await;
        let mut s = vec![]; for i in 0..5 { let p = t.mailed(&format!("P{round}x{i}")).await.unwrap(); p.view().await; let b = p.body(json!({})).await; s.push((p, b)); }
        // Everyone twice: double clicks are part of life.
        let tasks: Vec<_> = s.into_iter().flat_map(|(p, b)| [(p.clone(), b.clone()), (p, b)]).map(|(p, b)| tokio::spawn(async move { p.try_(Method::POST, "/finish", b).await })).collect();
        let mut done = vec![]; for x in tasks { done.push(x.await.unwrap()); }
        assert_eq!(done.iter().filter(|d| d.0 == 200).count(), 5, "round {round}: {done:?}"); assert_eq!(done.iter().filter(|d| d.1["state"] == "completed").count(), 1);
        assert_eq!((t.logged(&a, "signed").await, t.logged(&a, "completed").await), (5, 1)); assert_eq!(t.reload("documents", &q).await["status"], "accepted");
        let (x, y) = tokio::join!(t.jobs(), t.jobs()); let _ = (x, y); assert_eq!(t.logged(&a, "sealed").await, 1); assert_eq!(t.get(&at(&a, "/verify")).await["valid"], true);
    }
}

#[tokio::test]
async fn a_quote_is_accepted_once_and_starts_the_project() {
    let t = boot().await; let c = t.company("Globex").await; let q = t.doc("quote", &c, &[("Design", 10.0, 100.0, 20.0)]).await;
    let a = t.post(&format!("/agreements/from-document/{}", id(&q)), json!({})).await; let aid = id(&a["agreement"]).to_string();
    assert_eq!(a["document"]["total"].to_string().trim_matches('"').parse::<f64>().unwrap(), 1200.0);
    let mut r = a["recipients"].clone(); r[0]["name"] = json!("Ada"); r[0]["email"] = json!("ada@sign.example"); t.put(&at(&a, "/recipients"), r).await;
    t.patch(&format!("/r/agreements/{aid}"), json!({"kickoff": {"create_project": true, "with_tasks": true}})).await;
    let c = t.get(&at(&a, "/check")).await; assert_eq!(c["problems"], json!([]), "{c}"); t.post(&at(&a, "/send"), json!({})).await;
    assert_eq!(t.reload("documents", &q).await["status"], "sent");
    // Rule 5: nothing about the quote changes while people sign it.
    t.fails(Method::PATCH, &format!("/r/documents/{}", id(&q)), json!({"status": "draft"}), 409).await; t.fails(Method::PATCH, &format!("/r/documents/{}", id(&q)), json!({"title": "Other"}), 409).await;
    t.fails(Method::PUT, &format!("/documents/{}/lines", id(&q)), json!([]), 409).await; t.refuse(&q, "accept", json!({"name": "x"}), 409).await; t.refuse(&q, "void", json!({}), 409).await; t.fails(Method::DELETE, &format!("/r/documents/{}", id(&q)), Value::Null, 409).await;
    // Voiding gives it back.
    t.fails(Method::POST, &at(&a, "/void"), json!({}), 422).await; t.post(&at(&a, "/void"), json!({"reason": "Wrong price"})).await;
    assert_eq!(t.reload("documents", &q).await["status"], "draft"); let old = t.mailed("Ada").await; t.patch(&format!("/r/documents/{}", id(&q)), json!({"title": "Better"})).await;
    t.post(&at(&a, "/revise"), json!({})).await; let v = t.post(&at(&a, "/send"), json!({})).await; assert_eq!(v["agreement"]["version"], 2);
    if let Some(o) = old { o.no(Method::GET, "", Value::Null, 404).await; }
    let ada = t.mailed("Ada").await.unwrap(); assert_eq!(ada.get().await["document"]["title"], "Better"); ada.view().await; assert_eq!(t.reload("documents", &q).await["status"], "viewed");
    ada.sign().await; let d = t.reload("documents", &q).await; assert_eq!((d["status"].as_str(), d["accepted_by_name"].as_str()), (Some("accepted"), Some("Ada")));
    t.jobs().await; t.jobs().await; let n = t.get("/r/projects").await["total"].as_i64().unwrap(); assert_eq!(n, 1, "one project"); let a = t.agreement(&a).await; assert!(a["agreement"]["project_id"].is_string() && a["agreement"]["signed_file_id"].is_string());
}

/// Billed by time up to the agreed total, with the phases of a template. When that can't be done, the owner hears of it once and can put it right.
#[tokio::test]
async fn the_project_starts_as_chosen_and_a_failure_is_told() {
    let t = boot().await; let c = t.company("Globex").await;
    let signed = async |kickoff: Value, gone: Option<&str>| {
        let q = t.doc("quote", &c, &[("Design", 10.0, 100.0, 20.0)]).await; let a = t.post(&format!("/agreements/from-document/{}", id(&q)), json!({})).await;
        let who = format!("Ada{}", id(&q).to_string().split_off(30)); let mut r = a["recipients"].clone(); r[0]["name"] = json!(who); r[0]["email"] = json!(format!("{}@sign.example", who.to_lowercase())); t.put(&at(&a, "/recipients"), r).await;
        t.patch(&format!("/r/agreements/{}", id(&a["agreement"])), json!({"kickoff": kickoff})).await; if let Some(x) = gone { t.del(&format!("/r/templates/{x}")).await; }
        t.post(&at(&a, "/send"), json!({})).await; let ada = t.mailed(&who).await.unwrap(); ada.view().await; ada.sign().await; t.jobs().await; t.agreement(&a).await["agreement"].clone()
    };
    let plan = async || id(&t.post("/r/templates", json!({"kind": "project", "name": "Website", "content": {"phases": [{"name": "Handover", "tasks": [{"name": "Training"}]}]}})).await).to_string();
    let a = signed(json!({"create_project": true, "with_tasks": true, "billing": "time_materials", "maximum": true, "template_id": plan().await}), None).await;
    let p = t.get(&format!("/r/projects/{}", a["project_id"].as_str().expect("a project"))).await; assert_eq!((p["billing"].as_str(), p["cap_amount"].to_string().trim_matches('"').parse::<f64>().unwrap()), (Some("time_materials"), 1000.0));
    assert!(t.get(&format!("/r/project_phases?filter={}", "%7B%22field%22%3A%22name%22%2C%22op%22%3A%22eq%22%2C%22value%22%3A%22Handover%22%7D")).await["total"] == 1);

    let x = plan().await; let a = signed(json!({"create_project": true, "template_id": x}), Some(&x)).await; assert!(a["project_id"].is_null()); t.jobs().await;
    let told = t.get("/notifications?limit=50").await; assert_eq!(told.to_string().matches("couldn’t be started").count(), 1, "{told}");

    for bad in [json!({"billing": "free"}), json!({"create_project": "yes"}), json!({"template_id": 7})] { t.fails(Method::PATCH, &format!("/r/agreements/{}", a["id"].as_str().unwrap()), json!({"kickoff": bad}), 422).await; }
}

#[tokio::test]
async fn codes_lock_after_five_tries() {
    let t = boot().await; let mut ada = person("Ada", 1); ada["auth"] = json!("access_code"); ada["access_code"] = json!("open-sesame");
    let a = t.sent(json!({}), &[ada]).await; assert!(!a.to_string().contains("sesame")); assert_eq!(a["recipients"][0]["has_access_code"], true);
    let mut s = t.mailed("Ada").await.unwrap(); let v = s.get().await; assert_eq!(v["state"], "locked"); assert_eq!(v["recipient"]["email"], "a…@sign.example"); assert!(v["agreement"]["content"].is_null());
    s.no(Method::GET, "/file.pdf", Value::Null, 403).await; s.no(Method::POST, "/finish", json!({"consent": true}), 403).await; s.no(Method::POST, "/view", json!({}), 403).await;
    s.no(Method::POST, "/unlock", json!({"code": "nope"}), 422).await; assert_eq!(s.unlock(json!({"code": "open-sesame"})).await["state"], "open");
    let other = t.mailed("Ada").await.unwrap(); assert_eq!(other.state().await, "locked", "the grant is needed, not just the link");
    // Parallel guesses share the five tries.
    let g: Vec<_> = (0..12).map(|i| { let o = other.clone(); tokio::spawn(async move { o.try_(Method::POST, "/unlock", json!({"code": format!("wrong{i}")})).await.0 }) }).collect(); let mut codes = vec![]; for x in g { codes.push(x.await.unwrap()); }
    assert_eq!(codes.iter().filter(|c| **c == 422).count(), 4); assert_eq!(codes.iter().filter(|c| **c == 409).count(), 8); other.no(Method::POST, "/unlock", json!({"code": "open-sesame"}), 409).await;
    // A fresh link starts over.
    let mut s = t.signer(t.post(&at(&a, &format!("/recipients/{}/link", id(&a["recipients"][0]))), json!({})).await["url"].as_str().unwrap()); other.no(Method::GET, "", Value::Null, 404).await; s.unlock(json!({"code": "open-sesame"})).await; assert_eq!(s.sign().await["state"], "completed");
}

#[tokio::test]
async fn a_code_by_mail() {
    let t = boot().await; let mut ada = person("Ada", 1); ada["auth"] = json!("email_code"); ada["language"] = json!("de"); t.sent(json!({}), &[ada]).await;
    let mut s = t.mailed("Ada").await.unwrap(); s.no(Method::POST, "/unlock", json!({"code": "123456"}), 422).await; assert_eq!(s.ok(Method::POST, "/send-code", json!({})).await["sent_to"], "a…@sign.example");
    let mut tx = t.system().await; let subject: String = sqlx::query_scalar("select subject from email_outbox where to_email = 'ada@sign.example' and subject like 'Ihr Code%'").fetch_one(&mut *tx.c).await.unwrap(); drop(tx);
    let code = subject.rsplit(' ').next().unwrap(); let v = s.unlock(json!({"code": code})).await; assert_eq!(v["disclosure"]["language"], "de"); assert!(v["disclosure"]["text"].as_str().unwrap().contains("Papier"));
    s.sign().await;
}

#[tokio::test]
async fn signing_with_an_account_needs_password_and_second_factor() {
    let t = boot().await; let m = t.member("Mia", "member", &[]).await; let hash = keystead_server::auth::hash_password("correct horse battery".into()).await.unwrap();
    sqlx::query("update users set password_hash = $2, totp_enabled = true, recovery_codes = array[$3] where id = $1").bind(uid(&m.user)).bind(hash).bind(keystead_server::ctx::hash_token("abcde12345")).execute(&t.app.pool).await.unwrap();
    let mut p = person("Mia", 1); p["user_id"] = json!(m.user); p["auth"] = json!("account"); let a = t.sent(json!({}), &[p]).await;
    let mut s = m.signer(m.post(&at(&a, "/my-link"), json!({})).await["url"].as_str().unwrap()); assert_eq!(s.get().await["recipient"]["signed_in_as"], false);
    s.no(Method::POST, "/unlock", json!({"password": "correct horse battery", "code": "abcde-12345"}), 401).await; s.cookie = Some(t.cookie.clone()); s.no(Method::POST, "/unlock", json!({"password": "correct horse battery"}), 403).await;
    s.cookie = Some(m.cookie.clone()); s.no(Method::POST, "/unlock", json!({"password": "correct horse battery"}), 422).await; s.no(Method::POST, "/unlock", json!({"password": "wrong", "code": "abcde-12345"}), 422).await;
    s.unlock(json!({"password": "correct horse battery", "code": "abcde-12345"})).await; s.view().await; let b = s.body(json!({})).await;
    let mut out = s.clone(); out.cookie = None; out.no(Method::POST, "/finish", b.clone(), 401).await; s.ok(Method::POST, "/finish", b).await;
    t.fails(Method::POST, &at(&a, "/my-link"), json!({}), 403).await;
}

#[tokio::test]
async fn saying_no() {
    let t = boot().await;
    let a = t.sent(json!({}), &[person("Ada", 1), person("Bob", 1)]).await; let (ada, bob) = (t.mailed("Ada").await.unwrap(), t.mailed("Bob").await.unwrap());
    ada.no(Method::POST, "/decline", json!({}), 422).await; assert_eq!(ada.ok(Method::POST, "/decline", json!({"reason": "Too long"})).await["state"], "declined"); assert_eq!(bob.state().await, "declined"); bob.no(Method::POST, "/finish", json!({"consent": true}), 409).await;
    assert_eq!(t.agreement(&a).await["recipients"][0]["decline_reason"], "Too long");
    let a = t.sent(json!({}), &[person("Cat", 1)]).await; let c = t.mailed("Cat").await.unwrap(); c.ok(Method::POST, "/another-way", json!({"message": "Paper please"})).await; assert_eq!(c.state().await, "open"); assert_eq!(c.ok(Method::POST, "/withdraw-consent", json!({})).await["state"], "withdrawn"); assert_eq!(c.state().await, "withdrawn");
    assert_eq!((t.logged(&a, "another_way_requested").await, t.logged(&a, "consent_withdrawn").await), (1, 1));
    let a = t.sent(json!({}), &[person("Dan", 1)]).await; let d = t.mailed("Dan").await.unwrap(); d.no(Method::POST, "/delegate", json!({"name": "Eve", "email": "eve@sign.example"}), 422).await;
    d.ok(Method::POST, "/delegate", json!({"name": "Eve", "email": "eve@sign.example", "reason": "She decides"})).await; d.no(Method::GET, "", Value::Null, 404).await; let e = t.mailed("Eve").await.unwrap(); assert_eq!(e.get().await["recipient"]["name"], "Eve");
    t.post(&at(&a, &format!("/recipients/{}/reassign", id(&a["recipients"][0]))), json!({"name": "Fay", "email": "fay@sign.example"})).await; e.no(Method::GET, "", Value::Null, 404).await; assert_eq!(t.mailed("Fay").await.unwrap().sign().await["state"], "completed");
}

#[tokio::test]
async fn deadlines_and_reminders() {
    let t = boot().await; let a = t.sent(json!({"reminders": {"first_days": 2, "every_days": 3, "max": 2}, "expires_at": chrono::Utc::now() + chrono::Days::new(30)}), &[person("Ada", 1), person("Bob", 2)]).await; let aid = id(&a["agreement"]).to_string();
    t.jobs().await; assert_eq!(t.mail_count("Ada").await, 1);
    for want in [2, 3, 3] { t.sql(&format!("update agreement_recipients set sent_at = sent_at - interval '4 days', reminded_at = reminded_at - interval '4 days' where agreement_id = '{aid}'")).await; let (x, y) = tokio::join!(t.jobs(), t.jobs()); let _ = (x, y); assert_eq!(t.mail_count("Ada").await, want); }
    assert_eq!(t.mail_count("Bob").await, 0, "nobody is reminded before their turn"); t.post(&at(&a, "/remind"), json!({})).await; assert_eq!(t.mail_count("Ada").await, 4);
    let s = t.mailed("Ada").await.unwrap(); s.view().await; let b = s.body(json!({})).await; t.fails(Method::POST, &at(&a, "/extend"), json!({"expires_at": "2020-01-01T00:00:00Z"}), 422).await;
    t.sql(&format!("update agreements set expires_at = now() - interval '1 second' where id = '{aid}'")).await; assert_eq!(s.state().await, "expired", "at once, without waiting for the worker"); s.no(Method::POST, "/finish", b.clone(), 409).await;
    t.post(&at(&a, "/extend"), json!({"expires_at": chrono::Utc::now() + chrono::Days::new(5)})).await; assert_eq!(s.state().await, "open");
    t.sql(&format!("update agreements set expires_at = now() - interval '1 second' where id = '{aid}'")).await; t.jobs().await; t.jobs().await; assert_eq!(t.agreement(&a).await["agreement"]["status"], "expired"); assert_eq!(t.logged(&a, "expired").await, 1); s.no(Method::POST, "/finish", b, 409).await;
}

#[tokio::test]
async fn fields_and_uploads() {
    let t = boot().await; let p = person("Ada", 1); let a = t.draft(json!({"content": sign::doc(&["s", "num", "chk", "why", "pic", "ini"])}), std::slice::from_ref(&p)).await; let r = &p["id"]; let chk = uuid::Uuid::new_v4();
    let fs = json!([{"recipient_id": r, "kind": "signature", "node_id": "s"}, {"recipient_id": r, "kind": "number", "label": "Age", "node_id": "num", "validation": {"min": 18}}, {"id": chk, "recipient_id": r, "kind": "checkbox", "label": "More", "required": false, "node_id": "chk"},
        {"recipient_id": r, "kind": "text", "label": "Why", "node_id": "why", "condition": {"field_id": chk, "op": "equals", "value": true}}, {"recipient_id": r, "kind": "image", "label": "Photo", "node_id": "pic"}, {"recipient_id": r, "kind": "initials", "node_id": "ini"}]);
    let v = t.put(&at(&a, "/fields"), fs).await; let f = |k: &str| id(v["fields"].as_array().unwrap().iter().find(|f| f["kind"] == k).unwrap()).to_string(); let why = f("text");
    t.fails(Method::PUT, &at(&a, "/fields"), json!([{"kind": "payment"}]), 422).await; t.post(&at(&a, "/send"), json!({})).await;
    let s = t.mailed("Ada").await.unwrap(); s.view().await; let finish = async |vals: Value| { let mut b = s.body(vals).await; b["signature"] = json!({"method": "drawn", "image": PIXEL}); b["initials"] = json!({"method": "typed", "text": "AL"}); s.try_(Method::POST, "/finish", b).await };
    let (c, e) = finish(json!({})).await; assert_eq!((c, e["error"]["field"].as_str()), (422, Some(format!("fields.{}", f("number")).as_str())), "{e}"); assert_eq!(finish(json!({f("number"): 17})).await.0, 422);
    let (c, e) = finish(json!({f("number"): 30, chk.to_string(): true})).await; assert_eq!((c, e["error"]["field"].as_str()), (422, Some(format!("fields.{why}").as_str())), "a condition that holds makes it required: {e}");
    // Pictures by content, not by name.
    let png = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, PIXEL.rsplit(',').next().unwrap()).unwrap(); let pic = f("image");
    let (ty, b) = form(&[("field_id", &pic)], "x.png", b"<script>alert(1)</script>"); assert_eq!(s.raw(Method::POST, "/files", &ty, b).await.status, 422); let (ty, b) = form(&[("field_id", &why)], "x.png", &png); assert_eq!(s.raw(Method::POST, "/files", &ty, b).await.status, 422);
    let (ty, b) = form(&[("field_id", &pic)], "x.png", &png); let up = s.raw(Method::POST, "/files", &ty, b).await; assert_eq!(up.status, 201, "{}", up.json()); let file = up.json()["file_id"].as_str().unwrap().to_string();
    t.fails(Method::GET, &format!("/files/{file}/content"), Value::Null, 404).await;
    let (c, e) = finish(json!({f("number"): "30", chk.to_string(): false, &why: "hidden"})).await; assert_eq!((c, e["state"].as_str()), (200, Some("completed")), "{e}");
    let done = t.agreement(&a).await; let of = |k: &str| done["fields"].as_array().unwrap().iter().find(|f| f["kind"] == k).unwrap()["value"].clone(); assert_eq!(of("number"), "30"); assert!(of("text").is_null(), "answers to hidden fields aren't kept"); assert_eq!(of("image"), json!(file));
    assert_eq!(t.bytes(&format!("/files/{file}/content")).await.status, 200); t.jobs().await; assert_eq!(t.get(&at(&a, "/verify")).await["valid"], true);
}

#[tokio::test]
async fn any_change_breaks_the_proof() {
    let t = boot().await; let a = t.sent(json!({}), &[person("Ada", 1)]).await; t.mailed("Ada").await.unwrap().sign().await; t.jobs().await; let aid = id(&a["agreement"]).to_string(); let verify = async || t.get(&at(&a, "/verify")).await;
    let v = verify().await; assert_eq!((v["valid"].clone(), v["content_hash_ok"].clone(), v["signed_file_ok"].clone(), v["seal"]["ok"].clone(), v["seal"]["self_made"].clone()), (json!(true), json!(true), json!(true), json!(true), json!(true)), "{v}");
    // Through the application's own database role nothing can be rewritten.
    for q in ["update agreement_events set data = '{}'", "update agreement_events set at = now()", "delete from agreement_events", "truncate agreement_events"] { let mut tx = t.system().await; assert!(sqlx::raw_sql(q).execute(&mut *tx.c).await.is_err(), "{q}"); }
    // Whoever owns the tables can switch the trigger off, and then the chain shows it.
    let tamper = async |q: String, undo: String, what: &str| { let off = |q: &str| format!("alter table agreement_events disable trigger evidence_guard; {q}; alter table agreement_events enable trigger evidence_guard;"); t.sql(&off(&q)).await; let v = verify().await; assert_eq!(v["valid"], false, "{what}: {v}"); t.sql(&off(&undo)).await; assert_eq!(verify().await["valid"], true, "undone: {what}"); };
    let ev = format!("update agreement_events set {{}} where agreement_id = '{aid}' and seq = 2"); let set = |s: &str| ev.replace("{}", s);
    tamper(set("data = data || '{\"x\": 1}'"), set("data = data - 'x'"), "data").await; tamper(set("at = at + interval '1 second'"), set("at = at - interval '1 second'"), "time").await; tamper(set("kind = 'viewed!'"), set("kind = 'asked'"), "kind").await;
    tamper(set("personal = jsonb_set(personal, '{name,value}', '\"Eve\"')"), set("personal = jsonb_set(personal, '{name,value}', '\"Ada\"')"), "name").await;
    tamper(format!("update agreement_events set seq = seq + 100 where agreement_id = '{aid}' and seq = (select max(seq) from agreement_events where agreement_id = '{aid}')"), format!("update agreement_events set seq = seq - 100 where agreement_id = '{aid}' and seq > 100"), "order").await;
    tamper(format!("update agreement_versions set snapshot = snapshot || '{{\"x\":1}}' where agreement_id = '{aid}'"), format!("update agreement_versions set snapshot = snapshot - 'x' where agreement_id = '{aid}'"), "what was sent").await;
    tamper(format!("update agreement_fields set value = value || '{{\"text\":\"Eve\"}}' where agreement_id = '{aid}' and kind = 'signature'"), format!("update agreement_fields set value = value || '{{\"text\":\"Ada\"}}' where agreement_id = '{aid}' and kind = 'signature'"), "an answer").await;
    // Erasing a person leaves the chain whole and takes every trace of them.
    let mut tx = t.system().await; let r = uid(id(&a["recipients"][0])); assert!(keystead_server::agreements::evidence::erase(&mut tx, r).await.unwrap() >= 3); tx.commit().await.unwrap(); let v = verify().await; assert_eq!(v["valid"], true, "{v}");
    let mut tx = t.system().await; let left: i64 = sqlx::query_scalar("select count(*) from agreement_events where agreement_id = $1 and (personal::text like '%Ada%' or personal::text like '%ada@%' or data::text like '%ada@%')").bind(uid(&aid)).fetch_one(&mut *tx.c).await.unwrap(); assert_eq!(left, 0);
    // Cutting off the end shows too.
    drop(tx); t.sql(&format!("select set_config('app.erase', 'on', true); delete from agreement_events where agreement_id = '{aid}' and seq = (select max(seq) from agreement_events where agreement_id = '{aid}')")).await; assert_eq!(verify().await["valid"], false);
}
