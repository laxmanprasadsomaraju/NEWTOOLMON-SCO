//! The OpenID Connect half of single sign-on: finding a provider, sending people there, and believing only what it signed.
use crate::{ctx::App, egress::{self, Req, Res}, error::{Error, Result, bad, field}};
use base64::{Engine, engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD as B64}};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, jwk::{Jwk, JwkSet, PublicKeyUse}};
use serde::Deserialize;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, sync::{LazyLock, Mutex}, time::{Duration, Instant}};
use subtle::ConstantTimeEq;
use url::Url;

/// Short-lived answers from providers, per process. Losing them costs one more request.
struct Cache<T>(Mutex<HashMap<String, (Instant, T)>>);
impl<T: Clone> Cache<T> {
    fn get(&self, k: &str) -> Option<T> { self.0.lock().unwrap_or_else(|e| e.into_inner()).get(k).filter(|(at, _)| at.elapsed() < Duration::from_secs(3600)).map(|(_, v)| v.clone()) }
    fn put(&self, k: &str, v: T) { let mut m = self.0.lock().unwrap_or_else(|e| e.into_inner()); if m.len() > 1000 { m.clear(); } m.insert(k.into(), (Instant::now(), v)); }
}
static PROVIDERS: LazyLock<Cache<Provider>> = LazyLock::new(|| Cache(Default::default()));
static KEYS: LazyLock<Cache<JwkSet>> = LazyLock::new(|| Cache(Default::default()));

#[derive(Debug, Clone, Deserialize)]
pub struct Provider {
    pub issuer: String, authorization_endpoint: String, token_endpoint: String, jwks_uri: String, #[serde(default)] userinfo_endpoint: Option<String>,
    #[serde(default)] token_endpoint_auth_methods_supported: Vec<String>, #[serde(default)] code_challenge_methods_supported: Option<Vec<String>>, #[serde(default)] pub authorization_response_iss_parameter_supported: bool,
}
/// Only signatures made with a private key the provider keeps. Never `none`, and never one made with our own client secret.
const ALGS: [Algorithm; 9] = [Algorithm::RS256, Algorithm::RS384, Algorithm::RS512, Algorithm::PS256, Algorithm::PS384, Algorithm::PS512, Algorithm::ES256, Algorithm::ES384, Algorithm::EdDSA];

async fn call(app: &App, mut r: Req) -> Result<Res> { r.lane = egress::Lane::SignIn; r.timeout = Duration::from_secs(10); egress::send(app, r).await }
async fn json<T: serde::de::DeserializeOwned>(app: &App, url: &str, what: &str) -> Result<T> {
    let r = call(app, Req::new(reqwest::Method::GET, url).header("accept", "application/json")).await?;
    if r.status != 200 { return bad(format!("The provider answered {} when asked for {what}", r.status)); }
    serde_json::from_slice(&r.body).or_else(|_| bad(format!("The provider's {what} can't be read")))
}

/// Without the slash at the end, which people add and leave out as they like. What the provider calls itself decides.
pub fn issuer(app: &App, s: &str) -> Result<String> {
    let s = s.trim().trim_end_matches("/.well-known/openid-configuration");
    let u = egress::check_lane(app, s, egress::Lane::SignIn).map_err(|e| Error::Field { field: "issuer".into(), message: e.to_string() })?;
    if u.query().is_some() || u.fragment().is_some() { return field("issuer", "Leave out everything after ? or #"); }
    Ok(s.into())
}
pub async fn discover(app: &App, issuer: &str, fresh: bool) -> Result<Provider> {
    if let (false, Some(p)) = (fresh, PROVIDERS.get(issuer)) { return Ok(p); }
    let p: Provider = json(app, &format!("{}/.well-known/openid-configuration", issuer.trim_end_matches('/')), "settings").await?;
    // Otherwise one provider could pass itself off as another.
    if p.issuer != issuer { return field("issuer", format!("The provider at this address calls itself {}. Enter exactly that.", p.issuer.chars().take(200).collect::<String>())); }
    if p.code_challenge_methods_supported.as_ref().is_some_and(|m| !m.iter().any(|m| m == "S256")) { return field("issuer", "This provider doesn't support PKCE with S256, which we need to sign people in safely"); }
    for u in [&p.authorization_endpoint, &p.token_endpoint, &p.jwks_uri].into_iter().chain(&p.userinfo_endpoint) { egress::check_lane(app, u, egress::Lane::SignIn).map_err(|_| Error::Bad("The provider's settings name an address that isn't allowed".into()))?; }
    PROVIDERS.put(issuer, p.clone()); Ok(p)
}

