//! What generic CRUD may do to agreements and the things around them.
use super::{access::{self, Agreement}, content, fields};
use crate::{business::util::{Body, after, changes, id, in_order, next_number, org, range, text}, ctx::Tx, error::{Error, Result, bad, field}, platform::{self, richtext}};
use chrono::Datelike;
use keystead_core::{caps::{Access, Module}, registry::Resource};
use serde_json::{Value, json};
use uuid::Uuid;

pub const LANGUAGES: &[&str] = &["en", "de", "fr", "es", "it", "nl", "pl", "pt", "hi", "ja", "ko", "zh", "id", "ar"];
/// Fields that describe the agreement rather than being part of it, so they stay open after sending.
const OPEN: &[&str] = &["owner_id", "collaborator_ids", "visibility", "tags", "custom", "company_id", "contact_id", "deal_id", "project_id", "effective_date", "end_date", "auto_renew", "renewal_months", "notice_days", "reminders", "kickoff"];

pub async fn before_write(tx: &mut Tx, r: &Resource, b: &mut Body, old: Option<&Value>) -> Result<()> {
    match r.key {
        "agreements" => agreement(tx, b, old).await,
        "agreement_recipients" => { let a = parent_draft(tx, b, old).await?; fields::recipient(tx, &a, b, old).await }
        "agreement_fields" => { let a = parent_draft(tx, b, old).await?; fields::definition(tx, &a, b, old).await }
        "obligations" => { let a = parent(tx, b, old).await?; access::need_change(tx, &a)?; if let Some(o) = old { again(tx, b, o).await?; } Ok(()) }
        "agreement_templates" => template(tx, b, old).await,
        "clauses" => {
            if old.is_some_and(|o| o["locked"] == true) && !tx.who.manages() { return Err(Error::Forbidden("Only managers can change a locked clause".into())); }
            if let Some(c) = b.get("content") { let c = content::clean(c)?; content::check_pictures(tx, &c).await?; b.insert("content_text".into(), richtext::to_text(&c).into()); b.insert("content".into(), c); }
            Ok(())
        }
        "rooms" => room(tx, b, old),
        "room_entries" => entry(tx, b, old).await,
        "signing_providers" => {
            if let Some(u) = text(b, "base_url") { let u = web_address("base_url", u)?; b.insert("base_url".into(), u.into()); }
            if b.get("levels").and_then(Value::as_array).is_some_and(|l| l.iter().any(|l| !matches!(l.as_str(), Some("advanced" | "qualified")))) { return field("levels", "Levels are advanced and qualified"); }
            country(b, "country")
        }
        "disclosures" => disclosure(tx, b, old).await,
        "documents" => quote_in_use(tx, b, old).await,
        _ => Ok(()),
    }
}
/// A PDF chosen for an agreement or template belongs to it from then on, so everyone who may see one may open the other.
pub async fn after_write(tx: &mut Tx, r: &Resource, row: Uuid) -> Result<()> {
    if matches!(r.key, "agreements" | "agreement_templates") {
        sqlx::query(&format!("update files set object_type = $2, object_id = $1 where object_id is null and id = (select file_id from {} where id = $1)", r.key)).bind(row).bind(r.singular).execute(&mut *tx.c).await?;
    }
    Ok(())
}
/// Finishing a recurring duty opens the next one.
async fn again(tx: &mut Tx, b: &Body, old: &Value) -> Result<()> {
    if b.get("status").is_none_or(|s| s != "done") || old["status"] != "open" { return Ok(()); }
    let months = match after(b, Some(old), "recurring").as_str() { Some("monthly") => 1, Some("quarterly") => 3, Some("yearly") => 12, _ => return Ok(()) };
    let Some(due) = after(b, Some(old), "due_date").as_str().and_then(|d| d.get(..10)?.parse::<chrono::NaiveDate>().ok()) else { return Ok(()) };
    sqlx::query("insert into obligations (agreement_id, title, owner_id, due_date, recurring) select agreement_id, $2, owner_id, $3, $4 from obligations where id = $1")
        .bind(id(&old["id"])).bind(after(b, Some(old), "title").as_str()).bind(due.checked_add_months(chrono::Months::new(months))).bind(after(b, Some(old), "recurring").as_str()).execute(&mut *tx.c).await?;
    Ok(())
}
pub async fn before_delete(tx: &mut Tx, r: &Resource, row: Uuid, old: &Value) -> Result<()> {
    match r.key {
        "agreements" => {
            let a = access::edit(tx, row).await?;
            if a.out() { return Err(Error::Conflict("People are signing this. Void it first.".into())); }
            if a.status == "completed" { return Err(Error::Conflict("Signed agreements are kept. A retention rule can remove them when their time is over.".into())); }
            Ok(())
        }
        "agreement_recipients" | "agreement_fields" => parent_draft(tx, &Body::new(), Some(old)).await.map(|_| ()),
        "obligations" => { let a = parent(tx, &Body::new(), Some(old)).await?; access::need_change(tx, &a) }
        "agreement_templates" if old["builtin"] == true => Err(Error::Conflict("Ready-made templates can't be deleted. Archive it instead.".into())),
        "clauses" if old["locked"] == true && !tx.who.manages() => Err(Error::Forbidden("Only managers can delete a locked clause".into())),
        "rooms" => room(tx, &mut Body::new(), Some(old)),
        "room_entries" => own_room(tx, id(&old["room_id"])).await,
        "documents" => quote_in_use(tx, &mut Body::from_iter([("status".to_string(), json!("deleted"))]), Some(old)).await,
        _ => Ok(()),
    }
}

