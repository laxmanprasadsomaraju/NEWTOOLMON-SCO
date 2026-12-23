//! The content admin keeps its own copy of members' names and addresses, in the schema `payload` of the same database.
//! It is filled when somebody signs in there, and the schema is absent when the web app has never run.
use super::{erase::{Goes, Report}, person::Person};
use crate::{ctx::Tx, error::Result};
use serde_json::{Value, json};

const LABEL: &str = "Content admin accounts";
const THEIRS: &str = "from payload.users where org_id = cur_org()::text and (core_id = any($1) or lower(email) = any($2))";

async fn there(tx: &mut Tx) -> Result<bool> { Ok(sqlx::query_scalar("select to_regclass('payload.users') is not null").fetch_one(&mut *tx.c).await?) }
fn ids(p: &Person) -> Vec<String> { p.users.iter().map(ToString::to_string).collect() }

pub async fn find(tx: &mut Tx, p: &Person) -> Result<Option<Value>> {
    let rows = export(tx, p).await?;
    Ok((!rows.is_empty()).then(|| json!({"table": "payload.users", "label": LABEL, "about": rows.len(), "linked": 0, "mentions": 0, "sample": []})))
}
async fn export(tx: &mut Tx, p: &Person) -> Result<Vec<Value>> {
    if !there(tx).await? { return Ok(vec![]); }
    Ok(sqlx::query_scalar(&format!("select jsonb_build_object('email', email, 'name', name, 'role', role, 'created_at', created_at) {THEIRS}")).bind(ids(p)).bind(&p.emails).fetch_all(&mut *tx.c).await?)
}
pub async fn section(tx: &mut Tx, p: &Person) -> Result<Option<Value>> { let rows = export(tx, p).await?; Ok((!rows.is_empty()).then(|| json!({"about": LABEL, "limited": false, "rows": rows}))) }
pub async fn erase(tx: &mut Tx, p: &Person, out: &mut Report) -> Result<()> {
    if !there(tx).await? { return Ok(()); }
    let n = sqlx::query(&format!("delete {THEIRS}")).bind(ids(p)).bind(&p.emails).execute(&mut *tx.c).await?.rows_affected();
    if n > 0 { out.goes.push(Goes { what: LABEL, how: "deleted", count: n }); }
    Ok(())
}
