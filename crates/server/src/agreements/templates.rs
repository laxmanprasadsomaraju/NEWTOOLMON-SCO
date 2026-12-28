//! Templates, and every way to start an agreement from something that exists.
use super::{access::{self, Agreement}, fields, plain};
use crate::{business::{convert::id_of, documents, util::id}, crud, ctx::{App, Ctx, Tx}, error::{Error, Result, field, not_found}};
use axum::{Json, extract::Path, http::StatusCode};
use keystead_core::caps::{Access, Module};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use uuid::Uuid;

/// Roles stand for people who are chosen later; every field belongs to one.
pub fn check_shape(roles: &Value, fields: &Value) -> Result<()> {
    let roles = roles.as_array().cloned().unwrap_or_default(); let keys: Vec<&str> = roles.iter().filter_map(|r| r["key"].as_str()).collect();
    if keys.len() != roles.len() || keys.iter().any(|k| k.is_empty() || k.len() > 40 || !k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')) { return field("roles", "Every role needs a key of letters, digits and underscores"); }
    if keys.iter().enumerate().any(|(i, k)| keys[..i].contains(k)) { return field("roles", "Each role key can be used once"); }
    for (i, f) in fields.as_array().into_iter().flatten().enumerate() {
        fields::shape(f).map_err(|e| match e { Error::Field { field, message } => Error::Field { field: format!("fields.{i}.{field}"), message }, e => e })?;
        if !f["role_key"].is_null() && !f["role_key"].as_str().is_some_and(|k| keys.contains(&k)) { return field(&format!("fields.{i}.role_key"), "Choose one of the template's roles"); }
    }
    Ok(())
}

/// Template settings that become fields of the agreement.
const SETTINGS: &[&str] = &["kind", "document_type", "ordered", "reminders", "subject", "message", "redirect_url", "governing_law", "language", "signature_level", "provider_id", "renewal_months", "notice_days", "auto_renew", "kickoff", "visibility"];
const LINKS: &[&str] = &["company_id", "contact_id", "deal_id", "project_id", "document_id"];

#[derive(Default, Clone, Deserialize)] #[serde(default)]
pub struct Start { pub template_id: Option<Uuid>, pub title: Option<String>, pub recipients: Vec<Value>, pub values: Option<Value>, #[serde(flatten)] pub more: Map<String, Value> }
pub async fn load(tx: &mut Tx, id: Uuid) -> Result<Value> { tx.who.need(Module::Agreements, Access::Read)?; sqlx::query_scalar("select to_jsonb(t) from agreement_templates t where id = $1 and deleted_at is null").bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("template")) }

/// A draft from a template. `recipients` name the people for its roles; `values` fill `{{custom.…}}`.
pub async fn start(tx: &mut Tx, t: &Value, s: &Start) -> Result<Uuid> {
    let mut b = Map::new();
    for k in SETTINGS { if let Some(v) = t["settings"].get(*k).filter(|v| !v.is_null()) { b.insert((*k).into(), v.clone()); } }
    for k in LINKS.iter().chain(SETTINGS).chain(&["expires_at", "effective_date", "end_date", "tags"]) { if let Some(v) = s.more.get(*k).filter(|v| !v.is_null()) { b.insert((*k).into(), v.clone()); } }
    b.insert("title".into(), s.title.as_deref().map(str::trim).filter(|t| !t.is_empty()).or(t["name"].as_str()).unwrap_or("Agreement").into());
    b.insert("format".into(), t["format"].clone()); b.insert("content".into(), t["content"].clone()); b.insert("template_id".into(), t["id"].clone());
    if let Some(v) = &s.values { b.insert("variables".into(), v.clone()); }
    let row = crud::insert(tx, crud::resource("agreements")?, Value::Object(b)).await?; let aid = id_of(&row)?;
    if let Some(f) = id(&t["file_id"]) { let f = copy_file(tx, f, aid).await?; sqlx::query("update agreements set file_id = $2 where id = $1").bind(aid).bind(f).execute(&mut *tx.c).await?; }
    let a = access::lock(tx, aid).await?;
    let mut people = vec![]; let mut by_role: HashMap<String, Uuid> = HashMap::new(); let mut given = s.recipients.clone();
    let contact: Option<Value> = sqlx::query_scalar("select jsonb_build_object('contact_id', id) from contacts where id = $1 and deleted_at is null").bind(a.contact_id).fetch_optional(&mut *tx.c).await?;
    for (i, role) in t["roles"].as_array().into_iter().flatten().enumerate() {
        let key = role["key"].as_str().unwrap_or_default().to_string(); let rid = Uuid::new_v4(); by_role.insert(key.clone(), rid);
        let mut r = json!({"id": rid, "role_key": key, "sign_order": role["order"].as_i64().unwrap_or(i as i64 + 1), "auth": role["auth"].as_str().unwrap_or("link"), "role": role["role"].as_str().unwrap_or("signer"), "meaning": role["meaning"].as_str().unwrap_or("signed"), "position": i});
        let person = match given.iter().position(|g| g["role_key"] == role["key"]) { Some(p) => Some(given.remove(p)),
            // Obvious people are filled in: us is whoever starts it, the client is the linked contact.
            None if key == "us" || (key == "client" && t["builtin"] == true && t["roles"].as_array().is_some_and(|r| r.iter().any(|r| r["key"] == "freelancer"))) => tx.who.user.map(|u| json!({"user_id": u})), None if key == "client" => contact.clone(), None => None };
        for (k, v) in person.as_ref().and_then(Value::as_object).into_iter().flatten() { if !v.is_null() && k != "id" && k != "role_key" { r[k] = v.clone(); } }
        people.push(r);
    }
    if let Some(g) = given.iter().find(|g| g["role_key"].is_string()) { return field("recipients", format!("The template has no role “{}”", g["role_key"].as_str().unwrap_or(""))); }
    people.extend(given); fields::put_recipients(tx, &a, people).await?;
    let fs = copy_fields(t["fields"].as_array().cloned().unwrap_or_default(), |f| f["role_key"].as_str().and_then(|k| by_role.get(k)).copied());
    fields::put_fields(tx, &a, fs).await?; Ok(aid)
}
/// A draft from a template for a colleague, who takes the first role that isn't ours.
pub async fn for_person(tx: &mut Tx, template: Uuid, user: Uuid) -> Result<Uuid> {
    let t = load(tx, template).await?; let role = t["roles"].as_array().into_iter().flatten().find(|r| r["key"] != "us").map(|r| r["key"].clone()); let mut p = json!({"user_id": user}); if let Some(k) = role { p["role_key"] = k; }
    start(tx, &t, &Start { recipients: vec![p], ..Default::default() }).await
}
/// Fields under new ids, with conditions still pointing at each other.
fn copy_fields(fs: Vec<Value>, owner: impl Fn(&Value) -> Option<Uuid>) -> Vec<Value> {
    let ids: HashMap<String, Uuid> = fs.iter().filter_map(|f| Some((f["id"].as_str()?.to_string(), Uuid::new_v4()))).collect();
    fs.into_iter().map(|mut f| {
        let r = owner(&f); f["recipient_id"] = json!(r); if let Some(m) = f.as_object_mut() { m.remove("role_key"); m.remove("value"); }
        if let Some(n) = f["id"].as_str().and_then(|i| ids.get(i)) { f["id"] = json!(n); }
        if let Some(n) = f["condition"]["field_id"].as_str().and_then(|i| ids.get(i)) { f["condition"]["field_id"] = json!(n); } f
    }).collect()
}
async fn copy_file(tx: &mut Tx, f: Uuid, to: Uuid) -> Result<Uuid> { Ok(sqlx::query_scalar("insert into files (object_type, object_id, name, mime, size, storage_key, sha256) select 'agreement', $2, name, mime, size, storage_key, sha256 from files where id = $1 returning id").bind(f).bind(to).fetch_one(&mut *tx.c).await?) }

async fn answer(mut tx: Tx, id: Uuid) -> Result<(StatusCode, Json<Value>)> { let v = plain::full(&mut tx, id).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(v))) }
pub async fn from_template_h(ctx: Ctx, Json(b): Json<Start>) -> Result<(StatusCode, Json<Value>)> {
    let Some(t) = b.template_id else { return field("template_id", "Choose a template") };
    let mut tx = ctx.tx().await?; let t = load(&mut tx, t).await?; let id = start(&mut tx, &t, &b).await?; answer(tx, id).await
}
pub async fn from_document_h(ctx: Ctx, Path(doc): Path<Uuid>) -> Result<(StatusCode, Json<Value>)> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Finance, Access::Read)?; let d = documents::load(&mut tx, doc).await?;
    let t = json!({"name": d.title.clone().filter(|t| !t.trim().is_empty()).unwrap_or_else(|| d.name()), "format": "rich", "settings": {"kind": "proposal", "document_type": "sales"}, "roles": [{"key": "client", "name": "Client", "order": 1}]});
    let (content, fs) = blocks(&json!([["h1", "{{agreement.title}}"], ["p", "Prepared for {{company.name}} by {{org.name}} on {{today}}."], ["quote"], ["p", "By signing you accept this offer and order the services and prices above."], ["sign", "client", "{{company.name}}"]]));
    let mut t = t; t["content"] = content; t["fields"] = fs;
    let more = Map::from_iter([("document_id".to_string(), json!(doc)), ("company_id".into(), json!(d.company_id)), ("contact_id".into(), json!(d.contact_id)), ("deal_id".into(), json!(d.deal_id)), ("project_id".into(), json!(d.project_id))]);
    let id = start(&mut tx, &t, &Start { more, ..Default::default() }).await?; answer(tx, id).await
}

