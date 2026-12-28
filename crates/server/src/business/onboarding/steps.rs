//! One step: what somebody sees of it, and what they do with it.
use super::*;
use crate::{crud, ctx::Ctx, error::field, platform::updates};
use axum::{Json, Router, extract::Path, routing::{get, post}};
use chrono::TimeDelta;
use serde::Deserialize;
use serde_json::Map;

pub(super) fn routes() -> Router<App> {
    Router::new().route("/onboarding/steps/{id}", get(one).patch(change)).route("/onboarding/steps/{id}/done", post(done)).route("/onboarding/steps/{id}/undo", post(undo)).route("/onboarding/steps/{id}/skip", post(skip)).route("/onboarding/steps/{id}/approve", post(approve))
        .route("/onboarding/steps/{id}/meeting", post(meeting)).route("/onboarding/steps/{id}/agreement", post(agreement)).route("/onboarding/steps/{id}/ask", post(ask))
}

async fn all(tx: &mut Tx, j: Uuid) -> Result<Vec<Step>> { as_server!(tx, tx, Ok(sqlx::query_as("select * from onboarding_steps where journey_id = $1 and deleted_at is null and status <> 'dropped' order by phase_position, position, created_at, id").bind(j).fetch_all(&mut *tx.c).await?)) }
/// The step that has to come first, where a phase goes in order.
fn before<'a>(l: &'a [Step], s: &Step) -> Option<&'a Step> { if !s.ordered { return None; } l.iter().find(|x| x.phase == s.phase && x.required && matches!(x.status.as_str(), "open" | "check") && (x.position, x.id) < (s.position, s.id) && x.position < s.position) }

