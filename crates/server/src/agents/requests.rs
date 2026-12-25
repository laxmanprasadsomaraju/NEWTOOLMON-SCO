//! Asking first. A call that needs a yes is kept, shown to whoever decides, and made exactly once when they agree, with the rights that hold then.
use super::{ActAs, Approved, inside, preview};
use crate::{ctx::{App, Ctx, Tx, Who}, error::{Error, Result, bad, field, not_found}, platform::{self, notify::{self, Notice}}, sealed};
use axum::{Json, Router, extract::{Path, Query}, http::StatusCode, routing::{get, post}};
use keystead_core::agents::{ACTS, AREAS, Level, Rules, Say, act_label};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new().route("/agent-requests", get(list).post(more)).route("/agent-requests/{id}", get(one)).route("/agent-requests/{id}/decide", post(decide)).route("/agent-requests/{id}/withdraw", post(withdraw))
}
pub fn fingerprint(method: &str, path: &str, body: &[u8]) -> String { let mut h = Sha256::new(); h.update(method); h.update([0]); h.update(path); h.update([0]); h.update(body); hex::encode(h.finalize()) }

/// A yes that waits for the agent to make the same call again. Used up by this.
pub async fn granted(app: &App, who: &Who, print: &str) -> Result<Option<Approved>> {
    let Some(g) = &who.agent else { return Ok(None) }; let mut tx = Tx::begin(&app.pool, Who::system(who.org, "system")).await?;
    let row: Option<(Uuid, Vec<String>)> = sqlx::query_as("update agent_requests set status = 'done', finished_at = now() where agent_id = $1 and fingerprint = $2 and status = 'approved' and expires_at > now() returning id, acts").bind(g.id).bind(print).fetch_optional(&mut *tx.c).await?;
    tx.commit().await?;
    Ok(row.map(|(request, acts)| Approved { request, acts }))
}

/// `keep`: the call can be made later from what is stored. Otherwise a yes lets the agent repeat it once.
#[allow(clippy::too_many_arguments)]
pub async fn ask(app: &App, who: &Who, method: &str, path: &str, value: &Value, body: Option<String>, acts: &[&'static str], print: &str, keep: bool) -> Result<(Uuid, Value)> {
    let Some(g) = who.agent.clone() else { return Err(Error::Unauthorized) }; let mut tx = Tx::begin(&app.pool, who.clone()).await?;
    let open: Option<Uuid> = sqlx::query_scalar("select id from agent_requests where agent_id = $1 and fingerprint = $2 and status = 'pending' and expires_at > now()").bind(g.id).bind(print).fetch_optional(&mut *tx.c).await?;
    let id = match open { Some(id) => id, None => {
        sqlx::query("update agent_requests set status = 'expired', body = null where agent_id = $1 and fingerprint = $2 and status in ('pending','approved') and expires_at <= now()").bind(g.id).bind(print).execute(&mut *tx.c).await?;
        // An agent that asks for a hundred things at once has stopped being a help.
        let waiting: i64 = sqlx::query_scalar("select count(*) from agent_requests where agent_id = $1 and status = 'pending'").bind(g.id).fetch_one(&mut *tx.c).await?;
        if waiting >= 50 { return Err(Error::Agent { code: "too_many_requests", status: 429, message: "50 requests are already waiting for an answer. Wait for some of them, or withdraw them.".into() }); }
        let (title, rows) = preview::describe(app, &mut tx, method, path, value).await?; let sealed = body.filter(|_| keep).map(|b| sealed::seal(app, &b)).transpose()?;
        let id: Uuid = sqlx::query_scalar("insert into agent_requests (agent_id, user_id, approver_id, method, path, body, acts, title, preview, fingerprint, repeats) values ($1, cur_user(), $2, $3, $4, $5, $6, $7, $8, $9, $10) returning id")
            .bind(g.id).bind(g.approver).bind(method).bind(path).bind(sealed).bind(acts.iter().map(|a| a.to_string()).collect::<Vec<_>>()).bind(&title).bind(&rows).bind(print).bind(!keep || method == "GET").fetch_one(&mut *tx.c).await?;
        let to = if platform::visible_to(&mut tx, g.approver, "agent_request", id).await? { g.approver } else { who.uid()? };
        notify::notify(&mut tx, &[to], Notice { kind: "approval", title: &format!("{} asks: {title}", g.name), body: Some(&acts.iter().map(|a| act_label(a)).collect::<Vec<_>>().join(", ")), object_type: "agent_request", object_id: id }).await?;
        id
    } };
    let (title, approver): (String, Option<String>) = sqlx::query_as("select r.title, (select name from users where id = r.approver_id) from agent_requests r where r.id = $1").bind(id).fetch_one(&mut *tx.c).await?;
    tx.commit().await?; let approver = approver.unwrap_or_else(|| g.person.clone());
    Ok((id, json!({"approval": {"id": id, "status": "pending", "approver": approver, "summary": title, "acts": acts, "check": format!("/agent-requests/{id}")},
        "message": format!("Nothing has happened yet. {approver} has been asked: {title}. {}", if keep && method != "GET" { "It happens as soon as they say yes; look at the request to see how it went." } else { "Once they say yes, make the same call again." })})))
}

const SHOW: &str = "select jsonb_build_object('id', r.id, 'agent_id', r.agent_id, 'agent_name', g.name, 'agent_color', g.color, 'user_id', r.user_id, 'user_name', u.name, 'approver_id', r.approver_id, 'approver_name', p.name, 'title', r.title, 'preview', r.preview, 'acts', r.acts, 'method', r.method, 'path', r.path,
    'status', case when r.status in ('pending','approved') and r.expires_at <= now() then 'expired' else r.status end, 'decided_by_name', d.name, 'decided_at', r.decided_at, 'note', r.note, 'answer_status', r.answer_status, 'created_at', r.created_at, 'expires_at', r.expires_at, 'finished_at', r.finished_at, 'repeat_the_call', r.repeats and r.status = 'approved') as v, r.answer
    from agent_requests r join agents g on g.id = r.agent_id join users u on u.id = r.user_id left join users p on p.id = r.approver_id left join users d on d.id = r.decided_by where r.deleted_at is null";
