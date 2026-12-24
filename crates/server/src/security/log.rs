//! The security log: who signed in, who changed what about access, what left the building. Every entry carries a keyed hash
//! over itself and the one before, so one that was changed or taken out shows. What is about people lies outside the chain,
//! which only covers its hash; erasing somebody empties it and the chain still holds.
use super::note;
use crate::{boards::export::{quote, safe}, ctx::{App, Ctx, Tx}, egress::{self, Req}, error::{Result, bad}, platform::{self, limits::Client}, sealed};
use axum::{Json, Router, extract::Query, http::header, response::{IntoResponse, Response}, routing::get};
use chrono::{DateTime, Utc};
use hmac::{Hmac, Mac};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::sync::OnceLock;
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/org/audit-log", get(list)).route("/org/audit-log/export", get(export)).route("/org/audit-log/verify", get(verify_h)) }

/// Made from the server's secret, so whoever can only write to the database can't make up a chain that fits.
pub static KEY: OnceLock<[u8; 32]> = OnceLock::new();
pub fn key(secret: &[u8]) -> [u8; 32] { mac(secret, b"keystead security log v1") }
fn mac(key: &[u8], data: &[u8]) -> [u8; 32] { let mut m = Hmac::<Sha256>::new_from_slice(key).expect("any length works"); m.update(data); m.finalize().into_bytes().into() }

/// One entry on its way in.
#[derive(Debug, Clone)]
pub struct Line { pub action: String, pub object_type: String, pub object_id: Option<Uuid>, pub actor: Option<Uuid>, pub source: String, pub ok: bool, detail: Map<String, Value> }
impl Line {
    pub fn new(action: &str, object_type: &str, id: Option<Uuid>) -> Self { let mut detail = Map::new(); note(&mut detail, None); Self { action: action.into(), object_type: object_type.into(), object_id: id, actor: None, source: "system".into(), ok: true, detail } }
    pub fn data(mut self, title: &str, data: Value) -> Self { if !title.is_empty() { self.detail.insert("title".into(), title.into()); }
        if data.as_object().is_some_and(|o| !o.is_empty()) { self.detail.insert("data".into(), data); } self }
}
/// Adds an entry to a transaction. It is chained on when that commits, and never appears if it doesn't.
pub fn add(tx: &mut Tx, action: &str, object_type: &str, id: Option<Uuid>, title: &str, data: Value) {
    let l = Line { actor: tx.who.user, source: tx.who.source.into(), ..Line::new(action, object_type, id) }.data(title, data); tx.log.push(l);
}
/// A sign-in, or something else that has no transaction of its own. `user` did it, or it was tried in their name.
pub async fn one(app: &App, org: Uuid, user: Option<Uuid>, client: &Client, action: &str, ok: bool, data: Value) -> Result<()> {
    let mut l = Line { actor: user, source: "user".into(), ok, ..Line::new(action, "session", user) }.data("", data); note(&mut l.detail, Some(client));
    let mut c = Tx::all_orgs(&app.pool).await?; write(&mut c, org, l).await?; Ok(c.commit().await?)
}

/// What the chain covers directly. Ids of people are covered through the detail, so they can be erased with it.
struct Sealed<'a> { org: Uuid, seq: i64, at: DateTime<Utc>, source: &'a str, action: &'a str, object_type: &'a str, ok: bool, detail_hash: &'a str, prev: &'a str }
impl Sealed<'_> {
    fn hash(&self) -> String { let s = self; hex::encode(mac(KEY.get().map_or(&[], |k| k.as_slice()), json!([s.org, s.seq, s.at.timestamp_micros(), s.source, s.action, s.object_type, s.ok, s.detail_hash, s.prev]).to_string().as_bytes())) }
}
fn digest(detail: &str) -> String { hex::encode(Sha256::digest(detail.as_bytes())) }

