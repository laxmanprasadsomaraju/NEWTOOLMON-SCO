//! Turning two records into one. Everything that pointed at the merged record points at the kept one, the merged one goes
//! to the trash and its id leads on, and what was done is written down so that it can be undone for a month.
use super::{Level, lens, lower, raise, refs, resource, rules, url};
use crate::{crud, ctx::{Ctx, Tx, Who}, error::{Error, Result, field, not_found}, events::{self, Ev}, privacy};
use axum::{Json, extract::{Path, Query}};
use chrono::{DateTime, Utc};
use keystead_core::{caps::{Access, Module}, registry::{self, Kind, Resource}};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use uuid::Uuid;

const UNDO_DAYS: i64 = 30;

#[derive(Deserialize)] pub struct Ask { resource: String, keep: Uuid, remove: Uuid, /** Final values for the kept record where the suggestion isn't right. */ #[serde(default)] values: Map<String, Value> }

pub fn blank(v: &Value) -> bool { match v { Value::Null => true, Value::String(s) => s.trim().is_empty(), Value::Array(a) => a.is_empty(), Value::Object(m) => m.values().all(blank), _ => false } }

/// What the kept record should say: its own values, with gaps filled from the other, tags and notes of both.
fn suggest(r: &Resource, keep: &Value, other: &Value) -> Map<String, Value> {
    let mut out = Map::new();
    for f in r.fields.iter().filter(|f| !f.readonly) {
        let (a, b) = (&keep[f.name], &other[f.name]); if blank(b) || a == b { continue; }
        let v = match f.kind {
            _ if blank(a) => b.clone(),
            Kind::Tags | Kind::Refs(_) => { let mut l = a.as_array().cloned().unwrap_or_default(); for x in b.as_array().into_iter().flatten() { if !l.contains(x) { l.push(x.clone()); } } json!(l) }
            Kind::Long => match (a.as_str(), b.as_str()) { (Some(x), Some(y)) if !x.contains(y.trim()) => json!(format!("{}\n\n{}", x.trim_end(), y.trim_start())), _ => continue },
            _ => continue,
        };
        // A parent or the like that is one of the two would point at itself.
        if v == keep["id"] || v == other["id"] { continue; }
        out.insert(f.name.into(), v);
    }
    let custom: Map<String, Value> = other["custom"].as_object().into_iter().flatten().filter(|(k, v)| !blank(v) && blank(&keep["custom"][k.as_str()])).map(|(k, v)| (k.clone(), v.clone())).collect();
    if !custom.is_empty() { out.insert("custom".into(), custom.into()); }
    out
}
/// Every field where at least one record says something, side by side.
fn side_by_side(who: &Who, r: &Resource, a: &Value, b: &Value, result: &Map<String, Value>) -> Vec<Value> {
    let text = |row: &Value, f: &str| row["_labels"][f].clone();
    let mut out: Vec<Value> = r.fields.iter().filter(|f| !f.readonly && !crud::hides(who, r, f.name) && !(blank(&a[f.name]) && blank(&b[f.name]))).map(|f| json!({"field": f.name, "keep": a[f.name], "remove": b[f.name], "keep_text": text(a, f.name), "remove_text": text(b, f.name), "result": result.get(f.name).unwrap_or(&a[f.name]), "same": a[f.name] == b[f.name]})).collect();
    let mut keys: Vec<&String> = [a, b].iter().filter_map(|x| x["custom"].as_object()).flat_map(|m| m.keys()).collect(); keys.sort(); keys.dedup();
    for k in keys { let (x, y) = (&a["custom"][k.as_str()], &b["custom"][k.as_str()]); if !(blank(x) && blank(y)) { out.push(json!({"field": format!("custom.{k}"), "keep": x, "remove": y, "result": result.get("custom").and_then(|c| c.get(k)).unwrap_or(x), "same": x == y})); } }
    out
}

struct Done { row: Value, moved: Vec<Value>, warnings: Vec<String>, id: Uuid }

