//! Checks files for viruses, with a ClamAV server the operator runs beside this one (`VIRUS_SCANNER`). Every file somebody
//! hands in passes here before it is kept; files the server makes itself don't. While the scanner is set but can't answer,
//! nothing is taken in: a check that is skipped whenever it is inconvenient protects nobody.
use crate::{ctx::{App, Tx}, error::{Error, Result}, platform::limits::Client, security::log};
use anyhow::{Context, bail};
use serde_json::json;
use std::{path::Path, time::Duration};
use tokio::{io::{AsyncRead, AsyncReadExt, AsyncWriteExt}, net::TcpStream, time::timeout};
use uuid::Uuid;

/// What was found, on its way to the log.
#[derive(Debug, Clone)] pub struct Virus { pub file: String, pub found: String }

/// Sends bytes the way ClamAV wants them: pieces with their length in front, and an empty one at the end. `None`: nothing found.
async fn send(at: &str, mut what: impl AsyncRead + Unpin) -> anyhow::Result<Option<String>> {
    let mut s = timeout(Duration::from_secs(5), TcpStream::connect(at)).await.context("no answer")??; let (mut from, mut to) = s.split();
    let give = async { to.write_all(b"zINSTREAM\0").await?; let mut b = vec![0u8; 64 << 10];
        loop { let n = what.read(&mut b).await?; to.write_all(&(n as u32).to_be_bytes()).await?; if n == 0 { return std::io::Result::Ok(()); } to.write_all(&b[..n]).await?; } };
    // It may answer and hang up before it has everything. Then the answer counts, not that the rest couldn't be sent.
    let sent = give.await; let mut said = vec![]; let heard = (&mut from).take(4096).read_to_end(&mut said).await;
    let said = String::from_utf8_lossy(&said); let said = said.trim_matches(['\0', '\n']).trim_start_matches("stream: ");
    if said == "OK" { sent?; return Ok(None); }
    if let Some(v) = said.strip_suffix(" FOUND") { return Ok(Some(v.chars().take(200).collect())); }
    sent?; heard?; bail!("it said: {said:?}")
}
async fn check(at: &str, what: impl AsyncRead + Unpin) -> anyhow::Result<Option<String>> { timeout(Duration::from_secs(180), send(at, what)).await.context("it took too long")? }

pub async fn look(app: &App, what: impl AsyncRead + Unpin, name: &str) -> Result<()> {
    let Some(at) = app.cfg.virus_scanner.as_deref() else { return Ok(()) };
    match check(at, what).await {
        Ok(None) => Ok(()),
        Ok(Some(found)) => { tracing::warn!(%found, "a file with a virus was refused"); Err(Error::Virus(Virus { file: name.chars().take(200).collect(), found })) }
        Err(e) => { tracing::error!(error = ?e, "the virus scanner doesn't answer, so a file was refused"); Err(Error::Unchecked) }
    }
}
/// For the log of an organisation whose visitor has no account. What signed-in people send is noted at the gate.
pub async fn tell<T>(app: &App, org: Uuid, client: &Client, r: Result<T>) -> Result<T> { if let Err(Error::Virus(v)) = &r { note(app, org, None, client, v).await?; } r }
pub async fn note(app: &App, org: Uuid, user: Option<Uuid>, client: &Client, v: &Virus) -> Result<()> { log::one(app, org, user, client, "virus_found", false, json!({"file": v.file, "found": v.found})).await }

/// Whether there is a scanner and it answers, for the security checklist.
pub async fn works(app: &App) -> bool {
    let Some(at) = app.cfg.virus_scanner.as_deref() else { return false };
    let ask = async { let mut s = TcpStream::connect(at).await?; s.write_all(b"zPING\0").await?; let mut b = vec![]; s.take(16).read_to_end(&mut b).await?; std::io::Result::Ok(b.starts_with(b"PONG")) };
    matches!(timeout(Duration::from_secs(3), ask).await, Ok(Ok(true)))
}
/// `keystead-server scan-files`: looks through everything that is kept, as some came before the scanner did or before it knew
/// that virus. Only says what it finds: people decide, as scanners are wrong at times.
pub async fn all(app: &App) -> anyhow::Result<String> {
    let at = app.cfg.virus_scanner.as_deref().context("Set VIRUS_SCANNER first")?; let (mut bad, mut missed, mut n) = (vec![], 0, 0);
    let keys: Vec<String> = { let mut c = Tx::all_orgs(&app.pool).await?; sqlx::query_scalar("select distinct storage_key from files order by 1").fetch_all(&mut *c).await? };
    for k in keys {
        n += 1; let Ok(f) = tokio::fs::File::open(Path::new(&app.cfg.data_dir).join("files").join(&k)).await else { missed += 1; continue };
        let found = match check(at, f).await { Ok(None) => continue, Ok(Some(v)) => v, Err(e) => { tracing::warn!(error = ?e, "a file couldn't be checked"); missed += 1; continue } };
        let mut c = Tx::all_orgs(&app.pool).await?; let on: Vec<(String, String, Uuid, bool)> = sqlx::query_as("select o.name, f.name, f.id, f.deleted_at is not null from files f join orgs o on o.id = f.org_id where f.storage_key = $1 order by 1, 2").bind(&k).fetch_all(&mut *c).await?;
        bad.extend(on.into_iter().map(|(org, file, id, gone)| format!("{found}: “{file}” of {org}{} (/api/v1/files/{id})", if gone { ", in the trash" } else { "" })));
    }
    Ok(format!("{}{n} files looked at, {} with a virus, {missed} couldn't be checked", bad.iter().map(|l| format!("{l}\n")).collect::<String>(), bad.len()))
}
