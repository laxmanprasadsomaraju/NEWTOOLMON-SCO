//! What happened to an agreement, as a chain: each entry's hash covers the entry and the hash before it, so any later
//! change, removal or reordering shows. The table refuses updates and deletes on its own (0006).
//!
//! Personal values are stored next to the chain, which covers only their salted hashes. Erasing one drops value and salt
//! together (a bare hash of an email address can be guessed) and leaves the chain intact.
use crate::{ctx::Tx, error::Result};
use chrono::{DateTime, SecondsFormat, SubsecRound, Utc};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub fn sha(bytes: &[u8]) -> String { hex::encode(Sha256::digest(bytes)) }
/// JSON with sorted keys and no spaces: Postgres reorders object keys, so the text itself can't be hashed.
pub fn canonical(v: &Value) -> String {
    match v {
        Value::Object(m) => { let mut k: Vec<&String> = m.keys().collect(); k.sort(); format!("{{{}}}", k.iter().map(|k| format!("{}:{}", Value::from(k.as_str()), canonical(&m[k.as_str()]))).collect::<Vec<_>>().join(",")) }
        Value::Array(a) => format!("[{}]", a.iter().map(canonical).collect::<Vec<_>>().join(",")),
        v => v.to_string(),
    }
}
pub fn hash_json(v: &Value) -> String { sha(canonical(v).as_bytes()) }
/// What Postgres will give back for this value, so a hash taken now still matches after storage.
pub async fn stored(tx: &mut Tx, v: &Value) -> Result<Value> { Ok(sqlx::query_scalar("select $1::jsonb").bind(v).fetch_one(&mut *tx.c).await?) }

const GENESIS: &str = "0000000000000000000000000000000000000000000000000000000000000000";
fn salted(salt: &str, value: &str) -> String { sha(format!("{salt}\0{value}").as_bytes()) }

#[derive(Default)]
pub struct Entry<'a> { pub kind: &'a str, pub recipient: Option<Uuid>, pub data: Value, /** Names, addresses and free text about a person. */ pub personal: &'a [(&'a str, Option<&'a str>)] }

#[derive(sqlx::FromRow)]
struct Row { seq: i32, kind: String, at: DateTime<Utc>, recipient_id: Option<Uuid>, actor_id: Option<Uuid>, data: Value, personal: Value, prev_hash: String, hash: String }
impl Row {
    fn digest(&self, agreement: Uuid) -> String {
        let hashes: Map<String, Value> = self.personal.as_object().into_iter().flatten().map(|(k, v)| (k.clone(), v["hash"].clone())).collect();
        hash_json(&json!({"agreement": agreement, "seq": self.seq, "kind": self.kind, "at": self.at.to_rfc3339_opts(SecondsFormat::Micros, true), "recipient": self.recipient_id, "actor": self.actor_id, "data": self.data, "personal": hashes, "prev": self.prev_hash}))
    }
}

/// Adds an entry. The agreement row is locked first, so entries can't collide.
pub async fn append(tx: &mut Tx, agreement: Uuid, e: Entry<'_>) -> Result<String> {
    let (seq, head): (i32, Option<String>) = sqlx::query_as("select evidence_seq, evidence_head from agreements where id = $1 for update").bind(agreement).fetch_one(&mut *tx.c).await?;
    let mut personal = Map::new();
    for (k, v) in e.personal { if let Some(v) = v.filter(|v| !v.is_empty()) { let v = v.replace('\0', ""); let salt = hex::encode(rand::random::<[u8; 16]>()); personal.insert((*k).into(), json!({"hash": salted(&salt, &v), "salt": salt, "value": v})); } }
    let data = if e.data.is_null() { json!({}) } else { e.data };
    let mut row = Row { seq: seq + 1, kind: e.kind.into(), at: Utc::now().trunc_subsecs(6), recipient_id: e.recipient, actor_id: tx.who.user, data: stored(tx, &data).await?, personal: Value::Object(personal), prev_hash: head.unwrap_or_else(|| GENESIS.into()), hash: String::new() };
    row.hash = row.digest(agreement);
    sqlx::query("insert into agreement_events (agreement_id, seq, kind, at, recipient_id, actor_id, data, personal, prev_hash, hash) values ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)")
        .bind(agreement).bind(row.seq).bind(&row.kind).bind(row.at).bind(row.recipient_id).bind(row.actor_id).bind(&row.data).bind(&row.personal).bind(&row.prev_hash).bind(&row.hash).execute(&mut *tx.c).await?;
    sqlx::query("update agreements set evidence_seq = $2, evidence_head = $3 where id = $1").bind(agreement).bind(row.seq).bind(&row.hash).execute(&mut *tx.c).await?;
    Ok(row.hash)
}