/// Reasons that make a merge impossible, whoever asks.
async fn blockers(tx: &mut Tx, r: &Resource, a: &Value, b: &Value) -> Result<Vec<String>> {
    let (x, y) = (uuid(&a["id"]), uuid(&b["id"])); let mut out = vec![];
    for (id, v) in [(x, a), (y, b)] { if privacy::restrict::is_restricted(tx, id).await? { out.push(format!("{} asked for their data to be left as it is. An admin can lift this under Settings → Privacy.", title(r, v))); } }
    let held = held(tx).await?;
    for (id, v) in [(x, a), (y, b)] { if held.contains(&id) { out.push(format!("{} is under a legal hold and has to stay as it is.", title(r, v))); } }
    let both = async |tx: &mut Tx, col: &str| -> Result<bool> { Ok(sqlx::query_scalar::<_, bool>(&format!("select exists(select 1 from documents t where t.{col} = $1 and t.deleted_at is null and {0}) and exists(select 1 from documents t where t.{col} = $2 and t.deleted_at is null and {0})", refs::ISSUED)).bind(x).bind(y).fetch_one(&mut *tx.c).await?) };
    match r.key {
        "companies" => { let tax = |v: &Value| v["vat_number"].as_str().and_then(keystead_core::dedupe::tax); if let (Some(p), Some(q)) = (tax(a), tax(b)) && p != q && both(tx, "company_id").await? { out.push("Both have issued documents and different tax numbers, so for tax they are two clients. Correct the number that is wrong first.".into()); } }
        "projects" | "deals" => {
            let col = if r.key == "projects" { "project_id" } else { "deal_id" };
            let theirs: bool = sqlx::query_scalar(&format!("select exists(select 1 from documents t where t.{col} = $1 and t.deleted_at is null and {})", refs::ISSUED)).bind(y).fetch_one(&mut *tx.c).await?;
            if theirs && a["company_id"] != b["company_id"] { out.push(format!("They belong to different clients and {} has issued documents.", title(r, b))); }
            if r.key == "projects" && a["currency"] != b["currency"] && both(tx, col).await? { out.push("Both have issued documents, in different currencies.".into()); }
        }
        _ => {}
    }
    Ok(out)
}
async fn held(tx: &mut Tx) -> Result<Vec<Uuid>> { let cat = privacy::person::Catalog::load(tx).await?; Ok(privacy::keep::held(tx, &cat).await?.ids) }
fn uuid(v: &Value) -> Uuid { v.as_str().and_then(|s| s.parse().ok()).unwrap_or_default() }
fn title(r: &Resource, v: &Value) -> String { v[r.title].as_str().map(|s| format!("“{s}”")).unwrap_or_else(|| format!("This {}", r.singular)) }
fn s(n: i64) -> &'static str { if n == 1 { "" } else { "s" } }

