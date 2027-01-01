mod common; mod kit;
use axum::http::{Method, StatusCode};
use common::{T, boot};
use kit::*;
use serde_json::{Value, json};
use std::sync::Arc;

async fn login(t: &T, body: Value) -> (StatusCode, Value, Option<T>) {
    let (s, h, v) = raw(t, Method::POST, "/auth/login", &[], body).await;
    let me = h.contains_key("set-cookie").then(|| T { cookie: session(&h), ..t.fork() });
    (s, v, me)
}
fn code(secret: &str, shift: i64) -> String { totp_rs::TOTP::new(totp_rs::Algorithm::SHA1, 6, 1, 30, totp_rs::Secret::Encoded(secret.into()).to_bytes().unwrap(), None, "x".into()).unwrap().generate((chrono::Utc::now().timestamp() + shift * 30) as u64) }
fn with(t: &T, f: impl FnOnce(&mut keystead_server::config::Config)) -> T { let mut n = t.fork(); let mut c = (*t.app.cfg).clone(); f(&mut c); n.app.cfg = Arc::new(c); n.router = keystead_server::router(n.app.clone()); n }

#[tokio::test]
async fn second_factor_codes_work_once() {
    let t = boot().await; let s = t.post("/auth/2fa/setup", json!({})).await["secret"].as_str().unwrap().to_string();
    assert_eq!(t.req(Method::POST, "/auth/2fa/enable", json!({"code": "000000"})).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    let used = code(&s, -1); let rec = t.post("/auth/2fa/enable", json!({"code": used})).await["recovery_codes"].as_array().unwrap().clone(); assert_eq!(rec.len(), 8);
    assert!(!t.get("/auth/me").await.to_string().contains(&s));
    let creds = |c: Value| json!({"email": "owner@example.com", "password": PASSWORD, "code": c});
    let (st, v, me) = login(&t, creds(Value::Null)).await; assert!(!st.is_success() && me.is_none(), "{v}");
    assert!(login(&t, creds(json!(used))).await.2.is_none(), "replay");
    let c = code(&s, 0); assert!(login(&t, creds(json!(c))).await.2.is_some()); assert!(login(&t, creds(json!(c))).await.2.is_none(), "replay");
    assert!(login(&t, creds(rec[0].clone())).await.2.is_some()); assert!(login(&t, creds(rec[0].clone())).await.2.is_none(), "a recovery code is spent");
    assert_eq!(t.req(Method::POST, "/auth/2fa/disable", json!({"password": "wrong wrong wrong"})).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    t.post("/auth/2fa/disable", json!({"password": PASSWORD})).await; assert!(login(&t, creds(Value::Null)).await.2.is_some());
}

#[tokio::test]
async fn an_organisation_can_insist_on_two_factor() {
    let t = boot().await; let ann = join(&t, "ann@example.com", "member").await;
    let (s, v) = t.req(Method::PATCH, "/org", json!({"require_2fa": true})).await; assert!(s == StatusCode::UNPROCESSABLE_ENTITY || s.is_success(), "{v}");
    let sec = t.post("/auth/2fa/setup", json!({})).await; t.post("/auth/2fa/enable", json!({"code": code(sec["secret"].as_str().unwrap(), 0)})).await; t.patch("/org", json!({"require_2fa": true})).await;
    assert_eq!(ann.req(Method::GET, "/r/companies", Value::Null).await.0, StatusCode::FORBIDDEN); assert_eq!(ann.get("/auth/me").await["must_setup_2fa"], true);
    let sec = ann.post("/auth/2fa/setup", json!({})).await; ann.post("/auth/2fa/enable", json!({"code": code(sec["secret"].as_str().unwrap(), 0)})).await; ann.get("/r/companies").await;
}

#[tokio::test]
async fn passwords_change_and_reset_safely() {
    let t = boot().await; let other = login(&t, json!({"email": "owner@example.com", "password": PASSWORD})).await.2.unwrap(); other.get("/auth/me").await;
    assert_eq!(t.req(Method::POST, "/auth/password", json!({"current": "nope", "next": "a brand new password"})).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(t.req(Method::POST, "/auth/password", json!({"current": PASSWORD, "next": "short"})).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    t.post("/auth/password", json!({"current": PASSWORD, "next": "a brand new password"})).await; t.get("/auth/me").await; assert_eq!(other.req(Method::GET, "/auth/me", Value::Null).await.0, StatusCode::UNAUTHORIZED);

    for e in ["ghost@example.com", "OWNER@example.com"] { assert_eq!(raw(&t, Method::POST, "/auth/forgot", &[], json!({"email": e})).await.0, StatusCode::NO_CONTENT); }
    let mut mail = Value::Null; for _ in 0..100 { mail = one(&t, "select * from email_outbox where subject like 'Reset%'").await; if !mail.is_null() { break; } tokio::time::sleep(std::time::Duration::from_millis(50)).await; }
    let token = mail["body_text"].as_str().unwrap().split("/reset/").nth(1).unwrap().trim().to_string();
    let seen = t.get("/org/outbox").await; assert!(!seen.to_string().contains(&token) && seen.to_string().contains("Reset your password"), "admins must not read reset links");
    assert_eq!(one(&t, &format!("select count(*) n from password_resets where token_hash = '{token}'")).await["n"], 0, "stored hashed");
    let go = |tok: String| { let t = &t; async move { raw(t, Method::POST, "/auth/reset", &[], json!({"token": tok, "password": "third time lucky"})).await.0 } };
    assert_eq!(go("bad".into()).await, StatusCode::UNPROCESSABLE_ENTITY); assert_eq!(go(token.clone()).await, StatusCode::NO_CONTENT); assert_eq!(go(token).await, StatusCode::UNPROCESSABLE_ENTITY, "single use");
    assert_eq!(t.req(Method::GET, "/auth/me", Value::Null).await.0, StatusCode::UNAUTHORIZED); assert!(login(&t, json!({"email": "owner@example.com", "password": "third time lucky"})).await.2.is_some());
}

#[tokio::test]
async fn invitations_need_proof_of_the_account() {
    let t = boot().await; let mut away = t.fork(); away.signup("sam@example.com", "Elsewhere").await;
    let inv = t.post("/org/invites", json!({"email": "sam@example.com", "role": "manager"})).await; let path = format!("/auth/invite/{}", inv["url"].as_str().unwrap().rsplit('/').next().unwrap());
    assert_eq!(raw(&t, Method::GET, &path, &[], Value::Null).await.2["existing"], true);
    assert_eq!(raw(&t, Method::POST, &path, &[], json!({"name": "Thief", "password": "not their password"})).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, h, v) = raw(&t, Method::POST, &path, &[], json!({"password": PASSWORD})).await; assert!(s.is_success(), "{v}"); assert_eq!(v["user_id"], json!(away.user));
    assert_eq!(raw(&t, Method::POST, &path, &[], json!({"password": PASSWORD})).await.0, StatusCode::NOT_FOUND, "single use");
    let sam = T { cookie: session(&h), user: away.user.clone(), ..t.fork() }; assert_eq!(sam.get("/auth/me").await["org"]["name"], "Acme");
    sam.post("/auth/switch-org", json!({"org_id": away.org})).await; assert_eq!(sam.get("/auth/me").await["org"]["name"], "Elsewhere"); assert_eq!(sam.req(Method::POST, "/auth/switch-org", json!({"org_id": uuid::Uuid::new_v4()})).await.0, StatusCode::NOT_FOUND);
    // The admin here has no handle on the account itself.
    assert_eq!(t.req(Method::PATCH, &format!("/org/members/{}", away.user), json!({"password": "taken over!!"})).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(t.req(Method::PATCH, &format!("/org/members/{}", away.user), json!({"email": "x@y.zz"})).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    t.del(&format!("/org/members/{}", away.user)).await; away.get("/auth/me").await;
}

#[tokio::test]
async fn roles_have_a_ceiling_and_owners_a_floor() {
    let t = boot().await; let adm = join(&t, "adm@example.com", "admin").await; let ann = join(&t, "ann@example.com", "member").await; let no = StatusCode::FORBIDDEN; let m = |u: &T| format!("/org/members/{}", u.user);
    assert_eq!(adm.req(Method::PATCH, &m(&t), json!({"role": "member"})).await.0, no); assert_eq!(adm.req(Method::DELETE, &m(&t), Value::Null).await.0, no);
    assert_eq!(adm.req(Method::PATCH, &m(&ann), json!({"role": "owner"})).await.0, no); assert_eq!(adm.req(Method::PATCH, &m(&adm), json!({"role": "owner"})).await.0, no); assert_eq!(adm.req(Method::POST, "/org/invites", json!({"email": "new@example.com", "role": "owner"})).await.0, no);
    for (me, p) in [(&ann, m(&adm)), (&ann, m(&ann))] { assert_eq!(me.req(Method::PATCH, &p, json!({"role": "admin"})).await.0, no); }
    for p in ["/org/audit", "/org/outbox", "/org/invites", "/org/export"] { assert_eq!(ann.req(Method::GET, p, Value::Null).await.0, no, "{p}"); }
    assert_eq!(adm.req(Method::GET, "/org/export", Value::Null).await.0, no);
    for (me, b) in [(Method::PATCH, json!({"role": "admin"})), (Method::PATCH, json!({"active": false})), (Method::DELETE, Value::Null)] { let (s, v) = t.req(me, &m(&t), b).await; assert!(s.is_client_error(), "last owner: {v}"); }
    assert_eq!(adm.req(Method::PATCH, &m(&ann), json!({"grants": ["root:write"]})).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    let tok = ann.post("/auth/tokens", json!({"name": "ci", "scope": "read"})).await["token"].as_str().unwrap().to_string(); let bearer = format!("Bearer {tok}"); let h = [("authorization", bearer.as_str())];
    assert_eq!(raw(&t, Method::GET, "/auth/me", &h, Value::Null).await.0, StatusCode::OK); assert_eq!(raw(&t, Method::POST, "/auth/tokens", &h, json!({"name": "more"})).await.0, no);
    adm.patch(&m(&ann), json!({"active": false})).await; assert_eq!(ann.req(Method::GET, "/auth/me", Value::Null).await.0, StatusCode::UNAUTHORIZED); assert_eq!(raw(&t, Method::GET, "/auth/me", &h, Value::Null).await.0, StatusCode::UNAUTHORIZED);
    t.patch(&m(&adm), json!({"role": "owner"})).await; t.patch(&m(&t), json!({"role": "member"})).await; assert_eq!(adm.get("/org/audit?object_type=member").await["data"][0]["verb"], "updated");
}

#[tokio::test]
async fn guessing_is_slowed_per_address() {
    let t = boot().await; let mine = with(&t, |c| c.proxy_secret = Some("s3cret".into()));
    let hit = async |ip: &str, secret: &str| { let mut s = StatusCode::OK; for i in 0..31 { s = raw(&mine, Method::POST, "/auth/login", &[("x-forwarded-for", ip), ("x-proxy-secret", secret)], json!({"email": format!("u{i}@example.com"), "password": "x"})).await.0; } s };
    assert_eq!(hit("9.9.9.9", "s3cret").await, StatusCode::TOO_MANY_REQUESTS);
    assert_ne!(raw(&mine, Method::POST, "/auth/login", &[("x-forwarded-for", "8.8.8.8"), ("x-proxy-secret", "s3cret")], json!({"email": "a@b.co", "password": "x"})).await.0, StatusCode::TOO_MANY_REQUESTS);
    // Without the secret the header is a claim anyone can make: everybody shares the connection's own address.
    assert_eq!(hit("7.7.7.7", "wrong").await, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(raw(&mine, Method::POST, "/auth/login", &[("x-forwarded-for", "6.6.6.6")], json!({"email": "a@b.co", "password": "x"})).await.0, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn exports_carry_no_secrets_and_teams_only_members() {
    let t = boot().await; let ann = join(&t, "ann@example.com", "member").await; let b = board(&t, "main").await; let web = sink().await;
    let h = t.post("/webhooks", json!({"url": web.url})).await; let a = auto(&t, &b, json!({"type": "webhook_received"}), json!([{"type": "create_item", "name": "x"}])).await; let d = t.post("/r/docs", json!({"title": "D"})).await; let l = t.post("/share-links", json!({"object_type": "doc", "object_id": d["id"]})).await;
    let e = t.get("/org/export").await.to_string(); for s in [&h["secret"], &json!(a["hook_url"].as_str().unwrap().rsplit('/').next().unwrap()), &l["token"], &json!("password_hash")] { assert!(!e.contains(s.as_str().unwrap()), "{s}"); } assert!(e.contains("ann@example.com"));
    let team = t.post("/r/teams", json!({"name": "Ops"})).await["id"].as_str().unwrap().to_string(); t.put(&format!("/teams/{team}/members"), json!({"user_ids": [ann.user], "lead_ids": [t.user]})).await;
    assert_eq!(t.req(Method::PUT, &format!("/teams/{team}/members"), json!({"user_ids": [uuid::Uuid::new_v4()]})).await.0, StatusCode::UNPROCESSABLE_ENTITY); assert_eq!(ann.req(Method::PUT, &format!("/teams/{team}/members"), json!({"user_ids": []})).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn mail_goes_out_over_smtp() {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap(); let port = l.local_addr().unwrap().port(); let got = Arc::new(std::sync::Mutex::new(String::new())); let log = got.clone();
    tokio::spawn(async move { loop { let (s, _) = l.accept().await.unwrap(); let log = log.clone(); tokio::spawn(async move { let (r, mut w) = s.into_split(); let mut r = BufReader::new(r).lines(); let mut data = false; w.write_all(b"220 hi\r\n").await.unwrap();
        while let Ok(Some(line)) = r.next_line().await { log.lock().unwrap().push_str(&format!("{line}\n")); let up = line.to_uppercase();
            let say = if data { if line == "." { data = false; "250 ok\r\n" } else { continue } } else if up.starts_with("EHLO") { "250 localhost\r\n" } else if up == "DATA" { data = true; "354 go\r\n" } else if up.contains("REFUSED@") { "550 no such user\r\n" } else { "250 ok\r\n" }; w.write_all(say.as_bytes()).await.unwrap(); } }); } });
    let t = boot().await; t.post("/org/invites", json!({"email": "new@example.com"})).await; t.post("/org/invites", json!({"email": "refused@example.com"})).await;
    keystead_server::platform::mail::run_due(&t.app).await.unwrap(); assert_eq!(t.get("/org/outbox").await["data"][0]["status"], "queued", "waits when there is no server");
    let on = with(&t, |c| c.smtp_url = Some(format!("smtp://127.0.0.1:{port}"))); assert_eq!(keystead_server::platform::mail::run_due(&on.app).await.unwrap(), 1);
    let s = got.lock().unwrap().clone(); assert!(s.contains("RCPT TO:<new@example.com>") && s.contains("multipart/alternative"), "{s}");
    let ok = one(&t, "select * from email_outbox where to_email = 'new@example.com'").await; assert_eq!((&ok["status"], &ok["body_text"]), (&json!("sent"), &json!(""))); assert_eq!(one(&t, "select status from email_outbox where to_email = 'refused@example.com'").await["status"], "failed");
}

#[tokio::test]
async fn a_stranger_cannot_lock_someone_out() {
    let t = boot().await; let app = with(&t, |c| c.proxy_secret = Some("s3cret".into()));
    let from = async |ip: &str, password: &str| raw(&app, Method::POST, "/auth/login", &[("x-forwarded-for", ip), ("x-proxy-secret", "s3cret")], json!({"email": "owner@example.com", "password": password})).await.0;
    for _ in 0..8 { assert_eq!(from("9.9.9.9", "guess").await, StatusCode::UNPROCESSABLE_ENTITY); } assert_eq!(from("9.9.9.9", "guess").await, StatusCode::TOO_MANY_REQUESTS);
    assert!(from("8.8.8.8", "correct horse battery").await.is_success(), "the owner still gets in from elsewhere");
    // Many addresses together still run into the account's own stop.
    for i in 0..60 { from(&format!("7.7.{}.7", i / 7), "guess").await; } assert_eq!(from("6.6.6.6", "correct horse battery").await, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn a_found_session_cant_set_up_the_second_step() {
    let t = boot().await; let away = raw(&t, Method::POST, "/auth/login", &[], json!({"email": t.get("/auth/me").await["user"]["email"], "password": PASSWORD})).await.1["set-cookie"].to_str().unwrap().split(';').next().unwrap().to_string();
    sql(&t, "update sessions set created_at = now() - interval '11 minutes'").await;
    let (s, v) = t.req(Method::POST, "/auth/2fa/setup", json!({})).await; assert_eq!((s, v["error"]["field"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("password"))); assert_eq!(t.req(Method::POST, "/auth/2fa/setup", json!({"password": "not my password"})).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    let sec = t.post("/auth/2fa/setup", json!({"password": PASSWORD})).await; let there = async || raw(&t, Method::GET, "/auth/me", &[("cookie", &away)], Value::Null).await.0; assert_eq!(there().await, StatusCode::OK);
    t.post("/auth/2fa/enable", json!({"code": code(sec["secret"].as_str().unwrap(), 0)})).await; assert_eq!(there().await, StatusCode::UNAUTHORIZED, "it came in without the second step"); t.get("/auth/me").await;
}
