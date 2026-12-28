//! Cover: somebody is away for some days, or goes for good, and colleagues take what they have. One plan does both.
//!
//! [`work`] says what there is, [`team`] who could take it, [`plan`] checks and saves what was chosen, [`moves`] carries it out and takes it back.
mod moves; mod plan; mod team; mod work;
use super::util::*;
use crate::{ctx::{App, Ctx, Tx}, error::{Error, Result, field}, platform};
use axum::{Json, Router, extract::{Path, Query}, http::StatusCode, routing::{get, post}};
use chrono::{Days, NaiveDate};
use keystead_core::caps::{Access, Module};
use moves::{PLAN, Plan, Row, Why};
use plan::Ask;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::{BTreeSet, HashMap, HashSet};
use uuid::Uuid;
use work::Reach;

pub use moves::{made_by_rule, run_due, time_off};
pub fn routes() -> Router<App> {
    Router::new().route("/cover", get(list).post(apply)).route("/cover/work", get(show_work)).route("/cover/candidates", post(candidates)).route("/cover/suggest", post(suggest)).route("/cover/preview", post(preview))
        .route("/cover/needs", get(needs)).route("/cover/mine", get(mine)).route("/cover/{id}", get(one)).route("/cover/{id}/accept", post(accept)).route("/cover/{id}/decline", post(decline)).route("/cover/{id}/end", post(end)).route("/cover/{id}/extend", post(extend)).route("/cover/{id}/undo", post(undo))
}
async fn faces(tx: &mut Tx, l: impl IntoIterator<Item = Uuid>) -> Result<HashMap<Uuid, Value>> {
    let ids: Vec<Uuid> = l.into_iter().collect::<BTreeSet<_>>().into_iter().collect(); let v: Vec<(Uuid, Value)> = sqlx::query_as("select id, jsonb_build_object('id', id, 'name', name, 'color', color, 'avatar_url', avatar_url, 'title', title) from users where id = any($1)").bind(ids).fetch_all(&mut *tx.c).await?; Ok(v.into_iter().collect())
}

