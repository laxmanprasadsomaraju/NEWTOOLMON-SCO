//! Evaluates the filter AST against one item or record in memory, with the same meaning the SQL compiler gives it.
use crate::filter::{Filter, Op, other};
use chrono::{DateTime, Datelike, Days, Months, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde_json::Value;
use std::cmp::Ordering;

/// Reads a filterable field from item JSON: a column key, or a built-in like `name` or `group_id`.
pub fn item_field(item: &Value, name: &str) -> Value {
    for part in ["cells", "computed", "custom"] {
        if let Some(v) = item.get(part).and_then(|c| c.get(name.strip_prefix("custom.").unwrap_or(name))) { return v.clone(); }
    }
    if matches!(name, "cells" | "computed" | "custom") { return Value::Null; }
    item.get(name).cloned().unwrap_or(Value::Null)
}

#[derive(Debug, PartialEq)]
enum Val { Nil, One(String), Many(Vec<String>) }

fn scalar(v: &Value) -> Option<String> {
    match v {
        Value::Null => None, Value::String(s) => Some(s.clone()), Value::Bool(b) => Some(b.to_string()), Value::Number(n) => Some(n.to_string()),
        Value::Object(m) => ["id", "date", "start", "url", "email", "phone", "address", "text"].iter().find_map(|k| m.get(*k).and_then(scalar)),
        Value::Array(_) => None,
    }.filter(|s| !s.is_empty())
}
fn norm(v: &Value) -> Val {
    match v { Value::Array(a) if a.is_empty() => Val::Nil, Value::Array(a) => Val::Many(a.iter().filter_map(scalar).collect()), o => scalar(o).map_or(Val::Nil, Val::One) }
}

fn day(s: &str) -> Option<NaiveDate> { s.parse().ok().or_else(|| DateTime::parse_from_rfc3339(s).ok().map(|d| d.with_timezone(&Utc).date_naive())) }
fn moment(s: &str) -> Option<DateTime<Utc>> { DateTime::parse_from_rfc3339(s).ok().map(|d| d.with_timezone(&Utc)).or_else(|| s.parse::<NaiveDate>().ok()?.and_hms_opt(0, 0, 0).map(|d| d.and_utc())) }
fn cmp(a: &str, b: &str) -> Ordering {
    if let (Ok(x), Ok(y)) = (a.parse::<Decimal>(), b.parse::<Decimal>()) { return x.cmp(&y); }
    if let (Some(x), Some(y)) = (moment(a), moment(b)) { return x.cmp(&y); }
    a.cmp(b)
}

/// `get` supplies field values; missing ones are `Null`. `today` is the organisation's local date.
pub fn matches(f: &Filter, get: &dyn Fn(&str) -> Value, today: NaiveDate) -> Result<bool, String> {
    Ok(match f {
        Filter::All(_) => true,
        Filter::Not { not } => !matches(not, get, today)?,
        Filter::And { and } => { for x in and { if !matches(x, get, today)? { return Ok(false); } } true }
        Filter::Or { or } => { if or.is_empty() { return Ok(true); } for x in or { if matches(x, get, today)? { return Ok(true); } } false }
        Filter::Cond { field, op, value } => match other(value) { Some(o) => { let o = get(o); norm(&o) != Val::Nil && cond(&get(field), *op, &o, today)? || norm(&o) == Val::Nil && *op == Op::Ne } None => cond(&get(field), *op, value, today)? },
    })
}

fn cond(raw: &Value, op: Op, want: &Value, today: NaiveDate) -> Result<bool, String> {
    let have = norm(raw);
    let list = || match norm(want) { Val::Nil => vec![], Val::One(s) => vec![s], Val::Many(v) => v };
    let one = || match norm(want) { Val::One(s) => s, _ => String::new() };
    Ok(match op {
        Op::Empty => have == Val::Nil,
        Op::NotEmpty => have != Val::Nil,
        Op::Ne => !cond(raw, Op::Eq, want, today)?,
        Op::NotIn => !cond(raw, Op::In, want, today)?,
        Op::NotContains => !cond(raw, Op::Contains, want, today)?,
        // An unticked checkbox is stored as nothing at all.
        Op::Eq if want == &Value::Bool(false) => have == Val::Nil || have == Val::One("false".into()),
        Op::Eq if want.is_null() => have == Val::Nil,
        Op::Eq | Op::In | Op::Contains if matches!(have, Val::Many(_)) => { let Val::Many(h) = have else { return Ok(false) }; list().iter().any(|w| h.contains(w)) }
        Op::Eq => matches!(&have, Val::One(h) if cmp(h, &one()) == Ordering::Equal),
        Op::In => matches!(&have, Val::One(h) if list().iter().any(|w| cmp(h, w) == Ordering::Equal)),
        Op::Contains => matches!(&have, Val::One(h) if h.to_lowercase().contains(&one().to_lowercase())),
        Op::StartsWith => matches!(&have, Val::One(h) if h.to_lowercase().starts_with(&one().to_lowercase())),
        Op::Gt | Op::Gte | Op::Lt | Op::Lte => {
            let Val::One(h) = &have else { return Ok(false) };
            let w = one(); if w.is_empty() { return Ok(false); }
            let o = cmp(h, &w);
            match op { Op::Gt => o.is_gt(), Op::Gte => o.is_ge(), Op::Lt => o.is_lt(), _ => o.is_le() }
        }
        Op::Between => {
            let w = want.as_array().filter(|a| a.len() == 2).ok_or("`between` needs [from, to]")?;
            cond(raw, Op::Gte, &w[0], today)? && cond(raw, Op::Lte, &w[1], today)?
        }
        Op::Within => {
            let (from, to) = range(want, today)?;
            matches!(&have, Val::One(h) if day(h).is_some_and(|d| from.is_none_or(|f| d >= f) && d < to))
        }
    })
}

/// Half-open `[from, to)` for a relative range.
fn range(v: &Value, today: NaiveDate) -> Result<(Option<NaiveDate>, NaiveDate), String> {
    let err = || "date out of range".to_string();
    let add = |d: NaiveDate, n: i64| if n >= 0 { d.checked_add_days(Days::new(n as u64)) } else { d.checked_sub_days(Days::new(n.unsigned_abs())) }.ok_or_else(err);
    let monday = add(today, -i64::from(today.weekday().num_days_from_monday()))?;
    let first = today.with_day(1).ok_or_else(err)?;
    let month = |n: i32| if n >= 0 { first.checked_add_months(Months::new(n as u32)) } else { first.checked_sub_months(Months::new(n.unsigned_abs())) }.ok_or_else(err);
    let (a, b) = match v {
        Value::String(s) => match s.as_str() {
            "today" => (today, add(today, 1)?), "tomorrow" => (add(today, 1)?, add(today, 2)?), "yesterday" => (add(today, -1)?, today),
            "overdue" => return Ok((None, today)),
            "this_week" => (monday, add(monday, 7)?), "next_week" => (add(monday, 7)?, add(monday, 14)?), "last_week" => (add(monday, -7)?, monday),
            "this_month" => (first, month(1)?), "next_month" => (month(1)?, month(2)?), "last_month" => (month(-1)?, first),
            "this_year" => { let j = first.with_month(1).ok_or_else(err)?; (j, j.checked_add_months(Months::new(12)).ok_or_else(err)?) }
            "last_year" | "next_year" => { let j = first.with_month(1).and_then(|j| j.with_year(j.year() + if s == "last_year" { -1 } else { 1 })).ok_or_else(err)?; (j, j.checked_add_months(Months::new(12)).ok_or_else(err)?) }
            "this_quarter" | "last_quarter" | "next_quarter" => { let q = month(-(first.month0() as i32 % 3) + match s.as_str() { "last_quarter" => -3, "next_quarter" => 3, _ => 0 })?; (q, q.checked_add_months(Months::new(3)).ok_or_else(err)?) }
            o => return Err(format!("Unknown date range `{o}`")),
        },
        Value::Object(m) => {
            let n = |k: &str| m.get(k).and_then(Value::as_i64).filter(|n| (0..=3660).contains(n));
            if let Some(n) = n("next_days") { (today, add(today, n + 1)?) } else if let Some(n) = n("last_days") { (add(today, -n)?, add(today, 1)?) } else { return Err("Date range needs next_days or last_days".into()) }
        }
        _ => return Err("Unknown date range".into()),
    };
    Ok((Some(a), b))
}

/// Every field a filter mentions, for checking them when it is saved.
pub fn fields(f: &Filter) -> Vec<&str> {
    match f {
        Filter::All(_) => vec![], Filter::Not { not } => fields(not),
        Filter::And { and: v } | Filter::Or { or: v } => v.iter().flat_map(fields).collect(),
        Filter::Cond { field, value, .. } => std::iter::once(field.as_str()).chain(other(value)).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn m(f: Value) -> bool {
        let item = json!({"name": "Launch plan", "group_id": "g1", "parent_id": null, "created_at": "2026-01-14T10:00:00Z", "cells": {
            "status": "done", "n": 12.5, "due": {"date": "2026-01-15", "time": "09:00"}, "who": [{"id": "u1", "kind": "user"}], "tags": ["a", "b"], "span": {"start": "2026-01-01", "end": "2026-02-01"}, "ok": true }});
        matches(&Filter::parse(&f).unwrap(), &|k| item_field(&item, k), "2026-01-15".parse().unwrap()).unwrap()
    }
    fn c(field: &str, op: &str, value: Value) -> bool { m(json!({"field": field, "op": op, "value": value})) }
    #[test]
    fn operators() {
        assert!(c("status", "eq", json!("done")) && !c("status", "eq", json!("todo")) && c("status", "in", json!(["x", "done"])));
        assert!(c("missing", "ne", json!("x")) && c("missing", "empty", json!(null)) && c("status", "not_empty", json!(null)));
        assert!(c("n", "gt", json!(9)) && c("n", "between", json!([12, 13])) && c("n", "eq", json!("12.50")) && !c("missing", "lt", json!(5)));
        assert!(c("who", "contains", json!("u1")) && c("who", "not_contains", json!("u2")) && c("tags", "in", json!(["b", "z"])));
        assert!(c("name", "contains", json!("LAUNCH")) && c("name", "starts_with", json!("lau")));
        assert!(c("ok", "eq", json!(true)) && c("missing", "eq", json!(false)) && c("parent_id", "empty", json!(null)));
        assert!(c("due", "within", json!("today")) && c("due", "within", json!("this_week")) && !c("due", "within", json!("overdue")) && c("created_at", "within", json!({"last_days": 1})));
        assert!(c("due", "gte", json!("2026-01-15")) && c("created_at", "lt", json!("2026-01-15")) && c("span", "lt", json!("2026-01-02")));
    }
    #[test]
    fn logic() {
        assert!(m(json!({})) && m(json!({"and": []})) && m(json!({"or": []})));
        assert!(m(json!({"or": [{"field": "status", "op": "eq", "value": "x"}, {"not": {"field": "n", "op": "gt", "value": 50}}]})));
        assert!(!m(json!({"and": [{"field": "status", "op": "eq", "value": "done"}, {"field": "n", "op": "gt", "value": 50}]})));
    }
}
