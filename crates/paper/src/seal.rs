//! Signs a finished PDF the way PAdES asks (ETSI EN 319 142-1, baseline B-B, or B-T with a timestamp): the signature is added
//! at the end and covers every other byte of the file.
use crate::der::{CONTENT_TYPE, DATA, INT, MESSAGE_DIGEST, OCTETS, SHA256, SIGNED_DATA, SIGNING_CERT_V2, TIMESTAMP_TOKEN, oid, seq, set, sha256, tlv};
use crate::pdf::{Dict, Obj, Pdf, Update, dict, name, page_boxes, pdf_text, signature_fields};
use crate::{Algorithm, Error, Result, SealInfo, Signer, Tsa, certs, input};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use serde::{Deserialize, Serialize};

/// Room for a timestamp with its certificates; real ones take 3 to 10 KB.
const TOKEN_ROOM: usize = 16_000;

/// A file waiting for its signature. Can be stored while the signer approves at their provider.
#[derive(Clone, Serialize, Deserialize)]
pub struct Prepared {
    #[serde(with = "b64")]
    pdf: Vec<u8>,
    /// Where the signature goes: the `<` and just past the `>`.
    gap: (usize, usize),
    chain: Vec<String>,
    algorithm: Algorithm,
    #[serde(with = "b64")]
    message: Vec<u8>,
}
impl Prepared {
    /// What the private key signs (with SHA-256).
    pub fn message(&self) -> &[u8] { &self.message }
    /// SHA-256 of [`message`](Self::message): the only thing a remote provider gets to see.
    pub fn hash(&self) -> [u8; 32] { sha256(&self.message) }
}
mod b64 {
    use super::*;
    pub fn serialize<S: serde::Serializer>(b: &[u8], s: S) -> std::result::Result<S::Ok, S::Error> { s.serialize_str(&B64.encode(b)) }
    pub fn deserialize<'d, D: serde::Deserializer<'d>>(d: D) -> std::result::Result<Vec<u8>, D::Error> { B64.decode(String::deserialize(d)?).map_err(serde::de::Error::custom) }
}

pub async fn seal(pdf: &[u8], signer: &dyn Signer, tsa: Option<&Tsa>, info: &SealInfo) -> Result<Vec<u8>> {
    let p = prepare(pdf, signer.chain(), signer.algorithm(), info)?;
    let signature = signer.sign(p.message()).await?;
    finish(&p, &signature, tsa).await
}

/// First half of [`seal`], for a signer who has to approve the hash somewhere else before it can be signed.
pub fn prepare(pdf: &[u8], chain: &[Vec<u8>], algorithm: Algorithm, info: &SealInfo) -> Result<Prepared> {
    let Some(leaf) = chain.first() else { return Err(Error::Key("There is no certificate to sign with".into())) };
    let cert = certs::parse(leaf)?;
    let pdf = Pdf::open(pdf)?;
    if pdf.trailer.contains_key(b"Encrypt".as_slice()) { return Err(Error::Encrypted); }
    let signed = signature_fields(&pdf)?;
    if !signed.is_empty() && pdf.repaired { return Err(Error::Signed); }
    // The first signer may have declared the file final.
    if certified(&pdf)? == Some(1) { return Err(Error::Signed); }

    let mut up = Update::new(&pdf);
    let room = chain.iter().map(Vec::len).sum::<usize>() + 4_000 + TOKEN_ROOM;
    let hole = Obj::Int(9_999_999_999);
    let mut v = dict([("Type", name("Sig")), ("Filter", name("Adobe.PPKLite")), ("SubFilter", name("ETSI.CAdES.detached")), ("ByteRange", Obj::Arr(vec![Obj::Int(0), hole.clone(), hole.clone(), hole])),
        ("Contents", Obj::Str(vec![0; room])), ("M", Obj::Str(info.at.format("D:%Y%m%d%H%M%S+00'00'").to_string().into_bytes()))]);
    for (k, s) in [("Name", &info.name), ("Reason", &info.reason), ("Location", &info.location)] { if let Some(s) = s { v.insert(k.into(), pdf_text(s)); } }
    let v = up.add(Obj::Dict(v));

    let mut root = up.catalog()?;
    let form_at = root.get(b"AcroForm".as_slice()).cloned();
    let mut form = match &form_at { Some(o) => up.get(o)?.dict().cloned().unwrap_or_default(), None => Dict::new() };
    let mut fields = match form.get(b"Fields".as_slice()) { Some(o) => up.get(o)?.arr().map(<[Obj]>::to_vec).unwrap_or_default(), None => vec![] };
    let page = page_boxes(&pdf)?.swap_remove(0);
    let title = (1..).map(|i| format!("Seal{i}")).find(|n| !signed.iter().any(|(s, _)| s == n)).unwrap_or_default();
    // Readers want a place on a page even for a signature nobody sees there. What people see is put on by `overlay`.
    let field = up.add(Obj::Dict(dict([("Type", name("Annot")), ("Subtype", name("Widget")), ("FT", name("Sig")), ("T", pdf_text(&title)), ("V", v.clone()), ("F", Obj::Int(4 | 128)), ("Rect", Obj::Arr(vec![Obj::Int(0); 4])), ("P", page.at.clone())])));
    fields.push(field.clone());
    form.insert(b"Fields".to_vec(), Obj::Arr(fields));
    form.insert(b"SigFlags".to_vec(), Obj::Int(3));
    match &form_at { Some(r @ Obj::Ref(..)) => up.set(r, Obj::Dict(form)), _ => { let f = up.add(Obj::Dict(form)); root.insert(b"AcroForm".to_vec(), f); up.set_catalog(root); } }
    let mut d = up.get(&page.at)?.dict().cloned().unwrap_or_default();
    let mut annots = match d.get(b"Annots".as_slice()) { Some(o) => up.get(o)?.arr().map(<[Obj]>::to_vec).unwrap_or_default(), None => vec![] };
    annots.push(field);
    d.insert(b"Annots".to_vec(), Obj::Arr(annots));
    up.set(&page.at, Obj::Dict(d));

    let Obj::Ref(want, _) = v else { return Err(Error::Malformed("an object in it is broken")) };
    let mut at = 0;
    let mut out = up.finish_with(|n, o| if n == want { at = o; });
    // Written by us a moment ago, and texts in it are in hex, so these words can't be anybody else's.
    let find = |w: &[u8]| crate::pdf::find(&out[at..], w).map(|i| at + i + w.len()).ok_or(Error::Malformed("an object in it is broken"));
    let (range, start) = (find(b"/ByteRange ")?, find(b"/Contents ")?);
    let gap = (start, start + room * 2 + 2);
    let text = format!("[0 {} {} {}]", gap.0, gap.1, out.len() - gap.1);
    let old = "[0 9999999999 9999999999 9999999999]".len();
    out[range..range + old].copy_from_slice(format!("{text:<old$}").as_bytes());

    let mut body = out[..gap.0].to_vec(); body.extend_from_slice(&out[gap.1..]);
    let attribute = |id: &str, v: Vec<u8>| seq(&[&oid(id), &set(vec![v])]);
    let issuer = seq(&[&seq(&[&tlv(0xa4, cert.issuer().as_raw())]), &tlv(INT, cert.raw_serial())]);
    let message = set(vec![
        attribute(CONTENT_TYPE, oid(DATA)),
        attribute(MESSAGE_DIGEST, tlv(OCTETS, &sha256(&body))),
        // Ties the signature to this certificate, so another one can't be put in its place. No signing time here: PAdES
        // keeps that in the dictionary.
        attribute(SIGNING_CERT_V2, seq(&[&seq(&[&seq(&[&tlv(OCTETS, &sha256(leaf)), &issuer])])])),
    ]);
    Ok(Prepared { pdf: out, gap, chain: chain.iter().map(|c| B64.encode(c)).collect(), algorithm, message })
}
/// The permission level a certifying signature left: 1 no changes, 2 forms and signatures, 3 also annotations.
pub(crate) fn certified(pdf: &Pdf) -> Result<Option<i64>> {
    let root = pdf.catalog()?;
    let perms = pdf.key(&root, "Perms")?;
    let Some(p) = perms.dict() else { return Ok(None) };
    let sig = pdf.key(p, "DocMDP")?;
    let Some(sig) = sig.dict() else { return Ok(None) };
    let refs = pdf.key(sig, "Reference")?;
    for r in refs.arr().unwrap_or(&[]) { if let Some(d) = pdf.get(r)?.dict() && let Some(t) = pdf.key(d, "TransformParams")?.dict() && let Some(p) = pdf.key(t, "P")?.int() { return Ok(Some(p)); } }
    Ok(Some(2))
}

