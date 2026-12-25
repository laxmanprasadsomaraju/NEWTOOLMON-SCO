//! Reads the values people actually have in spreadsheets: dates in many orders, "1.234,56 €", yes/no, lists.
//! [`infer`] guesses a column's type from its header and values; the parsers then convert each value.
use chrono::{DateTime, NaiveDate, NaiveTime, Timelike};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// How to read ambiguous values in one column.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Format {
    /// 03/04 is March 4th rather than 3 April.
    #[serde(default)] pub month_first: bool,
    /// The decimal mark when a value alone doesn't settle it ("1,234").
    #[serde(default, skip_serializing_if = "Option::is_none")] pub decimal: Option<char>,
}

const MONTHS: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];
fn month(s: &str) -> Option<u32> {
    let s = s.to_lowercase();
    if s.len() < 3 || !s.is_ascii() { return None; }
    MONTHS.iter().position(|m| m.starts_with(&s) || (s == "sept" && *m == "september")).map(|i| i as u32 + 1)
}

/// A date with an optional wall-clock time. Zone suffixes are dropped: the date as written is what was meant.
pub fn date(s: &str, f: Format) -> Option<(NaiveDate, Option<NaiveTime>)> { date_parts(s, f).map(|(d, t, _)| (d, t)) }

/// Also says what the value proves about day/month order: `Some(true)` = month first, `None` = says nothing.
fn date_parts(s: &str, f: Format) -> Option<(NaiveDate, Option<NaiveTime>, Option<bool>)> {
    let s = s.trim();
    if s.len() < 6 || s.len() > 60 || !s.is_ascii() || !s.bytes().any(|b| b.is_ascii_digit()) { return None; }
    if let Ok(d) = DateTime::parse_from_rfc3339(s) { let n = d.naive_local(); return Some((n.date(), Some(n.time().with_nanosecond(0)?), None)); }
    // Epoch milliseconds, 2001-2128.
    if s.len() == 13 && s.bytes().all(|b| b.is_ascii_digit()) { let d = DateTime::from_timestamp_millis(s.parse().ok()?)?.naive_utc(); return Some((d.date(), (d.time() != NaiveTime::MIN).then(|| d.time().with_nanosecond(0)).flatten(), None)); }
    let (mut parts, mut clock, mut half) = (vec![], None, None);
    // "2026-01-31T09:00" splits at the T; month names never contain a T between digits.
    let b = s.as_bytes();
    let s = if b.len() > 10 && b[10] == b'T' && b[4] == b'-' { format!("{} {}", &s[..10], &s[11..]) } else { s.to_string() };
    for word in s.split([' ', ',']).filter(|w| !w.is_empty()) {
        let low = word.to_lowercase();
        if matches!(low.as_str(), "am" | "pm" | "a.m." | "p.m.") { half = Some(low.starts_with('p')); continue; }
        if word.contains(':') {
            if clock.is_some() { return None; }
            let (w, h) = if let Some(x) = low.strip_suffix("am") { (x.to_string(), Some(false)) } else if let Some(x) = low.strip_suffix("pm") { (x.to_string(), Some(true)) } else { (low, None) };
            half = h.or(half);
            clock = Some(w); continue;
        }
        if clock.is_some() && (matches!(low.as_str(), "utc" | "gmt" | "z") || word.starts_with(['+', '-', '('])) { continue; }
        if matches!(low.trim_end_matches('.'), "at" | "of" | "mon" | "monday" | "tue" | "tues" | "tuesday" | "wed" | "wednesday" | "thu" | "thur" | "thurs" | "thursday" | "fri" | "friday" | "sat" | "saturday" | "sun" | "sunday") { continue; }
        parts.push(word.to_string());
    }
    let time = match clock {
        None => { if half.is_some() { return None; } None }
        Some(c) => {
            let c = c.trim_end_matches('z').split(['+', '-']).next()?.to_string();
            let mut it = c.split(':');
            let (mut h, m): (u32, u32) = (it.next()?.parse().ok()?, it.next()?.parse().ok()?);
            let sec: u32 = match it.next() { Some(x) => x.split('.').next()?.parse().ok()?, None => 0 };
            match half { Some(true) if h < 12 => h += 12, Some(false) if h == 12 => h = 0, _ => {} }
            Some(NaiveTime::from_hms_opt(h, m, sec)?)
        }
    };
    let joined = parts.join(" ");
    let dotted = joined.contains('.');
    let p: Vec<&str> = joined.split([' ', '/', '-', '.']).filter(|x| !x.is_empty()).collect();
    let [a, b, c] = p[..] else { return None };
    let num = |x: &str| { let x = x.to_lowercase(); let x = ["st", "nd", "rd", "th"].iter().find_map(|s| x.strip_suffix(s)).unwrap_or(&x).to_string(); (x.len() <= 4).then(|| x.parse::<u32>().ok()).flatten() };
    let year = |x: &str| match x.len() { 4 => x.parse::<i32>().ok(), 2 => x.parse::<i32>().ok().map(|y| if y < 70 { 2000 + y } else { 1900 + y }), _ => None };
    let (y, m, d, proof) = if let Some(m) = month(b) { if a.len() == 4 { (year(a)?, m, num(c)?, None) } else { (year(c)?, m, num(a)?, None) } }
        else if let Some(m) = month(a) { (year(c)?, m, num(b)?, None) }
        else if a.len() == 4 { (year(a)?, num(b)?, num(c)?, None) }
        else {
            let (x, z) = (num(a)?, num(b)?);
            let first = if x > 12 { false } else if z > 12 { true } else if dotted { false } else { f.month_first };
            let (m, d) = if first { (x, z) } else { (z, x) };
            (year(c)?, m, d, if x > 12 && z <= 12 { Some(false) } else if z > 12 && x <= 12 { Some(true) } else { None })
        };
    Some((NaiveDate::from_ymd_opt(y, m, d).filter(|_| (1900..=2200).contains(&y))?, time, proof))
}

