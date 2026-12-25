//! A whole page of widgets as one picture.
use crate::{figures::{LEVEL, Table, UNDER}, look::{ink_on, rule_for}, svg::{At, DARK, LIGHT, Svg, Tone, short, wide}};
use serde_json::Value;

/// One widget and where it stands, in pixels.
#[derive(Default)] pub struct Place { pub x: f64, pub y: f64, pub w: f64, pub h: f64, pub title: String, pub center: bool, pub frame: bool, pub picture: Option<String>, pub table: Option<Table>, /** Lines of text; true for a heading. */ pub words: Vec<(String, bool)>, pub said: Vec<String> }

/// The colour a rule gives a figure in a table, with letters that can be read on it.
pub fn tint(t: &Table, c: usize, v: &Value) -> Option<(String, String)> { let r = rule_for(&t.cols[c].rules, crate::figures::num(v)).filter(|_| t.cols[c].numeric && !v.is_null())?; let c = r["color"].as_str()?; Some((c.into(), ink_on(c).into())) }

fn table(s: &mut Svg, t: &Tone, g: &Table, w: f64, h: f64) {
    let row = 22.0; let fits = (((h - row) / row).floor() as usize).saturating_sub(g.foot.is_some() as usize); let cut = g.rows.len() > fits; let shown = if cut { fits.saturating_sub(1) } else { g.rows.len() };
    let texts: Vec<Vec<String>> = g.rows.iter().take(shown).map(|r| r.iter().enumerate().map(|(i, v)| g.text(i, v)).collect()).collect(); let foot: Option<Vec<String>> = g.foot.as_ref().map(|f| f.iter().enumerate().map(|(i, v)| match v { Value::String(s) => s.clone(), v => g.text(i, v) }).collect());
    let mut widths: Vec<f64> = (0..g.cols.len()).map(|i| texts.iter().map(|r| r[i].as_str()).chain([g.cols[i].label.as_str()]).chain(foot.iter().map(|f| f[i].as_str())).map(|x| wide(x, 12.0)).fold(24.0, f64::max).min(260.0) + 16.0).collect();
    // The columns at the end give way first, so what a row is about always stays.
    while widths.len() > 1 && widths.iter().sum::<f64>() > w { if let Some(i) = (0..widths.len()).filter(|i| !g.cols[*i].numeric && widths[*i] > 96.0).max_by(|a, b| widths[*a].total_cmp(&widths[*b])) { widths[i] = (widths[i] - (widths.iter().sum::<f64>() - w)).max(96.0); } else { widths.pop(); } }
    let more = (w - widths.iter().sum::<f64>()).max(0.0) / widths.len().max(1) as f64; for x in &mut widths { *x += more; }
    let mut line = |y: f64, cells: &dyn Fn(usize) -> (String, Option<(String, String)>), bold: bool, ink: &str| { let mut x = 0.0; for (i, w) in widths.iter().enumerate() { let (text, fill) = cells(i); if let Some(f) = &fill { s.rect(x + 1.0, y + 1.0, w - 2.0, row - 2.0, 2.0, &f.0); } let text = short(&text, w - 14.0, 12.0); let (at, tx) = if g.cols[i].numeric { (At::End, x + w - 8.0) } else { (At::Start, x + 8.0) }; let ink = fill.as_ref().map_or(ink, |f| f.1.as_str()); if bold { s.bold(tx, y + row / 2.0, &text, 12.0, ink, at); } else { s.text(tx, y + row / 2.0, &text, 12.0, ink, at); } x += w; } s.line((0.0, y + row), (w, y + row), t.line, 1.0, ""); };
    line(0.0, &|i| (g.cols[i].label.clone(), None), false, t.ink2); let mut y = row;
    for (k, r) in texts.iter().enumerate() { let kind = g.kinds.get(k).copied().unwrap_or(0); line(y, &|i| (if kind == UNDER && i == 0 { format!("   {}", r[i]) } else { r[i].clone() }, tint(g, i, &g.rows[k][i])), kind == LEVEL, t.ink); y += row; }
    if cut { s.text(8.0, y + row / 2.0, &format!("and {} more rows", g.rows.len() - shown), 11.0, t.ink3, At::Start); y += row; }
    if let Some(f) = foot { let mut x = 0.0; for (i, w) in widths.iter().enumerate() { let (at, tx) = if g.cols[i].numeric { (At::End, x + w - 8.0) } else { (At::Start, x + 8.0) }; s.bold(tx, y + row / 2.0, &short(&f[i], w - 14.0, 12.0), 12.0, t.ink, at); x += w; } }
}
fn wrapped(text: &str, room: f64, size: f64) -> Vec<String> { let mut out = vec![String::new()]; for w in text.split_whitespace() { let last = out.last_mut().unwrap(); if !last.is_empty() && wide(last, size) + wide(w, size) + size * 0.3 > room { out.push(w.into()); } else { if !last.is_empty() { last.push(' '); } last.push_str(w); } } out }

/// The page as an SVG that needs nothing from anywhere else.
pub fn page(title: &str, facts: &str, width: f64, places: &[Place], dark: bool) -> (String, f64) {
    let t = if dark { &DARK } else { &LIGHT }; let mut s = Svg::default(); let top = if title.is_empty() { 0.0 } else { 74.0 }; let height = top + places.iter().map(|p| p.y + p.h).fold(0.0, f64::max) + 20.0;
    if top > 0.0 { s.bold(20.0, 28.0, &short(title, width - 40.0, 20.0), 20.0, t.ink, At::Start); s.text(20.0, 52.0, &short(facts, width - 40.0, 12.0), 12.0, t.ink2, At::Start); }
    for p in places { s.within(p.x, top + p.y, |s| {
        if p.frame { s.raw(&format!(r#"<rect x="0.5" y="0.5" width="{}" height="{}" rx="8" fill="{}" stroke="{}"/>"#, p.w - 1.0, p.h - 1.0, t.surface, t.strong)); }
        let mut y = 12.0; if !p.title.is_empty() { let l = short(&p.title, p.w - 24.0, 13.0); if p.center { s.bold(p.w / 2.0, 18.0, &l, 13.0, t.ink, At::Middle); } else { s.bold(12.0, 18.0, &l, 13.0, t.ink, At::Start); } y = 36.0; }
        let left = p.h - y - 12.0 - 15.0 * p.said.len() as f64;
        if let Some(d) = &p.picture { s.raw(&d.replacen("<svg ", &format!(r#"<svg x="12" y="{y}" "#), 1)); } else if let Some(g) = &p.table { s.within(12.0, y, |s| table(s, t, g, p.w - 24.0, left)); }
        for (l, head) in &p.words { let size = if *head { 18.0 } else { 13.0 }; for l in wrapped(l, p.w - 24.0, size) { if y + size * 1.5 > p.h - 4.0 { break; }
        if *head { s.bold(12.0, y + size * 0.75, &l, size, t.ink, At::Start); } else { s.text(12.0, y + size * 0.75, &l, size, t.ink, At::Start); } y += size * 1.5; } }
        for (i, n) in p.said.iter().enumerate() { s.text(12.0, p.h - 12.0 - 15.0 * (p.said.len() - 1 - i) as f64, &short(n, p.w - 24.0, 11.0), 11.0, t.ink3, At::Start); }
    }); }
    (s.close(width, height, Some(t.surface)), height)
}
