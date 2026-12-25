//! Reads what callers send the way they have it: field names in any spelling, numbers and dates as text, labels, names,
//! numbers and email addresses in place of ids. What can be read in two ways is refused, with what would settle it.
use super::{hints, memo};
use crate::{boards::model::{Board, Column, ids}, crud, ctx::Tx, error::{Error, Result, field}, platform::custom};
use keystead_core::{columns::{self, ColumnType as T}, infer::{self, Reading, slug}, registry::{self, Kind, Resource}};
use serde_json::{Map, Value, json};
use sqlx::QueryBuilder;
use uuid::Uuid;

/// "Due date", "dueDate", "due_date" and "DUE-DATE" are one name.
pub fn norm(s: &str) -> String { s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect() }
fn short(s: &str) -> String { let mut o: String = s.chars().take(60).collect(); if o.len() < s.len() { o.push('…'); } o }
fn at<T>(k: &str, r: std::result::Result<T, String>) -> Result<T> { r.map_err(|message| Error::Field { field: k.into(), message: format!("`{k}`: {message}") }) }

/// The field a name means: the field itself, or a link without its `_id`.
pub fn known(r: &Resource, k: &str) -> Vec<&'static str> {
    if let Some(f) = r.field(k) { return vec![f.name]; }
    let n = norm(k); if n.is_empty() { return vec![]; }
    r.fields.iter().filter(|f| norm(f.name) == n || matches!(f.kind, Kind::Ref(_)) && norm(f.name.trim_end_matches("_id")) == n || matches!(f.kind, Kind::Refs(_)) && norm(f.name.trim_end_matches("_ids")) == n).map(|f| f.name).collect()
}

/// Turns a body into the names and values the registry has. What still doesn't fit is left for `validate` to refuse.
pub async fn record(tx: &mut Tx, r: &Resource, body: &mut Map<String, Value>) -> Result<()> {
    let h = hints(); let mut defs: Option<Vec<custom::Def>> = None;
    for k in body.keys().cloned().collect::<Vec<_>>() {
        if k == "custom" || r.field(&k).is_some() { continue; }
        let hits = known(r, &k);
        if let [f] = hits[..] {
            if body.contains_key(f) { return field(&k, format!("`{k}` and `{f}` are the same field. Send one of them")); }
            let v = body.remove(&k).unwrap_or_default(); body.insert(f.into(), v); continue;
        }
        if defs.is_none() { defs = Some(custom::definitions(tx, r.key).await?); }
        let own: Vec<String> = defs.iter().flatten().filter(|d| norm(&d.0) == norm(&k) || norm(&d.1) == norm(&k)).map(|d| d.0.clone()).collect();
        match (&own[..], hits.len()) {
            ([c], 0) => {
                let v = body.remove(&k).unwrap_or_default(); let e = body.entry("custom").or_insert_with(|| json!({}));
                if e.get(c).is_some() { return field(&k, format!("`{k}` and `custom.{c}` are the same field. Send one of them")); }
                if e.is_object() { e[c] = v; }
            }
            ([], 0) => {}
            _ => return field(&k, format!("`{k}` could be {}. Use the exact name", hits.iter().map(|h| format!("`{h}`")).chain(own.iter().map(|c| format!("`custom.{c}`"))).collect::<Vec<_>>().join(" or "))),
        }
    }
    // Links that others are looked up within, such as a stage's pipeline, come first.
    let mut keys: Vec<String> = body.keys().cloned().collect(); keys.sort_by_key(|k| !matches!(k.as_str(), "pipeline_id" | "company_id" | "project_id"));
    for k in keys {
        let Some(f) = r.field(&k) else { continue };
        if f.readonly || crud::hides(&tx.who, r, f.name) || body[&k].is_null() { continue; }
        if h.flat && body[&k] == "" && !matches!(f.kind, Kind::Text | Kind::Long) { body[&k] = Value::Null; continue; }
        let v = match &f.kind {
            Kind::Ref(to) => { let v = body[&k].clone(); link(tx, to, &v, &k, Some((r, body))).await? }
            Kind::Refs(to) => match &body[&k] {
                Value::Array(a) if a.iter().all(|x| x.as_str().is_some_and(|s| Uuid::parse_str(s).is_ok())) => None,
                v => { let l = match v { Value::Array(a) => a.clone(), Value::String(s) => infer::list(s).into_iter().map(Value::from).collect(), o => vec![o.clone()] }; let mut out = vec![]; for x in l { out.push(link(tx, to, &x, &k, None).await?.unwrap_or(x)); } Some(out.into()) }
            },
            Kind::Datetime => match body[&k].as_str() { Some(s) if chrono::DateTime::parse_from_rfc3339(s).is_err() => Some(moment(tx, &k, s, h.reading).await?), _ => None },
            kind => at(&k, value(kind, &body[&k], h.reading))?,
        };
        if let Some(v) = v { body.insert(k, v); }
    }
    if let Some(m) = body.get("custom").and_then(Value::as_object).filter(|m| !m.is_empty()).cloned() {
        if defs.is_none() { defs = Some(custom::definitions(tx, r.key).await?); }
        let mut out = Map::new();
        for (k, v) in m {
            let d = defs.iter().flatten().find(|d| d.0 == k).or_else(|| { let mut i = defs.iter().flatten().filter(|d| norm(&d.0) == norm(&k) || norm(&d.1) == norm(&k)); i.next().filter(|_| i.next().is_none()) });
            let (k, v) = match d { Some(d) => { let v = own(tx, d, &v, h.flat).await?.unwrap_or(v); (d.0.clone(), v) } None => (k, v) };
            out.insert(k, v);
        }
        body.insert("custom".into(), out.into());
    }
    Ok(())
}

