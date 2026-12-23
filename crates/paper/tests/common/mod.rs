#![allow(dead_code)]
use keystead_paper::Brand;
use std::io::Write;
use std::process::{Command, Stdio};

/// Files land here to be looked at, when `PAPER_OUT` names a folder.
pub fn save(name: &str, bytes: &[u8]) { if let Ok(d) = std::env::var("PAPER_OUT") { std::fs::write(std::path::Path::new(&d).join(name), bytes).unwrap(); } }
/// What an independent reader (poppler) finds in the file.
pub fn text_of(pdf: &[u8]) -> String { tool("pdftotext", &["-layout", "-", "-"], pdf) }
pub fn tool(name: &str, args: &[&str], stdin: &[u8]) -> String {
    let mut c = Command::new(name).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap_or_else(|e| panic!("{name} is needed for these tests: {e}"));
    let mut i = c.stdin.take().unwrap(); let b = stdin.to_vec();
    let t = std::thread::spawn(move || { let _ = i.write_all(&b); });
    let o = c.wait_with_output().unwrap(); t.join().unwrap();
    String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr)
}
pub fn png(w: u32, h: u32) -> Vec<u8> {
    let mut out = std::io::Cursor::new(vec![]);
    image::DynamicImage::ImageRgba8(image::RgbaImage::from_fn(w, h, |x, y| image::Rgba([20, 40, 90, if (x + y) % 7 < 3 { 255 } else { 0 }]))).write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}
pub fn brand() -> Brand { Brand { name: "Studio Nord".into(), color: Some("#0f766e".into()), logo: Some(png(60, 30)) } }
