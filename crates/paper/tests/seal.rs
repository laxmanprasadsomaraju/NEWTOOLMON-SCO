mod common;
use common::*;
use keystead_paper::*;
use std::sync::Arc;

fn info() -> SealInfo { SealInfo { at: chrono::DateTime::from_timestamp(chrono::Utc::now().timestamp(), 0).unwrap(), name: Some("Zoë (Studio Nord)".into()), reason: Some("Sealed \\(when) complete".into()), location: None } }
fn page() -> Vec<u8> { plain_pdf(&[("", HELLO)]) }
fn rendered() -> Vec<u8> { render(&Doc { title: "Agreement".into(), language: "en".into(), ..Default::default() }, &brand()).unwrap().pdf }
/// What poppler (NSS) says about the signatures.
fn pdfsig(pdf: &[u8]) -> String { let d = Dir::new(); d.put("f.pdf", pdf); d.run("pdfsig -nocert f.pdf").1 }

#[tokio::test]
async fn a_sealed_file_checks_out_here_and_elsewhere() {
    let d = Dir::new();
    d.issue("rsa", "rsa:2048", "keyUsage=digitalSignature,nonRepudiation\n"); d.issue("ec", "ec", "keyUsage=digitalSignature\n");
    d.ok("openssl pkcs12 -export -legacy -in rsa.pem -inkey rsa.key -certfile ca.pem -passout pass:secret -out old.p12");
    let ids = [("self", self_made("Müller & Söhne 株式会社").unwrap()), ("rsa", from_pkcs12(&d.get("rsa.p12"), "secret").unwrap()), ("ec", from_pkcs12(&d.get("ec.p12"), "secret").unwrap()), ("old", from_pkcs12(&d.get("old.p12"), "secret").unwrap())];
    for (n, id) in ids {
        let id = Identity::from_bytes(&id.to_bytes()).unwrap();
        for (kind, src) in [("plain", page()), ("rendered", rendered())] {
            let out = seal(&src, &id, None, &info()).await.unwrap();
            save(&format!("sealed-{n}-{kind}.pdf"), &out);
            assert!(out.starts_with(&src));
            let r = verify(&out).unwrap();
            assert_eq!(r.len(), 1);
            let r0 = &r[0];
            assert!(r0.ok && r0.digest_ok && r0.covers_whole_file && r0.chain_ok && intact(&r), "{r0:?}");
            assert_eq!(r0.self_made, n == "self");
            assert_eq!(r0.reason.as_deref(), Some("Sealed \\(when) complete"));
            assert!((info().at - r0.claimed_at.unwrap()).num_seconds() < 60);
            let c = r0.certificate.as_ref().unwrap();
            assert_eq!(c.declares, None);
            if n == "self" { assert_eq!(c.common_name, "Müller & Söhne 株式会社"); assert!(r0.issuers.is_empty()); } else { assert_eq!((c.organization.as_deref(), r0.issuers[0].common_name.as_str()), (Some("Example Ltd"), "Test Authority")); }
            let t = pdfsig(&out);
            assert!(t.contains("Signature is Valid") && t.contains("ETSI.CAdES.detached") && t.contains("Total document signed"), "{t}");
            assert!(inspect(&out).unwrap().signed);
            assert_eq!(merge(&[&out, &src]), Err(Error::Signed));
        }
    }
    assert!(matches!(from_pkcs12(&d.get("rsa.p12"), "wrong"), Err(Error::Key(_))));
    assert!(matches!(from_pkcs12(b"nonsense", "secret"), Err(Error::Key(_))));
    // openssl agrees about the signature on its own.
    let id = from_pkcs12(&d.get("rsa.p12"), "secret").unwrap();
    let out = seal(&page(), &id, None, &info()).await.unwrap();
    let (cms, body) = take_apart(&out);
    d.put("s.der", cms); d.put("body", body);
    d.ok("openssl cms -verify -inform DER -in s.der -content body -binary -CAfile ca.pem -purpose any -out /dev/null");
}
fn take_apart(pdf: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let s = String::from_utf8_lossy(pdf);
    let r: Vec<usize> = s.rsplit("/ByteRange [").next().unwrap().split(']').next().unwrap().split_whitespace().map(|n| n.parse().unwrap()).collect();
    let hex = &pdf[r[1] + 1..r[2] - 1];
    let raw: Vec<u8> = hex.chunks(2).map(|c| u8::from_str_radix(std::str::from_utf8(c).unwrap(), 16).unwrap()).collect();
    let n = 4 + u16::from_be_bytes([raw[2], raw[3]]) as usize;
    (raw[..n].to_vec(), [&pdf[..r[1]], &pdf[r[2]..r[2] + r[3]]].concat())
}

