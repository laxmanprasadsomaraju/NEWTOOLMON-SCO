//! Which email domains are an organisation's own, shown by a record only whoever runs the domain can set.
use super::owner;
use crate::{ctx::{App, Ctx, Tx, Who}, error::{Error, Result, bad, field, not_found}, platform};
use axum::{Json, Router, extract::Path, http::StatusCode, routing::{delete, get, post}};
use futures::future::BoxFuture;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/org/domains", get(list).post(add)).route("/org/domains/{id}", delete(remove)).route("/org/domains/{id}/verify", post(verify)) }

/// Looks up TXT records. A trait, so tests can answer for domains nobody owns.
pub trait Txt: Send + Sync { fn txt<'a>(&'a self, name: &'a str) -> BoxFuture<'a, std::result::Result<Vec<String>, String>>; }
/// The resolver this machine is set up with.
pub struct Dns;
impl Txt for Dns {
    fn txt<'a>(&'a self, name: &'a str) -> BoxFuture<'a, std::result::Result<Vec<String>, String>> { Box::pin(async move {
        let r = hickory_resolver::TokioResolver::builder_tokio().and_then(|b| b.build()).map_err(|e| e.to_string())?;
        match tokio::time::timeout(std::time::Duration::from_secs(10), r.txt_lookup(format!("{name}."))).await {
            Err(_) => Err("no answer in time".into()),
            Ok(Err(e)) if e.is_nx_domain() || e.is_no_records_found() => Ok(vec![]),
            Ok(Err(e)) => Err(e.to_string()),
            Ok(Ok(l)) => Ok(l.answers().iter().filter_map(|r| match &r.data { hickory_resolver::proto::rr::RData::TXT(t) => Some(t.txt_data.iter().map(|b| String::from_utf8_lossy(b)).collect::<String>()), _ => None }).collect()),
        }
    }) }
}

