//! Colours, figures in words and steps along an axis. The web app has the same rules in `lib/look.ts`;
//! `docs/CHARTS.md` writes them down and `tests/rules.json` holds both to them.
use rust_decimal::{Decimal, RoundingStrategy::MidpointAwayFromZero, prelude::ToPrimitive};
use serde_json::{Value, json};
use std::collections::HashMap;

type Shades = &'static [&'static str];
/// Key, then the colours on a light and on a dark page. The order is part of the design: never cycle or reorder.
pub const PALETTES: &[(&str, Shades, Shades)] = &[
    ("standard", &["#008a66", "#d9691e", "#2f7de1", "#b98900", "#8a4fd0", "#d13f7f"], &["#2fa583", "#d9732f", "#4a8fe8", "#b88a14", "#9a6ae0", "#d9558c"]),
    ("vivid", &["#11a276", "#a24102", "#8e64e7", "#298806", "#e155a1", "#9e7b03", "#0776e2", "#e74e4c"], &["#00ba87", "#c85201", "#8560d6", "#4ca836", "#c7498e", "#9a7705", "#1d79de", "#cc4241"]),
    ("calm", &["#a25729", "#30a786", "#994b72", "#709546", "#816db8", "#ae882e", "#1c84b5", "#b1585a"], &["#a9633a", "#4eb393", "#a45a7f", "#86a961", "#9a87cf", "#b79445", "#378eba", "#ad5c5d"]),
    ("earth", &["#7c4904", "#bb76b5", "#8e9939", "#923a3e", "#0f77ae", "#b58d2c", "#016944", "#d07a52"], &["#c48747", "#90538b", "#626b09", "#cc7475", "#54a4d9", "#83630c", "#55b083", "#9a502c"]),
    ("strong", &["#f05811", "#4986fd", "#02853c", "#89209f", "#a3740a", "#623bc4", "#059096", "#b6043c"], &["#e3581f", "#3c76e9", "#05ae50", "#af53c3", "#a87806", "#7f62e1", "#1aadb4", "#d23d57"]),
    ("one", &["#0e3d7e", "#1b64be", "#338ced", "#84b9f3"], &["#cce3fd", "#84b9f3", "#338ced", "#1b64be"]),
];
pub const OTHER: &str = "#8b8d98";
pub fn paper(dark: bool) -> &'static str { if dark { "#0a0a0a" } else { "#ffffff" } }

pub fn is_hex(s: &str) -> bool { s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit()) }
fn channels(h: &str) -> [f64; 3] { [1, 3, 5].map(|i| h.get(i..i + 2).and_then(|x| u8::from_str_radix(x, 16).ok()).unwrap_or(0) as f64) }
fn light(h: &str) -> f64 { let [r, g, b] = channels(h).map(|c| { let x = c / 255.0; if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) } }); 0.2126 * r + 0.7152 * g + 0.0722 * b }
pub fn contrast(a: &str, b: &str) -> f64 { let (x, y) = (light(a), light(b)); (x.max(y) + 0.05) / (x.min(y) + 0.05) }
/// Black or white, whichever reads better on this colour.
pub fn ink_on(c: &str) -> &'static str { if contrast(c, "#ffffff") >= contrast(c, "#0a0a0a") { "#ffffff" } else { "#0a0a0a" } }
fn between(a: [f64; 3], b: [f64; 3], k: f64) -> String { let c = |i: usize| (a[i] + (b[i] - a[i]) * k + 0.5).floor() as u8; format!("#{:02x}{:02x}{:02x}", c(0), c(1), c(2)) }
/// A picked colour, moved towards the ink only as far as it takes to be seen on this page at all.
pub fn visible(c: &str, dark: bool) -> String { lifted(c, dark, 1.6) }
/// The same until it has `least` to the page.
pub fn lifted(c: &str, dark: bool, least: f64) -> String {
    let to = if dark { [255.0; 3] } else { [0.0; 3] }; let mut out = c.to_string(); let mut k = 0.0;
    while k <= 1.0 && contrast(&out, paper(dark)) < least { out = between(channels(c), to, k); k += 0.05; }
    out
}
/// `share` of the way from the page to a colour, for steps of one hue.
pub fn mix(c: &str, dark: bool, share: f64) -> String { between(channels(paper(dark)), channels(if is_hex(c) { c } else { "#2f7de1" }), share.clamp(0.0, 1.0)) }
/// The colours to take from, in order. A short list of one's own is filled up from the standard ones.
pub fn palette(l: &Value, dark: bool) -> Vec<String> {
    let of = |k: &str| PALETTES.iter().find(|p| p.0 == k).unwrap_or(&PALETTES[0]); let list = |p: &(&str, Shades, Shades)| if dark { p.2 } else { p.1 }.iter().map(|s| s.to_string()).collect::<Vec<_>>(); let base = list(&PALETTES[0]);
    if l["palette"] == "own" && let Some(own) = l["own"].as_array().filter(|o| !o.is_empty()) { let mut v: Vec<String> = own.iter().filter_map(|c| c.as_str().map(|c| if is_hex(c) { lifted(c, dark, 3.0) } else { c.into() })).collect(); let n = base.len().saturating_sub(v.len()); let rest: Vec<String> = base.into_iter().filter(|c| !own.contains(&json!(c))).take(n).collect(); v.extend(rest); return v; }
    list(of(l["palette"].as_str().unwrap_or("standard")))
}
/// One colour for every series asked for. Beyond the palette come paler versions, never the same colour twice.
pub fn seats(l: &Value, dark: bool) -> Vec<String> {
    let mut p = palette(l, dark); let (n, own) = (l["most_series"].as_u64().unwrap_or(0) as usize, p.clone());
    for i in 0..n.saturating_sub(own.len()) { p.push(mix(&own[i % own.len()], dark, 0.55)); } p
}

