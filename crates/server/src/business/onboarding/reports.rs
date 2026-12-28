//! How it goes: how long people take, where they get stuck, and what a newer version of a plan changed.
//! Everybody gets figures about the people whose way they may see anyway; whoever runs onboarding sees all of them.
use super::*;
use crate::{ctx::Ctx, error::field};
use axum::{Json, Router, extract::Query, routing::get};
use serde::Deserialize;

pub(super) fn routes() -> Router<App> { Router::new().route("/onboarding/reports", get(report)) }
/// Fewer people than this say more about them than about the plan.
const FEW: usize = 3;
/// The middle value and the span in which the middle half lies.
fn middle(mut l: Vec<f64>) -> Value {
    if l.len() < FEW { return Value::Null; } l.sort_by(f64::total_cmp); let at = |q: f64| { let x = q * (l.len() - 1) as f64; let (a, z) = (x.floor() as usize, x.ceil() as usize); ((l[a] + (l[z] - l[a]) * (x - a as f64)) * 10.0).round() / 10.0 }; json!({"median": at(0.5), "from": at(0.25), "to": at(0.75)})
}
#[derive(Default, Deserialize)] #[serde(default, deny_unknown_fields)] struct Q { /** plan, role, level, version, buddy, manager or month */ by: Option<String>, plan_id: Option<Uuid>, purpose: Option<String>, /** By the first day. */ from: Option<NaiveDate>, to: Option<NaiveDate> }
#[derive(sqlx::FromRow)] struct Row { id: Uuid, user_id: Option<Uuid>, status: String, start_date: NaiveDate, days: Option<i32>, on_time: Option<bool>, key: Option<String>, name: Option<String>, phase: Option<String> }

