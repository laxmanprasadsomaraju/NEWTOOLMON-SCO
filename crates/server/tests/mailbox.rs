//! Mailboxes at Google and Microsoft, against a stand-in that answers the way their API descriptions say.
mod common; mod kit;
use axum::{Json, Router, body::Bytes, extract::{Request, State}, http::{HeaderMap, Method, StatusCode as S}, response::IntoResponse};
use base64::{Engine, engine::general_purpose::URL_SAFE};
use common::T;
use kit::{join, one, raw, sql};
use serde_json::{Value, json};
use std::{collections::HashMap, sync::{Arc, Mutex}};

#[derive(Default)] struct Seen { asked: Vec<(String, String)>, sent: Vec<Value>, tokens: Vec<HashMap<String, String>>, refuse: bool, scope: Option<String>, /** A new answer from Ada. */ answered: bool, /** The provider breaks off while sending. */ broken: bool }
#[derive(Clone)] struct Stand { url: String, seen: Arc<Mutex<Seen>> }
fn g(id: &str, from: &str, to: &str, subject: &str) -> Value {
    let h = |n: &str, v: &str| json!({"name": n, "value": v}); json!({"id": id, "threadId": format!("t-{id}"), "internalDate": "1766000000000", "snippet": "Hello &amp; welcome", "payload": {"mimeType": "multipart/mixed", "headers": [h("From", from), h("To", to), h("Subject", subject), h("Message-ID", &format!("<{id}@mail.example>"))],
        "parts": [{"mimeType": "text/html", "body": {"data": URL_SAFE.encode("<p>Hello &amp; <b>welcome</b></p><script>steal()</script>")}}, {"mimeType": "application/pdf", "filename": "offer.pdf", "body": {}}]}})
}
fn m(id: &str) -> Value { let p = |n: &str, a: &str| json!({"emailAddress": {"name": n, "address": a}}); json!({"id": id, "conversationId": "c", "subject": "Plans", "from": p("Ada", "Ada@Client.example"), "toRecipients": [p("Me", "me@corp.example")], "ccRecipients": [], "receivedDateTime": "2026-01-02T10:00:00Z", "bodyPreview": "Hi", "internetMessageId": "<g1@mail.example>", "body": {"contentType": "text", "content": "Hi there"}}) }
async fn answer(State(s): State<Stand>, r: Request) -> axum::response::Response {
    let (p, b) = r.into_parts(); let b: Bytes = axum::body::to_bytes(b, 1 << 20).await.unwrap(); let path = p.uri.path().to_string(); let mut n = s.seen.lock().unwrap();
    n.asked.push((path.clone(), p.uri.query().unwrap_or("").into()));
    if path.ends_with("/token") {
        let f: HashMap<String, String> = url::form_urlencoded::parse(&b).into_owned().collect(); n.tokens.push(f.clone()); if n.refuse || f.get("code").is_some_and(|c| c != "good") { return (S::BAD_REQUEST, Json(json!({"error": "invalid_grant"}))).into_response(); }
        let scope = n.scope.clone().unwrap_or("openid https://www.googleapis.com/auth/gmail.readonly https://www.googleapis.com/auth/gmail.send".into()); return Json(json!({"access_token": "open", "refresh_token": format!("lasting-{}", n.tokens.len()), "expires_in": 3599, "scope": scope})).into_response();
    }
    if path.ends_with("/revoke") { return S::OK.into_response(); }
    if p.headers.get("authorization").and_then(|v| v.to_str().ok()) != Some("Bearer open") { return S::UNAUTHORIZED.into_response(); }
    let id = path.rsplit('/').next().unwrap().to_string();
    match path.as_str() {
        "/openidconnect.googleapis.com/v1/userinfo" => Json(json!({"email": "Me@Corp.example", "name": "Me Myself"})).into_response(), "/graph.microsoft.com/v1.0/me" => Json(json!({"displayName": "Me", "mail": null, "userPrincipalName": "me@corp.example"})).into_response(),
        "/gmail.googleapis.com/gmail/v1/users/me/messages" if n.answered => Json(json!({"messages": [{"id": "new"}]})).into_response(),
        "/gmail.googleapis.com/gmail/v1/users/me/messages/send" if n.broken => S::BAD_GATEWAY.into_response(),
        "/gmail.googleapis.com/gmail/v1/users/me/messages/new" => { let mut v = g("new", "Ada <ada@client.example>", "me@corp.example", "Re: Our workshop"); v["internalDate"] = json!((chrono::Utc::now().timestamp_millis() + 5000).to_string()); Json(v).into_response() }
        "/gmail.googleapis.com/gmail/v1/users/me/messages" => Json(json!({"messages": [{"id": "g1"}, {"id": "g2"}, {"id": "other"}], "nextPageToken": "more"})).into_response(),
        "/gmail.googleapis.com/gmail/v1/users/me/messages/send" => { n.sent.push(serde_json::from_slice(&b).unwrap()); Json(json!({"id": "g9"})).into_response() }
        "/people.googleapis.com/v1/people/me/connections" => Json(json!({"connections": [{"names": [{"givenName": "Ada", "familyName": "L"}], "emailAddresses": [{"value": "ADA@client.example"}]}, {"names": [{"displayName": "Bob"}], "emailAddresses": [{"value": "bob@new.example"}], "organizations": [{"name": "New Ltd", "title": "Buyer"}]}, {"phoneNumbers": [{"value": "1"}]}]})).into_response(),
        "/graph.microsoft.com/v1.0/me/messages" => Json(json!({"value": [m("AAMk=")], "@odata.nextLink": "https://evil.example/steal?$skiptoken=abc"})).into_response(), "/graph.microsoft.com/v1.0/me/contacts" => Json(json!({"value": [{"givenName": "Cy", "surname": "D", "emailAddresses": [{"address": "cy@x.example"}], "businessPhones": ["5"], "companyName": "X"}]})).into_response(),
        x if x.starts_with("/graph.microsoft.com") && (x.ends_with("/reply") || x.ends_with("/sendMail")) => { n.sent.push(json!({"path": x, "body": serde_json::from_slice::<Value>(&b).unwrap()})); S::ACCEPTED.into_response() }
        x if x.starts_with("/graph.microsoft.com/v1.0/me/messages/") => Json(m(&id)).into_response(),
        x if x.starts_with("/gmail.googleapis.com/gmail/v1/users/me/messages/") => match id.as_str() { "g1" => Json(g("g1", "\"Lovelace, Ada\" <Ada@Client.example>", "me@corp.example", "Offer")).into_response(), "g2" => Json(g("g2", "me@corp.example", "ada@client.example", "Re: Offer")).into_response(), "g9" => Json(g("g9", "me@corp.example", "ada@client.example", "Sent")).into_response(), "other" => Json(g("other", "x@else.example", "me@corp.example", "Private")).into_response(), _ => S::NOT_FOUND.into_response() },
        _ => S::NOT_FOUND.into_response()
    }
}
async fn boot() -> (T, Stand) {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap(); let s = Stand { url: format!("http://{}", l.local_addr().unwrap()), seen: Default::default() }; let app = Router::new().fallback(answer).with_state(s.clone()); tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    let mut t = common::boot().await; let mut c = (*t.app.cfg).clone(); c.mail_providers_url = Some(s.url.clone()); t.app.cfg = Arc::new(c); t.router = keystead_server::router(t.app.clone()); t.signup("owner@corp.example", "Corp").await;
    for p in ["google", "microsoft"] { t.put(&format!("/mail-apps/{p}"), json!({"client_id": "our-app", "client_secret": "s3cret&"})).await; } (t, s)
}
fn q(u: &str, k: &str) -> String { url::Url::parse(u).unwrap().query_pairs().find(|(a, _)| a == k).map(|(_, v)| v.into_owned()).unwrap_or_default() }
/// Goes to the provider and comes back; `with` are the cookies the browser brings.
async fn start(t: &T, p: &str) -> (String, String) { let (s, h, v) = raw(t, Method::POST, "/mailboxes/connect", &[("cookie", &t.cookie), ("x-keystead", "1")], json!({"provider": p})).await; assert_eq!(s, S::OK, "{v}"); (v["url"].as_str().unwrap().into(), h["set-cookie"].to_str().unwrap().split(';').next().unwrap().into()) }
async fn back(t: &T, state: &str, code: &str, slip: &str) -> String { let c = format!("{}; {slip}", t.cookie); let (_, h, _): (S, HeaderMap, Value) = raw(t, Method::GET, &format!("/mailboxes/callback?state={state}&code={code}"), &[("cookie", &c)], Value::Null).await; h["location"].to_str().unwrap().replace("/settings/mailboxes?mailbox=", "") }
async fn connect(t: &T, p: &str) -> String { let (u, slip) = start(t, p).await; assert_eq!(back(t, &q(&u, "state"), "good", &slip).await, "connected"); t.get("/mailboxes").await["data"].as_array().unwrap().iter().find(|m| m["provider"] == p).unwrap()["id"].as_str().unwrap().into() }
async fn client(t: &T) -> (String, String) { let c = t.post("/r/companies", json!({"name": "Client", "kind": "client"})).await["id"].as_str().unwrap().to_string(); let a = t.post("/r/contacts", json!({"first_name": "Ada", "last_name": "L", "email": "ada@client.example", "company_id": c})).await["id"].as_str().unwrap().to_string(); (c, a) }

