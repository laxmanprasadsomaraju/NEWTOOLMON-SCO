//! Who opened which dashboard or saved report, and from where: in the app, with a token, through an agent, a public link or a page it is embedded in.
use crate::{ctx::{App, Ctx, Tx}, error::Result, platform, security};
use axum::{Json, Router, extract::{Path, Query}, http::StatusCode, routing::get};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/saved_reports/{id}/opens", get(report_h).post(seen_h)).route("/report-opens", get(all_h)) }

/// Counts one opening per person at most every few minutes, so going back and forth isn't a crowd.
pub async fn add(tx: &mut Tx, kind: &str, id: Uuid) -> Result<()> {
    let (through, agent) = security::through_of(&tx.who); let source = match (&through, agent) { (_, true) => "agent", (Some(_), _) => "token", _ => "user" }; let user = tx.who.user; put(tx, kind, id, user, None, source, through).await
}
pub async fn by_link(tx: &mut Tx, kind: &str, id: Uuid, link: Uuid, embedded: bool) -> Result<()> { put(tx, kind, id, None, Some(link), if embedded { "embed" } else { "link" }, None).await }
async fn put(tx: &mut Tx, kind: &str, id: Uuid, user: Option<Uuid>, link: Option<Uuid>, source: &str, through: Option<String>) -> Result<()> {
    sqlx::query("insert into report_opens as o (object_type, object_id, user_id, link_id, source, through) values ($1, $2, $3, $4, $5, $6) on conflict (object_type, object_id, day, source, coalesce(user_id, link_id), coalesce(through, '')) do update set times = o.times + 1, last_at = now() where o.link_id is not null or o.last_at < now() - interval '5 minutes'")
        .bind(kind).bind(id).bind(user).bind(link).bind(source).bind(through).execute(&mut *tx.c).await?; Ok(())
}
async fn seen_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> { let mut tx = ctx.tx().await?; platform::need_visible(&mut tx, "saved_report", id).await?; add(&mut tx, "saved_report", id).await?; tx.commit().await?; Ok(StatusCode::NO_CONTENT) }
async fn report_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; platform::can_edit(&mut tx, "saved_report", id).await?; Ok(Json(of(&mut tx, "saved_report", id).await?)) }

pub async fn of(tx: &mut Tx, kind: &str, id: Uuid) -> Result<Value> {
    let people: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('user_id', o.user_id, 'name', (select name from users u where u.id = o.user_id), 'times', sum(o.times), 'days', count(distinct o.day), 'last_at', max(o.last_at), 'from', array_agg(distinct o.source)) from report_opens o where o.object_type = $1 and o.object_id = $2 and o.user_id is not null group by o.user_id order by max(o.last_at) desc limit 200").bind(kind).bind(id).fetch_all(&mut *tx.c).await?;
    let days: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('day', d::date, 'people', count(distinct o.user_id), 'times', coalesce(sum(o.times), 0)) from generate_series(org_today() - 29, org_today(), interval '1 day') d left join report_opens o on o.day = d::date and o.object_type = $1 and o.object_id = $2 and o.user_id is not null group by d order by d").bind(kind).bind(id).fetch_all(&mut *tx.c).await?;
    let outside: i64 = sqlx::query_scalar("select coalesce(sum(views), 0)::bigint from share_links where object_type = $1 and object_id = $2").bind(kind).bind(id).fetch_one(&mut *tx.c).await?;
    Ok(json!({"people": people, "days": days, "by_public_link": outside}))
}

#[derive(Deserialize)] struct Which { #[serde(default)] user_id: Option<Uuid>, #[serde(default)] source: Option<String>, #[serde(default)] object_id: Option<Uuid>, #[serde(default)] from: Option<chrono::NaiveDate>, #[serde(default)] to: Option<chrono::NaiveDate>, #[serde(default)] limit: Option<i64> }
/// Every opening in the organisation, for admins. Private pages appear with their name: whoever looks here answers for the whole organisation.
async fn all_h(ctx: Ctx, Query(q): Query<Which>) -> Result<Json<Value>> {
    ctx.who.admin()?; let mut tx = ctx.tx().await?;
    let rows: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('day', o.day, 'last_at', o.last_at, 'times', o.times, 'object_type', o.object_type, 'object_id', o.object_id, 'title', case o.object_type when 'dashboard' then (select name from dashboards where id = o.object_id) else (select name from saved_reports where id = o.object_id) end, 'user_id', o.user_id, 'name', (select name from users where id = o.user_id), 'source', o.source, 'through', o.through, 'link_id', o.link_id)
        from report_opens o where ($1::uuid is null or o.user_id = $1) and ($2::text is null or o.source = $2) and ($3::uuid is null or o.object_id = $3) and ($4::date is null or o.day >= $4) and ($5::date is null or o.day <= $5) order by o.last_at desc limit $6").bind(q.user_id).bind(q.source).bind(q.object_id).bind(q.from).bind(q.to).bind(q.limit.unwrap_or(200).clamp(1, 5000)).fetch_all(&mut *tx.c).await?;
    Ok(Json(json!({"data": rows, "total": rows.len()})))
}
