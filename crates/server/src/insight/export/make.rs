//! From figures to files. Nothing here reads the database or the network, so it can run beside other work.
use uuid::Uuid;
use super::{File, Made};
use crate::{agreements::paper::wrong, boards::export::safe, error::{Error, Result, bad}, wire::format::csv_line};
use chrono::NaiveDate;
use keystead_charts::{Table, Widget, draw, figures::{LEVEL, long_day}, page::{self, Place, tint}, table};
use keystead_paper::{self as lib, Block, Brand, Card, Grid, Paper, Report};
use rust_xlsxwriter::{Color, ExcelDateTime, Format as Cell, FormatAlign, Workbook, Worksheet, XlsxError};
use serde_json::Value;
use std::{collections::HashSet, io::Write};

#[derive(Clone, Copy, PartialEq, Debug)] pub enum Format { Pdf, Xlsx, Csv, Png, Svg }
#[derive(Clone, Copy, PartialEq)] pub enum Orientation { Auto, Portrait, Landscape }
impl Format { pub fn of(s: &str) -> Self { match s { "xlsx" => Self::Xlsx, "csv" => Self::Csv, "png" => Self::Png, "svg" => Self::Svg, _ => Self::Pdf } } pub fn ext(self) -> &'static str { match self { Self::Pdf => "pdf", Self::Xlsx => "xlsx", Self::Csv => "csv", Self::Png => "png", Self::Svg => "svg" } } }
#[derive(Default)] pub enum Content { #[default] Nothing, Figures(Box<Widget>), /** A rich text as the editor keeps it. */ Words(Value), Big(String, String), Said(String) }
/// A widget with its place on the page of twelve columns.
#[derive(Default)] pub struct Part { pub id: Uuid, /** It follows a saved report. */ pub linked: bool, pub x: f64, pub y: f64, pub w: f64, pub h: f64, pub title: String, pub content: Content, pub said: Vec<String> }
pub struct Sheet { pub name: String, pub about: String, pub org: String, pub by: String, pub path: String, pub brand: Brand, pub today: NaiveDate, pub currency: String, pub week_start: u32, /** The dashboard's look. */ pub look: Value, pub filters: Vec<(String, String)>, pub parts: Vec<Part>, /** One report, so no grid. */ pub single: bool }
impl Sheet {
    pub fn empty(today: NaiveDate) -> Self { Self { name: String::new(), about: String::new(), org: String::new(), by: String::new(), path: String::new(), brand: Brand { name: String::new(), color: None, logo: None }, today, currency: String::new(), week_start: 1, look: Value::Null, filters: vec![], parts: vec![], single: false } }
    fn facts(&self) -> Vec<String> { let mut f = vec![long_day(&self.today.to_string())]; f.push(if self.filters.is_empty() { "No filters".into() } else { self.filters.iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join("; ") }); if !self.by.is_empty() { f.push(format!("By {}", self.by)); } f }
}

pub fn file(s: &Sheet, m: &Made) -> Result<File> {
    let base: String = s.name.chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { ' ' }).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect(); let base = format!("{} {}", if base.is_empty() { "Export" } else { &base }, s.today);
    let (bytes, mime, ext) = match m.format {
        Format::Pdf => (pdf(s, m)?, "application/pdf", "pdf"), Format::Xlsx => (xlsx(s).map_err(|e| Error::Internal(e.into()))?, "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", "xlsx"),
        Format::Csv => { let mut l = sheets(s); if l.is_empty() { return bad("There are no figures here to put in a CSV"); }
        if s.single { (csv(&l.remove(0).1).into_bytes(), "text/csv; charset=utf-8", "csv") } else { let mut files: Vec<(String, Vec<u8>)> = l.iter().map(|(n, t)| (format!("{n}.csv"), csv(t).into_bytes())).collect(); files.push(("Filters.csv".into(), about(s).iter().map(|(k, v)| csv_line([safe(k), safe(v)].into_iter())).collect::<String>().into_bytes())); (zipped(files)?, "application/zip", "zip") } }
        Format::Svg => (picture(s, m.dark).0.into_bytes(), "image/svg+xml", "svg"),
        Format::Png => { let (svg, w, h) = picture(s, m.dark); let scale = (24_000_000.0 / (w * h)).sqrt().min(12_000.0 / h).min(2.0); (lib::to_png(&svg, scale as f32).map_err(wrong)?, "image/png", "png") }
    };
    Ok(File { name: format!("{base}.{ext}"), mime, bytes })
}
fn zipped(files: Vec<(String, Vec<u8>)>) -> Result<Vec<u8>> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![])); let e = |e: zip::result::ZipError| Error::Internal(e.into());
    for (n, b) in files { z.start_file(n, zip::write::SimpleFileOptions::default()).map_err(e)?; z.write_all(&b).map_err(|e| Error::Internal(e.into()))?; } Ok(z.finish().map_err(e)?.into_inner())
}