// ───────────── looking ─────────────
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Q { #[serde(default)] user_id: Option<Uuid>, #[serde(default, alias = "start_date")] from: Option<NaiveDate>, #[serde(default, alias = "end_date")] to: Option<NaiveDate>, #[serde(default)] for_good: bool, #[serde(default)] half_day: bool, #[serde(default)] time_off_id: Option<Uuid> }
async fn show_work(ctx: Ctx, Query(q): Query<Q>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let ask = Ask { user_id: q.user_id, start_date: q.from, end_date: q.to, for_good: q.for_good, half_day: q.half_day, time_off_id: q.time_off_id, ..Default::default() };
    let p = ask.period(&mut tx).await?; let reach = work::reach(&mut tx, p.user).await?; let f = work::find(&mut tx, &p, &reach).await?; let face = faces(&mut tx, [p.user]).await?;
    let live: Vec<Plan> = sqlx::query_as(&format!("select {PLAN} from cover_plans l where l.user_id = $1 and l.deleted_at is null and l.status in ('proposed','planned','active') and l.start_date <= $3 and coalesce(l.end_date, 'infinity') >= $2 order by l.start_date, l.id")).bind(p.user).bind(p.from).bind(p.last()).fetch_all(&mut *tx.c).await?;
    let covers = short(&mut tx, &live).await?; let waits = plan::needs_yes(&mut tx, &reach).await?;
    Ok(Json(json!({"user": face.get(&p.user), "start_date": p.from, "end_date": p.to, "half_day": p.half, "for_good": p.for_good(), "time_off_id": q.time_off_id, "pieces": f.list.iter().map(work::Piece::json).collect::<Vec<_>>(), "summary": work::sum(&f.list), "hidden": f.hidden, "covers": covers, "needs_yes": waits, "all": !matches!(reach, Reach::Projects(_))})))
}
async fn candidates(ctx: Ctx, Json(ask): Json<Ask>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let p = ask.period(&mut tx).await?; let reach = work::reach(&mut tx, p.user).await?; let f = work::find(&mut tx, &p, &reach).await?;
    let Some(x) = f.list.iter().find(|x| Some(&x.key) == ask.key.as_ref()) else { return field("key", "Choose one of the pieces of work") };
    // What is chosen for the other pieces already takes up their time.
    let mut t = team::load(&mut tx, &p, &f.list).await?; let (chosen, _) = plan::sort_out(&f.list, &ask.pieces.iter().filter(|c| c.key != x.key).cloned().collect::<Vec<_>>(), &p); plan::fill(&mut t, &chosen, &p);
    let (a, z) = x.span(&p); Ok(Json(json!({"piece": x.json(), "from": a, "to": z, "candidates": t.candidates(x, &p)})))
}
async fn suggest(ctx: Ctx, Json(ask): Json<Ask>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let p = ask.period(&mut tx).await?; let reach = work::reach(&mut tx, p.user).await?; let f = work::find(&mut tx, &p, &reach).await?; let mut t = team::load(&mut tx, &p, &f.list).await?; let before = t.free_now(&p);
    let (chosen, _) = plan::sort_out(&f.list, &ask.pieces, &p); plan::fill(&mut t, &chosen, &p); let named: HashSet<&str> = ask.pieces.iter().map(|c| c.key.as_str()).collect();
    let open: Vec<&work::Piece> = f.list.iter().filter(|x| !named.contains(x.key.as_str()) && ask.keys.as_ref().is_none_or(|k| k.contains(&x.key))).collect(); let (found, nobody) = t.suggest(&open, &p);
    let title = |k: &str| f.list.iter().find(|x| x.key == k).map(|x| x.title.clone());
    let pieces: Vec<Value> = found.into_iter().map(|(c, why)| { let mut v = json!(c); v["title"] = json!(title(&c.key)); v["reasons"] = json!(why); v }).collect(); let nobody: Vec<Value> = nobody.into_iter().map(|mut n| { n["title"] = json!(title(n["key"].as_str().unwrap_or(""))); n }).collect();
    Ok(Json(json!({"pieces": pieces, "nobody": nobody, "people": t.loads(&before, &p)})))
}
async fn preview(ctx: Ctx, Json(ask): Json<Ask>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; Ok(Json(plan::preview(&mut tx, &ask).await?)) }

/// People who are away soon and whose work nobody has yet, among those the caller decides about.
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Soon { #[serde(default)] days: Option<u64>, /** Also people who only have work in projects the caller manages. */ #[serde(default)] user_id: Option<Uuid> }
async fn needs(ctx: Ctx, Query(q): Query<Soon>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let me = tx.who.user; let today = org(&mut tx).await?.today; let last = today + Days::new(q.days.unwrap_or(21).clamp(1, 366)); if tx.who.role == "guest" { return Ok(Json(json!({"data": []}))); }
    type Off = (Uuid, Uuid, NaiveDate, NaiveDate, bool, String, Option<Uuid>);
    let l: Vec<Off> = sqlx::query_as("select t.id, t.user_id, t.start_date, t.end_date, t.half_day, t.status, (select l.id from cover_plans l where l.user_id = t.user_id and l.deleted_at is null and l.status in ('proposed','planned','active') and l.start_date <= t.end_date and coalesce(l.end_date, 'infinity') >= t.start_date order by l.created_at limit 1) from time_off t join memberships m on m.user_id = t.user_id and m.org_id = cur_org() and m.active
        where t.deleted_at is null and t.status <> 'rejected' and t.end_date >= $1 and t.start_date <= $2 and ($3::uuid is null or t.user_id = $3) order by t.start_date, t.id limit 60").bind(today).bind(last).bind(q.user_id).fetch_all(&mut *tx.c).await?;
    let mut out = vec![]; let mut reaches: HashMap<Uuid, Option<Reach>> = HashMap::new();
    for (t, user, a, z, half, status, covered) in l {
        if let std::collections::hash_map::Entry::Vacant(e) = reaches.entry(user) { let r = match work::reach(&mut tx, user).await { Ok(r) => Some(r), Err(Error::Forbidden(_)) => None, Err(e) => return Err(e) }; e.insert(r); } let Some(Some(r)) = reaches.get(&user).cloned() else { continue };
        let p = work::period(&mut tx, user, a, Some(z), half).await?; let f = work::find(&mut tx, &p, &r).await?; let s = work::sum(&f.list); if s["text"] == "" { continue; }
        out.push(json!({"time_off_id": t, "user_id": user, "start_date": a, "end_date": z, "half_day": half, "status": status, "plan_id": covered, "summary": s, "mine": me == Some(user)})); if out.len() == 30 { break; }
    }
    let f = faces(&mut tx, out.iter().filter_map(|v| id(&v["user_id"]))).await?; for v in &mut out { v["user"] = json!(id(&v["user_id"]).and_then(|u| f.get(&u))); } Ok(Json(json!({"data": out})))
}
/// What the caller does for others right now or soon, by the thing it is about, so that every page can say so.
async fn mine(ctx: Ctx) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let me = tx.who.uid()?; let all = tx.who.can(Module::Resourcing, Access::Read);
    type R = (Uuid, Uuid, String, NaiveDate, NaiveDate, String, String, Uuid, Value, bool);
    let l: Vec<R> = sqlx::query_as("select l.id, l.user_id, u.name, l.start_date, l.end_date, l.status, c.kind, c.object_id, c.after, $1 = any(c.to_ids) from cover_pieces c join cover_plans l on l.id = c.plan_id join users u on u.id = l.user_id where l.status in ('planned','active') and l.deleted_at is null and c.deleted_at is null and c.state in ('given','waiting') and c.choice = 'give' and l.end_date is not null and ($1 = any(c.to_ids) or $2 and c.kind = 'booking') order by l.end_date, c.id").bind(me).bind(all).fetch_all(&mut *tx.c).await?;
    let (mut tasks, mut books, mut plans) = (Map::new(), Map::new(), vec![]); let mut seen = HashSet::new();
    for (p, user, name, a, z, status, kind, o, after, own) in l {
        let v = json!({"plan_id": p, "user": {"id": user, "name": name}, "from": a, "until": z, "active": status == "active"});
        if own && seen.insert(p) { plans.push(v.clone()); }
        if kind == "task" && own { tasks.insert(o.to_string(), v); }
        else if kind == "booking" { for r in after["rows"].as_array().into_iter().flatten().filter(|r| id(&r["user_id"]) != Some(user) && !r["user_id"].is_null()) { if let Some(k) = r["id"].as_str() { books.insert(k.into(), v.clone()); } } }
    }
    Ok(Json(json!({"plans": plans, "tasks": tasks, "bookings": books})))
}

#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct L { #[serde(default)] user_id: Option<Uuid>, /** Whoever takes something over. */ #[serde(default)] covering: Option<Uuid>, #[serde(default)] status: Option<String>, #[serde(default)] limit: Option<i64> }
/// Who may know of a plan: the person, those who help, whoever made it, and whoever decides about their work.
async fn sees(tx: &mut Tx, p: &Plan) -> Result<Option<Reach>> {
    let me = tx.who.user; let r = match work::reach(tx, p.user_id).await { Ok(r) => Some(r), Err(Error::Forbidden(_)) => None, Err(e) => return Err(e) }; if matches!(r, Some(Reach::All | Reach::Own)) { return Ok(r); }
    if p.created_by.is_some() && p.created_by == me || me.is_some() && moves::helpers(tx, p.id).await?.contains(&me.unwrap_or_default()) { return Ok(Some(r.unwrap_or(Reach::Projects(vec![])))); } Ok(None)
}
async fn list(ctx: Ctx, Query(q): Query<L>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let me = tx.who.user; if let Some(s) = &q.status && !["open", "proposed", "planned", "active", "ended", "undone", "declined"].contains(&s.as_str()) { return field("status", "Use open, proposed, planned, active, ended, undone or declined"); }
    let l: Vec<Plan> = sqlx::query_as(&format!("select {PLAN} from cover_plans l where l.deleted_at is null and ($1::uuid is null or l.user_id = $1) and ($2::uuid is null or exists (select 1 from cover_pieces c where c.plan_id = l.id and c.deleted_at is null and $2 = any(c.to_ids))) and ($3::text is null or l.status = $3 or $3 = 'open' and l.status in ('proposed','planned','active'))
        and ($4 or l.user_id = $5 or l.created_by = $5 or exists (select 1 from cover_pieces c where c.plan_id = l.id and c.deleted_at is null and $5 = any(c.to_ids)) or $6 and not exists (select 1 from people_profiles p where p.user_id = l.user_id and p.manager_id is not null and p.deleted_at is null) or exists (select 1 from people_profiles p where p.user_id = l.user_id and p.manager_id = $5 and p.deleted_at is null))
        order by l.status not in ('proposed','planned','active'), case when l.status in ('proposed','planned','active') then l.start_date end, l.created_at desc, l.id limit $7")).bind(q.user_id).bind(q.covering).bind(&q.status).bind(work::runs(&tx.who)).bind(me).bind(tx.who.role == "manager").bind(q.limit.unwrap_or(100).clamp(1, 200)).fetch_all(&mut *tx.c).await?;
    Ok(Json(json!({"data": short(&mut tx, &l).await?})))
}
/// Plans without their pieces: who, when, who helps and how much.
async fn short(tx: &mut Tx, l: &[Plan]) -> Result<Vec<Value>> {
    let ids: Vec<Uuid> = l.iter().map(|p| p.id).collect(); type N = (Uuid, i64, Option<Vec<Uuid>>, Option<f64>); let n: Vec<N> = sqlx::query_as("select c.plan_id, count(*), (select array_agg(distinct u) from cover_pieces x, unnest(x.to_ids) u where x.plan_id = c.plan_id and x.deleted_at is null), (sum((select sum(h) from unnest(c.hours) h)))::float8 from cover_pieces c where c.plan_id = any($1) and c.deleted_at is null group by 1").bind(&ids).fetch_all(&mut *tx.c).await?; let n: HashMap<Uuid, _> = n.into_iter().map(|x| (x.0, (x.1, x.2.unwrap_or_default(), x.3.unwrap_or(0.0)))).collect();
    let f = faces(tx, l.iter().map(|p| p.user_id).chain(n.values().flat_map(|x| x.1.clone()))).await?;
    Ok(l.iter().map(|p| { let e = (0, vec![], 0.0); let (c, who, h) = n.get(&p.id).unwrap_or(&e); json!({"id": p.id, "user": f.get(&p.user_id), "status": p.status, "for_good": p.for_good, "start_date": p.start_date, "end_date": p.end_date, "half_day": p.half_day, "time_off_id": p.time_off_id, "note": p.note, "pieces_count": c, "hours": work::r2(*h), "people": who.iter().filter_map(|u| f.get(u)).collect::<Vec<_>>(), "created_at": p.created_at}) }).collect())
}
async fn full(tx: &mut Tx, id_: Uuid) -> Result<Value> {
    let p = moves::plan(tx, id_).await?; let Some(reach) = sees(tx, &p).await? else { return Err(crate::error::not_found("Cover plan")) }; let me = tx.who.uid()?; let mut v = short(tx, std::slice::from_ref(&p)).await?.remove(0); let l = moves::rows(tx, p.id).await?;
    let all = matches!(reach, Reach::All | Reach::Own) || p.created_by == Some(me); let f = faces(tx, l.iter().flat_map(|r| r.to_ids.clone()).chain(p.said_yes.clone()).chain(p.decided_by).chain(p.created_by)).await?;
    // Titles go only to people who could open the thing itself.
    let of = |k: &[&str]| l.iter().filter(|r| k.contains(&r.kind.as_str())).map(|r| r.object_id).collect::<Vec<_>>();
    let mut names: HashMap<Uuid, (String, Option<String>, Option<String>)> = sqlx::query_as::<_, (Uuid, String, Uuid, String)>("select i.id, i.name, b.id, b.name from items i join boards b on b.id = i.board_id where i.id = any($1) and board_access(b.id) <> 'none'").bind(of(&["task"])).fetch_all(&mut *tx.c).await?.into_iter().map(|x| (x.0, (x.1, Some(format!("/boards/{}?item={}", x.2, x.0)), Some(x.3)))).collect();
    let planner = tx.who.can(Module::Resourcing, Access::Read); let projects = tx.who.can(Module::Projects, Access::Read);
    names.extend(sqlx::query_as::<_, (Uuid, Option<String>, Option<String>)>("select b.id, case when $2 then p.name end, b.note from bookings b left join projects p on p.id = b.project_id where b.id = any($1)").bind(of(&["booking"])).bind(projects).fetch_all(&mut *tx.c).await?.into_iter().map(|x| (x.0, (x.1.or(x.2).unwrap_or_else(|| "Booked time".into()), planner.then(|| format!("/planner?booking={}", x.0)), None))));
    let mut pieces = vec![]; let mut hidden = 0;
    for r in &l {
        if !all && !r.to_ids.contains(&me) { hidden += 1; continue; }
        let n = match r.kind.as_str() { "task" | "booking" => names.get(&r.object_id).cloned(), "approvals" => Some(("Documents that wait for approval".into(), Some("/inbox?tab=approvals".into()), None)), "meeting" if all || r.to_ids.contains(&me) => sqlx::query_scalar::<_, String>("select subject from activities where id = $1 and (not private or owner_id = $2)").bind(r.object_id).bind(me).fetch_optional(&mut *tx.c).await?.map(|s| (s, Some("/calendar".into()), None)), "recurring" => sqlx::query_scalar::<_, String>("select name from recurring_rules where id = $1").bind(r.object_id).fetch_optional(&mut *tx.c).await?.map(|s| (s, Some("/settings/recurring".into()), None)), _ if platform::visible(tx, &r.object_type, r.object_id).await? => Some((if r.kind == "people_profiles" { "Somebody they manage".into() } else { platform::title_of(tx, &r.object_type, r.object_id).await? }, Some(platform::path_of(&r.object_type, r.object_id, None)), None)), _ => None };
        pieces.push(piece(r, n, &f));
    }
    let boss = reach == Reach::All; let own = reach == Reach::Own; let decide = boss || own || p.created_by == Some(me); let asked = l.iter().any(|r| r.to_ids.contains(&me)); let live = p.live(); let temp = !p.for_good; let fresh = p.applied_at.is_some_and(|a| a > chrono::Utc::now() - chrono::Duration::days(7)); let waits = plan::needs_yes(tx, &reach).await?;
    v["pieces"] = json!(pieces); v["hidden"] = json!(hidden); v["created_by"] = json!(p.created_by.and_then(|c| f.get(&c))); v["decided_by"] = json!(p.decided_by.and_then(|c| f.get(&c))); v["said_yes"] = json!(p.said_yes); v["applied_at"] = json!(p.applied_at); v["started_at"] = json!(p.started_at); v["ended_at"] = json!(p.ended_at);
    v["result"] = if p.started_at.is_some() { let (mut n, words) = moves::result(tx, &p).await?; n["text"] = json!(words); n } else { Value::Null };
    v["can"] = json!({"accept": p.status == "proposed" && (boss && !own || asked && !p.said_yes.contains(&me)), "decline": p.status == "proposed" && (boss || asked), "end": decide && live && temp && p.status != "proposed", "extend": decide && live && temp && (!own || !waits), "undo": decide && (p.status == "proposed" || fresh && (live || p.for_good && p.status == "ended"))}); Ok(v)
}
fn piece(r: &Row, n: Option<(String, Option<String>, Option<String>)>, f: &HashMap<Uuid, Value>) -> Value {
    let (title, url, board) = match n { Some((t, u, b)) => (Some(t), u, b), None => (None, None, None) };
    json!({"id": r.id, "kind": r.kind, "object_type": r.object_type, "object_id": r.object_id, "title": title, "url": url, "board": board, "choice": r.choice, "state": r.state, "why": r.why, "hours": r.need, "new_date": r.new_date, "role_id": r.job_role_id, "to": r.to_ids.iter().enumerate().map(|(i, u)| json!({"user": f.get(u), "hours": r.hours.as_ref().and_then(|h| h.get(i))})).collect::<Vec<_>>()})
}
async fn one(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; Ok(Json(full(&mut tx, id).await?)) }

// ───────────── doing ─────────────
async fn apply(ctx: Ctx, Json(ask): Json<Ask>) -> Result<(StatusCode, Json<Value>)> { let mut tx = ctx.tx().await?; let id = plan::apply(&mut tx, &ask).await?; let v = full(&mut tx, id).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(v))) }
async fn accept(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; moves::accept(&mut tx, id).await?; done(tx, id).await }
#[derive(Default, Deserialize)] #[serde(default, deny_unknown_fields)] struct No { note: Option<String> }
async fn decline(ctx: Ctx, Path(id): Path<Uuid>, b: Option<Json<No>>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let note = b.and_then(|b| b.0.note).filter(|n| !n.trim().is_empty()); if note.as_ref().is_some_and(|n| n.chars().count() > 2000) { return field("note", "Use up to 2,000 characters"); } moves::decline(&mut tx, id, note.as_deref()).await?; done(tx, id).await }
async fn done(mut tx: Tx, id: Uuid) -> Result<Json<Value>> { let v = full(&mut tx, id).await?; let n = v["pieces_count"].as_i64().unwrap_or(1) as i32; tx.changes += n; tx.commit().await?; Ok(Json(v)) }
/// The plan, held, when the caller may change it.
async fn mayor(tx: &mut Tx, id: Uuid) -> Result<(Plan, Reach)> { let p = moves::hold(tx, id).await?; let Some(r) = sees(tx, &p).await? else { return Err(crate::error::not_found("Cover plan")) }; if matches!(r, Reach::Projects(_)) && p.created_by != tx.who.user { return Err(Error::Forbidden("Whoever made the plan, the person or a manager can change it".into())); } Ok((p, r)) }
async fn as_server<T>(tx: &mut Tx, f: impl AsyncFnOnce(&mut Tx) -> Result<T>) -> Result<T> { let who = moves::server(tx, tx.who.user); let me = platform::become_who(tx, who).await?; let r = f(tx).await; platform::become_who(tx, me).await?; r }
async fn end(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let (p, _) = mayor(&mut tx, id).await?; if p.for_good { return Err(Error::Conflict("Handing over for good has no end".into())); }
    if !p.live() { return Err(Error::Conflict("This is over already".into())); }
    if p.status == "proposed" { return Err(Error::Conflict("This hasn't been agreed yet. Take it back instead.".into())); }
    // Ended before it began is the same as never.
    let why = if p.started_at.is_some() { Why::Early } else { Why::Undo }; as_server(&mut tx, async |tx| moves::finish(tx, &p, why).await).await?; done(tx, id).await
}
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Till { end_date: NaiveDate }
async fn extend(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Till>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let (p, r) = mayor(&mut tx, id).await?; if p.for_good { return Err(Error::Conflict("Handing over for good has no end".into())); }
    if !p.live() { return Err(Error::Conflict("This is over already".into())); }
    if plan::needs_yes(&mut tx, &r).await? { return Err(Error::Forbidden("Ask your manager to change the days".into())); }
    let today = org(&mut tx).await?.today; if b.end_date < today.max(p.start_date) { return field("end_date", "Choose a day from today on, or end the cover now"); }
    if (b.end_date - p.start_date).num_days() > 730 { return field("end_date", "Choose up to two years, or hand over for good"); }
    as_server(&mut tx, async |tx| moves::shift(tx, &p, p.start_date, b.end_date, p.half_day).await).await?;
    // Whoever helps longer may be full or away by then: that is said, not decided.
    let q = work::Period { user: p.user_id, name: p.name.clone(), from: p.start_date, to: Some(b.end_date), half: p.half_day, today }; let help = moves::helpers(&mut tx, id).await?; let t = team::load(&mut tx, &q, &[]).await?; let full_: Vec<Value> = t.mates.iter().filter(|m| help.contains(&m.id) && !m.full().is_empty()).map(|m| json!({"user_id": m.id, "name": m.name, "days": m.full()})).collect();
    let Json(mut v) = done(tx, id).await?; v["too_full"] = json!(full_); Ok(Json(v))
}
async fn undo(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let (p, _) = mayor(&mut tx, id).await?;
    if p.status == "proposed" { sqlx::query("update cover_plans set status = 'undone', ended_at = now() where id = $1").bind(id).execute(&mut *tx.c).await?; platform::audit(&mut tx, "cover_undone", "cover_plan", id, &p.name, json!({"user_id": p.user_id})).await?; return done(tx, id).await; }
    if !(p.live() || p.for_good && p.status == "ended") { return Err(Error::Conflict("This is over already".into())); }
    if p.applied_at.is_none_or(|a| a < chrono::Utc::now() - chrono::Duration::days(7)) { return Err(Error::Conflict("Too much has happened since. End the cover instead.".into())); }
    as_server(&mut tx, async |tx| moves::finish(tx, &p, Why::Undo).await).await?; done(tx, id).await
}