/// A plain value for a field kind; `None` when it is fine as it is.
pub fn value(kind: &Kind, v: &Value, r: Reading) -> std::result::Result<Option<Value>, String> {
    Ok(match (kind, v) {
        (Kind::Text | Kind::Long, Value::Number(n)) => Some(n.to_string().into()),
        (Kind::Int | Kind::Num | Kind::Money | Kind::Pct, Value::String(s)) if s.trim().is_empty() => Some(Value::Null),
        (Kind::Int, Value::String(s)) => { let n = infer::sure_number(s, r)?; if !n.fract().is_zero() { return Err(format!("“{}” is not a whole number", short(s))); } Some(decimal(n)) }
        (Kind::Num | Kind::Money | Kind::Pct, Value::String(s)) => { let n = infer::sure_number(s, r)?; if s.trim().parse::<rust_decimal::Decimal>().is_ok() && r.decimal.is_none() { None } else { Some(n.normalize().to_string().into()) } }
        (Kind::Bool, Value::String(s)) if !s.trim().is_empty() => Some(infer::boolean(s).ok_or_else(|| format!("“{}” is not yes or no. Send true or false", short(s)))?.into()),
        (Kind::Bool, Value::Number(n)) if n.as_i64() == Some(1) || n.as_i64() == Some(0) => Some((n.as_i64() == Some(1)).into()),
        (Kind::Date, Value::String(s)) if s.trim().is_empty() => Some(Value::Null),
        (Kind::Date, Value::String(s)) if s.parse::<chrono::NaiveDate>().is_err() => Some(infer::sure_date(s, r)?.0.to_string().into()),
        (Kind::Enum(o), Value::String(s)) if !o.contains(&s.as_str()) => { let n = norm(s); Some((*o.iter().find(|x| norm(x) == n).ok_or_else(|| format!("must be one of {}", o.join(", ")))?).into()) }
        (Kind::Tags, Value::String(s)) => Some(json!(infer::list(s))),
        _ => None,
    })
}
pub fn decimal(n: rust_decimal::Decimal) -> Value { n.normalize().to_string().parse::<serde_json::Number>().map(Value::Number).unwrap_or_default() }
/// A wall-clock time means the organisation's own zone; one with an offset is a moment already.
pub async fn moment(tx: &mut Tx, k: &str, s: &str, r: Reading) -> Result<Value> {
    if s.trim().is_empty() { return Ok(Value::Null); }
    let (d, t) = at(k, infer::sure_date(s, r))?;
    let zone: chrono_tz::Tz = memo::once(|| "timezone".into(), async { Ok(sqlx::query_scalar::<_, String>("select timezone from orgs where id = cur_org()").fetch_one(&mut *tx.c).await?.parse().unwrap_or(chrono_tz::UTC)) }).await?;
    let local = d.and_time(t.unwrap_or_default());
    // In the hour a clock skips in spring, the time meant is the one an hour on.
    let there = local.and_local_timezone(zone).earliest().or_else(|| (local + chrono::Duration::hours(1)).and_local_timezone(zone).earliest());
    match there { Some(t) => Ok(json!(t.to_utc())), None => field(k, format!("`{k}`: “{}” is not a time", short(s))) }
}

