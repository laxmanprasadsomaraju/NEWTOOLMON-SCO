//! Passkeys, network and session rules, what may be handed out, and the security log.
mod common; mod idp; mod kit;
use axum::http::{Method as M, StatusCode as S};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use common::{T, boot};
use keystead_server::security;
use kit::{PASSWORD, board, join, one, raw, session, sink, sql};
use p256::ecdsa::{Signature, SigningKey, signature::Signer};
use serde_cbor_2::Value as Cbor;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, sync::Arc};

fn with(t: &T, f: impl FnOnce(&mut keystead_server::config::Config)) -> T { let mut t = t.fork(); let mut c = (*t.app.cfg).clone(); f(&mut c); t.app.cfg = Arc::new(c); t.router = keystead_server::router(t.app.clone()); t }
/// A request that came through our own proxy from `ip`.
async fn from(t: &T, ip: &str, m: M, p: &str, b: Value) -> (S, Value) { let (s, _, v) = raw(t, m, p, &[("cookie", &t.cookie), ("x-keystead", "1"), ("x-proxy-secret", "pp"), ("x-forwarded-for", ip)], b).await; (s, v) }

/// A security key made of software.
struct Device { key: SigningKey, id: Vec<u8>, user: String, count: u32, origin: &'static str, verified: bool }
impl Device {
    fn new() -> Self { Self { key: idp::new_key(), id: rand::random::<[u8; 32]>().to_vec(), user: String::new(), count: 0, origin: "http://localhost:3000", verified: true } }
    fn data(&self, new: bool) -> Vec<u8> {
        let mut d = Sha256::digest(b"localhost").to_vec(); d.push(1 | if self.verified { 4 } else { 0 } | if new { 0x40 } else { 0 }); d.extend(self.count.to_be_bytes());
        if new { let (x, y) = idp::point(&self.key); let i = |n: i128| Cbor::Integer(n); let k = Cbor::Map(BTreeMap::from([(i(1), i(2)), (i(3), i(-7)), (i(-1), i(1)), (i(-2), Cbor::Bytes(x)), (i(-3), Cbor::Bytes(y))])); d.extend([0; 16]); d.extend((self.id.len() as u16).to_be_bytes()); d.extend(&self.id); d.extend(serde_cbor_2::to_vec(&k).unwrap()); }
        d
    }
    fn said(&self, kind: &str, o: &Value) -> Vec<u8> { json!({"type": kind, "challenge": o["publicKey"]["challenge"], "origin": self.origin, "crossOrigin": false}).to_string().into_bytes() }
    fn make(&mut self, o: &Value) -> Value {
        self.user = o["publicKey"]["user"]["id"].as_str().unwrap().into(); let s = |s: &str| Cbor::Text(s.into());
        let att = serde_cbor_2::to_vec(&Cbor::Map(BTreeMap::from([(s("fmt"), s("none")), (s("attStmt"), Cbor::Map(BTreeMap::new())), (s("authData"), Cbor::Bytes(self.data(true)))]))).unwrap();
        json!({"id": B64.encode(&self.id), "rawId": B64.encode(&self.id), "type": "public-key", "response": {"attestationObject": B64.encode(att), "clientDataJSON": B64.encode(self.said("webauthn.create", o))}})
    }
    fn answer(&mut self, o: &Value) -> Value {
        self.count += 1; let (d, c) = (self.data(false), self.said("webauthn.get", o)); let sig: Signature = self.key.sign(&[d.clone(), Sha256::digest(&c).to_vec()].concat());
        json!({"id": B64.encode(&self.id), "rawId": B64.encode(&self.id), "type": "public-key", "response": {"authenticatorData": B64.encode(d), "clientDataJSON": B64.encode(c), "signature": B64.encode(sig.to_der().as_bytes()), "userHandle": self.user}})
    }
}
async fn enter(t: &T, d: &mut Device) -> (S, axum::http::HeaderMap, Value) { let a = raw(t, M::GET, "/auth/passkey", &[], Value::Null).await.2; let c = d.answer(&a["options"]); raw(t, M::POST, "/auth/passkey", &[], json!({"token": a["token"], "credential": c})).await }

#[tokio::test]
async fn a_passkey_signs_in_and_counts_as_the_second_step() {
    let t = boot().await; let mut d = Device::new();
    assert_eq!(t.req(M::POST, "/auth/passkeys/new", json!({"password": "wrong password"})).await.0, S::UNPROCESSABLE_ENTITY);
    let n = t.post("/auth/passkeys/new", json!({"password": PASSWORD})).await; assert_eq!(n["options"]["publicKey"]["authenticatorSelection"]["residentKey"], "required"); assert_eq!(n["options"]["publicKey"]["rp"]["id"], "localhost");
    let cred = d.make(&n["options"]); let v = t.post("/auth/passkeys", json!({"token": n["token"], "name": "Laptop", "credential": cred})).await; let codes = v["recovery_codes"].as_array().unwrap().clone(); assert_eq!(codes.len(), 8);
    assert_eq!(t.req(M::POST, "/auth/passkeys", json!({"token": n["token"], "name": "Again", "credential": cred})).await.0, S::BAD_REQUEST, "a challenge is good once");
    let (s, h, _) = enter(&t, &mut d).await; assert_eq!(s, S::OK); let p = T { cookie: session(&h), ..t.fork() }; assert_eq!(p.get("/auth/me").await["signed_in_with"], "passkey"); p.patch("/org", json!({"require_2fa": true})).await; p.get("/org/members").await;
    // The password alone is no longer enough; a recovery code helps out, once.
    let try_ = async |code: Value| raw(&t, M::POST, "/auth/login", &[], json!({"email": "owner@example.com", "password": PASSWORD, "code": code})).await; let (_, _, v) = try_(Value::Null).await; assert_eq!(v["error"]["field"], "code");
    assert_eq!(try_(codes[0].clone()).await.0, S::OK); assert_eq!(try_(codes[0].clone()).await.0, S::UNPROCESSABLE_ENTITY);
    // What a copy, a look-alike site, somebody who can't unlock the device or a stranger's key gets.
    let a = raw(&t, M::GET, "/auth/passkey", &[], Value::Null).await.2; let c = d.answer(&a["options"]); let b = json!({"token": a["token"], "credential": c}); assert_eq!(raw(&t, M::POST, "/auth/passkey", &[], b.clone()).await.0, S::OK); assert_eq!(raw(&t, M::POST, "/auth/passkey", &[], b).await.0, S::UNPROCESSABLE_ENTITY, "replayed");
    d.origin = "https://keystead.evil.example"; assert_eq!(enter(&t, &mut d).await.0, S::UNPROCESSABLE_ENTITY); d.origin = "http://localhost:3000"; d.verified = false; assert_eq!(enter(&t, &mut d).await.0, S::UNPROCESSABLE_ENTITY); d.verified = true;
    let real = std::mem::replace(&mut d.key, idp::new_key()); assert_eq!(enter(&t, &mut d).await.0, S::UNPROCESSABLE_ENTITY); d.key = real; d.count = 0; assert_eq!(enter(&t, &mut d).await.0, S::UNPROCESSABLE_ENTITY, "an older copy of the key");
    // It can't stand in for somebody else.
    d.count = 50; let user = std::mem::replace(&mut d.user, B64.encode(uuid::Uuid::new_v4().as_bytes())); assert_eq!(enter(&t, &mut d).await.0, S::UNPROCESSABLE_ENTITY); d.user = user; assert_eq!(enter(&t, &mut d).await.0, S::OK);
    let id = t.get("/auth/passkeys").await["data"][0]["id"].as_str().unwrap().to_string(); let o = join(&t, "o@example.com", "member").await; assert!(o.req(M::PATCH, &format!("/auth/passkeys/{id}"), json!({"name": "mine"})).await.0.is_client_error());
    t.patch(&format!("/auth/passkeys/{id}"), json!({"name": "Old laptop"})).await; assert_eq!(t.req(M::DELETE, &format!("/auth/passkeys/{id}"), json!({"password": PASSWORD})).await.0, S::NO_CONTENT); assert_eq!(enter(&t, &mut d).await.0, S::UNPROCESSABLE_ENTITY); assert_eq!(t.get("/auth/me").await["must_setup_2fa"], true);
}
#[tokio::test]
async fn a_passkey_accepts_an_invitation() {
    let t = boot().await; let mut d = Device::new(); let mut o = T { cookie: String::new(), ..t.fork() }; o.signup("ann@example.com", "Hers").await;
    let n = o.post("/auth/passkeys/new", json!({"password": PASSWORD})).await; let c = d.make(&n["options"]); o.post("/auth/passkeys", json!({"token": n["token"], "name": "Phone", "credential": c})).await;
    let ask = async |d: &mut Device| { let a = raw(&t, M::GET, "/auth/passkey", &[], Value::Null).await.2; let c = d.answer(&a["options"]); json!({"passkey": {"token": a["token"], "credential": c}}) };
    let url = async |mail: &str| t.post("/org/invites", json!({"email": mail})).await["url"].as_str().unwrap().rsplit('/').next().unwrap().to_string();
    // For somebody else's invitation it is worth nothing.
    let mut p = T { cookie: String::new(), ..t.fork() }; p.signup("bea@example.com", "Bea").await; let u = url("bea@example.com").await; assert_eq!(raw(&t, M::POST, &format!("/auth/invite/{u}"), &[], ask(&mut d).await).await.0, S::UNPROCESSABLE_ENTITY);
    let u = url("ann@example.com").await; let (s, _, v) = raw(&t, M::POST, &format!("/auth/invite/{u}"), &[], ask(&mut d).await).await; assert_eq!((s, v["org_id"].as_str()), (S::OK, Some(t.org.as_str())));
}

#[tokio::test]
async fn only_from_the_organisations_networks() {
    let t = with(&boot().await, |c| c.proxy_secret = Some("pp".into())); let set = |r: Value| json!({"ip_ranges": r});
    let tok = t.post("/auth/tokens", json!({"name": "x"})).await["token"].as_str().unwrap().to_string();
    let g = join(&t, "guest@example.com", "guest").await;
    let (s, v) = from(&t, "203.0.113.5", M::PATCH, "/org/security", set(json!(["198.51.100.0/24"]))).await; assert_eq!(s, S::UNPROCESSABLE_ENTITY); assert!(v["error"]["message"].as_str().unwrap().contains("203.0.113.5"), "locking oneself out: {v}");
    assert_eq!(from(&t, "203.0.113.5", M::PATCH, "/org/security", set(json!(["office"]))).await.0, S::UNPROCESSABLE_ENTITY);
    let (s, v) = from(&t, "203.0.113.5", M::PATCH, "/org/security", set(json!(["203.0.113.77/24", "2001:db8::/32"]))).await; assert_eq!((s, v["policy"]["ip_ranges"][0].as_str()), (S::OK, Some("203.0.113.0/24")));
    assert_eq!(from(&t, "203.0.113.9", M::GET, "/auth/me", Value::Null).await.0, S::OK); assert_eq!(from(&t, "2001:db8::1", M::GET, "/auth/me", Value::Null).await.0, S::OK); assert_eq!(from(&t, "198.51.100.1", M::GET, "/auth/me", Value::Null).await.0, S::FORBIDDEN);
    // Claiming an address without the proxy's word is worth nothing, and only the last hop counts.
    assert_eq!(raw(&t, M::GET, "/auth/me", &[("cookie", &t.cookie), ("x-forwarded-for", "203.0.113.9")], Value::Null).await.0, S::FORBIDDEN); assert_eq!(from(&t, "203.0.113.9, 198.51.100.1", M::GET, "/auth/me", Value::Null).await.0, S::FORBIDDEN);
    // Tokens and the agents' endpoint follow the same rule.
    let auth = format!("Bearer {tok}"); let api = async |ip: &str, p: &str, b: Value| raw(&t, if b.is_null() { M::GET } else { M::POST }, p, &[("authorization", &auth), ("x-proxy-secret", "pp"), ("x-forwarded-for", ip), ("accept", "application/json, text/event-stream")], b).await;
    assert_eq!(api("198.51.100.1", "/auth/me", Value::Null).await.0, S::FORBIDDEN); assert_eq!(api("203.0.113.1", "/auth/me", Value::Null).await.0, S::OK);
    let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "whoami", "arguments": {}}}); assert_eq!(api("198.51.100.1", "/mcp", call.clone()).await.0, S::FORBIDDEN); let (s, _, v) = api("203.0.113.1", "/mcp", call).await; assert!(s.is_success() && !v.to_string().contains("networks"), "{v}");
    // Signing in from elsewhere fails too; guests aren't on the organisation's network and needn't be.
    assert_eq!(raw(&t, M::POST, "/auth/login", &[("x-proxy-secret", "pp"), ("x-forwarded-for", "198.51.100.1")], json!({"email": "owner@example.com", "password": PASSWORD})).await.0, S::FORBIDDEN); assert_eq!(from(&g, "198.51.100.1", M::GET, "/auth/me", Value::Null).await.0, S::OK);
    // A server behind a proxy it can't identify refuses to pretend.
    let u = with(&t, |c| c.proxy_secret = None); sql(&t, "update org_security set ip_ranges = '{}'").await; let (s, v) = from(&u, "203.0.113.5", M::PATCH, "/org/security", set(json!(["203.0.113.0/24"]))).await; assert_eq!(s, S::UNPROCESSABLE_ENTITY); assert!(v.to_string().contains("PROXY_SECRET"));
}