/// Merges as the system on behalf of `me`, who was checked for what they may change. Nothing is final before the commit.
async fn carry_out(tx: &mut Tx, me: &Who, r: &'static Resource, a: &Value, b: &Value, changes: Map<String, Value>) -> Result<Done> {
    let (keep, gone) = (uuid(&a["id"]), uuid(&b["id"])); let mut warnings = notes(tx, r, a, b).await?; let mut moves = vec![];
    freeze(tx, r, a, b, &changes, &mut moves, &mut warnings).await?;
    let dismissed: Vec<(Uuid, Uuid)> = sqlx::query_as("select a, b from duplicate_pairs where dismissed_at is not null and (a = $1 or b = $1)").bind(gone).fetch_all(&mut *tx.c).await?;
    let places = refs::places(tx, r.key).await?; let mut m = refs::repoint(tx, &places, gone, keep).await?;
    let held = held(tx).await?; if m.ids.iter().any(|i| held.contains(i)) { return Err(Error::Conflict(format!("Something that belongs to {} is under a legal hold and has to stay as it is.", title(r, b)))); }
    // Work, time and one's own lists follow along; what others are responsible for needs their rights.
    if !me.manages() { for t in m.counts.keys() { if let Some(x) = registry::get(t) && matches!(x.module, Module::Finance | Module::Projects | Module::Agreements | Module::Resourcing | Module::Crm) && !me.can(x.module, Access::Write) { return Err(Error::Forbidden(format!("This also changes {}, which you can't edit. Ask a manager to merge these.", x.label.to_lowercase()))); } } }
    tidy(tx, r, b, keep, gone, &mut m).await?; moves.append(&mut m.moves);
    // “Not the same as X” holds for the kept record too.
    for (p, q) in dismissed { let other = if p == gone { q } else { p }; if other != keep { sqlx::query("insert into duplicate_pairs (object_type, a, b, score, level, dismissed_at, dismissed_by) select $1, least($2, $3), greatest($2, $3), score, level, dismissed_at, dismissed_by from duplicate_pairs where a = $4 and b = $5 on conflict (org_id, a, b) do update set dismissed_at = excluded.dismissed_at, dismissed_by = excluded.dismissed_by").bind(r.key).bind(keep).bind(other).bind(p).bind(q).execute(&mut *tx.c).await?; } }
    sqlx::query(&format!("update {} set deleted_at = now() where id = $1", r.key)).bind(gone).execute(&mut *tx.c).await?;
    let row = if changes.is_empty() { crud::fetch(tx, r, keep).await? } else { crud::update(tx, r, keep, changes.clone().into()).await? };
    let before: Map<String, Value> = changes.keys().map(|k| (k.clone(), if k == "custom" { let had = changes[k].as_object().into_iter().flatten().map(|(c, _)| (c.clone(), a["custom"][c.as_str()].clone())).collect::<Map<_, _>>(); json!([had, changes[k]]) } else { json!([a[k.as_str()], row[k.as_str()]]) })).collect();
    let id: Uuid = sqlx::query_scalar("insert into merges (object_type, from_id, into_id, title, moves, before) values ($1,$2,$3,$4,$5,$6) returning id").bind(r.key).bind(gone).bind(keep).bind(b[r.title].as_str()).bind(json!(moves)).bind(json!(before)).fetch_one(&mut *tx.c).await?;
    let moved: Vec<Value> = m.counts.iter().map(|(t, n)| json!({"table": t, "label": label(t), "count": n.len()})).collect();
    events::emit(tx, Ev { verb: "merged", object_type: r.singular, object_id: keep, board_id: None, title: row[r.title].as_str(), data: json!({"merge_id": id, "from": {"id": gone, "title": b[r.title]}, "before": crud::public(r, b.clone()), "moved": moved}) }).await?;
    Ok(Done { row, moved, warnings, id })
}
fn label(t: &str) -> String { registry::get(t).map(|r| r.label.to_string()).or_else(|| privacy::map::MAP.iter().find(|m| m.name == t).map(|m| m.label.to_string())).unwrap_or_else(|| t.replace('_', " ")) }

