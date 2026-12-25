//! A picture being written: shapes and words, with nothing that could load or run anything.
use std::fmt::Write;

/// What a page is made of. The same as the web app's own colours.
pub struct Tone { pub ink: &'static str, pub ink2: &'static str, pub ink3: &'static str, pub line: &'static str, pub strong: &'static str, pub sunken: &'static str, pub surface: &'static str }
pub const LIGHT: Tone = Tone { ink: "#000000", ink2: "#4d4d4d", ink3: "#6b6b6b", line: "#e8e8e8", strong: "#d0d0d0", sunken: "#f5f5f5", surface: "#ffffff" };
pub const DARK: Tone = Tone { ink: "#ffffff", ink2: "#b3b3b3", ink3: "#8f8f8f", line: "#262626", strong: "#404040", sunken: "#1c1c1c", surface: "#0a0a0a" };
#[derive(Clone, Copy, PartialEq)] pub enum At { Start, Middle, End }
#[derive(Default)] pub struct Svg(String);

fn esc(s: &str) -> String { s.chars().filter(|c| !c.is_control()).fold(String::new(), |mut o, c| { match c { '&' => o.push_str("&amp;"), '<' => o.push_str("&lt;"), '>' => o.push_str("&gt;"), '"' => o.push_str("&quot;"), c => o.push(c) } o }) }
/// Two digits are plenty, and never an exponent or something that isn't a number.
pub fn n(x: f64) -> String { if !x.is_finite() { return "0".into(); } let s = format!("{x:.2}"); let s = s.trim_end_matches('0').trim_end_matches('.'); if s == "-0" { "0".into() } else { s.into() } }
/// Roughly how wide a text is, which is enough to decide whether it fits.
pub fn wide(s: &str, size: f64) -> f64 { s.chars().map(|c| if c as u32 >= 0x2e80 { 1.0 } else { 0.56 }).sum::<f64>() * size }
/// A text cut to the room it has.
pub fn short(s: &str, room: f64, size: f64) -> String { if wide(s, size) <= room { return s.into(); } let mut left = room - size * 0.8; let mut o = String::new(); for c in s.chars() { left -= wide(&c.to_string(), size); if left < 0.0 && !o.is_empty() { break; } o.push(c); } format!("{}…", o.trim_end()) }
/// A name over two lines when it doesn't fit on one, or nothing when two lines don't help either.
pub fn halves(t: &str, room: f64) -> Option<Vec<String>> {
    let width = |x: &str| x.chars().count() as f64 * 5.5; if width(t) <= room - 10.0 { return Some(vec![t.into()]); } let w: Vec<&str> = t.split(' ').collect(); let mut best: Option<(f64, Vec<String>)> = None;
    for i in 1..w.len() { let p = [w[..i].join(" "), w[i..].join(" ")]; let long = width(&p[0]).max(width(&p[1])); if long <= room && best.as_ref().is_none_or(|b| long < b.0) { best = Some((long, p.to_vec())); } }
    best.map(|b| b.1).or_else(|| (width(t) <= room).then(|| vec![t.into()]))
}

impl Svg {
    pub fn raw(&mut self, s: &str) { self.0.push_str(s); }
    pub fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, r: f64, fill: &str) { if w > 0.0 && h > 0.0 { let _ = write!(self.0, r#"<rect x="{}" y="{}" width="{}" height="{}" rx="{}" fill="{}"/>"#, n(x), n(y), n(w), n(h), n(r.min(w / 2.0).min(h / 2.0)), esc(fill)); } }
    pub fn line(&mut self, a: (f64, f64), b: (f64, f64), stroke: &str, width: f64, dash: &str) { let _ = write!(self.0, r#"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke="{}" stroke-width="{}"{}/>"#, n(a.0), n(a.1), n(b.0), n(b.1), esc(stroke), n(width), if dash.is_empty() { String::new() } else { format!(r#" stroke-dasharray="{dash}""#) }); }
    #[allow(clippy::too_many_arguments)]
    pub fn dot(&mut self, x: f64, y: f64, r: f64, fill: &str, stroke: &str, width: f64, opacity: f64) { let _ = write!(self.0, r#"<circle cx="{}" cy="{}" r="{}" fill="{}" stroke="{}" stroke-width="{}" fill-opacity="{}"/>"#, n(x), n(y), n(r), esc(fill), esc(stroke), n(width), n(opacity)); }
    pub fn area(&mut self, d: &str, fill: &str, opacity: f64) { let _ = write!(self.0, r#"<path d="{d}" fill="{}" fill-opacity="{}"/>"#, esc(fill), n(opacity)); }
    pub fn edged(&mut self, d: &str, fill: &str, stroke: &str) { let _ = write!(self.0, r#"<path d="{d}" fill="{}" stroke="{}" stroke-width="2" stroke-linejoin="round"/>"#, esc(fill), esc(stroke)); }
    pub fn stroke(&mut self, d: &str, stroke: &str, width: f64, dash: &str) { let _ = write!(self.0, r#"<path d="{d}" fill="none" stroke="{}" stroke-width="{}" stroke-linecap="round" stroke-linejoin="round"{}/>"#, esc(stroke), n(width), if dash.is_empty() { String::new() } else { format!(r#" stroke-dasharray="{dash}""#) }); }
    /// `y` is the middle of the letters.
    pub fn text(&mut self, x: f64, y: f64, s: &str, size: f64, fill: &str, at: At) { self.words(x, y, s, size, fill, at, 400, 0.0); }
    /// Words that may cross a line, with a little of the page around them.
    pub fn label(&mut self, x: f64, y: f64, s: &str, size: f64, t: (&str, &str), at: At) { let from = self.0.len(); self.text(x, y, s, size, t.0, at); if let Some(i) = self.0[from..].find("<text ") { self.0.insert_str(from + i + 6, &format!(r#"stroke="{}" stroke-width="3" stroke-linejoin="round" paint-order="stroke" "#, esc(t.1))); } }
    pub fn bold(&mut self, x: f64, y: f64, s: &str, size: f64, fill: &str, at: At) { self.words(x, y, s, size, fill, at, 700, 0.0); }
    #[allow(clippy::too_many_arguments)]
    pub fn words(&mut self, x: f64, y: f64, s: &str, size: f64, fill: &str, at: At, weight: u32, turn: f64) {
        if s.trim().is_empty() { return; } let turned = if turn == 0.0 { String::new() } else { format!(r#" transform="rotate({} {} {})""#, n(turn), n(x), n(y)) };
        let _ = write!(self.0, r#"<text x="{}" y="{}" font-size="{}" fill="{}" text-anchor="{}"{}{turned}>{}</text>"#, n(x), n(y + size * 0.36), n(size), esc(fill), match at { At::Start => "start", At::Middle => "middle", At::End => "end" }, if weight == 400 { String::new() } else { format!(r#" font-weight="{weight}""#) }, esc(s));
    }
    /// Everything `f` draws, moved to a place of its own.
    pub fn within(&mut self, x: f64, y: f64, f: impl FnOnce(&mut Svg)) { let _ = write!(self.0, r#"<g transform="translate({} {})">"#, n(x), n(y)); f(self); self.0.push_str("</g>"); }
    pub fn close(self, w: f64, h: f64, background: Option<&str>) -> String { format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}" font-family="Noto Sans, Hanken Grotesk, sans-serif">{}{}</svg>"#, background.map(|b| format!(r#"<rect width="100%" height="100%" fill="{b}"/>"#)).unwrap_or_default(), self.0, w = n(w), h = n(h)) }
}

/// Rectangles whose areas follow the values, kept as square as they can be. Values are largest first.
#[derive(Clone, Copy, Debug, PartialEq)] pub struct Area { pub x: f64, pub y: f64, pub w: f64, pub h: f64 }
pub fn squares(values: &[f64], mut w: f64, mut h: f64) -> Vec<Area> {
    let sum: f64 = values.iter().sum(); let mut out = vec![]; if !(sum > 0.0 && w > 0.0 && h > 0.0) { return values.iter().map(|_| Area { x: 0.0, y: 0.0, w: 0.0, h: 0.0 }).collect(); }
    let k = w * h / sum; let (mut x, mut y, mut i) = (0.0, 0.0, 0); let worst = |row: &[f64], side: f64| { let s: f64 = row.iter().sum(); row.iter().map(|a| (side * side * a / (s * s)).max(s * s / (side * side * a))).fold(f64::NEG_INFINITY, f64::max) };
    while i < values.len() {
        let side = w.min(h); let mut row = vec![values[i] * k]; let mut m = i + 1;
        while m < values.len() && values[m] > 0.0 { let mut more = row.clone(); more.push(values[m] * k); if worst(&more, side) <= worst(&row, side) { row = more; m += 1; } else { break; } }
        let thick = if side > 0.0 { row.iter().sum::<f64>() / side } else { 0.0 }; let mut at = 0.0;
        for a in &row { let len = if thick > 0.0 { a / thick } else { 0.0 }; out.push(if w >= h { Area { x, y: y + at, w: thick, h: len } } else { Area { x: x + at, y, w: len, h: thick } }); at += len; }
        if w >= h { x += thick; w -= thick; } else { y += thick; h -= thick; } i = m;
    }
    out
}