/// What the caller said about how to read values that can be read two ways. Nothing said means such values are refused.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Reading { #[serde(default, skip_serializing_if = "Option::is_none")] pub month_first: Option<bool>, #[serde(default, skip_serializing_if = "Option::is_none")] pub decimal: Option<char> }

/// [`date`] for callers nobody is watching: a date that could be two different days is an error that says how to settle it.
pub fn sure_date(s: &str, r: Reading) -> Result<(NaiveDate, Option<NaiveTime>), String> {
    let shown: String = s.trim().chars().take(60).collect();
    let (d, t, _) = date_parts(s, Format { month_first: r.month_first.unwrap_or(false), decimal: None }).ok_or_else(|| format!("“{shown}” is not a date. Send YYYY-MM-DD"))?;
    let p: Vec<&str> = s.trim().split([' ', '/', '-', '.', 'T']).filter(|x| !x.is_empty()).take(3).collect();
    if r.month_first.is_none() && let [a, b, c] = p[..] && [a, b, c].iter().all(|x| x.len() <= 4 && x.bytes().all(|b| b.is_ascii_digit())) && a.len() <= 2 {
        let small = |x: &str| x.parse::<u32>().is_ok_and(|n| n <= 12);
        if c.len() == 2 { return Err(format!("“{shown}” has a two-digit year and can be read in more than one way. Send YYYY-MM-DD, or say the order with date_order=dmy or mdy")); }
        if !s.contains('.') && small(a) && small(b) && a.parse::<u32>() != b.parse::<u32>() {
            let other = date_parts(s, Format { month_first: true, decimal: None }).map(|x| x.0.to_string()).unwrap_or_default();
            return Err(format!("“{shown}” could be {d} or {other}. Send YYYY-MM-DD, or say the order with date_order=dmy or mdy"));
        }
    }
    Ok((d, t))
}
/// [`number`] for callers nobody is watching. A lone point is always the decimal point, as in JSON; a lone comma before three
/// digits is refused unless the caller said what it means. A currency next to the amount is refused: it would be lost.
pub fn sure_number(s: &str, r: Reading) -> Result<Decimal, String> {
    let shown: String = s.trim().chars().take(60).collect();
    if r.decimal.is_none() && let Ok(n) = s.trim().parse::<Decimal>() { return Ok(n); }
    let (n, unit, proof) = number_parts(s, Format { month_first: false, decimal: r.decimal }).ok_or_else(|| format!("“{shown}” is not a number"))?;
    if let Some(u) = unit.filter(|u| u != "%") { return Err(format!("“{shown}” carries a unit ({u}). Send the number alone, and a currency in its own field")); }
    if proof.is_none() && r.decimal.is_none() && s.contains(',') { return Err(format!("“{shown}” could be {} or {}. Send it without separators, or say the decimal mark with decimal=. or decimal=,", n.normalize(), s.trim().replacen(',', ".", 1))); }
    Ok(n)
}

