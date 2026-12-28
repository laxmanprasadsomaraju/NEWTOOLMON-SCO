//! Lists as files people hand on: a PDF with the organisation's name on it and a workbook. Used by the client's statement and the tax overview.
use crate::{ctx::{Ctx, Tx}, error::{Error, Result}, insight::export::File};
use axum::{http::header, response::{IntoResponse, Response}};
use keystead_core::money;
use keystead_paper::{Block, Grid, Paper, Report};
use rust_decimal::{Decimal, prelude::ToPrimitive};
use rust_xlsxwriter::{ExcelDateTime, Format, Workbook, XlsxError};

#[derive(Debug, Clone)] pub enum Cell { Text(String), Day(Option<chrono::NaiveDate>), Money(Option<Decimal>), Pct(Decimal) }
impl Cell {
    pub fn text(&self) -> String { match self { Cell::Text(t) => t.clone(), Cell::Day(d) => d.map(|d| d.format("%-d %b %Y").to_string()).unwrap_or_default(), Cell::Money(m) => m.map(amount).unwrap_or_default(), Cell::Pct(p) => format!("{} %", p.normalize()) } }
}
/// `foot` is the last row, in bold; numbers in it line up with the ones above.
#[derive(Debug, Clone, Default)] pub struct Sheet { pub title: String, pub subtitle: String, pub columns: Vec<(&'static str, bool)>, pub rows: Vec<Vec<Cell>>, pub foot: Option<Vec<Cell>>, pub said: Vec<String> }
#[derive(Debug, Clone, Default)] pub struct Listing { pub name: String, pub title: String, pub subtitle: String, pub facts: Vec<String>, pub footer: String, pub landscape: bool, pub sheets: Vec<Sheet> }

/// 1,234.50
pub fn amount(d: Decimal) -> String {
    let mut r = money::round2(d); r.rescale(2); let s = r.abs().to_string(); let (int, frac) = s.split_once('.').unwrap_or((&s, "00")); let mut out = String::new();
    for (i, c) in int.chars().enumerate() { if i > 0 && (int.len() - i).is_multiple_of(3) { out.push(','); } out.push(c); } format!("{}{out}.{frac}", if r.is_sign_negative() && !r.is_zero() { "-" } else { "" })
}
fn sheet_name(t: &str) -> String { let n: String = t.chars().filter(|c| !matches!(c, '[' | ']' | ':' | '*' | '?' | '/' | '\\' | '\'')).take(31).collect(); if n.trim().is_empty() { "List".into() } else { n } }
fn workbook(l: &Listing) -> std::result::Result<Vec<u8>, XlsxError> {
    let mut w = Workbook::new(); let bold = Format::new().set_bold(); let (day, money, pct) = (Format::new().set_num_format("yyyy-mm-dd"), Format::new().set_num_format("#,##0.00"), Format::new().set_num_format("0.##\" %\"")); let sum = Format::new().set_num_format("#,##0.00").set_bold(); let mut used = std::collections::HashSet::new();
    for (n, s) in l.sheets.iter().enumerate() {
        let sh = w.add_worksheet(); let mut name = sheet_name(if s.title.is_empty() { &l.title } else { &s.title }); if !used.insert(name.to_lowercase()) { name = sheet_name(&format!("{} {}", n + 1, name)); used.insert(name.to_lowercase()); } sh.set_name(&name)?;
        for (x, c) in s.columns.iter().enumerate() { sh.write_string_with_format(0, x as u16, c.0, &bold)?; sh.set_column_width(x as u16, if c.1 { 14 } else { 22 })?; }
        for (y, r) in s.rows.iter().chain(&s.foot).enumerate() { let last = y == s.rows.len(); for (x, c) in r.iter().enumerate() { let (y, x) = (y as u32 + 1, x as u16); match c {
            Cell::Text(t) if t.is_empty() => {} Cell::Text(t) => { let t: String = t.chars().take(32_000).collect(); if last { sh.write_string_with_format(y, x, t, &bold)?; } else { sh.write_string(y, x, t)?; } }
            Cell::Day(Some(d)) => { sh.write_datetime_with_format(y, x, &ExcelDateTime::parse_from_str(&d.to_string())?, &day)?; } Cell::Money(Some(m)) => { sh.write_number_with_format(y, x, m.to_f64().unwrap_or(0.0), if last { &sum } else { &money })?; } Cell::Pct(p) => { sh.write_number_with_format(y, x, p.to_f64().unwrap_or(0.0), &pct)?; } _ => {}
        } } }
        sh.set_freeze_panes(1, 0)?;
    }
    w.save_to_buffer()
}
pub async fn file(tx: &mut Tx, l: Listing, kind: &str) -> Result<File> {
    let name: String = l.name.clone();
    match kind {
        "xlsx" => Ok(File { bytes: tokio::task::spawn_blocking(move || workbook(&l)).await.map_err(|e| Error::Internal(e.into()))?.map_err(|e| Error::Internal(e.into()))?, name: format!("{name}.xlsx"), mime: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" }),
        "pdf" => {
            let brand = crate::agreements::paper::brand(tx).await?;
            let r = Report { title: l.title, subtitle: l.subtitle, facts: l.facts, footer: l.footer, landscape: l.landscape, paper: Paper::A4, blocks: l.sheets.into_iter().map(|s| Block::Table { title: s.title, subtitle: s.subtitle, said: s.said, grid: Grid { columns: s.columns.iter().map(|c| (c.0.to_string(), c.1)).collect(), kinds: vec![0; s.rows.len()], rows: s.rows.iter().map(|r| r.iter().map(|c| (c.text(), None)).collect()).collect(), foot: s.foot.map(|f| f.iter().map(Cell::text).collect()) } }).collect() };
            Ok(File { bytes: tokio::task::spawn_blocking(move || keystead_paper::report(&r, &brand)).await.map_err(|e| Error::Internal(e.into()))?.map_err(crate::agreements::paper::wrong)?, name: format!("{name}.pdf"), mime: "application/pdf" })
        }
        _ => crate::error::field("as", "Use pdf or xlsx"),
    }
}
pub fn answer(ctx: &Ctx, f: File) -> Result<Response> { ctx.may("exports")?; Ok(send(f)) }
pub fn send(f: File) -> Response { ([(header::CONTENT_TYPE, f.mime.to_string()), (header::CONTENT_DISPOSITION, crate::boards::files::disposition(true, &f.name)), (header::CACHE_CONTROL, "no-store".into())], f.bytes).into_response() }

#[cfg(test)]
mod tests { use super::*; #[test] fn amounts_are_grouped() { let d = |s: &str| amount(s.parse().unwrap()); assert_eq!(d("1234567.5"), "1,234,567.50"); assert_eq!(d("-999.999"), "-1,000.00"); assert_eq!(d("-0.001"), "0.00"); assert_eq!(d("12"), "12.00"); } }
