//! One definition, many tables: keeps an object type and the boards that hold its records the same.
//!
//! A property and a column belong together by key, so renames and new types never lose values. Only what changed is
//! passed on; widths, order and other looks stay each board's own. A column somebody removed from a board stays away.
#![allow(clippy::possible_missing_else)] // guards read best one per phrase, on one line
use super::{links::ancestry, props::{self, s}};
use crate::{boards::{column::{self, Effect}, lookup, model::{Board, Column}}, ctx::Tx, error::{Error, Result, field}, events::{self, Ev}};
use keystead_core::{caps::{Access, Module}, formula, registry::{self, Kind}};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

pub async fn note(tx: &mut Tx, ty: &str, key: Option<&str>, action: &str, before: Option<&Value>, after: Option<&Value>, effect: Value) -> Result<()> {
    sqlx::query("insert into schema_changes (type_key, field_key, action, before, after, effect, source) values ($1,$2,$3,$4,$5,$6,$7)").bind(ty).bind(key).bind(action).bind(before).bind(after).bind(effect).bind(tx.who.source).execute(&mut *tx.c).await?; Ok(())
}
/// Runs `go` with every board in reach: a type's tables stay the same whoever may open them.
async fn whole<X>(tx: &mut Tx, go: impl AsyncFnOnce(&mut Tx) -> Result<X>) -> Result<X> { let was = std::mem::replace(&mut tx.who.system, true); let r = go(tx).await; tx.who.system = was; r }

pub fn list(v: &Value) -> Vec<Value> { v.as_array().cloned().unwrap_or_default() }
async fn own(tx: &mut Tx, key: &str) -> Result<Vec<Value>> { let v: Option<Value> = sqlx::query_scalar("select properties from object_types where key = $1 and deleted_at is null").bind(key).fetch_optional(&mut *tx.c).await?; Ok(list(&v.unwrap_or_default()).into_iter().map(|p| props::normalize(&p, None).unwrap_or(p)).collect()) }
/// The type's properties, then those of the types it is a kind of, each with the type that defines it.
pub async fn effective(tx: &mut Tx, key: &str) -> Result<Vec<(String, Value)>> {
    let mut out: Vec<(String, Value)> = vec![];
    for k in ancestry(tx, key).await? { for p in own(tx, &k).await? { if !out.iter().any(|o| o.1["key"] == p["key"]) { out.push((k.clone(), p)); } } }
    Ok(out)
}
/// Boards of a type and of its kinds, each with the type it holds.
async fn boards(tx: &mut Tx, id: Uuid) -> Result<Vec<(Uuid, String)>> {
    Ok(sqlx::query_as("with recursive down(id, key, n) as (select id, key, 0 from object_types where id = $1 and deleted_at is null union all select o.id, o.key, n + 1 from down join object_types o on o.parent_key = down.key and o.deleted_at is null where n < 50) select b.id, d.key from boards b join down d on d.id = b.object_type_id where b.deleted_at is null order by b.created_at, b.id").bind(id).fetch_all(&mut *tx.c).await?)
}
async fn type_of(tx: &mut Tx, board: Uuid) -> Result<Option<(Uuid, String, String)>> { Ok(sqlx::query_as("select o.id, o.key, o.name from boards b join object_types o on o.id = b.object_type_id and o.deleted_at is null where b.id = $1 and b.deleted_at is null").bind(board).fetch_optional(&mut *tx.c).await?) }