/// Issued documents keep the client they were made out to, whatever happens to the record.
async fn freeze(tx: &mut Tx, r: &Resource, a: &Value, b: &Value, changes: &Map<String, Value>, moves: &mut Vec<Value>, warnings: &mut Vec<String>) -> Result<()> {
    let (col, set, watch): (&str, &str, &[&str]) = match r.key {
        "companies" => ("company_id", "kept_company", &["name", "address", "vat_number", "reg_number", "email", "phone"]),
        "contacts" => ("contact_id", "kept_contact", &["first_name", "last_name"]), _ => return Ok(()),
    };
    let mut n = 0;
    for (v, always) in [(b, true), (a, false)] {
        if !always && !watch.iter().any(|f| changes.contains_key(*f)) { continue; }
        let kept = if r.key == "contacts" { v["name"].clone() } else { json!(watch.iter().map(|f| (f.to_string(), v[*f].clone())).collect::<Map<_, _>>()) }; if kept.is_null() { continue; }
        let ids: Vec<Value> = sqlx::query_scalar(&format!("update documents t set {set} = $2{} where t.{col} = $1 and t.{set} is null and {} returning jsonb_build_array(t.id)", if r.key == "contacts" { " #>> '{}'" } else { "" }, refs::ISSUED)).bind(uuid(&v["id"])).bind(&kept).fetch_all(&mut *tx.c).await?;
        if !ids.is_empty() { n += ids.len() as i64; moves.push(json!({"t": "documents", "c": set, "key": ["id"], "k": ids, "b": null, "a": kept})); }
    }
    if n > 0 && r.key == "companies" { warnings.push(format!("{n} issued document{} keep{} the client details {} sent with.", s(n), if n == 1 { "s" } else { "" }, if n == 1 { "it was" } else { "they were" })); }
    Ok(())
}
/// What people should know before they agree.
async fn notes(tx: &mut Tx, r: &Resource, a: &Value, b: &Value) -> Result<Vec<String>> {
    let (keep, gone) = (uuid(&a["id"]), uuid(&b["id"])); let mut out = vec![];
    let one = async |tx: &mut Tx, q: &str| -> Result<i64> { Ok(sqlx::query_scalar(q).bind(keep).bind(gone).fetch_one(&mut *tx.c).await?) };
    if r.key == "companies" {
        let n = one(tx, "select count(distinct user_id) from portal_people where company_id in ($1, $2) and exists (select 1 from projects where company_id = case portal_people.company_id when $1 then $2 else $1 end and portal is not null and deleted_at is null)").await?;
        if n > 0 { out.push(format!("{n} client login{} will see the shared projects of both.", s(n))); }
        if one(tx, "select count(distinct company_id) from rate_cards where company_id in ($1, $2) and deleted_at is null").await? == 2 { out.push("Both have their own rate card. Check which one should apply.".into()); }
    }
    if matches!(r.key, "companies" | "projects") {
        let c = if r.key == "companies" { "reach_companies" } else { "reach_projects" };
        let n = one(tx, &format!("select count(*) from memberships where org_id = cur_org() and active and ($1 = any({c})) <> ($2 = any({c}))")).await?;
        if n > 0 { out.push(format!("{n} {} who may see only one of them will see everything of both.", if n == 1 { "person" } else { "people" })); }
    }
    if r.key == "projects" && !a["board_id"].is_null() && !b["board_id"].is_null() { out.push(format!("The board of {} stays but is no longer tied to a project.", title(r, b))); }
    if r.key == "contacts" && !a["company_id"].is_null() && !b["company_id"].is_null() && a["company_id"] != b["company_id"] { out.push("They are listed at different companies.".into()); }
    Ok(out)
}
/// Things that make sense for two records but not for one.
async fn tidy(tx: &mut Tx, r: &Resource, b: &Value, keep: Uuid, gone: Uuid, m: &mut refs::Moved) -> Result<()> {
    let dropped: Vec<Value> = sqlx::query_scalar("delete from links t where from_id = $1 and to_id = $1 returning to_jsonb(t)").bind(keep).fetch_all(&mut *tx.c).await?; m.moves.extend(dropped.into_iter().map(|v| json!({"t": "links", "gone": v})));
    match r.key {
        "projects" => { let v: Vec<Value> = sqlx::query_scalar("delete from project_members t where project_id = $1 and id = any($2) and exists (select 1 from project_members o where o.project_id = $1 and o.user_id = t.user_id and o.deleted_at is null and o.id <> all($2)) returning to_jsonb(t)").bind(keep).bind(&m.ids).fetch_all(&mut *tx.c).await?;
            // They are put back by moving them, so the row must name the merged project again after an undo.
            m.moves.extend(v.into_iter().map(|v| json!({"t": "project_members", "gone": v}))); }
        "companies" => {
            // The kept record can end up above itself: then it takes the merged one's place in the tree.
            for next in [b["parent_id"].as_str().and_then(|s| s.parse::<Uuid>().ok()).filter(|p| *p != keep && *p != gone), None] {
                let was: Option<Uuid> = sqlx::query_scalar("with recursive up as (select parent_id as id, 1 as n from companies where id = $1 union all select c.parent_id, n + 1 from up join companies c on c.id = up.id where n < 100) select (select parent_id from companies where id = $1) where exists (select 1 from up where id = $1)").bind(keep).fetch_optional(&mut *tx.c).await?.flatten();
                let Some(was) = was else { break };
                sqlx::query("update companies set parent_id = $2 where id = $1").bind(keep).bind(next).execute(&mut *tx.c).await?;
                m.moves.push(json!({"t": "companies", "c": "parent_id", "key": ["id"], "k": [[keep]], "b": was, "a": next}));
            }
        }
        _ => {}
    }
    Ok(())
}

