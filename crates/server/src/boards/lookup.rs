//! Values read across links: from an item to the items and records it links to, and back from what links to it.
//!
//! `through` says which way to go: the key of a link column on this board, or of a reference field on this record
//! (`company_id`), or `<type>.<field>` for everything of another type that points here (`service.vehicle`,
//! `projects.company_id`). What the reader may not open is simply not there, on either side.
use super::{compute::{self, Item}, model::*, query};
use crate::{crud, ctx::Tx, error::{Error, Result, field}, insight::fields::humanise};
use keystead_core::{caps::Access, columns::{self, ColumnType as T, Shape}, filter::Filter, matching, registry::{self, Kind, Resource}, value::{Val, aggregate, dec, parse_date, parse_time}};
use serde_json::{Value, json};
use std::{collections::{HashMap, HashSet}, future::Future, pin::Pin};
use uuid::Uuid;

/// How many links in a row a value may be read across.
pub const DEPTH: u8 = 5;

#[derive(Debug, Clone)]
pub struct Spec { pub key: String, pub through: String, pub field: String, pub agg: String, pub filter: Value }
impl Spec {
    /// From a mirror column's settings. `None` until it says what to read.
    pub fn column(key: &str, s: &Value) -> Option<Spec> { Self::of(key, s, "relation_column", "source_column") }
    /// From a lookup field on a business record.
    pub fn record(key: &str, s: &Value) -> Option<Spec> { Self::of(key, s, "through", "field") }
    fn of(key: &str, s: &Value, a: &str, b: &str) -> Option<Spec> {
        let t = |k: &str| s[k].as_str().unwrap_or("").trim().to_string(); let through = t(a); if through.is_empty() { return None; }
        let agg = t("agg"); Some(Spec { key: key.into(), through, field: match t(b) { f if f.is_empty() => "name".into(), f => f }, agg: if agg.is_empty() { "list".into() } else { agg }, filter: s["filter"].clone() })
    }
    fn reads(&self) -> Vec<String> { let mut v = vec![self.field.clone()]; if let Ok(f) = Filter::parse(&self.filter) { v.extend(matching::fields(&f).into_iter().map(Into::into)); } v }
}
pub enum Home<'a> { Board(&'a Board, bool), Table(&'static Resource) }
pub type Out = HashMap<String, HashMap<Uuid, (Value, Val)>>;

/// One value on the far side: as stored, as filters compare it, and as people read it.
struct Seen { value: Value, text: String, val: Val, color: Value, done: bool }
struct Cell { value: Value, raw: Val, shown: Val }

/// Definitions of the lookup fields people added to a kind of record.
pub async fn on_records(tx: &mut Tx, resource: &str) -> Result<Vec<Spec>> {
    let l: Vec<(String, Value)> = sqlx::query_as("select key, settings from custom_fields where resource = $1 and type = 'lookup' and deleted_at is null order by position").bind(resource).fetch_all(&mut *tx.c).await?;
    Ok(l.iter().filter_map(|(k, s)| Spec::record(k, s)).collect())
}

/// Works out `specs` for `ids`. `own` holds, per link column of a board, what each item links to.
pub fn run<'a>(tx: &'a mut Tx, home: Home<'a>, ids: &'a [Uuid], own: HashMap<String, HashMap<Uuid, Vec<Uuid>>>, specs: &'a [Spec], clock: &'a Clock, depth: u8) -> Pin<Box<dyn Future<Output = Result<Out>> + Send + 'a>> { Box::pin(async move {
    let mut out: Out = specs.iter().map(|s| (s.key.clone(), HashMap::new())).collect();
    if depth == 0 || ids.is_empty() { return Ok(out); }
    let mut ways: Vec<&str> = specs.iter().map(|s| s.through.as_str()).collect(); ways.sort(); ways.dedup();
    for way in ways {
        let Some((table, linked)) = follow(tx, &home, ids, &own, way).await? else { continue };
        let mine: Vec<&Spec> = specs.iter().filter(|s| s.through == way).collect();
        let mut far: Vec<Uuid> = linked.values().flatten().copied().collect(); far.sort(); far.dedup();
        let mut wants: Vec<String> = mine.iter().flat_map(|s| s.reads()).collect(); wants.sort(); wants.dedup();
        let far = Far::load(tx, &table, &far, &wants, clock, depth - 1).await?;
        for s in mine {
            let filter = Filter::parse(&s.filter).map_err(Error::Bad)?; let filter = far.personal(tx, filter); let done = out.get_mut(&s.key).expect("every spec has a place");
            for id in ids { done.insert(*id, far.collect(linked.get(id).map(Vec::as_slice).unwrap_or_default(), s, &filter, clock)); }
        }
    }
    Ok(out)
}) }

