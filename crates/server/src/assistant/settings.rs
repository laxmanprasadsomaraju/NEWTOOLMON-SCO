//! Which provider the assistant talks to, how much it may use, and what was used.
use super::provider::{self, Ask, Connection, PROVIDERS, Turn, Usage};
use crate::{ctx::{App, Ctx, Tx, Who}, egress::{self, Lane}, error::{Error, Result, field, not_found}, platform, sealed};
use axum::{Json, Router, extract::Query, http::StatusCode, routing::{get, post}};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::time::Duration;
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new().route("/assistant/settings", get(show).patch(save)).route("/assistant/connection", axum::routing::put(connect).delete(disconnect))
        .route("/assistant/connection/test", post(test)).route("/assistant/connection/models", get(models)).route("/assistant/uses", get(uses))
}
/// The assistant is for people of the organisation, with rights of their own. Agents never get here: the gate keeps them out.
pub fn member(ctx: &Ctx) -> Result<()> { if ctx.who.role == "guest" { Err(Error::Forbidden("The assistant is for people of this organisation".into())) } else { Ok(()) } }

#[derive(Clone, sqlx::FromRow)]
pub struct Settings { pub enabled: bool, pub own_keys: bool, pub month_tokens: Option<i64>, pub month_cost: Option<Decimal>, pub person_tokens: Option<i64>, pub person_cost: Option<Decimal>, pub question_steps: i32, pub question_seconds: i32, pub question_tokens: i64, pub question_cost: Option<Decimal>, pub keep_questions: bool, pub log_days: i32, pub chat_days: Option<i32> }
const FIELDS: &str = "enabled, own_keys, month_tokens, month_cost, person_tokens, person_cost, question_steps, question_seconds, question_tokens, question_cost, keep_questions, log_days, chat_days";
pub async fn settings(tx: &mut Tx) -> Result<Settings> {
    Ok(match sqlx::query_as(&format!("select {FIELDS} from ai_settings where org_id = cur_org()")).fetch_optional(&mut *tx.c).await? { Some(s) => s, None => sqlx::query_as(&format!("insert into ai_settings default values on conflict (org_id) do update set enabled = ai_settings.enabled returning {FIELDS}")).fetch_one(&mut *tx.c).await? })
}
async fn as_json(tx: &mut Tx) -> Result<Value> { settings(tx).await?; Ok(sqlx::query_scalar(&format!("select to_jsonb(s) from (select {FIELDS} from ai_settings where org_id = cur_org()) s")).fetch_one(&mut *tx.c).await?) }