/// The steps the caller may see, as a page shows them.
pub(super) async fn views(tx: &mut Tx, j: &Journey, p: Part, only: Option<Uuid>) -> Result<Vec<Value>> {
    let me = tx.who.user; let l = all(tx, j.id).await?; let mine = |s: &Step| me.is_some_and(|m| s.owner_ids.contains(&m)); let yes = |s: &Step| s.approver_id.is_some() && s.approver_id == me; let today = org(tx).await?.today;
    let see: Vec<&Step> = l.iter().filter(|s| (p.whole() || mine(s) || yes(s)) && only.is_none_or(|o| o == s.id)).collect(); let ids: Vec<Uuid> = see.iter().map(|s| s.id).collect(); let f = faces(tx, see.iter().flat_map(|s| s.owner_ids.iter().copied().chain(s.approver_id).chain(s.done_by))).await?;
    let said: HashMap<Uuid, (i64, i64)> = sqlx::query_as::<_, (Uuid, i64, i64)>("select u.object_id, count(*), count(*) filter (where u.parent_id is null and u.assigned_to is not null and u.resolved_at is null and not exists (select 1 from updates r where r.parent_id = u.id and r.deleted_at is null)) from updates u where u.object_type = 'onboarding_step' and u.object_id = any($1) and u.deleted_at is null group by 1").bind(&ids).fetch_all(&mut *tx.c).await?.into_iter().map(|x| (x.0, (x.1, x.2))).collect();
    let mut asked: HashMap<Uuid, Vec<Value>> = HashMap::new(); for (k, v) in sqlx::query_as::<_, (Uuid, Value)>("select f.step_key, jsonb_build_object('id', f.id, 'question', f.question, 'answer', f.answer, 'source', f.source, 'by', u.name) from onboarding_faq f left join users u on u.id = f.answered_by where f.plan_id = any($1) and f.step_key = any($2) and f.status = 'kept' and f.deleted_at is null order by f.created_at").bind(&j.plan_ids).bind(see.iter().filter_map(|s| s.step_key).collect::<Vec<_>>()).fetch_all(&mut *tx.c).await? { asked.entry(k).or_default().push(v); }
    // Only those who may read answers get any rows here; the table's own policy says so, too.
    let mut answers: HashMap<Uuid, Vec<Value>> = HashMap::new(); if p.answers() { for (k, v) in sqlx::query_as::<_, (Uuid, Value)>("select step_id, jsonb_build_object('try', try, 'answers', answers, 'points', points, 'out_of', out_of, 'passed', passed, 'at', created_at) from onboarding_answers where step_id = any($1) and deleted_at is null order by created_at").bind(&ids).fetch_all(&mut *tx.c).await? { answers.entry(k).or_default().push(v); } }
    let meets: HashMap<Uuid, Value> = sqlx::query_as::<_, (Uuid, Value)>("select id, jsonb_build_object('id', id, 'starts_at', starts_at, 'ends_at', ends_at) from activities where id = any($1) and deleted_at is null").bind(see.iter().filter_map(|s| s.activity_id).collect::<Vec<_>>()).fetch_all(&mut *tx.c).await?.into_iter().collect();
    let papers: HashMap<Uuid, String> = as_server!(tx, tx, Ok(sqlx::query_as("select id, status from agreements where id = any($1) and deleted_at is null").bind(see.iter().filter_map(|s| s.agreement_id).collect::<Vec<_>>()).fetch_all(&mut *tx.c).await?))?.into_iter().collect();
    let uploads: HashMap<Uuid, Vec<Value>> = { let l: Vec<Uuid> = see.iter().filter(|s| s.kind == "upload" && (p.answers() || mine(s) || yes(s))).map(|s| s.id).collect(); let mut m: HashMap<Uuid, Vec<Value>> = HashMap::new(); for (o, v) in sqlx::query_as::<_, (Uuid, Value)>("select object_id, jsonb_build_object('id', id, 'name', name, 'mime', mime, 'size', size) from files where object_type = 'onboarding_upload' and object_id = any($1) and deleted_at is null order by created_at").bind(l).fetch_all(&mut *tx.c).await? { m.entry(o).or_default().push(v); } m };
    let mut out = vec![]; let over = !j.live() && j.status != "done";
    for s in see {
        let b = s.body(); let first = before(&l, s); let mut v = if p.answers() && !p.me { json!(b) } else { b.for_the_person() }; let mats = materials::shown(tx, &b.materials).await?; let own = mine(s); let (n, open) = said.get(&s.id).copied().unwrap_or((0, 0));
        // A document that changed after it was confirmed says so; asking again is up to whoever looks after the plan.
        let moved = s.kind == "confirm" && s.status == "done" && mats.iter().any(|m| s.confirmed.as_array().into_iter().flatten().any(|c| c["of"] == m["of"] && c["version"] != m["now"] && !m["now"].is_null()));
        let person_only = matches!(s.kind.as_str(), "confirm" | "questions" | "sign"); let act = !over && j.status != "paused" && s.open() && first.is_none();
        for (k, x) in [("id", json!(s.id)), ("key", json!(s.step_key)), ("journey_id", json!(s.journey_id)), ("plan_id", json!(s.plan_id)), ("phase", json!(s.phase)), ("phase_day", json!(s.phase_day)), ("ordered", json!(s.ordered)), ("title", json!(s.title)), ("required", json!(s.required)), ("minutes", json!(s.minutes)), ("text", json!(b.text)), ("materials", json!(mats)), ("who", json!(s.who)), ("people", json!(s.owner_ids.iter().filter_map(|u| f.get(u)).collect::<Vec<_>>())), ("approver", json!(s.approver)), ("approver_user", json!(s.approver_id.and_then(|u| f.get(&u)))), ("due_on", json!(s.due_on)), ("late", json!(s.open() && s.due_on.is_some_and(|d| d < today))), ("status", json!(s.status)), ("done_on", json!(s.done_on)), ("done_by", json!(s.done_by.and_then(|u| f.get(&u)))), ("why", json!(s.why)), ("note", json!(s.note)), ("tries_used", json!(s.tries)), ("confirmed", s.confirmed.clone()), ("changed_since", json!(moved)), ("asked_again", json!(s.asked_again_at.is_some())),
            ("first", json!(first.map(|x| json!({"id": x.id, "title": x.title})))), ("meeting", json!(s.activity_id.and_then(|a| meets.get(&a)))), ("agreement", json!(s.agreement_id.map(|a| json!({"id": a, "status": papers.get(&a)})))), ("files", json!(uploads.get(&s.id).cloned().unwrap_or_default())), ("comments", json!(n)), ("open_questions", json!(open)), ("asked_before", json!(s.step_key.and_then(|k| asked.get(&k)).cloned().unwrap_or_default())), ("results", json!(answers.get(&s.id).cloned().unwrap_or_default())), ("mine", json!(own)),
            ("can", json!({"done": act && (own || p.leads() && !person_only) && s.kind != "sign", "approve": !over && s.status == "check" && (yes(s) || p.leads()), "undo": !over && matches!(s.status.as_str(), "done" | "check" | "skipped") && s.kind != "sign" && (own && s.status != "skipped" || p.leads() || own && !s.required), "skip": !over && s.open() && (p.leads() || own && !s.required), "change": !over && p.leads(), "meet": !over && s.open() && (own || p.whole()), "prepare": !over && s.kind == "sign" && s.agreement_id.is_none() && p.leads() && tx.who.can(Module::Agreements, Access::Write)}))] { v[k] = x; }
        out.push(v);
    } Ok(out)
}
async fn view(tx: &mut Tx, id: Uuid) -> Result<Value> { let (s, j, p) = step(tx, id, false).await?; let mut l = views(tx, &j, p, Some(s.id)).await?; if l.is_empty() { return Err(not_found("Step")); } let mut v = l.remove(0); v["journey"] = journeys::short(tx, &j, p).await?; Ok(v) }
async fn one(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; Ok(Json(view(&mut tx, id).await?)) }
async fn answer(mut tx: Tx, id: Uuid) -> Result<Json<Value>> { tx.changes += 1; let v = view(&mut tx, id).await?; tx.commit().await?; Ok(Json(v)) }