// ── figures in rows ──

/// Every widget with figures and a name of its own that a file and a sheet can have.
fn sheets(s: &Sheet) -> Vec<(String, Table)> {
    let mut seen = HashSet::from(["filters".to_string(), "history".to_string()]); let mut out = vec![];
    for p in &s.parts { let Content::Figures(w) = &p.content else { continue }; let Some(t) = table(w) else { continue };
        let name: String = p.title.chars().map(|c| if "[]:*?/\\\"<>|".contains(c) || c.is_control() { ' ' } else { c }).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" "); let name = name.trim_matches(['\'', '.']); let name = if name.is_empty() { "Figures" } else { name };
        let cut = |n: usize| name.chars().take(n).collect::<String>().trim_end().to_string(); let mut full = cut(31); let mut i = 2; while !seen.insert(full.to_lowercase()) { full = format!("{} {i}", cut(27)); i += 1; } out.push((full, t)); }
    out
}
fn about(s: &Sheet) -> Vec<(String, String)> { let mut l = vec![("Name".to_string(), s.name.clone())]; if !s.about.is_empty() { l.push(("Description".into(), s.about.clone())); } l.push(("Date".into(), s.today.to_string())); if !s.by.is_empty() { l.push(("Made by".into(), s.by.clone())); }
if !s.currency.is_empty() { l.push(("Currency".into(), s.currency.clone())); }
if s.filters.is_empty() { l.push(("Filters".into(), "None".into())); } l.extend(s.filters.iter().map(|(k, v)| (format!("Filter: {k}"), v.clone())));
    for p in &s.parts { for n in p.said.iter().chain(if let Content::Said(n) = &p.content { Some(n) } else { None }) { l.push((if p.title.is_empty() { "Widget".into() } else { p.title.clone() }, n.clone())); } } l }
