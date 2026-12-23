//! Fields people fill in: what a definition may say, which fields apply given the answers so far, and whether a value fits.
use super::access::{self, Agreement, Recipient};
use crate::{business::util::{Body, after, changes, dec, id, text}, crud, ctx::Tx, error::{Error, Result, bad, field}};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Field {
    pub id: Uuid, pub recipient_id: Option<Uuid>, pub kind: String, pub label: String, pub required: bool, pub options: Value, pub default_value: Option<Value>, pub value: Option<Value>,
    pub page: Option<i32>, pub x: Option<f64>, pub y: Option<f64>, pub w: Option<f64>, pub h: Option<f64>, pub node_id: Option<String>, pub condition: Option<Value>, pub validation: Option<Value>, pub position: f64,
}
impl Field {
    pub fn name(&self) -> String { if self.label.trim().is_empty() { self.kind.replace('_', " ") } else { self.label.clone() } }
    /// The value is the id of a stored picture or file.
    pub fn is_file(&self) -> bool { matches!(self.kind.as_str(), "signature" | "initials" | "image" | "stamp" | "file") }
    /// Everything a signer may know about one of their fields.
    pub fn public(&self) -> Value { json!({"id": self.id, "kind": self.kind, "label": self.label, "required": self.required, "options": self.options, "default_value": self.default_value, "page": self.page, "x": self.x, "y": self.y, "w": self.w, "h": self.h, "node_id": self.node_id, "condition": self.condition, "validation": self.validation, "position": self.position}) }
}
pub async fn of(tx: &mut Tx, agreement: Uuid) -> Result<Vec<Field>> { Ok(sqlx::query_as("select * from agreement_fields where agreement_id = $1 and deleted_at is null order by position, created_at, id").bind(agreement).fetch_all(&mut *tx.c).await?) }

const OPS: &[&str] = &["equals", "not_equals", "contains", "filled", "empty", "greater", "less"];
pub fn options(v: &Value) -> Vec<String> { v.as_array().into_iter().flatten().filter_map(|o| o.as_str().or_else(|| o["id"].as_str())).map(str::to_string).collect() }

// ── recipients ──

pub async fn recipient(tx: &mut Tx, _a: &Agreement, b: &mut Body, old: Option<&Value>) -> Result<()> {
    if changes(b, old, "contact_id") && let Some(c) = b.get("contact_id").and_then(id) {
        let (name, email, phone): (String, Option<String>, Option<String>) = sqlx::query_as("select name, email, phone from contacts where id = $1").bind(c).fetch_one(&mut *tx.c).await?;
        fill(b, old, "name", Some(name)); fill(b, old, "email", email); fill(b, old, "phone", phone);
    }
    if changes(b, old, "user_id") && let Some(u) = b.get("user_id").and_then(id) {
        let (name, email): (String, String) = sqlx::query_as("select name, email from users where id = $1").bind(u).fetch_one(&mut *tx.c).await?;
        fill(b, old, "name", Some(name)); fill(b, old, "email", Some(email));
    }
    if let Some(e) = text(b, "email") { let e = e.trim().to_string(); if !e.is_empty() && !crate::auth::valid_email(&e) { return field("email", "Enter a valid email address"); } b.insert("email".into(), if e.is_empty() { Value::Null } else { e.into() }); }
    if text(b, "name").is_some_and(|n| n.len() > 200 || n.chars().any(char::is_control)) { return field("name", "Enter a name of at most 200 characters"); }
    if after(b, old, "sign_order").as_i64().is_some_and(|n| !(1..=1000).contains(&n)) { return field("sign_order", "Order starts at 1"); }
    super::rules::country(b, "country")?; super::rules::language(b, "language")
}
fn fill(b: &mut Body, old: Option<&Value>, k: &str, v: Option<String>) { if after(b, old, k).as_str().is_none_or(str::is_empty) && let Some(v) = v { b.insert(k.into(), v.into()); } }

// ── definitions ──

