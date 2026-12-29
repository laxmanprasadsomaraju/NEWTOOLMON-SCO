//! Scores: rules give points to deals, contacts and companies, for what a record says or for what happened with it lately.
//! They are worked out by the server and kept on the record with the rules that counted, so everybody sees the same score and why.
use crate::{crud, ctx::{App, Ctx, Tx, Who}, error::{Error, Result, field, not_found}, platform};
use axum::{Json, Router, extract::Path, http::StatusCode, routing::{get, post, put}};
use keystead_core::caps::{Access, Module};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use uuid::Uuid;

const KINDS: [&str; 3] = ["deals", "contacts", "companies"];
pub fn routes() -> Router<App> {
    Router::new().route("/scores/rules", get(rules_h).post(add_h)).route("/scores/rules/{id}", put(set_h).delete(drop_h)).route("/scores/check", post(check_h)).route("/scores/{resource}/{id}", get(why_h))
}
fn change(tx: &Tx) -> Result<()> { tx.who.need(Module::Crm, Access::Write)?; if tx.who.manages() { Ok(()) } else { Err(Error::Forbidden("Only managers change how scores are worked out".into())) } }

#[derive(Debug, Deserialize)] #[serde(deny_unknown_fields)]
struct Rule {
    resource: String, /** Whose fields or history count: the record's own, or those of its company or contact. */ #[serde(default)] about: Option<String>, name: String, points: i32,
    #[serde(default)] filter: Option<Value>, #[serde(default)] signal: Option<String>, #[serde(default)] days: Option<i32>, /** Counts when it did not happen. */ #[serde(default)] absent: bool,
    #[serde(default)] active: Option<bool>, #[serde(default)] position: Option<f64>,
}
fn tidy(mut r: Rule) -> Result<Rule> {
    if !KINDS.contains(&r.resource.as_str()) { return field("resource", format!("Use {}", KINDS.join(", "))); }
    let about = r.about.get_or_insert_with(|| "self".into()); let fits = match r.resource.as_str() { "deals" => ["self", "company", "contact"].contains(&about.as_str()), "contacts" => ["self", "company"].contains(&about.as_str()), _ => about == "self" }; if !fits { return field("about", "This record has no such link"); }
    r.name = r.name.trim().to_string(); if r.name.is_empty() || r.name.chars().count() > 120 { return field("name", "Enter a name of up to 120 characters"); }
    if r.points == 0 || !(-100..=100).contains(&r.points) { return field("points", "Between -100 and 100, but not 0"); }
    match (&r.filter, &r.signal) {
        (Some(f), None) => { if !f.is_object() || f.as_object().is_some_and(|o| o.is_empty()) { return field("filter", "Add at least one condition"); } r.days = None; r.absent = false; }
        (None, Some(s)) => { if !["any", "call", "meeting", "email", "answered"].contains(&s.as_str()) { return field("signal", "Use any, call, meeting, email or answered"); }
            if !r.days.is_some_and(|d| (1..=730).contains(&d)) { return field("days", "Between 1 and 730 days"); } }
        _ => return field("filter", "Give either conditions or something that happened"),
    }
    Ok(r)
}
/// The records of a rule's own kind that it fits.
async fn fits(tx: &mut Tx, r: &Rule) -> Result<HashSet<Uuid>> {
    let about = r.about.as_deref().unwrap_or("self"); let kind = match about { "company" => "companies", "contact" => "contacts", _ => r.resource.as_str() };
    let mut ids: Vec<Uuid> = match (&r.filter, &r.signal) {
        (Some(f), _) => crud::ids(tx, crud::resource(kind)?, &crud::ListQ { filter: Some(f.to_string()), ..Default::default() }).await?,
        (_, Some(s)) => {
            let happened = match (s.as_str(), kind) {
                ("answered", "deals") => "exists (select 1 from mail_runs m where m.status = 'replied' and m.ended_at > now() - make_interval(days => $1) and (m.deal_id = t.id or m.contact_id = t.contact_id))",
                ("answered", "contacts") => "exists (select 1 from mail_runs m where m.status = 'replied' and m.ended_at > now() - make_interval(days => $1) and m.contact_id = t.id)",
                ("answered", _) => "exists (select 1 from mail_runs m join contacts c on c.id = m.contact_id where m.status = 'replied' and m.ended_at > now() - make_interval(days => $1) and c.company_id = t.id)",
                (_, "deals") => "exists (select 1 from activities a where a.deal_id = t.id and LATELY)", (_, "contacts") => "exists (select 1 from activities a where a.contact_id = t.id and LATELY)", _ => "exists (select 1 from activities a where a.company_id = t.id and LATELY)",
            }.replace("LATELY", "a.deleted_at is null and not coalesce(a.private, false) and a.starts_at between now() - make_interval(days => $1) and now() and ($2 = 'any' and a.kind in ('call','meeting','email') or a.kind = $2)");
            sqlx::query_scalar(&format!("select t.id from {kind} t where t.deleted_at is null and $2::text is not null and {}{happened}", if r.absent { "not " } else { "" })).bind(r.days).bind(s).fetch_all(&mut *tx.c).await?
        }
        _ => vec![],
    };
    if about != "self" { ids = sqlx::query_scalar(&format!("select id from {} where deleted_at is null and {about}_id = any($1)", r.resource)).bind(&ids).fetch_all(&mut *tx.c).await?; }
    // A closed deal keeps the score it was closed with.
    if r.resource == "deals" { ids = sqlx::query_scalar("select id from deals where closed_at is null and id = any($1)").bind(&ids).fetch_all(&mut *tx.c).await?; }
    Ok(ids.into_iter().collect())
}
type Row = (Uuid, String, String, String, i32, Option<Value>, Option<String>, Option<i32>, bool);
/// Works out every score of one kind again and writes those that changed.
async fn work_out(tx: &mut Tx, resource: &str) -> Result<usize> {
    sqlx::query("select pg_advisory_xact_lock(hashtextextended(cur_org()::text || $1, 51))").bind(resource).execute(&mut *tx.c).await?;
    let rules: Vec<Row> = sqlx::query_as("select id, resource, about, name, points, filter, signal, days, absent from score_rules where resource = $1 and active and deleted_at is null order by position, created_at").bind(resource).fetch_all(&mut *tx.c).await?;
    let mut got: BTreeMap<Uuid, (i32, Vec<Uuid>)> = BTreeMap::new();
    for (id, resource, about, name, points, filter, signal, days, absent) in rules.iter().cloned() {
        // A rule on a field that is gone counts for nothing and says so; the others go on.
        sqlx::query("savepoint rule").execute(&mut *tx.c).await?;
        let r = fits(tx, &Rule { resource, about: Some(about), name, points, filter, signal, days, absent, active: None, position: None }).await;
        let (n, problem) = match r {
            Ok(ids) => { sqlx::query("release savepoint rule").execute(&mut *tx.c).await?; let n = ids.len(); for x in ids { let g = got.entry(x).or_default(); g.0 += points; g.1.push(id); } (n, None) }
            Err(e) => { sqlx::query("rollback to savepoint rule").execute(&mut *tx.c).await?; let (s, _, m, _) = e.parts(); if s.is_server_error() { return Err(e); } (0, Some(m)) }
        };
        sqlx::query("update score_rules set matched = $2, problem = $3, checked_at = now() where id = $1").bind(id).bind(n as i32).bind(problem).execute(&mut *tx.c).await?;
    }
    let open = if resource == "deals" { "and t.closed_at is null" } else { "" };
    let (ids, scores, why): (Vec<Uuid>, Vec<i32>, Vec<String>) = got.into_iter().map(|(i, (s, w))| (i, s, json!(w).to_string())).fold(Default::default(), |mut a, x| { a.0.push(x.0); a.1.push(x.1); a.2.push(x.2); a });
    let none = rules.is_empty();
    Ok(sqlx::query(&format!("with n as (select u.id, u.score, array(select jsonb_array_elements_text(u.why::jsonb)::uuid) as why from unnest($1::uuid[], $2::int[], $3::text[]) u(id, score, why)),
            x as (select t.id, case when $4 then null else coalesce(n.score, 0) end as score, coalesce(n.why, '{{}}') as why from {resource} t left join n on n.id = t.id where t.org_id = cur_org() and t.deleted_at is null {open})
        update {resource} t set score = x.score, score_rules = x.why from x where x.id = t.id and (t.score is distinct from x.score or t.score_rules is distinct from x.why)")).bind(ids).bind(scores).bind(why).bind(none).execute(&mut *tx.c).await?.rows_affected() as usize)
}
async fn again(app: &App, org: Uuid, resource: &str) -> Result<()> { let mut tx = Tx::begin(&app.pool, Who::system(org, "system")).await?; work_out(&mut tx, resource).await?; tx.commit().await }
/// Every ten minutes: records change, and days go by.
pub async fn run_due(app: &App) -> Result<()> {
    let mut all = Tx::all_orgs(&app.pool).await?; let due: Vec<(Uuid, String)> = sqlx::query_as("select distinct org_id, resource from score_rules where active and deleted_at is null and (checked_at is null or checked_at < now() - interval '10 minutes')").fetch_all(&mut *all).await?; drop(all);
    for (org, r) in due { if let Err(e) = again(app, org, &r).await { tracing::error!(%org, resource = r, error = ?e, "working out scores failed"); } } Ok(())
}

const SHOWN: &str = "select jsonb_build_object('id', id, 'resource', resource, 'about', about, 'name', name, 'points', points, 'filter', filter, 'signal', signal, 'days', days, 'absent', absent, 'active', active, 'position', position, 'matched', matched, 'problem', problem, 'checked_at', checked_at) from score_rules where deleted_at is null and ($1::uuid is null or id = $1) order by resource, position, created_at";
async fn rules_h(ctx: Ctx) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Crm, Access::Read)?; let v: Vec<Value> = sqlx::query_scalar(SHOWN).bind(None::<Uuid>).fetch_all(&mut *tx.c).await?; Ok(Json(json!({"data": v, "can_change": change(&tx).is_ok()})))
}
async fn save(ctx: &Ctx, id: Option<Uuid>, r: Rule) -> Result<Value> {
    let mut tx = ctx.tx().await?; change(&tx)?; let r = tidy(r)?; fits(&mut tx, &r).await?; // which says what is wrong with the conditions
    let was: Option<String> = match id { Some(i) => Some(sqlx::query_scalar("select resource from score_rules where id = $1 and deleted_at is null for update").bind(i).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Rule"))?), None => None };
    if was.as_ref().is_some_and(|w| *w != r.resource) { return field("resource", "Make a new rule for another kind of record"); }
    if id.is_none() && sqlx::query_scalar::<_, i64>("select count(*) from score_rules where resource = $1 and deleted_at is null").bind(&r.resource).fetch_one(&mut *tx.c).await? >= 50 { return Err(Error::Conflict("50 rules is the most for one kind of record".into())); }
    let i: Uuid = sqlx::query_scalar(if id.is_some() { "update score_rules set about = $3, name = $4, points = $5, filter = $6, signal = $7, days = $8, absent = $9, active = coalesce($10, active), position = coalesce($11, position), problem = null where id = $1 and resource = $2 returning id" }
        else { "insert into score_rules (id, resource, about, name, points, filter, signal, days, absent, active, position) values (coalesce($1, gen_random_uuid()), $2, $3, $4, $5, $6, $7, $8, $9, coalesce($10, true), coalesce($11, (select coalesce(max(position), 0) + 1 from score_rules where resource = $2))) returning id" })
        .bind(id).bind(&r.resource).bind(&r.about).bind(&r.name).bind(r.points).bind(&r.filter).bind(&r.signal).bind(r.days).bind(r.absent).bind(r.active).bind(r.position).fetch_one(&mut *tx.c).await?;
    platform::audit(&mut tx, if id.is_some() { "updated" } else { "created" }, "score_rule", i, &r.name, json!({"points": r.points})).await?; tx.commit().await?; again(&ctx.app, ctx.who.org, &r.resource).await?;
    let mut tx = ctx.tx().await?; Ok(sqlx::query_scalar(SHOWN).bind(Some(i)).fetch_one(&mut *tx.c).await?)
}
async fn add_h(ctx: Ctx, Json(r): Json<Rule>) -> Result<(StatusCode, Json<Value>)> { Ok((StatusCode::CREATED, Json(save(&ctx, None, r).await?))) }
async fn set_h(ctx: Ctx, Path(id): Path<Uuid>, Json(r): Json<Rule>) -> Result<Json<Value>> { Ok(Json(save(&ctx, Some(id), r).await?)) }
async fn drop_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> {
    let mut tx = ctx.tx().await?; change(&tx)?; let r: Option<(String, String)> = sqlx::query_as("update score_rules set deleted_at = now() where id = $1 and deleted_at is null returning resource, name").bind(id).fetch_optional(&mut *tx.c).await?; let Some((resource, name)) = r else { return Err(not_found("Rule")) };
    platform::audit(&mut tx, "deleted", "score_rule", id, &name, json!({})).await?; tx.commit().await?; again(&ctx.app, ctx.who.org, &resource).await?; Ok(StatusCode::NO_CONTENT)
}
/// How many records a rule would fit, before it is saved. Counted among those the caller sees.
async fn check_h(ctx: Ctx, Json(r): Json<Rule>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; change(&tx)?; let r = tidy(r)?; let n = fits(&mut tx, &r).await?.len(); Ok(Json(json!({"matches": n}))) }
async fn why_h(ctx: Ctx, Path((resource, id)): Path<(String, Uuid)>) -> Result<Json<Value>> {
    if !KINDS.contains(&resource.as_str()) { return Err(not_found("Score")); } let mut tx = ctx.tx().await?; let v = crud::fetch(&mut tx, crud::resource(&resource)?, id).await?;
    let because: Vec<Value> = sqlx::query_scalar(&format!("select jsonb_build_object('rule_id', r.id, 'name', r.name, 'points', r.points) from {resource} t join score_rules r on r.id = any(t.score_rules) where t.id = $1 order by abs(r.points) desc, r.position")).bind(id).fetch_all(&mut *tx.c).await?;
    Ok(Json(json!({"score": v["score"], "because": because})))
}
