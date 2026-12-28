//! "Tell me when…": a field changes, a number crosses a line, or it is time for a summary. Everything is worked out once
//! per reader with that reader's own rights, so an alert can never say more than the person could look up.
use super::{engine, items, validate::{self, Check}, worker::{self, Event}};
use crate::{business::{reports, util::dec}, crud, ctx::{App, Ctx, Tx, Who}, egress, error::{Error, Result, field, not_found}, insight, platform::{self, mail::absolute, notify::{self, How, Notice}}, sealed};
use axum::{Json, Router, extract::Path, http::StatusCode, routing::{get, post}};
use chrono::{DateTime, TimeDelta, Utc};
use keystead_core::{filter::Filter, filter_eval, recur, registry};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new().route("/alerts", get(list).post(create)).route("/alerts/measures", get(|_: Ctx| async { Json(measures()) })).route("/alerts/preview", post(preview))
        .route("/alerts/{id}", get(one).patch(update).delete(remove)).route("/alerts/{id}/send-test", post(send_test))
}

const CHECK_MINUTES: i64 = 15;
/// People one alert reaches, and records one check looks at.
const MAX_READERS: usize = 200;
const MAX_ROWS: i64 = 500;
/// Stands for the chat channel among the readers.
const CHAT: Uuid = Uuid::nil();

/// The numbers an alert can watch. `each` ones are watched per record.
fn measures() -> Value {
    let m = |ty: &str, label: &str, about: &str, unit: &str, each: bool, op: &str, value: i64| json!({"type": ty, "label": label, "about": about, "unit": unit, "each": each, "op": op, "value": value});
    json!([
        m("project_budget", "Budget used", "Each active project, in percent of its budget", "percent", true, "above", 80), m("retainer_used", "Retainer used", "Each active retainer, in percent of this period's hours", "percent", true, "above", 80),
        m("overdue_count", "Overdue invoices", "How many are overdue", "number", false, "above", 0), m("overdue_amount", "Overdue amount", "What clients owe past the due date", "money", false, "above", 10000),
        m("utilisation", "Utilisation", "Hours worked this month against capacity", "percent", false, "below", 70), m("deal_stuck", "Deal stuck in a stage", "Days each open deal has been in its stage", "days", true, "above", 14),
        m("no_update", "Nothing happened", "Days since each item or record last changed", "days", true, "above", 7), m("metric", "A metric", "Any metric you keep", "number", false, "above", 0), m("report", "A figure from a report", "The total of a report's column, or each of its rows", "number", false, "above", 0),
    ])
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct Alert { id: Uuid, name: String, kind: String, owner_id: Uuid, shared: bool, recipients: Value, settings: Value, channels: Value, chat_url: Option<String>, chat_format: String, enabled: bool }
const COLS: &str = "id, name, kind, owner_id, shared, recipients, settings, channels, chat_url, chat_format, enabled";
impl Alert { fn on(&self, ch: &str) -> bool { self.channels[ch] == true } }

// ── saying it ──
struct News<'a> { title: String, body: String, object: Option<(String, Uuid)>, url: Option<String>, data: Value, alert: &'a Alert }
/// Tells one reader, by the channels the alert uses and the hours the person keeps.
async fn tell(app: &App, tx: &mut Tx, reader: Uuid, n: News<'_>) -> Result<()> {
    let (kind, id) = n.object.clone().unwrap_or(("alert".into(), n.alert.id));
    if reader == CHAT {
        let path = match n.url { Some(u) => u, None if kind == "alert" => format!("/automations?tab=alerts&alert={id}"), None => { let b = platform::board_of(tx, &kind, id).await?; platform::path_of(&kind, id, b) } };
        return chat(tx, n.alert, &n.title, &n.body, &absolute(&path), n.data).await;
    }
    let _ = app;
    let own = (kind == "alert").then(|| n.url.unwrap_or_else(|| format!("/automations?tab=alerts&alert={id}")));
    let body = Some(n.body.as_str()).filter(|b| !b.is_empty());
    notify::send(tx, &[reader], Notice { kind: "alert", title: &n.title, body, object_type: &kind, object_id: id }, How { at: own.as_deref(), source: Some(("alert", n.alert.id)), inbox: n.alert.on("inbox"), email: n.alert.on("email") }).await?;
    Ok(())
}
/// The address is a secret of the chat tool, so the queue only names the alert.
async fn chat(tx: &mut Tx, a: &Alert, title: &str, body: &str, url: &str, data: Value) -> Result<()> {
    let payload = if a.chat_format == "json" { json!({"type": "alert", "alert": {"id": a.id, "name": a.name}, "title": title, "body": body, "url": url, "data": data}) } else { let text: Vec<&str> = [title, body, url].into_iter().filter(|s| !s.is_empty()).collect(); json!({"text": text.join("\n")}) };
    sqlx::query("insert into webhook_deliveries (alert_id, payload) values ($1,$2)").bind(a.id).bind(payload).execute(&mut *tx.c).await?;
    Ok(())
}
async fn sent(tx: &mut Tx, a: &Alert, n: i32) -> Result<()> { sqlx::query("update alerts set sent = sent + $2, last_sent_at = now() where id = $1").bind(a.id).bind(n).execute(&mut *tx.c).await?; Ok(()) }