fn csv(t: &Table) -> String {
    let raw = |c: usize, v: &Value| match v { Value::Number(n) => n.to_string(), Value::String(x) if t.cols[c].numeric && x.parse::<f64>().is_ok() => x.clone(), v => safe(&t.text(c, v)) };
    let mut o = String::from("\u{feff}"); o += &csv_line(t.cols.iter().map(|c| safe(&c.label)));
    for r in t.rows.iter().chain(&t.foot) { o += &csv_line(r.iter().enumerate().map(|(i, v)| raw(i, v))); } o
}
/// How a column is written in a spreadsheet, and what its figures are divided by for that.
fn excel(c: &keystead_charts::figures::Col, currency: &str) -> (Cell, f64) {
    let d = c.decimals; let zeros = |n: u64| if n == 0 { String::new() } else { format!(".{}", "0".repeat(n as usize)) };
    let (f, by) = match c.format.as_deref() { Some("money") => (format!("#,##0{} [$\"{}\"]", zeros(d.unwrap_or(2)), currency.chars().filter(char::is_ascii_alphabetic).collect::<String>()), 1.0), Some("percent") => (format!("0{}%", zeros(d.unwrap_or(1))), 100.0), Some("minutes") => ("[h]:mm".into(), 1440.0), Some("hours") => (format!("#,##0{}", zeros(d.unwrap_or(2))), 1.0), _ => match d { Some(d) => (format!("#,##0{}", zeros(d)), 1.0), None => return (Cell::new(), 1.0) } };
    (Cell::new().set_num_format(f), by)
}
fn xlsx(s: &Sheet) -> std::result::Result<Vec<u8>, XlsxError> {
    let mut w = Workbook::new(); w.set_properties(&rust_xlsxwriter::DocProperties::new().set_title(&s.name).set_author(&s.by).set_company(&s.org)); let cut = |t: &str| t.chars().take(32_000).collect::<String>(); // a cell holds at most 32,767 characters
    let rule = |c: &str| u32::from_str_radix(c.trim_start_matches('#'), 16).map(Color::RGB).unwrap_or(Color::White);
    let write = |sh: &mut Worksheet, y: u32, x: u16, t: &Table, v: &Value, bold: bool, top: bool| -> std::result::Result<(), XlsxError> {
        let c = &t.cols[x as usize]; let (mut f, by) = if c.numeric { excel(c, &t.currency) } else { (Cell::new(), 1.0) }; if bold { f = f.set_bold(); }
        if top { f = f.set_border_top(rust_xlsxwriter::FormatBorder::Thin); }
        if let Some((fill, ink)) = tint(t, x as usize, v) { f = f.set_background_color(rule(&fill)).set_font_color(rule(&ink)); }
        let number = v.as_f64().or_else(|| c.numeric.then(|| v.as_str()?.parse().ok()).flatten());
        match (v, number) { (Value::Null, _) => { if top { sh.write_blank(y, x, &f)?; } } (_, Some(n)) if c.numeric => { sh.write_number_with_format(y, x, n / by, &f)?; } (Value::String(d), _) if c.format.as_deref() == Some("date") && d.len() >= 10 && let Ok(d) = ExcelDateTime::parse_from_str(&d[..10]) => { sh.write_datetime_with_format(y, x, &d, &f.set_num_format("yyyy-mm-dd").set_align(FormatAlign::Left))?; } (_, Some(n)) => { sh.write_number_with_format(y, x, n, &f)?; } _ => { sh.write_string_with_format(y, x, cut(&t.text(x as usize, v)), &f)?; } } Ok(())
    };
    let head = Cell::new().set_bold().set_background_color(Color::RGB(0xF2F2F2)).set_border_bottom(rust_xlsxwriter::FormatBorder::Thin);
    for (name, t) in sheets(s) {
        let sh = w.add_worksheet(); sh.set_name(&name)?;
        for (x, c) in t.cols.iter().enumerate() { let x = x as u16; sh.write_string_with_format(0, x, cut(&c.label), &if c.numeric { head.clone().set_align(FormatAlign::Right) } else { head.clone() })?; let widest = t.rows.iter().take(300).map(|r| t.text(x as usize, &r[x as usize]).chars().count()).max().unwrap_or(0).max(c.label.chars().count()); sh.set_column_width(x, (widest as f64 + 3.0).clamp(9.0, 60.0))?; }
        for (y, r) in t.rows.iter().enumerate() { for (x, v) in r.iter().enumerate() { write(sh, y as u32 + 1, x as u16, &t, v, t.kinds.get(y) == Some(&LEVEL), false)?; } }
        if let Some(f) = &t.foot { for (x, v) in f.iter().enumerate() { write(sh, t.rows.len() as u32 + 1, x as u16, &t, v, true, true)?; } }
        sh.set_freeze_panes(1, 0)?; if !t.rows.is_empty() && !t.cols.is_empty() { sh.autofilter(0, 0, t.rows.len() as u32, t.cols.len() as u16 - 1)?; }
    }
    let sh = w.add_worksheet(); sh.set_name("Filters")?; let bold = Cell::new().set_bold(); sh.set_column_width(0, 24)?; sh.set_column_width(1, 70)?;
    for (y, (k, v)) in about(s).iter().enumerate() { let y = y as u32; sh.write_string_with_format(y, 0, cut(k), &bold)?; sh.write_string_with_format(y, 1, cut(v), &Cell::new().set_text_wrap())?; }
    w.save_to_buffer()
}

// ── pages ──