#[tokio::test]
async fn a_timestamp_is_checked_before_and_after() {
    let id = self_made("Studio Nord").unwrap();
    let out = seal(&page(), &id, Some(&Tsa::new("https://tsa.test", Arc::new(FakeTsa::new(false)))), &info()).await.unwrap();
    save("sealed-stamped.pdf", &out);
    let r = verify(&out).unwrap();
    let t = r[0].timestamp.as_ref().unwrap();
    assert!(intact(&r) && t.ok && t.authority.as_deref() == Some("clock") && (chrono::Utc::now() - t.at.unwrap()).num_seconds().abs() < 60, "{r:?}");
    assert!(pdfsig(&out).contains("Signature is Valid"));
    let e = seal(&page(), &id, Some(&Tsa::new("https://tsa.test", Arc::new(FakeTsa::new(true)))), &info()).await;
    assert!(matches!(e, Err(Error::Network(_))), "a stamp over something else is refused");
}

#[tokio::test]
async fn several_signers_in_a_row() {
    let (a, b, org) = (self_made("Signer One").unwrap(), self_made("Signer Two").unwrap(), self_made("Studio Nord").unwrap());
    let mark = |t: &str, y| Mark { page: 1, x: 0.1, y, w: 0.4, h: 0.05, ink: Ink::Text(t.into()), language: None };
    for src in [page(), rendered()] {
        let mut f = overlay(&src, &[mark("First", 0.3)]).unwrap();
        f = seal(&f, &a, None, &info()).await.unwrap(); let one = f.clone();
        f = overlay(&f, &[mark("Second", 0.5)]).unwrap(); assert!(!intact(&verify(&f).unwrap()));
        f = seal(&f, &b, None, &info()).await.unwrap();
        f = seal(&f, &org, None, &info()).await.unwrap();
        save("several.pdf", &f);
        assert!(f.starts_with(&one));
        let r = verify(&f).unwrap();
        assert_eq!(r.iter().map(|r| (r.certificate.as_ref().unwrap().common_name.as_str(), r.digest_ok, r.covers_whole_file)).collect::<Vec<_>>(), [("Signer One", true, false), ("Signer Two", true, false), ("Studio Nord", true, true)]);
        assert!(intact(&r), "{r:?}");
        assert!(word_at(&f, 1, "First").is_some() && tool("pdftoppm", &["-r", "50", "-png", "-"], &f).len() > 500);
        assert_eq!(pdfsig(&f).matches("Signature is Valid").count(), 3);
    }
}

#[tokio::test]
async fn every_changed_byte_is_noticed() {
    let id = self_made("Studio Nord").unwrap();
    let out = seal(&page(), &id, None, &info()).await.unwrap();
    let hole = { let s = String::from_utf8_lossy(&out).into_owned(); let a = s.find("/Contents <").unwrap() + 10; a..a + s[a..].find('>').unwrap() + 1 };
    let (cms, _) = take_apart(&out);
    let mut missed: Vec<(i64, u8)> = vec![];
    for i in (0..out.len()).filter(|i| !hole.contains(i) || *i < hole.start + 1 + cms.len() * 2) {
        for x in [0x01u8, 0x20] {
            let mut m = out.clone(); m[i] ^= x;
            // The same digit in the other case changes nothing: the signature is the same number.
            if hole.contains(&i) && m[i].eq_ignore_ascii_case(&out[i]) { continue; }
            if verify(&m).is_ok_and(|r| intact(&r)) { missed.push((i as i64 - hole.start as i64 - 1, x)); }
        }
    }
    // Offsets into the hex of the signature, where there are any.
    assert_eq!(missed, []);
    let mut zeros = out.clone(); let at = hole.end - 5; zeros[at] = b'1';
    assert!(!intact(&verify(&zeros).unwrap()), "nothing can hide behind the signature");
}