#[tokio::test]
async fn a_mailbox_is_connected_by_its_owner_in_one_browser_once() {
    let (t, s) = boot().await; let shown = t.get("/mail-apps").await; assert!(!shown.to_string().contains("s3cret"), "{shown}"); assert_eq!(shown["redirect_uri"], "http://localhost:3000/api/v1/mailboxes/callback");
    let (u, slip) = start(&t, "google").await; assert!(u.contains("/accounts.google.com/o/oauth2/v2/auth?")); assert_eq!((q(&u, "client_id").as_str(), q(&u, "code_challenge_method").as_str(), q(&u, "access_type").as_str()), ("our-app", "S256", "offline"));
    // Somebody lured into finishing another person's connection, or another member, gets nowhere, and the visit is used up.
    let other = join(&t, "eve@corp.example", "member").await; assert_eq!(back(&other, &q(&u, "state"), "good", &slip).await, "browser"); assert_eq!(back(&t, &q(&u, "state"), "good", &slip).await, "expired");
    let (u, _) = start(&t, "google").await; assert_eq!(back(&t, &q(&u, "state"), "good", "x=y").await, "browser"); let (u, slip) = start(&t, "google").await; assert_eq!(back(&t, &q(&u, "state"), "bad", &slip).await, "expired");
    // Afterwards people are where they were, and never on another site.
    for (next, to) in [("/companies/1?tab=emails", "/companies/1?tab=emails"), ("//evil.example", "/settings/mailboxes?mailbox=connected"), ("https://evil.example", "/settings/mailboxes?mailbox=connected")] {
        let (_, h, v) = raw(&t, Method::POST, "/mailboxes/connect", &[("cookie", &t.cookie), ("x-keystead", "1")], json!({"provider": "microsoft", "next": next})).await; let c = format!("{}; {}", t.cookie, h["set-cookie"].to_str().unwrap().split(';').next().unwrap()); let (_, h, _) = raw(&t, Method::GET, &format!("/mailboxes/callback?state={}&code=good", q(v["url"].as_str().unwrap(), "state")), &[("cookie", &c)], Value::Null).await; assert_eq!(h["location"], to);
    }
    let gone = t.get("/mailboxes").await["data"][0]["id"].as_str().unwrap().to_string(); t.del(&format!("/mailboxes/{gone}")).await;
    // Somebody who left out a tick is told, instead of finding out later.
    s.seen.lock().unwrap().scope = Some("openid email".into()); let (u, slip) = start(&t, "google").await; assert_eq!(back(&t, &q(&u, "state"), "good", &slip).await, "incomplete"); s.seen.lock().unwrap().scope = None;
    assert_eq!(t.get("/mailboxes").await["data"], json!([])); let id = connect(&t, "google").await; connect(&t, "microsoft").await; assert!(s.seen.lock().unwrap().asked.iter().any(|a| a.0 == "/login.microsoftonline.com/common/oauth2/v2.0/token"));
    let v = t.get("/mailboxes").await; assert_eq!(v["data"][0]["email"], "me@corp.example"); assert!(!v.to_string().contains("lasting")); let kept = one(&t, "select secret from mailboxes limit 1").await; assert!(!kept.to_string().contains("lasting"), "{kept}"); let all = t.get("/org/export").await.to_string(); assert!(!all.contains("mailboxes\":[") && !all.contains("mail_apps\":["));
    // Again is the same one, not a second.
    assert_eq!(connect(&t, "google").await, id); assert_eq!(t.get("/mailboxes").await["data"].as_array().unwrap().len(), 2);
    // Nobody else's, whatever their role; not even an owner reads a member's.
    let (c, _) = client(&t).await; assert_eq!(other.get("/mailboxes").await["data"], json!([])); let theirs = connect(&other, "google").await;
    for (m, p, b) in [(Method::GET, format!("/mailboxes/{theirs}/mail/g1"), Value::Null), (Method::GET, format!("/mailboxes/{theirs}/contacts"), Value::Null), (Method::POST, format!("/mailboxes/{theirs}/send"), json!({"to": ["a@b.example"], "subject": "x", "text": "x"})), (Method::POST, format!("/mailboxes/{theirs}/mail/g1/keep"), json!({"company_id": c})), (Method::DELETE, format!("/mailboxes/{theirs}"), Value::Null)] { assert_eq!(t.req(m, &p, b).await.0, S::NOT_FOUND, "{p}"); }
    assert_eq!(other.req(Method::GET, "/mail-apps", Value::Null).await.0, S::FORBIDDEN); assert_eq!(other.req(Method::PUT, "/mail-apps/google", json!({"client_id": "evil", "client_secret": "x"})).await.0, S::FORBIDDEN);
    // An access token opens no mailbox.
    let k = t.post("/auth/tokens", json!({"name": "k"})).await["token"].as_str().unwrap().to_string(); let mut a = t.fork(); a.cookie = String::new(); for p in ["/mailboxes", &format!("/mailboxes/{id}/mail/g1"), &format!("/mail?company_id={c}")] { let r = raw(&a, Method::GET, p, &[("authorization", &format!("Bearer {k}"))], Value::Null).await; assert_eq!(r.0, S::FORBIDDEN, "{p}"); }
    // A new client ID needs its own secret, or the old one would go to somebody else's app.
    assert_eq!(t.req(Method::PUT, "/mail-apps/google", json!({"client_id": "another"})).await.0, S::UNPROCESSABLE_ENTITY); t.put("/mail-apps/microsoft", json!({"client_id": "our-app", "tenant": "corp.example"})).await; for x in ["../x", "a/b", "."] { assert_eq!(t.req(Method::PUT, "/mail-apps/microsoft", json!({"client_id": "our-app", "tenant": x})).await.0, S::UNPROCESSABLE_ENTITY, "{x}"); }
    t.del(&format!("/mailboxes/{id}")).await; assert!(s.seen.lock().unwrap().asked.iter().any(|a| a.0 == "/oauth2.googleapis.com/revoke")); t.del("/mail-apps/google").await; assert_eq!(other.get("/mailboxes").await["data"], json!([])); assert_eq!(other.req(Method::POST, "/mailboxes/connect", json!({"provider": "google"})).await.0, S::BAD_REQUEST);
}