pub async fn connection(tx: &mut Tx, user: Option<Uuid>) -> Result<Option<Connection>> {
    Ok(sqlx::query_as(&format!("select {} from ai_connections where user_id is not distinct from $1 and deleted_at is null", Connection::COLS)).bind(user).fetch_optional(&mut *tx.c).await?)
}
/// Never the key, only whether there is one.
async fn seen(tx: &mut Tx, user: Option<Uuid>) -> Result<Value> {
    Ok(sqlx::query_scalar("select jsonb_build_object('provider', provider, 'address', address, 'has_key', secret is not null, 'model', model, 'limits', limits, 'price_in', price_in, 'price_out', price_out, 'price_cached', price_cached, 'tested_at', tested_at, 'test_error', test_error, 'updated_at', updated_at)
        from ai_connections where user_id is not distinct from $1 and deleted_at is null").bind(user).fetch_optional(&mut *tx.c).await?.unwrap_or_default())
}
/// Whose key answers this person's questions: their own if they have one and may, otherwise the organisation's.
pub async fn chosen(tx: &mut Tx, s: &Settings, user: Uuid) -> Result<Connection> {
    if !s.enabled { return Err(Error::Conflict("The assistant is switched off. An admin can switch it on under Settings → Assistant.".into())); }
    let own = if s.own_keys { connection(tx, Some(user)).await?.filter(|c| c.tested) } else { None };
    let c = match own { Some(c) => Some(c), None => connection(tx, None).await?.filter(|c| c.tested) };
    c.ok_or_else(|| Error::Conflict("The assistant isn't connected to a provider yet. An admin can do that under Settings → Assistant.".into()))
}

// ── what was used ──
const MONTH: &str = "(date_trunc('month', now() at time zone (select timezone from orgs where id = cur_org())) at time zone (select timezone from orgs where id = cur_org()))";
/// Tokens and dollars since the first of the month on the organisation's key: everybody's, and this person's.
pub async fn used(tx: &mut Tx, user: Uuid) -> Result<(i64, Decimal, i64, Decimal)> {
    let n = "tokens_in + tokens_cached + tokens_out";
    Ok(sqlx::query_as(&format!("select coalesce(sum({n}), 0)::bigint, coalesce(sum(cost), 0), coalesce(sum({n}) filter (where user_id = $1), 0)::bigint, coalesce(sum(cost) filter (where user_id = $1), 0) from ai_uses where not own_key and created_at >= {MONTH}")).bind(user).fetch_one(&mut *tx.c).await?)
}
/// Is there anything left this month? One question more can go over by what a single answer takes.
pub async fn room(tx: &mut Tx, s: &Settings, c: &Connection, user: Uuid) -> Result<()> {
    let no = |m: &str| Err(Error::Agent { code: "assistant_limit", status: 429, message: m.into() });
    let costed = c.price_in.is_some() && c.price_out.is_some(); let own = c.user_id.is_some();
    if !costed && (s.question_cost.is_some() || !own && (s.month_cost.is_some() || s.person_cost.is_some())) { return no("There is a limit on what the assistant may cost, but no price is known for this model. An admin can enter it under Settings → Assistant."); }
    if own { return Ok(()); }
    let (at, ac, mt, mc) = used(tx, user).await?;
    if s.month_tokens.is_some_and(|m| at >= m) || s.month_cost.is_some_and(|m| ac >= m) { return no("Your organisation has used up what the assistant may use this month. An admin can raise the limit under Settings → Assistant."); }
    if s.person_tokens.is_some_and(|m| mt >= m) || s.person_cost.is_some_and(|m| mc >= m) { return no("You have used up what each person may use this month. An admin can raise the limit under Settings → Assistant."); }
    Ok(())
}
/// Adds what one exchange with the provider took.
pub async fn count(tx: &mut Tx, id: Uuid, c: &Connection, u: &Usage) -> Result<()> {
    sqlx::query("update ai_uses set tokens_in = tokens_in + $2, tokens_cached = tokens_cached + $3, tokens_out = tokens_out + $4, estimated = estimated or $5, cost = case when $6::numeric is null then null else coalesce(cost, 0) + $6 end where id = $1")
        .bind(id).bind(u.input + u.stored).bind(u.cached).bind(u.output).bind(u.estimated).bind(c.cost(u)).execute(&mut *tx.c).await?; Ok(())
}

async fn show(ctx: Ctx) -> Result<Json<Value>> {
    member(&ctx)?; let mut tx = ctx.tx().await?; let s = settings(&mut tx).await?; let admin = ctx.who.admin().is_ok(); let org = connection(&mut tx, None).await?;
    let ready = chosen(&mut tx, &s, ctx.user).await.ok(); let agent = if ready.is_some() { Some(crate::agents::assistant(&mut tx).await?) } else { None }; let (at, ac, mt, mc) = used(&mut tx, ctx.user).await?;
    // Who gets to read the questions, in words anyone can check.
    let to = ready.as_ref().map(|c| json!({"provider": c.name(), "host": c.host(), "model": c.model, "own_key": c.user_id.is_some()}));
    let mut v = json!({"enabled": s.enabled, "own_keys": s.own_keys, "ready": ready.is_some(), "agent": agent, "sends_to": to, "keep_questions": s.keep_questions, "log_days": s.log_days, "chat_days": s.chat_days,
        "used": {"tokens": mt, "cost": mc}, "person_tokens": s.person_tokens, "person_cost": s.person_cost, "own": seen(&mut tx, Some(ctx.user)).await?,
        "providers": PROVIDERS.iter().map(|p| json!({"key": p.0, "name": p.1, "address": p.2, "needs_key": !p.3})).collect::<Vec<_>>(), "can_change": admin});
    if admin { v["settings"] = as_json(&mut tx).await?; v["connection"] = seen(&mut tx, None).await?; v["everyone"] = json!({"tokens": at, "cost": ac}); v["priced"] = org.is_some_and(|c| c.price_in.is_some() && c.price_out.is_some()).into(); }
    tx.commit().await?; Ok(Json(v))
}
async fn save(ctx: Ctx, Json(b): Json<Map<String, Value>>) -> Result<Json<Value>> {
    ctx.who.admin()?; let mut tx = ctx.tx().await?; let old = as_json(&mut tx).await?;
    for (k, v) in &b {
        let whole = |lo: i64, hi: i64| v.as_i64().is_some_and(|n| (lo..=hi).contains(&n)); let money = || v.as_str().map(str::to_string).or(v.as_number().map(|n| n.to_string())).and_then(|s| s.parse::<Decimal>().ok()).is_some_and(|d| d >= Decimal::ZERO && d <= Decimal::from(1_000_000));
        let ok = match k.as_str() {
            "enabled" | "own_keys" | "keep_questions" => v.is_boolean(), "month_tokens" | "person_tokens" => v.is_null() || whole(0, 1_000_000_000_000), "month_cost" | "person_cost" | "question_cost" => v.is_null() || money(),
            "question_steps" => whole(1, 40), "question_seconds" => whole(10, 900), "question_tokens" => whole(1000, 10_000_000), "log_days" => whole(1, 3650), "chat_days" => v.is_null() || whole(1, 3650), _ => return field(k, format!("`{k}` can't be changed here")),
        };
        if !ok { return field(k, match k.as_str() { "question_steps" => "Choose from 1 to 40 steps", "question_seconds" => "Choose from 10 to 900 seconds", "question_tokens" => "Choose from 1,000 to 10,000,000", "log_days" | "chat_days" => "Choose from 1 to 3650 days", "enabled" | "own_keys" | "keep_questions" => "Use true or false", _ => "Enter a number, or leave it empty for no limit" }); }
    }
    let org = connection(&mut tx, None).await?; let on = |k: &str| b.get(k).unwrap_or(&old[k]) == &json!(true);
    if b.get("enabled") == Some(&json!(true)) && !org.as_ref().is_some_and(|c| c.tested) && !on("own_keys") { return field("enabled", "Connect a provider and test it first"); }
    let priced = org.as_ref().is_none_or(|c| c.price_in.is_some() && c.price_out.is_some());
    if let Some(k) = ["month_cost", "person_cost", "question_cost"].iter().find(|k| b.get(**k).is_some_and(|v| !v.is_null())) && !priced { return field(k, "Enter what the model costs first, so costs can be counted"); }
    let new: Value = sqlx::query_scalar(&format!("with n as (update ai_settings s set {}, updated_at = now(), updated_by = cur_user() from jsonb_populate_record((select x from ai_settings x where x.org_id = cur_org()), $1) p where s.org_id = cur_org() returning s.*) select to_jsonb(x) from (select {FIELDS} from n) x", FIELDS.split(", ").map(|f| format!("{f} = p.{f}")).collect::<Vec<_>>().join(", "))).bind(Value::Object(b)).fetch_one(&mut *tx.c).await?;
    let org = tx.who.org; platform::audit(&mut tx, "updated", "assistant_settings", org, "Assistant", json!({"changes": crate::events::diff(&old, &new)})).await?; tx.commit().await?; show(ctx).await
}

#[derive(Deserialize, Default)] #[serde(default)] struct Mine { mine: bool }
/// Whose connection this is about: the organisation's, for admins, or one's own where that is allowed.
async fn whose(ctx: &Ctx, tx: &mut Tx, mine: bool) -> Result<Option<Uuid>> {
    if !mine { ctx.who.admin()?; return Ok(None); } member(ctx)?;
    if !settings(tx).await?.own_keys { return Err(Error::Forbidden("Your organisation doesn't use keys of single people. An admin can allow it under Settings → Assistant.".into())); } Ok(Some(ctx.user))
}
#[derive(Deserialize)] #[serde(deny_unknown_fields)]
struct Connect { #[serde(default)] mine: bool, provider: Option<String>, address: Option<String>, key: Option<String>, model: Option<String>, price_in: Option<Decimal>, price_out: Option<Decimal>, price_cached: Option<Decimal> }
async fn connect(ctx: Ctx, Json(b): Json<Connect>) -> Result<Json<Value>> {
    let app = &ctx.app; let mut tx = ctx.tx().await?; let who = whose(&ctx, &mut tx, b.mine).await?; let old = connection(&mut tx, who).await?;
    let provider = b.provider.clone().or(old.as_ref().map(|c| c.provider.clone())).ok_or_else(|| Error::Field { field: "provider".into(), message: "Choose a provider".into() })?;
    let Some(p) = PROVIDERS.iter().find(|p| p.0 == provider) else { return field("provider", "Choose one of the providers on the list") };
    let same = old.as_ref().filter(|c| c.provider == provider); let given = b.address.as_deref().map(str::trim).filter(|a| !a.is_empty());
    let address = match (given, same) { (Some(a), _) => a.trim_end_matches('/').to_string(), (None, Some(c)) => c.address.clone(), (None, None) => p.2.to_string() };
    if address.is_empty() { return field("address", "Enter the address of the server, usually ending in /v1"); }
    // Somebody's own key is for the well-known providers. Where else the organisation's data may go is for admins to say.
    if who.is_some() && address != p.2 && connection(&mut tx, None).await?.is_none_or(|c| c.address != address) { return field("address", "With a key of your own, use the usual address of the provider"); }
    egress::check_lane(app, &address, Lane::Model).map_err(|e| Error::Field { field: "address".into(), message: e.to_string() })?;
    if address.contains(['?', '#']) { return field("address", "Leave out everything from the question mark on"); }
    let moved = same.is_none_or(|c| c.address != address); let typed = b.key.as_deref().map(str::trim).filter(|k| !k.is_empty());
    if typed.is_some_and(|k| k.len() > 2000 || !k.chars().all(|c| c.is_ascii_graphic())) { return field("key", "That doesn't look like a key"); }
    // An old key must not travel to a new address.
    let secret = match typed { Some(k) => Some(sealed::seal(app, k)?), None if moved && p.3 => None, None if moved => return field("key", "Enter the key for this provider"), None => old.as_ref().and_then(|c| c.secret.clone()) };
    let model = b.model.as_deref().map(str::trim).map(str::to_string).or(same.map(|c| c.model.clone())).unwrap_or_else(|| if provider == "anthropic" { "claude-opus-5-6".into() } else { String::new() }); if model.len() > 200 || model.chars().any(char::is_control) { return field("model", "That name is too long"); }
    let kept = same.filter(|c| c.model == model); let known = provider::price(&model);
    for (k, v) in [("price_in", b.price_in), ("price_out", b.price_out), ("price_cached", b.price_cached)] { if v.is_some_and(|v| v < Decimal::ZERO || v > Decimal::from(100_000)) { return field(k, "Enter dollars per million tokens"); } }
    let price = |given: Option<Decimal>, was: Option<Decimal>, i: usize| given.or(if kept.is_some() { was } else { None }).or(known.map(|k| k[i]));
    let (pi, po, pc) = (price(b.price_in, old.as_ref().and_then(|c| c.price_in), 0), price(b.price_out, old.as_ref().and_then(|c| c.price_out), 1), price(b.price_cached, old.as_ref().and_then(|c| c.price_cached), 2));
    let untested = moved || typed.is_some() || kept.is_none();
    let id: Uuid = match &old {
        Some(c) => sqlx::query_scalar("update ai_connections set provider = $2, address = $3, secret = $4, model = $5, price_in = $6, price_out = $7, price_cached = $8, tested_at = case when $9 then null else tested_at end, test_error = case when $9 then null else test_error end, limits = case when $9 then '{}' else limits end where id = $1 returning id").bind(c.id),
        None => sqlx::query_scalar("insert into ai_connections (user_id, provider, address, secret, model, price_in, price_out, price_cached) values ($1,$2,$3,$4,$5,$6,$7,$8) returning id").bind(who) }
        .bind(&provider).bind(&address).bind(&secret).bind(&model).bind(pi).bind(po).bind(pc).bind(untested).fetch_one(&mut *tx.c).await?;
    platform::audit(&mut tx, if old.is_some() { "updated" } else { "created" }, "assistant_connection", id, p.1, json!({"provider": provider, "address": address, "model": model, "own": who.is_some(), "new_key": typed.is_some()})).await?; tx.commit().await?;
    show(ctx).await
}
/// Takes the key away for good. Without one nothing goes out any more.
async fn disconnect(ctx: Ctx, Query(q): Query<Mine>) -> Result<StatusCode> {
    // Somebody may always take back their own key, also after admins stopped allowing them.
    let mut tx = ctx.tx().await?; let who = if q.mine { Some(ctx.user) } else { whose(&ctx, &mut tx, false).await? }; let c = connection(&mut tx, who).await?.ok_or_else(|| not_found("Connection"))?;
    sqlx::query("delete from ai_connections where id = $1").bind(c.id).execute(&mut *tx.c).await?;
    if who.is_none() && !settings(&mut tx).await?.own_keys { sqlx::query("update ai_settings set enabled = false where org_id = cur_org()").execute(&mut *tx.c).await?; }
    platform::audit(&mut tx, "deleted", "assistant_connection", c.id, c.name(), json!({"own": who.is_some()})).await?; tx.commit().await?; Ok(StatusCode::NO_CONTENT)
}
/// One short sentence and a tool that does nothing, so a model without tools is noticed here and not in the middle of a question.
async fn test(ctx: Ctx, b: Option<Json<Mine>>) -> Result<Json<Value>> {
    let mine = b.is_some_and(|b| b.mine); ctx.app.limits.take("assistant_test", &ctx.user.to_string(), 20, 600)?;
    let mut tx = ctx.tx().await?; let who = whose(&ctx, &mut tx, mine).await?; let mut c = connection(&mut tx, who).await?.ok_or_else(|| not_found("Connection"))?; tx.commit().await?;
    if c.model.is_empty() { return field("model", "Choose a model first"); }
    // What the model can take, if the provider says. Not knowing it is no reason to fail.
    let list = provider::models(&ctx.app, &c).await; let bad = list.as_ref().err().filter(|t| t.code == "bad_key").cloned();
    if let Ok(l) = &list && let Some(m) = l.iter().find(|m| m["id"] == c.model.as_str()) { c.limits = m["limits"].clone(); }
    let tools = [json!({"name": "ping", "description": "Does nothing.", "parameters": {"type": "object", "properties": {}}})];
    let r = match bad { Some(t) => Err(t), None => provider::say(&ctx.app, &c, Ask { system: "This tests a connection.", tools: &tools, turns: &[Turn::Ours("Reply with the word OK.".into())], max_out: 1024, time: Duration::from_secs(60), last: false }, &mut |_| {}).await };
    let mut tx = Tx::begin(&ctx.app.pool, ctx.who.clone()).await?; let error = r.as_ref().err().map(|t| t.message.clone());
    // Only if it is still the connection that was tried.
    sqlx::query("update ai_connections set tested_at = case when $2::text is null then now() end, test_error = $2, limits = $3 where id = $1 and address = $4 and model = $5 and secret is not distinct from $6").bind(c.id).bind(&error).bind(&c.limits).bind(&c.address).bind(&c.model).bind(&c.secret).execute(&mut *tx.c).await?;
    if let Ok(r) = &r { let id: Uuid = sqlx::query_scalar("insert into ai_uses (user_id, own_key, kind, provider, model, steps, outcome, finished_at) values (cur_user(), $1, 'test', $2, $3, 1, 'done', now()) returning id").bind(who.is_some()).bind(&c.provider).bind(&c.model).fetch_one(&mut *tx.c).await?; count(&mut tx, id, &c, &r.usage).await?; }
    tx.commit().await?; Ok(Json(json!({"ok": error.is_none(), "error": error, "model": c.model})))
}
async fn models(ctx: Ctx, Query(q): Query<Mine>) -> Result<Json<Value>> {
    ctx.app.limits.take("assistant_test", &ctx.user.to_string(), 20, 600)?; let mut tx = ctx.tx().await?; let who = whose(&ctx, &mut tx, q.mine).await?; let c = connection(&mut tx, who).await?.ok_or_else(|| not_found("Connection"))?; tx.commit().await?;
    let l = provider::models(&ctx.app, &c).await?; Ok(Json(json!({"total": l.len(), "data": l})))
}

// ── the log ──
#[derive(Deserialize)] struct Log { user_id: Option<Uuid>, #[serde(default)] all: bool, before: Option<chrono::DateTime<chrono::Utc>>, limit: Option<i64> }
/// Who asked, what was looked at with which tools, and what it cost. Answers aren't in it; questions only where the organisation keeps them.
async fn uses(ctx: Ctx, Query(q): Query<Log>) -> Result<Json<Value>> {
    ctx.who.admin()?; let mut tx = ctx.tx().await?; let limit = q.limit.unwrap_or(50).clamp(1, 500);
    let rows: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', l.id, 'at', l.created_at, 'user_id', l.user_id, 'user_name', u.name, 'kind', l.kind, 'own_key', l.own_key, 'provider', l.provider, 'model', l.model, 'tokens_in', l.tokens_in, 'tokens_cached', l.tokens_cached, 'tokens_out', l.tokens_out, 'estimated', l.estimated, 'cost', l.cost, 'steps', l.steps, 'tools', l.tools, 'outcome', l.outcome, 'question', l.question, 'seconds', extract(epoch from l.finished_at - l.created_at)::int)
        from ai_uses l left join users u on u.id = l.user_id where ($1::uuid is null or l.user_id = $1) and ($2::timestamptz is null or l.created_at < $2) order by l.created_at desc limit $3").bind(q.user_id).bind(q.before).bind(limit).fetch_all(&mut *tx.c).await?;
    let since = if q.all { "'-infinity'::timestamptz" } else { MONTH };
    let people: Vec<Value> = sqlx::query_scalar(&format!("select jsonb_build_object('user_id', l.user_id, 'user_name', max(u.name), 'questions', count(*) filter (where l.kind = 'question'), 'tokens', sum(l.tokens_in + l.tokens_cached + l.tokens_out), 'cost', sum(l.cost), 'on_own_key', count(*) filter (where l.own_key)) from ai_uses l left join users u on u.id = l.user_id where l.created_at >= {since} group by l.user_id order by sum(l.cost) desc nulls last, sum(l.tokens_out) desc limit 500")).fetch_all(&mut *tx.c).await?;
    Ok(Json(json!({"data": rows, "people": people, "period": if q.all { "all" } else { "month" }, "keeps_questions": settings(&mut tx).await?.keep_questions})))
}

/// Forgets what is past its time.
pub async fn forget(app: &App) -> Result<()> {
    let mut c = Tx::all_orgs(&app.pool).await?;
    sqlx::query("delete from ai_uses l using ai_settings s where s.org_id = l.org_id and l.created_at < now() - make_interval(days => s.log_days)").execute(&mut *c).await?;
    // The words go the day the setting is switched off, not when their time is up.
    sqlx::query("update ai_uses l set question = null from ai_settings s where s.org_id = l.org_id and l.question is not null and not s.keep_questions").execute(&mut *c).await?;
    sqlx::query("delete from assistant_chats h using ai_settings s where s.org_id = h.org_id and s.chat_days is not null and h.last_at < now() - make_interval(days => s.chat_days)").execute(&mut *c).await?;
    Ok(c.commit().await?)
}
pub fn system(who: &Who) -> Who { Who::system(who.org, "system") }
