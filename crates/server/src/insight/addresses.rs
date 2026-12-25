//! Readable addresses inside the app: `/d/<name>` leads to a dashboard or saved report, also under names it had before.
use crate::{ctx::{App, Ctx, Tx}, error::{Error, Result, field, not_found}, platform::{self, mail}};
use axum::{Json, Router, extract::{Path, Query}, routing::get};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/addresses", get(of_h).put(set_h)).route("/addresses/{name}", get(find_h)) }

/// A text as part of an address: small letters without accents, digits and single dashes.
pub fn readable(s: &str) -> String {
    let mut o = String::new(); for c in s.to_lowercase().chars() { let plain = match c { 'ä' | 'æ' => "ae", 'ö' | 'œ' => "oe", 'ü' => "ue", 'ß' => "ss", 'à' | 'á' | 'â' | 'ã' | 'å' => "a", 'ç' => "c", 'è' | 'é' | 'ê' | 'ë' => "e", 'ì' | 'í' | 'î' | 'ï' => "i", 'ñ' => "n", 'ò' | 'ó' | 'ô' | 'õ' | 'ø' => "o", 'ù' | 'ú' | 'û' => "u", _ => "" }; if !plain.is_empty() { o += plain; } else if c.is_ascii_alphanumeric() { o.push(c); } else if !o.is_empty() && !o.ends_with('-') { o.push('-'); } }
    o.chars().take(60).collect::<String>().trim_end_matches('-').to_string()
}
fn known(k: &str) -> Result<&'static str> { match k { "dashboard" => Ok("dashboard"), "saved_report" | "report" => Ok("saved_report"), _ => field("object_type", "Choose dashboard or saved_report") } }
#[derive(Deserialize)] struct Of { object_type: String, object_id: Uuid }
async fn of(tx: &mut Tx, kind: &str, id: Uuid) -> Result<Value> {
    let l: Vec<(String, bool)> = sqlx::query_as("select name, current from addresses where object_type = $1 and object_id = $2 and deleted_at is null order by current desc, created_at desc").bind(kind).bind(id).fetch_all(&mut *tx.c).await?; let now = l.iter().find(|x| x.1).map(|x| x.0.clone());
    let title = platform::title_of(tx, kind, id).await?; let url = mail::absolute(&match &now { Some(n) => format!("/d/{n}"), None => platform::path_of(kind, id, None) });
    Ok(json!({"name": now, "url": url, "before": l.iter().filter(|x| !x.1).map(|x| &x.0).collect::<Vec<_>>(), "suggested": readable(&title)}))
}
async fn of_h(ctx: Ctx, Query(q): Query<Of>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let k = known(&q.object_type)?; platform::need_visible(&mut tx, k, q.object_id).await?; Ok(Json(of(&mut tx, k, q.object_id).await?)) }
/// Where a name leads. One that leads to something the caller may not open is as good as none.
async fn find_h(ctx: Ctx, Path(name): Path<String>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let row: Option<(String, Uuid, bool)> = sqlx::query_as("select object_type, object_id, current from addresses where name = $1 and deleted_at is null").bind(name.to_lowercase()).fetch_optional(&mut *tx.c).await?;
    let none = || not_found("Page"); let (k, id, current) = row.ok_or_else(none)?; if !platform::visible(&mut tx, &k, id).await? { return Err(none()); }
    let now: Option<String> = if current { Some(name.to_lowercase()) } else { sqlx::query_scalar("select name from addresses where object_type = $1 and object_id = $2 and current").bind(&k).bind(id).fetch_optional(&mut *tx.c).await? }; Ok(Json(json!({"object_type": k, "object_id": id, "name": now})))
}
#[derive(Deserialize)] struct Set { object_type: String, object_id: Uuid, /** null: no readable address any more; the old ones still lead there. */ name: Option<String> }
async fn set_h(ctx: Ctx, Json(b): Json<Set>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let k = known(&b.object_type)?; platform::can_edit(&mut tx, k, b.object_id).await?;
    let name = b.name.map(|n| n.trim().to_lowercase()).filter(|n| !n.is_empty());
    if let Some(n) = &name { let good = readable(n); if good.len() < 2 { return field("name", "Use at least two letters or digits"); }
    if *n != good { return field("name", &format!("Use small letters, digits and single dashes, such as {good}")); }
    if n.parse::<Uuid>().is_ok() { return field("name", "Choose a name people can read"); } }
    sqlx::query("update addresses set current = false where object_type = $1 and object_id = $2 and current").bind(k).bind(b.object_id).execute(&mut *tx.c).await?;
    if let Some(n) = &name {
        // A name is free again once the page it led to is gone, or uses another one itself.
        let done = sqlx::query("insert into addresses as a (object_type, object_id, name) values ($1, $2, $3) on conflict (org_id, name) do update set object_type = $1, object_id = $2, current = true, created_by = cur_user() where a.object_id = $2 or not a.current or not (exists (select 1 from dashboards where id = a.object_id and deleted_at is null) or exists (select 1 from saved_reports where id = a.object_id and deleted_at is null))").bind(k).bind(b.object_id).bind(n).execute(&mut *tx.c).await?.rows_affected();
        if done == 0 { return Err(Error::Field { field: "name".into(), message: "Another page here already has this address. Choose a different one".into() }); }
    }
    let title = platform::title_of(&mut tx, k, b.object_id).await?; platform::audit(&mut tx, "address_changed", k, b.object_id, &title, json!({"name": name})).await?; let out = of(&mut tx, k, b.object_id).await?; tx.commit().await?; Ok(Json(out))
}
#[cfg(test)] mod tests { #[test] fn names_become_addresses() { for (a, b) in [("Sales / Q2", "sales-q2"), ("Größe & Übersicht!", "groesse-uebersicht"), ("  a--b ", "a-b"), ("売上", "")] { assert_eq!(super::readable(a), b); } } }