/// Call it last in a transaction: everyone in the organisation queues for the end of the chain.
pub async fn write(c: &mut sqlx::PgConnection, org: Uuid, l: Line) -> Result<()> {
    sqlx::query("insert into security_log_heads (org_id) values ($1) on conflict do nothing").bind(org).execute(&mut *c).await?;
    let (seq, prev): (i64, String) = sqlx::query_as("select seq, hash from security_log_heads where org_id = $1 for update").bind(org).fetch_one(&mut *c).await?;
    // Postgres keeps microseconds; hash what will be read back.
    let at = DateTime::from_timestamp_micros(Utc::now().timestamp_micros()).unwrap_or_default(); let seq = seq + 1;
    // Without salt, a short detail could be guessed from its hash after it was erased.
    let mut d = l.detail; d.insert("actor_id".into(), json!(l.actor)); d.insert("object_id".into(), json!(l.object_id)); d.insert("salt".into(), hex::encode(rand::random::<[u8; 16]>()).into()); let detail = Value::Object(d).to_string(); let detail_hash = digest(&detail);
    let hash = Sealed { org, seq, at, source: &l.source, action: &l.action, object_type: &l.object_type, ok: l.ok, detail_hash: &detail_hash, prev: &prev }.hash();
    sqlx::query("insert into security_log (org_id, seq, at, actor_id, source, action, object_type, object_id, ok, detail, detail_hash, prev_hash, hash) values ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)")
        .bind(org).bind(seq).bind(at).bind(l.actor).bind(&l.source).bind(&l.action).bind(&l.object_type).bind(l.object_id).bind(l.ok).bind(detail).bind(detail_hash).bind(prev).bind(&hash).execute(&mut *c).await?;
    sqlx::query("update security_log_heads set seq = $2, hash = $3 where org_id = $1").bind(org).bind(seq).bind(hash).execute(&mut *c).await?;
    Ok(())
}

// ── reading ──
#[derive(Deserialize)] struct Q { action: Option<String>, object_type: Option<String>, actor_id: Option<Uuid>, ok: Option<bool>, from: Option<DateTime<Utc>>, to: Option<DateTime<Utc>>, q: Option<String>, before: Option<i64>, limit: Option<i64>, format: Option<String> }
/// Admins learn that something happened to a private object, not what it is called or what was in it.
async fn rows(tx: &mut Tx, q: &Q, limit: i64) -> Result<Vec<Value>> {
    let mut rows: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', l.seq, 'at', l.at, 'actor_id', l.actor_id, 'actor_name', u.name, 'actor_email', u.email, 'source', l.source, 'action', l.action, 'object_type', l.object_type, 'object_id', l.object_id, 'ok', l.ok, 'erased', l.detail is null, 'title', l.detail::jsonb->>'title', 'data', coalesce(l.detail::jsonb->'data', '{}'), 'ip', l.detail::jsonb->>'ip', 'agent', l.detail::jsonb->>'agent', 'token', l.detail::jsonb->>'token')
        from security_log l left join users u on u.id = l.actor_id where ($1::text is null or l.action = $1) and ($2::text is null or l.object_type = $2) and ($3::uuid is null or l.actor_id = $3) and ($4::boolean is null or l.ok = $4) and ($5::timestamptz is null or l.at >= $5) and ($6::timestamptz is null or l.at < $6)
        and ($7::text is null or l.detail::jsonb->>'ip' = $7 or strpos(lower(u.name || ' ' || u.email), lower($7)) > 0 or strpos(lower(l.detail::jsonb->>'title'), lower($7)) > 0 and l.object_type in ('member','invite','api_token','org','domain','team','directory_group','access_bundle','sso_connection','webhook')) and ($8::bigint is null or l.seq < $8) order by l.seq desc limit $9")
        .bind(&q.action).bind(&q.object_type).bind(q.actor_id).bind(q.ok).bind(q.from).bind(q.to).bind(q.q.as_deref().map(str::trim).filter(|s| !s.is_empty())).bind(q.before).bind(limit).fetch_all(&mut *tx.c).await?;
    let mut seen = std::collections::HashMap::new();
    for r in &mut rows {
        let (kind, Some(id)) = (r["object_type"].as_str().unwrap_or("").to_string(), r["object_id"].as_str().and_then(|s| s.parse::<Uuid>().ok())) else { continue };
        let ok = match seen.get(&(kind.clone(), id)) { Some(v) => *v, None => { let v = platform::visible_in_history(tx, &kind, id).await?; seen.insert((kind, id), v); v } };
        if !ok { r["title"] = Value::Null; r["data"] = json!({}); r["redacted"] = true.into(); }
    }
    Ok(rows)
}
async fn list(ctx: Ctx, Query(q): Query<Q>) -> Result<Json<Value>> {
    ctx.who.admin()?; let mut tx = ctx.tx().await?;
    let data = rows(&mut tx, &q, q.limit.unwrap_or(100).clamp(1, 500)).await?;
    let actions: Vec<String> = sqlx::query_scalar("select distinct action from security_log order by 1 limit 200").fetch_all(&mut *tx.c).await?;
    Ok(Json(json!({"data": data, "actions": actions})))
}
async fn export(ctx: Ctx, Query(q): Query<Q>) -> Result<Response> {
    ctx.who.admin()?; let mut tx = ctx.tx().await?;
    // The newest 50,000 that match. For more, narrow the dates.
    let data = rows(&mut tx, &q, 50_000).await?;
    let format = q.format.as_deref().unwrap_or("csv");
    add(&mut tx, "exported", "security_log", None, "", json!({"format": format, "entries": data.len()})); tx.commit().await?;
    let file = |ext: &str| (header::CONTENT_DISPOSITION, format!("attachment; filename=\"security-log.{ext}\""));
    match format {
        "json" => Ok(([file("json")], Json(json!({"exported_at": Utc::now(), "entries": data}))).into_response()),
        "csv" => {
            const COLS: [&str; 14] = ["id", "at", "actor_name", "actor_email", "actor_id", "source", "action", "object_type", "object_id", "title", "ok", "ip", "token", "data"];
            let mut out = COLS.join(",") + "\r\n";
            for r in &data { out += &COLS.map(|c| match &r[c] { Value::Null => String::new(), Value::String(s) => quote(&safe(s)), v => quote(&v.to_string()) }).join(","); out += "\r\n"; }
            Ok(([(header::CONTENT_TYPE, "text/csv; charset=utf-8".to_string()), file("csv")], out).into_response())
        }
        _ => bad("`format` must be csv or json"),
    }
}