/// Checks the request, merges and reports. `Err` leaves the transaction to be dropped.
async fn merge(tx: &mut Tx, ask: &Ask, preview: bool) -> Result<Value> {
    let r = resource(&ask.resource)?; tx.who.need(r.module, Access::Write)?;
    if ask.keep == ask.remove { return field("remove", "Choose two different records"); }
    sqlx::query(&format!("select 1 from {} where id = any($1) order by id for update", r.key)).bind([ask.keep, ask.remove]).execute(&mut *tx.c).await?;
    for id in [ask.keep, ask.remove] { crud::fetch(tx, r, id).await?; }
    let mut given = ask.values.clone(); crud::validate(tx, r, &mut given, false).await?;
    let places = refs::places(tx, r.key).await?;
    let seen = if tx.who.limited() { Some(refs::count(tx, &places, ask.remove).await?) } else { None };
    let me = raise(tx).await?; let out = async {
        if let Some(n) = seen && refs::count(tx, &places, ask.remove).await? != n { return Err(Error::Forbidden("This record is used in places you can't see. Ask a manager to merge these.".into())); }
        let (a, b) = (crud::fetch(tx, r, ask.keep).await?, crud::fetch(tx, r, ask.remove).await?);
        let mut changes = suggest(r, &a, &b);
        for (k, v) in given { if k == "custom" { let c = changes.entry("custom").or_insert_with(|| json!({})); if let (Some(c), Some(v)) = (c.as_object_mut(), v.as_object()) { c.extend(v.clone()); } } else { changes.insert(k, v); } }
        // Only what differs from the kept record is a change.
        if let Some(c) = changes.get_mut("custom").and_then(Value::as_object_mut) { c.retain(|k, v| a["custom"][k.as_str()] != *v); }
        changes.retain(|k, v| if k == "custom" { v.as_object().is_some_and(|m| !m.is_empty()) } else { a[k.as_str()] != *v });
        let mut stop = blockers(tx, r, &a, &b).await?; if !preview && let Some(m) = stop.pop() { return Err(Error::Conflict(m)); }
        let fields = side_by_side(&me, r, &a, &b, &changes);
        let brief = |v: &Value| json!({"id": v["id"], "title": v[r.title], "url": url(r, uuid(&v["id"])), "created_at": v["created_at"]});
        let mut out = json!({"resource": r.key, "keep": brief(&a), "remove": brief(&b), "fields": fields, "undo_days": UNDO_DAYS});
        let done = if stop.is_empty() { match carry_out(tx, &me, r, &a, &b, changes).await { Ok(d) => Some(d), Err(e) if preview && e.parts().0.is_client_error() => { stop.push(e.parts().2); None } Err(e) => return Err(e) } } else { None };
        if let Some(d) = &done { out["moved"] = json!(d.moved); out["warnings"] = json!(d.warnings); if !preview { out["merge_id"] = json!(d.id); out["undo_until"] = json!(Utc::now() + chrono::Duration::days(UNDO_DAYS)); out["keep"] = brief(&d.row); out["record"] = d.row.clone(); } }
        else { out["moved"] = json!([]); out["warnings"] = json!([]); }
        out["blockers"] = json!(stop); Ok(out)
    }.await;
    let mut out = lower(tx, me, out).await?;
    // Read as the person who asked, without what they may not see.
    if !preview { out["record"] = crud::fetch(tx, r, ask.keep).await?; }
    Ok(out)
}
pub async fn preview_h(ctx: Ctx, Json(b): Json<Ask>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let v = merge(&mut tx, &b, true).await; tx.c.rollback().await?; Ok(Json(v?)) }
pub async fn merge_h(ctx: Ctx, Json(b): Json<Ask>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let v = merge(&mut tx, &b, false).await?; tx.commit().await?; super::scan::soon(&ctx.app, ctx.who.org); Ok(Json(v)) }

