//! Stand-in for the parts of crates/paper that aren't merged yet: sealing and checking.
pub use keystead_paper::*;
use sha2::{Digest, Sha256};
#[derive(Clone)] pub struct Identity(Vec<u8>);
impl Identity { pub fn to_bytes(&self) -> Vec<u8> { self.0.clone() } pub fn from_bytes(b: &[u8]) -> Result<Self> { Ok(Self(b.to_vec())) } }
pub fn self_made(org: &str) -> Result<Identity> { Ok(Identity(org.as_bytes().to_vec())) }
pub fn from_pkcs12(b: &[u8], _p: &str) -> Result<Identity> { Ok(Identity(b.to_vec())) }
pub struct Tsa { pub url: String }
pub async fn seal(b: &[u8], _i: &Identity, _t: Option<&Tsa>, _s: &SealInfo) -> Result<Vec<u8>> { let mut o = b.to_vec(); o.extend(format!("\n%SEAL{}", hex::encode(Sha256::digest(b))).into_bytes()); Ok(o) }
pub fn verify(b: &[u8]) -> Result<Vec<SealReport>> { let n = b.len().saturating_sub(70); if b.len() < 70 || &b[n..n + 6] != b"\n%SEAL" { return Ok(vec![]); } let ok = hex::encode(Sha256::digest(&b[..n])).as_bytes() == &b[n + 6..]; Ok(vec![SealReport { ok, digest_ok: ok, covers_whole_file: true, problems: vec![], certificate: None, issuers: vec![], chain_ok: true, self_made: true, claimed_at: None, reason: None, timestamp: None }]) }
