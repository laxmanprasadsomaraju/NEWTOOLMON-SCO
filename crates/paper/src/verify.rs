//! Checks every signature in a file. Everything here is written for files made to fool us.
use crate::certs::{self, Hash};
use crate::der::{CONTENT_TYPE, INT, MESSAGE_DIGEST, OCTETS, OID, SEQ, SET, SIGNED_DATA, SIGNING_CERT_V2, TIMESTAMP_TOKEN, TST_INFO, Tlv, is_oid, read, sha256};
use crate::pdf::{Dict, Obj, Pdf, page_boxes, pdf_string, signature_fields};
use crate::{Error, Result, SealReport, TimestampReport};
use chrono::{DateTime, NaiveDateTime, Utc};

const MAX_SIGNATURES: usize = 50;

/// True only when there is a signature, every one holds, and nothing was added after the last. This is the question people
/// mean by "is this file unchanged?"; what a report says about who signed still has to be read.
pub fn intact(reports: &[SealReport]) -> bool { reports.iter().all(|r| r.ok) && reports.last().is_some_and(|r| r.covers_whole_file) }

/// One report per signature, oldest first; none when the file isn't signed. A file whose structure needs guessing is an
/// error: two readers could see two different documents in it.
pub fn verify(pdf: &[u8]) -> Result<Vec<SealReport>> {
    let pdf = Pdf::strict(pdf)?;
    if pdf.trailer.contains_key(b"Encrypt".as_slice()) { return Err(Error::Encrypted); }
    page_boxes(&pdf)?;
    let sigs = signature_fields(&pdf)?;
    if sigs.len() > MAX_SIGNATURES { return Err(Error::TooLarge("more than 50 signatures")); }
    let mut out = vec![];
    for (_, d) in &sigs { pdf.tick()?; out.push(one(&pdf, d)); }
    out.sort_by_key(|(end, _)| *end);
    let mut out: Vec<SealReport> = out.into_iter().map(|(_, r)| r).collect();
    let last = out.len().saturating_sub(1);
    for (i, r) in out.iter_mut().enumerate() { if !r.covers_whole_file { r.problems.push(if i < last { "Something was added to the file after this signature, up to a later one." } else { "Something was added to the file after it was signed." }.into()); } }
    Ok(out)
}

fn one(pdf: &Pdf, d: &Dict) -> (usize, SealReport) {
    let mut r = SealReport { ok: false, digest_ok: false, covers_whole_file: false, problems: vec![], certificate: None, issuers: vec![], chain_ok: false, self_made: false, claimed_at: None, reason: None, timestamp: None };
    let get = |k: &str| pdf.key(d, k).ok();
    r.reason = get("Reason").and_then(|o| o.str().map(pdf_string));
    r.claimed_at = get("M").and_then(|o| o.str().map(pdf_string)).and_then(|s| pdf_date(&s));
    let mut end = 0;
    if let Err(p) = check(pdf, d, &mut r, &mut end) { r.problems.push(p.into()); }
    r.ok = r.problems.is_empty();
    (end, r)
}
type Check<T> = std::result::Result<T, &'static str>;

