//! Starting somebody: several plans become one list, with days and people, before anything is saved or for good.
use super::{content::{Content, Placed, merge}, days::{Calendar, calendar}, *};
use crate::{ctx::Ctx, error::field};
use axum::{Json, Router, extract::Query, http::StatusCode, routing::{get, post}};
use serde::Deserialize;

pub(super) fn routes() -> Router<App> { Router::new().route("/onboarding/suggest", get(suggest)).route("/onboarding/preview", post(preview)).route("/onboarding/journeys", post(start)) }

#[derive(Debug, Clone, Default, Deserialize)] #[serde(default, deny_unknown_fields)]
struct Person { user_id: Option<Uuid>, /** Somebody who is invited: it waits for this address. */ email: Option<String>, name: Option<String>, start_date: Option<NaiveDate>, buddy_id: Option<Uuid>, manager_id: Option<Uuid> }
#[derive(Debug, Clone, Default, Deserialize)] #[serde(default, deny_unknown_fields)]
struct Ask { people: Vec<Person>, plan_ids: Vec<Uuid>, /** For everybody who has none of their own. */ start_date: Option<NaiveDate>, buddy_id: Option<Uuid>, manager_id: Option<Uuid>, note: Option<String> }

/// Role, level, freelancer, manager and first day of somebody who is here.
type Known = (Option<Uuid>, Option<Uuid>, bool, Option<Uuid>, Option<NaiveDate>);
/// Plans that fit somebody: those for everybody, and those for their role, level or kind of work.
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Fits { #[serde(default)] user_id: Option<Uuid>, #[serde(default)] job_role_id: Option<Uuid>, #[serde(default)] job_level_id: Option<Uuid>, #[serde(default)] purpose: Option<String> }
async fn suggest(ctx: Ctx, Query(q): Query<Fits>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; need_plans(&tx, Access::Read)?; let who: Option<Known> = sqlx::query_as("select job_role_id, job_level_id, employment = 'freelancer', manager_id, start_date from people_profiles where user_id = $1 and deleted_at is null").bind(q.user_id).fetch_optional(&mut *tx.c).await?;
    let (role, level, free, manager, first) = who.unwrap_or_default(); let (role, level) = (q.job_role_id.or(role), q.job_level_id.or(level)); let l = fitting(&mut tx, role, level, free, q.purpose.as_deref().unwrap_or("onboarding")).await?;
    let today = org(&mut tx).await?.today; Ok(Json(json!({"plans": l, "manager_id": manager, "start_date": first.filter(|d| (*d - today).num_days() > -30).unwrap_or(today)})))
}
async fn fitting(tx: &mut Tx, role: Option<Uuid>, level: Option<Uuid>, free: bool, purpose: &str) -> Result<Vec<Value>> {
    Ok(sqlx::query_scalar("select jsonb_build_object('id', id, 'name', name, 'steps_count', steps_count, 'minutes', minutes, 'why', case when everybody then 'For everybody' when $1 = any(job_role_ids) then 'For this role' when $2 = any(job_level_ids) then 'For this level' else 'For freelancers' end) from onboarding_plans
        where deleted_at is null and status = 'live' and purpose = $4 and (everybody or $1 = any(job_role_ids) or $2 = any(job_level_ids) or $3 and freelancers) order by not everybody, lower(name) limit 20").bind(role).bind(level).bind(free).bind(purpose).fetch_all(&mut *tx.c).await?)
}

struct Chosen { plans: Vec<(Uuid, Content)>, versions: serde_json::Map<String, Value>, main: Uuid, main_version: i32, purpose: String, names: Vec<String> }
async fn chosen(tx: &mut Tx, ids: &[Uuid]) -> Result<Chosen> {
    if ids.is_empty() { return field("plan_ids", "Choose at least one plan"); }
    if ids.len() > 10 { return field("plan_ids", "Choose up to 10 plans"); }
    let l: Vec<(Uuid, String, String, i32, String, bool)> = sqlx::query_as("select p.id, p.name, p.status, p.version, p.purpose, p.everybody from onboarding_plans p join unnest($1::uuid[]) with ordinality x(id, n) on x.id = p.id where p.deleted_at is null order by not p.everybody, x.n").bind(ids).fetch_all(&mut *tx.c).await?;
    if l.len() != ids.iter().collect::<BTreeSet<_>>().len() { return field("plan_ids", "One of the plans isn't there any more"); }
    if let Some(p) = l.iter().find(|p| p.2 != "live") { return field("plan_ids", format!("“{}” isn't published yet", p.1)); }
    if l.iter().any(|p| p.4 != l[0].4) { return field("plan_ids", "Plans for coming and for leaving can't be one list"); }
    let mut plans = vec![]; let mut versions = serde_json::Map::new(); for p in &l { plans.push((p.0, plans::published(tx, p.0, p.3).await?)); versions.insert(p.0.to_string(), json!(p.3)); }
    let main = l.iter().find(|p| !p.5).unwrap_or(&l[0]); Ok(Chosen { plans, versions, main: main.0, main_version: main.3, purpose: main.4.clone(), names: l.iter().map(|p| p.1.clone()).collect() })
}

/// Who a step is for. Everybody who holds a role can do it, and the first who does is enough; the person it is about is only asked for their own.
pub(super) async fn owners(tx: &mut Tx, j: &Journey, who: &str, of: Option<Uuid>) -> Result<Vec<Uuid>> {
    let not = j.user_id.unwrap_or_default(); let one = |x: Option<Uuid>| x.into_iter().collect::<Vec<_>>();
    Ok(match who {
        "newcomer" => one(j.user_id), "buddy" => one(j.buddy_id), "manager" => one(j.manager_id),
        "person" => sqlx::query_scalar("select user_id from memberships where org_id = cur_org() and active and user_id = $1").bind(of).fetch_all(&mut *tx.c).await?,
        "role" => sqlx::query_scalar("select p.user_id from people_profiles p join memberships m on m.user_id = p.user_id and m.org_id = cur_org() and m.active where p.job_role_id = $1 and p.deleted_at is null and p.user_id <> $2 order by p.user_id").bind(of).bind(not).fetch_all(&mut *tx.c).await?,
        _ => sqlx::query_scalar("select t.user_id from team_members t join memberships m on m.user_id = t.user_id and m.org_id = cur_org() and m.active where t.team_id = $1 and t.user_id <> $2 order by t.user_id").bind(of).bind(not).fetch_all(&mut *tx.c).await?,
    })
}
pub(super) async fn insert_step(tx: &mut Tx, j: &Journey, cal: &Calendar, p: &Placed) -> Result<()> {
    let s = &p.step; let who = owners(tx, j, &s.who.kind, s.who.id).await?; let due = cal.due(s.due.as_ref(), p.day, p.until); let yes = match s.yes.as_deref() { Some("buddy") => j.buddy_id, Some(_) => j.manager_id, None => None };
    // `created_by` stays empty: whoever starts somebody doesn't want to hear of every comment on every step.
    sqlx::query("insert into onboarding_steps (journey_id, user_id, plan_id, step_key, phase, phase_day, phase_position, ordered, position, kind, title, content, minutes, required, who, owner_ids, approver, approver_id, due_on, created_by) values ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,null)")
        .bind(j.id).bind(j.user_id).bind(p.plan).bind(s.id).bind(&p.phase).bind(p.day).bind(p.phase_no).bind(p.ordered).bind(p.no).bind(&s.kind).bind(&s.title).bind(json!(s)).bind(s.minutes).bind(s.required).bind(&s.who.kind).bind(who).bind(&s.yes).bind(yes).bind(due).execute(&mut *tx.c).await?; Ok(())
}

/// Who is meant, with the days and people that count for them.
struct Ready { user: Option<Uuid>, email: Option<String>, name: String, start: NaiveDate, buddy: Option<Uuid>, manager: Option<Uuid>, role: Option<Uuid>, level: Option<Uuid> }
async fn meant(tx: &mut Tx, ask: &Ask, p: &Person) -> Result<Ready> {
    let email = p.email.as_deref().map(|e| e.trim().to_lowercase()).filter(|e| !e.is_empty()); let mut user = p.user_id;
    if let (None, Some(e)) = (user, &email) { if !crate::auth::valid_email(e) { return field("email", "Enter an email address"); } user = sqlx::query_scalar("select m.user_id from memberships m join users u on u.id = m.user_id where m.org_id = cur_org() and m.active and lower(u.email) = $1").bind(e).fetch_optional(&mut *tx.c).await?; }
    let today = org(tx).await?.today; type P = (String, Option<Uuid>, Option<Uuid>, Option<Uuid>, Option<NaiveDate>); let known: Option<P> = match user { Some(u) => Some(sqlx::query_as("select u.name, p.job_role_id, p.job_level_id, p.manager_id, p.start_date from memberships m join users u on u.id = m.user_id left join people_profiles p on p.user_id = u.id and p.deleted_at is null where m.org_id = cur_org() and m.active and u.id = $1").bind(u).fetch_optional(&mut *tx.c).await?.ok_or_else(|| Error::Field { field: "user_id".into(), message: "Choose somebody who is here".into() })?), None => None };
    if user.is_none() && email.is_none() { return field("people", "Choose somebody, or enter the address they are invited with"); }
    let (name, role, level, boss, first) = known.unwrap_or_else(|| (p.name.clone().filter(|n| !n.trim().is_empty()).map(|n| n.trim().chars().take(200).collect()).unwrap_or_else(|| email.clone().unwrap_or_default()), None, None, None, None));
    let start = p.start_date.or(ask.start_date).or(first.filter(|d| (*d - today).num_days() > -30)).unwrap_or(today); if (start - today).num_days().abs() > 730 { return field("start_date", "Choose a day within two years"); }
    let (buddy, manager) = (p.buddy_id.or(ask.buddy_id).filter(|b| Some(*b) != user), p.manager_id.or(ask.manager_id).or(boss).filter(|b| Some(*b) != user));
    for (k, x) in [("buddy_id", buddy), ("manager_id", manager)] { if let Some(u) = x { colleague(tx, k, u).await?; } } Ok(Ready { user, email: if user.is_some() { None } else { email }, name, start, buddy, manager, role, level })
}
fn sketch(r: &Ready, c: &Chosen) -> Journey { Journey { id: Uuid::nil(), user_id: r.user, email: r.email.clone(), name: r.name.clone(), purpose: c.purpose.clone(), status: "active".into(), start_date: r.start, finished_on: None, ended_on: None, why: None, days: None, on_time: None, plan_ids: vec![], versions: json!({}), job_role_id: r.role, job_level_id: r.level, buddy_id: r.buddy, manager_id: r.manager, helper_ids: vec![], note: None, steps_total: 0, steps_done: 0, late_count: 0, last_step_on: None, created_by: None, created_at: Utc::now() } }

/// The list as it would be, for the first person asked about. Saves nothing.
async fn preview(ctx: Ctx, Json(b): Json<Ask>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; need_plans(&tx, Access::Write)?; let c = chosen(&mut tx, &b.plan_ids).await?; let r = meant(&mut tx, &b, b.people.first().unwrap_or(&Person { name: Some("New person".into()), email: Some("new@example.com".into()), ..Default::default() })).await?;
    let j = sketch(&r, &c); let cal = calendar(&mut tx, r.user, r.start).await?; let (l, doubles) = merge(&c.plans); let mut steps = vec![]; let mut nobody = BTreeSet::new(); let mut ids = BTreeSet::new();
    for p in &l { let who = owners(&mut tx, &j, &p.step.who.kind, p.step.who.id).await?; if who.is_empty() && p.step.who.kind != "newcomer" { nobody.insert(p.step.who.kind.clone()); } ids.extend(who.iter().copied()); steps.push((p, who, cal.due(p.step.due.as_ref(), p.day, p.until))); }
    if l.iter().any(|p| p.step.yes.as_deref() == Some("buddy")) && r.buddy.is_none() { nobody.insert("buddy".into()); }
    if l.iter().any(|p| p.step.yes.as_deref() == Some("manager")) && r.manager.is_none() { nobody.insert("manager".into()); }
    let f = faces(&mut tx, ids).await?; let hidden = match r.user { Some(u) => materials::hidden_from(&mut tx, u, &l.iter().map(|p| &p.step).collect::<Vec<_>>()).await?, None => vec![] }; let already = match r.user { Some(u) => under_way(&mut tx, u, &c.purpose).await?, None => false }; let today = org(&mut tx).await?.today;
    Ok(Json(json!({"name": r.name, "start_date": r.start, "purpose": c.purpose, "buddy_id": r.buddy, "manager_id": r.manager, "steps": steps.iter().map(|(p, who, due)| json!({"phase": p.phase, "title": p.step.title, "kind": p.step.kind, "minutes": p.step.minutes, "required": p.step.required, "who": p.step.who.kind, "people": who.iter().filter_map(|u| f.get(u)).collect::<Vec<_>>(), "due_on": due, "past": *due < today})).collect::<Vec<_>>(),
        "minutes": l.iter().filter(|p| p.step.who.kind == "newcomer").map(|p| p.step.minutes).sum::<i32>(), "left_out_twice": doubles, "nobody": nobody, "cannot_open": hidden, "already": already})))
}
pub(super) use under_way as busy;
pub(super) async fn under_way(tx: &mut Tx, user: Uuid, purpose: &str) -> Result<bool> { as_server!(tx, tx, Ok(sqlx::query_scalar("select exists(select 1 from onboarding_journeys where user_id = $1 and purpose = $2 and status in ('active','paused') and deleted_at is null)").bind(user).bind(purpose).fetch_one(&mut *tx.c).await?)) }

async fn start(ctx: Ctx, Json(b): Json<Ask>) -> Result<(StatusCode, Json<Value>)> {
    if b.people.is_empty() || b.people.len() > 50 { return field("people", "Choose 1 to 50 people"); }
    if b.note.as_ref().is_some_and(|n| n.chars().count() > 2000) { return field("note", "Use up to 2,000 characters"); }
    let mut tx = ctx.tx().await?; need_plans(&tx, Access::Write)?; let c = chosen(&mut tx, &b.plan_ids).await?; let mut made = vec![]; for p in &b.people { made.push(begin(&mut tx, &b, p, &c).await?); }
    let mut out = vec![]; for id in made { let (j, part) = journey(&mut tx, id).await?; out.push(journeys::short(&mut tx, &j, part).await?); } tx.commit().await?; Ok((StatusCode::CREATED, Json(json!({"data": out}))))
}
async fn begin(tx: &mut Tx, b: &Ask, p: &Person, c: &Chosen) -> Result<Uuid> {
    let r = meant(tx, b, p).await?;
    // Two people may press the button at once.
    sqlx::query("select pg_advisory_xact_lock(hashtextextended($1, 45))").bind(r.user.map(|u| u.to_string()).or(r.email.clone())).execute(&mut *tx.c).await?;
    let twice = match (r.user, &r.email) { (Some(u), _) => under_way(tx, u, &c.purpose).await?, (None, e) => as_server!(tx, tx, Ok(sqlx::query_scalar("select exists(select 1 from onboarding_journeys where status = 'waiting' and lower(email) = $1 and deleted_at is null)").bind(e).fetch_one(&mut *tx.c).await?))? };
    if twice { return Err(Error::Conflict(format!("{} is under way already. Finish or end that first, or add steps to it.", r.name))); }
    let id: Uuid = sqlx::query_scalar("insert into onboarding_journeys (user_id, email, name, purpose, status, start_date, plan_ids, versions, plan_id, plan_version, job_role_id, job_level_id, buddy_id, manager_id, note) values ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15) returning id")
        .bind(r.user).bind(&r.email).bind(&r.name).bind(&c.purpose).bind(if r.user.is_some() { "active" } else { "waiting" }).bind(r.start).bind(c.plans.iter().map(|p| p.0).collect::<Vec<_>>()).bind(json!(c.versions)).bind(c.main).bind(c.main_version).bind(r.role).bind(r.level).bind(r.buddy).bind(r.manager).bind(b.note.as_deref().map(str::trim).filter(|n| !n.is_empty())).fetch_one(&mut *tx.c).await?;
    let j: Journey = sqlx::query_as("select * from onboarding_journeys where id = $1").bind(id).fetch_one(&mut *tx.c).await?; let cal = calendar(tx, r.user, r.start).await?; let (l, _) = merge(&c.plans); for x in &l { insert_step(tx, &j, &cal, x).await?; } recount(tx, id).await?; tx.changes += 1 + l.len() as i32;
    platform::audit(tx, "started", "onboarding_journey", id, &j.name, json!({"person": j.name, "user_id": j.user_id, "plans": c.names, "versions": c.versions, "start_date": j.start_date, "purpose": j.purpose})).await?; hello(tx, &j).await?; Ok(id)
}
/// Everybody who has a part hears of it once, with what it is.
async fn hello(tx: &mut Tx, j: &Journey) -> Result<()> {
    let leaving = j.purpose == "leaving"; if let Some(u) = j.user_id { tell(tx, &[u], j, match j.purpose.as_str() { "leaving" => "Your last days, step by step", "onboarding" => "Welcome! Your first weeks are planned", _ => "Your next steps are planned" }, Some("Everything you need is on one page, in order."), None).await?; }
    let day = j.start_date.format("%-d %B"); let l: Vec<(Uuid, i64)> = as_server!(tx, tx, Ok(sqlx::query_as("select o, count(*) from onboarding_steps s, unnest(s.owner_ids) o where s.journey_id = $1 and o is distinct from $2 and s.deleted_at is null group by o").bind(j.id).bind(j.user_id).fetch_all(&mut *tx.c).await?))?; let has: HashMap<Uuid, i64> = l.into_iter().collect();
    let mut to: Vec<Uuid> = has.keys().copied().chain(j.buddy_id).chain(j.manager_id).filter(|u| Some(*u) != j.user_id).collect(); to.sort(); to.dedup();
    for u in to { let n = has.get(&u).copied().unwrap_or(0); let title = if Some(u) == j.buddy_id && !leaving { format!("You are {}'s buddy", j.first_name()) } else if leaving { format!("{} leaves on {day}", j.name) } else { format!("{} starts on {day}", j.name) }; let body = match n { 0 => format!("You can follow how {} gets on.", j.first_name()), 1 => "One step is for you.".into(), n => format!("{n} steps are for you.") }; tell(tx, &[u], j, &title, Some(&body), None).await?; } Ok(())
}

/// Somebody accepted their invitation, or came in through the company's directory. What waited for their address begins.
pub async fn joined(tx: &mut Tx, user: Uuid) -> Result<()> {
    let l: Vec<Journey> = as_server!(tx, tx, Ok(sqlx::query_as("select j.* from onboarding_journeys j join users u on u.id = $1 where j.status = 'waiting' and j.deleted_at is null and lower(j.email) = lower(u.email) for no key update of j").bind(user).fetch_all(&mut *tx.c).await?))?;
    for j in l { as_server!(tx, tx, {
        let (name, role, level): (String, Option<Uuid>, Option<Uuid>) = sqlx::query_as("select u.name, p.job_role_id, p.job_level_id from users u left join people_profiles p on p.user_id = u.id and p.deleted_at is null where u.id = $1").bind(user).fetch_one(&mut *tx.c).await?;
        sqlx::query("update onboarding_journeys set user_id = $2, email = null, name = $3, status = 'active', job_role_id = coalesce(job_role_id, $4), job_level_id = coalesce(job_level_id, $5) where id = $1").bind(j.id).bind(user).bind(name).bind(role).bind(level).execute(&mut *tx.c).await?; sqlx::query("update onboarding_steps set user_id = $2 where journey_id = $1").bind(j.id).bind(user).execute(&mut *tx.c).await?;
        let j: Journey = sqlx::query_as("select * from onboarding_journeys where id = $1").bind(j.id).fetch_one(&mut *tx.c).await?; journeys::settle(tx, &j, true).await?; recount(tx, j.id).await?; emit(tx, "joined", &j, json!({})).await?;
        let u = std::mem::take(&mut tx.who.user); let r = async { tell(tx, &[user], &j, "Welcome! Your first weeks are planned", Some("Everything you need is on one page, in order."), None).await?; let to: Vec<Uuid> = [j.buddy_id, j.manager_id].into_iter().flatten().collect(); tell(tx, &to, &j, &format!("{} has joined", j.name), Some("Their plan has begun."), None).await }.await; tx.who.user = u; r
    })?; } Ok(())
}

/// A rule starts somebody, with the rights of whoever set it up. Without plans, those that fit the person's role.
pub async fn by_rule(tx: &mut Tx, user: Uuid, mut plan_ids: Vec<Uuid>, purpose: &str) -> Result<String> {
    need_plans(tx, Access::Write)?; let name = crate::security::name_of(tx, user).await?; if under_way(tx, user, purpose).await? { return Ok(format!("{name} is under way already")); }
    if plan_ids.is_empty() { let (role, level, free): (Option<Uuid>, Option<Uuid>, Option<bool>) = sqlx::query_as("select job_role_id, job_level_id, employment = 'freelancer' from people_profiles where user_id = $1 and deleted_at is null").bind(user).fetch_optional(&mut *tx.c).await?.unwrap_or_default(); plan_ids = fitting(tx, role, level, free.unwrap_or(false), purpose).await?.iter().filter_map(|p| id(&p["id"])).collect(); }
    if plan_ids.is_empty() { return Err(Error::Bad(format!("No published plan fits {name}"))); } let c = chosen(tx, &plan_ids).await?; begin(tx, &Ask::default(), &Person { user_id: Some(user), ..Default::default() }, &c).await?; Ok(format!("Started {} for {name}", c.names.join(" and ")))
}