fn going(j: &Journey) -> Result<()> { match j.status.as_str() { "ended" => Err(Error::Conflict("This has been ended".into())), "paused" => Err(Error::Conflict("This is paused for now".into())), _ => Ok(()) } }
async fn in_turn(tx: &mut Tx, s: &Step) -> Result<()> { let l = all(tx, s.journey_id).await?; match before(&l, s) { Some(x) => Err(Error::Conflict(format!("“{}” comes first", x.title))), None => Ok(()) } }

#[derive(Default, Deserialize)] #[serde(default, deny_unknown_fields)] struct Done { /** By question: the chosen answers, a number from 1 to 5, or words. */ answers: Option<Map<String, Value>>, /** Has to be said for a step that asks for it. */ confirmed: Option<bool>, note: Option<String> }
async fn done(ctx: Ctx, Path(id): Path<Uuid>, b: Option<Json<Done>>) -> Result<Json<Value>> {
    let b = b.map(|b| b.0).unwrap_or_default(); if b.note.as_ref().is_some_and(|n| n.chars().count() > 2000) { return field("note", "Use up to 2,000 characters"); }
    let mut tx = ctx.tx().await?; let (s, j, p) = step(&mut tx, id, true).await?; going(&j)?; let me = tx.who.uid()?; let own = s.owner_ids.contains(&me);
    if !s.open() { return Err(Error::Conflict(if s.status == "check" { "This waits for a yes already".into() } else { "This is done already".into() })); }
    match s.kind.as_str() {
        "sign" => return Err(Error::Conflict("This is done as soon as the agreement is signed".into())),
        // Nobody confirms or answers for somebody else, and nothing does it in a person's name.
        "confirm" | "questions" if !own || tx.who.agent.is_some() => return Err(Error::Forbidden("Only the person it is for can do this, and in person".into())),
        _ if !own && !p.leads() => return Err(Error::Forbidden("This step is for somebody else".into())), _ => {}
    }
    in_turn(&mut tx, &s).await?; let body = s.body(); let mut kept = json!([]); let mut result = Value::Null;
    if s.kind == "confirm" { if b.confirmed != Some(true) { return field("confirmed", "Say that you have read and understood it"); } kept = confirmed(&mut tx, &body).await?; }
    if s.kind == "upload" { let n: i64 = sqlx::query_scalar("select count(*) from files where object_type = 'onboarding_upload' and object_id = $1 and deleted_at is null").bind(id).fetch_one(&mut *tx.c).await?; if n == 0 { return field("files", "Upload the file first"); } }
    if s.kind == "questions" {
        let r = questions(&mut tx, &s, &j, &body, b.answers.unwrap_or_default()).await?; if r["passed"] == false { tx.changes += 1; let mut v = view(&mut tx, id).await?; v["result"] = r; tx.commit().await?; return Ok(Json(v)); } result = r;
    }
    // Whoever has to say yes needn't be asked when they tick it themselves.
    let asks = s.approver.is_some() && s.approver_id != Some(me) && !(p.leads() && !own); finish(&mut tx, &s, &j, Some(me), b.note.as_deref().map(str::trim).filter(|n| !n.is_empty()), kept, asks).await?;
    tx.changes += 1; let mut v = view(&mut tx, id).await?; if !result.is_null() { v["result"] = result; } tx.commit().await?; Ok(Json(v))
}
async fn confirmed(tx: &mut Tx, b: &content::Step) -> Result<Value> {
    let mut l = vec![]; let mut m = b.materials.clone(); materials::stamp(tx, &mut m).await?;
    // The words are kept with the version that was there, so that it can be shown later what was confirmed.
    for m in &m { let open = materials::may_open(tx, m).await?; if !open { return Err(Error::Conflict("You can't open everything here yet. Ask your buddy or manager first.".into())); } let t = match m.of { Some(o) => platform::title_of(tx, &m.kind, o).await?, None => m.title.clone() };
        if let ("doc", Some(d), Some(n)) = (m.kind.as_str(), m.of, m.version) { sqlx::query("insert into doc_versions (doc_id, version, title, content) select id, version, title, content from docs d where id = $1 and not exists (select 1 from doc_versions v where v.doc_id = d.id and v.version = $2)").bind(d).bind(n).execute(&mut *tx.c).await?; }
        l.push(json!({"kind": m.kind, "of": m.of, "url": m.url, "title": t, "version": m.version})); } Ok(json!(l))
}
async fn finish(tx: &mut Tx, s: &Step, j: &Journey, by: Option<Uuid>, note: Option<&str>, kept: Value, asks: bool) -> Result<()> {
    let today = org(tx).await?.today; let late = s.due_on.map(|d| (today - d).num_days().max(0) as i32);
    as_server!(tx, tx, {
        sqlx::query("update onboarding_steps set status = $2, done_on = $3, done_at = now(), done_by = $4, days_late = $5, note = coalesce($6, note), why = null, confirmed = $7 where id = $1").bind(s.id).bind(if asks { "check" } else { "done" }).bind(today).bind(by).bind(late).bind(note).bind(&kept).execute(&mut *tx.c).await?;
        if asks { emit_step(tx, "waits_for_yes", s, json!({})).await?; if let Some(a) = s.approver_id { tell(tx, &[a], j, &format!("{} asks for your yes", j.name), Some(&s.title), Some(&at(s))).await?; } }
        else { emit_step(tx, "step_done", s, json!({"person": j.name, "on_time": late.is_none_or(|l| l == 0), "phase": s.phase})).await?; } recount(tx, s.journey_id).await
    })
}
fn at(s: &Step) -> String { format!("/onboarding/journeys/{}?step={}", s.journey_id, s.id) }

