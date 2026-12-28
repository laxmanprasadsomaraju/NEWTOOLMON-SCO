//! What a reader does with a table: search, narrow columns, order by several, group with subtotals, hide and pin. The web app does the same in `apps/web/src/lib/arrange.ts`.
use serde_json::Value;
use std::cmp::Ordering;

/// Words by letters, runs of digits by their size: "Phase 9" before "Phase 10".
pub fn by_name(a: &str, b: &str) -> Ordering {
    let (a, b): (Vec<char>, Vec<char>) = (a.to_lowercase().chars().collect(), b.to_lowercase().chars().collect()); let (mut i, mut j) = (0, 0);
    let run = |s: &[char], mut i: usize| { let from = i; while i < s.len() && s[i].is_ascii_digit() { i += 1; } (s[from..i].iter().collect::<String>().trim_start_matches('0').to_string(), i) };
    while i < a.len() && j < b.len() {
        if a[i].is_ascii_digit() && b[j].is_ascii_digit() { let ((x, p), (y, q)) = (run(&a, i), run(&b, j)); let o = x.len().cmp(&y.len()).then_with(|| x.cmp(&y)); if o != Ordering::Equal { return o; } (i, j) = (p, q); }
        else { let o = a[i].cmp(&b[j]); if o != Ordering::Equal { return o; } i += 1; j += 1; }
    }
    (a.len() - i).cmp(&(b.len() - j))
}
fn empty(v: &Value) -> bool { v.is_null() || v == "" }
fn number(v: &Value) -> Option<f64> { v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())) }
fn word(v: &Value) -> String { match v { Value::String(s) => s.clone(), Value::Null => String::new(), v => v.to_string() } }
fn fits(f: &Value, v: &Value, text: &str, numeric: bool) -> bool {
    if let Some(l) = f["any"].as_array().filter(|l| !l.is_empty()) && !l.iter().any(|x| if x.is_null() { empty(v) } else { let x = word(x); !empty(v) && (x == text || x == word(v)) }) { return false; }
    let holds = |k: &str| f[k].as_str().map(|w| w.trim().to_lowercase()).filter(|w| !w.is_empty()).map(|w| text.to_lowercase().contains(&w)); if holds("has") == Some(false) || holds("not") == Some(true) { return false; }
    let (from, to) = (&f["from"], &f["to"]); if empty(from) && empty(to) { return true; }
    if empty(v) { return false; }
    if numeric { let Some(n) = number(v) else { return false }; return number(from).is_none_or(|a| n >= a) && number(to).is_none_or(|z| n <= z); }
    // Periods and days compare as far as both are written: March 2026 lies within 1 March to 31 March.
    let s = word(v); let cut = |x: &Value| { let x = word(x); let n = x.len().min(s.len()); (s.get(..n).unwrap_or(&s).to_string(), x.get(..n).unwrap_or(&x).to_string()) }; (empty(from) || { let (a, b) = cut(from); a >= b }) && (empty(to) || { let (a, b) = cut(to); a <= b })
}
pub struct Part { pub title: Option<String>, pub rows: Vec<usize> }
/// Which rows stay, in which order, in which groups. `val` is a cell as it compares, `say` as it reads.
pub fn arrange(cols: &[(&str, bool)], n: usize, val: &dyn Fn(&str, usize) -> Value, say: &dyn Fn(&str, usize) -> String, t: &Value) -> Vec<Part> {
    let numeric = |k: &str| cols.iter().any(|c| c.0 == k && c.1); let known = |k: &str| cols.iter().any(|c| c.0 == k); let words: Vec<String> = t["q"].as_str().unwrap_or_default().to_lowercase().split_whitespace().map(String::from).collect();
    let mut rows: Vec<usize> = (0..n).filter(|i| {
        (words.is_empty() || { let all = cols.iter().map(|c| say(c.0, *i).to_lowercase()).collect::<Vec<_>>().join("\n"); words.iter().all(|w| all.contains(w)) })
            && t["filters"].as_object().into_iter().flatten().filter(|(k, _)| known(k)).all(|(k, f)| fits(f, &val(k, *i), &say(k, *i), numeric(k)))
    }).collect();
    let sort: Vec<(&str, bool)> = t["sort"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|s| s.strip_prefix('-').map_or((s, false), |k| (k, true))).filter(|s| known(s.0)).collect();
    rows.sort_by(|a, b| { for (k, down) in &sort { let (x, y) = (val(k, *a), val(k, *b)); let o = match (empty(&x), empty(&y)) { (true, true) => Ordering::Equal, (true, _) => return Ordering::Greater, (_, true) => return Ordering::Less, _ => if numeric(k) { number(&x).unwrap_or(0.0).total_cmp(&number(&y).unwrap_or(0.0)) } else { by_name(&word(&x), &word(&y)) } }; let o = if *down { o.reverse() } else { o }; if o != Ordering::Equal { return o; } } Ordering::Equal });
    let Some(g) = t["group"].as_str().filter(|g| known(g)) else { return vec![Part { title: None, rows }] };
    let mut out: Vec<Part> = vec![]; for i in rows { let s = say(g, i); let s = if s.is_empty() { "None".to_string() } else { s }; match out.iter_mut().find(|p| p.title.as_deref() == Some(&s)) { Some(p) => p.rows.push(i), None => out.push(Part { title: Some(s), rows: vec![i] }) } } out
}
/// Whether it leaves rows out, so that totals from elsewhere no longer hold.
pub fn narrows(t: &Value) -> bool { t["q"].as_str().is_some_and(|q| !q.trim().is_empty()) || t["filters"].as_object().is_some_and(|f| f.values().any(|f| f["any"].as_array().is_some_and(|a| !a.is_empty()) || ["has", "not"].iter().any(|k| f[*k].as_str().is_some_and(|w| !w.trim().is_empty())) || !empty(&f["from"]) || !empty(&f["to"]))) }
/// In words, for under a table.
pub fn in_words(t: &Value, name: &dyn Fn(&str) -> Option<String>) -> Vec<String> {
    let mut out = vec![]; if let Some(q) = t["q"].as_str().map(str::trim).filter(|q| !q.is_empty()) { out.push(format!("Rows with “{q}”.")); }
    for (k, f) in t["filters"].as_object().into_iter().flatten() { let Some(n) = name(k) else { continue }; let any: Vec<String> = f["any"].as_array().into_iter().flatten().map(|x| if x.is_null() { "None".into() } else { word(x) }).collect(); if !any.is_empty() { out.push(format!("{n}: {}{}.", any.iter().take(6).cloned().collect::<Vec<_>>().join(", "), if any.len() > 6 { format!(" and {} more", any.len() - 6) } else { String::new() })); }
        for (k, how) in [("has", "contains"), ("not", "doesn’t contain")] { if let Some(w) = f[k].as_str().map(str::trim).filter(|w| !w.is_empty()) { out.push(format!("{n} {how} “{w}”.")); } }
        match (empty(&f["from"]), empty(&f["to"])) { (false, false) => out.push(format!("{n}: {} to {}.", word(&f["from"]), word(&f["to"]))), (false, _) => out.push(format!("{n}: from {}.", word(&f["from"]))), (_, false) => out.push(format!("{n}: up to {}.", word(&f["to"]))), _ => {} } }
    out
}
