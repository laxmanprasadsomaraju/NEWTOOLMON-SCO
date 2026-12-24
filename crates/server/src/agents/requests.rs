//! Asking first. A call that needs a yes is kept, shown to whoever decides, and made exactly once when they agree, with the rights that hold then.
use super::{ActAs, Approved, inside, preview};
use crate::{ctx::{App, Ctx, Tx, Who}, error::{Error, Result, bad, not_found}, platform::{self, notify::{self, Notice}}, sealed};
use axum::{Json, Router, extract::{Path, Query}, http::StatusCode, routing::{get, post}};
use keystead_core::agents::act_label;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new().route("/agent-requests", get(list)).route("/agent-requests/{id}", get(one)).route("/agent-requests/{id}/decide", post(decide)).route("/agent-requests/{id}/withdraw", post(withdraw))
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
        let (title, rows) = preview::describe(&mut tx, method, path, value).await?; let sealed = body.filter(|_| keep).map(|b| sealed::seal(app, &b)).transpose()?;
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
fn may_decide(who: &Who, approver: Option<Uuid>, user: Uuid) -> bool { who.agent.is_none() && (who.user == Some(approver.unwrap_or(user)) || who.admin().is_ok()) }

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
    v["can_decide"] = (v["status"] == "pending" && may_decide(&ctx.who, v["approver_id"].as_str().and_then(|s| s.parse().ok()), v["user_id"].as_str().and_then(|s| s.parse().ok()).unwrap_or_default())).into();
    // What came back belongs to the agent and its person. It can hold a link that opens something.
    if v["user_id"] == json!(ctx.user) && let Some(a) = answer { v["answer"] = sealed::open(&ctx.app, &a).ok().and_then(|a| serde_json::from_str(&a).ok()).unwrap_or_default(); }
    Ok(v)
}
async fn one(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { Ok(Json(show(&ctx, id).await?)) }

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
    if !may_decide(&ctx.who, approver, user) { return Err(not_found("Request")); }
    let note = b.note.as_deref().map(str::trim).filter(|n| !n.is_empty()).map(|n| n.chars().take(1000).collect::<String>());
    if b.decision == "decline" {
        sqlx::query("update agent_requests set status = 'declined', body = null, decided_by = cur_user(), decided_at = now(), finished_at = now(), note = $2 where id = $1").bind(id).bind(&note).execute(&mut *tx.c).await?;
        platform::audit(&mut tx, "declined", "agent_request", id, &title, json!({"agent_id": agent})).await?; tx.commit().await?;
        return Ok(Json(show(&ctx, id).await?));
    }
    let plain = body.as_deref().map(|b| sealed::open(&ctx.app, b)).transpose()?; let value: Value = plain.as_deref().and_then(|p| serde_json::from_str(p).ok()).unwrap_or_default();
    // They agreed to what they were shown. If that has changed since, they get to look again.
    if let Some(who) = super::behind(&mut tx, Some(user), Some(agent)).await? {
        let me = platform::become_who(&mut tx, who).await?; let now = preview::describe(&mut tx, &method, &path, &value).await; platform::become_who(&mut tx, me).await?;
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
