//! The one place that talks to the PDF library. Layout is heavy, so it runs off the request threads.
use super::fields::Field;
use crate::{ctx::{App, Tx}, egress, error::{Error, Result}};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use keystead_paper as lib;
use std::sync::Arc;
pub use lib::{Authorization, AuthorizeRequest, Brand, Certificate, Credential, Csc, Doc, Event, Identity, Ink, Level, Mark, PdfInfo, Person, Prepared, Quote, QuoteLine, Rendered, SealInfo, SealReport, Service, Signature, SignatureMark, Tsa, intact, missing_glyphs, pkce};

pub fn wrong(e: lib::Error) -> Error { match e { lib::Error::Render(_) => Error::Internal(anyhow::anyhow!("{e}")), lib::Error::Provider { .. } | lib::Error::Network(_) => Error::Conflict(e.to_string()), e => Error::Bad(e.to_string()) } }
async fn heavy<T: Send + 'static>(f: impl FnOnce() -> lib::Result<T> + Send + 'static) -> Result<T> { tokio::task::spawn_blocking(f).await.map_err(|e| Error::Internal(e.into()))?.map_err(wrong) }

pub async fn render(d: Doc, b: Brand) -> Result<Rendered> { heavy(move || lib::render(&d, &b)).await }
pub async fn certificate(c: Certificate, b: Brand) -> Result<Vec<u8>> { heavy(move || lib::certificate(&c, &b)).await }
/// Refuses what can't be signed here: broken, encrypted, already signed or active files.
pub async fn inspect(pdf: Vec<u8>) -> Result<PdfInfo> {
    let i = heavy(move || lib::inspect(&pdf)).await?;
    if i.encrypted { return Err(wrong(lib::Error::Encrypted)); }
    if i.signed { return Err(wrong(lib::Error::Signed)); }
    if i.active { return Err(Error::Bad("This PDF runs scripts or opens other things. Print it to a new PDF and try again.".into())); }
    Ok(i)
}
pub async fn overlay(pdf: Vec<u8>, marks: Vec<Mark>) -> Result<Vec<u8>> { heavy(move || lib::overlay(&pdf, &marks)).await }
pub async fn verify(pdf: Vec<u8>) -> Result<Vec<SealReport>> { heavy(move || lib::verify(&pdf)).await }
pub async fn image_info(b: Vec<u8>) -> Result<(u32, u32)> { heavy(move || lib::image_info(&b)).await }
pub async fn self_made(org: String) -> Result<Identity> { heavy(move || lib::self_made(&org)).await }
pub async fn seal(pdf: Vec<u8>, id: &Identity, tsa: Option<&Tsa>, info: &SealInfo) -> Result<Vec<u8>> { lib::seal(&pdf, id, tsa, info).await.map_err(wrong) }

pub async fn brand(tx: &mut Tx) -> Result<Brand> {
    let (name, b): (String, Value) = sqlx::query_as("select name, coalesce(settings->'branding', '{}') from orgs where id = cur_org()").fetch_one(&mut *tx.c).await?;
    // Only a logo stored with the settings can be used: nothing is fetched while making a document.
    let logo = b["logo"].as_str().and_then(|l| l.strip_prefix("data:image/")).and_then(|l| l.split_once(";base64,")).and_then(|(_, d)| STANDARD.decode(d).ok()).filter(|l| lib::image_info(l).is_ok());
    Ok(Brand { name, color: b["color"].as_str().map(str::to_string), logo })
}
/// The editor's document in the library's terms: clauses are unwrapped and fields carry their kind and label.
pub fn nodes(v: &Value, fields: &[Field]) -> Value {
    let mut out = vec![];
    for c in v["content"].as_array().into_iter().flatten() {
        match c["type"].as_str().unwrap_or_default() {
            "clause" => out.extend(nodes(c, fields)["content"].as_array().cloned().unwrap_or_default()),
            "quote_table" => out.push(json!({"type": "quoteTable"})), "page_break" => out.push(json!({"type": "pageBreak"})),
            "field" => if let Some(f) = fields.iter().find(|f| f.node_id.is_some() && f.node_id.as_deref() == c["attrs"]["id"].as_str()) { out.push(json!({"type": "field", "attrs": {"id": f.id, "kind": f.kind, "label": f.name()}})); },
            _ => out.push(if c["content"].is_array() { nodes(c, fields) } else { c.clone() }),
        }
    }
    let mut v = v.clone(); if v.is_object() { v["content"] = out.into(); } v
}
pub fn identity(b: &[u8]) -> Result<Identity> { Identity::from_bytes(b).map_err(wrong) }
pub fn identity_bytes(i: &Identity) -> Result<Vec<u8>> { Ok(i.to_bytes()) }
pub async fn from_pkcs12(b: Vec<u8>, password: String) -> Result<Identity> { heavy(move || lib::from_pkcs12(&b, &password)).await }
/// What people may know about the sealing certificate.
pub fn about(i: &Identity) -> Result<Value> { let c = i.info().map_err(wrong)?; let own = c.subject == c.issuer; let mut v = serde_json::to_value(c).map_err(|e| Error::Internal(e.into()))?; v["self_made"] = own.into(); Ok(v) }
pub async fn prepare(pdf: Vec<u8>, c: &Credential, info: SealInfo) -> Result<Prepared> { let (chain, Some(algorithm)) = (c.chain.clone(), c.algorithm) else { return Err(Error::Conflict("This key can't be used for signing".into())) }; heavy(move || lib::prepare(&pdf, &chain, algorithm, &info)).await }
pub async fn finish(p: &Prepared, signature: &[u8], tsa: Option<&Tsa>) -> Result<Vec<u8>> { lib::finish(p, signature, tsa).await.map_err(wrong) }

/// The library's only way out: the same guard as every other request to an address someone typed in.
struct Out(App);
#[async_trait::async_trait]
impl lib::Http for Out {
    async fn send(&self, r: lib::HttpRequest) -> lib::Result<lib::HttpResponse> {
        let method = reqwest::Method::from_bytes(r.method.as_bytes()).map_err(|e| lib::Error::Network(e.to_string()))?;
        let q = egress::Req { method, url: local(&self.0, r.url), headers: r.headers, body: Some(r.body).filter(|b| !b.is_empty()), timeout: std::time::Duration::from_secs(20), max_bytes: r.max_response, lane: egress::Lane::Public };
        egress::send(&self.0, q).await.map(|r| lib::HttpResponse { status: r.status, body: r.body }).map_err(|e| lib::Error::Network(e.to_string()))
    }
}
/// The library insists on https. A provider on this very computer, for trying things out, has no certificate.
fn local(app: &App, url: String) -> String { match url.strip_prefix("https://localhost:") { Some(rest) if app.cfg.allow_private_egress => format!("http://localhost:{rest}"), _ => url } }
pub fn http(app: &App) -> Arc<dyn lib::Http> { Arc::new(Out(app.clone())) }
pub fn tsa(app: &App, url: &str) -> Tsa { Tsa::new(url, http(app)) }
