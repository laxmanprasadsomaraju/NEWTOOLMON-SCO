//! A key kept on this server.
use crate::der::{INT, OCTETS, SEQ, Tlv};
use crate::{Algorithm, CertificateInfo, Error, Result, Signer, certs};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use chrono::{Datelike, Utc};
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair, RSA_PKCS1_SHA256, RsaKeyPair};

/// A certificate with its private key. `to_bytes` is secret: store it sealed.
pub struct Identity { pkcs8: Vec<u8>, chain: Vec<Vec<u8>>, key: Key, algorithm: Algorithm }
enum Key { Rsa(RsaKeyPair), Ec(EcdsaKeyPair) }
impl std::fmt::Debug for Identity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.debug_struct("Identity").field("algorithm", &self.algorithm).finish_non_exhaustive() }
}
fn no<T>(m: &str) -> Result<T> { Err(Error::Key(m.into())) }

impl Identity {
    /// PKCS#8 key and DER certificates, the holder's own first. Checks that they belong together.
    pub fn new(pkcs8: Vec<u8>, chain: Vec<Vec<u8>>) -> Result<Self> {
        let Some(leaf) = chain.first() else { return no("There is no certificate in it") };
        let cert = certs::parse(leaf)?;
        let public = &cert.public_key().subject_public_key.data;
        let kind = cert.public_key().algorithm.algorithm.to_id_string();
        let (key, algorithm) = if kind == "1.2.840.10045.2.1" {
            let raw = ec_secret(&pkcs8).ok_or(Error::Key("That key can't be read".into()))?;
            let k = EcdsaKeyPair::from_private_key_and_public_key(&ECDSA_P256_SHA256_ASN1_SIGNING, &raw, public, &SystemRandom::new());
            (Key::Ec(k.map_err(|_| Error::Key("The key doesn't fit the certificate, or isn't on the P-256 curve".into()))?), Algorithm::EcdsaP256Sha256)
        } else if kind == "1.2.840.113549.1.1.1" {
            let k = RsaKeyPair::from_pkcs8(&pkcs8).map_err(|_| Error::Key("RSA keys need 2048 to 4096 bits".into()))?;
            if k.public_key().as_ref() != public.as_ref() { return no("The key doesn't fit the certificate"); }
            (Key::Rsa(k), Algorithm::RsaSha256)
        } else { return no("Only RSA and P-256 keys can sign") };
        for c in &chain { certs::parse(c)?; }
        Ok(Identity { pkcs8, chain, key, algorithm })
    }
    pub fn info(&self) -> Result<CertificateInfo> { certs::describe(&self.chain[0]) }
    pub fn to_bytes(&self) -> Vec<u8> {
        serde_json::json!({"v": 1, "key": B64.encode(&self.pkcs8), "chain": self.chain.iter().map(|c| B64.encode(c)).collect::<Vec<_>>()}).to_string().into_bytes()
    }
    pub fn from_bytes(b: &[u8]) -> Result<Self> {
        let v: serde_json::Value = serde_json::from_slice(b).or(no("The stored key can't be read"))?;
        let get = |v: &serde_json::Value| v.as_str().and_then(|s| B64.decode(s).ok()).ok_or(Error::Key("The stored key can't be read".into()));
        Identity::new(get(&v["key"])?, v["chain"].as_array().into_iter().flatten().map(get).collect::<Result<_>>()?)
    }
}
/// The bare number inside PKCS#8 → ECPrivateKey. Exporters differ in whether they add the public half; the certificate has it.
fn ec_secret(pkcs8: &[u8]) -> Option<[u8; 32]> {
    let outer = Tlv::parse(pkcs8)?.is(SEQ)?.kids()?;
    let inner = Tlv::parse(outer.get(2)?.is(OCTETS)?.body)?.is(SEQ)?.kids()?;
    inner.first()?.is(INT)?;
    let raw = inner.get(1)?.is(OCTETS)?.body;
    let mut out = [0; 32]; out.get_mut(32usize.checked_sub(raw.len())?..)?.copy_from_slice(raw);
    Some(out)
}

#[async_trait::async_trait]
impl Signer for Identity {
    fn chain(&self) -> &[Vec<u8>] { &self.chain }
    fn algorithm(&self) -> Algorithm { self.algorithm }
    async fn sign(&self, message: &[u8]) -> Result<Vec<u8>> {
        let rng = SystemRandom::new();
        let fail = |_| Error::Key("Signing failed".into());
        match &self.key {
            Key::Ec(k) => k.sign(&rng, message).map(|s| s.as_ref().to_vec()).map_err(fail),
            Key::Rsa(k) => { let mut out = vec![0; k.public().modulus_len()]; k.sign(&RSA_PKCS1_SHA256, &rng, message, &mut out).map_err(fail)?; Ok(out) }
        }
    }
}

/// A certificate the organisation makes for itself: shows that a file is unchanged, not who the organisation is.
pub fn self_made(org: &str) -> Result<Identity> {
    use rcgen::{CertificateParams, DnType, KeyUsagePurpose, SerialNumber, date_time_ymd};
    let fail = |e: rcgen::Error| Error::Key(format!("The certificate couldn't be made: {e}"));
    let org = org.trim();
    // X.520 allows 64 characters for these.
    let org: String = if org.is_empty() { "Keystead".into() } else { org.chars().filter(|c| !c.is_control()).take(64).collect() };
    let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).map_err(fail)?;
    let mut p = CertificateParams::default();
    p.distinguished_name.remove(DnType::CommonName);
    p.distinguished_name.push(DnType::CommonName, org.clone());
    p.distinguished_name.push(DnType::OrganizationName, org);
    p.key_usages = vec![KeyUsagePurpose::DigitalSignature, KeyUsagePurpose::ContentCommitment];
    let day = Utc::now() - chrono::Duration::days(1);
    let md = (day.month() as u8, (day.day() as u8).min(28));
    p.not_before = date_time_ymd(day.year(), md.0, md.1);
    p.not_after = date_time_ymd(day.year() + 10, md.0, md.1);
    let mut serial = [0u8; 16];
    ring::rand::SecureRandom::fill(&SystemRandom::new(), &mut serial).or(no("No random numbers available"))?;
    serial[0] = serial[0] & 0x7f | 0x01;
    p.serial_number = Some(SerialNumber::from_slice(&serial));
    let cert = p.self_signed(&key).map_err(fail)?;
    Identity::new(key.serialize_der(), vec![cert.der().to_vec()])
}

/// The organisation's own certificate from a `.p12`/`.pfx` file.
pub fn from_pkcs12(bytes: &[u8], password: &str) -> Result<Identity> {
    use p12_keystore::{KeyStore, Pkcs12ImportPolicy};
    if bytes.len() > 1 << 20 { return Err(Error::TooLarge("certificate files may have up to 1 MB")); }
    // The parser is young: whatever it trips over is a refusal, not a crash.
    let read = std::panic::catch_unwind(|| KeyStore::from_pkcs12(bytes, password, Pkcs12ImportPolicy::Relaxed));
    let Ok(Ok(store)) = read else { return no("That certificate file can't be opened. Check the password.") };
    let Some((_, chain)) = store.private_key_chain() else { return no("There is no private key in that file") };
    let id = Identity::new(chain.key().as_der().to_vec(), chain.certs().iter().map(|c| c.as_der().to_vec()).collect())?;
    if id.info()?.until < Utc::now() { return no("That certificate has expired"); }
    Ok(id)
}