async fn as_template(tx: &mut Tx, a: &Agreement) -> Result<Value> {
    let row: Value = sqlx::query_scalar("select to_jsonb(a) from agreements a where id = $1").bind(a.id).fetch_one(&mut *tx.c).await?;
    let rs = access::recipients(tx, a.id).await?; let mut keys: HashMap<Uuid, String> = HashMap::new();
    for (i, r) in rs.iter().enumerate() { let k = r.role_key.clone().filter(|k| !k.is_empty() && !keys.values().any(|x| x == k)).unwrap_or_else(|| format!("person_{}", i + 1)); keys.insert(r.id, k); }
    let fs: Vec<Value> = sqlx::query_scalar("select to_jsonb(f) - 'org_id' - 'custom' - 'created_by' - 'created_at' - 'updated_at' - 'deleted_at' - 'value' - 'agreement_id' from agreement_fields f where agreement_id = $1 and deleted_at is null order by position").bind(a.id).fetch_all(&mut *tx.c).await?;
    let settings: Map<String, Value> = SETTINGS.iter().filter(|k| !row[**k].is_null()).map(|k| (k.to_string(), row[*k].clone())).collect();
    Ok(json!({"name": a.title, "format": a.format, "content": a.content, "file_id": a.file_id, "settings": settings,
        "roles": rs.iter().map(|r| json!({"key": keys[&r.id], "name": r.role_key.clone().unwrap_or_else(|| r.name.clone()), "order": r.sign_order, "auth": r.auth, "role": r.role, "meaning": r.meaning})).collect::<Vec<_>>(),
        "fields": fs.into_iter().map(|mut f| { f["role_key"] = json!(id(&f["recipient_id"]).and_then(|r| keys.get(&r))); if let Some(m) = f.as_object_mut() { m.remove("recipient_id"); } f }).collect::<Vec<_>>()}))
}
pub async fn duplicate_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<(StatusCode, Json<Value>)> {
    let mut tx = ctx.tx().await?; let a = access::load(&mut tx, id).await?; let mut t = as_template(&mut tx, &a).await?; t["name"] = format!("{} (copy)", a.title).into();
    let rs = access::recipients(&mut tx, id).await?;
    let recipients = t["roles"].as_array().into_iter().flatten().zip(&rs).map(|(k, r)| json!({"role_key": k["key"], "name": r.name, "email": r.email, "phone": r.phone, "user_id": r.user_id, "contact_id": r.contact_id, "country": r.country, "language": r.language})).collect();
    let row = json!({"company_id": a.company_id, "contact_id": a.contact_id, "deal_id": a.deal_id, "project_id": a.project_id});
    // The quote stays behind when it was accepted with the original; a new one is linked by hand.
    let mut more = row.as_object().cloned().unwrap_or_default();
    if let Some(d) = a.document_id && tx.who.can(Module::Finance, Access::Read) && !matches!(documents::load(&mut tx, d).await.map(|d| d.status).as_deref(), Ok("accepted" | "closed" | "void") | Err(_)) { more.insert("document_id".into(), json!(d)); }
    let new = start(&mut tx, &t, &Start { recipients, values: Some(a.variables.clone()), more, ..Default::default() }).await?; answer(tx, new).await
}
#[derive(Default, Deserialize)] #[serde(default)] pub struct Save { name: Option<String>, category: Option<String> }
pub async fn save_h(ctx: Ctx, Path(id): Path<Uuid>, crate::business::actions::Maybe(b): crate::business::actions::Maybe<Save>) -> Result<(StatusCode, Json<Value>)> {
    let mut tx = ctx.tx().await?; let a = access::load(&mut tx, id).await?; access::need_change(&tx, &a)?; let mut t = as_template(&mut tx, &a).await?;
    if let Some(n) = b.name.filter(|n| !n.trim().is_empty()) { t["name"] = n.into(); } t["category"] = json!(b.category); let file = t["file_id"].take();
    let row = crud::insert(&mut tx, crud::resource("agreement_templates")?, t).await?;
    if let Some(f) = crate::business::util::id(&file) { let tid = id_of(&row)?; let f = copy_file(&mut tx, f, tid).await?; sqlx::query("update files set object_type = 'agreement_template' where id = $1").bind(f).execute(&mut *tx.c).await?; sqlx::query("update agreement_templates set file_id = $2 where id = $1").bind(tid).bind(f).execute(&mut *tx.c).await?; }
    let v = crud::fetch(&mut tx, crud::resource("agreement_templates")?, id_of(&row)?).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(v)))
}

