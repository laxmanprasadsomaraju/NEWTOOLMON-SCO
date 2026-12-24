//! Records that describe the same thing: finding them ([`keystead_core::dedupe`] decides, [`scan`] looks), warning about
//! them on the way in, and [`merge`]-ing them without losing anything that points at them.
pub mod merge; pub mod refs; pub mod scan;

use crate::{crud, ctx::{App, Ctx, Tx, Who}, error::{Error, Result, field, not_found}};
use axum::{Json, Router, extract::{Path, Query}, http::StatusCode, routing::{get, post, put}};
use keystead_core::{caps::Access, dedupe::{self, How, Level, Match, Print, Rule}, registry::{self, Kind, REGISTRY, Resource}};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::QueryBuilder;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new()
        .route("/duplicates", get(list_h)).route("/duplicates/summary", get(summary_h)).route("/duplicates/scan", post(scan_h)).route("/duplicates/check", post(check_h))
        .route("/duplicates/rules", get(rules_h)).route("/duplicates/rules/{resource}", put(set_rules_h))
        .route("/duplicates/{id}/dismiss", post(dismiss_h)).route("/duplicates/{id}/reopen", post(reopen_h))
        .route("/duplicates/merge-preview", post(merge::preview_h)).route("/duplicates/merge", post(merge::merge_h)).route("/duplicates/merge-certain", post(merge::certain_h))
        .route("/duplicates/merges", get(merge::list_h)).route("/duplicates/merges/{id}/undo", post(merge::undo_h))
}

/// A record type duplicates can be looked for in.
pub fn resource(key: &str) -> Result<&'static Resource> {
    match registry::get(key).filter(|r| dedupe::kind(r.key).is_some()) { Some(r) => Ok(r), None => field("resource", "Duplicates can be found among companies, contacts, products, deals and projects") }
}
pub fn covers(key: &str) -> bool { dedupe::kind(key).is_some() }

// ── who asks ──
/// Comparing needs records the caller may not see: whatever comes out is filtered before it is shown.
/// Pair with [`lower`], also when the work in between failed.
pub(crate) async fn raise(tx: &mut Tx) -> Result<Who> { let who = Who { system: true, reach: Default::default(), ..tx.who.clone() }; crate::platform::become_who(tx, who).await }
pub(crate) async fn lower<T>(tx: &mut Tx, me: Who, out: Result<T>) -> Result<T> { let back = me.enter(&mut tx.c).await; tx.who = me; if out.is_ok() { back?; } out }

