//! Looks for pairs in the background. Triggers mark what changed, so a quiet organisation costs nothing.
use super::{Lens, lens, resource, rules};
use crate::{ctx::{App, Tx, Who}, error::Result};
use keystead_core::{dedupe, registry::Resource};
use serde_json::json;
use std::{collections::HashMap, time::Duration};
use uuid::Uuid;

const BATCH: i64 = 200;

pub fn spawn(app: &App) {
    let app = app.clone();
    tokio::spawn(async move { loop { if let Err(e) = run_due(&app).await { tracing::error!(error = ?e, "looking for duplicates failed"); } tokio::time::sleep(Duration::from_secs(60)).await; } });
}
/// Every organisation with changed records, and merges whose time for undoing is over.
pub async fn run_due(app: &App) -> Result<()> {
    let mut c = Tx::all_orgs(&app.pool).await?;
    sqlx::query("update merges set moves = '[]', before = '{}' where created_at < now() - interval '30 days' and moves <> '[]'").execute(&mut *c).await?;
    let orgs: Vec<Uuid> = sqlx::query_scalar("select distinct org_id from duplicate_index where scanned_at is null").fetch_all(&mut *c).await?;
    c.commit().await?;
    for o in orgs { if let Err(e) = run(app, o).await { tracing::error!(org = %o, error = ?e, "looking for duplicates failed"); } }
    Ok(())
}
pub fn soon(app: &App, org: Uuid) { let app = app.clone(); tokio::spawn(async move { if let Err(e) = run(&app, org).await { tracing::error!(%org, error = ?e, "looking for duplicates failed"); } }); }

/// Forgets what was worked out for a type, after its rules changed.
pub async fn reset(tx: &mut Tx, r: &Resource) -> Result<()> {
    sqlx::query("update duplicate_index set keyed = false, scanned_at = null where org_id = cur_org() and object_type = $1").bind(r.key).execute(&mut *tx.c).await?;
    sqlx::query("delete from duplicate_keys where org_id = cur_org() and object_type = $1").bind(r.key).execute(&mut *tx.c).await?; Ok(())
}

/// Compares everything that changed in one organisation. Each batch is its own transaction.
pub async fn run(app: &App, org: Uuid) -> Result<usize> {
    let mut n = 0;
    for (key, _, _) in dedupe::TYPES {
        // Records don't change much during one scan, and one that does is looked at again.
        let r = resource(key)?; let mut seen = HashMap::new();
        loop {
            let mut tx = Tx::begin(&app.pool, Who::system(org, "system")).await?;
            // One scan per type at a time: two that can't see each other's keys yet would miss a pair.
            if !sqlx::query_scalar::<_, bool>("select pg_try_advisory_xact_lock(hashtextextended('scan:' || cur_org()::text || $1, 0))").bind(key).fetch_one(&mut *tx.c).await? { break; }
            let ids: Vec<Uuid> = sqlx::query_scalar("select object_id from duplicate_index where org_id = cur_org() and object_type = $1 and scanned_at is null limit $2 for update skip locked").bind(key).bind(BATCH).fetch_all(&mut *tx.c).await?;
            if ids.is_empty() { break; }
            let rs = rules(&mut tx, r).await?;
            if rs.enabled { key_with(&mut tx, &lens(r, &rs), &ids).await?; pairs(&mut tx, &lens(r, &rs), &ids, &mut seen).await?; }
            else { sqlx::query("delete from duplicate_pairs where dismissed_at is null and (a = any($1) or b = any($1))").bind(&ids).execute(&mut *tx.c).await?; }
            sqlx::query("update duplicate_index set scanned_at = now() where object_id = any($1)").bind(&ids).execute(&mut *tx.c).await?;
            tx.commit().await?; n += ids.len(); if seen.len() > 200_000 { seen.clear(); }
        }
    }
    Ok(n)
}

/// Stores the keys of records that have none yet.
pub async fn key(tx: &mut Tx, r: &'static Resource, ids: &[Uuid]) -> Result<()> {
    let rs = rules(tx, r).await?; if !rs.enabled { return Ok(()); }
    let me = super::raise(tx).await?; let out = key_with(tx, &lens(r, &rs), ids).await; super::lower(tx, me, out).await
}
async fn key_with(tx: &mut Tx, l: &Lens<'_>, ids: &[Uuid]) -> Result<()> {
    let todo: Vec<Uuid> = sqlx::query_scalar("update duplicate_index set keyed = true where object_id = any($1) and not keyed returning object_id").bind(ids).fetch_all(&mut *tx.c).await?;
    if todo.is_empty() { return Ok(()); }
    let (mut ks, mut os) = (vec![], vec![]);
    for (id, x) in l.load(tx, &todo).await? { for (k, _) in l.keys(&x.print) { ks.push(k); os.push(id); } }
    sqlx::query("insert into duplicate_keys (object_type, key, object_id) select $1, * from unnest($2::bigint[], $3::uuid[]) on conflict do nothing").bind(l.r.key).bind(ks).bind(os).execute(&mut *tx.c).await?; Ok(())
}
/// Finds the twins of these records and forgets open pairs that no longer hold.
async fn pairs(tx: &mut Tx, l: &Lens<'_>, ids: &[Uuid], seen: &mut HashMap<Uuid, super::Rec>) -> Result<()> {
    let mine = l.load(tx, ids).await?; let list: Vec<(Option<Uuid>, dedupe::Print)> = mine.iter().map(|(id, x)| (Some(*id), x.print.clone())).collect(); seen.extend(mine);
    let hits = l.find(tx, &list, seen).await?;
    let (mut a, mut b, mut score, mut level, mut why) = (vec![], vec![], vec![], vec![], vec![]); let mut had = std::collections::HashSet::new();
    for ((me, _), hs) in list.iter().zip(hits) { for h in hs {
        let me = me.expect("set above"); let (x, y) = (me.min(h.id), me.max(h.id)); if !had.insert((x, y)) { continue; }
        a.push(x); b.push(y); score.push(i32::from(h.found.score)); level.push(json!(h.found.level).as_str().unwrap_or_default().to_string()); why.push(json!(h.found.reasons));
    } }
    sqlx::query("delete from duplicate_pairs p where p.dismissed_at is null and (p.a = any($1) or p.b = any($1)) and not exists (select 1 from unnest($2::uuid[], $3::uuid[]) n(a, b) where n.a = p.a and n.b = p.b)").bind(ids).bind(&a).bind(&b).execute(&mut *tx.c).await?;
    sqlx::query("insert into duplicate_pairs (object_type, a, b, score, level, reasons) select $1, * from unnest($2::uuid[], $3::uuid[], $4::int[], $5::text[], $6::jsonb[]) on conflict (org_id, a, b) do update set score = excluded.score, level = excluded.level, reasons = excluded.reasons")
        .bind(l.r.key).bind(a).bind(b).bind(score).bind(level).bind(why).execute(&mut *tx.c).await?; Ok(())
}
