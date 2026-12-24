//! A sign-in provider and a DNS server that say whatever a test wants, and a browser that walks between them.
#![allow(dead_code)]
use super::{common::T, kit::raw};
use axum::{Json, Router, body::Bytes, extract::State, http::{HeaderMap, Method, StatusCode}, routing::{get, post}};
use base64::{Engine, engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD as B64}};
use futures::future::BoxFuture;
use keystead_server::security::domains::Txt;
use p256::ecdsa::{Signature, SigningKey, signature::Signer};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, sync::{Arc, Mutex}};

#[derive(Default, Clone)] pub struct Dns(pub Arc<Mutex<HashMap<String, Vec<String>>>>);
impl Txt for Dns { fn txt<'a>(&'a self, name: &'a str) -> BoxFuture<'a, Result<Vec<String>, String>> { let r = self.0.lock().unwrap().get(name).cloned().unwrap_or_default(); Box::pin(async move { Ok(r) }) } }
impl Dns { pub fn set(&self, name: &str, v: &[&str]) { self.0.lock().unwrap().insert(name.into(), v.iter().map(|s| s.to_string()).collect()); } }

pub struct Say { pub key: SigningKey, pub kid: String, /** Listed keys; None lists the one in use. */ pub listed: Option<Value>, pub claims: Value, pub over: Value, pub alg: String, pub userinfo: Value, pub nonce: String, pub challenge: String, pub iss_param: Option<String>, pub key_calls: usize }
#[derive(Clone)] pub struct Idp { pub url: String, pub say: Arc<Mutex<Say>> }
pub fn new_key() -> SigningKey { loop { let b: [u8; 32] = rand::random(); if let Ok(k) = SigningKey::from_slice(&b) { return k; } } }
pub fn point(k: &SigningKey) -> (Vec<u8>, Vec<u8>) { let p = k.verifying_key().to_sec1_point(false); let b = p.as_bytes().to_vec(); (b[1..33].to_vec(), b[33..65].to_vec()) }
fn jwk(k: &SigningKey, kid: &str) -> Value { let (x, y) = point(k); json!({"kty": "EC", "crv": "P-256", "use": "sig", "alg": "ES256", "kid": kid, "x": B64.encode(x), "y": B64.encode(y)}) }
fn merge(a: &mut Value, b: &Value) { for (k, v) in b.as_object().into_iter().flatten() { if v == "__none" { a.as_object_mut().unwrap().remove(k); } else { a[k] = v.clone(); } } }

pub async fn idp() -> Idp {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let me = Idp { url: format!("http://127.0.0.1:{}", l.local_addr().unwrap().port()), say: Arc::new(Mutex::new(Say { key: new_key(), kid: "k1".into(), listed: None, claims: json!({}), over: json!({}), alg: "ES256".into(), userinfo: json!({}), nonce: String::new(), challenge: String::new(), iss_param: None, key_calls: 0 })) };
    let app = Router::new()
        .route("/.well-known/openid-configuration", get(|State(i): State<Idp>| async move { let u = &i.url; Json(json!({"issuer": u, "authorization_endpoint": format!("{u}/auth"), "token_endpoint": format!("{u}/token"), "jwks_uri": format!("{u}/keys"), "userinfo_endpoint": format!("{u}/me"), "code_challenge_methods_supported": ["S256"]})) }))
        .route("/keys", get(|State(i): State<Idp>| async move { let mut s = i.say.lock().unwrap(); s.key_calls += 1; Json(s.listed.clone().unwrap_or_else(|| json!({"keys": [{"kty": "unknown", "kid": "odd"}, jwk(&s.key, &s.kid)]}))) }))
        .route("/me", get(|State(i): State<Idp>| async move { Json(i.say.lock().unwrap().userinfo.clone()) }))
        .route("/token", post(|State(i): State<Idp>, h: HeaderMap, b: Bytes| async move {
            let f: HashMap<String, String> = url::form_urlencoded::parse(&b).into_owned().collect(); let s = i.say.lock().unwrap();
            let auth = format!("Basic {}", STANDARD.encode("client%3A1:s3cret%26"));
            if h.get("authorization").and_then(|v| v.to_str().ok()) != Some(&auth) || f["code"] != "good" || B64.encode(Sha256::digest(f["code_verifier"].as_bytes())) != s.challenge || f["redirect_uri"] != "http://localhost:3000/api/v1/auth/sso/callback" { return (StatusCode::BAD_REQUEST, Json(json!({"error": "secret details"}))); }
            let now = chrono::Utc::now().timestamp(); let mut c = json!({"iss": i.url, "aud": "client:1", "exp": now + 300, "iat": now, "nonce": s.nonce}); merge(&mut c, &s.claims); merge(&mut c, &s.over);
            (StatusCode::OK, Json(json!({"access_token": "at", "token_type": "Bearer", "id_token": sign(&s, &c)})))
        })).with_state(me.clone());
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() }); me
}
fn sign(s: &Say, claims: &Value) -> String {
    let head = B64.encode(json!({"alg": s.alg, "kid": s.kid, "typ": "JWT"}).to_string()); let msg = format!("{head}.{}", B64.encode(claims.to_string()));
    let sig: Vec<u8> = match s.alg.as_str() { "none" => vec![], "HS256" => { use hmac::Mac; let mut m = hmac::Hmac::<Sha256>::new_from_slice(b"s3cret&").unwrap(); m.update(msg.as_bytes()); m.finalize().into_bytes().to_vec() } _ => { let g: Signature = s.key.sign(msg.as_bytes()); g.to_bytes().to_vec() } };
    format!("{msg}.{}", B64.encode(sig))
}
impl Idp {
    /// Who signs in next.
    pub fn is(&self, claims: Value) { let mut s = self.say.lock().unwrap(); s.claims = claims; s.over = json!({}); }
    pub fn but(&self, over: Value) { self.say.lock().unwrap().over = over; }
}