// ── rules ──
#[derive(Debug, Clone, Serialize)]
pub struct Rules { pub enabled: bool, pub on_create: String, pub fields: Vec<Rule> }
pub async fn rules(tx: &mut Tx, r: &Resource) -> Result<Rules> {
    let row: Option<(bool, String, Value)> = sqlx::query_as("select enabled, on_create, fields from duplicate_rules where org_id = cur_org() and object_type = $1").bind(r.key).fetch_optional(&mut *tx.c).await?;
    Ok(match row { Some((enabled, on_create, f)) => Rules { enabled, on_create, fields: serde_json::from_value(f).map_err(anyhow::Error::from)? }, None => Rules { enabled: true, on_create: "warn".into(), fields: dedupe::defaults(r.key) } })
}
async fn rules_h(ctx: Ctx) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let mut out = vec![];
    for (key, _, _) in dedupe::TYPES {
        let r = resource(key)?; if crud::may_read(&tx.who, r).is_err() { continue; }
        let custom: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('field', 'custom.' || key, 'label', name, 'how', case type when 'email' then 'email' when 'phone' then 'phone' when 'url' then 'domain' when 'link' then 'domain' else 'code' end) from custom_fields where resource = $1 and deleted_at is null and type in ('text', 'number', 'email', 'phone', 'url', 'link') order by position, name").bind(key).fetch_all(&mut *tx.c).await?;
        let mut v = json!(rules(&mut tx, r).await?); v["resource"] = r.key.into(); v["label"] = r.label.into(); v["defaults"] = json!(dedupe::defaults(key)); v["custom_fields"] = json!(custom); out.push(v);
    }
    Ok(Json(json!({"data": out, "can_edit": tx.who.admin().is_ok()})))
}
#[derive(Deserialize)] struct SetRules { enabled: Option<bool>, on_create: Option<String>, fields: Option<Vec<Rule>>, /** Back to what we start with. */ #[serde(default)] reset: bool }
async fn set_rules_h(ctx: Ctx, Path(key): Path<String>, Json(b): Json<SetRules>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.admin()?; let r = resource(&key)?;
    let old = rules(&mut tx, r).await?; let (on, was) = (old.enabled, old.fields.clone()); let before = (on, &was);
    if b.reset { sqlx::query("delete from duplicate_rules where org_id = cur_org() and object_type = $1").bind(r.key).execute(&mut *tx.c).await?; }
    else {
        let new = Rules { enabled: b.enabled.unwrap_or(old.enabled), on_create: b.on_create.unwrap_or(old.on_create), fields: b.fields.unwrap_or(old.fields) };
        if !["warn", "block", "off"].contains(&new.on_create.as_str()) { return field("on_create", "Choose warn, block or off"); }
        if new.fields.len() > 30 { return field("fields", "Use at most 30 fields"); }
        let mut seen = HashSet::new();
        for f in &new.fields {
            if !seen.insert(&f.field) { return field("fields", format!("`{}` is listed twice", f.field)); }
            let known = match f.field.strip_prefix("custom.") {
                Some(k) => sqlx::query_scalar("select exists(select 1 from custom_fields where resource = $1 and key = $2 and deleted_at is null)").bind(r.key).bind(k).fetch_one(&mut *tx.c).await?,
                None => r.field(&f.field).is_some_and(|x| match x.kind { Kind::Text => true, Kind::Ref(to) => f.how == How::Same && registry::title_of(to).is_some_and(|t| t != "id"), _ => false }),
            };
            if !known { return field("fields", format!("`{}` can't be compared", f.field)); }
            if f.strong && matches!(f.how, How::Name | How::Same) { return field("fields", format!("`{}` can't identify a record by itself", f.field)); }
        }
        if new.enabled && !new.fields.iter().any(|f| f.on && f.how != How::Same) { return field("fields", "Switch at least one field on, or switch the check off"); }
        sqlx::query("insert into duplicate_rules (object_type, enabled, on_create, fields) values ($1,$2,$3,$4) on conflict (org_id, object_type) do update set enabled = excluded.enabled, on_create = excluded.on_create, fields = excluded.fields, updated_at = now(), updated_by = cur_user()")
            .bind(r.key).bind(new.enabled).bind(&new.on_create).bind(json!(new.fields)).execute(&mut *tx.c).await?;
    }
    // Keys follow from the rules, so every record is looked at again.
    let new = rules(&mut tx, r).await?; if (new.enabled, &new.fields) != before { scan::reset(&mut tx, r).await?; }
    tx.commit().await?; scan::soon(&ctx.app, ctx.who.org);
    Ok(Json(json!(new)))
}

// ── finding ──
/// What a record is compared by: rule fields as text, links by the name they lead to.
pub type Facts = HashMap<String, String>;
#[derive(Clone)] pub struct Rec { pub title: String, pub print: Print, pub facts: Facts }
#[derive(Debug, Clone)] pub struct Hit { pub id: Uuid, pub title: String, pub found: Match }

