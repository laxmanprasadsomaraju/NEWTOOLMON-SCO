//! Checks an automation when it is saved, against the rights of whoever saves it. Automations run without a user present,
//! so this is where "you can't automate what you couldn't do yourself" is enforced.
use super::catalog::{self, ACTIONS, F, Spec, TRIGGERS};
use crate::{crud, ctx::{App, Tx}, egress, error::{Error, Result, field}, platform::{self, notify}};
use keystead_core::{caps::Access, filter::Filter, filter_eval, recur, registry};
use serde_json::{Map, Value, json};
use uuid::Uuid;

/// Words that stand for people relative to the item.
pub const PEOPLE_WORDS: &[&str] = &["assignees", "creator", "actor", "subscribers"];
/// Computed by the system; automations can read but not write them.
pub const READONLY_COLUMNS: &[&str] = &["formula", "mirror", "rollup", "auto_number", "item_id", "created_log", "updated_log", "time_tracking", "file", "button"];

#[derive(Clone)] pub struct Column { pub key: String, pub ty: String, pub settings: Value, pub scope: String }
pub async fn columns(tx: &mut Tx, board: Uuid) -> Result<Vec<Column>> {
    let rows: Vec<(String, String, Value, String)> = sqlx::query_as("select key, type, settings, scope from columns where board_id = $1 and deleted_at is null order by position").bind(board).fetch_all(&mut *tx.c).await?;
    Ok(rows.into_iter().map(|(key, ty, settings, scope)| Column { key, ty, settings, scope }).collect())
}
/// An option's id, given its id or its label.
pub fn option_id(settings: &Value, v: &Value) -> Option<String> {
    let want = v.as_str()?;
    let options = settings["options"].as_array()?;
    options.iter().find(|o| o["id"] == want).or_else(|| options.iter().find(|o| o["label"].as_str().is_some_and(|l| l.eq_ignore_ascii_case(want)))).and_then(|o| o["id"].as_str()).map(str::to_string)
}

pub struct Definition { pub trigger: Value, pub conditions: Value, pub actions: Value }