fn named(mut v: Value) -> Value { let l: Vec<Value> = v["acts"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|a| json!({"key": a, "label": act_label(a)})).collect(); v["acts"] = l.into(); v }
/// An agent sees its own requests, a person those of their agents and those they decide, admins all.
fn whose(who: &Who) -> String { match &who.agent { Some(g) => format!("r.agent_id = '{}'", g.id), None if who.admin().is_ok() => "true".into(), None => "(r.user_id = cur_user() or r.approver_id = cur_user())".into() } }
/// More rights in somebody's name are for that person alone to give; everything else an admin may answer too.
fn may_decide(who: &Who, approver: Option<Uuid>, user: Uuid, path: &str) -> bool { if path == MORE { return who.agent.is_none() && who.user == Some(user); } who.agent.is_none() && (who.user == Some(approver.unwrap_or(user)) || who.admin().is_ok()) }

#[derive(Deserialize)] struct Q { status: Option<String>, agent_id: Option<Uuid>, #[serde(default)] mine: bool, limit: Option<i64> }
async fn list(ctx: Ctx, Query(q): Query<Q>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let only = match q.status.as_deref() { None => "", Some("pending") => " and r.status = 'pending' and r.expires_at > now()", Some("decided") => " and (r.status <> 'pending' or r.expires_at <= now())", Some(_) => return bad("Use status=pending or status=decided") };
    // `mine`: what waits for me, not everything an admin could answer.
    let mine = if q.mine { " and coalesce(r.approver_id, r.user_id) = cur_user()" } else { "" };
    let rows: Vec<(Value, Option<String>)> = sqlx::query_as(&format!("{SHOW} and {}{only}{mine} and ($1::uuid is null or r.agent_id = $1) order by r.created_at desc limit $2", whose(&ctx.who))).bind(q.agent_id).bind(q.limit.unwrap_or(50).clamp(1, 200)).fetch_all(&mut *tx.c).await?;
    Ok(Json(json!({"total": rows.len(), "data": rows.into_iter().map(|r| named(r.0)).collect::<Vec<_>>()})))
}
async fn show(ctx: &Ctx, id: Uuid) -> Result<Value> {
    let mut tx = ctx.tx().await?; let row: Option<(Value, Option<String>)> = sqlx::query_as(&format!("{SHOW} and {} and r.id = $1", whose(&ctx.who))).bind(id).fetch_optional(&mut *tx.c).await?;
    let (v, answer) = row.ok_or_else(|| not_found("Request"))?; let mut v = named(v);
    v["can_decide"] = (v["status"] == "pending" && may_decide(&ctx.who, v["approver_id"].as_str().and_then(|s| s.parse().ok()), v["user_id"].as_str().and_then(|s| s.parse().ok()).unwrap_or_default(), v["path"].as_str().unwrap_or_default())).into();
    // What it asked to be let into can have a name it may not know yet.
    if ctx.who.agent.is_some() && v["path"] == MORE { v["preview"] = json!([]); }
    // What came back belongs to the agent and its person. It can hold a link that opens something.
    if v["user_id"] == json!(ctx.user) && let Some(a) = answer { v["answer"] = sealed::open(&ctx.app, &a).ok().and_then(|a| serde_json::from_str(&a).ok()).unwrap_or_default(); }
    Ok(v)
}
async fn one(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { Ok(Json(show(&ctx, id).await?)) }

// ── more room ──
/// Stands for the path of a request for wider limits, which no call can have.
pub const MORE: &str = "/agent-limits";
#[derive(Deserialize, serde::Serialize, Default)] #[serde(deny_unknown_fields, default)]
struct More { areas: std::collections::BTreeMap<String, Level>, acts: std::collections::BTreeMap<String, Say>, tools: Vec<String>, companies: Vec<Uuid>, projects: Vec<Uuid>, boards: Vec<Uuid>, daily_calls: Option<i64>, daily_changes: Option<i64>, why: String }
impl More {
    /// The limits with this added. It only ever adds, so an old request can't take back what was given since.
    fn on(&self, r: &Rules) -> Rules {
        let mut r = r.clone(); for (k, l) in &self.areas { let x = r.areas.entry(k.clone()).or_default(); *x = (*x).max(*l); } for (k, s) in &self.acts { let x = r.acts.entry(k.clone()).or_default(); *x = (*x).max(*s); }
        if let Some(t) = &mut r.tools { for x in &self.tools { if !t.contains(x) { t.push(x.clone()); } } }
        // Without limits to certain clients, projects or boards there is nothing to add, and a list would narrow it.
        if r.scoped() { for (to, more) in [(&mut r.companies, &self.companies), (&mut r.projects, &self.projects), (&mut r.boards, &self.boards)] { for x in more { if !to.contains(x) { to.push(*x); } } } }
        let up = |a: Option<i64>, b: Option<i64>| match (a, b) { (Some(a), Some(b)) => Some(a.max(b)), (a, _) => a }; r.daily_calls = up(r.daily_calls, self.daily_calls); r.daily_changes = up(r.daily_changes, self.daily_changes); r
    }
}
/// What would change, for the person who decides. Names are read with their eyes, not the agent's.
async fn wider(tx: &mut Tx, old: &Rules, new: &Rules, why: &str) -> Result<Value> {
    let mut rows = vec![]; if !why.trim().is_empty() { rows.push(json!({"label": "Why", "value": why.trim().chars().take(500).collect::<String>()})); }
    let level = |l: Level| match l { Level::None => "nothing", Level::View => "look", Level::Create => "look and add", Level::Change => "look, add and change", Level::Delete => "look, add, change and delete" }; let say = |s: Say| match s { Say::No => "never", Say::Ask => "asks first", Say::Yes => "by itself" };
    for a in AREAS { if old.level(a.0) != new.level(a.0) { rows.push(json!({"label": a.1, "from": level(old.level(a.0)), "value": level(new.level(a.0))})); } }
    for a in ACTS { if old.say(a.0) != new.say(a.0) { rows.push(json!({"label": a.1, "from": say(old.say(a.0)), "value": say(new.say(a.0))})); } }
    for (label, kind, was, now) in [("Clients", "company", &old.companies, &new.companies), ("Projects", "project", &old.projects, &new.projects), ("Boards", "board", &old.boards, &new.boards)] { let mut l = vec![]; for id in now.iter().filter(|i| !was.contains(i)) { l.push(platform::title_of(tx, kind, *id).await?); } if !l.is_empty() { rows.push(json!({"label": format!("Also these {}", label.to_lowercase()), "value": l.join(", ")})); } }
    if let (Some(a), Some(b)) = (&old.tools, &new.tools) { let l: Vec<&str> = b.iter().filter(|t| !a.contains(t)).filter_map(|t| keystead_core::tools::get(t)).map(|t| t.title).collect(); if !l.is_empty() { rows.push(json!({"label": "Also these tools", "value": l.join(", ")})); } }
    for (label, a, b) in [("Calls a day", old.daily_calls, new.daily_calls), ("Changes a day", old.daily_changes, new.daily_changes)] { if a != b { rows.push(json!({"label": label, "from": a, "value": b})); } }
    Ok(rows.into())
}
/// An agent asks for more than it has. Only its person can say yes, and what they lack themselves it still won't get.
async fn more(ctx: Ctx, Json(b): Json<More>) -> Result<(StatusCode, Json<Value>)> {
    let Some(g) = ctx.who.agent.clone() else { return bad("Agents ask here for more than they may do. Change your agents under Settings → Agents.") };
    let new = b.on(&g.rules); new.check().map_err(|(f, m)| Error::Field { field: f.into(), message: m })?; if b.why.trim().is_empty() { return field("why", "Say what it is needed for"); }
    if new == g.rules { return field("areas", "You have all of this already"); }
    // Looked at as the person, whose rights are the most there is to give.
    let mut me = ctx.who.clone(); me.agent = None; let mut tx = Tx::begin(&ctx.app.pool, me).await?;
    if super::manage::there(&mut tx, &new).await.is_err() { return field("projects", "Something on this list isn't there, or your person can't open it"); }
    let rows = wider(&mut tx, &g.rules, &new, &b.why).await?; let body = json!(b).to_string(); let print = fingerprint("POST", MORE, body.as_bytes());
    let open: Option<Uuid> = sqlx::query_scalar("select id from agent_requests where agent_id = $1 and path = $2 and status = 'pending' and expires_at > now()").bind(g.id).bind(MORE).fetch_optional(&mut *tx.c).await?;
    if open.is_some() { return Err(Error::Conflict("You asked for more already. Wait for the answer, or take that request back first.".into())); }
    let title = format!("More room for {}", g.name);
    let id: Uuid = sqlx::query_scalar("insert into agent_requests (agent_id, user_id, method, path, body, acts, title, preview, fingerprint) values ($1, cur_user(), 'POST', $2, $3, '{access}', $4, $5, $6) returning id").bind(g.id).bind(MORE).bind(sealed::seal(&ctx.app, &body)?).bind(&title).bind(&rows).bind(print).fetch_one(&mut *tx.c).await?;
    notify::notify(&mut tx, &[ctx.user], Notice { kind: "approval", title: &format!("{} asks to do more", g.name), body: Some(&b.why.trim().chars().take(200).collect::<String>()), object_type: "agent_request", object_id: id }).await?; tx.commit().await?;
    Ok((StatusCode::ACCEPTED, Json(show(&ctx, id).await?)))
}
async fn widen(ctx: Ctx, mut tx: Tx, id: Uuid, agent: Uuid, asked: Value, note: Option<String>) -> Result<Json<Value>> {
    let asked: More = serde_json::from_value(asked).map_err(anyhow::Error::from)?;
    let (old, name): (Value, String) = sqlx::query_as("select rules, name from agents where id = $1 and status <> 'ended' and deleted_at is null for update").bind(agent).fetch_optional(&mut *tx.c).await?.ok_or_else(|| Error::Conflict("This agent was ended".into()))?;
    let old: Rules = serde_json::from_value(old).map_err(anyhow::Error::from)?; let new = asked.on(&old); super::manage::there(&mut tx, &new).await?; let rows = wider(&mut tx, &old, &new, &asked.why).await?;
    let seen: Value = sqlx::query_scalar("select preview from agent_requests where id = $1").bind(id).fetch_one(&mut *tx.c).await?;
    if seen != rows { sqlx::query("update agent_requests set preview = $2 where id = $1").bind(id).bind(rows).execute(&mut *tx.c).await?; tx.commit().await?; return Err(Error::Conflict("Its limits changed since this was asked. Look at it again before you answer.".into())); }
    sqlx::query("update agents set rules = $2 where id = $1").bind(agent).bind(json!(new)).execute(&mut *tx.c).await?;
    sqlx::query("update agent_requests set status = 'done', body = null, decided_by = cur_user(), decided_at = now(), finished_at = now(), note = $2 where id = $1").bind(id).bind(&note).execute(&mut *tx.c).await?;
    platform::audit(&mut tx, "updated", "agent", agent, &name, json!({"changes": {"rules": {"from": old, "to": new}}, "request": id})).await?; tx.commit().await?; Ok(Json(show(&ctx, id).await?))
}

async fn withdraw(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let mine = match &ctx.who.agent { Some(g) => format!("agent_id = '{}'", g.id), None => "user_id = cur_user()".into() };
    let n = sqlx::query(&format!("update agent_requests set status = 'withdrawn', body = null, finished_at = now() where id = $1 and {mine} and status in ('pending','approved')")).bind(id).execute(&mut *tx.c).await?.rows_affected();
    if n == 0 { return Err(Error::Conflict("Only a request that is still waiting can be withdrawn".into())); }
    tx.commit().await?; Ok(Json(show(&ctx, id).await?))
}

#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Answer { decision: String, #[serde(default)] note: Option<String> }
type Open = (Uuid, Uuid, Option<Uuid>, String, String, Option<String>, Vec<String>, String, Value, bool);
async fn decide(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Answer>) -> Result<Json<Value>> {
    // A yes has to come from a person at the screen, or any key they left lying around could give it.
    if ctx.session.is_none() || ctx.who.agent.is_some() { return Err(Error::Forbidden("A person answers this in the app".into())); }
    if !matches!(b.decision.as_str(), "approve" | "decline") { return bad("Decision must be approve or decline"); }
    let mut tx = ctx.tx().await?;
    let row: Option<Open> = sqlx::query_as("select agent_id, user_id, approver_id, method, path, body, acts, title, preview, repeats from agent_requests where id = $1 and status = 'pending' and expires_at > now() for update").bind(id).fetch_optional(&mut *tx.c).await?;
    let Some((agent, user, approver, method, path, body, acts, title, seen, repeats)) = row else { return Err(Error::Conflict("This request is no longer waiting for an answer".into())) };
    if !may_decide(&ctx.who, approver, user, &path) { return Err(not_found("Request")); }
    let note = b.note.as_deref().map(str::trim).filter(|n| !n.is_empty()).map(|n| n.chars().take(1000).collect::<String>());
    if b.decision == "decline" {
        sqlx::query("update agent_requests set status = 'declined', body = null, decided_by = cur_user(), decided_at = now(), finished_at = now(), note = $2 where id = $1").bind(id).bind(&note).execute(&mut *tx.c).await?;
        platform::audit(&mut tx, "declined", "agent_request", id, &title, json!({"agent_id": agent})).await?; tx.commit().await?;
        return Ok(Json(show(&ctx, id).await?));
    }
    let plain = body.as_deref().map(|b| sealed::open(&ctx.app, b)).transpose()?; let value: Value = plain.as_deref().and_then(|p| serde_json::from_str(p).ok()).unwrap_or_default();
    if path == MORE { return widen(ctx, tx, id, agent, value, note).await; }
    // They agreed to what they were shown. If that has changed since, they get to look again.
    if let Some(who) = super::behind(&mut tx, Some(user), Some(agent)).await? {
        let me = platform::become_who(&mut tx, who).await?; let now = preview::describe(&ctx.app, &mut tx, &method, &path, &value).await; platform::become_who(&mut tx, me).await?;
        let (t, p) = now?;
        if !repeats && (t != title || p != seen) {
            sqlx::query("update agent_requests set title = $2, preview = $3 where id = $1").bind(id).bind(t).bind(p).execute(&mut *tx.c).await?; tx.commit().await?;
            return Err(Error::Conflict("Something changed since this was asked. Look at it again before you answer.".into()));
        }
    } else { return Err(Error::Conflict("The person this agent works for has left".into())); }
    sqlx::query("update agent_requests set status = $3, decided_by = cur_user(), decided_at = now(), note = $2, body = null, expires_at = case when $3 = 'approved' then now() + interval '1 day' else expires_at end where id = $1").bind(id).bind(&note).bind(if repeats { "approved" } else { "running" }).execute(&mut *tx.c).await?;
    platform::audit(&mut tx, "approved", "agent_request", id, &title, json!({"agent_id": agent})).await?; tx.commit().await?;
    if repeats { return Ok(Json(show(&ctx, id).await?)); }

    // Kept going even if the browser goes away: half a yes would be worse than none.
    let (app, client, org) = (ctx.app.clone(), ctx.client.clone(), ctx.who.org);
    tokio::spawn(async move { carry_out(app, ActAs { org, agent, client, approved: Some(Approved { request: id, acts }) }, id, method, path, plain).await }).await.map_err(anyhow::Error::from)??;
    Ok(Json(show(&ctx, id).await?))
}
async fn carry_out(app: App, act: ActAs, id: Uuid, method: String, path: String, body: Option<String>) -> Result<()> {
    let (org, again) = (act.org, body.clone()); let out = inside(&app, act, &method, &path, body).await;
    let (st, v) = match out { Ok((st, _, b)) => (st, serde_json::from_slice::<Value>(&b).unwrap_or(Value::Null)), Err(e) => { let p = e.parts(); (p.0, json!({"error": {"code": p.1, "message": p.2}})) } };
    let mut tx = Tx::begin(&app.pool, Who::system(org, "system")).await?;
    // It would also do something nobody was asked about. Nothing was kept, so it goes back with that added.
    if v["error"]["code"] == "needs_approval" && let Some(more) = v["error"]["field"].as_str() {
        let sealed = again.map(|b| sealed::seal(&app, &b)).transpose()?;
        sqlx::query("update agent_requests set status = 'pending', acts = array_append(acts, $2), body = $3, decided_by = null, decided_at = null where id = $1").bind(id).bind(more).bind(sealed).execute(&mut *tx.c).await?;
        return tx.commit().await;
    }
    let mut text = v.to_string(); if text.len() > 200_000 { text = json!({"note": "The answer was too long to keep"}).to_string(); }
    sqlx::query("update agent_requests set status = $2, answer_status = $3, answer = $4, note = coalesce(case when $5::text is null then note else concat_ws(' · ', note, $5) end, note), finished_at = now() where id = $1").bind(id).bind(if st.is_success() { "done" } else { "failed" }).bind(st.as_u16() as i32)
        .bind(sealed::seal(&app, &text)?).bind(v["error"]["message"].as_str().filter(|_| st != StatusCode::OK)).execute(&mut *tx.c).await?;
    tx.commit().await
}

/// Lets go of what is over: unanswered requests, answers nobody fetched, old calls.
pub async fn run_due(app: &App) -> Result<()> {
    let mut c = Tx::all_orgs(&app.pool).await?;
    sqlx::query("update agent_requests set status = 'expired', body = null, finished_at = now() where status in ('pending','approved') and expires_at <= now()").execute(&mut *c).await?;
    // Never made a second time: whether the first got through is something only a person can find out.
    sqlx::query("update agent_requests set status = 'failed', body = null, finished_at = now(), note = 'It was interrupted. Check whether it happened before asking again.' where status = 'running' and decided_at < now() - interval '15 minutes'").execute(&mut *c).await?;
    sqlx::query("update agent_requests set answer = null where answer is not null and finished_at < now() - interval '7 days'").execute(&mut *c).await?;
    sqlx::query("delete from agent_calls where at < now() - interval '90 days'").execute(&mut *c).await?;
    sqlx::query("delete from agent_days where day < current_date - 90").execute(&mut *c).await?;
    Ok(c.commit().await?)
}
