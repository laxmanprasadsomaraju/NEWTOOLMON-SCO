//! Everything an organisation has, in one archive that opens without us: the full JSON, a spreadsheet file per kind of
//! record and per board, and every uploaded file under its own name.
use super::org::everything;
use crate::{boards::export, ctx::{Ctx, Tx, Who}, error::{Error, Result}};
use axum::{body::{Body, Bytes}, http::header, response::{IntoResponse, Response}};
use serde_json::Value;
use std::{collections::{BTreeMap, BTreeSet, HashSet}, io::{Read, Seek, Write}, path::PathBuf};
use uuid::Uuid;
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

const README: &str = "This archive holds everything in your organisation.\r\n\r\neverything.json  every record, with its ids, for another program or for keeping\r\ntables/          one CSV per kind of record, opens in any spreadsheet program\r\nboards/          one CSV per board, with the names of columns, people and linked records\r\nfiles/           every uploaded file; the list is in tables/files.csv\r\nmissing.txt      only there when a file could not be read\r\n\r\nPasswords, access tokens and other secrets are left out.\r\n";
/// A name that is safe in an archive on every system.
fn plain(s: &str) -> String { let s: String = s.chars().map(|c| if c.is_alphanumeric() || " -_.()".contains(c) { c } else { '_' }).take(100).collect(); let t = s.trim_matches(|c| c == '.' || c == ' '); if t.is_empty() { "untitled".into() } else { t.into() } }
fn cell(v: &Value) -> String { export::quote(&match v { Value::Null => String::new(), Value::String(s) => export::safe(s), Value::Number(n) => n.to_string(), o => export::safe(&o.to_string()) }) }
fn sheet(rows: &[Value]) -> String {
    let mut head: Vec<&String> = vec![]; let mut seen = HashSet::new();
    for r in rows { for k in r.as_object().into_iter().flat_map(|m| m.keys()) { if seen.insert(k) { head.push(k); } } }
    let mut out = String::from("\u{feff}") + &head.iter().map(|h| export::quote(h)).collect::<Vec<_>>().join(",") + "\r\n";
    for r in rows { out += &head.iter().map(|h| cell(&r[h.as_str()])).collect::<Vec<_>>().join(","); out += "\r\n"; }
    out
}

pub async fn archive(ctx: Ctx, mut tx: Tx) -> Result<Response> {
    let all = everything(&mut tx).await?; tx.commit().await?;
    let mut texts: BTreeMap<String, String> = BTreeMap::from([("README.txt".into(), README.into())]);
    for (t, rows) in all["data"].as_object().into_iter().flatten() { if let Some(rows) = rows.as_array().filter(|r| !r.is_empty()) { texts.insert(format!("tables/{t}.csv"), sheet(rows)); } }
    // The whole organisation is being taken along, private boards included, exactly as in the JSON.
    let mut sys = Tx::begin(&ctx.app.pool, Who::system(ctx.who.org, "system")).await?;
    let boards: Vec<Uuid> = sqlx::query_scalar("select id from boards where deleted_at is null order by name, id").fetch_all(&mut *sys.c).await?;
    for b in boards { let (name, csv) = export::sheet(&mut sys, b).await?; let mut at = format!("boards/{}.csv", plain(&name)); if texts.contains_key(&at) { at = format!("boards/{} {}.csv", plain(&name), &b.to_string()[..8]); } texts.insert(at, csv); }
    let files: Vec<(Uuid, String, String)> = sqlx::query_as("select id, name, storage_key from files where deleted_at is null order by created_at, id").fetch_all(&mut *sys.c).await?;
    drop(sys);
    let root = PathBuf::from(&ctx.app.cfg.data_dir); let json = serde_json::to_vec(&all).map_err(|e| Error::Internal(e.into()))?;
    let done = tokio::task::spawn_blocking(move || pack(root, json, texts, files)).await.map_err(|e| Error::Internal(e.into()))?.map_err(Error::Internal)?;
    let size = done.metadata().map_err(|e| Error::Internal(e.into()))?.len();
    // Fused, because the compression around it asks once more after the end.
    let body = Body::from_stream(futures::StreamExt::fuse(futures::stream::unfold(tokio::fs::File::from_std(done), |mut f| async move {
        use tokio::io::AsyncReadExt;
        let mut b = vec![0; 64 * 1024];
        match f.read(&mut b).await { Ok(0) => None, Ok(n) => { b.truncate(n); Some((Ok(Bytes::from(b)), f)) } Err(e) => Some((Err(e), f)) }
    })));
    let day = chrono::Utc::now().format("%Y-%m-%d");
    Ok(([(header::CONTENT_TYPE, "application/zip".to_string()), (header::CONTENT_LENGTH, size.to_string()), (header::CONTENT_DISPOSITION, format!("attachment; filename=\"organisation-export-{day}.zip\"")), (header::CACHE_CONTROL, "no-store".into())], body).into_response())
}
/// Writes the archive to a file that has no name any more by the time anyone could look for it, so nothing is left behind.
fn pack(root: PathBuf, json: Vec<u8>, texts: BTreeMap<String, String>, files: Vec<(Uuid, String, String)>) -> anyhow::Result<std::fs::File> {
    let dir = root.join("files"); std::fs::create_dir_all(&dir)?;
    let at = root.join(format!("export-{}.tmp", Uuid::new_v4()));
    let out = std::fs::OpenOptions::new().read(true).write(true).create_new(true).open(&at)?; std::fs::remove_file(&at)?;
    let mut z = ZipWriter::new(out); let text = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated).large_file(true); let raw = text.compression_method(CompressionMethod::Stored);
    z.start_file("everything.json", text)?; z.write_all(&json)?;
    for (name, body) in texts { z.start_file(name, text)?; z.write_all(body.as_bytes())?; }
    let mut missing = BTreeSet::new();
    for (id, name, key) in files {
        let Ok(mut f) = std::fs::File::open(dir.join(&key)) else { missing.insert(format!("{id}  {name}")); continue };
        z.start_file(format!("files/{id}/{}", plain(&name)), raw)?;
        let mut b = vec![0; 256 * 1024]; loop { let n = f.read(&mut b)?; if n == 0 { break; } z.write_all(&b[..n])?; }
    }
    if !missing.is_empty() { z.start_file("missing.txt", text)?; z.write_all(missing.into_iter().collect::<Vec<_>>().join("\r\n").as_bytes())?; }
    let mut f = z.finish()?; f.rewind()?; Ok(f)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn names_stay_inside_the_archive() { assert_eq!(plain("../../etc/passwd"), "_.._etc_passwd"); assert_eq!(plain("..."), "untitled"); assert_eq!(plain("Offer (v2).pdf"), "Offer (v2).pdf"); }
    #[test] fn sheets_take_every_key_and_defuse_formulas() { assert_eq!(sheet(&[serde_json::json!({"a": 1}), serde_json::json!({"a": "=1", "b": [2]})]), "\u{feff}a,b\r\n1,\r\n'=1,[2]\r\n"); }
}