const PX: f64 = 0.72; // points a pixel of the page takes on paper
fn words_of(v: &Value, out: &mut Vec<(String, bool)>) {
    fn flat(v: &Value) -> String { match v["text"].as_str() { Some(t) => t.into(), None => v["content"].as_array().into_iter().flatten().map(flat).collect() } }
    match v["type"].as_str() { Some("heading") => out.push((flat(v), true)), Some("paragraph") => out.push((flat(v), false)), Some("listItem" | "taskItem") => out.push((format!("• {}", flat(v)), false)), _ => for x in v["content"].as_array().into_iter().flatten() { words_of(x, out); } }
}
fn grid(t: &Table) -> Grid {
    let cell = |i: usize, v: &Value| if let (false, Value::String(s)) = (t.cols[i].numeric && v.as_str().is_some_and(|s| s.parse::<f64>().is_ok()), v) { if t.cols[i].format.as_deref() == Some("date") { t.text(i, v) } else { s.clone() } } else { t.text(i, v) };
    Grid { columns: t.cols.iter().map(|c| (c.label.clone(), c.numeric)).collect(), rows: t.rows.iter().map(|r| r.iter().enumerate().map(|(i, v)| (cell(i, v), tint(t, i, v))).collect()).collect(), kinds: if t.kinds.is_empty() { vec![0; t.rows.len()] } else { t.kinds.clone() }, foot: t.foot.as_ref().map(|f| f.iter().enumerate().map(|(i, v)| cell(i, v)).collect()) }
}
/// What stands above a picture: its own title from the look, or the widget's.
fn heads(p: &Part) -> (String, String, Vec<String>) {
    let l = match &p.content { Content::Figures(w) => &w.settings["look"], _ => &Value::Null }; let t = |k: &str| l[k].as_str().unwrap_or_default().trim().to_string(); let title = t("title"); let mut said = p.said.clone(); if !t("note").is_empty() { said.insert(0, t("note")); } (if title.is_empty() { p.title.clone() } else { title }, t("subtitle"), said)
}
/// A chart that may be shown as a table instead; says so when it has no picture.
fn drawn(w: &Widget, width: f64, height: f64, dark: bool, said: &mut Vec<String>) -> Option<String> {
    let mut w = w.clone(); w.dark = dark; let first = draw(&w, width, height.max(60.0))?; if first.said.is_empty() { return Some(first.svg); }
    said.extend(first.said.clone()); Some(draw(&w, width, (height - 15.0 * first.said.len() as f64).max(60.0)).unwrap_or(first).svg)
}
enum Made1 { Card(Box<Card>), Long(Block) }
fn card(p: &Part, w: f64, h: f64, s: &Sheet) -> Made1 {
    let (title, subtitle, mut said) = heads(p); let heading = matches!(p.content, Content::Words(_)) && p.title.is_empty() && p.h < 2.0;
    let mut c = Card { w, h, title: title.clone(), subtitle: subtitle.clone(), center: s.look["titles"] == "center", frame: !heading && s.look["frames"] != "none", ..Default::default() };
    let left = |said: &[String]| h - 16.0 - if title.is_empty() { 0.0 } else { 20.0 } - if subtitle.is_empty() { 0.0 } else { 17.0 } - said.iter().map(|n| (n.chars().count() as f64 * 3.7 / (w - 16.0)).ceil() * 11.0).sum::<f64>();
    match &p.content {
        Content::Nothing => {} Content::Big(b, under) => { c.big = b.clone(); said.insert(0, under.clone()); } Content::Said(n) => said.insert(0, n.clone()),
        Content::Words(v) => { let mut l = vec![]; words_of(v, &mut l); let tall: f64 = l.iter().map(|(t, head)| { let size = if *head { 14.0 } else { 9.0 }; (t.chars().count() as f64 * size * 0.52 / (w - 16.0)).ceil().max(1.0) * size * 1.5 + 4.0 }).sum(); if tall > left(&said) && !heading { return Made1::Long(Block::Words { title, content: v.clone() }); } c.words = Some(v.clone()); }
        Content::Figures(f) => {
            if let Some(svg) = drawn(f, (w - 16.0) / PX, left(&said) / PX, false, &mut said) { c.svg = Some(svg); c.alt = format!("{title}. {}", s.name); }
            else if let Some(t) = table(f) {
                if !matches!(f.kind.as_str(), "table" | "pivot" | "list" | "goal" | "report") && !keystead_charts::draw::TABLES.contains(&f.kind.as_str()) { said.push("Shown as a table.".into()); }
                if let Some(n) = &t.note { said.push(n.clone()); }
                let g = grid(&t); let letters: f64 = (0..g.columns.len()).map(|i| g.rows.iter().take(200).map(|r| r[i].0.chars().count()).max().unwrap_or(0).max(g.columns[i].0.chars().count()).min(24) as f64 * 0.56 + 1.15).sum(); let size = (w - 17.0) / letters.max(1.0);
                // Small letters or many rows: over the whole width, and over as many pages as it needs.
                if size < 6.0 || (g.rows.len() + 1 + g.foot.is_some() as usize) as f64 * size.min(8.5) * 2.1 > left(&said) { return Made1::Long(Block::Table { title, subtitle, grid: g, said }); } c.table = Some(g);
            } else { said.insert(0, "There is nothing to show.".into()); }
        }
    }
    c.said = said; Made1::Card(Box::new(c))
}
/// How wide a widget stands on a page that is taller than wide.
fn narrow(w: f64) -> f64 { if w <= 4.0 { 4.0 } else if w <= 7.0 { 6.0 } else { 12.0 } }
/// Widgets that overlap in height, as (top, end, how many).
fn bands(l: &[Part]) -> Vec<(f64, f64, usize)> { let mut out: Vec<(f64, f64, usize)> = vec![]; for p in l { match out.last_mut() { Some(b) if p.y < b.1 => { b.1 = b.1.max(p.y + p.h); b.2 += 1; } _ => out.push((p.y, p.y + p.h, 1)) } } out }
/// Rows of widgets that stand next to each other. Those that overlap in height stay as they were placed; on narrow paper they are set anew.
fn pdf(s: &Sheet, m: &Made) -> Result<Vec<u8>> {
    let paper = if m.letter { Paper::Letter } else { Paper::A4 }; let widest = s.parts.iter().filter_map(|p| if let Content::Figures(w) = &p.content { table(w).map(|t| t.cols.len()) } else { None }).max().unwrap_or(0);
    let landscape = match m.orientation { Orientation::Landscape => true, Orientation::Portrait => false, Orientation::Auto => if s.single { widest > 8 } else { s.parts.iter().any(|p| p.w < 12.0) } };
    let (rw, rh) = Report::room(paper, landscape); let gap = 9.0;
    // A little lower, when that leaves no page half empty: rows never break, so one that just misses would.
    let tops: Vec<f64> = if s.single { vec![] } else if landscape { bands(&s.parts).iter().map(|(a, z, _)| z - a).collect() } else { let mut out: Vec<(f64, f64)> = vec![]; for p in &s.parts { let w = narrow(p.w); match out.last_mut() { Some(l) if l.0 + w <= 12.0 => { l.0 += w; l.1 = l.1.max(p.h); } _ => out.push((w, p.h)) } } out.into_iter().map(|b| b.1).collect() };
    let pages = |k: f64| { let (mut n, mut y) = (1, 66.0); for b in &tops { let h = (b * 88.0 * PX * k - gap).min(rh - 70.0); if y + h > rh { n += 1; y = 0.0; } y += h + gap; } n }; let least = pages(0.7); let unit = 88.0 * PX * [1.0, 0.95, 0.9, 0.85, 0.8, 0.75, 0.7].into_iter().find(|k| pages(*k) == least).unwrap_or(1.0); let tall = |h: f64| (h * unit - gap).min(rh - 70.0); let mut blocks = vec![]; let mut long: Vec<Block> = vec![];
    // Set next to each other in reading order, as wide as the paper allows.
    let flow = |l: &[(&Part, f64)], blocks: &mut Vec<Block>, long: &mut Vec<Block>| {
        let mut i = 0; while i < l.len() { let mut n = i; let mut sum = 0.0; while n < l.len() && (n == i || sum + l[n].1 <= 12.0) { sum += l[n].1; n += 1; } let k = if sum >= 6.0 { 12.0 / sum } else { 1.0 }; let h = l[i..n].iter().map(|p| tall(p.0.h)).fold(0.0, f64::max);
            let mut x = 0.0; let mut cards = vec![]; for (p, w) in &l[i..n] { let w = (rw + gap) * w * k / 12.0 - gap; match card(p, w, h, s) { Made1::Card(mut c) => { c.x = x; cards.push(*c); x += w + gap; } Made1::Long(b) => long.push(b) } }
            if !cards.is_empty() { let short = cards.len() < n - i; if short { let sum: f64 = cards.iter().map(|c| c.w).sum(); let k = (rw - gap * (cards.len() - 1) as f64) / sum; if k > 1.0 && sum > rw * 0.3 { let kept: Vec<&(&Part, f64)> = l[i..n].iter().filter(|(p, w)| matches!(card(p, (rw + gap) * w / 12.0 - gap, h, s), Made1::Card(_))).collect(); let mut x = 0.0; let mut again = vec![]; if kept.len() == cards.len() { for ((p, _), c) in kept.iter().zip(&cards) { if let Made1::Card(mut n) = card(p, c.w * k, h, s) { n.x = x; x += c.w * k + gap; again.push(*n); } } }
            if again.len() == cards.len() { cards = again; } } } blocks.push(Block::Row { h, cards }); }
            blocks.append(long); i = n; }
    };
    if s.single { for p in &s.parts { match card(p, rw, (rw * 0.62).min(rh - 70.0), s) { Made1::Card(mut c) => match c.table.take() { Some(grid) => blocks.push(Block::Table { title: c.title, subtitle: c.subtitle, grid, said: c.said }), None => blocks.push(Block::Row { h: c.h, cards: vec![*c] }) }, Made1::Long(b) => blocks.push(b) }
        // One report also gives its figures, for which there is room here.
        if let Content::Figures(w) = &p.content && matches!(blocks.last(), Some(Block::Row { .. })) && !matches!(w.kind.as_str(), "number" | "progress" | "gauge") && let Some(t) = table(w) && !t.rows.is_empty() { blocks.push(Block::Table { title: "Figures".into(), subtitle: String::new(), grid: grid(&t), said: t.note.clone().into_iter().collect() }); } } }
    else if !landscape { let l: Vec<(&Part, f64)> = s.parts.iter().map(|p| (p, narrow(p.w))).collect(); flow(&l, &mut blocks, &mut long); }
    else {
        let mut i = 0; for (top, end, many) in bands(&s.parts) { let n = i + many;
            let band = &s.parts[i..n]; let h = (end - top) * unit - gap; let cards: Vec<Option<Card>> = if h > rh - 70.0 { vec![None] } else { band.iter().map(|p| match card(p, (rw + gap) * p.w / 12.0 - gap, p.h * unit - gap, s) { Made1::Card(mut c) => { c.x = (rw + gap) * p.x / 12.0; c.y = (p.y - top) * unit; Some(*c) } Made1::Long(_) => None }).collect() };
            if cards.iter().all(Option::is_some) { blocks.push(Block::Row { h, cards: cards.into_iter().flatten().collect() }); } else { let l: Vec<(&Part, f64)> = band.iter().map(|p| (p, p.w)).collect(); flow(&l, &mut blocks, &mut long); } i = n; }
    }
    // A row of nothing but tables ends with the longest of them.
    for b in &mut blocks { if let Block::Row { h, cards } = b && !cards.is_empty() && cards.iter().all(|c| c.table.is_some() && c.y == 0.0) { let need = cards.iter().map(|c| { let g = c.table.as_ref().unwrap(); 60.0 + (g.rows.len() + 1 + g.foot.is_some() as usize) as f64 * 8.5 * 2.3 + c.said.len() as f64 * 12.0 }).fold(0.0, f64::max); if need < *h { *h = need; for c in cards { c.h = c.h.min(need); } } } }
    let mut facts = s.facts(); if s.parts.len() > 1 { facts.push(format!("{} widgets", s.parts.len())); }
    lib::report(&Report { title: s.name.clone(), subtitle: s.about.chars().take(400).collect(), facts, footer: format!("{}, {}", s.org, s.today.format("%-d %B %Y")), landscape, paper, blocks }, &s.brand).map_err(wrong)
}