/// The id a link means; `None` when it is one already.
pub async fn link(tx: &mut Tx, to: &str, v: &Value, k: &str, beside: Option<(&Resource, &Map<String, Value>)>) -> Result<Option<Value>> {
    let (text, ext) = match v {
        Value::String(s) if Uuid::parse_str(s.trim()).is_ok() => return Ok(None),
        Value::String(s) if s.trim().is_empty() => return Ok(Some(Value::Null)),
        Value::String(s) => (s.trim().to_string(), None), Value::Number(n) => (n.to_string(), None),
        Value::Object(m) => {
            if let Some(i) = m.get("id").and_then(Value::as_str) { if Uuid::parse_str(i).is_ok() { return Ok(Some(i.into())); } return field(k, format!("`{k}`: “{}” is not an id", short(i))); }
            if let Some(e) = m.get("external_id") { (super::format::plain(e), Some(m.get("source").and_then(Value::as_str).unwrap_or("api").to_string())) }
            else { match ["email", "number", "name", "label"].iter().find_map(|x| m.get(*x)) { Some(x) => (super::format::plain(x), None), None => return field(k, format!("`{k}`: send an id, or an object with one of id, email, name, number or external_id")) } }
        }
        _ => return field(k, format!("`{k}`: send an id, a name or a number")),
    };
    let key = || format!("link:{to}:{}:{text}", ext.as_deref().unwrap_or_default());
    if let Some(id) = memo::get::<Uuid>(key) { return Ok(Some(id.to_string().into())); }
    let mut hits = find(tx, to, &text, ext.as_deref(), &[]).await?; if let [(id, _)] = hits[..] { memo::put(key, id); }
    // Several of that name: the one belonging to what is next to it, such as the stage of the pipeline sent along.
    if hits.len() > 1 && let (Some((r, body)), Some(t)) = (beside, registry::get(to)) {
        for f in t.fields.iter().filter(|f| matches!(f.kind, Kind::Ref(_)) && r.field(f.name).is_some()) {
            let Some(p) = body.get(f.name).and_then(Value::as_str).and_then(|s| Uuid::parse_str(s).ok()) else { continue };
            let some: Vec<Uuid> = sqlx::query_scalar(&format!("select id from {to} where id = any($1) and {} = $2", f.name)).bind(hits.iter().map(|h| h.0).collect::<Vec<_>>()).bind(p).fetch_all(&mut *tx.c).await?;
            if !some.is_empty() { hits.retain(|h| some.contains(&h.0)); }
        }
    }
    match &hits[..] {
        [(id, _)] => Ok(Some(id.to_string().into())),
        [] => field(k, format!("`{k}`: nothing here is called “{}”. Send {}", short(&text), means(to))),
        many => field(k, format!("`{k}`: “{}” could be {}. Send the id", short(&text), many.iter().take(5).map(|(i, t)| format!("{t} ({i})")).collect::<Vec<_>>().join(" or "))),
    }
}
/// What a link to this table can be given as.
pub fn means(to: &str) -> &'static str {
    match to { "users" => "an id, an email address, the full name, or “me”", "items" => "an id, a key such as WEB-12, the exact name, or an external id", _ if registry::get(to).is_some_and(|r| r.field("number").is_some()) => "an id, the number, the exact name, or an external id", _ => "an id, the exact name, or an external id" }
}

