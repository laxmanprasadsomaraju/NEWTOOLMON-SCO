//! The text of an agreement: which blocks it may contain, locked clauses, and variables such as `{{company.name}}`.
use super::access::Agreement;
use keystead_core::caps::{Access, Module};
use crate::{business::util::id, ctx::Tx, error::Result, platform::richtext};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

const BLOCKS: &[&str] = &["field", "quote_table", "clause", "page_break"];
pub const HIDDEN: &str = "•••";
pub fn empty() -> Value { json!({"type": "doc", "content": [{"type": "paragraph"}]}) }
/// Cleans a document. `{}` counts as empty.
pub fn clean(v: &Value) -> Result<Value> { if v.is_null() || v == &json!({}) { return Ok(empty()); } richtext::sanitize_with(v, BLOCKS, 2_000_000) }

/// Every node of a type, in reading order.
pub fn nodes<'a>(v: &'a Value, ty: &str) -> Vec<&'a Value> {
    let mut out = if v["type"] == ty { vec![v] } else { vec![] };
    for c in v["content"].as_array().into_iter().flatten() { out.extend(nodes(c, ty)); }
    out
}
/// Locked clauses always carry the library's wording: whatever was typed into them is put back.
pub async fn restore_locked(tx: &mut Tx, v: &mut Value) -> Result<()> {
    let ids: Vec<Uuid> = nodes(v, "clause").iter().filter_map(|c| id(&c["attrs"]["clause_id"])).collect();
    if ids.is_empty() { return Ok(()); }
    let locked: Vec<(Uuid, Value, String)> = sqlx::query_as("select id, content, name from clauses where id = any($1) and locked").bind(ids).fetch_all(&mut *tx.c).await?;
    fn walk(v: &mut Value, locked: &[(Uuid, Value, String)]) {
        if v["type"] == "clause" && let Some(c) = id(&v["attrs"]["clause_id"]).and_then(|i| locked.iter().find(|l| l.0 == i)) {
            v["content"] = c.1["content"].clone(); v["attrs"]["locked"] = true.into(); v["attrs"]["name"] = c.2.clone().into(); return;
        }
        for c in v.get_mut("content").and_then(Value::as_array_mut).into_iter().flatten() { walk(c, locked); }
    }
    walk(v, &locked); Ok(())
}

/// Known names with their values; `None` is a name without a value yet.
pub type Values = BTreeMap<String, Option<String>>;
/// Replaces `{{name}}`. Names that are unknown or empty stay as they are and are reported.
pub fn fill(text: &str, vals: &Values, missing: &mut BTreeSet<String>) -> String {
    let (mut out, mut rest) = (String::with_capacity(text.len()), text);
    while let Some(i) = rest.find("{{") {
        let Some(j) = rest[i..].find("}}") else { break };
        let key = rest[i + 2..i + j].trim();
        out.push_str(&rest[..i]);
        match vals.get(key).and_then(Option::as_ref).filter(|v| !v.trim().is_empty()) { Some(v) => out.push_str(v), None => { missing.insert(key.to_string()); out.push_str(&rest[i..i + j + 2]); } }
        rest = &rest[i + j + 2..];
    }
    // A name broken up by formatting can't be read as one, and must not go out as braces.
    if let Some(i) = rest.find("{{") { missing.insert(rest[i..].chars().take(40).collect()); }
    out.push_str(rest); out
}
pub fn fill_doc(v: &Value, vals: &Values, missing: &mut BTreeSet<String>) -> Value {
    fn walk(v: &mut Value, vals: &Values, missing: &mut BTreeSet<String>) {
        if v["type"] == "text" && let Some(t) = v["text"].as_str() { let t = fill(t, vals, missing); v["text"] = t.into(); }
        for c in v.get_mut("content").and_then(Value::as_array_mut).into_iter().flatten() { walk(c, vals, missing); }
    }
    let mut v = v.clone(); walk(&mut v, vals, missing); v
}