/// The two parts of a rule set that comparing needs.
pub struct Lens<'a> { pub r: &'static Resource, pub kind: dedupe::Kind, pub fields: &'a [Rule] }
pub fn lens<'a>(r: &'static Resource, rules: &'a Rules) -> Lens<'a> { Lens { r, kind: dedupe::kind(r.key).expect("checked by `resource`"), fields: &rules.fields } }
impl Lens<'_> {
    pub fn print(&self, f: &Facts) -> Print { dedupe::print(self.kind, self.fields, |k| f.get(k).cloned()) }
    pub fn compare(&self, a: &Print, b: &Print) -> Option<Match> { dedupe::compare(self.kind, self.fields, a, b) }
    /// Hashed keys, each with how many records may share it before it says nothing.
    pub fn keys(&self, p: &Print) -> Vec<(i64, usize)> {
        dedupe::keys(self.fields, p).into_iter().map(|k| { let h = Sha256::digest(k.as_bytes()); (i64::from_be_bytes(h[..8].try_into().expect("8 bytes")), if k.starts_with("t:") || k.starts_with("p:") { 60 } else { 200 }) }).collect()
    }
    /// SQL for one object holding every rule field of `t`. Names were checked against the registry.
    fn select(&self) -> String {
        let parts: Vec<String> = self.fields.iter().map(|f| f.field.as_str()).chain(["email"]).filter_map(|f| {
            if let Some(k) = f.strip_prefix("custom.") { return k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_').then(|| format!("'{f}', t.custom->>'{k}'")); }
            Some(match self.r.field(f)?.kind { Kind::Ref(to) => format!("'{f}', (select x.{}::text from {to} x where x.id = t.{f})", registry::title_of(to)?), _ => format!("'{f}', t.{f}::text") })
        }).collect();
        format!("jsonb_strip_nulls(jsonb_build_object({}))", parts.join(", "))
    }
    pub async fn load(&self, tx: &mut Tx, ids: &[Uuid]) -> Result<HashMap<Uuid, Rec>> {
        if ids.is_empty() { return Ok(HashMap::new()); }
        let rows: Vec<(Uuid, Option<String>, Value)> = sqlx::query_as(&format!("select t.id, t.{}::text, {} from {} t where t.deleted_at is null and t.id = any($1)", self.r.title, self.select(), self.r.key)).bind(ids).fetch_all(&mut *tx.c).await?;
        Ok(rows.into_iter().map(|(id, title, v)| { let facts: Facts = v.as_object().into_iter().flatten().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect(); (id, Rec { title: title.unwrap_or_default(), print: self.print(&facts), facts }) }).collect())
    }
    /// The records most like each of these, best first. `me` is left out. Call as the system: see [`raise`].
    pub async fn find(&self, tx: &mut Tx, prints: &[(Option<Uuid>, Print)], cache: &mut HashMap<Uuid, Rec>) -> Result<Vec<Vec<Hit>>> {
        let keys: Vec<Vec<(i64, usize)>> = prints.iter().map(|p| self.keys(&p.1)).collect();
        let mut caps: HashMap<i64, usize> = HashMap::new(); for (k, c) in keys.iter().flatten() { caps.insert(*k, *c); }
        let (ks, cs): (Vec<i64>, Vec<i64>) = caps.iter().map(|(k, c)| (*k, *c as i64 + 1)).unzip();
        let rows: Vec<(i64, Vec<Uuid>)> = sqlx::query_as("select q.k, array(select d.object_id from duplicate_keys d where d.org_id = cur_org() and d.object_type = $1 and d.key = q.k limit q.c) from unnest($2::bigint[], $3::bigint[]) q(k, c)").bind(self.r.key).bind(&ks).bind(&cs).fetch_all(&mut *tx.c).await?;
        let by: HashMap<i64, Vec<Uuid>> = rows.into_iter().filter(|(k, v)| !v.is_empty() && v.len() <= caps[k]).collect();
        let near: Vec<HashSet<Uuid>> = keys.iter().zip(prints).map(|(ks, p)| ks.iter().filter_map(|k| by.get(&k.0)).flatten().copied().filter(|id| Some(*id) != p.0).collect()).collect();
        let missing: Vec<Uuid> = near.iter().flatten().collect::<HashSet<_>>().into_iter().filter(|id| !cache.contains_key(id)).copied().collect();
        for part in missing.chunks(5000) { cache.extend(self.load(tx, part).await?); }
        Ok(near.iter().zip(prints).map(|(ids, (_, p))| {
            let mut hits: Vec<Hit> = ids.iter().filter_map(|id| { let x = cache.get(id)?; Some(Hit { id: *id, title: x.title.clone(), found: self.compare(p, &x.print)? }) }).collect();
            hits.sort_by(|a, b| b.found.score.cmp(&a.found.score).then(a.id.cmp(&b.id))); hits.truncate(20); hits
        }).collect())
    }
}