/// What one visit has to bring back unchanged.
pub struct Visit<'a> { pub client_id: &'a str, pub redirect: &'a str, pub scopes: &'a str, pub state: &'a str, pub nonce: &'a str, pub verifier: &'a str, pub hint: Option<&'a str>, /** Ask who it is even if the provider still knows. */ pub again: bool }
pub fn leave(p: &Provider, v: &Visit) -> Result<String> {
    let mut u = Url::parse(&p.authorization_endpoint).map_err(anyhow::Error::from)?;
    { let mut q = u.query_pairs_mut();
      q.append_pair("response_type", "code").append_pair("client_id", v.client_id).append_pair("redirect_uri", v.redirect).append_pair("scope", v.scopes).append_pair("state", v.state).append_pair("nonce", v.nonce)
        .append_pair("code_challenge", &B64.encode(Sha256::digest(v.verifier.as_bytes()))).append_pair("code_challenge_method", "S256");
      if let Some(h) = v.hint { q.append_pair("login_hint", h); }
        if v.again { q.append_pair("prompt", "select_account"); } }
    Ok(u.into())
}

#[derive(Deserialize)] struct Tokens { id_token: Option<String>, access_token: Option<String> }
fn form(v: &[(&str, &str)]) -> Vec<u8> { url::form_urlencoded::Serializer::new(String::new()).extend_pairs(v).finish().into_bytes() }
/// Trades the code for what the provider says about the person. Errors are for our own log and for owners testing; they never contain what the provider answered.
#[allow(clippy::too_many_arguments)] // each is something the answer is checked against
pub async fn collect(app: &App, p: &Provider, client_id: &str, secret: &str, redirect: &str, code: &str, verifier: &str, nonce: &str) -> Result<Map<String, Value>> {
    let mut body = vec![("grant_type", "authorization_code"), ("code", code), ("redirect_uri", redirect), ("code_verifier", verifier)];
    let mut r = Req::new(reqwest::Method::POST, &p.token_endpoint).header("content-type", "application/x-www-form-urlencoded").header("accept", "application/json");
    let how = &p.token_endpoint_auth_methods_supported;
    if how.iter().any(|m| m == "client_secret_post") && !how.iter().any(|m| m == "client_secret_basic") { body.extend([("client_id", client_id), ("client_secret", secret)]); }
    else { let e = |s: &str| url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>(); r = r.header("authorization", format!("Basic {}", STANDARD.encode(format!("{}:{}", e(client_id), e(secret))))); }
    r.body = Some(form(&body));
    let res = call(app, r).await?;
    if res.status != 200 { return bad(if matches!(res.status, 400 | 401) { "The provider didn't accept the client ID and secret, or the sign-in had already been used" } else { "The provider couldn't finish the sign-in" }); }
    let t: Tokens = serde_json::from_slice(&res.body).or_else(|_| bad("The provider's answer can't be read"))?;
    let Some(id) = t.id_token else { return bad("The provider didn't say who signed in: it returned no ID token") };
    let mut claims = check(app, p, client_id, nonce, &id).await?;
    // Some providers keep the address or the groups out of the token. The answer only counts when it is about the same person.
    if let (Some(u), Some(at)) = (&p.userinfo_endpoint, &t.access_token) && !claims.contains_key("email") {
        let r = call(app, Req::new(reqwest::Method::GET, u).header("authorization", format!("Bearer {at}")).header("accept", "application/json")).await?;
        if let (200, Ok(Value::Object(more))) = (r.status, serde_json::from_slice(&r.body)) && more.get("sub") == claims.get("sub") { for (k, v) in more { claims.entry(k).or_insert(v); } }
    }
    Ok(claims)
}

