//! Calendar repetition. Works on local (naive) time; callers convert to and from the organisation's time zone.
use chrono::{Datelike, Days, Months, NaiveDate, NaiveDateTime, NaiveTime, TimeDelta, Timelike};
use serde_json::Value;

fn interval(v: &Value) -> Result<u32, String> {
    match v.get("interval") { None | Some(Value::Null) => Ok(1), Some(n) => n.as_u64().filter(|n| (1..=999).contains(n)).map(|n| n as u32).ok_or_else(|| "interval must be between 1 and 999".into()) }
}
fn within(v: &Value, key: &str, max: u64) -> Result<Option<u32>, String> {
    match v.get(key) { None | Some(Value::Null) => Ok(None), Some(n) => n.as_u64().filter(|n| (1..=max).contains(n)).map(|n| Some(n as u32)).ok_or_else(|| format!("{key} must be between 1 and {max}")) }
}
/// The given day of `d`'s month shifted by `months`, clamped to the last day of that month.
fn month_day(d: NaiveDate, months: u32, day: u32) -> Option<NaiveDate> {
    let first = d.with_day(1)?.checked_add_months(Months::new(months))?;
    (1..=day).rev().take(4).find_map(|n| first.with_day(n))
}
fn date_after(unit: &str, v: &Value, after: NaiveDate) -> Result<NaiveDate, String> {
    let n = interval(v)?;
    let next = match unit {
        "daily" => after.checked_add_days(Days::new(n.into())),
        "weekly" => match within(v, "weekday", 7)? {
            Some(w) if w != after.weekday().number_from_monday() => after.checked_add_days(Days::new(((w + 7 - after.weekday().number_from_monday()) % 7).into())),
            _ => after.checked_add_days(Days::new(7 * u64::from(n))),
        },
        "monthly" | "yearly" => {
            let day = within(v, "day", 31)?.unwrap_or(after.day());
            match month_day(after, 0, day) { Some(d) if d > after && unit == "monthly" => Some(d), _ => month_day(after, if unit == "yearly" { 12 * n } else { n }, day) }
        }
        _ => return Err("freq must be daily, weekly, monthly or yearly".into()),
    };
    next.ok_or_else(|| "date out of range".into())
}
/// `{"freq":"daily|weekly|monthly|yearly","interval":1,"weekday":1..7,"day":1..31}` → the occurrence following `after`.
pub fn next_date(rrule: &Value, after: NaiveDate) -> Result<NaiveDate, String> { date_after(rrule.get("freq").and_then(Value::as_str).unwrap_or(""), rrule, after) }

pub fn time_of(v: &Value, key: &str, default: (u32, u32)) -> Result<NaiveTime, String> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(NaiveTime::from_hms_opt(default.0, default.1, 0).unwrap_or_default()),
        Some(s) => s.as_str().and_then(|s| NaiveTime::parse_from_str(s, "%H:%M").ok()).ok_or_else(|| format!("{key} must be a time like 09:00")),
    }
}
/// `{"unit":"hour|day|week|month","interval":1,"at":"09:00","weekday":1..7,"day":1..31}` → first moment strictly after `after`.
pub fn next_slot(every: &Value, after: NaiveDateTime) -> Result<NaiveDateTime, String> {
    let at = time_of(every, "at", (9, 0))?;
    let today = after.date().and_time(at);
    let on_slot = after == today;
    let freq = match every.get("unit").and_then(Value::as_str).unwrap_or("") {
        "hour" => {
            let base = after.date().and_hms_opt(after.hour(), if every.get("at").is_some_and(Value::is_string) { at.minute() } else { 0 }, 0).ok_or("bad time")?;
            return Ok(if base > after { base } else { base + TimeDelta::hours(interval(every)?.into()) });
        }
        "day" => "daily", "week" => "weekly", "month" => "monthly",
        _ => return Err("unit must be hour, day, week or month".into()),
    };
    interval(every)?;
    let fits = match freq { "weekly" => within(every, "weekday", 7)?.is_none_or(|w| w == after.weekday().number_from_monday()), "monthly" => within(every, "day", 31)?.map(|d| month_day(after.date(), 0, d)).is_none_or(|d| d == Some(after.date())), _ => true };
    if fits && today > after { return Ok(today); }
    // Before the first slot there is no previous one to space from, so take the very next match.
    let mut rule = every.clone();
    if !on_slot && let Some(m) = rule.as_object_mut() { m.insert("interval".into(), 1.into()); }
    Ok(date_after(freq, &rule, after.date())?.and_time(at))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn d(s: &str) -> NaiveDate { s.parse().unwrap() }
    fn t(s: &str) -> NaiveDateTime { s.parse().unwrap() }
    #[test]
    fn dates() {
        let n = |r: Value, a: &str| next_date(&r, d(a)).unwrap().to_string();
        assert_eq!(n(json!({"freq":"daily","interval":3}), "2026-02-27"), "2026-03-02");
        assert_eq!(n(json!({"freq":"weekly"}), "2026-01-05"), "2026-01-12");
        assert_eq!(n(json!({"freq":"weekly","weekday":5,"interval":2}), "2026-01-05"), "2026-01-09");
        assert_eq!(n(json!({"freq":"weekly","weekday":5,"interval":2}), "2026-01-09"), "2026-01-23");
        assert_eq!(n(json!({"freq":"monthly","day":31}), "2026-01-31"), "2026-02-28");
        assert_eq!(n(json!({"freq":"monthly","day":31}), "2026-02-28"), "2026-03-31");
        assert_eq!(n(json!({"freq":"yearly"}), "2024-02-29"), "2025-02-28");
        assert!(next_date(&json!({"freq":"sometimes"}), d("2026-01-01")).is_err());
        assert!(next_date(&json!({"freq":"daily","interval":0}), d("2026-01-01")).is_err());
    }
    #[test]
    fn slots() {
        let n = |r: Value, a: &str| next_slot(&r, t(a)).unwrap().to_string();
        assert_eq!(n(json!({"unit":"day","at":"09:00"}), "2026-01-05T08:00:00"), "2026-01-05 09:00:00");
        assert_eq!(n(json!({"unit":"day","at":"09:00"}), "2026-01-05T09:00:00"), "2026-01-06 09:00:00");
        assert_eq!(n(json!({"unit":"day","at":"09:00","interval":3}), "2026-01-05T09:00:00"), "2026-01-08 09:00:00");
        assert_eq!(n(json!({"unit":"week","weekday":1,"at":"09:00"}), "2026-01-05T10:00:00"), "2026-01-12 09:00:00");
        assert_eq!(n(json!({"unit":"week","weekday":3}), "2026-01-05T10:00:00"), "2026-01-07 09:00:00");
        assert_eq!(n(json!({"unit":"month","day":31}), "2026-02-10T10:00:00"), "2026-02-28 09:00:00");
        assert_eq!(n(json!({"unit":"hour","interval":2}), "2026-01-05T10:15:00"), "2026-01-05 12:00:00");
        assert!(next_slot(&json!({"unit":"day","at":"9am"}), t("2026-01-05T10:15:00")).is_err());
    }
}