// ───────────── from a board to the type ─────────────
/// A new or restored column joins the type, and through it the type's other boards. Someone who may not change the data model
/// still gets their column, on this board alone. One that only some people may see stays there too.
pub async fn column_added(tx: &mut Tx, board: Uuid, id: Uuid) -> Result<()> {
    let Some((_, key, _)) = type_of(tx, board).await? else { return Ok(()) };
    let b = Board::load(tx, board).await?; let Some(c) = b.cols.iter().find(|c| c.id == id && !c.sub && !c.is_restricted()) else { return Ok(()) };
    if let Some((_, p)) = effective(tx, &key).await?.into_iter().find(|p| props::column_key(&p.1).as_deref() == Some(&c.key)) { return whole(tx, async |tx| align(tx, board, &c.key, &p).await).await; }
    if !tx.who.can(Module::Ontology, Access::Write) || matches!(c.ty.key(), "button") { return Ok(()); }
    let mut p = whole(tx, async |tx| props::from_column(tx, c).await).await?; p["key"] = c.key.clone().into();
    let was = own(tx, &key).await?; let mut now = was.clone(); now.push(p); save(tx, &key, was, now, Some(board)).await?; Ok(())
}
/// Passes a changed column on. `old` is the column as it was. Says what happened to values on other boards, and how many boards.
pub async fn column_changed(tx: &mut Tx, b: &Board, old: &Column) -> Result<(Effect, i64)> {
    let none = Ok((Effect::default(), 0)); let Some((_, key, name)) = type_of(tx, b.id).await? else { return none };
    let now = Board::load(tx, b.id).await?; let Some(new) = now.cols.iter().find(|c| c.id == old.id && !c.sub && !c.is_restricted()) else { return none };
    let Some((owner, p)) = effective(tx, &key).await?.into_iter().find(|p| props::column_key(&p.1).as_deref() == Some(&old.key)) else { return none };
    let (a, z) = whole(tx, async |tx| Ok((props::from_column(tx, old).await?, props::from_column(tx, new).await?))).await?;
    let changed = props::difference(&a, &z); if changed.is_empty() { return none; }
    let mut next = p.clone();
    // Another type starts from a clean slate: choices or limits of the old one mean nothing to it.
    if changed.contains_key("type") { next = z.clone(); next["key"] = p["key"].clone(); } else { for (k, v) in changed { next[k] = v; } }
    let next = props::normalize(&next, Some(&p)).map_err(|m| Error::Field { field: "settings".into(), message: m })?; if next == p { return none; }
    if !tx.who.can(Module::Ontology, Access::Write) { return Err(Error::Forbidden(format!("This column is part of {name}, so changing it changes every table of that kind. Ask someone who may edit the data model."))); }
    let was = own(tx, &owner).await?; let after = was.iter().map(|x| if x["key"] == p["key"] { next.clone() } else { x.clone() }).collect(); save(tx, &owner, was, after, Some(b.id)).await
}
async fn save(tx: &mut Tx, key: &str, was: Vec<Value>, now: Vec<Value>, skip: Option<Uuid>) -> Result<(Effect, i64)> {
    let (id, name): (Uuid, String) = sqlx::query_as("update object_types set properties = $2 where key = $1 and deleted_at is null returning id, name").bind(key).bind(json!(now)).fetch_one(&mut *tx.c).await?;
    let e = changed(tx, id, key, &was, &now, skip).await?;
    events::emit(tx, Ev { verb: "updated", object_type: "object_type", object_id: id, board_id: None, title: Some(&name), data: json!({"changes": {"properties": {"from": was, "to": now}}}) }).await?; Ok(e)
}