/// Checks and keeps answers. A quiz says how many were right and lets somebody try again; a survey only listens.
async fn questions(tx: &mut Tx, s: &Step, j: &Journey, b: &content::Step, given: Map<String, Value>) -> Result<Value> {
    let limit = b.tries; if !b.survey && limit.is_some_and(|l| s.tries >= l) { return Err(Error::Conflict("All tries are used. Talk to your manager, who can give you more.".into())); }
    let (mut points, mut out_of, mut each, mut keep) = (0, 0, Map::new(), Map::new());
    for q in &b.questions {
        let a = given.get(&q.id.to_string()).cloned().unwrap_or(Value::Null); let at = format!("answers.{}", q.id); let empty = a.is_null() || a == "" || a == json!([]); if empty { if q.optional { continue; } return field(&at, format!("Answer “{}”", q.text)); }
        match q.kind.as_str() {
            "scale" => if !a.as_i64().is_some_and(|n| (1..=5).contains(&n)) { return field(&at, "Choose 1 to 5"); },
            "text" => match a.as_str() { Some(t) if t.chars().count() <= 5000 => {} _ => return field(&at, "Write up to 5,000 characters") },
            _ => {
                let picked: BTreeSet<Uuid> = match &a { Value::Array(l) => l.iter().filter_map(id).collect(), v => id(v).into_iter().collect() }; if picked.is_empty() || !picked.iter().all(|p| q.options.iter().any(|o| o.id == *p)) || q.kind == "one" && picked.len() > 1 { return field(&at, "Choose from the answers"); }
                let right: BTreeSet<Uuid> = q.options.iter().filter(|o| o.right).map(|o| o.id).collect(); if !b.survey && !right.is_empty() { out_of += 1; let ok = picked == right; points += i32::from(ok); each.insert(q.id.to_string(), json!(ok)); }
            }
        } keep.insert(q.id.to_string(), a);
    }
    let passed = b.survey || out_of == 0 || points * 100 >= b.pass.unwrap_or(1) * out_of && (b.pass.is_some() || points > 0 || out_of == 0) || b.pass.is_none(); let n = s.tries + 1;
    as_server!(tx, tx, {
        sqlx::query("insert into onboarding_answers (step_id, journey_id, user_id, try, answers, points, out_of, passed, survey) values ($1,$2,$3,$4,$5,$6,$7,$8,$9)").bind(s.id).bind(s.journey_id).bind(j.user_id).bind(n).bind(Value::Object(keep)).bind((out_of > 0).then_some(points)).bind((out_of > 0).then_some(out_of)).bind(passed).bind(b.survey).execute(&mut *tx.c).await?;
        sqlx::query("update onboarding_steps set tries = $2 where id = $1").bind(s.id).bind(n).execute(&mut *tx.c).await?;
        if !passed && limit.is_some_and(|l| n >= l) && let Some(m) = j.manager_id { tell(tx, &[m], j, &format!("{} needs help with a step", j.name), Some(&format!("{}: all tries are used.", s.title)), Some(&at(s))).await?; } Ok(())
    })?;
    Ok(json!({"passed": passed, "points": (out_of > 0).then_some(points), "out_of": (out_of > 0).then_some(out_of), "each": each, "tries_left": limit.map(|l| (l - n).max(0))}))
}