#[tokio::test]
async fn mail_with_a_client_is_read_answered_and_kept() {
    let (t, s) = boot().await; let (c, a) = client(&t).await; let id = connect(&t, "google").await;
    let v = t.get(&format!("/mail?company_id={c}")).await; assert_eq!(v["addresses"], json!(["ada@client.example"])); let l = v["data"].as_array().unwrap(); assert_eq!(l.iter().map(|m| (m["id"].as_str().unwrap(), m["sent"].as_bool().unwrap())).collect::<Vec<_>>(), [("g1", false), ("g2", true)], "a mail with nobody from the client stays out: {v}");
    assert_eq!((l[0]["from"]["name"].as_str(), l[0]["snippet"].as_str(), v["mailboxes"][0]["next"].as_str()), (Some("Lovelace, Ada"), Some("Hello & welcome"), Some("more"))); t.get(&format!("/mail?contact_id={a}&mailbox={id}&page=more")).await; assert!(s.seen.lock().unwrap().asked.iter().any(|a| a.1.contains("pageToken=more")));
    let one_ = t.get(&format!("/mailboxes/{id}/mail/g1")).await; assert_eq!((one_["text"].as_str(), one_["attachments"].clone()), (Some("Hello & welcome"), json!(["offer.pdf"])));
    for x in ["..%2F..%2Fsettings", "a%3Fb"] { assert_eq!(t.req(Method::GET, &format!("/mailboxes/{id}/mail/{x}"), Value::Null).await.0, S::NOT_FOUND); }
    // Kept once, however often and by whomever.
    let k = t.post(&format!("/mailboxes/{id}/mail/g1/keep"), json!({"contact_id": a})).await; assert_eq!((k["kind"].as_str(), k["subject"].as_str(), k["company_id"].as_str(), k["done"].as_bool()), (Some("email"), Some("Offer"), Some(c.as_str()), Some(true))); assert!(k["body"].as_str().unwrap().contains("Attached: offer.pdf\n\nHello & welcome"));
    assert_eq!(t.post(&format!("/mailboxes/{id}/mail/g1/keep"), json!({"contact_id": a})).await["id"], k["id"]); assert_eq!(t.get(&format!("/mail?company_id={c}")).await["data"][0]["activity_id"], k["id"]);
    let other = join(&t, "bob@corp.example", "member").await; let ms = connect(&other, "microsoft").await; let v = other.get(&format!("/mail?company_id={c}")).await; assert_eq!((v["data"][0]["activity_id"].clone(), v["mailboxes"][0]["next"].clone()), (k["id"].clone(), json!("abc")), "the same mail in a colleague's mailbox is known"); assert!(!s.seen.lock().unwrap().asked.iter().any(|a| a.0.contains("steal")));
    // Taken out of the history, it can be added again.
    t.del(&format!("/r/activities/{}", k["id"].as_str().unwrap())).await; assert_ne!(t.post(&format!("/mailboxes/{id}/mail/g1/keep"), json!({"company_id": c})).await["id"], k["id"]);
    // Writing: a new mail that is kept, and an answer that stays in its conversation.
    let r = t.post(&format!("/mailboxes/{id}/send"), json!({"to": [" Ada@client.example"], "subject": "Sent", "text": "Grüße", "keep": true, "company_id": c})).await; assert_eq!((r["sent"].as_bool(), r["kept"].as_bool()), (Some(true), Some(true)));
    t.post(&format!("/mailboxes/{id}/send"), json!({"to": ["ada@client.example"], "text": "Yes", "answers": "g1"})).await; { let n = s.seen.lock().unwrap(); let raw = |i: usize| String::from_utf8(URL_SAFE.decode(n.sent[i]["raw"].as_str().unwrap()).unwrap()).unwrap(); assert!(raw(0).contains("Subject: Sent") && raw(0).contains("To: ada@client.example")); assert_eq!(n.sent[1]["threadId"], "t-g1"); assert!(raw(1).contains("In-Reply-To: <g1@mail.example>") && raw(1).contains("Subject: Re: Offer"), "{}", raw(1)); }
    other.post(&format!("/mailboxes/{ms}/send"), json!({"to": ["ada@client.example"], "text": "Yes", "answers": "AAMk="})).await; let r = other.post(&format!("/mailboxes/{ms}/send"), json!({"to": ["ada@client.example"], "subject": "New", "text": "Hi", "keep": true, "contact_id": a})).await; assert_eq!(r["kept"], true); { let n = s.seen.lock().unwrap(); assert!(n.sent[2]["path"].as_str().unwrap().ends_with("/me/messages/AAMk=/reply")); assert_eq!(n.sent[3]["body"]["message"]["subject"], "New"); }
    // Nothing leaves when it couldn't be kept, or when somebody slips a header in.
    let before = s.seen.lock().unwrap().sent.len(); for b in [json!({"to": ["ada@client.example"], "subject": "x", "text": "x", "keep": true, "company_id": uuid::Uuid::now_v7()}), json!({"to": ["a@b.example\r\nBcc: x@y.example"], "subject": "x", "text": "x"}), json!({"to": [], "subject": "x", "text": "x"}), json!({"to": ["a@b.example"], "text": "x"})] { assert!(t.req(Method::POST, &format!("/mailboxes/{id}/send"), b.clone()).await.0.is_client_error(), "{b}"); } assert_eq!(s.seen.lock().unwrap().sent.len(), before);
    t.post(&format!("/mailboxes/{id}/send"), json!({"to": ["ada@client.example"], "subject": "Hi\r\nBcc: x@y.example", "text": "x"})).await; let raw = String::from_utf8(URL_SAFE.decode(s.seen.lock().unwrap().sent.last().unwrap()["raw"].as_str().unwrap()).unwrap()).unwrap(); assert!(!raw.contains("\nBcc:"), "{raw}");
}

