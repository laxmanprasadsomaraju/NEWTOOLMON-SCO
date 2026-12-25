//! Charts with two axes, and circles. Follows `components/charts.tsx`; what decides anything is written down in `docs/CHARTS.md`.
use crate::{figures::{Row, Series}, look::{self, Mark, OTHER, Painter, around, contrast, ink_on, key_of, lines_of, pct, places, rule_for, written}, svg::{At, Svg, Tone, halves, short, wide}};
use serde_json::{Value, json};
use std::collections::HashMap;

#[derive(Clone, Default)] pub struct Plot { pub kind: String, pub rows: Vec<Row>, pub series: Vec<Series>, pub format: String, /** With the dashboard's own underneath. */ pub look: Value, pub page: Value, pub lines: Value, pub notes: Value, pub slots: Value, pub timed: bool, /** Bars take the colours the data brings along, such as those of a status. */ pub by_data: bool, pub gutter: Option<f64>, pub top: Option<f64>, pub currency: String, pub dark: bool }
struct Key { label: String, color: String, line: bool, faint: bool, extra: String }

/// Names of the colours in rows, and how high they stand.
fn legend(s: &mut Svg, t: &Tone, keys: &[Key], w: f64, align: &str, draw: bool, y0: f64) -> f64 {
    let mut lines: Vec<(f64, Vec<(f64, usize)>)> = vec![(0.0, vec![])];
    for (i, k) in keys.iter().enumerate() { let room = 24.0 + wide(&short(&k.label, 210.0, 11.0), 11.0) + if k.extra.is_empty() { 0.0 } else { wide(&k.extra, 11.0) + 6.0 } + 8.0; let l = lines.last_mut().unwrap(); if l.0 + room > w && !l.1.is_empty() { lines.push((room, vec![(0.0, i)])); } else { l.1.push((l.0, i)); l.0 += room; } }
    lines.truncate(6);
    if draw { for (r, l) in lines.iter().enumerate() { let dx = match align { "center" => (w - l.0).max(0.0) / 2.0, "right" => (w - l.0).max(0.0), _ => 0.0 }; for (x, i) in &l.1 { one(s, t, &keys[*i], dx + x, y0 + r as f64 * 20.0 + 9.0, 210.0, None); } } }
    lines.len() as f64 * 20.0 + 4.0
}
fn one(s: &mut Svg, t: &Tone, k: &Key, x: f64, y: f64, room: f64, edge: Option<f64>) {
    if k.faint { s.line((x + 4.0, y), (x + 18.0, y), &k.color, 2.0, "4 3"); } else if k.line { s.rect(x + 4.0, y - 1.0, 14.0, 2.0, 1.0, &k.color); } else { s.rect(x + 4.0, y - 5.0, 10.0, 10.0, 3.0, &k.color); }
    let l = short(&k.label, room, 11.0); s.text(x + 22.0, y, &l, 11.0, t.ink2, At::Start); if !k.extra.is_empty() { match edge { Some(e) => s.text(e, y, &k.extra, 11.0, t.ink, At::End), None => s.text(x + 22.0 + wide(&l, 11.0) + 6.0, y, &k.extra, 11.0, t.ink, At::Start) } }
}
/// A line through points: straight, smooth without overshooting, or in steps.
pub fn path(p: &[(f64, f64)], curve: &str) -> String {
    let n = crate::svg::n; if p.is_empty() { return String::new(); } let mut d = format!("M{} {}", n(p[0].0), n(p[0].1));
    match curve {
        "steps" => for w in p.windows(2) { let m = (w[0].0 + w[1].0) / 2.0; d += &format!("H{}V{}H{}", n(m), n(w[1].1), n(w[1].0)); },
        "smooth" if p.len() > 2 => {
            let slope = |i: usize| (p[i + 1].1 - p[i].1) / (p[i + 1].0 - p[i].0).max(1e-9); let inner = |i: usize| { let (h0, h1, s0, s1) = (p[i].0 - p[i - 1].0, p[i + 1].0 - p[i].0, slope(i - 1), slope(i)); let m = (s0 * h1 + s1 * h0) / (h0 + h1).max(1e-9); if s0 * s1 <= 0.0 { 0.0 } else { (s0.signum() + s1.signum()) * s0.abs().min(s1.abs()).min(0.5 * m.abs()) } };
            let l = p.len(); let mut t: Vec<f64> = (0..l).map(|i| if i == 0 || i == l - 1 { 0.0 } else { inner(i) }).collect(); t[0] = (3.0 * slope(0) - t[1]) / 2.0; t[l - 1] = (3.0 * slope(l - 2) - t[l - 2]) / 2.0;
            for i in 0..l - 1 { let h = (p[i + 1].0 - p[i].0) / 3.0; d += &format!("C{} {} {} {} {} {}", n(p[i].0 + h), n(p[i].1 + h * t[i]), n(p[i + 1].0 - h), n(p[i + 1].1 - h * t[i + 1]), n(p[i + 1].0), n(p[i + 1].1)); } }
        _ => for q in &p[1..] { d += &format!("L{} {}", n(q.0), n(q.1)); },
    }
    d
}
/// A bar with its round end away from the baseline and square where it stands.
fn bar(x: f64, y: f64, w: f64, h: f64, r: f64, side: bool, below: bool) -> String {
    let n = crate::svg::n; let r = r.min(w / if side { 1.0 } else { 2.0 }).min(h / if side { 2.0 } else { 1.0 }).max(0.0); let (x1, y1) = (x + w, y + h); let p = |v: &[f64]| v.iter().map(|a| n(*a)).collect::<Vec<_>>().join(" ");
    if r < 0.1 { return format!("M{} {}H{}V{}H{}Z", n(x), n(y), n(x1), n(y1), n(x)); }
    match (side, below) {
        (true, false) => format!("M{}H{}Q{}V{}Q{}H{}Z", p(&[x, y]), n(x1 - r), p(&[x1, y, x1, y + r]), n(y1 - r), p(&[x1, y1, x1 - r, y1]), n(x)),
        (true, true) => format!("M{}V{}H{}Q{}V{}Q{}Z", p(&[x1, y]), n(y1), n(x + r), p(&[x, y1, x, y1 - r]), n(y + r), p(&[x, y, x + r, y])),
        (false, false) => format!("M{}V{}Q{}H{}Q{}V{}Z", p(&[x, y1]), n(y + r), p(&[x, y, x + r, y]), n(x1 - r), p(&[x1, y, x1, y + r]), n(y1)),
        (false, true) => format!("M{}H{}V{}Q{}H{}Q{}Z", p(&[x, y]), n(x1), n(y1 - r), p(&[x1, y1, x1 - r, y1]), n(x + r), p(&[x, y1, x, y1 - r])),
    }
}
/// Which names along an axis are written so that none touches another; the first and the last come first.
pub fn some(widths: &[f64], at: &[f64], gap: f64) -> Vec<bool> {
    let l = widths.len(); let mut out = vec![false; l]; if l == 0 { return out; } let need = widths.iter().copied().fold(0.0, f64::max) + gap; let step = if l > 1 { (at[l - 1] - at[0]) / (l - 1) as f64 } else { need }; let every = (need / step.max(1e-6)).ceil().max(1.0) as usize;
    for i in (0..l).step_by(every) { out[i] = true; } if !out[l - 1] { if let Some(i) = (0..l).rev().find(|i| out[*i]) && at[l - 1] - at[i] < need && i > 0 { out[i] = false; }
    if at[l - 1] - at[0] >= need { out[l - 1] = true; } } out
}