/// Which table a way leads to, and what each of `ids` reaches.
async fn follow(tx: &mut Tx, home: &Home<'_>, ids: &[Uuid], own: &HashMap<String, HashMap<Uuid, Vec<Uuid>>>, way: &str) -> Result<Option<(String, HashMap<Uuid, Vec<Uuid>>)>> {
    let mut by: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    let Some((of, key)) = way.rsplit_once('.') else {
        return Ok(match home {
            Home::Board(b, sub) => b.col(*sub, way).filter(|c| c.visible).and_then(|c| Some((match c.ty { T::Relation => "items".to_string(), T::Record => c.settings["resource"].as_str()?.to_string(), _ => return None }, own.get(way).cloned().unwrap_or_default()))),
            Home::Table(r) => {
                let Some(to) = r.field(way).and_then(|f| match f.kind { Kind::Ref(t) => Some(t), _ => None }).filter(|_| !crud::hides(&tx.who, r, way)) else { return Ok(None) };
                let rows: Vec<(Uuid, Uuid)> = sqlx::query_as(&format!("select id, {way} from {} where id = any($1) and {way} is not null", r.key)).bind(ids).fetch_all(&mut *tx.c).await?;
                for (a, b) in rows { by.entry(a).or_default().push(b); } Some((to.into(), by))
            }
        });
    };
    if let Some(r) = resource(of) {
        if !tx.who.can(r.module, Access::Read) || crud::hides(&tx.who, r, key) || !points(r, key, home_table(home)) { return Ok(None); }
        let mut q = sqlx::QueryBuilder::new(format!("select t.{key}, t.id from {} t where t.deleted_at is null and t.{key} = any(", r.key)); q.push_bind(ids).push(")"); crud::push_visible(&mut q, tx, r); q.push(" order by t.created_at, t.id");
        for (a, b) in q.build_query_as::<(Uuid, Uuid)>().fetch_all(&mut *tx.c).await? { by.entry(a).or_default().push(b); }
        return Ok(Some((r.key.into(), by)));
    }
    let cols: Vec<Uuid> = back(tx, of, key).await?.into_iter().map(|x| x.1.id).collect();
    let rows: Vec<(Uuid, Uuid)> = sqlx::query_as("select l.to_id, l.from_id from links l join items i on i.id = l.from_id and i.deleted_at is null and i.archived_at is null where l.column_id = any($1) and l.to_id = any($2) and l.deleted_at is null order by i.position, i.seq, i.id").bind(&cols).bind(ids).fetch_all(&mut *tx.c).await?;
    for (a, b) in rows { by.entry(a).or_default().push(b); }
    Ok(Some(("items".into(), by)))
}
fn home_table(h: &Home<'_>) -> &'static str { match h { Home::Board(..) => "items", Home::Table(r) => r.key } }
fn points(r: &Resource, key: &str, to: &str) -> bool { r.field(key).is_some_and(|f| matches!(f.kind, Kind::Ref(t) if t == to)) }
fn resource(k: &str) -> Option<&'static Resource> { registry::REGISTRY.iter().find(|r| r.key == k || r.singular == k) }

/// The link columns `key` on every board of the type `of` (or of a kind of it), or on one board as `board:<id>`. Only what the caller may see.
async fn back(tx: &mut Tx, of: &str, key: &str) -> Result<Vec<(Uuid, Column)>> {
    let boards: Vec<Uuid> = match of.strip_prefix("board:") { Some(b) => b.parse().into_iter().collect(), None => boards_of(tx, of).await? };
    let mut l: Vec<(Uuid, Column)> = Board::load_many(tx, &boards).await?.into_values().filter_map(|b| b.col(false, key).filter(|c| c.visible && matches!(c.ty, T::Relation | T::Record)).cloned().map(|c| (b.id, c))).collect();
    l.sort_by_key(|x| x.0); Ok(l)
}
/// Boards that hold records of a type or of a kind of it.
pub async fn boards_of(tx: &mut Tx, key: &str) -> Result<Vec<Uuid>> {
    Ok(sqlx::query_scalar("with recursive down(id, key, n) as (select id, key, 0 from object_types where key = $1 and deleted_at is null union all select o.id, o.key, n + 1 from down join object_types o on o.parent_key = down.key and o.deleted_at is null where n < 50) select b.id from boards b where b.object_type_id in (select id from down) and b.deleted_at is null order by b.created_at, b.id").bind(key).fetch_all(&mut *tx.c).await?)
}

/// What a set of links leads to, each read with its own board's or table's rules.
pub struct Far { items: HashMap<Uuid, Item>, boards: HashMap<Uuid, Board>, names: HashMap<Uuid, String>, rows: HashMap<Uuid, HashMap<String, Cell>>, table: Option<String>, /** fields the reader may not see */ closed: HashSet<String> }
enum Test { All, Items(HashMap<Uuid, Filter>), Rows(Filter), /** It asks about something the reader may not see. */ Closed }
impl Far {
    async fn load(tx: &mut Tx, table: &str, ids: &[Uuid], wants: &[String], clock: &Clock, depth: u8) -> Result<Far> {
        if table == "items" { let rows = Row::find_many(tx, ids).await?; return Self::items(tx, rows, wants, clock, depth).await; }
        let (rows, closed) = records(tx, table, ids, wants, clock, depth).await?;
        Ok(Far { items: HashMap::new(), boards: HashMap::new(), names: HashMap::new(), rows, table: Some(table.into()), closed })
    }
    pub async fn items(tx: &mut Tx, rows: Vec<Row>, wants: &[String], clock: &Clock, depth: u8) -> Result<Far> {
        let mut bids: Vec<Uuid> = rows.iter().map(|r| r.board_id).collect(); bids.sort(); bids.dedup();
        let boards = Board::load_many(tx, &bids).await?;
        let (mut items, mut names) = (HashMap::new(), HashMap::new()); let mut by: HashMap<Uuid, Vec<Item>> = HashMap::new(); for r in rows { by.entry(r.board_id).or_default().push(r.into()); }
        for (id, b) in &boards {
            let mut part = by.remove(id).unwrap_or_default();
            compute::compute(tx, b, &mut part, Some(wants.to_vec()), clock, depth).await?;
            let has = |t: &[T]| b.cols.iter().any(|c| t.contains(&c.ty) && wants.contains(&c.key));
            if has(&[T::People]) { names.extend(people(tx).await?); }
            if has(&[T::Relation, T::Record, T::Dependency, T::Doc]) { names.extend(compute::labels(tx, b, &part.iter().collect::<Vec<_>>()).await?); }
            items.extend(part.into_iter().map(|i| (i.row.id, i)));
        }
        Ok(Far { items, boards, names, rows: HashMap::new(), table: None, closed: HashSet::new() })
    }
    /// The filter as each far board understands it: `me` and option labels become ids.
    fn personal(&self, tx: &Tx, f: Filter) -> Test {
        if matches!(f, Filter::All(_)) { return Test::All; }
        if self.table.is_none() { return Test::Items(self.boards.iter().map(|(id, b)| (*id, query::personalise(tx, b, false, f.clone()))).collect()); }
        if matching::fields(&f).iter().any(|k| self.closed.contains(*k)) { return Test::Closed; }
        let me = tx.who.user.map(|u| u.to_string()).unwrap_or_default(); Test::Rows(matching::map(f, &|k, op, v| (k, op, if v == "me" { me.clone().into() } else { v })))
    }
    fn fits(&self, id: &Uuid, f: &Test, clock: &Clock) -> bool {
        match f {
            Test::All => true, Test::Closed => false,
            Test::Items(by) => self.items.get(id).is_some_and(|it| self.boards.get(&it.row.board_id).zip(by.get(&it.row.board_id)).is_some_and(|(b, f)| matching::matches(f, &|k| query::value(b, it, k), clock.today()).unwrap_or(false))),
            Test::Rows(f) => self.rows.get(id).is_some_and(|r| matching::matches(f, &|k| r.get(k).map(|c| c.raw.clone()), clock.today()).unwrap_or(false)),
        }
    }
    fn see(&self, id: &Uuid, src: &str) -> Option<Seen> {
        if let Some(r) = self.rows.get(id) { let c = r.get(src)?; return Some(Seen { value: c.value.clone(), text: c.shown.text(), val: c.shown.clone(), color: Value::Null, done: false }); }
        let it = self.items.get(id)?; let b = self.boards.get(&it.row.board_id)?;
        if src == "name" { let n = it.row.name.clone(); return Some(Seen { value: n.clone().into(), text: n.clone(), val: Val::Str(n), color: Value::Null, done: false }); }
        let Some(c) = b.col(it.sub(), src) else { let v = query::value(b, it, src)?; return Some(Seen { value: v.json(), text: v.text(), val: v, color: Value::Null, done: false }) };
        if !c.visible { return None; }
        let name = |s: &str| Uuid::parse_str(s).ok().and_then(|u| self.names.get(&u).cloned());
        let (value, val) = if c.ty.readonly() { (it.computed.get(src).cloned().unwrap_or(Value::Null), it.vals.get(src).cloned().unwrap_or(Val::Null)) } else { let v = it.row.cell(src).clone(); let x = columns::display(c.ty, &v, &c.settings, &name); (v, x) };
        let done = match c.ty { T::Status => value.as_str().is_some_and(|s| columns::is_done(&c.settings, s)), T::Checkbox => value == true, T::Progress => val.as_num().is_some_and(|n| n >= 100.into()), _ => false };
        let color = if c.ty.shape(&c.settings) == Shape::Option { value.as_str().and_then(|s| columns::option(&c.settings, s)).map(|o| o["color"].clone()).unwrap_or_default() } else { Value::Null };
        // A box nobody ticked says nothing.
        let blank = val.is_empty() || (c.ty == T::Checkbox && value.is_null());
        let text = if blank { String::new() } else if c.ty.readonly() { val.text() } else { columns::to_text(c.ty, &value, &c.settings, &name) };
        Some(Seen { value, text, val, color, done })
    }
    fn collect(&self, ids: &[Uuid], s: &Spec, f: &Test, clock: &Clock) -> (Value, Val) {
        if self.closed.contains(&s.field) || matches!(f, Test::Closed) { return (json!({"error": "Uses a field you can't see"}), Val::Null); }
        self.gather(&ids.iter().filter(|i| self.fits(i, f, clock)).copied().collect::<Vec<_>>(), &s.field, &s.agg)
    }
    pub fn gather(&self, ids: &[Uuid], src: &str, agg: &str) -> (Value, Val) {
        let (mut list, mut vals, mut done) = (vec![], vec![], 0usize);
        for (id, s) in ids.iter().filter_map(|i| Some((i, self.see(i, src)?))) {
            done += s.done as usize;
            if agg == "list" && !s.text.is_empty() {
                let mut o = match &self.table { None => json!({"item_id": id, "value": s.value, "text": s.text}), Some(t) => json!({"record_id": id, "resource": t, "value": s.value, "text": s.text}) };
                if !s.color.is_null() { o["color"] = s.color; }
                list.push(o);
            }
            vals.push(s.val);
        }
        match agg {
            "list" => { let mut live: Vec<Val> = vals.into_iter().filter(|v| !v.is_empty()).collect(); let v = if live.len() == 1 { live.remove(0) } else if live.is_empty() { Val::Null } else { Val::List(live.iter().map(Val::text).collect()) }; (list.into(), v) }
            "percent_done" => { let v = if vals.is_empty() { Val::Null } else { Val::Num((rust_decimal::Decimal::from(done * 100) / rust_decimal::Decimal::from(vals.len())).round_dp(1)) }; (v.json(), v) }
            a => { let v = aggregate(a, &vals).unwrap_or(Val::Null); (v.json(), v) }
        }
    }
}

/// Fields of business records, limited to the rows and fields the caller may see.
async fn records(tx: &mut Tx, table: &str, ids: &[Uuid], wants: &[String], clock: &Clock, depth: u8) -> Result<(HashMap<Uuid, HashMap<String, Cell>>, HashSet<String>)> {
    let text = |n: String| Cell { value: n.clone().into(), raw: Val::Str(n.clone()), shown: Val::Str(n) };
    let Some(r) = registry::get(table) else { return Ok((compute::titles(tx, table, ids).await?.into_iter().map(|(i, n)| (i, HashMap::from([("name".to_string(), text(n))]))).collect(), HashSet::new())) };
    if !tx.who.can(r.module, Access::Read) { return Ok(Default::default()); }
    let closed: HashSet<String> = wants.iter().filter(|w| crud::hides(&tx.who, r, w)).cloned().collect();
    let defs: Vec<(String, String, Value)> = if wants.iter().any(|w| w.starts_with("custom.")) { sqlx::query_as("select key, type, settings from custom_fields where resource = $1 and deleted_at is null").bind(r.key).fetch_all(&mut *tx.c).await? } else { vec![] };
    let own = |w: &str| r.field(w).filter(|f| !matches!(f.kind, Kind::Json)).is_some() || matches!(w, "id" | "created_at" | "updated_at" | "created_by");
    let picks: Vec<String> = wants.iter().filter(|w| own(w) && !closed.contains(*w)).map(|w| format!("'{w}', t.{w}")).collect();
    let mut q = sqlx::QueryBuilder::new(format!("select t.id, coalesce(t.{}::text, ''), jsonb_build_object({}), t.custom from {} t where t.deleted_at is null and t.id = any(", r.title, picks.join(", "), r.key));
    q.push_bind(ids).push(")"); crud::push_visible(&mut q, tx, r);
    let rows: Vec<(Uuid, String, Value, Value)> = q.build_query_as().fetch_all(&mut *tx.c).await?;
    // What they refer to is shown by name.
    let mut names: HashMap<Uuid, String> = HashMap::new();
    for w in wants { if let Some(Kind::Ref(to)) = r.field(w).map(|f| &f.kind) { let mut l: Vec<Uuid> = rows.iter().filter_map(|x| uid(&x.2[w])).collect(); l.sort(); l.dedup(); names.extend(compute::titles(tx, to, &l).await?); } }
    if defs.iter().any(|d| d.1 == "user" && wants.contains(&format!("custom.{}", d.0))) || wants.iter().any(|w| w == "created_by") { names.extend(people(tx).await?); }
    let deeper: Vec<Spec> = defs.iter().filter(|d| d.1 == "lookup" && wants.contains(&format!("custom.{}", d.0))).filter_map(|d| Spec::record(&d.0, &d.2)).collect();
    let live: Vec<Uuid> = rows.iter().map(|x| x.0).collect();
    let mut late = if deeper.is_empty() { Out::new() } else { run(tx, Home::Table(r), &live, HashMap::new(), &deeper, clock, depth).await? };
    let named = |v: &Value| { let id = v.as_str().unwrap_or_default().to_string(); Cell { shown: uid(v).and_then(|u| names.get(&u).cloned()).map(Val::Str).unwrap_or(Val::Null), raw: if id.is_empty() { Val::Null } else { Val::Str(id) }, value: v.clone() } };
    let same = |v: &Value, x: Val| Cell { value: v.clone(), raw: x.clone(), shown: x };
    let s = |v: &Value| v.as_str().map(|s| Val::Str(s.into())).unwrap_or(Val::Null);
    let strings = |v: &Value| Val::List(v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(Into::into)).collect());
    let out = rows.into_iter().map(|(id, title, v, custom)| {
        let mut m: HashMap<String, Cell> = HashMap::new();
        for w in wants {
            let cell = if let Some(k) = w.strip_prefix("custom.") {
                let Some((_, ty, set)) = defs.iter().find(|d| d.0 == k) else { continue }; let v = &custom[k];
                match ty.as_str() {
                    "lookup" => { let Some((v, x)) = late.get_mut(k).and_then(|m| m.remove(&id)) else { continue }; Cell { value: v, raw: x.clone(), shown: x } }
                    "number" => same(v, dec(v).map(Val::Num).unwrap_or(Val::Null)), "checkbox" => same(v, Val::Bool(v == true)), "date" => same(v, v.as_str().and_then(parse_date).map(Val::Date).unwrap_or(Val::Null)),
                    "select" => Cell { value: v.clone(), raw: s(v), shown: v.as_str().map(|o| Val::Str(option_label(set, o))).unwrap_or(Val::Null) },
                    "multi_select" => Cell { value: v.clone(), raw: strings(v), shown: Val::List(v.as_array().into_iter().flatten().filter_map(Value::as_str).map(|o| option_label(set, o)).collect()) },
                    "user" => named(v), _ => same(v, s(v)),
                }
            } else if !own(w) { if w == "name" { text(title.clone()) } else { continue } } else if closed.contains(w) { continue } else {
                let v = &v[w.as_str()];
                match r.field(w).map(|f| &f.kind) {
                    Some(Kind::Int | Kind::Num | Kind::Money | Kind::Pct) => same(v, dec(v).map(Val::Num).unwrap_or(Val::Null)), Some(Kind::Bool) => same(v, Val::Bool(v == true)), Some(Kind::Date) => same(v, v.as_str().and_then(parse_date).map(Val::Date).unwrap_or(Val::Null)),
                    Some(Kind::Datetime) => same(v, v.as_str().and_then(parse_time).map(Val::Time).unwrap_or(Val::Null)), None if w.ends_with("_at") => same(v, v.as_str().and_then(parse_time).map(Val::Time).unwrap_or(Val::Null)),
                    Some(Kind::Ref(_)) => named(v), None if w == "created_by" => named(v), Some(Kind::Tags | Kind::Refs(_)) => same(v, strings(v)),
                    Some(Kind::Enum(_)) => Cell { value: v.clone(), raw: s(v), shown: v.as_str().map(|x| Val::Str(humanise(x))).unwrap_or(Val::Null) }, _ => same(v, s(v)),
                }
            };
            m.insert(w.clone(), cell);
        }
        (id, m)
    }).collect();
    Ok((out, closed))
}
fn option_label(set: &Value, id: &str) -> String { set["options"].as_array().into_iter().flatten().find(|o| o["id"] == id).and_then(|o| o["label"].as_str()).unwrap_or(id).to_string() }

