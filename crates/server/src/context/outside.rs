//! Systems the company uses besides this one, their tables and fields, and how they belong to what is here. Described only:
//! nothing is read from them, nothing connects to them and no secret is kept, so there is never a figure from them.
use super::catalogue::{Catalogue, Choice, Field, Link, List, Pair, System, Table, personal_name};
use crate::{ctx::{App, Ctx, Tx}, error::{Error, Result, field, not_found}, insight::fields::humanise};
use axum::{Json, Router, extract::{Path, Query}, http::StatusCode, routing::{get, patch, post}};
use keystead_core::caps::{Access, Module};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new().route("/context/systems", get(list_h).post(add_system_h)).route("/context/systems/{key}", patch(change_system_h).delete(remove_system_h))
        .route("/context/outside", post(add_table_h)).route("/context/outside/{ref}", patch(change_table_h).delete(remove_table_h))
        .route("/context/links", post(add_link_h)).route("/context/links/{id}", patch(change_link_h).delete(remove_link_h))
}
pub const NOTICE: &str = "Described only. There is no live data from it here: say so, and never give figures from it.";
/// `(key, words, the nearest type of ours)`.
pub const TYPES: &[(&str, &str, &str)] = &[("text", "Text", "text"), ("long", "Long text", "long"), ("number", "Number", "num"), ("whole", "Whole number", "int"), ("money", "Amount of money", "money"), ("percent", "Percent", "pct"), ("date", "Date", "date"), ("datetime", "Date and time", "datetime"), ("yes_no", "Yes or no", "bool"), ("choice", "Choice", "enum"), ("labels", "Labels", "tags"), ("reference", "Reference", "uuid"), ("file", "File", "file"), ("other", "Details", "json"), ("figure", "Figure", "num")];
pub const KINDS: &[&str] = &["finance", "crm", "hr", "payroll", "projects", "support", "marketing", "shop", "stock", "files", "warehouse", "own", "other"];
const FIELDS: usize = 500; const TABLES: i64 = 2000; const SYSTEMS: i64 = 200; const LINKS: i64 = 5000;

/// What another tool calls a type, as one of ours.
pub fn kind_of(t: &str) -> &'static str {
    let t = t.trim().to_lowercase(); if let Some(k) = TYPES.iter().find(|k| k.0 == t || k.1.to_lowercase() == t) { return k.0; } let has = |l: &[&str]| l.iter().any(|x| t.contains(x));
    if has(&["array", "list", "set<", "tags"]) { "labels" } else if has(&["timestamp", "datetime"]) { "datetime" } else if has(&["date"]) { "date" } else if has(&["bool", "bit"]) { "yes_no" } else if has(&["money", "currency"]) { "money" } else if has(&["percent"]) { "percent" } else if has(&["decimal", "numeric", "double", "float", "real", "number"]) { "number" } else if has(&["int", "long", "serial"]) { "whole" } else if has(&["enum"]) { "choice" } else if has(&["uuid", "guid"]) { "reference" } else if has(&["json", "struct", "map", "object", "variant"]) { "other" } else if has(&["binary", "blob", "bytes"]) { "file" } else { "text" }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)] #[serde(deny_unknown_fields)]
pub struct Out {
    #[serde(default)] pub key: String, #[serde(default)] pub name: String, #[serde(default, rename = "type")] pub ty: String, #[serde(default, skip_serializing_if = "Option::is_none")] pub meaning: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")] pub choices: Vec<Pick>, #[serde(default, skip_serializing_if = "Option::is_none")] pub unit: Option<String>, /** A figure: how the other system works it out. */ #[serde(default, skip_serializing_if = "Option::is_none")] pub definition: Option<String>,
    #[serde(default, skip_serializing_if = "no")] pub required: bool, #[serde(default, skip_serializing_if = "no")] pub unique: bool, #[serde(default, skip_serializing_if = "Option::is_none")] pub personal: Option<bool>,
}
fn no(b: &bool) -> bool { !*b }
#[derive(Clone, Debug, Default, Serialize, Deserialize)] pub struct Pick { pub value: String, #[serde(default)] pub label: String }