#[tokio::test]
async fn sessions_run_out() {
    let t = boot().await; let a = join(&t, "ann@example.com", "member").await; let b = join(&t, "ben@example.com", "admin").await; assert_eq!(b.req(M::PATCH, "/org/security", json!({"idle_minutes": 60})).await.0, S::FORBIDDEN);
    for bad in [json!({"idle_minutes": 5}), json!({"session_hours": 0}), json!({"password_min": 8}), json!({"links": "some"}), json!({"nope": 1})] { assert_eq!(t.req(M::PATCH, "/org/security", bad).await.0, S::UNPROCESSABLE_ENTITY); }
    t.patch("/org/security", json!({"idle_minutes": 60, "session_hours": 24})).await;
    let age = async |col: &str, m: i32| sql(&t, &format!("update sessions set {col} = now() - interval '{m} minutes' where user_id = '{}'", a.user)).await;
    age("last_seen_at", 59).await; assert_eq!(raw(&t, M::GET, "/auth/me", &[("cookie", &a.cookie), ("x-keystead-idle", "1")], Value::Null).await.0, S::OK); assert!(one(&t, &format!("select last_seen_at < now() - interval '50 minutes' as old from sessions where user_id = '{}'", a.user)).await["old"].as_bool().unwrap(), "a page left open doesn't count as work");
    a.get("/auth/me").await; age("last_seen_at", 61).await; assert_eq!(a.req(M::GET, "/auth/me", Value::Null).await.0, S::UNAUTHORIZED);
    let (_, h, _) = raw(&t, M::POST, "/auth/login", &[], json!({"email": "ann@example.com", "password": PASSWORD})).await; let a = T { cookie: session(&h), ..a.fork() }; a.get("/auth/me").await; sql(&t, &format!("update sessions set created_at = now() - interval '25 hours' where user_id = '{}'", a.user)).await; assert_eq!(a.req(M::GET, "/auth/me", Value::Null).await.0, S::UNAUTHORIZED);
    // Admins see who is signed in and can sign them out, but not an owner.
    let l = b.get("/org/sessions").await; let l = l["data"].as_array().unwrap(); assert_eq!(l.len(), 2); let own = l.iter().find(|s| s["role"] == "owner").unwrap()["id"].as_str().unwrap(); assert_eq!(b.req(M::DELETE, &format!("/org/sessions/{own}"), Value::Null).await.0, S::FORBIDDEN);
    let (_, h, _) = raw(&t, M::POST, "/auth/login", &[], json!({"email": "ann@example.com", "password": PASSWORD})).await; let a = T { cookie: session(&h), ..a.fork() }; assert_eq!(b.post(&format!("/org/members/{}/sign-out", a.user), json!({})).await["sessions"], 1); assert_eq!(a.req(M::GET, "/auth/me", Value::Null).await.0, S::UNAUTHORIZED);
}

