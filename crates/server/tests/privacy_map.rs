//! The map of personal data covers the whole database.
mod common; mod kit;
use common::boot;
use keystead_server::privacy::map::{K, MAP, NOTHING, Rows, STANDARD};
use kit::*;

#[tokio::test]
async fn every_table_says_where_personal_data_can_be() {
    let t = boot().await; let mut x = tx(&t).await;
    // Text, JSON, lists, and anything that points at a member or a contact.
    let cols: Vec<(String, String, String)> = sqlx::query_as("select c.relname::text, a.attname::text, t.typname::text from pg_class c join pg_attribute a on a.attrelid = c.oid and a.attnum > 0 and not a.attisdropped join pg_type t on t.oid = a.atttypid
        where c.relnamespace = 'core'::regnamespace and c.relkind in ('r','p') and c.relname <> '_sqlx_migrations' and (t.typname in ('text','varchar','bpchar','jsonb','json','_text','_uuid','inet','bytea','tsvector')
          or exists (select 1 from pg_constraint k where k.conrelid = c.oid and k.contype = 'f' and k.confrelid in ('core.users'::regclass, 'core.contacts'::regclass) and a.attnum = any(k.conkey))) order by 1, a.attnum").fetch_all(&mut *x.c).await.unwrap();
    let mut wrong = vec![];
    for (table, col, ty) in &cols {
        if NOTHING.contains(&table.as_str()) || STANDARD.iter().any(|s| s.0 == col) { continue; }
        let Some(m) = MAP.iter().find(|m| m.name == table) else { wrong.push(format!("{table} isn't declared (column {col})")); continue };
        match m.cols.iter().find(|c| c.0 == col) { None => wrong.push(format!("{table}.{col} ({ty}) isn't declared")), Some((_, K::Nothing)) if ty == "uuid" || ty == "_uuid" => wrong.push(format!("{table}.{col} points at people")), _ => {} }
    }
    let all: Vec<(String, String)> = sqlx::query_as("select table_name::text, column_name::text from information_schema.columns where table_schema = 'core'").fetch_all(&mut *x.c).await.unwrap();
    for m in MAP.iter() {
        for (c, _) in &m.cols { if !all.iter().any(|x| x.0 == m.name && x.1 == *c) { wrong.push(format!("{}.{c} is declared but doesn't exist", m.name)); } }
        if NOTHING.contains(&m.name) { wrong.push(format!("{} is in both lists", m.name)); }
        if matches!(m.rows, Rows::Delete | Rows::Clear(_)) && m.of(&[K::Email, K::Who, K::About]).is_empty() { wrong.push(format!("{} has no column that says whose row it is", m.name)); }
    }
    // Every table without row security needs a reason.
    let shared: Vec<String> = sqlx::query_scalar("select relname::text from pg_class where relnamespace = 'core'::regnamespace and relkind = 'r' and not relrowsecurity order by 1").fetch_all(&mut *x.c).await.unwrap();
    for s in shared { if !["_sqlx_migrations", "users", "orgs", "memberships", "sessions", "api_tokens", "invites", "password_resets", "file_orphans", "exchange_rates", "server_runs"].contains(&s.as_str()) { wrong.push(format!("{s} has no row security")); } }
    assert!(wrong.is_empty(), "Declare these in crates/server/src/privacy/map.rs:\n{}", wrong.join("\n"));
}
