//! What a certificate says, and whether a signature belongs to it.
use crate::der::{OID, SEQ, Tlv, is_oid, oid, sha256};
use crate::{CertificateInfo, Error, Result};
use chrono::DateTime;
use ring::signature as rs;
use serde::{Deserialize, Serialize};
use x509_parser::prelude::*;

/// The stronger kinds of signature under EU rules (eIDAS Art 3(11), 3(12)).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    /// A qualified certificate, without the statement that its key sits in a qualified device.
    Advanced,
    Qualified,
}

pub(crate) fn parse(der: &[u8]) -> Result<X509Certificate<'_>> {
    match X509Certificate::from_der(der) { Ok(([], c)) => Ok(c), _ => Err(Error::Key("That certificate can't be read".into())) }
}

/// Reads one DER certificate.
pub fn describe(der: &[u8]) -> Result<CertificateInfo> {
    let c = parse(der)?;
    let one = |mut i: Box<dyn Iterator<Item = &AttributeTypeAndValue> + '_>| i.next().and_then(|a| a.as_str().ok()).map(str::to_string);
    let time = |t: ASN1Time| DateTime::from_timestamp(t.timestamp(), 0).unwrap_or_default();
    let subject = c.subject().to_string();
    let organization = one(Box::new(c.subject().iter_organization()));
    Ok(CertificateInfo {
        common_name: one(Box::new(c.subject().iter_common_name())).or(organization.clone()).unwrap_or_else(|| subject.clone()),
        organization, issuer: c.issuer().to_string(), subject, serial: c.raw_serial().iter().map(|b| format!("{b:02x}")).collect(),
        from: time(c.validity().not_before), until: time(c.validity().not_after), sha256: sha256(der).iter().map(|b| format!("{b:02x}")).collect(), declares: level(&c),
    })
}