// ───────────── from the type to its boards ─────────────
/// Carries a type's changed properties to every board of it, and writes down what happened.
pub async fn changed(tx: &mut Tx, id: Uuid, key: &str, was: &[Value], now: &[Value], skip: Option<Uuid>) -> Result<(Effect, i64)> {
    // Formulas name their fields, so a new name is written into them here as well as on the boards.
    let renamed: Vec<(String, String)> = now.iter().filter_map(|n| { let o = was.iter().find(|o| o["key"] == n["key"])?; let (a, b) = (props::column_name(o), props::column_name(n)); (a != b).then_some((a, b)) }).collect();
    let mut now = now.to_vec(); let mut rewritten = false;
    for p in now.iter_mut().filter(|p| s(p, "type") == "formula") { let e = s(p, "expression").to_string(); let n = renamed.iter().fold(e.clone(), |e, (a, b)| formula::rename_ref(&e, a, b)); if n != e { p["expression"] = n.into(); rewritten = true; } }
    if rewritten { sqlx::query("update object_types set properties = $2 where id = $1").bind(id).bind(json!(now)).execute(&mut *tx.c).await?; }
    verify(tx, key).await?;
    // Another type's lookup may have read what is gone.
    let gone: Vec<String> = was.iter().filter(|o| !now.iter().any(|p| p["key"] == o["key"])).map(|o| s(o, "key").to_string()).collect();
    if !gone.is_empty() && !tx.deferred { let all: Vec<(String, String)> = sqlx::query_as("select key, properties::text from object_types where deleted_at is null and key <> $1").bind(key).fetch_all(&mut *tx.c).await?; for (k, text) in all { if gone.iter().any(|g| text.contains(&format!("\"{g}\"")) || text.contains(&format!(".{g}\""))) { verify(tx, &k).await?; } } }
    whole(tx, async |tx| {
        let homes = boards(tx, id).await?; let mut held: HashMap<String, Vec<(String, Value)>> = HashMap::new(); for (_, t) in &homes { if !held.contains_key(t) { let e = effective(tx, t).await?; held.insert(t.clone(), e); } }
        let mut total = (Effect::default(), 0i64); let mut touched = HashSet::new(); let mut did: HashMap<String, (Effect, i64)> = HashMap::new();
        let mut order: Vec<&Value> = now.iter().filter(|p| was.iter().any(|o| o["key"] == p["key"] && o != *p)).collect(); order.sort_by_key(|p| props::computed(p) as u8 + (s(p, "type") == "formula") as u8);
        // Names go first: a formula can only read a column by the name it has.
        for names in [true, false] { for p in &order {
            let Some(o) = was.iter().find(|o| o["key"] == p["key"]) else { continue }; let Some(ck) = props::column_key(p) else { continue }; let body = push_body(tx, o, p, names).await?; if body == json!({}) { continue; }
            for (b, t) in homes.iter().filter(|h| Some(h.0) != skip) {
                if held[t].iter().find(|e| e.1["key"] == p["key"]).is_none_or(|e| e.0 != key) { continue; } // a kind of it defines this field for itself
                let c: Option<Uuid> = sqlx::query_scalar("select id from columns where board_id = $1 and key = $2 and scope = 'item' and deleted_at is null").bind(b).bind(&ck).fetch_optional(&mut *tx.c).await?;
                let Some(c) = c else { continue }; let e = column::change(tx, c, body.clone()).await?; let d = did.entry(s(p, "key").into()).or_default(); d.0 += e; if touched.insert((*b, s(p, "key").to_string())) { d.1 += 1; } total.0 += e;
            }
        } }
        let fresh: Vec<Value> = now.iter().filter(|p| !was.iter().any(|o| o["key"] == p["key"])).cloned().collect();
        let mut placed: HashMap<String, i64> = HashMap::new();
        for (b, t) in &homes { let mine: Vec<&Value> = held[t].iter().map(|e| &e.1).collect(); for k in fill(tx, *b, &mine, &fresh).await? { *placed.entry(k).or_default() += 1; } }
        for p in &now {
            let k = s(p, "key");
            match was.iter().find(|o| o["key"] == p["key"]) {
                None => note(tx, key, Some(k), "field_added", None, Some(p), json!({"boards": placed.get(k).copied().unwrap_or(0) + homes.iter().filter(|h| Some(h.0) == skip).count() as i64})).await?,
                Some(o) if o != p => { let (e, n) = did.get(k).copied().unwrap_or_default(); let mut v = json!(e); v["boards"] = (n + homes.iter().filter(|h| Some(h.0) == skip).count() as i64).into(); note(tx, key, Some(k), "field_changed", Some(o), Some(p), v).await?; }
                _ => {}
            }
        }
        for o in was.iter().filter(|o| !now.iter().any(|p| p["key"] == o["key"])) { note(tx, key, Some(s(o, "key")), "field_removed", Some(o), None, json!({})).await?; }
        total.1 = touched.iter().map(|t| t.0).collect::<HashSet<_>>().len() as i64; Ok(total)
    }).await
}
/// The change to make to a column when its property went from `o` to `p`: only what differs.
async fn push_body(tx: &mut Tx, o: &Value, p: &Value, names: bool) -> Result<Value> {
    let mut body = json!({});
    if names { if props::column_name(o) != props::column_name(p) && !props::column_name(p).is_empty() { body["name"] = props::column_name(p).into(); } return Ok(body); }
    let (Some((ta, a)), Some((tb, b))) = (props::settings(tx, o).await?.or(None), props::settings(tx, p).await?) else { return Ok(body) };
    if ta != tb { body["type"] = tb.key().into(); body["settings"] = b; } else { let d = props::difference(&a, &b); if !d.is_empty() { body["settings"] = Value::Object(d); } }
    if !tb.readonly() { for (from, to) in [("required", "required"), ("unique", "uniq")] { if o[from] != p[from] { body[to] = (p[from] == true).into(); } } }
    if o["description"] != p["description"] { body["description"] = p["description"].clone(); } Ok(body)
}
/// Brings one column in line with its property, after it came back from the trash.
async fn align(tx: &mut Tx, board: Uuid, key: &str, p: &Value) -> Result<()> {
    let b = Board::load(tx, board).await?; let Some(c) = b.col(false, key).cloned() else { return Ok(()) };
    let mut had = props::from_column(tx, &c).await?; had["key"] = p["key"].clone(); let had = props::normalize(&had, Some(p)).unwrap_or(had); if had == *p { return Ok(()); }
    let mut body = push_body(tx, &had, p, false).await?; if let (Some(m), n) = (body.as_object_mut(), props::column_name(p)) && n != c.name { m.insert("name".into(), n.into()); }
    if body != json!({}) { column::change(tx, c.id, body).await?; } Ok(())
}
/// Adds the properties a board lacks. Those in `fresh` were just defined, so a column with that key comes back from the trash;
/// for others a missing column means somebody removed it. Ones that can't be placed yet wait for what they need.
async fn fill(tx: &mut Tx, board: Uuid, all: &[&Value], fresh: &[Value]) -> Result<Vec<String>> {
    let mut todo: Vec<&Value> = all.to_vec(); let mut done = vec![];
    // A lookup may need a link, and a formula a lookup, that comes later in the list.
    loop {
        let mut wait = vec![]; let before = todo.len();
        for p in todo {
            let new = fresh.iter().any(|f| f["key"] == p["key"]); let Some(c) = props::as_column(tx, p).await? else { wait.push(p); continue }; let key = s(&c, "key").to_string();
            let had: Option<(Uuid, bool)> = sqlx::query_as("select id, deleted_at is not null from columns where board_id = $1 and scope = 'item' and key = $2 order by deleted_at nulls first limit 1").bind(board).bind(&key).fetch_optional(&mut *tx.c).await?;
            match had {
                Some((id, true)) if new => { column::restore(tx, id).await?; align(tx, board, &key, p).await?; done.push(s(p, "key").to_string()); }
                Some((_, false)) if new => align(tx, board, &key, p).await?, Some(_) => {}
                None => {
                    let named: bool = sqlx::query_scalar("select exists (select 1 from columns where board_id = $1 and scope = 'item' and lower(name) = lower($2) and deleted_at is null)").bind(board).bind(s(&c, "name")).fetch_one(&mut *tx.c).await?; if named { continue; }
                    match column::add(tx, board, c).await { Ok(_) => done.push(s(p, "key").to_string()), Err(Error::Field { .. }) if props::computed(p) => wait.push(p), Err(e) => return Err(e) }
                }
            }
        }
        if wait.is_empty() || wait.len() == before { return Ok(done); } todo = wait;
    }
}
/// Adds what boards of this type, or of a kind of it, don't have yet.
pub async fn spread(tx: &mut Tx, id: Uuid) -> Result<()> { whole(tx, async |tx| { for (b, key) in boards(tx, id).await? { place(tx, b, &key).await?; } Ok(()) }).await }
async fn place(tx: &mut Tx, board: Uuid, key: &str) -> Result<()> { let e = effective(tx, key).await?; let l: Vec<&Value> = e.iter().map(|x| &x.1).collect(); fill(tx, board, &l, &[]).await?; Ok(()) }
/// A board that was made for a type, or given one. The first board of a type that says nothing yet defines it.
pub async fn bound(tx: &mut Tx, board: Uuid) -> Result<()> {
    let Some((id, key, _)) = type_of(tx, board).await? else { return Ok(()) };
    if effective(tx, &key).await?.is_empty() && tx.who.can(Module::Ontology, Access::Write) && boards(tx, id).await?.len() == 1 {
        let b = Board::load(tx, board).await?; let mut now = vec![];
        for c in b.scope(false).filter(|c| !c.is_restricted() && c.ty.key() != "button") { let mut p = whole(tx, async |tx| props::from_column(tx, c).await).await?; p["key"] = c.key.clone().into(); now.push(p); }
        if !now.is_empty() { save(tx, &key, vec![], now, Some(board)).await?; }
    }
    whole(tx, async |tx| {
        place(tx, board, &key).await?; let up = ancestry(tx, &key).await?;
        // Links to this kind of thing reach the new board too, and fields that waited for it can join.
        let cols: Vec<(Uuid, String, String)> = sqlx::query_as("select c.id, c.key, o.key from columns c join boards b on b.id = c.board_id and b.deleted_at is null join object_types o on o.id = b.object_type_id and o.deleted_at is null where c.type = 'relation' and c.deleted_at is null and c.scope = 'item' and not c.settings->'board_ids' ? $1 and jsonb_array_length(c.settings->'board_ids') > 0 and c.settings->>'two_way_column_id' is null").bind(board.to_string()).fetch_all(&mut *tx.c).await?;
        for (c, ck, t) in cols { if effective(tx, &t).await?.iter().any(|(_, p)| s(p, "type") == "object" && up.iter().any(|u| p["of"] == **u) && props::column_key(p).as_deref() == Some(&ck)) { sqlx::query("update columns set settings = jsonb_set(settings, '{board_ids}', settings->'board_ids' || to_jsonb($2::text)) where id = $1").bind(c).bind(board.to_string()).execute(&mut *tx.c).await?; } }
        let waiting: Vec<(Uuid, String)> = sqlx::query_as("select id, properties::text from object_types where deleted_at is null and properties <> '[]'").fetch_all(&mut *tx.c).await?;
        for (id, text) in waiting { if up.iter().any(|k| text.contains(&format!("\"{k}\"")) || text.contains(&format!("\"{k}."))) || text.contains("\"lookup\"") { for (b, k) in boards(tx, id).await? { place(tx, b, &k).await?; } } }
        Ok(())
    }).await
}