pub async fn definition(tx: &mut Tx, a: &Agreement, b: &mut Body, old: Option<&Value>) -> Result<()> {
    if let Some(r) = b.get("recipient_id").and_then(id) && !access::recipients(tx, a.id).await?.iter().any(|x| x.id == r && x.must_finish()) { return field("recipient_id", "Choose a signer or approver of this agreement"); }
    shape(&Value::Object(["kind", "options", "page", "x", "y", "w", "h", "condition", "validation", "label"].iter().map(|k| (k.to_string(), after(b, old, k).clone())).collect()))
}
/// Checks that hold for a field in an agreement and in a template alike.
pub fn shape(f: &Value) -> Result<()> {
    let kind = f["kind"].as_str().unwrap_or_default();
    if kind == "payment" { return field("kind", "Payment fields aren't available"); }
    if f["label"].as_str().is_some_and(|l| l.len() > 500) { return field("label", "Keep the label under 500 characters"); }
    if matches!(kind, "radio" | "select" | "multi_select") && options(&f["options"]).is_empty() { return field("options", "Add at least one option"); }
    if f["options"].as_array().is_some_and(|o| o.len() > 500) { return field("options", "At most 500 options"); }
    if f["page"].as_i64().is_some_and(|p| p < 1) { return field("page", "Pages start at 1"); }
    for (at, size) in [("x", "w"), ("y", "h")] {
        let n = |k: &str| f[k].as_f64().or_else(|| dec(&f[k]).and_then(|d| d.to_string().parse().ok()));
        if n(at).is_some_and(|v| !(0.0..=1.0).contains(&v)) || n(size).is_some_and(|v| v <= 0.0 || v > 1.0) || n(at).zip(n(size)).is_some_and(|(a, s)| a + s > 1.001) { return field(at, "Fields must lie on the page: positions are fractions from 0 to 1"); }
    }
    let c = &f["condition"];
    if !c.is_null() && c != &json!({}) && (id(&c["field_id"]).is_none() || !c["op"].as_str().is_some_and(|o| OPS.contains(&o))) { return field("condition", format!("Send {{field_id, op, value}}; op is one of {}", OPS.join(", "))); }
    let v = &f["validation"];
    if !v.is_null() && !v.is_object() { return field("validation", "Send {pattern, min, max, message}"); }
    if let Some(p) = v["pattern"].as_str().filter(|p| !p.is_empty()) && pattern(p).is_none() { return field("validation", "That pattern isn't a valid regular expression"); }
    Ok(())
}
/// The regex crate runs in linear time, so a pattern can't be used to stall the server.
fn pattern(p: &str) -> Option<regex::Regex> { regex::RegexBuilder::new(&format!("^(?:{p})$")).size_limit(1 << 20).build().ok() }