/// Reads the QcStatements (ETSI EN 319 412-5). Qualified needs all three: a qualified certificate, a key in a qualified
/// device, and meant for signatures of people rather than seals or websites. A statement naming the law of particular
/// countries (QcCClegislation) means it is *not* the EU's, so nothing is concluded from it.
fn level(c: &X509Certificate) -> Option<Level> {
    let ext = c.extensions().iter().find(|e| e.oid.to_id_string() == "1.3.6.1.5.5.7.1.3")?;
    let list = Tlv::parse(ext.value)?.kids()?;
    let items: Vec<Vec<Tlv>> = list.iter().filter_map(|t| t.kids()).collect();
    let find = |o: &str| items.iter().find(|s| s.first().is_some_and(|t| is_oid(t, o)));
    if find("0.4.0.1862.1.1").is_none() || find("0.4.0.1862.1.7").is_some() { return None; }
    // Without a stated type it is for signatures; that was the only kind before the statement existed.
    let for_people = match find("0.4.0.1862.1.6") { None => true, Some(s) => s.get(1).and_then(|t| t.kids()).is_some_and(|k| k.iter().any(|t| is_oid(t, "0.4.0.1862.1.6.1"))) };
    if !for_people { return None; }
    Some(if find("0.4.0.1862.1.4").is_some() { Level::Qualified } else { Level::Advanced })
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Hash { Sha256, Sha384, Sha512 }
impl Hash {
    /// Older ones can be forged, so they don't count.
    pub fn of(alg: &Tlv) -> Option<Hash> {
        let k = alg.is(SEQ)?.kids()?; let o = k.first()?.is(OID)?;
        [("2.16.840.1.101.3.4.2.1", Hash::Sha256), ("2.16.840.1.101.3.4.2.2", Hash::Sha384), ("2.16.840.1.101.3.4.2.3", Hash::Sha512)].into_iter().find(|(d, _)| is_oid(&o, d)).map(|(_, h)| h)
    }
    pub fn digest(self, b: &[u8]) -> Vec<u8> {
        use sha2::Digest;
        match self { Hash::Sha256 => sha256(b).to_vec(), Hash::Sha384 => sha2::Sha384::digest(b).to_vec(), Hash::Sha512 => sha2::Sha512::digest(b).to_vec() }
    }
}

/// Did the holder of this key sign `message`? `alg` is the signature's own AlgorithmIdentifier; plain key algorithms take
/// the hash from `hash`. None when the algorithm isn't one we accept.
pub(crate) fn signed_by(spki: &SubjectPublicKeyInfo, alg: &Tlv, hash: Option<Hash>, message: &[u8], signature: &[u8]) -> Option<bool> {
    let k = alg.kids()?; let o = k.first()?;
    let known = [("1.2.840.113549.1.1.11", 'r', Hash::Sha256), ("1.2.840.113549.1.1.12", 'r', Hash::Sha384), ("1.2.840.113549.1.1.13", 'r', Hash::Sha512), ("1.2.840.10045.4.3.2", 'e', Hash::Sha256), ("1.2.840.10045.4.3.3", 'e', Hash::Sha384), ("1.2.840.10045.4.3.4", 'e', Hash::Sha512)];
    let (kind, hash) = if let Some((_, k, h)) = known.iter().find(|(d, ..)| is_oid(o, d)) { (*k, *h) }
        else if is_oid(o, "1.2.840.113549.1.1.1") { ('r', hash?) }
        else if is_oid(o, "1.2.840.10045.2.1") { ('e', hash?) }
        else if is_oid(o, "1.2.840.113549.1.1.10") { ('p', Hash::of(k.get(1)?.kids()?.iter().find(|t| t.tag == 0xa0)?.kids()?.first()?)?) }
        else { return None };
    let key_kind = spki.algorithm.algorithm.to_id_string();
    let p384 = spki.algorithm.parameters.as_ref().and_then(|p| p.as_oid().ok()).is_some_and(|o| o.to_id_string() == "1.3.132.0.34");
    let alg: &dyn rs::VerificationAlgorithm = match (kind, hash, p384) {
        ('e', Hash::Sha256, false) => &rs::ECDSA_P256_SHA256_ASN1, ('e', Hash::Sha384, false) => &rs::ECDSA_P256_SHA384_ASN1,
        ('e', Hash::Sha256, true) => &rs::ECDSA_P384_SHA256_ASN1, ('e', Hash::Sha384, true) => &rs::ECDSA_P384_SHA384_ASN1,
        ('r', Hash::Sha256, _) => &rs::RSA_PKCS1_2048_8192_SHA256, ('r', Hash::Sha384, _) => &rs::RSA_PKCS1_2048_8192_SHA384, ('r', Hash::Sha512, _) => &rs::RSA_PKCS1_2048_8192_SHA512,
        ('p', Hash::Sha256, _) => &rs::RSA_PSS_2048_8192_SHA256, ('p', Hash::Sha384, _) => &rs::RSA_PSS_2048_8192_SHA384, ('p', Hash::Sha512, _) => &rs::RSA_PSS_2048_8192_SHA512,
        _ => return None,
    };
    if (kind == 'e') != (key_kind == "1.2.840.10045.2.1") { return Some(false); }
    Some(rs::UnparsedPublicKey::new(alg, &spki.subject_public_key.data).verify(message, signature).is_ok())
}
/// Is `child` signed with the key of `parent`?
pub(crate) fn issued(child: &X509Certificate, parent: &X509Certificate, child_der: &[u8]) -> bool {
    let Some(alg) = Tlv::parse(child_der).and_then(|t| t.kids()).and_then(|k| k.get(1).copied()) else { return false };
    child.issuer().as_raw() == parent.subject().as_raw() && signed_by(parent.public_key(), &alg, None, child.tbs_certificate.as_ref(), &child.signature_value.data) == Some(true)
}
/// The path from the first certificate upwards through the ones sent along; false when a named issuer didn't really sign.
pub(crate) fn path(leaf: &[u8], bag: &[&[u8]]) -> Result<(Vec<CertificateInfo>, bool)> {
    let mut out = vec![]; let mut at = leaf;
    for _ in 0..10 {
        let c = parse(at)?;
        if c.issuer().as_raw() == c.subject().as_raw() { return Ok((out, issued(&c, &c, at))); }
        let named: Vec<&&[u8]> = bag.iter().filter(|d| **d != at && parse(d).is_ok_and(|p| p.subject().as_raw() == c.issuer().as_raw())).collect();
        if named.is_empty() { return Ok((out, true)); }
        let Some(up) = named.into_iter().find(|d| parse(d).is_ok_and(|p| issued(&c, &p, at))) else { return Ok((out, false)) };
        out.push(describe(up)?); at = up;
    }
    Ok((out, false))
}
pub(crate) fn has_eku(c: &X509Certificate, dotted: &str) -> bool {
    c.extensions().iter().find(|e| e.oid.to_id_string() == "2.5.29.37").and_then(|e| Tlv::parse(e.value)).and_then(|t| t.kids()).is_some_and(|k| k.iter().any(|t| t.full == oid(dotted)))
}
