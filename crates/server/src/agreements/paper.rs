//! The one place that talks to the PDF library. Layout is heavy, so it runs off the request threads.
use super::fields::Field;
use crate::{ctx::Tx, error::{Error, Result}};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use super::paper_stub as lib;
pub use lib::{Brand, Certificate, Doc, Event, Identity, Ink, Mark, PdfInfo, Person, Quote, QuoteLine, Rendered, SealInfo, SealReport, Signature, SignatureMark, Tsa};

fn wrong(e: lib::Error) -> Error { match e { lib::Error::Render(_) => Error::Internal(anyhow::anyhow!("{e}")), e => Error::Bad(e.to_string()) } }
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
pub fn about(_i: &Identity) -> Result<Value> { Ok(json!({"self_made": true})) }
pub fn tsa(_app: &crate::ctx::App, url: &str) -> Tsa { Tsa { url: url.into() } }