async fn parent(tx: &mut Tx, b: &Body, old: Option<&Value>) -> Result<Agreement> {
    if old.is_some() && changes(b, old, "agreement_id") { return field("agreement_id", "It can't move to another agreement"); }
    let Some(a) = id(after(b, old, "agreement_id")) else { return field("agreement_id", "`agreement_id` is required") };
    access::lock(tx, a).await
}
async fn parent_draft(tx: &mut Tx, b: &Body, old: Option<&Value>) -> Result<Agreement> { let a = parent(tx, b, old).await?; access::need_change(tx, &a)?; access::need_draft(&a)?; Ok(a) }

pub fn web_address(k: &str, u: &str) -> Result<String> {
    let u = u.trim().trim_end_matches('/');
    if u.len() < 2000 && (u.starts_with("https://") || u.starts_with("http://")) && url::Url::parse(u).is_ok_and(|u| u.host().is_some()) { Ok(u.into()) } else { field(k, "Enter a full address starting with https://") }
}
pub fn country(b: &mut Body, k: &str) -> Result<()> {
    let Some(c) = text(b, k) else { return Ok(()) };
    let c = c.trim().to_uppercase();
    if c.is_empty() { b.insert(k.into(), Value::Null); return Ok(()); }
    let (land, region) = c.split_once('-').unwrap_or((&c, "XX"));
    if land.len() != 2 || !land.bytes().all(|b| b.is_ascii_uppercase()) || !(1..=3).contains(&region.len()) || !region.bytes().all(|b| b.is_ascii_alphanumeric()) { return field(k, "Use a two-letter country code, with a region if it matters: DE, US-NY"); }
    b.insert(k.into(), c.into()); Ok(())
}
pub fn language(b: &Body, k: &str) -> Result<()> { match text(b, k) { Some(l) if !l.is_empty() && !LANGUAGES.contains(&l) => field(k, format!("Choose one of {}", LANGUAGES.join(", "))), _ => Ok(()) } }