/// Rule fields of a record that isn't saved yet.
pub async fn facts(tx: &mut Tx, r: &Resource, rules: &Rules, body: &Map<String, Value>) -> Result<Facts> {
    let mut out = Facts::new();
    let plain = |v: &Value| match v { Value::String(s) => Some(s.clone()), Value::Number(n) => Some(n.to_string()), _ => None };
    for f in rules.fields.iter().map(|f| f.field.as_str()).chain(["email"]) {
        let v = match f.strip_prefix("custom.") { Some(k) => body.get("custom").and_then(|c| c.get(k)).and_then(plain), None => body.get(f).and_then(plain) };
        let v = match (v, r.field(f).map(|x| &x.kind)) {
            (Some(id), Some(Kind::Ref(to))) => match (id.parse::<Uuid>(), registry::title_of(to)) { (Ok(id), Some(t)) => sqlx::query_scalar::<_, Option<String>>(&format!("select {t}::text from {to} where id = $1")).bind(id).fetch_optional(&mut *tx.c).await?.flatten(), _ => None },
            (None, _) if (r.key, f) == ("contacts", "name") => Some([body.get("first_name"), body.get("last_name")].into_iter().flatten().filter_map(plain).collect::<Vec<_>>().join(" ")).filter(|s| !s.trim().is_empty()),
            (v, _) => v,
        };
        if let Some(v) = v { out.insert(f.into(), v); }
    }
    Ok(out)
}
/// Existing records like this one, best first, whoever may see them.
pub async fn like(tx: &mut Tx, r: &'static Resource, rules: &Rules, facts: &Facts, me: Option<Uuid>) -> Result<Vec<Hit>> {
    let l = lens(r, rules); let who = raise(tx).await?; let p = l.print(facts);
    let out = l.find(tx, &[(me, p)], &mut HashMap::new()).await; Ok(lower(tx, who, out).await?.pop().unwrap_or_default())
}

// ── on the way in ──
/// Refuses a new record whose email address, tax number or the like is already in use, where the organisation wants that.
pub async fn before_write(tx: &mut Tx, r: &Resource, body: &Map<String, Value>, old: Option<&Value>) -> Result<()> {
    if old.is_some() || !covers(r.key) { return Ok(()); }
    let r = resource(r.key)?; let rs = rules(tx, r).await?;
    if !rs.enabled || rs.on_create != "block" { return Ok(()); }
    // Two people adding the same client at once: the second waits and then sees the first.
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('duplicates:' || cur_org()::text || $1, 0))").bind(r.key).execute(&mut *tx.c).await?;
    let f = facts(tx, r, &rs, body).await?;
    if let Some(h) = like(tx, r, &rs, &f, None).await?.into_iter().find(|h| !h.found.exact.is_empty()) {
        let what = h.found.reasons.iter().find(|x| x.field == h.found.exact[0]).map(|x| x.text.to_lowercase()).unwrap_or_default();
        let seen = crud::fetch(tx, r, h.id).await.is_ok();
        return Err(Error::Conflict(if seen { format!("“{}” already exists with the {what}. Open that one instead.", h.title) } else { format!("There is already a {} with the {what}, but you can't see it. Ask a manager.", r.singular) }));
    }
    Ok(())
}
/// Keeps the keys of a record current, so the next one like it is noticed at once.
pub async fn after_write(tx: &mut Tx, r: &Resource, id: Uuid) -> Result<()> { if covers(r.key) { let r = resource(r.key)?; scan::key(tx, r, &[id]).await?; } Ok(()) }

