//! Stronger signatures against a pretend provider that speaks the signing API over HTTP and checks what it's sent.
mod common;
#[path = "common/biz.rs"] mod biz;
#[path = "../../paper/tests/common/mod.rs"] #[allow(dead_code, unused_imports)] mod kit;
#[path = "common/sign.rs"] mod sign;
use axum::{Json, Router, body::{Body, Bytes}, extract::{Path, State}, http::{HeaderMap, Method, Request, StatusCode, header}, routing::post};
use base64::{Engine, engine::general_purpose::{STANDARD as B64, URL_SAFE_NO_PAD as B64URL}};
use biz::id;
use common::{T, boot};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sign::{Signer, person};
use std::{collections::HashMap, sync::{Arc, Mutex}};
use tower::ServiceExt;

const QC: &str = "1.3.6.1.5.5.7.1.3=ASN1:SEQUENCE:q\n[q]\na=SEQUENCE:comp\nb=SEQUENCE:dev\n[comp]\no=OID:0.4.0.1862.1.1\n[dev]\no=OID:0.4.0.1862.1.4\n";
#[derive(Clone)] struct Fake { dir: Arc<kit::Dir>, base: String, codes: Arc<Mutex<HashMap<String, HashMap<String, String>>>>, wrong_key: Arc<Mutex<bool>>, seen: Arc<Mutex<Vec<String>>> }
impl Fake {
    async fn start(ext: &str) -> Fake {
        let dir = kit::Dir::new(); dir.issue("person", "rsa:2048", ext); dir.issue("other", "rsa:2048", ext); for n in ["person", "ca"] { dir.ok(&format!("openssl x509 -in {n}.pem -outform DER -out {n}.der")); }
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap(); let f = Fake { dir: Arc::new(dir), base: format!("https://localhost:{}", l.local_addr().unwrap().port()), codes: Default::default(), wrong_key: Default::default(), seen: Default::default() };
        let app = Router::new().route("/csc/v2/{*m}", post(call)).route("/oauth2/token", post(token)).with_state(f.clone()); tokio::spawn(async move { axum::serve(l, app).await.unwrap() }); f
    }
    /// The person signs in or approves, and the provider sends the browser back.
    fn approve(&self, url: &str) -> HashMap<String, String> {
        let u = url::Url::parse(url).unwrap(); assert!(url.starts_with(&format!("{}/oauth2/authorize", self.base))); let q: HashMap<_, _> = u.query_pairs().into_owned().collect(); assert_eq!(q["redirect_uri"], "http://localhost:3000/api/v1/public/signing-callback");
        let code = format!("c{}", self.codes.lock().unwrap().len()); let back = HashMap::from([("code".into(), code.clone()), ("state".into(), q["state"].clone())]); self.codes.lock().unwrap().insert(code, q); back
    }
}
async fn token(State(f): State<Fake>, b: Bytes) -> (StatusCode, Json<Value>) {
    let q: HashMap<_, _> = url::form_urlencoded::parse(&b).into_owned().collect(); let asked = f.codes.lock().unwrap().get(&q["code"]).cloned().unwrap();
    if q["client_secret"] != "hush" || B64URL.encode(Sha256::digest(q["code_verifier"].as_bytes())) != asked["code_challenge"] { return (StatusCode::BAD_REQUEST, Json(json!({"error": "invalid_grant"}))); }
    (StatusCode::OK, Json(json!({"access_token": format!("t:{}", q["code"]), "token_type": "Bearer", "expires_in": 300})))
}
async fn call(State(f): State<Fake>, Path(m): Path<String>, h: HeaderMap, Json(b): Json<Value>) -> (StatusCode, Json<Value>) {
    f.seen.lock().unwrap().push(b.to_string()); let asked = || { let t = h["authorization"].to_str().unwrap().strip_prefix("Bearer t:").unwrap().to_string(); f.codes.lock().unwrap()[&t].clone() };
    (StatusCode::OK, Json(match m.as_str() {
        "info" => json!({"specs": "2.0.0.0", "name": "Pretend Trust", "region": "NL", "description": "x", "authType": ["oauth2code"], "methods": ["signatures/signHash"], "oauth2": f.base}),
        "credentials/list" => { assert_eq!(asked()["scope"], "service"); json!({"credentialIDs": ["K1"]}) }
        "credentials/info" => json!({"key": {"status": "enabled", "algo": ["1.2.840.113549.1.1.1"], "len": 2048}, "cert": {"status": "valid", "certificates": [B64.encode(f.dir.get("person.der")), B64.encode(f.dir.get("ca.der"))]}, "auth": {"mode": "oauth2code"}, "SCAL": "2", "multisign": 1}),
        "signatures/signHash" => {
            let hash = B64.decode(b["hashes"][0].as_str().unwrap()).unwrap(); let a = asked(); assert_eq!((a["scope"].as_str(), a["hashes"].clone()), ("credential", B64URL.encode(&hash)), "only what was approved is signed");
            f.dir.put("h", hash); f.dir.ok(&format!("openssl pkeyutl -sign -in h -inkey {}.key -pkeyopt digest:sha256 -out s", if *f.wrong_key.lock().unwrap() { "other" } else { "person" })); json!({"signatures": [B64.encode(f.dir.get("s"))]})
        }
        m => panic!("{m}"),
    }))
}

