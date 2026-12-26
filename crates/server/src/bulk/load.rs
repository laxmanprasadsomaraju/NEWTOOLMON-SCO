//! Writes a file's rows, a couple of thousand per transaction. The row a job has reached is saved in the same transaction
//! as the rows themselves, so after a crash it goes on exactly where it stopped.
//!
//! Most rows take the short way: checked in memory, written in one statement. Rows that do more than exist (a subitem, a
//! dependency, a document) and rows of a statement the database refused go one by one through the same code as a single call.
use super::{Job, read::{self, Raw, Source}};
use crate::{boards::{items, links, model::{Board, Row, uid}}, business::{rates, time}, crud, ctx::{App, Tx, Who}, duplicates, error::{Error, Result, field}, events::{self, Ev}, platform::{self, custom}, wire::{Hints, accept, batch::{Match, To, upsert}, format::plain, memo::{self, Memo}, reading}};
use chrono::{DateTime, Utc};
use keystead_core::{caps::{Access, Module}, columns::{self, ColumnType as T}, registry::Resource};
use serde_json::{Map, Value, json};
use std::{collections::{HashMap, HashSet}, sync::{Arc, atomic::{AtomicU64, Ordering}}, time::Instant};
use uuid::Uuid;

/// Rows per transaction: enough to make its cost disappear, few enough to be repeated at once if it fails.
const CHUNK: usize = 2000;
/// Resources whose rows only have to be there. Everything else sets more in motion and is written one at a time.
const SHORT: &[&str] = &["companies", "contacts", "products", "time_entries"];
const MOST_REJECTS: i64 = 100_000;
type Body = Map<String, Value>;

/// Record, title, when and by whom, for its event.
type Said = (Uuid, String, Option<DateTime<Utc>>, Option<Uuid>);
#[derive(Default)] struct Tally { created: i32, updated: i32, unchanged: i32, rejects: Vec<(i64, Option<String>, String, Value)>, left_out: HashSet<String> }
impl Tally { fn reject(&mut self, r: &New, e: &Error) { let (_, _, message, at) = e.parts(); self.rejects.push((r.no, at, message, r.shown.clone())); } }
/// A row on its way in.
struct New { no: i64, id: Uuid, flat: bool, shown: Value, body: Body, ext: Option<String>, at: Option<DateTime<Utc>>, by: Option<Uuid> }

/// Ids of a job are its seed and the row number, dressed as a version 8 UUID.
pub fn id_of(seed: i64, row: i64) -> Uuid { let hi = (seed as u64 & !0xf000) | 0x8000; let lo = (row as u64 & 0x3fff_ffff_ffff_ffff) | 0x8000_0000_0000_0000; Uuid::from_u64_pair(hi, lo) }

pub async fn run(app: &App, who: Who, job: &Job) -> Result<()> {
    let counter = Arc::new(AtomicU64::new(0));
    let mut rx = read::open(Source { path: super::path(app, job.id), format: job.format.clone(), sheet: job.text("sheet"), nested: job.board_id.is_none(), skip: job.seen as u64, read: counter.clone(), head: Default::default() });
    let memo = Memo::default(); let order = job.text("date_order"); let decimal = job.text("decimal"); let hints = Hints { reading: crate::wire::reading_of(order.as_deref(), decimal.as_deref())?, ..Default::default() };
    let mut seen = job.seen; let mut rows: Vec<Raw> = vec![]; let mut open = true; let mut last: HashMap<String, Uuid> = HashMap::new(); let mut touched: HashSet<String> = HashSet::new();
    while open || !rows.is_empty() {
        while open && rows.len() < CHUNK { match rx.recv().await { Some(b) => rows.extend(b?), None => open = false } }
        // One transaction writes to one table.
        let part = rows.first().map(|r| r.part.clone()); let n = rows.iter().take(CHUNK).take_while(|r| Some(&r.part) == part.as_ref()).count(); if n == 0 { break; }
        let chunk: Vec<Raw> = rows.drain(..n).collect(); let end = chunk.last().map_or(seen, |r| r.no as i64);
        let (target, board) = super::target_of(job, &chunk[0].part)?; touched.insert(target.clone());
        let started = Instant::now();
        let done: Result<bool> = memo::remembering(memo.clone(), async {
            let mut short = true;
            loop {
                let mut tx = begin(app, &who).await?;
                let go: Option<i64> = sqlx::query_scalar("select seen from bulk_jobs where id = $1 and status = 'running' for update").bind(job.id).fetch_optional(&mut *tx.c).await?;
                if go != Some(seen) { return Ok(false); } // cancelled, or another worker took it over
                let mut t = Tally::default();
                match rows_in(&mut tx, job, hints, &target, board, &chunk, &mut last, short, &mut t).await {
                    Ok(()) => {}
                    // One row spoiled the statement. Row by row it is found, and the others get in.
                    Err(Error::Db(e)) if short && !matches!(e, sqlx::Error::Io(_) | sqlx::Error::PoolClosed | sqlx::Error::PoolTimedOut) => { tracing::info!(error = %e, job = %job.id, "rows go one by one"); memo::forget(&memo); short = false; continue; }
                    Err(e) => return Err(e),
                }
                save(&mut tx, job, &t, end, counter.load(Ordering::Relaxed) as i64, started.elapsed().as_secs_f64()).await?;
                tx.commit().await?; return Ok(true);
            }
        }).await;
        if !done? { return Ok(()); }
        seen = end;
    }
    finish(app, who, job, touched).await
}
/// Each step asks again who it is working for: rights taken away, or an agent switched off, stop a load that is on its way.
async fn begin(app: &App, who: &Who) -> Result<Tx> { let who = crate::agents::later::again(app, who).await?; let mut tx = Tx::begin(&app.pool, who).await?; sqlx::query("select set_config('app.quiet', 'on', true)").execute(&mut *tx.c).await?; Ok(tx) }