/// Everyone it is for who is still here, and the chat channel.
async fn readers(tx: &mut Tx, a: &Alert) -> Result<Vec<Uuid>> {
    let refs: Vec<(String, String)> = if a.shared { a.recipients.as_array().into_iter().flatten().filter_map(|p| Some((p["kind"].as_str().unwrap_or("user").to_string(), p["id"].as_str().or(p.as_str())?.to_string()))).collect() } else { vec![("user".into(), a.owner_id.to_string())] };
    let mut out = if a.on("inbox") || a.on("email") { notify::people(tx, &refs).await? } else { vec![] };
    let off: Vec<Uuid> = sqlx::query_scalar("select user_id from subscriptions where object_type = 'alert' and object_id = $1 and muted").bind(a.id).fetch_all(&mut *tx.c).await?;
    out.retain(|u| !off.contains(u)); out.truncate(MAX_READERS);
    if a.on("chat") && a.chat_url.is_some() { out.push(CHAT); }
    Ok(out)
}
/// Does something as one reader and comes back. `None` when they have left, are a guest, or may not see it. The chat
/// channel sees what the owner sees.
async fn as_reader<T>(tx: &mut Tx, a: &Alert, reader: Uuid, f: impl AsyncFnOnce(&mut Tx) -> Result<T>) -> Result<Option<T>> {
    // The chat is outside, so there the agent that set this up shows no more than it may see itself.
    let them = if reader == CHAT { crate::agents::later::behind_if_on(tx, Some(a.owner_id), "alert", a.id).await? } else if crate::agents::later::stopped(tx, "alert", a.id).await? { None } else { platform::member(tx, reader).await? };
    let Some(them) = them.filter(|w| w.role != "guest") else { return Ok(None) };
    let me = platform::become_who(tx, them).await?;
    sqlx::query("savepoint reader").execute(&mut *tx.c).await?;
    let got = f(tx).await;
    sqlx::query(if got.is_ok() { "release savepoint reader" } else { "rollback to savepoint reader" }).execute(&mut *tx.c).await?;
    platform::become_who(tx, me).await?;
    match got { Ok(v) => Ok(Some(v)), Err(e) if e.parts().0.is_client_error() => Ok(None), Err(e) => Err(e) }
}

// ── a field changes ──
fn label(k: &str) -> String { let s = k.strip_prefix("cells.").unwrap_or(k).trim_end_matches("_id").replace('_', " "); let mut c = s.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() }
pub async fn changed(app: &App, tx: &mut Tx, ev: &Event, item: Option<&Value>) -> Result<()> {
    if !matches!(ev.verb.as_str(), "created" | "updated" | "moved") { return Ok(()); }
    let res = platform::resource_for(&ev.object_type).filter(|_| item.is_none());
    let (Some(place), true) = (match (item, res) { (Some(i), _) => i["board_id"].as_str().map(|b| ("board_id", b.to_string())), (None, Some(r)) => Some(("resource", r.key.to_string())), _ => None }, ev.object_type == "item" || res.is_some()) else { return Ok(()) };
    let alerts: Vec<Alert> = sqlx::query_as(&format!("select {COLS} from alerts where kind = 'change' and enabled and deleted_at is null and settings->>$1 = $2 order by created_at")).bind(place.0).bind(&place.1).fetch_all(&mut *tx.c).await?;
    if alerts.is_empty() || crate::privacy::paused(tx, Some(ev.object_id)).await? { return Ok(()); }
    let today = platform::local_day(tx).await?.1;
    for a in alerts {
        let s = &a.settings;
        let key = s["field"].as_str().map(|f| if item.is_some() && !matches!(f, "name" | "group_id") { format!("cells.{f}") } else { f.to_string() });
        let change = match &key {
            None => if ev.verb == "created" { json!({}) } else { continue },
            Some(k) => {
                let c = if ev.verb == "created" { json!({"to": item.map_or_else(|| ev.data["after"][k].clone(), |i| filter_eval::item_field(i, k.strip_prefix("cells.").unwrap_or(k)))}) } else { ev.data["changes"][k].clone() };
                if c.is_null() || c["to"].is_null() && ev.verb == "created" { continue; }
                // What a restricted column held isn't in the event. Whoever may see it reads it from the item.
                let to = if c["restricted"] == true { item.map(|i| filter_eval::item_field(i, k.strip_prefix("cells.").unwrap_or(k))).unwrap_or_default() } else { c["to"].clone() };
                if s.get("to").is_some_and(|w| !w.is_null() && !worker::same(&to, w)) || s.get("from").is_some_and(|w| !w.is_null() && (c["restricted"] == true || !worker::same(&c["from"], w))) { continue; }
                json!({"from": c["from"], "to": to})
            }
        };
        let filter = Filter::parse(&s["conditions"]).map_err(Error::Bad)?;
        let mut n = 0;
        for reader in readers(tx, &a).await? {
            if Some(reader) == ev.actor_id { continue; }
            let seen = as_reader(tx, &a, reader, async |tx: &mut Tx| {
                let row = match res {
                    Some(r) => crud::fetch(tx, r, ev.object_id).await?,
                    None => {
                        platform::need_visible(tx, "item", ev.object_id).await?;
                        let board = item.and_then(|i| i["board_id"].as_str()?.parse().ok()).unwrap_or_default();
                        // A column they can't see must neither be reported nor decide whether they hear anything.
                        if validate::hidden_in(tx, board, &a.settings.to_string()).await?.is_some() { return Err(not_found("Column")); }
                        items::fetch(tx, ev.object_id).await?
                    }
                };
                // Rates and margins are left out of a row for people who may not see them.
                if let (Some(_), Some(k)) = (res, &key) && row.get(k).is_none() { return Err(not_found("Field")); }
                Ok(row)
            }).await?;
            let Some(row) = seen else { continue };
            if !filter_eval::matches(&filter, &|k| filter_eval::item_field(&row, k), today).map_err(Error::Bad)? { continue; }
            let name = row[res.map_or("name", |r| r.title)].as_str().or(ev.title.as_deref()).unwrap_or("Something").to_string();
            let title = match &key {
                None => format!("New: {name}"),
                Some(k) => {
                    let words = match (res, item) { (Some(_), _) => row["_labels"][k].as_str().map(str::to_string).unwrap_or_else(|| plain(&change["to"])), (None, Some(i)) => match k.strip_prefix("cells.") { Some(c) => engine::cell_text(tx, i["board_id"].as_str().and_then(|b| b.parse().ok()).unwrap_or_default(), c, &change["to"]).await?, None => plain(&change["to"]) }, _ => plain(&change["to"]) };
                    if words.is_empty() { format!("{name}: {} was cleared", label(k)) } else if k == "group_id" { format!("{name} moved to another group") } else { format!("{name}: {} is now {}", label(k), words.replace('_', " ")) }
                }
            };
            tell(app, tx, reader, News { title, body: String::new(), object: Some((ev.object_type.clone(), ev.object_id)), url: None, data: json!({"object_type": ev.object_type, "object_id": ev.object_id, "field": s["field"], "change": change}), alert: &a }).await?;
            n += 1;
        }
        if n > 0 { sent(tx, &a, n).await?; }
    }
    Ok(())
}
fn plain(v: &Value) -> String { match v { Value::Null => String::new(), Value::String(s) => s.chars().take(200).collect(), Value::Array(a) => a.iter().map(plain).collect::<Vec<_>>().join(", "), Value::Object(m) => ["date", "start", "text", "name"].iter().find_map(|k| m.get(*k)).map(plain).unwrap_or_default(), o => o.to_string() } }