/// The browser coming back; returns where it's sent next.
async fn back(t: &T, cookie: Option<&str>, q: &HashMap<String, String>) -> (u16, String) {
    let qs = url::form_urlencoded::Serializer::new(String::new()).extend_pairs(q).finish(); let mut r = Request::get(format!("/api/v1/public/signing-callback?{qs}")); if let Some(c) = cookie { r = r.header("cookie", c); }
    let r = t.router.clone().oneshot(r.body(Body::empty()).unwrap()).await.unwrap(); (r.status().as_u16(), r.headers().get(header::LOCATION).map(|h| h.to_str().unwrap().to_string()).unwrap_or_default())
}
/// Presses "sign" here; returns the provider's address and the cookie.
async fn press(s: &Signer) -> (String, String) {
    s.view().await; let b = s.body(json!({})).await; let r = s.raw(Method::POST, "/finish", "application/json", b.to_string().into_bytes()).await; let v = r.json(); assert_eq!(v["state"], "provider", "{v}");
    let c = r.cookie.unwrap(); assert!(c.contains("HttpOnly") && c.contains("SameSite=Lax")); (v["provider_url"].as_str().unwrap().to_string(), c.split(';').next().unwrap().to_string())
}
async fn connect(t: &T, f: &Fake) -> Value {
    let p = t.post("/r/signing_providers", json!({"name": "Trust", "base_url": format!("{}/csc/v2", f.base), "client_id": "ks", "levels": ["advanced", "qualified"]})).await; let d = t.draft(json!({"signature_level": "qualified", "provider_id": p["id"]}), &[person("Early", 1)]).await;
    assert_eq!(t.get(&format!("/agreements/{}/check", id(&d["agreement"]))).await["ready"], false, "untested providers can't be used"); t.put(&format!("/signing-providers/{}/secret", id(&p)), json!({"client_secret": "hush"})).await; let v = t.post(&format!("/signing-providers/{}/test", id(&p)), json!({})).await; assert_eq!(v["ok"], true, "{v}"); p
}