fn check(pdf: &Pdf, d: &Dict, r: &mut SealReport, end: &mut usize) -> Check<()> {
    const PLACE: &str = "The signature doesn't say properly which part of the file it covers.";
    let range = pdf.key(d, "ByteRange").map_err(|_| PLACE)?;
    let n: Vec<usize> = range.arr().ok_or(PLACE)?.iter().filter_map(|x| x.int().and_then(|x| usize::try_from(x).ok())).collect();
    let [0, a, b, c] = n[..] else { return Err(PLACE) };
    let stop = b.checked_add(c).filter(|s| *s <= pdf.data.len() && a < b).ok_or(PLACE)?;
    *end = stop;
    r.covers_whole_file = stop == pdf.data.len();
    // The one uncovered stretch must be exactly this signature in hex; anything else in it would be unsigned content.
    let gap = &pdf.data[a..b];
    let hex = gap.strip_prefix(b"<").and_then(|g| g.strip_suffix(b">")).filter(|g| g.len() % 2 == 0 && g.iter().all(u8::is_ascii_hexdigit)).ok_or(PLACE)?;
    let raw: Vec<u8> = hex.as_chunks::<2>().0.iter().map(|p| { let v = |b: u8| (b as char).to_digit(16).unwrap_or(0) as u8; v(p[0]) << 4 | v(p[1]) }).collect();
    if !matches!(d.get(b"Contents".as_slice()), Some(Obj::Str(s)) if *s == raw) { return Err(PLACE); }
    let sub = pdf.key(d, "SubFilter").map_err(|_| PLACE)?;
    if !sub.is_name("ETSI.CAdES.detached") && !sub.is_name("adbe.pkcs7.detached") { return Err("This kind of signature isn't supported."); }
    let (cms, pad) = read(&raw).ok_or("The signature itself is damaged.")?;
    if pad.iter().any(|b| *b != 0) { return Err("Something is hidden behind the signature."); }

    let mut body = Vec::with_capacity(a + c); body.extend_from_slice(&pdf.data[..a]); body.extend_from_slice(&pdf.data[b..stop]);
    let s = Signed::parse(cms.full).ok_or("The signature itself is damaged.")?;
    if s.content.is_some() { return Err("This kind of signature isn't supported."); }
    r.digest_ok = s.digest_ok(&body);
    let cert = certs::describe(s.cert).map_err(|_| "The certificate can't be read.")?;
    let parsed = certs::parse(s.cert).map_err(|_| "The certificate can't be read.")?;
    let (issuers, chain_ok) = certs::path(s.cert, &s.bag).unwrap_or_default();
    r.self_made = certs::issued(&parsed, &parsed, s.cert);
    r.issuers = issuers; r.chain_ok = chain_ok;
    r.timestamp = s.unsigned(TIMESTAMP_TOKEN).map(|t| token(t.full, s.signature).report);
    let when = r.timestamp.as_ref().filter(|t| t.ok).and_then(|t| t.at).or(r.claimed_at).unwrap_or_else(Utc::now);
    let valid = cert.from <= when && when <= cert.until;
    r.certificate = Some(cert);
    if !r.digest_ok { return Err("The file was changed after it was signed."); }
    s.check(&body)?;
    if !chain_ok { return Err("The certificates that came along don't belong together."); }
    if !valid { return Err("The certificate wasn't valid when this was signed."); }
    if r.timestamp.as_ref().is_some_and(|t| !t.ok) { return Err("The timestamp doesn't hold."); }
    Ok(())
}