/// A server whose DNS answers from a table.
pub async fn boot() -> (T, Dns) { let mut t = super::common::boot().await; let d = Dns::default(); t.app.dns = Arc::new(d.clone()); t.router = keystead_server::router(t.app.clone()); (t, d) }
pub async fn own(t: &T, d: &Dns, domain: &str) -> Value {
    let v = t.post("/org/domains", json!({"domain": domain})).await; d.set(v["record_name"].as_str().unwrap(), &[v["record_value"].as_str().unwrap()]);
    t.post(&format!("/org/domains/{}/verify", v["id"].as_str().unwrap()), json!({})).await
}
pub struct Went { pub to: String, pub cookies: Vec<String> }
impl Went {
    pub fn session(&self) -> Option<String> { self.cookies.iter().find(|c| c.starts_with("ks_session=") && !c.starts_with("ks_session=;")).map(|c| c.split(';').next().unwrap().to_string()) }
    pub fn error(&self) -> &str { assert!(self.session().is_none(), "nobody may be signed in: {}", self.to); self.to.strip_prefix("/login?sso_error=").unwrap_or_else(|| panic!("{}", self.to)) }
    pub fn as_t(&self, t: &T) -> T { T { cookie: self.session().unwrap_or_else(|| panic!("not signed in: {}", self.to)), ..t.fork() } }
}
/// Starts at `path`, visits the provider and comes back.
pub async fn visit(t: &T, i: &Idp, path: &str, body: Value) -> Went { let (state, browser) = depart(t, i, path, body).await; back(t, i, &state, &browser).await }
pub async fn depart(t: &T, i: &Idp, path: &str, body: Value) -> (String, String) {
    let (s, h, v) = raw(t, Method::POST, path, &[("cookie", &t.cookie), ("x-keystead", "1")], body).await; assert_eq!(s, StatusCode::OK, "{v}");
    let u = url::Url::parse(v["url"].as_str().unwrap()).unwrap(); let q: HashMap<String, String> = u.query_pairs().into_owned().collect();
    assert!(u.as_str().starts_with(&i.url)); assert_eq!((q["response_type"].as_str(), q["code_challenge_method"].as_str(), q["client_id"].as_str()), ("code", "S256", "client:1"));
    let c = h["set-cookie"].to_str().unwrap(); assert!(c.contains("HttpOnly") && c.contains("SameSite=Lax") && c.contains("Path=/api/v1/auth/sso"), "{c}");
    let mut s = i.say.lock().unwrap(); s.nonce = q["nonce"].clone(); s.challenge = q["code_challenge"].clone();
    (q["state"].clone(), c.split(';').next().unwrap().to_string())
}
pub async fn back(t: &T, i: &Idp, state: &str, browser: &str) -> Went {
    let iss = i.say.lock().unwrap().iss_param.clone().map(|s| format!("&iss={}", url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>())).unwrap_or_default();
    let (s, h, v) = raw(t, Method::GET, &format!("/auth/sso/callback?code=good&state={state}{iss}"), &[("cookie", &format!("{browser}; {}", t.cookie))], Value::Null).await;
    assert_eq!(s, StatusCode::SEE_OTHER, "{v}"); Went { to: h["location"].to_str().unwrap().into(), cookies: h.get_all("set-cookie").iter().map(|c| c.to_str().unwrap().to_string()).collect() }
}
/// Somebody new at the sign-in page.
pub async fn arrive(t: &T, i: &Idp, email: &str) -> Went { let nobody = T { cookie: String::new(), ..t.fork() }; visit(&nobody, i, "/auth/sso/start", json!({"email": email})).await }
/// Connects a provider, tests it and switches it on.
pub async fn connect(t: &T, i: &Idp, tester: &str) {
    t.put("/org/sso", json!({"name": "Corp login", "issuer": i.url, "client_id": "client:1", "client_secret": "s3cret&"})).await;
    i.is(json!({"sub": "tester", "email": tester, "email_verified": true, "name": "Tester"}));
    let w = visit(t, i, "/org/sso/test", json!({"next": "/settings/protection"})).await; assert_eq!(w.to, "/settings/protection?sso_test=ok"); assert!(w.session().is_none());
    t.put("/org/sso", json!({"enabled": true})).await;
}
