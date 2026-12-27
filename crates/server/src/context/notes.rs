//! What people add: descriptions, words, rules, cautions and example questions, who stands behind them, and every change.
use super::catalogue::{Catalogue, Table};
use crate::{boards::model::Board, crud, ctx::{Ctx, Tx}, error::{Error, Result, bad, field, not_found}, events::{self, Ev}, insight::{formulas::kept, query::{self, Query}}};
use axum::{Json, extract::{Path, Query as Params}, http::StatusCode};
use chrono::{DateTime, Utc};
use keystead_core::caps::{Access, Module};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use uuid::Uuid;

pub const KINDS: &[&str] = &["description", "rule", "caution", "example", "term"];
#[derive(Clone, Debug, Default, Serialize, sqlx::FromRow)]
pub struct Note {
    pub id: Uuid, pub about: String, #[sqlx(skip)] #[serde(skip_serializing_if = "Option::is_none")] pub about_name: Option<String>, pub kind: String, pub title: Option<String>, pub body: String, pub synonyms: Vec<String>, #[serde(skip_serializing_if = "Option::is_none")] pub query: Option<Value>,
    /// `{id, name}` of whoever looks after it.
    pub owner: Option<Value>, #[serde(skip)] pub certified_name: Option<String>, #[serde(skip)] pub certified_by: Option<Uuid>, #[serde(skip)] pub certified_at: Option<DateTime<Utc>>, #[serde(skip)] pub certified_text: Option<String>, #[serde(skip)] pub certified_via: Option<String>,
    /// `person`, `suggestion` accepted by a person, `import` or `agent`.
    pub origin: String, pub origin_name: Option<String>, pub by: Option<String>, pub updated_at: DateTime<Utc>,
}
const ROW: &str = "n.id, n.about, n.kind, n.title, n.body, n.synonyms, n.query, (select jsonb_build_object('id', u.id, 'name', u.name) from users u where u.id = n.owner_id) as owner, (select name from users u where u.id = n.certified_by) as certified_name, n.certified_by, n.certified_at, n.certified_text, n.certified_via, n.origin, n.origin_name, (select name from users u where u.id = n.created_by) as by, n.updated_at";
impl Note {
    pub fn from(&self) -> &'static str { match self.origin.as_str() { "import" => "import", "agent" => "agent", _ => "people" } }
    /// Who certified it and when. A text that changed since is no longer what they agreed to.
    pub fn certified(&self, now: Option<&str>) -> Option<Value> { let at = self.certified_at?; let old = now.unwrap_or("") != self.certified_text.as_deref().unwrap_or(""); let mut v = json!({"by": self.certified_name, "at": at}); if old { v["outdated"] = true.into(); }
                if self.certified_via.is_some() { v["by_agent"] = true.into(); } Some(v) }
    /// Written elsewhere or by an agent, and nobody has stood behind it yet.
    pub fn unconfirmed(&self) -> bool { matches!(self.origin.as_str(), "import" | "agent") && self.certified_at.is_none() }
    pub fn view(&self) -> Value { let mut v = json!(self); if let Some(c) = self.certified(Some(&self.words())) { v["certified"] = c; } v["unconfirmed"] = self.unconfirmed().into(); v }
    /// What a certificate is about: the text, and for an example also its question.
    fn words(&self) -> String { match self.kind.as_str() { "example" => format!("{}\n{}\n{}", self.title.as_deref().unwrap_or(""), self.body, self.query.clone().unwrap_or_default()), "term" => format!("{}\n{}", self.title.as_deref().unwrap_or(""), self.body), _ => self.body.clone() } }
}
pub async fn load(tx: &mut Tx) -> Result<Vec<Note>> { Ok(sqlx::query_as(&format!("select {ROW} from context_notes n where n.deleted_at is null order by n.kind, n.created_at")).fetch_all(&mut *tx.c).await?) }
async fn one(tx: &mut Tx, id: Uuid) -> Result<Note> { sqlx::query_as(&format!("select {ROW} from context_notes n where n.id = $1 and n.deleted_at is null")).bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("note")) }

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Said {
    #[serde(default)] pub about: Option<String>, #[serde(default)] pub kind: Option<String>, #[serde(default)] pub title: Option<String>, #[serde(default)] pub body: Option<String>, #[serde(default)] pub synonyms: Option<Vec<String>>, #[serde(default)] pub query: Option<Value>,
    #[serde(default, deserialize_with = "some")] pub owner_id: Option<Option<Uuid>>, /** `suggestion` when a person accepted a draft as it was. */ #[serde(default)] pub origin: Option<String>, #[serde(skip)] pub from: Option<String>,
}
fn some<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<Option<Uuid>>, D::Error> { Option::<Uuid>::deserialize(d).map(Some) }
fn origin(tx: &Tx, s: &Said) -> &'static str { if s.from.is_some() { "import" } else if tx.who.source == "api" { "agent" } else if s.origin.as_deref() == Some("suggestion") { "suggestion" } else { "person" } }