#[tokio::test]
async fn additions_after_the_signature_are_noticed() {
    let id = self_made("Studio Nord").unwrap();
    let out = seal(&page(), &id, None, &info()).await.unwrap();
    for extra in [&b"\n"[..], b"%", b"\n1 0 obj\n<<>>\nendobj\n"] { let r = verify(&[&out[..], extra].concat()).unwrap(); assert!(!intact(&r) && !r[0].covers_whole_file && r[0].digest_ok); }
    // A real update that shows something else: the shadow attack.
    let shadow = overlay(&out, &[Mark { page: 1, w: 0.5, h: 0.5, ink: Ink::Text("You owe more".into()), ..Default::default() }]).unwrap();
    let r = verify(&shadow).unwrap();
    assert!(!intact(&r) && r[0].problems[0].contains("added"));
    assert!(verify(&page()).unwrap().is_empty() && !intact(&[]));
}

#[tokio::test]
async fn forged_structures_are_refused() {
    let id = self_made("Studio Nord").unwrap();
    let out = seal(&page(), &id, None, &info()).await.unwrap();
    let s: String = out.iter().map(|b| *b as char).collect();
    let i = s.find("/ByteRange [").unwrap() + 11; let j = i + s[i..].find('/').unwrap();
    let n: Vec<usize> = s[i + 1..j].trim_end().trim_end_matches(']').split_whitespace().map(|x| x.parse().unwrap()).collect();
    let with = |t: String| { let mut m = out.clone(); assert!(t.len() <= j - i, "{t}"); m[i..j].copy_from_slice(format!("{t:<w$}", w = j - i).as_bytes()); m };
    let (a, b, c) = (n[1], n[2], n[3]);
    for r in [format!("[0 {} {b} {c}]", a - 9), format!("[0 {a} {} {}]", b + 1, c - 1), format!("[1 {a} {b} {c}]"), format!("[0 {a} {b} 99999999]"), format!("[0 {b} {a} {c}]"), format!("[0 {a} {b}]"), "[]".into(), "null".into(), format!("[0 {a} {b} -1]"), format!("[0 0 0 {}]", out.len()), "[0 9223372036854775807 9223372036854775807 1]".chars().take(j - i).collect()] {
        assert!(!verify(&with(r.clone())).is_ok_and(|r| intact(&r)), "{r}");
    }
    // Another certificate for the same key, with the same name and number: only the signed attribute tells them apart.
    let (cms, _) = take_apart(&out);
    let d = Dir::new();
    d.put("k.der", { let v: serde_json::Value = serde_json::from_slice(&id.to_bytes()).unwrap(); base64(v["key"].as_str().unwrap()) });
    let info0 = verify(&out).unwrap()[0].certificate.clone().unwrap();
    d.ok(&format!("openssl pkey -inform DER -in k.der -out k.pem && openssl req -x509 -utf8 -key k.pem -days 3650 -set_serial 0x{} -subj '/CN=Studio Nord/O=Studio Nord' -addext 'nsComment=other' -outform DER -out other.der", info0.serial));
    let other = d.get("other.der");
    let old = keystead_paper::Signer::chain(&id)[0].clone();
    let at = cms.windows(old.len()).position(|w| w == old).unwrap();
    // Fix up the lengths around it by rebuilding the three wrappers that contain the certificate.
    let swapped = swap(&cms, at, old.len(), &other);
    let mut m = out.clone(); let hex: String = swapped.iter().map(|b| format!("{b:02x}")).collect();
    let hole = s.find("/Contents <").unwrap() + 11; let end = hole + s[hole..].find('>').unwrap();
    m[hole..end].fill(b'0'); m[hole..hole + hex.len()].copy_from_slice(hex.as_bytes());
    let r = verify(&m).unwrap();
    assert!(!intact(&r) && r[0].digest_ok, "{r:?}");
    assert!(r[0].problems.iter().any(|p| p.contains("swapped") || p.contains("damaged") || p.contains("belong")), "{r:?}");
}
fn base64(s: &str) -> Vec<u8> { tool_bytes("base64", &["-d"], s.as_bytes()) }
fn tool_bytes(n: &str, a: &[&str], i: &[u8]) -> Vec<u8> { let d = Dir::new(); d.put("i", i); d.ok(&format!("{n} {} < i > o", a.join(" "))); d.get("o") }
/// Replaces bytes inside nested DER, correcting every length on the way in.
fn swap(der: &[u8], at: usize, len: usize, new: &[u8]) -> Vec<u8> {
    if at == 0 && der.len() == len { return new.to_vec(); }
    let head = |b: &[u8]| if b[1] < 0x80 { (2, b[1] as usize) } else { let n = (b[1] & 0x7f) as usize; (2 + n, b[2..2 + n].iter().fold(0, |v, x| v << 8 | *x as usize)) };
    let (h, _) = head(der); let mut i = h; let mut body = vec![];
    while i < der.len() { let (hh, l) = head(&der[i..]); let e = i + hh + l; if (i..e).contains(&at) { body.extend(swap(&der[i..e], at - i, len, new)); } else { body.extend(&der[i..e]); } i = e; }
    let n = body.len(); let mut out = vec![der[0]];
    if n < 128 { out.push(n as u8) } else { out.push(0x82); out.extend((n as u16).to_be_bytes()); }
    out.extend(body); out
}