/// Lays them into the catalogue. What a reader may not see is as if it weren't there.
pub async fn load(tx: &mut Tx, c: &mut Catalogue) -> Result<()> {
    type Sys = (Uuid, String, String, String, Option<String>, Option<String>, bool, String);
    let systems: Vec<Sys> = sqlx::query_as("select id, key, name, kind, link, description, restricted, origin from context_systems where deleted_at is null and ($1 or not restricted) order by lower(name)").bind(c.writes).fetch_all(&mut *tx.c).await?; if systems.is_empty() { return Ok(()); }
    type Tab = (Uuid, Uuid, String, String, Option<String>, Option<String>, Value, String, chrono::DateTime<chrono::Utc>);
    let ids: Vec<Uuid> = systems.iter().map(|s| s.0).collect(); let tables: Vec<Tab> = sqlx::query_as("select id, system_id, key, name, item_name, description, fields, origin, updated_at from context_tables where deleted_at is null and system_id = any($1) order by lower(name)").bind(&ids).fetch_all(&mut *tx.c).await?;
    let from = |o: &str| match o { "import" => "import", "agent" => "agent", _ => "people" };
    for (id, key, name, kind, link, about, restricted, origin) in &systems { c.systems.push(System { at: format!("system:{key}"), key: key.clone(), name: name.clone(), kind: kind.clone(), link: link.clone(), about: about.clone(), about_from: about.as_ref().map(|_| from(origin)), restricted: *restricted, tables: tables.iter().filter(|t| t.1 == *id).count(), id: *id, origin: from(origin), ..Default::default() }); }
    for (id, system, key, name, row, about, fields, origin, changed) in tables {
        let Some(s) = systems.iter().find(|s| s.0 == system) else { continue }; let at = format!("outside:{}:{key}", s.1); let l: Vec<Out> = serde_json::from_value(fields).unwrap_or_default();
        let fields = l.into_iter().map(|f| { let t = TYPES.iter().find(|t| t.0 == f.ty).unwrap_or(&TYPES[0]); let figure = t.0 == "figure"; Field { at: format!("{at}.{}", f.key), personal: f.personal.unwrap_or_else(|| personal_name(&f.name) || personal_name(&f.key)), key: f.key, name: f.name, ty: t.1.into(), raw: t.2.into(), stored: Some(t.0), meaning_from: f.meaning.as_ref().map(|_| from(&origin)), meaning: f.meaning, choices: f.choices.into_iter().map(|c| Choice { label: if c.label.is_empty() { c.value.clone() } else { c.label }, value: c.value, ..Default::default() }).collect(), unit: f.unit, worked_out: f.definition, level: figure.then_some("totals"), required: f.required, unique: f.unique, readonly: true, ..Default::default() } }).collect();
        c.tables.push(Table { at: at.clone(), kind: "outside", row: row.unwrap_or_else(|| name.clone()), name, about_from: about.as_ref().map(|_| from(&origin)), about, place: Some(s.2.clone()), system: Some(format!("system:{}", s.1)), notice: Some(NOTICE), url: format!("/context?ref={at}"), changed_at: Some(changed), fields, can_edit: c.writes, id: Some(id), origin: Some(from(&origin)), ..Default::default() });
    }
    type L = (Uuid, String, String, String, bool, String, Value, Option<String>, String); let links: Vec<L> = sqlx::query_as("select id, from_ref, to_ref, name, same, cardinality, pairs, description, origin from context_links where deleted_at is null order by created_at").fetch_all(&mut *tx.c).await?;
    for (id, a, z, name, same, cardinality, pairs, about, _) in links {
        if c.table(&a).is_none() || c.table(&z).is_none() { continue; } let mut on: Vec<Pair> = serde_json::from_value(pairs).unwrap_or_default();
        // A field one can't open is not told by what it is compared with.
        on.retain(|p| [(&a, &p.from), (&z, &p.to)].iter().all(|(t, f)| c.field(&format!("{t}.{f}")).is_some())); c.links.push(Link { from: a, to: z, name, cardinality, about, same, on, id: Some(id), ..Default::default() });
    }
    Ok(())
}
/// A link in words: “The same as Companies, by Tax number”.
pub fn said(c: &Catalogue, l: &Link, from: &str) -> String {
    let out = l.from == from; let other = if out { &l.to } else { &l.from }; let name = |t: &str, k: &str| c.field(&format!("{t}.{k}")).map_or_else(|| k.to_string(), |f| f.1.name.clone());
    let by: Vec<String> = l.on.iter().map(|p| { let (a, b) = (name(&l.from, &p.from), name(&l.to, &p.to)); let (a, b) = if out { (a, b) } else { (b, a) }; if a.eq_ignore_ascii_case(&b) { a } else { format!("{a} = {b}") } }).collect();
    format!("{} {}{}{}", if l.same { "the same as".into() } else { format!("{} →", l.name) }, c.name(other).unwrap_or_default(), if by.is_empty() { String::new() } else { format!(", by {}", by.join(" and ")) }, l.about.as_ref().map(|a| format!(" ({a})")).unwrap_or_default())
}

