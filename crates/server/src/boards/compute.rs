//! Computed cells: time, files, mirrors, rollups and formulas. Everything is fetched per batch of
//! items, never per item, so a page of 5,000 costs the same number of queries as a page of one.
use super::model::*;
use crate::{ctx::Tx, error::Result};
use keystead_core::{caps::Access, columns::{self, ColumnType as T, Shape}, formula::{self, Formula}, registry, value::{Val, aggregate}};
use serde_json::{Map, Value, json};
use std::{collections::{HashMap, HashSet}, future::Future, pin::Pin};
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct Item { pub row: Row, pub computed: Map<String, Value>, /** typed twins of `computed`, for sorting, filtering and formulas */ pub vals: HashMap<String, Val>, pub updates: i64, pub files: i64, pub subitems: i64, pub sprints: Vec<Uuid> }
impl From<Row> for Item { fn from(row: Row) -> Self { Item { row, computed: Map::new(), vals: HashMap::new(), updates: 0, files: 0, subitems: 0, sprints: vec![] } } }
impl Item {
    pub fn sub(&self) -> bool { self.row.parent_id.is_some() }
    pub fn json(&self, b: &Board) -> Value {
        let mut v = self.row.json(b, &|c| c.visible);
        for (k, x) in [("computed", Value::Object(self.computed.clone())), ("update_count", self.updates.into()), ("file_count", self.files.into()), ("subitem_count", self.subitems.into()), ("sprint_ids", json!(self.sprints))] { v[k] = x; }
        v
    }
    /// A visible column's value as filters and sorts see it.
    pub fn raw(&self, b: &Board, key: &str) -> Option<Val> {
        let c = b.col(self.sub(), key).filter(|c| c.visible)?;
        Some(if c.ty.readonly() { self.vals.get(key).cloned().unwrap_or(Val::Null) } else { columns::raw(c.ty, self.row.cell(key), &c.settings) })
    }
    /// A visible column's value as people read it.
    pub fn text(&self, c: &Column, names: &dyn Fn(&str) -> Option<String>) -> String {
        if !c.visible { return String::new(); }
        if !c.ty.readonly() { return columns::to_text(c.ty, self.row.cell(&c.key), &c.settings, names); }
        match self.computed.get(&c.key) { Some(v) if v["error"].is_string() => String::new(), _ => self.vals.get(&c.key).map(Val::text).unwrap_or_default() }
    }
}

/// Column types whose values exist only after [`compute`], so SQL can't filter or sort by them.
pub fn late(ty: T) -> bool { matches!(ty, T::Formula | T::Mirror | T::Rollup | T::TimeTracking | T::File) }

type Fut<'a> = Pin<Box<dyn Future<Output = Result<()>> + Send + 'a>>;
/// Fills computed cells the caller may see. `only` limits the work to some columns (and what they read).
/// `depth` stops boards that mirror each other from going round forever.
pub fn compute<'a>(tx: &'a mut Tx, b: &'a Board, items: &'a mut [Item], only: Option<Vec<String>>, clock: &'a Clock, depth: u8) -> Fut<'a> { Box::pin(async move {
    for sub in [false, true] {
        let mut idx: Vec<usize> = (0..items.len()).filter(|i| items[*i].sub() == sub).collect();
        if !idx.is_empty() { scope(tx, b, items, &mut idx, sub, only.as_deref(), clock, depth).await?; }
    }
    Ok(())
}) }

fn lookup(b: &Board, sub: bool, name: &str) -> Option<String> {
    let n = name.trim().to_lowercase();
    b.scope(sub).find(|c| c.key == name).or_else(|| b.scope(sub).find(|c| c.name.trim().to_lowercase() == n)).map(|c| c.key.clone())
}
/// A formula with its column names resolved to keys.
pub fn compile(b: &Board, sub: bool, c: &Column) -> std::result::Result<Formula, String> { Formula::parse(c.settings["expression"].as_str().unwrap_or("")).map(|f| f.bind(&|n| lookup(b, sub, n))) }