#[tokio::test]
async fn contacts_come_over_once_and_a_withdrawn_permission_is_said() {
    let (t, s) = boot().await; let (_, a) = client(&t).await; let id = connect(&t, "google").await; let v = t.get(&format!("/mailboxes/{id}/contacts")).await; assert_eq!((v["data"].as_array().unwrap().len(), v["data"][0]["contact_id"].as_str(), v["data"][1]["contact_id"].clone()), (2, Some(a.as_str()), Value::Null));
    let b = json!({"companies": true, "contacts": [{"first_name": "Ada", "email": "ADA@client.example"}, {"first_name": "Bob", "email": "bob@new.example", "company": "New Ltd"}, {"first_name": "Bob", "email": "Bob@new.example"}]}); let r = t.post(&format!("/mailboxes/{id}/contacts"), b.clone()).await; assert_eq!((r["created"].as_i64(), r["skipped"].as_i64()), (Some(1), Some(2)));
    assert_eq!(t.post(&format!("/mailboxes/{id}/contacts"), b).await["created"], 0); assert_eq!(one(&t, "select count(*)::int as n from companies where name = 'New Ltd'").await["n"], 1);
    let ms = connect(&t, "microsoft").await; assert_eq!(t.get(&format!("/mailboxes/{ms}/contacts")).await["data"][0]["phone"], "5"); let other = join(&t, "leaver@corp.example", "member").await; let theirs = connect(&other, "google").await;
    // A restart forgets the short key; the lasting one no longer works, and one bad mailbox doesn't hide the other.
    s.seen.lock().unwrap().refuse = true; keystead_server::mailbox::forget(id.parse().unwrap()); let (st, v) = t.req(Method::GET, &format!("/mailboxes/{id}/mail/g1"), Value::Null).await; assert_eq!(st, S::BAD_REQUEST); assert!(v.to_string().contains("Connect it again"), "{v}");
    let v = t.get(&format!("/mail?contact_id={a}")).await; assert!(v["mailboxes"][0]["error"].is_string() && v["data"].as_array().unwrap().len() == 1, "{v}"); assert!(t.get("/mailboxes").await["data"][0]["last_error"].is_string());
    // Each time the provider hands out a new lasting key it replaces the old one.
    s.seen.lock().unwrap().refuse = false; for _ in 0..2 { keystead_server::mailbox::forget(id.parse().unwrap()); t.get(&format!("/mailboxes/{id}/mail/g1")).await; } { let n = s.seen.lock().unwrap(); let l = &n.tokens; assert_eq!(l[l.len() - 1]["refresh_token"], format!("lasting-{}", l.len() - 1)); }
    // Leaving takes the connection away.
    sql(&t, &format!("delete from users where id = '{}'", other.user)).await; assert_eq!(one(&t, &format!("select count(*)::int as n from mailboxes where id = '{theirs}'")).await["n"], 0);
}

