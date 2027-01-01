//! Signing. The agreement row is locked from the first read to the commit, so people who finish at the same moment are
//! handled one after the other, and only the last of them completes it.
use super::{access::{self, set_status}, evidence, fields::{self, Answers, Field}, freeze, provider, public::{self, Door, Maybe}, send::{activate, as_signing}, texts};
use crate::{boards::files, business::documents, ctx::App, error::{Error, Result, bad, field}, platform::limits::Client};
use axum::{Json, extract::{Path, State}, http::HeaderMap, response::{IntoResponse, Response}};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

#[derive(Default, Deserialize)] #[serde(default)]
pub struct Finish { consent: bool, disclosure_version: Option<i32>, language: Option<String>, signature: Option<Drawn>, initials: Option<Drawn>, values: Option<Value> }
#[derive(Clone, Deserialize)] struct Drawn { method: String, #[serde(default)] text: Option<String>, #[serde(default)] image: Option<String> }

/// A signature ready to store: typed text, or the bytes of a picture that really is one.
enum Mark { Typed(String), Picture { method: String, bytes: Vec<u8>, mime: &'static str } }
async fn mark(app: &App, door: &Door, d: Option<Drawn>, what: &str) -> Result<Mark> {
    let Some(d) = d else { return field(what, format!("Add your {what}")) };
    match d.method.as_str() {
        "typed" => { let t = d.text.unwrap_or_default().trim().to_string(); if t.is_empty() || t.chars().count() > 200 || t.chars().any(char::is_control) { return field(what, format!("Type your {what}")); } Ok(Mark::Typed(t)) }
        "drawn" | "uploaded" => {
            let i = d.image.unwrap_or_default(); if i.len() > 3_000_000 { return field(what, "That picture is too large"); }
            let Some(bytes) = i.split_once(";base64,").and_then(|(_, b)| STANDARD.decode(b).ok()) else { return field(what, "Send the picture as a PNG or JPEG") };
            crate::scan::tell(app, door.link.org_id, &door.client, crate::scan::look(app, &bytes[..], what).await).await?;
            match public::sniff(&bytes).await { Ok(mime) if mime != "application/pdf" => Ok(Mark::Picture { method: d.method, bytes, mime }), _ => field(what, "Send the picture as a PNG or JPEG") }
        }
        _ => field(what, "Sign by typing, drawing or uploading"),
    }
}
async fn keep(d: &mut Door, app: &App, m: Mark, what: &str) -> Result<Value> {
    Ok(match m {
        Mark::Typed(t) => json!({"method": "typed", "text": t}),
        Mark::Picture { method, bytes, mime } => { let on = files::On { object_type: Some("agreement"), object_id: Some(d.a.id), column_key: Some("signature"), replaces: None }; let f = files::store(&mut d.tx, app, &bytes, &format!("{what}.{}", if mime == "image/png" { "png" } else { "jpg" }), mime, on).await?; json!({"method": method, "file_id": f, "sha256": evidence::sha(&bytes)}) }
    })
}

/// The answers that will be signed: what was saved, what came along now, and what fields start with.
async fn answers(d: &mut Door, given: Option<&Value>, fs: &[Field]) -> Result<Answers> {
    let saved: Option<Value> = sqlx::query_scalar("select field_values from agreement_progress where recipient_id = $1").bind(d.r.id).fetch_optional(&mut *d.tx.c).await?;
    let mut all = saved.as_ref().map(fields::answers).unwrap_or_default();
    if let Some(v) = given { let new = public::take_answers(d, v).await?; all.extend(new); }
    let company: Option<String> = sqlx::query_scalar("select name from companies where id = $1").bind(d.a.company_id).fetch_optional(&mut *d.tx.c).await?; let (_, today) = crate::platform::local_day(&mut d.tx).await?;
    for f in fs { all.entry(f.id).or_insert_with(|| fields::initial(f, &d.r, company.as_deref(), today)); }
    Ok(all)
}

pub async fn finish_h(State(app): State<App>, client: Client, Maybe(ctx): Maybe, h: HeaderMap, Path(token): Path<String>, Json(b): Json<Finish>) -> Result<Response> {
    let mut d = Door::open(&app, &token, client, &h).await?; d.need_open()?;
    if !d.r.must_finish() { return Err(Error::Conflict("There is nothing to sign here".into())); }
    if d.r.auth == "account" && ctx.as_ref().map(|c| c.user) != d.r.user_id { return Err(Error::Unauthorized); }
    if d.r.viewed_at.is_none() { return Err(Error::Conflict("Open the document before you sign it".into())); }
    if !b.consent { return field("consent", "Agree to sign electronically first"); }
    // What they agreed to must be the wording they were shown.
    let lang = b.language.clone().filter(|l| super::rules::LANGUAGES.contains(&l.as_str())).unwrap_or_else(|| d.r.lang(&d.a).to_string());
    let (version, language, text) = texts::disclosure(&mut d.tx, &lang, "", "").await?;
    if b.disclosure_version != Some(version) { return field("disclosure_version", "The wording changed. Reload the page and read it again."); }

    let own: Vec<Field> = fields::of(&mut d.tx, d.a.id).await?.into_iter().filter(|f| f.recipient_id == Some(d.r.id)).collect();
    let all = answers(&mut d, b.values.as_ref(), &own).await?;
    let shown: Vec<&Field> = own.iter().filter(|f| fields::applies(f, &own, &all)).collect();
    let has = |k: &str| shown.iter().any(|f| f.kind == k);
    let signature = if d.r.role == "signer" || has("signature") { Some(mark(&app, &d, b.signature, "signature").await?) } else { None };
    let initials = if has("initials") { Some(mark(&app, &d, b.initials, "initials").await?) } else { None };
    let mut fill: Vec<(Uuid, Value)> = vec![];
    for f in &shown {
        if matches!(f.kind.as_str(), "signature" | "initials") { continue; }
        // Checked again: the answer may come from a default, or from before a rule applied.
        let v = all.get(&f.id).cloned().unwrap_or_default(); let v = if f.is_file() { v } else { fields::check(f, &v)? };
        if f.required && fields::is_empty(&v) { return field(&format!("fields.{}", f.id), format!("“{}” is required", f.name())); }
        fill.push((f.id, v));
    }
    let signature = match signature { Some(m) => Some(keep(&mut d, &app, m, "signature").await?), None => None };
    let initials = match initials { Some(m) => Some(keep(&mut d, &app, m, "initials").await?), None => None };
    for f in &shown { match f.kind.as_str() { "signature" => fill.push((f.id, signature.clone().unwrap_or_default())), "initials" => fill.push((f.id, initials.clone().unwrap_or_default())), _ => {} } }
    let consent = json!({"version": version, "language": language, "text_sha256": evidence::sha(text.as_bytes()), "at": chrono::Utc::now(), "opened_document": true});
    let signed = Signed { fill, signature, consent };
    if d.a.signature_level != "simple" { return provider::begin(&app, d, &token, signed).await; }
    let v = apply(&mut d, signed, Value::Null).await?; d.tx.commit().await?; Ok(Json(v).into_response())
}

/// A signer's answers, checked and ready to be recorded.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Signed { pub fill: Vec<(Uuid, Value)>, pub signature: Option<Value>, pub consent: Value }
/// Records a signature and moves the agreement on. The caller holds the agreement's lock and has checked that this
/// person may sign now.
pub async fn apply(d: &mut Door, s: Signed, provider: Value) -> Result<Value> {
    let v = freeze::version(&mut d.tx, d.a.id, d.a.version).await?;
    if Some(&v.content_hash) != d.a.content_hash.as_ref() || evidence::hash_json(&v.snapshot) != v.content_hash { return Err(Error::Internal(anyhow::anyhow!("the frozen version of {} doesn't match its hash", d.a.id))); }
    record(d, &s).await?;
    let n = sqlx::query("update agreement_recipients set status = 'signed', signed_at = now(), consent = $2, signature = $3 where id = $1 and status <> 'signed'").bind(d.r.id).bind(&s.consent).bind(&s.signature).execute(&mut *d.tx.c).await?.rows_affected();
    if n != 1 { return bad("You have already signed this"); }
    // The answers themselves can be personal, so the chain holds their hash; the salt keeps short ones from being guessed.
    let answers = answers_now(&mut d.tx, d.r.id).await?; let salt = hex::encode(rand::random::<[u8; 16]>());
    let data = json!({"content_hash": v.content_hash, "pdf_sha256": v.pdf_sha256, "version": d.a.version, "auth": d.link.grant_method.clone().filter(|_| d.r.auth != "link").unwrap_or_else(|| "link".into()), "meaning": d.r.meaning, "method": s.signature.as_ref().map(|s| &s["method"]), "consent": s.consent, "answers_hash": answers_hash(&salt, &answers), "answers_salt": salt, "in_person_host": d.link.host_id.filter(|_| d.link.kind == "in_person"), "provider": provider});
    d.log("signed", data, None).await?;
    d.rs = access::recipients(&mut d.tx, d.a.id).await?;
    if d.rs.iter().any(|r| r.must_finish() && !r.finished()) {
        set_status(&mut d.tx, &mut d.a, "partially_signed").await?; activate(&mut d.tx, &d.a, false).await?;
        access::tell_owner(&mut d.tx, &d.a, &format!("{} signed {}", d.r.name, d.a.name()), None).await?;
        return Ok(json!({"state": "signed", "redirect_url": d.a.redirect_url}));
    }
    complete(d).await?; Ok(json!({"state": "completed", "redirect_url": d.a.redirect_url}))
}
/// Writes the answers into the fields, where everyone else sees them from now on.
pub async fn record(d: &mut Door, s: &Signed) -> Result<()> {
    for (id, value) in &s.fill {
        sqlx::query("update agreement_fields set value = nullif($2, 'null'::jsonb) where id = $1 and recipient_id = $3").bind(id).bind(value).bind(d.r.id).execute(&mut *d.tx.c).await?;
        // From now on the file is part of the agreement.
        if let Some(f) = value.as_str().and_then(|s| s.parse::<Uuid>().ok()) { sqlx::query("update files set object_type = 'agreement', object_id = $2 where id = $1 and object_type = 'agreement_upload' and object_id = $3").bind(f).bind(d.a.id).bind(d.r.id).execute(&mut *d.tx.c).await?; }
    }
    sqlx::query("delete from files where object_type = 'agreement_upload' and object_id = $1").bind(d.r.id).execute(&mut *d.tx.c).await?;
    sqlx::query("delete from agreement_progress where recipient_id = $1").bind(d.r.id).execute(&mut *d.tx.c).await?; Ok(())
}
pub async fn answers_now(tx: &mut crate::ctx::Tx, recipient: Uuid) -> Result<Value> { Ok(sqlx::query_scalar("select coalesce(jsonb_object_agg(id::text, value), '{}') from agreement_fields where recipient_id = $1 and value is not null").bind(recipient).fetch_one(&mut *tx.c).await?) }
pub fn answers_hash(salt: &str, answers: &Value) -> String { evidence::sha(format!("{salt}\0{}", evidence::canonical(answers)).as_bytes()) }

/// Everyone has signed. The quote is accepted here, in the same transaction; files and mails follow as a job.
async fn complete(d: &mut Door) -> Result<()> {
    sqlx::query("update agreements set completed_at = now() where id = $1").bind(d.a.id).execute(&mut *d.tx.c).await?;
    if let Some(doc) = d.a.document_id {
        let name = d.rs.iter().filter(|r| r.role == "signer").max_by_key(|r| r.signed_at).map(|r| r.name.clone()).unwrap_or_default();
        as_signing(&mut d.tx, async |tx| documents::public_decision(tx, doc, "accepted", Some(&name), None).await).await?;
    }
    set_status(&mut d.tx, &mut d.a, "completed").await?;
    evidence::append(&mut d.tx, d.a.id, evidence::Entry { kind: "completed", data: json!({"content_hash": d.a.content_hash, "version": d.a.version}), ..Default::default() }).await?;
    sqlx::query("insert into agreement_jobs (agreement_id, kind) values ($1, 'finalise')").bind(d.a.id).execute(&mut *d.tx.c).await?;
    if d.a.kickoff["create_project"] == true && d.a.document_id.is_some() { sqlx::query("insert into agreement_jobs (agreement_id, kind) values ($1, 'kickoff')").bind(d.a.id).execute(&mut *d.tx.c).await?; }
    as_signing(&mut d.tx, async |tx| crate::business::onboarding::signed(tx, d.a.id).await).await?;
    access::announce(&mut d.tx, &d.a, "signed", json!({})).await?;
    access::tell_owner(&mut d.tx, &d.a, &format!("Everyone signed {}", d.a.name()), None).await
}
