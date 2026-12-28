//! Handing one person's open work to another, when they leave, change team or are away for long.
use super::{audit, become_who, member, notify::{How, Notice, send}};
use crate::{boards::search::open_with, crud, ctx::{Ctx, Tx, Who}, error::{Result, field, not_found}};
use axum::{Json, Router, extract::Path, routing::{get, post}};
use keystead_core::registry;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<crate::ctx::App> { Router::new().route("/org/members/{user_id}/open-work", get(open)).route("/org/members/{user_id}/hand-over", post(give)) }

/// (what, field that names the person, which rows are still open). Anything finished, sent or logged keeps its name: that is history.
pub(crate) const KINDS: &[(&str, &str, &str)] = &[
    ("projects", "manager_id", "status in ('planned','active','on_hold')"), ("companies", "owner_id", "true"), ("contacts", "owner_id", "true"), ("deals", "owner_id", "closed_at is null"),
    ("activities", "owner_id", "not done"), ("goals", "owner_id", "status <> 'done'"), ("key_results", "owner_id", "true"), ("risks", "owner_id", "status <> 'closed'"),
    ("documents", "owner_id", "status in ('draft','pending_approval')"), ("agreements", "owner_id", "status not in ('completed','declined','expired','voided')"),
    ("obligations", "owner_id", "status <> 'done'"), ("rooms", "owner_id", "status = 'open'"), ("onboarding_journeys", "buddy_id", "status in ('waiting','active','paused')"), ("people_profiles", "manager_id", "true"),
];
pub(crate) fn label(kind: &str) -> &'static str { match kind { "items" => "Board items", "people_profiles" => "People they manage", "onboarding_journeys" => "New people they are the buddy of", k => registry::get(k).map_or("", |r| r.label) } }
pub(crate) async fn rows(tx: &mut Tx, user: Uuid, (table, col, open): (&str, &str, &str)) -> Result<Vec<Uuid>> {
    Ok(sqlx::query_scalar(&format!("select id from {table} where {col} = $1 and deleted_at is null and {open} order by created_at")).bind(user).fetch_all(&mut *tx.c).await?)
}
/// Items on private boards the admin isn't on. Counted, never shown: the board's owner decides about them.
async fn out_of_sight(tx: &mut Tx, user: Uuid, seen: usize) -> Result<usize> {
    let system = Who { user: tx.who.user, ..Who::system(tx.who.org, "handover") };
    let me = become_who(tx, system).await?; let all = open_with(tx, user).await.map(|l| l.len()); become_who(tx, me).await?;
    Ok(all?.saturating_sub(seen))
}
/// People who are deactivated already count too: that is often when somebody notices.
pub(super) async fn belongs(tx: &mut Tx, user: Uuid) -> Result<()> { let ok: bool = sqlx::query_scalar("select exists(select 1 from memberships where org_id = cur_org() and user_id = $1)").bind(user).fetch_one(&mut *tx.c).await?; if ok { Ok(()) } else { Err(not_found("Member")) } }
async fn open(ctx: Ctx, Path(user): Path<Uuid>) -> Result<Json<Value>> {
    ctx.who.admin()?; let mut tx = ctx.tx().await?; belongs(&mut tx, user).await?; Ok(Json(left_open(&mut tx, user).await?))
}
/// What somebody hasn't finished, counted by kind.
pub(super) async fn left_open(tx: &mut Tx, user: Uuid) -> Result<Value> {
    let items = open_with(tx, user).await?.len(); let mut list = vec![json!({"kind": "items", "label": label("items"), "count": items})];
    for k in KINDS { list.push(json!({"kind": k.0, "label": label(k.0), "count": rows(tx, user, *k).await?.len()})); }
    list.retain(|x| x["count"] != 0); let total: u64 = list.iter().filter_map(|x| x["count"].as_u64()).sum();
    Ok(json!({"user_id": user, "total": total, "work": list, "on_private_boards": out_of_sight(tx, user, items).await?}))
}