fn series(name: &str) -> Value { json!({"name": name, "steps": [{"days": 0, "subject": "A workshop for {company}", "text": "Dear {first_name},\n\nshall we meet?\n\n{my_name}"}, {"days": 3, "text": "Did you see my mail?"}, {"days": 5, "subject": "Last word", "text": "All the best"}]}) }
async fn tick(t: &T) -> usize { keystead_server::mailbox::series::run_due(&t.app).await.unwrap() }
async fn hurry(t: &T) { sql(t, "update mail_runs set next_at = now() where status = 'active'").await; }
fn letter(v: &Value) -> String { String::from_utf8(URL_SAFE.decode(v["raw"].as_str().unwrap()).unwrap()).unwrap().replace("=\r\n", "").replace("\r\n", "\n") }

#[tokio::test]
async fn a_series_goes_out_step_by_step_until_somebody_answers() {
    let (t, s) = boot().await; let (_, ada) = client(&t).await; let b = connect(&t, "google").await; let id = t.post("/email-series", series("Follow up")).await["id"].as_str().unwrap().to_string(); let go = |x: Value| { let mut v = json!({"contact_ids": [ada], "mailbox_id": b}); for (k, y) in x.as_object().unwrap() { v[k] = y.clone(); } v };
    let v = t.post(&format!("/email-series/{id}/start"), go(json!({"check": true}))).await; assert_eq!(v["example"][0]["subject"], "A workshop for Client", "{v}"); assert_eq!(tick(&t).await, 0);
    assert_eq!(t.post(&format!("/email-series/{id}/start"), go(json!({}))).await["started"].as_array().unwrap().len(), 1); assert!(t.post(&format!("/email-series/{id}/start"), go(json!({"again": true}))).await["skipped"][0]["why"].as_str().unwrap().contains("Follow up"));
    // Twice at the same moment is still one mail.
    let (x, y) = tokio::join!(tick(&t), tick(&t)); assert_eq!(x + y, 1); { let n = s.seen.lock().unwrap(); assert_eq!(n.sent.len(), 1); let m = letter(&n.sent[0]); assert!(m.contains("Dear Ada") && m.contains("Subject: A workshop for Client") && m.contains("List-Unsubscribe-Post: List-Unsubscribe=One-Click") && m.contains("/unsubscribe/"), "{m}"); }
    let r = t.get(&format!("/email-series/runs?contact_id={ada}")).await["data"][0].clone(); assert_eq!((r["sent"].as_i64(), r["status"].as_str()), (Some(1), Some("active"))); assert_eq!(one(&t, "select next_at::date > current_date + 2 and extract(isodow from next_at at time zone 'UTC') < 6 as ok from mail_runs").await["ok"], json!(true)); assert_eq!(tick(&t).await, 0);
    assert_eq!(one(&t, "select count(*) as n from activities where kind = 'email'").await["n"], json!(1));
    hurry(&t).await; assert_eq!(tick(&t).await, 1); assert!(letter(&s.seen.lock().unwrap().sent[1]).contains("Subject: Re: A workshop for Client"));
    // An answer ends it before the next one leaves, and the sender hears of it.
    s.seen.lock().unwrap().answered = true; hurry(&t).await; assert_eq!(tick(&t).await, 0); assert_eq!(s.seen.lock().unwrap().sent.len(), 2); assert_eq!(t.get("/email-series").await["data"][0]["replied"], 1); assert!(t.get("/notifications").await.to_string().contains("answered, so"));
    assert!(t.post(&format!("/email-series/{id}/start"), go(json!({}))).await["skipped"][0]["why"].as_str().unwrap().contains("before"));
}

