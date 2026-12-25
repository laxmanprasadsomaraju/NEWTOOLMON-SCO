//! What built-in tables and fields mean. The text is in `words.txt`, so it can be read and improved without touching code.
use std::{collections::HashMap, sync::LazyLock};

pub struct TableWords { pub row: &'static str, pub about: &'static str, pub also: Vec<&'static str>, fields: HashMap<&'static str, (&'static str, Vec<&'static str>)> }
static ALL: LazyLock<HashMap<&'static str, TableWords>> = LazyLock::new(|| {
    let mut out: HashMap<&str, TableWords> = HashMap::new(); let mut at = "";
    for l in include_str!("words.txt").lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        if let Some((key, rest)) = l.strip_prefix('[').and_then(|l| l.split_once(']')) {
            let mut p = rest.split('|').map(str::trim); at = key;
            out.insert(key, TableWords { row: p.next().unwrap_or(""), about: p.next().unwrap_or(""), also: p.next().unwrap_or("").split(',').map(str::trim).filter(|s| !s.is_empty()).collect(), fields: HashMap::new() });
        } else if let Some((left, text)) = l.split_once(" = ") {
            let (key, from) = left.split_once(" < ").unwrap_or((left, ""));
            if let Some(t) = out.get_mut(at) { t.fields.insert(key.trim(), (text, from.split_whitespace().collect())); }
        }
    }
    out
});
pub fn table(key: &str) -> Option<&'static TableWords> { ALL.get(key).filter(|_| key != "*") }
/// The meaning of a field and the fields it is worked out from.
pub fn field(table: &str, key: &str) -> Option<(&'static str, &'static [&'static str])> {
    let of = |t: &str| -> Option<&'static (&'static str, Vec<&'static str>)> { ALL.get(t)?.fields.get(key) }; of(table).or_else(|| of("*")).map(|(t, f)| (*t, f.as_slice()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::catalogue::HIDDEN;
    use keystead_core::registry::{self, REGISTRY};
    #[test]
    fn every_built_in_field_has_a_meaning() {
        for r in REGISTRY.iter().filter(|r| !HIDDEN.contains(&r.key)) {
            assert!(table(r.key).is_some_and(|t| !t.row.is_empty() && !t.about.is_empty()), "words.txt has nothing about {}", r.key);
            for f in &r.fields { assert!(field(r.key, f.name).is_some(), "words.txt has nothing about {}.{}", r.key, f.name); }
        }
        for (k, t) in ALL.iter().filter(|(k, _)| !matches!(**k, "*" | "tasks" | "users")) {
            let r = registry::get(k).unwrap_or_else(|| panic!("words.txt: no table {k}"));
            for (f, (_, from)) in &t.fields {
                assert!(r.field(f).is_some(), "words.txt: no field {k}.{f}");
                for s in from { let (t, f) = s.split_once('.').unwrap(); assert!(registry::get(t).is_some_and(|r| r.field(f).is_some()), "words.txt: {k}.. from {s}"); }
            }
        }
    }
}
