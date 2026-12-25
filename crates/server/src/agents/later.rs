//! What an agent leaves behind to act later: a webhook, a schedule, a link, a file being loaded. Each carries a mark with the
//! agent that set it up, so the agent's limits hold when it runs, and it stands still while the agent is paused, ended or expired.
use super::{Agent, Approved};
use crate::{ctx::{App, Tx, Who}, error::Result, platform};
use serde_json::Value;
use std::sync::Arc;
use uuid::Uuid;

/// Called where such a thing is made or given new contents. An agent's mark stays with it; a person who makes it theirs takes the mark off.
pub async fn mark(tx: &mut Tx, kind: &str, id: Uuid) -> Result<()> {
    if tx.who.system { return Ok(()); }
    let Some(g) = tx.who.agent.clone() else { sqlx::query("delete from agent_marks where kind = $1 and object_id = $2").bind(kind).bind(id).execute(&mut *tx.c).await?; return Ok(()) };
    let acts: Vec<String> = g.approved.as_ref().map(|a| a.acts.clone()).unwrap_or_default();
    sqlx::query("insert into agent_marks (kind, object_id, agent_id, acts) values ($1,$2,$3,$4) on conflict (kind, object_id) do update set agent_id = excluded.agent_id, acts = excluded.acts").bind(kind).bind(id).bind(g.id).bind(acts).execute(&mut *tx.c).await?; Ok(())
}
/// Does this change make a thing somebody's own? A new name or switching it off doesn't.
pub fn takes_over(body: &serde_json::Map<String, Value>) -> bool { body.iter().any(|(k, v)| !(matches!(k.as_str(), "name" | "description") || matches!(k.as_str(), "active" | "enabled") && *v == false)) }
pub async fn of(tx: &mut Tx, kind: &str, id: Uuid) -> Result<Option<(Uuid, Vec<String>)>> { Ok(sqlx::query_as("select agent_id, acts from agent_marks where kind = $1 and object_id = $2").bind(kind).bind(id).fetch_optional(&mut *tx.c).await?) }
/// Was this set up by an agent that may not act now?
pub async fn stopped(tx: &mut Tx, kind: &str, id: Uuid) -> Result<bool> { Ok(sqlx::query_scalar("select agent_stopped($1, $2)").bind(kind).bind(id).fetch_one(&mut *tx.c).await?) }

/// Whoever something acts for: the person as they are now, narrowed to the agent that set it up. `None` when the person has
/// left, an error in words when the agent may not act. What was said yes to when it was set up holds for as long as it runs.
pub async fn behind(tx: &mut Tx, user: Option<Uuid>, kind: &str, id: Uuid) -> Result<Option<Who>> {
    let Some(mut who) = (match user { Some(u) => platform::member(tx, u).await?, None => None }) else { return Ok(None) };
    if let Some((a, acts)) = of(tx, kind, id).await? { who.agent = Some(Agent::read(tx, a, (!acts.is_empty()).then_some(Approved { request: Uuid::nil(), acts })).await?); }
    Ok(Some(who))
}
/// As [`behind`], for things that simply don't happen while the agent is off.
pub async fn behind_if_on(tx: &mut Tx, user: Option<Uuid>, kind: &str, id: Uuid) -> Result<Option<Who>> {
    match behind(tx, user, kind, id).await { Err(crate::error::Error::Agent { .. }) => Ok(None), r => r }
}
/// The same person and agent, asked for again: long work looks between its steps whether it may still go on.
pub async fn again(app: &App, who: &Who) -> Result<Who> {
    let Some(u) = who.user else { return Ok(who.clone()) };
    let mut tx = Tx::begin(&app.pool, Who::system(who.org, who.source)).await?;
    let mut now = platform::member(&mut tx, u).await?.ok_or_else(|| crate::error::Error::Forbidden("Whoever started this is no longer here".into()))?;
    if let Some(g) = &who.agent { let new: Arc<Agent> = Agent::read(&mut tx, g.id, g.approved.clone()).await?; now.agent = Some(new); }
    now.source = who.source; Ok(now)
}