/// Replaces the recipients of a draft. Rows keep their id when they have one, so fields can point at them.
pub async fn put_recipients(tx: &mut Tx, a: &Agreement, rows: Vec<Value>) -> Result<()> {
    if rows.len() > 100 { return bad("At most 100 recipients"); }
    let mut kept = vec![];
    for (i, row) in rows.into_iter().enumerate() {
        let Value::Object(mut b) = row else { return bad("Each recipient must be an object") };
        let code = b.remove("access_code"); b.remove("has_access_code");
        if !b.contains_key("position") { b.insert("position".into(), json!(i)); }
        let rid = upsert(tx, a, "agreement_recipients", b, &kept).await.map_err(|e| at("recipients", i, e))?;
        if let Some(c) = code { set_code(tx, rid, c.as_str()).await.map_err(|e| at("recipients", i, e))?; }
        kept.push(rid);
    }
    drop_others(tx, a, "agreement_recipients", &kept).await?;
    sqlx::query("update agreement_fields set recipient_id = null where agreement_id = $1 and recipient_id is not null and not (recipient_id = any($2))").bind(a.id).bind(&kept).execute(&mut *tx.c).await?;
    Ok(())
}
pub async fn put_fields(tx: &mut Tx, a: &Agreement, rows: Vec<Value>) -> Result<()> {
    if rows.len() > 1000 { return bad("At most 1000 fields"); }
    let mut kept = vec![];
    for (i, row) in rows.into_iter().enumerate() {
        let Value::Object(mut b) = row else { return bad("Each field must be an object") };
        if !b.contains_key("position") { b.insert("position".into(), json!(i)); }
        kept.push(upsert(tx, a, "agreement_fields", b, &kept).await.map_err(|e| at("fields", i, e))?);
    }
    drop_others(tx, a, "agreement_fields", &kept).await?;
    for f in of(tx, a.id).await? { if let Some(c) = f.condition.as_ref().and_then(|c| id(&c["field_id"])) && (c == f.id || !kept.contains(&c)) { return field("condition", format!("“{}” depends on a field that isn't there", f.name())); } }
    Ok(())
}
fn at(what: &str, i: usize, e: Error) -> Error { match e { Error::Field { field, message } => Error::Field { field: format!("{what}.{i}.{field}"), message }, e => e } }
async fn drop_others(tx: &mut Tx, a: &Agreement, table: &str, kept: &[Uuid]) -> Result<()> { sqlx::query(&format!("update {table} set deleted_at = now() where agreement_id = $1 and deleted_at is null and not (id = any($2))")).bind(a.id).bind(kept).execute(&mut *tx.c).await?; Ok(()) }
async fn upsert(tx: &mut Tx, a: &Agreement, key: &str, mut b: Body, seen: &[Uuid]) -> Result<Uuid> {
    let r = crud::resource(key)?;
    let given = b.remove("id").filter(|v| !v.is_null()).map(|v| id(&v).ok_or_else(|| Error::Field { field: "id".into(), message: "`id` must be a UUID".into() })).transpose()?;
    if given.is_some_and(|g| seen.contains(&g)) { return field("id", "Listed twice"); }
    // Rows come back as they were read; what people can't set is ignored rather than refused.
    b.retain(|k, _| r.field(k).is_some_and(|f| !f.readonly));
    b.insert("agreement_id".into(), json!(a.id));
    let old: Option<Value> = match given { Some(g) => sqlx::query_scalar(&format!("select to_jsonb(t) - 'org_id' from {key} t where id = $1 and agreement_id = $2 and deleted_at is null")).bind(g).bind(a.id).fetch_optional(&mut *tx.c).await?, None => None };
    if old.is_none() { b.retain(|_, v| !v.is_null()); }
    crud::validate(tx, r, &mut b, old.is_none()).await?;
    if key == "agreement_fields" { definition(tx, a, &mut b, old.as_ref()).await?; } else { recipient(tx, a, &mut b, old.as_ref()).await?; }
    match (old, given) {
        (Some(_), Some(g)) => crud::write_raw(tx, r, Some(g), &b).await,
        (_, g) => {
            let new = crud::write_raw(tx, r, None, &b).await?;
            let Some(g) = g else { return Ok(new) };
            if sqlx::query_scalar::<_, bool>(&format!("select exists (select 1 from {key} where id = $1)")).bind(g).fetch_one(&mut *tx.c).await? { return field("id", "That id is taken"); }
            sqlx::query(&format!("update {key} set id = $2 where id = $1")).bind(new).bind(g).execute(&mut *tx.c).await?; Ok(g)
        }
    }
}
/// The code itself is never stored, so it can't be shown again.
pub async fn set_code(tx: &mut Tx, recipient: Uuid, code: Option<&str>) -> Result<()> {
    match code.map(str::trim).filter(|c| !c.is_empty()) {
        None => { sqlx::query("delete from agreement_codes where recipient_id = $1").bind(recipient).execute(&mut *tx.c).await?; }
        Some(c) if !(6..=100).contains(&c.chars().count()) => return field("access_code", "Use 6 to 100 characters"),
        Some(c) => { let h = crate::auth::hash_secret(c.into()).await?; sqlx::query("insert into agreement_codes (recipient_id, access_code_hash) values ($1, $2) on conflict (recipient_id) do update set access_code_hash = excluded.access_code_hash").bind(recipient).bind(h).execute(&mut *tx.c).await?; }
    }
    Ok(())
}

// ── answers ──

pub type Answers = HashMap<Uuid, Value>;
pub fn is_empty(v: &Value) -> bool { match v { Value::Null => true, Value::String(s) => s.trim().is_empty(), Value::Array(a) => a.is_empty(), Value::Bool(b) => !b, _ => false } }