async fn agreement(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    let me = tx.who.user;
    match old {
        None => {
            if !b.contains_key("owner_id") { b.insert("owner_id".into(), json!(me)); }
            let year = org(tx).await?.today.year();
            b.insert("number".into(), next_number(tx, "agreements", None, "AG", year).await?.into());
        }
        Some(o) => {
            let Some(aid) = id(&o["id"]) else { return Err(Error::Unauthorized) };
            let a = access::edit(tx, aid).await?;
            if b.keys().any(|k| changes(b, old, k) && !OPEN.contains(&k.as_str())) { access::need_draft(&a)?; }
        }
    }
    if let Some(c) = b.get("content") { let mut c = content::clean(c)?; content::restore_locked(tx, &mut c).await?; content::check_pictures(tx, &c).await?; b.insert("content".into(), c); }
    if let Some(v) = b.get("variables") { let ok = v.as_object().is_some_and(|m| m.len() <= 500 && m.iter().all(|(k, v)| k.len() <= 60 && !v.is_object() && v.to_string().len() <= 20_000)); if !ok { return field("variables", "Send {name: value} with plain values"); } }
    country(b, "governing_law")?; language(b, "language")?;
    if let Some(u) = text(b, "redirect_url").filter(|u| !u.is_empty()) { web_address("redirect_url", u)?; }
    in_order(b, old, "effective_date", "end_date")?; range(b, "renewal_months", 1, 120)?; range(b, "notice_days", 0, 3650)?;
    if let Some(r) = b.get("reminders") { let n = |k: &str, lo, hi| r[k].is_null() || r[k].as_i64().is_some_and(|n| (lo..=hi).contains(&n)); if !r.is_object() || !n("first_days", 1, 365) || !n("every_days", 1, 365) || !n("max", 0, 50) { return field("reminders", "Send {first_days, every_days, max}; days from 1 to 365, at most 50 reminders"); } }
    if b.get("kickoff").is_some_and(|k| !k.is_object() || !["create_project", "with_tasks", "with_bookings", "maximum"].iter().all(|x| k[*x].is_null() || k[*x].is_boolean()) || !(k["billing"].is_null() || k["billing"] == "fixed" || k["billing"] == "time_materials") || !(k["template_id"].is_null() || id(&k["template_id"]).is_some())) { return field("kickoff", "Send {create_project, template_id?, with_tasks?, with_bookings?, billing?, maximum?}"); }
    if changes(b, old, "document_id") && let Some(d) = b.get("document_id").and_then(id) {
        if !tx.who.can(Module::Finance, Access::Read) { return Err(Error::Forbidden("Linking a quote needs access to finance".into())); }
        let d = crate::business::documents::load(tx, d).await?;
        if !matches!(d.kind.as_str(), "quote" | "order" | "contract") { return field("document_id", "Only quotes, orders and contracts can be signed"); }
        if matches!(d.status.as_str(), "accepted" | "closed" | "void") { return field("document_id", format!("{} is already {}", d.name(), d.status)); }
    }
    if changes(b, old, "file_id") && let Some(f) = b.get("file_id").and_then(id) { own_file(tx, f, "agreement", old).await?; }
    // Whoever hands an agreement over keeps seeing it, or the change would lock them out of their own request.
    if !tx.who.manages() && let Some(me) = me {
        let mine = after(b, old, "visibility") == "team" || id(after(b, old, "owner_id")) == Some(me) || after(b, old, "collaborator_ids").as_array().is_some_and(|a| a.iter().any(|c| id(c) == Some(me)));
        if !mine { let mut c = after(b, old, "collaborator_ids").as_array().cloned().unwrap_or_default(); c.push(json!(me)); b.insert("collaborator_ids".into(), c.into()); }
    }
    if let Some(c) = b.get("collaborator_ids") {
        let ids: Vec<Uuid> = c.as_array().into_iter().flatten().filter_map(id).collect();
        let n: i64 = sqlx::query_scalar("select count(distinct user_id) from memberships where org_id = cur_org() and user_id = any($1)").bind(&ids).fetch_one(&mut *tx.c).await?;
        if n as usize != c.as_array().map_or(0, Vec::len) { return field("collaborator_ids", "Choose members of this organisation, each once"); }
    }
    Ok(())
}
/// Pointing at a file makes it readable to everyone who sees the agreement, so it has to be the caller's to share.
async fn own_file(tx: &mut Tx, f: Uuid, ty: &str, old: Option<&Value>) -> Result<()> {
    if tx.who.system { return Ok(()); }
    let mime: Option<String> = sqlx::query_scalar("select mime from files where id = $1 and deleted_at is null and ((object_type = $2 and object_id = $3) or created_by = cur_user())").bind(f).bind(ty).bind(old.and_then(|o| id(&o["id"]))).fetch_optional(&mut *tx.c).await?;
    if mime.as_deref() == Some("application/pdf") { Ok(()) } else { field("file_id", "Upload a PDF first") }
}

async fn template(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    if old.is_some_and(|o| o["builtin"] == true) && b.keys().any(|k| k != "archived" && changes(b, old, k)) { return Err(Error::Conflict("Ready-made templates can't be changed. Duplicate it and change the copy.".into())); }
    if let Some(c) = b.get("content") { let mut c = content::clean(c)?; content::restore_locked(tx, &mut c).await?; content::check_pictures(tx, &c).await?; b.insert("content".into(), c); }
    if changes(b, old, "file_id") && let Some(f) = b.get("file_id").and_then(id) { own_file(tx, f, "agreement_template", old).await?; }
    super::templates::check_shape(after(b, old, "roles"), after(b, old, "fields"))
}

