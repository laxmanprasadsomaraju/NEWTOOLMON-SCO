//! Encryption of secrets at rest. A copy of the database alone doesn't reveal them; the key lives outside it.
use crate::{ctx::{App, Tx}, error::Result};
use anyhow::{Context, anyhow};
use base64::{Engine, engine::general_purpose::STANDARD};
use chacha20poly1305::{ChaCha20Poly1305, KeyInit, aead::Aead};
use sha2::{Digest, Sha256};

const PREFIX: &str = "v1:";
pub type Key = [u8; 32];

/// `SECRET_KEY`, or a key generated on first start and kept beside the uploaded files.
pub fn key(secret: Option<&str>, data_dir: &str) -> anyhow::Result<Key> {
    let secret = match secret { Some(s) if s.len() < 32 => return Err(anyhow!("SECRET_KEY must have at least 32 characters")), Some(s) => s.to_string(), None => key_file(data_dir)? };
    Ok(Sha256::digest(secret.as_bytes()).into())
}
fn key_file(data_dir: &str) -> anyhow::Result<String> {
    use std::io::Write;
    let path = std::path::Path::new(data_dir).join("secret.key");
    if !path.exists() {
        std::fs::create_dir_all(data_dir).with_context(|| format!("creating {data_dir}"))?;
        // Written aside and linked into place, so two servers starting together end up with the same, complete key.
        let tmp = path.with_extension(uuid::Uuid::new_v4().simple().to_string());
        let mut o = std::fs::OpenOptions::new(); o.write(true).create_new(true);
        #[cfg(unix)] std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        let mut f = o.open(&tmp).with_context(|| format!("creating a key in {data_dir}"))?;
        f.write_all(hex::encode(rand::random::<Key>()).as_bytes())?; f.sync_all()?;
        let _ = std::fs::hard_link(&tmp, &path);
        std::fs::remove_file(&tmp)?;
    }
    let s = std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?.trim().to_string();
    if s.len() < 32 { return Err(anyhow!("{} is damaged; restore it from a backup", path.display())); }
    Ok(s)
}

pub fn is_sealed(s: &str) -> bool { s.starts_with(PREFIX) }
pub fn seal(app: &App, plain: &str) -> Result<String> {
    let nonce: [u8; 12] = rand::random();
    let mut out = nonce.to_vec();
    out.extend(ChaCha20Poly1305::new(&app.key.into()).encrypt(&nonce.into(), plain.as_bytes()).map_err(|_| anyhow!("sealing failed"))?);
    Ok(format!("{PREFIX}{}", STANDARD.encode(out)))
}
pub fn open(app: &App, sealed: &str) -> Result<String> {
    let bytes = sealed.strip_prefix(PREFIX).and_then(|s| STANDARD.decode(s).ok()).filter(|b| b.len() > 12).ok_or_else(|| anyhow!("not a sealed value"))?;
    let (nonce, body) = bytes.split_at(12);
    let plain = ChaCha20Poly1305::new(&app.key.into()).decrypt(nonce.into(), body).map_err(|_| anyhow!("a stored secret can't be read: SECRET_KEY has changed or secret.key was lost"))?;
    Ok(String::from_utf8(plain).map_err(anyhow::Error::from)?)
}

/// Secrets written before they were sealed: (table, column).
const COLUMNS: &[(&str, &str)] = &[("users", "totp_secret"), ("webhooks", "secret")];
/// Seals what older versions stored readable. Runs at every start and finds nothing after the first.
pub async fn migrate(app: &App) -> Result<()> {
    let mut c = Tx::all_orgs(&app.pool).await?;
    for (table, column) in COLUMNS {
        let rows: Vec<(uuid::Uuid, String)> = sqlx::query_as(&format!("select id, {column} from {table} where {column} is not null and {column} not like 'v1:%' for update")).fetch_all(&mut *c).await?;
        for (id, plain) in rows { sqlx::query(&format!("update {table} set {column} = $2 where id = $1")).bind(id).bind(seal(app, &plain)?).execute(&mut *c).await?; }
    }
    Ok(c.commit().await?)
}