// ── a number crosses a line ──
struct Reading { key: String, name: String, value: Decimal, object: Option<(String, Uuid)> }
fn unit(m: &Value) -> &'static str { match m["type"].as_str().unwrap_or("") { "project_budget" | "retainer_used" | "utilisation" => "%", "deal_stuck" | "no_update" => " days", _ => "" } }
fn figure(v: Decimal) -> String {
    let s = v.round_dp(2).normalize().to_string(); let (sign, s) = s.strip_prefix('-').map_or(("", s.as_str()), |x| ("-", x)); let (a, b) = s.split_once('.').map_or((s, ""), |x| x);
    let n = a.len(); let a: String = a.chars().enumerate().flat_map(|(i, c)| (i > 0 && (n - i) % 3 == 0).then_some(',').into_iter().chain([c])).collect();
    format!("{sign}{a}{}{b}", if b.is_empty() { "" } else { "." })
}
/// The current value, or one per record, as whoever is asking sees it.
async fn measure(tx: &mut Tx, m: &Value) -> Result<Vec<Reading>> {
    let one = |name: &str, v: Decimal| vec![Reading { key: String::new(), name: name.into(), value: v, object: None }];
    let ids: Vec<&str> = m["ids"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let and = |mut l: Vec<Value>| { if !ids.is_empty() { l.push(json!({"field": "id", "op": "in", "value": ids})); }
        if m["conditions"].as_object().is_some_and(|c| !c.is_empty()) { l.push(m["conditions"].clone()); }
        if l.is_empty() { json!({}) } else { json!({"and": l}) } };
    let rows = async |tx: &mut Tx, res: &str, f: Value| -> Result<Vec<Value>> { let q = crud::ListQ { filter: Some(f.to_string()), limit: Some(MAX_ROWS), ..Default::default() }; Ok(crud::list(tx, crud::resource(res)?, &q).await?["data"].as_array().cloned().unwrap_or_default()) };
    let of = |res: &'static str, row: &Value, v: Decimal| -> Option<Reading> { let r = registry::get(res)?; let id: Uuid = row["id"].as_str()?.parse().ok()?; Some(Reading { key: id.to_string(), name: row[r.title].as_str().unwrap_or("Untitled").into(), value: v, object: Some((r.singular.into(), id)) }) };
    let mut out = vec![];
    match m["type"].as_str().unwrap_or("") {
        "project_budget" => for p in rows(tx, "projects", and(vec![json!({"field": "status", "op": "in", "value": ["planned", "active", "on_hold"]})])).await? {
            // An amount is commercial; people without access to money are told about hours budgets only.
            let money = tx.who.money();
            if !money && dec(&p["budget_hours"]).is_none_or(|h| h <= Decimal::ZERO) { continue; }
            let id = p["id"].as_str().and_then(|s| s.parse().ok()).unwrap_or_default();
            if let Some(v) = dec(&crate::business::financials::budget_used(tx, id).await?) { out.extend(of("projects", &p, v)); }
        },
        "retainer_used" => for p in rows(tx, "retainers", and(vec![json!({"field": "active", "op": "eq", "value": true})])).await? {
            let id = p["id"].as_str().and_then(|s| s.parse().ok()).unwrap_or_default();
            if let Some(v) = dec(&crate::business::retainers::used_pct(tx, id).await?) { out.extend(of("retainers", &p, v)); }
        },
        t @ ("overdue_count" | "overdue_amount") => {
            let f = and(vec![json!({"field": "kind", "op": "in", "value": ["invoice", "prepayment_invoice"]}), json!({"field": "status", "op": "eq", "value": "overdue"})]);
            if t == "overdue_count" { let q = crud::ListQ { filter: Some(f.to_string()), limit: Some(1), ..Default::default() }; return Ok(one("Overdue invoices", crud::list(tx, crud::resource("documents")?, &q).await?["total"].as_i64().unwrap_or(0).into())); }
            let mut sum = Decimal::ZERO; let base: String = sqlx::query_scalar("select base_currency from orgs where id = cur_org()").fetch_one(&mut *tx.c).await?;
            for d in rows(tx, "documents", f).await? { let v = dec(&d["balance"]).unwrap_or_default(); let rate = match d["currency"].as_str() { Some(c) if c != base => sqlx::query_scalar::<_, Option<Decimal>>("select fx_rate($1, org_today())").bind(c).fetch_one(&mut *tx.c).await?.unwrap_or(Decimal::ONE), _ => Decimal::ONE }; sum += v * rate; }
            return Ok(one("Overdue amount", sum));
        }
        "utilisation" | "report" => {
            let (name, col) = if m["type"] == "report" { (m["name"].as_str().unwrap_or("").to_string(), m["column"].as_str().unwrap_or("").to_string()) } else { ("utilization".to_string(), "utilization_pct".to_string()) };
            let group = m["group_by"].as_str().or((m["type"] == "utilisation").then_some("user"));
            let v = reports::build(tx, &name, reports::Q::of(None, group, &reports::Only::default())).await?;
            if m["each"] == true { for (i, r) in v["rows"].as_array().into_iter().flatten().enumerate() { if let Some(x) = dec(&r[&col]) { out.push(Reading { key: r["id"].as_str().map_or_else(|| i.to_string(), str::to_string), name: r["name"].as_str().unwrap_or("Row").into(), value: x, object: None }); } } }
            else if let Some(x) = dec(&v["totals"][&col]) { let c = v["columns"].as_array().into_iter().flatten().find(|c| c["key"] == col.as_str()).and_then(|c| c["label"].as_str()).unwrap_or("Value"); return Ok(one(&format!("{}: {c}", v["title"].as_str().unwrap_or("Report")), x)); }
        }
        "metric" => { let (name, v) = insight::metrics::current(tx, m["key"].as_str().unwrap_or("")).await?; if let Some(v) = dec(&v) { return Ok(one(&name, v)); } }
        "deal_stuck" => for d in rows(tx, "deals", and(vec![json!({"field": "closed_at", "op": "empty"})])).await? {
            let id: Uuid = d["id"].as_str().and_then(|s| s.parse().ok()).unwrap_or_default();
            // The activity log knows when it came into this stage; a deal that never moved is as old as itself.
            let days: Option<Decimal> = sqlx::query_scalar("select floor(extract(epoch from now() - coalesce((select max(e.created_at) from events e where e.object_type = 'deal' and e.object_id = d.id and e.data->'changes' ? 'stage_id'), d.created_at)) / 86400)::numeric from deals d where d.id = $1 and coalesce((select s.kind from deal_stages s where s.id = d.stage_id), 'open') = 'open'").bind(id).fetch_optional(&mut *tx.c).await?;
            if let Some(v) = days { out.extend(of("deals", &d, v)); }
        },
        "no_update" => {
            let days = |r: &Value| r["updated_at"].as_str().and_then(|s| s.parse::<DateTime<Utc>>().ok()).map(|t| Decimal::from((Utc::now() - t).num_days()));
            if let Some(b) = m["board_id"].as_str().and_then(|b| b.parse::<Uuid>().ok()) {
                platform::need_visible(tx, "board", b).await?;
                if validate::hidden_in(tx, b, &m["conditions"].to_string()).await?.is_some() { return Err(not_found("Column")); }
                let f = Filter::parse(&m["conditions"]).map_err(Error::Bad)?; let today = platform::local_day(tx).await?.1;
                let ids: Vec<Uuid> = sqlx::query_scalar("select id from items where board_id = $1 and parent_id is null and deleted_at is null and archived_at is null order by updated_at limit $2").bind(b).bind(MAX_ROWS).fetch_all(&mut *tx.c).await?;
                for id in ids { let i = items::fetch(tx, id).await?; if filter_eval::matches(&f, &|k| filter_eval::item_field(&i, k), today).map_err(Error::Bad)? && let Some(v) = days(&i) { out.push(Reading { key: id.to_string(), name: i["name"].as_str().unwrap_or("Untitled").into(), value: v, object: Some(("item".into(), id)) }); } }
            } else if let Some(r) = m["resource"].as_str().and_then(registry::get) { for x in rows(tx, r.key, and(vec![])).await? { if let Some(v) = days(&x) { out.extend(of(r.key, &x, v)); } } }
        }
        t => return field("settings.measure", format!("Unknown measure `{t}`")),
    }
    Ok(out)
}
fn crosses(s: &Value, v: Decimal) -> bool { let line = dec(&s["value"]).unwrap_or_default(); if s["op"] == "below" { v < line } else { v > line } }
/// Back to normal: across the line again, or past the level asked for, so a number that hovers doesn't keep ringing.
fn recovered(s: &Value, v: Decimal) -> bool { match dec(&s["recover"]) { Some(r) => if s["op"] == "below" { v >= r } else { v <= r }, None => !crosses(s, v) } }
async fn check(app: &App, tx: &mut Tx, a: &Alert) -> Result<()> {
    let s = &a.settings; let mut n = 0;
    for reader in readers(tx, a).await? {
        let Some(now) = as_reader(tx, a, reader, async |tx: &mut Tx| measure(tx, &s["measure"]).await).await? else { continue };
        let known: Vec<String> = sqlx::query_scalar("select key from alert_states where alert_id = $1 and reader = $2 for update").bind(a.id).bind(reader).fetch_all(&mut *tx.c).await?;
        let by: HashMap<&str, &Reading> = now.iter().map(|r| (r.key.as_str(), r)).collect();
        let over: Vec<&String> = known.iter().filter(|k| by.get(k.as_str()).is_none_or(|r| recovered(s, r.value))).collect();
        sqlx::query("delete from alert_states where alert_id = $1 and reader = $2 and key = any($3)").bind(a.id).bind(reader).bind(&over).execute(&mut *tx.c).await?;
        let new: Vec<&Reading> = now.iter().filter(|r| crosses(s, r.value) && !known.contains(&r.key)).collect();
        for r in &new { sqlx::query("insert into alert_states (alert_id, reader, key, value) values ($1,$2,$3,$4) on conflict do nothing").bind(a.id).bind(reader).bind(&r.key).bind(r.value).execute(&mut *tx.c).await?; }
        let (u, side, line) = (unit(&s["measure"]), if s["op"] == "below" { "below" } else { "above" }, figure(dec(&s["value"]).unwrap_or_default()));
        if new.len() > 3 {
            let body = new.iter().take(20).map(|r| format!("{}: {}{u}", r.name, figure(r.value))).collect::<Vec<_>>().join("\n") + &if new.len() > 20 { format!("\nand {} more", new.len() - 20) } else { String::new() };
            tell(app, tx, reader, News { title: format!("{}: {} are {side} {line}{u}", a.name, new.len()), body, object: None, url: None, data: json!({"values": new.iter().take(50).map(|r| json!({"id": r.key, "name": r.name, "value": r.value})).collect::<Vec<_>>()}), alert: a }).await?;
            n += 1;
        } else { for r in new {
            tell(app, tx, reader, News { title: format!("{}: {}{u}", r.name, figure(r.value)), body: format!("{} is {side} {line}{u}.", a.name), object: r.object.clone(), url: None, data: json!({"id": r.key, "name": r.name, "value": r.value, "line": s["value"]}), alert: a }).await?;
            n += 1;
        } }
    }
    if n > 0 { sent(tx, a, n).await?; }
    Ok(())
}

// ── a summary ──
async fn summary(app: &App, tx: &mut Tx, a: &Alert) -> Result<()> {
    let mut n = 0;
    for reader in readers(tx, a).await? {
        let Some(body) = as_reader(tx, a, reader, async |tx: &mut Tx| written(tx, &a.settings).await).await? else { continue };
        if body.is_empty() { continue; }
        tell(app, tx, reader, News { title: a.name.clone(), body, object: None, url: None, data: json!({}), alert: a }).await?;
        n += 1;
    }
    if n > 0 { sent(tx, a, n).await?; }
    Ok(())
}
/// Parts the reader may not see are left out without a word; the others still arrive.
async fn written(tx: &mut Tx, s: &Value) -> Result<String> {
    let mut out = vec![];
    for k in s["metrics"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        match insight::metrics::current(tx, k).await { Ok((name, v)) => if let Some(v) = dec(&v) { out.push(format!("{name}: {}", figure(v))); }, Err(e) if e.parts().0.is_client_error() => {} Err(e) => return Err(e) }
    }
    for l in s["lists"].as_array().into_iter().flatten() {
        let got: Result<(String, i64, Vec<String>)> = async {
            if let Some(r) = l["resource"].as_str().and_then(registry::get) {
                let q = crud::ListQ { filter: Some(if l["conditions"].is_null() { json!({}) } else { l["conditions"].clone() }.to_string()), limit: Some(10), ..Default::default() };
                let v = crud::list(tx, r, &q).await?;
                return Ok((r.label.to_string(), v["total"].as_i64().unwrap_or(0), v["data"].as_array().into_iter().flatten().map(|x| x[r.title].as_str().unwrap_or("Untitled").to_string()).collect()));
            }
            let b: Uuid = l["board_id"].as_str().and_then(|b| b.parse().ok()).ok_or_else(|| not_found("Board"))?;
            platform::need_visible(tx, "board", b).await?;
            if validate::hidden_in(tx, b, &l["conditions"].to_string()).await?.is_some() { return Err(not_found("Column")); }
            let f = Filter::parse(&l["conditions"]).map_err(Error::Bad)?; let today = platform::local_day(tx).await?.1;
            let ids: Vec<Uuid> = sqlx::query_scalar("select id from items where board_id = $1 and parent_id is null and deleted_at is null and archived_at is null order by position, id limit 2000").bind(b).fetch_all(&mut *tx.c).await?;
            let (mut n, mut names) = (0, vec![]);
            for id in ids { let i = items::fetch(tx, id).await?; if filter_eval::matches(&f, &|k| filter_eval::item_field(&i, k), today).map_err(Error::Bad)? { n += 1; if names.len() < 10 { names.push(i["name"].as_str().unwrap_or("Untitled").to_string()); } } }
            Ok((platform::title_of(tx, "board", b).await?, n, names))
        }.await;
        match got {
            Ok((name, n, names)) => { let t = l["title"].as_str().filter(|t| !t.trim().is_empty()).unwrap_or(&name); let mut p = format!("{t}: {n}"); for x in &names { p += &format!("\n- {x}"); } if n > names.len() as i64 { p += &format!("\nand {} more", n - names.len() as i64); } out.push(p); }
            Err(e) if e.parts().0.is_client_error() => {} Err(e) => return Err(e),
        }
    }
    Ok(out.join("\n\n"))
}

/// Checks what is due. Each alert is moved on before it is worked out, so a broken one can't spin.
pub async fn run_due(app: &App) -> Result<()> {
    loop {
        let mut c = Tx::all_orgs(&app.pool).await?;
        let row: Option<(Uuid, Uuid)> = sqlx::query_as("select org_id, id from alerts where enabled and deleted_at is null and next_check_at <= now() and not org_held(org_id) order by next_check_at limit 1 for update skip locked").fetch_optional(&mut *c).await?;
        let Some((org, id)) = row else { return Ok(()) };
        let mut tx = worker::enter(c, Who { depth: 1, ..Who::system(org, "system") }).await?;
        let a: Alert = sqlx::query_as(&format!("select {COLS} from alerts where id = $1")).bind(id).fetch_one(&mut *tx.c).await?;
        let next = due_after(&mut tx, &a).await?;
        sqlx::query("update alerts set next_check_at = $2, last_checked_at = now(), last_error = null where id = $1").bind(id).bind(next).execute(&mut *tx.c).await?;
        sqlx::query("savepoint alert").execute(&mut *tx.c).await?;
        let me = tx.who.clone();
        if let Err(e) = if a.kind == "summary" { summary(app, &mut tx, &a).await } else { check(app, &mut tx, &a).await } {
            tracing::error!(error = ?e, alert = %id, "alert");
            sqlx::query("rollback to savepoint alert").execute(&mut *tx.c).await?; tx.who = me;
            sqlx::query("update alerts set last_error = 'It could not be worked out this time' where id = $1").bind(id).execute(&mut *tx.c).await?;
        }
        tx.commit().await?;
    }
}
async fn due_after(tx: &mut Tx, a: &Alert) -> Result<Option<DateTime<Utc>>> {
    Ok(match a.kind.as_str() { "summary" => Some(worker::next_slot(tx, &a.settings["every"], Utc::now()).await?), "threshold" => Some(Utc::now() + TimeDelta::minutes(CHECK_MINUTES)), _ => None })
}

// ── setting one up ──
#[derive(Deserialize)] #[serde(deny_unknown_fields)]
struct New { name: String, kind: String, settings: Value, #[serde(default)] shared: bool, #[serde(default)] recipients: Vec<Value>, #[serde(default)] channels: Option<Value>, #[serde(default)] chat_url: Option<String>, #[serde(default)] chat_format: Option<String>, #[serde(default)] enabled: Option<bool> }

/// Checks it against what whoever saves it may see.
async fn valid(app: &App, tx: &mut Tx, kind: &str, s: &Value) -> Result<()> {
    if s.to_string().len() > 50_000 || !s.is_object() { return field("settings", "Say what to watch"); }
    let place = async |tx: &mut Tx, v: &Value, at: &str| -> Result<()> {
        let board = v["board_id"].as_str().and_then(|b| b.parse::<Uuid>().ok());
        let r = v["resource"].as_str();
        match (board, r) {
            (Some(b), _) => { platform::need_visible(tx, "board", b).await?; if let Some(h) = validate::hidden_in(tx, b, &v.to_string()).await? { return field(at, format!("You don't have access to column `{h}`")); } }
            (_, Some(r)) => { let r = crud::resource(r)?; tx.who.need_on(r, keystead_core::caps::Access::Read)?; }
            _ => return field(at, "Choose a board or a type of record"),
        }
        let mut c = Check::new(app, tx, board);
        c.conditions_on(&v["conditions"], r, board).await.map_err(|e| match e { Error::Field { message, .. } => Error::Field { field: format!("{at}.conditions"), message }, e => e })
    };
    match kind {
        "change" => {
            place(tx, s, "settings").await?;
            let Some(f) = s["field"].as_str() else { return Ok(()) };
            let ok = match (s["board_id"].as_str().and_then(|b| b.parse().ok()), s["resource"].as_str().and_then(registry::get)) { (Some(b), _) => matches!(f, "name" | "group_id") || validate::columns(tx, b).await?.iter().any(|c| c.key == f), (_, Some(r)) => r.field(f).is_some() && !crud::hides(&tx.who, r, f), _ => false };
            if !ok { return field("settings.field", "Choose a field to watch"); }
        }
        "threshold" => {
            if !matches!(s["op"].as_str(), Some("above" | "below")) { return field("settings.op", "Use above or below"); }
            let Some(v) = dec(&s["value"]) else { return field("settings.value", "Say at what number") };
            if !s["recover"].is_null() { match dec(&s["recover"]) { Some(r) if (s["op"] == "above" && r <= v) || (s["op"] == "below" && r >= v) => {} _ => return field("settings.recover", if s["op"] == "above" { "This has to be at or under the limit" } else { "This has to be at or over the limit" }) } }
            if s["measure"]["type"] == "no_update" { place(tx, &s["measure"], "settings.measure").await?; }
            measure(tx, &s["measure"]).await?;
        }
        "summary" => {
            if !s["every"].is_object() { return field("settings.every", "Say how often"); }
            recur::next_slot(&s["every"], Utc::now().naive_utc()).map_err(|m| Error::Field { field: "settings.every".into(), message: m })?;
            let (m, l) = (s["metrics"].as_array().map_or(0, Vec::len), s["lists"].as_array().map_or(0, Vec::len));
            if m + l == 0 { return field("settings", "Choose at least one figure or list"); }
            if m > 20 || l > 10 { return field("settings", "Use at most 20 figures and 10 lists"); }
            for k in s["metrics"].as_array().into_iter().flatten() { insight::metrics::current(tx, k.as_str().unwrap_or("")).await?; }
            for (i, l) in s["lists"].as_array().into_iter().flatten().enumerate() { place(tx, l, &format!("settings.lists.{i}")).await?; }
        }
        _ => return field("kind", "Use change, threshold or summary"),
    }
    Ok(())
}
async fn save(app: &App, tx: &mut Tx, old: Option<&Alert>, b: New) -> Result<Uuid> {
    if tx.who.role == "guest" { return Err(Error::Forbidden("Guests can't set up alerts".into())); }
    if b.name.trim().is_empty() || b.name.len() > 200 { return field("name", "Give this alert a name"); }
    if b.shared && !tx.who.manages() { return Err(Error::Forbidden("Only managers can set up alerts for others".into())); }
    if b.shared && b.recipients.is_empty() && b.channels.as_ref().is_none_or(|c| c["chat"] != true) { return field("recipients", "Choose who gets it"); }
    if b.recipients.len() > 100 { return field("recipients", "Choose at most 100"); }
    for p in &b.recipients {
        let raw = p["id"].as_str().or(p.as_str()).unwrap_or("");
        let ok = match p["kind"].as_str() { Some("role") => notify::ROLES.contains(&raw), k => match raw.parse() { Ok(id) => crud::check_ref(tx, if k == Some("team") { "teams" } else { "users" }, id).await?, Err(_) => false } };
        if !ok { return field("recipients", "Someone on the list isn't a member"); }
    }
    let ch = b.channels.unwrap_or_else(|| json!({"inbox": true}));
    if !ch.as_object().is_some_and(|m| m.iter().all(|(k, v)| matches!(k.as_str(), "inbox" | "email" | "chat") && v.is_boolean()) && m.values().any(|v| *v == true)) { return field("channels", "Choose at least one way: inbox, email or chat"); }
    let chat = match b.chat_url.as_deref().map(str::trim) { Some("") => None, Some(u) => { egress::check_url(app, u).map_err(|e| Error::Field { field: "chat_url".into(), message: e.to_string() })?; Some(sealed::seal(app, u)?) } None => old.and_then(|o| o.chat_url.clone()) };
    if ch["chat"] == true && chat.is_none() { return field("chat_url", "Paste the address of the channel's incoming webhook"); }
    let format = b.chat_format.as_deref().or(old.map(|o| o.chat_format.as_str())).unwrap_or("text").to_string();
    if !matches!(format.as_str(), "text" | "json") { return field("chat_format", "Use text or json"); }
    let mut settings = b.settings; if let Some(m) = settings.as_object_mut() { m.retain(|_, v| !v.is_null()); }
    valid(app, tx, &b.kind, &settings).await?;
    let id: Uuid = if let Some(o) = old {
        if o.kind != b.kind { return field("kind", "Make a new alert instead"); }
        // Watching something else starts afresh; so does switching it on again.
        if o.settings != settings || (!o.enabled && b.enabled != Some(false)) { sqlx::query("delete from alert_states where alert_id = $1").bind(o.id).execute(&mut *tx.c).await?; }
        // It speaks to the chat with its owner's rights, so whoever changes it becomes the owner.
        sqlx::query("update alerts set name = $2, settings = $3, shared = $4, recipients = $5, channels = $6, chat_url = $7, chat_format = $8, enabled = $9, owner_id = cur_user(), last_error = null where id = $1").bind(o.id).bind(b.name.trim()).bind(&settings).bind(b.shared).bind(json!(b.recipients)).bind(&ch).bind(&chat).bind(&format).bind(b.enabled.unwrap_or(true)).execute(&mut *tx.c).await?;
        o.id
    } else {
        let n: i64 = sqlx::query_scalar("select count(*) from alerts where owner_id = cur_user() and deleted_at is null").fetch_one(&mut *tx.c).await?;
        if n >= 100 { return Err(Error::Conflict("You have 100 alerts. Remove one first.".into())); }
        sqlx::query_scalar("insert into alerts (name, kind, settings, shared, recipients, channels, chat_url, chat_format, enabled) values ($1,$2,$3,$4,$5,$6,$7,$8,$9) returning id").bind(b.name.trim()).bind(&b.kind).bind(&settings).bind(b.shared).bind(json!(b.recipients)).bind(&ch).bind(&chat).bind(&format).bind(b.enabled.unwrap_or(true)).fetch_one(&mut *tx.c).await?
    };
    crate::agents::later::mark(tx, "alert", id).await?; let a = load(tx, id).await?;
    // A threshold is looked at right away, a summary waits for its time.
    let next = if a.kind == "threshold" { Some(Utc::now()) } else { due_after(tx, &a).await? };
    sqlx::query("update alerts set next_check_at = $2 where id = $1").bind(id).bind(next).execute(&mut *tx.c).await?;
    Ok(id)
}
async fn load(tx: &mut Tx, id: Uuid) -> Result<Alert> { sqlx::query_as(&format!("select {COLS} from alerts where id = $1 and deleted_at is null")).bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Alert")) }
/// One's own, or a shared one for managers.
async fn editable(tx: &mut Tx, id: Uuid) -> Result<Alert> { let a = load(tx, id).await?; if Some(a.owner_id) == tx.who.user || a.shared && tx.who.manages() { Ok(a) } else { Err(not_found("Alert")) } }
async fn show(app: &App, tx: &mut Tx, id: Uuid) -> Result<Value> {
    platform::need_visible(tx, "alert", id).await?;
    let (mut v, chat): (Value, Option<String>) = sqlx::query_as("select to_jsonb(a) - 'org_id' - 'custom' - 'deleted_at' - 'chat_url' || jsonb_build_object('owner_name', u.name, 'muted', exists(select 1 from subscriptions s where s.user_id = cur_user() and s.object_type = 'alert' and s.object_id = a.id and s.muted), 'active', (select count(*) from alert_states x where x.alert_id = a.id and x.reader = cur_user())), a.chat_url from alerts a join users u on u.id = a.owner_id where a.id = $1 and a.deleted_at is null").bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Alert"))?;
    let edit = v["owner_id"].as_str() == tx.who.user.map(|u| u.to_string()).as_deref() || v["shared"] == true && tx.who.manages();
    v["can_edit"] = edit.into();
    // Whoever has the address can post in that channel, so only where it points is shown.
    v["chat_host"] = chat.and_then(|c| sealed::open(app, &c).ok()).and_then(|u| reqwest::Url::parse(&u).ok()?.host_str().map(str::to_string)).into();
    if !edit && let Some(m) = v.as_object_mut() { for k in ["recipients", "last_error"] { m.shift_remove(k); } }
    Ok(v)
}
async fn list(ctx: Ctx) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    let ids: Vec<Uuid> = sqlx::query_scalar("select id from alerts where deleted_at is null order by shared, created_at desc").fetch_all(&mut *tx.c).await?;
    let mut out = vec![];
    for id in ids { if platform::visible(&mut tx, "alert", id).await? { out.push(show(&ctx.app, &mut tx, id).await?); } }
    Ok(Json(json!({"total": out.len(), "data": out})))
}
async fn one(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; Ok(Json(show(&ctx.app, &mut tx, id).await?)) }
async fn create(ctx: Ctx, Json(b): Json<New>) -> Result<(StatusCode, Json<Value>)> {
    let mut tx = ctx.tx().await?;
    let id = save(&ctx.app, &mut tx, None, b).await?;
    let v = show(&ctx.app, &mut tx, id).await?;
    platform::audit(&mut tx, "created", "alert", id, v["name"].as_str().unwrap_or(""), json!({"shared": v["shared"]})).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(v)))
}
async fn update(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Map<String, Value>>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    let old = editable(&mut tx, id).await?;
    let mut now = json!({"name": old.name, "kind": old.kind, "settings": old.settings, "shared": old.shared, "recipients": old.recipients, "channels": old.channels, "enabled": old.enabled});
    for (k, v) in b {
        if !["name", "kind", "settings", "shared", "recipients", "channels", "chat_url", "chat_format", "enabled"].contains(&k.as_str()) { return field(&k, format!("`{k}` can't be changed")); }
        now[k] = v;
    }
    save(&ctx.app, &mut tx, Some(&old), serde_json::from_value(now).map_err(|e| Error::Bad(e.to_string()))?).await?;
    let v = show(&ctx.app, &mut tx, id).await?;
    platform::audit(&mut tx, "updated", "alert", id, v["name"].as_str().unwrap_or(""), json!({})).await?;
    tx.commit().await?;
    Ok(Json(v))
}
async fn remove(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> {
    let mut tx = ctx.tx().await?;
    let a = editable(&mut tx, id).await?;
    platform::audit(&mut tx, "deleted", "alert", id, &a.name, json!({})).await?;
    sqlx::query("update alerts set deleted_at = now(), enabled = false, chat_url = null, next_check_at = null where id = $1").bind(id).execute(&mut *tx.c).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
#[derive(Deserialize)] struct Preview { kind: String, settings: Value }
/// What it would say to the caller right now, before anything is saved.
async fn preview(ctx: Ctx, Json(b): Json<Preview>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    valid(&ctx.app, &mut tx, &b.kind, &b.settings).await?;
    let s = &b.settings;
    Ok(Json(match b.kind.as_str() {
        "threshold" => { let mut r = measure(&mut tx, &s["measure"]).await?; r.sort_by(|a, b| if s["op"] == "below" { a.value.cmp(&b.value) } else { b.value.cmp(&a.value) }); json!({"unit": unit(&s["measure"]).trim(), "crossing": r.iter().filter(|r| crosses(s, r.value)).count(), "total": r.len(), "values": r.iter().take(10).map(|r| json!({"name": r.name, "value": keystead_core::money::json(r.value), "crosses": crosses(s, r.value)})).collect::<Vec<_>>()}) }
        "summary" => json!({"text": written(&mut tx, s).await?}),
        _ => json!({}),
    }))
}
/// Sends a sample by every channel, to the caller only and to the chat.
async fn send_test(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    ctx.app.limits.take("alert-test", &ctx.user.to_string(), 10, 600)?;
    let mut tx = ctx.tx().await?;
    let a = editable(&mut tx, id).await?;
    let me = platform::become_who(&mut tx, Who::system(ctx.who.org, "system")).await?;
    let title = format!("Test: {}", a.name); let mut by = vec![];
    if a.on("inbox") || a.on("email") { tell(&ctx.app, &mut tx, ctx.user, News { title: title.clone(), body: "This is what this alert looks like when it has something to say.".into(), object: None, url: None, data: json!({"test": true}), alert: &a }).await?; by.push("you"); }
    if a.on("chat") && a.chat_url.is_some() { tell(&ctx.app, &mut tx, CHAT, News { title, body: "This is what this alert looks like when it has something to say.".into(), object: None, url: None, data: json!({"test": true}), alert: &a }).await?; by.push("chat"); }
    platform::become_who(&mut tx, me).await?;
    tx.commit().await?;
    Ok(Json(json!({"sent_to": by})))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_number_that_hovers_rings_once() {
        let s = json!({"op": "above", "value": 80, "recover": 75}); let d = |n: i64| Decimal::from(n);
        assert!(crosses(&s, d(81)) && !crosses(&s, d(80)) && !recovered(&s, d(78)) && recovered(&s, d(75)));
        let low = json!({"op": "below", "value": 70});
        assert!(crosses(&low, d(69)) && recovered(&low, d(70)));
        assert_eq!((figure("1234567.5".parse().unwrap()), figure(d(-1000)), figure(d(12))), ("1,234,567.5".into(), "-1,000".into(), "12".into()));
    }
}
