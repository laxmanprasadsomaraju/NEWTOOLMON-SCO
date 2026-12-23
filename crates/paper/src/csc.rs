//! Signing with a key that a provider keeps for a person (Cloud Signature Consortium API v2, numbers below are its
//! sections). Only the hash of what is signed leaves this server. The usual way:
//! `service` → `credentials` → [`crate::prepare`] → `authorize_url` with the hash → the person approves at the provider →
//! `token` with the code that comes back → `sign_hash` → [`crate::finish`].
//! What kind of signature results is read from the person's certificate ([`Credential::level`]), never from what the
//! provider's API calls it; `finish` checks that the signature really belongs to that certificate.
use crate::certs::{self, Level};
use crate::der::{SHA256, sha256};
use crate::{Algorithm, Error, Http, HttpRequest, Result, Signer, input};
use base64::{Engine, engine::general_purpose::{STANDARD as B64, URL_SAFE_NO_PAD as B64URL}};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Arc;
use url::Url;

const MAX_ANSWER: usize = 1 << 20;
const RSA: &str = "1.2.840.113549.1.1.1";
const RSA_SHA256: &str = "1.2.840.113549.1.1.11";
const ECDSA_SHA256: &str = "1.2.840.10045.4.3.2";

/// A provider. `base` is the service address up to and including `/csc/v2`; `client_secret` is only sent to its token address.
#[derive(Clone)]
pub struct Csc { base: Url, client_id: String, client_secret: String, http: Arc<dyn Http> }

/// What the provider says about itself (11.1).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Service {
    pub name: String,
    pub region: String,
    pub description: String,
    /// `oauth2code`, `oauth2client`, …
    pub auth_types: Vec<String>,
    pub methods: Vec<String>,
    pub authorize_url: Option<String>,
    pub token_url: Option<String>,
}
/// One signing key of a person (11.5).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Credential {
    pub id: String,
    pub description: Option<String>,
    /// The key may be used and the provider knows nothing against the certificate.
    pub usable: bool,
    pub algorithm: Option<Algorithm>,
    /// The name of `algorithm` this provider understands.
    sign_algo: String,
    /// DER certificates, the person's own first.
    pub chain: Vec<Vec<u8>>,
    /// From the certificate; None means nothing more than an ordinary signature may be claimed.
    pub level: Option<Level>,
    /// `oauth2code` (approve in the browser) or `explicit` (codes entered here).
    pub auth_mode: String,
    /// The approval holds for exactly the hashes shown (SCAL 2).
    pub bound_to_hash: bool,
    /// For `explicit`: what has to be entered, as the provider describes it.
    pub auth_objects: Value,
}
/// Where to send the person (8.4.2). `state` and the verifier belong to this one request: keep them with it, and compare
/// the state on return.
#[derive(Debug, Clone)]
pub struct AuthorizeRequest<'a> {
    pub redirect_uri: &'a str,
    pub state: &'a str,
    /// From [`pkce`].
    pub challenge: &'a str,
    pub language: Option<&'a str>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Token { pub access_token: String, pub refresh_token: Option<String>, pub expires_in: u64, pub credential_id: Option<String> }
impl std::fmt::Debug for Token { fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str("Token(hidden)") } }
/// Permission to use a key once.
#[derive(Clone)]
pub enum Authorization {
    /// The token that came with scope `credential`.
    Token(String),
    /// The provider's activation data, next to a token for the service.
    Sad { sad: String, service_token: String },
}

/// `(verifier, challenge)` for RFC 7636, method S256.
pub fn pkce() -> Result<(String, String)> {
    let mut b = [0u8; 32];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut b).map_err(|_| Error::Key("No random numbers available".into()))?;
    let v = B64URL.encode(b);
    let c = B64URL.encode(sha256(v.as_bytes()));
    Ok((v, c))
}
fn odd() -> Error { Error::Network("The signing provider sent something we can't read".into()) }
fn text(v: &Value) -> String { v.as_str().unwrap_or("").chars().take(500).collect() }
fn texts(v: &Value) -> Vec<String> { v.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect() }