async fn report(ctx: Ctx, Query(q): Query<Q>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Onboarding, Access::Analytics)?; let by = q.by.as_deref().unwrap_or("plan"); let purpose = q.purpose.as_deref().unwrap_or("onboarding");
    let (key, name) = match by {
        "plan" => ("coalesce($2, j.plan_id)::text", "(select name from onboarding_plans p where p.id = coalesce($2, j.plan_id))"), "role" => ("j.job_role_id::text", "(select name from job_roles r where r.id = j.job_role_id)"), "level" => ("j.job_level_id::text", "(select name from job_levels r where r.id = j.job_level_id)"),
        /* A plan that was asked for counts with its own version, also where it was only one of several. */ "version" => ("coalesce($2, j.plan_id) || ' ' || lpad(coalesce(j.versions->>($2::uuid)::text, j.plan_version::text), 5, '0')", "(select p.name || ', version ' || coalesce(j.versions->>($2::uuid)::text, j.plan_version::text) from onboarding_plans p where p.id = coalesce($2, j.plan_id))"), "buddy" => ("j.buddy_id::text", "(select name from users u where u.id = j.buddy_id)"), "manager" => ("j.manager_id::text", "(select name from users u where u.id = j.manager_id)"), "month" => ("to_char(j.start_date, 'YYYY-MM')", "to_char(j.start_date, 'FMMonth YYYY')"), _ => return field("by", "Use plan, role, level, version, buddy, manager or month") };
    let l: Vec<Row> = sqlx::query_as(&format!("select j.id, j.user_id, j.status, j.start_date, j.days, j.on_time, {key} key, {name} name, (select s.phase from onboarding_steps s where s.journey_id = j.id and s.deleted_at is null and s.required and s.status in ('open','check') order by s.phase_position, s.position limit 1) phase from onboarding_journeys j where j.deleted_at is null and j.purpose = $1 and ($2::uuid is null or $2 = any(j.plan_ids)) and ($3::date is null or j.start_date >= $3) and ($4::date is null or j.start_date <= $4) order by j.start_date limit 5000"))
        .bind(purpose).bind(q.plan_id).bind(q.from).bind(q.to).fetch_all(&mut *tx.c).await?;
    let work = if tx.who.manages() || tx.who.can(Module::Time, Access::Analytics) { billable(&mut tx, &l).await? } else { None };
    let mut groups: Vec<(String, String, Vec<&Row>)> = vec![]; for r in &l { let k = r.key.clone().unwrap_or_default(); match groups.iter_mut().find(|g| g.0 == k) { Some(g) => g.2.push(r), None => groups.push((k, r.name.clone().unwrap_or_else(|| "None".into()), vec![r])) } }
    if matches!(by, "month" | "version") { groups.sort_by(|a, b| a.0.cmp(&b.0)); } else { groups.sort_by_key(|g| std::cmp::Reverse(g.2.len())); }
    let all: Vec<&Row> = l.iter().collect(); let ids: Vec<Uuid> = l.iter().map(|r| r.id).collect(); let today = org(&mut tx).await?.today;
    // Where people stop who haven't moved for two weeks, or whose way was ended.
    let mut stops: HashMap<String, usize> = HashMap::new(); let quiet: BTreeSet<Uuid> = sqlx::query_scalar("select id from onboarding_journeys where id = any($1) and (status = 'ended' or status in ('active','paused') and late_count > 0 and coalesce(last_step_on, start_date) < $2)").bind(&ids).bind(today - chrono::Days::new(14)).fetch_all(&mut *tx.c).await?.into_iter().collect(); for r in l.iter().filter(|r| quiet.contains(&r.id)) { if let Some(p) = &r.phase { *stops.entry(p.clone()).or_default() += 1; } }
    let mut stops: Vec<_> = stops.into_iter().collect(); stops.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    Ok(Json(json!({"by": by, "few": FEW, "all": figures("", "Everybody", &all, work.as_ref()), "rows": groups.iter().map(|g| figures(&g.0, &g.1, &g.2, work.as_ref())).collect::<Vec<_>>(), "steps": steps(&mut tx, &ids, q.plan_id).await?, "stops": stops.iter().map(|s| json!({"phase": s.0, "people": s.1})).collect::<Vec<_>>(), "surveys": surveys(&mut tx, &ids).await?, "old_materials": old(&mut tx).await?, "work": work.is_some()})))
}
type Days = (Option<i64>, Option<i64>);
type Work = HashMap<Uuid, (Option<i64>, Option<i64>)>;
fn figures(key: &str, name: &str, l: &[&Row], work: Option<&Work>) -> Value {
    let done: Vec<&&Row> = l.iter().filter(|r| r.status == "done").collect(); let n = done.len(); let timely = done.iter().filter(|r| r.on_time == Some(true)).count();
    let of = |f: fn(&Days) -> Option<i64>| -> Vec<f64> { l.iter().filter_map(|r| f(work?.get(&r.id)?)).map(|d| d as f64).collect() }; let (first, target) = (of(|w| w.0), of(|w| w.1));
    json!({"key": key, "name": name, "people": l.len(), "finished": n, "under_way": l.iter().filter(|r| matches!(r.status.as_str(), "active" | "paused" | "waiting")).count(), "ended": l.iter().filter(|r| r.status == "ended").count(), "days": middle(done.iter().filter_map(|r| r.days).map(f64::from).collect()), "on_time_pct": (n >= FEW).then(|| (timely * 100 + n / 2) / n.max(1)), "enough": n >= FEW,
        "first_billable": middle(first.clone()), "first_billable_n": first.len(), "target": middle(target.clone()), "target_n": target.len()})
}
/// Days from the first day to the first billable hour, and to the first week whose billable share reached the person's target.
async fn billable(tx: &mut Tx, l: &[Row]) -> Result<Option<Work>> {
    let l: Vec<&Row> = l.iter().filter(|r| r.user_id.is_some() && r.status != "waiting").collect(); let (ids, who, from): (Vec<_>, Vec<_>, Vec<_>) = (l.iter().map(|r| r.id).collect::<Vec<_>>(), l.iter().map(|r| r.user_id).collect::<Vec<_>>(), l.iter().map(|r| r.start_date).collect::<Vec<_>>()); let today = org(tx).await?.today; let Some(first) = from.iter().min().copied() else { return Ok(Some(HashMap::new())) };
    let v: Vec<(Uuid, Option<i32>, Option<i32>)> = sqlx::query_as("with j as (select * from unnest($1::uuid[], $2::uuid[], $3::date[]) x(id, u, d)), t as (select user_id, date, sum(minutes) filter (where billable) m from time_entries where user_id = any($2) and deleted_at is null and date between $4 and $5 group by 1, 2),
        d as (select user_id, day, sum(capacity) cap from people_capacity($4, $5) where user_id = any($2) group by 1, 2),
        w as (select j.id, (d.day - j.d) / 7 wk, sum(d.cap) cap, sum(coalesce(t.m, 0)) m from j join d on d.user_id = j.u and d.day >= j.d and d.day < j.d + 364 left join t on t.user_id = d.user_id and t.date = d.day group by 1, 2)
        select j.id, (select min(t.date) from t where t.user_id = j.u and t.m > 0 and t.date >= j.d) - j.d, (select min(w.wk) * 7 + 7 from w join people_profiles p on p.user_id = j.u and p.deleted_at is null where w.id = j.id and p.billable_target > 0 and w.cap > 0 and w.m / 0.6 / w.cap >= p.billable_target) from j").bind(ids).bind(who).bind(from).bind(first).bind(today).fetch_all(&mut *tx.c).await?;
    Ok(Some(v.into_iter().map(|(i, a, b)| (i, (a.map(i64::from), b.map(i64::from)))).collect()))
}
/// Steps that take longest after their day, are left out most, or raise most questions.
async fn steps(tx: &mut Tx, ids: &[Uuid], plan: Option<Uuid>) -> Result<Vec<Value>> {
    Ok(sqlx::query_scalar("with s as (select s.*, (select count(*) from updates u where u.object_type = 'onboarding_step' and u.object_id = s.id and u.parent_id is null and u.deleted_at is null) asked from onboarding_steps s where s.journey_id = any($1) and s.deleted_at is null and s.status <> 'dropped' and s.step_key is not null and s.plan_id is not null and ($2::uuid is null or s.plan_id = $2))
        select jsonb_build_object('step_key', step_key, 'plan_id', plan_id, 'title', (array_agg(title order by created_at desc))[1], 'phase', (array_agg(phase order by created_at desc))[1], 'plan', (select name from onboarding_plans p where p.id = s.plan_id), 'people', count(*), 'done', count(*) filter (where status = 'done'), 'skipped', count(*) filter (where status = 'skipped'), 'late', count(*) filter (where days_late > 0 or status = 'open' and due_on < org_today()), 'days_late', round(avg(days_late) filter (where status = 'done'), 1), 'questions', sum(asked), 'tries', round(avg(tries) filter (where kind = 'questions' and tries > 0), 1))
        from s group by step_key, plan_id having count(*) >= $3 order by count(*) filter (where days_late > 0 or status = 'open' and due_on < org_today())::float / count(*) + sum(asked)::float / count(*) + count(*) filter (where status = 'skipped')::float / count(*) desc, count(*) desc limit 40").bind(ids).bind(plan).bind(FEW as i64).fetch_all(&mut *tx.c).await?)
}
/// Survey marks, only as an average over enough people. Words stay with the person and their manager.
async fn surveys(tx: &mut Tx, ids: &[Uuid]) -> Result<Vec<Value>> {
    type A = (Uuid, String, i32, Value, Value); let l: Vec<A> = as_server!(tx, tx, Ok(sqlx::query_as("select s.step_key, s.title, s.phase_day, s.content->'questions', a.answers from onboarding_answers a join onboarding_steps s on s.id = a.step_id where a.journey_id = any($1) and a.survey and a.deleted_at is null and s.step_key is not null and a.try = (select max(b.try) from onboarding_answers b where b.step_id = a.step_id and b.deleted_at is null) order by s.phase_day, s.created_at").bind(ids).fetch_all(&mut *tx.c).await?))?;
    let mut m: Vec<(Uuid, String, String, Vec<i64>)> = vec![]; for (_, title, _, qs, a) in l { for q in qs.as_array().into_iter().flatten().filter(|q| q["kind"] == "scale") { let (Some(k), Some(v)) = (id(&q["id"]), q["id"].as_str().and_then(|k| a[k].as_i64())) else { continue }; match m.iter_mut().find(|x| x.0 == k) { Some(x) => x.3.push(v), None => m.push((k, title.clone(), q["text"].as_str().unwrap_or("").into(), vec![v])) } } }
    Ok(m.into_iter().map(|(_, t, q, l)| json!({"survey": t, "question": q, "people": l.len(), "average": (l.len() >= FEW).then(|| (l.iter().sum::<i64>() as f64 / l.len() as f64 * 10.0).round() / 10.0)})).collect())
}
/// Published plans that point to documents nobody has touched for a year, or to things that are gone.
async fn old(tx: &mut Tx) -> Result<Vec<Value>> {
    if !tx.who.can(Module::Onboarding, Access::Read) { return Ok(vec![]); }
    let l: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('plan_id', p.id, 'plan', p.name, 'step', s->>'title', 'title', d.title, 'doc_id', d.id, 'updated_at', d.updated_at) from onboarding_plans p, jsonb_array_elements(p.draft->'phases') ph, jsonb_array_elements(coalesce(ph->'steps', '[]')) s, jsonb_array_elements(coalesce(s->'materials', '[]')) m join docs d on d.id::text = m->>'of' where p.deleted_at is null and p.status = 'live' and m->>'kind' = 'doc' and (d.updated_at < now() - interval '1 year' or d.deleted_at is not null) order by d.updated_at limit 50").fetch_all(&mut *tx.c).await?;
    let mut out = vec![]; for v in l { if let Some(d) = id(&v["doc_id"]) && platform::visible_in_history(tx, "doc", d).await? { out.push(v); } } Ok(out)
}
#[cfg(test)] mod tests { use super::*;
    #[test] fn a_middle_needs_enough_people() { assert_eq!(middle(vec![3.0, 90.0]), Value::Null); assert_eq!(middle(vec![90.0, 30.0, 40.0]), json!({"median": 40.0, "from": 35.0, "to": 65.0})); }
}
