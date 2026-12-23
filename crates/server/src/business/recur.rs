//! Calendar steps for retainers and recurring documents.
use chrono::{Datelike, Days, Months, NaiveDate};
use serde_json::Value;

/// `n` steps after `anchor`. Always counted from the anchor, so the 31st stays the 31st after passing through February.
pub fn step(anchor: NaiveDate, unit: &str, n: u32) -> Option<NaiveDate> {
    match unit {
        "week" => anchor.checked_add_days(Days::new(7 * n as u64)),
        "month" => anchor.checked_add_months(Months::new(n)),
        "quarter" => anchor.checked_add_months(Months::new(n.checked_mul(3)?)),
        "year" => anchor.checked_add_months(Months::new(n.checked_mul(12)?)),
        _ => None,
    }
}

/// Next occurrence strictly after `d`. `{"freq":"daily|weekly|monthly|yearly","interval":1,"weekday":1..7,"day":1..31}`
pub fn next_date(rule: &Value, d: NaiveDate) -> Result<NaiveDate, String> {
    let int = |k: &str, lo: u64, hi: u64| match rule.get(k) { None | Some(Value::Null) => Ok(None), Some(v) => v.as_u64().filter(|n| (lo..=hi).contains(n)).map(Some).ok_or_else(|| format!("`{k}` must be a whole number from {lo} to {hi}")) };
    let n = int("interval", 1, 366)?.unwrap_or(1);
    let (weekday, day) = (int("weekday", 1, 7)?, int("day", 1, 31)?);
    let months = |m: u32| {
        let first = d.with_day(1)?.checked_add_months(Months::new(m))?;
        let last = first.checked_add_months(Months::new(1))?.pred_opt()?.day();
        first.with_day((day.unwrap_or(d.day() as u64) as u32).min(last))
    };
    match rule.get("freq").and_then(Value::as_str) {
        Some("daily") => d.checked_add_days(Days::new(n)),
        Some("weekly") => {
            let monday = d.checked_sub_days(Days::new(d.weekday().num_days_from_monday() as u64)).ok_or("date out of range")?;
            let wd = weekday.unwrap_or(d.weekday().number_from_monday() as u64) - 1;
            monday.checked_add_days(Days::new(wd)).filter(|x| *x > d).or_else(|| monday.checked_add_days(Days::new(7 * n + wd)))
        }
        // An earlier day this month still counts, e.g. a rule for the 15th created on the 3rd.
        Some("monthly") => months(0).filter(|x| *x > d).or_else(|| months(n as u32)),
        Some("yearly") => months(12 * n as u32),
        _ => return Err("`freq` must be daily, weekly, monthly or yearly".into()),
    }.ok_or_else(|| "date out of range".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn d(s: &str) -> NaiveDate { s.parse().unwrap() }
    #[test]
    fn month_ends_do_not_drift() {
        assert_eq!(step(d("2026-01-31"), "month", 1), Some(d("2026-02-28"))); assert_eq!(step(d("2026-01-31"), "month", 2), Some(d("2026-03-31")));
        let r = json!({"freq": "monthly", "day": 31});
        assert_eq!(next_date(&r, d("2026-01-31")).unwrap(), d("2026-02-28")); assert_eq!(next_date(&r, d("2026-02-28")).unwrap(), d("2026-03-31"));
    }
    #[test]
    fn steps() {
        assert_eq!(next_date(&json!({"freq": "daily", "interval": 3}), d("2026-12-30")).unwrap(), d("2027-01-02"));
        assert_eq!(next_date(&json!({"freq": "weekly", "weekday": 5}), d("2026-12-23")).unwrap(), d("2026-12-25"));
        assert_eq!(next_date(&json!({"freq": "weekly", "interval": 2, "weekday": 5}), d("2026-12-25")).unwrap(), d("2027-01-08"));
        assert_eq!(next_date(&json!({"freq": "monthly", "day": 15}), d("2026-12-03")).unwrap(), d("2026-12-15"));
        assert_eq!(next_date(&json!({"freq": "yearly"}), d("2028-02-29")).unwrap(), d("2029-02-28"));
        for bad in [json!({}), json!({"freq": "monthly", "interval": 0}), json!({"freq": "monthly", "day": 40}), json!({"freq": "hourly"})] { assert!(next_date(&bad, d("2026-01-01")).is_err()); }
    }
}