impl Csc {
    pub fn new(base: &str, client_id: &str, client_secret: &str, http: Arc<dyn Http>) -> Result<Self> {
        Ok(Csc { base: address(base)?, client_id: client_id.into(), client_secret: client_secret.into(), http })
    }
    async fn call(&self, method: &str, token: Option<&str>, body: Value) -> Result<(u16, Value)> {
        let mut headers = vec![("Content-Type".to_string(), "application/json".to_string()), ("Accept".into(), "application/json".into())];
        if let Some(t) = token { headers.push(("Authorization".into(), format!("Bearer {t}"))); }
        let url = format!("{}/{method}", self.base.as_str().trim_end_matches('/'));
        self.send(HttpRequest { method: "POST", url, headers, body: body.to_string().into_bytes(), max_response: MAX_ANSWER }).await
    }
    async fn send(&self, r: HttpRequest) -> Result<(u16, Value)> {
        let a = self.http.send(r).await?;
        if a.body.len() > MAX_ANSWER { return Err(odd()); }
        let v = serde_json::from_slice::<Value>(&a.body);
        if !(200..300).contains(&a.status) {
            let v = v.unwrap_or_default();
            let code = text(&v["error"]);
            let message = [text(&v["error_description"]), code.clone(), format!("status {}", a.status)].into_iter().find(|s| !s.is_empty()).unwrap_or_default();
            return Err(Error::Provider { status: a.status, code, message });
        }
        Ok((a.status, v.map_err(|_| odd())?))
    }

    /// Asks what this provider can do, and finds its sign-in addresses.
    pub async fn service(&self) -> Result<Service> {
        let (_, v) = self.call("info", None, json!({})).await?;
        let mut s = Service { name: text(&v["name"]), region: text(&v["region"]), description: text(&v["description"]), auth_types: texts(&v["authType"]), methods: texts(&v["methods"]), authorize_url: None, token_url: None };
        if let Some(b) = v["oauth2"].as_str() {
            let b = address(b)?; let b = b.as_str().trim_end_matches('/');
            // Some providers already give the address including "oauth2".
            let b = b.strip_suffix("/oauth2").unwrap_or(b);
            s.authorize_url = Some(format!("{b}/oauth2/authorize")); s.token_url = Some(format!("{b}/oauth2/token"));
        } else if let Some(i) = v["oauth2Issuer"].as_str() {
            let i = address(i)?;
            // RFC 8414: the well-known part goes between the host and the path.
            let mut u = i.clone(); u.set_path(&format!("/.well-known/oauth-authorization-server{}", i.path().trim_end_matches('/')));
            let (_, m) = self.send(HttpRequest { method: "GET", url: u.into(), headers: vec![("Accept".into(), "application/json".into())], body: vec![], max_response: MAX_ANSWER }).await?;
            if m["issuer"].as_str().map(|x| x.trim_end_matches('/')) != Some(i.as_str().trim_end_matches('/')) { return Err(odd()); }
            let get = |k: &str| address(m[k].as_str().unwrap_or("")).map(String::from);
            s.authorize_url = Some(get("authorization_endpoint")?); s.token_url = Some(get("token_endpoint")?);
        }
        Ok(s)
    }

    /// The person signs in, without signing anything yet: gives a token to list their keys.
    pub fn login_url(&self, service: &Service, r: &AuthorizeRequest) -> Result<String> { Ok(self.start(service, r, "service")?.into()) }
    /// The person approves signing exactly these hashes ([`crate::Prepared::hash`]) with this key.
    pub fn authorize_url(&self, service: &Service, credential: &str, hashes: &[[u8; 32]], r: &AuthorizeRequest) -> Result<String> {
        if hashes.is_empty() || credential.is_empty() { return input("There is nothing to sign"); }
        let mut u = self.start(service, r, "credential")?;
        u.query_pairs_mut().append_pair("credentialID", credential).append_pair("numSignatures", &hashes.len().to_string())
            .append_pair("hashes", &hashes.iter().map(|h| B64URL.encode(h)).collect::<Vec<_>>().join(",")).append_pair("hashAlgorithmOID", SHA256);
        Ok(u.into())
    }
    fn start(&self, service: &Service, r: &AuthorizeRequest, scope: &str) -> Result<Url> {
        if r.state.len() < 16 || r.challenge.len() != 43 { return input("The request needs a random state and challenge"); }
        let mut u = address(service.authorize_url.as_deref().ok_or(Error::Input("This provider has no sign-in in the browser".into()))?)?;
        u.query_pairs_mut().append_pair("response_type", "code").append_pair("client_id", &self.client_id).append_pair("redirect_uri", r.redirect_uri).append_pair("scope", scope)
            .append_pair("code_challenge", r.challenge).append_pair("code_challenge_method", "S256").append_pair("state", r.state);
        if let Some(l) = r.language { u.query_pairs_mut().append_pair("lang", l); }
        Ok(u)
    }