impl Plot {
    fn fmt(&self, v: f64, short: bool) -> String { written(&json!(v), Some(&self.format), &self.currency, &self.look["number"], short) }
    /// Draws it into `w` by `h` with its top left corner at the origin.
    pub fn draw(&self, s: &mut Svg, t: &Tone, w: f64, h: f64) {
        let round = matches!(self.kind.as_str(), "pie" | "donut"); let p = Painter::new(self.look.clone(), self.page.clone(), self.dark, round); let l = &self.look;
        let many = self.series.iter().filter(|s| !s.faint).count() > 1 || self.series.first().is_some_and(|s| s.raw.is_some()); let k0 = self.series.first().map_or("value", |s| &s.key).to_string(); let share = self.kind == "share_bar"; let stack = share || self.kind == "stacked_bar"; let side = matches!(self.kind.as_str(), "hbar" | "funnel"); let lined = matches!(self.kind.as_str(), "line" | "area");
        let mut rows = self.rows.clone();
        if round { rows.retain(|r| r.get(&k0) > 0.0); if l["sort"].is_null() && l["order"].is_null() { rows.sort_by(|a, b| b.get(&k0).total_cmp(&a.get(&k0))); } let most = l["most_series"].as_u64().map_or(p.pal.len(), |n| n as usize);
            if rows.len() > most { let tail = rows.split_off(most - 1); rows.push(Row { label: "Other".into(), other: Some(tail.len() as u64), vals: HashMap::from([(k0.clone(), tail.iter().map(|r| r.get(&k0)).sum())]), ..Default::default() }); } }
        let sk = |s: &Series| s.raw.as_ref().map_or_else(|| s.key.clone(), key_of); let named: Vec<String> = if many { self.series.iter().filter(|s| s.key != "other").map(sk).collect() } else { rows.iter().filter(|r| r.other.is_none()).map(Row::key).collect() }; let place = places(&named, &self.slots, p.pal.len());
        let tint = |x: &Series| if x.faint { t.ink3.to_string() } else if x.key == "other" { OTHER.into() } else if many { p.paint(&Mark { raw: sk(x), own: x.color.as_deref(), place: place.get(&sk(x)).copied(), series: true, ..Default::default() }) } else { x.color.clone().unwrap_or_else(|| p.paint(&Mark::default())) };
        let own = |x: &Series| !(many || x.faint || (x.color.is_some() && l["values"].is_null() && l["rules"].is_null()));
        let cell = |r: &Row, x: &Series| if r.other.is_some() { OTHER.to_string() } else if own(x) { p.paint(&Mark { raw: r.key(), value: r.vals.get(&x.key).copied(), own: r.color.as_deref().filter(|_| self.by_data), place: place.get(&r.key()).copied(), series: false }) } else { tint(x) };
        let sum: f64 = rows.iter().map(|r| r.get(&k0).max(0.0)).sum(); let whole_row = |r: &Row| self.series.iter().map(|x| r.get(&x.key).abs()).sum::<f64>(); let part = |r: &Row, x: &Series| { let a = whole_row(r); if a > 0.0 { r.get(&x.key) / a * 100.0 } else { 0.0 } };
        let figures: Vec<f64> = rows.iter().flat_map(|r| if stack && !share { vec![self.series.iter().map(|x| r.get(&x.key)).sum()] } else { self.series.iter().filter(|x| !x.faint).filter_map(|x| r.vals.get(&x.key).copied()).collect() }).collect(); let whole = figures.iter().all(|v| v.fract() == 0.0) && self.format != "percent"; let below = figures.iter().any(|v| *v < 0.0) || (stack && rows.iter().any(|r| self.series.iter().any(|x| r.get(&x.key) < 0.0))); let across = lines_of(&self.lines, &figures); let best = figures.iter().copied().fold(0.0, f64::max);
        // Labels: chosen from how much there is to show, unless someone chose.
        let lab = &l["labels"]; let size = match lab["size"].as_str() { Some("small") => 10.0, Some("large") => 13.0, _ => 11.0 }; let dim = !many && !lined && self.series.first().is_some_and(|x| rows.iter().any(|r| contrast(&cell(r, x), look::paper(self.dark)) < 3.0));
        let which = lab["show"].as_str().filter(|x| *x != "auto").unwrap_or(if side || round { "all" } else if lined || many { "off" } else if (rows.len() <= 14 && w / rows.len().max(1) as f64 > 34.0) || dim { "all" } else { "off" });
        let small = |v: f64| self.fmt(v, l["number"]["compact"] != false);
        let says = |r: &Row, x: &Series| { let Some(v) = r.vals.get(&x.key).copied() else { return String::new() }; let mut o: Vec<String> = vec![]; if lab["name"] == true { o.push(if many { x.label.clone() } else { r.label.clone() }); }
            if lab["value"].as_bool().unwrap_or(lab["share"] != true && !(round && lab["share"].is_null())) { o.push(small(v)); }
            if lab["share"].as_bool().unwrap_or(round && lab["value"].is_null()) { o.push(pct(if share { part(r, x) } else if sum > 0.0 { v / sum * 100.0 } else { 0.0 }, l["number"]["decimals"].as_u64().unwrap_or(0) as u32)); } o.join(", ") };
        let marked = |i: usize, v: f64, n: usize| which == "all" || (which == "ends" && (i == 0 || i + 1 == n)) || (which == "largest" && v == best);
        let rules: Vec<Key> = if !many && !round && l["color_by"].as_str().unwrap_or("auto") != "one" { l["rules"].as_array().into_iter().flatten().filter_map(|r| Some(Key { label: r["label"].as_str().filter(|x| !x.is_empty())?.into(), color: r["color"].as_str()?.into(), line: false, faint: false, extra: String::new() })).collect() } else { vec![] };
        let keys: Vec<Key> = if round { rows.iter().map(|r| Key { label: r.label.clone(), color: cell(r, &self.series[0]), line: false, faint: false, extra: if which == "off" { String::new() } else { says(r, &self.series[0]) } }).collect() } else if !rules.is_empty() { rules } else { self.series.iter().map(|x| Key { label: x.label.clone(), color: tint(x), line: lined || x.line, faint: x.faint, extra: String::new() }).collect() };
        let wants = l["legend"]["place"].as_str().unwrap_or("auto"); let place_of = if !round && self.series.len() < 2 && !many && l["rules"].is_null() { "off" } else if wants != "auto" { wants } else if !round { "top" } else if w < 300.0 { "bottom" } else { "right" }; let align = l["legend"]["align"].as_str().unwrap_or(if round { "center" } else { "left" });
        let (mut x0, mut y0, mut w, mut h) = (0.0, 0.0, w, h);
        match place_of { "top" => { let u = legend(s, t, &keys, w, align, true, 0.0); y0 += u; h -= u; } "bottom" => { let u = legend(s, t, &keys, w, align, false, 0.0); h -= u; legend(s, t, &keys, w, align, true, h + 4.0); }
            "left" | "right" => { let col = keys.iter().map(|k| 30.0 + wide(&k.label, 11.0) + if k.extra.is_empty() { 0.0 } else { wide(&k.extra, 11.0) + 6.0 }).fold(0.0, f64::max).min(w * 0.45); let most = ((h / 22.0) as usize).max(1); let n = keys.len().min(most); let x = if place_of == "left" { 0.0 } else { w - col };
                for (i, k) in keys.iter().take(n).enumerate() { let extra = if k.extra.is_empty() { 0.0 } else { wide(&k.extra, 11.0) + 6.0 }; one(s, t, k, x, (h - n as f64 * 22.0) / 2.0 + i as f64 * 22.0 + 11.0, (col - 26.0 - extra).max(20.0), Some(x + col)); } if place_of == "left" { x0 = col + 12.0; } w -= col + 12.0; } _ => {} }
        if w < 20.0 || h < 20.0 { return; }
        if round { return s.within(x0, y0, |s| self.circle(s, t, w, h, &rows, sum, &|r| cell(r, &self.series[0]))); }

        if self.kind == "radar" { return s.within(x0, y0, |s| self.radar(s, t, (w, h), &rows, &tint, &|r, x| if which == "off" { String::new() } else { says(r, x) })); }

        let (ga, va) = (&l["group_axis"], &l["value_axis"]); let n = rows.len().max(1); let log = va["scale"] == "log" && lined && figures.iter().all(|v| *v > 0.0) && !figures.is_empty(); let piled = self.kind == "area" && many && !self.series.iter().any(|x| x.faint); let bars_stacked = stack || piled;
        let mut reach = vec![0.0]; for r in &rows { if share { reach.push(self.series.iter().map(|x| part(r, x).max(0.0)).sum()); reach.push(self.series.iter().map(|x| part(r, x).min(0.0)).sum()); } else if bars_stacked { reach.push(self.series.iter().map(|x| r.get(&x.key).max(0.0)).sum()); reach.push(self.series.iter().map(|x| r.get(&x.key).min(0.0)).sum()); } else { reach.extend(self.series.iter().filter_map(|x| r.vals.get(&x.key).copied())); } } reach.extend(across.iter().map(|a| a.value)); reach.extend(self.top);
        let (mut lo, mut hi) = (reach.iter().copied().fold(f64::INFINITY, f64::min), reach.iter().copied().fold(f64::NEG_INFINITY, f64::max)); if hi <= lo { hi = lo + 1.0; }
        if lined && let Some(m) = va["min"].as_f64() { lo = m; }
        if let Some(m) = va["max"].as_f64() && !share { hi = m; }
        let want = if side { ((w / 110.0) as usize).clamp(2, 5) } else { ((h / 45.0) as usize).clamp(2, 5) }; let mut steps = if share { vec![0.0, 25.0, 50.0, 75.0, 100.0] } else if log { let (a, b) = (figures.iter().copied().fold(f64::INFINITY, f64::min).log10().floor() as i32, hi.log10().ceil() as i32); (a..=b).map(|e| 10f64.powi(e)).collect() } else { around(lo, hi, want, Some(&self.format), whole) };
        if share && below { steps = vec![-100.0, -50.0, 0.0, 50.0, 100.0]; }
        if !log && !share { if lined && va["min"].is_number() { steps.retain(|v| *v >= lo); }
        if va["max"].is_number() { steps.retain(|v| *v <= hi); } } let (a, z) = if share || log { (steps[0], steps[steps.len() - 1]) } else { (if lined && va["min"].is_number() { lo } else { steps.first().copied().unwrap_or(lo) }, if va["max"].is_number() { hi } else { steps.last().copied().unwrap_or(hi) }) }; let z = if z > a { z } else { a + 1.0 };
        let hours = self.format == "minutes" && l["number"]["format"].is_null() && steps.iter().all(|v| v % 60.0 == 0.0); let tick = |v: f64| if share { format!("{v}%") } else if hours { format!("{} h", written(&json!(v / 60.0), None, "", &Value::Null, false)) } else { small(v) };
        let longest = rows.iter().map(|r| wide(&r.label, 11.0)).fold(0.0, f64::max); let (gx, gy) = (ga["show"] != false, va["show"] != false); let (gt, vt) = (ga["title"].as_str().filter(|x| !x.is_empty()), va["title"].as_str().filter(|x| !x.is_empty())); let spot = lab["place"].as_str().filter(|x| *x != "auto").unwrap_or(if stack { "center" } else { "end" }); let thick: f64 = match l["bars"].as_str() { Some("thin") => 14.0, Some("wide") => 56.0, _ => 28.0 }; let pad = if l["bars"] == "wide" { 0.08 } else { 0.16 }; let end = if l["corners"] == "square" { 0.0 } else { 4.0 };
        let yw = if !gy && !side { 4.0 } else { self.gutter.unwrap_or_else(|| steps.iter().map(|v| wide(&tick(*v), 11.0) + 14.0).fold(30.0, f64::max).min(90.0)) };
        let unit = |v: f64| if log { (v.max(1e-9).log10() - a.log10()) / (z.log10() - a.log10()) } else { (v.clamp(a, z) - a) / (z - a) };
        let slots_of = |band: f64| { let k = if stack { 1 } else { self.series.iter().filter(|x| !(x.line || lined)).count().max(1) } as f64; let thick: f64 = if side { thick.min(24.0) } else { thick }; let room = band * (1.0 - 2.0 * pad); let b = ((room - 2.0 * (k - 1.0)) / k).min(thick).max(1.0); (b, (band - (b * k + 2.0 * (k - 1.0))) / 2.0) };
        let last = |r: &Row, neg: bool| self.series.iter().rev().find(|x| { let v = r.get(&x.key); if neg { v < 0.0 } else { v > 0.0 } }).map(|x| x.key.clone());

        if side {
            let name = (longest + 10.0).max(48.0).min((w * 0.36).max(60.0)); let left = if gx { name } else { 2.0 } + if gt.is_some() { 14.0 } else { 0.0 } + if below { 24.0 } else { 0.0 }; let right = if which != "off" && spot == "end" { rows.iter().take(40).map(|r| wide(&says(r, &self.series[0]), size) + 10.0).fold(48.0, f64::max).min(w * 0.4) } else { 12.0 }; let top = if across.is_empty() { 8.0 } else { 18.0 }; let foot = if gy { 22.0 } else { 4.0 } + if vt.is_some() { 14.0 } else { 0.0 }; let (iw, ih) = ((w - left - right).max(10.0), (h - top - foot).max(10.0)); let band = ih / n as f64; let x = |v: f64| x0 + left + unit(v) * iw; let y = |i: usize| y0 + top + band * i as f64;
            for v in &steps { if va["grid"] != false { s.line((x(*v), y0 + top), (x(*v), y0 + top + ih), t.line, 1.0, ""); }
            if gy { s.text(x(*v), y0 + top + ih + 12.0, &tick(*v), 11.0, t.ink2, At::Middle); } }
            if let Some(v) = vt { s.text(x0 + left + iw / 2.0, y0 + h - 7.0, &short(v, iw, 11.0), 11.0, t.ink2, At::Middle); }
            if let Some(v) = gt { s.words(x0 + 7.0, y0 + top + ih / 2.0, v, 11.0, t.ink2, At::Middle, 400, -90.0); }
            if below { s.line((x(0.0), y0 + top), (x(0.0), y0 + top + ih), t.strong, 1.0, ""); }
            let mut late = vec![];
            let (b, off) = slots_of(band); let every = if band >= 12.0 { 1 } else { (12.0 / band).ceil() as usize };
            for (i, r) in rows.iter().enumerate() { if gx && i % every == 0 { s.text(x0 + left - 8.0 - if below { 24.0 } else { 0.0 }, y(i) + band / 2.0, &short(&r.label, name - 8.0, 11.0), 11.0, t.ink2, At::End); }
                for (j, q) in self.series.iter().enumerate() { let Some(v) = r.vals.get(&q.key).copied() else { continue }; let (p0, p1) = (x(0.0f64.max(a)), x(v)); let (bx, bw, by) = (p0.min(p1), (p1 - p0).abs(), y(i) + off + j as f64 * (b + 2.0)); let c = cell(r, q); if bw > 0.0 { s.area(&bar(bx, by, bw, b, end, true, v < 0.0), &c, if q.faint { 0.35 } else { 1.0 }); }
                    if which == "off" || q.faint || !marked(i, v, n) { continue; } let text = says(r, q); let mid = by + b / 2.0; if spot == "end" { late.push((if v < 0.0 { bx - 6.0 } else { bx + bw + 6.0 }, mid, text, if v < 0.0 { At::End } else { At::Start })); } else if wide(&text, size) + 8.0 <= bw && size + 2.0 <= b { let (tx, at) = match spot { "base" => (bx + 6.0, At::Start), "center" => (bx + bw / 2.0, At::Middle), _ => (bx + bw - 6.0, At::End) }; s.text(tx, mid, &text, size, ink_on(&c), at); } } }
            for g in &across { let c = g.color.as_deref().unwrap_or(t.ink); s.line((x(g.value), y0 + top), (x(g.value), y0 + top + ih), c, 1.5, "5 4"); s.text(x(g.value).min(x0 + w - 40.0), y0 + 8.0, format!("{} {}", g.label, small(g.value)).trim(), 11.0, t.ink, At::Middle); }
            for (x, y, text, at) in late { s.label(x, y, &text, size, (t.ink2, t.surface), at); }
            return;
        }

        let join_all = l["gaps"] != "gap"; let left = if gy { yw } else { 4.0 } + if vt.is_some() { 14.0 } else { 0.0 }; let right = 12.0; let iw = (w - left - right).max(10.0); let room = iw / n as f64;
        let angle = ga["angle"].as_str().unwrap_or("auto"); let two = !self.timed && longest > room - 6.0 && n > 1 && !matches!(angle, "slanted" | "upright") && rows.iter().all(|r| halves(&r.label, room).is_some()); let turn: f64 = if two || angle == "flat" || self.timed { 0.0 } else if angle == "slanted" { 35.0 } else if angle == "upright" { 90.0 } else if !lined && longest > room - 6.0 && n > 1 && h > 150.0 { 35.0 } else { 0.0 };
        let drop = if !gx { 6.0 } else if two { 37.0 } else if turn > 0.0 { (longest * if turn == 90.0 { 1.0 } else { 0.6 } + 14.0).min(if turn == 90.0 { 96.0 } else { 64.0 }) } else { 24.0 } + if gt.is_some() { 14.0 } else { 0.0 }; let notes: Vec<(usize, &str)> = self.notes.as_array().into_iter().flatten().filter_map(|m| Some((rows.iter().position(|r| r.raw == m["at"])?, m["text"].as_str()?))).collect();
        let top = if !notes.is_empty() { 24.0 } else if which != "off" || self.look["totals"] == true { 20.0 } else { 8.0 }; let ih = (h - top - drop).max(10.0); let y = |v: f64| y0 + top + (1.0 - unit(v)) * ih; let bars = self.series.iter().any(|x| !(x.line || lined));
        let mid = |i: usize| x0 + left + if bars || n == 1 { room * (i as f64 + 0.5) } else { 6.0 + (iw - 12.0) * i as f64 / (n - 1) as f64 };
        for v in &steps { if va["grid"] != false { s.line((x0 + left, y(*v)), (x0 + left + iw, y(*v)), t.line, 1.0, ""); }
        if gy { s.text(x0 + left - 8.0, y(*v), &tick(*v), 11.0, t.ink2, At::End); } }
        if ga["grid"] == true { for i in 0..n { s.line((mid(i), y0 + top), (mid(i), y0 + top + ih), t.line, 1.0, ""); } }
        if let Some(v) = vt { s.words(x0 + 7.0, y0 + top + ih / 2.0, &short(v, ih, 11.0), 11.0, t.ink2, At::Middle, 400, -90.0); }
        if let Some(v) = gt { s.text(x0 + left + iw / 2.0, y0 + h - 7.0, &short(v, iw, 11.0), 11.0, t.ink2, At::Middle); }
        if gx { let base = y0 + top + ih; if two { for (i, r) in rows.iter().enumerate() { for (k, q) in halves(&r.label, room).unwrap_or_default().iter().enumerate() { s.text(mid(i), base + 12.0 + k as f64 * 13.0, q, 11.0, t.ink2, At::Middle); } } } else if turn > 0.0 { let most = if turn == 90.0 { 84.0 } else { 92.0 }; let show = some(&vec![13.0; n], &(0..n).map(mid).collect::<Vec<_>>(), 1.0); for (i, r) in rows.iter().enumerate().filter(|x| show[x.0]) { s.words(mid(i) + 3.0, base + 9.0, &short(&r.label, most, 11.0), 11.0, t.ink2, At::End, 400, -turn); } }
            else { let cut = |r: &Row| if lined || self.timed { r.label.clone() } else { short(&r.label, (room * if n > 30 { 3.0 } else { 1.0 }).max(26.0), 11.0) }; let names: Vec<String> = rows.iter().map(cut).collect(); let show = if !lined && !self.timed && n <= 14 { vec![true; n] } else { some(&names.iter().map(|x| wide(x, 11.0)).collect::<Vec<_>>(), &(0..n).map(mid).collect::<Vec<_>>(), if lined || self.timed { 10.0 } else { 6.0 }) }; for (i, q) in names.iter().enumerate().filter(|x| show[x.0]) { let half = wide(q, 11.0) / 2.0; s.text(mid(i).min(x0 + w - half).max(x0 + half), base + 12.0, q, 11.0, t.ink2, At::Middle); } } }
        if below || !lined { s.line((x0 + left, y(0.0)), (x0 + left + iw, y(0.0)), t.strong, 1.0, ""); }
        // Thousands of points: each keeps its place, and the lowest and highest of every stretch stay.
        let mut drawn = vec![!lined || !join_all || n <= look::POINTS; n]; let blank = Row::default(); if !drawn[0] { let lines: Vec<Vec<Option<f64>>> = self.series.iter().map(|x| rows.iter().map(|r| r.vals.get(&x.key).copied()).collect()).collect(); for i in look::thin(n, &lines, look::POINTS) { drawn[i] = true; } }
        let (b, off) = slots_of(room); let curve = l["curve"].as_str().unwrap_or("straight"); let join = l["gaps"] != "gap"; let mut base = vec![0.0; n]; let mut nth = 0; let mut piles = vec![(0.0, 0.0); n]; let mut labels: Vec<(f64, f64, String, &str, At)> = vec![];
        for q in &self.series {
            let c = tint(q);
            if lined || q.line {
                let pts: Vec<Option<(f64, f64)>> = rows.iter().enumerate().map(|(i, r)| if drawn[i] { r } else { &blank }.vals.get(&q.key).filter(|v| !(log && **v <= 0.0)).map(|v| (mid(i), y(if piled { base[i] + v } else { *v })))).collect(); let runs: Vec<Vec<(f64, f64)>> = if join { vec![pts.iter().flatten().copied().collect()] } else { pts.split(Option::is_none).filter(|r| !r.is_empty()).map(|r| r.iter().flatten().copied().collect()).collect() };
                for run in runs.iter().filter(|r| !r.is_empty()) { let d = path(run, curve);
                    if self.kind == "area" && !q.faint { let down = if piled { let mut u: Vec<(f64, f64)> = rows.iter().enumerate().filter(|(i, _)| pts[*i].is_some_and(|p| run.contains(&p))).map(|(i, _)| (mid(i), y(base[i]))).collect(); u.reverse(); format!("L{}", path(&u, curve).trim_start_matches('M')) } else { format!("L{} {}L{} {}", crate::svg::n(run[run.len() - 1].0), crate::svg::n(y(0.0)), crate::svg::n(run[0].0), crate::svg::n(y(0.0))) }; s.area(&format!("{d}{down}Z"), &c, if many { 0.28 } else { 0.12 }); }
                    if run.len() > 1 { s.stroke(&d, &c, if q.faint { 1.5 } else { 2.0 }, if q.faint { "4 4" } else { "" }); }
                    if (rows.len() < 3 || l["points"] == true || run.len() == 1) && !q.faint { for p in run { s.dot(p.0, p.1, 3.5, &c, t.surface, 1.5, 1.0); } } }
                if which != "off" && !q.faint { for (i, r) in rows.iter().enumerate() { let (Some(v), Some(at)) = (r.vals.get(&q.key).copied(), pts[i]) else { continue }; if !marked(i, v, n) { continue; } let near: Vec<f64> = if i == 0 { &rows[1..n.min(5)] } else if i + 1 == n { &rows[n.saturating_sub(5)..n - 1] } else { &[] }.iter().map(|r| r.get(&q.key)).collect(); let (up, dn) = (near.iter().copied().fold(f64::NEG_INFINITY, f64::max), near.iter().copied().fold(f64::INFINITY, f64::min)); let under = !near.is_empty() && up - v > v - dn; labels.push((at.0, at.1 + if under { 13.0 } else { -12.0 }, says(r, q), t.ink2, if i == 0 { At::Start } else if i + 1 == n { At::End } else { At::Middle })); } }
                if piled { for (i, r) in rows.iter().enumerate() { base[i] += r.get(&q.key); } }
                continue;
            }
            for (i, r) in rows.iter().enumerate() {
                let Some(v) = (if share { Some(part(r, q)) } else { r.vals.get(&q.key).copied() }) else { continue }; let neg = v < 0.0; let from = if stack { let p = &mut piles[i]; if neg { let f = p.1; p.1 += v; f } else { let f = p.0; p.0 += v; f } } else { 0.0f64.max(a) }; let (p0, p1) = (y(from), y(if stack { from + v } else { v })); let (by, bh) = (p0.min(p1), (p1 - p0).abs()); let bx = x0 + left + room * i as f64 + off + if stack { 0.0 } else { nth as f64 * (b + 2.0) }; let c = cell(r, q);
                let (by, bh) = if stack && bh > 3.0 { (by + 2.0, bh - 2.0) } else { (by, bh) }; if bh > 0.0 { s.area(&bar(bx, by, b, bh, if !stack || last(r, neg).as_deref() == Some(&q.key) { end } else { 0.0 }, false, neg), &c, if q.faint { 0.35 } else { 1.0 }); }
                let raw = r.get(&q.key); if which == "off" || q.faint || !marked(i, raw, n) || (stack && raw == 0.0) { continue; } let text = says(r, q); let need = wide(&text, size); if spot == "end" { if need <= (b + 14.0).max(24.0) { labels.push((bx + b / 2.0, if neg { by + bh + size * 0.8 } else { by - size * 0.8 }, text, t.ink2, At::Middle)); } } else if need <= b + 2.0 && size + 4.0 <= bh { labels.push((bx + b / 2.0, match spot { "base" => by + bh - 9.0, "center" => by + bh / 2.0, _ => by + size / 2.0 + 5.0 }, text, ink_on(&c), At::Middle)); } }
            nth += 1;
        }
        if self.kind == "stacked_bar" && l["totals"] == true { for (i, p) in piles.iter().enumerate() { s.bold(mid(i), y(p.0) - 9.0, &small(p.0 + p.1), size, t.ink, At::Middle); } }
        for g in &across { let c = g.color.as_deref().unwrap_or(t.ink); s.line((x0 + left, y(g.value)), (x0 + left + iw, y(g.value)), c, 1.5, "5 4"); s.text(x0 + left + iw - 4.0, y(g.value) - 9.0, format!("{} {}", g.label, small(g.value)).trim(), 11.0, t.ink, At::End); }
        for (x, y, text, c, at) in labels { if c == t.ink2 { s.label(x, y, &text, size, (c, t.surface), at); } else { s.text(x, y, &text, size, c, at); } }
        for (k, (i, _)) in notes.iter().enumerate() { let v = if stack { piles[*i].0 } else { rows[*i].get(&k0) }; s.dot(mid(*i), y(v) - 14.0, 8.0, t.ink, t.surface, 1.5, 1.0); s.bold(mid(*i), y(v) - 14.0, &(k + 1).to_string(), 9.0, t.surface, At::Middle); }
    }
    /// A spoke per group and an outline per series, from zero in the middle.
    fn radar(&self, s: &mut Svg, t: &Tone, (w, h): (f64, f64), rows: &[Row], tint: &dyn Fn(&Series) -> String, says: &dyn Fn(&Row, &Series) -> String) {
        let k = rows.len(); if k < 3 { return; } let va = &self.look["value_axis"]; let names = rows.iter().map(|r| wide(&r.label, 11.0)).fold(0.0, f64::max).min(w * 0.26); let (cx, cy) = (w / 2.0, h / 2.0); let r = (w / 2.0 - names - 10.0).min(h / 2.0 - 20.0).max(16.0);
        let top = va["max"].as_f64().filter(|m| *m > 0.0).unwrap_or_else(|| rows.iter().flat_map(|q| self.series.iter().map(|x| q.get(&x.key))).fold(0.0, f64::max)); let whole = self.format != "percent" && rows.iter().all(|q| self.series.iter().all(|x| q.get(&x.key).fract() == 0.0)); let steps = around(0.0, if top > 0.0 { top } else { 1.0 }, 4, Some(&self.format), whole); let z = va["max"].as_f64().filter(|m| *m > 0.0).unwrap_or(*steps.last().unwrap_or(&1.0)).max(1e-9);
        let at = |i: usize, share: f64| { let a = i as f64 / k as f64 * std::f64::consts::TAU; (cx + r * share * a.sin(), cy - r * share * a.cos()) }; let round = |p: Vec<(f64, f64)>| format!("{}Z", path(&p, "straight"));
        if va["grid"] != false { for v in steps.iter().filter(|v| **v > 0.0 && **v <= z) { s.stroke(&round((0..k).map(|i| at(i, v / z)).collect()), t.line, 1.0, ""); } } for i in 0..k { s.line((cx, cy), at(i, 1.0), t.line, 1.0, ""); }
        for x in &self.series { let c = tint(x); let d = round(rows.iter().enumerate().map(|(i, q)| at(i, (q.get(&x.key) / z).clamp(0.0, 1.0))).collect()); if !x.faint { s.area(&d, &c, if self.series.len() > 1 { 0.1 } else { 0.18 }); } s.stroke(&d, &c, if x.faint { 1.5 } else { 2.0 }, if x.faint { "4 4" } else { "" });
            if !x.faint { for (i, q) in rows.iter().enumerate() { let p = at(i, (q.get(&x.key) / z).clamp(0.0, 1.0)); s.dot(p.0, p.1, 3.0, &c, t.surface, 1.5, 1.0); } } }
        let told = self.series.len() == 1 && rows.iter().any(|q| !says(q, &self.series[0]).is_empty()); if va["show"] != false && !told { for v in steps.iter().filter(|v| **v > 0.0 && **v <= z) { let p = at(0, v / z); s.label(p.0 + 4.0, p.1 + 6.0, &self.fmt(*v, true), 10.0, (t.ink3, t.surface), At::Start); } }
        for (i, q) in rows.iter().enumerate() { let a = i as f64 / k as f64 * std::f64::consts::TAU; let (x, y) = (cx + (r + 9.0) * a.sin(), cy - (r + 9.0) * a.cos()); let to = if a.sin() > 0.05 { At::Start } else if a.sin() < -0.05 { At::End } else { At::Middle }; if self.look["group_axis"]["show"] != false { s.text(x, y - if a.cos() > 0.95 { 2.0 } else if a.cos() < -0.95 { -3.0 } else { 0.0 }, &short(&q.label, if a.sin().abs() < 0.05 { r } else { names }, 11.0), 11.0, t.ink2, to); } }
        if told { for (i, q) in rows.iter().enumerate() { let text = says(q, &self.series[0]); if !text.is_empty() { let p = at(i, (q.get(&self.series[0].key) / z).clamp(0.0, 1.0) + 15.0 / r); s.label(p.0, p.1, &text, 11.0, (t.ink, t.surface), At::Middle); } } }
    }
    #[allow(clippy::too_many_arguments)]
    fn circle(&self, s: &mut Svg, t: &Tone, w: f64, h: f64, rows: &[Row], sum: f64, cell: &dyn Fn(&Row) -> String) {
        let n = crate::svg::n; let (cx, cy, r) = (w / 2.0, h / 2.0, w.min(h) / 2.0 * 0.94); let hole = if self.kind == "donut" { r * 0.66 } else { 0.0 }; let k = &self.series[0].key; let mut at = 0.0f64; let p = |a: f64, r: f64| format!("{} {}", n(cx + r * (a * std::f64::consts::TAU).sin()), n(cy - r * (a * std::f64::consts::TAU).cos()));
        for x in rows { let part = x.get(k) / sum.max(1e-12); if part <= 0.0 { continue; } let (a, b) = (at, at + part); at = b; let c = cell(x); if part > 0.9999 { s.dot(cx, cy, r, &c, t.surface, 0.0, 1.0); continue; } let big = u8::from(part > 0.5); let r1 = n(r); let r2 = n(hole);
            s.edged(&if hole > 0.0 { format!("M{}A{r1} {r1} 0 {big} 1 {}L{}A{r2} {r2} 0 {big} 0 {}Z", p(a, r), p(b, r), p(b, hole), p(a, hole)) } else { format!("M{} {}L{}A{r1} {r1} 0 {big} 1 {}Z", n(cx), n(cy), p(a, r), p(b, r)) }, &c, t.surface); }
        if hole > 0.0 { s.dot(cx, cy, hole, t.surface, t.surface, 0.0, 1.0); if r > 34.0 { let v = self.fmt(sum, self.look["number"]["compact"] != false); s.bold(cx, cy - 7.0, &v, (hole * 1.7 / (wide(&v, 1.0)).max(1.0)).min(18.0), t.ink, At::Middle); let l = &self.series[0].label; s.text(cx, cy + 11.0, &short(if l == "value" || l == "Value" { "Total" } else { l }, hole * 1.7, 10.0), 10.0, t.ink3, At::Middle); } }
    }
}
/// The rule a figure falls under, as `(colour, words)`.
pub fn ruled(l: &Value, v: f64) -> Option<(String, String)> { let r = rule_for(&l["rules"], v)?; Some((r["color"].as_str()?.into(), r["label"].as_str().unwrap_or("").into())) }