/// May the caller describe this? Boards are described by whoever may change them, everything else by who may edit the data model.
pub async fn may_write(tx: &mut Tx, c: &Catalogue, about: &str) -> Result<()> {
    c.need(about)?; let t = about.split_once('.').map_or(about, |x| x.0);
    if let Some(id) = c.field(about).filter(|(_, f)| f.formula.is_some()).and_then(|(_, f)| f.id) { kept::need_edit(tx, id).await?; }
    match c.table(t).and_then(|t| t.board) { Some(b) => Board::load(tx, b).await?.need_structure(), None => tx.who.need(Module::Ontology, Access::Write) }
}
fn clean(v: &str, k: &str, max: usize) -> Result<String> { let v = v.replace('\0', ""); let v = v.trim(); if v.chars().count() > max { return field(k, format!("Keep it under {max} characters")); } Ok(v.into()) }
fn synonyms(l: &[String]) -> Result<Vec<String>> {
    let mut out: Vec<String> = vec![]; for s in l { let s = clean(s, "synonyms", 80)?; if !s.is_empty() && !out.iter().any(|x| x.eq_ignore_ascii_case(&s)) { out.push(s); } }
    if out.len() > 30 { return field("synonyms", "Use at most 30 words"); } Ok(out)
}
/// The description where the thing itself keeps it, if it has a place for one.
fn native(c: &Catalogue, about: &str) -> Option<Option<String>> {
    if let Some(k) = about.strip_prefix("metric:") { return c.metric(k).map(|m| m.about.clone()); }
    if let Some(s) = c.system(about) { return Some(s.about.clone()); }
    if let Some(t) = c.table(about) { return (t.kind != "business").then(|| t.about.clone()); }
    c.field(about).filter(|(t, f)| f.formula.is_some() || t.kind == "outside" || t.kind == "board" && f.id.is_some()).map(|(_, f)| f.meaning.clone())
}
/// Writes a description or synonyms where they are kept already, so every screen shows the same words.
async fn write_native(tx: &mut Tx, c: &Catalogue, about: &str, body: Option<&str>, also: Option<&[String]>) -> Result<bool> {
    let mut set = Map::new(); if let Some(b) = body { set.insert("description".into(), if b.is_empty() { Value::Null } else { b.into() }); }
    if let Some(m) = about.strip_prefix("metric:").and_then(|k| c.metric(k)) { if let Some(s) = also { set.insert("synonyms".into(), json!(s)); }
                if !set.is_empty() { crud::update(tx, crud::resource("metrics")?, m.id, Value::Object(set)).await?; } return Ok(true); }
    if let Some(t) = c.table(about).filter(|t| t.kind == "type") { if let Some(s) = also { set.insert("synonyms".into(), json!(s)); }
                if let (Some(id), false) = (t.id, set.is_empty()) { crud::update(tx, crud::resource("object_types")?, id, Value::Object(set)).await?; } return Ok(true); }
    if let (Some((_, f)), Some(b)) = (c.field(about).filter(|(_, f)| f.formula.is_some()), body) { if let Some(id) = f.id { kept::describe(tx, id, b).await?; } return Ok(true); }
    if let Some(b) = body && super::outside::describe(tx, c, about, b).await? { return Ok(true); }
    let Some(b) = body else { return Ok(false) }; let b = Some(b).filter(|b| !b.is_empty());
    let (kind, id, board, name, old, sql): (&str, Uuid, Uuid, &str, Option<&str>, &str) = if let Some(t) = c.table(about).filter(|t| t.kind == "board") { let Some(id) = t.board else { return Ok(false) }; ("board", id, id, &t.name, t.about.as_deref(), "update boards set description = $2 where id = $1") }
        else if let Some((t, f)) = c.field(about).filter(|(t, _)| t.kind == "board") { let (Some(id), Some(board)) = (f.id, t.board) else { return Ok(false) }; ("column", id, board, &f.name, f.meaning.as_deref(), "update columns set description = $2 where id = $1") } else { return Ok(false) };
    if kind == "column" { let bd = Board::load(tx, board).await?; if bd.cols.iter().any(|c| c.id == id && c.locked) { bd.need_owner()?; } }
    if old == b { return Ok(true); }
    sqlx::query(sql).bind(id).bind(b).execute(&mut *tx.c).await?;
    events::emit(tx, Ev { verb: "updated", object_type: kind, object_id: id, board_id: Some(board), title: Some(name), data: json!({"changes": {"description": {"from": old, "to": b}}}) }).await?; Ok(true)
}
/// An example must run for whoever writes it, and is kept without anything that isn't part of the question.
async fn check_query(tx: &mut Tx, q: &Value) -> Result<Value> {
    if q.to_string().len() > 20_000 { return field("query", "That question is too long"); }
    let parsed: Query = serde_json::from_value(q.clone()).map_err(|e| Error::Field { field: "query".into(), message: format!("This isn't a question we can run: {e}") })?;
    query::run(tx, &Query { limit: Some(1), ..parsed }).await.map_err(|e| match e { Error::Bad(m) => Error::Field { field: "query".into(), message: m }, e => e })?;
    let mut v = q.clone(); if let Some(m) = v.as_object_mut() { m.retain(|k, _| ["source", "measure", "measures", "group_by", "filter", "having", "subtotals", "limit", "sort", "include_subitems"].contains(&k.as_str())); } Ok(v)
}
async fn record(tx: &mut Tx, id: Uuid, action: &str, before: Option<Value>, after: Option<Value>, n: (&str, &str), from: (&str, Option<&str>)) -> Result<()> {
    sqlx::query("insert into context_history (note_id, about, kind, action, before, after, origin, origin_name) values ($1,$2,$3,$4,$5,$6,$7,$8)").bind(id).bind(n.0).bind(n.1).bind(action).bind(before).bind(after).bind(from.0).bind(from.1).execute(&mut *tx.c).await?; Ok(())
}
/// What a note says, for its history: the text people see, wherever it is kept.
fn state(c: &Catalogue, n: &Note) -> Value { let body = if n.kind == "description" { native(c, &n.about).unwrap_or_else(|| Some(n.body.clone())).unwrap_or_default() } else { n.body.clone() }; json!({"title": n.title, "body": body, "synonyms": n.synonyms, "query": n.query, "owner_id": n.owner.as_ref().map(|o| o["id"].clone())}) }

