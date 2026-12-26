//! Holding an answer against what the tools returned. The model can write any number it likes; here each one is looked up in
//! the results, and those that aren't there are marked. The same goes for the records and sources it names.
use regex::Regex;
use rust_decimal::{Decimal, RoundingStrategy};
use serde_json::{Value, json};
use std::{collections::{BTreeSet, HashSet}, sync::LazyLock};

/// Everything the tools said during one question.
#[derive(Default)] pub struct Seen { numbers: BTreeSet<Decimal>, ids: HashSet<String>, pub sources: usize }
impl Seen {
    pub fn add(&mut self, v: &Value) {
        match v {
            Value::Number(n) => self.number(&n.to_string()), Value::String(s) => self.text(s),
            // How many there are is a figure too.
            Value::Array(l) => { self.numbers.insert(Decimal::from(l.len())); l.iter().for_each(|x| self.add(x)); }
            Value::Object(m) => for (k, x) in m { if k.len() == 36 { self.ids.insert(k.to_lowercase()); } self.add(x); }, _ => {}
        }
    }
    /// The question itself, and what was asked of the tools: figures in it are the person's own.
    pub fn text(&mut self, s: &str) {
        for m in ID.find_iter(s) { self.ids.insert(m.as_str().to_lowercase()); } if s.len() == 36 && ID.is_match(s) { return; }
        self.number(s); if s.len() < 20_000 { for f in figures(s) { self.numbers.extend(f.values); } }
    }
    fn number(&mut self, s: &str) { if let Ok(d) = s.parse::<Decimal>().or_else(|_| Decimal::from_scientific(s)) { self.numbers.insert(d.abs().normalize()); } }
    fn knows(&self, f: &Figure) -> bool {
        // Shown rounded, in thousands or millions, as a percentage, or in hours where minutes are kept.
        f.values.iter().any(|v| { let v = v.abs(); let places = v.scale(); self.numbers.iter().any(|n| f.per.iter().any(|p| (n / p).round_dp_with_strategy(places, RoundingStrategy::MidpointAwayFromZero) == v || (n / p).round_dp_with_strategy(places, RoundingStrategy::ToZero) == v)) })
    }
}
static ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}").unwrap());
static CITED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[(S\d+(?:\s*,\s*S\d+)*)\]").unwrap());
static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[([^\]\n]*)\]\(([^)\s]*)[^)]*\)").unwrap());
// Links, sources, code, dates, times and the numbers of a list say nothing that could be looked up as a figure.
static SKIP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?im)\]\([^)]*\)|\[S\d[^\]]*\]|`[^`]*`|\b\d{4}-\d{2}(?:-\d{2})?\b|\b\d{1,2}[./]\d{1,2}[./]\d{2,4}\b|\b\d{1,2}(?:\.|st|nd|rd|th)? (?:of )?(?:jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec)[a-z]*\.?(?:,? \d{4})?|\b(?:jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec)[a-z]*\.? \d{1,2}(?:st|nd|rd|th)?\b(?:,? \d{4}\b)?|\b\d{1,2}:\d{2}\b|^\s*\d{1,3}[.)] |\b(?:19|20)\d{2}\b|\bQ[1-4]\b").unwrap());
static HM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(\d+) ?h(?:ours?|rs?)? (\d{1,2}) ?m(?:in(?:utes?)?)?\b").unwrap());
static FIGURE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\d(?:[\d.,'’\u{a0}\u{202f}]*\d)?(?:[ \u{a0}]?(%|percent\b|k\b|thousand\b|m\b|mn\b|million\b|bn\b|billion\b|h\b|hrs?\b|hours?\b))?").unwrap());

struct Figure { shown: String, values: Vec<Decimal>, /** What a stored number may have been divided by. */ per: Vec<Decimal> }
fn figures(s: &str) -> Vec<Figure> {
    let mut out = vec![]; let mut s = s.to_string(); let blank = |s: &mut String, r: std::ops::Range<usize>| { let n = r.len(); s.replace_range(r, &" ".repeat(n)); };
    for r in SKIP.find_iter(&s.clone()).map(|m| m.range()).collect::<Vec<_>>() { blank(&mut s, r); }
    for c in HM.captures_iter(&s.clone()) { let m = c.get(0).unwrap(); let v = c[1].parse::<i64>().unwrap_or(0) * 60 + c[2].parse::<i64>().unwrap_or(0); out.push(Figure { shown: m.as_str().into(), values: vec![v.into()], per: vec![Decimal::ONE] }); blank(&mut s, m.range()); }
    for c in FIGURE.captures_iter(&s) {
        let m = c.get(0).unwrap(); let unit = c.get(1).map(|u| u.as_str().to_lowercase()); let end = c.get(1).map_or(m.end(), |u| u.start());
        // Part of a word or a name, like INV-0012 or v2.
        if s[..m.start()].chars().next_back().is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '#' | '.')) || s[..m.start()].ends_with('-') && s[..m.start() - 1].chars().next_back().is_some_and(char::is_alphanumeric) { continue; }
        if s[m.end()..].chars().next().is_some_and(|c| c.is_alphabetic() || c == '_') { continue; }
        let one = Decimal::ONE; let per = match unit.as_deref() { Some("%" | "percent") => vec![one, Decimal::new(1, 2)], Some("k" | "thousand") => vec![one, 1000.into()], Some("m" | "mn" | "million") => vec![one, 1_000_000.into()], Some("bn" | "billion") => vec![one, 1_000_000_000.into()], Some(_) => vec![one, 60.into()], None => vec![one] };
        let values = read(s[m.start()..end].trim_end()); if !values.is_empty() { out.push(Figure { shown: m.as_str().trim().into(), values, per }); }
    }
    out
}
/// 12,400.50 and 12.400,50 are the same amount. Where a single mark leaves two readings, both count.
fn read(s: &str) -> Vec<Decimal> {
    let s: String = s.chars().filter(|c| c.is_ascii_digit() || matches!(c, '.' | ',')).collect(); let last = s.rfind(['.', ',']); let mut out = vec![];
    let Some(i) = last else { return s.parse().into_iter().collect() }; let mark = s.as_bytes()[i] as char; let digits = |x: &str| x.chars().filter(char::is_ascii_digit).collect::<String>();
    if s.matches(mark).count() == 1 && let Ok(d) = format!("{}.{}", digits(&s[..i]), &s[i + 1..]).parse() { out.push(d); }
    if s.split(['.', ',']).skip(1).all(|g| g.len() == 3) && let Ok(d) = digits(&s).parse() { out.push(d); }
    out
}

/// Which figures of the answer aren't in any result, and which sources and records it names that nobody gave it.
pub fn check(answer: &str, seen: &Seen) -> Vec<Value> {
    let mut out: Vec<Value> = vec![]; let mut push = |v: Value| if !out.contains(&v) { out.push(v); };
    for f in figures(answer) { if !seen.knows(&f) { push(json!({"kind": "figure", "text": f.shown})); } }
    for c in CITED.captures_iter(answer) { for s in c[1].split(',').map(str::trim) { if s[1..].parse::<usize>().map_or(true, |n| n == 0 || n > seen.sources) { push(json!({"kind": "source", "text": s})); } } }
    for c in LINK.captures_iter(answer) { let ok = c[2].split_once(':').is_some_and(|(t, id)| !t.is_empty() && t.chars().all(|c| c.is_ascii_lowercase() || c == '_') && id.len() == 36 && seen.ids.contains(&id.to_lowercase())); if !ok { push(json!({"kind": "link", "text": &c[2]})); } }
    out
}
/// Which sources the answer leans on.
pub fn cited(answer: &str) -> Vec<usize> { let mut l: Vec<usize> = CITED.captures_iter(answer).flat_map(|c| c[1].split(',').filter_map(|s| s.trim()[1..].parse().ok()).collect::<Vec<_>>()).collect(); l.sort_unstable(); l.dedup(); l }

#[cfg(test)]
mod tests {
    use super::*;
    fn missing(answer: &str, v: Value) -> Vec<String> { let mut s = Seen { sources: 2, ..Default::default() }; s.add(&v); check(answer, &s).into_iter().map(|c| c["text"].as_str().unwrap().to_string()).collect() }
    #[test]
    fn figures_are_found_however_they_are_written() {
        let v = json!({"rows": [{"value": "12400.50", "share": 0.3421, "minutes": 480, "big": 2_345_678}, {"value": 7, "value_2": "615.25", "value_3": 91}]});
        for ok in ["It is €12,400.50 [S1].", "615.25 over 91 days", "12.400,50 €", "12’400.50", "About 12.4k", "34%", "34.2 %", "8 hours", "8h 0m", "2.3M", "2.35 million", "There are 2.", "INV-0099 from 2024-05-03 at 14:30, due 3 May 2026", "1. First\n2. Second", "In 2031 and Q3", "`99999`"] { assert_eq!(missing(ok, v.clone()), Vec::<String>::new(), "{ok}"); }
        for (bad, what) in [("It is 12,500", "12,500"), ("35%", "35%"), ("9 hours", "9 hours"), ("2.4M", "2.4M"), ("There are 3.", "3"), ("8h 5m", "8h 5m")] { assert_eq!(missing(bad, v.clone()), vec![what], "{bad}"); }
    }
    #[test]
    fn only_records_and_sources_that_were_seen_count() {
        let id = "11111111-2222-3333-4444-555555555555"; let v = json!({"id": id});
        assert!(missing(&format!("[Acme](company:{id}) [S1, S2]"), v.clone()).is_empty());
        assert_eq!(missing("[Acme](https://evil.example/x) [S3]", v.clone()), vec!["S3", "https://evil.example/x"]);
        assert_eq!(missing("[A](company:11111111-2222-3333-4444-555555555556)", v), vec!["company:11111111-2222-3333-4444-555555555556"]);
        assert_eq!(cited("a [S2] b [S1, S2]"), vec![1, 2]);
    }
}