/// Everything the caller can see that goes by this name, number, address or outside id. At most six.
pub async fn find(tx: &mut Tx, to: &str, s: &str, source: Option<&str>, boards: &[Uuid]) -> Result<Vec<(Uuid, String)>> {
    let s = s.trim();
    if to == "users" {
        if s.eq_ignore_ascii_case("me") && let Some(u) = tx.who.user { return Ok(vec![(u, "you".into())]); }
        return Ok(sqlx::query_as("select u.id, u.name || ' <' || u.email || '>' from users u join memberships m on m.user_id = u.id where m.org_id = cur_org() and m.active and (lower(u.email) = lower($1) or position('@' in $1) = 0 and lower(u.name) = lower($1)) limit 6").bind(s).fetch_all(&mut *tx.c).await?);
    }
    let Some(title) = registry::title_of(to).filter(|_| to != "files") else { return Ok(vec![]) };
    let types: Vec<&str> = registry::get(to).map(|r| vec![r.singular, r.key]).unwrap_or_else(|| vec![to.trim_end_matches('s'), to]);
    // Written exactly the same wins over the same but for capitals. It is also what an index can answer: row security
    // keeps the database from using one on lower(…).
    for exact in [true, false] {
        let mut q = QueryBuilder::new(format!("select t.id, coalesce(t.{title}::text, '') from {to} t where t.deleted_at is null and t.id in ("));
        if source.is_none() {
            let one = |q: &mut QueryBuilder<'_, sqlx::Postgres>, f: &str| { if exact { q.push(format!("select x.id from {to} x where x.{f} = ")).push_bind(s.to_string()); } else { q.push(format!("select x.id from {to} x where lower(x.{f}::text) = lower(")).push_bind(s.to_string()).push(")"); } q.push(" union all "); };
            one(&mut q, title);
            if let Some(r) = registry::get(to) { for f in ["number", "email", "code"] { if f != title && r.field(f).is_some_and(|x| x.kind == Kind::Text) { one(&mut q, f); } } }
            if exact && to == "items" && let Some((p, n)) = s.rsplit_once('-') && let Ok(n) = n.parse::<i64>() { q.push("select x.id from boards b join items x on x.board_id = b.id where x.seq = ").push_bind(n).push(" and lower(b.key_prefix) = lower(").push_bind(p.to_string()).push(") union all "); }
        }
        q.push("select object_id from external_ids where external_id = ").push_bind(s.to_string()).push(" and object_type = any(").push_bind(types.iter().map(|t| t.to_string()).collect::<Vec<_>>()).push(")");
        if let Some(src) = source { q.push(" and source = ").push_bind(src.to_string()); }
        q.push(")"); if to == "items" && !boards.is_empty() { q.push(" and t.board_id = any(").push_bind(boards.to_vec()).push(")"); }
        match to {
            "items" => { q.push(format!(" and {}", crate::boards::model::sees(tx, "t.board_id"))); } "boards" => { q.push(format!(" and {}", crate::boards::model::sees(tx, "t.id"))); }
            _ => { let Some(r) = registry::get(to) else { return Ok(vec![]) }; if crud::may_read(&tx.who, r).is_err() { return Ok(vec![]); } crud::push_visible(&mut q, tx, r); }
        }
        q.push(" order by t.created_at limit 6"); let hits: Vec<(Uuid, String)> = q.build_query_as().fetch_all(&mut *tx.c).await?;
        if !hits.is_empty() || !exact || source.is_some() { return Ok(hits); }
    }
    Ok(vec![])
}

