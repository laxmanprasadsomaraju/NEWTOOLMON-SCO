//! Asks a timestamp service (RFC 3161) to vouch for when something existed.
use crate::der::{INT, OCTETS, SEQ, SHA256, Tlv, oid, seq, sha256, tlv};
use crate::{Error, Http, HttpRequest, Result, verify};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use std::sync::Arc;

#[derive(Clone)]
pub struct Tsa {
    pub url: String,
    pub http: Arc<dyn Http>,
    /// Sent as HTTP Basic, when the service asks for an account.
    pub login: Option<(String, String)>,
}
impl Tsa {
    pub fn new(url: impl Into<String>, http: Arc<dyn Http>) -> Self { Tsa { url: url.into(), http, login: None } }
    /// The token (DER) over `data`, checked before it is accepted. Only a hash is sent.
    pub(crate) async fn stamp(&self, data: &[u8]) -> Result<Vec<u8>> {
        let bad = |m: &str| Error::Network(format!("The timestamp service {m}"));
        let mut nonce = [0u8; 9];
        ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut nonce[1..]).map_err(|_| Error::Key("No random numbers available".into()))?;
        // Positive and in shortest form, as DER integers must be.
        nonce[1] = nonce[1] & 0x7f | 0x01;
        let nonce = tlv(INT, &nonce[1..]);
        let imprint = seq(&[&seq(&[&oid(SHA256), &tlv(5, &[])]), &tlv(OCTETS, &sha256(data))]);
        let body = seq(&[&tlv(INT, &[1]), &imprint, &nonce, &tlv(1, &[0xff])]);
        let mut headers = vec![("Content-Type".into(), "application/timestamp-query".into()), ("Accept".into(), "application/timestamp-reply".into())];
        if let Some((u, p)) = &self.login { headers.push(("Authorization".into(), format!("Basic {}", B64.encode(format!("{u}:{p}"))))); }
        let r = self.http.send(HttpRequest { method: "POST", url: self.url.clone(), headers, body, max_response: 100_000 }).await?;
        if r.status != 200 { return Err(bad(&format!("answered {}", r.status))); }
        let parts = Tlv::parse(&r.body).and_then(|t| t.is(SEQ)).and_then(|t| t.kids()).ok_or_else(|| bad("sent something we can't read"))?;
        let status = parts.first().and_then(|t| t.kids()).and_then(|k| k.first().map(|t| t.body.to_vec()));
        if !matches!(status.as_deref(), Some([0 | 1])) { return Err(bad("refused the request")); }
        let token = parts.get(1).ok_or_else(|| bad("sent no timestamp"))?.full;
        let t = verify::token(token, data);
        if !t.report.ok { return Err(bad(&format!("sent a timestamp that doesn't hold: {}", t.report.problem.unwrap_or_default()))); }
        if t.nonce.as_deref() != Some(&nonce[2..]) { return Err(bad("answered another request")); }
        Ok(token.to_vec())
    }
}
