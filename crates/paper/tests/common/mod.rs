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
/// A small classic PDF. `extra` goes into each page's dictionary, `content` is what the page draws.
pub fn plain_pdf(pages: &[(&str, &str)]) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec(); let mut at = vec![];
    let mut obj = |out: &mut Vec<u8>, s: String| { at.push(out.len()); let n = at.len(); out.extend(format!("{n} 0 obj\n{s}\nendobj\n").bytes()); };
    obj(&mut out, "<</Type/Catalog/Pages 2 0 R>>".into());
    let kids: String = (0..pages.len()).map(|i| format!("{} 0 R ", 4 + i * 2)).collect();
    // Size and font are inherited from here.
    obj(&mut out, format!("<</Type/Pages/Kids[{kids}]/Count {}/MediaBox[0 0 595 842]/Resources<</Font<</F1 3 0 R>>>>>>", pages.len()));
    obj(&mut out, "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".into());
    for (i, (extra, content)) in pages.iter().enumerate() {
        obj(&mut out, format!("<</Type/Page/Parent 2 0 R/Contents {} 0 R{extra}>>", 5 + i * 2));
        obj(&mut out, format!("<</Length {}>>\nstream\n{content}\nendstream", content.len()));
    }
    let x = out.len(); let n = at.len() + 1;
    out.extend(format!("xref\n0 {n}\n0000000000 65535 f\r\n").bytes());
    for a in &at { out.extend(format!("{a:010} 00000 n\r\n").bytes()); }
    out.extend(format!("trailer\n<</Size {n}/Root 1 0 R>>\nstartxref\n{x}\n%%EOF\n").bytes());
    out
}
pub const HELLO: &str = "BT /F1 20 Tf 60 760 Td (Original words) Tj ET 0.8 0.2 0.2 RG 20 20 555 802 re S";
/// The words on a page and where poppler sees them: fractions of the page as displayed.
pub fn word_at(pdf: &[u8], page: u32, word: &str) -> Option<(f64, f64)> {
    let p = page.to_string();
    let t = tool("pdftotext", &["-bbox", "-cropbox", "-f", &p, "-l", &p, "-", "-"], pdf);
    let num = |l: &str, k: &str| l.split(&format!("{k}=\"")).nth(1).and_then(|s| s.split('"').next()).and_then(|s| s.parse::<f64>().ok()).unwrap();
    // Poppler turns the words with the page but reports the size unturned.
    let size = keystead_paper::inspect(pdf).unwrap().pages[page as usize - 1];
    let w = t.lines().find(|l| l.contains(&format!(">{word}<")))?;
    Some((num(w, "xMin") / size.w, num(w, "yMin") / size.h))
}
/// A folder that goes away again.
pub struct Dir(pub std::path::PathBuf);
impl Drop for Dir { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
impl Dir {
    pub fn new() -> Self {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let d = std::env::temp_dir().join(format!("ks-paper-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        std::fs::create_dir_all(&d).unwrap(); Dir(d)
    }
    pub fn put(&self, n: &str, b: impl AsRef<[u8]>) { std::fs::write(self.0.join(n), b).unwrap(); }
    pub fn get(&self, n: &str) -> Vec<u8> { std::fs::read(self.0.join(n)).unwrap_or_else(|e| panic!("{n}: {e}")) }
    pub fn run(&self, line: &str) -> (bool, String) {
        let o = Command::new("sh").arg("-c").arg(line).current_dir(&self.0).output().unwrap();
        (o.status.success(), String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr))
    }
    pub fn ok(&self, line: &str) -> String { let (ok, t) = self.run(line); assert!(ok, "{line}\n{t}"); t }
    /// An authority and a certificate from it as `name.p12` (password "secret"), made by openssl. `key` is `rsa:2048` or `ec`.
    pub fn issue(&self, name: &str, key: &str, extensions: &str) {
        let key = if key == "ec" { "ec -pkeyopt ec_paramgen_curve:P-256" } else { key };
        if !self.0.join("ca.pem").exists() { self.ok("openssl req -x509 -newkey rsa:2048 -nodes -keyout ca.key -out ca.pem -days 3650 -subj '/CN=Test Authority/O=Test' -addext basicConstraints=critical,CA:TRUE"); }
        self.put(&format!("{name}.ext"), extensions);
        self.ok(&format!("openssl req -newkey {key} -nodes -keyout {name}.key -out {name}.csr -subj '/CN={name}/O=Example Ltd' && openssl x509 -req -in {name}.csr -CA ca.pem -CAkey ca.key -CAcreateserial -days 365 -extfile {name}.ext -out {name}.pem && openssl pkcs12 -export -in {name}.pem -inkey {name}.key -certfile ca.pem -passout pass:secret -out {name}.p12"));
    }
}
/// Answers timestamp requests with openssl; `forge` makes it stamp something else.
pub struct FakeTsa { pub dir: Dir, pub forge: bool }
impl FakeTsa {
    pub fn new(forge: bool) -> Self {
        let dir = Dir::new();
        dir.issue("clock", "rsa:2048", "extendedKeyUsage=critical,timeStamping\nkeyUsage=digitalSignature\n");
        dir.put("serial", "01");
        dir.put("tsa.cnf", "[tsa]\ndefault_tsa=t\n[t]\nserial=serial\nsigner_cert=clock.pem\ncerts=ca.pem\nsigner_key=clock.key\nsigner_digest=sha256\ndefault_policy=1.2.3.4\ndigests=sha256\nordering=yes\ntsa_name=no\ness_cert_id_chain=no\n");
        FakeTsa { dir, forge }
    }
}
#[async_trait::async_trait]
impl keystead_paper::Http for FakeTsa {
    async fn send(&self, r: keystead_paper::HttpRequest) -> keystead_paper::Result<keystead_paper::HttpResponse> {
        assert_eq!(r.headers[0].1, "application/timestamp-query");
        self.dir.put("q", &r.body);
        if self.forge { self.dir.ok("echo other > o && openssl ts -query -data o -sha256 -cert -out q"); }
        self.dir.ok("openssl ts -reply -config tsa.cnf -queryfile q -out r");
        Ok(keystead_paper::HttpResponse { status: 200, body: self.dir.get("r") })
    }
}