#[tokio::test]
async fn what_may_be_handed_out() {
    let t = boot().await; let a = join(&t, "ann@example.com", "member").await; let b = board(&t, "main").await; let tok = a.post("/auth/tokens", json!({"name": "old"})).await; let auth = format!("Bearer {}", tok["token"].as_str().unwrap());
    let share = json!({"object_type": "board", "object_id": b.id}); let link = t.post("/share-links", share.clone()).await; let url = link["url"].as_str().or(link["token"].as_str()).unwrap_or_else(|| panic!("{link}")).rsplit('/').next().unwrap().to_string(); assert!(raw(&t, M::POST, &format!("/public/share/{url}"), &[], json!({})).await.0.is_success());
    t.patch("/org/security", json!({"tokens": "admins", "links": "admins", "guests": "nobody", "exports": "admins"})).await;
    assert_eq!(a.req(M::POST, "/auth/tokens", json!({"name": "x"})).await.0, S::FORBIDDEN); assert_eq!(raw(&t, M::GET, "/auth/me", &[("authorization", &auth)], Value::Null).await.0, S::FORBIDDEN, "tokens made before stop too");
    assert_eq!(a.req(M::GET, &format!("/boards/{}/export?format=csv", b.id), Value::Null).await.0, S::FORBIDDEN); assert_eq!(a.get("/auth/me").await["policy"]["exports"], false); t.req(M::GET, &format!("/boards/{}/export?format=csv", b.id), Value::Null).await;
    assert_eq!(t.req(M::POST, "/org/invites", json!({"email": "g@example.com", "role": "guest"})).await.0, S::FORBIDDEN);
    assert_eq!(t.get("/org/share-links").await["data"].as_array().unwrap().len(), 1); t.patch("/org/security", json!({"links": "nobody"})).await; assert_eq!(t.req(M::POST, "/share-links", share).await.0, S::FORBIDDEN); assert_eq!(raw(&t, M::POST, &format!("/public/share/{url}"), &[], json!({})).await.0, S::NOT_FOUND, "links that exist stop opening");
    // How long tokens live, for old ones as well.
    // The refusal says what is so: nobody may, not "ask an admin".
    t.patch("/org/security", json!({"tokens": "nobody"})).await; let (st, v) = t.req(M::POST, "/auth/tokens", json!({"name": "x"})).await; assert_eq!((st, v["error"]["message"].as_str()), (S::FORBIDDEN, Some("Your organisation has switched off access tokens")), "{v}");
    t.patch("/org/security", json!({"tokens": "anyone", "token_max_days": 30})).await; assert_eq!(a.req(M::POST, "/auth/tokens", json!({"name": "x", "expires_in_days": 31})).await.0, S::UNPROCESSABLE_ENTITY); a.post("/auth/tokens", json!({"name": "y"})).await; assert!(one(&t, "select expires_at from api_tokens where name = 'y'").await["expires_at"].is_string());
    sql(&t, "update api_tokens set created_at = now() - interval '31 days' where name = 'old'").await; assert_eq!(raw(&t, M::GET, "/auth/me", &[("authorization", &auth)], Value::Null).await.0, S::UNAUTHORIZED);
    let l = t.get("/org/tokens").await; let id = l["data"].as_array().unwrap().iter().find(|x| x["name"] == "y").unwrap()["id"].as_str().unwrap().to_string(); assert!(!l.to_string().contains("token_hash")); t.del(&format!("/org/tokens/{id}")).await;
    // Passwords.
    t.patch("/org/security", json!({"password_min": 16})).await; for p in ["shorter one", "passwordpassword", "aaaaaaaaaaaaaaaaaaaa"] { assert_eq!(a.req(M::POST, "/auth/password", json!({"current": PASSWORD, "next": p})).await.0, S::UNPROCESSABLE_ENTITY, "{p}"); } a.req(M::POST, "/auth/password", json!({"current": PASSWORD, "next": "quite a long sentence"})).await;
    let c = t.get("/org/security").await; let item = |id: &str| c["checklist"].as_array().unwrap().iter().find(|i| i["id"] == id).unwrap().clone(); assert_eq!((item("two_factor")["ok"].clone(), item("tokens")["ok"].clone(), item("links")["ok"].clone()), (json!(false), json!(true), json!(false)));
}

