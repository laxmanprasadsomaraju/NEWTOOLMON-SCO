//! How much of their available time people are meant to spend on billable work, and how close they are.
//! A target counts from a day on. The person's comes before their role's, the role's before everybody's.
use super::util::*;
use crate::{ctx::{App, Ctx, Tx}, error::{Error, Result, field}};
use axum::{Json, Router, extract::Query, routing::get};
use chrono::NaiveDate;
use keystead_core::caps::{Access, Module};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/time/targets", get(targets_h)) }

/// Whoever may see everybody's hours may see everybody's targets; the rest see their own and what it comes from.
pub fn sees_all(tx: &Tx) -> bool { tx.who.money() }
pub fn manage(tx: &Tx) -> Result<()> { if tx.who.manages() { Ok(()) } else { Err(Error::Forbidden("Only managers set utilisation targets".into())) } }
pub fn before_write(tx: &Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    manage(tx)?;
    if old.is_some() && ["user_id", "job_role_id"].iter().any(|k| changes(b, old, k)) { return field("user_id", "Add a new target instead"); }
    if !after(b, old, "user_id").is_null() && !after(b, old, "job_role_id").is_null() { return field("job_role_id", "Choose a person or a role, not both"); }
    range(b, "pct", 0, 100)?;
    if after(b, old, "kind").as_str().unwrap_or("target") == "target" { if after(b, old, "pct").is_null() { return field("pct", "Enter a share from 0 to 100 %"); } } else { b.insert("pct".into(), Value::Null); }
    Ok(())
}

/// The target of one person over some days, in hours, beside the billable hours logged on the days that have one. `None`: no target.
pub async fn of(tx: &mut Tx, user: Uuid, from: NaiveDate, to: NaiveDate) -> Result<Value> {
    let v: Option<Value> = sqlx::query_scalar("with t as materialized (select * from target_spans($2, $3) where user_id = $1 and pct is not null),
        d as (select sum(d.capacity) base, sum(d.capacity * t.pct / 100) goal, array_agg(distinct t.via) via, bool_and(t.sure or t.via <> 'role') sure from people_days($2, $3) d join t on d.day between t.first_day and t.last_day where d.user_id = $1),
        w as (select coalesce(sum(w.billable_minutes), 0) minutes from work_ledger w join t on w.date between t.first_day and t.last_day where w.source = 'time' and w.user_id = $1 and w.date between $2 and $3)
        select jsonb_build_object('pct', round(100 * goal / nullif(base, 0), 2)::float8, 'minutes', round(goal * 60)::int, 'billable_minutes', minutes::int, 'left_minutes', (round(goal * 60) - minutes)::int, 'via', via, 'role_known', sure) from d, w where base is not null")
        .bind(user).bind(from).bind(to).fetch_optional(&mut *tx.c).await?;
    Ok(v.unwrap_or(Value::Null))
}

#[derive(Deserialize)] struct Q { on: Option<NaiveDate>, user_id: Option<Uuid> }
/// What counts on a day for everybody the caller may see, where it comes from, and what is already set for later.
async fn targets_h(ctx: Ctx, Query(q): Query<Q>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Time, Access::Read)?; let on = match q.on { Some(d) => d, None => org(&mut tx).await?.today };
    let one = if sees_all(&tx) { q.user_id } else { Some(super::time::whose(&tx, q.user_id)?) };
    let v: Value = sqlx::query_scalar("with p as (select u.id, u.name, t.pct, t.via, t.sure, r.id role_id, r.name role from memberships m join users u on u.id = m.user_id cross join lateral target_on(u.id, $1) t left join job_roles r on r.id = t.job_role_id and r.deleted_at is null
            where m.org_id = cur_org() and m.active and m.role <> 'guest' and ($2::uuid is null or u.id = $2)),
        later as (select distinct on (user_id, job_role_id) user_id, job_role_id, jsonb_build_object('kind', kind, 'pct', pct::float8, 'starts_on', starts_on) next from utilisation_targets where deleted_at is null and starts_on > $1 order by user_id, job_role_id, starts_on),
        now as (select distinct on (user_id, job_role_id) user_id, job_role_id, kind, pct::float8 pct, starts_on from utilisation_targets where deleted_at is null and coalesce(starts_on, '-infinity') <= $1 order by user_id, job_role_id, coalesce(starts_on, '-infinity') desc)
        select jsonb_build_object('on', $1, 'company', (select jsonb_build_object('pct', (select pct from now where user_id is null and job_role_id is null), 'starts_on', (select starts_on from now where user_id is null and job_role_id is null), 'next', (select next from later where user_id is null and job_role_id is null))),
          'roles', coalesce((select jsonb_agg(jsonb_build_object('id', r.id, 'name', r.name, 'pct', n.pct, 'kind', n.kind, 'starts_on', n.starts_on, 'next', l.next) order by r.name, r.id) from job_roles r left join now n on n.job_role_id = r.id left join later l on l.job_role_id = r.id where r.deleted_at is null and ($2::uuid is null or r.id in (select role_id from p))), '[]'),
          'people', coalesce((select jsonb_agg(jsonb_build_object('user_id', p.id, 'name', p.name, 'role', case when p.role_id is not null then jsonb_build_object('id', p.role_id, 'name', p.role) end, 'role_known', p.sure, 'pct', p.pct::float8, 'via', p.via, 'own', n.kind, 'starts_on', n.starts_on, 'next', l.next) order by p.name, p.id) from p left join now n on n.user_id = p.id left join later l on l.user_id = p.id), '[]'))")
        .bind(on).bind(one).fetch_one(&mut *tx.c).await?;
    Ok(Json(v))
}

/// A target set for later has begun: the profile shows the one that counts today.
pub async fn upkeep(app: &App) -> Result<()> {
    let due: Vec<Uuid> = { let mut all = Tx::all_orgs(&app.pool).await?; sqlx::query_scalar("select distinct org_id from utilisation_targets where user_id is not null and deleted_at is null and starts_on between current_date - 2 and current_date + 1").fetch_all(&mut *all).await? };
    for o in due { let mut tx = Tx::begin(&app.pool, crate::ctx::Who::system(o, "system")).await?;
        // As the trigger's own write, so that it isn't taken for somebody setting a new target.
        sqlx::query("update utilisation_targets t set updated_at = updated_at from people_profiles p where p.org_id = cur_org() and t.org_id = p.org_id and t.user_id = p.user_id and t.deleted_at is null and p.billable_target is distinct from own_target(p.org_id, p.user_id, org_today())").execute(&mut *tx.c).await?; tx.commit().await?; }
    Ok(())
}