/// Returns the definition with labels resolved to ids, ready to store.
pub async fn check(app: &App, tx: &mut Tx, board: Option<Uuid>, mut d: Definition) -> Result<Definition> {
    match board {
        Some(b) => may_automate(tx, b).await?,
        None => if !tx.who.manages() { return Err(Error::Forbidden("Only managers can create automations that aren't on a board".into())); },
    }
    let ty = d.trigger["type"].as_str().unwrap_or("").to_string();
    let Some(spec) = catalog::find(&TRIGGERS, &ty) else { return field("trigger", format!("Unknown trigger `{ty}`")) };
    if spec.scope == "board" && board.is_none() { return field("board_id", "This trigger needs a board"); }
    if spec.scope == "global" && board.is_some() { return field("board_id", "This trigger isn't tied to a board"); }
    let mut c = Check::new(app, tx, board);
    c.step(spec, &mut d.trigger, "trigger").await?;
    if ty == "every" { recur::next_slot(&d.trigger, chrono::Utc::now().naive_utc()).map_err(|m| Error::Field { field: "trigger".into(), message: m })?; }
    c.trigger_resource = d.trigger["resource"].as_str().map(str::to_string);
    c.conditions(&d.conditions).await?;

    let Some(actions) = d.actions.as_array_mut() else { return field("actions", "Actions must be a list") };
    if actions.is_empty() { return field("actions", "Add at least one action"); }
    if actions.len() > 25 { return field("actions", "Use at most 25 actions"); }
    c.writing = true;
    for (i, a) in actions.iter_mut().enumerate() {
        let at = format!("actions.{i}");
        let ty = a["type"].as_str().unwrap_or("").to_string();
        let Some(spec) = catalog::find(&ACTIONS, &ty) else { return field(&at, format!("Unknown action `{ty}`")) };
        let on_created = a["target"] == "created";
        if a["target"] == "each" { return field(&format!("{at}.target"), "Only a workflow can repeat steps"); }
        if spec.item && on_created && c.created.is_none() { return field(&format!("{at}.target"), "No earlier step creates an item"); }
        // A webhook brings no item along, even on a board.
        if spec.item && !on_created && (board.is_none() || d.trigger["type"] == "webhook_received") { return field(&at, "There is no item here yet; add a step that creates one, and apply this to it"); }
        c.step(spec, a, &at).await?;
        match ty.as_str() {
            "create_item" => { let b = a["board_id"].as_str().and_then(|s| s.parse().ok()).or(board); if b.is_none() { return field(&format!("{at}.board_id"), "Choose a board"); } c.created = b; }
            "create_subitem" | "duplicate_item" if !on_created => c.created = board,
            _ => {}
        }
    }
    if let Some(b) = board && let Some(h) = hidden_in(c.tx, b, &format!("{}{}{}", d.trigger, d.conditions, d.actions)).await? { return field("conditions", format!("You don't have access to column `{h}`")); }
    Ok(d)
}
/// A column hidden from the author must not come out through a message or a condition.
pub async fn hidden_in(tx: &mut Tx, board: Uuid, text: &str) -> Result<Option<String>> {
    Ok(platform::hidden_columns(tx, board).await?.into_iter().find(|h| text.contains(&format!("\"{h}\"")) || text.contains(&format!("{{column.{h}}}"))))
}
/// Who may add automations to a board: its editors, or only owners where the structure is locked down.
pub async fn may_automate(tx: &mut Tx, board: Uuid) -> Result<()> {
    platform::need_board_editor(tx, board).await?;
    let open: bool = sqlx::query_scalar("select permissions = 'edit' from boards where id = $1 and deleted_at is null").bind(board).fetch_optional(&mut *tx.c).await?.unwrap_or(false);
    if open || platform::board_access(tx, board).await? == "owner" { Ok(()) } else { Err(Error::Forbidden("Only the board's owners can change its automations".into())) }
}

