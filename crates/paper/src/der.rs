//! The little ASN.1 that signatures need. Reading never copies and never looks past what it was given.
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Copy)]
pub(crate) struct Tlv<'a> { pub tag: u8, pub body: &'a [u8], pub full: &'a [u8] }
/// The first value and what follows it. Only the definite, short form DER uses.
pub(crate) fn read(b: &[u8]) -> Option<(Tlv<'_>, &[u8])> {
    let (&tag, &first) = (b.first()?, b.get(1)?);
    if tag & 0x1f == 0x1f { return None; }
    let (head, len) = if first < 0x80 { (2, first as usize) } else {
        let n = (first & 0x7f) as usize;
        if n == 0 || n > 4 { return None; }
        (2 + n, b.get(2..2 + n)?.iter().fold(0usize, |v, x| v << 8 | *x as usize))
    };
    let end = head.checked_add(len)?;
    Some((Tlv { tag, body: b.get(head..end)?, full: &b[..end] }, &b[end..]))
}
impl<'a> Tlv<'a> {
    pub fn parse(b: &'a [u8]) -> Option<Self> { read(b).filter(|(_, r)| r.is_empty()).map(|(t, _)| t) }
    pub fn is(self, tag: u8) -> Option<Self> { (self.tag == tag).then_some(self) }
    pub fn kids(self) -> Option<Vec<Tlv<'a>>> {
        let (mut out, mut b) = (vec![], self.body);
        while !b.is_empty() { let (t, r) = read(b)?; out.push(t); b = r; if out.len() > 10_000 { return None; } }
        Some(out)
    }
}

pub(crate) const SEQ: u8 = 0x30;
pub(crate) const SET: u8 = 0x31;
pub(crate) const INT: u8 = 0x02;
pub(crate) const OCTETS: u8 = 0x04;
pub(crate) const OID: u8 = 0x06;

pub(crate) fn tlv(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    let n = body.len();
    if n < 0x80 { out.push(n as u8); } else { let b: Vec<u8> = n.to_be_bytes().into_iter().skip_while(|b| *b == 0).collect(); out.push(0x80 | b.len() as u8); out.extend(b); }
    out.extend_from_slice(body);
    out
}
pub(crate) fn seq(parts: &[&[u8]]) -> Vec<u8> { tlv(SEQ, &parts.concat()) }
/// A DER set is sorted by its encoded members.
pub(crate) fn set(mut parts: Vec<Vec<u8>>) -> Vec<u8> { parts.sort(); tlv(SET, &parts.concat()) }
pub(crate) fn oid(dotted: &str) -> Vec<u8> {
    let n: Vec<u64> = dotted.split('.').map(|p| p.parse().unwrap_or(0)).collect();
    let mut body = vec![];
    for v in std::iter::once(n[0] * 40 + n[1]).chain(n[2..].iter().copied()) {
        let mut b = vec![(v & 0x7f) as u8]; let mut v = v >> 7;
        while v > 0 { b.push((v & 0x7f) as u8 | 0x80); v >>= 7; }
        body.extend(b.into_iter().rev());
    }
    tlv(OID, &body)
}
/// Same object identifier?
pub(crate) fn is_oid(t: &Tlv, dotted: &str) -> bool { t.full == oid(dotted) }
pub(crate) fn sha256(b: &[u8]) -> [u8; 32] { Sha256::digest(b).into() }

pub(crate) const DATA: &str = "1.2.840.113549.1.7.1";
pub(crate) const SIGNED_DATA: &str = "1.2.840.113549.1.7.2";
pub(crate) const CONTENT_TYPE: &str = "1.2.840.113549.1.9.3";
pub(crate) const MESSAGE_DIGEST: &str = "1.2.840.113549.1.9.4";
pub(crate) const SIGNING_CERT_V2: &str = "1.2.840.113549.1.9.16.2.47";
pub(crate) const TIMESTAMP_TOKEN: &str = "1.2.840.113549.1.9.16.2.14";
pub(crate) const TST_INFO: &str = "1.2.840.113549.1.9.16.1.4";
pub(crate) const SHA256: &str = "2.16.840.1.101.3.4.2.1";