type Row = (i64, DateTime<Utc>, Option<Uuid>, String, String, String, Option<Uuid>, bool, Option<String>, String, String, String);
/// Walks the whole chain. The first entry that doesn't fit is where somebody interfered.
pub async fn verify(tx: &mut Tx) -> Result<Value> {
    let org = tx.who.org;
    let head: Option<(i64, String, i64, String)> = sqlx::query_as("select seq, hash, first_seq, first_hash from security_log_heads for share").fetch_optional(&mut *tx.c).await?;
    let Some((last, tip, mut seq, mut prev)) = head else { return Ok(json!({"ok": true, "entries": 0})) };
    let first = seq; let mut erased = 0;
    let broken = |at: i64, why: &str| Ok(json!({"ok": false, "broken_at": at, "reason": why}));
    loop {
        let batch: Vec<Row> = sqlx::query_as("select seq, at, actor_id, source, action, object_type, object_id, ok, detail, detail_hash, prev_hash, hash from security_log where seq > $1 order by seq limit 2000").bind(seq).fetch_all(&mut *tx.c).await?;
        if batch.is_empty() { break; }
        for (n, at, actor, source, action, object_type, object_id, ok, detail, detail_hash, before, hash) in batch {
            if n != seq + 1 { return broken(seq + 1, "missing"); }
            if before != prev || (Sealed { org, seq: n, at, source: &source, action: &action, object_type: &object_type, ok, detail_hash: &detail_hash, prev: &prev }).hash() != hash { return broken(n, "changed"); }
            match detail {
                None => erased += 1,
                Some(d) => { let v: Value = serde_json::from_str(&d).unwrap_or_default(); if digest(&d) != detail_hash || v["actor_id"] != json!(actor) || v["object_id"] != json!(object_id) { return broken(n, "changed"); } }
            }
            seq = n; prev = hash;
        }
    }
    if seq != last || prev != tip { return broken(seq + 1, "missing"); }
    Ok(json!({"ok": true, "entries": seq - first, "from": first + 1, "to": seq, "erased": erased}))
}
async fn verify_h(ctx: Ctx) -> Result<Json<Value>> { ctx.who.admin()?; let mut tx = ctx.tx().await?; Ok(Json(verify(&mut tx).await?)) }

/// Takes what identifies erased people out of old entries. The chain stays whole, and says how many entries that was.
pub async fn erase(tx: &mut Tx, users: &[Uuid], ids: &[Uuid], emails: &[String]) -> Result<u64> {
    let ids: Vec<Uuid> = users.iter().chain(ids).copied().collect(); let words: Vec<String> = emails.iter().map(|e| e.to_lowercase()).chain(ids.iter().map(Uuid::to_string)).collect();
    Ok(sqlx::query("update security_log set detail = null, actor_id = case when actor_id = any($1) then null else actor_id end, object_id = case when object_id = any($1) then null else object_id end where detail is not null and (actor_id = any($1) or object_id = any($1) or exists (select 1 from unnest($2::text[]) w where strpos(lower(detail), w) > 0))").bind(&ids).bind(&words).execute(&mut *tx.c).await?.rows_affected())
}