/// A custom field's value.
async fn own(tx: &mut Tx, d: &custom::Def, v: &Value, flat: bool) -> Result<Option<Value>> {
    let k = format!("custom.{}", d.0); let r = hints().reading;
    if flat && v == "" && d.2 != "text" { return Ok(Some(Value::Null)); }
    let option = |s: &str| d.3["options"].as_array().into_iter().flatten().find_map(|o| { let id = o.as_str().or_else(|| o["id"].as_str())?; (id == s || norm(id) == norm(s) || o["label"].as_str().is_some_and(|l| norm(l) == norm(s))).then(|| id.to_string()) });
    Ok(match (d.2.as_str(), v) {
        ("number", Value::String(s)) => Some(decimal(at(&k, infer::sure_number(s, r))?)), ("text", Value::Number(n)) => Some(n.to_string().into()),
        ("checkbox", _) => at(&k, value(&Kind::Bool, v, r))?, ("date", _) => at(&k, value(&Kind::Date, v, r))?,
        ("select", Value::String(s)) => option(s).map(Value::from),
        ("multi_select", _) => { let l: Vec<String> = match v { Value::String(s) => infer::list(s), Value::Array(a) => a.iter().filter_map(|x| x.as_str().map(Into::into)).collect(), _ => return Ok(None) }; Some(json!(l.into_iter().map(|s| option(&s).unwrap_or(s)).collect::<Vec<_>>())) }
        ("user", _) => link(tx, "users", v, &k, None).await?,
        _ => None,
    })
}

// ───────────── items ─────────────

const ITEM: &[&str] = &["name", "group_id", "parent_id", "cells", "position", "description", "version"];
/// Names our own tables carry that say nothing to write.
const SHOWN: &[&str] = &["key", "id", "seq", "createdat", "updatedat", "createdby", "updatedby", "boardid"];

/// `{"name": …, "Status": "Done"}` as the item it describes: columns move into `cells`, a group and a parent can be named.
pub async fn item(tx: &mut Tx, b: &Board, body: &mut Map<String, Value>) -> Result<()> {
    let h = hints();
    for k in body.keys().cloned().collect::<Vec<_>>() {
        if ITEM.contains(&k.as_str()) { continue; }
        let n = norm(&k); let name = k.strip_prefix("cells.").unwrap_or(&k).to_string();
        let to = match n.as_str() { "group" | "groupid" => Some("group_id"), "parent" | "parentid" => Some("parent_id"), _ => ITEM.iter().find(|f| norm(f) == n).copied() };
        let cols: Vec<&Column> = b.cols.iter().filter(|c| c.visible && (c.key == name || norm(&c.name) == norm(&name) || c.sub && norm(&format!("Subitem: {}", c.name)) == norm(&name))).collect();
        if let Some(f) = to { if let (false, Some(v)) = (body.contains_key(f), body.remove(&k)) { body.insert(f.into(), v); } continue; }
        if !cols.is_empty() {
            let v = body.remove(&k).unwrap_or_default(); let e = body.entry("cells").or_insert_with(|| json!({})); let Some(m) = e.as_object_mut() else { continue };
            if m.contains_key(&name) || m.contains_key(&cols[0].key) { return field(&k, format!("`{k}` is given twice, on the item and in `cells`")); }
            m.insert(if cols.iter().any(|c| c.key == name) { name } else { name.strip_prefix("Subitem: ").unwrap_or(&name).to_string() }, v); continue;
        }
        // In JSON, extra keys have always been passed over. A file says what it means to import, so a column nobody knows is a mistake.
        if h.flat && !SHOWN.contains(&n.as_str()) { return field(&k, format!("This board has no column “{}”. It has {}", short(&k), b.seen(false).map(|c| c.name.as_str()).collect::<Vec<_>>().join(", "))); }
    }
    if let Some(g) = body.get("group_id").and_then(Value::as_str).filter(|g| Uuid::parse_str(g).is_err()).map(str::to_string) {
        if g.trim().is_empty() { body.remove("group_id"); } else {
            let hits: Vec<Uuid> = memo::once(|| format!("group:{}", g.trim()), async { Ok(sqlx::query_scalar("select id from groups where board_id = $1 and deleted_at is null and lower(name) = lower($2) limit 2").bind(b.id).bind(g.trim()).fetch_all(&mut *tx.c).await?) }).await?;
            match hits[..] { [i] => { body.insert("group_id".into(), json!(i)); } [] => return field("group_id", format!("This board has no group “{}”", short(&g))), _ => return field("group_id", format!("Several groups are called “{}”. Send the id", short(&g))) }
        }
    }
    if let Some(p) = body.get("parent_id").and_then(Value::as_str).filter(|g| Uuid::parse_str(g).is_err()).map(str::to_string) {
        if p.trim().is_empty() { body.remove("parent_id"); } else {
            let hits = find(tx, "items", &p, None, &[b.id]).await?;
            match &hits[..] { [(i, _)] => { body.insert("parent_id".into(), json!(i)); } [] => return field("parent_id", format!("This board has no item “{}”", short(&p))), _ => return field("parent_id", format!("Several items are called “{}”. Send the id or the key", short(&p))) }
        }
    }
    if let Some(p) = body.get("position").and_then(Value::as_str).map(str::to_string) { body.insert("position".into(), decimal(at("position", infer::sure_number(&p, h.reading))?)); }
    Ok(())
}