#[tokio::test]
async fn the_log_shows_what_happened_and_whether_it_was_touched() {
    let t = boot().await; let a = join(&t, "ann@example.com", "admin").await; let m = join(&t, "mia@example.com", "member").await; assert_eq!(m.req(M::GET, "/org/audit-log", Value::Null).await.0, S::FORBIDDEN);
    raw(&t, M::POST, "/auth/login", &[("user-agent", "Bot/1")], json!({"email": "mia@example.com", "password": "wrong wrong"})).await; let fails = async || t.get("/org/audit-log?ok=false&action=sign_in_failed").await["data"].as_array().unwrap().clone(); for _ in 0..100 { if !fails().await.is_empty() { break; } tokio::time::sleep(std::time::Duration::from_millis(30)).await; }
    let f = fails().await; assert_eq!((f[0]["action"].as_str(), f[0]["actor_id"].as_str(), f[0]["agent"].as_str()), (Some("sign_in_failed"), Some(m.user.as_str()), Some("Bot/1")));
    let tok = a.post("/auth/tokens", json!({"name": "=cmd()"})).await["token"].as_str().unwrap().to_string(); raw(&t, M::PATCH, "/org", &[("authorization", &format!("Bearer {tok}"))], json!({"name": "Acme 2"})).await;
    let v = t.get("/org/audit-log?object_type=org").await; assert_eq!((v["data"][0]["token"].as_str(), v["data"][0]["source"].as_str(), v["data"][0]["title"].as_str()), (Some("=cmd()"), Some("api"), Some("Acme 2"))); assert!(v["actions"].as_array().unwrap().contains(&json!("signed_in")));
    assert_eq!(t.get("/org/audit-log?q=mia@example.com&action=joined").await["data"].as_array().unwrap().len(), 1);
    let b = board(&t, "private").await; t.post("/share-links", json!({"object_type": "board", "object_id": b.id})).await; let r = &a.get("/org/audit-log?object_type=board").await["data"][0]; assert_eq!((r["title"].clone(), r["redacted"].clone()), (Value::Null, json!(true)), "an admin doesn't learn the name of a private board"); assert_eq!(a.get("/org/audit-log?q=Tasks").await["data"], json!([]));
    let res = tower::ServiceExt::oneshot(t.router.clone(), axum::http::Request::get("/api/v1/org/audit-log/export?format=csv").header("cookie", &t.cookie).body(axum::body::Body::empty()).unwrap()).await.unwrap(); let csv = String::from_utf8(axum::body::to_bytes(res.into_body(), 1 << 24).await.unwrap().to_vec()).unwrap(); assert!(csv.starts_with("id,at,actor_name") && csv.contains("'=cmd()") && !csv.contains(",=cmd()"), "{csv}"); assert_eq!(t.get("/org/audit-log?action=exported").await["data"][0]["object_type"], "security_log");
    let ok = t.get("/org/audit-log/verify").await; assert_eq!(ok["ok"], true, "{ok}"); assert!(ok["entries"].as_i64().unwrap() > 6);
    // The database itself refuses changes; somebody who gets around that is found out.
    let mut x = kit::tx(&t).await; assert!(sqlx::query("update security_log set action = 'x'").execute(&mut *x.c).await.is_err()); drop(x);
    let tamper = async |q: &str, at: i64| { let mut x = t.app.pool.begin().await.unwrap(); for s in ["set local app.system = 'on'", "alter table security_log disable trigger user", q, "alter table security_log enable trigger user"] { sqlx::query(s).execute(&mut *x).await.unwrap(); } x.commit().await.unwrap(); let v = t.get("/org/audit-log/verify").await; assert_eq!((v["ok"].as_bool(), v["broken_at"].as_i64()), (Some(false), Some(at)), "{q}: {v}"); };
    tamper("update security_log set ok = true where action = 'sign_in_failed'", f[0]["id"].as_i64().unwrap()).await;
}
#[tokio::test]
async fn missing_entries_erasure_and_keeping_time() {
    let t = boot().await; for n in ["a", "b", "c"] { t.patch("/org", json!({"name": n})).await; }
    let a = join(&t, "ann@example.com", "member").await; t.del(&format!("/org/members/{}", a.user)).await;
    // Erasing somebody empties what is about them; the chain still holds.
    let mut x = kit::tx(&t).await; sqlx::query("select set_config('app.erase', 'on', true)").execute(&mut *x.c).await.unwrap(); let n = security::log::erase(&mut x, &[a.user.parse().unwrap()], &[], &["ann@example.com".into()]).await.unwrap(); x.commit().await.unwrap(); assert!(n >= 3, "{n}");
    assert_eq!(one(&t, "select count(*)::int as n from security_log where detail like '%ann@example%'").await["n"], 0); let v = t.get("/org/audit-log/verify").await; assert_eq!((v["ok"].as_bool(), v["erased"].as_u64()), (Some(true), Some(n)));
    // Old entries go when the organisation says so, and the start moves along.
    t.patch("/org/security", json!({"log_keep_days": 90})).await; sql(&t, "select 1").await; let mut x = t.app.pool.begin().await.unwrap(); for s in ["set local app.system = 'on'", "alter table security_log disable trigger user", "update security_log set at = now() - interval '100 days' where seq <= 3", "alter table security_log enable trigger user"] { sqlx::query(s).execute(&mut *x).await.unwrap(); } x.commit().await.unwrap();
    security::log::prune(&t.app).await.unwrap(); let v = t.get("/org/audit-log/verify").await; assert_eq!((v["ok"].as_bool(), v["from"].as_i64()), (Some(true), Some(4)), "{v}");
    let mut x = t.app.pool.begin().await.unwrap(); for s in ["set local app.system = 'on'", "alter table security_log disable trigger user", "delete from security_log where seq = 5", "alter table security_log enable trigger user"] { sqlx::query(s).execute(&mut *x).await.unwrap(); } x.commit().await.unwrap(); let v = t.get("/org/audit-log/verify").await; assert_eq!((v["reason"].as_str(), v["broken_at"].as_i64()), (Some("missing"), Some(5)));
}
#[tokio::test]
async fn the_log_is_copied_elsewhere_in_order() {
    let t = boot().await; let s = sink().await; let v = t.patch("/org/security", json!({"log_url": s.url})).await; let secret = v["log_secret"].as_str().unwrap().to_string(); assert!(t.patch("/org/security", json!({"log_url": s.url})).await["log_secret"].is_null());
    *s.status.lock().unwrap() = 500; security::log::stream(&t.app).await.unwrap(); assert!(t.get("/org/security").await["counts"]["log"]["error"].as_str().unwrap().contains("500"));
    *s.status.lock().unwrap() = 200; sql(&t, "update org_security set log_next_at = now()").await; t.patch("/org", json!({"name": "New"})).await; security::log::stream(&t.app).await.unwrap(); security::log::stream(&t.app).await.unwrap();
    let got = s.got.lock().unwrap().clone(); assert_eq!(got.len(), 2, "one failure, one delivery"); let (h, b) = &got[1]; let sig = h["x-keystead-signature"].to_str().unwrap(); let at: i64 = sig[2..].split(',').next().unwrap().parse().unwrap(); assert_eq!(keystead_server::automation::webhooks::sign(&secret, at, b).unwrap(), sig);
    let v: Value = serde_json::from_slice(b).unwrap(); let ids: Vec<i64> = v["entries"].as_array().unwrap().iter().map(|e| e["id"].as_i64().unwrap()).collect(); assert!(ids.len() >= 3 && ids.windows(2).all(|w| w[1] == w[0] + 1)); assert!(!v.to_string().contains("salt"));
}