// ───────────── lookups in the model itself ─────────────
#[derive(Clone, PartialEq, Eq, Hash, Debug)] enum At { Type(String), Table(&'static str) }
struct Model { types: HashMap<String, Vec<(String, Value)>>, up: HashMap<String, Vec<String>>, fields: Vec<(String, String, Value)> }
impl Model {
    async fn load(tx: &mut Tx) -> Result<Model> {
        let keys: Vec<String> = sqlx::query_scalar("select key from object_types where deleted_at is null").fetch_all(&mut *tx.c).await?; let (mut types, mut up) = (HashMap::new(), HashMap::new());
        for k in keys { up.insert(k.clone(), ancestry(tx, &k).await?); let e = effective(tx, &k).await?; types.insert(k, e); }
        Ok(Model { types, up, fields: sqlx::query_as("select resource, key, settings from custom_fields where type = 'lookup' and deleted_at is null").fetch_all(&mut *tx.c).await? })
    }
    fn prop(&self, t: &str, k: &str) -> Option<&Value> { self.types.get(t)?.iter().map(|p| &p.1).find(|p| s(p, "key") == k || props::column_key(p).as_deref() == Some(k)) }
    /// Where `way` leads from `at`. `Err` when nowhere, `Ok(None)` when only the board knows.
    fn end(&self, at: &At, way: &str) -> std::result::Result<Option<At>, String> {
        let table = |r: &str| registry::get(r).map(|r| At::Table(r.key)); let points = |r: &registry::Resource, k: &str, to: &str| r.field(k).is_some_and(|f| matches!(f.kind, Kind::Ref(t) if t == to));
        match (way.rsplit_once('.'), at) {
            (None, At::Type(t)) => match self.prop(t, way) { Some(p) if s(p, "type") == "object" => Ok(Some(At::Type(s(p, "of").into()))), Some(p) if s(p, "type") == "record" => Ok(table(s(p, "of"))), Some(p) if s(p, "type") == "relation" => Ok(None), _ => Err(format!("`{way}` is not a link of this type")) },
            (None, At::Table(t)) => match registry::get(t).and_then(|r| r.field(way)).map(|f| &f.kind) { Some(Kind::Ref(to)) => Ok(table(to)), _ => Err(format!("`{way}` is not a link of this record")) },
            (Some((of, _)), _) if of.starts_with("board:") => Ok(None),
            (Some((of, k)), at) => {
                let home = match at { At::Type(_) => "items", At::Table(t) => t };
                if let Some(r) = registry::REGISTRY.iter().find(|r| r.key == of || r.singular == of) { return if points(r, k, home) { Ok(Some(At::Table(r.key))) } else { Err(format!("nothing links here through `{way}`")) }; }
                let here = self.prop(of, k).is_some_and(|p| match at { At::Type(t) => s(p, "type") == "object" && (self.up.get(t).is_some_and(|u| u.iter().any(|x| p["of"] == **x)) || self.up.get(s(p, "of")).is_some_and(|u| u.contains(t))) || s(p, "type") == "relation", At::Table(t) => s(p, "type") == "record" && p["of"] == **t });
                if here { Ok(Some(At::Type(of.into()))) } else { Err(format!("nothing links here through `{way}`")) }
            }
        }
    }
    fn reads(&self, at: &At, k: &str) -> Vec<(At, String)> {
        let spec = match at {
            At::Table(t) => k.strip_prefix("custom.").and_then(|k| self.fields.iter().find(|f| f.0 == *t && f.1 == k)).and_then(|f| lookup::Spec::record(k, &f.2)),
            At::Type(t) => match self.prop(t, k) {
                Some(p) if s(p, "type") == "formula" => { let find = |n: &str| self.types[t].iter().map(|p| &p.1).find(|p| s(p, "key") == n || s(p, "name").eq_ignore_ascii_case(n.trim())).map(|p| s(p, "key").to_string()); return formula::Formula::parse(s(p, "expression")).map(|f| f.bind(&find).refs()).unwrap_or_default().into_iter().map(|r| (at.clone(), r)).collect(); }
                Some(p) if s(p, "type") == "lookup" => lookup::Spec::record(k, p), _ => None,
            },
        };
        let Some(sp) = spec else { return vec![] }; let Ok(Some(to)) = self.end(at, &sp.through) else { return vec![] }; vec![(to, sp.field)]
    }
}
/// Holds the lookups, formulas and links of a type to what the rest of the model has. Waits while a whole model is being written.
pub async fn verify(tx: &mut Tx, key: &str) -> Result<()> {
    if tx.deferred { return Ok(()); }
    let m = Model::load(tx).await?; let at = At::Type(key.into()); let bad = |p: &Value, e: String| field("properties", format!("{}: {e}", s(p, "name")));
    for (_, p) in m.types.get(key).into_iter().flatten().filter(|p| p.0 == key) {
        match s(p, "type") {
            "object" => if !m.types.contains_key(s(p, "of")) { return bad(p, format!("there is no type `{}`", s(p, "of"))); },
            "lookup" => {
                if s(p, "through").is_empty() { continue; } let to = match m.end(&at, s(p, "through")) { Ok(t) => t, Err(e) => return bad(p, e) }; let f = if s(p, "field").is_empty() { "name" } else { s(p, "field") };
                let known = match &to { None => true, Some(At::Type(t)) => m.prop(t, f).is_some() || matches!(f, "name" | "id" | "created_at" | "updated_at" | "created_by" | "group_id" | "seq") || on_board(tx, t, f).await?, Some(At::Table(r)) => match f.strip_prefix("custom.") { Some(k) => sqlx::query_scalar("select exists(select 1 from custom_fields where resource = $1 and key = $2 and deleted_at is null)").bind(r).bind(k).fetch_one(&mut *tx.c).await?, None => matches!(f, "name" | "id" | "created_at" | "updated_at" | "created_by") || registry::get(r).is_some_and(|r| r.field(f).is_some()) } };
                if !known { return bad(p, format!("there is no field `{f}` on the linked records")); }
            }
            "formula" => for (_, r) in m.reads(&at, s(p, "key")) { if m.prop(key, &r).is_none() && !["name", "item"].contains(&r.to_lowercase().as_str()) && !on_board(tx, key, &r).await? { return bad(p, format!("there is no field called {r}")); } },
            _ => continue,
        }
        // Walk what it reads; meeting it again means it depends on itself.
        let start = (at.clone(), s(p, "key").to_string()); let (mut todo, mut seen) = (m.reads(&at, &start.1), HashSet::new());
        while let Some(n) = todo.pop() { if n == start { return bad(p, "it would depend on itself through the fields it reads".into()); } if seen.insert(n.clone()) { todo.extend(m.reads(&n.0, &n.1)); } }
    }
    Ok(())
}
/// A column that only one board of the type has can be read as well.
async fn on_board(tx: &mut Tx, ty: &str, f: &str) -> Result<bool> { let b = lookup::boards_of(tx, ty).await?; Ok(sqlx::query_scalar("select exists(select 1 from columns where board_id = any($1) and scope = 'item' and deleted_at is null and (key = $2 or lower(name) = lower($2)))").bind(b).bind(f).fetch_one(&mut *tx.c).await?) }
/// Names of the lookups that read `key` of a kind of business record.
pub async fn readers(tx: &mut Tx, table: &str, key: &str) -> Result<Vec<String>> {
    let Some(r) = registry::get(table) else { return Ok(vec![]) }; let m = Model::load(tx).await?; let goal = (At::Table(r.key), key.to_string()); let mut out = vec![];
    for (t, l) in &m.types { for (o, p) in l { if o == t && s(p, "type") == "lookup" && m.reads(&At::Type(t.clone()), s(p, "key")).contains(&goal) { out.push(format!("{} ({t})", s(p, "name"))); } } }
    for (res, k, _) in &m.fields { if let Some(x) = registry::get(res) && m.reads(&At::Table(x.key), &format!("custom.{k}")).contains(&goal) { out.push(format!("{k} ({res})")); } }
    out.sort(); Ok(out)
}
/// Takes the column of a removed property off the type's boards. It goes to the trash with its values.
pub async fn drop_columns(tx: &mut Tx, id: Uuid, key: &str) -> Result<Value> {
    whole(tx, async |tx| {
        let (mut n, mut filled) = (0i64, 0i64);
        for (b, _) in boards(tx, id).await? { let Some(c) = sqlx::query_scalar::<_, Uuid>("select id from columns where board_id = $1 and key = $2 and scope = 'item' and deleted_at is null").bind(b).bind(key).fetch_optional(&mut *tx.c).await? else { continue };
            filled += sqlx::query_scalar::<_, i64>("select count(*) from items where board_id = $1 and deleted_at is null and parent_id is null and coalesce(cells->$2, 'null') <> 'null'").bind(b).bind(key).fetch_one(&mut *tx.c).await?; column::remove(tx, c).await?; n += 1; }
        Ok(json!({"boards": n, "cleared": filled}))
    }).await
}
/// Every type, after a whole model was written.
pub async fn verify_all(tx: &mut Tx, keys: &[String]) -> Result<()> { for k in keys { verify(tx, k).await?; } Ok(()) }
