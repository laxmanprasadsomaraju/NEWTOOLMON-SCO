//! The typed value every cell reduces to. Formulas, in-memory filters, sorting and aggregates all
//! speak `Val`, so a comparison means the same thing wherever it is made.
use chrono::{NaiveDate, NaiveDateTime};
use rust_decimal::Decimal;
use serde_json::Value;
use std::cmp::Ordering;

#[derive(Debug, Clone, PartialEq)]
pub enum Val { Null, Bool(bool), Num(Decimal), Str(String), Date(NaiveDate), Time(NaiveDateTime), List(Vec<String>) }

/// JSON number → Decimal through its shortest text form, so `12.1` stays 12.1.
pub fn dec(v: &Value) -> Option<Decimal> {
    match v { Value::Number(n) => { let s = n.to_string(); s.parse().ok().or_else(|| Decimal::from_scientific(&s).ok()) } Value::String(s) => parse_num(s), _ => None }
}
pub fn parse_num(s: &str) -> Option<Decimal> { let s = s.trim().replace([',', ' ', '\u{a0}'], ""); if s.is_empty() || s.len() > 40 { return None; } s.parse().ok() }
/// Decimal → JSON number without trailing zeros.
pub fn num(d: Decimal) -> Value { serde_json::from_str(&d.normalize().to_string()).unwrap_or(Value::Null) }
pub fn parse_date(s: &str) -> Option<NaiveDate> { NaiveDate::parse_from_str(s.get(..10)?, "%Y-%m-%d").ok().filter(|d| (1..=9999).contains(&chrono::Datelike::year(d))) }
pub fn parse_time(s: &str) -> Option<NaiveDateTime> {
    if s.len() < 16 { return None; }
    chrono::DateTime::parse_from_rfc3339(s).map(|d| d.naive_utc()).ok().or_else(|| ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%dT%H:%M", "%Y-%m-%d %H:%M"].iter().find_map(|f| NaiveDateTime::parse_from_str(s, f).ok()))
}

impl Val {
    pub fn is_empty(&self) -> bool { match self { Val::Null => true, Val::Str(s) => s.is_empty(), Val::List(l) => l.is_empty(), _ => false } }
    pub fn text(&self) -> String {
        match self {
            Val::Null => String::new(), Val::Bool(b) => if *b { "true" } else { "false" }.into(), Val::Num(d) => d.normalize().to_string(),
            Val::Str(s) => s.clone(), Val::Date(d) => d.to_string(), Val::Time(t) => t.format("%Y-%m-%d %H:%M").to_string(), Val::List(l) => l.join(", "),
        }
    }
    pub fn as_num(&self) -> Option<Decimal> { match self { Val::Num(d) => Some(*d), Val::Bool(b) => Some(Decimal::from(*b as i64)), Val::Str(s) => parse_num(s), _ => None } }
    pub fn as_date(&self) -> Option<NaiveDate> { match self { Val::Date(d) => Some(*d), Val::Time(t) => Some(t.date()), Val::Str(s) => parse_date(s.trim()), _ => None } }
    pub fn as_time(&self) -> Option<NaiveDateTime> { match self { Val::Time(t) => Some(*t), Val::Str(s) if parse_time(s).is_some() => parse_time(s), v => v.as_date().and_then(|d| d.and_hms_opt(0, 0, 0)) } }
    pub fn truthy(&self) -> bool { match self { Val::Null => false, Val::Bool(b) => *b, Val::Num(d) => !d.is_zero(), Val::Str(s) => !s.is_empty() && !s.eq_ignore_ascii_case("false"), Val::List(l) => !l.is_empty(), _ => true } }
    pub fn json(&self) -> Value {
        match self { Val::Null => Value::Null, Val::Bool(b) => Value::Bool(*b), Val::Num(d) => num(*d), Val::Time(t) => t.format("%Y-%m-%dT%H:%M:%SZ").to_string().into(), Val::List(l) => l.clone().into(), v => v.text().into() }
    }
    /// Total order for sorting. Empty values are handled by the caller, which always puts them last.
    pub fn order(&self, o: &Val) -> Ordering {
        if let (Val::Num(a), Val::Num(b)) = (self, o) { return a.cmp(b); }
        if let (Val::Date(_) | Val::Time(_), Val::Date(_) | Val::Time(_)) = (self, o) { return self.as_time().cmp(&o.as_time()); }
        if let (Val::Bool(a), Val::Bool(b)) = (self, o) { return a.cmp(b); }
        self.text().to_lowercase().cmp(&o.text().to_lowercase())
    }
}

/// Aggregates shared by footers, mirrors and rollups. Empty values never count towards an average.
pub fn aggregate(agg: &str, vals: &[Val]) -> Option<Val> {
    let live: Vec<&Val> = vals.iter().filter(|v| !v.is_empty()).collect();
    let nums = || live.iter().filter_map(|v| v.as_num()).collect::<Vec<Decimal>>();
    let sum = |n: &[Decimal]| n.iter().try_fold(Decimal::ZERO, |a, b| a.checked_add(*b));
    match agg {
        "count" => Some(Val::Num(live.len().into())),
        "count_unique" => { let mut s: Vec<String> = live.iter().flat_map(|v| match v { Val::List(l) => l.clone(), v => vec![v.text()] }).collect(); s.sort(); s.dedup(); Some(Val::Num(s.len().into())) }
        "sum" => sum(&nums()).map(Val::Num),
        "avg" => { let n = nums(); if n.is_empty() { return Some(Val::Null); } sum(&n)?.checked_div(n.len().into()).map(|d| Val::Num(d.round_dp(6))) }
        "median" => { let mut n = nums(); if n.is_empty() { return Some(Val::Null); } n.sort(); let m = n.len() / 2; Some(Val::Num(if n.len() % 2 == 1 { n[m] } else { n[m - 1].checked_add(n[m])?.checked_div(Decimal::TWO)? })) }
        "min" => Some(live.iter().min_by(|a, b| a.order(b)).map(|v| (*v).clone()).unwrap_or(Val::Null)),
        "max" => Some(live.iter().max_by(|a, b| a.order(b)).map(|v| (*v).clone()).unwrap_or(Val::Null)),
        _ => None,
    }
}
pub const AGGS: &[&str] = &["list", "sum", "avg", "min", "max", "median", "count", "count_unique", "percent_done"];

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn decimals_survive_json() {
        assert_eq!(num(dec(&json!(0.1)).unwrap() + dec(&json!(0.2)).unwrap()), json!(0.3));
        assert_eq!(dec(&json!(1e-7)).unwrap().to_string(), "0.0000001");
        assert_eq!(num(Decimal::from(5)), json!(5));
        assert_eq!(dec(&json!("1,234.50")).unwrap().normalize().to_string(), "1234.5");
        assert!(dec(&json!(1e300)).is_none());
    }
    #[test]
    fn aggregates_skip_blanks() {
        let v = [Val::Num(1.into()), Val::Null, Val::Num(2.into()), Val::Num(6.into())];
        assert_eq!(aggregate("avg", &v), Some(Val::Num(3.into()))); assert_eq!(aggregate("median", &v), Some(Val::Num(2.into())));
        assert_eq!(aggregate("count", &v), Some(Val::Num(3.into()))); assert_eq!(aggregate("max", &v), Some(Val::Num(6.into())));
        assert_eq!(aggregate("avg", &[]), Some(Val::Null)); assert_eq!(aggregate("nope", &v), None);
        assert_eq!(aggregate("sum", &[Val::Num(Decimal::MAX), Val::Num(Decimal::MAX)]), None);
    }
    #[test]
    fn dates_reject_junk_without_panicking() { for s in ["", "2026", "2026-13-01", "ééééééééé", "2026-02-30"] { assert!(parse_date(s).is_none(), "{s}"); } assert!(parse_date("2026-02-28T10:00").is_some()); }
}