/// The key a token names. Providers change keys, so an unknown one is looked up afresh, but not as often as a stranger likes.
async fn key(app: &App, p: &Provider, kid: Option<&str>, alg: Algorithm) -> Result<Jwk> {
    let pick = |s: &JwkSet| -> Option<Jwk> {
        let fits = |k: &&Jwk| k.common.public_key_use.as_ref().is_none_or(|u| *u == PublicKeyUse::Signature) && DecodingKey::from_jwk(k).is_ok_and(|d| d.family() == alg.family());
        match kid { Some(id) => s.keys.iter().filter(|k| k.common.key_id.as_deref() == Some(id)).find(fits), None => { let mut f = s.keys.iter().filter(fits); let one = f.next(); if f.next().is_some() { None } else { one } } }.cloned()
    };
    if let Some(k) = KEYS.get(&p.jwks_uri).as_ref().and_then(pick) { return Ok(k); }
    app.limits.take("jwks", &p.jwks_uri, 20, 300)?;
    // One key we can't read must not hide the others.
    let raw: Value = json(app, &p.jwks_uri, "keys").await?;
    let set = JwkSet { keys: raw["keys"].as_array().into_iter().flatten().filter_map(|k| serde_json::from_value(k.clone()).ok()).collect() };
    let k = pick(&set); KEYS.put(&p.jwks_uri, set);
    k.map_or_else(|| bad("The sign-in was signed with a key the provider doesn't list"), Ok)
}
async fn check(app: &App, p: &Provider, client_id: &str, nonce: &str, token: &str) -> Result<Map<String, Value>> {
    let no = |why: &str| -> Result<Map<String, Value>> { bad(format!("The provider's answer isn't valid: {why}")) };
    let Ok(head) = jsonwebtoken::decode_header(token) else { return no("it can't be read") };
    if !ALGS.contains(&head.alg) { return no("it isn't signed with a method we accept"); }
    let jwk = key(app, p, head.kid.as_deref(), head.alg).await?;
    let Ok(dk) = DecodingKey::from_jwk(&jwk) else { return no("its key can't be used") };
    let mut v = Validation::new(head.alg); v.leeway = 60; v.validate_nbf = true; v.set_audience(&[client_id]); v.set_issuer(&[&p.issuer]); v.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);
    let c: Map<String, Value> = match jsonwebtoken::decode(token, &dk, &v) { Ok(t) => t.claims, Err(e) => { use jsonwebtoken::errors::ErrorKind::*; return no(match e.kind() { ExpiredSignature => "it has expired; check the clocks of both servers", InvalidAudience => "it was made for another application", InvalidIssuer => "it comes from another provider", InvalidSignature => "its signature is wrong", _ => "it doesn't pass the checks" }) } };
    let now = chrono::Utc::now().timestamp();
    if !c.get("iat").and_then(Value::as_f64).is_some_and(|i| (i as i64) < now + 60 && i as i64 > now - 3600) { return no("it wasn't made just now"); }
    if !c.get("nonce").and_then(Value::as_str).is_some_and(|n| n.as_bytes().ct_eq(nonce.as_bytes()).into()) { return no("it belongs to another sign-in"); }
    // Made for several applications: we must be the one it was issued to.
    let several = c.get("aud").and_then(Value::as_array).is_some_and(|a| a.len() > 1);
    match c.get("azp").and_then(Value::as_str) { Some(a) if a != client_id => return no("it was issued to another application"), None if several => return no("it doesn't say which application it was issued to"), _ => {} }
    if !c.get("sub").and_then(Value::as_str).is_some_and(|s| !s.is_empty() && s.len() <= 255) { return no("it doesn't name anyone"); }
    Ok(c)
}
