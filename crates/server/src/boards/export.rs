//! Boards as files: spreadsheet, CSV and JSON.
use super::{compute::{self, Item}, model::*, query::{self, Q}};
use crate::{bulk::dump, ctx::{Ctx, Tx}, error::{Result, bad}, wire::format::Format as Kind};
use axum::{extract::{Path, Query}, response::Response};
use keystead_core::value::Val;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

#[derive(Deserialize)] pub struct ExportQ { #[serde(default = "csv_kind")] format: String, filter: Option<String>, subitems: Option<bool> }
fn csv_kind() -> String { "csv".into() }

/// Spreadsheets run cells that start with these as formulas, so text gets a leading quote.
pub fn safe(s: &str) -> String { if s.starts_with(['=', '+', '-', '@', '\t', '\r']) { format!("'{s}") } else { s.into() } }
pub fn quote(s: &str) -> String { if s.contains([',', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.into() } }

enum Cell { Num(rust_decimal::Decimal), Date(chrono::NaiveDate), Text(String) }
impl Cell { fn json(self) -> Value { match self { Cell::Num(n) => crate::wire::accept::decimal(n), Cell::Date(d) => json!(d), Cell::Text(t) if t.is_empty() => Value::Null, Cell::Text(t) => t.into() } } }

pub async fn export_h(ctx: Ctx, Path(id): Path<Uuid>, Query(q): Query<ExportQ>) -> Result<Response> {
    ctx.may("exports")?; let Some(f) = Kind::named(&q.format) else { return bad("`format` must be csv, xlsx, json, ndjson or xml") };
    let mut tx = ctx.tx().await?; let b = Board::load(&mut tx, id).await?; let clock = Clock::load(&mut tx).await?;
    crate::security::log::add(&mut tx, "exported", "board", Some(id), &b.name, json!({"format": f.ext()}));
    let ids = query::all_ids(&mut tx, &b, &Q { filter: q.filter.map(Value::from).unwrap_or(Value::Null), ..Default::default() }, &clock).await?;
    let name: String = b.name.chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '_' }).take(80).collect(); let sub = q.subitems.unwrap_or(true);
    dump::stream(tx, f, &name, move |tx, out| Box::pin(async move {
        let names = people(tx).await?; let groups: HashMap<Uuid, String> = sqlx::query_as("select id, name from groups where board_id = $1").bind(b.id).fetch_all(&mut *tx.c).await?.into_iter().collect();
        let mut linked: HashMap<Uuid, String> = HashMap::new(); let whole = f == Kind::Json;
        if whole {
            let cols: Vec<Value> = b.cols.iter().filter(|c| c.visible).map(|c| json!({"key": c.key, "name": c.name, "type": c.ty.key(), "scope": if c.sub { "subitem" } else { "item" }, "settings": c.settings})).collect();
            let head = json!({"board": {"id": b.id, "name": b.name}, "groups": groups.iter().map(|(i, n)| json!({"id": i, "name": n})).collect::<Vec<_>>(), "columns": cols}).to_string();
            out.text(&format!("{},\"items\":", &head[..head.len() - 1])).await?; out.start(&[]).await?;
        } else { let cols = columns_of(&b); let none = HashMap::new(); out.start(&Sheet { b: &b, cols: &cols, names: &names, linked: &none, groups: &groups, parents: &none }.head()).await?; }
        for page in ids.chunks(dump::PAGE) {
            let items = query::with_ids(tx, &b, page, sub, &clock).await?; let labels = compute::labels(tx, &b, &items.iter().collect::<Vec<_>>()).await?;
            if whole { out.values(nest(&items).into_iter().map(|i| i.json(&b)).collect()).await?; linked.extend(labels); continue; }
            let parents: HashMap<Uuid, String> = items.iter().map(|i| (i.row.id, i.row.name.clone())).collect(); let cols = columns_of(&b); let sheet = Sheet { b: &b, cols: &cols, names: &names, linked: &labels, groups: &groups, parents: &parents };
            let rows = nest(&items).into_iter().map(|i| sheet.row(i).into_iter().map(Cell::json).collect()).collect(); out.rows(rows).await?;
        }
        if whole { out.close().await?; out.text(&format!(",\"labels\":{}}}", json!(linked))).await?; }
        Ok(())
    })).await
}
/// Items as people read them, one object per item under the columns' names, for answers that aren't JSON.
pub async fn readable(tx: &mut Tx, b: &Board, items: &[Item], linked: &HashMap<Uuid, String>) -> Result<Vec<Value>> {
    let names = people(tx).await?; let groups: HashMap<Uuid, String> = sqlx::query_as("select id, name from groups where board_id = $1").bind(b.id).fetch_all(&mut *tx.c).await?.into_iter().collect();
    let up: Vec<Uuid> = items.iter().filter_map(|i| i.row.parent_id).collect(); let parents: HashMap<Uuid, String> = sqlx::query_as("select id, name from items where id = any($1)").bind(&up).fetch_all(&mut *tx.c).await?.into_iter().collect();
    let cols = columns_of(b); let sheet = Sheet { b, cols: &cols, names: &names, linked, groups: &groups, parents: &parents };
    let head = sheet.head();
    Ok(items.iter().map(|i| { let mut o = json!({"id": i.row.id}); for (h, c) in head.iter().zip(sheet.row(i)) { o[h] = c.json(); } o["created_at"] = json!(i.row.created_at); o["updated_at"] = json!(i.row.updated_at); o }).collect())
}
fn columns_of(b: &Board) -> Vec<&Column> { b.seen(false).chain(b.seen(true)).filter(|c| c.ty != keystead_core::columns::ColumnType::Button).collect() }
/// What it takes to write an item as a row of text.
struct Sheet<'a> { b: &'a Board, cols: &'a [&'a Column], names: &'a HashMap<Uuid, String>, linked: &'a HashMap<Uuid, String>, groups: &'a HashMap<Uuid, String>, parents: &'a HashMap<Uuid, String> }
impl Sheet<'_> {
    fn head(&self) -> Vec<String> { ["Key", "Group", "Name", "Parent"].into_iter().map(String::from).chain(self.cols.iter().map(|c| if c.sub { format!("Subitem: {}", c.name) } else { c.name.clone() })).collect() }
    fn row(&self, i: &Item) -> Vec<Cell> {
        let name = |s: &str| Uuid::parse_str(s).ok().and_then(|u| self.names.get(&u).or_else(|| self.linked.get(&u)).cloned());
        let mut r = vec![Cell::Text(i.row.key(self.b)), Cell::Text(i.row.group_id.and_then(|g| self.groups.get(&g).cloned()).unwrap_or_default()), Cell::Text(i.row.name.clone()), Cell::Text(i.row.parent_id.and_then(|p| self.parents.get(&p).cloned()).unwrap_or_default())];
        r.extend(self.cols.iter().map(|c| if c.sub != i.sub() { Cell::Text(String::new()) } else { let t = i.text(c, &name); match i.raw(self.b, &c.key) { Some(Val::Num(n)) => Cell::Num(n), Some(Val::Date(d)) if t == d.to_string() => Cell::Date(d), _ => Cell::Text(t) } })); r
    }
}
/// A board as CSV with its name, as the caller of the transaction sees it.
pub async fn sheet(tx: &mut Tx, id: Uuid) -> Result<(String, String)> {
    let b = Board::load(tx, id).await?; let clock = Clock::load(tx).await?;
    let all = query::find_all(tx, &b, Q { include_subitems: true, ..Default::default() }, &clock).await?;
    let names = people(tx).await?; let linked = compute::labels(tx, &b, &all.iter().collect::<Vec<_>>()).await?;
    let groups: HashMap<Uuid, String> = sqlx::query_as("select id, name from groups where board_id = $1").bind(id).fetch_all(&mut *tx.c).await?.into_iter().collect();
    let (head, rows) = grid(&b, &all, &names, &linked, &groups); Ok((b.name.clone(), csv(&head, &rows)))
}
fn grid(b: &Board, all: &[Item], names: &HashMap<Uuid, String>, linked: &HashMap<Uuid, String>, groups: &HashMap<Uuid, String>) -> (Vec<String>, Vec<Vec<Cell>>) {
    let parents: HashMap<Uuid, String> = all.iter().map(|i| (i.row.id, i.row.name.clone())).collect();
    let cols = columns_of(b); let sheet = Sheet { b, cols: &cols, names, linked, groups, parents: &parents };
    (sheet.head(), nest(all).into_iter().map(|i| sheet.row(i)).collect())
}
fn csv(head: &[String], rows: &[Vec<Cell>]) -> String {
    let mut out = String::from("\u{feff}"); // tells spreadsheets this is UTF-8
    out += &head.iter().map(|h| quote(&safe(h))).collect::<Vec<_>>().join(","); out += "\r\n";
    for r in rows { out += &r.iter().map(|c| match c { Cell::Num(n) => n.normalize().to_string(), Cell::Date(d) => d.to_string(), Cell::Text(t) => quote(&safe(t)) }).collect::<Vec<_>>().join(","); out += "\r\n"; }
    out
}
/// Subitems straight after their parent.
fn nest(all: &[Item]) -> Vec<&Item> {
    let here: HashSet<Uuid> = all.iter().map(|i| i.row.id).collect(); let mut kids: HashMap<Uuid, Vec<&Item>> = HashMap::new(); let mut stack = vec![];
    for i in all { match i.row.parent_id.filter(|p| here.contains(p)) { Some(p) => kids.entry(p).or_default().push(i), None => stack.push(i) } }
    stack.reverse(); let mut out = Vec::with_capacity(all.len());
    while let Some(i) = stack.pop() { out.push(i); if let Some(k) = kids.remove(&i.row.id) { stack.extend(k.into_iter().rev()); } }
    out
}
#[cfg(test)]
mod tests { #[test] fn formulas_are_defused() { assert_eq!(super::safe("=1+1"), "'=1+1"); assert_eq!(super::safe("a=1"), "a=1"); assert_eq!(super::quote("a\"b"), "\"a\"\"b\""); } }
