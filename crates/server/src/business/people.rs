//! The team directory: who does what, without what they cost.
use crate::{ctx::{App, Ctx}, error::Result};
use axum::{Json, Router, routing::get};
use keystead_core::caps::{Access, Module};
use serde_json::Value;

pub fn routes() -> Router<App> { Router::new().route("/people", get(people_h)) }

async fn people_h(ctx: Ctx) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Work, Access::Read)?;
    Ok(Json(sqlx::query_scalar("select coalesce(jsonb_agg(jsonb_build_object('user_id', u.id, 'name', u.name, 'email', u.email, 'color', u.color, 'avatar_url', u.avatar_url, 'title', u.title, 'org_role', m.role,
            'job_role_id', r.id, 'job_role', r.name, 'job_level_id', l.id, 'job_level', l.name, 'department', p.department, 'skills', coalesce(p.skills, '{}'), 'weekly_hours', coalesce(p.weekly_hours, 40), 'location', p.location, 'manager_id', p.manager_id, 'start_date', p.start_date, 'bio', p.bio,
            'team_ids', (select coalesce(jsonb_agg(tm.team_id), '[]') from team_members tm join teams t on t.id = tm.team_id where tm.user_id = u.id and t.deleted_at is null)) order by u.name), '[]')
        from memberships m join users u on u.id = m.user_id left join people_profiles p on p.user_id = u.id and p.deleted_at is null left join job_roles r on r.id = p.job_role_id and r.deleted_at is null left join job_levels l on l.id = p.job_level_id and l.deleted_at is null
        where m.org_id = cur_org() and m.active and m.role <> 'guest'").fetch_one(&mut *tx.c).await?))
}