#[derive(Deserialize)] struct Check { resource: String, data: Map<String, Value>, #[serde(default)] id: Option<Uuid> }
async fn check_h(ctx: Ctx, Json(b): Json<Check>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let r = resource(&b.resource)?; crud::may_read(&tx.who, r)?;
    let rs = rules(&mut tx, r).await?; let mut out = vec![];
    if rs.enabled && rs.on_create != "off" {
        let f = facts(&mut tx, r, &rs, &b.data).await?;
        for h in like(&mut tx, r, &rs, &f, b.id).await? { if out.len() < 5 && let Some(v) = brief(&mut tx, r, &h).await? { out.push(v); } }
    }
    let blocked = rs.on_create == "block" && out.iter().any(|m| m["exact"].as_array().is_some_and(|e| !e.is_empty()));
    Ok(Json(json!({"matches": out, "on_create": rs.on_create, "blocked": blocked})))
}
/// A hit as the caller may see it; `None` if they may not.
pub async fn brief(tx: &mut Tx, r: &'static Resource, h: &Hit) -> Result<Option<Value>> {
    let row = match crud::fetch(tx, r, h.id).await { Ok(v) => v, Err(Error::NotFound(_) | Error::Forbidden(_)) => return Ok(None), Err(e) => return Err(e) };
    Ok(Some(json!({"id": h.id, "title": h.title, "url": url(r, h.id), "score": h.found.score, "level": h.found.level, "exact": h.found.exact, "reasons": h.found.reasons, "details": details(r, &row)})))
}
pub fn url(r: &Resource, id: Uuid) -> String { match r.key { "contacts" => format!("/contacts?contact={id}"), "deals" => format!("/deals?deal={id}"), _ => crate::platform::path_of(r.singular, id, None) } }
/// The few values that tell two records apart at a glance.
fn details(r: &Resource, row: &Value) -> Vec<Value> {
    ["email", "phone", "website", "vat_number", "code", "company_id", "position", "value", "status", "kind"].iter().filter_map(|f| { let k = &r.field(f)?.kind; let v = if matches!(k, Kind::Ref(_)) { &row["_labels"][*f] } else { &row[*f] }; let s = match v { Value::String(s) if !s.is_empty() => s.clone(), Value::Number(n) => n.to_string(), _ => return None }; Some(json!({"field": f, "text": s})) }).take(5).collect()
}

// ── the list ──
#[derive(Deserialize)] struct ListQ { resource: Option<String>, level: Option<Level>, status: Option<String>, id: Option<Uuid>, limit: Option<i64>, offset: Option<i64> }
/// Pairs both sides of which the caller may see.
fn visible<'a>(q: &mut QueryBuilder<'a, sqlx::Postgres>, tx: &Tx, only: Option<&str>) {
    q.push("(false");
    for r in REGISTRY.iter().filter(|r| covers(r.key) && only.is_none_or(|o| o == r.key) && crud::may_read(&tx.who, r).is_ok()) {
        q.push(format!(" or (p.object_type = '{}'", r.key));
        for side in ["a", "b"] { q.push(format!(" and exists (select 1 from {} t where t.id = p.{side} and t.deleted_at is null", r.key)); crud::push_visible(q, tx, r); q.push(")"); }
        q.push(")");
    }
    q.push(")");
}
async fn list_h(ctx: Ctx, Query(q): Query<ListQ>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; if let Some(r) = &q.resource { crud::may_read(&tx.who, resource(r)?)?; }
    let dismissed = q.status.as_deref() == Some("dismissed");
    let build = |b: &mut QueryBuilder<'_, sqlx::Postgres>, tx: &Tx| {
        b.push(format!(" from duplicate_pairs p left join users u on u.id = p.dismissed_by where p.dismissed_at is {} and ", if dismissed { "not null" } else { "null" })); visible(b, tx, q.resource.as_deref());
        if let Some(l) = q.level { b.push(" and p.level = ").push_bind(json!(l).as_str().unwrap_or_default().to_string()); }
        if let Some(i) = q.id { b.push(" and (p.a = ").push_bind(i).push(" or p.b = ").push_bind(i).push(")"); }
    };
    let mut c = QueryBuilder::new("select count(*)"); build(&mut c, &tx); let total: i64 = c.build_query_scalar().fetch_one(&mut *tx.c).await?;
    let mut s = QueryBuilder::new("select jsonb_build_object('id', p.id, 'resource', p.object_type, 'a', p.a, 'b', p.b, 'score', p.score, 'level', p.level, 'reasons', p.reasons, 'created_at', p.created_at, 'dismissed_at', p.dismissed_at, 'dismissed_by', u.name)"); build(&mut s, &tx);
    s.push(" order by p.score desc, p.id limit ").push_bind(q.limit.unwrap_or(50).clamp(1, 200)).push(" offset ").push_bind(q.offset.unwrap_or(0).max(0));
    let mut data: Vec<Value> = s.build_query_scalar().fetch_all(&mut *tx.c).await?;
    for p in &mut data {
        let r = resource(p["resource"].as_str().unwrap_or_default())?; let can = tx.who.can(r.module, Access::Write); p["can_merge"] = can.into();
        for side in ["a", "b"] { let id: Uuid = p[side].as_str().and_then(|s| s.parse().ok()).unwrap_or_default(); let row = crud::fetch(&mut tx, r, id).await?; p[side] = json!({"id": id, "title": row[r.title], "url": url(r, id), "created_at": row["created_at"], "details": details(r, &row)}); }
    }
    Ok(Json(json!({"data": data, "total": total})))
}
async fn summary_h(ctx: Ctx) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let mut out = vec![];
    for (key, _, _) in dedupe::TYPES {
        let r = resource(key)?; if crud::may_read(&tx.who, r).is_err() { continue; }
        let mut q = QueryBuilder::new("select count(*) filter (where p.dismissed_at is null), count(*) filter (where p.dismissed_at is null and p.level = 'certain'), count(*) filter (where p.dismissed_at is not null) from duplicate_pairs p where "); visible(&mut q, &tx, Some(key));
        let (open, certain, dismissed): (i64, i64, i64) = q.build_query_as().fetch_one(&mut *tx.c).await?;
        let (waiting, last): (i64, Option<chrono::DateTime<chrono::Utc>>) = sqlx::query_as("select count(*) filter (where scanned_at is null), max(scanned_at) from duplicate_index where org_id = cur_org() and object_type = $1").bind(key).fetch_one(&mut *tx.c).await?;
        let rs = rules(&mut tx, r).await?;
        out.push(json!({"resource": key, "label": r.label, "open": open, "certain": certain, "dismissed": dismissed, "waiting": if rs.enabled { waiting } else { 0 }, "scanned_at": last, "enabled": rs.enabled, "on_create": rs.on_create, "can_merge": tx.who.can(r.module, Access::Write)}));
    }
    Ok(Json(json!({"data": out, "open": out.iter().filter_map(|x| x["open"].as_i64()).sum::<i64>()})))
}