/// The page as one picture, 1240 pixels wide.
fn picture(s: &Sheet, dark: bool) -> (String, f64, f64) {
    let (width, unit, gap, edge) = (1240.0, 88.0, 12.0, 20.0); let column = (width - 2.0 * edge + gap) / 12.0; let mut places = vec![];
    for p in &s.parts {
        let (title, subtitle, mut said) = heads(p); let heading = matches!(p.content, Content::Words(_)) && p.title.is_empty() && p.h < 2.0; if !subtitle.is_empty() { said.insert(0, subtitle); }
        let mut o = Place { x: edge + p.x * column, y: p.y * unit, w: p.w * column - gap, h: p.h * unit - gap, title, center: s.look["titles"] == "center", frame: !heading && s.look["frames"] != "none", ..Default::default() };
        match &p.content { Content::Nothing => {} Content::Said(n) => said.insert(0, n.clone()), Content::Big(b, u) => { o.words = vec![(b.clone(), true), (u.clone(), false)]; } Content::Words(v) => words_of(v, &mut o.words),
            Content::Figures(w) => { let left = o.h - 48.0 - 15.0 * said.len() as f64; if let Some(d) = drawn(w, o.w - 24.0, left, dark, &mut said) { o.picture = Some(d); } else { o.table = table(w); } } }
        o.said = said; places.push(o);
    }
    let (svg, h) = page::page(&s.name, &s.facts().join("  ·  "), width, &places, dark); (svg, width, h)
}
