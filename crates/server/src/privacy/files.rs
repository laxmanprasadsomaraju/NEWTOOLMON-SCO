//! Removes uploaded bytes once no row refers to them. Equal files are stored once for all organisations, so this looks
//! across them, and only at whether a reference exists.
use crate::{ctx::{App, Tx}, error::{Error, Result}};
use std::{collections::HashSet, path::{Path, PathBuf}, time::{Duration, SystemTime}};

/// Every column that keeps a storage key: (table, column).
const REFERENCES: &[(&str, &str)] = &[("files", "storage_key")];
/// How long unreferenced bytes stay, in case of a restored backup or a mistake.
const GRACE_DAYS: i32 = 7;
/// How long the row of a deleted file stays before its bytes may go.
const TRASH_DAYS: i32 = 30;

fn io(e: std::io::Error) -> Error { Error::Internal(e.into()) }

/// One pass: forget long-deleted files, note bytes without a row, remove those noted long enough ago. Returns how many went.
pub async fn sweep(app: &App) -> Result<usize> {
    let root = PathBuf::from(&app.cfg.data_dir).join("files");
    let mut c = Tx::all_orgs(&app.pool).await?;
    // One server at a time; the others skip this round.
    if !sqlx::query_scalar::<_, bool>("select pg_try_advisory_xact_lock(7202)").fetch_one(&mut *c).await? { return Ok(0); }
    sqlx::query("delete from files f where deleted_at < now() - make_interval(days => $1) and not exists (select 1 from legal_holds h where h.org_id = f.org_id and h.deleted_at is null) and not exists (select 1 from restricted_records r where r.object_id = f.id) and not exists (select 1 from agreements a where f.id in (a.file_id, a.signed_file_id, a.certificate_file_id)) and not exists (select 1 from agreement_versions v where v.pdf_file_id = f.id)").bind(TRASH_DAYS).execute(&mut *c).await?;
    let used: Vec<String> = REFERENCES.iter().map(|(t, col)| format!("select {col} as k from {t} where {col} is not null")).collect();
    let used = used.join(" union all ");
    let keys = tokio::task::spawn_blocking(move || on_disk(&root)).await.map_err(anyhow::Error::from)?.map_err(io)?;
    sqlx::query(&format!("insert into file_orphans (storage_key) select k from unnest($1::text[]) k where not exists (select 1 from ({used}) u where u.k = k.k) on conflict do nothing")).bind(&keys).execute(&mut *c).await?;
    sqlx::query(&format!("delete from file_orphans o where exists (select 1 from ({used}) u where u.k = o.storage_key)")).execute(&mut *c).await?;
    c.commit().await?;

    let due: Vec<String> = sqlx::query_scalar("select storage_key from file_orphans where seen_at < now() - make_interval(days => $1)").bind(GRACE_DAYS).fetch_all(&app.pool).await?;
    let mut gone = 0;
    for key in due {
        let mut c = Tx::all_orgs(&app.pool).await?;
        // Holding the row until the bytes are gone keeps an upload of the same file waiting; see `boards::files::keep`.
        let claimed = sqlx::query(&format!("delete from file_orphans where storage_key = (select storage_key from file_orphans where storage_key = $1 for update skip locked) and not exists (select 1 from ({used}) u where u.k = $1)")).bind(&key).execute(&mut *c).await?.rows_affected();
        if claimed == 0 { continue; }
        match tokio::fs::remove_file(Path::new(&app.cfg.data_dir).join("files").join(&key)).await { Ok(()) => gone += 1, Err(e) if e.kind() == std::io::ErrorKind::NotFound => {} Err(e) => return Err(io(e)) }
        c.commit().await?;
    }
    Ok(gone)
}

/// Storage keys present on disk. Uploads abandoned half-way for a day are removed on the spot.
fn on_disk(root: &Path) -> std::io::Result<Vec<String>> {
    let mut out = HashSet::new();
    if !root.exists() { return Ok(vec![]); }
    for dir in std::fs::read_dir(root)?.flatten().filter(|d| d.path().is_dir()) {
        let name = dir.file_name().to_string_lossy().to_string();
        for f in std::fs::read_dir(dir.path())?.flatten() {
            if name != "tmp" { out.insert(format!("{name}/{}", f.file_name().to_string_lossy())); continue; }
            let old = f.metadata().and_then(|m| m.modified()).ok().and_then(|t| SystemTime::now().duration_since(t).ok()).is_some_and(|d| d > Duration::from_secs(86400));
            if old { let _ = std::fs::remove_file(f.path()); }
        }
    }
    Ok(out.into_iter().collect())
}