/// Whether a field applies. One that depends on a hidden field sees it as empty; fields depending on each other in a
/// circle never apply.
pub fn applies(f: &Field, all: &[Field], answers: &Answers) -> bool { applies_in(f, all, answers, &mut HashSet::new()) }
fn applies_in(f: &Field, all: &[Field], answers: &Answers, seen: &mut HashSet<Uuid>) -> bool {
    let Some(c) = f.condition.as_ref().filter(|c| !c.is_null() && *c != &json!({})) else { return true };
    if !seen.insert(f.id) { return false; }
    let Some(on) = id(&c["field_id"]).and_then(|i| all.iter().find(|x| x.id == i)) else { return false };
    let shown = applies_in(on, all, answers, seen);
    let v = if shown { answers.get(&on.id).cloned().unwrap_or(Value::Null) } else { Value::Null };
    let want = &c["value"];
    let text = |v: &Value| match v { Value::String(s) => s.trim().to_lowercase(), Value::Null => String::new(), v => v.to_string() };
    let same = match &v { Value::Bool(b) => text(want) == b.to_string(), Value::Null if on.kind == "checkbox" => text(want) == "false", v => text(v) == text(want) };
    match c["op"].as_str().unwrap_or_default() {
        "equals" => same, "not_equals" => !same,
        "contains" => v.as_array().map_or_else(|| text(&v).contains(&text(want)), |a| a.iter().any(|x| text(x) == text(want))),
        "filled" => !is_empty(&v), "empty" => is_empty(&v),
        op => match (dec(&v), dec(want)) { (Some(a), Some(b)) => if op == "greater" { a > b } else { a < b }, _ => false },
    }
}

/// Checks one answer and returns it as it is kept. Empty answers become null. Pictures and files are handled by the caller.
pub fn check(f: &Field, v: &Value) -> Result<Value> {
    let wrong = |m: String| field(&format!("fields.{}", f.id), f.validation.as_ref().and_then(|v| v["message"].as_str()).filter(|m| !m.is_empty()).map_or(m, str::to_string));
    if f.kind != "checkbox" && is_empty(v) { return Ok(Value::Null); }
    let s = v.as_str().map(|s| s.trim().replace('\0', ""));
    let out: Value = match (f.kind.as_str(), &s) {
        ("text" | "full_name" | "company", Some(s)) if s.chars().count() <= 1000 && !s.contains('\n') => s.as_str().into(),
        ("long_text", Some(s)) if s.chars().count() <= 20_000 => s.as_str().into(),
        ("email", Some(s)) => { if !crate::auth::valid_email(s) { return wrong("Enter a valid email address".into()); } s.as_str().into() }
        ("phone", Some(s)) => { if s.len() > 40 || s.chars().filter(char::is_ascii_digit).count() < 5 || !s.chars().all(|c| c.is_ascii_digit() || " +-()./x".contains(c)) { return wrong("Enter a valid phone number".into()); } s.as_str().into() }
        ("date", Some(s)) => match s.parse::<chrono::NaiveDate>() { Ok(d) => d.to_string().into(), Err(_) => return wrong("Enter a date".into()) },
        ("number", _) => match dec(v) { Some(d) => d.normalize().to_string().into(), None => return wrong("Enter a number".into()) },
        ("checkbox", _) => match v { Value::Bool(b) => (*b).into(), Value::Null => false.into(), _ => return wrong("Send true or false".into()) },
        ("radio" | "select", Some(s)) => { if !options(&f.options).contains(s) { return wrong("Choose one of the options".into()); } s.as_str().into() }
        ("multi_select", _) => { let o = options(&f.options); match v.as_array().filter(|a| a.len() <= o.len() && a.iter().all(|x| x.as_str().is_some_and(|x| o.iter().any(|y| y == x)))) { Some(a) => a.clone().into(), None => return wrong("Choose from the options".into()) } }
        _ => return wrong(format!("This doesn't fit “{}”", f.name())),
    };
    if let Some(rule) = &f.validation {
        let size = match f.kind.as_str() { "number" => dec(&out), "text" | "long_text" | "full_name" | "company" => s.as_ref().map(|s| s.chars().count().into()), _ => None };
        if let Some(n) = size {
            let what = if f.kind == "number" { "" } else { " characters" };
            if let Some(lo) = dec(&rule["min"]).filter(|lo| n < *lo) { return wrong(format!("At least {lo}{what}")); }
            if let Some(hi) = dec(&rule["max"]).filter(|hi| n > *hi) { return wrong(format!("At most {hi}{what}")); }
        }
        if let (Some(p), Some(s)) = (rule["pattern"].as_str().filter(|p| !p.is_empty()), &s) && pattern(p).is_some_and(|p| !p.is_match(s)) { return wrong(format!("“{}” isn't in the expected format", f.name())); }
    }
    Ok(out)
}
/// The answer as text on paper. `label` of an option rather than its id.
pub fn shown(f: &Field, v: &Value) -> String {
    let label = |s: &str| f.options.as_array().into_iter().flatten().find(|o| o["id"] == s).and_then(|o| o["label"].as_str()).unwrap_or(s).to_string();
    match v { Value::String(s) if matches!(f.kind.as_str(), "radio" | "select") => label(s), Value::String(s) => s.clone(), Value::Array(a) => a.iter().filter_map(Value::as_str).map(label).collect::<Vec<_>>().join(", "), Value::Null => String::new(), v => v.to_string() }
}
/// What a field starts with for this person.
pub fn initial(f: &Field, r: &Recipient, company: Option<&str>, today: chrono::NaiveDate) -> Value {
    match (f.kind.as_str(), &f.default_value) {
        ("date", Some(d)) if d == "today" => today.to_string().into(),
        (_, Some(d)) if !is_empty(d) && !f.is_file() => check(f, d).unwrap_or(Value::Null),
        ("full_name", _) => r.name.clone().into(), ("email", _) => json!(r.email), ("company", _) => json!(company), _ => Value::Null,
    }
}
pub fn answers(v: &Value) -> Answers { v.as_object().map(|m: &Map<String, Value>| m.iter().filter_map(|(k, v)| Some((k.parse().ok()?, v.clone()))).collect()).unwrap_or_default() }

