//! Files made to break the reader: cut short, changed at random, with numbers that lie, going round in circles.
//! Any answer is fine, also "can't be read". Stopping without one, or taking for ever, is not.
mod common;
use common::*;
use keystead_paper::*;
use std::{panic::{AssertUnwindSafe, catch_unwind}, time::{Duration, Instant}};

/// The same numbers every time, so that a failure can be looked at again.
struct Dice(u64);
impl Dice {
    fn next(&mut self) -> u64 { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; self.0 }
    fn to(&mut self, n: usize) -> usize { (self.next() % n.max(1) as u64) as usize }
}
const NASTY: [&[u8]; 16] = [b"-1", b"0", b"99999999999999999999", b"4294967295", b"9223372036854775807", b"-9223372036854775808", b"<<", b">>", b"[[[[[[[[", b"1 0 R", b"endobj", b"stream\n", b"(((((", b"/Length 999999999", b"1e308", b"\x00\xff\xfe"];
fn damage(d: &mut Dice, src: &[u8]) -> Vec<u8> {
    let mut b = src.to_vec();
    for _ in 0..=d.to(4) {
        if b.is_empty() { break; }
        let at = d.to(b.len());
        match d.to(6) {
            0 => b[at] = d.next() as u8,
            1 => b.truncate(at),
            2 => { let n = NASTY[d.to(NASTY.len())]; let end = (at + n.len()).min(b.len()); b.splice(at..end, n.iter().copied()); }
            3 => { let end = (at + d.to(200)).min(b.len()); b.drain(at..end); }
            4 => { let end = (at + d.to(400)).min(b.len()); let part = b[at..end].to_vec(); let to = d.to(b.len()); b.splice(to..to, part); }
            // A number somewhere in the text becomes another one.
            _ => if let Some(i) = (at..b.len()).find(|&i| b[i].is_ascii_digit()) { let end = (i..b.len()).find(|&j| !b[j].is_ascii_digit()).unwrap_or(b.len()); let n = NASTY[d.to(6)]; b.splice(i..end, n.iter().copied()); }
        }
    }
    b
}
fn hold(what: &str, seed: u64, bytes: &[u8], f: impl FnOnce()) {
    let t = Instant::now(); let ok = catch_unwind(AssertUnwindSafe(f)).is_ok(); let took = t.elapsed();
    if !ok || took > Duration::from_secs(20) { save(&format!("damaged-{seed}.bin"), bytes); }
    assert!(ok, "{what} stopped at {seed}"); assert!(took <= Duration::from_secs(20), "{what} took {took:?} at {seed}");
}
fn read(seed: u64, b: &[u8]) {
    hold("inspect", seed, b, || { let _ = inspect(b); });
    hold("verify", seed, b, || { let _ = verify(b); });
    hold("merge", seed, b, || { let _ = merge(&[b, b]); });
    hold("overlay", seed, b, || { let _ = overlay(b, &[]); });
}
#[tokio::test]
async fn damaged_pdfs_get_an_answer() {
    let plain = plain_pdf(&[("", HELLO)]); let made = render(&Doc { title: "Agreement".into(), language: "en".into(), ..Default::default() }, &brand()).unwrap().pdf;
    let info = SealInfo { at: chrono::Utc::now(), name: Some("Test".into()), reason: None, location: None }; let sealed = seal(&plain, &self_made("Test").unwrap(), None, &info).await.unwrap();
    for (k, src) in [&plain, &made, &sealed].into_iter().enumerate() { for n in 0..1500u64 { let seed = (k as u64 + 1) * 1_000_000 + n; read(seed, &damage(&mut Dice(seed), src)); } }
}
#[test]
fn a_changed_seal_never_checks_out() {
    let info = SealInfo { at: chrono::Utc::now(), name: Some("Test".into()), reason: None, location: None }; let plain = plain_pdf(&[("", HELLO)]);
    let sealed = tokio::runtime::Runtime::new().unwrap().block_on(seal(&plain, &self_made("Test").unwrap(), None, &info)).unwrap(); assert!(intact(&verify(&sealed).unwrap()));
    for at in 0..plain.len() { let mut b = sealed.clone(); b[at] ^= 1; if let Ok(r) = verify(&b) { assert!(!intact(&r), "a change at {at} went unnoticed"); } }
    let mut more = sealed.clone(); more.extend_from_slice(b"\n% more\n"); if let Ok(r) = verify(&more) { assert!(!intact(&r), "text after the seal went unnoticed"); }
}
#[test]
fn circles_depth_and_empty_files() {
    let deep = |open: &str, n: usize| format!("%PDF-1.7\n1 0 obj\n{}\nendobj\ntrailer<</Root 1 0 R/Size 2>>\nstartxref\n9\n%%EOF", open.repeat(n)).into_bytes();
    let circle = b"%PDF-1.7\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[2 0 R 2 0 R 2 0 R]/Count 3/Parent 2 0 R>>endobj\n3 0 obj 3 0 R endobj\ntrailer<</Root 1 0 R/Size 4/Prev 0>>\nstartxref\n0\n%%EOF".to_vec();
    for (i, b) in [vec![], b"%PDF-".to_vec(), b"%PDF-1.7".to_vec(), circle, deep("[", 200_000), deep("<</A", 200_000), deep("(", 200_000), vec![0; 100_000], vec![b'9'; 100_000]].into_iter().enumerate() { read(i as u64, &b); }
}
#[test]
fn damaged_pictures_get_an_answer() {
    let png = to_png(r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="30"><rect width="20" height="20" fill="red"/></svg>"#, 1.0).unwrap(); assert_eq!(image_info(&png).unwrap(), (40, 30));
    for n in 0..6000u64 { let seed = 9_000_000 + n; let b = damage(&mut Dice(seed), &png); hold("image", seed, &b, || { let _ = image_info(&b); }); }
    // A few bytes that say they are 4 billion wide.
    let mut huge = png.clone(); huge[16..24].fill(0xff); assert!(image_info(&huge).is_err());
}