/// Lowercase, in the form DNS uses. None for anything that isn't a domain somebody could own.
pub fn clean(s: &str) -> Option<String> {
    let s = s.trim().trim_start_matches('@').trim_end_matches('.');
    let Ok(url::Host::Domain(d)) = url::Host::parse(s) else { return None };
    let ok = d.len() <= 253 && d.contains('.') && d.split('.').all(|l| !l.is_empty() && l.len() <= 63 && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') && !l.starts_with('-') && !l.ends_with('-'));
    ok.then_some(d)
}
pub fn of(email: &str) -> Option<String> { email.rsplit_once('@').and_then(|(_, d)| clean(d)) }
pub async fn ours(tx: &mut Tx, email: &str) -> Result<bool> {
    let Some(d) = of(email) else { return Ok(false) };
    Ok(sqlx::query_scalar("select exists(select 1 from org_domains where domain = $1 and verified_at is not null)").bind(d).fetch_one(&mut *tx.c).await?)
}

const SHOW: &str = "jsonb_build_object('id', id, 'domain', domain, 'verified_at', verified_at, 'checked_at', checked_at, 'record_name', '_keystead-verify.' || domain, 'record_value', 'keystead-verify=' || token, 'people', (select count(*) from memberships m join users u on u.id = m.user_id where m.org_id = cur_org() and m.active and lower(split_part(u.email, '@', 2)) = domain))";
async fn list(ctx: Ctx) -> Result<Json<Value>> {
    ctx.who.admin()?; let mut tx = ctx.tx().await?;
    let rows: Vec<Value> = sqlx::query_scalar(&format!("select {SHOW} from org_domains order by domain")).fetch_all(&mut *tx.c).await?;
    Ok(Json(json!({"data": rows})))
}
#[derive(Deserialize)] struct New { domain: String }
async fn add(ctx: Ctx, Json(b): Json<New>) -> Result<(StatusCode, Json<Value>)> {
    owner(&ctx)?;
    let Some(d) = clean(&b.domain) else { return field("domain", "Enter a domain such as example.com") };
    let mut tx = ctx.tx().await?;
    let n: i64 = sqlx::query_scalar("select count(*) from org_domains").fetch_one(&mut *tx.c).await?; if n >= 100 { return bad("An organisation can have up to 100 domains"); }
    let row: Option<Value> = sqlx::query_scalar(&format!("insert into org_domains (domain, token) values ($1, $2) on conflict (org_id, domain) do nothing returning {SHOW}")).bind(&d).bind(hex::encode(rand::random::<[u8; 16]>())).fetch_optional(&mut *tx.c).await?;
    let Some(row) = row else { return field("domain", "That domain is already on the list") };
    let id = row["id"].as_str().and_then(|s| s.parse().ok()).unwrap_or_default();
    platform::audit(&mut tx, "created", "domain", id, &d, json!({})).await?; tx.commit().await?;
    Ok((StatusCode::CREATED, Json(row)))
}
async fn remove(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> {
    owner(&ctx)?; let mut tx = ctx.tx().await?;
    let d: Option<String> = sqlx::query_scalar("delete from org_domains where id = $1 returning domain").bind(id).fetch_optional(&mut *tx.c).await?;
    platform::audit(&mut tx, "deleted", "domain", id, &d.ok_or_else(|| not_found("Domain"))?, json!({})).await?; tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
async fn verify(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    owner(&ctx)?; ctx.app.limits.take("dns", &ctx.who.org.to_string(), 30, 600)?;
    let mut tx = ctx.tx().await?;
    let row: Option<(String, String)> = sqlx::query_as("select domain, token from org_domains where id = $1").bind(id).fetch_optional(&mut *tx.c).await?; drop(tx);
    let (domain, token) = row.ok_or_else(|| not_found("Domain"))?; let name = format!("_keystead-verify.{domain}");
    let found = ctx.app.dns.txt(&name).await.map_err(|e| { tracing::warn!(error = %e, "domain check"); Error::Bad("The domain's name servers couldn't be asked. Try again in a moment.".into()) })?;
    let says = |t: &str| found.iter().any(|r| r.trim() == format!("keystead-verify={t}"));
    if !says(&token) {
        let mut tx = ctx.tx().await?; sqlx::query("update org_domains set checked_at = now() where id = $1").bind(id).execute(&mut *tx.c).await?; tx.commit().await?;
        return field("domain", if found.is_empty() { format!("There is no TXT record at {name} yet. New records can take up to an hour to be seen everywhere.") } else { format!("The TXT record at {name} has another value than the one shown here") });
    }
    // A domain can change hands. Whoever can set the record now has it; while the previous holder's record is still there, neither can push the other out.
    let mut c = Tx::all_orgs(&ctx.app.pool).await?;
    let held: Option<(Uuid, Uuid, String)> = sqlx::query_as("select id, org_id, token from org_domains where domain = $1 and verified_at is not null and org_id <> $2 for update").bind(&domain).bind(ctx.who.org).fetch_optional(&mut *c).await?;
    if let Some((theirs, org, t)) = held {
        if says(&t) { return Err(Error::Conflict("Another organisation on this server has verified this domain, and its record is still in place. Remove that record first if the domain is yours now.".into())); }
        sqlx::query("update org_domains set verified_at = null where id = $1").bind(theirs).execute(&mut *c).await?; c.commit().await?;
        let mut tx = Tx::begin(&ctx.app.pool, Who::system(org, "system")).await?;
        platform::audit(&mut tx, "lost", "domain", theirs, &domain, json!({})).await?; tx.commit().await?;
    } else { c.commit().await?; }
    let mut tx = ctx.tx().await?;
    let row: Value = sqlx::query_scalar(&format!("update org_domains set verified_at = coalesce(verified_at, now()), checked_at = now() where id = $1 returning {SHOW}")).bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Domain"))?;
    platform::audit(&mut tx, "verified", "domain", id, &domain, json!({})).await?; tx.commit().await?;
    Ok(Json(row))
}

#[cfg(test)]
mod tests {
    #[test]
    fn domains_are_compared_in_one_form() {
        assert_eq!(super::clean(" @Example.COM. ").as_deref(), Some("example.com")); assert_eq!(super::clean("bücher.example").as_deref(), Some("xn--bcher-kva.example"));
        for bad in ["localhost", "a b.com", "10.0.0.1", "", "_x.example.com", "-a.com", "http://a.com", "a.com/x"] { assert_eq!(super::clean(bad), None, "{bad}"); }
        assert_eq!(super::of("\"a@evil.com\"@corp.com").as_deref(), Some("corp.com"));
    }
}