fn room(tx: &Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    let me = json!(tx.who.user);
    match old {
        None => { if !b.contains_key("owner_id") { b.insert("owner_id".into(), me); } }
        Some(o) => if !tx.who.manages() && o["owner_id"] != me && o["created_by"] != me { return Err(Error::Forbidden("Only the room's owner and managers can change it".into())); },
    }
    Ok(())
}
pub async fn own_room(tx: &mut Tx, room_id: Option<Uuid>) -> Result<()> {
    tx.who.need(Module::Agreements, Access::Write)?;
    let row: Option<Value> = sqlx::query_scalar("select to_jsonb(r) from rooms r where id = $1 and deleted_at is null").bind(room_id).fetch_optional(&mut *tx.c).await?;
    match row { Some(r) => room(tx, &mut Body::new(), Some(&r)), None => Err(crate::error::not_found("room")) }
}
async fn entry(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    if old.is_some() && changes(b, old, "room_id") { return field("room_id", "It can't move to another room"); }
    own_room(tx, id(after(b, old, "room_id"))).await?;
    let kind = after(b, old, "kind").as_str().unwrap_or_default().to_string(); let rid = id(after(b, old, "ref_id"));
    if let Some(u) = text(b, "url").filter(|u| !u.is_empty()) { web_address("url", u)?; }
    if kind == "link" && after(b, old, "url").as_str().is_none_or(str::is_empty) { return field("url", "Enter the address"); }
    if matches!(kind.as_str(), "agreement" | "document" | "file") {
        // A room shows this to people outside, so whoever adds it must be able to open it themselves.
        let Some(r) = rid else { return field("ref_id", "Choose what to show") };
        if old.is_none() || changes(b, old, "ref_id") || changes(b, old, "kind") {
            let ok = if kind == "file" { crate::boards::files::may_open(tx, r).await? } else { platform::visible(tx, &kind, r).await? };
            if !ok { return field("ref_id", "That doesn't exist or you can't open it"); }
        }
        if after(b, old, "title").as_str().is_none_or(str::is_empty) { let t = if kind == "file" { sqlx::query_scalar("select name from files where id = $1").bind(r).fetch_one(&mut *tx.c).await? } else { platform::title_of(tx, &kind, r).await? }; b.insert("title".into(), t.into()); }
    }
    Ok(())
}

/// Wording people agreed to is never edited: new wording is a new version.
async fn disclosure(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    language(b, "language")?;
    if old.is_some() && (changes(b, old, "text") || changes(b, old, "language")) { return Err(Error::Conflict("People may have agreed to this wording. Add a new version instead.".into())); }
    if text(b, "text").is_some_and(|t| t.len() > 20_000) { return bad("That text is too long"); }
    let lang = after(b, old, "language").as_str().unwrap_or_default().to_string();
    if old.is_none() {
        let v: i32 = sqlx::query_scalar("select coalesce(max(version), 0) + 1 from disclosures where language = $1").bind(&lang).fetch_one(&mut *tx.c).await?;
        b.insert("version".into(), v.into()); if !b.contains_key("active") { b.insert("active".into(), true.into()); }
    }
    if b.get("active") == Some(&Value::Bool(true)) { sqlx::query("update disclosures set active = false where language = $1 and active").bind(&lang).execute(&mut *tx.c).await?; }
    Ok(())
}

/// While people are signing a quote it stays exactly as they see it. The signing engine passes by setting `app.signing`;
/// everyone else has to void the agreement first.
async fn quote_in_use(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    let Some(doc) = old.and_then(|o| id(&o["id"])) else { return Ok(()) };
    let viewed = text(b, "status") == Some("viewed");
    if !b.keys().any(|k| changes(b, old, k) && !matches!(k.as_str(), "owner_id" | "deal_id" | "project_id" | "custom") && !(k == "status" && viewed)) { return Ok(()); }
    let (number, signing): (Option<String>, bool) = sqlx::query_as("select quote_lock($1), coalesce(current_setting('app.signing', true) = 'on', false)").bind(doc).fetch_one(&mut *tx.c).await?;
    match number { Some(n) if !signing => Err(Error::Conflict(format!("This is part of agreement {n}, which is out for signature. Void or revise that first."))), _ => Ok(()) }
}
