//! Evaluates the filter AST in memory, with the same meaning `sqlfilter` gives it in SQL.
//! Used where a value only exists after computing (formulas, mirrors), for form logic and automations.
use crate::{filter::{Filter, Op}, formula::same, value::{Val, dec, parse_date}};
use chrono::{Datelike, Days, Months, NaiveDate};
use serde_json::Value;

type R<T> = Result<T, String>;

pub fn matches(f: &Filter, get: &dyn Fn(&str) -> Option<Val>, today: NaiveDate) -> R<bool> {
    Ok(match f {
        Filter::All(_) => true,
        Filter::Not { not } => !matches(not, get, today)?,
        Filter::And { and } => { for x in and { if !matches(x, get, today)? { return Ok(false); } } true }
        Filter::Or { or } => { if or.is_empty() { return Ok(true); } for x in or { if matches(x, get, today)? { return Ok(true); } } false }
        Filter::Cond { field, op, value } => cond(&get(field).ok_or_else(|| format!("Unknown filter field `{field}`"))?, *op, value, today)?,
    })
}
/// Field names used anywhere in a filter.
pub fn fields(f: &Filter) -> Vec<&str> { match f { Filter::All(_) => vec![], Filter::Not { not } => fields(not), Filter::And { and: v } | Filter::Or { or: v } => v.iter().flat_map(fields).collect(), Filter::Cond { field, value, .. } => std::iter::once(field.as_str()).chain(crate::filter::other(value)).collect() } }
/// Rewrites every condition, e.g. to turn `me` into an id or a label into an option id.
pub fn map(f: Filter, go: &dyn Fn(String, Op, Value) -> (String, Op, Value)) -> Filter {
    match f { Filter::Not { not } => Filter::Not { not: Box::new(map(*not, go)) }, Filter::And { and } => Filter::And { and: and.into_iter().map(|x| map(x, go)).collect() }, Filter::Or { or } => Filter::Or { or: or.into_iter().map(|x| map(x, go)).collect() }, Filter::Cond { field, op, value } => { let (field, op, value) = go(field, op, value); Filter::Cond { field, op, value } } all => all }
}

fn text(v: &Value) -> String { match v { Value::String(s) => s.clone(), Value::Null => String::new(), o => o.to_string() } }
/// Reads the filter's operand as the type of the field it's compared with.
fn like(v: &Value, field: &Val) -> Val { match field { Val::Num(_) => dec(v).map(Val::Num).unwrap_or(Val::Null), Val::Date(_) | Val::Time(_) => { let s = Val::Str(text(v)); s.as_time().filter(|_| text(v).len() > 10).map(Val::Time).or_else(|| s.as_date().map(Val::Date)).unwrap_or(Val::Null) } Val::Bool(_) => Val::Bool(Val::Str(text(v)).truthy()), _ => Val::Str(text(v)) } }

fn cond(x: &Val, op: Op, v: &Value, today: NaiveDate) -> R<bool> {
    let list = || match v { Value::Array(a) => a.iter().map(text).collect::<Vec<_>>(), Value::Null => vec![], o => vec![text(o)] };
    let ord = |v: &Value| { let y = like(v, x); if x.is_empty() || y.is_empty() { None } else { Some(x.order(&y)) } };
    Ok(match op {
        Op::Empty => x.is_empty(), Op::NotEmpty => !x.is_empty(),
        Op::Ne => !cond(x, Op::Eq, v, today)?, Op::NotIn => !cond(x, Op::In, v, today)?, Op::NotContains => !cond(x, Op::Contains, v, today)?,
        Op::Eq | Op::In | Op::Contains if matches!(x, Val::List(_)) => { let Val::List(l) = x else { return Ok(false) }; list().iter().any(|a| l.contains(a)) }
        Op::Eq if v.is_null() => x.is_empty(),
        Op::Eq => !x.is_empty() && match x { Val::Str(s) => *s == text(v), _ => same(x, &like(v, x)) },
        Op::In => list().iter().any(|a| match x { Val::Num(n) => crate::value::parse_num(a) == Some(*n), _ => x.text() == *a }),
        Op::Contains => x.text().to_lowercase().contains(&text(v).to_lowercase()), Op::StartsWith => x.text().to_lowercase().starts_with(&text(v).to_lowercase()),
        Op::Gt => ord(v).is_some_and(|o| o.is_gt()), Op::Gte => ord(v).is_some_and(|o| o.is_ge()), Op::Lt => ord(v).is_some_and(|o| o.is_lt()), Op::Lte => ord(v).is_some_and(|o| o.is_le()),
        Op::Between => { let a = v.as_array().filter(|a| a.len() == 2).ok_or("`between` needs [from, to]")?; ord(&a[0]).is_some_and(|o| o.is_ge()) && ord(&a[1]).is_some_and(|o| o.is_le()) }
        Op::Within => { let (from, to) = range(v, today)?; x.as_date().is_some_and(|d| from.is_none_or(|f| d >= f) && to.is_none_or(|t| d <= t)) }
    })
}