/// Most points a line is drawn with. More would only paint over each other.
pub const POINTS: usize = 400;
/// Which of many points to draw: the first, the last, and the lowest and highest of every line in each stretch, so no peak is lost.
pub fn thin(n: usize, lines: &[Vec<Option<f64>>], most: usize) -> Vec<usize> {
    if n <= most.max(4) { return (0..n).collect(); } let parts = (most.saturating_sub(2) / (2 * lines.len().max(1))).max(1); let inner = n - 2; let mut keep = std::collections::BTreeSet::from([0, n - 1]);
    for k in 0..parts { let (a, z) = (1 + inner * k / parts, 1 + inner * (k + 1) / parts); for l in lines { let (mut lo, mut hi): (Option<usize>, Option<usize>) = (None, None); for i in a..z { let Some(v) = l.get(i).copied().flatten() else { continue }; if lo.is_none_or(|j| v < l[j].unwrap_or(0.0)) { lo = Some(i); }
        if hi.is_none_or(|j| v > l[j].unwrap_or(0.0)) { hi = Some(i); } } keep.extend(lo); keep.extend(hi); } }
    keep.into_iter().collect()
}

/// A value as the key colours are kept under.
pub fn key_of(v: &Value) -> String { match v { Value::Null => String::new(), Value::String(s) => s.clone(), v => v.to_string() } }
fn number(v: &Value) -> Option<f64> { match v { Value::Number(n) => n.as_f64(), Value::String(s) => s.trim().parse().ok().filter(|n: &f64| n.is_finite()), _ => None } }
pub fn rule_for(rules: &Value, v: f64) -> Option<&Value> {
    rules.as_array()?.iter().find(|r| { let (a, b) = (r["value"].as_f64().unwrap_or(0.0), r["to"].as_f64()); match r["op"].as_str() { Some("gt") => v > a, Some("gte") => v >= a, Some("lt") => v < a, Some("lte") => v <= a, Some("eq") => v == a, _ => v >= a && v <= b.unwrap_or(a) } })
}
/// Gives every value its place in the palette. The engine names the values that hold a place whatever a filter leaves over; others take what is free, in order.
pub fn places(raws: &[String], slots: &Value, size: usize) -> HashMap<String, usize> {
    let known: Vec<String> = slots.as_array().into_iter().flatten().map(key_of).take(size).collect(); let mut out = HashMap::new(); let mut taken = vec![];
    for r in raws { if let Some(i) = known.iter().position(|k| k == r) { out.insert(r.clone(), i); taken.push(i); } }
    let mut held: Vec<usize> = (0..known.len()).collect(); let mut next = 0;
    for r in raws { if out.contains_key(r) { continue; } while held.contains(&next) { next += 1; } let mut i = next; if i >= size { i = 0; while taken.contains(&i) && i < size { i += 1; } } out.insert(r.clone(), i); taken.push(i); held.push(i); }
    out
}