/// What a repeat is at: an item on a board (if it is always the same one), or a record.
#[derive(Clone)] pub(super) enum Each { Item(Option<Uuid>), Record(String) }
pub(super) struct Check<'a> { pub app: &'a App, pub tx: &'a mut Tx, pub home: Option<Uuid>, /** board of the item an earlier step made */ pub created: Option<Uuid>, pub trigger_resource: Option<String>, pub each: Option<Each>, pub writing: bool }
impl<'a> Check<'a> { pub fn new(app: &'a App, tx: &'a mut Tx, home: Option<Uuid>) -> Self { Check { app, tx, home, created: None, trigger_resource: None, each: None, writing: false } } }
impl Check<'_> {
    pub(super) async fn step(&mut self, spec: &Spec, v: &mut Value, at: &str) -> Result<()> {
        let Some(m) = v.as_object_mut() else { return field(at, "Must be an object") };
        m.retain(|_, v| !v.is_null());
        if let Some(k) = m.keys().find(|k| *k != "type" && !spec.fields.iter().any(|f| f.name == *k)) { return field(&format!("{at}.{k}"), format!("`{}` has no setting `{k}`", spec.ty)); }
        for f in &spec.fields {
            let here = format!("{at}.{}", f.name);
            let Some(x) = m.get(f.name).cloned() else { if f.required { return field(&here, format!("{} is required", f.label)); } continue; };
            if let Some(better) = self.value(f, &x, m, &here).await? { m.insert(f.name.into(), better); }
        }
        Ok(())
    }
    /// The board whose columns and groups a step talks about.
    fn board(&self, m: &Map<String, Value>) -> Option<Uuid> {
        m.get("board_id").and_then(Value::as_str).and_then(|s| s.parse().ok()).or(match m.get("target").and_then(Value::as_str) { Some("created") => self.created, Some("each") => match self.each { Some(Each::Item(b)) => b, _ => None }, _ => self.home })
    }
    async fn value(&mut self, f: &F, x: &Value, m: &Map<String, Value>, at: &str) -> Result<Option<Value>> {
        let s = x.as_str();
        let id = s.and_then(|s| s.parse::<Uuid>().ok());
        let wrong = |what: &str| field(at, format!("{} {what}", f.label));
        match f.ty {
            "text" | "long" => if !s.is_some_and(|s| s.len() <= 20_000 && !(f.required && s.trim().is_empty())) { return wrong("must be text"); },
            "number" => if !x.as_f64().is_some_and(|n| n.abs() < 1e12) { return wrong("must be a number"); },
            "time" => { if let Err(e) = recur::time_of(&json!({"at": x}), "at", (0, 0)) { return field(at, e); } }
            "bool" => if !x.is_boolean() { return wrong("must be true or false"); },
            "field" => {
                let Some(r) = m.get("resource").and_then(Value::as_str).and_then(registry::get) else { return wrong("needs a record type") };
                let name = s.unwrap_or("");
                let ok = if name.starts_with("custom.") || name == "custom" { f.of.is_empty() } else { r.field(name).is_some_and(|x| f.of.is_empty() || matches!(x.kind, registry::Kind::Date)) };
                if !ok { return wrong("isn't a field of that record type that fits here"); }
            }
            "enum" => if !s.is_some_and(|s| f.of.contains(&s)) { return wrong(&format!("must be one of {}", f.of.join(", "))); },
            "url" => { egress::check_url(self.app, s.unwrap_or("")).map_err(|e| Error::Field { field: at.into(), message: e.to_string() })?; }
            "json" | "value" => if x.to_string().len() > 50_000 { return wrong("is too long"); },
            "user" => { let ok = match id { Some(u) => crud::check_ref(self.tx, "users", u).await?, None => false }; if !ok { return wrong("must be a member"); } }
            "plans" => { let l: Vec<Uuid> = x.as_array().into_iter().flatten().filter_map(|p| p.as_str()?.parse().ok()).collect(); let n: i64 = sqlx::query_scalar("select count(*) from onboarding_plans where id = any($1) and status = 'live' and deleted_at is null").bind(&l).fetch_one(&mut *self.tx.c).await?; if !x.is_array() || n as usize != l.len() || l.len() != x.as_array().map_or(0, Vec::len) { return wrong("must be published plans"); } }
            "users" => {
                let list = match x { Value::Array(a) => a.clone(), o => vec![o.clone()] };
                if list.is_empty() { return wrong("is required"); }
                for p in &list {
                    let raw = p.as_str().or_else(|| p["id"].as_str()).unwrap_or("");
                    if PEOPLE_WORDS.contains(&raw) && f.name != "user_ids" { continue; }
                    if p["kind"] == "role" { if notify::ROLES.contains(&raw) && f.name != "user_ids" { continue; } return wrong("names a role that doesn't exist"); }
                    let ok = match raw.parse::<Uuid>() { Ok(u) => crud::check_ref(self.tx, if p["kind"] == "team" { "teams" } else { "users" }, u).await?, Err(_) => false };
                    if !ok { return wrong("contains someone who isn't a member"); }
                }
                return Ok(Some(Value::Array(list)));
            }
            "board" => { let Some(b) = id else { return wrong("must be a board") }; platform::need_board_editor(self.tx, b).await.map_err(|e| Error::Field { field: at.into(), message: e.to_string() })?; }
            "group" => {
                let ok: bool = sqlx::query_scalar("select exists(select 1 from groups where id = $1 and board_id = $2 and deleted_at is null)").bind(id).bind(self.board(m)).fetch_one(&mut *self.tx.c).await?;
                if !ok { return wrong("isn't on that board"); }
            }
            "column" => {
                let Some(c) = self.column(m, |c| c.key == s.unwrap_or("")).await? else { return wrong("isn't on that board") };
                if !f.of.is_empty() && !f.of.contains(&c.ty.as_str()) { return wrong(&format!("must be a {} column", f.of.join(" or "))); }
                if self.writing && READONLY_COLUMNS.contains(&c.ty.as_str()) { return wrong("is calculated and can't be set"); }
            }
            "status_value" => {
                // With no column chosen the value belongs to the board's first status column.
                let key = m.get("column").and_then(Value::as_str);
                let c = self.column(m, |c| key.map_or(c.ty == "status", |k| c.key == k)).await?;
                let Some(id) = c.and_then(|c| option_id(&c.settings, x)) else { return wrong("isn't one of the column's options") };
                return Ok(Some(id.into()));
            }
            "resource" => {
                let Some(r) = s.and_then(registry::get) else { return wrong("isn't a known record type") };
                self.tx.who.need_on(r, if self.writing { Access::Write } else { Access::Read })?;
            }
            "fields" => {
                let r = m.get("resource").and_then(Value::as_str).and_then(registry::get);
                let (Some(r), Some(v)) = (r, x.as_object()) else { return wrong("must be an object") };
                if let Some(k) = v.keys().find(|k| *k != "custom" && r.field(k).is_none_or(|f| f.readonly)) { return field(at, format!("{} has no field `{k}` that can be set", r.label)); }
            }
            "cells" | "subcells" => {
                let Some(v) = x.as_object() else { return wrong("must be an object") };
                let Some(b) = self.board(m) else { return Ok(None) };
                let cols = columns(self.tx, b).await?;
                let scope = if f.ty == "subcells" { "subitem" } else { "item" };
                if let Some(k) = v.keys().find(|k| !cols.iter().any(|c| c.key == **k && c.scope == scope && !READONLY_COLUMNS.contains(&c.ty.as_str()))) { return field(at, format!("There is no column `{k}` that can be set")); }
            }
            t => return Err(anyhow::anyhow!("catalog type {t}").into()),
        }
        Ok(None)
    }
    async fn column(&mut self, m: &Map<String, Value>, pick: impl Fn(&Column) -> bool) -> Result<Option<Column>> { let Some(b) = self.board(m) else { return Ok(None) }; Ok(columns(self.tx, b).await?.into_iter().find(pick)) }

    pub(super) async fn conditions(&mut self, v: &Value) -> Result<()> { let (r, b) = (self.trigger_resource.clone(), self.home); self.conditions_on(v, r.as_deref(), b).await }
    /// Conditions about a record of that type, or an item on that board.
    pub(super) async fn conditions_on(&mut self, v: &Value, resource: Option<&str>, board: Option<Uuid>) -> Result<()> {
        let invalid = |m: String| Error::Field { field: "conditions".into(), message: m };
        let f = Filter::parse(v).map_err(invalid)?;
        let known: Vec<String> = match (resource, board) {
            (Some(r), _) => registry::get(r).map(|r| r.fields.iter().map(|f| f.name.to_string()).collect::<Vec<_>>()).unwrap_or_default().into_iter().chain(super::engine::FIGURES.iter().filter(|f| f.0 == r).map(|f| f.1.to_string())).collect(),
            (None, Some(b)) => columns(self.tx, b).await?.into_iter().map(|c| c.key).chain(["name", "group_id", "parent_id"].map(String::from)).collect(),
            _ => vec![],
        };
        for name in filter_eval::fields(&f) { if !known.iter().any(|k| k == name) && !matches!(name, "id" | "created_at" | "updated_at" | "created_by") && !name.starts_with("custom.") && !name.starts_with("payload.") { return field("conditions", format!("Unknown field `{name}`")); } }
        // Catches malformed ranges now rather than on every run.
        filter_eval::matches(&f, &|_| Value::Null, chrono::Utc::now().date_naive()).map_err(invalid)?;
        Ok(())
    }
}
