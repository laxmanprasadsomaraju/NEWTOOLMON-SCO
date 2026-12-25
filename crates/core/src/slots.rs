//! Free time: what is left of people's working hours once everything that is on is taken out.
use chrono::{DateTime, TimeDelta, Utc};

pub type Span = (DateTime<Utc>, DateTime<Utc>);

/// Puts spans in order and joins those that touch.
pub fn merged(mut l: Vec<Span>) -> Vec<Span> {
    l.retain(|s| s.1 > s.0); l.sort(); let mut out: Vec<Span> = vec![];
    for s in l { match out.last_mut() { Some(o) if s.0 <= o.1 => o.1 = o.1.max(s.1), _ => out.push(s) } }
    out
}
/// The parts two lists share.
pub fn both(a: &[Span], b: &[Span]) -> Vec<Span> {
    let (mut i, mut j, mut out) = (0, 0, vec![]);
    while i < a.len() && j < b.len() {
        let (s, e) = (a[i].0.max(b[j].0), a[i].1.min(b[j].1)); if e > s { out.push((s, e)); }
        if a[i].1 < b[j].1 { i += 1 } else { j += 1 }
    }
    out
}
/// `open` without `busy`. Both in order, without overlaps.
pub fn without(open: &[Span], busy: &[Span]) -> Vec<Span> {
    let mut out = vec![];
    for &(a, z) in open {
        let mut from = a;
        for &(s, e) in busy.iter().filter(|b| b.1 > a && b.0 < z) { if s > from { out.push((from, s)); } from = from.max(e); }
        if from < z { out.push((from, z)); }
    }
    out
}
/// Starting times every `step` minutes, on the full steps of the hour, where `minutes` fit. Starts before `after` are left out.
pub fn starts(free: &[Span], minutes: i64, step: i64, after: DateTime<Utc>) -> Vec<DateTime<Utc>> {
    let mut out = vec![]; let (len, step) = (TimeDelta::minutes(minutes.max(1)), step.max(1) * 60);
    for &(a, z) in free {
        let from = a.max(after).timestamp(); let Some(mut t) = DateTime::from_timestamp(from.div_euclid(step) * step + if from.rem_euclid(step) > 0 { step } else { 0 }, 0) else { continue };
        if t < a.max(after) { t += TimeDelta::seconds(step); }
        while t + len <= z { out.push(t); t += TimeDelta::seconds(step); }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn t(h: u32, m: u32) -> DateTime<Utc> { chrono::NaiveDate::from_ymd_opt(2026, 3, 2).unwrap().and_hms_opt(h, m, 0).unwrap().and_utc() }
    #[test]
    fn what_is_left_of_two_days() {
        let (ann, ben) = (vec![(t(9, 0), t(17, 0))], vec![(t(8, 0), t(12, 0)), (t(13, 0), t(16, 0))]); let open = both(&ann, &ben); assert_eq!(open, [(t(9, 0), t(12, 0)), (t(13, 0), t(16, 0))]);
        let busy = merged(vec![(t(10, 30), t(11, 0)), (t(9, 0), t(9, 30)), (t(10, 45), t(11, 15)), (t(15, 0), t(18, 0)), (t(14, 0), t(14, 0))]); assert_eq!(busy.len(), 3);
        let free = without(&open, &busy); assert_eq!(free, [(t(9, 30), t(10, 30)), (t(11, 15), t(12, 0)), (t(13, 0), t(15, 0))]);
        assert_eq!(starts(&free, 60, 30, t(0, 0)), [t(9, 30), t(13, 0), t(13, 30), t(14, 0)]);
        // 11:15 to 12:00 has room for half an hour from the next half hour on, and nothing starts too soon.
        assert_eq!(starts(&free, 30, 30, t(11, 20)), [t(11, 30), t(13, 0), t(13, 30), t(14, 0), t(14, 30)]); assert!(starts(&free, 180, 15, t(0, 0)).is_empty());
    }
    #[test]
    fn busy_all_day_leaves_nothing() { assert!(without(&[(t(9, 0), t(17, 0))], &[(t(0, 0), t(23, 59))]).is_empty()); assert_eq!(without(&[(t(9, 0), t(17, 0))], &[]), [(t(9, 0), t(17, 0))]); }
}
