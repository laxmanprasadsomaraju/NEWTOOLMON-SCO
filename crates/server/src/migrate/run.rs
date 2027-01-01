//! Writes staged rows. Structure first (boards, groups, columns), then rows in short transactions with a savepoint
//! each, then links between rows that may have been created in any order. Rerunning finds earlier rows through
//! `external_ids` and only touches what differs.
use crate::boards;
use super::{Col, Comment, Row, Table, ext, services, suggest, twins::{self, Existing, Names, Unsure, Verdict}, values::{self, CELL_TYPES, People, text}};
use crate::{crud, ctx::{App, Tx, Who, hash_token}, duplicates, error::{Error, Result, field}};
use keystead_core::{caps::{Access, Module}, infer::slug, registry::{self, Kind, Resource}};
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use uuid::Uuid;

const CHUNK: i64 = 200;
const MAX_ERRORS: usize = 1000;
const MAX_OPTIONS: usize = 500;
const MAX_GROUPS: usize = 500;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Mapping { #[serde(default)] pub tables: BTreeMap<String, TableMap>, #[serde(default)] pub people: HashMap<String, Option<Uuid>> }
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TableMap {
    #[serde(default)] pub target: Option<String>, #[serde(default)] pub board_id: Option<Uuid>, #[serde(default)] pub workspace_id: Option<Uuid>, #[serde(default)] pub board_name: Option<String>,
    /// 03/04 is March 4th.
    #[serde(default)] pub month_first: Option<bool>,
    /// Update existing records whose value in this field is the same, instead of adding new ones.
    #[serde(default)] pub match_by: Option<String>,
    #[serde(default)] pub columns: BTreeMap<String, ColMap>,
    /// When a record already exists: `update` it (the default), `skip` the row, `create` another, or `ask`.
    #[serde(default)] pub existing: Option<Existing>,
    /// Answers by row number: `create`, `skip`, the id of the record it is, or `row:12` for one earlier in the file.
    #[serde(default)] pub decisions: BTreeMap<String, String>,
    /// Rows that only look like something: added as new with a warning unless this is `skip`.
    #[serde(default)] pub unsure: Option<Unsure>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ColMap { Short(String), Full { target: String, #[serde(default, rename = "type")] ty: Option<String> } }

/// A table with every choice made and checked.
pub struct Plan { pub no: i32, pub table: Table, pub target: String, pub map: TableMap }

const ROLES: &[&str] = &["name", "group", "parent", "id", "description"];

/// Combines the user's choices with the suggestions and rejects what can't work, naming the table and column.
pub async fn plan(tx: &mut Tx, job: &Value, m: &Mapping) -> Result<Vec<Plan>> {
    let tables: Vec<Table> = serde_json::from_value(job["tables"].clone()).map_err(anyhow::Error::from)?;
    if let Some(n) = m.tables.keys().find(|n| !tables.iter().any(|t| t.name == **n)) { return field(n, format!("This import has no table “{n}”")); }
    let mut out = vec![];
    for (i, mut t) in tables.into_iter().enumerate() {
        let map = match m.tables.get(&t.name) { Some(x) => x.clone(), None if m.tables.is_empty() => TableMap::default(), None => continue };
        let target = map.target.clone().unwrap_or_else(|| t.target.clone());
        if target == "skip" || t.rows == 0 { continue; }
        let targets = suggest::columns(tx, &t, &target, map.board_id).await?;
        if let Some(c) = map.columns.keys().find(|c| !t.cols.iter().any(|x| x.name == **c)) { return field(c, format!("“{}” has no column “{c}”", t.name)); }
        let admin = tx.who.can(Module::Admin, Access::Write);
        for (c, to) in t.cols.iter_mut().zip(targets) {
            let said = map.columns.get(&c.name);
            c.target = match said { Some(ColMap::Short(s)) => s.clone(), Some(ColMap::Full { target, .. }) => target.clone(), None => to };
            if let Some(ColMap::Full { ty: Some(ty), .. }) = said && *ty != c.ty { c.ty = ty.clone(); if !matches!(ty.as_str(), "status" | "dropdown" | "tags") { c.settings = json!({}); } }
            if let Some(b) = map.month_first { c.format.month_first = b; }
            // Custom fields are an admin's decision: don't fail an import over ones nobody asked for.
            if target != "board" && c.target == "new" && !admin { if said.is_some() { return field(&c.name, "Only admins can add custom fields. Map this column to a field or skip it."); } c.target = "skip".into(); }
        }
        let mut seen = HashSet::new();
        for c in &t.cols { if !matches!(c.target.as_str(), "skip" | "new" | "comment") && !c.sub && !seen.insert(c.target.as_str()) { return field(&c.name, format!("In “{}”, two columns are mapped to `{}`", t.name, c.target)); } }
        if target == "board" { check_board(tx, &t, &map).await?; } else { check_resource(tx, &t, &target, &map)?; }
        out.push(Plan { no: i as i32, table: t, target, map });
    }
    if out.is_empty() { return Err(Error::Bad("Choose at least one table to import".into())); }
    // Referenced records come before the ones that refer to them.
    out.sort_by_key(|p| rank(&p.target));
    Ok(out)
}
fn rank(target: &str) -> usize {
    let at = |k: &str| registry::REGISTRY.iter().position(|r| r.key == k).unwrap_or(0) * 2;
    match target { "board" => at("project_phases") + 1, "products" => at("contacts") + 1, t => at(t) }
}
async fn check_board(tx: &mut Tx, t: &Table, map: &TableMap) -> Result<()> {
    if !t.cols.iter().any(|c| c.target == "name") { return field("name", format!("Choose which column of “{}” is the item name", t.name)); }
    let keys: Vec<String> = match map.board_id {
        Some(b) => {
            let a: String = sqlx::query_scalar("select board_access($1)").bind(b).fetch_one(&mut *tx.c).await?;
            match a.as_str() { "owner" | "editor" => {} "none" => return field("board_id", "That board doesn't exist"), _ => return field("board_id", "You can only view that board") }
            sqlx::query_scalar("select key from columns where board_id = $1 and scope = 'item' and deleted_at is null").bind(b).fetch_all(&mut *tx.c).await?
        }
        None => vec![],
    };
    for c in &t.cols {
        if c.target == "new" { if !CELL_TYPES.contains(&c.ty.as_str()) && !(c.ty == "file" && t.files > 0) { return field(&c.name, format!("A column of type `{}` can't be imported. Use one of {}.", c.ty, CELL_TYPES.join(", "))); } continue; }
        if ROLES.contains(&c.target.as_str()) || matches!(c.target.as_str(), "comment" | "skip") { continue; }
        if !keys.contains(&c.target.strip_prefix("field:").unwrap_or(&c.target).to_string()) { return field(&c.name, format!("The board has no column `{}`", c.target)); }
    }
    Ok(())
}
/// Targets that aren't fields themselves but become some.
fn virtual_target(resource: &str, t: &str) -> bool { matches!((resource, t), ("contacts", "name") | ("time_entries", "hours") | ("documents", "lines" | "paid")) }
fn check_resource(tx: &Tx, t: &Table, target: &str, map: &TableMap) -> Result<()> {
    let r = crud::resource(target)?; tx.who.need_on(r, Access::Write)?;
    for c in &t.cols {
        if matches!(c.target.as_str(), "id" | "new" | "skip") || virtual_target(target, &c.target) { continue; }
        let ok = match c.target.strip_prefix("line:") { Some(f) if target == "documents" => registry::get("document_lines").and_then(|l| l.field(f)).is_some_and(|f| !f.readonly && f.name != "document_id"), Some(_) => false, None => r.field(&c.target).is_some_and(|f| !f.readonly) };
        if !ok { return field(&c.name, format!("{} have no field `{}`", r.label, c.target)); }
    }
    let has = |f: &str| t.cols.iter().any(|c| c.target == f);
    for f in r.fields.iter().filter(|f| f.required) {
        if !has(f.name) && !matches!((target, f.name), ("documents", "kind")) && !(target == "contacts" && has("name")) { return field(f.name, format!("Choose which column of “{}” is the {}", t.name, f.name.trim_end_matches("_id").replace('_', " "))); }
    }
    for (row, d) in &map.decisions {
        let n: usize = row.parse().unwrap_or(0); let earlier = d.strip_prefix("row:").map(|x| x.parse::<usize>().is_ok_and(|x| x > 0 && x < n));
        if n == 0 || n > t.rows || !(matches!(d.as_str(), "create" | "skip") || earlier == Some(true) || (earlier.is_none() && d.parse::<Uuid>().is_ok())) { return field("decisions", format!("Row {row} of “{}”: say create, skip, the id of a record, or row:N for an earlier row", t.name)); }
    }
    if let Some(b) = &map.match_by && !has(b) { return field("match_by", format!("No column is mapped to `{b}`")); }
    Ok(())
}

/// A board column being filled, with its options by lower-case label.
#[derive(Clone, Debug, Default)]
struct BoardCol { id: Uuid, key: String, ty: String, settings: Value, options: HashMap<String, String> }
impl BoardCol {
    fn new(v: &Value) -> BoardCol {
        let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
        let mut c = BoardCol { id: s("id").parse().unwrap_or_default(), key: s("key"), ty: s("type"), settings: v["settings"].clone(), options: HashMap::new() }; c.index(); c
    }
    fn index(&mut self) { self.options = self.settings["options"].as_array().into_iter().flatten().filter_map(|o| Some((o["label"].as_str()?.trim().to_lowercase(), o["id"].as_str()?.to_string()))).collect(); }
    /// Text only: tags and multi-dropdowns hold lists, status and single dropdowns one id.
    fn many(&self) -> bool { self.ty == "tags" || (self.ty == "dropdown" && self.settings["multiple"] == true) }
}
#[derive(Default)]
struct BoardPlan { id: Uuid, item: HashMap<String, BoardCol>, sub: HashMap<String, BoardCol>, groups: HashMap<String, Uuid>, first_group: Option<Uuid> }

/// A link whose other end may not exist yet.
enum Late { Cell { row: i32, item: Uuid, board: usize, col: BoardCol, name: String, value: Value }, Field { row: i32, resource: &'static Resource, id: Uuid, field: &'static str, to: &'static str, value: Value } }

/// A file to copy once everything it belongs to is in. `key` is its outside id.
struct Want { table: String, row: i32, ty: &'static str, on: Uuid, column: Option<String>, label: Option<String>, key: String, id: String, name: String }

struct Run {
    app: App, who: Who, job: Uuid, source: String, people: People, currency: String,
    stats: Stats, errors: Vec<Value>, warned: HashSet<String>,
    late: Vec<(usize, Late)>,
    /// Ids and titles found while resolving links. Emptied whenever a savepoint rolls back, as it may hold undone rows.
    cache: HashMap<(String, String), Uuid>,
    /// Ids that generic files use for their own rows, so one sheet can refer to another.
    local: HashMap<(String, String), Uuid>,
    /// Company names behind the file's own ids.
    names: Names,
    rules: HashMap<&'static str, duplicates::Rules>,
    files: Vec<Want>,
    /// Records this run has written, and which row of which table wrote them: another row for one of them is its twin.
    written: HashMap<Uuid, (i32, i32)>, by_row: HashMap<(i32, i32), Uuid>,
}
#[derive(Default, Clone, Serialize)] struct Stats { total: usize, processed: usize, created: usize, updated: usize, skipped: usize, failed: usize, warnings: usize, files: usize, files_total: usize }
#[derive(PartialEq, Clone, Copy)] enum Did { Created, Updated, Same }
/// What became of a row that isn't known by its id.
enum Fate { New, Is(Uuid), Out }

pub async fn execute(app: App, who: Who, job: Uuid, source: String, m: Mapping, plans: Vec<Plan>) -> Result<()> {
    let mut tx = Tx::begin(&app.pool, who.clone()).await?;
    let mut people = People::load(&mut tx).await?; people.choose(&m.people);
    let currency: String = sqlx::query_scalar("select base_currency from orgs where id = cur_org()").fetch_one(&mut *tx.c).await?;
    let total = plans.iter().map(|p| p.table.rows).sum();
    let names = twins::names(&mut tx, job, &plans).await?;
    let mut r = Run { names, rules: HashMap::new(), written: HashMap::new(), by_row: HashMap::new(), app, who, job, source, people, currency, stats: Stats { total, ..Default::default() }, errors: vec![], warned: HashSet::new(), late: vec![], files: vec![], cache: HashMap::new(), local: HashMap::new() };
    // Boards first, all of them: connected-board columns need the ids of the others.
    let mut boards: Vec<BoardPlan> = vec![];
    for p in &plans { boards.push(if p.target == "board" { BoardPlan { id: r.board(&mut tx, p).await?, ..Default::default() } } else { BoardPlan::default() }); }
    for (p, b) in plans.iter().zip(&mut boards) { if p.target == "board" { r.structure(&mut tx, p, b).await?; } }
    r.save(&mut tx, "running").await?; tx.commit().await?;
    for (i, p) in plans.iter().enumerate() { if p.target == "board" { r.items(i, p, &boards[i]).await?; } else { r.records(i, p).await?; } }
    r.links(&plans, &boards).await?;
    r.copy_files().await?;
    let mut tx = Tx::begin(&r.app.pool, r.who.clone()).await?;
    r.save(&mut tx, "done").await?; tx.commit().await
}

/// Downloads a file, trying again when that may help.
async fn fetch(app: App, url: String, name: String) -> std::result::Result<boards::files::Staged, String> {
    for wait in [1, 4, 0] {
        match boards::files::stage_url(&app, &url, &name, boards::files::MAX_BYTES).await { Ok(s) => return Ok(s), Err(Error::Bad(_) | Error::Unchecked) if wait > 0 => tokio::time::sleep(std::time::Duration::from_secs(wait)).await, Err(e) => return Err(message(&e)) }
    }
    unreachable!("the last try returns")
}

/// `set`, then `ok` to keep what followed or `undo` to drop it.
async fn savepoint(tx: &mut Tx, cmd: &str) -> Result<()> { sqlx::query(match cmd { "set" => "savepoint row", "ok" => "release savepoint row", _ => "rollback to savepoint row" }).execute(&mut *tx.c).await?; Ok(()) }
fn message(e: &Error) -> String { let (s, _, m, _) = e.parts(); if s.is_server_error() { tracing::warn!(error = ?e, "import row failed"); } m }

impl Run {
    fn fail(&mut self, table: &str, row: i32, column: Option<&str>, message: String) { self.stats.failed += 1; if self.errors.len() < MAX_ERRORS { self.errors.push(json!({"table": table, "row": row + 1, "column": column, "message": message, "severity": "error"})); } }
    /// The same complaint about the same column is reported once, with the first row it was seen on.
    fn warn(&mut self, table: &str, row: i32, column: Option<&str>, message: String) { self.stats.warnings += 1; if self.errors.len() < MAX_ERRORS && self.warned.insert(format!("{table}\u{1f}{column:?}\u{1f}{message}")) { self.errors.push(json!({"table": table, "row": row + 1, "column": column, "message": message, "severity": "warning"})); } }
    fn count(&mut self, d: Did) { match d { Did::Created => self.stats.created += 1, Did::Updated => self.stats.updated += 1, Did::Same => self.stats.skipped += 1 } }
    async fn save(&mut self, tx: &mut Tx, status: &str) -> Result<()> {
        sqlx::query("update import_jobs set stats = $2, errors = $3, status = $4, finished_at = case when $4 = 'done' then now() end where id = $1").bind(self.job).bind(json!(self.stats)).bind(json!(self.errors)).bind(status).execute(&mut *tx.c).await?; Ok(())
    }
    async fn rows(&self, tx: &mut Tx, table: i32, after: i32, limit: i64) -> Result<Vec<(i32, Row)>> {
        let v: Vec<(i32, Value)> = sqlx::query_as("select row_no, data from import_rows where job_id = $1 and table_no = $2 and row_no > $3 order by row_no limit $4").bind(self.job).bind(table).bind(after).bind(limit).fetch_all(&mut *tx.c).await?;
        v.into_iter().map(|(n, d)| Ok((n, serde_json::from_value(d).map_err(anyhow::Error::from)?))).collect()
    }

    // ── boards ──
    async fn board(&mut self, tx: &mut Tx, p: &Plan) -> Result<Uuid> {
        if let Some(b) = p.map.board_id { return Ok(b); }
        let name = p.map.board_name.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&p.table.name); let key = board_key(p);
        if let Some(b) = ext::get(tx, &self.source, "board", &key).await? { return Ok(b); }
        let ws = self.workspace(tx, p).await?;
        let v = boards::create_board(tx, json!({"name": name, "workspace_id": ws, "item_name": p.table.item_name, "template": "blank"})).await?;
        let id = uuid_of(&v)?; ext::put(tx, &self.source, "board", &key, "board", id, Some(self.job)).await?; Ok(id)
    }
    async fn workspace(&mut self, tx: &mut Tx, p: &Plan) -> Result<Uuid> {
        if let Some(w) = p.map.workspace_id { return Ok(w); }
        let r = crud::resource("workspaces")?;
        let (key, name) = (text(&p.table.workspace["id"]), text(&p.table.workspace["name"]));
        if !key.is_empty() && let Some(w) = ext::get(tx, &self.source, "workspace", &key).await? { return Ok(w); }
        let found: Option<Uuid> = sqlx::query_scalar("select w.id from workspaces w where w.deleted_at is null and ($1 = '' or lower(w.name) = lower($1)) and (w.visibility = 'open' or w.created_by = cur_user() or $2 or exists (select 1 from workspace_members m where m.workspace_id = w.id and m.user_id = cur_user())) order by w.position, w.created_at limit 1").bind(&name).bind(tx.who.admin().is_ok()).fetch_optional(&mut *tx.c).await?;
        if let Some(w) = found { return Ok(w); }
        let v = crud::insert(tx, r, json!({"name": if name.is_empty() { "Imported" } else { &name }})).await?; let id = uuid_of(&v)?;
        ext::put(tx, &self.source, "workspace", if key.is_empty() { "~default" } else { &key }, "workspace", id, Some(self.job)).await?; Ok(id)
    }

    /// Reads all rows once to learn labels, groups and which columns subitems use, then creates what is missing.
    async fn structure(&mut self, tx: &mut Tx, p: &Plan, b: &mut BoardPlan) -> Result<()> {
        let t = &p.table; let col = |target: &str| t.cols.iter().find(|c| c.target == target);
        let parent = col("parent"); let group = col("group");
        let mut labels: HashMap<&str, Vec<Value>> = HashMap::new(); let mut known: HashSet<(String, String)> = HashSet::new(); let mut too_many: HashSet<&str> = HashSet::new();
        let mut on_sub: HashSet<&str> = HashSet::new(); let mut most: HashMap<&str, f64> = HashMap::new();
        let mut groups: Vec<Value> = t.groups.clone(); let mut group_keys: HashSet<String> = groups.iter().map(group_key).collect();
        let existing: HashMap<String, BoardCol> = sqlx::query_scalar::<_, Value>("select to_jsonb(c) from columns c where board_id = $1 and scope = 'item' and deleted_at is null").bind(b.id).fetch_all(&mut *tx.c).await?.iter().map(BoardCol::new).map(|c| (c.key.clone(), c)).collect();
        let filled = |c: &&Col| !(ROLES.contains(&c.target.as_str()) || matches!(c.target.as_str(), "skip" | "comment"));
        let ty_of = |c: &Col| existing.get(c.target.strip_prefix("field:").unwrap_or(&c.target)).filter(|_| c.target != "new").map_or(c.ty.clone(), |e| e.ty.clone());
        let types: HashMap<&str, String> = t.cols.iter().filter(filled).map(|c| (c.key.as_str(), ty_of(c))).collect();
        for c in t.cols.iter().filter(filled) { for o in c.settings["options"].as_array().into_iter().flatten() { if known.insert((c.key.clone(), text(&o["label"]).to_lowercase())) { labels.entry(&c.key).or_default().push(o.clone()); } } }
        let mut after = -1;
        loop {
            let rows = self.rows(tx, p.no, after, 2000).await?; let Some(last) = rows.last() else { break }; after = last.0;
            for (_, r) in &rows {
                let child = parent.is_some_and(|c| r.cells.get(&c.key).is_some_and(|v| !values::is_blank(v)));
                if let Some(g) = group.filter(|_| !child).and_then(|c| r.cells.get(&c.key)) && group_keys.insert(group_key(g)) { groups.push(g.clone()); }
                for c in t.cols.iter().filter(filled) {
                    let Some(v) = r.cells.get(&c.key).filter(|v| !values::is_blank(v)) else { continue };
                    if child { on_sub.insert(&c.key); }
                    match types[c.key.as_str()].as_str() {
                        ty @ ("status" | "dropdown" | "tags") => for l in values::labels(v, ty == "tags" || c.settings["multiple"] == true) {
                            let n = labels.entry(&c.key).or_default(); if n.len() >= MAX_OPTIONS { too_many.insert(&c.key); break; }
                            if known.insert((c.key.clone(), text(&l["label"]).to_lowercase())) { n.push(l); }
                        },
                        "rating" => if let Ok(n) = text(v).parse::<f64>() { let m = most.entry(&c.key).or_insert(5.0); *m = m.max(n); },
                        _ => {}
                    }
                }
            }
        }
        if groups.len() > MAX_GROUPS { return Err(Error::Bad(format!("“{}” would need {} groups. Choose a column with fewer different values as the group.", t.name, groups.len()))); }
        if groups.is_empty() { let any: Option<Uuid> = sqlx::query_scalar("select id from groups where board_id = $1 and deleted_at is null and archived_at is null order by position limit 1").bind(b.id).fetch_optional(&mut *tx.c).await?; match any { Some(g) => b.first_group = Some(g), None => groups.push(json!({"name": "Items"})) } }
        for g in &groups { let id = self.group(tx, p, b.id, g).await?; b.first_group.get_or_insert(id); b.groups.insert(group_key(g), id); }
        for c in t.cols.iter().filter(filled) {
            let mut c = c.clone(); let opts = labels.remove(c.key.as_str()).unwrap_or_default();
            if c.target == "new" && too_many.contains(c.key.as_str()) { c.ty = "text".into(); c.settings = json!({}); self.warn(&t.name, 0, Some(&c.name), format!("More than {MAX_OPTIONS} different values, so this became a text column")); }
            if c.target == "new" && c.ty == "rating" { let m = most.get(c.key.as_str()).copied().unwrap_or(5.0); if m > 10.0 { c.ty = "number".into(); c.settings = json!({}); } else if c.settings["max"].is_null() { c.settings = json!({"max": m}); } }
            if !c.sub { let bc = self.column(tx, b.id, &c, &existing, false, &opts).await?; b.item.insert(c.key.clone(), bc); }
            // Subitems have columns of their own, created only if some subitem has a value.
            if c.sub || on_sub.contains(c.key.as_str()) { let bc = self.column(tx, b.id, &c, &existing, true, &opts).await?; b.sub.insert(c.key.clone(), bc); }
        }
        Ok(())
    }
    async fn group(&mut self, tx: &mut Tx, p: &Plan, board: Uuid, g: &Value) -> Result<Uuid> {
        let key = format!("{board}/{}", group_key(g)); let name = text(g);
        if let Some(id) = ext::get(tx, &self.source, "group", &key).await? { return Ok(id); }
        let found: Option<Uuid> = sqlx::query_scalar("select id from groups where board_id = $1 and lower(name) = lower($2) and deleted_at is null order by position limit 1").bind(board).bind(&name).fetch_optional(&mut *tx.c).await?;
        // Two source groups may share a name; only adopt one that existed before when importing into the user's board.
        if let Some(id) = found.filter(|_| p.map.board_id.is_some() || g["id"].is_null()) { return Ok(id); }
        let v = boards::create_group(tx, board, json!({"name": if name.is_empty() { "Items" } else { &name }, "color": values::hex(&g["color"])})).await?;
        let id = uuid_of(&v)?; ext::put(tx, &self.source, "group", &key, "group", id, Some(self.job)).await?; Ok(id)
    }
    #[allow(clippy::too_many_arguments)]
    async fn column(&mut self, tx: &mut Tx, board: Uuid, c: &Col, existing: &HashMap<String, BoardCol>, sub: bool, labels: &[Value]) -> Result<BoardCol> {
        let key = format!("{board}/{}{}", if sub { "sub:" } else { "" }, c.key);
        let mut bc = if !sub && c.target != "new" { existing.get(c.target.strip_prefix("field:").unwrap_or(&c.target)).cloned() } else {
            match ext::get(tx, &self.source, "column", &key).await? { Some(id) => Some(BoardCol::new(&sqlx::query_scalar("select to_jsonb(c) from columns c where id = $1").bind(id).fetch_one(&mut *tx.c).await?)), None => None }
        };
        if bc.is_none() {
            let base = if c.target == "new" { None } else { existing.get(c.target.strip_prefix("field:").unwrap_or(&c.target)) };
            let ty = base.map_or(c.ty.as_str(), |b| b.ty.as_str()); let mut s = base.map_or(&c.settings, |b| &b.settings).clone();
            if !s.is_object() { s = json!({}); }
            if let Some(m) = s.as_object_mut() {
                if matches!(ty, "status" | "dropdown" | "tags") { m.insert("options".into(), base.map_or(json!([]), |b| b.settings["options"].clone())); }
                if ty == "tags" { m.insert("multiple".into(), true.into()); }
                if let Some(ids) = m.remove("$boards") { let mut out = vec![]; for i in ids.as_array().into_iter().flatten() { if let Some(b) = ext::get(tx, &self.source, "board", &text(i)).await? { out.push(b); } } m.insert("board_ids".into(), json!(out)); }
                if ty == "relation" && m.get("board_ids").is_none_or(values::is_blank) { m.insert("board_ids".into(), json!([board])); }
                if ty == "record" && m.get("resource").is_none_or(values::is_blank) { m.insert("resource".into(), "companies".into()); }
            }
            let v = boards::create_column(tx, board, json!({"name": c.name, "type": ty, "settings": s, "scope": if sub { "subitem" } else { "item" }})).await?;
            let made = BoardCol::new(&v); ext::put(tx, &self.source, "column", &key, "column", made.id, Some(self.job)).await?; bc = Some(made);
        }
        let mut bc = bc.ok_or_else(|| Error::Field { field: c.name.clone(), message: format!("The board has no column `{}`", c.target) })?;
        if matches!(bc.ty.as_str(), "status" | "dropdown" | "tags") {
            let mut opts = bc.settings["options"].as_array().cloned().unwrap_or_default(); let before = opts.len();
            for l in labels {
                let label = text(&l["label"]); if label.is_empty() || bc.options.contains_key(&label.to_lowercase()) || opts.len() >= MAX_OPTIONS { continue; }
                let id = Uuid::new_v4().simple().to_string()[..8].to_string(); let color = values::hex(&l["color"]).unwrap_or_else(|| guess_color(&label, opts.len()));
                let mut o = json!({"id": id, "label": label, "color": color, "position": opts.len()}); if bc.ty == "status" { o["done"] = json!(l["done"].as_bool().unwrap_or_else(|| is_done(&label))); }
                bc.options.insert(label.to_lowercase(), id); opts.push(o);
            }
            if opts.len() > before { bc.settings["options"] = json!(opts); sqlx::query("update columns set settings = settings || jsonb_build_object('options', $2::jsonb) where id = $1").bind(bc.id).bind(json!(opts)).execute(&mut *tx.c).await?; }
        }
        Ok(bc)
    }

    async fn items(&mut self, no: usize, p: &Plan, b: &BoardPlan) -> Result<()> {
        let t = &p.table; let key = |target: &str| t.cols.iter().find(|c| c.target == target).map(|c| c.key.as_str());
        let (id_col, name_col, group_col, parent_col, desc_col) = (key("id"), key("name").unwrap_or_default(), key("group"), key("parent"), key("description"));
        let ext_type = if t.global_ids { "item".to_string() } else { format!("item@{}", b.id) };
        let (mut ids, mut names): (HashMap<String, Uuid>, HashMap<String, Uuid>) = Default::default();
        let mut seen: HashMap<String, usize> = HashMap::new();
        // Children listed before their parent wait here for another pass.
        let mut waiting: Vec<(i32, String, Row)> = vec![]; let mut after = -1; let mut last_pass = false;
        loop {
            let mut tx = Tx::begin(&self.app.pool, self.who.clone()).await?;
            let batch: Vec<(i32, String, Row)> = {
                let rows = self.rows(&mut tx, p.no, after, CHUNK).await?;
                if let Some(l) = rows.last() { after = l.0; }
                rows.into_iter().map(|(n, r)| { let i = id_col.and_then(|c| r.cells.get(c)).map(text).filter(|s| !s.is_empty()).unwrap_or_else(|| natural(&r.cells.get(name_col).map(text).unwrap_or_default(), &mut seen)); (n, i, r) }).collect()
            };
            let reading = !batch.is_empty();
            let batch = if reading { batch } else if waiting.is_empty() { break } else { std::mem::take(&mut waiting) };
            let (size, mut held) = (batch.len(), vec![]);
            for (n, ext_id, r) in batch {
                let parent_ref = parent_col.and_then(|c| r.cells.get(c)).map(text).filter(|s| !s.is_empty());
                let mut parent = None;
                if let Some(pr) = &parent_ref {
                    // Exports name the parent by id or by title.
                    parent = ids.get(pr).or_else(|| names.get(&pr.to_lowercase())).copied();
                    if *pr == ext_id { parent = None; } else if parent.is_none() && !last_pass { held.push((n, ext_id, r)); continue; }
                    if parent.is_none() { self.warn(&t.name, n, parent_col, format!("Parent “{}” wasn't found, so this became a top-level item", values::short(pr))); }
                }
                let cols = if parent.is_some() { &b.sub } else { &b.item };
                let mut body = json!({"name": r.cells.get(name_col).map(text).unwrap_or_default().chars().take(1000).collect::<String>()});
                if body["name"] == "" { body["name"] = "Untitled".into(); }
                if let Some(pid) = parent { body["parent_id"] = json!(pid); } else { let g = group_col.and_then(|c| r.cells.get(c)).filter(|v| !values::is_blank(v)).and_then(|g| b.groups.get(&group_key(g))).copied().or(b.first_group); body["group_id"] = json!(g); }
                let (mut cells, mut later) = (Map::new(), vec![]);
                for c in &t.cols {
                    // A child found later than expected has no column of its own: fall back rather than drop.
                    let Some(bc) = cols.get(&c.key) else { continue }; let Some(v) = r.cells.get(&c.key).filter(|v| !values::is_blank(v)) else { continue };
                    if matches!(bc.ty.as_str(), "relation" | "dependency" | "record") { later.push((bc.clone(), c.name.clone(), v.clone())); continue; }
                    if bc.ty == "file" && c.ty == "file" { continue; } // copied at the end
                    match self.cell(bc, v, c) { Ok((v, notes)) => { if !v.is_null() { cells.insert(bc.key.clone(), v); } for m in notes { self.warn(&t.name, n, Some(&c.name), m); } } Err(m) => self.warn(&t.name, n, Some(&c.name), m) }
                }
                let desc = desc_col.and_then(|c| r.cells.get(c)).map(|v| v.as_str().map(String::from).unwrap_or_else(|| text(v))).filter(|s| !s.trim().is_empty()).map(|s| values::rich(&s));
                match self.item(&mut tx, t, n, b.id, &ext_type, &ext_id, body, cells, desc).await? {
                    Err(e) => self.fail(&t.name, n, None, e),
                    Ok((id, did)) => {
                        self.count(did); names.entry(text(&r.cells.get(name_col).cloned().unwrap_or_default()).to_lowercase()).or_insert(id); ids.insert(ext_id.clone(), id);
                        for (col, name, value) in later { self.late.push((no, Late::Cell { row: n, item: id, board: no, col, name, value })); }
                        self.comments(&mut tx, t, id, &ext_type, &ext_id, &r).await?;
                        self.want(&mut tx, t, n, cols, id, &format!("{ext_type}:{ext_id}"), &r).await?;
                    }
                }
                self.stats.processed += 1;
            }
            // A pass over the waiting rows that placed none of them never will.
            if !reading { last_pass = held.len() == size; }
            waiting.extend(held);
            self.save(&mut tx, "running").await?; tx.commit().await?;
        }
        Ok(())
    }

    /// Creates or updates one item. A cell the board rejects is dropped with a warning; the row still goes in.
    #[allow(clippy::too_many_arguments)]
    async fn item(&mut self, tx: &mut Tx, t: &Table, n: i32, board: Uuid, ty: &str, ext_id: &str, mut body: Value, mut cells: Map<String, Value>, desc: Option<Value>) -> Result<std::result::Result<(Uuid, Did), String>> {
        // An id that now lives on another board belongs to an earlier import elsewhere; this one gets its own copy.
        let old = match ext::get(tx, &self.source, ty, ext_id).await? { Some(id) => sqlx::query_scalar::<_, Value>("select to_jsonb(i) from items i where id = $1 and board_id = $2 and deleted_at is null").bind(id).bind(board).fetch_optional(&mut *tx.c).await?, None => None };
        loop {
            savepoint(tx, "set").await?;
            let done: Result<(Uuid, Did)> = async {
                if let Some(o) = &old {
                    let id = uuid_of(o)?; let mut patch = Map::new();
                    if o["name"] != body["name"] { patch.insert("name".into(), body["name"].clone()); }
                    if body["group_id"].is_string() && o["group_id"] != body["group_id"] { patch.insert("group_id".into(), body["group_id"].clone()); }
                    let changed: Map<String, Value> = cells.iter().filter(|(k, v)| !same(&o["cells"][k.as_str()], v)).map(|(k, v)| (k.clone(), v.clone())).collect();
                    if !changed.is_empty() { patch.insert("cells".into(), changed.into()); }
                    if let Some(d) = desc.as_ref().filter(|d| o["description"] != **d) { patch.insert("description".into(), d.clone()); }
                    if patch.is_empty() { return Ok((id, Did::Same)); }
                    boards::items::update(tx, id, patch.into()).await?; return Ok((id, Did::Updated));
                }
                body["cells"] = cells.clone().into();
                let v = boards::items::create(tx, board, body.clone()).await?; let id = uuid_of(&v)?;
                if let Some(d) = &desc { boards::items::update(tx, id, json!({"description": d})).await?; }
                ext::put(tx, &self.source, ty, ext_id, "item", id, Some(self.job)).await?; Ok((id, Did::Created))
            }.await;
            match done {
                Ok(x) => { savepoint(tx, "ok").await?; return Ok(Ok(x)); }
                Err(e) => { savepoint(tx, "undo").await?; if let Error::Field { field, message } = &e && cells.remove(field).is_some() { self.warn(&t.name, n, Some(field), message.clone()); continue; } return Ok(Err(message(&e))); }
            }
        }
    }

    /// A cell value, plus remarks about parts that were left out.
    fn cell(&self, bc: &BoardCol, v: &Value, c: &Col) -> std::result::Result<(Value, Vec<String>), String> {
        Ok(match bc.ty.as_str() {
            "status" | "dropdown" | "tags" => {
                let split = bc.ty == "tags" || c.settings["multiple"] == true || (c.target != "new" && bc.many());
                let (mut ids, mut notes) = (vec![], vec![]);
                for l in values::labels(v, split) { let l = text(&l["label"]); match bc.options.get(&l.to_lowercase()) { Some(i) => if !ids.contains(i) { ids.push(i.clone()) }, None => notes.push(format!("“{}” isn't an option and there is no room for more", values::short(&l))) } }
                (if bc.many() { json!(ids) } else { if ids.len() > 1 { notes.push("This column holds one value; only the first was kept".into()); } ids.first().map_or(Value::Null, |i| json!(i)) }, notes)
            }
            "people" => {
                let (mut ids, mut notes): (Vec<Uuid>, _) = (vec![], vec![]);
                for (n, id) in self.people.read(v) { match id { Some(i) => if !ids.contains(&i) { ids.push(i) }, None => notes.push(format!("“{}” isn't a member here, so they weren't assigned", values::short(&n))) } }
                if bc.settings["multiple"] == false { ids.truncate(1); }
                (if ids.is_empty() { Value::Null } else { json!(ids.iter().map(|i| json!({"id": i, "kind": "user"})).collect::<Vec<_>>()) }, notes)
            }
            ty => (values::cell(ty, v, c.format)?, vec![]),
        })
    }

    /// Comments keep their author and time. They are written directly: replaying years of discussion through the
    /// event spine would notify everyone about all of it.
    async fn comments(&mut self, tx: &mut Tx, t: &Table, item: Uuid, item_type: &str, item_ext: &str, r: &Row) -> Result<()> {
        let extra = t.cols.iter().filter(|c| c.target == "comment").filter_map(|c| Some((c, r.cells.get(&c.key).filter(|v| !values::is_blank(v))?))).map(|(c, v)| Comment { id: format!("col:{}", c.key), text: text(v), ..Default::default() });
        for k in r.comments.iter().cloned().chain(extra) {
            if k.text.trim().is_empty() && !r.files.iter().any(|f| f.comment.as_ref() == Some(&k.id)) { continue; }
            // Comment ids are only unique within the item in files; services' are unique, and still are with a prefix.
            let key = format!("{item_type}:{item_ext}/{}", k.id); if ext::get(tx, &self.source, "comment", &key).await?.is_some() { continue; }
            let parent = match &k.parent { Some(p) => ext::get(tx, &self.source, "comment", &format!("{item_type}:{item_ext}/{p}")).await?, None => None };
            // Only admins may speak for colleagues. Otherwise, and for people without an account, the name goes in the text.
            let author = self.people.find(&k.author).filter(|a| tx.who.admin().is_ok() || Some(*a) == tx.who.user);
            let body = if author.is_none() && !k.author.is_empty() { format!("{} wrote:\n{}", k.author, k.text.trim()) } else { k.text.trim().to_string() };
            let at = k.at.as_deref().and_then(|a| chrono::DateTime::parse_from_rfc3339(a).ok()).map(|d| d.to_utc());
            let id: Uuid = sqlx::query_scalar("insert into updates (object_type, object_id, parent_id, body, body_text, created_by, created_at) values ('item',$1,$2,$3,$4,coalesce($5,cur_user()),coalesce($6,now())) returning id").bind(item).bind(parent).bind(values::rich(&body)).bind(&body).bind(author).bind(at).fetch_one(&mut *tx.c).await?;
            ext::put(tx, &self.source, "comment", &key, "comment", id, Some(self.job)).await?;
        }
        Ok(())
    }

    // ── files ──
    /// Notes which files of a row aren't here yet.
    #[allow(clippy::too_many_arguments)]
    async fn want(&mut self, tx: &mut Tx, t: &Table, row: i32, cols: &HashMap<String, BoardCol>, item: Uuid, item_key: &str, r: &Row) -> Result<()> {
        for f in &r.files {
            let (ty, on, column, label, place) = if let Some(c) = &f.comment {
                let Some(u) = ext::get(tx, &self.source, "comment", &format!("{item_key}/{c}")).await? else { continue }; ("update", u, None, None, format!("comment/{c}"))
            } else {
                let c = f.col.as_ref().and_then(|k| t.cols.iter().find(|c| c.key == *k)); if c.is_some_and(|c| c.target == "skip") { continue; }
                // Mapped to something that can't hold a file, it still goes on the item.
                ("item", item, c.and_then(|c| cols.get(&c.key)).filter(|b| b.ty == "file").map(|b| b.key.clone()), c.map(|c| c.name.clone()), f.col.clone().unwrap_or_default())
            };
            let key = format!("{item_key}/{place}/{}", f.id);
            let here: bool = sqlx::query_scalar("select exists (select 1 from external_ids e join files f on f.id = e.object_id where e.source = $1 and e.external_type = 'file' and e.external_id = $2 and f.object_id = $3 and f.deleted_at is null)").bind(&self.source).bind(&key).bind(on).fetch_one(&mut *tx.c).await?;
            if !here { self.files.push(Want { table: t.name.clone(), row, ty, on, column, label, key, id: f.id.clone(), name: f.name.clone() }); }
        }
        Ok(())
    }
    /// Copies files last, so a slow or broken download never holds up the data. One that fails is a warning, and the next run gets it.
    async fn copy_files(&mut self) -> Result<()> {
        let all = std::mem::take(&mut self.files); if all.is_empty() { services::release(self.job); return Ok(()); }
        let Some(c) = services::held(self.job) else {
            self.warn(&all[0].table, all[0].row, None, format!("{} files weren't copied, because the connection to the other tool has ended. Connect again and import: only what is missing is added.", all.len())); return Ok(());
        };
        self.stats.files_total = all.len(); let mut missed = false;
        // Addresses expire within the hour, so ask for a few at a time.
        for some in all.chunks(20) {
            let mut ids: Vec<&str> = some.iter().map(|f| f.id.as_str()).collect(); ids.sort_unstable(); ids.dedup();
            let links = match c.file_links(&ids).await { Ok(l) => l, Err(e) => { missed = true; self.warn(&some[0].table, some[0].row, None, format!("{} files weren't copied: {}", some.len(), message(&e))); continue; } };
            let work: Vec<_> = some.iter().enumerate().map(|(i, f)| { let (app, url, name) = (self.app.clone(), links.get(&f.id).cloned(), f.name.clone()); async move { (i, match url { Some(u) => fetch(app, u, name).await, None => Err("it is no longer there".to_string()) }) } }).collect();
            let mut got = futures::stream::iter(work).buffer_unordered(4);
            while let Some((i, r)) = got.next().await {
                let f = &some[i];
                let s = match r { Ok(s) => s, Err(e) => { missed = true; self.warn(&f.table, f.row, f.label.as_deref(), format!("“{}” wasn't copied: {e}", values::short(&f.name))); continue; } };
                let mut tx = Tx::begin(&self.app.pool, self.who.clone()).await?;
                let id = boards::files::keep(&mut tx, &self.app, s, boards::files::On { object_type: Some(f.ty), object_id: Some(f.on), column_key: f.column.as_deref(), replaces: None }).await?;
                ext::put(&mut tx, &self.source, "file", &f.key, "file", id, Some(self.job)).await?;
                self.stats.files += 1; self.save(&mut tx, "running").await?; tx.commit().await?;
            }
        }
        if !missed { services::release(self.job); }
        Ok(())
    }

    // ── registry records ──
    async fn records(&mut self, no: usize, p: &Plan) -> Result<()> {
        let t = &p.table; let r = crud::resource(&p.target)?;
        let mut custom: HashMap<String, (String, String)> = HashMap::new();
        { let mut tx = Tx::begin(&self.app.pool, self.who.clone()).await?; for c in t.cols.iter().filter(|c| c.target == "new") { let f = self.custom_field(&mut tx, r, c).await?; custom.insert(c.key.clone(), f); } tx.commit().await?; }
        let ty = ext_type(t, r);
        let id_col = t.cols.iter().find(|c| c.target == "id").map(|c| c.key.as_str());
        let mut seen: HashMap<String, usize> = HashMap::new();
        // Flat invoice exports repeat the document on every line.
        let flat = t.cols.iter().any(|c| c.target.starts_with("line:")); let mut open: Option<(String, Uuid, usize, bool)> = None; let mut done: HashMap<String, (Uuid, usize)> = HashMap::new();
        let mut after = -1;
        loop {
            let mut tx = Tx::begin(&self.app.pool, self.who.clone()).await?;
            let rows = self.rows(&mut tx, p.no, after, CHUNK).await?; let Some(l) = rows.last() else { break }; after = l.0;
            for (n, row) in rows {
                let own = id_col.and_then(|c| row.cells.get(c)).map(text).filter(|s| !s.is_empty());
                if flat {
                    let number = t.cols.iter().find(|c| c.target == "number").and_then(|c| row.cells.get(&c.key)).map(text).filter(|s| !s.is_empty());
                    let doc = own.clone().or(number);
                    // A row without a number continues the document above it.
                    let same = match (&doc, &open) { (None, Some(o)) => Some(o.0.clone()), (Some(d), _) if done.contains_key(d) => Some(d.clone()), _ => None };
                    let key = match same { Some(k) => k, None => {
                        let k = doc.unwrap_or_else(|| natural("document", &mut seen));
                        match self.record(&mut tx, no, p, r, &custom, &ty, &k, n, &row).await? { Ok((id, did)) => { self.count(did); done.insert(k.clone(), (id, 0)); open = Some((k.clone(), id, 0, true)); k } Err(e) => { self.fail(&t.name, n, None, e); self.stats.processed += 1; open = None; continue; } }
                    } };
                    let Some((id, count)) = done.get(&key).copied() else { continue };
                    let mut line = Map::new(); for c in &t.cols { if let Some(f) = c.target.strip_prefix("line:") && let Some(v) = row.cells.get(&c.key).filter(|v| !values::is_blank(v)) { line.insert(f.into(), v.clone()); } }
                    if !line.is_empty() {
                        savepoint(&mut tx, "set").await?;
                        match self.line(&mut tx, t, n, id, &format!("{ty}:{key}#{count}"), count, &line).await { Ok(()) => { savepoint(&mut tx, "ok").await?; done.insert(key, (id, count + 1)); } Err(e) => { savepoint(&mut tx, "undo").await?; self.cache.clear(); self.fail(&t.name, n, None, message(&e)); } }
                    }
                    self.stats.processed += 1; continue;
                }
                let key = own.unwrap_or_else(|| natural(&natural_key(t, r, &row), &mut seen));
                match self.record(&mut tx, no, p, r, &custom, &ty, &key, n, &row).await? { Ok((_, did)) => self.count(did), Err(e) => self.fail(&t.name, n, None, e) }
                self.stats.processed += 1;
            }
            self.save(&mut tx, "running").await?; tx.commit().await?;
        }
        Ok(())
    }
    /// (key, type) of the custom field for a column, created if the resource has none by that name.
    async fn custom_field(&mut self, tx: &mut Tx, r: &Resource, c: &Col) -> Result<(String, String)> {
        let key = custom_key(&c.name);
        let found: Option<String> = sqlx::query_scalar("select type from custom_fields where resource = $1 and key = $2 and deleted_at is null").bind(r.key).bind(&key).fetch_optional(&mut *tx.c).await?;
        if let Some(ty) = found { return Ok((key, ty)); }
        // Records keep labels as text: custom fields on them have no option ids to look up.
        let ty = match c.ty.as_str() { t @ ("number" | "checkbox" | "date" | "email" | "phone" | "link" | "long_text") => t, _ => "text" };
        let v = crud::insert(tx, crud::resource("custom_fields")?, json!({"resource": r.key, "key": key, "name": c.name, "type": ty, "settings": {}})).await?;
        ext::put(tx, &self.source, "custom_field", &format!("{}.{key}", r.key), "custom_field", uuid_of(&v)?, Some(self.job)).await?; Ok((key, ty.into()))
    }

    #[allow(clippy::too_many_arguments)]
    async fn record(&mut self, tx: &mut Tx, no: usize, p: &Plan, r: &'static Resource, custom: &HashMap<String, (String, String)>, ty: &str, ext_id: &str, n: i32, row: &Row) -> Result<std::result::Result<(Uuid, Did), String>> {
        let t = &p.table; let late_mark = self.late.len(); let mut dropped: HashSet<String> = HashSet::new();
        loop {
            savepoint(tx, "set").await?; self.late.truncate(late_mark);
            match self.try_record(tx, no, p, r, custom, ty, ext_id, n, row, &dropped).await {
                Ok(x) => { savepoint(tx, "ok").await?; if !x.0.is_nil() { self.local.insert((r.key.into(), ext_id.to_string()), x.0); self.written.entry(x.0).or_insert((p.no, n)); self.by_row.insert((p.no, n), x.0); } return Ok(Ok(x)); }
                Err(e) => {
                    savepoint(tx, "undo").await?; self.cache.clear(); self.late.truncate(late_mark);
                    // An optional value the rules reject shouldn't cost the whole record.
                    if let Error::Field { field, message } = &e && r.field(field).is_some_and(|f| !f.required && Some(f.name) != r.owner) && t.cols.iter().any(|c| c.target == *field) && dropped.insert(field.clone()) { self.warn(&t.name, n, Some(field), message.clone()); continue; }
                    return Ok(Err(message(&e)));
                }
            }
        }
    }
    #[allow(clippy::too_many_arguments)]
    async fn try_record(&mut self, tx: &mut Tx, no: usize, p: &Plan, r: &'static Resource, custom: &HashMap<String, (String, String)>, ty: &str, ext_id: &str, n: i32, row: &Row, dropped: &HashSet<String>) -> Result<(Uuid, Did)> {
        let t = &p.table; let (mut body, mut extra, mut later) = (Map::new(), Map::new(), vec![]);
        let (mut lines, mut paid) = (None, None);
        for c in &t.cols {
            let Some(v) = row.cells.get(&c.key).filter(|v| !values::is_blank(v)) else { continue };
            if let Some((key, ft)) = custom.get(&c.key) { match values::cell(ft, v, c.format) { Ok(v) => { extra.insert(key.clone(), if let (true, Some(d)) = (ft == "date", v.get("date")) { d.clone() } else { v }); } Err(m) => self.warn(&t.name, n, Some(&c.name), m) } continue; }
            if matches!(c.target.as_str(), "id" | "new" | "skip") || c.target.starts_with("line:") || dropped.contains(&c.target) { continue; }
            match (r.key, c.target.as_str()) {
                ("contacts", "name") => { let (a, b) = split_name(&text(v)); body.entry("first_name").or_insert(a.into()); if !b.is_empty() { body.entry("last_name").or_insert(b.into()); } continue; }
                ("time_entries", "hours") => { match hours(v, c) { Some(m) => { body.insert("minutes".into(), json!(m)); } None => self.warn(&t.name, n, Some(&c.name), format!("“{}” is not a number of hours", values::short(&text(v)))) } continue; }
                // "1:30" in a minutes column is still an hour and a half.
                ("time_entries", "minutes") if text(v).contains(':') => { if let Some(m) = hours(v, c) { body.insert("minutes".into(), json!(m)); } continue; }
                ("documents", "lines") => { lines = v.as_array().cloned(); continue; }
                ("documents", "paid") => { paid = values::field(&Kind::Money, v, c.format).ok(); continue; }
                _ => {}
            }
            let Some(f) = r.field(&c.target) else { continue };
            match &f.kind {
                Kind::Ref("users") => match self.people.read(v).into_iter().next() {
                    Some((_, Some(id))) => { body.insert(f.name.into(), json!(id)); }
                    // Left empty this would default to whoever runs the import, crediting them with someone else's work.
                    Some((who, None)) if r.owner == Some(f.name) || (r.key, f.name) == ("expenses", "user_id") => return field(f.name, format!("“{}” isn't a member here. Choose who they are under People and run the import again.", values::short(&who))),
                    Some((who, None)) => self.warn(&t.name, n, Some(&c.name), format!("“{}” isn't a member here, so this was left empty", values::short(&who))), None => {}
                },
                Kind::Ref(to) => {
                    let scope = if *to == "deal_stages" { body.get("pipeline_id").and_then(|v| v.as_str()).and_then(|s| s.parse().ok()) } else { None };
                    match self.resolve(tx, to, v, f.name, scope).await? { Some(id) => { body.insert(f.name.into(), json!(id)); } None if f.required => return field(f.name, format!("“{}” wasn't found", values::short(&shown(v)))), None => later.push(Late::Field { row: n, resource: r, id: Uuid::nil(), field: f.name, to, value: v.clone() }) }
                }
                Kind::Refs(_) | Kind::Uuid => self.warn(&t.name, n, Some(&c.name), "This field can't be imported".into()),
                k => match values::field(k, v, c.format) { Ok(v) => { body.insert(f.name.into(), v); } Err(m) if f.required => return field(f.name, m), Err(m) => self.warn(&t.name, n, Some(&c.name), m) },
            }
        }
        if !extra.is_empty() { body.insert("custom".into(), extra.into()); }
        let mut status = None;
        if r.key == "documents" {
            body.entry("kind").or_insert_with(|| if slug(&t.name).contains("quote") || slug(&t.name).contains("proposal") { "quote" } else { "invoice" }.into());
            // Lines and payments go in before the status, since a sent or paid document no longer accepts changes.
            status = body.remove("status").and_then(|s| s.as_str().map(String::from));
        }
        let (mode, covered) = (p.map.existing.unwrap_or_default(), duplicates::covers(r.key));
        let mut alias = covered && ext::alias(tx, &self.source, ty, ext_id).await?;
        let mut old = match ext::get(tx, &self.source, ty, ext_id).await? { Some(id) => Some(crud::fetch(tx, r, id).await?), None => None };
        if old.is_none() && let Some(id) = self.adopt(tx, p, r, &body).await? { ext::put(tx, &self.source, ty, ext_id, r.singular, id, None).await?; old = Some(crud::fetch(tx, r, id).await?); }
        if old.is_none() && covered && mode != Existing::Create {
            match self.fate(tx, p, r, n, row).await? {
                Fate::New => {} Fate::Out => return Ok((Uuid::nil(), Did::Same)),
                Fate::Is(id) => { alias = self.written.contains_key(&id); if alias { ext::put_alias(tx, &self.source, ty, ext_id, r.singular, id).await?; } else { ext::put(tx, &self.source, ty, ext_id, r.singular, id, None).await?; } old = Some(crud::fetch(tx, r, id).await?); }
            }
        }
        // The first row about a record says how it is; its twins only add what is missing.
        if let Some(o) = old.as_ref().filter(|_| alias) { let empty = duplicates::merge::blank; body.retain(|k, _| k == "custom" || empty(&o[k.as_str()])); if let Some(c) = body.get_mut("custom").and_then(Value::as_object_mut) { c.retain(|k, _| empty(&o["custom"][k.as_str()])); } }
        if let Some(o) = old.as_ref().filter(|_| mode == Existing::Skip) { let id = uuid_of(o)?; if !(alias && self.written.contains_key(&id)) { return Ok((id, Did::Same)); } }
        let (id, mut did) = match &old {
            Some(o) => {
                let id = uuid_of(o)?;
                if let Some(c) = body.get_mut("custom").and_then(Value::as_object_mut) { c.retain(|k, v| !same(&o["custom"][k.as_str()], v)); }
                body.retain(|k, v| if k == "custom" { v.as_object().is_some_and(|m| !m.is_empty()) } else { !same(&o[k.as_str()], v) });
                if body.is_empty() { (id, Did::Same) } else { crud::update(tx, r, id, body.into()).await?; (id, Did::Updated) }
            }
            None => {
                if r.key == "documents" { body.entry("currency").or_insert(self.currency.clone().into()); body.insert("status".into(), "draft".into()); }
                let v = crud::insert(tx, r, body.into()).await?; let id = uuid_of(&v)?;
                ext::put(tx, &self.source, ty, ext_id, r.singular, id, Some(self.job)).await?; (id, Did::Created)
            }
        };
        if r.key == "documents" && self.document(tx, t, n, id, &format!("{ty}:{ext_id}"), lines, status, paid).await? && did == Did::Same { did = Did::Updated; }
        for mut l in later { if let Late::Field { id: x, .. } = &mut l { *x = id; } self.late.push((no, l)); }
        Ok((id, did))
    }
    /// Whether a row is a record that is already here, by the decision made for it or by the rules for duplicates.
    async fn fate(&mut self, tx: &mut Tx, p: &Plan, r: &'static Resource, n: i32, row: &Row) -> Result<Fate> {
        match p.map.decisions.get(&(n + 1).to_string()).map(String::as_str) {
            Some("create") => return Ok(Fate::New), Some("skip") => return Ok(Fate::Out),
            Some(d) => return match d.strip_prefix("row:") {
                Some(x) => match x.parse::<i32>().ok().and_then(|x| self.by_row.get(&(p.no, x - 1))) { Some(id) => Ok(Fate::Is(*id)), None => field("decisions", format!("Row {x} wasn't imported, so this one can't be added to it")) },
                None => Ok(Fate::Is(d.parse().map_err(|_| Error::Bad(format!("`{d}` is not an id")))?)) },
            None => {}
        }
        if !self.rules.contains_key(r.key) { let rs = duplicates::rules(tx, r).await?; self.rules.insert(r.key, rs); }
        let rs = &self.rules[r.key]; if !rs.enabled && p.map.existing.is_none() { return Ok(Fate::New); }
        let f = twins::facts(&p.table, r, rs, row, &self.names); let hits = duplicates::like(tx, r, rs, &f, None).await?; let hits = twins::visible(tx, r, hits).await?;
        let ask = p.map.existing == Some(Existing::Ask); let t = p.table.name.clone();
        Ok(match twins::verdict(hits) {
            Verdict::New => Fate::New,
            Verdict::One(h) if !ask => Fate::Is(h.id),
            Verdict::One(h) => { self.warn(&t, n, None, format!("Looks like “{}”. Left out until you decide.", h.title)); Fate::Out }
            Verdict::Unsure(h) if ask || p.map.unsure == Some(Unsure::Skip) => { self.warn(&t, n, None, format!("Looks like “{}”. Left out until you decide.", h[0].title)); Fate::Out }
            Verdict::Unsure(h) => { self.warn(&t, n, None, format!("Looks like “{}” but isn't certain, so it was added as a new one. See Duplicates.", h[0].title)); Fate::New }
        })
    }
    /// An existing record to update instead of adding a twin: one named by `match_by`, or a bare record an earlier link created.
    async fn adopt(&mut self, tx: &mut Tx, p: &Plan, r: &Resource, body: &Map<String, Value>) -> Result<Option<Uuid>> {
        if let Some(f) = p.map.match_by.as_deref().and_then(|f| r.field(f)) && let Some(v) = body.get(f.name) {
            let hit: Vec<Uuid> = sqlx::query_scalar(&format!("select id from {} where deleted_at is null and lower({}::text) = lower($1) order by created_at limit 2", r.key, f.name)).bind(text(v)).fetch_all(&mut *tx.c).await?;
            if hit.len() > 1 { return field(f.name, format!("Several {} have “{}”, so it isn't clear which to update", r.label.to_lowercase(), values::short(&text(v)))); }
            if let Some(id) = hit.first() { return Ok(Some(*id)); }
        }
        let name = if r.key == "contacts" { [body.get("first_name"), body.get("last_name")].into_iter().flatten().map(text).collect::<Vec<_>>().join(" ") } else { body.get(r.title).map(text).unwrap_or_default() };
        if name.is_empty() { return Ok(None); }
        ext::get(tx, "import", &format!("auto:{}", r.key), &name.to_lowercase()).await
    }

    /// Lines, payment and status of a document. Returns whether anything changed.
    #[allow(clippy::too_many_arguments)]
    async fn document(&mut self, tx: &mut Tx, t: &Table, n: i32, id: Uuid, key: &str, lines: Option<Vec<Value>>, status: Option<String>, paid: Option<Value>) -> Result<bool> {
        let docs = crud::resource("documents")?; let pays = crud::resource("payments")?; let before = crud::fetch(tx, docs, id).await?;
        if let Some(ls) = lines {
            for (i, l) in ls.iter().enumerate() { if let Some(l) = l.as_object() { self.line(tx, t, n, id, &format!("{key}#{i}"), i, l).await?; } }
            // Lines the source has since removed.
            for i in ls.len().. { let Some(line) = ext::get(tx, &self.source, "document_line", &format!("{key}#{i}")).await? else { break }; crud::delete(tx, crud::resource("document_lines")?, line).await?; }
        }
        let paid = paid.filter(|p| p.as_f64().is_some_and(|x| x != 0.0));
        let paid = match (paid, status.as_deref()) { (Some(p), _) => Some(p), (None, Some("paid")) => Some(crud::fetch(tx, docs, id).await?["total"].clone()).filter(|v| v.as_f64().is_some_and(|x| x != 0.0)), _ => None };
        let now = before["status"].as_str().unwrap_or("draft").to_string();
        if let Some(amount) = paid {
            let pk = format!("{key}#paid");
            match ext::get(tx, &self.source, "payment", &pk).await? {
                Some(x) => { if !same(&crud::fetch(tx, pays, x).await?["amount"], &amount) { crud::update(tx, pays, x, json!({"amount": amount})).await?; } }
                None => {
                    if now == "draft" { crud::update(tx, docs, id, json!({"status": "sent"})).await?; }
                    let v = crud::insert(tx, pays, json!({"document_id": id, "amount": amount, "date": before["issue_date"], "method": "other", "reference": "Imported"})).await?;
                    ext::put(tx, &self.source, "payment", &pk, "payment", uuid_of(&v)?, Some(self.job)).await?;
                }
            }
        }
        if let Some(s) = status { let cur = crud::fetch(tx, docs, id).await?; for step in steps(cur["kind"].as_str().unwrap_or_default(), cur["status"].as_str().unwrap_or("draft"), &s) { crud::update(tx, docs, id, json!({"status": step})).await?; } }
        let after = crud::fetch(tx, docs, id).await?; Ok(["status", "total", "paid_total"].iter().any(|k| before[k] != after[k]))
    }
    #[allow(clippy::too_many_arguments)]
    async fn line(&mut self, tx: &mut Tx, t: &Table, n: i32, doc: Uuid, key: &str, position: usize, src: &Map<String, Value>) -> Result<()> {
        let r = crud::resource("document_lines")?; let mut body = Map::new();
        for (k, v) in src {
            if values::is_blank(v) { continue; } let Some(f) = r.field(k).filter(|f| !f.readonly) else { continue };
            let format = t.cols.iter().find(|c| c.target == format!("line:{k}")).map(|c| c.format).unwrap_or_default();
            match &f.kind { Kind::Ref(to) => if let Some(id) = self.resolve(tx, to, v, f.name, None).await? { body.insert(k.clone(), json!(id)); }, kind => match values::field(kind, v, format) { Ok(v) => { body.insert(k.clone(), v); } Err(m) => self.warn(&t.name, n, Some(k), m) } }
        }
        body.entry("name").or_insert_with(|| "Item".into()); body.insert("position".into(), json!(position));
        match ext::get(tx, &self.source, "document_line", key).await? {
            Some(id) => { let old = crud::fetch(tx, r, id).await?; body.retain(|k, v| !same(&old[k.as_str()], v)); if !body.is_empty() { crud::update(tx, r, id, body.into()).await?; } }
            None => { body.insert("document_id".into(), json!(doc)); let v = crud::insert(tx, r, body.into()).await?; ext::put(tx, &self.source, "document_line", key, "document_line", uuid_of(&v)?, Some(self.job)).await?; }
        }
        Ok(())
    }

    // ── links ──
    /// The record a value points at: an outside id, one of our ids, or a title. Simple records that don't exist are created.
    async fn resolve(&mut self, tx: &mut Tx, to: &str, v: &Value, by: &str, scope: Option<Uuid>) -> Result<Option<Uuid>> {
        if let Some(x) = v.get("$ref") { return Ok(match ext::table(&text(&x["type"])) { Some(t) if t == to => ext::get(tx, &self.source, &text(&x["type"]), &text(&x["id"])).await?, _ => None }); }
        let s = text(v); if s.is_empty() { return Ok(None); }
        let key = (format!("{to}/{}", scope.map(|s| s.to_string()).unwrap_or_default()), s.to_lowercase());
        if let Some(id) = self.cache.get(&key).or_else(|| self.local.get(&(to.to_string(), s.clone()))) { return Ok(Some(*id)); }
        if let Ok(id) = s.parse::<Uuid>() && crud::check_ref(tx, to, id).await? { return Ok(Some(id)); }
        let Some(title) = registry::title_of(to).filter(|t| *t != "id") else { return Ok(None) };
        let visible = match to { "items" => "and board_access(board_id) <> 'none'", "boards" => "and board_access(id) <> 'none'", "deal_stages" => "and ($2::uuid is null or pipeline_id = $2)", _ => "" };
        let found: Option<Uuid> = sqlx::query_scalar(&format!("select id from {to} where deleted_at is null and lower({title}::text) = lower($1) and ($2::uuid is null or true) {visible} order by created_at limit 1")).bind(&s).bind(scope).fetch_optional(&mut *tx.c).await?;
        if let Some(id) = found { self.cache.insert(key, id); return Ok(Some(id)); }
        // “Acme Ltd” is “Acme” unless there are two of them.
        if to == "companies" {
            let r = duplicates::resource(to)?; if !self.rules.contains_key(r.key) { let rs = duplicates::rules(tx, r).await?; self.rules.insert(r.key, rs); }
            let rs = &self.rules[r.key];
            if rs.enabled { let hits = duplicates::like(tx, r, rs, &duplicates::Facts::from([("name".into(), s.clone())]), None).await?; let hits: Vec<_> = twins::visible(tx, r, hits).await?.into_iter().filter(|h| h.found.reasons.iter().any(|x| x.text == "Same name")).collect(); if let [h] = &hits[..] { self.cache.insert(key, h.id); return Ok(Some(h.id)); } }
        }
        if !matches!(to, "companies" | "contacts" | "projects" | "work_types" | "job_roles" | "job_levels" | "teams") { return Ok(None); }
        let r = crud::resource(to)?; if !tx.who.can_on(r, Access::Write) { return Ok(None); }
        let v = crud::insert(tx, r, match to { "companies" => json!({"name": s, "kind": if by == "supplier_id" { "supplier" } else { "client" }}), "contacts" => { let (a, b) = split_name(&s); json!({"first_name": a, "last_name": b}) } _ => json!({"name": s}) }).await?;
        let id = uuid_of(&v)?; ext::put(tx, "import", &format!("auto:{to}"), &s.to_lowercase(), r.singular, id, Some(self.job)).await?; self.cache.insert(key, id); Ok(Some(id))
    }

    async fn links(&mut self, plans: &[Plan], boards: &[BoardPlan]) -> Result<()> {
        let late = std::mem::take(&mut self.late);
        for chunk in late.chunks(CHUNK as usize) {
            let mut tx = Tx::begin(&self.app.pool, self.who.clone()).await?;
            for (no, l) in chunk {
                let t = &plans[*no].table.name; savepoint(&mut tx, "set").await?;
                let (row, col, res) = match l { Late::Cell { row, item, board, col, name, value } => (*row, name.clone(), self.link_cell(&mut tx, *item, boards[*board].id, col, value).await), Late::Field { row, resource, id, field, to, value } => (*row, field.to_string(), self.link_field(&mut tx, resource, *id, field, to, value).await) };
                match res { Ok(missing) => { savepoint(&mut tx, "ok").await?; for m in missing { self.warn(t, row, Some(&col), format!("“{}” wasn't found, so it wasn't linked", values::short(&m))); } } Err(e) => { savepoint(&mut tx, "undo").await?; self.cache.clear(); self.warn(t, row, Some(&col), message(&e)); } }
            }
            self.save(&mut tx, "running").await?; tx.commit().await?;
        }
        Ok(())
    }
    async fn link_field(&mut self, tx: &mut Tx, r: &Resource, id: Uuid, f: &str, to: &str, v: &Value) -> Result<Vec<String>> {
        let Some(x) = self.resolve(tx, to, v, f, None).await? else { return Ok(vec![shown(v)]) };
        if x == id { return Ok(vec![]); }
        let old = crud::fetch(tx, r, id).await?; if old[f] != json!(x) { crud::update(tx, r, id, json!({f: x})).await?; } Ok(vec![])
    }
    async fn link_cell(&mut self, tx: &mut Tx, item: Uuid, board: Uuid, col: &BoardCol, v: &Value) -> Result<Vec<String>> {
        let (mut ids, mut missing): (Vec<Uuid>, Vec<String>) = (vec![], vec![]);
        let wanted: Vec<Value> = match v.get("$refs").and_then(Value::as_array) { Some(a) => a.iter().map(|r| json!({"$ref": r})).collect(), None if v.get("$ref").is_some() => vec![v.clone()], None => values::labels(v, true).iter().map(|l| l["label"].clone()).collect() };
        for w in wanted {
            let hit = if col.ty == "record" { let to = col.settings["resource"].as_str().unwrap_or("companies").to_string(); self.resolve(tx, &to, &w, &col.key, None).await? }
                else if w.get("$ref").is_some() { self.resolve(tx, "items", &w, &col.key, None).await? }
                else {
                    // Names are looked up on the boards this column connects, dependencies on their own board.
                    let on: Vec<Uuid> = if col.ty == "dependency" { vec![board] } else { col.settings["board_ids"].as_array().into_iter().flatten().filter_map(|b| b.as_str()?.parse().ok()).collect() };
                    sqlx::query_scalar("select id from items where board_id = any($1) and lower(name) = lower($2) and deleted_at is null and board_access(board_id) <> 'none' order by created_at limit 1").bind(on).bind(text(&w)).fetch_optional(&mut *tx.c).await?
                };
            match hit { Some(id) => if id != item && !ids.contains(&id) { ids.push(id) }, None => missing.push(shown(&w)) }
        }
        if ids.is_empty() { return Ok(missing); }
        let single = col.settings["multiple"] == false && col.ty != "dependency"; if single { ids.truncate(1); }
        let cell = if col.ty == "dependency" { json!(ids.iter().map(|i| json!({"id": i, "type": "FS", "lag": 0})).collect::<Vec<_>>()) } else { json!(ids) };
        let old: Value = sqlx::query_scalar("select coalesce(cells -> $2, 'null') from items where id = $1").bind(item).bind(&col.key).fetch_one(&mut *tx.c).await?;
        if old != cell { let mut m = Map::new(); m.insert(col.key.clone(), cell); boards::items::update(tx, item, json!({"cells": m})).await?; }
        Ok(missing)
    }
}

pub fn uuid_of(v: &Value) -> Result<Uuid> { v["id"].as_str().and_then(|s| s.parse().ok()).ok_or_else(|| Error::Internal(anyhow::anyhow!("row without id"))) }
fn group_key(g: &Value) -> String { let id = text(&g["id"]); if id.is_empty() { text(g).to_lowercase() } else { id } }
fn shown(v: &Value) -> String { v.get("$ref").map_or_else(|| text(v), |r| format!("{} {}", text(&r["type"]), text(&r["id"]))) }
/// Equal as stored: numbers compare by value because Postgres returns 5.00 for 5.
pub fn same(a: &Value, b: &Value) -> bool {
    match (a, b) { (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(), (Value::Null, Value::String(s)) | (Value::String(s), Value::Null) => s.is_empty(),
        (Value::String(x), Value::String(y)) if x.contains('T') && y.contains('T') => x == y || matches!((chrono::DateTime::parse_from_rfc3339(x), chrono::DateTime::parse_from_rfc3339(y)), (Ok(x), Ok(y)) if x == y), _ => a == b }
}
/// An id for a row that has none: its text and how many times that text came before.
pub fn custom_key(name: &str) -> String { let key: String = slug(name).chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').take(40).collect(); if key.is_empty() { format!("field_{}", &hash_token(name)[..6]) } else { key } }
pub fn ext_type(t: &Table, r: &Resource) -> String { if t.global_ids { r.singular.to_string() } else { format!("{}@{}", r.singular, t.key) } }
/// Asking for another name means wanting another board.
pub fn board_key(p: &Plan) -> String { let name = p.map.board_name.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&p.table.name); if name == p.table.name { p.table.key.clone() } else { format!("{}:{name}", p.table.key) } }
/// The outside id of a row, its own or made from what it says; `None` for a further line of the document above.
pub fn row_key(t: &Table, r: Option<&Resource>, row: &Row, seen: &mut HashMap<String, usize>) -> Option<String> {
    let get = |target: &str| t.cols.iter().find(|c| c.target == target).and_then(|c| row.cells.get(&c.key)).map(text).filter(|s| !s.is_empty());
    if let Some(id) = get("id") { return Some(id); }
    let Some(r) = r else { return Some(natural(&get("name").unwrap_or_default(), seen)) };
    if t.cols.iter().any(|c| c.target.starts_with("line:")) { return get("number").or_else(|| seen.is_empty().then(|| natural("document", seen))); }
    Some(natural(&natural_key(t, r, row), seen))
}
pub fn title(t: &Table, r: &Resource, row: &Row) -> String {
    let get = |f: &str| t.cols.iter().find(|c| c.target == f).and_then(|c| row.cells.get(&c.key)).map(text).filter(|s| !s.is_empty());
    get(r.title).or_else(|| Some([get("first_name"), get("last_name")].into_iter().flatten().collect::<Vec<_>>().join(" ")).filter(|s| !s.is_empty())).or_else(|| get("email")).unwrap_or_default()
}
/// Whether `match_by` finds a record for this row. A value several records share is reported when the import runs.
pub async fn matched_by(tx: &mut Tx, t: &Table, r: &Resource, by: &str, row: &Row) -> Result<bool> {
    let Some(f) = r.field(by) else { return Ok(false) }; let Some(v) = t.cols.iter().find(|c| c.target == by).and_then(|c| row.cells.get(&c.key)).map(text).filter(|s| !s.is_empty()) else { return Ok(false) };
    Ok(sqlx::query_scalar(&format!("select exists(select 1 from {} where deleted_at is null and lower({}::text) = lower($1))", r.key, f.name)).bind(v).fetch_one(&mut *tx.c).await?)
}
fn natural(s: &str, seen: &mut HashMap<String, usize>) -> String { let h = hash_token(s)[..24].to_string(); let n = seen.entry(h.clone()).or_insert(0); *n += 1; format!("{h}#{n}") }
/// What identifies a record without an id: a number, code, email or name if it has one, else everything in the row.
fn natural_key(t: &Table, r: &Resource, row: &Row) -> String {
    let get = |f: &str| t.cols.iter().find(|c| c.target == f).and_then(|c| row.cells.get(&c.key)).map(text).filter(|s| !s.is_empty());
    let key = match r.key { "contacts" => get("email").or_else(|| get("name")).or_else(|| Some([get("first_name")?, get("last_name").unwrap_or_default()].join(" "))), "documents" => get("number"), "products" => get("code").or_else(|| get("name")), "companies" | "projects" | "deals" | "teams" | "goals" | "work_types" | "job_roles" | "job_levels" | "tags" | "taxes" => get("name"), _ => None };
    key.map(|k| k.to_lowercase()).unwrap_or_else(|| json!(row.cells).to_string())
}
fn split_name(s: &str) -> (String, String) {
    let s = s.trim(); if let Some((l, f)) = s.split_once(',') && !f.trim().is_empty() { return (f.trim().into(), l.trim().into()); }
    s.rsplit_once(char::is_whitespace).map_or((s.into(), String::new()), |(a, b)| (a.trim().into(), b.into()))
}
/// Minutes in "1.5", "1:30", "1:30:00" or "1h 30m".
fn hours(v: &Value, c: &Col) -> Option<i64> {
    let s = text(v).to_lowercase();
    if s.contains(':') { let p: Vec<i64> = s.split(':').map(|x| x.trim().parse().ok()).collect::<Option<_>>()?; return Some(p[0] * 60 + p.get(1)? + i64::from(p.get(2).copied().unwrap_or(0) >= 30)); }
    if let Some((h, m)) = s.split_once('h') { let h: f64 = h.trim().parse().ok()?; let m = m.trim().trim_end_matches(|c: char| c.is_alphabetic()).trim(); return Some((h * 60.0).round() as i64 + if m.is_empty() { 0 } else { m.parse().ok()? }); }
    Some((values::field(&Kind::Num, v, c.format).ok()?.as_f64()? * 60.0).round() as i64)
}
/// The shortest legal way from one document status to another, so history arrives through the same rules people follow.
/// With no way through, the target alone is returned and the update explains why it is refused.
fn steps(kind: &str, from: &str, to: &str) -> Vec<String> {
    if from == to { return vec![]; }
    let all = ["approved", "sent", "accepted", "declined", "received", "closed", "void"];
    let mut paths: std::collections::VecDeque<Vec<&str>> = [vec![from]].into(); let mut seen = HashSet::from([from]);
    while let Some(p) = paths.pop_front() {
        let last = p[p.len() - 1];
        if crate::business::documents::allowed(kind, last, to) { return p[1..].iter().copied().chain([to]).map(String::from).collect(); }
        // Voiding or closing on the way would be a different history.
        for next in all { if !matches!(next, "void" | "closed") && crate::business::documents::allowed(kind, last, next) && seen.insert(next) { let mut q = p.clone(); q.push(next); paths.push_back(q); } }
    }
    vec![to.into()]
}
fn is_done(l: &str) -> bool { matches!(slug(l).as_str(), "done" | "complete" | "completed" | "closed" | "finished" | "resolved" | "shipped" | "cancelled" | "canceled") }
fn guess_color(l: &str, i: usize) -> String {
    let s = slug(l);
    if is_done(l) { return "#30a46c".into(); }
    if ["stuck", "blocked", "critical", "urgent", "highest", "overdue"].contains(&s.as_str()) { return "#e5484d".into(); }
    if s.contains("progress") || s.contains("working") || s == "high" { return "#f76b15".into(); }
    if ["to_do", "todo", "backlog", "open", "not_started", "new"].contains(&s.as_str()) { return "#8b8d98".into(); }
    ["#0091ff", "#8e4ec6", "#ffc53d", "#12a594", "#e93d82", "#5b5bd6", "#978365", "#3e63dd"][i % 8].into()
}

/// Removes what a job created, leaving anything that has since gained other people's work. Updates it made stay.
pub async fn rollback(tx: &mut Tx, job: Uuid) -> Result<Value> {
    // Lets issued documents this import created be removed; anything built on them since still keeps them.
    tx.who.source = "rollback";
    let made: Vec<(String, Uuid)> = sqlx::query_as("select object_type, object_id from external_ids where job_id = $1").bind(job).fetch_all(&mut *tx.c).await?;
    let mut by: HashMap<&str, Vec<Uuid>> = HashMap::new(); for (t, id) in &made { by.entry(t).or_default().push(*id); }
    let (mut gone, mut deleted): (Vec<Uuid>, Map<String, Value>) = (vec![], Map::new());
    let ids = |t: &str| by.get(t).cloned().unwrap_or_default();
    let mut note = |t: &str, v: Vec<Uuid>, gone: &mut Vec<Uuid>| { if !v.is_empty() { deleted.insert(t.into(), v.len().into()); gone.extend(v); } };
    let v = sqlx::query_scalar("update files set deleted_at = now() where id = any($1) and deleted_at is null returning id").bind(ids("file")).fetch_all(&mut *tx.c).await?; note("file", v, &mut gone);
    let v = sqlx::query_scalar("update updates set deleted_at = now() where id = any($1) and deleted_at is null returning id").bind(ids("comment")).fetch_all(&mut *tx.c).await?; note("comment", v, &mut gone);
    // Records in reverse order of dependence; one that is still needed elsewhere, or that this person may not delete, stays.
    let mut order: Vec<&Resource> = registry::REGISTRY.iter().filter(|r| by.contains_key(r.singular) && r.key != "workspaces").collect(); order.sort_by_key(|r| std::cmp::Reverse(if r.key == "documents" { rank("documents") } else if matches!(r.key, "document_lines" | "payments") { rank("documents") + 1 } else { rank(r.key) }));
    let mut failed = 0;
    for r in order {
        let mut v = vec![];
        for id in ids(r.singular) {
            let live: bool = sqlx::query_scalar(&format!("select exists(select 1 from {} where id = $1 and deleted_at is null)", r.key)).bind(id).fetch_one(&mut *tx.c).await?; if !live { gone.push(id); continue; }
            savepoint(tx, "set").await?;
            match crud::delete(tx, r, id).await { Ok(()) => { savepoint(tx, "ok").await?; v.push(id); } Err(e) => { savepoint(tx, "undo").await?; tracing::info!(resource = r.key, %id, reason = %message(&e), "kept during rollback"); failed += 1; } }
        }
        note(r.singular, v, &mut gone);
    }
    // Items: keep any that someone has since put a subitem under.
    let v = sqlx::query_scalar("with recursive mine as (select unnest($1::uuid[]) as id), keep as (
          select parent_id as id from items where deleted_at is null and parent_id in (select id from mine) and id not in (select id from mine)
          union select i.parent_id from items i join keep k on k.id = i.id where i.parent_id is not null),
        gone as (update items set deleted_at = now() where id in (select id from mine) and id not in (select id from keep) and deleted_at is null and board_access(board_id) in ('owner','editor') returning id, board_id, name),
        ev as (insert into events (verb, object_type, object_id, board_id, title, data, source) select 'deleted', 'item', id, board_id, name, '{}', 'import' from gone)
        select id from gone").bind(ids("item")).fetch_all(&mut *tx.c).await?; note("item", v, &mut gone);
    let v = sqlx::query_scalar("update columns c set deleted_at = now() where id = any($1) and deleted_at is null and board_access(board_id) in ('owner','editor') and not exists (select 1 from items i where i.board_id = c.board_id and i.deleted_at is null and jsonb_exists(i.cells, c.key) and (i.parent_id is not null) = (c.scope = 'subitem')) returning id").bind(ids("column")).fetch_all(&mut *tx.c).await?; note("column", v, &mut gone);
    let v = sqlx::query_scalar("update groups g set deleted_at = now() where id = any($1) and deleted_at is null and board_access(board_id) in ('owner','editor') and not exists (select 1 from items i where i.group_id = g.id and i.deleted_at is null) returning id").bind(ids("group")).fetch_all(&mut *tx.c).await?; note("group", v, &mut gone);
    let v = sqlx::query_scalar("with gone as (update boards b set deleted_at = now() where id = any($1) and deleted_at is null and board_access(id) = 'owner' and not exists (select 1 from items i where i.board_id = b.id and i.deleted_at is null) returning id, name),
        ev as (insert into events (verb, object_type, object_id, board_id, title, data, source) select 'deleted', 'board', id, id, name, '{}', 'import' from gone) select id from gone").bind(ids("board")).fetch_all(&mut *tx.c).await?; note("board", v, &mut gone);
    let v = sqlx::query_scalar("update workspaces w set deleted_at = now() where id = any($1) and deleted_at is null and not exists (select 1 from boards b where b.workspace_id = w.id and b.deleted_at is null) returning id").bind(ids("workspace")).fetch_all(&mut *tx.c).await?; note("workspace", v, &mut gone);
    sqlx::query("delete from external_ids where job_id = $1 and object_id = any($2)").bind(job).bind(&gone).execute(&mut *tx.c).await?;
    let kept: i64 = sqlx::query_scalar("select count(*) from external_ids where job_id = $1").bind(job).fetch_one(&mut *tx.c).await?;
    if failed > 0 { tracing::info!(failed, "records kept during rollback"); }
    sqlx::query("update import_jobs set status = 'rolled_back', finished_at = now(), stats = stats || jsonb_build_object('deleted', $2::jsonb, 'kept', $3::bigint) where id = $1").bind(job).bind(Value::Object(deleted.clone())).bind(kept).execute(&mut *tx.c).await?;
    sqlx::query("delete from import_rows where job_id = $1").bind(job).execute(&mut *tx.c).await?;
    Ok(json!({"job_id": job, "status": "rolled_back", "deleted": deleted, "kept": kept}))
}
