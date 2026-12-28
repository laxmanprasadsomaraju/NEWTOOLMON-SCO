//! The server's own part: once a day, one summary per person, and one event for a step that became late.
use super::*;
use crate::automation::worker::instant;
use chrono::{NaiveTime, Timelike};

/// Runs every minute. An organisation is due in the morning of its own time zone, on a working day.
pub async fn run_due(app: &App) -> Result<usize> {
    let mut all = Tx::all_orgs(&app.pool).await?;
    let orgs: Vec<Uuid> = sqlx::query_scalar("select distinct j.org_id from onboarding_journeys j where j.deleted_at is null and (j.status in ('waiting','active') or j.status = 'done' and exists (select 1 from onboarding_steps s where s.journey_id = j.id and s.asked_again_at is not null and s.status = 'open')) and not org_held(j.org_id)").fetch_all(&mut *all).await?; drop(all); let mut n = 0;
    for o in orgs { let r = async { let mut tx = Tx::begin(&app.pool, Who::system(o, "system")).await?; let k = one(&mut tx).await?; tx.commit().await?; Ok::<_, Error>(k) }.await; match r { Ok(k) => n += k, Err(e) => tracing::error!(org = %o, error = ?e, "the daily word about onboarding failed") } } Ok(n)
}
async fn one(tx: &mut Tx) -> Result<usize> {
    let (tz, today) = platform::local_day(tx).await?; let now = Utc::now(); if now.with_timezone(&tz).hour() < 7 && now < instant(tz, today.and_time(NaiveTime::from_hms_opt(7, 0, 0).unwrap_or_default())) { return Ok(0); }
    day(tx, today).await
}
/// Everything that is due on this day. Doing it twice changes nothing.
pub async fn day(tx: &mut Tx, today: NaiveDate) -> Result<usize> {
    // Late counts are about today, so they are worked out anew even when nobody touched anything.
    let stale: Vec<Uuid> = sqlx::query_scalar("select j.id from onboarding_journeys j where j.status in ('waiting','active','paused') and j.deleted_at is null and j.late_count <> (select count(*) from onboarding_steps s where s.journey_id = j.id and s.deleted_at is null and s.status = 'open' and s.due_on < $1)").bind(today).fetch_all(&mut *tx.c).await?; for j in stale { recount(tx, j).await?; }
    let late: Vec<Step> = sqlx::query_as("update onboarding_steps s set late_told_at = now() from onboarding_journeys j where j.id = s.journey_id and j.status in ('waiting','active') and j.deleted_at is null and s.deleted_at is null and s.status = 'open' and s.required and s.due_on < $1 and s.late_told_at is null returning s.*").bind(today).fetch_all(&mut *tx.c).await?; for s in &late { let who: String = sqlx::query_scalar("select name from onboarding_journeys where id = $1").bind(s.journey_id).fetch_one(&mut *tx.c).await?; emit_step(tx, "late", s, json!({"due_on": s.due_on, "phase": s.phase, "person": who})).await?; }
    if !sqlx::query_scalar::<_, bool>("select exists(select 1 from usual_days($1, $1) where base > 0)").bind(today).fetch_one(&mut *tx.c).await? { return Ok(late.len()); }
    // One line each, whatever they have to do and for how many people. Somebody with nothing due hears nothing.
    type P = (Uuid, i64, i64, i64, Uuid, i64, Option<String>); let l: Vec<P> = sqlx::query_as("with s as (select o who, s.id, s.title, s.due_on, s.journey_id, false yes from onboarding_steps s join onboarding_journeys j on j.id = s.journey_id cross join unnest(s.owner_ids) o where s.status = 'open' and s.required and s.due_on <= $1 and s.deleted_at is null and j.deleted_at is null and (j.status in ('waiting','active') or j.status = 'done' and s.asked_again_at is not null)
          union all select s.approver_id, s.id, s.title, s.due_on, s.journey_id, true from onboarding_steps s join onboarding_journeys j on j.id = s.journey_id where s.status = 'check' and s.approver_id is not null and s.done_on < $1 and s.deleted_at is null and j.deleted_at is null and j.status in ('waiting','active'))
        select s.who, count(*) filter (where not yes and due_on = $1), count(*) filter (where not yes and due_on < $1), count(*) filter (where yes), (array_agg(journey_id order by due_on))[1], count(distinct journey_id), (array_agg(title order by due_on, title))[1] from s join memberships m on m.user_id = s.who and m.org_id = cur_org() and m.active where not exists (select 1 from onboarding_told t where t.user_id = s.who and t.day = $1) group by s.who").bind(today).fetch_all(&mut *tx.c).await?;
    let mut n = 0; for (u, due, over, yes, j, journeys, first) in l {
        if sqlx::query("insert into onboarding_told (user_id, day) values ($1, $2) on conflict do nothing").bind(u).bind(today).execute(&mut *tx.c).await?.rows_affected() == 0 { continue; } n += 1;
        let j: Journey = sqlx::query_as("select * from onboarding_journeys where id = $1").bind(j).fetch_one(&mut *tx.c).await?; let count = due + over + yes; let title = if count == 1 { format!("Today: {}", first.unwrap_or_default()) } else { format!("{count} onboarding steps for you today") };
        let parts: Vec<String> = [(due, "due today"), (over, "late"), (yes, "waiting for your yes")].into_iter().filter(|x| x.0 > 0).map(|x| format!("{} {}", x.0, x.1)).collect(); let at = if journeys == 1 { format!("/onboarding/journeys/{}", j.id) } else { "/my-work".into() }; tell(tx, &[u], &j, &title, Some(&parts.join(", ")), Some(&at)).await?;
    }
    sqlx::query("delete from onboarding_told where day < $1").bind(today - chrono::Days::new(14)).execute(&mut *tx.c).await?; Ok(n + late.len())
}