#[tokio::test]
async fn two_people_sign_with_their_own_certificates() {
    let t = boot().await; let f = Fake::start(QC).await; let p = connect(&t, &f).await; let a = t.sent(json!({"signature_level": "qualified", "provider_id": p["id"]}), &[person("Ada", 1), person("Bob", 1)]).await;
    let (ada, bob) = (t.mailed("Ada").await.unwrap(), t.mailed("Bob").await.unwrap());
    let (url, cookie) = press(&ada).await; let q = f.approve(&url);
    // Someone else's browser can't finish it, and a refusal signs nothing.
    assert_eq!(back(&t, None, &q).await.0, 400); let (c, to) = back(&t, Some(&cookie), &HashMap::from([("error".into(), "access_denied".into()), ("state".into(), q["state"].clone())])).await; assert!(c == 303 && to.contains("provider=failed"), "{c} {to}"); assert_eq!(ada.state().await, "open"); assert!(back(&t, Some(&cookie), &q).await.1.contains("provider=failed"), "used once");
    let (url, cookie) = press(&ada).await; let (c, next) = back(&t, Some(&cookie), &f.approve(&url)).await; assert_eq!(c, 303); assert!(next.contains("scope=credential"), "{next}"); assert_eq!(t.logged(&a, "signed").await, 0);
    // Bob gets as far as Ada, she finishes first: his approval was for a file without her signature.
    let (url, bc) = press(&bob).await; let (_, bnext) = back(&t, Some(&bc), &f.approve(&url)).await;
    let q = f.approve(&next); let (_, to) = back(&t, Some(&cookie), &q).await; assert!(to.ends_with("provider=done"), "{to}"); assert_eq!(ada.state().await, "signed"); assert!(back(&t, Some(&cookie), &q).await.1.contains("failed"));
    let (_, to) = back(&t, Some(&bc), &f.approve(&bnext)).await; assert!(to.contains("provider=failed") && to.contains("once+more"), "{to}"); assert_eq!(bob.state().await, "open");
    let (url, bc) = press(&bob).await; let (_, next) = back(&t, Some(&bc), &f.approve(&url)).await; let (_, to) = back(&t, Some(&bc), &f.approve(&next)).await; assert!(to.ends_with("provider=done"), "{to}");
    t.jobs().await; let v = t.agreement(&a).await; assert_eq!((v["agreement"]["status"].as_str(), v["agreement"]["level_achieved"].as_str()), (Some("completed"), Some("qualified"))); assert!(v["agreement"]["level_declared_by"].is_string());
    let v = t.get(&format!("/agreements/{}/verify", id(&a["agreement"]))).await; assert_eq!(v["valid"], true, "{v}"); assert_eq!(v["seal"]["signatures"].as_array().unwrap().len(), 3, "both people and the organisation");
    assert!(!f.seen.lock().unwrap().iter().any(|s| s.contains("We agree") || s.contains("sign.example")), "only hashes leave");
    let mut tx = t.system().await; let n: i64 = sqlx::query_scalar("select count(*) from signing_sessions").fetch_one(&mut *tx.c).await.unwrap(); assert_eq!(n, 0);
}

#[tokio::test]
async fn an_ordinary_certificate_or_a_wrong_key_signs_nothing() {
    let t = boot().await; let f = Fake::start("keyUsage=digitalSignature\n").await; let p = connect(&t, &f).await; let a = t.sent(json!({"signature_level": "qualified", "provider_id": p["id"]}), &[person("Ada", 1)]).await;
    let ada = t.mailed("Ada").await.unwrap(); let (url, cookie) = press(&ada).await; let (_, to) = back(&t, Some(&cookie), &f.approve(&url)).await; assert!(to.contains("provider=failed") && to.contains("no+certificate"), "{to}"); assert_eq!(ada.state().await, "open"); assert_eq!(t.logged(&a, "signed").await, 0);
    let f = Fake::start(QC).await; let p = connect(&t, &f).await; let a = t.sent(json!({"signature_level": "advanced", "provider_id": p["id"]}), &[person("Bob", 1)]).await; let bob = t.mailed("Bob").await.unwrap(); *f.wrong_key.lock().unwrap() = true;
    let (url, cookie) = press(&bob).await; let (_, next) = back(&t, Some(&cookie), &f.approve(&url)).await; let (_, to) = back(&t, Some(&cookie), &f.approve(&next)).await; assert!(to.contains("provider=failed"), "{to}"); assert_eq!(t.logged(&a, "signed").await, 0); assert!(t.agreement(&a).await["agreement"]["level_achieved"].is_null());
}
