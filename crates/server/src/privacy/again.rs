//! Erased stays erased. A backup from before still holds the person, so who was erased is also written down outside the
//! database: ids and keyed hashes, no names and no addresses. After a restore it is gone through before anybody can sign in.
//!
//! One line each: `1 <id of the erasure> <when, unix> <organisation> <keep|drop> u:<account> c:<contact> e:<keyed hash of an address>`.
use super::{erase, map::{K, MAP}, person::{Catalog, Person}};
use crate::{ctx::{App, Tx, Who}, error::Result, platform};
use hmac::{Hmac, Mac};
use serde_json::json;
use sha2::Sha256;
use std::{collections::HashSet, io::Write, path::Path};
use uuid::Uuid;

fn hashed(key: &crate::sealed::Key, email: &str) -> String { let mut m = Hmac::<Sha256>::new_from_slice(key.as_slice()).expect("any length"); m.update(b"erased "); m.update(email.trim().to_lowercase().as_bytes()); hex::encode(m.finalize().into_bytes()) }

fn key() -> crate::sealed::Key { platform::mail::KEY.get().copied().unwrap_or_default() }

/// Part of the erasure itself, so there is never one without its line to come.
pub async fn note(tx: &mut Tx, p: &Person) -> Result<Uuid> {
    let key = key();
    let keys: Vec<String> = p.users.iter().map(|u| format!("u:{u}")).chain(p.contacts.iter().map(|c| format!("c:{c}"))).chain(p.emails.iter().map(|e| format!("e:{}", hashed(&key, e)))).collect();
    Ok(sqlx::query_scalar("insert into erasures (keys) values ($1) returning id").bind(keys).fetch_one(&mut *tx.c).await?)
}
/// The record itself went too, not only what was in it.
pub async fn dropped(tx: &mut Tx, id: Uuid) -> Result<()> { sqlx::query("update erasures set dropped = true where id = $1").bind(id).execute(&mut *tx.c).await?; Ok(()) }

/// Copies what isn't in the list yet. Written first and ticked off afterwards: a line that is there twice counts once.
pub async fn flush(app: &App) -> Result<usize> {
    let mut c = Tx::all_orgs(&app.pool).await?; type Row = (Uuid, i64, Uuid, bool, Vec<String>);
    let rows: Vec<Row> = sqlx::query_as("select id, extract(epoch from at)::bigint, org_id, dropped, keys from erasures where written_at is null order by at limit 1000 for update skip locked").fetch_all(&mut *c).await?;
    if rows.is_empty() { return Ok(0); }
    let text: String = rows.iter().map(|(id, at, org, d, keys)| format!("1 {id} {at} {org} {} {}\n", if *d { "drop" } else { "keep" }, keys.join(" "))).collect();
    let path = app.cfg.erased_list.clone();
    tokio::task::spawn_blocking(move || -> std::io::Result<()> { let p = Path::new(&path); if let Some(d) = p.parent() { std::fs::create_dir_all(d)?; } let mut f = std::fs::OpenOptions::new().create(true).append(true).open(p)?; f.write_all(text.as_bytes())?; f.sync_all() }).await.map_err(anyhow::Error::from)?.map_err(|e| anyhow::anyhow!("{} can't be written: {e}", app.cfg.erased_list))?;
    // From here on the list has them; the database only remembers that it was done.
    let ids: Vec<Uuid> = rows.iter().map(|r| r.0).collect(); sqlx::query("update erasures set written_at = now(), keys = '{}' where id = any($1)").bind(&ids).execute(&mut *c).await?; c.commit().await?; Ok(rows.len())
}