/// What decides the colour of a mark.
#[derive(Default, Clone)] pub struct Mark<'a> { pub raw: String, pub value: Option<f64>, pub own: Option<&'a str>, pub place: Option<usize>, pub series: bool }
pub struct Painter { pub look: Value, page: Value, pub dark: bool, pub by_group: bool, pub pal: Vec<String> }
impl Painter {
    pub fn new(look: Value, page: Value, dark: bool, by_group: bool) -> Self { let pal = seats(&look, dark); Self { look, page, dark, by_group, pal } }
    /// Picked for this value first, then for the dashboard, then by rule, then the value's own (a status), then its place in the palette.
    pub fn paint(&self, m: &Mark) -> String {
        let l = &self.look; let by = l["color_by"].as_str().unwrap_or("auto"); let v = |c: &str| if is_hex(c) { visible(c, self.dark) } else { self.pal[0].clone() };
        if let Some(c) = l[if m.series { "series" } else { "values" }][&m.raw].as_str().or(self.page["values"][&m.raw].as_str()) { return v(c); }
        let ruled = l["rules"].as_array().is_some_and(|r| !r.is_empty());
        if (by == "rules" || (by == "auto" && ruled && !m.series)) && let Some(r) = m.value.and_then(|x| rule_for(&l["rules"], x)) { return v(r["color"].as_str().unwrap_or(OTHER)); }
        let one = || l["color"].as_str().map_or_else(|| self.pal[0].clone(), v);
        if by == "one" { return one(); }
        if let Some(o) = m.own && ((by != "group" && by != "rules" && l["palette"].is_null()) || by == "status") { return v(o); }
        if m.series || by == "group" || self.by_group { return match m.place { None => self.pal[0].clone(), Some(p) => self.pal.get(p).cloned().unwrap_or_else(|| OTHER.into()) }; }
        one()
    }
}

// ── figures in words ──
fn dec(x: f64) -> Decimal { x.to_string().parse().unwrap_or_default() }
/// Digits in groups of three, with at least `min` and at most `max` after the point.
fn plain(x: f64, min: u32, max: u32) -> String {
    let d = dec(x).round_dp_with_strategy(max, MidpointAwayFromZero); let s = d.abs().normalize().to_string(); let (a, b) = s.split_once('.').unwrap_or((&s, "")); let n = a.len();
    let a: String = a.chars().enumerate().flat_map(|(i, c)| (i > 0 && (n - i) % 3 == 0).then_some(',').into_iter().chain([c])).collect(); let mut b = b.to_string(); while (b.len() as u32) < min { b.push('0'); }
    format!("{}{a}{}{b}", if d.is_sign_negative() && !d.is_zero() { "-" } else { "" }, if b.is_empty() { "" } else { "." })
}
fn compact(x: f64, min: u32, max: u32) -> String {
    let mut i = 0; let mut y = x; let round = |y: f64| dec(y).round_dp_with_strategy(max, MidpointAwayFromZero).abs().to_f64().unwrap_or(0.0);
    while i < 4 && round(y) >= 1000.0 { y = x / 1000f64.powi(i + 1); i += 1; } format!("{}{}", plain(y, min, max), ["", "K", "M", "B", "T"][i as usize])
}
/// Digits after the point that belong to a currency.
fn cents(c: &str) -> u32 { match c { "JPY" | "KRW" | "VND" | "CLP" | "ISK" | "XAF" | "XOF" | "PYG" | "UGX" => 0, "BHD" | "KWD" | "OMR" | "JOD" | "TND" => 3, _ => 2 } }
fn sign(c: &str) -> String { match c { "EUR" => "€", "USD" => "$", "GBP" => "£", "JPY" => "¥", "INR" => "₹", "CNY" => "CN¥", "KRW" => "₩", "AUD" => "A$", "CAD" => "CA$", "NZD" => "NZ$", "MXN" => "MX$", "BRL" => "R$", "ILS" => "₪", "VND" => "₫", "HKD" => "HK$", "TWD" => "NT$", "PHP" => "₱", c => return format!("{c}\u{a0}") }.into() }
pub fn pct(x: f64, max: u32) -> String { format!("{}%", plain(x, 0, max)) }
fn hm(m: f64) -> String { let m = (m + 0.5).floor() as i64; format!("{}:{:02}", m.div_euclid(60), m.rem_euclid(60)) }
/// Writes a figure. `short` is for axes and labels, where room is scarce.
pub fn written(v: &Value, f: Option<&str>, currency: &str, n: &Value, short: bool) -> String {
    if v.is_null() || v == "" { return "–".into(); } let f = n["format"].as_str().or(f); let d = n["decimals"].as_u64().map(|d| d as u32); let brief = n["compact"].as_bool().unwrap_or(short);
    let text = || match v { Value::String(s) => s.clone(), Value::Bool(b) => if *b { "Yes" } else { "No" }.into(), Value::Array(a) => a.iter().map(key_of).collect::<Vec<_>>().join(", "), v => v.to_string() };
    let (Some(x), false) = (number(v), f == Some("text")) else { return text() };
    let out = match f {
        Some("money") => { let c = cents(currency); let s = if brief { compact(x.abs(), d.unwrap_or(0), d.unwrap_or(1)) } else { plain(x.abs(), d.unwrap_or(c), d.unwrap_or(c)) }; format!("{}{}{s}", if x < 0.0 && s.bytes().any(|b| (b'1'..=b'9').contains(&b)) { "-" } else { "" }, sign(currency)) }
        Some("minutes") => if brief && x.abs() >= 6000.0 { format!("{} h", plain(x / 60.0, 0, 0)) } else if x < 0.0 { format!("-{}", hm(-x)) } else { hm(x) },
        _ => { let s = if brief && x.abs() >= 10_000.0 { format!("{}{}", if x < 0.0 { "-" } else { "" }, compact(x.abs(), d.unwrap_or(0), d.unwrap_or(1))) } else { plain(x, d.unwrap_or(0), d.unwrap_or(if matches!(f, Some("hours" | "percent")) { 1 } else { 2 })) }; match f { Some("percent") => format!("{s}%"), Some("hours") => format!("{s} h"), _ => s } }
    };
    format!("{}{out}{}", n["prefix"].as_str().unwrap_or(""), n["suffix"].as_str().filter(|s| !s.is_empty()).map(|s| format!(" {s}")).unwrap_or_default())
}