/// Inclusive bounds of a named or relative period.
pub fn range(v: &Value, today: NaiveDate) -> R<(Option<NaiveDate>, Option<NaiveDate>)> {
    let day = |n: i64| if n >= 0 { today + Days::new(n as u64) } else { today - Days::new(n.unsigned_abs()) };
    let week = |n: i64| { let s = day(n * 7 - today.weekday().num_days_from_monday() as i64); (Some(s), Some(s + Days::new(6))) };
    let month = |n: i32| { let first = today - Days::new(today.day0() as u64); let s = if n >= 0 { first + Months::new(n as u32) } else { first - Months::new(n.unsigned_abs()) }; (Some(s), Some(s + Months::new(1) - Days::new(1))) };
    Ok(match v {
        Value::String(s) => match s.as_str() {
            "today" => (Some(today), Some(today)), "tomorrow" => (Some(day(1)), Some(day(1))), "yesterday" => (Some(day(-1)), Some(day(-1))), "overdue" => (None, Some(day(-1))),
            "this_week" => week(0), "next_week" => week(1), "last_week" => week(-1), "this_month" => month(0), "next_month" => month(1), "last_month" => month(-1),
            "this_year" => (NaiveDate::from_ymd_opt(today.year(), 1, 1), NaiveDate::from_ymd_opt(today.year(), 12, 31)),
            o => return Err(format!("Unknown date range `{o}`")),
        },
        Value::Object(m) => { let n = |k: &str| m.get(k).and_then(Value::as_i64).filter(|n| (0..=3660).contains(n)); if let Some(n) = n("next_days") { (Some(today), Some(day(n))) } else if let Some(n) = n("last_days") { (Some(day(-n)), Some(today)) } else { return Err("Date range needs next_days or last_days".into()) } }
        _ => return Err("Unknown date range".into()),
    })
}
/// `@+3`, `@-1`, `@0` → a date relative to today; anything else is parsed as a plain date.
pub fn relative_date(s: &str, today: NaiveDate) -> Option<NaiveDate> { match s.strip_prefix('@') { Some(n) => { let n: i64 = n.trim_start_matches('+').parse().ok().filter(|n: &i64| n.abs() < 4000)?; Some(if n >= 0 { today + Days::new(n as u64) } else { today - Days::new(n.unsigned_abs()) }) } None => parse_date(s) } }

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn m(f: Value) -> bool {
        let today = NaiveDate::from_ymd_opt(2026, 1, 31).unwrap();
        matches(&Filter::parse(&f).unwrap(), &|k| Some(match k { "n" => Val::Num("12.5".parse().unwrap()), "s" => Val::Str("Hello".into()), "none" => Val::Null, "d" => Val::Date(NaiveDate::from_ymd_opt(2026, 2, 3).unwrap()), "l" => Val::List(vec!["a".into(), "b".into()]), "b" => Val::Bool(false), _ => return None }), today).unwrap()
    }
    #[test]
    fn agrees_with_sql_semantics() {
        for (f, want) in [(json!({}), true), (json!({"field":"n","op":"gt","value":12}), true), (json!({"field":"n","op":"eq","value":"12.50"}), true), (json!({"field":"n","op":"between","value":[1,12]}), false), (json!({"field":"n","op":"in","value":[12.5]}), true),
            (json!({"field":"s","op":"contains","value":"ELL"}), true), (json!({"field":"s","op":"eq","value":"hello"}), false), (json!({"field":"none","op":"ne","value":"x"}), true), (json!({"field":"none","op":"eq","value":"x"}), false), (json!({"field":"none","op":"lt","value":5}), false), (json!({"field":"none","op":"empty"}), true),
            (json!({"field":"l","op":"in","value":["b","z"]}), true), (json!({"field":"l","op":"not_contains","value":"b"}), false), (json!({"field":"b","op":"eq","value":false}), true), (json!({"field":"b","op":"eq","value":true}), false),
            (json!({"field":"d","op":"within","value":"next_month"}), true), (json!({"field":"d","op":"within","value":"next_week"}), true), (json!({"field":"d","op":"within","value":"overdue"}), false), (json!({"field":"d","op":"within","value":{"next_days":2}}), false), (json!({"field":"d","op":"gte","value":"2026-02-03"}), true),
            (json!({"or":[{"field":"n","op":"lt","value":1},{"not":{"field":"s","op":"empty"}}]}), true)] { assert_eq!(m(f.clone()), want, "{f}"); }
    }
    #[test]
    fn unknown_fields_are_errors() { assert!(matches(&Filter::parse(&json!({"field":"zz","op":"empty"})).unwrap(), &|_| None, NaiveDate::default()).is_err()); assert!(range(&json!("someday"), NaiveDate::default()).is_err()); }
}
