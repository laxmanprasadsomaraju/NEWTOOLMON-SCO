//! Keys and certificates made by openssl. The server's provider tests use this file too.
use std::process::Command;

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