#[cfg(test)]
mod tests {
    use super::*;
    fn f(kind: &str, extra: Value) -> Field {
        Field { id: extra["id"].as_str().and_then(|s| s.parse().ok()).unwrap_or_else(Uuid::new_v4), recipient_id: None, kind: kind.into(), label: "L".into(), required: true, options: extra["options"].clone(), default_value: None, value: None, page: None, x: None, y: None, w: None, h: None, node_id: None, condition: extra.get("condition").cloned(), validation: extra.get("validation").cloned(), position: 0.0 }
    }
    #[test]
    fn values() {
        assert_eq!(check(&f("number", json!({"validation": {"min": 1, "max": 5}})), &json!("5.0")).unwrap(), "5"); assert!(check(&f("number", json!({"validation": {"max": 5}})), &json!(6)).is_err());
        assert!(check(&f("text", json!({"validation": {"pattern": "[A-Z]{2}\\d+"}})), &json!("xAB12")).is_err()); assert!(check(&f("text", json!({"validation": {"pattern": "[A-Z]{2}\\d+"}})), &json!("AB12")).is_ok());
        assert!(check(&f("select", json!({"options": ["a", {"id": "b", "label": "B"}]})), &json!("c")).is_err()); assert!(check(&f("date", json!({})), &json!("2026-02-30")).is_err());
        assert_eq!(check(&f("checkbox", json!({})), &Value::Null).unwrap(), false); assert!(check(&f("email", json!({})), &json!("x")).is_err()); assert!(check(&f("text", json!({})), &json!({"a": 1})).is_err());
    }
    #[test]
    fn conditions() {
        let (a, b, c) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let fs = [f("checkbox", json!({"id": a})), f("text", json!({"id": b, "condition": {"field_id": a, "op": "equals", "value": true}})), f("text", json!({"id": c, "condition": {"field_id": b, "op": "filled"}}))];
        let mut ans: Answers = [(b, json!("x"))].into();
        assert!(!applies(&fs[1], &fs, &ans)); assert!(!applies(&fs[2], &fs, &ans), "an answer in a hidden field doesn't count");
        ans.insert(a, json!(true)); assert!(applies(&fs[1], &fs, &ans) && applies(&fs[2], &fs, &ans));
        let ring = [f("text", json!({"id": a, "condition": {"field_id": b, "op": "empty"}})), f("text", json!({"id": b, "condition": {"field_id": a, "op": "empty"}}))]; applies(&ring[0], &ring, &ans);
    }
}
