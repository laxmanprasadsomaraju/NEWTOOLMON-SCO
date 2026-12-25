//! The rules of timesheets: which rule wins, rounding, periods, and what doesn't add up in somebody's time.
use chrono::{DateTime, Datelike, Days, Months, NaiveDate, NaiveTime, TimeDelta, Utc};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)] #[serde(rename_all = "snake_case")] pub enum Need { Project, Item, WorkType, Note, Times }
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)] #[serde(rename_all = "snake_case")] pub enum How { Nearest, Up, Down }
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)] #[serde(rename_all = "snake_case")] pub enum Level { Off, Warn, Block }
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)] #[serde(rename_all = "snake_case")] pub enum Approver { None, Manager, ProjectManager, Both }
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)] #[serde(rename_all = "snake_case")] pub enum Period { Week, Month }
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)] #[serde(rename_all = "snake_case")] pub enum View { Grid, Calendar, List }
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)] #[serde(rename_all = "snake_case")] pub enum Basis { Available, Contracted }
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)] #[serde(rename_all = "snake_case")] pub enum Overtime { Week, Day }
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)] #[serde(rename_all = "snake_case")] pub enum Realization { Invoiced, All }

/// What one organisation, team or project asks for. Whatever is left out is decided further up.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Rules {
    #[serde(skip_serializing_if = "Option::is_none")] pub require: Option<BTreeSet<Need>>,
    /// Minutes that entries are rounded to.
    #[serde(skip_serializing_if = "Option::is_none")] pub round_to: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")] pub round_how: Option<How>,
    #[serde(skip_serializing_if = "Option::is_none")] pub min_minutes: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")] pub max_day_minutes: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")] pub lock_after_days: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")] pub approver: Option<Approver>,
    #[serde(skip_serializing_if = "Option::is_none")] pub conflicts: Option<Level>,
    #[serde(skip_serializing_if = "Option::is_none")] pub gaps: Option<Level>,
    // Only the organisation decides these.
    #[serde(skip_serializing_if = "Option::is_none")] pub period: Option<Period>,
    #[serde(skip_serializing_if = "Option::is_none")] pub views: Option<Vec<View>>,
    #[serde(skip_serializing_if = "Option::is_none")] pub basis: Option<Basis>,
    #[serde(skip_serializing_if = "Option::is_none")] pub overtime: Option<Overtime>,
    #[serde(skip_serializing_if = "Option::is_none")] pub realization: Option<Realization>,
}
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Policy {
    pub require: BTreeSet<Need>, pub round_to: i32, pub round_how: How, pub min_minutes: i32, pub max_day_minutes: Option<i32>, pub lock_after_days: Option<i32>, pub approver: Approver, pub conflicts: Level, pub gaps: Level,
    pub period: Period, pub views: Vec<View>, pub basis: Basis, pub overtime: Overtime, pub realization: Realization,
}
impl Rules {
    pub fn check(&self, whole_org: bool) -> Result<(), (&'static str, &'static str)> {
        let within = |v: Option<i32>, lo: i32, hi: i32| v.is_none_or(|n| n >= lo && n <= hi);
        if !within(self.round_to, 1, 60) || self.round_to.is_some_and(|n| 60 % n != 0) { return Err(("round_to", "Round to a part of an hour: 1, 5, 6, 10, 12, 15, 20, 30 or 60 minutes")); }
        if !within(self.min_minutes, 0, 480) { return Err(("min_minutes", "The shortest entry can be up to 8 hours")); }
        if !within(self.max_day_minutes, 60, 1440) { return Err(("max_day_minutes", "The most for one day is between 1 and 24 hours")); }
        if !within(self.lock_after_days, 0, 366) { return Err(("lock_after_days", "Choose up to 366 days")); }
        if self.views.as_ref().is_some_and(Vec::is_empty) { return Err(("views", "Keep at least one view")); }
        if !whole_org && (self.period.is_some() || self.views.is_some() || self.basis.is_some() || self.overtime.is_some() || self.realization.is_some()) { return Err(("settings", "The period, the views and how figures are worked out are the same for the whole organisation")); }
        Ok(())
    }
}
impl Policy {
    pub fn new(org: &Rules) -> Policy {
        Policy { require: org.require.clone().unwrap_or_default(), round_to: org.round_to.unwrap_or(1), round_how: org.round_how.unwrap_or(How::Nearest), min_minutes: org.min_minutes.unwrap_or(0), max_day_minutes: org.max_day_minutes, lock_after_days: org.lock_after_days, approver: org.approver.unwrap_or(Approver::Manager),
            conflicts: org.conflicts.unwrap_or(Level::Warn), gaps: org.gaps.unwrap_or(Level::Warn), period: org.period.unwrap_or(Period::Week), views: org.views.clone().unwrap_or(vec![View::Grid, View::Calendar, View::List]), basis: org.basis.unwrap_or(Basis::Available), overtime: org.overtime.unwrap_or(Overtime::Week), realization: org.realization.unwrap_or(Realization::Invoiced) }
    }
    /// Adds a team's or project's rules. They can only ask for more, never for less.
    pub fn stricter(mut self, r: &Rules) -> Policy {
        self.require.extend(r.require.iter().flatten().copied());
        if let Some(n) = r.round_to && n > self.round_to { self.round_to = n; if let Some(h) = r.round_how { self.round_how = h; } }
        self.min_minutes = self.min_minutes.max(r.min_minutes.unwrap_or(0));
        let least = |a: Option<i32>, b: Option<i32>| match (a, b) { (Some(a), Some(b)) => Some(a.min(b)), (a, b) => a.or(b) };
        self.max_day_minutes = least(self.max_day_minutes, r.max_day_minutes); self.lock_after_days = least(self.lock_after_days, r.lock_after_days);
        self.approver = match (self.approver, r.approver.unwrap_or(Approver::None)) { (a, b) if a == b => a, (Approver::None, b) => b, (a, Approver::None) => a, _ => Approver::Both };
        self.conflicts = self.conflicts.max(r.conflicts.unwrap_or(Level::Off)); self.gaps = self.gaps.max(r.gaps.unwrap_or(Level::Off));
        self
    }
    pub fn rounded(&self, minutes: i32) -> i32 {
        if minutes <= 0 { return minutes; }
        let n = self.round_to.max(1); let up = |m: i32| (m + n - 1) / n * n;
        let r = match self.round_how { How::Up => up(minutes), How::Down => minutes / n * n, How::Nearest => (2 * minutes + n) / (2 * n) * n };
        // Work that was done never rounds to nothing.
        r.max(self.min_minutes).max(if r == 0 { n } else { 0 })
    }
}
/// First and last day of the sheet `d` is on. `week_start` is an ISO weekday; 0 also means Sunday.
pub fn period_of(d: NaiveDate, period: Period, week_start: i32) -> (NaiveDate, NaiveDate) {
    match period {
        Period::Week => { let a = d - Days::new((d.weekday().number_from_monday() as i32 - week_start).rem_euclid(7) as u64); (a, a + Days::new(6)) }
        Period::Month => { let a = d.with_day(1).unwrap_or(d); (a, a + Months::new(1) - Days::new(1)) }
    }
}
/// Cuts a stretch of time at each midnight where the person is.
pub fn by_day(from: DateTime<Utc>, to: DateTime<Utc>, tz: Tz) -> Vec<(NaiveDate, DateTime<Utc>, DateTime<Utc>)> {
    let (mut out, mut at) = (vec![], from);
    loop {
        let day = at.with_timezone(&tz).date_naive(); let Some(next) = day.succ_opt() else { break };
        let midnight = crate::ical::local(tz, next.and_time(NaiveTime::MIN));
        if midnight >= to || midnight <= at || out.len() > 60 { out.push((day, at, to)); break; }
        out.push((day, at, midnight)); at = midnight;
    }
    out
}