pub struct Chain { pub broken_at: Option<i32>, pub head: Option<String>, pub count: i32 }
/// Recomputes the chain. `broken_at` is the first entry that doesn't fit, or the one that should exist and doesn't.
pub async fn check(tx: &mut Tx, agreement: Uuid) -> Result<Chain> {
    let (count, head): (i32, Option<String>) = sqlx::query_as("select evidence_seq, evidence_head from agreements where id = $1").bind(agreement).fetch_one(&mut *tx.c).await?;
    let rows: Vec<Row> = sqlx::query_as("select seq, kind, at, recipient_id, actor_id, data, personal, prev_hash, hash from agreement_events where agreement_id = $1 order by seq").bind(agreement).fetch_all(&mut *tx.c).await?;
    let mut prev = GENESIS.to_string(); let mut n = 0;
    for r in &rows {
        let values_ok = r.personal.as_object().into_iter().flatten().all(|(_, p)| match (p["salt"].as_str(), p["value"].as_str()) { (Some(s), Some(v)) => p["hash"] == salted(s, v), (None, None) => p["hash"].is_string(), _ => false });
        n += 1;
        if r.seq != n || r.prev_hash != prev || r.hash != r.digest(agreement) || !values_ok { return Ok(Chain { broken_at: Some(n), head, count }); }
        prev = r.hash.clone();
    }
    // The end can be cut off without disturbing what is left; the agreement remembers how far it got.
    let cut = n != count || (count > 0 && head.as_deref() != Some(&prev));
    Ok(Chain { broken_at: cut.then_some(n + 1), head, count })
}

/// Entries for people: personal values unpacked, erased ones null.
pub async fn list(tx: &mut Tx, agreement: Uuid) -> Result<Vec<Value>> {
    Ok(sqlx::query_scalar("select jsonb_build_object('id', e.id, 'seq', e.seq, 'at', e.at, 'kind', e.kind, 'recipient_id', e.recipient_id, 'recipient_name', r.name, 'actor_id', e.actor_id, 'actor_name', u.name, 'data', e.data, 'hash', e.hash, 'prev_hash', e.prev_hash,
            'auth', e.data->'auth', 'erased', exists (select 1 from jsonb_each(e.personal) p where p.value->>'value' is null)) || coalesce((select jsonb_object_agg(case p.key when 'agent' then 'user_agent' else p.key end, p.value->'value') from jsonb_each(e.personal) p), '{}')
        from agreement_events e left join agreement_recipients r on r.id = e.recipient_id left join users u on u.id = e.actor_id where e.agreement_id = $1 order by e.seq").bind(agreement).fetch_all(&mut *tx.c).await?)
}

/// Forgets what evidence says about one recipient: names, addresses, IP, device, free text. Hashes and the chain stay.
pub async fn erase(tx: &mut Tx, recipient: Uuid) -> Result<u64> {
    Ok(sqlx::query("update agreement_events set personal = (select jsonb_object_agg(key, jsonb_build_object('hash', value->'hash', 'salt', null, 'value', null)) from jsonb_each(personal)) where recipient_id = $1 and personal <> '{}'").bind(recipient).execute(&mut *tx.c).await?.rows_affected())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn canonical_ignores_key_order() {
        assert_eq!(canonical(&json!({"b": 1, "a": {"d": [1, "x\""], "c": null}})), r#"{"a":{"c":null,"d":[1,"x\""]},"b":1}"#);
        assert_eq!(hash_json(&json!({"a": 1, "b": 2})), hash_json(&json!({"b": 2, "a": 1})));
    }
}