#[tokio::test]
async fn a_new_device_or_network_is_reported_once() {
    let t = with(&boot().await, |c| c.proxy_secret = Some("pp".into())); let m = join(&t, "mia@client.example", "member").await; const CHROME: &str = "Mozilla/5.0 (Windows NT 10.0) Chrome/140.0 Safari/537.36"; const FOX: &str = "Mozilla/5.0 (X11; Linux x86_64) Gecko/20100101 Firefox/130.0";
    sql(&t, "delete from email_outbox").await;
    let enter = async |agent: &str, ip: &str, password: &str| raw(&m, M::POST, "/auth/login", &[("x-keystead", "1"), ("user-agent", agent), ("x-proxy-secret", "pp"), ("x-forwarded-for", ip)], json!({"email": "mia@client.example", "password": password})).await.0;
    let told = async || one(&t, "select count(*)::int as n, coalesce(max(body_text), '') as last from email_outbox where to_email = 'mia@client.example' and subject = 'New sign-in to your account'").await;
    assert_eq!(enter(CHROME, "203.0.113.7", PASSWORD).await, S::OK); let first = told().await["n"].as_i64().unwrap();
    for ip in ["203.0.113.7", "203.0.113.200"] { assert_eq!(enter(CHROME, ip, PASSWORD).await, S::OK); } assert_eq!(told().await["n"], first, "a known device from nearby is nothing new");
    assert_ne!(enter(FOX, "198.51.100.1", "wrong password here").await, S::OK); assert_eq!(told().await["n"], first, "a wrong password is no sign-in");
    assert_eq!(enter(FOX, "203.0.113.7", PASSWORD).await, S::OK); let v = told().await; assert_eq!(v["n"], first + 1);
    assert_eq!(enter(CHROME, "198.51.100.1", PASSWORD).await, S::OK); assert_eq!(told().await["n"], first + 2); assert_eq!(enter(FOX, "198.51.100.9", PASSWORD).await, S::OK); assert_eq!(told().await["n"], first + 2);
    let all = one(&t, "select string_agg(body_text, ' ') as all from email_outbox where subject = 'New sign-in to your account'").await; let all = all["all"].as_str().unwrap(); assert!(all.contains("Firefox on Linux, from 203.0.113.7") && all.contains("Chrome on Windows, from 198.51.100.1"), "{all}");
}
#[test]
fn passwords_everybody_knows_are_refused() {
    use keystead_server::auth::good_password as good;
    for p in ["liverpool1", "1234567890", "Qwertyuiop", "motherfucker", "manchester1!", "charlotte1"] { assert!(good(p, 10).is_err(), "{p}"); }
    for p in ["violet-harbour-41", "correct horse battery", "Tq8!vv0pLm2x"] { assert!(good(p, 10).is_ok(), "{p}"); }
}
#[tokio::test]
async fn a_password_isnt_ones_own_name_or_company() {
    let t = boot().await; let email = format!("maren.holt@{}.example", &t.org[..8]); let who = |p: &str| json!({"name": "Maren Holt", "email": email, "password": p, "org_name": "Blue Anchor Partners"});
    for p in ["MarenHolt2027!", "blueanchor2027", "Keystead2027!", "holt-maren-99"] { let (s, _, v) = raw(&t, M::POST, "/auth/register", &[], who(p)).await; assert_eq!(s, S::UNPROCESSABLE_ENTITY, "{p}: {v}"); assert_eq!(v["error"]["field"], "password"); }
    // One word of it in a long sentence is fine.
    let (s, h, v) = raw(&t, M::POST, "/auth/register", &[], who("maren likes cold lakes")).await; assert_eq!(s, S::CREATED, "{v}"); let c = h["set-cookie"].to_str().unwrap().split(';').next().unwrap().to_string();
    let next = async |p: &str| raw(&t, M::POST, "/auth/password", &[("cookie", &c), ("x-keystead", "1")], json!({"current": "maren likes cold lakes", "next": p})).await; let (s, _, v) = next("Anchor-Partners-1").await; assert_eq!((s, v["error"]["field"].as_str()), (S::UNPROCESSABLE_ENTITY, Some("next"))); assert!(next("seven grey herons").await.0.is_success());
}
#[tokio::test]
async fn over_https_the_cookie_cant_be_planted() {
    let t = boot().await; join(&t, "mia@client.example", "member").await; let t = with(&t, |c| c.secure_cookies = true);
    let (_, h, _) = raw(&t, M::POST, "/auth/login", &[], json!({"email": "mia@client.example", "password": PASSWORD})).await; let c = h["set-cookie"].to_str().unwrap(); assert!(c.starts_with("__Host-ks_session=") && c.contains("; Secure") && c.contains("Path=/;") && !c.contains("Domain"), "{c}");
    let own = c.split(';').next().unwrap(); assert_eq!(raw(&t, M::GET, "/auth/me", &[("cookie", own)], Value::Null).await.0, S::OK); assert_eq!(raw(&t, M::GET, "/auth/me", &[("cookie", own.trim_start_matches("__Host-"))], Value::Null).await.0, S::UNAUTHORIZED);
}
#[tokio::test]
async fn reaching_for_what_isnt_theirs_is_logged_once() {
    let t = boot().await; let m = join(&t, "mia@client.example", "member").await;
    for _ in 0..3 { assert_eq!(m.req(M::PATCH, "/org", json!({"name": "Mine"})).await.0, S::FORBIDDEN); }
    let seen = async || t.get("/org/audit-log?action=refused").await["data"].as_array().unwrap().clone(); for _ in 0..50 { if !seen().await.is_empty() { break; } tokio::time::sleep(std::time::Duration::from_millis(50)).await; }
    let l = seen().await; assert_eq!(l.len(), 1, "{l:?}"); assert_eq!((&l[0]["actor_id"], &l[0]["data"]["reason"], &l[0]["data"]["tried"]), (&json!(m.user), &json!("rights"), &json!("PATCH /org")), "{l:?}");
}