/// A CMS SignedData with one signer.
struct Signed<'a> { kind: Tlv<'a>, content: Option<&'a [u8]>, bag: Vec<&'a [u8]>, cert: &'a [u8], hash: Option<Hash>, attributes: Option<Tlv<'a>>, algorithm: Tlv<'a>, signature: &'a [u8], unsigned: Option<Tlv<'a>> }
impl<'a> Signed<'a> {
    fn parse(der: &'a [u8]) -> Option<Self> {
        let outer = Tlv::parse(der)?.is(SEQ)?.kids()?;
        if outer.len() != 2 || !is_oid(&outer[0], SIGNED_DATA) { return None; }
        let data = Tlv::parse(outer.get(1)?.is(0xa0)?.body)?.is(SEQ)?.kids()?;
        let [version_, digests, encap, rest @ ..] = &data[..] else { return None };
        // The wrapping isn't signed. Being strict about it leaves no loose bytes to play with.
        let version = |t: &Tlv| t.tag == INT && matches!(t.body, [1 | 3 | 4 | 5]);
        if !version(version_) || rest.len() > 3 { return None; }
        let encap = encap.is(SEQ)?.kids()?;
        let content = match encap.get(1) { Some(t) => Some(Tlv::parse(t.is(0xa0)?.body)?.is(OCTETS)?.body), None => None };
        let bag: Vec<&[u8]> = rest.iter().find(|t| t.tag == 0xa0)?.kids()?.iter().filter(|t| t.tag == SEQ).map(|t| t.full).take(50).collect();
        let [info] = rest.last()?.is(SET)?.kids()?[..] else { return None };
        let mut i = info.is(SEQ)?.kids()?.into_iter().peekable();
        if !version(&i.next()?) { return None; }
        let sid = i.next()?; let hash = Hash::of(&i.next()?);
        if hash.is_some() && !digests.is(SET)?.kids()?.iter().any(|d| Hash::of(d) == hash) { return None; }
        let attributes = i.next_if(|t| t.tag == 0xa0);
        let algorithm = i.next()?.is(SEQ)?; let signature = i.next()?.is(OCTETS)?.body;
        let unsigned = i.next_if(|t| t.tag == 0xa1);
        if i.next().is_some() { return None; }
        let cert = bag.iter().copied().find(|c| {
            let Ok(c) = certs::parse(c) else { return false };
            match sid.tag {
                SEQ => sid.kids().is_some_and(|k| k.len() == 2 && k[0].full == c.issuer().as_raw() && k[1].tag == INT && k[1].body == c.raw_serial()),
                0x80 => c.extensions().iter().find(|e| e.oid.to_id_string() == "2.5.29.14").and_then(|e| Tlv::parse(e.value)).is_some_and(|t| t.body == sid.body),
                _ => false,
            }
        })?;
        Some(Signed { kind: encap.first()?.is(OID)?, content, bag, cert, hash, attributes, algorithm, signature, unsigned })
    }
    /// The value of an attribute that is there exactly once with exactly one value.
    fn only(list: Option<Tlv<'a>>, id: &str) -> Option<Tlv<'a>> {
        let all = list?.kids()?;
        let mut found = all.iter().filter_map(|a| a.kids()).filter(|k| k.first().is_some_and(|t| is_oid(t, id)));
        let (a, None) = (found.next()?, found.next()) else { return None };
        let v = a.get(1)?.is(SET)?.kids()?;
        let [v] = v[..] else { return None }; Some(v)
    }
    fn signed(&self, id: &str) -> Option<Tlv<'a>> { Self::only(self.attributes, id) }
    fn unsigned(&self, id: &str) -> Option<Tlv<'a>> { Self::only(self.unsigned, id) }
    fn digest_ok(&self, body: &[u8]) -> bool {
        match (self.hash, self.attributes) { (Some(h), Some(_)) => self.signed(MESSAGE_DIGEST).is_some_and(|d| d.tag == OCTETS && d.body == h.digest(body)), (Some(_), None) => self.check(body).is_ok(), _ => false }
    }
    fn check(&self, body: &[u8]) -> Check<()> {
        let hash = self.hash.ok_or("The signature uses an old or unknown method, so it proves nothing.")?;
        let message = match self.attributes {
            Some(a) => {
                if self.signed(CONTENT_TYPE).is_none_or(|t| t.full != self.kind.full) || self.signed(MESSAGE_DIGEST).is_none_or(|d| d.body != hash.digest(body)) { return Err("The file was changed after it was signed."); }
                let mut m = a.full.to_vec(); m[0] = SET; m
            }
            None => body.to_vec(),
        };
        let cert = certs::parse(self.cert).map_err(|_| "The certificate can't be read.")?;
        match certs::signed_by(cert.public_key(), &self.algorithm, Some(hash), &message, self.signature) {
            Some(true) => {}
            Some(false) => return Err("The signature doesn't belong to the certificate that came along."),
            None => return Err("The signature uses an old or unknown method, so it proves nothing."),
        }
        // The signed attribute names the certificate by its hash. Without this check another one with the same key would pass.
        if let Some(v) = self.signed(SIGNING_CERT_V2) {
            let named = (|| { let first = v.kids()?.first()?.kids()?.first()?.kids()?; Some(match first.first()?.tag { OCTETS => first[0].body == sha256(self.cert), _ => first.get(1)?.is(OCTETS)?.body == Hash::of(&first[0])?.digest(self.cert) }) })();
            if named != Some(true) { return Err("The certificate was swapped for another one."); }
        } else if self.attributes.is_some_and(|a| a.kids().is_some_and(|k| k.iter().any(|a| a.kids().is_some_and(|k| k.first().is_some_and(|t| is_oid(t, SIGNING_CERT_V2)))))) { return Err("The certificate was swapped for another one."); }
        Ok(())
    }
}

pub(crate) struct Token { pub report: TimestampReport, pub nonce: Option<Vec<u8>> }
/// Checks a timestamp token over `data`.
pub(crate) fn token(der: &[u8], data: &[u8]) -> Token {
    let mut t = Token { report: TimestampReport { ok: false, at: None, authority: None, problem: None }, nonce: None };
    let r = (|| -> Check<()> {
        const DAMAGED: &str = "The timestamp is damaged.";
        let s = Signed::parse(der).ok_or(DAMAGED)?;
        if !is_oid(&s.kind, TST_INFO) { return Err(DAMAGED); }
        let content = s.content.ok_or(DAMAGED)?;
        let info = Tlv::parse(content).and_then(|t| t.is(SEQ)).and_then(|t| t.kids()).ok_or(DAMAGED)?;
        let [_, _, imprint, _, time, rest @ ..] = &info[..] else { return Err(DAMAGED) };
        let cert = certs::describe(s.cert).map_err(|_| DAMAGED)?;
        t.report.authority = Some(cert.common_name.clone());
        t.nonce = rest.iter().find(|t| t.tag == INT).map(|t| t.body.to_vec());
        let at = time.is(0x18).and_then(|t| std::str::from_utf8(t.body).ok()).and_then(|s| NaiveDateTime::parse_from_str(s.trim_end_matches('Z').split('.').next()?, "%Y%m%d%H%M%S").ok()).ok_or(DAMAGED)?.and_utc();
        t.report.at = Some(at);
        let im = imprint.is(SEQ).and_then(|t| t.kids()).filter(|k| k.len() == 2).ok_or(DAMAGED)?;
        let hash = Hash::of(&im[0]).ok_or("The timestamp uses an old or unknown method.")?;
        if im[1].body != hash.digest(data) { return Err("The timestamp belongs to something else."); }
        s.check(content)?;
        let parsed = certs::parse(s.cert).map_err(|_| DAMAGED)?;
        if !certs::has_eku(&parsed, "1.3.6.1.5.5.7.3.8") { return Err("The timestamp was made with a certificate that isn't meant for timestamps."); }
        if at < cert.from || at > cert.until { return Err("The timestamp's certificate wasn't valid at that time."); }
        if !certs::path(s.cert, &s.bag).is_ok_and(|p| p.1) { return Err("The timestamp's certificates don't belong together."); }
        Ok(())
    })();
    t.report.ok = r.is_ok(); t.report.problem = r.err().map(Into::into);
    t
}

/// `D:20261223140500+01'00'`; the seconds and zone may be missing.
fn pdf_date(s: &str) -> Option<DateTime<Utc>> {
    let s = s.trim_start_matches("D:");
    if !s.is_ascii() || s.len() < 14 { return None; }
    let t = NaiveDateTime::parse_from_str(&s[..14], "%Y%m%d%H%M%S").ok()?.and_utc();
    let z: Vec<i64> = s[14..].trim_start_matches(['+', '-', 'Z']).split('\'').filter_map(|p| p.parse().ok()).collect();
    let off = chrono::Duration::minutes(z.first().unwrap_or(&0).saturating_mul(60).saturating_add(*z.get(1).unwrap_or(&0)).clamp(-1440, 1440));
    Some(if s[14..].starts_with('-') { t + off } else { t - off })
}