#[tokio::test]
async fn a_series_stops_when_asked_and_never_sends_twice() {
    let (t, s) = boot().await; let (_, ada) = client(&t).await; let b = connect(&t, "google").await; let id = t.post("/email-series", series("Follow up")).await["id"].as_str().unwrap().to_string(); let at = format!("/email-series/{id}/start"); let go = json!({"contact_ids": [ada], "mailbox_id": b, "again": true});
    // Nobody writes from a colleague's mailbox, and an unknown word or a gap is told before anything leaves.
    let eve = join(&t, "eve@corp.example", "member").await; assert_eq!(eve.req(Method::POST, &at, go.clone()).await.0, S::UNPROCESSABLE_ENTITY); let mut bad = series("Bad"); bad["steps"][0]["text"] = json!("{password}"); assert_eq!(t.req(Method::POST, "/email-series", bad).await.0, S::UNPROCESSABLE_ENTITY);
    let bob = t.post("/r/contacts", json!({"first_name": "Bob"})).await["id"].clone(); assert_eq!(t.post(&at, json!({"contact_ids": [bob], "mailbox_id": b})).await["skipped"][0]["why"], "No email address");
    // The provider breaks off: nobody knows whether it left, so a person decides.
    s.seen.lock().unwrap().broken = true; t.post(&at, go.clone()).await; tick(&t).await; let r = t.get("/email-series/runs").await["data"][0].clone(); assert_eq!(r["status"], "failed", "{r}"); tick(&t).await; let run = r["id"].as_str().unwrap().to_string(); s.seen.lock().unwrap().broken = false;
    assert_eq!(eve.req(Method::POST, &format!("/email-series/runs/{run}/resume"), json!({})).await.0, S::FORBIDDEN); t.post(&format!("/email-series/runs/{run}/resume"), json!({"skip": true})).await; hurry(&t).await; assert_eq!(tick(&t).await, 1); assert!(letter(&s.seen.lock().unwrap().sent[0]).contains("Did you see my mail"));
    // The same when the server stopped halfway.
    sql(&t, "update mail_runs set sending = true, next_at = now()").await; assert_eq!(tick(&t).await, 0); assert_eq!(t.get("/email-series/runs").await["data"][0]["status"], "failed"); t.post(&format!("/email-series/runs/{run}/resume"), json!({})).await;
    // Paused, or sending stopped for the whole company: nothing leaves.
    let mut v = series("Follow up"); v["paused"] = json!(true); t.put(&format!("/email-series/{id}"), v).await; hurry(&t).await; assert_eq!(tick(&t).await, 0); t.put(&format!("/email-series/{id}"), series("Follow up")).await;
    // The link in the mail ends it for good, without signing in.
    let m = letter(&s.seen.lock().unwrap().sent[0]); let token = m.split("/unsubscribe/").last().unwrap().split_whitespace().next().unwrap().trim_end_matches('>').to_string(); let i = t.get(&format!("/public/unsubscribe/{token}")).await; assert_eq!((i["email"].as_str(), i["from"].as_str()), (Some("a…@client.example"), Some("Corp")), "{i}"); assert!(!i.to_string().contains("Follow"));
    t.post(&format!("/public/unsubscribe/{token}"), json!({})).await; hurry(&t).await; assert_eq!(tick(&t).await, 0); assert_eq!(t.get("/email-series/runs").await["data"][0]["status"], "unsubscribed"); assert_eq!(t.post(&at, go.clone()).await["skipped"][0]["why"], "On the do-not-contact list"); assert_eq!(t.req(Method::POST, &format!("/email-series/runs/{run}/resume"), json!({})).await.0, S::CONFLICT);
}

/// Two entries for one person, each in a series: after merging, one series goes on and nobody gets both.
#[tokio::test]
async fn merged_contacts_get_one_series() {
    let (t, s) = boot().await; let (c, ada) = client(&t).await; let b = connect(&t, "google").await; let two = t.post("/r/contacts", json!({"first_name": "Ada", "last_name": "L", "email": "ada@client.example", "company_id": c})).await["id"].clone();
    for (n, who) in [("One", json!(ada)), ("Two", two.clone())] { let id = t.post("/email-series", series(n)).await["id"].as_str().unwrap().to_string(); assert_eq!(t.post(&format!("/email-series/{id}/start"), json!({"contact_ids": [who], "mailbox_id": b})).await["started"].as_array().unwrap().len(), 1); }
    let (st, v) = t.req(Method::POST, "/duplicates/merge", json!({"resource": "contacts", "keep": ada, "remove": two})).await; assert!(st.is_success(), "{st} {v}");
    for _ in 0..3 { tick(&t).await; } assert_eq!(s.seen.lock().unwrap().sent.len(), 1); assert_eq!(one(&t, "select count(*) as n from mail_runs where status = 'active'").await["n"], json!(1));
}