// ───────────── what doesn't add up ─────────────
#[derive(Debug, Clone, Default)] pub struct Entry { pub id: String, pub title: String, pub date: NaiveDate, pub start: Option<DateTime<Utc>>, pub end: Option<DateTime<Utc>>, pub minutes: i32, pub project: Option<String>, pub item: bool, pub work_type: bool, pub note: bool, pub origin: Option<String> }
/// A meeting somebody accepted: from the calendar, logged or not.
#[derive(Debug, Clone)] pub struct Meeting { pub origin: String, pub title: String, pub date: NaiveDate, pub start: DateTime<Utc>, pub end: DateTime<Utc>, pub logged: bool }
/// One day of a person: hours agreed and hours expected after holidays, blocked time and time off.
#[derive(Debug, Clone, Default)] pub struct Day { pub date: NaiveDate, pub contract: f64, pub expected: f64, pub holiday: Option<String>, pub off: bool, pub blocked: Option<String> }

/// The list somebody settles before they submit. `key` changes when what it is about changes, so an old answer never covers something new.
pub fn issues(entries: &[Entry], meetings: &[Meeting], days: &[Day], org: &Policy, of: &dyn Fn(Option<&str>) -> Policy, today: NaiveDate) -> Vec<Value> {
    let mut out: Vec<(NaiveDate, Value)> = vec![];
    let level = |l: Level| if l == Level::Block { "block" } else { "warn" };
    let entry = |e: &Entry| json!({"entry_id": e.id, "title": e.title, "minutes": e.minutes, "start": e.start, "end": e.end, "origin": e.origin, "project_id": e.project});
    let mut add = |date: NaiveDate, kind: &str, key: String, l: Level, message: String, about: Vec<Value>, options: &[&str]| out.push((date, json!({"key": format!("{kind}:{key}"), "kind": kind, "date": date, "level": level(l), "message": message, "about": about, "options": options})));

    let mut timed: Vec<&Entry> = entries.iter().filter(|e| matches!((e.start, e.end), (Some(a), Some(b)) if b > a)).collect(); timed.sort_by_key(|e| (e.start, e.end, e.id.clone()));
    if org.conflicts != Level::Off {
        for (i, a) in timed.iter().enumerate() { for b in &timed[i + 1..] {
            if b.start >= a.end { break; }
            let shared = (a.end.min(b.end).unwrap_or_default() - b.start.unwrap_or_default()).num_minutes(); if shared < 1 { continue; }
            let l = org.conflicts.max(of(a.project.as_deref()).conflicts).max(of(b.project.as_deref()).conflicts); let (x, y) = if a.id < b.id { (a, b) } else { (b, a) };
            add(a.date, "overlap", format!("{}:{}:{shared}", x.id, y.id), l, format!("“{}” and “{}” are at the same time for {}", a.title, b.title, hours(shared)), vec![entry(a), entry(b)], &["keep_one", "shorten", "split", "both_real"]);
        } }
        let mut m: Vec<&Meeting> = meetings.iter().collect(); m.sort_by_key(|x| (x.start, x.end, x.origin.clone()));
        for (i, a) in m.iter().enumerate() { for b in &m[i + 1..] {
            if b.start >= a.end { break; }
            if a.logged && b.logged { continue; }
            let shared = (a.end.min(b.end) - b.start).num_minutes(); if shared < 1 { continue; }
            let (x, y) = if a.origin < b.origin { (a, b) } else { (b, a) }; let one = |m: &Meeting| json!({"origin": m.origin, "title": m.title, "start": m.start, "end": m.end, "logged": m.logged});
            add(a.date, "meetings", format!("{}|{}|{shared}", x.origin, y.origin), org.conflicts, format!("You accepted “{}” and “{}” for the same time. Which one were you in?", a.title, b.title), vec![one(a), one(b)], &["keep_one", "both_real"]);
        } }
    }
    let mut per: BTreeMap<NaiveDate, Vec<&Entry>> = BTreeMap::new(); for e in entries { per.entry(e.date).or_default().push(e); }
    for (d, es) in &per {
        let sum: i32 = es.iter().map(|e| e.minutes).sum(); let day = days.iter().find(|x| x.date == *d); let about = || es.iter().map(|e| entry(e)).collect::<Vec<_>>();
        let most = es.iter().filter_map(|e| of(e.project.as_deref()).max_day_minutes).chain(org.max_day_minutes).min();
        if sum > 1440 { add(*d, "too_long", format!("{d}:{sum}"), Level::Block, format!("{} on one day. A day has 24.", hours(sum.into())), about(), &["shorten"]); }
        else if let Some(max) = most.filter(|m| sum > *m) { add(*d, "too_long", format!("{d}:{sum}"), org.conflicts.max(Level::Warn), format!("{} on one day. The most is {}.", hours(sum.into()), hours(max.into())), about(), &["shorten", "both_real"]); }
        else if most.is_none() && sum > 720 && org.conflicts != Level::Off { add(*d, "too_long", format!("{d}:{sum}"), org.conflicts, format!("{} on one day", hours(sum.into())), about(), &["shorten", "both_real"]); }
        if let Some(x) = day && org.conflicts != Level::Off && x.contract > 0.0 && x.expected <= 0.0 {
            let why = if x.off { "a day off".to_string() } else if let Some(h) = &x.holiday { format!("a holiday ({h})") } else { format!("blocked ({})", x.blocked.as_deref().unwrap_or("company day")) };
            add(*d, "day_off", format!("{d}:{sum}"), org.conflicts, format!("{} logged on {why}", hours(sum.into())), about(), &["remove", "both_real"]);
        }
        for e in es {
            let p = of(e.project.as_deref());
            let missing: Vec<&str> = p.require.iter().filter(|n| match n { Need::Project => e.project.is_none(), Need::Item => !e.item, Need::WorkType => !e.work_type, Need::Note => !e.note, Need::Times => e.start.is_none() || e.end.is_none() }).map(|n| match n { Need::Project => "project", Need::Item => "task", Need::WorkType => "type of work", Need::Note => "note", Need::Times => "start and end" }).collect();
            if !missing.is_empty() { add(*d, "incomplete", format!("{}:{}", e.id, missing.join(",").replace(' ', "_")), Level::Block, format!("“{}” needs a {}", e.title, missing.join(" and a ")), vec![entry(e)], &["fill_in"]); }
        }
    }
    if org.gaps != Level::Off { for x in days.iter().filter(|x| x.date <= today && x.expected > 0.0) {
        let sum: i32 = per.get(&x.date).map_or(0, |es| es.iter().map(|e| e.minutes).sum()); let want = (x.expected * 60.0).round() as i32;
        if sum < want { add(x.date, "gap", format!("{}:{}", x.date, want - sum), org.gaps, format!("{} of {} logged", hours(sum.into()), hours(want.into())), vec![json!({"minutes": want - sum})], &["log", "accept"]); }
    } }
    out.sort_by(|a, b| (a.0, a.1["key"].as_str()).cmp(&(b.0, b.1["key"].as_str())));
    out.into_iter().map(|x| x.1).collect()
}
pub fn hours(minutes: i64) -> String { match (minutes / 60, minutes % 60) { (0, m) => format!("{m} min"), (h, 0) => format!("{h} h"), (h, m) => format!("{h} h {m} min") } }

