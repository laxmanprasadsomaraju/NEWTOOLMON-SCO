//! What automations can do. Each returns a short sentence for the run log.
use super::{engine::Run, items, validate::{self, Column}};
use crate::{crud, ctx::{Tx, Who}, error::{Error, Result, bad, not_found}, events::{self, Ev}, platform::{self, mail::{self, Mail}, notify::{self, How, Notice}, updates}};
use chrono::{Days, NaiveDate};
use keystead_core::registry;
use rust_decimal::Decimal;
use serde_json::{Map, Value, json};
use std::collections::HashSet;
use uuid::Uuid;

fn id_in(v: &Value, k: &str) -> Option<Uuid> { v[k].as_str().and_then(|s| s.parse().ok()) }
fn shift(d: NaiveDate, days: i64) -> Result<NaiveDate> { if days >= 0 { d.checked_add_days(Days::new(days as u64)) } else { d.checked_sub_days(Days::new(days.unsigned_abs())) }.ok_or_else(|| Error::Bad("Date out of range".into())) }

pub async fn run(tx: &mut Tx, r: &mut Run<'_>, a: &Value) -> Result<String> {
    match a["type"].as_str().unwrap_or("") {
        "create_item" => {
            let board = id_in(a, "board_id").or(r.auto.board_id).ok_or_else(|| Error::Bad("No board to create the item on".into()))?;
            let mut body = json!({"name": name(&r.text(tx, a["name"].as_str().unwrap_or("")).await?), "cells": cells(tx, r, board, "item", &a["cells"]).await?});
            if !a["group_id"].is_null() { body["group_id"] = a["group_id"].clone(); }
            made(r, items::create(tx, board, body).await?)
        }
        "notify" => {
            let to = recipients(tx, r, &a["to"]).await?;
            let message = r.text(tx, a["message"].as_str().unwrap_or("")).await?;
            let (kind, id) = subject(r).ok_or_else(|| Error::Bad("There is nothing to notify about".into()))?;
            let told = notify::send(tx, &to, Notice { kind: "automation", title: &message, body: None, object_type: &kind, object_id: id }, How { source: Some(("automation", r.auto.id)), ..Default::default() }).await?;
            Ok(format!("Notified {} people", told.len()))
        }
        "send_email" => send_email(tx, r, a).await,
        "call_webhook" => {
            let body = if a["body"].is_null() { json!({"automation": {"id": r.auto.id, "name": r.auto.name}, "item": shared(tx, r).await?, "record": r.record, "payload": r.payload}) } else {
                // The editor offers a text box; accept JSON written there.
                let b = match &a["body"] { Value::String(s) => serde_json::from_str(s).unwrap_or(a["body"].clone()), o => o.clone() };
                r.value(tx, &b).await?
            };
            sqlx::query("insert into webhook_deliveries (automation_id, url, method, payload) values ($1,$2,$3,$4)").bind(r.auto.id).bind(a["url"].as_str()).bind(a["method"].as_str().unwrap_or("POST")).bind(body).execute(&mut *tx.c).await?;
            Ok("Queued the call".into())
        }
        "create_record" => {
            let res = registry::get(a["resource"].as_str().unwrap_or("")).ok_or_else(|| not_found("Record type"))?;
            let values = r.value(tx, &a["values"]).await?;
            let me = as_author(tx, r).await?;
            let row = crud::insert(tx, res, blanks_dropped(values)).await?;
            platform::become_who(tx, me).await?;
            let title = row[res.title].as_str().unwrap_or("").to_string();
            r.created = json!({"id": row["id"], "name": title, "resource": res.key}); r.created_item = false;
            Ok(format!("Created {} {title}", res.singular.replace('_', " ")))
        }
        "update_record" => {
            let res = registry::get(a["resource"].as_str().unwrap_or("")).ok_or_else(|| not_found("Record type"))?;
            let id = match named(a) { Some(t) => r.text(tx, t).await?.trim().parse().ok(), None => current(r, res.key) };
            let id: Uuid = id.ok_or_else(|| Error::Bad("No record to update".into()))?;
            let values = r.value(tx, &a["values"]).await?;
            let me = as_author(tx, r).await?;
            crud::update(tx, res, id, values).await?;
            platform::become_who(tx, me).await?;
            Ok(format!("Updated the {}", res.singular.replace('_', " ")))
        }
        "start_onboarding" => {
            let who = r.text(tx, a["person"].as_str().filter(|p| !p.trim().is_empty()).unwrap_or("{record.user_id}")).await?; let who: Uuid = who.trim().parse().map_err(|_| Error::Bad("It isn't clear who this is about".into()))?;
            let plans: Vec<Uuid> = a["plan_ids"].as_array().into_iter().flatten().filter_map(|p| p.as_str()?.parse().ok()).collect(); let me = as_author(tx, r).await?;
            let said = crate::business::onboarding::by_rule(tx, who, plans, a["purpose"].as_str().unwrap_or("onboarding")).await?; platform::become_who(tx, me).await?; Ok(said)
        }
        "remind_invoice" => {
            let id = match named(a) { Some(t) => r.text(tx, t).await?.trim().parse().ok(), None => current(r, "documents") };
            let id: Uuid = id.ok_or_else(|| Error::Bad("There is no invoice here".into()))?;
            let (subject, message) = (r.text(tx, a["subject"].as_str().unwrap_or("")).await?, r.text(tx, a["message"].as_str().unwrap_or("")).await?);
            let me = as_author(tx, r).await?;
            let to = crate::business::actions::remind(tx, None, id, &subject, &message).await?;
            platform::become_who(tx, me).await?;
            Ok(format!("Sent a payment reminder to {to}"))
        }
        ty => {
            let item = target(tx, r, a).await?;
            let id = id_in(&item, "id").ok_or_else(|| not_found("Item"))?;
            let board = id_in(&item, "board_id").ok_or_else(|| not_found("Item"))?;
            let sub = !item["parent_id"].is_null();
            on_item(tx, r, a, ty, item, id, board, sub).await
        }
    }
}
/// The record of that type a step is about: the one a repeat is at, else the one that started this.
/// The record a step names itself. Before steps had ids of their own this was `id`, and the API still takes that.
fn named(a: &Value) -> Option<&str> { a["record_id"].as_str().or_else(|| a["id"].as_str().filter(|t| t.contains('{') || t.parse::<Uuid>().is_ok())) }
fn current(r: &Run<'_>, key: &str) -> Option<Uuid> { if r.each_resource.is_some_and(|x| x.key == key) { id_in(&r.each, "id") } else { r.resource.filter(|x| x.key == key).and_then(|_| id_in(&r.record, "id")) } }
fn made(r: &mut Run<'_>, item: Value) -> Result<String> {
    let s = format!("Created {}", item["name"].as_str().unwrap_or("an item"));
    r.created = item; r.created_item = true;
    Ok(s)
}
fn name(s: &str) -> String { let s: String = s.trim().chars().take(500).collect(); if s.is_empty() { "Untitled".into() } else { s } }
fn blanks_dropped(v: Value) -> Value { match v { Value::Object(m) => m.into_iter().filter(|(_, v)| v.as_str() != Some("")).collect::<Map<_, _>>().into(), o => o } }

/// The item an action applies to, read fresh: an earlier step may have changed it.
async fn target(tx: &mut Tx, r: &Run<'_>, a: &Value) -> Result<Value> {
    let id = match a["target"].as_str() { Some("created") if r.created_item => id_in(&r.created, "id"), Some("created") => None, Some("each") if r.each_resource.is_none() => id_in(&r.each, "id"), Some("each") => None, Some("parent") => id_in(&r.item, "parent_id"), _ => id_in(&r.item, "id") };
    match id { Some(id) => items::fetch(tx, id).await, None => bad("There is no item for this action to work on") }
}
/// What a notification from this run points at.
pub fn subject(r: &Run<'_>) -> Option<(String, Uuid)> {
    if let Some(id) = id_in(&r.each, "id") { return Some((r.each_resource.map_or("item", |x| x.singular).into(), id)); }
    if let Some(id) = id_in(&r.item, "id") { return Some(("item".into(), id)); }
    if let (Some(res), Some(id)) = (r.resource, id_in(&r.record, "id")) { return Some((res.singular.into(), id)); }
    if r.created_item && let Some(id) = id_in(&r.created, "id") { return Some(("item".into(), id)); }
    if let (None, Some("cover_plan"), Some(id)) = (r.resource, r.record["object_type"].as_str(), id_in(&r.record, "id")) { return Some(("cover_plan".into(), id)); }
    r.auto.board_id.map(|b| ("board".into(), b))
}
/// The triggering item without columns its author can't see.
async fn shared(tx: &mut Tx, r: &Run<'_>) -> Result<Value> {
    let (Some(board), Some(author)) = (r.auto.board_id, r.auto.run_as) else { return Ok(r.item.clone()) };
    let hidden: Vec<String> = sqlx::query_scalar("select key from columns where board_id = $1 and view_restricted_to is not null and not ($2 = any(view_restricted_to))").bind(board).bind(author).fetch_all(&mut *tx.c).await?;
    let mut v = json!({"after": r.item});
    platform::feed::hide_cells(&mut v, &hidden);
    Ok(v["after"].take())
}
/// Business records are written with the rights the author has now, not the ones they had when they saved.
async fn as_author(tx: &mut Tx, r: &Run<'_>) -> Result<Who> {
    let who = crate::agents::behind(tx, r.auto.run_as, r.auto.agent_id).await?;
    let Some(who) = who else { return bad("Whoever set this automation up has left. Save it again to take it over.") };
    platform::become_who(tx, who).await
}

fn people_of(v: &Value) -> Vec<(String, String)> { v.as_array().into_iter().flatten().filter_map(|p| Some((p["kind"].as_str().unwrap_or("user").to_string(), p["id"].as_str().or_else(|| p.as_str())?.to_string()))).collect() }
/// Turns "assignees", "creator", "actor", ids and teams into people.
pub async fn recipients(tx: &mut Tx, r: &Run<'_>, to: &Value) -> Result<Vec<Uuid>> {
    let mut refs: Vec<(String, String)> = vec![];
    let list = match to { Value::Array(a) => a.clone(), o => vec![o.clone()] };
    let (row, each) = if !r.each.is_null() { (&r.each, true) } else { (if r.record.is_null() { &r.item } else { &r.record }, false) };
    for p in &list {
        if p["kind"] == "role" { refs.push(("role".into(), p["id"].as_str().unwrap_or("").into())); continue; }
        match p.as_str() {
            Some("creator") => refs.extend(row["created_by"].as_str().map(|s| ("user".into(), s.into()))),
            Some("actor") => refs.extend(r.actor.map(|u| ("user".into(), u.to_string()))),
            Some("subscribers") => if let Some((k, id)) = subject(r) { refs.extend(notify::subscribers(tx, &k, id).await?.into_iter().map(|u| ("user".into(), u.to_string()))) },
            Some("assignees") => {
                let (board, item) = if each { (id_in(&r.each, "board_id"), &r.each) } else { (r.auto.board_id, &r.item) };
                if let Some(b) = board { for c in validate::columns(tx, b).await?.iter().filter(|c| c.ty == "people") { refs.extend(people_of(&item["cells"][&c.key])); } }
                for k in ["owner_id", "manager_id", "user_id"] { refs.extend(if each || !r.record.is_null() { &row[k] } else { &Value::Null }.as_str().map(|s| ("user".into(), s.into()))); }
            }
            _ => refs.extend(people_of(&json!([p]))),
        }
    }
    notify::people(tx, &refs).await
}
async fn send_email(tx: &mut Tx, r: &Run<'_>, a: &Value) -> Result<String> {
    let mut to: Vec<String> = vec![];
    for part in a["to"].as_str().unwrap_or("").split([',', ';']).map(str::trim).filter(|s| !s.is_empty()) {
        if validate::PEOPLE_WORDS.contains(&part) { let ids = recipients(tx, r, &json!([part])).await?; to.extend(sqlx::query_scalar::<_, String>("select email from users where id = any($1)").bind(ids).fetch_all(&mut *tx.c).await?); }
        else {
            // A token may itself expand to several addresses.
            for e in r.text(tx, part).await?.split([',', ';']).map(str::trim) { if crate::auth::valid_email(e) { to.push(e.to_string()); } }
        }
    }
    to.sort(); to.dedup();
    if to.is_empty() { return bad("There is no valid email address to send to"); }
    if to.len() > 20 { return bad("Send to at most 20 addresses at once"); }
    // Keeps a runaway automation from getting the organisation's mail server blocked.
    if !r.dry { for _ in &to { r.app.limits.take("automation-mail", &tx.who.org.to_string(), 500, 3600).map_err(|_| Error::Bad("The organisation sent 500 automated emails this hour; try again later".into()))?; } }
    let (subject_, body) = (r.text(tx, a["subject"].as_str().unwrap_or("")).await?, r.text(tx, a["body"].as_str().unwrap_or("")).await?);
    let related = subject(r);
    for e in &to { mail::queue(tx, Mail { to: e, subject: &subject_, heading: &subject_, body: &body, button: None, table: None, sensitive: false, related: related.as_ref().map(|(k, i)| (k.as_str(), *i)), ..Default::default() }).await?; }
    Ok(format!("Queued an email to {}", to.join(", ")))
}

/// Column values with tokens filled in and text turned into the shape each column stores.
async fn cells(tx: &mut Tx, r: &Run<'_>, board: Uuid, scope: &str, v: &Value) -> Result<Value> {
    let Some(m) = v.as_object() else { return Ok(json!({})) };
    let cols = validate::columns(tx, board).await?;
    let mut out = Map::new();
    for (k, x) in m { if let Some(c) = cols.iter().find(|c| &c.key == k && c.scope == scope) { out.insert(k.clone(), shape(c, r.value(tx, x).await?)?); } }
    Ok(out.into())
}
fn shape(c: &Column, v: Value) -> Result<Value> {
    let Some(s) = v.as_str().map(|s| s.trim().to_string()) else { return Ok(v) };
    if s.is_empty() { return Ok(Value::Null); }
    let wrong = |what: &str| bad(format!("\"{}\" isn't {what}", s.chars().take(60).collect::<String>()));
    Ok(match c.ty.as_str() {
        "number" | "rating" | "progress" => match s.replace(',', "").parse::<Decimal>().ok().and_then(|d| serde_json::from_str(&d.to_string()).ok()) { Some(n) => Value::Number(n), None => return wrong("a number") },
        "checkbox" => matches!(s.to_lowercase().as_str(), "true" | "yes" | "1" | "x").into(),
        "date" => match s.get(..10).and_then(|d| d.parse::<NaiveDate>().ok()) { Some(d) => json!({"date": d}), None => return wrong("a date") },
        "people" => json!([{"id": s, "kind": "user"}]),
        "relation" | "record" | "vote" => json!([s]),
        "status" => match validate::option_id(&c.settings, &v) { Some(id) => id.into(), None => return wrong("one of the options") },
        "dropdown" | "tags" if c.settings["options"].is_array() => match validate::option_id(&c.settings, &v) { Some(id) if c.ty == "tags" || c.settings["multiple"] == true => json!([id]), Some(id) => id.into(), None => return wrong("one of the options") },
        _ => v,
    })
}
/// The named column, or the board's first of a fitting type.
async fn column(tx: &mut Tx, board: Uuid, sub: bool, a: &Value, types: &[&str]) -> Result<Column> {
    let scope = if sub { "subitem" } else { "item" };
    let cols = validate::columns(tx, board).await?;
    let key = a["column"].as_str();
    cols.into_iter().find(|c| c.scope == scope && match key { Some(k) => c.key == k, None => types.contains(&c.ty.as_str()) }).ok_or_else(|| Error::Bad(match key { Some(k) => format!("The column `{k}` isn't on this board any more"), None => format!("This board has no {} column", types.join(" or ")) }))
}
async fn put(tx: &mut Tx, id: Uuid, c: &Column, v: Value) -> Result<()> { let mut m = Map::new(); m.insert(c.key.clone(), v); items::update(tx, id, json!({"cells": m})).await?; Ok(()) }

#[allow(clippy::too_many_arguments)]
async fn on_item(tx: &mut Tx, r: &mut Run<'_>, a: &Value, ty: &str, item: Value, id: Uuid, board: Uuid, sub: bool) -> Result<String> {
    let title = item["name"].as_str().unwrap_or("").to_string();
    Ok(match ty {
        "set_status" => { let c = column(tx, board, sub, a, &["status"]).await?; put(tx, id, &c, shape(&c, a["value"].clone())?).await?; format!("Set {} on {title}", c.key) }
        "set_column" => { let c = column(tx, board, sub, a, &[]).await?; let v = r.value(tx, &a["value"]).await?; put(tx, id, &c, shape(&c, v)?).await?; format!("Set {} on {title}", c.key) }
        "clear_column" => { let c = column(tx, board, sub, a, &[]).await?; put(tx, id, &c, Value::Null).await?; format!("Cleared {} on {title}", c.key) }
        "set_date" => {
            let c = column(tx, board, sub, a, &["date"]).await?;
            let d = shift(r.today, a["offset_days"].as_f64().unwrap_or(0.0) as i64)?;
            put(tx, id, &c, if c.ty == "timeline" { json!({"start": d, "end": d}) } else { json!({"date": d}) }).await?;
            format!("Set {} to {d}", c.key)
        }
        "increase_number" => {
            let c = column(tx, board, sub, a, &["number"]).await?;
            let num = |v: &Value| v.to_string().trim_matches('"').parse::<Decimal>().unwrap_or_default();
            let n = num(&item["cells"][&c.key]) + if a["by"].is_null() { Decimal::ONE } else { num(&a["by"]) };
            put(tx, id, &c, shape(&c, n.to_string().into())?).await?;
            format!("{} is now {n}", c.key)
        }
        "assign" => {
            let c = column(tx, board, sub, a, &["people"]).await?;
            let mut people: Vec<Value> = if a["mode"] == "replace" { vec![] } else { item["cells"][&c.key].as_array().cloned().unwrap_or_default() };
            for p in a["people"].as_array().into_iter().flatten() {
                let new: Vec<Value> = match p.as_str() { Some(w) if validate::PEOPLE_WORDS.contains(&w) => recipients(tx, r, &json!([w])).await?.into_iter().map(|u| json!({"id": u, "kind": "user"})).collect(), Some(u) => vec![json!({"id": u, "kind": "user"})], None => vec![json!({"id": p["id"], "kind": p["kind"].as_str().unwrap_or("user")})] };
                for n in new { if !people.iter().any(|x| x["id"] == n["id"]) { people.push(n); } }
            }
            let n = people.len(); put(tx, id, &c, people.into()).await?;
            format!("{n} people on {title}")
        }
        "round_robin" => {
            let c = column(tx, board, sub, a, &["people"]).await?;
            // The row lock makes concurrent runs take turns. People who left are skipped.
            let state: Value = sqlx::query_scalar("select state from automations where id = $1 for update").bind(r.auto.id).fetch_one(&mut *tx.c).await?;
            let list = people_of(&a["user_ids"]);
            let active = notify::people(tx, &list).await?;
            let list: Vec<Uuid> = list.iter().filter_map(|p| p.1.parse().ok()).filter(|u| active.contains(u)).collect();
            if list.is_empty() { return bad("Nobody on the list is active any more"); }
            let i = state["turn"].as_u64().unwrap_or(0) as usize;
            put(tx, id, &c, json!([{"id": list[i % list.len()], "kind": "user"}])).await?;
            sqlx::query("update automations set state = state || jsonb_build_object('turn', $2::bigint) where id = $1").bind(r.auto.id).bind((i as i64 + 1) % list.len() as i64).execute(&mut *tx.c).await?;
            format!("Assigned the next person to {title}")
        }
        "create_subitem" => {
            if sub { return bad("Subitems can't have subitems"); }
            let body = json!({"parent_id": id, "name": name(&r.text(tx, a["name"].as_str().unwrap_or("")).await?), "cells": cells(tx, r, board, "subitem", &a["cells"]).await?});
            return made(r, items::create(tx, board, body).await?);
        }
        "duplicate_item" => {
            let cols = validate::columns(tx, board).await?;
            let cells: Map<String, Value> = item["cells"].as_object().into_iter().flatten().filter(|(k, _)| cols.iter().any(|c| &c.key == *k && !validate::READONLY_COLUMNS.contains(&c.ty.as_str()))).map(|(k, v)| (k.clone(), v.clone())).collect();
            return made(r, items::create(tx, board, json!({"name": format!("{title} (copy)"), "group_id": item["group_id"], "parent_id": item["parent_id"], "cells": cells})).await?);
        }
        "move_to_group" => { items::update(tx, id, json!({"group_id": a["group_id"]})).await?; format!("Moved {title}") }
        "move_to_board" => { move_to_board(tx, &item, id, board, id_in(a, "board_id").ok_or_else(|| not_found("Board"))?, id_in(a, "group_id")).await?; format!("Moved {title} to another board") }
        "archive_item" => {
            sqlx::query("update items set archived_at = now() where (id = $1 or parent_id = $1) and archived_at is null").bind(id).execute(&mut *tx.c).await?;
            events::emit(tx, Ev { verb: "archived", object_type: "item", object_id: id, board_id: Some(board), title: Some(&title), data: json!({}) }).await?;
            format!("Archived {title}")
        }
        "delete_item" => { items::delete(tx, id).await?; format!("Deleted {title}") }
        "connect_item" => {
            let c = column(tx, board, sub, a, &["relation"]).await?;
            let other: Uuid = r.text(tx, a["item_id"].as_str().unwrap_or("")).await?.trim().parse().map_err(|_| Error::Bad("There is no item to connect to".into()))?;
            let there = items::fetch(tx, other).await?;
            if let Some(allowed) = c.settings["board_ids"].as_array().filter(|b| !b.is_empty()) && !allowed.contains(&there["board_id"]) { return bad("That column doesn't connect to that board"); }
            let mut ids = if c.settings["multiple"] == false { vec![] } else { item["cells"][&c.key].as_array().cloned().unwrap_or_default() };
            if !ids.contains(&json!(other)) { ids.push(json!(other)); }
            put(tx, id, &c, ids.into()).await?;
            format!("Connected {title} to {}", there["name"].as_str().unwrap_or(""))
        }
        "post_update" => { let t = r.text(tx, a["body"].as_str().unwrap_or("")).await?; updates::post_text(tx, "item", id, &t).await?; format!("Commented on {title}") }
        "start_timer" => {
            let mut who = r.actor;
            if who.is_none() { who = recipients(tx, r, &json!(["assignees"])).await?.first().copied(); }
            let Some(user) = who else { return bad("Nobody to track time for") };
            stop_timers(tx, "user_id = $1", user).await?;
            sqlx::query("insert into time_entries (user_id, item_id, project_id, date, started_at, running, created_by) values ($1, $2, (select id from projects where board_id = $3 and deleted_at is null order by created_at limit 1), $4, now(), true, $1)").bind(user).bind(id).bind(board).bind(r.today).execute(&mut *tx.c).await?;
            events::emit(tx, Ev { verb: "timer_started", object_type: "item", object_id: id, board_id: Some(board), title: Some(&title), data: json!({"user_id": user}) }).await?;
            format!("Started a timer on {title}")
        }
        "stop_timer" => format!("Stopped {} timers", stop_timers(tx, "item_id = $1", id).await?),
        "create_doc" => {
            let (t, body) = (r.text(tx, a["title"].as_str().unwrap_or("")).await?, r.text(tx, a["body"].as_str().unwrap_or("")).await?);
            let me = as_author(tx, r).await?;
            let doc = crud::insert(tx, crud::resource("docs")?, json!({"title": name(&t), "content": platform::richtext::from_text(&body), "object_type": "item", "object_id": id})).await?;
            platform::become_who(tx, me).await?;
            if a["column"].is_string() { let c = column(tx, board, sub, a, &["doc"]).await?; put(tx, id, &c, doc["id"].clone()).await?; }
            format!("Created doc {}", name(&t))
        }
        "shift_dependents" => {
            let days = match a["days"].as_f64() { Some(d) => d as i64, None => moved_by(&r.changes).unwrap_or(0) };
            if days == 0 { return Ok("Dates didn't move".into()); }
            let own: Option<String> = sqlx::query_scalar("select settings->>'dependency_mode' from boards where id = $1").bind(board).fetch_one(&mut *tx.c).await?;
            if matches!(own.as_deref(), Some("flexible" | "strict")) { return Ok("The board already keeps dependent dates in step".into()); }
            format!("Moved {} dependent items by {days} days", shift_dependents(tx, id, days).await?)
        }
        t => return bad(format!("Unknown action `{t}`")),
    })
}

/// Stops running timers matching `cond` and rounds them to whole minutes.
async fn stop_timers(tx: &mut Tx, cond: &str, id: Uuid) -> Result<usize> {
    type Stopped = (Uuid, i32, Option<Uuid>, Option<Uuid>, Option<String>);
    let rows: Vec<Stopped> = sqlx::query_as(&format!("with t as (update time_entries set running = false, ended_at = now(), minutes = greatest(1, round(extract(epoch from now() - started_at) / 60))::int where running and deleted_at is null and {cond} returning id, minutes, item_id) select t.id, t.minutes, t.item_id, i.board_id, i.name from t left join items i on i.id = t.item_id")).bind(id).fetch_all(&mut *tx.c).await?;
    for r in &rows { crate::business::suggest::past_midnight(tx, r.0).await?; }
    for (entry, minutes, item, board, name) in &rows { if let Some(i) = item { events::emit(tx, Ev { verb: "timer_stopped", object_type: "item", object_id: *i, board_id: *board, title: name.as_deref(), data: json!({"entry_id": entry, "minutes": minutes}) }).await?; } }
    Ok(rows.len())
}

/// The same move people make by hand, so the same values, files and links survive it.
async fn move_to_board(tx: &mut Tx, item: &Value, id: Uuid, from: Uuid, to: Uuid, group: Option<Uuid>) -> Result<()> {
    if from == to { return bad("The item is already on that board"); }
    platform::need_board_editor(tx, to).await?;
    if !item["parent_id"].is_null() { return bad("Move the parent item instead"); }
    // A group that has gone since the rule was written falls back to the first one.
    let group: Option<Uuid> = sqlx::query_scalar("select id from groups where board_id = $1 and deleted_at is null and archived_at is null and id = $2").bind(to).bind(group).fetch_optional(&mut *tx.c).await?;
    let (from, to) = (crate::boards::model::Board::load(tx, from).await?, crate::boards::model::Board::load(tx, to).await?);
    crate::boards::transfer::to_board(tx, &from, id, &to, group, &serde_json::Map::new()).await
}

fn first_day(v: &Value) -> Option<NaiveDate> { v["date"].as_str().or_else(|| v["start"].as_str()).and_then(|s| s.parse().ok()) }
/// How many days the triggering change moved a date by.
fn moved_by(changes: &Value) -> Option<i64> {
    changes.as_object()?.iter().filter(|(k, _)| k.starts_with("cells.")).find_map(|(_, c)| {
        // The end is what successors wait for, where there is one.
        let last = |v: &Value| v["end"].as_str().and_then(|s| s.parse::<NaiveDate>().ok()).or_else(|| first_day(v));
        Some((last(&c["to"])? - last(&c["from"])?).num_days()).filter(|d| *d != 0)
    })
}
/// Moves every direct and indirect successor once, even when several paths lead to it.
async fn shift_dependents(tx: &mut Tx, start: Uuid, days: i64) -> Result<usize> {
    let (mut seen, mut queue, mut moved) = (HashSet::from([start]), vec![start], 0);
    while let Some(id) = queue.pop() {
        let next: Vec<(Uuid, Uuid)> = sqlx::query_as("select distinct i.id, i.board_id from items i join columns c on c.board_id = i.board_id and c.type = 'dependency' and c.deleted_at is null where i.deleted_at is null and i.archived_at is null and i.cells->c.key @> jsonb_build_array(jsonb_build_object('id', $1::text))").bind(id).fetch_all(&mut *tx.c).await?;
        for (n, board) in next {
            if !seen.insert(n) { continue; }
            if seen.len() > 1000 { return bad("Too many dependent items"); }
            let item = items::fetch(tx, n).await?;
            let mut cells = Map::new();
            for c in validate::columns(tx, board).await?.iter().filter(|c| matches!(c.ty.as_str(), "date" | "timeline")) {
                let mut v = item["cells"][&c.key].clone();
                for k in ["date", "start", "end"] { if let Some(d) = v[k].as_str().and_then(|s| s.parse().ok()) { v[k] = json!(shift(d, days)?); } }
                if !v.is_null() { cells.insert(c.key.clone(), v); }
            }
            if !cells.is_empty() { items::update(tx, n, json!({"cells": cells})).await?; moved += 1; }
            queue.push(n);
        }
    }
    Ok(moved)
}