#[allow(clippy::too_many_arguments)]
async fn scope(tx: &mut Tx, b: &Board, items: &mut [Item], idx: &mut [usize], sub: bool, only: Option<&[String]>, clock: &Clock, depth: u8) -> Result<()> {
    let formulas: Vec<(String, std::result::Result<Formula, String>)> = b.seen(sub).filter(|c| c.ty == T::Formula).map(|c| (c.key.clone(), compile(b, sub, c))).collect();
    // Which columns to work out: those asked for, plus everything their formulas read.
    let mut want: HashSet<String> = match only { Some(o) => o.iter().cloned().collect(), None => b.seen(sub).map(|c| c.key.clone()).collect() };
    let mut queue: Vec<String> = want.iter().cloned().collect();
    while let Some(k) = queue.pop() { if let Some((_, Ok(f))) = formulas.iter().find(|f| f.0 == k) { for r in f.refs() { if want.insert(r.clone()) { queue.push(r); } } } }
    // Filtering by a computed column has worked it out already; don't do it twice.
    want.retain(|k| !idx.iter().all(|i| items[*i].vals.contains_key(k)));
    let cols: Vec<&Column> = b.seen(sub).filter(|c| c.ty.readonly() && want.contains(&c.key)).collect();
    if cols.is_empty() { return Ok(()); }
    let all: Vec<Uuid> = idx.iter().map(|i| items[*i].row.id).collect();
    let mut set = |i: usize, k: &str, v: Value, x: Val| { items[i].computed.insert(k.into(), v); items[i].vals.insert(k.into(), x); };

    if cols.iter().any(|c| c.ty == T::TimeTracking) {
        let rows: Vec<(Uuid, i64, bool)> = sqlx::query_as("select item_id, sum(case when running then greatest(extract(epoch from now() - started_at) / 60, 0) else minutes end)::bigint, bool_or(running) from time_entries where item_id = any($1) and deleted_at is null and status <> 'planned' group by item_id").bind(&all).fetch_all(&mut *tx.c).await?;
        let by: HashMap<Uuid, (i64, bool)> = rows.into_iter().map(|r| (r.0, (r.1, r.2))).collect();
        for c in cols.iter().filter(|c| c.ty == T::TimeTracking) { for (n, i) in idx.iter().enumerate() { let (m, r) = by.get(&all[n]).copied().unwrap_or((0, false)); set(*i, &c.key, json!({"minutes": m, "running": r}), Val::Num(m.into())); } }
    }
    if cols.iter().any(|c| c.ty == T::File) {
        let rows: Vec<(Uuid, Option<String>, Value)> = sqlx::query_as("select object_id, column_key, jsonb_agg(jsonb_build_object('id', id, 'name', name, 'mime', mime, 'size', size) order by created_at) from files f where object_type = 'item' and object_id = any($1) and deleted_at is null and not exists (select 1 from files n where n.replaces_id = f.id and n.deleted_at is null) group by 1, 2").bind(&all).fetch_all(&mut *tx.c).await?;
        let by: HashMap<(Uuid, Option<String>), Value> = rows.into_iter().map(|r| ((r.0, r.1), r.2)).collect();
        for c in cols.iter().filter(|c| c.ty == T::File) { for (n, i) in idx.iter().enumerate() { if let Some(v) = by.get(&(all[n], Some(c.key.clone()))) { let names = v.as_array().into_iter().flatten().filter_map(|f| f["name"].as_str().map(Into::into)).collect(); set(*i, &c.key, v.clone(), Val::List(names)); } } }
    }
    let rest = |items: &mut [Item], i: usize, k: &str, v: Value, x: Val| { items[i].computed.insert(k.into(), v); items[i].vals.insert(k.into(), x); };
    for c in cols.iter().filter(|c| matches!(c.ty, T::AutoNumber | T::ItemId | T::CreatedLog | T::UpdatedLog)) { for i in idx.iter() {
        let r = &items[*i].row; let (key, seq) = (r.key(b), r.seq);
        let log = |at: chrono::DateTime<chrono::Utc>, by| (json!({"at": at, "by": by}), Val::Time(at.naive_utc()));
        let (v, x) = match c.ty { T::AutoNumber => (seq.into(), Val::Num(seq.into())), T::ItemId => (key.clone().into(), Val::Str(key)), T::CreatedLog => log(r.created_at, r.created_by), T::UpdatedLog => log(r.updated_at, r.updated_by), _ => continue };
        rest(items, *i, &c.key, v, x);
    } }

    let mirrors: Vec<&&Column> = cols.iter().filter(|c| c.ty == T::Mirror).collect();
    if !mirrors.is_empty() && depth > 0 {
        let rel = |c: &Column| c.settings["relation_column"].as_str().and_then(|k| b.col(sub, k)).filter(|r| r.visible && r.ty == T::Relation).map(|r| r.key.clone());
        let mut linked: Vec<Uuid> = mirrors.iter().filter_map(|c| rel(c)).flat_map(|k| idx.iter().flat_map(|i| ids(items[*i].row.cell(&k))).collect::<Vec<_>>()).collect();
        linked.sort(); linked.dedup();
        let wants: Vec<String> = mirrors.iter().filter_map(|c| c.settings["source_column"].as_str().map(Into::into)).collect();
        let rows = Row::find_many(tx, &linked).await?; let far = Far::load(tx, rows, &wants, clock, depth - 1).await?;
        for c in mirrors { let Some(k) = rel(c) else { continue }; for i in idx.iter() { let (v, x) = far.collect(&ids(items[*i].row.cell(&k)), &c.settings); rest(items, *i, &c.key, v, x); } }
    }
    let rollups: Vec<&&Column> = cols.iter().filter(|c| c.ty == T::Rollup).collect();
    if !rollups.is_empty() && depth > 0 {
        let kids: Vec<Row> = sqlx::query_as(&format!("select {ROW} from items t where t.parent_id = any($1) and t.deleted_at is null and t.archived_at is null order by t.position")).bind(&all).fetch_all(&mut *tx.c).await?;
        let mut of: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
        for k in &kids { if let Some(p) = k.parent_id { of.entry(p).or_default().push(k.id); } }
        let wants: Vec<String> = rollups.iter().filter_map(|c| c.settings["source_column"].as_str().map(Into::into)).collect();
        let far = Far::load(tx, kids, &wants, clock, depth - 1).await?;
        for c in rollups { for (n, i) in idx.iter().enumerate() { let (v, x) = far.collect(of.get(&all[n]).map(Vec::as_slice).unwrap_or_default(), &c.settings); rest(items, *i, &c.key, v, x); } }
    }

    let run: Vec<_> = formulas.iter().filter(|f| want.contains(&f.0)).cloned().collect();
    if run.is_empty() { return Ok(()); }
    // Names are needed only when a formula reads a column of people or linked things.
    let reads: Vec<&Column> = run.iter().filter_map(|f| f.1.as_ref().ok()).flat_map(|f| f.refs()).filter_map(|k| b.col(sub, &k)).filter(|c| c.visible).collect();
    let mut names: HashMap<Uuid, String> = if reads.iter().any(|c| c.ty == T::People) { people(tx).await? } else { HashMap::new() };
    if reads.iter().any(|c| matches!(c.ty, T::Relation | T::Dependency | T::Record | T::Doc)) { let rows: Vec<&Item> = idx.iter().map(|i| &items[*i]).collect(); names.extend(labels(tx, b, &rows).await?); }
    let name = |s: &str| Uuid::parse_str(s).ok().and_then(|u| names.get(&u).cloned());
    for i in idx.iter() {
        let it = &items[*i];
        let base = |k: &str, part: &str| -> std::result::Result<Val, String> {
            let Some(c) = b.col(sub, k) else { return match k.to_lowercase().as_str() { "name" | "item" => Ok(Val::Str(it.row.name.clone())), _ => Err(format!("There's no column called {k}")) } };
            if !c.visible { return Err("Uses a column you can't see".into()); }
            if c.ty.readonly() { return match it.computed.get(k) { Some(v) if v["error"].is_string() => Err(v["error"].as_str().unwrap_or("").into()), _ => Ok(it.vals.get(k).cloned().unwrap_or(Val::Null)) }; }
            let v = it.row.cell(k);
            if !part.is_empty() && matches!(c.ty, T::Timeline | T::Week) {
                let at = |p: &str| v[p].as_str().and_then(keystead_core::value::parse_date);
                return Ok(match (part, at("start"), at("end")) { ("start", Some(s), _) => Val::Date(s), ("end", _, Some(e)) => Val::Date(e), ("days", Some(s), Some(e)) => Val::Num(((e - s).num_days() + 1).into()), _ => Val::Null });
            }
            Ok(columns::display(c.ty, v, &c.settings, &name))
        };
        let out = formula::eval_all(&run, &base, &clock.env);
        for ((k, _), r) in run.iter().zip(out) { let (v, x) = match r { Ok(x) => (x.json(), x), Err(e) => (json!({"error": e}), Val::Null) }; rest(items, *i, k, v, x); }
    }
    Ok(())
}