#[derive(Deserialize)] pub struct Certain { resource: String, #[serde(default)] limit: Option<usize> }
/// Merges pairs that are certain, best first, each on its own. Whatever is refused stays in the list with the reason.
pub async fn certain_h(ctx: Ctx, Json(q): Json<Certain>) -> Result<Json<Value>> {
    let r = resource(&q.resource)?; ctx.who.need(r.module, Access::Write)?;
    let mut tx = ctx.tx().await?;
    let pairs: Vec<(Uuid, Uuid)> = sqlx::query_as("select a, b from duplicate_pairs where object_type = $1 and level = 'certain' and dismissed_at is null order by score desc, id").bind(r.key).fetch_all(&mut *tx.c).await?;
    let rs = rules(&mut tx, r).await?; drop(tx);
    let limit = q.limit.unwrap_or(100).clamp(1, 200); let (mut merged, mut refused) = (vec![], vec![]); let mut now: HashMap<Uuid, Uuid> = HashMap::new(); let mut left = 0;
    for (a, b) in pairs {
        if merged.len() + refused.len() >= limit { left += 1; continue; }
        let end = |mut id: Uuid| { while let Some(n) = now.get(&id) { id = *n; } id }; let (a, b) = (end(a), end(b)); if a == b { continue; }
        let mut tx = ctx.tx().await?;
        let (x, y) = match (crud::fetch(&mut tx, r, a).await, crud::fetch(&mut tx, r, b).await) { (Ok(x), Ok(y)) => (x, y), _ => continue };
        // Three alike in a row needn't be one: the first merge may have brought in a value that speaks against the next.
        let l = lens(r, &rs); let me = raise(&mut tx).await?; let recs = l.load(&mut tx, &[a, b]).await; let recs = lower(&mut tx, me, recs).await?;
        if !matches!((recs.get(&a), recs.get(&b)), (Some(p), Some(q)) if l.compare(&p.print, &q.print).is_some_and(|m| m.level == Level::Certain)) { continue; }
        let filled = |v: &Value| r.fields.iter().filter(|f| !blank(&v[f.name])).count();
        // The fuller record stays, or the older of two equally full ones.
        let first = (filled(&x), std::cmp::Reverse(x["created_at"].as_str())) >= (filled(&y), std::cmp::Reverse(y["created_at"].as_str())); let (keep, remove, name) = if first { (a, b, &y) } else { (b, a, &x) };
        match merge(&mut tx, &Ask { resource: q.resource.clone(), keep, remove, values: Map::new() }, false).await {
            Ok(v) => { tx.commit().await?; now.insert(remove, keep); merged.push(json!({"merge_id": v["merge_id"], "keep": v["keep"], "remove": v["remove"]})); }
            Err(e) if e.parts().0.is_client_error() => refused.push(json!({"id": remove, "title": name[r.title], "keep": keep, "message": e.parts().2})),
            Err(e) => return Err(e),
        }
    }
    super::scan::soon(&ctx.app, ctx.who.org);
    Ok(Json(json!({"merged": merged, "refused": refused, "left": left})))
}

#[derive(Deserialize)] pub struct ListQ { resource: Option<String>, id: Option<Uuid>, limit: Option<i64>, offset: Option<i64> }
pub async fn list_h(ctx: Ctx, Query(q): Query<ListQ>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; if let Some(r) = &q.resource { crud::may_read(&tx.who, resource(r)?)?; }
    let mine: Vec<&str> = keystead_core::dedupe::TYPES.iter().map(|t| t.0).filter(|k| q.resource.as_deref().is_none_or(|o| o == *k) && resource(k).is_ok_and(|r| crud::may_read(&tx.who, r).is_ok())).collect();
    let rows: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', m.id, 'resource', m.object_type, 'from_id', m.from_id, 'into_id', m.into_id, 'title', m.title, 'created_at', m.created_at, 'by', u.name, 'undone_at', m.undone_at, 'undo_until', case when m.undone_at is null and m.created_at > now() - interval '30 days' then m.created_at + interval '30 days' end) from merges m left join users u on u.id = m.created_by
        where m.object_type = any($1) and ($2::uuid is null or $2 in (m.from_id, m.into_id)) order by m.created_at desc, m.id limit $3 offset $4").bind(mine).bind(q.id).bind(q.limit.unwrap_or(50).clamp(1, 200)).bind(q.offset.unwrap_or(0).max(0)).fetch_all(&mut *tx.c).await?;
    let mut out = vec![];
    for mut m in rows { let r = resource(m["resource"].as_str().unwrap_or_default())?; let now: Uuid = sqlx::query_scalar("select coalesce(merged_into($1), $1)").bind(uuid(&m["into_id"])).fetch_one(&mut *tx.c).await?;
        // Someone who can't see the kept record learns nothing about what went into it.
        if let Ok(v) = crud::fetch(&mut tx, r, now).await { m["into"] = json!({"id": now, "title": v[r.title], "url": url(r, now)}); m["can_undo"] = (tx.who.can(r.module, Access::Write) && !m["undo_until"].is_null()).into(); out.push(m); } }
    Ok(Json(json!({"data": out})))
}