// ── writing ──
#[derive(Clone, Debug, Default, Deserialize)] #[serde(deny_unknown_fields)]
pub struct SystemB { #[serde(default)] pub key: Option<String>, #[serde(default)] pub name: Option<String>, #[serde(default)] pub kind: Option<String>, #[serde(default)] pub link: Option<String>, #[serde(default)] pub about: Option<String>, #[serde(default, deserialize_with = "some")] pub owner_id: Option<Option<Uuid>>, #[serde(default)] pub restricted: Option<bool> }
#[derive(Clone, Debug, Default, Deserialize)] #[serde(deny_unknown_fields)]
pub struct TableB { /** Key or reference of its system. */ #[serde(default)] pub system: Option<String>, #[serde(default)] pub key: Option<String>, #[serde(default)] pub name: Option<String>, #[serde(default)] pub row: Option<String>, #[serde(default)] pub about: Option<String>, /** Added, or changed where the key is known. */ #[serde(default)] pub fields: Vec<Value>, #[serde(default)] pub remove_fields: List, #[serde(default)] pub also: Option<List>, #[serde(default, deserialize_with = "some")] pub owner_id: Option<Option<Uuid>> }
#[derive(Clone, Debug, Default, Deserialize)] #[serde(deny_unknown_fields)]
pub struct LinkB { #[serde(default)] pub from: String, #[serde(default)] pub to: String, #[serde(default)] pub name: Option<String>, #[serde(default)] pub same: Option<bool>, #[serde(default)] pub cardinality: Option<String>, #[serde(default)] pub on: Option<Vec<Pair>>, #[serde(default)] pub about: Option<String> }
fn some<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<Option<Uuid>>, D::Error> { Option::<Uuid>::deserialize(d).map(Some) }

fn may(tx: &Tx) -> Result<()> { tx.who.need(Module::Ontology, Access::Write) }
fn text(v: &str, k: &str, max: usize) -> Result<String> { let v = v.replace('\0', ""); let v = v.trim(); if v.chars().count() > max { return field(k, format!("Keep it under {max} characters")); } Ok(v.into()) }
fn called(v: Option<&str>) -> Result<String> { let n = text(v.unwrap_or(""), "name", 120)?; if n.is_empty() { return field("name", "Give it a name"); } Ok(super::find::line(&n)) }
pub fn key_of(name: &str) -> String { crate::insight::formulas::kept::key_of(name) }
fn key(said: Option<&str>, name: &str) -> Result<String> { match said.filter(|k| !k.is_empty()) { Some(k) if crate::insight::formulas::valid(k) => Ok(k.into()), Some(_) => field("key", "Use small letters, digits and _"), None => Ok(key_of(name)) } }
/// A place to look, never a way in: an address with a name and password in it is refused.
fn address(v: &str) -> Result<Option<String>> {
    let v = text(v, "link", 500)?; if v.is_empty() { return Ok(None); } let Ok(u) = reqwest::Url::parse(&v) else { return field("link", "Write the whole address, starting with https://") };
    if !matches!(u.scheme(), "http" | "https") { return field("link", "Write the whole address, starting with https://"); }
    let secret = |k: &str| { let k = k.to_lowercase(); ["token", "key", "secret", "password", "passwd", "sig", "auth"].iter().any(|w| k.contains(w)) };
    if !u.username().is_empty() || u.password().is_some() || u.query_pairs().any(|(k, _)| secret(&k)) || u.fragment().is_some_and(secret) { return field("link", "This address holds a password or a token. Only say where the system is"); } Ok(Some(v))
}
fn origin(tx: &Tx, from: Option<&str>) -> &'static str { if from.is_some() { "import" } else if tx.who.source == "api" { "agent" } else { "person" } }
async fn count(tx: &mut Tx, t: &str, most: i64) -> Result<()> { let n: i64 = sqlx::query_scalar(&format!("select count(*) from {t} where deleted_at is null")).fetch_one(&mut *tx.c).await?; if n >= most { return crate::error::bad(format!("There is room for {most} of these. Remove some first.")); } Ok(()) }
/// One field as it is kept: known types only, and one key each.
fn sound(l: &[Value], have: &mut Vec<Out>) -> Result<()> {
    for (i, v) in l.iter().enumerate() {
        let wrong = |m: String| -> Result<()> { field("fields", format!("Field {}: {m}", i + 1)) };
        let mut v = v.clone(); if let Some(n) = v.as_str().map(String::from) { v = json!({"name": n}); } let known = v["key"].as_str().filter(|k| !k.is_empty()).map(String::from).unwrap_or_else(|| key_of(v["name"].as_str().unwrap_or(""))); let at = have.iter().position(|f| f.key == known);
        // Only what is said changes.
        if let (Some(p), Some(o)) = (at, v.as_object()) { let mut old = json!(have[p]); for (k, x) in o { if x.is_null() { if let Some(m) = old.as_object_mut() { m.remove(k); } } else { old[k] = x.clone(); } } v = old; } else if let Some(o) = v.as_object_mut() { o.retain(|_, x| !x.is_null()); }
        let mut f: Out = match serde_json::from_value(v) { Ok(f) => f, Err(e) => return wrong(e.to_string()) }; f.name = super::find::line(&text(&f.name, "fields", 120)?); if f.name.is_empty() { if f.key.is_empty() { return wrong("give it a name".into()); } f.name = humanise(&f.key); } f.key = known;
        if !crate::insight::formulas::valid(&f.key) { return wrong("use small letters, digits and _ for its key".into()); } f.ty = if f.ty.is_empty() { if f.choices.is_empty() { "text" } else { "choice" }.into() } else if TYPES.iter().any(|t| t.0 == f.ty) { f.ty } else { return wrong(format!("there is no type `{}`. Use {}", f.ty.chars().take(40).collect::<String>(), TYPES.iter().map(|t| t.0).collect::<Vec<_>>().join(", "))) };
        let tidy = |s: Option<String>, max| -> Result<Option<String>> { match s { Some(s) => Ok(Some(text(&s, "fields", max)?).filter(|s| !s.is_empty())), None => Ok(None) } }; f.meaning = tidy(f.meaning, 4000)?; f.unit = tidy(f.unit, 40)?; f.definition = tidy(f.definition, 2000)?;
        if f.choices.len() > 200 { return wrong("name at most 200 choices".into()); } for c in &mut f.choices { c.value = text(&c.value, "fields", 200)?; c.label = text(&c.label, "fields", 200)?; if c.value.is_empty() { c.value = c.label.clone(); } } f.choices.retain(|c| !c.value.is_empty());
        match at { Some(p) => have[p] = f, None => have.push(f) }
    }
    if have.len() > FIELDS { return field("fields", format!("A table can have at most {FIELDS} fields")); } Ok(())
}
/// Every change is kept as it was before and after, so it can be taken back.
async fn remember(tx: &mut Tx, kind: &str, at: &str, before: Option<Value>, after: Option<Value>, from: Option<&str>) -> Result<()> {
    if before == after { return Ok(()); } let action = match (&before, &after) { (None, _) => "added", (_, None) => "removed", _ => "changed" };
    sqlx::query("insert into context_history (about, kind, action, before, after, origin, origin_name) values ($1,$2,$3,$4,$5,$6,$7)").bind(at).bind(kind).bind(action).bind(before).bind(after).bind(origin(tx, from)).bind(from).execute(&mut *tx.c).await?; Ok(())
}
const SYSTEM: &str = "jsonb_build_object('title', name, 'body', coalesce(description, ''), 'kind', kind, 'link', link, 'restricted', restricted)";
const TABLE: &str = "jsonb_build_object('title', name, 'body', coalesce(description, ''), 'row', item_name, 'fields', fields)";
const LINK: &str = "jsonb_build_object('title', name, 'body', coalesce(description, ''), 'from', from_ref, 'to', to_ref, 'same', same, 'cardinality', cardinality, 'on', pairs)";
async fn state(tx: &mut Tx, table: &str, shape: &str, id: Uuid) -> Result<Option<Value>> { Ok(sqlx::query_scalar(&format!("select {shape} from {table} where id = $1 and deleted_at is null")).bind(id).fetch_optional(&mut *tx.c).await?) }

pub async fn add_system(tx: &mut Tx, b: &SystemB, from: Option<&str>) -> Result<String> {
    may(tx)?; count(tx, "context_systems", SYSTEMS).await?; let name = called(b.name.as_deref())?; let k = key(b.key.as_deref(), &name)?; let kind = b.kind.as_deref().unwrap_or("other"); if !KINDS.contains(&kind) { return field("kind", format!("Use {}", KINDS.join(", "))); }
    if sqlx::query_scalar::<_, bool>("select exists (select 1 from context_systems where key = $1 and deleted_at is null)").bind(&k).fetch_one(&mut *tx.c).await? { return Err(Error::Conflict(format!("There is already a system “{name}”. Use another name"))); }
    let id: Uuid = sqlx::query_scalar("insert into context_systems (key, name, kind, link, description, restricted, origin, origin_name) values ($1,$2,$3,$4,nullif($5,''),$6,$7,$8) returning id").bind(&k).bind(&name).bind(kind).bind(address(b.link.as_deref().unwrap_or(""))?).bind(text(b.about.as_deref().unwrap_or(""), "about", 4000)?).bind(b.restricted.unwrap_or(false)).bind(origin(tx, from)).bind(from).fetch_one(&mut *tx.c).await?;
    let now = state(tx, "context_systems", SYSTEM, id).await?; remember(tx, "system", &format!("system:{k}"), None, now, from).await?; Ok(k)
}
pub async fn change_system(tx: &mut Tx, id: Uuid, at: &str, b: &SystemB) -> Result<()> {
    may(tx)?; let was = state(tx, "context_systems", SYSTEM, id).await?; if b.key.is_some() { return field("key", "The key stays as it is. Everything about the system is found by it"); }
    if let Some(k) = &b.kind && !KINDS.contains(&k.as_str()) { return field("kind", format!("Use {}", KINDS.join(", "))); }
    let name = match &b.name { Some(n) => Some(called(Some(n))?), None => None }; let about = match &b.about { Some(a) => Some(text(a, "about", 4000)?), None => None }; let link = match &b.link { Some(l) => address(l)?, None => None };
    sqlx::query("update context_systems set name = coalesce($2, name), kind = coalesce($3, kind), link = case when $4 then $5 else link end, description = case when $6::text is null then description else nullif($6, '') end, restricted = coalesce($7, restricted) where id = $1").bind(id).bind(name).bind(&b.kind).bind(b.link.is_some()).bind(link).bind(about).bind(b.restricted).execute(&mut *tx.c).await?;
    let now = state(tx, "context_systems", SYSTEM, id).await?; remember(tx, "system", at, was, now, None).await
}
/// Adds a table to a system and returns its reference.
pub async fn add_table(tx: &mut Tx, system: &str, b: &TableB, from: Option<&str>) -> Result<String> {
    may(tx)?; count(tx, "context_tables", TABLES).await?; let sys = system.strip_prefix("system:").unwrap_or(system); let sid: Uuid = sqlx::query_scalar("select id from context_systems where key = $1 and deleted_at is null").bind(sys).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("system"))?;
    let name = called(b.name.as_deref())?; let k = key(b.key.as_deref(), &name)?; let mut fields = vec![]; sound(&b.fields, &mut fields)?; let at = format!("outside:{sys}:{k}");
    if sqlx::query_scalar::<_, bool>("select exists (select 1 from context_tables where system_id = $1 and key = $2 and deleted_at is null)").bind(sid).bind(&k).fetch_one(&mut *tx.c).await? { return Err(Error::Conflict(format!("This system already has a table “{name}”. Use another name"))); }
    let id: Uuid = sqlx::query_scalar("insert into context_tables (system_id, key, name, item_name, description, fields, origin, origin_name) values ($1,$2,$3,nullif($4,''),nullif($5,''),$6,$7,$8) returning id").bind(sid).bind(&k).bind(&name).bind(text(b.row.as_deref().unwrap_or(""), "row", 120)?).bind(text(b.about.as_deref().unwrap_or(""), "about", 4000)?).bind(json!(fields)).bind(origin(tx, from)).bind(from).fetch_one(&mut *tx.c).await?;
    let now = state(tx, "context_tables", TABLE, id).await?; remember(tx, "table", &at, None, now, from).await?; Ok(at)
}
pub async fn change_table(tx: &mut Tx, id: Uuid, at: &str, b: &TableB, from: Option<&str>) -> Result<()> {
    may(tx)?; if b.key.is_some() || b.system.is_some() { return field("key", "The system and the key stay as they are. Everything about the table is found by them"); } let was = state(tx, "context_tables", TABLE, id).await?;
    // One change at a time, so two people adding fields don't undo each other.
    let v: Value = sqlx::query_scalar("select fields from context_tables where id = $1 for update").bind(id).fetch_one(&mut *tx.c).await?; let mut fields: Vec<Out> = serde_json::from_value(v).unwrap_or_default(); for k in &b.remove_fields { if !fields.iter().any(|f| f.key == *k) { return field("remove_fields", format!("There is no field `{}`", k.chars().take(60).collect::<String>())); } } fields.retain(|f| !b.remove_fields.contains(&f.key)); sound(&b.fields, &mut fields)?;
    let name = match &b.name { Some(n) => Some(called(Some(n))?), None => None }; let about = match &b.about { Some(a) => Some(text(a, "about", 4000)?), None => None }; let row = match &b.row { Some(r) => Some(text(r, "row", 120)?), None => None };
    sqlx::query("update context_tables set name = coalesce($2, name), item_name = case when $3::text is null then item_name else nullif($3, '') end, description = case when $4::text is null then description else nullif($4, '') end, fields = $5 where id = $1").bind(id).bind(name).bind(row).bind(about).bind(json!(fields)).execute(&mut *tx.c).await?;
    let now = state(tx, "context_tables", TABLE, id).await?; remember(tx, "table", at, was, now, from).await
}
/// The meaning of a system, a table or a field, where the thing itself keeps it. Its history is the note's.
pub async fn describe(tx: &mut Tx, c: &Catalogue, about: &str, body: &str) -> Result<bool> {
    if let Some(s) = c.system(about) { may(tx)?; sqlx::query("update context_systems set description = nullif($2, '') where id = $1").bind(s.id).bind(body).execute(&mut *tx.c).await?; return Ok(true); }
    let Some(t) = c.table(about.split_once('.').map_or(about, |x| x.0)).filter(|t| t.kind == "outside") else { return Ok(false) }; may(tx)?; let Some(id) = t.id else { return Ok(false) };
    let Some((_, k)) = about.split_once('.') else { sqlx::query("update context_tables set description = nullif($2, '') where id = $1").bind(id).bind(body).execute(&mut *tx.c).await?; return Ok(true) };
    sqlx::query("update context_tables set fields = (select jsonb_agg(case when f->>'key' = $2 then case when $3 = '' then f - 'meaning' else f || jsonb_build_object('meaning', $3::text) end else f end order by n) from jsonb_array_elements(fields) with ordinality x(f, n)) where id = $1").bind(id).bind(k).bind(body).execute(&mut *tx.c).await?; Ok(true)
}
fn pairs(c: &Catalogue, a: &str, z: &str, l: &[Pair]) -> Result<()> { if l.len() > 10 { return field("on", "Compare at most 10 fields"); } for p in l { for (t, f) in [(a, &p.from), (z, &p.to)] { if c.field(&format!("{t}.{f}")).is_none() { return field("on", format!("“{}” has no field `{}`", c.name(t).unwrap_or_default(), f.chars().take(80).collect::<String>())); } } } Ok(()) }
const CARDS: &[&str] = &["one_one", "one_many", "many_one", "many_many"];
pub async fn add_link(tx: &mut Tx, c: &Catalogue, b: &LinkB, from: Option<&str>) -> Result<Uuid> {
    may(tx)?; count(tx, "context_links", LINKS).await?; for (k, r) in [("from", &b.from), ("to", &b.to)] { if c.table(r).is_none() { return field(k, "Choose a table"); } }
    if ![&b.from, &b.to].iter().any(|r| c.table(r).is_some_and(|t| t.kind == "outside")) { return field("from", "Both tables are kept here. Connect their kinds in the data model, so records can be linked"); }
    if b.from == b.to && b.same == Some(true) { return field("to", "A table is always the same as itself"); }
    let same = b.same.unwrap_or(false); let on = b.on.clone().unwrap_or_default(); pairs(c, &b.from, &b.to, &on)?; let card = b.cardinality.as_deref().unwrap_or(if same { "one_one" } else { "many_one" }); if !CARDS.contains(&card) { return field("cardinality", format!("Use {}", CARDS.join(", "))); }
    let name = match b.name.as_deref().filter(|n| !n.trim().is_empty()) { Some(n) => called(Some(n))?, None if same => "The same".into(), None => c.name(&b.to).unwrap_or_default().chars().take(120).collect() };
    let twice = c.links.iter().any(|l| l.id.is_some() && (l.from == b.from && l.to == b.to && l.name.eq_ignore_ascii_case(&name) || same && l.same && l.from == b.to && l.to == b.from)); if twice { return Err(Error::Conflict("These two are already connected like this".into())); }
    let id: Uuid = sqlx::query_scalar("insert into context_links (from_ref, to_ref, name, same, cardinality, pairs, description, origin, origin_name) values ($1,$2,$3,$4,$5,$6,nullif($7,''),$8,$9) returning id").bind(&b.from).bind(&b.to).bind(&name).bind(same).bind(card).bind(json!(on)).bind(text(b.about.as_deref().unwrap_or(""), "about", 1000)?).bind(origin(tx, from)).bind(from).fetch_one(&mut *tx.c).await?;
    let now = state(tx, "context_links", LINK, id).await?; remember(tx, "link", &b.from, None, now, from).await?; Ok(id)
}
async fn change_link(tx: &mut Tx, c: &Catalogue, id: Uuid, b: &LinkB) -> Result<()> {
    may(tx)?; let l = c.links.iter().find(|l| l.id == Some(id)).ok_or_else(|| not_found("link"))?; if !b.from.is_empty() && b.from != l.from || !b.to.is_empty() && b.to != l.to { return field("from", "A link stays between its two tables. Remove it and add another"); } let was = state(tx, "context_links", LINK, id).await?;
    if let Some(on) = &b.on { pairs(c, &l.from, &l.to, on)?; }
    if let Some(k) = &b.cardinality && !CARDS.contains(&k.as_str()) { return field("cardinality", format!("Use {}", CARDS.join(", "))); } let name = match &b.name { Some(n) => Some(called(Some(n))?), None => None }; let about = match &b.about { Some(a) => Some(text(a, "about", 1000)?), None => None };
    sqlx::query("update context_links set name = coalesce($2, name), same = coalesce($3, same), cardinality = coalesce($4, cardinality), pairs = coalesce($5, pairs), description = case when $6::text is null then description else nullif($6, '') end where id = $1").bind(id).bind(name).bind(b.same).bind(&b.cardinality).bind(b.on.as_ref().map(|o| json!(o))).bind(about).execute(&mut *tx.c).await?;
    let now = state(tx, "context_links", LINK, id).await?; remember(tx, "link", &l.from, was, now, None).await
}
/// Takes back a change of a system, a table or a link. Something that was removed comes back under its old name.
pub async fn back(tx: &mut Tx, c: &Catalogue, kind: &str, at: &str, b: &Value, after: Option<&Value>) -> Result<Value> {
    may(tx)?; let s = |k: &str| b[k].as_str().map(String::from);
    match kind {
        "system" => { let l = SystemB { key: None, name: s("title"), kind: s("kind"), link: Some(s("link").unwrap_or_default()), about: s("body"), restricted: b["restricted"].as_bool(), owner_id: None }; match c.system(at) { Some(x) => change_system(tx, x.id, at, &l).await?, None => { add_system(tx, &SystemB { key: at.strip_prefix("system:").map(Into::into), ..l }, None).await?; } } }
        "table" => { let fields = b["fields"].as_array().cloned().unwrap_or_default(); let l = TableB { name: s("title"), row: Some(s("row").unwrap_or_default()), about: s("body"), fields, ..Default::default() };
            match c.table(at) { Some(t) => { let keep: Vec<&str> = l.fields.iter().filter_map(|f| f["key"].as_str()).collect(); let gone: List = t.fields.iter().filter(|f| !keep.contains(&f.key.as_str())).map(|f| f.key.clone()).collect();
                    // Fields come back exactly, with nothing left from after the change.
                    let id = t.id.ok_or_else(|| not_found("table"))?; let mut all: Vec<Out> = vec![]; sound(&l.fields, &mut all)?; let _ = gone; let was = state(tx, "context_tables", TABLE, id).await?; sqlx::query("update context_tables set fields = $2 where id = $1").bind(id).bind(json!(all)).execute(&mut *tx.c).await?; sqlx::query("update context_tables set name = $2, item_name = nullif($3, ''), description = nullif($4, '') where id = $1").bind(id).bind(called(l.name.as_deref())?).bind(l.row).bind(l.about).execute(&mut *tx.c).await?; let now = state(tx, "context_tables", TABLE, id).await?; remember(tx, "table", at, was, now, None).await?; }
                None => { let mut p = at.splitn(3, ':'); let (sys, k) = (p.nth(1).unwrap_or_default().to_string(), p.next().map(Into::into)); add_table(tx, &sys, &TableB { key: k, ..l }, None).await?; } } }
        _ => { let same = |l: &&Link, v: &Value| v["from"] == *l.from && v["to"] == *l.to && v["title"] == *l.name; let l = LinkB { from: s("from").unwrap_or_default(), to: s("to").unwrap_or_default(), name: s("title"), same: b["same"].as_bool(), cardinality: s("cardinality"), on: serde_json::from_value(b["on"].clone()).ok(), about: s("body") };
            match c.links.iter().filter(|l| l.id.is_some()).find(|l| after.is_some_and(|a| same(l, a))).and_then(|l| l.id) { Some(id) => change_link(tx, c, id, &l).await?, None => { add_link(tx, c, &l, None).await?; } } }
    }
    Ok(json!({"about": at, "kind": kind}))
}

// ── routes ──
async fn list_h(ctx: Ctx) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let c = Catalogue::load(&mut tx).await?; Ok(Json(json!({"total": c.systems.len(), "data": c.systems, "kinds": KINDS, "types": TYPES.iter().map(|t| json!({"key": t.0, "label": t.1})).collect::<Vec<_>>(), "can_edit": c.writes}))) }
/// Who looks after it and what else it is called are kept with its description.
async fn extras(tx: &mut Tx, at: &str, owner: Option<Option<Uuid>>, also: Option<List>) -> Result<()> { if owner.is_none() && also.is_none() { return Ok(()); } let c = Catalogue::load(tx).await?; super::notes::save(tx, &c, None, super::notes::Said { about: Some(at.into()), kind: Some("description".into()), owner_id: owner, synonyms: also, ..Default::default() }).await.map(|_| ()) }
async fn shown(tx: &mut Tx, at: &str) -> Result<Value> { let c = Catalogue::load(tx).await?; c.system(at).map(|s| json!(s)).or_else(|| c.table(at).map(|t| json!(t))).ok_or_else(|| not_found("entry")) }
async fn add_system_h(ctx: Ctx, Json(b): Json<SystemB>) -> Result<(StatusCode, Json<Value>)> { let mut tx = ctx.tx().await?; let at = format!("system:{}", add_system(&mut tx, &b, None).await?); extras(&mut tx, &at, b.owner_id, None).await?; let v = shown(&mut tx, &at).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(v))) }
async fn change_system_h(ctx: Ctx, Path(k): Path<String>, Json(b): Json<SystemB>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let c = Catalogue::load(&mut tx).await?; let at = format!("system:{}", k.strip_prefix("system:").unwrap_or(&k)); let id = c.system(&at).ok_or_else(|| not_found("system"))?.id; change_system(&mut tx, id, &at, &b).await?; extras(&mut tx, &at, b.owner_id, None).await?; let v = shown(&mut tx, &at).await?; tx.commit().await?; Ok(Json(v)) }
#[derive(Deserialize)] struct Sure { #[serde(default)] anyway: bool }
async fn remove_system_h(ctx: Ctx, Path(k): Path<String>, Query(q): Query<Sure>) -> Result<StatusCode> {
    let mut tx = ctx.tx().await?; may(&tx)?; let c = Catalogue::load(&mut tx).await?; let at = format!("system:{}", k.strip_prefix("system:").unwrap_or(&k)); let s = c.system(&at).ok_or_else(|| not_found("system"))?; let mine: Vec<&Table> = c.tables.iter().filter(|t| t.system.as_deref() == Some(&at)).collect();
    if !mine.is_empty() && !q.anyway { return Err(Error::Conflict(format!("{} tables of {} go with it. Send `anyway` to remove it all the same", mine.len(), s.name))); } for t in mine { drop_table(&mut tx, &c, t).await?; }
    let was = state(&mut tx, "context_systems", SYSTEM, s.id).await?; sqlx::query("update context_systems set deleted_at = now() where id = $1").bind(s.id).execute(&mut *tx.c).await?; remember(&mut tx, "system", &at, was, None, None).await?; tx.commit().await?; Ok(StatusCode::NO_CONTENT)
}
async fn drop_table(tx: &mut Tx, c: &Catalogue, t: &Table) -> Result<()> {
    let id = t.id.ok_or_else(|| not_found("table"))?; for l in c.links.iter().filter(|l| l.from == t.at || l.to == t.at) { if let Some(id) = l.id { drop_link(tx, l, id).await?; } }
    let was = state(tx, "context_tables", TABLE, id).await?; sqlx::query("update context_tables set deleted_at = now() where id = $1").bind(id).execute(&mut *tx.c).await?; remember(tx, "table", &t.at, was, None, None).await
}
/// Links can go twice when both of their tables do, so the second time says nothing.
async fn drop_link(tx: &mut Tx, l: &Link, id: Uuid) -> Result<()> { let was = state(tx, "context_links", LINK, id).await?; if was.is_none() { return Ok(()); } sqlx::query("update context_links set deleted_at = now() where id = $1").bind(id).execute(&mut *tx.c).await?; remember(tx, "link", &l.from, was, None, None).await }
fn mine<'a>(c: &'a Catalogue, at: &str) -> Result<&'a Table> { c.table(at).filter(|t| t.kind == "outside").ok_or_else(|| not_found("outside table")) }
async fn add_table_h(ctx: Ctx, Json(b): Json<TableB>) -> Result<(StatusCode, Json<Value>)> { let mut tx = ctx.tx().await?; may(&tx)?; let Some(s) = b.system.clone().filter(|s| !s.is_empty()) else { return field("system", "Which system is it in?") }; let at = add_table(&mut tx, &s, &b, None).await?; extras(&mut tx, &at, b.owner_id, b.also.clone()).await?; let v = shown(&mut tx, &at).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(v))) }
async fn change_table_h(ctx: Ctx, Path(at): Path<String>, Json(b): Json<TableB>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let c = Catalogue::load(&mut tx).await?; let id = mine(&c, &at)?.id.ok_or_else(|| not_found("table"))?; change_table(&mut tx, id, &at, &b, None).await?; extras(&mut tx, &at, b.owner_id, b.also.clone()).await?; let v = shown(&mut tx, &at).await?; tx.commit().await?; Ok(Json(v)) }
async fn remove_table_h(ctx: Ctx, Path(at): Path<String>) -> Result<StatusCode> { let mut tx = ctx.tx().await?; may(&tx)?; let c = Catalogue::load(&mut tx).await?; let t = mine(&c, &at)?; drop_table(&mut tx, &c, t).await?; tx.commit().await?; Ok(StatusCode::NO_CONTENT) }
async fn link_of(tx: &mut Tx, id: Uuid) -> Result<Value> { let c = Catalogue::load(tx).await?; let l = c.links.iter().find(|l| l.id == Some(id)).ok_or_else(|| not_found("link"))?; let mut v = json!(l); v["said"] = said(&c, l, &l.from).into(); Ok(v) }
async fn add_link_h(ctx: Ctx, Json(b): Json<LinkB>) -> Result<(StatusCode, Json<Value>)> { let mut tx = ctx.tx().await?; let c = Catalogue::load(&mut tx).await?; let id = add_link(&mut tx, &c, &b, None).await?; let v = link_of(&mut tx, id).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(v))) }
async fn change_link_h(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<LinkB>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let c = Catalogue::load(&mut tx).await?; change_link(&mut tx, &c, id, &b).await?; let v = link_of(&mut tx, id).await?; tx.commit().await?; Ok(Json(v)) }
async fn remove_link_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> { let mut tx = ctx.tx().await?; may(&tx)?; let c = Catalogue::load(&mut tx).await?; let l = c.links.iter().find(|l| l.id == Some(id)).ok_or_else(|| not_found("link"))?; drop_link(&mut tx, l, id).await?; tx.commit().await?; Ok(StatusCode::NO_CONTENT) }
