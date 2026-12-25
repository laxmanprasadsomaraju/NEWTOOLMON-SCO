//! Dashboards and reports on paper: cards that stay whole, tables that run over pages with their head repeated.
use crate::{Brand, Error, Paper, Result, render::{Files, base, compile, words}};
use serde_json::{Value, json};

/// Figures already in words. `fill` and `ink` colour a cell a rule applies to.
/// Words, and the colours of the ground and the letters where a rule sets them.
pub type Cell = (String, Option<(String, String)>);
#[derive(Debug, Clone, Default)] pub struct Grid { pub columns: Vec<(String, bool)>, pub rows: Vec<Vec<Cell>>, /** 1 is the head of a level, 2 a row under it. */ pub kinds: Vec<u8>, pub foot: Option<Vec<String>> }
/// Part of a row. Places and sizes in points, from the row's top left corner.
#[derive(Debug, Clone, Default)] pub struct Card { pub x: f64, pub y: f64, pub w: f64, pub h: f64, pub title: String, pub subtitle: String, pub center: bool, pub frame: bool, pub svg: Option<String>, /** What the picture shows, for those who can't see it. */ pub alt: String, pub table: Option<Grid>, /** A rich text as the editor keeps it. */ pub words: Option<Value>, pub big: String, pub said: Vec<String> }
#[derive(Debug, Clone)] pub enum Block { Row { h: f64, cards: Vec<Card> }, Table { title: String, subtitle: String, grid: Grid, said: Vec<String> }, Words { title: String, content: Value } }
#[derive(Debug, Clone, Default)] pub struct Report { pub title: String, pub subtitle: String, /** On one line under the title: the date, the filters, who made it. */ pub facts: Vec<String>, pub footer: String, pub landscape: bool, pub paper: Paper, pub blocks: Vec<Block> }
/// Width and height a report has for its blocks, in points.
impl Report { pub fn room(paper: Paper, landscape: bool) -> (f64, f64) { let (a, b) = match paper { Paper::A4 => (595.28, 841.89), Paper::Letter => (612.0, 792.0) }; let (w, h) = if landscape { (b, a) } else { (a, b) }; (w - 72.0, h - 74.0) } }

const ROWS: usize = 2_000;
/// Letters small enough for all columns to stand next to each other; when even the smallest don't fit, the last columns stay away and that is said.
fn fit(g: &Grid, room: f64, said: &mut Vec<String>) -> Value {
    let mut wide: Vec<f64> = g.columns.iter().map(|c| c.0.chars().count() as f64).collect();
    for r in g.rows.iter().take(ROWS) { for (w, c) in wide.iter_mut().zip(r) { *w = w.max(c.0.chars().count() as f64); } } if let Some(f) = &g.foot { for (w, c) in wide.iter_mut().zip(f) { *w = w.max(c.chars().count() as f64 * 1.08); } }
    // Long words may wrap; figures never do.
    let need = |k: usize| wide[..k].iter().zip(&g.columns).map(|(w, c)| if c.1 { *w } else { w.min(22.0) } * 0.56 + 1.15).sum::<f64>(); let mut k = g.columns.len(); let mut size = (room / need(k).max(1.0)).min(8.5);
    while size < 5.5 && k > 2 { k -= 1; size = (room / need(k)).min(8.5); } let size = size.max(5.5); if k < g.columns.len() { said.push(format!("{} more columns don’t fit on paper. The Excel file has them all.", g.columns.len() - k)); }
    if g.rows.len() > ROWS { said.push(format!("The first {ROWS} of {} rows. The Excel file has them all.", g.rows.len())); }
    let longest = wide[..k].iter().zip(&g.columns).enumerate().filter(|(_, (_, c))| !c.1).max_by(|a, b| a.1.0.total_cmp(b.1.0)).map_or(0, |x| x.0);
    json!({"size": size, "columns": g.columns[..k].iter().enumerate().map(|(i, c)| json!({"label": c.0, "end": c.1, "wide": i == longest})).collect::<Vec<_>>(), "kinds": g.kinds.iter().take(ROWS).collect::<Vec<_>>(),
        "rows": g.rows.iter().take(ROWS).map(|r| r[..k].iter().map(|c| json!({"s": c.0, "fill": c.1.as_ref().map(|f| &f.0), "ink": c.1.as_ref().map(|f| &f.1)})).collect::<Vec<_>>()).collect::<Vec<_>>(), "foot": g.foot.as_ref().map(|f| &f[..k])})
}
/// The report as a PDF whose charts are vectors and whose words can be searched.
pub fn report(r: &Report, brand: &Brand) -> Result<Vec<u8>> {
    let mut files = Files::default(); let mut data = base("report", &r.title, "en", r.paper, brand, &mut files)?; data["footer"] = json!(r.footer); let (width, _) = Report::room(r.paper, r.landscape); let mut blocks = vec![];
    if r.blocks.len() > 500 { return Err(Error::TooLarge("more than 500 parts")); }
    for b in &r.blocks { blocks.push(match b {
        Block::Row { h, cards } => { let mut out = vec![]; for c in cards { let mut said = c.said.clone(); let table = match &c.table { Some(g) => fit(g, c.w - 17.0, &mut said), None => Value::Null };
            out.push(json!({"x": c.x, "y": c.y, "w": c.w, "h": c.h, "title": c.title, "subtitle": c.subtitle, "center": c.center, "frame": c.frame, "alt": c.alt, "big": c.big, "svg": match &c.svg { Some(s) => json!(files.drawing(s)?), None => Value::Null }, "words": match &c.words { Some(v) => json!(words(v)?), None => Value::Null }, "table": table, "said": said})); } json!({"t": "row", "h": h, "cards": out}) }
        Block::Table { title, subtitle, grid, said } => { let mut said = said.clone(); let table = fit(grid, width, &mut said); json!({"t": "table", "title": title, "subtitle": subtitle, "center": false, "table": table, "said": said}) }
        Block::Words { title, content } => json!({"t": "words", "title": title, "subtitle": "", "center": false, "words": words(content)?}),
    }); }
    data["report"] = json!({"subtitle": r.subtitle, "facts": r.facts, "landscape": r.landscape, "blocks": blocks}); Ok(compile(data, files, true)?.pdf)
}