/// A cell value for every type that needs no look-up. `None` when it is fine as it is.
pub fn plain_cell(c: &Column, v: &Value, flat: bool, r: Reading) -> std::result::Result<Option<Value>, String> {
    let multi = c.ty == T::Tags || c.ty == T::Dropdown && c.settings["multiple"] == true;
    let day = |v: &Value| -> std::result::Result<Value, String> { match v.as_str() { Some(s) if !s.trim().is_empty() && s.parse::<chrono::NaiveDate>().is_err() => Ok(infer::sure_date(s, r)?.0.to_string().into()), _ => Ok(v.clone()) } };
    Ok(match (c.ty, v) {
        (T::Number | T::Progress | T::Rating, Value::String(s)) if !s.trim().is_empty() => Some(decimal(infer::sure_number(s, r)?)),
        (T::Checkbox, _) => value(&Kind::Bool, v, r)?,
        (T::Text | T::LongText, Value::Number(n)) => Some(n.to_string().into()),
        (T::Date, Value::String(s)) if !s.trim().is_empty() => { let (d, t) = infer::sure_date(s, r)?; Some(match t.filter(|_| s.contains(':')) { Some(t) => json!({"date": d, "time": t.format("%H:%M").to_string()}), None => json!({"date": d}) }) }
        (T::Date, Value::Object(m)) if m.get("date").is_some_and(Value::is_string) => { let mut m = m.clone(); m["date"] = day(&m["date"])?; Some(m.into()) }
        (T::Timeline | T::Week, Value::Object(m)) => { let mut m = m.clone(); for k in ["start", "end"] { if let Some(d) = m.get(k) { let d = day(d)?; m.insert(k.into(), d); } } Some(m.into()) }
        (T::Timeline | T::Week, Value::String(s)) if !s.trim().is_empty() => match ["..", " – ", " - ", " → ", " to ", "/"].iter().filter(|x| **x != "/" || s.len() == 21).find_map(|x| s.split_once(x)) { Some((a, b)) => Some(json!({"start": infer::sure_date(a, r)?.0, "end": infer::sure_date(b, r)?.0})), None if c.ty == T::Week => Some(infer::sure_date(s, r)?.0.to_string().into()), None => return Err(format!("“{}” needs a start and an end, such as 2026-03-01..2026-03-15", short(s))) },
        (T::Dropdown | T::Tags, Value::String(s)) if multi && !s.trim().is_empty() && columns::option_id(&c.settings, s).is_none() && (flat || c.ty == T::Dropdown) => Some(json!(infer::list(s))),
        (T::Status | T::Dropdown, Value::String(s)) if !multi && !s.trim().is_empty() && columns::option_id(&c.settings, s).is_none() => return Err(format!("“{}” isn't one of its options: {}", short(s), columns::options(&c.settings).iter().filter_map(|o| o["label"].as_str()).take(30).collect::<Vec<_>>().join(", "))),
        _ => None,
    })
}
pub async fn cell(tx: &mut Tx, c: &Column, v: &Value) -> Result<Option<Value>> {
    let h = hints(); let named = |message: String| Error::Field { field: c.key.clone(), message: format!("{}: {message}", c.name) };
    if v.is_null() || v == "" { return Ok(None); }
    let ready = |v: &Value| match v { Value::String(s) => Uuid::parse_str(s).is_ok(), Value::Object(m) => m.get("id").and_then(Value::as_str).is_some_and(|s| Uuid::parse_str(s).is_ok()), _ => false };
    let to = match c.ty { T::People => "users", T::Relation | T::Dependency => "items", T::Record => c.settings["resource"].as_str().unwrap_or_default(), T::Doc => "docs", _ => return plain_cell(c, v, h.flat, h.reading).map_err(named) };
    let list: Vec<Value> = match v { Value::Array(a) => a.clone(), o => vec![o.clone()] };
    if list.iter().all(ready) { return Ok(None); }
    let boards = match c.ty { T::Relation => ids(&c.settings["board_ids"]), _ => vec![] };
    let mut out = vec![];
    for x in list {
        if ready(&x) { out.push(x); continue; }
        let text = match &x { Value::Object(m) => ["email", "name", "key", "number", "external_id"].iter().find_map(|k| m.get(*k)).map(super::format::plain).unwrap_or_default(), x => super::format::plain(x) };
        // "Doe, Jane" may be one person; only when nobody is called that do commas and semicolons separate names.
        let mut words = vec![text.clone()];
        if look(tx, c, to, &text, &boards).await?.is_empty() { let l = infer::list(&text); if l.len() > 1 { words = l; } }
        for w in words {
            let hits = look(tx, c, to, &w, &boards).await?;
            match &hits[..] {
                [(i, kind)] => out.push(if c.ty == T::People { json!({"id": i, "kind": if kind == "team" { "team" } else { "user" }}) } else { json!(i) }),
                [] => return Err(named(format!("nothing here is called “{}”. Send {}", short(&w), means(to)))),
                many => return Err(named(format!("“{}” could be {}. Send the id", short(&w), many.iter().take(5).map(|(i, t)| format!("{t} ({i})")).collect::<Vec<_>>().join(" or ")))),
            }
        }
    }
    Ok(Some(out.into()))
}
async fn look(tx: &mut Tx, c: &Column, to: &str, w: &str, boards: &[Uuid]) -> Result<Vec<(Uuid, String)>> {
    // What an item waits for is on its own board unless said otherwise.
    if c.ty == T::Dependency {
        let own: Uuid = memo::once(|| format!("board-of:{}", c.id), async { Ok(sqlx::query_scalar("select board_id from columns where id = $1").bind(c.id).fetch_one(&mut *tx.c).await?) }).await?;
        let hits = find(tx, to, w, None, &[own]).await?; if !hits.is_empty() { return Ok(hits); }
    }
    let hits = find(tx, to, w, None, boards).await?;
    if c.ty == T::People && hits.is_empty() { return Ok(sqlx::query_as("select id, 'team' from teams where deleted_at is null and lower(name) = lower($1) limit 6").bind(w.trim()).fetch_all(&mut *tx.c).await?); }
    Ok(hits)
}
/// Headings and labels alike as one comparable word, for matching files to fields.
pub fn same(a: &str, b: &str) -> bool { norm(a) == norm(b) || slug(a) == slug(b) }