// ── ready-made ones ──

/// Short notation of our own templates: `["p", text]`, `["sign", role, party]`, `["ask", role, kind, label]` and so on.
fn blocks(b: &Value) -> (Value, Value) {
    let (mut out, mut fields): (Vec<Value>, Vec<Value>) = (vec![], vec![]);
    let text = |s: &str| json!({"type": "text", "text": s});
    let mut place = |role: &str, kind: &str, label: &str, required: bool| { let n = format!("f{}", fields.len() + 1); let mut f = json!({"id": Uuid::new_v4(), "role_key": role, "kind": kind, "label": label, "required": required, "node_id": n, "position": fields.len()}); if kind == "date" { f["default_value"] = "today".into(); } fields.push(f); json!({"type": "field", "attrs": {"id": n}}) };
    for x in b.as_array().into_iter().flatten() {
        let s = |i: usize| x[i].as_str().unwrap_or_default();
        match s(0) {
            "h1" | "h2" => out.push(json!({"type": "heading", "attrs": {"level": if s(0) == "h1" { 1 } else { 2 }}, "content": [text(s(1))]})),
            "li" => { let li = json!({"type": "listItem", "content": [{"type": "paragraph", "content": [text(s(1))]}]}); match out.last_mut().filter(|l| l["type"] == "bulletList") { Some(l) => if let Some(c) = l["content"].as_array_mut() { c.push(li); }, None => out.push(json!({"type": "bulletList", "content": [li]})) } }
            "quote" => out.push(json!({"type": "quote_table"})),
            "ask" | "maybe" => { let f = place(s(1), s(2), s(3), s(0) == "ask"); out.push(json!({"type": "paragraph", "content": [text(&format!("{}: ", s(3))), f]})); }
            "check" => { let f = place(s(1), "checkbox", s(2), true); out.push(json!({"type": "paragraph", "content": [f, text(&format!(" {}", s(2)))]})); }
            "sign" => { out.push(json!({"type": "heading", "attrs": {"level": 3}, "content": [text(s(2))]}));
                for (k, l) in [("full_name", "Name"), ("date", "Date"), ("signature", "Signature")] { let f = place(s(1), k, l, true); out.push(json!({"type": "paragraph", "content": [text(&format!("{l}: ")), f]})); } }
            _ => out.push(json!({"type": "paragraph", "content": [text(s(1))]})),
        }
    }
    (json!({"type": "doc", "content": out}), fields.into())
}
/// Adds the ready-made templates and consent wording an organisation doesn't have yet.
pub async fn seed(tx: &mut Tx) -> Result<()> {
    let all: Vec<Value> = serde_json::from_str(include_str!("../../data/agreement_templates.json")).map_err(|e| Error::Internal(e.into()))?;
    for t in all {
        let (content, fs) = blocks(&t["body"]);
        sqlx::query("insert into agreement_templates (name, description, category, format, content, roles, fields, settings, builtin, created_by) select $1, $2, $3, 'rich', $4, $5, $6, $7, true, null where not exists (select 1 from agreement_templates where name = $1 and builtin)")
            .bind(t["name"].as_str()).bind(t["description"].as_str()).bind(t["category"].as_str()).bind(content).bind(&t["roles"]).bind(fs).bind(json!({"kind": t["kind"], "document_type": t["document_type"], "needs_legal_review": true})).execute(&mut *tx.c).await?;
    }
    super::texts::seed(tx).await
}
/// Organisations made before agreements existed get the same start.
pub async fn seed_missing(app: &App) -> Result<()> {
    let mut c = Tx::all_orgs(&app.pool).await?; let orgs: Vec<Uuid> = sqlx::query_scalar("select id from orgs o where not exists (select 1 from agreement_templates t where t.org_id = o.id and t.builtin)").fetch_all(&mut *c).await?; drop(c);
    for o in orgs { let mut tx = Tx::begin(&app.pool, crate::ctx::Who::system(o, "system")).await?; seed(&mut tx).await?; tx.commit().await?; } Ok(())
}

#[cfg(test)]
mod tests {
    use super::{*, super::content};
    #[test]
    fn ready_made_templates_hold_together() {
        let all: Vec<Value> = serde_json::from_str(include_str!("../../data/agreement_templates.json")).unwrap(); assert_eq!(all.len(), 6);
        for t in all { let (c, f) = blocks(&t["body"]); check_shape(&t["roles"], &f).unwrap(); content::clean(&c).unwrap(); assert_eq!(content::nodes(&c, "field").len(), f.as_array().unwrap().len());
            for r in t["roles"].as_array().unwrap() { assert!(f.as_array().unwrap().iter().any(|f| f["kind"] == "signature" && f["role_key"] == r["key"]), "{}", t["name"]); } }
    }
}