#[derive(Default, Deserialize)] #[serde(default)] struct ScanBody { /** Compare every record again, not only changed ones. */ all: bool }
async fn scan_h(ctx: Ctx, b: Option<Json<ScanBody>>) -> Result<(StatusCode, Json<Value>)> {
    let mut tx = ctx.tx().await?;
    if !dedupe::TYPES.iter().any(|t| resource(t.0).is_ok_and(|r| tx.who.can(r.module, Access::Write))) { return Err(Error::Forbidden("You can't change any records that could be duplicates".into())); }
    if b.is_some_and(|b| b.0.all) { tx.who.admin()?; for (key, _, _) in dedupe::TYPES { scan::reset(&mut tx, resource(key)?).await?; } }
    let waiting: i64 = sqlx::query_scalar("select count(*) from duplicate_index where org_id = cur_org() and scanned_at is null").fetch_one(&mut *tx.c).await?;
    tx.commit().await?;
    // Small jobs are done when this answers; large ones go on by themselves.
    let (app, org) = (ctx.app.clone(), ctx.who.org); let job = tokio::spawn(async move { scan::run(&app, org).await });
    let done = tokio::time::timeout(std::time::Duration::from_secs(8), job).await.is_ok();
    Ok((if done { StatusCode::OK } else { StatusCode::ACCEPTED }, Json(json!({"checked": waiting, "done": done}))))
}

async fn decide(ctx: &Ctx, id: Uuid, dismiss: bool) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    let mut q = QueryBuilder::new("select p.object_type from duplicate_pairs p where p.id = "); q.push_bind(id).push(" and "); visible(&mut q, &tx, None);
    let key: String = q.build_query_scalar().fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Pair"))?;
    tx.who.need(resource(&key)?.module, Access::Write)?;
    sqlx::query("update duplicate_pairs set dismissed_at = case when $2 then coalesce(dismissed_at, now()) end, dismissed_by = case when $2 then coalesce(dismissed_by, cur_user()) end where id = $1").bind(id).bind(dismiss).execute(&mut *tx.c).await?;
    tx.commit().await?; Ok(Json(json!({"id": id, "status": if dismiss { "dismissed" } else { "open" }})))
}
async fn dismiss_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { decide(&ctx, id, true).await }
async fn reopen_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { decide(&ctx, id, false).await }
