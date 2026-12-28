//! The event spine. Every mutation writes one row in the same transaction; activity feeds, realtime,
//! automations and webhooks all read from it, so nothing can change without them knowing.
use crate::{ctx::Tx, error::Result};
use serde_json::{Map, Value, json};
use uuid::Uuid;

pub struct Ev<'a> { pub verb: &'a str, pub object_type: &'a str, pub object_id: Uuid, pub board_id: Option<Uuid>, pub title: Option<&'a str>, pub data: Value }

pub async fn emit(tx: &mut Tx, mut e: Ev<'_>) -> Result<i64> {
    crate::agents::check_event(tx, e.verb, e.object_type)?;
    if let (Some(v), Some(d)) = (&tx.via, e.data.as_object_mut()) { d.insert("in".into(), v.clone()); }
    Ok(sqlx::query_scalar("insert into events (verb, object_type, object_id, board_id, title, data, source, depth) values ($1,$2,$3,$4,$5,$6,$7,$8) returning id")
        .bind(e.verb).bind(e.object_type).bind(e.object_id).bind(e.board_id).bind(e.title).bind(e.data).bind(tx.who.source).bind(tx.who.depth)
        .fetch_one(&mut *tx.c).await?)
}

/// `{"field": {"from": .., "to": ..}}` for every top-level key that differs.
pub fn diff(old: &Value, new: &Value) -> Value {
    let mut out = Map::new();
    if let (Some(o), Some(n)) = (old.as_object(), new.as_object()) {
        for (k, v) in n { if k != "updated_at" && !k.starts_with('_') && o.get(k) != Some(v) { out.insert(k.clone(), json!({"from": o.get(k), "to": v})); } }
    }
    Value::Object(out)
}
