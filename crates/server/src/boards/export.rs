//! Boards as files: spreadsheet, CSV and JSON.
use super::{compute::{self, Item}, model::*, query::{self, Q}};
use crate::{ctx::{Ctx, Tx}, error::{Error, Result, bad}};
use axum::{extract::{Path, Query}, http::header, response::{IntoResponse, Response}};
use keystead_core::value::Val;
use rust_decimal::prelude::ToPrimitive;
use rust_xlsxwriter::{ExcelDateTime, Format, Workbook, XlsxError};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

#[derive(Deserialize)] pub struct ExportQ { #[serde(default = "csv_kind")] format: String, filter: Option<String>, subitems: Option<bool> }
fn csv_kind() -> String { "csv".into() }

/// Spreadsheets run cells that start with these as formulas, so text gets a leading quote.
pub fn safe(s: &str) -> String { if s.starts_with(['=', '+', '-', '@', '\t', '\r']) { format!("'{s}") } else { s.into() } }
pub fn quote(s: &str) -> String { if s.contains([',', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.into() } }
fn excel(e: XlsxError) -> Error { Error::Internal(e.into()) }

enum Cell { Num(rust_decimal::Decimal), Date(chrono::NaiveDate), Text(String) }

pub async fn export_h(ctx: Ctx, Path(id): Path<Uuid>, Query(q): Query<ExportQ>) -> Result<Response> {
    ctx.may("exports")?;
    let mut tx = ctx.tx().await?; let b = Board::load(&mut tx, id).await?; let clock = Clock::load(&mut tx).await?;
    crate::security::log::add(&mut tx, "exported", "board", Some(id), &b.name, json!({"format": q.format}));
    let all = query::find_all(&mut tx, &b, Q { filter: q.filter.map(Value::from).unwrap_or(Value::Null), include_subitems: q.subitems.unwrap_or(true), ..Default::default() }, &clock).await?;
    let names = people(&mut tx).await?; let linked = compute::labels(&mut tx, &b, &all.iter().collect::<Vec<_>>()).await?;
    let groups: HashMap<Uuid, String> = sqlx::query_as("select id, name from groups where board_id = $1").bind(id).fetch_all(&mut *tx.c).await?.into_iter().collect();
    let base: String = b.name.chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '_' }).take(80).collect();
    let send = |mime: &str, ext: &str, body: Vec<u8>| ([(header::CONTENT_TYPE, mime.to_string()), (header::CONTENT_DISPOSITION, super::files::disposition(true, &format!("{base}.{ext}")))], body).into_response();
    let ordered = nest(&all);
    if q.format == "json" {
        let cols: Vec<Value> = b.cols.iter().filter(|c| c.visible).map(|c| json!({"key": c.key, "name": c.name, "type": c.ty.key(), "scope": if c.sub { "subitem" } else { "item" }, "settings": c.settings})).collect();
        let body = json!({"board": {"id": b.id, "name": b.name}, "groups": groups.iter().map(|(i, n)| json!({"id": i, "name": n})).collect::<Vec<_>>(), "columns": cols, "items": ordered.iter().map(|i| i.json(&b)).collect::<Vec<_>>(), "labels": linked});
        return Ok(send("application/json", "json", serde_json::to_vec(&body).map_err(|e| Error::Internal(e.into()))?));
    }
    let (head, rows) = grid(&b, &all, &names, &linked, &groups);
    match q.format.as_str() {
        "csv" => {
            Ok(send("text/csv; charset=utf-8", "csv", csv(&head, &rows).into_bytes()))
        }
        "xlsx" => {
            let mut w = Workbook::new(); let s = w.add_worksheet(); let (bold, date) = (Format::new().set_bold(), Format::new().set_num_format("yyyy-mm-dd"));
            let cut = |t: &str| t.chars().take(32_000).collect::<String>(); // a cell holds at most 32,767 characters
            for (x, h) in head.iter().enumerate() { s.write_string_with_format(0, x as u16, cut(h), &bold).map_err(excel)?; }
            for (y, r) in rows.iter().enumerate() { let y = y as u32 + 1; for (x, c) in r.iter().enumerate() { let x = x as u16; match c {
                Cell::Num(n) => { s.write_number(y, x, n.to_f64().unwrap_or(0.0)).map_err(excel)?; } // xlsx stores doubles
                Cell::Date(d) => match ExcelDateTime::parse_from_str(&d.to_string()) { Ok(e) => { s.write_datetime_with_format(y, x, &e, &date).map_err(excel)?; } Err(_) => { s.write_string(y, x, d.to_string()).map_err(excel)?; } },
                Cell::Text(t) if t.is_empty() => {} Cell::Text(t) => { s.write_string(y, x, cut(t)).map_err(excel)?; }
            } } }
            s.set_freeze_panes(1, 0).map_err(excel)?;
            Ok(send("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", "xlsx", w.save_to_buffer().map_err(excel)?))
        }
        _ => bad("`format` must be csv, xlsx or json"),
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
    let ordered = nest(all);
    let name = |s: &str| Uuid::parse_str(s).ok().and_then(|u| names.get(&u).or_else(|| linked.get(&u)).cloned());
    let titles: HashMap<Uuid, &str> = all.iter().map(|i| (i.row.id, i.row.name.as_str())).collect();
    let cols: Vec<&Column> = b.seen(false).chain(b.seen(true)).filter(|c| c.ty != keystead_core::columns::ColumnType::Button).collect();
    let head: Vec<String> = ["Key", "Group", "Name", "Parent"].into_iter().map(String::from).chain(cols.iter().map(|c| if c.sub { format!("Subitem: {}", c.name) } else { c.name.clone() })).collect();
    let rows = ordered.iter().map(|i| {
        let mut r = vec![Cell::Text(i.row.key(b)), Cell::Text(i.row.group_id.and_then(|g| groups.get(&g).cloned()).unwrap_or_default()), Cell::Text(i.row.name.clone()), Cell::Text(i.row.parent_id.and_then(|p| titles.get(&p)).unwrap_or(&"").to_string())];
        r.extend(cols.iter().map(|c| if c.sub != i.sub() { Cell::Text(String::new()) } else { let t = i.text(c, &name); match i.raw(b, &c.key) { Some(Val::Num(n)) => Cell::Num(n), Some(Val::Date(d)) if t == d.to_string() => Cell::Date(d), _ => Cell::Text(t) } })); r
    }).collect();
    (head, rows)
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