async fn undo(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let (s, j, p) = step(&mut tx, id, true).await?; if j.status == "ended" { return Err(Error::Conflict("This has been ended".into())); } let own = tx.who.user.is_some_and(|m| s.owner_ids.contains(&m)); if !matches!(s.status.as_str(), "done" | "check" | "skipped") { return Err(Error::Conflict("This is open already".into())); }
    if s.kind == "sign" { return Err(Error::Conflict("A signed agreement stays signed".into())); }
    if !(p.leads() || own && (s.status != "skipped" || !s.required)) { return Err(Error::Forbidden("Whoever did this, or the manager, can take it back".into())); } let was = s.status.clone();
    as_server!(&mut tx, tx, { sqlx::query("update onboarding_steps set status = 'open', done_on = null, done_at = null, done_by = null, days_late = null, why = null where id = $1").bind(id).execute(&mut *tx.c).await?; emit_step(tx, "step_reopened", &s, json!({"was": was})).await?; recount(tx, s.journey_id).await })?; answer(tx, id).await
}
#[derive(Default, Deserialize)] #[serde(default, deny_unknown_fields)] struct Why { why: Option<String> }
fn why(b: Option<Json<Why>>) -> Result<Option<String>> { let w = b.and_then(|b| b.0.why).map(|w| w.trim().to_string()).filter(|w| !w.is_empty()); if w.as_ref().is_some_and(|w| w.chars().count() > 500) { return field("why", "Use up to 500 characters"); } Ok(w) }
async fn skip(ctx: Ctx, Path(id): Path<Uuid>, b: Option<Json<Why>>) -> Result<Json<Value>> {
    let w = why(b)?; let mut tx = ctx.tx().await?; let (s, j, p) = step(&mut tx, id, true).await?; going(&j)?; let own = tx.who.user.is_some_and(|m| s.owner_ids.contains(&m)); if !s.open() { return Err(Error::Conflict("This is done already".into())); }
    if !(p.leads() || own && !s.required) { return Err(Error::Forbidden("This step is needed. Your manager can leave it out.".into())); } let (me, today) = (tx.who.user, org(&mut tx).await?.today);
    as_server!(&mut tx, tx, { sqlx::query("update onboarding_steps set status = 'skipped', done_on = $2, done_at = now(), done_by = $3, why = $4 where id = $1").bind(id).bind(today).bind(me).bind(&w).execute(&mut *tx.c).await?; emit_step(tx, "step_skipped", &s, json!({"why": w})).await?; recount(tx, s.journey_id).await })?; answer(tx, id).await
}
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Yes { yes: bool, #[serde(default)] note: Option<String> }
async fn approve(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Yes>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let (s, j, p) = step(&mut tx, id, true).await?; going(&j)?; if s.status != "check" { return Err(Error::Conflict("Nobody asks for a yes here right now".into())); }
    if s.approver_id != tx.who.user && !p.leads() { return Err(Error::Forbidden("Somebody else has to say yes to this".into())); }
    if s.done_by.is_some() && s.done_by == tx.who.user && !p.runs { return Err(Error::Forbidden("Somebody else has to say yes to what you did".into())); }
    let note = b.note.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()); if note.as_ref().is_some_and(|n| n.chars().count() > 500) { return field("note", "Use up to 500 characters"); }
    as_server!(&mut tx, tx, {
        if b.yes { sqlx::query("update onboarding_steps set status = 'done', why = $2 where id = $1").bind(id).bind(&note).execute(&mut *tx.c).await?; emit_step(tx, "step_done", &s, json!({"person": j.name, "on_time": s.days_late.is_none_or(|l| l == 0), "phase": s.phase, "approved": true})).await?; }
        else { sqlx::query("update onboarding_steps set status = 'open', done_on = null, done_at = null, days_late = null, why = $2 where id = $1").bind(id).bind(&note).execute(&mut *tx.c).await?; emit_step(tx, "step_sent_back", &s, json!({})).await?; }
        if let Some(d) = s.done_by { tell(tx, &[d], &j, &if b.yes { format!("Yes to “{}”", s.title) } else { format!("“{}” needs another look", s.title) }, note.as_deref(), Some(&at(&s))).await?; } recount(tx, s.journey_id).await
    })?; answer(tx, id).await
}
#[derive(Default, Deserialize)] #[serde(default, deny_unknown_fields)] struct Change { due_on: Option<NaiveDate>, /** Who does it instead. */ people: Option<Vec<Uuid>>, required: Option<bool>, /** 0 lets somebody try a quiz again. */ tries: Option<i32> }
async fn change(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Change>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let (s, j, p) = step(&mut tx, id, true).await?; going(&j)?; if !p.leads() { return Err(Error::Forbidden("Whoever started this, the manager or somebody who runs onboarding can change it".into())); }
    if b.tries.is_some_and(|t| t != 0) { return field("tries", "Only 0 starts again"); }
    if let Some(l) = &b.people { if l.is_empty() || l.len() > 20 { return field("people", "Choose 1 to 20 people"); }
    if s.who == "newcomer" && matches!(s.kind.as_str(), "confirm" | "questions" | "sign") { return field("people", "Only the person themselves can do this"); } for u in l { if Some(*u) != j.user_id { colleague(&mut tx, "people", *u).await?; } } }
    if let Some(d) = b.due_on && (d - j.start_date).num_days().abs() > 1100 { return field("due_on", "Choose a day within three years"); }
    as_server!(&mut tx, tx, {
        sqlx::query("update onboarding_steps set due_on = coalesce($2, due_on), due_set = due_set or $2 is not null, late_told_at = case when $2 is not null then null else late_told_at end, owner_ids = coalesce($3, owner_ids), who = case when $3 is null then who else 'person' end, required = coalesce($4, required), tries = coalesce($5, tries) where id = $1").bind(id).bind(b.due_on).bind(&b.people).bind(b.required).bind(b.tries).execute(&mut *tx.c).await?;
        emit_step(tx, "updated", &s, json!({"changes": {"due_on": b.due_on.map(|d| json!({"from": s.due_on, "to": d})), "people": b.people.as_ref().map(|l| json!({"from": s.owner_ids, "to": l})), "required": b.required, "tries": b.tries}})).await?;
        if let Some(l) = &b.people { let new: Vec<Uuid> = l.iter().copied().filter(|u| !s.owner_ids.contains(u)).collect(); tell(tx, &new, &j, &format!("A step for {} is yours", j.first_name()), Some(&s.title), Some(&at(&s))).await?; } recount(tx, s.journey_id).await
    })?; answer(tx, id).await
}