    /// Trades the code from the browser for a token (8.4.4).
    pub async fn token(&self, service: &Service, code: &str, redirect_uri: &str, verifier: &str) -> Result<Token> {
        self.ask_token(service, &[("grant_type", "authorization_code"), ("code", code), ("redirect_uri", redirect_uri), ("code_verifier", verifier)]).await
    }
    pub async fn refresh(&self, service: &Service, refresh_token: &str) -> Result<Token> { self.ask_token(service, &[("grant_type", "refresh_token"), ("refresh_token", refresh_token)]).await }
    /// Signs in as the organisation itself, for providers with one shared account.
    pub async fn client_token(&self, service: &Service) -> Result<Token> { self.ask_token(service, &[("grant_type", "client_credentials"), ("scope", "service")]).await }
    async fn ask_token(&self, service: &Service, form: &[(&str, &str)]) -> Result<Token> {
        let url = address(service.token_url.as_deref().ok_or(Error::Input("This provider has no sign-in in the browser".into()))?)?;
        let body = url::form_urlencoded::Serializer::new(String::new()).extend_pairs(form).append_pair("client_id", &self.client_id).append_pair("client_secret", &self.client_secret).finish();
        let headers = vec![("Content-Type".to_string(), "application/x-www-form-urlencoded".to_string()), ("Accept".into(), "application/json".into())];
        let (_, v) = self.send(HttpRequest { method: "POST", url: url.into(), headers, body: body.into_bytes(), max_response: MAX_ANSWER }).await?;
        let access_token = v["access_token"].as_str().filter(|t| !t.is_empty()).ok_or_else(odd)?.to_string();
        if v["token_type"].as_str().is_some_and(|t| !t.eq_ignore_ascii_case("bearer")) { return Err(odd()); }
        Ok(Token { access_token, refresh_token: v["refresh_token"].as_str().map(str::to_string), expires_in: v["expires_in"].as_u64().unwrap_or(3600), credential_id: v["credentialID"].as_str().map(str::to_string) })
    }

    /// The keys behind a token (11.4). `user` only when the token belongs to the organisation rather than to a person.
    pub async fn credentials(&self, token: &str, user: Option<&str>) -> Result<Vec<Credential>> {
        let mut q = json!({});
        if let Some(u) = user { q["userID"] = u.into(); }
        let (_, v) = self.call("credentials/list", Some(token), q).await?;
        let mut out = vec![];
        for id in texts(&v["credentialIDs"]).iter().take(50) { out.push(self.credential(token, id).await?); }
        Ok(out)
    }
    /// One key with its certificates (11.5).
    pub async fn credential(&self, token: &str, id: &str) -> Result<Credential> {
        let (_, v) = self.call("credentials/info", Some(token), json!({"credentialID": id, "certificates": "chain", "certInfo": true, "authInfo": true})).await?;
        let chain = v["cert"]["certificates"].as_array().into_iter().flatten().take(20).map(|c| c.as_str().and_then(|c| B64.decode(c.split_whitespace().collect::<String>()).ok()).ok_or_else(odd)).collect::<Result<Vec<_>>>()?;
        let info = certs::describe(chain.first().ok_or_else(odd)?)?;
        let algos = texts(&v["key"]["algo"]);
        let has = |a: &str| algos.iter().any(|x| x == a);
        let (algorithm, sign_algo) = if has(RSA_SHA256) { (Some(Algorithm::RsaSha256), RSA_SHA256) } else if has(RSA) { (Some(Algorithm::RsaSha256), RSA) } else if has(ECDSA_SHA256) { (Some(Algorithm::EcdsaP256Sha256), ECDSA_SHA256) } else { (None, "") };
        let now = chrono::Utc::now();
        // SCAL stands inside "auth" in some versions of the text and beside it in others.
        let scal = v["SCAL"].as_str().or(v["auth"]["SCAL"].as_str());
        Ok(Credential {
            id: id.into(), description: v["description"].as_str().map(str::to_string),
            usable: v["key"]["status"] == "enabled" && v["cert"]["status"].as_str().is_none_or(|s| s == "valid") && info.from <= now && now <= info.until && algorithm.is_some(),
            algorithm, sign_algo: sign_algo.into(), level: info.declares, chain, auth_mode: text(&v["auth"]["mode"]), bound_to_hash: scal == Some("2"), auth_objects: v["auth"]["objects"].clone(),
        })
    }