/// What is left of `a` once `cut` is taken out of it.
pub fn without(a: (DateTime<Utc>, DateTime<Utc>), cut: (DateTime<Utc>, DateTime<Utc>)) -> Vec<(DateTime<Utc>, DateTime<Utc>)> {
    if cut.1 <= a.0 || cut.0 >= a.1 { return vec![a]; }
    [(a.0, cut.0.min(a.1)), (cut.1.max(a.0), a.1)].into_iter().filter(|(x, y)| y > x).collect()
}
type Span = (DateTime<Utc>, DateTime<Utc>);
/// Shares the time two entries have in common in half.
pub fn shared(a: Span, b: Span) -> (Vec<Span>, Vec<Span>) {
    let (s, e) = (a.0.max(b.0), a.1.min(b.1)); if e <= s { return (vec![a], vec![b]); }
    let mid = s + TimeDelta::minutes((e - s).num_minutes() / 2);
    // Whoever starts first keeps the first half, unless it also goes on longer: then it keeps the second.
    let a_first = if a.0 == b.0 { a.1 < b.1 } else { a.0 < b.0 }; let (x, y) = if a_first { (a, b) } else { (b, a) };
    let (cx, cy) = if x.1 > y.1 { ((s, mid), (mid, e)) } else { ((mid, e), (s, mid)) };
    let (x, y) = (without(x, cx), without(y, cy)); if a_first { (x, y) } else { (y, x) }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(s: &str) -> DateTime<Utc> { format!("2026-03-{s}:00Z").parse().unwrap() }
    fn d(s: &str) -> NaiveDate { s.parse().unwrap() }
    fn rules(v: Value) -> Rules { serde_json::from_value(v).unwrap() }

    #[test] fn teams_and_projects_only_ask_for_more() {
        let org = Policy::new(&rules(json!({"require": ["project"], "round_to": 15, "max_day_minutes": 600, "lock_after_days": 10, "conflicts": "block"})));
        let p = org.clone().stricter(&rules(json!({"require": ["note"], "round_to": 5, "max_day_minutes": 720, "lock_after_days": 3, "conflicts": "warn", "approver": "project_manager"})));
        assert_eq!((p.require.len(), p.round_to, p.max_day_minutes, p.lock_after_days, p.conflicts, p.approver), (2, 15, Some(600), Some(3), Level::Block, Approver::Both));
        assert_eq!(org.clone().stricter(&Rules::default()), org);
        assert!(rules(json!({"period": "month"})).check(false).is_err()); assert!(rules(json!({"round_to": 7})).check(true).is_err()); assert!(serde_json::from_value::<Rules>(json!({"rounding": 1})).is_err());
    }
    #[test] fn rounding() {
        let p = |to: i32, how: &str, min: i32| Policy::new(&rules(json!({"round_to": to, "round_how": how, "min_minutes": min})));
        assert_eq!([7, 8, 22, 23, 60].map(|m| p(15, "nearest", 0).rounded(m)), [15, 15, 15, 30, 60]); assert_eq!([1, 15, 16].map(|m| p(15, "up", 0).rounded(m)), [15, 15, 30]);
        assert_eq!([14, 29].map(|m| p(15, "down", 0).rounded(m)), [15, 15]); assert_eq!(p(1, "nearest", 30).rounded(12), 30); assert_eq!(p(15, "up", 0).rounded(0), 0);
    }
    #[test] fn periods_and_midnights() {
        assert_eq!(period_of(d("2026-12-24"), Period::Week, 1), (d("2026-12-21"), d("2026-12-27"))); assert_eq!(period_of(d("2026-12-24"), Period::Week, 0).0, d("2026-12-20")); assert_eq!(period_of(d("2028-02-10"), Period::Month, 1), (d("2028-02-01"), d("2028-02-29")));
        // 22:00 to 02:00 in Berlin is two hours on each day; in New York it is one afternoon.
        let v = by_day(at("10T21:00"), at("11T01:00"), chrono_tz::Europe::Berlin); assert_eq!(v.iter().map(|x| (x.0, (x.2 - x.1).num_minutes())).collect::<Vec<_>>(), [(d("2026-03-10"), 120), (d("2026-03-11"), 120)]);
        assert_eq!(by_day(at("10T21:00"), at("11T01:00"), chrono_tz::America::New_York).len(), 1);
        // The night the clocks go forward has 23 hours in its day.
        let v = by_day(at("28T23:00"), at("29T22:00"), chrono_tz::Europe::Berlin); assert_eq!((v.len(), (v[0].2 - v[0].1).num_hours()), (1, 23));
    }
    fn e(id: &str, a: &str, b: &str) -> Entry { let (a, b) = (at(a), at(b)); Entry { id: id.into(), title: id.into(), date: a.date_naive(), start: Some(a), end: Some(b), minutes: (b - a).num_minutes() as i32, ..Default::default() } }
    #[test] fn what_doesnt_add_up() {
        let org = Policy::new(&rules(json!({"conflicts": "block"}))); let strict = org.clone().stricter(&rules(json!({"require": ["note"]}))); let of = |p: Option<&str>| if p == Some("P") { strict.clone() } else { org.clone() };
        let mut es = vec![e("a", "02T09:00", "02T11:00"), e("b", "02T10:30", "02T12:00"), e("c", "02T12:00", "02T13:00"), e("d", "03T09:00", "03T17:00")]; es[2].project = Some("P".into());
        let m = |o: &str, a: &str, b: &str, logged| Meeting { origin: o.into(), title: o.into(), date: at(a).date_naive(), start: at(a), end: at(b), logged };
        let ms = [m("x", "04T09:00", "04T10:00", false), m("y", "04T09:30", "04T10:00", true), m("z", "04T10:00", "04T11:00", false)];
        let days = [Day { date: d("2026-03-02"), contract: 8.0, expected: 8.0, ..Default::default() }, Day { date: d("2026-03-03"), contract: 8.0, expected: 0.0, holiday: Some("Fair".into()), ..Default::default() }, Day { date: d("2026-03-05"), contract: 8.0, expected: 8.0, ..Default::default() }];
        let v = issues(&es, &ms, &days, &org, &of, d("2026-03-04")); let got: Vec<(&str, &str)> = v.iter().map(|i| (i["key"].as_str().unwrap(), i["level"].as_str().unwrap())).collect();
        assert_eq!(got, [("gap:2026-03-02:210", "warn"), ("incomplete:c:note", "block"), ("overlap:a:b:30", "block"), ("day_off:2026-03-03:480", "block"), ("meetings:x|y|30", "block")]);
        assert_eq!(v[3]["message"], "8 h logged on a holiday (Fair)");
        assert!(issues(&[e("l", "02T06:00", "02T18:30")], &[], &[], &org, &of, d("2026-03-04"))[0]["key"] == "too_long:2026-03-02:750");
    }
    #[test] fn settling_two_at_once() {
        let s = |a, b| (at(a), at(b));
        assert_eq!(shared(s("02T09:00", "02T11:00"), s("02T10:00", "02T12:00")), (vec![s("02T09:00", "02T10:30")], vec![s("02T10:30", "02T12:00")]));
        assert_eq!(shared(s("02T09:00", "02T12:00"), s("02T10:00", "02T11:00")), (vec![s("02T09:00", "02T10:00"), s("02T10:30", "02T12:00")], vec![s("02T10:00", "02T10:30")]));
        assert_eq!(without(s("02T09:00", "02T12:00"), s("02T08:00", "02T13:00")), vec![]);
        assert_eq!(shared(s("02T09:00", "02T10:00"), s("02T09:00", "02T10:00")), (vec![s("02T09:30", "02T10:00")], vec![s("02T09:00", "02T09:30")]));
    }
}