struct Line { id: Uuid, at: i64, org: Uuid, drop: bool, users: Vec<Uuid>, contacts: Vec<Uuid>, hashes: HashSet<String> }
fn read(l: &str) -> Option<Line> {
    let mut w = l.split_whitespace(); if w.next()? != "1" { return None; }
    let mut x = Line { id: w.next()?.parse().ok()?, at: w.next()?.parse().ok()?, org: w.next()?.parse().ok()?, drop: match w.next()? { "drop" => true, "keep" => false, _ => return None }, users: vec![], contacts: vec![], hashes: HashSet::new() };
    for k in w { match k.split_once(':')? { ("u", v) => x.users.push(v.parse().ok()?), ("c", v) => x.contacts.push(v.parse().ok()?), ("e", v) if v.len() == 64 => { x.hashes.insert(v.into()); } _ => return None } }
    Some(x)
}
/// `keystead-server erase-again`: goes through the list after a restore. Any failure ends in an error, so that nothing is started on top of it.
pub async fn run(app: &App) -> anyhow::Result<String> {
    // Several servers may start at once.
    let mut turn = app.pool.begin().await?; sqlx::query("select pg_advisory_xact_lock(7412, 1)").execute(&mut *turn).await?;
    // What the backup itself had not written down yet comes first.
    flush(app).await.map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let path = &app.cfg.erased_list; let text = match tokio::fs::read_to_string(path).await { Ok(t) => t, Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(format!("Nobody to erase again: there is no list at {path}")), Err(e) => anyhow::bail!("{path} can't be read: {e}") };
    let (mut seen, mut again, mut absent) = (HashSet::new(), 0, 0);
    for (n, l) in text.lines().enumerate().filter(|l| !l.1.trim().is_empty()) {
        let x = read(l).ok_or_else(|| anyhow::anyhow!("Line {} of {path} can't be read. Nobody after it was erased again.", n + 1))?;
        if !seen.insert(x.id) { continue; }
        match one(app, &x).await.map_err(|e| anyhow::anyhow!("Erasure {} could not be repeated: {e:?}", x.id))? { Some(true) => again += 1, Some(false) => absent += 1, None => {} }
    }
    Ok(format!("Erased again: {again} {}.{}", if again == 1 { "person" } else { "people" }, if absent > 0 { format!(" {absent} more erased since then {} not in this backup.", if absent == 1 { "is" } else { "are" }) } else { String::new() }))
}
/// `None` when this backup was made after the erasure, false when the person isn't in it.
async fn one(app: &App, x: &Line) -> Result<Option<bool>> {
    let known: bool = { let mut c = Tx::all_orgs(&app.pool).await?; sqlx::query_scalar("select exists(select 1 from erasures where id = $1) or not exists(select 1 from orgs where id = $2)").bind(x.id).bind(x.org).fetch_one(&mut *c).await? };
    if known { return Ok(None); }
    let mut tx = Tx::begin(&app.pool, Who::system(x.org, "system")).await?; let cat = Catalog::load(&mut tx).await?;
    // Addresses are only known by their hash, so every address there is gets hashed.
    let of: Vec<String> = MAP.iter().filter(|t| t.name != "users" && cat.scope(t.name) != "false").flat_map(|t| t.of(&[K::Email, K::Addr]).into_iter().filter(|c| cat.ty(t.name, c) == Some("text")).map(|c| format!("select lower(t.{c}) e from {} t where {} and t.{c} is not null", t.name, cat.scope(t.name)))).collect();
    let all: Vec<String> = sqlx::query_scalar(&format!("select e from ({} union select lower(u.email) from users u where u.id = any($1) or exists (select 1 from memberships m where m.user_id = u.id and m.org_id = cur_org())) x where e like '%@%'", of.join(" union "))).bind(&x.users).fetch_all(&mut *tx.c).await?;
    let emails: Vec<String> = all.into_iter().filter(|e| x.hashes.contains(&hashed(&key(), e))).collect();
    let mut users: Vec<Uuid> = sqlx::query_scalar("select id from users where id = any($1)").bind(&x.users).fetch_all(&mut *tx.c).await?;
    let mut contacts: Vec<Uuid> = sqlx::query_scalar("select id from contacts where id = any($1)").bind(&x.contacts).fetch_all(&mut *tx.c).await?;
    let mut all = vec![];
    for e in emails { if let Ok(p) = Person::by_email(&mut tx, &e).await { for u in p.users { if !users.contains(&u) { users.push(u); } } for c in p.contacts { if !contacts.contains(&c) { contacts.push(c); } } all.extend(p.emails); } }
    // Their records say the address too: the hashes match nothing where the server got another secret key.
    let own: Vec<String> = sqlx::query_scalar("select lower(email) from contacts where id = any($1) and email like '%@%' union select lower(email) from users where id = any($2)").bind(&contacts).bind(&users).fetch_all(&mut *tx.c).await?; all.extend(own); all.sort(); all.dedup();
    let there = !(users.is_empty() && contacts.is_empty() && all.is_empty());
    if there {
        // They could only be erased because they had left, and because nothing held them any more: both hold here too.
        for u in &users { platform::leave::cut(&mut tx, *u, None, &[]).await?; platform::org::remove_everywhere(&mut tx, *u).await?; }
        sqlx::query("update legal_holds set ends_on = org_today() - 1 where deleted_at is null and (ends_on is null or ends_on >= org_today()) and (lower(person_email) = any($1) or object_id = any($2))").bind(&all).bind(&contacts).execute(&mut *tx.c).await?;
        let p = Person::of(&mut tx, all, users, contacts).await?; let r = erase::carry(&mut tx, &p).await?;
        if x.drop { sqlx::query("select set_config('app.privacy', 'on', true)").execute(&mut *tx.c).await?; sqlx::query("delete from contacts where id = any($1)").bind(&p.contacts).execute(&mut *tx.c).await?; }
        platform::audit(&mut tx, "erased", "person", Uuid::new_v4(), "", json!({"again": true, "goes": r.goes, "stays": r.stays})).await?;
    }
    sqlx::query("insert into erasures (id, at, dropped, written_at) values ($1, to_timestamp($2), $3, now())").bind(x.id).bind(x.at as f64).bind(x.drop).execute(&mut *tx.c).await?;
    tx.commit().await?; Ok(Some(there))
}
