//! Stand-in for crates/paper until it is merged. Not a real PDF.
#![allow(dead_code)]
#[path = "paper_types.rs"] mod types;
pub use types::*;
use sha2::{Digest, Sha256};
#[derive(Clone)] pub struct Identity(Vec<u8>);
impl Identity { pub fn to_bytes(&self) -> Vec<u8> { self.0.clone() } pub fn from_bytes(b: &[u8]) -> Result<Self> { Ok(Self(b.to_vec())) } }
pub fn self_made(org: &str) -> Result<Identity> { Ok(Identity(org.as_bytes().to_vec())) }
pub fn from_pkcs12(b: &[u8], _p: &str) -> Result<Identity> { Ok(Identity(b.to_vec())) }
pub struct Tsa { pub url: String }
pub fn image_info(b: &[u8]) -> Result<(u32, u32)> { if b.starts_with(b"\x89PNG") || b.starts_with(&[0xff, 0xd8]) { Ok((1, 1)) } else { Err(Error::Input("Use a PNG or JPEG picture".into())) } }
pub fn render(d: &Doc, _b: &Brand) -> Result<Rendered> {
    fn fields(v: &serde_json::Value, out: &mut Vec<Place>) { if v["type"] == "field" { out.push(Place { id: v["attrs"]["id"].as_str().unwrap_or("").into(), page: 1, x: 0.1, y: 0.1 + 0.05 * out.len() as f64, w: 0.3, h: 0.04 }); } for c in v["content"].as_array().into_iter().flatten() { fields(c, out); } }
    let mut f = vec![]; fields(&d.content, &mut f);
    Ok(Rendered { pdf: format!("%PDF-1.7 stub {}\n{}\n{:?}\n/Type /Page\n", d.title, d.content, d.quote).into_bytes(), fields: f })
}
pub fn certificate(c: &Certificate, _b: &Brand) -> Result<Vec<u8>> { Ok(format!("%PDF-1.7 certificate {c:?}").into_bytes()) }
pub fn inspect(b: &[u8]) -> Result<PdfInfo> { if !b.starts_with(b"%PDF-") { return Err(Error::Malformed("it has no PDF header")); } Ok(PdfInfo { pages: vec![PageInfo { w: 595.0, h: 842.0, rotation: 0 }], ..Default::default() }) }
pub fn overlay(b: &[u8], m: &[Mark]) -> Result<Vec<u8>> { let mut b = b.to_vec(); b.extend(format!("{m:?}").into_bytes()); Ok(b) }
pub async fn seal(b: &[u8], _i: &Identity, _t: Option<&Tsa>, _s: &SealInfo) -> Result<Vec<u8>> { let mut o = b.to_vec(); o.extend(format!("\n%SEAL{}", hex::encode(Sha256::digest(b))).into_bytes()); Ok(o) }
pub fn verify(b: &[u8]) -> Result<Vec<SealReport>> { let n = b.len().saturating_sub(70); if b.len() < 70 || &b[n..n + 6] != b"\n%SEAL" { return Ok(vec![]); } let ok = hex::encode(Sha256::digest(&b[..n])).as_bytes() == &b[n + 6..]; Ok(vec![SealReport { ok, digest_ok: ok, covers_whole_file: true, problems: vec![], certificate: None, issuers: vec![], chain_ok: true, self_made: true, claimed_at: None, reason: None, timestamp: None }]) }
