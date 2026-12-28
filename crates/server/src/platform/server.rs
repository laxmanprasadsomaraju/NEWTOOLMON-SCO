//! What an owner should know about the server itself: when it was last backed up and whether a backup was ever put back to try it, which version runs, and whether there is a newer one.
//! The scripts in `deploy/` write down what they did in `server_runs`; nothing here claims more than they checked.
use crate::{ctx::{App, Ctx, Tx}, error::{Error, Result}};
use axum::{Json, Router, extract::State, routing::{get, post}};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json};

pub fn routes() -> Router<App> { Router::new().route("/org/server", get(show).patch(change)).route("/org/server/look", post(look_h)) }
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

fn owner(ctx: &Ctx) -> Result<()> { if ctx.who.role == "owner" { Ok(()) } else { Err(Error::Forbidden("Only owners can see this".into())) } }
type RunRow = (DateTime<Utc>, Option<DateTime<Utc>>, Option<bool>, Option<i64>, Option<String>, Option<String>);
async fn last(tx: &mut Tx, kind: &str, good: bool) -> Result<Option<RunRow>> {
    Ok(sqlx::query_as("select started_at, finished_at, ok, bytes, version, detail from server_runs where kind = $1 and (ok or not $2) order by started_at desc, id desc limit 1").bind(kind).bind(good).fetch_optional(&mut *tx.c).await?)
}
/// A backup is late once half as much time again has passed as there should be between two.
pub async fn late(tx: &mut Tx, hours: u32) -> Result<bool> { Ok(!sqlx::query_scalar::<_, bool>("select exists(select 1 from server_runs where kind = 'backup' and ok and finished_at > now() - make_interval(mins => $1))").bind((hours as i32).saturating_mul(90)).fetch_one(&mut *tx.c).await?) }

async fn state(ctx: &Ctx) -> Result<Value> {
    let mut tx = ctx.tx().await?; let cfg = &ctx.app.cfg;
    // How big everything is and what went wrong is about all organisations here, so it is only said where there is one.
    let alone: bool = { let mut c = Tx::all_orgs(&ctx.app.pool).await?; sqlx::query_scalar("select count(*) = 1 from orgs").fetch_one(&mut *c).await? };
    let say = |r: Option<RunRow>| r.map_or(Value::Null, |(started, done, ok, bytes, version, detail)| json!({"started_at": started, "finished_at": done, "ok": ok, "bytes": bytes.filter(|_| alone), "version": version, "detail": detail.filter(|_| alone)}));
    let (b, good, p, u) = (last(&mut tx, "backup", false).await?, last(&mut tx, "backup", true).await?, last(&mut tx, "practice", false).await?, last(&mut tx, "update", false).await?);
    let late = late(&mut tx, cfg.backup_every_hours).await?; let on: bool = sqlx::query_scalar("select coalesce((select look_for_updates from org_security), false)").fetch_one(&mut *tx.c).await?;
    let look = last(&mut tx, "look", false).await?; let found: Option<Value> = look.as_ref().filter(|l| l.2 == Some(true)).and_then(|l| l.5.as_deref()).and_then(|d| serde_json::from_str(d).ok());
    let waiting: i64 = sqlx::query_scalar("select count(*) from erasures where written_at is null and at < now() - interval '1 minute'").fetch_one(&mut *tx.c).await?; tx.commit().await?;
    let newest = found.as_ref().and_then(|f| f["version"].as_str());
    Ok(json!({"version": VERSION, "alone": alone,
        "backup": {"last": say(b), "good": say(good), "every_hours": cfg.backup_every_hours, "late": late}, "practice": say(p), "update": say(u),
        "look": {"on": on, "at": look.as_ref().map(|l| l.0), "ok": look.as_ref().and_then(|l| l.2), "error": look.as_ref().filter(|l| l.2 == Some(false)).and_then(|l| l.5.clone()), "newest": newest, "newer": newest.is_some_and(|n| newer(n, VERSION)), "notes": found.as_ref().map(|f| f["notes"].clone()), "url": found.as_ref().map(|f| f["url"].clone()), "published_at": found.as_ref().map(|f| f["published_at"].clone())},
        "erased_waiting": waiting}))
}
async fn show(ctx: Ctx) -> Result<Json<Value>> { owner(&ctx)?; Ok(Json(state(&ctx).await?)) }
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Change { look_for_updates: bool }
async fn change(ctx: Ctx, Json(b): Json<Change>) -> Result<Json<Value>> {
    crate::security::owner(&ctx)?; let mut tx = ctx.tx().await?;
    sqlx::query("insert into org_security (look_for_updates) values ($1) on conflict (org_id) do update set look_for_updates = excluded.look_for_updates").bind(b.look_for_updates).execute(&mut *tx.c).await?;
    let org = tx.who.org; super::audit(&mut tx, "updated", "org_security", org, "", json!({"look_for_updates": b.look_for_updates})).await?; tx.commit().await?;
    Ok(Json(state(&ctx).await?))
}
async fn look_h(State(app): State<App>, ctx: Ctx) -> Result<Json<Value>> { crate::security::owner(&ctx)?; app.limits.take("look", "all", 20, 3600)?; look(&app).await?; Ok(Json(state(&ctx).await?)) }