/// Second half of [`seal`]. Refuses a signature that doesn't belong to the certificate, whoever made it.
pub async fn finish(p: &Prepared, signature: &[u8], tsa: Option<&Tsa>) -> Result<Vec<u8>> {
    let chain = p.chain.iter().map(|c| B64.decode(c)).collect::<std::result::Result<Vec<_>, _>>().map_err(|_| Error::Key("The stored signature request can't be read".into()))?;
    let cert = certs::parse(chain.first().ok_or(Error::Key("There is no certificate to sign with".into()))?)?;
    let null = tlv(5, &[]);
    let hash_alg = seq(&[&oid(SHA256)]);
    let sig_alg = match p.algorithm { Algorithm::RsaSha256 => seq(&[&oid("1.2.840.113549.1.1.11"), &null]), Algorithm::EcdsaP256Sha256 => seq(&[&oid("1.2.840.10045.4.3.2")]) };
    let alg = crate::der::Tlv::parse(&sig_alg).ok_or(Error::Key("Signing failed".into()))?;
    if certs::signed_by(cert.public_key(), &alg, None, &p.message, signature) != Some(true) { return Err(Error::Key("The signature doesn't belong to the certificate".into())); }
    let mut attributes = p.message.clone(); attributes[0] = 0xa0;
    let unsigned = match tsa { None => vec![], Some(t) => tlv(0xa1, &seq(&[&oid(TIMESTAMP_TOKEN), &set(vec![t.stamp(signature).await?])])) };
    let one = tlv(INT, &[1]);
    let who = seq(&[cert.issuer().as_raw(), &tlv(INT, cert.raw_serial())]);
    let signer = seq(&[&one, &who, &hash_alg, &attributes, &sig_alg, &tlv(OCTETS, signature), &unsigned]);
    let data = seq(&[&one, &set(vec![hash_alg.clone()]), &seq(&[&oid(DATA)]), &tlv(0xa0, &chain.concat()), &set(vec![signer])]);
    let cms = seq(&[&oid(SIGNED_DATA), &tlv(0xa0, &data)]);
    let hex: Vec<u8> = cms.iter().flat_map(|b| format!("{b:02x}").into_bytes()).collect();
    let mut out = p.pdf.clone();
    let Some(hole) = out.get_mut(p.gap.0 + 1..p.gap.1 - 1).filter(|h| h.len() >= hex.len() && h.iter().all(|b| *b == b'0')) else { return input("The signature doesn't fit into the file") };
    hole[..hex.len()].copy_from_slice(&hex);
    Ok(out)
}