/// Adds a note, or changes the one description a thing has.
pub async fn save(tx: &mut Tx, c: &Catalogue, id: Option<Uuid>, s: Said) -> Result<Uuid> {
    let mut old = match id { Some(id) => Some(one(tx, id).await?), None => None };
    let about = match (&old, &s.about) { (Some(o), None) => o.about.clone(), (Some(o), Some(a)) if *a != o.about && o.kind == "description" => return field("about", "A description stays with what it describes"), (_, a) => a.clone().unwrap_or_else(|| "org".into()) };
    let kind = match (&old, &s.kind) { (Some(o), Some(k)) if *k != o.kind => return field("kind", "The kind can't be changed. Delete it and add another."), (Some(o), _) => o.kind.clone(), (None, Some(k)) if KINDS.contains(&k.as_str()) => k.clone(), _ => return field("kind", format!("Use {}", KINDS.join(", "))) };
    if let Some(o) = &old { may_write(tx, c, &o.about).await?; } may_write(tx, c, &about).await?;
    if kind == "description" { if about == "org" { return field("about", "Say which table, field or metric it describes"); }
                if old.is_none() { let has: Option<Uuid> = sqlx::query_scalar("select id from context_notes where about = $1 and kind = 'description' and deleted_at is null").bind(&about).fetch_optional(&mut *tx.c).await?; if let Some(h) = has { old = Some(one(tx, h).await?); } } }
    let title = match &s.title { Some(t) => Some(clean(t, "title", 200)?).filter(|t| !t.is_empty()), None => old.as_ref().and_then(|o| o.title.clone()) };
    let body = match &s.body { Some(b) => Some(clean(b, "body", 4000)?), None => None }; let also = match &s.synonyms { Some(l) => Some(synonyms(l)?), None => None };
    let query = match &s.query { Some(Value::Null) | None => old.as_ref().and_then(|o| o.query.clone()).filter(|_| s.query.is_none()), Some(q) => Some(check_query(tx, q).await?) };
    let now = body.clone().or_else(|| old.as_ref().map(|o| o.body.clone())).unwrap_or_default();
    match kind.as_str() {
        "term" if title.is_none() => return field("title", "Which word do you explain?"), "term" if now.is_empty() && about == "org" => return field("body", "Say what it means, or what here it stands for"),
        "example" if title.is_none() => return field("title", "Write the question"), "example" if query.is_none() => return field("query", "Add the query that answers it"), "rule" | "caution" if now.is_empty() => return field("body", "Write it in a sentence"),
        "description" if body.is_none() && also.is_none() && s.owner_id.is_none() => return field("body", "Say what it is"), _ => {}
    }
    if query.is_some() && kind != "example" { return field("query", "Only examples have a query"); }
    if let Some(Some(o)) = s.owner_id { let ok: bool = sqlx::query_scalar("select exists (select 1 from memberships where org_id = cur_org() and user_id = $1 and active and role <> 'guest')").bind(o).fetch_one(&mut *tx.c).await?; if !ok { return field("owner_id", "Choose someone in your team"); } }
    let own = kind == "description" && native(c, &about).is_some(); let before = old.as_ref().map(|o| state(c, o)).or_else(|| (kind == "description").then(|| native(c, &about).flatten()).flatten().map(|b| json!({"body": b})));
    if kind == "description" { write_native(tx, c, &about, body.as_deref(), also.as_deref()).await?; }
    let from = origin(tx, &s); let name = s.from.as_deref();
    let id: Uuid = match &old {
        // Who wrote the text only changes when the text does.
        Some(o) => sqlx::query_scalar("update context_notes set about = $2, title = $3, body = coalesce($4, body), synonyms = coalesce($5, synonyms), query = $6, owner_id = case when $7 then $8 else owner_id end, origin = case when $9 then $10 else origin end, origin_name = case when $9 then $11 else origin_name end where id = $1 returning id")
            .bind(o.id).bind(&about).bind(&title).bind(if own { None } else { body.clone() }).bind(&also).bind(&query).bind(s.owner_id.is_some()).bind(s.owner_id.flatten()).bind(body.is_some()).bind(from).bind(name).fetch_one(&mut *tx.c).await?,
        None => { let n: i64 = sqlx::query_scalar("select count(*) from context_notes where deleted_at is null").fetch_one(&mut *tx.c).await?; if n >= 20_000 { return bad("There are too many notes. Remove some first."); }
            sqlx::query_scalar("insert into context_notes (about, kind, title, body, synonyms, query, owner_id, origin, origin_name) values ($1,$2,$3,$4,coalesce($5,'{}'),$6,$7,$8,$9) returning id").bind(&about).bind(&kind).bind(&title).bind(if own { String::new() } else { body.clone().unwrap_or_default() }).bind(&also).bind(&query).bind(s.owner_id.flatten()).bind(from).bind(name).fetch_one(&mut *tx.c).await? }
    };
    let n = one(tx, id).await?; let mut after = state(c, &n); if own && let Some(b) = &body { after["body"] = b.clone().into(); }
    if before.as_ref() != Some(&after) { record(tx, id, if old.is_some() || before.is_some() { "changed" } else { "added" }, before, Some(after), (&about, &kind), (from, name)).await?; }
    Ok(id)
}
async fn answer(tx: &mut Tx, id: Uuid) -> Result<Value> { let c = Catalogue::load(tx).await?; let n = one(tx, id).await?; if n.kind != "description" { return Ok(c.notes.iter().find(|x| x.id == id).map(Note::view).unwrap_or_else(|| n.view())); }
    let mut v = n.view(); v["about_name"] = json!(c.name(&n.about)); let (text, cert) = shown(&c, &n.about); v["body"] = json!(text.unwrap_or_default()); v["certified"] = cert.unwrap_or_default(); Ok(v) }