/// Once a day, if some owner here asked for it.
pub async fn run_due(app: &App) -> Result<()> {
    let due: bool = { let mut c = Tx::all_orgs(&app.pool).await?; sqlx::query_scalar("select exists(select 1 from org_security where look_for_updates) and not exists(select 1 from server_runs where kind = 'look' and started_at > now() - interval '1 day')").fetch_one(&mut *c).await? };
    if due { look(app).await?; } Ok(())
}
/// Asks the public list of releases. The question is the same for everybody: it names neither the organisation nor this server's version.
async fn look(app: &App) -> Result<()> {
    let out = ask(app).await; let (ok, detail) = match &out { Ok(v) => (true, v.to_string()), Err(e) => (false, e.clone()) };
    let mut c = Tx::all_orgs(&app.pool).await?;
    sqlx::query("delete from server_runs where kind = 'look'").execute(&mut *c).await?;
    sqlx::query("insert into server_runs (kind, finished_at, ok, detail) values ('look', now(), $1, $2)").bind(ok).bind(detail).execute(&mut *c).await?; Ok(c.commit().await?)
}
async fn ask(app: &App) -> std::result::Result<Value, String> {
    let Some(url) = &app.cfg.releases_url else { return Err("Looking for updates is switched off on this server".into()) };
    let r = app.http.get(url).header("accept", "application/json").timeout(std::time::Duration::from_secs(10)).send().await.map_err(|_| "The list of releases can't be reached from this server".to_string())?;
    if r.status().as_u16() == 404 { return Err("No release has been published yet".into()); }
    if !r.status().is_success() { return Err(format!("The list of releases answered {}", r.status().as_u16())); }
    if r.content_length().is_some_and(|n| n > 1 << 20) { return Err("The list of releases gave an answer that makes no sense".into()); }
    let v: Value = r.json().await.map_err(|_| "The list of releases gave an answer that makes no sense".to_string())?;
    let version = v["tag_name"].as_str().map(|t| t.trim_start_matches('v').to_string()).filter(|t| parts(t).is_some()).ok_or("The newest release has no version number")?;
    let url = v["html_url"].as_str().filter(|u| u.starts_with("https://"));
    Ok(json!({"version": version, "notes": v["body"].as_str().map(|b| b.chars().take(6000).collect::<String>()), "url": url, "published_at": v["published_at"]}))
}
fn parts(v: &str) -> Option<[u64; 3]> { let mut p = v.split(['-', '+']).next()?.split('.').map(|x| x.parse().ok()); let r = [p.next()??, p.next()??, p.next().unwrap_or(Some(0))?]; p.next().is_none().then_some(r) }
fn newer(a: &str, b: &str) -> bool { parts(a) > parts(b) }

/// For `RELEASES_URL`: an https address, or `off`.
pub fn releases(v: Option<String>) -> anyhow::Result<Option<String>> {
    match v.as_deref() { Some("off") => Ok(None), None => Ok(Some("https://api.github.com/repos/laxmanprasadsomaraju/NEWTOOLMON-SCO/releases/latest".into())), Some(u) if u.starts_with("https://") || u.starts_with("http://127.0.0.1") => Ok(Some(u.into())), _ => anyhow::bail!("RELEASES_URL is an https address, or off") }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions_compare_as_numbers() { assert!(newer("0.10.0", "0.9.9") && newer("1.0", "0.9.0") && !newer("0.1.0", "0.1.0") && !newer("0.1.0", "0.2.0")); for x in ["", "x", "1", "1.x.0", "1.2.3.4"] { assert!(parts(x).is_none(), "{x}"); } assert_eq!(parts("2.3.4-rc1"), Some([2, 3, 4])); }
}
