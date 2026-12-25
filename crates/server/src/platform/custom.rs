//! Custom fields: the definitions, and checking values against them.
use crate::{crud, ctx::Tx, error::{Result, field}};
use keystead_core::registry;
use serde_json::{Map, Value};
use uuid::Uuid;

const TYPES: &[&str] = &["text", "number", "date", "checkbox", "select", "multi_select", "url", "email", "user", "lookup"];

pub fn check_definition(body: &Map<String, Value>, old: Option<&Value>) -> Result<()> {
    let get = |k: &str| body.get(k).or_else(|| old.map(|o| &o[k])).cloned().unwrap_or(Value::Null);
    if registry::get(get("resource").as_str().unwrap_or("")).is_none() { return field("resource", "Unknown resource"); }
    if !get("key").as_str().is_some_and(|k| (1..=60).contains(&k.len()) && k.starts_with(|c: char| c.is_ascii_lowercase()) && k.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')) { return field("key", "Use lowercase letters, digits and underscores"); }
    let ty = get("type");
    if !ty.as_str().is_some_and(|t| TYPES.contains(&t)) { return field("type", format!("`type` must be one of {}", TYPES.join(", "))); }
    if let Some(o) = old && (o["resource"] != get("resource") || o["key"] != get("key") || o["type"] != ty) { return field("type", "Resource, key and type are fixed once a field exists: its values depend on them"); }
    if matches!(ty.as_str(), Some("select" | "multi_select")) && options(&get("settings")).is_empty() { return field("settings", "Add at least one option"); }
    Ok(())
}
/// Options are plain strings or `{id,label,color?}`; the id is what gets stored.
fn options(settings: &Value) -> Vec<String> { settings["options"].as_array().into_iter().flatten().filter_map(|o| o.as_str().or_else(|| o["id"].as_str())).map(str::to_string).collect() }

pub type Def = (String, String, String, Value, bool);
pub async fn definitions(tx: &mut Tx, resource: &str) -> Result<Vec<Def>> {
    crate::wire::memo::once(|| format!("custom:{resource}"), async { Ok(sqlx::query_as("select key, name, type, settings, required from custom_fields where resource = $1 and deleted_at is null").bind(resource).fetch_all(&mut *tx.c).await?) }).await
}

pub async fn validate(tx: &mut Tx, resource: &str, v: &mut Value) -> Result<()> {
    let Some(m) = v.as_object_mut() else { return field("custom", "Custom fields must be an object") };
    if m.is_empty() { return Ok(()); }
    let defs = definitions(tx, resource).await?;
    // A record sent back as it was read carries its lookups; nobody can set those.
    m.retain(|k, _| !defs.iter().any(|d| &d.0 == k && d.2 == "lookup"));
    for (k, v) in m.iter() {
        let at = format!("custom.{k}");
        let Some((_, name, ty, settings, required)) = defs.iter().find(|d| &d.0 == k) else { return field(&at, format!("There is no custom field `{k}`")) };
        if v.is_null() { if *required { return field(&at, format!("{name} is required")); } continue; }
        let s = v.as_str();
        let is_option = |v: &Value| v.as_str().is_some_and(|s| options(settings).iter().any(|o| o == s));
        let (ok, must) = match ty.as_str() {
            "text" => (s.is_some_and(|s| s.len() <= 10_000), "must be text"),
            "number" => (v.is_number(), "must be a number"),
            "date" => (s.is_some_and(|s| s.parse::<chrono::NaiveDate>().is_ok()), "must be a date (YYYY-MM-DD)"),
            "checkbox" => (v.is_boolean(), "must be true or false"),
            "select" => (is_option(v), "must be one of its options"),
            "multi_select" => (v.as_array().is_some_and(|a| a.iter().all(is_option)), "must be a list of its options"),
            "url" => (s.is_some_and(|s| s.len() <= 2000 && (s.starts_with("https://") || s.starts_with("http://"))), "must be a web address"),
            "email" => (s.is_some_and(crate::auth::valid_email), "must be an email address"),
            "user" => (match s.and_then(|s| s.parse::<Uuid>().ok()) { Some(u) => crud::check_ref(tx, "users", u).await?, None => false }, "must be a member"),
            _ => (true, ""),
        };
        if !ok { return field(&at, format!("{name} {must}")); }
        if *required && (s == Some("") || v.as_array().is_some_and(|a| a.is_empty())) { return field(&at, format!("{name} is required")); }
    }
    Ok(())
}

/// Rules that need the whole row: required fields missing on create, and values that must be unique.
pub async fn before_write(tx: &mut Tx, resource: &str, body: &Map<String, Value>, old: Option<&Value>) -> Result<()> {
    if old.is_some() && !body.contains_key("custom") { return Ok(()); }
    let custom = body.get("custom").cloned().unwrap_or_default();
    for (key, name, ty, settings, required) in definitions(tx, resource).await? {
        let v = &custom[&key]; if ty == "lookup" { continue; }
        if v.is_null() { if required && old.is_none() { return field(&format!("custom.{key}"), format!("{name} is required")); } continue; }
        if settings["unique"] != true { continue; }
        // The lock closes the gap between looking and writing.
        sqlx::query("select pg_advisory_xact_lock(hashtextextended($1, 0))").bind(format!("{}:{resource}:{key}", tx.who.org)).execute(&mut *tx.c).await?;
        let me = old.and_then(|o| o["id"].as_str()).and_then(|s| s.parse::<Uuid>().ok());
        let taken: bool = sqlx::query_scalar(&format!("select exists(select 1 from {resource} where custom->$1 = $2 and deleted_at is null and id is distinct from $3)")).bind(&key).bind(v).bind(me).fetch_one(&mut *tx.c).await?;
        if taken { return field(&format!("custom.{key}"), format!("Another record already has this {name}")); }
    }
    Ok(())
}