/// Items on the far side of a relation (or below a parent), each read with its own board's rules.
struct Far { items: HashMap<Uuid, Item>, boards: HashMap<Uuid, Board>, names: HashMap<Uuid, String> }
impl Far {
    async fn load(tx: &mut Tx, rows: Vec<Row>, wants: &[String], clock: &Clock, depth: u8) -> Result<Far> {
        let mut bids: Vec<Uuid> = rows.iter().map(|r| r.board_id).collect(); bids.sort(); bids.dedup();
        let boards = Board::load_many(tx, &bids).await?;
        let (mut items, mut names) = (HashMap::new(), HashMap::new());
        for (id, b) in &boards {
            let mut part: Vec<Item> = rows.iter().filter(|r| r.board_id == *id).cloned().map(Item::from).collect();
            compute(tx, b, &mut part, Some(wants.to_vec()), clock, depth).await?;
            if b.cols.iter().any(|c| c.ty == T::People && wants.contains(&c.key)) && names.is_empty() { names = people(tx).await?; }
            items.extend(part.into_iter().map(|i| (i.row.id, i)));
        }
        Ok(Far { items, boards, names })
    }
    fn collect(&self, ids: &[Uuid], settings: &Value) -> (Value, Val) {
        let (src, agg) = (settings["source_column"].as_str().unwrap_or(""), settings["agg"].as_str().unwrap_or("list"));
        let name = |s: &str| Uuid::parse_str(s).ok().and_then(|u| self.names.get(&u).cloned());
        let (mut list, mut vals, mut done) = (vec![], vec![], 0usize);
        let mut total = 0usize;
        for it in ids.iter().filter_map(|i| self.items.get(i)) {
            let Some(b) = self.boards.get(&it.row.board_id) else { continue };
            if src == "name" { total += 1; vals.push(Val::Str(it.row.name.clone())); list.push(json!({"item_id": it.row.id, "value": it.row.name, "text": it.row.name})); continue; }
            let Some(c) = b.col(it.sub(), src).filter(|c| c.visible) else { continue };
            total += 1;
            let (cell, val) = if c.ty.readonly() { (it.computed.get(src).cloned().unwrap_or(Value::Null), it.vals.get(src).cloned().unwrap_or(Val::Null)) } else { let v = it.row.cell(src).clone(); let x = columns::display(c.ty, &v, &c.settings, &name); (v, x) };
            done += match c.ty { T::Status => cell.as_str().is_some_and(|s| columns::is_done(&c.settings, s)), T::Checkbox => cell == true, T::Progress => val.as_num().is_some_and(|n| n >= 100.into()), _ => false } as usize;
            if !val.is_empty() && !(c.ty == T::Checkbox && cell.is_null()) {
                let mut o = json!({"item_id": it.row.id, "value": cell, "text": if c.ty.readonly() { val.text() } else { columns::to_text(c.ty, &cell, &c.settings, &name) }});
                if c.ty.shape(&c.settings) == Shape::Option && let Some(p) = cell.as_str().and_then(|s| columns::option(&c.settings, s)) { o["color"] = p["color"].clone(); }
                list.push(o);
            }
            vals.push(val);
        }
        match agg {
            "list" => { let mut live: Vec<Val> = vals.into_iter().filter(|v| !v.is_empty()).collect(); let v = if live.len() == 1 { live.remove(0) } else if live.is_empty() { Val::Null } else { Val::List(live.iter().map(Val::text).collect()) }; (list.into(), v) }
            "percent_done" => { let v = if total == 0 { Val::Null } else { Val::Num((rust_decimal::Decimal::from(done * 100) / rust_decimal::Decimal::from(total)).round_dp(1)) }; (v.json(), v) }
            a => { let v = aggregate(a, &vals).unwrap_or(Val::Null); (v.json(), v) }
        }
    }
}

