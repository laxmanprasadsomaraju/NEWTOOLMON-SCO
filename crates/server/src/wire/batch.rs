//! Many records in one call, for resources and board items alike, and records by the id another system gives them.
use crate::{boards::{items, model::{Board, uid}}, crud, ctx::{Ctx, Tx, Who}, error::{Error, Result, bad, field, not_found}, migrate::ext, platform, wire::accept};
use axum::{Json, extract::Path, http::{HeaderMap, StatusCode}};
use keystead_core::{caps::Access, columns::ColumnType as T, registry::{Kind, Resource}};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::QueryBuilder;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

const MAX: usize = 1000;
/// Where the records of a call go.
pub enum To { Records(&'static Resource), Items(Box<Board>) }
impl To {
    pub async fn board(tx: &mut Tx, id: Uuid) -> Result<To> { let b = Board::load(tx, id).await?; b.need_items()?; Ok(To::Items(Box::new(b))) }
    fn kind(&self) -> &'static str { match self { To::Records(r) => r.singular, To::Items(_) => "item" } }
    async fn create(&mut self, tx: &mut Tx, v: Value) -> Result<Value> { match self { To::Records(r) => crud::insert(tx, r, v).await, To::Items(b) => { let r = items::insert(tx, b, v).await?; Ok(r.json(b, &|c| c.visible)) } } }
    pub async fn update(&mut self, tx: &mut Tx, id: Uuid, v: Value) -> Result<Value> { match self { To::Records(r) => crud::update(tx, r, id, v).await, To::Items(b) => { items::apply(tx, b, id, v).await?; let r = crate::boards::model::Row::find(tx, id, false).await?; Ok(r.json(b, &|c| c.visible)) } } }
    async fn delete(&mut self, tx: &mut Tx, id: Uuid) -> Result<()> { match self { To::Records(r) => crud::delete(tx, r, id).await, To::Items(b) => { if crate::boards::model::Row::find(tx, id, false).await?.board_id != b.id { return Err(not_found("item")); } items::remove(tx, b, id).await } } }

    /// Which of these the caller may open. Row security alone doesn't say: some rules, such as "only one's own", live in the engine.
    async fn seen(&self, tx: &mut Tx, ids: &[Uuid]) -> Result<HashSet<Uuid>> {
        let mut q = QueryBuilder::new(format!("select t.id from {} t where t.deleted_at is null and t.id = any(", match self { To::Records(r) => r.key, To::Items(_) => "items" })); q.push_bind(ids).push(")");
        match self { To::Records(r) => { crud::may_read(&tx.who, r)?; crud::push_visible(&mut q, tx, r); } To::Items(b) => { q.push(" and t.board_id = ").push_bind(b.id); } }
        Ok(q.build_query_scalar().fetch_all(&mut *tx.c).await?.into_iter().collect())
    }
    /// The records these outside ids stand for. One that is deleted counts as none, and its id is free again. One the caller may
    /// not open is `None` here: it can't be changed, and its id can't be taken from it either.
    pub async fn meant(&self, tx: &mut Tx, source: &str, exts: &[String]) -> Result<HashMap<String, Option<Uuid>>> {
        let hits: Vec<(String, Uuid)> = sqlx::query_as("select external_id, object_id from external_ids where source = $1 and external_type = $2 and external_id = any($3)").bind(source).bind(self.kind()).bind(exts).fetch_all(&mut *tx.c).await?;
        if hits.is_empty() { return Ok(HashMap::new()); }
        // Asked separately: in one query the planner reads both tables whole.
        let seen = self.seen(tx, &hits.iter().map(|h| h.1).collect::<Vec<_>>()).await?; let rest: Vec<Uuid> = hits.iter().map(|h| h.1).filter(|i| !seen.contains(i)).collect();
        let hidden: HashSet<Uuid> = if rest.is_empty() { HashSet::new() } else {
            let me = platform::become_who(tx, Who::system(tx.who.org, tx.who.source)).await?;
            let l = sqlx::query_scalar(&format!("select id from {} where id = any($1) and deleted_at is null", match self { To::Records(r) => r.key, To::Items(_) => "items" })).bind(rest).fetch_all(&mut *tx.c).await;
            platform::become_who(tx, me).await?; l?.into_iter().collect()
        };
        Ok(hits.into_iter().filter_map(|(e, i)| if seen.contains(&i) { Some((e, Some(i))) } else { hidden.contains(&i).then_some((e, None)) }).collect())
    }

    /// [`To::like`] for many rows at once where the fields are plain text, which outside numbers and addresses are.
    pub async fn alike(&self, tx: &mut Tx, on: &[String], rows: &[&Map<String, Value>]) -> Result<Vec<std::result::Result<Option<Uuid>, String>>> {
        let (table, exprs): (&str, Option<Vec<(String, String)>>) = match self {
            To::Records(r) => (r.key, on.iter().map(|f| match accept::known(r, f)[..] { [n] if matches!(r.field(n).map(|f| &f.kind), Some(Kind::Text)) && !crud::hides(&tx.who, r, n) => Some((n.to_string(), format!("lower(t.{n})"))), _ => None }).collect()),
            To::Items(b) => ("items", on.iter().map(|f| if accept::norm(f) == "name" { Some(("name".into(), "lower(t.name)".into())) } else { b.seen(false).find(|c| c.key == *f || accept::norm(&c.name) == accept::norm(f)).filter(|c| c.ty == T::Text && keystead_core::columns::valid_key(&c.key)).map(|c| (c.name.clone(), format!("lower(t.cells->>'{}')", c.key))) }).collect()),
        };
        let Some(exprs) = exprs else {
            let mut out = vec![];
            for r in rows { out.push(match self.like(tx, on, r, false).await { Ok(x) => Ok(x), Err(e) if e.parts().0.is_server_error() => return Err(e), Err(e) => Err(e.parts().2) }); }
            return Ok(out);
        };
        let of = |r: &Map<String, Value>| -> Option<Vec<String>> { exprs.iter().zip(on).map(|((n, _), f)| { let is = |k: &str| k == f || accept::same(k, n) || accept::same(k, f); r.iter().find(|(k, _)| is(k)).or_else(|| r.get("cells")?.as_object()?.iter().find(|(k, _)| is(k))).map(|x| super::format::plain(x.1).trim().to_lowercase()).filter(|v| !v.is_empty()) }).collect() };
        let keys: Vec<Option<Vec<String>>> = rows.iter().map(|r| of(r)).collect();
        let mut q = QueryBuilder::new(format!("select t.id, array[{}] from {table} t where t.deleted_at is null and {} = any(", exprs.iter().map(|e| e.1.as_str()).collect::<Vec<_>>().join(", "), exprs[0].1));
        q.push_bind(keys.iter().flatten().map(|k| k[0].clone()).collect::<Vec<_>>()).push(")");
        match self { To::Records(r) => crud::push_visible(&mut q, tx, r), To::Items(b) => { q.push(" and t.parent_id is null and t.board_id = ").push_bind(b.id); } }
        let mut hits: HashMap<Vec<Option<String>>, Vec<Uuid>> = Default::default();
        for (id, k) in q.build_query_as::<(Uuid, Vec<Option<String>>)>().fetch_all(&mut *tx.c).await? { hits.entry(k).or_default().push(id); }
        Ok(keys.into_iter().map(|k| match k.and_then(|k| hits.get(&k.into_iter().map(Some).collect::<Vec<_>>())) { None => Ok(None), Some(l) if l.len() == 1 => Ok(Some(l[0])), Some(_) => Err(format!("Several records have the same {}. Send the id or an external_id", on.join(" and "))) }).collect())
    }
    /// The record these fields point at. More than one is an error: updating either would be a guess. So is none of them given,
    /// unless something else says which record is meant: it would be made anew each time.
    async fn like(&self, tx: &mut Tx, on: &[String], v: &Map<String, Value>, must: bool) -> Result<Option<Uuid>> {
        let none = || if must { field("match_on", format!("This record has nothing in {}, by which it should be found", on.join(" and "))) } else { Ok(None) };
        if on.is_empty() { return Ok(None); }
        let mut q = match self {
            To::Records(r) => {
                let mut v = v.clone(); v.retain(|k, _| k != "external_id"); accept::record(tx, r, &mut v).await?;
                let mut q = QueryBuilder::new(format!("select t.id from {} t where t.deleted_at is null", r.key));
                for f in on {
                    let name = match accept::known(r, f)[..] { [n] => n, _ => return field("match_on", format!("`match_on`: {} have no field `{f}`", r.label)) };
                    let Some(k) = r.field(name).filter(|k| !matches!(k.kind, Kind::Json | Kind::Tags | Kind::Refs(_)) && !crud::hides(&tx.who, r, name)) else { return field("match_on", format!("Records can't be matched by `{name}`")) };
                    let x = match v.get(name) { None | Some(Value::Null) => return none(), Some(x) => super::format::plain(x) }; if x.trim().is_empty() { return none(); }
                    match k.kind { Kind::Text | Kind::Long | Kind::Enum(_) => { q.push(format!(" and lower(t.{name}) = lower(")).push_bind(x).push(")"); } _ => { q.push(format!(" and t.{name} = (jsonb_populate_record(null::{}, ", r.key)).push_bind(json!({name: x})).push(format!(")).{name}")); } }
                }
                crud::push_visible(&mut q, tx, r); q
            }
            To::Items(b) => {
                let mut v = v.clone(); v.retain(|k, _| k != "external_id"); accept::item(tx, b, &mut v).await?;
                let mut q = QueryBuilder::new("select t.id from items t where t.deleted_at is null and t.parent_id is null and t.board_id = "); q.push_bind(b.id);
                for f in on {
                    if accept::norm(f) == "name" { let Some(n) = v.get("name").and_then(Value::as_str) else { return none() }; q.push(" and lower(t.name) = lower(").push_bind(n.trim().to_string()).push(")"); continue; }
                    let Some(c) = b.seen(false).find(|c| c.key == *f || accept::norm(&c.name) == accept::norm(f)) else { return field("match_on", format!("`match_on`: this board has no column `{f}`")) };
                    let cells = v.get("cells").and_then(Value::as_object); let Some(x) = cells.and_then(|m| m.iter().find(|(k, _)| **k == c.key || accept::norm(k) == accept::norm(&c.name))).map(|x| x.1.clone()).filter(|x| !x.is_null() && x != "") else { return none() };
                    let x = accept::cell(tx, c, &x).await?.unwrap_or(x); let x = keystead_core::columns::validate(c.ty, &x, &c.settings).map_err(|e| Error::Field { field: c.key.clone(), message: format!("{} {e}", c.name) })?;
                    q.push(" and t.cells @> ").push_bind(json!({c.key.clone(): x}));
                }
                q
            }
        };
        q.push(" order by t.created_at limit 2");
        let hits: Vec<Uuid> = q.build_query_scalar().fetch_all(&mut *tx.c).await?;
        match hits[..] { [] => Ok(None), [i] => Ok(Some(i)), _ => Err(Error::Conflict(format!("Several records have the same {}. Send the id or an external_id", on.join(" and ")))) }
    }
}

/// How records of a call are recognised.
#[derive(Default, Clone)] pub struct Match { pub source: String, pub on: Vec<String> }
/// Creates the record or changes the one that is meant: by `id`, then `external_id`, then the fields in `match_on`.
pub async fn upsert(tx: &mut Tx, to: &mut To, m: &Match, v: Value, only_update: bool) -> Result<(&'static str, Value)> {
    let Value::Object(mut v) = v else { return bad("Each record is a JSON object") };
    let ext_id = match v.remove("external_id") { None | Some(Value::Null) => None, Some(x) => Some(super::format::plain(&x)).filter(|x| !x.trim().is_empty()) };
    if ext_id.as_ref().is_some_and(|e| e.len() > 500) { return field("external_id", "An external id has at most 500 characters"); }
    let id = match v.get("id") { None | Some(Value::Null) => None, Some(i) => Some(uid(i).ok_or_else(|| Error::Field { field: "id".into(), message: "`id` must be an id".into() })?) };
    if id.is_none() && ext_id.is_none() && m.on.is_empty() { return field("external_id", "Say which record is meant: with `id`, `external_id`, or fields named in `match_on`"); }
    v.remove("id");
    let mut found = id; let mut linked = false;
    if let (None, Some(e)) = (found, &ext_id) {
        // Two callers sending the same new id at once: the second waits and then updates what the first made.
        sqlx::query("select pg_advisory_xact_lock(hashtextextended($1, 11))").bind(format!("{}:{}:{}:{e}", tx.who.org, m.source, to.kind())).execute(&mut *tx.c).await?;
        if let Some(at) = to.meant(tx, &m.source, std::slice::from_ref(e)).await?.remove(e) { found = Some(at.ok_or_else(|| not_found(to.kind()))?); linked = true; }
    }
    if found.is_none() { found = to.like(tx, &m.on, &v, ext_id.is_none()).await?; }
    let (did, row) = match found {
        Some(i) => ("updated", to.update(tx, i, v.into()).await?),
        None if only_update => return Err(not_found(to.kind())),
        None => ("created", to.create(tx, v.into()).await?),
    };
    if let (false, Some(e), Some(i)) = (linked, &ext_id, uid(&row["id"])) { ext::put(tx, &m.source, to.kind(), e, to.kind(), i, None).await?; }
    Ok((did, row))
}

/// `{create, update, upsert, delete, source?, match_on?, partial?}`. All or nothing, unless `partial` asks for each on its own.
#[derive(Deserialize)]
pub struct Batch { #[serde(default)] pub create: Vec<Value>, #[serde(default)] pub update: Vec<Value>, #[serde(default)] pub upsert: Vec<Value>, #[serde(default)] pub delete: Vec<Uuid>,
    #[serde(default)] pub source: Option<String>, #[serde(default)] pub match_on: Vec<String>, #[serde(default)] pub partial: bool }

async fn run(tx: &mut Tx, mut to: To, b: Batch) -> Result<Value> {
    if b.create.len() + b.update.len() + b.upsert.len() + b.delete.len() > MAX { return bad("At most 1000 operations per call"); }
    if let To::Records(r) = &to { tx.who.need(r.module, Access::Write)?; }
    let m = Match { source: b.source.unwrap_or_else(|| "api".into()), on: b.match_on };
    let work = b.create.into_iter().enumerate().map(|(i, v)| (0, i, v)).chain(b.update.into_iter().enumerate().map(|(i, v)| (1, i, v))).chain(b.upsert.into_iter().enumerate().map(|(i, v)| (2, i, v))).chain(b.delete.into_iter().enumerate().map(|(i, v)| (3, i, json!(v))));
    let (mut created, mut updated, mut deleted, mut failed, mut results) = (vec![], vec![], 0, 0, vec![]);
    for (op, index, v) in work {
        let name = ["create", "update", "upsert", "delete"][op]; let shown = v.get("external_id").cloned().unwrap_or_default();
        if b.partial { sqlx::query("savepoint one").execute(&mut *tx.c).await?; }
        let who = tx.who.clone();
        let done: Result<(&str, Value)> = match op {
            // A new record that brings its outside id keeps it, as an upsert would.
            0 if !shown.is_null() => match upsert(tx, &mut to, &m, v, false).await { Ok(("updated", _)) => field("external_id", "A record with this external_id already exists. Use upsert to change it"), r => r },
            0 => to.create(tx, v).await.map(|r| ("created", r)),
            1 if !shown.is_null() || v.get("id").is_none() && !m.on.is_empty() => upsert(tx, &mut to, &m, v, true).await,
            1 => match uid(&v["id"]) { Some(i) => { let mut v = v; if let (Some(o), To::Items(_)) = (v.as_object_mut(), &to) { o.remove("id"); } to.update(tx, i, v).await.map(|r| ("updated", r)) } None => bad("Each update needs an id") },
            2 => upsert(tx, &mut to, &m, v, false).await,
            _ => { let id = uid(&v).unwrap_or_default(); to.delete(tx, id).await.map(|_| ("deleted", json!({"id": id}))) }
        };
        match done {
            Ok((did, row)) => {
                if b.partial { sqlx::query("release savepoint one").execute(&mut *tx.c).await?; results.push(json!({"op": name, "index": index, "status": did, "id": row["id"], "external_id": shown})); }
                match did { "created" => created.push(row), "updated" => updated.push(row), _ => deleted += 1 }
            }
            Err(e) => {
                let (status, code, message, at) = e.parts();
                if !b.partial { return Err(match e { Error::Field { field, message } => Error::Field { field, message: if index > 0 || op > 0 { format!("{name}[{index}]: {message}") } else { message } }, e => e }); }
                if status.is_server_error() { return Err(e); }
                sqlx::query("rollback to savepoint one").execute(&mut *tx.c).await?; tx.who = who; failed += 1;
                results.push(json!({"op": name, "index": index, "status": "failed", "id": null, "external_id": shown, "error": {"code": code, "message": message, "field": at}}));
            }
        }
    }
    Ok(if b.partial { json!({"results": results, "created": created.len(), "updated": updated.len(), "deleted": deleted, "failed": failed}) } else { json!({"created": created, "updated": updated, "deleted": deleted}) })
}
pub async fn records_h(ctx: Ctx, Path(res): Path<String>, Json(b): Json<Batch>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let v = run(&mut tx, To::Records(crud::resource(&res)?), b).await?; tx.commit().await?; Ok(Json(v)) }
pub async fn items_h(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Batch>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let to = To::board(&mut tx, id).await?; let v = run(&mut tx, to, b).await?; tx.commit().await?; Ok(Json(v)) }

// ── one record by the id another system gives it ──
async fn by(tx: &mut Tx, to: &To, source: &str, ext_id: &str) -> Result<Uuid> {
    to.meant(tx, source, &[ext_id.to_string()]).await?.remove(ext_id).flatten().ok_or_else(|| not_found(to.kind()))
}
async fn show(tx: &mut Tx, to: &To, id: Uuid) -> Result<Value> { match to { To::Records(r) => crud::fetch(tx, r, id).await, To::Items(_) => items::fetch(tx, id).await } }
async fn put(tx: &mut Tx, mut to: To, source: String, ext_id: String, h: &HeaderMap, body: Value) -> Result<(StatusCode, Json<Value>)> {
    let Value::Object(mut b) = body else { return bad("Send a JSON object") };
    let now = match by(tx, &to, &source, &ext_id).await { Ok(id) => Some(id), Err(Error::NotFound(_)) => None, Err(e) => return Err(e) };
    if h.contains_key("if-match") { let row = show(tx, &to, now.ok_or(Error::Stale)?).await?; super::if_match(h, &super::version(&row).unwrap_or_default())?; }
    if now.is_some() && h.get("if-none-match").is_some_and(|v| v == "*") { return Err(Error::Stale); }
    b.remove("id"); b.insert("external_id".into(), ext_id.into());
    let (did, row) = upsert(tx, &mut to, &Match { source, on: vec![] }, b.into(), false).await?;
    let row = match uid(&row["id"]) { Some(id) => show(tx, &to, id).await?, None => row };
    Ok((if did == "created" { StatusCode::CREATED } else { StatusCode::OK }, Json(row)))
}
type Key = Path<(String, String, String)>;
type ItemKey = Path<(Uuid, String, String)>;
pub async fn get_h(ctx: Ctx, Path((res, s, e)): Key) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let to = To::Records(crud::resource(&res)?); let id = by(&mut tx, &to, &s, &e).await?; Ok(Json(show(&mut tx, &to, id).await?)) }
pub async fn put_h(ctx: Ctx, Path((res, s, e)): Key, h: HeaderMap, Json(b): Json<Value>) -> Result<(StatusCode, Json<Value>)> { let mut tx = ctx.tx().await?; let v = put(&mut tx, To::Records(crud::resource(&res)?), s, e, &h, b).await?; tx.commit().await?; Ok(v) }
pub async fn delete_h(ctx: Ctx, Path((res, s, e)): Key) -> Result<StatusCode> { let mut tx = ctx.tx().await?; let mut to = To::Records(crud::resource(&res)?); let id = by(&mut tx, &to, &s, &e).await?; to.delete(&mut tx, id).await?; tx.commit().await?; Ok(StatusCode::NO_CONTENT) }
pub async fn get_item_h(ctx: Ctx, Path((b, s, e)): ItemKey) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let to = To::Items(Box::new(Board::load(&mut tx, b).await?)); let id = by(&mut tx, &to, &s, &e).await?; Ok(Json(show(&mut tx, &to, id).await?)) }
pub async fn put_item_h(ctx: Ctx, Path((b, s, e)): ItemKey, h: HeaderMap, Json(v): Json<Value>) -> Result<(StatusCode, Json<Value>)> { let mut tx = ctx.tx().await?; let to = To::board(&mut tx, b).await?; let v = put(&mut tx, to, s, e, &h, v).await?; tx.commit().await?; Ok(v) }
pub async fn delete_item_h(ctx: Ctx, Path((b, s, e)): ItemKey) -> Result<StatusCode> { let mut tx = ctx.tx().await?; let mut to = To::board(&mut tx, b).await?; let id = by(&mut tx, &to, &s, &e).await?; to.delete(&mut tx, id).await?; tx.commit().await?; Ok(StatusCode::NO_CONTENT) }
