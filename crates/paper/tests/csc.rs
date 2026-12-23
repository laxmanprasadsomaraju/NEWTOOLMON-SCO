//! Against a pretend provider that checks what the specification asks for and signs with a key openssl made.
mod common;
use base64::{Engine, engine::general_purpose::{STANDARD as B64, URL_SAFE_NO_PAD as B64URL}};
use common::*;
use keystead_paper::*;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

const QC: &str = "1.3.6.1.5.5.7.1.3=ASN1:SEQUENCE:q\n[q]\na=SEQUENCE:comp\nb=SEQUENCE:dev\n[comp]\no=OID:0.4.0.1862.1.1\n[dev]\no=OID:0.4.0.1862.1.4\n";
const ORDINARY: &str = "keyUsage=digitalSignature\n";
struct Provider { dir: Dir, key: &'static str, issuer: bool, approved: Mutex<Vec<String>>, challenge: Mutex<String>, seen: Mutex<Vec<String>>, wrong_key: bool, plain_ec: bool }
impl Provider {
    fn new(key: &'static str, ext: &str) -> Self {
        let dir = Dir::new(); dir.issue("person", key, ext); dir.issue("other", key, ORDINARY);
        Provider { dir, key, issuer: false, approved: Default::default(), challenge: Default::default(), seen: Default::default(), wrong_key: false, plain_ec: false }
    }
    fn cert(&self, n: &str) -> String { self.dir.ok(&format!("openssl x509 -in {n}.pem -outform DER -out {n}.der")); B64.encode(self.dir.get(&format!("{n}.der"))) }
    /// The person clicks "approve": returns the code.
    fn approve(&self, url: &str) -> String {
        let u = url::Url::parse(url).unwrap(); let q: HashMap<_, _> = u.query_pairs().into_owned().collect();
        assert_eq!((u.host_str(), u.path()), (Some("login.provider.test"), "/oauth2/authorize"));
        assert_eq!((q["response_type"].as_str(), q["client_id"].as_str(), q["scope"].as_str(), q["code_challenge_method"].as_str()), ("code", "ks", "credential", "S256"));
        assert_eq!((q["credentialID"].as_str(), q["numSignatures"].as_str(), q["hashAlgorithmOID"].as_str(), q["state"].as_str()), ("GX/01+2", "1", "2.16.840.1.101.3.4.2.1", "0123456789abcdef"));
        *self.approved.lock().unwrap() = q["hashes"].split(',').map(|h| B64.encode(B64URL.decode(h).unwrap())).collect();
        *self.challenge.lock().unwrap() = q["code_challenge"].clone();
        "code-1".into()
    }
    fn login(&self, r: &HttpRequest) -> (u16, Value) {
        let url = r.url.as_str();
        if r.method == "GET" { assert_eq!(url, "https://login.provider.test/.well-known/oauth-authorization-server/tenant"); return (200, json!({"issuer": "https://login.provider.test/tenant", "authorization_endpoint": "https://login.provider.test/oauth2/authorize", "token_endpoint": "https://login.provider.test/oauth2/token"})); }
        let f: HashMap<_, _> = url::form_urlencoded::parse(&r.body).into_owned().collect();
        assert_eq!((url, f["client_id"].as_str(), f["client_secret"].as_str()), ("https://login.provider.test/oauth2/token", "ks", "hush"));
        if f["grant_type"] == "client_credentials" { return (200, json!({"access_token": "svc", "token_type": "Bearer"})); }
        let d = Dir::new(); d.put("v", &f["code_verifier"]); d.ok("openssl dgst -sha256 -binary v > h");
        if f["code"] != "code-1" || B64URL.encode(d.get("h")) != *self.challenge.lock().unwrap() { return (400, json!({"error": "invalid_grant", "error_description": "Invalid parameter code"})); }
        (200, json!({"access_token": "cred", "token_type": "Bearer", "expires_in": 300}))
    }
    fn answer(&self, r: &HttpRequest) -> (u16, Value) {
        if r.url.contains("login.provider.test") { return self.login(r); }
        let bearer = r.headers.iter().find(|h| h.0 == "Authorization").map(|h| h.1.as_str());
        let b: Value = serde_json::from_slice(&r.body).unwrap();
        match r.url.strip_prefix("https://api.provider.test/csc/v2/").unwrap() {
            "info" => {
                let mut v = json!({"specs": "2.0.0.0", "name": "Pretend Trust", "region": "NL", "description": "x", "authType": ["oauth2code"], "methods": ["signatures/signHash"]});
                if self.issuer { v["oauth2Issuer"] = "https://login.provider.test/tenant".into() } else { v["oauth2"] = "https://login.provider.test/".into() }
                (200, v)
            }
            "credentials/list" => { assert_eq!(bearer, Some("Bearer svc")); (200, json!({"credentialIDs": ["GX/01+2"]})) }
            "credentials/info" => {
                assert_eq!(b["certificates"], "chain");
                let algo = if self.key == "ec" { "1.2.840.10045.4.3.2" } else { "1.2.840.113549.1.1.1" };
                (200, json!({"signatureQualifier": "eu_eidas_qes", "key": {"status": "enabled", "algo": [algo], "len": 2048}, "cert": {"status": "valid", "certificates": [self.cert("person"), self.cert("ca")]}, "auth": {"mode": "oauth2code"}, "SCAL": "2", "multisign": 1}))
            }
            "credentials/authorize" if b["authData"][0] == json!({"id": "PIN", "value": "1234"}) => {
                *self.approved.lock().unwrap() = b["hashes"].as_array().unwrap().iter().map(|h| h.as_str().unwrap().into()).collect();
                (200, json!({"SAD": "sad-1"}))
            }
            "credentials/authorize" => (400, json!({"error": "invalid_authentication_data", "error_description": "The authentication data is invalid"})),
            "signatures/signHash" => {
                assert!(bearer == Some("Bearer cred") || (bearer == Some("Bearer svc") && b["SAD"] == "sad-1"));
                let h = b["hashes"][0].as_str().unwrap();
                if !self.approved.lock().unwrap().iter().any(|a| a == h) { return (400, json!({"error": "invalid_request", "error_description": "Hash is not authorized by the SAD."})); }
                self.dir.put("h", B64.decode(h).unwrap());
                self.dir.ok(&format!("openssl pkeyutl -sign -in h -inkey {}.key -pkeyopt digest:sha256 -out s", if self.wrong_key { "other" } else { "person" }));
                let mut s = self.dir.get("s");
                if self.plain_ec { let n = |b: &[u8]| { let b = &b[b.len().saturating_sub(32)..]; [vec![0u8; 32 - b.len()], b.to_vec()].concat() }; let l = s[3] as usize; s = [n(&s[4..4 + l]), n(&s[6 + l..])].concat(); }
                (200, json!({"signatures": [B64.encode(s)]}))
            }
            other => panic!("{other}"),
        }
    }
}
#[async_trait::async_trait]
impl Http for Provider {
    async fn send(&self, r: HttpRequest) -> Result<HttpResponse> {
        self.seen.lock().unwrap().push(format!("{} {}", r.url, String::from_utf8_lossy(&r.body)));
        let (status, v) = self.answer(&r);
        Ok(HttpResponse { status, body: v.to_string().into_bytes() })
    }
}
fn info() -> SealInfo { SealInfo { at: chrono::Utc::now(), name: None, reason: None, location: None } }
fn page() -> Vec<u8> { plain_pdf(&[("", HELLO)]) }

async fn whole_way(p: Provider) -> Result<Vec<u8>> {
    let p = Arc::new(p);
    let csc = Csc::new("https://api.provider.test/csc/v2/", "ks", "hush", p.clone())?;
    let s = csc.service().await?;
    assert_eq!(s.name, "Pretend Trust");
    let c = csc.credentials(&csc.client_token(&s).await?.access_token, None).await?.remove(0);
    assert!(c.usable && c.bound_to_hash);
    let prepared = prepare(&page(), &c.chain, c.algorithm.unwrap(), &info())?;
    // The person is away in the browser meanwhile; both survive being stored.
    let prepared: Prepared = serde_json::from_str(&serde_json::to_string(&prepared).unwrap()).unwrap();
    let c: Credential = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
    let (verifier, challenge) = pkce()?;
    let ask = AuthorizeRequest { redirect_uri: "https://ks.test/back", state: "0123456789abcdef", challenge: &challenge, language: Some("nl") };
    let code = p.approve(&csc.authorize_url(&s, &c.id, &[prepared.hash()], &ask)?);
    assert!(matches!(csc.token(&s, &code, "https://ks.test/back", "stolen").await, Err(Error::Provider { status: 400, .. })));
    let t = csc.token(&s, &code, "https://ks.test/back", &verifier).await?;
    assert!(matches!(csc.sign_hash(&c, &[[0; 32]], &Authorization::Token(t.access_token.clone())).await, Err(Error::Provider { .. })), "only the approved hash");
    let sig = csc.sign_hash(&c, &[prepared.hash()], &Authorization::Token(t.access_token)).await?.remove(0);
    let out = finish(&prepared, &sig, None).await?;
    assert!(!p.seen.lock().unwrap().iter().any(|r| r.contains("Original")), "the document stays here");
    Ok(out)
}

#[tokio::test]
async fn a_person_signs_at_their_provider() {
    for (key, issuer, plain_ec) in [("rsa:2048", false, false), ("ec", true, false), ("ec", false, true)] {
        let mut p = Provider::new(key, QC); p.issuer = issuer; p.plain_ec = plain_ec;
        let out = whole_way(p).await.unwrap();
        let r = verify(&out).unwrap();
        assert!(intact(&r), "{r:?}");
        let c = r[0].certificate.as_ref().unwrap();
        assert_eq!((c.common_name.as_str(), c.declares), ("person", Some(Level::Qualified)));
        let d = Dir::new(); d.put("f.pdf", &out); assert!(d.run("pdfsig -nocert f.pdf").1.contains("Signature is Valid"));
    }
}

#[tokio::test]
async fn the_providers_word_is_not_enough() {
    // It calls the key "eu_eidas_qes", but the certificate says nothing of the kind.
    let csc = Csc::new("https://api.provider.test/csc/v2", "ks", "hush", Arc::new(Provider::new("ec", ORDINARY))).unwrap();
    assert_eq!(csc.credential("svc", "GX/01+2").await.unwrap().level, None);
    // And a signature by another key is refused.
    let mut p = Provider::new("ec", QC); p.wrong_key = true;
    assert!(matches!(whole_way(p).await, Err(Error::Key(_))));
}

#[tokio::test]
async fn codes_entered_here() {
    let csc = Csc::new("https://api.provider.test/csc/v2", "ks", "hush", Arc::new(Provider::new("rsa:2048", QC))).unwrap();
    let c = csc.credential("svc", "GX/01+2").await.unwrap();
    let p = prepare(&page(), &c.chain, c.algorithm.unwrap(), &info()).unwrap();
    let pin = |pin: &str| vec![("PIN".to_string(), pin.to_string())];
    assert!(matches!(csc.authorize("svc", &c, &[p.hash()], &pin("0")).await, Err(Error::Provider { code, .. }) if code == "invalid_authentication_data"));
    let a = csc.authorize("svc", &c, &[p.hash()], &pin("1234")).await.unwrap();
    let sig = csc.signer(c, a).unwrap().sign(p.message()).await.unwrap();
    assert!(intact(&verify(&finish(&p, &sig, None).await.unwrap()).unwrap()));
}

#[test]
fn unsafe_addresses_are_refused() {
    let http = Arc::new(FakeTsa { dir: Dir::new(), forge: false });
    for u in ["http://api.provider.test/csc/v2", "file:///etc/passwd", "https://user:pw@x.test", "nonsense"] { assert!(Csc::new(u, "a", "b", http.clone()).is_err(), "{u}"); }
}