    /// For keys unlocked with codes entered here (11.6). `answers` are `(id, value)` for the credential's `auth_objects`.
    pub async fn authorize(&self, token: &str, credential: &Credential, hashes: &[[u8; 32]], answers: &[(String, String)]) -> Result<Authorization> {
        let data: Vec<Value> = answers.iter().map(|(id, v)| json!({"id": id, "value": v})).collect();
        let (status, v) = self.call("credentials/authorize", Some(token), json!({"credentialID": credential.id, "numSignatures": hashes.len(), "hashes": hashes.iter().map(|h| B64.encode(h)).collect::<Vec<_>>(), "hashAlgorithmOID": SHA256, "authData": data})).await?;
        if status == 202 { return Err(Error::Provider { status, code: "pending".into(), message: "it is still waiting for approval on another device, which isn't supported".into() }); }
        Ok(Authorization::Sad { sad: v["SAD"].as_str().filter(|s| !s.is_empty()).ok_or_else(odd)?.to_string(), service_token: token.into() })
    }
    /// Signs hashes (11.10). Answers in the same order.
    pub async fn sign_hash(&self, credential: &Credential, hashes: &[[u8; 32]], authorization: &Authorization) -> Result<Vec<Vec<u8>>> {
        let mut q = json!({"credentialID": credential.id, "hashes": hashes.iter().map(|h| B64.encode(h)).collect::<Vec<_>>(), "hashAlgorithmOID": SHA256, "signAlgo": credential.sign_algo});
        let token = match authorization { Authorization::Token(t) => t, Authorization::Sad { sad, service_token } => { q["SAD"] = sad.as_str().into(); service_token } };
        let (_, v) = self.call("signatures/signHash", Some(token), q).await?;
        let out = v["signatures"].as_array().ok_or_else(odd)?.iter().map(|s| s.as_str().and_then(|s| B64.decode(s).ok()).ok_or_else(odd)).collect::<Result<Vec<_>>>()?;
        if out.len() != hashes.len() { return Err(odd()); }
        Ok(if credential.algorithm == Some(Algorithm::EcdsaP256Sha256) { out.into_iter().map(ec_der).collect() } else { out })
    }
    /// Ready for [`crate::seal`], when permission doesn't depend on the hash.
    pub fn signer(&self, credential: Credential, authorization: Authorization) -> Result<CscSigner> {
        let Some(algorithm) = credential.algorithm.filter(|_| credential.usable) else { return Err(Error::Key("This key can't be used for signing".into())) };
        Ok(CscSigner { csc: self.clone(), credential, authorization, algorithm })
    }
}
/// Only https: tokens and approvals travel over these addresses.
fn address(s: &str) -> Result<Url> {
    match Url::parse(s) { Ok(u) if u.scheme() == "https" && u.host_str().is_some() && u.username().is_empty() && u.password().is_none() => Ok(u), _ => input("The provider's address must start with https://") }
}
/// Some providers return the two numbers side by side instead of the DER form that certificates use.
fn ec_der(s: Vec<u8>) -> Vec<u8> {
    use crate::der::{INT, SEQ, Tlv, seq, tlv};
    if s.len() != 64 || Tlv::parse(&s).is_some_and(|t| t.tag == SEQ && t.kids().is_some_and(|k| k.len() == 2 && k.iter().all(|k| k.tag == INT))) { return s; }
    let int = |b: &[u8]| { let b: Vec<u8> = b.iter().copied().skip_while(|x| *x == 0).collect(); tlv(INT, &if b.first().is_none_or(|x| *x >= 0x80) { [&[0], &b[..]].concat() } else { b }) };
    seq(&[&int(&s[..32]), &int(&s[32..])])
}

/// A key at the provider as a [`Signer`].
pub struct CscSigner { csc: Csc, credential: Credential, authorization: Authorization, algorithm: Algorithm }
#[async_trait::async_trait]
impl Signer for CscSigner {
    fn chain(&self) -> &[Vec<u8>] { &self.credential.chain }
    fn algorithm(&self) -> Algorithm { self.algorithm }
    async fn sign(&self, message: &[u8]) -> Result<Vec<u8>> {
        self.csc.sign_hash(&self.credential, &[sha256(message)], &self.authorization).await?.pop().ok_or_else(odd)
    }
}