/// Makes two records of one again. Whatever happened to the kept record since stays with it.
pub async fn undo_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    type Row = (String, Uuid, Uuid, Value, Value, DateTime<Utc>, Option<DateTime<Utc>>, Option<Uuid>);
    let row: Option<Row> = sqlx::query_as("select object_type, from_id, into_id, moves, before, created_at, undone_at, created_by from merges where id = $1 for update").bind(id).fetch_optional(&mut *tx.c).await?;
    let (key, from, into, moves, before, at, undone, by) = row.ok_or_else(|| not_found("Merge"))?;
    let r = resource(&key)?; tx.who.need(r.module, Access::Write)?;
    if undone.is_some() { return Err(Error::Conflict("This merge was already undone".into())); }
    let live = crud::fetch(&mut tx, r, into).await;
    if matches!(live, Err(Error::NotFound(_))) { return Err(if sqlx::query_scalar::<_, bool>("select exists(select 1 from merges where from_id = $1 and undone_at is null)").bind(into).fetch_one(&mut *tx.c).await? { Error::Conflict("The kept record was merged into another one since. Undo that merge first.".into()) } else { not_found("Merge") }); } let now = live?;
    if at < Utc::now() - chrono::Duration::days(UNDO_DAYS) { return Err(Error::Conflict(format!("This merge is more than {UNDO_DAYS} days old and can't be undone any more."))); }
    // Undoing touches the same places the merge did, so it takes the rights the merge took.
    if !tx.who.manages() && by != tx.who.user { return Err(Error::Forbidden("Only the person who merged these or a manager can undo it".into())); }
    let me = raise(&mut tx).await?; let out = async {
        let held = held(&mut tx).await?; if held.contains(&into) || held.contains(&from) { return Err(Error::Conflict("This record is under a legal hold and has to stay as it is.".into())); }
        if !sqlx::query_scalar::<_, bool>(&format!("select exists(select 1 from {} where id = $1)", r.key)).bind(from).fetch_one(&mut *tx.c).await? { return Err(Error::Conflict("The merged record was deleted for good, so this can't be undone.".into())); }
        // Values the merge wrote and nobody changed since go back.
        let mut back = Map::new();
        for (k, v) in before.as_object().into_iter().flatten() {
            if k == "custom" { let c: Map<String, Value> = v[1].as_object().into_iter().flatten().filter(|(f, x)| now["custom"][f.as_str()] == **x).map(|(f, _)| (f.clone(), v[0][f.as_str()].clone())).collect(); if !c.is_empty() { back.insert("custom".into(), c.into()); } }
            else if now[k.as_str()] == v[1] { back.insert(k.clone(), v[0].clone()); }
        }
        if !back.is_empty() { crud::update(&mut tx, r, into, back.into()).await?; }
        sqlx::query("update merges set undone_at = now(), undone_by = cur_user() where id = $1").bind(id).execute(&mut *tx.c).await?;
        sqlx::query(&format!("update {} set deleted_at = null where id = $1", r.key)).bind(from).execute(&mut *tx.c).await?;
        let left = refs::revert(&mut tx, moves.as_array().map_or(&[], Vec::as_slice), from, into, at).await?;
        super::scan::key(&mut tx, r, &[from]).await?;
        let row = crud::fetch(&mut tx, r, from).await?;
        events::emit(&mut tx, Ev { verb: "unmerged", object_type: r.singular, object_id: from, board_id: None, title: row[r.title].as_str(), data: json!({"merge_id": id, "from": {"id": into, "title": now[r.title]}, "left": left}) }).await?;
        Ok(left)
    }.await;
    let left = lower(&mut tx, me, out).await?; tx.commit().await?; super::scan::soon(&ctx.app, ctx.who.org);
    Ok(Json(json!({"id": id, "restored": from, "kept": into, "left": left, "note": if left > 0 { format!("{left} place{} changed since the merge and stay{} with the kept record.", s(left), if left == 1 { "s" } else { "" }) } else { String::new() }})))
}