// ───────────── meetings, agreements, questions to people ─────────────
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Meet { starts_at: DateTime<Utc>, #[serde(default)] minutes: Option<i64>, /** Who else, besides the new person and whoever the step is for. */ #[serde(default)] with: Vec<Uuid> }
async fn meeting(ctx: Ctx, Path(id_): Path<Uuid>, Json(b): Json<Meet>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let (s, j, p) = step(&mut tx, id_, true).await?; going(&j)?; let me = tx.who.uid()?; if !(p.whole() || s.owner_ids.contains(&me)) { return Err(Error::Forbidden("This step is for somebody else".into())); }
    if !s.open() { return Err(Error::Conflict("This is done already".into())); }
    let n = b.minutes.unwrap_or(i64::from(if s.minutes > 0 { s.minutes } else { 30 })); if !(5..=1440).contains(&n) { return field("minutes", "Use 5 minutes to 24 hours"); }
    if b.starts_at < Utc::now() - TimeDelta::hours(1) || b.starts_at > Utc::now() + TimeDelta::days(730) { return field("starts_at", "Choose a time from now on"); }
    let mut with: BTreeSet<Uuid> = b.with.iter().copied().chain(s.owner_ids.iter().copied()).chain(j.user_id).collect(); if with.len() < 2 { with.extend(j.buddy_id.or(j.manager_id)); } for u in &with { if Some(*u) != j.user_id && !s.owner_ids.contains(u) { colleague(&mut tx, "with", *u).await?; } } with.remove(&me); let ends = b.starts_at + TimeDelta::minutes(n);
    let r = crud::resource("activities")?; let live: bool = sqlx::query_scalar("select exists(select 1 from activities where id = $1 and deleted_at is null)").bind(s.activity_id).fetch_one(&mut *tx.c).await?;
    let a = if live { crud::update(&mut tx, r, s.activity_id.unwrap_or_default(), json!({"starts_at": b.starts_at, "ends_at": ends})).await? } else { crud::insert(&mut tx, r, json!({"kind": "meeting", "subject": s.title, "body": s.body().text, "starts_at": b.starts_at, "ends_at": ends, "owner_id": me, "attendee_ids": with})).await? }; let a = id(&a["id"]);
    as_server!(&mut tx, tx, { sqlx::query("update onboarding_steps set activity_id = $2 where id = $1").bind(id_).bind(a).execute(&mut *tx.c).await?; emit_step(tx, "meeting_set", &s, json!({"starts_at": b.starts_at})).await })?; answer(tx, id_).await
}
/// Prepares the agreement from its template, made out to this person. Somebody checks and sends it; nothing goes out from here.
async fn agreement(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let (s, j, p) = step(&mut tx, id, true).await?; going(&j)?; if !p.leads() { return Err(Error::Forbidden("Whoever started this, the manager or somebody who runs onboarding prepares it".into())); } tx.who.need(Module::Agreements, Access::Write)?; if s.agreement_id.is_some() { return Err(Error::Conflict("The agreement is there already".into())); } let Some(u) = j.user_id else { return Err(Error::Conflict("This needs an account. It can be prepared as soon as they have joined.".into())) };
    let Some(t) = s.body().materials.iter().find(|m| m.kind == "agreement_template").and_then(|m| m.of) else { return Err(Error::Conflict("The step has no agreement template".into())) }; let a = crate::agreements::templates::for_person(&mut tx, t, u).await?;
    as_server!(&mut tx, tx, { sqlx::query("update onboarding_steps set agreement_id = $2 where id = $1").bind(id).bind(a).execute(&mut *tx.c).await?; Ok(()) })?; answer(tx, id).await
}
/// Everybody has signed: the step that waited for it is done.
pub async fn signed(tx: &mut Tx, agreement: Uuid) -> Result<()> {
    let l: Vec<Step> = as_server!(tx, tx, Ok(sqlx::query_as("select * from onboarding_steps where agreement_id = $1 and status = 'open' and deleted_at is null for no key update").bind(agreement).fetch_all(&mut *tx.c).await?))?;
    for s in l { let j: Journey = as_server!(tx, tx, Ok(sqlx::query_as("select * from onboarding_journeys where id = $1").bind(s.journey_id).fetch_one(&mut *tx.c).await?))?; if j.status != "ended" { finish(tx, &s, &j, j.user_id, None, json!([]), false).await?; } } Ok(())
}
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Ask { text: String, /** Whom. Without it the buddy, or else the manager. */ #[serde(default)] to: Option<Uuid>, /** The material it is about. */ #[serde(default)] material: Option<Uuid> }
async fn ask(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Ask>) -> Result<Json<Value>> {
    let text = b.text.trim(); if text.is_empty() { return field("text", "Write your question"); }
    if text.chars().count() > 5000 { return field("text", "Use up to 5,000 characters"); }
    let mut tx = ctx.tx().await?; let (s, j, p) = step(&mut tx, id, false).await?; let me = tx.who.uid()?; if !(p.whole() || s.owner_ids.contains(&me)) { return Err(not_found("Step")); } let here = async |tx: &mut Tx, u: Option<Uuid>| -> Result<Option<Uuid>> { Ok(match u { Some(u) if u != me && platform::member(tx, u).await?.is_some() => Some(u), _ => None }) };
    let mut to = here(&mut tx, b.to).await?; if b.to.is_some() && to.is_none() { return field("to", "Choose somebody else"); } for u in [j.buddy_id, j.manager_id, j.created_by] { if to.is_none() { to = here(&mut tx, u).await?; } }
    // Somebody outside this journey may be asked, but only to help with a step they can see.
    if let Some(u) = b.to && !platform::visible_to(&mut tx, u, "onboarding_step", id).await? { return field("to", "Ask the buddy or the manager. Others can't see this step."); }
    let about = match b.material { Some(m) => { let mats = s.body().materials; let l = materials::shown(&mut tx, mats.iter().filter(|x| x.id == m).cloned().collect::<Vec<_>>().as_slice()).await?; l.first().and_then(|m| m["title"].as_str().map(|t| format!("About “{t}”: "))).unwrap_or_default() } None => String::new() };
    updates::ask(&mut tx, "onboarding_step", id, &format!("{about}{text}"), to).await?; emit_step(&mut tx, "question", &s, json!({"material": b.material})).await?; answer(tx, id).await
}
