//! One template to many people, and forms anyone with the link can fill in and sign.
use super::{access, content, freeze, send, templates::{self, Start}, public};
use crate::{ctx::{App, Ctx, Tx, Who, hash_token, new_token}, error::{Error, Result, bad, field, not_found}, platform::{self, limits::Client}};
use axum::{Json, extract::{Path, State}, http::StatusCode};
use keystead_core::caps::{Access, Module};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use uuid::Uuid;

// ── many at once ──

#[derive(Deserialize)] pub struct Bulk { rows: Vec<Start>, #[serde(default)] dry_run: bool, #[serde(default)] override_reason: Option<String>, #[serde(default)] request_id: Option<Uuid> }
/// Every row succeeds or fails on its own, so one wrong address doesn't hold up the rest. Repeating a request under the same
/// `request_id` answers with what the first one made and sends only the rows that failed.
pub async fn bulk_h(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Bulk>) -> Result<Json<Value>> {
    if b.rows.is_empty() || b.rows.len() > 500 { return field("rows", "Send between 1 and 500 rows"); }
    ctx.who.need(Module::Agreements, Access::Write)?; ctx.app.limits.take("bulk_send", &ctx.user.to_string(), 20, 3600)?;
    let mut out = vec![];
    for (index, r) in b.rows.iter().enumerate() {
        let mut tx = ctx.tx().await?; let t = templates::load(&mut tx, id).await?;
        let key = b.request_id.filter(|_| !b.dry_run).map(|k| format!("{id}:{k}:{index}"));
        if let Some(k) = &key {
            sqlx::query("select pg_advisory_xact_lock(hashtextextended($1, 43))").bind(k).execute(&mut *tx.c).await?;
            if let Some(aid) = sqlx::query_scalar::<_, Uuid>("select id from agreements where request_key = $1").bind(k).fetch_optional(&mut *tx.c).await? { out.push(json!({"index": index, "ok": true, "agreement_id": aid, "repeated": true})); continue; }
        }
        let made: Result<(Uuid, Vec<Value>)> = async {
            let aid = templates::start(&mut tx, &t, r).await?; let mut a = access::edit(&mut tx, aid).await?;
            let c = freeze::check(&mut tx, &ctx.app, &a).await?;
            let mut problems = c.problems.clone(); if b.override_reason.is_none() || !tx.who.manages() { problems.extend(c.stops().iter().map(|f| json!({"code": "fit", "message": f.text}))); }
            if let Some(k) = &key { sqlx::query("update agreements set request_key = $2 where id = $1").bind(aid).bind(k).execute(&mut *tx.c).await?; }
            if problems.is_empty() && !b.dry_run { send::send(&mut tx, &ctx.app, &mut a, &send::Send { override_reason: b.override_reason.clone(), ..Default::default() }).await?; }
            Ok((aid, problems))
        }.await;
        out.push(match made {
            Ok((aid, p)) if p.is_empty() => { if b.dry_run { json!({"index": index, "ok": true}) } else { tx.commit().await?; json!({"index": index, "ok": true, "agreement_id": aid}) } }
            Ok((_, p)) => json!({"index": index, "ok": false, "problems": p}),
            Err(e @ Error::Internal(_)) => { tracing::error!(error = ?e, index, "bulk send failed"); json!({"index": index, "ok": false, "problems": [{"code": "error", "message": "Something went wrong with this row"}]}) }
            Err(e) => json!({"index": index, "ok": false, "problems": [{"code": "invalid", "message": e.to_string()}]}),
        });
    }
    Ok(Json(json!({"dry_run": b.dry_run, "sent": out.iter().filter(|r| r["agreement_id"].is_string() && r["repeated"].is_null()).count(), "results": out})))
}

// ── public forms ──

