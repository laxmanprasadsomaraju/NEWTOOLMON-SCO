//! User-defined object types, link types and links: what may be declared and what may be connected.
use super::{graph::{Kind, resolve, visible}, metrics::slug, ontology::table, props, sync};
use crate::{business::util::*, ctx::Tx, error::{Error, Result, field}};
use serde_json::Value;
use uuid::Uuid;

/// A user type and everything it inherits from, nearest first.
pub async fn ancestry(tx: &mut Tx, key: &str) -> Result<Vec<String>> { Ok(sqlx::query_scalar("with recursive up(key, parent, n) as (select key, parent_key, 0 from object_types where key = $1 and deleted_at is null union all select o.key, o.parent_key, n + 1 from up join object_types o on o.key = up.parent and o.deleted_at is null where n < 50) select key from up order by n").bind(key).fetch_all(&mut *tx.c).await?) }

pub async fn object_type(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    if changes(b, old, "key") {
        let k = text(b, "key").unwrap_or_default().to_string();
        if !slug(&k) { return field("key", "Use lower-case letters, digits and underscores"); }
        if table(&k).is_some() { return field("key", format!("`{k}` is a built-in type")); }
        if let Some(o) = old { type_unused(tx, o).await?; }
    }
    if b.get("properties").is_some_and(|p| !p.is_null()) {
        let Some(given) = b["properties"].as_array().filter(|p| p.len() <= 400) else { return field("properties", "Send a list of at most 400 properties") }; let was = old.map(|o| sync::list(&o["properties"])).unwrap_or_default(); let mut out: Vec<Value> = vec![];
        for p in given { let had = was.iter().find(|o| o["key"] == p["key"]).and_then(|o| props::normalize(o, None).ok()); let p = props::normalize(p, had.as_ref()).map_err(|m| Error::Field { field: "properties".into(), message: m })?; if out.iter().any(|o| o["key"] == p["key"]) { return field("properties", format!("Two properties have the key `{}`", props::s(&p, "key"))); } out.push(p); }
        b.insert("properties".into(), out.into());
    }
    if changes(b, old, "parent_key") && let Some(p) = text(b, "parent_key").filter(|p| !p.is_empty()).map(str::to_string) {
        let own = after(b, old, "key").as_str().unwrap_or_default().to_string();
        if table(&p).is_none() { let up = ancestry(tx, &p).await?; if up.is_empty() { return field("parent_key", "Choose an existing type"); }
            if p == own || up.contains(&own) { return field("parent_key", "A type can't be its own parent"); } }
    }
    Ok(())
}
pub async fn type_unused(tx: &mut Tx, old: &Value) -> Result<()> {
    let used: bool = sqlx::query_scalar("select exists (select 1 from link_types where (from_type = $1 or to_type = $1) and deleted_at is null) or exists (select 1 from object_types where parent_key = $1 and deleted_at is null) or exists (select 1 from boards where object_type_id = $2 and deleted_at is null)").bind(old["key"].as_str()).bind(id(&old["id"])).fetch_one(&mut *tx.c).await?;
    if used { Err(Error::Conflict("Boards, links or other types still use this type".into())) } else { Ok(()) }
}

pub async fn link_type(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    if changes(b, old, "key") && !text(b, "key").is_some_and(slug) { return field("key", "Use lower-case letters, digits and underscores"); }
    for k in ["from_type", "to_type"] { if changes(b, old, k) && resolve(tx, text(b, k).unwrap_or_default()).await?.is_none() { return field(k, "Choose an existing type"); } }
    if let Some(o) = old && ["key", "from_type", "to_type", "cardinality"].iter().any(|k| changes(b, old, k)) { link_type_unused(tx, o).await?; }
    Ok(())
}
pub async fn link_type_unused(tx: &mut Tx, old: &Value) -> Result<()> {
    let used: bool = sqlx::query_scalar("select exists (select 1 from links where type_key = $1 and deleted_at is null)").bind(old["key"].as_str()).fetch_one(&mut *tx.c).await?;
    if used { Err(Error::Conflict("Links of this type exist. Remove them first.".into())) } else { Ok(()) }
}

pub fn link(b: &Body, old: Option<&Value>) -> Result<()> {
    match ["type_key", "from_type", "from_id", "to_type", "to_id"].iter().find(|k| old.is_some() && changes(b, old, k)) { Some(k) => field(k, "A link can't be redirected. Delete it and create another."), None => Ok(()) }
}
/// Runs after the row exists, so creating and restoring are held to the same rules.
pub async fn check(tx: &mut Tx, link: Uuid) -> Result<()> {
    let (key, from_type, from, to_type, to, column): (String, String, Uuid, String, Uuid, Option<Uuid>) = sqlx::query_as("select type_key, from_type, from_id, to_type, to_id, column_id from links where id = $1").bind(link).fetch_one(&mut *tx.c).await?;
    if column.is_some() { return Ok(()); } // owned by a board column, which has its own rules
    // Serialises writers of one type; otherwise two could each see room for one more.
    sqlx::query("select pg_advisory_xact_lock(hashtextextended($1, 43))").bind(format!("{}{key}", tx.who.org)).execute(&mut *tx.c).await?;
    let lt: Option<(String, String, String)> = sqlx::query_as("select from_type, to_type, cardinality from link_types where key = $1 and deleted_at is null").bind(&key).fetch_optional(&mut *tx.c).await?;
    let Some((want_from, want_to, cardinality)) = lt else { return field("type_key", format!("There is no link type `{key}`")) };
    for (side, given, want, id) in [("from", &from_type, &want_from, from), ("to", &to_type, &want_to, to)] {
        let kind = resolve(tx, given).await?;
        let fits = given == want || (matches!(kind, Some(Kind::Custom(_))) && ancestry(tx, given).await?.contains(want)) || (matches!(kind, Some(Kind::Table(t)) if table(want) == Some(t)));
        let Some(kind) = kind.filter(|_| fits) else { return field(&format!("{side}_type"), format!("`{key}` links {want_from} to {want_to}")) };
        if visible(tx, &kind, &[id]).await?.is_empty() { return field(&format!("{side}_id"), "That record doesn't exist or you can't open it"); }
    }
    let count = async |tx: &mut Tx, col: &str, id: Uuid| -> Result<i64> { Ok(sqlx::query_scalar(&format!("select count(*) from links where type_key = $1 and {col} = $2 and deleted_at is null")).bind(&key).bind(id).fetch_one(&mut *tx.c).await?) };
    if matches!(cardinality.as_str(), "one_one" | "many_one") && count(tx, "from_id", from).await? > 1 { return Err(Error::Conflict(format!("This {from_type} already has a `{key}` link"))); }
    if matches!(cardinality.as_str(), "one_one" | "one_many") && count(tx, "to_id", to).await? > 1 { return Err(Error::Conflict(format!("This {to_type} already has a `{key}` link"))); }
    Ok(())
}