#[tokio::test]
async fn the_level_comes_from_the_certificate() {
    let d = Dir::new();
    let qc = |body: &str| format!("1.3.6.1.5.5.7.1.3=ASN1:SEQUENCE:q\n[q]\n{body}\n[comp]\no=OID:0.4.0.1862.1.1\n[dev]\no=OID:0.4.0.1862.1.4\n[sign]\no=OID:0.4.0.1862.1.6\nl=SEQUENCE:signs\n[signs]\nt=OID:0.4.0.1862.1.6.1\n[stamp]\no=OID:0.4.0.1862.1.6\nl=SEQUENCE:stamps\n[stamps]\nt=OID:0.4.0.1862.1.6.2\n[law]\no=OID:0.4.0.1862.1.7\nl=SEQUENCE:lands\n[lands]\nc=PRINTABLESTRING:GB\n");
    let (c, dv, s, st, l) = ("a=SEQUENCE:comp\n", "b=SEQUENCE:dev\n", "c=SEQUENCE:sign\n", "d=SEQUENCE:stamp\n", "e=SEQUENCE:law\n");
    for (n, body, want) in [("a", [c, dv, s].concat(), Some(Level::Qualified)), ("b", [c, s].concat(), Some(Level::Advanced)), ("c", dv.into(), None), ("d", [c, dv, st].concat(), None), ("e", [c, dv, s, l].concat(), None), ("f", [c, dv].concat(), Some(Level::Qualified))] {
        d.issue(n, "ec", &qc(&body));
        assert_eq!(from_pkcs12(&d.get(&format!("{n}.p12")), "secret").unwrap().info().unwrap().declares, want, "{n}");
    }
}

#[tokio::test]
async fn hostile_signed_files_never_panic() {
    let id = self_made("Studio Nord").unwrap();
    let out = seal(&rendered(), &id, Some(&Tsa::new("https://tsa.test", Arc::new(FakeTsa::new(false)))), &info()).await.unwrap();
    let start = out.windows(11).position(|w| w == b"/Contents <").unwrap();
    let mut seed = 99u64; let mut rnd = |n: usize| { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; seed as usize % n };
    let good = verify(&out).unwrap();
    for i in 0..1500 {
        let mut m = out.clone();
        match i % 3 { 0 => m.truncate(rnd(out.len())), 1 => for _ in 0..1 + i % 5 { let at = rnd(m.len()); m[at] = rnd(256) as u8; }, _ => { let at = start + 11 + rnd(10_000); m[at] = b"0123456789abcdef"[rnd(16)]; if m == out { continue; } } }
        if m == out { continue; }
        // A timestamp and the authorities' certificates hang on a signature without being signed themselves. Damage there can
        // make them unreadable, never make them say something else, and the document stays covered.
        if let Ok(r) = verify(&m) && intact(&r) {
            let at = m.iter().zip(&out).position(|(a, b)| a != b).unwrap();
            assert!((start + 11..start + 11 + 10_000).contains(&at), "round {i}");
            assert_eq!(r[0].certificate, good[0].certificate);
            if let Some(t) = &r[0].timestamp { assert!(t.ok && t.at == good[0].timestamp.as_ref().unwrap().at); }
        }
    }
}