/// "2026-03-01 - 2026-03-15", "1 Mar 2026 → 15 Mar 2026", "… to …".
pub fn range(s: &str, f: Format) -> Option<(NaiveDate, NaiveDate)> {
    let (a, b) = [" - ", " – ", " → ", " to ", "→"].iter().find_map(|sep| s.split_once(sep))?;
    let (a, b) = (date(a, f)?.0, date(b, f)?.0);
    (a <= b).then_some((a, b))
}

/// Number plus the unit written with it (`$`, `EUR`, `%`).
pub fn number(s: &str, f: Format) -> Option<(Decimal, Option<String>)> { number_parts(s, f).map(|(n, u, _)| (n, u)) }

fn number_parts(s: &str, f: Format) -> Option<(Decimal, Option<String>, Option<char>)> {
    let mut t = s.trim();
    if t.is_empty() || t.len() > 60 { return None; }
    let mut neg = false;
    if let Some(x) = t.strip_prefix('(').and_then(|x| x.strip_suffix(')')) { neg = true; t = x.trim(); }
    let is_num = |c: char| c.is_ascii_digit() || matches!(c, '.' | ',' | '\'' | '’' | ' ' | '\u{a0}' | '\u{202f}');
    let (first, last) = (t.find(|c: char| c.is_ascii_digit())?, t.rfind(|c: char| c.is_ascii_digit())? + 1);
    // ".5" keeps its leading mark.
    let first = if t[..first].ends_with(['.', ',']) { first - 1 } else { first };
    let mut unit = String::new();
    for part in [&t[..first], &t[last..]] {
        let p = part.trim().replace(['-', '−'], "");
        if part.matches(['-', '−']).count() > 1 { return None; }
        if p.len() != part.trim().len() { if neg { return None; } neg = true; }
        let p = p.trim_matches(|c: char| c == '.' || c.is_whitespace());
        if p.is_empty() { continue; }
        let ok = matches!(p, "€" | "$" | "£" | "¥" | "₹" | "₽" | "₩" | "₺" | "₪" | "%" | "zł" | "kr" | "R$" | "A$" | "C$" | "US$") || (p.len() == 3 && p.chars().all(|c| c.is_ascii_uppercase()));
        if !ok || !unit.is_empty() { return None; }
        unit = p.to_string();
    }
    let body = &t[first..last];
    if !body.chars().all(is_num) { return None; }
    let (commas, dots) = (body.matches(',').count(), body.matches('.').count());
    let tail = |c| body.rsplit(c).next().map_or(0, |x| x.chars().filter(char::is_ascii_digit).count());
    let (decimal, proof) = match (commas, dots) {
        (0, 0) => (None, None),
        (c, d) if c > 0 && d > 0 => { let m = if body.rfind(',') > body.rfind('.') { ',' } else { '.' }; if body.matches(m).count() > 1 { return None; } (Some(m), Some(m)) }
        (1, 0) | (0, 1) => {
            let (m, other) = if commas == 1 { (',', '.') } else { ('.', ',') };
            if tail(m) != 3 || body.starts_with(['0', m]) { (Some(m), Some(m)) }
            else if f.decimal == Some(m) || (f.decimal.is_none() && m == '.') { (Some(m), None) } else { (Some(other), None) }
        }
        (c, _) => { let m = if c > 0 { '.' } else { ',' }; (Some(m), Some(m)) }
    };
    let (int, frac) = match decimal.and_then(|m| body.split_once(m)) { Some((i, r)) => (i, r), None => (body, "") };
    if !frac.chars().all(|c| c.is_ascii_digit()) { return None; }
    let groups: Vec<&str> = int.split(|c: char| !c.is_ascii_digit()).collect();
    if groups.len() > 1 && (groups[0].is_empty() || groups[0].len() > 3 || groups[1..].iter().any(|g| !(g.len() == 3 || g.len() == 2 && groups.last().is_some_and(|l| l.len() == 3)))) { return None; }
    let n: Decimal = format!("{}{}{}", if groups.concat().is_empty() { "0".into() } else { groups.concat() }, if frac.is_empty() { "" } else { "." }, frac).parse().ok()?;
    Some((if neg { -n } else { n }, (!unit.is_empty()).then_some(unit), proof))
}

pub fn boolean(s: &str) -> Option<bool> {
    match s.trim().to_lowercase().as_str() {
        "true" | "yes" | "y" | "x" | "1" | "v" | "✓" | "✔" | "✅" | "checked" | "done" | "ja" | "oui" | "si" | "sí" => Some(true),
        "false" | "no" | "n" | "0" | "" | "✗" | "❌" | "unchecked" | "nein" | "non" => Some(false),
        _ => None,
    }
}