/// The description a reader sees, and whether someone stands behind it.
fn shown(c: &Catalogue, about: &str) -> (Option<String>, Option<Value>) { if let Some(m) = about.strip_prefix("metric:").and_then(|k| c.metric(k)) { (m.about.clone(), m.certified.clone()) } else if let Some(s) = c.system(about) { (s.about.clone(), s.certified.clone()) } else if let Some(t) = c.table(about) { (t.about.clone(), t.certified.clone()) } else { c.field(about).map(|(_, f)| (f.meaning.clone(), f.certified.clone())).unwrap_or_default() } }

#[derive(Deserialize)] pub struct ListQ { about: Option<String>, kind: Option<String> }
pub async fn list_h(ctx: Ctx, Params(q): Params<ListQ>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let c = Catalogue::load(&mut tx).await?; let mut all = load(&mut tx).await?; all.retain(|n| c.name(&n.about).is_some() && q.about.as_ref().is_none_or(|a| n.about == *a || n.about.starts_with(&format!("{a}."))) && q.kind.as_ref().is_none_or(|k| n.kind == *k));
    let rows: Vec<Value> = all.iter().filter(|n| n.kind == "description" || c.notes.iter().any(|x| x.id == n.id)).map(|n| { let mut v = n.view(); v["about_name"] = json!(c.name(&n.about)); if n.kind == "description" { let (t, cert) = shown(&c, &n.about); v["body"] = json!(t.unwrap_or_default()); v["certified"] = cert.unwrap_or_default(); } v }).collect();
    Ok(Json(json!({"total": rows.len(), "data": rows})))
}
pub async fn add_h(ctx: Ctx, Json(s): Json<Said>) -> Result<(StatusCode, Json<Value>)> { let mut tx = ctx.tx().await?; let c = Catalogue::load(&mut tx).await?; let id = save(&mut tx, &c, None, s).await?; let v = answer(&mut tx, id).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(v))) }
pub async fn change_h(ctx: Ctx, Path(id): Path<Uuid>, Json(s): Json<Said>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let c = Catalogue::load(&mut tx).await?; let old = one(&mut tx, id).await?; c.need(&old.about)?; save(&mut tx, &c, Some(id), s).await?; let v = answer(&mut tx, id).await?; tx.commit().await?; Ok(Json(v)) }
pub async fn remove_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> { let mut tx = ctx.tx().await?; let c = Catalogue::load(&mut tx).await?; remove(&mut tx, &c, id).await?; tx.commit().await?; Ok(StatusCode::NO_CONTENT) }
async fn remove(tx: &mut Tx, c: &Catalogue, id: Uuid) -> Result<()> {
    let n = one(tx, id).await?; may_write(tx, c, &n.about).await?;
    let before = state(c, &n); if n.kind == "description" { write_native(tx, c, &n.about, Some(""), None).await?; }
    sqlx::query("update context_notes set deleted_at = now() where id = $1").bind(id).execute(&mut *tx.c).await?;
    let from = origin(tx, &Said::default()); record(tx, id, "removed", Some(before), None, (&n.about, &n.kind), (from, None)).await
}
/// One line of many: a thing by its reference with its description, or a note by its id.
#[derive(Debug, Default, Deserialize)] #[serde(deny_unknown_fields)]
pub struct Line { #[serde(default, rename = "ref")] at: Option<String>, #[serde(default)] id: Option<Uuid>, #[serde(default)] title: Option<String>, #[serde(default)] body: Option<String>, #[serde(default)] synonyms: Option<Vec<String>>, #[serde(default, deserialize_with = "some")] owner_id: Option<Option<Uuid>>, #[serde(default)] certified: Option<bool>, #[serde(default)] remove: bool }
#[derive(Deserialize)] pub struct Many { changes: Vec<Line> }
/// Many entries at once, all or nothing. Each goes the way of a single change, with the same rights and its own line in the history.
pub async fn many_h(ctx: Ctx, Json(b): Json<Many>) -> Result<Json<Value>> {
    if b.changes.is_empty() { return field("changes", "Say what to change"); } if b.changes.len() > 200 { return field("changes", "Change at most 200 at a time"); }
    let mut tx = ctx.tx().await?; if b.changes.iter().any(|l| l.certified == Some(true)) { by_a_person(&tx)?; } let c = Catalogue::load(&mut tx).await?; let mut seen: Vec<String> = vec![]; let mut out: Vec<Value> = vec![];
    // The place in the list is said with the mistake, so it can be shown on its line.
    let wrong = |i: usize, e: Error| match e { Error::Field { field, message } => Error::Field { field: format!("changes.{i}.{field}"), message }, Error::Bad(message) => Error::Field { field: format!("changes.{i}"), message }, e => e };
    for (i, l) in b.changes.iter().enumerate() {
        let key = match (&l.at, l.id) { (Some(a), None) => a.clone(), (None, Some(id)) => id.to_string(), _ => return Err(wrong(i, Error::Bad("Send either `ref` or `id`".into()))) }; if seen.contains(&key) { return Err(wrong(i, Error::Bad("This one is in the list twice".into()))); } seen.push(key);
        let old = match (l.id, &l.at) { (Some(id), _) => { let n = one(&mut tx, id).await?; c.need(&n.about)?; Some(n) } (_, Some(a)) => { c.need(a)?; None } _ => None }; let about = old.as_ref().map(|n| n.about.clone()).or(l.at.clone()).unwrap_or_default();
        if l.remove { let Some(n) = &old else { return Err(wrong(i, Error::Bad("Only a note can be removed. Empty the description instead".into()))) }; remove(&mut tx, &c, n.id).await.map_err(|e| wrong(i, e))?; out.push(json!({"id": n.id, "ref": about, "name": c.name(&about), "removed": true})); continue; }
        if l.title.is_some() || l.body.is_some() || l.synonyms.is_some() || l.owner_id.is_some() {
            let s = Said { about: old.is_none().then(|| about.clone()), kind: old.is_none().then(|| "description".into()), title: l.title.clone(), body: l.body.clone(), synonyms: l.synonyms.clone(), owner_id: l.owner_id, ..Default::default() }; save(&mut tx, &c, l.id, s).await.map_err(|e| wrong(i, e))?; }
        out.push(json!({"id": l.id, "ref": about, "name": c.name(&about)}));
    }
    // What is agreed is the text as it is now.
    if b.changes.iter().any(|l| l.certified.is_some() && !l.remove) { let c = Catalogue::load(&mut tx).await?; for (i, l) in b.changes.iter().enumerate() { if let (Some(on), false) = (l.certified, l.remove) { certify(&mut tx, &c, l.id, l.at.as_deref(), on).await.map_err(|e| wrong(i, e))?; } } }
    tx.commit().await?; Ok(Json(json!({"changed": out.len(), "data": out})))
}
#[derive(Deserialize)] pub struct Certify { /** A note, or what a description is about. */ #[serde(default)] pub id: Option<Uuid>, #[serde(default)] pub about: Option<String>, #[serde(default = "yes")] pub certified: bool }
fn yes() -> bool { true }
/// Agents and programs read certified texts as true, so none of them can declare one. Nor can a file: a program may have sent it.
pub fn by_a_person(tx: &Tx) -> Result<()> { if matches!(tx.who.source, "api" | "import") { return Err(Error::Forbidden("Only a person can certify. Ask them to do it under Context, signed in".into())); } Ok(()) }
/// Someone says: this is right. That takes a person who is signed in; an access token may only take it back.
pub async fn certify_h(ctx: Ctx, Json(b): Json<Certify>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; if b.certified { by_a_person(&tx)?; } let c = Catalogue::load(&mut tx).await?;
    let id = certify(&mut tx, &c, b.id, b.about.as_deref(), b.certified).await?; let v = answer(&mut tx, id).await?; tx.commit().await?; Ok(Json(v))
}
async fn certify(tx: &mut Tx, c: &Catalogue, id: Option<Uuid>, about: Option<&str>, on: bool) -> Result<Uuid> {
    let id = match (id, about) { (Some(id), _) => id, (None, Some(a)) => { may_write(tx, c, a).await?; let has: Option<Uuid> = sqlx::query_scalar("select id from context_notes where about = $1 and kind = 'description' and deleted_at is null").bind(a).fetch_optional(&mut *tx.c).await?;
        match has { Some(h) => h, None if shown(c, a).0.is_none() => return field("about", "Describe it first"), None => sqlx::query_scalar("insert into context_notes (about, kind) values ($1, 'description') returning id").bind(a).fetch_one(&mut *tx.c).await? } } _ => return field("about", "Say what you certify") };
    let n = one(tx, id).await?; may_write(tx, c, &n.about).await?;
    let words = if n.kind == "description" { match c.field(&n.about) { Some((_, f)) => f.agreed(), None => shown(c, &n.about).0 }.unwrap_or_default() } else { n.words() }; if words.trim().is_empty() { return field("about", "Describe it first"); }
    sqlx::query("update context_notes set certified_by = case when $2 then cur_user() end, certified_at = case when $2 then now() end, certified_text = case when $2 then $3 end, certified_via = case when $2 and $4 then 'agent' end where id = $1").bind(id).bind(on).bind(&words).bind(tx.who.source == "api").execute(&mut *tx.c).await?;
    if n.kind == "description" { if let Some(m) = n.about.strip_prefix("metric:").and_then(|k| c.metric(k)) { crud::update(tx, crud::resource("metrics")?, m.id, json!({"certified": on})).await?; }
                if let Some(t) = c.table(&n.about).filter(|t| t.kind == "type") && let Some(id) = t.id { crud::update(tx, crud::resource("object_types")?, id, json!({"certified": on})).await?; } }
    let from = origin(tx, &Said::default()); record(tx, id, if on { "certified" } else { "uncertified" }, None, Some(json!({"body": words})), (&n.about, &n.kind), (from, None)).await?; Ok(id)
}

#[derive(Deserialize)] pub struct HistoryQ { about: Option<String>, note_id: Option<Uuid>, limit: Option<i64> }
pub async fn history_h(ctx: Ctx, Params(q): Params<HistoryQ>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let c = Catalogue::load(&mut tx).await?; if let Some(a) = &q.about { c.need(a)?; }
    let rows: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', h.id, 'note_id', h.note_id, 'about', h.about, 'kind', h.kind, 'action', h.action, 'before', h.before, 'after', h.after, 'origin', h.origin, 'origin_name', h.origin_name, 'by', (select name from users u where u.id = h.created_by), 'at', h.created_at) from context_history h where h.deleted_at is null and ($1::text is null or h.about = $1 or h.about like $1 || '.%') and ($2::uuid is null or h.note_id = $2) order by h.created_at desc, h.id limit $3").bind(&q.about).bind(q.note_id).bind(q.limit.unwrap_or(100).clamp(1, 500)).fetch_all(&mut *tx.c).await?;
    let out: Vec<Value> = rows.into_iter().filter_map(|mut r| { let at = r["about"].as_str()?.to_string();
        // What was removed outside is still told to who may bring it back, with nothing about a table of ours they can't open.
        let gone = c.writes && matches!(r["kind"].as_str(), Some("system" | "table" | "link")); let n = c.name(&at).or_else(|| gone.then(|| r["before"]["title"].as_str().or(r["after"]["title"].as_str()).map(Into::into)).flatten())?;
        for k in ["from", "to"] { for s in ["before", "after"] { if r["kind"] == "link" && r[s][k].as_str().is_some_and(|x| c.name(x).is_none() && !(gone && x.starts_with("outside:"))) { return None; } } } if r["after"]["query"]["source"].as_str().or(r["before"]["query"]["source"].as_str()).is_some_and(|s| !c.tables.iter().any(|t| t.source.as_deref() == Some(s))) { return None; } r["about_name"] = n.into(); Some(r) }).collect();
    Ok(Json(json!({"total": out.len(), "data": out})))
}
#[derive(Default, Deserialize)] pub struct Sure { #[serde(default)] anyway: bool }
/// Brings back what was there before a change, as a new change.
pub async fn restore_h(ctx: Ctx, Path(id): Path<Uuid>, Params(sure): Params<Sure>, body: Option<Json<Sure>>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let c = Catalogue::load(&mut tx).await?;
    let sure = Sure { anyway: sure.anyway || body.is_some_and(|b| b.0.anyway) }; let formula: Option<(String, Option<Value>)> = sqlx::query_as("select about, before from context_history where id = $1 and deleted_at is null and note_id is null and kind = 'formula'").bind(id).fetch_optional(&mut *tx.c).await?;
    if let Some((about, before)) = formula { c.need(&about)?; let b = before.ok_or_else(|| Error::Bad("There was nothing before this change. Delete the formula instead.".into()))?; let f = c.field(&about).and_then(|(_, f)| f.id).ok_or_else(|| not_found("formula"))?; kept::back(&mut tx, f, &b, sure.anyway).await?; let c = Catalogue::load(&mut tx).await?; let v = json!({"about": about, "kind": "formula", "about_name": c.name(&about), "body": shown(&c, &about).0.unwrap_or_default()}); tx.commit().await?; return Ok(Json(v)); }
    let other: Option<(String, String, Option<Value>, Option<Value>)> = sqlx::query_as("select about, kind, before, after from context_history where id = $1 and deleted_at is null and note_id is null and kind in ('system', 'table', 'link')").bind(id).fetch_optional(&mut *tx.c).await?;
    if let Some((about, kind, before, after)) = other { if about.starts_with("outside:") && c.name(&about).is_none() && !about.splitn(3, ':').nth(1).is_some_and(|k| c.system(&format!("system:{k}")).is_some()) { return Err(not_found("change")); } let b = before.ok_or_else(|| Error::Bad("There was nothing before this change. Remove it instead.".into()))?; let v = super::outside::back(&mut tx, &c, &kind, &about, &b, after.as_ref()).await?; tx.commit().await?; return Ok(Json(v)); }
    let (note, about, kind, before): (Uuid, String, String, Option<Value>) = sqlx::query_as("select note_id, about, kind, before from context_history where id = $1 and deleted_at is null and note_id is not null").bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("change"))?;
    may_write(&mut tx, &c, &about).await?; let b = before.ok_or_else(|| Error::Bad("There was nothing before this change. Delete the note instead.".into()))?;
    let clash = kind == "description" && sqlx::query_scalar::<_, bool>("select exists (select 1 from context_notes where about = $1 and kind = 'description' and deleted_at is null and id <> $2)").bind(&about).bind(note).fetch_one(&mut *tx.c).await?;
    if !clash { sqlx::query("update context_notes set deleted_at = null where id = $1").bind(note).execute(&mut *tx.c).await?; } let target = if clash { None } else { Some(note) };
    let s = Said { about: Some(about.clone()), kind: Some(kind.clone()), title: b["title"].as_str().map(Into::into), body: Some(b["body"].as_str().unwrap_or_default().into()), synonyms: serde_json::from_value(b["synonyms"].clone()).ok(), query: Some(b["query"].clone()).filter(|q| !q.is_null()), owner_id: Some(b["owner_id"].as_str().and_then(|x| x.parse().ok())), ..Default::default() };
    let id = save(&mut tx, &c, target, s).await?; let v = answer(&mut tx, id).await?; tx.commit().await?; Ok(Json(v))
}