/// Fills the lookup fields of listed records in place.
pub async fn fill(tx: &mut Tx, r: &'static Resource, rows: &mut [Value]) -> Result<()> {
    let specs = on_records(tx, r.key).await?; if specs.is_empty() || rows.is_empty() { return Ok(()); }
    let ids: Vec<Uuid> = rows.iter().filter_map(|x| uid(&x["id"])).collect(); let clock = Clock::load(tx).await?;
    let mut out = run(tx, Home::Table(r), &ids, HashMap::new(), &specs, &clock, DEPTH).await?;
    for x in rows.iter_mut().filter(|x| x["custom"].is_object()) { let Some(id) = uid(&x["id"]) else { continue }; for (k, by) in &mut out { x["custom"][k.as_str()] = by.remove(&id).map(|v| v.0).unwrap_or_default(); } }
    Ok(())
}

// ───────────── checks when one is set up ─────────────
/// A place values are kept: a board, or a table of business records.
#[derive(Debug, Clone, PartialEq, Eq, Hash)] enum Place { Board(Uuid, bool), Table(&'static str) }
type Node = (Place, String);
struct Plan { boards: HashMap<Uuid, Board>, lookups: HashMap<&'static str, Vec<Spec>> }
impl Plan {
    async fn board(&mut self, tx: &mut Tx, id: Uuid) -> Result<Option<&Board>> { if let std::collections::hash_map::Entry::Vacant(e) = self.boards.entry(id) { match Board::load_many(tx, &[id]).await?.remove(&id) { Some(b) => { e.insert(b); } None => return Ok(None) } } Ok(self.boards.get(&id)) }
    /// Where a way leads from a place. `None` when it leads nowhere at all.
    async fn places(&mut self, tx: &mut Tx, from: &Place, way: &str) -> Result<Option<Vec<Place>>> {
        let Some((of, key)) = way.rsplit_once('.') else {
            return Ok(match from {
                Place::Board(b, sub) => match self.board(tx, *b).await?.and_then(|b| b.col(*sub, way)) { Some(c) if c.ty == T::Relation => Some(ids(&c.settings["board_ids"]).into_iter().map(|b| Place::Board(b, false)).collect()), Some(c) if c.ty == T::Record => Some(registry::get(c.settings["resource"].as_str().unwrap_or("")).map(|r| Place::Table(r.key)).into_iter().collect()), _ => None },
                Place::Table(t) => registry::get(t).and_then(|r| r.field(way)).and_then(|f| match f.kind { Kind::Ref(to) => Some(registry::get(to).map(|r| Place::Table(r.key)).into_iter().collect()), _ => None }),
            });
        };
        let table = match from { Place::Board(..) => "items", Place::Table(t) => t };
        if let Some(r) = resource(of) { return Ok(points(r, key, table).then(|| vec![Place::Table(r.key)])); }
        let mut out = vec![];
        for (b, c) in back(tx, of, key).await? {
            let here = match from { Place::Board(h, _) => c.ty == T::Relation && { let l = ids(&c.settings["board_ids"]); l.is_empty() || l.contains(h) }, Place::Table(t) => c.ty == T::Record && c.settings["resource"] == **t };
            if here { out.push(Place::Board(b, false)); }
        }
        Ok((!out.is_empty()).then_some(out))
    }
    async fn knows(&mut self, tx: &mut Tx, at: &Place, f: &str) -> Result<bool> {
        if matches!(f, "name" | "id" | "created_at" | "updated_at" | "created_by") { return Ok(true); }
        Ok(match at {
            Place::Board(b, sub) => { let k = f.strip_suffix(".end").or_else(|| f.strip_suffix(".start")).unwrap_or(f); self.board(tx, *b).await?.is_some_and(|b| b.col(*sub, k).is_some() || matches!(f, "group_id" | "parent_id" | "updated_by" | "position" | "seq")) }
            Place::Table(t) => match f.strip_prefix("custom.") { Some(k) => sqlx::query_scalar("select exists(select 1 from custom_fields where resource = $1 and key = $2 and deleted_at is null)").bind(t).bind(k).fetch_one(&mut *tx.c).await?, None => registry::get(t).and_then(|r| r.field(f)).is_some_and(|f| !matches!(f.kind, Kind::Json)) },
        })
    }
    /// What a value is worked out from, and whether getting there crosses a link.
    async fn reads(&mut self, tx: &mut Tx, (at, key): &Node) -> Result<Vec<(Node, bool)>> {
        let spec = match at {
            Place::Table(t) => { let Some(k) = key.strip_prefix("custom.") else { return Ok(vec![]) }; if !self.lookups.contains_key(t) { let l = on_records(tx, t).await?; self.lookups.insert(t, l); } self.lookups[t].iter().find(|s| s.key == k).cloned() }
            Place::Board(b, sub) => {
                let Some(b) = self.board(tx, *b).await? else { return Ok(vec![]) }; let Some(c) = b.col(*sub, key) else { return Ok(vec![]) };
                match c.ty {
                    T::Formula => return Ok(compute::compile(b, *sub, c).map(|f| f.refs()).unwrap_or_default().into_iter().map(|r| ((at.clone(), r), false)).collect()),
                    T::Rollup => return Ok(c.settings["source_column"].as_str().map(|s| ((Place::Board(b.id, true), s.to_string()), true)).into_iter().collect()),
                    T::Mirror => Spec::column(key, &c.settings), _ => None,
                }
            }
        };
        let Some(s) = spec else { return Ok(vec![]) }; let mut out = vec![];
        for p in self.places(tx, at, &s.through).await?.unwrap_or_default() { for f in s.reads() { out.push(((p.clone(), f), true)); } }
        Ok(out)
    }
}
/// Refuses values that would end up depending on themselves, or that are read across too many links.
async fn trace(tx: &mut Tx, m: &mut Plan, start: Node, name: &str) -> Result<()> {
    let mut edges: HashMap<Node, Vec<(Node, bool)>> = HashMap::new(); let mut todo = vec![start.clone()];
    while let Some(n) = todo.pop() { if edges.contains_key(&n) { continue; } if edges.len() > 5000 { return field("settings", "This depends on too many other fields"); } let next = m.reads(tx, &n).await?; todo.extend(next.iter().map(|x| x.0.clone())); edges.insert(n, next); }
    fn far(n: &Node, e: &HashMap<Node, Vec<(Node, bool)>>, on: &mut HashSet<Node>, known: &mut HashMap<Node, usize>) -> Option<usize> {
        if let Some(d) = known.get(n) { return Some(*d); } if !on.insert(n.clone()) { return None; }
        let mut d = 0; for (x, hop) in &e[n] { d = d.max(far(x, e, on, known)? + *hop as usize); }
        on.remove(n); known.insert(n.clone(), d); Some(d)
    }
    match far(&start, &edges, &mut HashSet::new(), &mut HashMap::new()) {
        None => field("settings", format!("{name} would depend on itself through the fields it reads")),
        Some(d) if d > DEPTH as usize => field("settings", format!("{name} would read across {d} links in a row. The most is {DEPTH}.")), _ => Ok(()),
    }
}
/// Holds a lookup to what exists: the way there, the field at its end, and the filter's fields.
async fn sound(tx: &mut Tx, m: &mut Plan, at: &Place, s: &Spec) -> Result<()> {
    let Some(places) = m.places(tx, at, &s.through).await? else { return field("settings", if s.through.contains('.') { format!("Nothing links here through `{}`", s.through) } else { "Choose a link to look through: connected items or a linked record".into() }) };
    Filter::parse(&s.filter).map_err(|e| Error::Field { field: "settings".into(), message: e })?;
    for f in s.reads() { let mut any = places.is_empty(); for p in &places { any = any || m.knows(tx, p, &f).await?; } if !any { return field("settings", format!("There is no field `{f}` on the linked records")); } }
    Ok(())
}
async fn as_system<X>(tx: &mut Tx, go: impl AsyncFnOnce(&mut Tx) -> Result<X>) -> Result<X> { let was = std::mem::replace(&mut tx.who.system, true); let r = go(tx).await; tx.who.system = was; r }

/// Checks a mirror, rollup or formula column as it is about to be: `c` holds the new settings.
pub async fn check_column(tx: &mut Tx, b: &Board, c: Column) -> Result<()> {
    let mut b = b.clone(); let (id, sub, key, name) = (b.id, c.sub, c.key.clone(), c.name.clone()); let spec = if c.ty == T::Mirror { Spec::column(&key, &c.settings) } else { None };
    match b.cols.iter_mut().find(|x| x.sub == sub && x.key == key) { Some(x) => *x = c, None => b.cols.push(c) }
    // Loops can run through boards this person can't open, so the check sees them all. It names only this column.
    as_system(tx, async |tx| {
        let mut m = Plan { boards: HashMap::from([(id, b)]), lookups: HashMap::new() }; let at = Place::Board(id, sub);
        if let Some(s) = &spec { sound(tx, &mut m, &at, s).await?; }
        trace(tx, &mut m, (at, key), &name).await
    }).await
}
/// The same for a lookup field on business records.
pub async fn check_record(tx: &mut Tx, resource: &str, key: &str, name: &str, settings: &Value) -> Result<()> {
    let Some(r) = registry::get(resource) else { return Ok(()) }; let Some(s) = Spec::record(key, settings) else { return field("settings", "Say which link to look through and which field to show") };
    if !keystead_core::value::AGGS.contains(&s.agg.as_str()) { return field("settings", "Unknown aggregate"); }
    as_system(tx, async |tx| {
        let mut l = on_records(tx, r.key).await?; l.retain(|x| x.key != key); l.push(s.clone());
        let mut m = Plan { boards: HashMap::new(), lookups: HashMap::from([(r.key, l)]) }; let at = Place::Table(r.key);
        sound(tx, &mut m, &at, &s).await?; trace(tx, &mut m, (at, format!("custom.{key}")), name).await
    }).await
}

/// Values of computed columns for every item of a board the caller sees, for questions that run in SQL.
pub async fn whole_board(tx: &mut Tx, board: Uuid, keys: &[String]) -> Result<HashMap<String, Vec<(Uuid, Val)>>> {
    let b = Board::load(tx, board).await?; let clock = Clock::load(tx).await?; clock.pin(tx).await?;
    let rows: Vec<Row> = sqlx::query_as(&format!("select {ROW} from items t where t.board_id = $1 and t.deleted_at is null and t.archived_at is null and t.parent_id is null")).bind(board).fetch_all(&mut *tx.c).await?;
    let mut items: Vec<Item> = rows.into_iter().map(Item::from).collect(); compute::compute(tx, &b, &mut items, Some(keys.to_vec()), &clock, DEPTH).await?;
    Ok(keys.iter().map(|k| (k.clone(), items.iter_mut().filter_map(|i| Some((i.row.id, i.vals.remove(k)?))).collect())).collect())
}
/// Values of lookup fields for every record of a kind the caller sees.
pub async fn whole_table(tx: &mut Tx, r: &'static Resource, keys: &[String]) -> Result<HashMap<String, Vec<(Uuid, Val)>>> {
    let clock = Clock::load(tx).await?; clock.pin(tx).await?; let specs: Vec<Spec> = on_records(tx, r.key).await?.into_iter().filter(|s| keys.contains(&s.key)).collect();
    let mut q = sqlx::QueryBuilder::new(format!("select t.id from {} t where t.deleted_at is null", r.key)); crud::push_visible(&mut q, tx, r);
    let ids: Vec<Uuid> = q.build_query_scalar().fetch_all(&mut *tx.c).await?;
    Ok(run(tx, Home::Table(r), &ids, HashMap::new(), &specs, &clock, DEPTH).await?.into_iter().map(|(k, m)| (k, m.into_iter().map(|(i, v)| (i, v.1)).collect())).collect())
}