/// Splits "[Ann, Bob]", "a; b" or "a, b" into parts.
pub fn list(s: &str) -> Vec<String> {
    let t = s.trim();
    let t = t.strip_prefix('[').and_then(|x| x.strip_suffix(']')).unwrap_or(t);
    let sep = if t.contains(';') { ';' } else if t.contains('\n') { '\n' } else { ',' };
    let mut out: Vec<String> = vec![];
    for x in t.split(sep) { let x = x.trim().trim_matches('"').trim(); if !x.is_empty() && !out.iter().any(|o| o == x) { out.push(x.into()); } }
    out
}

pub fn is_email(s: &str) -> bool { let s = s.trim(); s.len() < 255 && !s.contains([' ', ',', ';', '<']) && s.split_once('@').is_some_and(|(a, b)| !a.is_empty() && b.contains('.') && !b.starts_with('.') && !b.ends_with('.')) }
pub fn is_url(s: &str) -> bool { let s = s.trim(); !s.contains(char::is_whitespace) && (s.starts_with("http://") || s.starts_with("https://")) && s.len() > 10 }
/// "First Name", "first_name" and "FIRST-NAME" compare equal.
pub fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() { if c.is_alphanumeric() { out.extend(c.to_lowercase()); } else if !out.is_empty() && !out.ends_with('_') { out.push('_'); } }
    out.trim_end_matches('_').to_string()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Guess { /** Board column type. */ pub ty: &'static str, pub format: Format, /** `$`, `%` … when every number carries the same one. */ pub unit: Option<String>, /** Several values per cell. */ pub multiple: bool }

/// `knows_person` answers whether a value names a member of the organisation.
pub fn infer(header: &str, values: &[&str], month_first: bool, knows_person: &dyn Fn(&str) -> bool) -> Guess {
    let v: Vec<&str> = values.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
    let h = slug(header);
    let hint = |words: &[&str]| h.split('_').any(|w| words.contains(&w)) || words.contains(&h.as_str());
    let mut g = Guess { ty: "text", format: Format { month_first, decimal: None }, unit: None, multiple: false };
    let set = |mut g: Guess, ty| { g.ty = ty; g };
    if v.is_empty() {
        return set(g, if hint(&["date", "due", "deadline"]) { "date" } else if hint(&["assignee", "assignees", "owner"]) { "people" } else if hint(&["status"]) { "status" } else { "text" });
    }
    let all = |f: &dyn Fn(&str) -> bool| v.iter().all(|s| f(s));
    if all(&is_email) { return set(g, if hint(&["assignee", "assignees", "owner", "person", "manager", "responsible"]) || v.iter().filter(|s| knows_person(s)).count() * 2 > v.len() { "people" } else { "email" }); }
    if all(&is_url) { return set(g, "link"); }
    // 1/0 is a checkbox only when the header asks a question or both words are spelled out.
    if all(&|s| boolean(s).is_some()) && (all(&|s| !matches!(s, "0" | "1")) || h.starts_with("is_") || h.starts_with("has_") || hint(&["done", "completed", "active", "billable"])) { return set(g, "checkbox"); }
    if let Some(proof) = order(&v) { g.format.month_first = proof; }
    let digits_only = all(&|s| s.bytes().all(|b| b.is_ascii_digit()));
    if all(&|s| date(s, g.format).is_some()) && (!digits_only || hint(&["date", "due", "created", "updated", "closed", "start", "end", "done"])) { return set(g, "date"); }
    if all(&|s| range(s, g.format).is_some()) { return set(g, "timeline"); }
    if hint(&["phone", "mobile", "tel", "telephone", "fax"]) || all(&|s| s.starts_with('+') && s.len() > 7 && s[1..].chars().all(|c| c.is_ascii_digit() || " ()-./".contains(c))) { return set(g, "phone"); }
    // Codes: leading zeros and very long digit runs would be damaged by becoming numbers.
    let code = v.iter().any(|s| s.len() > 1 && s.starts_with('0') && s.bytes().all(|b| b.is_ascii_digit())) || hint(&["zip", "postcode", "postal", "sku"]) || v.iter().any(|s| s.len() > 15);
    if !code {
        g.format.decimal = v.iter().find_map(|s| number_parts(s, Format::default()).and_then(|x| x.2));
        let nums: Option<Vec<_>> = v.iter().map(|s| number(s, g.format)).collect();
        if let Some(nums) = nums {
            let mut units: Vec<_> = nums.iter().map(|n| n.1.clone()).collect(); units.dedup();
            if units.len() == 1 { g.unit = units.pop().flatten(); }
            return set(g, "number");
        }
        g.format.decimal = None;
    }
    let mut seen: HashMap<&str, usize> = HashMap::new(); let mut parts: HashMap<String, usize> = HashMap::new(); let mut multi = false;
    for s in &v { *seen.entry(s).or_default() += 1; let l = list(s); multi |= l.len() > 1; for p in l { *parts.entry(p).or_default() += 1; } }
    let known = parts.keys().filter(|p| knows_person(p)).count();
    if hint(&["assignee", "assignees", "owner", "owners", "person", "people", "responsible", "reporter", "members"]) || (known > 0 && known * 2 >= parts.len()) { g.multiple = multi; return set(g, "people"); }
    if v.iter().any(|s| s.contains('\n') || s.chars().count() > 200) || hint(&["description", "notes", "note", "comment", "comments"]) { return set(g, "long_text"); }
    let short = v.iter().all(|s| s.chars().count() <= 60);
    if short && hint(&["tag", "tags", "label", "labels"]) && parts.len() <= 200 { g.multiple = true; return set(g, "tags"); }
    if short && multi && parts.len() <= 40 && parts.len() * 2 <= parts.values().sum::<usize>() { g.multiple = true; return set(g, "dropdown"); }
    let repeats = seen.len() <= 20 && (seen.len() * 3 <= v.len() || hint(&["status", "state", "stage", "priority", "phase"]));
    if short && repeats && !hint(&["name", "title"]) { return set(g, if hint(&["status", "state", "stage", "priority", "phase"]) || seen.len() <= 8 { "status" } else { "dropdown" }); }
    g
}

/// What a column's values prove about day/month order. A column with contradicting proof has none.
fn order(v: &[&str]) -> Option<bool> {
    let mut p: Vec<bool> = v.iter().filter_map(|s| date_parts(s, Format::default()).and_then(|x| x.2)).collect();
    p.dedup(); if p.len() == 1 { p.pop() } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn d(s: &str, mf: bool) -> String { date(s, Format { month_first: mf, decimal: None }).map(|(d, t)| format!("{d}{}", t.map(|t| format!(" {}", t.format("%H:%M"))).unwrap_or_default())).unwrap_or("-".into()) }
    #[test]
    fn dates_in_the_wild() {
        for (s, want) in [("2026-01-31", "2026-01-31"), ("2026/1/5", "2026-01-05"), ("31/01/2026", "2026-01-31"), ("01/31/2026", "2026-01-31"), ("31.1.26", "2026-01-31"), ("31/Jan/26 9:05 AM", "2026-01-31 09:05"), ("Jan 31, 2026", "2026-01-31"), ("January 31st, 2026 12:30 pm", "2026-01-31 12:30"),
            ("Sat, 31 Jan 2026 23:15:00 +0000", "2026-01-31 23:15"), ("2026-01-31T09:00:00Z", "2026-01-31 09:00"), ("2026-01-31T09:00", "2026-01-31 09:00"), ("2026-01-31 09:00:00.123", "2026-01-31 09:00"), ("1769850000000", "2026-01-31 09:00"),
            ("31/02/2026", "-"), ("1.2.3", "-"), ("hello", "-"), ("12-34", "-"), ("555-123-4567", "-"), ("2026", "-"), ("", "-"), ("été 2026 1", "-"), ("10:30", "-")] { assert_eq!(d(s, false), want, "{s}"); }
        assert_eq!(d("03/04/2026", false), "2026-04-03"); assert_eq!(d("03/04/2026", true), "2026-03-04"); assert_eq!(d("03.04.2026", true), "2026-04-03");
    }
    #[test]
    fn nothing_is_guessed_for_callers() {
        let d = |s: &str, m| sure_date(s, Reading { month_first: m, decimal: None }).map(|d| d.0.to_string());
        for (s, want) in [("2026-04-03", "2026-04-03"), ("31/01/2026", "2026-01-31"), ("01/31/2026", "2026-01-31"), ("04/04/2026", "2026-04-04"), ("03.04.2026", "2026-04-03"), ("3 Apr 2026", "2026-04-03"), ("2026-04-03T10:00:00Z", "2026-04-03")] { assert_eq!(d(s, None).as_deref(), Ok(want), "{s}"); }
        assert!(d("03/04/2026", None).unwrap_err().contains("2026-04-03 or 2026-03-04")); assert!(d("26-01-31", None).is_err()); assert!(d("soon", None).is_err());
        assert_eq!(d("03/04/2026", Some(true)).as_deref(), Ok("2026-03-04")); assert_eq!(d("03/04/2026", Some(false)).as_deref(), Ok("2026-04-03"));
        let n = |s: &str, c| sure_number(s, Reading { month_first: None, decimal: c }).map(|n| n.normalize().to_string());
        for (s, want) in [("12", "12"), ("1.234", "1.234"), ("1,234.50", "1234.5"), ("1.234,50", "1234.5"), ("1,5", "1.5"), ("50%", "50"), ("-3", "-3")] { assert_eq!(n(s, None).as_deref(), Ok(want), "{s}"); }
        assert!(n("1,234", None).unwrap_err().contains("1234 or 1.234")); assert_eq!(n("1,234", Some('.')).as_deref(), Ok("1234")); assert_eq!(n("1,234", Some(',')).as_deref(), Ok("1.234")); assert_eq!(n("1.234", Some(',')).as_deref(), Ok("1234"));
        assert!(n("$12", None).is_err()); assert!(n("abc", None).is_err());
    }
    #[test]
    fn numbers_in_the_wild() {
        let n = |s: &str, dec| number(s, Format { month_first: false, decimal: dec }).map(|(n, u)| format!("{}{}", n.normalize(), u.map(|u| format!(" {u}")).unwrap_or_default())).unwrap_or("-".into());
        for (s, want) in [("1,234.56", "1234.56"), ("1.234,56 €", "1234.56 €"), ("$1,234", "1234 $"), ("(1,200.00)", "-1200"), ("-5", "-5"), ("1 234 567,8", "1234567.8"), ("1'000.5", "1000.5"), ("12,34,567.00", "1234567"), ("45%", "45 %"), ("USD 10", "10 USD"), ("0.125", "0.125"), (".5", "0.5"), ("1,2", "1.2"), ("1.234.567", "1234567"),
            ("abc", "-"), ("1-2", "-"), ("12:30", "-"), ("1,23,4", "-"), ("--5", "-"), ("v1", "-"), ("10 apples", "-"), ("€", "-")] { assert_eq!(n(s, None), want, "{s}"); }
        assert_eq!(n("1,234", None), "1234"); assert_eq!(n("1,234", Some(',')), "1.234"); assert_eq!(n("1.234", Some(',')), "1234");
    }
    #[test]
    fn columns_are_recognised() {
        let g = |h: &str, v: &[&str]| infer(h, v, false, &|s| s == "Ann" || s == "ann@x.co");
        assert!(g("Due", &["01/31/2026", "03/04/2026"]).format.month_first);
        for (h, v, ty) in [("Due", &["31/01/2026"][..], "date"), ("Total", &["1.234,50", "7,00"], "number"), ("Zip", &["01234", "99999"], "text"), ("Code", &["007", "123"], "text"), ("Done", &["yes", "no"], "checkbox"), ("Qty", &["1", "0"], "number"), ("Email", &["z@y.io"], "email"), ("Assignee", &["z@y.io"], "people"), ("Who", &["Ann", "Ann"], "people"),
            ("Status", &["Open", "Done"], "status"), ("Region", &["N", "S", "N", "S", "N", "S"], "status"), ("Tags", &["a, b", "c"], "tags"), ("Site", &["https://a.co/x"], "link"), ("When", &["2026-03-01 - 2026-03-15"], "timeline"), ("Notes", &["hi"], "long_text"), ("Phone", &["555-1234"], "phone"), ("Order no", &["1234567890123"], "number"), ("Title", &["A", "B"], "text")] { assert_eq!(g(h, v).ty, ty, "{h} {v:?}"); }
        assert_eq!(g("Price", &["€5", "€6"]).unit.as_deref(), Some("€"));
    }
    #[test]
    fn arbitrary_text_never_panics() {
        for s in ["é", "€€", "1é,", "(-", "((1))", "\u{a0}", "🎉 5", "5 🎉", "T", "0000-00-00T", "2026-01-31T", "1,", ",1", ".", "1..2", "2026-01-3é1T00:00"] { date(s, Format::default()); number(s, Format::default()); range(s, Format::default()); infer(s, &[s], true, &|_| false); }
    }
}