async fn save(tx: &mut Tx, job: &Job, t: &Tally, seen: i64, read: i64, secs: f64) -> Result<()> {
    if !t.rejects.is_empty() {
        sqlx::query("insert into bulk_rejects (job_id, row_no, field, message, data) select $1, * from unnest($2::bigint[], $3::text[], $4::text[], $5::jsonb[]) on conflict do nothing").bind(job.id).bind(t.rejects.iter().map(|r| r.0).collect::<Vec<_>>()).bind(t.rejects.iter().map(|r| r.1.clone()).collect::<Vec<_>>()).bind(t.rejects.iter().map(|r| r.2.replace('\0', "")).collect::<Vec<_>>()).bind(t.rejects.iter().map(|r| r.3.clone()).collect::<Vec<_>>()).execute(&mut *tx.c).await?;
    }
    let (created, rejected, updated): (i32, i32, i32) = sqlx::query_as("update bulk_jobs set seen = $2, read = least(bytes, greatest(read, $3)), created = created + $4, updated = updated + $5, unchanged = unchanged + $6, rejected = rejected + $7, seconds = seconds + $8 where id = $1 returning created, rejected, updated + unchanged")
        .bind(job.id).bind(seen).bind(read).bind(t.created).bind(t.updated).bind(t.unchanged).bind(t.rejects.len() as i32).bind(secs).fetch_one(&mut *tx.c).await?;
    if !t.left_out.is_empty() { let mut l: Vec<&str> = t.left_out.iter().map(String::as_str).collect(); l.sort(); sqlx::query("update bulk_jobs set message = $2 where id = $1").bind(job.id).bind(format!("Left out, because they are worked out here: {}.", l.join(", "))).execute(&mut *tx.c).await?; }
    // A wrong separator or heading shows in every row. Nobody wants half a million copies of one mistake.
    let stop = if created + updated == 0 && rejected >= 1000 { Some("None of the first 1,000 rows could be taken, so this stopped. The rejected rows say why.") } else if rejected as i64 >= MOST_REJECTS { Some("More than 100,000 rows were rejected, so this stopped. Correct the file and run it again; it goes on after the rows it has seen.") } else { None };
    if let Some(m) = stop { sqlx::query("update bulk_jobs set status = 'failed', message = $2, finished_at = now() where id = $1").bind(job.id).bind(m).execute(&mut *tx.c).await?; }
    Ok(())
}
async fn finish(app: &App, who: Who, job: &Job, touched: HashSet<String>) -> Result<()> {
    let mut tx = Tx::begin(&app.pool, crate::agents::later::again(app, &who).await?).await?;
    let done: Option<(i32, i32, i32)> = sqlx::query_as("update bulk_jobs set status = 'done', finished_at = now(), read = bytes where id = $1 and status = 'running' returning created, updated, rejected").bind(job.id).fetch_optional(&mut *tx.c).await?;
    let Some((created, updated, rejected)) = done else { return Ok(()) };
    let r = crud::resource(&job.target).ok(); let title = job.name.clone().unwrap_or_else(|| r.map_or(job.target.as_str(), |r| r.label).to_string());
    let (kind, object) = match job.board_id { Some(b) => ("board", b), None => ("bulk_job", job.id) };
    events::emit(&mut tx, Ev { verb: "imported", object_type: kind, object_id: object, board_id: job.board_id, title: Some(&title), data: json!({"bulk_job_id": job.id, "target": job.target, "created": created, "updated": updated, "rejected": rejected}) }).await?;
    if let Some(u) = tx.who.user { platform::notify::notify_at(&mut tx, &[u], platform::notify::Notice { kind: "import", title: &format!("{title} is loaded"), body: Some(&format!("{created} new, {updated} changed, {rejected} rejected.")), object_type: "bulk_job", object_id: job.id }, Some("/settings/api")).await?; }
    tx.commit().await?;
    // Otherwise the planner believes the table is as small as it was, until its own housekeeping comes round.
    for t in touched.iter().map(String::as_str).chain(["events", "external_ids"]) { let t = crud::resource(t).map_or(if t == "items" { "items" } else { t }, |r| r.key); if t.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') { sqlx::query(&format!("analyze {t}")).execute(&app.pool).await?; } }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn rows_in(tx: &mut Tx, job: &Job, h: Hints, target: &str, board: Option<Uuid>, rows: &[Raw], last: &mut HashMap<String, Uuid>, short: bool, t: &mut Tally) -> Result<()> {
    let mut to = match board { Some(b) => To::board(tx, b).await?, None => { let r = crud::resource(target)?; crud::may_write(&tx.who, r)?; To::Records(r) } };
    let m = Match { source: job.text("source").unwrap_or_else(|| "api".into()), on: job.list("match_on") };
    let mapping = job.options["mapping"].as_object().cloned().unwrap_or_default(); let history = job.history(&tx.who);
    let mut new = vec![];
    for r in rows {
        let mut n = New { no: r.no as i64, id: id_of(job.seed, r.no as i64), flat: r.flat, shown: r.shown.clone(), body: Body::new(), ext: None, at: None, by: None };
        let mut body = match &r.body { Ok(b) => b.clone(), Err(e) => { t.reject(&n, &Error::Bad(e.clone())); continue; } };
        body.retain(|k, _| !note(k));
        for (from, to) in &mapping { let Some(v) = body.remove(from).or_else(|| nested(&mut body, from)) else { continue }; if let Some(to) = to.as_str().filter(|s| !s.is_empty() && *s != "skip") { match to.strip_prefix("custom.") { Some(k) => { let e = body.entry("custom").or_insert_with(|| json!({})); if e.is_object() { e[k] = v; } } None => { body.insert(to.into(), v); } } } }
        if let Some(e) = body.remove("external_id").or_else(|| body.remove("External id")) { n.ext = Some(plain(&e)).filter(|e| !e.trim().is_empty()); }
        if let To::Records(r) = &to {
            // A list we exported ourselves carries columns that are worked out. They come out right again without being set.
            if job.operation == "create" && body.remove("id").is_some() { t.left_out.insert("id".into()); }
            body.retain(|k, _| match r.field(k) { Some(f) if f.readonly && k != "status" => { t.left_out.insert(k.clone()); false } _ => !matches!(k.as_str(), "deleted_at" | "org_id") });
        }
        match reading(Hints { flat: r.flat, ..h }, past(tx, &mut body, history, h)).await { Ok((at, by)) => { n.at = at; n.by = by; } Err(e) => { t.reject(&n, &e); continue; } }
        n.body = body; new.push(n);
    }
    let new = if job.operation == "create" && m.on.is_empty() && !new.iter().any(|n| n.ext.is_some()) { new } else { reading(h, known(tx, job, &mut to, &m, new, t)).await? };
    let created = match &mut to {
        To::Items(b) => reading(h, items_in(tx, job, b, new, last, short, t)).await?,
        To::Records(r) => { let r = *r; reading(h, records_in(tx, r, new, short, t)).await? }
    };
    let kind = match &to { To::Records(r) => r.singular, To::Items(_) => "item" };
    let ext: Vec<&(Uuid, Option<String>)> = created.iter().filter(|c| c.1.is_some()).collect();
    if !ext.is_empty() {
        sqlx::query("insert into external_ids (source, external_type, external_id, object_type, object_id) select $1, $2, e, $2, i from unnest($3::text[], $4::uuid[]) x(e, i) on conflict (org_id, source, external_type, external_id) do update set object_type = excluded.object_type, object_id = excluded.object_id, job_id = null, alias = false")
            .bind(&m.source).bind(kind).bind(ext.iter().map(|x| x.1.clone().unwrap_or_default()).collect::<Vec<_>>()).bind(ext.iter().map(|x| x.0).collect::<Vec<_>>()).execute(&mut *tx.c).await?;
    }
    t.created += created.len() as i32; Ok(())
}
/// `custom.size` in a mapping means the field inside `custom`.
fn nested(b: &mut Body, k: &str) -> Option<Value> { let (a, c) = k.split_once('.')?; b.get_mut(a)?.as_object_mut()?.remove(c) }

/// When a row was made and by whom, for those who may say so.
async fn past(tx: &mut Tx, b: &mut Body, keep: bool, h: Hints) -> Result<(Option<DateTime<Utc>>, Option<Uuid>)> {
    let (mut at, mut by) = (None, None);
    for k in b.keys().cloned().collect::<Vec<_>>() {
        match accept::norm(&k).as_str() { "createdat" | "createdon" | "created" => at = b.remove(&k), "createdby" | "author" => by = b.remove(&k), _ => {} }
    }
    if !keep { return Ok((None, None)); }
    let at = match at.as_ref().map(plain).filter(|s| !s.trim().is_empty()) { None => None, Some(s) => { let v = match DateTime::parse_from_rfc3339(s.trim()) { Ok(d) => d.to_utc(), Err(_) => { let v = accept::moment(tx, "created_at", &s, h.reading).await?; serde_json::from_value(v).map_err(anyhow::Error::from)? } }; if v > Utc::now() { return field("created_at", "`created_at` lies in the future"); } Some(v) } };
    let by = match by.filter(|v| !v.is_null() && v != "") { None => None, Some(v) => match accept::link(tx, "users", &v, "created_by", None).await? { Some(v) => uid(&v), None => { let u = uid(&v); if let Some(u) = u && !crud::check_ref(tx, "users", u).await? { return field("created_by", "`created_by` is nobody in this organisation"); } u } } };
    Ok((at, by))
}

/// Settles rows that may mean a record already here, and returns the ones that are new.
async fn known(tx: &mut Tx, job: &Job, to: &mut To, m: &Match, rows: Vec<New>, t: &mut Tally) -> Result<Vec<New>> {
    let ids: Vec<Uuid> = rows.iter().filter_map(|r| r.body.get("id").and_then(uid)).collect();
    let exts: Vec<String> = rows.iter().filter_map(|r| r.ext.clone()).collect();
    let kind = match to { To::Records(r) => r.singular, To::Items(_) => "item" };
    let at = if exts.is_empty() { HashMap::new() } else { to.meant(tx, &m.source, &exts).await? };
    let like = if m.on.is_empty() { None } else { Some(to.alike(tx, &m.on, &rows.iter().map(|r| &r.body).collect::<Vec<_>>()).await?) };
    let mut fresh = vec![]; let mut pairs: Vec<(New, Uuid)> = vec![]; let mut keys: HashSet<String> = HashSet::new();
    for (i, mut r) in rows.into_iter().enumerate() {
        let given = r.body.remove("id").filter(|v| !v.is_null() && v != "");
        let hit = match (&given, &r.ext, &like) {
            _ if job.operation == "create" => { if r.ext.as_ref().is_some_and(|e| at.contains_key(e)) { t.reject(&r, &Error::Field { field: "external_id".into(), message: "A record with this external_id is already here. Use the operation upsert to change it".into() }); continue; } Ok(None) }
            (Some(v), _, _) if ids.contains(&uid(v).unwrap_or_default()) => Ok(uid(v)),
            (Some(_), _, _) => Err(Error::Field { field: "id".into(), message: "`id` must be an id".into() }),
            (_, Some(e), _) if at.contains_key(e) => at[e].map(Some).ok_or_else(|| crate::error::not_found(kind)),
            (_, None, None) => Err(Error::Field { field: "external_id".into(), message: "Say which record is meant: with `id`, `external_id`, or fields named in `match_on`".into() }),
            (_, None, Some(_)) if !m.on.iter().any(|f| r.body.iter().chain(r.body.get("cells").and_then(Value::as_object).into_iter().flatten()).any(|(k, v)| accept::same(k, f) && !plain(v).trim().is_empty())) => Err(Error::Field { field: "match_on".into(), message: format!("This row has nothing in {}, by which it should be found", m.on.join(" and ")) }),
            (_, _, Some(l)) => match &l[i] { Ok(x) => Ok(*x), Err(e) => Err(Error::Conflict(e.clone())) },
            _ => Ok(None),
        };
        match hit {
            Err(e) => t.reject(&r, &e), Ok(Some(id)) => pairs.push((r, id)),
            Ok(None) if job.operation == "update" => t.reject(&r, &crate::error::not_found(kind)),
            Ok(None) => {
                // The same record twice within these rows: the second changes what the first makes.
                let key = r.ext.clone().or_else(|| like.as_ref().map(|_| m.on.iter().map(|f| plain(r.body.iter().find(|(k, _)| accept::same(k, f)).map_or(&Value::Null, |x| x.1)).to_lowercase()).collect::<Vec<_>>().join("\u{1}")).filter(|k| !k.trim_matches('\u{1}').is_empty()));
                match key { Some(k) if !keys.insert(k.clone()) => { if job.operation == "create" { t.reject(&r, &Error::Field { field: "external_id".into(), message: "This external_id is in the file twice".into() }); } else if let Some(first) = fresh.iter_mut().find(|f: &&mut New| f.ext.as_ref().is_some_and(|e| *e == k) || f.ext.is_none() && r.ext.is_none() && m.on.iter().map(|x| plain(f.body.iter().find(|(n, _)| accept::same(n, x)).map_or(&Value::Null, |y| y.1)).to_lowercase()).collect::<Vec<_>>().join("\u{1}") == k) { for (k, v) in r.body { first.body.insert(k, v); } t.updated += 1; } } _ => fresh.push(r) }
            }
        }
    }
    if pairs.is_empty() { return Ok(fresh); }
    // Only what this person may open and change is compared; the rest is refused by the write, which reads the same for "not there" and "not yours".
    let now: HashMap<Uuid, Value> = match to {
        To::Items(_) => HashMap::new(),
        To::Records(r) => {
            crud::may_read(&tx.who, r)?; let mut q = sqlx::QueryBuilder::new(format!("select t.id, to_jsonb(t) from {} t where t.deleted_at is null and t.id = any(", r.key)); q.push_bind(pairs.iter().map(|p| p.1).collect::<Vec<_>>()).push(")"); crud::push_visible(&mut q, tx, r);
            q.build_query_as::<(Uuid, Value)>().fetch_all(&mut *tx.c).await?.into_iter().filter(|(_, v)| crud::own_row_rule(tx, r, v).is_ok()).collect()
        }
    };
    let mut changed: HashSet<Uuid> = HashSet::new();
    for (r, id) in pairs {
        // A file sent again mostly says what is already so. Seeing that costs nothing; a write costs a version and an event.
        if !changed.contains(&id) && let Some(old) = now.get(&id) && same(tx, to, r.flat, &r.body, old).await { t.unchanged += 1; continue; }
        let mut v = r.body.clone(); v.insert("id".into(), json!(id)); if let Some(e) = &r.ext { v.insert("external_id".into(), json!(e)); }
        let flat = Hints { flat: r.flat, ..crate::wire::hints() };
        match alone(tx, async |tx: &mut Tx| reading(flat, upsert(tx, to, m, v.into(), true)).await).await? { Ok(_) => { changed.insert(id); t.updated += 1; } Err(e) => t.reject(&r, &e) }
    }
    Ok(fresh)
}
async fn same(tx: &mut Tx, to: &To, flat: bool, body: &Body, old: &Value) -> bool {
    let mut b = body.clone(); let h = Hints { flat, ..crate::wire::hints() };
    match to {
        To::Records(r) => { if reading(h, crud::validate(tx, r, &mut b, false)).await.is_err() || b.keys().any(|k| crud::hides(&tx.who, r, k)) { return false; } b.iter().all(|(k, v)| if k == "custom" { v.as_object().is_some_and(|m| m.iter().all(|(k, v)| alike(v, &old["custom"][k]))) } else { alike(v, &old[k]) }) }
        To::Items(_) => false,
    }
}
fn alike(a: &Value, b: &Value) -> bool {
    if a == b { return true; }
    let n = |v: &Value| crate::business::util::dec(v); if let (Some(x), Some(y)) = (n(a), n(b)) { return x == y; }
    let t = |v: &Value| v.as_str().and_then(|s| DateTime::parse_from_rfc3339(s).ok()); matches!((t(a), t(b)), (Some(x), Some(y)) if x == y)
}
/// One row by itself: what it did is undone if it fails, and the transaction goes on. The outer error is one of ours.
async fn alone<R>(tx: &mut Tx, f: impl AsyncFnOnce(&mut Tx) -> Result<R>) -> Result<Result<R>> {
    sqlx::query("savepoint one").execute(&mut *tx.c).await?; let who = tx.who.clone();
    match f(tx).await {
        Ok(v) => { sqlx::query("release savepoint one").execute(&mut *tx.c).await?; Ok(Ok(v)) }
        Err(e) if e.parts().0.is_server_error() => Err(e),
        Err(e) => { sqlx::query("rollback to savepoint one").execute(&mut *tx.c).await?; tx.who = who; Ok(Err(e)) }
    }
}
fn history_event(id: Uuid, title: &str, at: Option<DateTime<Utc>>, by: Option<Uuid>) -> Said { (id, title.chars().take(500).collect(), at, by) }
/// Every record gets its first line of history, dated when it was made. Marked as dealt with: rules and webhooks are for what happens now.
async fn announce(tx: &mut Tx, job: Option<Uuid>, kind: &str, board: Option<Uuid>, l: Vec<Said>) -> Result<()> {
    if l.is_empty() { return Ok(()); } tx.changes += l.len() as i32;
    sqlx::query("insert into events (verb, object_type, object_id, board_id, title, data, source, actor_id, created_at, processed_at) select 'created', $1, i, $2, t, $3, 'import', coalesce(b, cur_user()), coalesce(a, now()), now() from unnest($4::uuid[], $5::text[], $6::timestamptz[], $7::uuid[]) x(i, t, a, b)")
        .bind(kind).bind(board).bind(json!({"bulk_job_id": job})).bind(l.iter().map(|x| x.0).collect::<Vec<_>>()).bind(l.iter().map(|x| x.1.replace('\0', "")).collect::<Vec<_>>()).bind(l.iter().map(|x| x.2).collect::<Vec<_>>()).bind(l.iter().map(|x| x.3).collect::<Vec<_>>()).execute(&mut *tx.c).await?; Ok(())
}

// ───────────── records ─────────────

/// Whether rules of this organisation make each row look at the ones before it.
async fn plainly(tx: &mut Tx, r: &Resource) -> Result<bool> {
    if !SHORT.contains(&r.key) { return Ok(false); }
    memo::once(|| format!("plain:{}", r.key), async {
        if custom::definitions(tx, r.key).await?.iter().any(|d| d.3["unique"] == true) { return Ok(false); }
        if duplicates::covers(r.key) { let rs = duplicates::rules(tx, r).await?; if rs.enabled && rs.on_create == "block" { return Ok(false); } }
        if r.key == "time_entries" { return Ok(!sqlx::query_scalar::<_, bool>("select exists(select 1 from time_policies where deleted_at is null and coalesce(settings->'max_day_minutes', 'null') <> 'null')").fetch_one(&mut *tx.c).await?); }
        Ok(true)
    }).await
}
async fn records_in(tx: &mut Tx, r: &'static Resource, rows: Vec<New>, short: bool, t: &mut Tally) -> Result<Vec<(Uuid, Option<String>)>> {
    let h = crate::wire::hints(); let mut made = vec![];
    if !(short && plainly(tx, r).await?) {
        for n in rows {
            let body = n.body.clone(); let flat = Hints { flat: n.flat, ..h };
            let done = alone(tx, async |tx: &mut Tx| {
                memo::give_id(n.id); let made = reading(flat, crud::insert(tx, r, body.into())).await; let _ = memo::next_id(); let v = made?;
                if n.at.is_some() || n.by.is_some() { sqlx::query(&format!("update {} set created_at = coalesce($2, created_at), created_by = coalesce($3, created_by) where id = $1", r.key)).bind(uid(&v["id"])).bind(n.at).bind(n.by).execute(&mut *tx.c).await?; }
                sqlx::query("update events set processed_at = now(), created_at = coalesce($2, created_at), actor_id = coalesce($3, actor_id) where object_id = $1 and verb = 'created' and processed_at is null").bind(uid(&v["id"])).bind(n.at).bind(n.by).execute(&mut *tx.c).await?;
                Ok(uid(&v["id"]).unwrap_or_default())
            }).await?;
            match done { Ok(id) => made.push((id, n.ext.clone())), Err(e) => t.reject(&n, &e) }
        }
        return Ok(made);
    }
    let mut ready: Vec<(New, Option<rates::Work>)> = vec![];
    for mut n in rows {
        let mut b = std::mem::take(&mut n.body); let flat = Hints { flat: n.flat, ..h };
        let checked: Result<Option<rates::Work>> = reading(flat, async {
            b.retain(|_, v| !v.is_null()); crud::validate(tx, r, &mut b, true).await?; crud::own_row_rule(tx, r, &Value::Object(b.clone()))?;
            let w = match r.key { "time_entries" => time::check(tx, &mut b, None).await?, "companies" => { crate::business::util::currency(&mut b, "currency")?; None } _ => None };
            custom::before_write(tx, r.key, &b, None).await?; Ok(w)
        }).await;
        n.body = b; match checked { Ok(w) => ready.push((n, w)), Err(e) if e.parts().0.is_server_error() => return Err(e), Err(e) => t.reject(&n, &e) }
    }
    if ready.is_empty() { return Ok(made); }
    let (at, work): (Vec<usize>, Vec<rates::Work>) = { let mut a = vec![]; let mut w = vec![]; for (i, x) in ready.iter_mut().enumerate() { if let Some(k) = x.1.take() { a.push(i); w.push(k); } } (a, w) };
    for (i, (bill, cost)) in at.into_iter().zip(rates::resolve_many(tx, &work).await?) { time::price(&mut ready[i].0.body, bill, cost); }
    let mut events = vec![]; let mut bodies = vec![];
    for (n, _) in ready {
        let title = n.body.get(r.title).map(plain).unwrap_or_default(); events.push(history_event(n.id, &title, n.at, n.by));
        let mut b = n.body; b.insert("id".into(), json!(n.id)); if let Some(a) = n.at { b.insert("created_at".into(), json!(a)); }
        if let Some(u) = n.by { b.insert("created_by".into(), json!(u)); }
        made.push((n.id, n.ext)); bodies.push(b);
    }
    crud::write_many(tx, r, &bodies).await?;
    if duplicates::covers(r.key) { duplicates::scan::key(tx, r, &made.iter().map(|m| m.0).collect::<Vec<_>>()).await?; }
    announce(tx, None, r.singular, None, events).await?;
    Ok(made)
}

// ───────────── items ─────────────

/// Choices, tags and groups the board doesn't have yet, if the caller wants them made.
async fn grow(tx: &mut Tx, b: &mut Board, rows: &[New]) -> Result<()> {
    if !b.can_structure() { return Err(Error::Forbidden("You can't add groups or choices to this board".into())); }
    let value = |n: &New, c: &(String, String)| n.body.iter().find(|(k, _)| **k == c.0 || accept::norm(k) == c.1).map(|x| plain(x.1)).or_else(|| n.body.get("cells").and_then(|m| m.as_object()?.iter().find(|(k, _)| **k == c.0 || accept::norm(k) == c.1).map(|x| plain(x.1)))).filter(|s| !s.trim().is_empty());
    let group = ("group_id".to_string(), "group".to_string()); let mut names: Vec<String> = vec![];
    for g in rows.iter().filter_map(|n| value(n, &group)) { let g = g.trim().to_string(); if Uuid::parse_str(&g).is_err() && !names.iter().any(|n| n.eq_ignore_ascii_case(&g)) { names.push(g); } }
    if !names.is_empty() {
        let made: Vec<(Uuid, String)> = sqlx::query_as("insert into groups (board_id, name, position) select $1, left(n, 200), (select coalesce(max(position), 0) from groups where board_id = $1) + o from unnest($2::text[]) with ordinality x(n, o) where not exists (select 1 from groups g where g.board_id = $1 and g.deleted_at is null and lower(g.name) = lower(n)) returning id, name").bind(b.id).bind(&names).fetch_all(&mut *tx.c).await?;
        for (id, name) in made { memo::put(|| format!("group:{name}"), vec![id]); events::emit(tx, Ev { verb: "created", object_type: "group", object_id: id, board_id: Some(b.id), title: Some(&name), data: json!({}) }).await?; }
    }
    for i in 0..b.cols.len() {
        let c = &b.cols[i]; if !matches!(c.ty, T::Status | T::Dropdown) || !c.visible { continue; }
        let key = (c.key.clone(), accept::norm(&c.name)); let multi = c.ty == T::Dropdown && c.settings["multiple"] == true; let mut l: Vec<String> = vec![];
        for v in rows.iter().filter_map(|n| value(n, &key)) { for v in if multi { keystead_core::infer::list(&v) } else { vec![v] } { if !l.contains(&v) { l.push(v); } } }
        let more = columns::with_labels(&c.settings, &l); if more == c.settings { continue; }
        let more = columns::normalize_settings(c.ty, &more).map_err(|e| Error::Field { field: c.key.clone(), message: e })?;
        sqlx::query("update columns set settings = $2 where id = $1").bind(c.id).bind(&more).execute(&mut *tx.c).await?; b.cols[i].settings = more;
    }
    Ok(())
}

struct Line { n: New, name: String, group: Option<Uuid>, cells: Vec<(String, Value)>, position: Option<f64>, description: Option<Value> }
async fn items_in(tx: &mut Tx, job: &Job, b: &mut Board, rows: Vec<New>, last: &mut HashMap<String, Uuid>, short: bool, t: &mut Tally) -> Result<Vec<(Uuid, Option<String>)>> {
    let h = crate::wire::hints(); let mut made: Vec<(Uuid, Option<String>)> = vec![];
    if job.options["create_missing"] == true { grow(tx, b, &rows).await?; }
    let first = memo::once(|| "first-group".into(), items::first_group(tx, b.id)).await?;
    let (mut lines, mut later): (Vec<Line>, Vec<(New, Option<String>)>) = (vec![], vec![]);
    let waits: Vec<(String, String)> = b.cols.iter().filter(|c| c.ty == T::Dependency || c.ty == T::Relation && (crate::boards::model::ids(&c.settings["board_ids"]).contains(&b.id) || !c.settings["two_way_column_id"].is_null())).map(|c| (c.key.clone(), accept::norm(&c.name))).collect();
    for mut n in rows {
        let parent = n.body.keys().find(|k| matches!(accept::norm(k).as_str(), "parent" | "parentid")).cloned().and_then(|k| n.body.remove(&k)).filter(|v| !v.is_null()).map(|v| plain(&v)).filter(|s| !s.trim().is_empty());
        let says = |m: &Body| m.iter().any(|(k, v)| !v.is_null() && v != "" && waits.iter().any(|w| w.0 == *k || w.1 == accept::norm(k)));
        if parent.is_some() || !short || !waits.is_empty() && (says(&n.body) || n.body.get("cells").and_then(Value::as_object).is_some_and(says)) { later.push((n, parent)); continue; }
        let mut body = std::mem::take(&mut n.body); let flat = Hints { flat: n.flat, ..h };
        let line: Result<Line> = reading(flat, async {
            accept::item(tx, b, &mut body).await?;
            let Some(name) = crate::boards::model::text_of(&body, "name", 2000)? else { return field("name", "Enter a name") };
            let group = match crate::boards::model::id_of(&body, "group_id")?.flatten() { Some(g) => { items::group_in(tx, b.id, g).await?; Some(g) } None => first };
            let given: Body = match body.get("cells") { None | Some(Value::Null) => Body::new(), Some(Value::Object(m)) => m.iter().filter(|(_, v)| !v.is_null()).map(|(k, v)| (k.clone(), v.clone())).collect(), Some(_) => return field("cells", "`cells` must be an object") };
            let mut cells = items::clean(tx, b, false, &given, &Body::new(), None).await?;
            for c in b.scope(false) { if !c.settings["default"].is_null() && !c.ty.readonly() && !cells.iter().any(|x| x.0 == c.key) { cells.push((c.key.clone(), c.settings["default"].clone())); } }
            Ok(Line { name, group, cells, position: crate::boards::model::num_of(&body, "position")?, description: body.get("description").filter(|d| !d.is_null()).cloned(), n: New { body: Body::new(), shown: Value::Null, ext: None, ..n } })
        }).await;
        match line { Ok(mut l) => { l.n.shown = n.shown; l.n.ext = n.ext; lines.push(l); } Err(e) if e.parts().0.is_server_error() => return Err(e), Err(e) => t.reject(&n, &e) }
    }
    lines = unique(tx, b, lines, t).await?;
    if !lines.is_empty() {
        // Numbers and places are taken once for all of them.
        let end: i64 = sqlx::query_scalar("insert into counters (key, value) values ($1, $2) on conflict (org_id, key) do update set value = counters.value + $2 returning value").bind(format!("board:{}", b.id)).bind(lines.len() as i64).fetch_one(&mut *tx.c).await?;
        let mut seq = end - lines.len() as i64; let mut groups: Vec<Uuid> = lines.iter().filter_map(|l| l.group).collect(); groups.sort(); groups.dedup();
        let mut place: HashMap<Option<Uuid>, f64> = sqlx::query_as::<_, (Option<Uuid>, f64)>("select g, coalesce((select max(position) from items where board_id = $1 and group_id = g and parent_id is null), 0) from unnest($2::uuid[]) g").bind(b.id).bind(&groups).fetch_all(&mut *tx.c).await?.into_iter().collect();
        let mut out = vec![]; let mut linked = vec![]; let mut events = vec![]; last.clear();
        for l in lines {
            seq += 1; let p = place.entry(l.group).or_insert(0.0); let position = l.position.unwrap_or_else(|| { *p += 1.0; *p }); if position > *p { *p = position; }
            if l.cells.iter().any(|(k, _)| b.col(false, k).is_some_and(|c| links::linked(c.ty))) { linked.push((l.n.id, l.cells.clone())); }
            events.push(history_event(l.n.id, &l.name, l.n.at, l.n.by)); last.insert(l.name.to_lowercase(), l.n.id); made.push((l.n.id, l.n.ext));
            out.push(json!({"id": l.n.id, "board_id": b.id, "group_id": l.group, "name": l.name, "seq": seq, "cells": l.cells.into_iter().collect::<Body>(), "position": position, "description": l.description, "created_at": l.n.at, "created_by": l.n.by}));
        }
        sqlx::query("insert into items (id, board_id, group_id, name, seq, cells, position, description, created_at, created_by, updated_by) select p.id, p.board_id, p.group_id, p.name, p.seq, p.cells, p.position, p.description, coalesce(p.created_at, now()), coalesce(p.created_by, cur_user()), cur_user() from jsonb_populate_recordset(null::items, $1) p").bind(Value::from(out)).execute(&mut *tx.c).await?;
        for (id, cells) in linked { for (k, v) in &cells { if let Some(c) = b.col(false, k).filter(|c| links::linked(c.ty)).cloned() { links::write(tx, &c, id, v).await?; } } }
        announce(tx, Some(job.id), "item", Some(b.id), events).await?;
    }
    for (n, parent) in later {
        let mut body = n.body.clone(); let flat = Hints { flat: n.flat, ..h };
        // Our own files put subitems straight under their parent, so the last item of that name is the one.
        if let Some(p) = parent { body.insert("parent_id".into(), last.get(&p.trim().to_lowercase()).map_or(json!(p), |i| json!(i))); }
        let done = alone(tx, async |tx: &mut Tx| {
            memo::give_id(n.id); let row = reading(flat, items::insert(tx, b, body.into())).await; let _ = memo::next_id(); let row: Row = row?;
            if n.at.is_some() || n.by.is_some() { sqlx::query("update items set created_at = coalesce($2, created_at), created_by = coalesce($3, created_by) where id = $1").bind(row.id).bind(n.at).bind(n.by).execute(&mut *tx.c).await?; }
            sqlx::query("update events set processed_at = now(), created_at = coalesce($2, created_at), actor_id = coalesce($3, actor_id) where object_id = $1 and processed_at is null").bind(row.id).bind(n.at).bind(n.by).execute(&mut *tx.c).await?; Ok(row)
        }).await?;
        match done { Ok(r) => { last.insert(r.name.to_lowercase(), r.id); made.push((r.id, n.ext.clone())); } Err(e) => t.reject(&n, &e) }
    }
    Ok(made)
}
/// Values that may be there once: against the board and among these rows.
async fn unique(tx: &mut Tx, b: &Board, mut lines: Vec<Line>, t: &mut Tally) -> Result<Vec<Line>> {
    for c in b.scope(false).filter(|c| c.uniq) {
        sqlx::query("select pg_advisory_xact_lock(hashtextextended($1::text, 0))").bind(c.id).execute(&mut *tx.c).await?;
        let of = |l: &Line| l.cells.iter().find(|x| x.0 == c.key).map(|x| x.1.clone()).filter(|v| !v.is_null());
        let vals: Vec<Value> = lines.iter().filter_map(of).collect(); if vals.is_empty() { continue; }
        let taken: Vec<Value> = sqlx::query_scalar("select t.cells->$2 from items t where t.board_id = $1 and t.deleted_at is null and t.parent_id is null and t.cells->$2 = any($3)").bind(b.id).bind(&c.key).bind(&vals).fetch_all(&mut *tx.c).await?;
        let mut had: HashSet<String> = taken.iter().map(Value::to_string).collect(); let mut keep = vec![];
        for l in lines { match of(&l) { Some(v) if !had.insert(v.to_string()) => t.reject(&l.n, &Error::Field { field: c.key.clone(), message: format!("{} must be unique; another item already uses “{}”", c.name, plain(&v)) }), _ => keep.push(l) } }
        lines = keep;
    }
    Ok(lines)
}

// ───────────── undoing ─────────────

/// Removes what a job made, a few thousand at a time. What it changed stays changed. `true` when there is nothing left to do.
pub async fn undo(app: &App, who: &Who, job: &Job) -> Result<bool> {
    let mut tx = begin(app, who).await?; let mut left = 0; let mut kept = 0i64;
    if sqlx::query_scalar::<_, String>("select status from bulk_jobs where id = $1 for update").bind(job.id).fetch_one(&mut *tx.c).await? != "undoing" { return Ok(true); }
    let targets: Vec<&'static Resource> = match job.board_id { Some(_) => vec![], None if job.target == "all" => { let mut l: Vec<_> = keystead_core::registry::REGISTRY.iter().filter(|r| r.key != "import_jobs" && r.key != "bulk_jobs").collect(); l.sort_by_key(|r| std::cmp::Reverse(super::order(r.key))); l } None => vec![crud::resource(&job.target)?] };
    let (from, to) = (id_of(job.seed, 0), id_of(job.seed, i64::MAX));
    if let Some(b) = job.board_id {
        let gone: Vec<Uuid> = sqlx::query_scalar("update items set deleted_at = now() where id in (select id from items where id between $1 and $2 and board_id = $3 and deleted_at is null limit 5000) returning id").bind(from).bind(to).bind(b).fetch_all(&mut *tx.c).await?; left += gone.len(); tx.changes += gone.len() as i32;
    }
    for r in targets {
        if left > 0 { break; }
        if SHORT.contains(&r.key) {
            // Invoiced time stays: a document stands on it.
            let but = if r.key == "time_entries" { " and status not in ('invoiced', 'approved')" } else { "" };
            left += sqlx::query(&format!("update {0} set deleted_at = now() where id in (select id from {0} where id between $1 and $2 and deleted_at is null{but} limit 5000)", r.key)).bind(from).bind(to).execute(&mut *tx.c).await?.rows_affected() as usize; tx.changes += left as i32;
        } else {
            let after: Uuid = job.options["undone_to"].as_str().and_then(|s| s.parse().ok()).unwrap_or(from);
            let ids: Vec<Uuid> = sqlx::query_scalar(&format!("select id from {} where id > $1 and id <= $2 and deleted_at is null order by id limit 200", r.key)).bind(after).bind(to).fetch_all(&mut *tx.c).await?;
            for id in &ids { if alone(&mut tx, async |tx: &mut Tx| crud::delete(tx, r, *id).await).await?.is_err() { kept += 1; } }
            if let Some(l) = ids.last() { left += ids.len(); sqlx::query("update bulk_jobs set options = options || jsonb_build_object('undone_to', $2::text, 'kept', coalesce((options->>'kept')::int, 0) + $3) where id = $1").bind(job.id).bind(l.to_string()).bind(kept).execute(&mut *tx.c).await?; }
        }
    }
    if left == 0 {
        let kept = job.options["kept"].as_i64().unwrap_or(0) + kept;
        sqlx::query("update bulk_jobs set status = 'undone', finished_at = now(), message = $2 where id = $1").bind(job.id).bind((kept > 0).then(|| format!("{kept} stay, because something else depends on them."))).execute(&mut *tx.c).await?;
        sqlx::query("select set_config('app.quiet', '', true)").execute(&mut *tx.c).await?;
        let (kind, object) = match job.board_id { Some(b) => ("board", b), None => ("bulk_job", job.id) };
        events::emit(&mut tx, Ev { verb: "import_undone", object_type: kind, object_id: object, board_id: job.board_id, title: job.name.as_deref(), data: json!({"bulk_job_id": job.id, "target": job.target}) }).await?;
    } else { sqlx::query("update bulk_jobs set updated_at = now() where id = $1").bind(job.id).execute(&mut *tx.c).await?; }
    tx.commit().await?; Ok(left == 0)
}

/// What a list of rejected rows adds to them. They come back corrected with these still beside them.
pub fn note(k: &str) -> bool { matches!(k, "_row" | "_field" | "_error" | "_labels") }
/// Refuses a file whose columns nobody knows before any row is read. Returns what each column goes to.
pub async fn headings(tx: &mut Tx, job: &Job, target: &str, first: &Raw) -> Result<Vec<Value>> {
    let Ok(body) = &first.body else { return Ok(vec![]) }; let mapping = job.options["mapping"].as_object().cloned().unwrap_or_default(); let mut out = vec![];
    if let Some(b) = job.board_id {
        let b = Board::load(tx, b).await?;
        for k in body.keys().filter(|k| !note(k)) {
            let to = match mapping.get(k).and_then(Value::as_str) { Some(m) => m.to_string(), None => { let mut one = Body::from_iter([(k.clone(), Value::Null)]); let past = matches!(accept::norm(k).as_str(), "createdat" | "createdon" | "created" | "createdby" | "author" | "externalid"); if past { k.clone() } else { reading(Hints { flat: true, ..Default::default() }, accept::item(tx, &b, &mut one)).await?; one.get("cells").and_then(|c| c.as_object()?.keys().next().cloned()).or_else(|| one.keys().next().cloned()).unwrap_or_default() } } };
            out.push(json!({"column": k, "field": to}));
        }
        return Ok(out);
    }
    let r = crud::resource(target)?; let defs = custom::definitions(tx, r.key).await?;
    for k in body.keys().filter(|k| *k != "custom" && !note(k)) {
        if let Some(m) = mapping.get(k) { out.push(json!({"column": k, "field": m})); continue; }
        if matches!(accept::norm(k).as_str(), "createdat" | "createdon" | "created" | "createdby" | "author" | "externalid" | "id" | "updatedat" | "deletedat" | "orgid" | "labels") { out.push(json!({"column": k, "field": accept::norm(k)})); continue; }
        let own: Vec<String> = defs.iter().filter(|d| accept::same(&d.0, k) || accept::norm(&d.1) == accept::norm(k)).map(|d| format!("custom.{}", d.0)).collect();
        match accept::known(r, k)[..] {
            [f] => out.push(json!({"column": k, "field": f})), [] if own.len() == 1 => out.push(json!({"column": k, "field": own[0]})),
            [] if own.is_empty() => return field(k, format!("{} have no field “{k}”. Name the one it is in `mapping`, or map it to \"skip\". They have {}", r.label, r.fields.iter().filter(|f| !f.readonly && !crud::hides(&tx.who, r, f.name)).map(|f| f.name).chain(defs.iter().map(|d| d.1.as_str())).collect::<Vec<_>>().join(", "))),
            ref many => return field(k, format!("“{k}” could be {}. Choose one in `mapping`", many.iter().map(|m| m.to_string()).chain(own).collect::<Vec<_>>().join(" or "))),
        }
    }
    Ok(out)
}
pub fn may(who: &Who, job_target: &str) -> Result<()> { if job_target == "all" { return who.admin(); }
if job_target == "items" { return who.need(Module::Work, Access::Write); } crud::may_write(who, crud::resource(job_target)?) }
#[cfg(test)]
mod tests {
    #[test] fn ids_count_up_from_the_seed() { let a = super::id_of(-7, 1); assert_eq!((a.get_version_num(), a.get_variant()), (8, uuid::Variant::RFC4122)); assert!(super::id_of(5, 9) < super::id_of(5, 10) && super::id_of(5, 0) < a.max(super::id_of(5, 1))); }
}