#[derive(Debug, Clone)] pub struct Across { pub value: f64, pub label: String, pub color: Option<String> }
/// Lines across a chart, with the ones that depend on the figures worked out.
pub fn lines_of(lines: &Value, figures: &[f64]) -> Vec<Across> {
    let mut s = figures.to_vec(); s.sort_by(f64::total_cmp); let m = s.len() / 2;
    lines.as_array().into_iter().flatten().filter_map(|l| {
        let own = l["label"].as_str().filter(|x| !x.is_empty()); let (value, name) = match l["of"].as_str() {
            None => (l["value"].as_f64()?, ""), _ if s.is_empty() => return None, Some("average") => (s.iter().sum::<f64>() / s.len() as f64, "Average"),
            Some("median") => (if s.len() % 2 == 1 { s[m] } else { (s[m - 1] + s[m]) / 2.0 }, "Middle"), Some("lowest") => (s[0], "Lowest"), _ => (s[s.len() - 1], "Highest") };
        Some(Across { value, label: own.unwrap_or(name).into(), color: l["color"].as_str().filter(|c| is_hex(c)).map(String::from) })
    }).collect()
}
/// The dashboard's own colours and spacing under a widget's look.
pub fn under(page: &Value, own: &Value) -> Value {
    let mut m = serde_json::Map::new(); if let Some(p) = page["palette"].as_str() { m.insert("palette".into(), json!(p)); if !page["own"].is_null() { m.insert("own".into(), page["own"].clone()); } }
    if let Some(d) = page["density"].as_str() { m.insert("density".into(), json!(d)); }
    m.extend(own.as_object().cloned().unwrap_or_default()); m.into()
}

/// Twelve digits, which drops the tail that adding steps leaves.
fn p12(x: f64) -> f64 { format!("{x:.11e}").parse().unwrap_or(x) }
/// Round steps between two figures. Time goes in whole hours, not in hundreds of minutes; what can only be counted goes in whole numbers.
pub fn ticks(lo: f64, hi: f64, n: usize, format: Option<&str>, whole: bool) -> Vec<f64> {
    // `partial_cmp` would hide that a missing figure is meant to end up here too.
    if !matches!(hi.partial_cmp(&lo), Some(std::cmp::Ordering::Greater)) { return vec![lo]; } let time = format == Some("minutes"); let raw = (hi - lo) / n.max(1) as f64; let unit = if time && raw > 600.0 { 60.0 } else { 1.0 }; let r = raw / unit; let p = 10f64.powf(r.log10().floor());
    let s = if time && raw <= 600.0 { [1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 180.0, 300.0, 600.0].into_iter().find(|x| *x >= raw).unwrap_or(600.0) } else { [1.0, 2.0, 2.5, 5.0, 10.0].into_iter().map(|x| x * p).find(|x| *x >= r && (!whole || x.fract() == 0.0)).unwrap_or(if whole { 1.0 } else { 10.0 * p }) * unit };
    let mut out = vec![]; let mut v = (lo / s).ceil() * s; while v <= hi + s * 1e-6 { out.push(if v.abs() < s * 1e-6 { 0.0 } else { p12(v) }); v += s; } out
}
/// The same steps, reaching around both ends, for an axis that starts and stops on one.
pub fn around(lo: f64, hi: f64, n: usize, format: Option<&str>, whole: bool) -> Vec<f64> {
    let mut t = ticks(lo, hi, n, format, whole); let s = if t.len() > 1 { t[1] - t[0] } else if hi != lo { hi - lo } else { 1.0 };
    if t.first().is_none_or(|x| *x > lo) { let a = t.first().copied().unwrap_or(hi); t.insert(0, p12(a - s)); }
    if t[t.len() - 1] < hi { t.push(p12(t[t.len() - 1] + s)); } t
}