/// Titles of everything the items link to, limited to what the caller may open.
pub async fn labels(tx: &mut Tx, b: &Board, items: &[&Item]) -> Result<HashMap<Uuid, String>> {
    let mut want: HashMap<String, Vec<Uuid>> = HashMap::new();
    for c in b.cols.iter().filter(|c| c.visible) {
        let table = match c.ty { T::Relation | T::Dependency => "items", T::Doc => "docs", T::Record => c.settings["resource"].as_str().unwrap_or(""), _ => continue };
        let ids: Vec<Uuid> = items.iter().filter(|i| i.sub() == c.sub).flat_map(|i| ids(i.row.cell(&c.key))).collect();
        if !ids.is_empty() { want.entry(table.into()).or_default().extend(ids); }
    }
    let mut out = HashMap::new();
    for (table, mut ids) in want { ids.sort(); ids.dedup(); out.extend(titles(tx, &table, &ids).await?); }
    Ok(out)
}
/// Titles of rows in one table that the caller may open. Also the test for whether a link is allowed.
pub async fn titles(tx: &mut Tx, table: &str, ids: &[Uuid]) -> Result<HashMap<Uuid, String>> {
    let Some(title) = registry::title_of(table) else { return Ok(HashMap::new()) };
    let (extra, col) = match table {
        "users" => return Ok(sqlx::query_as::<_, (Uuid, String)>("select u.id, u.name from users u join memberships m on m.user_id = u.id where m.org_id = cur_org() and u.id = any($1)").bind(ids).fetch_all(&mut *tx.c).await?.into_iter().collect()),
        "items" => (format!(" and {}", sees(tx, "t.board_id")), "name"), "boards" => (format!(" and {}", sees(tx, "t.id")), "name"), "files" => return Ok(HashMap::new()),
        _ => {
            let Some(r) = registry::get(table).filter(|r| tx.who.can(r.module, Access::Read)) else { return Ok(HashMap::new()) };
            let mut q = sqlx::QueryBuilder::new(format!("select t.id, coalesce(t.{title}::text, '') from {table} t where t.deleted_at is null and t.id = any("));
            q.push_bind(ids).push(")"); crate::crud::push_visible(&mut q, tx, r);
            return Ok(q.build_query_as::<(Uuid, String)>().fetch_all(&mut *tx.c).await?.into_iter().collect());
        }
    };
    Ok(sqlx::query_as::<_, (Uuid, String)>(&format!("select t.id, coalesce(t.{col}::text, '') from {table} t where t.id = any($1) and t.deleted_at is null{extra}")).bind(ids).fetch_all(&mut *tx.c).await?.into_iter().collect())
}