/// A first draft from the facts, for a person to accept or change. It says only what the data shows.
pub fn suggest(c: &Catalogue, at: &str, t: Option<&Table>) -> Option<Value> {
    if let Some(m) = at.strip_prefix("metric:").and_then(|k| c.metric(k)) { return Some(json!({"about": at, "body": format!("{}.", m.definition), "because": ["Written from the metric's definition"]})); }
    let mut because: Vec<String> = vec![];
    if let Some(t) = t.filter(|t| t.at == at) {
        let names = |f: &dyn Fn(&&super::catalogue::Field) -> bool| t.fields.iter().filter(f).take(4).map(|f| f.name.to_lowercase()).collect::<Vec<_>>().join(", ");
        let one = t.row.to_lowercase(); let key = names(&|f| matches!(f.raw.as_str(), "status" | "dropdown" | "enum" | "people" | "date" | "timeline" | "money" | "number") && !f.sub); let mut s = format!("One row is one {one}{}.", t.place.as_deref().filter(|p| !p.is_empty()).map(|p| format!(" in {p}")).unwrap_or_default());
        if !key.is_empty() { s.push_str(&format!(" It keeps track of {key}.")); because.push("From its fields".into()); }
        let to: Vec<String> = c.links.iter().filter(|l| l.from == at).filter_map(|l| c.table(&l.to)).map(|t| t.name.clone()).filter(|n| n != "People").collect::<std::collections::BTreeSet<_>>().into_iter().take(3).collect(); if !to.is_empty() { s.push_str(&format!(" Connected to {}.", to.join(", "))); because.push("From its links".into()); }
        let fill: Vec<&str> = c.flows.iter().filter(|f| f.table == at && matches!(f.kind, "form" | "import")).map(|f| f.name.as_str()).take(2).collect(); if !fill.is_empty() { s.push_str(&format!(" New rows come from {}.", fill.iter().map(|f| format!("“{f}”")).collect::<Vec<_>>().join(" and "))); because.push("From what fills it".into()); }
        return Some(json!({"about": at, "body": s, "because": because}));
    }
    let (t, f) = c.field(at).map(|(t, f)| (t.clone(), f.clone()))?; let f = t.fields.iter().find(|x| x.at == at).unwrap_or(&f); let row = if t.kind == "business" { crate::insight::ontology::singular(&t.at).replace('_', " ") } else { t.row.to_lowercase() };
    // The same field described elsewhere is the best source there is.
    if let Some((o, x)) = c.tables.iter().flat_map(|t| t.fields.iter().map(move |f| (t, f))).filter(|(o, x)| o.at != t.at && o.kind != "type" && x.name.eq_ignore_ascii_case(&f.name) && x.raw == f.raw && x.meaning.is_some()).max_by_key(|(o, x)| (x.certified.is_some(), o.weight)) { return Some(json!({"about": at, "body": x.meaning, "because": [format!("“{}” means this in {}", x.name, o.name)]})); }
    let mut s = if let Some(w) = &f.worked_out { because.push("From how it is worked out".into()); format!("{} of the {row}. {w}.", f.name) } else { match f.raw.as_str() {
        "status" | "dropdown" => { let l: Vec<String> = f.choices.iter().take(6).map(|c| c.label.clone()).collect(); let done: Vec<&str> = f.choices.iter().filter(|c| c.done).map(|c| c.label.as_str()).collect(); because.push("From its choices".into()); format!("{} of the {row}{}.{}", f.name, if l.is_empty() { String::new() } else { format!(": {}", l.join(", ")) }, if done.is_empty() { String::new() } else { format!(" {} {} as finished.", done.join(" and "), if done.len() == 1 { "counts" } else { "count" }) }) }
        "people" => format!("Who the {row} belongs to: {}.", f.name.to_lowercase()), "date" => format!("Day of the {row}: {}.", f.name.to_lowercase()), "timeline" => format!("When the {row} starts and ends."), "checkbox" => format!("Whether the {row} is {}.", f.name.to_lowercase()), "relation" | "record" => format!("{} the {row} is connected to.", f.links_to.as_deref().and_then(|l| c.name(l)).unwrap_or_else(|| f.name.clone())), "number" if f.unit.is_some() => format!("{} of the {row}, in {}.", f.name, f.unit.as_deref().unwrap_or_default()),
        // A name says nothing new about itself, so there is no draft.
        _ => return None } };
    let from: Vec<String> = c.flows.iter().filter(|x| x.table == t.at && x.fields.contains(&f.key) && x.kind != "form").map(|x| format!("“{}”", x.name)).take(2).collect(); if !from.is_empty() && f.worked_out.is_none() { s.push_str(&format!(" Filled by {}.", from.join(" and "))); because.push("From what fills it".into()); }
    if because.is_empty() { because.push("From its name and type".into()); } Some(json!({"about": at, "body": s, "because": because}))
}