#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Give { to: Uuid, kinds: Option<Vec<String>> }
async fn give(ctx: Ctx, Path(user): Path<Uuid>, Json(b): Json<Give>) -> Result<Json<Value>> {
    ctx.who.admin()?; check(user, &b)?; let mut tx = ctx.tx().await?; belongs(&mut tx, user).await?; takes(&mut tx, user, b.to).await?;
    let v = hand(&mut tx, user, b.to, b.kinds.as_deref()).await?; tx.commit().await?; Ok(Json(v))
}
fn check(user: Uuid, b: &Give) -> Result<()> {
    if b.to == user { return field("to", "Choose somebody else"); }
    kinds(b.kinds.as_deref())
}
pub(super) fn kinds(l: Option<&[String]>) -> Result<()> { match l.iter().copied().flatten().find(|k| *k != "items" && !KINDS.iter().any(|x| x.0 == *k)) { Some(k) => field("kinds", format!("`{k}` can't be handed over")), None => Ok(()) } }
/// The colleague things go to, with the rights they hold now.
pub(super) async fn takes(tx: &mut Tx, user: Uuid, to: Uuid) -> Result<Who> {
    if to == user { return field("to", "Choose somebody else"); }
    match member(tx, to).await?.filter(|m| m.role != "guest") { Some(w) => Ok(w), None => field("to", "Choose an active colleague") }
}
/// Puts `to` in the person's place on everything unfinished, or on the kinds named.
pub(super) async fn hand(tx: &mut Tx, user: Uuid, to: Uuid, only: Option<&[String]>) -> Result<Value> {
    let wanted = |k: &str| only.is_none_or(|l| l.iter().any(|x| x == k));
    // One notice at the end, instead of one for each thing.
    let was = std::mem::replace(&mut tx.who.source, "handover"); let (mut done, mut left, mut total) = (vec![], vec![], 0usize);
    if wanted("items") {
        let items = open_with(tx, user).await?; let mut n = 0;
        for (id, cells) in items {
            // Whoever already has it stays; the newcomer takes the leaver's place.
            let cells: serde_json::Map<String, Value> = cells.into_iter().map(|(k, v)| { let mut l: Vec<Value> = vec![];
                for mut p in v.as_array().cloned().unwrap_or_default() { if p["id"] == json!(user) { p = json!({"id": to}); }
                    if !l.iter().any(|x| x["id"] == p["id"]) { l.push(p); } } (k, Value::Array(l)) }).collect();
            match attempt(tx, async |tx| crate::boards::items::update(tx, id, json!({"cells": cells})).await).await? { None => n += 1, Some(e) => left.push(json!({"kind": "items", "id": id, "why": e})) }
        }
        if n > 0 { done.push(json!({"kind": "items", "label": label("items"), "count": n})); total += n; }
    }
    for k in KINDS.iter().filter(|k| wanted(k.0)) {
        let r = crud::resource(k.0)?; let mut n = 0;
        for id in rows(tx, user, *k).await? {
            let whose = if matches!(k.0, "people_profiles" | "onboarding_journeys") { sqlx::query_scalar::<_, Option<Uuid>>(&format!("select user_id from {} where id = $1", k.0)).bind(id).fetch_one(&mut *tx.c).await?.unwrap_or_default() } else { Uuid::nil() };
            // Nobody becomes their own manager.
            let new = if whose == to { Value::Null } else { json!(to) };
            match attempt(tx, async |tx| crud::update(tx, r, id, json!({k.1: new})).await).await? { None => n += 1, Some(e) => left.push(json!({"kind": k.0, "id": id, "why": e})) }
        }
        if n > 0 { done.push(json!({"kind": k.0, "label": label(k.0), "count": n})); total += n; }
    }
    let name: String = sqlx::query_scalar("select name from users where id = $1").bind(user).fetch_one(&mut *tx.c).await?;
    if total > 0 {
        let list = done.iter().map(|d| format!("{}: {}", d["label"].as_str().unwrap_or(""), d["count"])).collect::<Vec<_>>().join(", ");
        if Some(to) != tx.who.user { send(tx, &[to], Notice { kind: "assigned", title: &format!("{name}'s open work is now yours"), body: Some(&list), object_type: "user", object_id: user }, How { at: Some("/my-work"), ..Default::default() }).await?; }
        audit(tx, "handed_over", "member", user, &name, json!({"to": to, "moved": done})).await?;
    }
    tx.who.source = was; Ok(json!({"moved": done, "total": total, "left": left}))
}
/// One thing that refuses doesn't hold up the rest. Gives back why it refused.
pub(crate) async fn attempt<T>(tx: &mut Tx, f: impl AsyncFnOnce(&mut Tx) -> Result<T>) -> Result<Option<String>> {
    sqlx::query("savepoint one").execute(&mut *tx.c).await?;
    match f(tx).await {
        Ok(_) => { sqlx::query("release savepoint one").execute(&mut *tx.c).await?; Ok(None) }
        Err(e) => { sqlx::query("rollback to savepoint one").execute(&mut *tx.c).await?; Ok(Some(e.to_string())) }
    }
}