struct Form { t: Value, role: Value, keys: Vec<String> }
/// What a visitor has to give. A template fits when one person comes from outside and everything else is known.
fn form(t: Value) -> Result<Form> {
    let roles = t["roles"].as_array().cloned().unwrap_or_default(); let outside: Vec<&Value> = roles.iter().filter(|r| r["key"] != "us").collect();
    let [role] = outside[..] else { return Err(Error::Conflict("A public form needs exactly one role besides “us”".into())) };
    if role["auth"].as_str().is_some_and(|a| !matches!(a, "link" | "email_code")) { return Err(Error::Conflict("Visitors can only be checked with their link or a code by mail".into())); }
    let mut names = BTreeSet::new(); content::fill_doc(&t["content"], &content::Values::new(), &mut names); let mut keys = vec![];
    for n in names {
        if let Some(k) = n.strip_prefix("custom.") { keys.push(k.to_string()); continue; }
        if !["org.", "owner.", "agreement.title", "agreement.number", "recipient.", "today"].iter().any(|p| n.starts_with(p)) { return Err(Error::Conflict(format!("A visitor can't fill in {{{{{n}}}}}. Use {{{{custom.…}}}} in the template."))); }
    }
    if t["content"].to_string().contains("\"quote_table\"") { return Err(Error::Conflict("A price table needs a quote, so it can't be a public form".into())); }
    Ok(Form { role: role.clone(), keys, t })
}
fn values(f: &Form) -> Vec<Value> { f.keys.iter().map(|k| { let l = k.replace('_', " "); let mut c = l.chars(); json!({"key": k, "label": c.next().map(|x| x.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default(), "kind": "long_text", "required": true}) }).collect() }

/// A new address each time; the one before stops working. Submissions are sent in the caller's name.
pub async fn publish_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<(StatusCode, Json<Value>)> {
    let mut tx = ctx.tx().await?; own(&mut tx, id).await?; let t = templates::load(&mut tx, id).await?; if t["archived"] == true { return Err(Error::Conflict("This template is archived".into())); }
    let name = t["name"].as_str().unwrap_or_default().to_string(); form(t)?; let token = new_token("");
    sqlx::query("insert into agreement_form_links (template_id, token_hash, run_as) values ($1, $2, $3) on conflict (template_id) do update set token_hash = excluded.token_hash, run_as = excluded.run_as, submissions = 0, created_at = now()").bind(id).bind(hash_token(&token)).bind(ctx.user).execute(&mut *tx.c).await?; crate::agents::later::mark(&mut tx, "agreement_form", id).await?;
    platform::audit(&mut tx, "shared", "agreement_template", id, &name, json!({})).await?; tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({"url": format!("{}/agreement-form/{token}", ctx.app.cfg.public_url.trim_end_matches('/'))}))))
}
async fn own(tx: &mut Tx, id: Uuid) -> Result<()> {
    tx.who.need(Module::Agreements, Access::Write)?; let by: Option<Option<Uuid>> = sqlx::query_scalar("select created_by from agreement_templates where id = $1 and deleted_at is null").bind(id).fetch_optional(&mut *tx.c).await?;
    match by { None => Err(not_found("template")), Some(b) if tx.who.manages() || (b.is_some() && b == tx.who.user) => Ok(()), _ => Err(Error::Forbidden("Only the template's author and managers can publish it".into())) }
}
pub async fn unpublish_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> {
    let mut tx = ctx.tx().await?; own(&mut tx, id).await?; sqlx::query("delete from agreement_form_links where template_id = $1").bind(id).execute(&mut *tx.c).await?;
    platform::audit(&mut tx, "unshared", "agreement_template", id, "", json!({})).await?; tx.commit().await?; Ok(StatusCode::NO_CONTENT)
}
/// Opens the form as the member who published it. When they lose access, the form closes.
async fn open(app: &App, client: &Client, token: &str) -> Result<(Tx, Form)> {
    app.limits.take("agreement_form", &client.ip, 60, 600)?;
    let mut c = Tx::all_orgs(&app.pool).await?; let row: Option<(Uuid, Uuid, Uuid)> = sqlx::query_as("select org_id, template_id, run_as from agreement_form_links where token_hash = $1").bind(hash_token(token)).fetch_optional(&mut *c).await?; drop(c);
    let Some((org, id, user)) = row else { return Err(not_found("form")) };
    let mut tx = Tx::begin(&app.pool, Who::system(org, "form")).await?; let Some(mut who) = crate::agents::later::behind_if_on(&mut tx, Some(user), "agreement_form", id).await? else { return Err(not_found("form")) };
    who.source = tx.who.source; platform::become_who(&mut tx, who).await?;
    if !tx.who.can(Module::Agreements, Access::Write) { return Err(not_found("form")); }
    let t = templates::load(&mut tx, id).await.map_err(|_| not_found("form"))?; if t["archived"] == true { return Err(not_found("form")); }
    let f = form(t).map_err(|_| not_found("form"))?; Ok((tx, f))
}
pub async fn form_h(State(app): State<App>, client: Client, Path(token): Path<String>) -> Result<Json<Value>> {
    let (mut tx, f) = open(&app, &client, &token).await?;
    Ok(Json(json!({"org": public::org(&mut tx).await?, "title": f.t["name"], "description": f.t["description"], "values": values(&f), "recipient": {"role_key": f.role["key"], "name": f.role["name"]}})))
}
#[derive(Deserialize)] pub struct Fill { name: String, email: String, #[serde(default)] values: Map<String, Value> }
/// The document goes to the address given, so nobody can sign in someone else's name by typing it here.
pub async fn submit_h(State(app): State<App>, client: Client, Path(token): Path<String>, Json(b): Json<Fill>) -> Result<(StatusCode, Json<Value>)> {
    let (name, email) = (b.name.trim(), b.email.trim().to_lowercase());
    if name.is_empty() || name.chars().count() > 200 || name.chars().any(char::is_control) { return field("name", "Enter your full name"); }
    if !crate::auth::valid_email(&email) { return field("email", "Enter a valid email address"); }
    let (mut tx, f) = open(&app, &client, &token).await?; let mut vals = Map::new();
    for k in &f.keys { let v = b.values.get(k).and_then(Value::as_str).unwrap_or("").trim(); if v.is_empty() { return field(&format!("values.{k}"), "Fill this in"); } if v.chars().count() > 5000 { return field(&format!("values.{k}"), "That is too long"); } vals.insert(k.clone(), v.into()); }
    app.limits.take("agreement_form_send", &client.ip, 10, 3600)?; app.limits.take("agreement_form_mail", &email, 5, 3600)?; let tid = f.t["id"].as_str().unwrap_or_default().to_string(); app.limits.take("agreement_form_day", &tid, 500, 86400)?;
    // The visitor signs first: they are here now.
    let mut recipients = vec![json!({"role_key": f.role["key"], "name": name, "email": email, "sign_order": 1})]; if f.t["roles"].as_array().is_some_and(|r| r.iter().any(|r| r["key"] == "us")) { recipients.push(json!({"role_key": "us", "user_id": tx.who.user, "sign_order": 2})); }
    let title = format!("{} – {name}", f.t["name"].as_str().unwrap_or_default());
    let sent: Result<()> = async { let id = templates::start(&mut tx, &f.t, &Start { title: Some(title), recipients, values: Some(vals.into()), ..Default::default() }).await?; let mut a = access::lock(&mut tx, id).await?; send::send(&mut tx, &app, &mut a, &send::Send::default()).await }.await;
    if let Err(e) = sent { tracing::warn!(error = ?e, template = tid, "a public form couldn't be sent"); return bad("This form can't be sent right now. Please tell the sender."); }
    sqlx::query("update agreement_form_links set submissions = submissions + 1 where template_id::text = $1").bind(&tid).execute(&mut *tx.c).await?; tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({"ok": true, "sent_to": email}))))
}