/// Values for this agreement from the records it points at. Without `money`, figures are masked.
pub async fn values(tx: &mut Tx, a: &Agreement, money: bool) -> Result<Values> {
    let rows: Value = sqlx::query_scalar("select jsonb_build_object(
        'company', (select jsonb_build_object('name', name, 'email', email, 'phone', phone, 'website', website, 'vat_number', vat_number, 'reg_number', reg_number, 'address', address) from companies where id = $1),
        'contact', (select jsonb_build_object('name', name, 'first_name', first_name, 'last_name', last_name, 'email', email, 'phone', phone, 'position', position) from contacts where id = $2),
        'deal', (select jsonb_build_object('name', name, 'value', to_char(value, 'FM999G999G999G990D00') || ' ' || coalesce(currency, (select base_currency from orgs where id = cur_org()))) from deals where id = $3),
        'project', (select jsonb_build_object('name', name, 'number', number, 'start_date', start_date, 'due_date', due_date) from projects where id = $4),
        'document', (select jsonb_build_object('number', number, 'title', title, 'currency', currency, 'issue_date', issue_date, 'due_date', due_date, 'subtotal', to_char(subtotal, 'FM999G999G999G990D00') || ' ' || currency, 'tax_total', to_char(tax_total, 'FM999G999G999G990D00') || ' ' || currency, 'total', to_char(total, 'FM999G999G999G990D00') || ' ' || currency) from documents where id = $5),
        'owner', (select jsonb_build_object('name', name, 'email', email, 'title', title) from users where id = $6),
        'org', (select jsonb_build_object('name', name, 'address', settings->'branding'->'address', 'vat_number', settings->'branding'->'vat_number') from orgs where id = cur_org()), 'today', org_today(),
        'agreement', (select jsonb_build_object('title', title, 'number', number, 'effective_date', effective_date, 'end_date', end_date, 'notice_days', notice_days, 'renewal_months', renewal_months, 'governing_law', governing_law) from agreements where id = $7))")
        .bind(a.company_id).bind(a.contact_id).bind(a.deal_id).bind(a.project_id).bind(a.document_id).bind(a.owner_id).bind(a.id).fetch_one(&mut *tx.c).await?;
    let mut out = Values::new();
    for (group, v) in rows.as_object().into_iter().flatten() {
        if let Some(m) = v.as_object() { for (k, v) in m { out.insert(format!("{group}.{k}"), shown(v)); } } else if group == "today" { out.insert("today".into(), shown(v)); }
    }
    if !money { for (k, v) in out.iter_mut() { if matches!(k.as_str(), "deal.value" | "document.subtotal" | "document.tax_total" | "document.total") && v.is_some() { *v = Some(HIDDEN.into()); } } }
    for r in super::access::recipients(tx, a.id).await? {
        let Some(k) = r.role_key.filter(|k| !k.is_empty()) else { continue };
        out.insert(format!("recipient.{k}.name"), Some(r.name)); out.insert(format!("recipient.{k}.email"), r.email);
    }
    for (k, v) in a.variables.as_object().into_iter().flatten() { out.insert(format!("custom.{k}"), shown(v)); }
    Ok(out)
}
fn shown(v: &Value) -> Option<String> {
    match v {
        Value::Null => None, Value::String(s) => Some(s.clone()), Value::Number(n) => Some(n.to_string()), Value::Bool(b) => Some(if *b { "yes" } else { "no" }.into()),
        // Addresses are objects of lines.
        Value::Object(m) => { let s = address(m); (!s.is_empty()).then_some(s) } Value::Array(a) => Some(a.iter().filter_map(shown).collect::<Vec<_>>().join(", ")),
    }
}
fn address(m: &Map<String, Value>) -> String {
    let known = ["street", "line1", "line2", "zip", "postal_code", "city", "state", "region", "country"];
    known.iter().filter_map(|k| m.get(*k)).chain(m.iter().filter(|(k, _)| !known.contains(&k.as_str())).map(|(_, v)| v)).filter_map(Value::as_str).filter(|s| !s.trim().is_empty()).collect::<Vec<_>>().join(", ")
}

/// The file a picture in the text points to.
pub fn picture(src: &str) -> Option<Uuid> { src.split_once("/files/")?.1.split('/').next()?.parse().ok() }
/// Whether a text the caller may read shows this picture. The tables' own rules decide who may read what.
pub async fn shows_picture(tx: &mut Tx, f: Uuid) -> Result<bool> {
    if !tx.who.can(Module::Agreements, Access::Read) { return Ok(false); }
    Ok(sqlx::query_scalar("select exists (select 1 from agreements where deleted_at is null and content::text like $1 union all select 1 from agreement_templates where deleted_at is null and content::text like $1 union all select 1 from clauses where deleted_at is null and content::text like $1)").bind(format!("%/files/{f}/%")).fetch_one(&mut *tx.c).await?)
}
/// Putting a picture in a text shows it to everyone who sees the text, so whoever writes it must be able to open it, or
/// must have it in front of them already in another text.
pub async fn check_pictures(tx: &mut Tx, v: &Value) -> Result<()> {
    if tx.who.system { return Ok(()); }
    let ids: BTreeSet<Uuid> = nodes(v, "image").iter().filter_map(|n| picture(n["attrs"]["src"].as_str()?)).collect();
    for f in ids {
        if crate::boards::files::may_open(tx, f).await? { continue; }
        let known: bool = sqlx::query_scalar("select exists (select 1 from agreements where content::text like $1 union all select 1 from agreement_templates where content::text like $1 union all select 1 from clauses where content::text like $1)").bind(format!("%/files/{f}%")).fetch_one(&mut *tx.c).await?;
        if !known { return crate::error::field("content", "A picture in the text isn't available to you. Add it again."); }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn variables() {
        let v: Values = [("a.b".to_string(), Some("X".to_string())), ("c".into(), None)].into();
        let mut m = BTreeSet::new();
        assert_eq!(fill("1 {{a.b}} {{ a.b }} {{c}} {{d}}", &v, &mut m), "1 X X {{c}} {{d}}"); assert_eq!(m.iter().collect::<Vec<_>>(), ["c", "d"]);
        m.clear(); fill("{{a.", &v, &mut m); assert!(!m.is_empty(), "a broken name is reported");
        // A value isn't expanded again.
        let v: Values = [("a".to_string(), Some("{{b}}".to_string())), ("b".into(), Some("no".into()))].into(); m.clear(); assert_eq!(fill("{{a}}", &v, &mut m), "{{b}}"); assert!(m.is_empty());
    }
}