/// Comment, file, subitem and sprint counts for a page of items.
pub async fn counts(tx: &mut Tx, items: &mut [Item], b: &Board) -> Result<()> {
    let ids: Vec<Uuid> = items.iter().map(|i| i.row.id).collect();
    let hidden: Vec<String> = b.cols.iter().filter(|c| c.ty == T::File && !c.visible).map(|c| c.key.clone()).collect();
    let rows: Vec<(String, Uuid, i64)> = sqlx::query_as("
        select 'u', object_id, count(*) from updates where object_type = 'item' and object_id = any($1) and deleted_at is null group by 2
        union all select 'f', object_id, count(*) from files where object_type = 'item' and object_id = any($1) and deleted_at is null and not (coalesce(column_key, '') = any($2)) group by 2
        union all select 's', parent_id, count(*) from items where parent_id = any($1) and deleted_at is null and archived_at is null group by 2").bind(&ids).bind(&hidden).fetch_all(&mut *tx.c).await?;
    let sprints: Vec<(Uuid, Uuid)> = sqlx::query_as("select i.item_id, i.sprint_id from sprint_items i join sprints s on s.id = i.sprint_id and s.deleted_at is null where i.item_id = any($1) order by s.start_date nulls last").bind(&ids).fetch_all(&mut *tx.c).await?;
    let at: HashMap<Uuid, usize> = ids.iter().enumerate().map(|(n, i)| (*i, n)).collect();
    for (k, id, n) in rows { if let Some(i) = at.get(&id) { match k.as_str() { "u" => items[*i].updates = n, "f" => items[*i].files = n, _ => items[*i].subitems = n } } }
    for (id, s) in sprints { if let Some(i) = at.get(&id) { items[*i].sprints.push(s); } }
    Ok(())
}