// ── jobs ──
/// Removes what an organisation no longer wants to keep, moving the start of the chain along.
pub async fn prune(app: &App) -> Result<()> {
    let mut c = Tx::all_orgs(&app.pool).await?;
    // Nothing goes before the outside copy has it.
    let due: Vec<(Uuid, i64)> = sqlx::query_as("select l.org_id, max(l.seq) from security_log l join org_security s on s.org_id = l.org_id where l.at < now() - make_interval(days => s.log_keep_days) and (s.log_url is null or l.seq <= s.log_sent) group by l.org_id").fetch_all(&mut *c).await?;
    c.commit().await?;
    for (org, upto) in due {
        let mut c = Tx::all_orgs(&app.pool).await?;
        let n = sqlx::query("update security_log_heads h set first_seq = l.seq, first_hash = l.hash from (select seq, hash from security_log where org_id = $1 and seq = $2) l where h.org_id = $1 and h.first_seq < l.seq").bind(org).bind(upto).execute(&mut *c).await?.rows_affected();
        if n == 1 {
            sqlx::query("select set_config('app.erase', 'on', true)").execute(&mut *c).await?;
            let gone = sqlx::query("delete from security_log where org_id = $1 and seq <= $2").bind(org).bind(upto).execute(&mut *c).await?.rows_affected();
            write(&mut c, org, Line::new("pruned", "security_log", None).data("", json!({"entries": gone, "up_to": upto}))).await?;
        }
        c.commit().await?;
    }
    Ok(())
}

/// Sends new entries to the address the organisation gave, in order, each at least once.
pub async fn stream(app: &App) -> Result<()> {
    loop {
        let mut c = Tx::all_orgs(&app.pool).await?;
        // A lease, as for webhooks: if this process dies, another picks it up.
        let due: Option<(Uuid, String, String, i64)> = sqlx::query_as("update org_security set log_next_at = now() + interval '2 minutes' where org_id = (select s.org_id from org_security s join security_log_heads h on h.org_id = s.org_id where s.log_url is not null and s.log_next_at <= now() and h.seq > s.log_sent limit 1 for update of s skip locked) returning org_id, log_url, log_secret, log_sent").fetch_optional(&mut *c).await?;
        let Some((org, url, secret, sent)) = due else { return Ok(()) };
        let entries: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', seq, 'at', at, 'actor_id', actor_id, 'source', source, 'action', action, 'object_type', object_type, 'object_id', object_id, 'ok', ok, 'detail', detail::jsonb - 'salt', 'hash', hash, 'previous_hash', prev_hash) from security_log where org_id = $1 and seq > $2 order by seq limit 200").bind(org).bind(sent).fetch_all(&mut *c).await?;
        c.commit().await?;
        let last = entries.last().and_then(|e| e["id"].as_i64());
        let outcome = match last { None => Ok(()), Some(_) => send(app, &url, &secret, &json!({"type": "security_log", "org_id": org, "entries": entries})).await };
        let mut c = Tx::all_orgs(&app.pool).await?;
        // Only while the address is still the one that was called.
        match outcome {
            Ok(()) => sqlx::query("update org_security set log_sent = greatest(log_sent, coalesce($2, log_sent)), log_next_at = now(), log_failures = 0, log_error = null where org_id = $1 and log_secret = $3").bind(org).bind(last).bind(&secret).execute(&mut *c).await?,
            Err(e) => sqlx::query("update org_security set log_failures = log_failures + 1, log_error = $2, log_next_at = now() + make_interval(secs => least(3600, 15 * power(2, least(log_failures, 8)))) where org_id = $1 and log_secret = $3").bind(org).bind(e).bind(&secret).execute(&mut *c).await?,
        };
        c.commit().await?;
        if last.is_none() { return Ok(()); }
    }
}
async fn send(app: &App, url: &str, secret: &str, body: &Value) -> std::result::Result<(), String> {
    let mut r = Req::new(reqwest::Method::POST, url).json(body);
    let sig = sealed::open(app, secret).and_then(|s| crate::automation::webhooks::sign(&s, Utc::now().timestamp(), r.body.as_deref().unwrap_or_default())).map_err(|e| e.to_string())?;
    r = r.header("x-keystead-signature", sig);
    match egress::send(app, r).await { Ok(r) if (200..300).contains(&r.status) => Ok(()), Ok(r) => Err(format!("Answered {}", r.status)), Err(e) => Err(e.parts().2) }
}
