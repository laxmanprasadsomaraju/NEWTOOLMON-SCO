//! Dates, dependencies and the critical path. Works in *ordinals* (working-day numbers), so the same
//! arithmetic serves boards that count weekends and boards that skip them.
use chrono::{Datelike, Days, NaiveDate};
use std::collections::{HashMap, HashSet, VecDeque};

/// Which weekdays count. Bit 0 is Monday.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Calendar(u8);
impl Calendar {
    pub fn every_day() -> Self { Self(0x7f) }
    pub fn weekdays() -> Self { Self(0x1f) }
    /// ISO weekday numbers, 1 = Monday. An empty list would make time stand still, so it means every day.
    pub fn new(days: &[i32]) -> Self { match days.iter().filter(|d| (1..=7).contains(*d)).fold(0, |m, d| m | 1 << (d - 1)) { 0 => Self::every_day(), m => Self(m) } }
    fn per_week(self) -> i64 { self.0.count_ones() as i64 }
    pub fn is_workday(self, d: NaiveDate) -> bool { self.0 & (1 << d.weekday().num_days_from_monday()) != 0 }
    /// Working days strictly before `d`, counted from a fixed Monday.
    pub fn ordinal(self, d: NaiveDate) -> i64 {
        let n = d.num_days_from_ce() as i64 - 1; // day 0 (0001-01-01) is a Monday
        n.div_euclid(7) * self.per_week() + (self.0 & ((1u16 << n.rem_euclid(7)) - 1) as u8).count_ones() as i64
    }
    /// The working day with this ordinal.
    pub fn date(self, ord: i64) -> Option<NaiveDate> {
        let (w, mut k) = (ord.div_euclid(self.per_week()), ord.rem_euclid(self.per_week()));
        let wd = (0..7).find(|b| self.0 & (1 << b) != 0 && { k -= 1; k < 0 })?;
        NaiveDate::from_num_days_from_ce_opt(i32::try_from(w * 7 + wd + 1).ok()?).filter(|d| (1..=9999).contains(&d.year()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dep { FS, SS, FF, SF }
impl Dep {
    pub fn parse(s: &str) -> Option<Dep> { Some(match s.to_ascii_uppercase().as_str() { "FS" => Dep::FS, "SS" => Dep::SS, "FF" => Dep::FF, "SF" => Dep::SF, _ => return None }) }
    pub fn key(self) -> &'static str { match self { Dep::FS => "FS", Dep::SS => "SS", Dep::FF => "FF", Dep::SF => "SF" } }
}
/// `to` depends on `from`.
#[derive(Debug, Clone, PartialEq)]
pub struct Edge<K> { pub from: K, pub to: K, pub kind: Dep, pub lag: i64 }
#[derive(Debug, Clone, PartialEq)]
pub struct Task<K> { pub id: K, pub start: NaiveDate, pub end: NaiveDate }
#[derive(Debug, Clone, PartialEq)]
pub struct Planned<K> { pub id: K, pub slack: i64, pub critical: bool }

pub trait Key: Copy + Eq + std::hash::Hash + Ord {}
impl<T: Copy + Eq + std::hash::Hash + Ord> Key for T {}

/// Predecessors before successors, or the ids left in a loop.
pub fn topo<K: Key>(ids: &[K], edges: &[Edge<K>]) -> Result<Vec<K>, Vec<K>> {
    let known: HashSet<K> = ids.iter().copied().collect();
    let (mut indeg, mut out): (HashMap<K, usize>, HashMap<K, Vec<K>>) = (ids.iter().map(|i| (*i, 0)).collect(), HashMap::new());
    for e in edges.iter().filter(|e| known.contains(&e.from) && known.contains(&e.to)) { *indeg.entry(e.to).or_default() += 1; out.entry(e.from).or_default().push(e.to); }
    let mut q: VecDeque<K> = ids.iter().copied().filter(|i| indeg[i] == 0).collect();
    let mut order = Vec::with_capacity(ids.len());
    while let Some(i) = q.pop_front() { order.push(i); for t in out.get(&i).into_iter().flatten() { if let Some(n) = indeg.get_mut(t) { *n -= 1; if *n == 0 { q.push_back(*t); } } } }
    if order.len() == known.len() { Ok(order) } else { Err(ids.iter().copied().filter(|i| indeg[i] > 0).collect()) }
}

/// Start ordinal and exclusive finish ordinal. A milestone on a day off still takes a day.
fn span<K>(c: Calendar, t: &Task<K>) -> (i64, i64) { let s = c.ordinal(t.start); let f = c.ordinal(t.end) + c.is_workday(t.end) as i64; (s, f.max(s + 1)) }
/// The earliest start `kind` allows a task of length `len`, given its predecessor.
fn earliest(kind: Dep, lag: i64, (ps, pf): (i64, i64), len: i64) -> i64 { lag + match kind { Dep::FS => pf, Dep::SS => ps, Dep::FF => pf - len, Dep::SF => ps - len } }

/// Slack in working days for every dated task: how far it can slip without moving the project's end.
pub fn critical_path<K: Key>(tasks: &[Task<K>], edges: &[Edge<K>], c: Calendar) -> Result<Vec<Planned<K>>, Vec<K>> {
    let ids: Vec<K> = tasks.iter().map(|t| t.id).collect();
    let order = topo(&ids, edges)?;
    let at: HashMap<K, (i64, i64)> = tasks.iter().map(|t| (t.id, span(c, t))).collect();
    let end = at.values().map(|x| x.1).max().unwrap_or(0);
    let mut next: HashMap<K, Vec<&Edge<K>>> = HashMap::new();
    for e in edges.iter().filter(|e| at.contains_key(&e.from) && at.contains_key(&e.to)) { next.entry(e.from).or_default().push(e); }
    let mut late: HashMap<K, i64> = HashMap::new(); // latest finish
    for i in order.iter().rev() {
        let len = at[i].1 - at[i].0;
        let lf = next.get(i).into_iter().flatten().map(|e| { let (to, l) = (at[&e.to], late[&e.to]); let ls = l - (to.1 - to.0); match e.kind { Dep::FS => ls - e.lag, Dep::SS => ls - e.lag + len, Dep::FF => l - e.lag, Dep::SF => l - e.lag + len } }).min().unwrap_or(end).min(end);
        late.insert(*i, lf);
    }
    Ok(tasks.iter().map(|t| { let slack = late[&t.id] - at[&t.id].1; Planned { id: t.id, slack, critical: slack <= 0 } }).collect())
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mode {
    /// Successors always sit exactly at the gap their dependency asks for.
    Strict,
    /// Successors move later only when they'd otherwise start too early.
    Flexible,
}

/// New dates for everything downstream of `changed`. Lengths are kept; the changed task itself never moves.
pub fn shift<K: Key>(tasks: &[Task<K>], edges: &[Edge<K>], changed: K, mode: Mode, c: Calendar) -> Vec<Task<K>> {
    let ids: Vec<K> = tasks.iter().map(|t| t.id).collect();
    let Ok(order) = topo(&ids, edges) else { return vec![] }; // loops are rejected on write; never spin on old data
    let mut at: HashMap<K, (i64, i64)> = tasks.iter().map(|t| (t.id, span(c, t))).collect();
    let mut prev: HashMap<K, Vec<&Edge<K>>> = HashMap::new();
    for e in edges.iter().filter(|e| at.contains_key(&e.from) && at.contains_key(&e.to)) { prev.entry(e.to).or_default().push(e); }
    let (mut touched, mut out) = (HashSet::from([changed]), vec![]);
    for i in order {
        let Some(es) = prev.get(&i).filter(|es| i != changed && es.iter().any(|e| touched.contains(&e.from))) else { continue };
        let (s, f) = at[&i]; let len = f - s;
        let need = es.iter().map(|e| earliest(e.kind, e.lag, at[&e.from], len)).max().unwrap_or(s);
        let to = match mode { Mode::Strict => need, Mode::Flexible => need.max(s) };
        if to == s { continue; }
        let (Some(start), Some(end)) = (c.date(to), c.date(to + len - 1)) else { continue };
        at.insert(i, (to, to + len)); touched.insert(i); out.push(Task { id: i, start, end });
    }
    out
}

/// The Monday–Sunday week containing `d`.
pub fn week_of(d: NaiveDate) -> (NaiveDate, NaiveDate) { let s = d - Days::new(d.weekday().num_days_from_monday() as u64); (s, s + Days::new(6)) }

#[cfg(test)]
mod tests {
    use super::*;
    fn d(m: u32, x: u32) -> NaiveDate { NaiveDate::from_ymd_opt(2026, m, x).unwrap() }
    fn t(id: u8, s: NaiveDate, e: NaiveDate) -> Task<u8> { Task { id, start: s, end: e } }
    fn fs(from: u8, to: u8) -> Edge<u8> { Edge { from, to, kind: Dep::FS, lag: 0 } }
    #[test]
    fn ordinals_round_trip() {
        for c in [Calendar::every_day(), Calendar::weekdays(), Calendar::new(&[2, 7])] {
            let mut last = None;
            for k in 0..800 { let x = d(1, 1) + Days::new(k); let o = c.ordinal(x); if c.is_workday(x) { assert_eq!(c.date(o), Some(x)); if let Some(l) = last { assert_eq!(o, l + 1); } last = Some(o); } }
        }
        assert_eq!(Calendar::new(&[]), Calendar::every_day());
    }
    #[test]
    fn slack_and_critical_path() {
        // 1 → 2 → 4 is the long way round; 3 has room to slip.
        let ts = [t(1, d(3, 2), d(3, 3)), t(2, d(3, 4), d(3, 10)), t(3, d(3, 4), d(3, 5)), t(4, d(3, 11), d(3, 12))];
        let p = critical_path(&ts, &[fs(1, 2), fs(1, 3), fs(2, 4), fs(3, 4)], Calendar::every_day()).unwrap();
        assert_eq!(p.iter().map(|x| (x.id, x.slack, x.critical)).collect::<Vec<_>>(), [(1, 0, true), (2, 0, true), (3, 5, false), (4, 0, true)]);
        assert!(critical_path(&ts, &[fs(1, 2), fs(2, 1)], Calendar::every_day()).is_err());
        assert!(critical_path::<u8>(&[], &[], Calendar::every_day()).unwrap().is_empty());
    }
    #[test]
    fn flexible_only_pushes_strict_also_pulls() {
        let c = Calendar::every_day(); let e = [fs(1, 2), fs(2, 3)];
        let late = [t(1, d(3, 2), d(3, 8)), t(2, d(3, 5), d(3, 6)), t(3, d(3, 20), d(3, 20))];
        assert_eq!(shift(&late, &e, 1, Mode::Flexible, c), [t(2, d(3, 9), d(3, 10))]);
        assert_eq!(shift(&late, &e, 1, Mode::Strict, c), [t(2, d(3, 9), d(3, 10)), t(3, d(3, 11), d(3, 11))]);
        let early = [t(1, d(3, 2), d(3, 2)), t(2, d(3, 5), d(3, 6)), t(3, d(3, 7), d(3, 7))];
        assert!(shift(&early, &e, 1, Mode::Flexible, c).is_empty());
        assert_eq!(shift(&early, &e, 1, Mode::Strict, c)[0], t(2, d(3, 3), d(3, 4)));
    }
    #[test]
    fn weekends_are_skipped_and_lengths_kept() {
        let ts = [t(1, d(3, 4), d(3, 6)), t(2, d(3, 5), d(3, 6))]; // Wed–Fri, then two days
        assert_eq!(shift(&ts, &[fs(1, 2)], 1, Mode::Flexible, Calendar::weekdays()), [t(2, d(3, 9), d(3, 10))]);
    }
    #[test]
    fn other_link_kinds_and_lag() {
        let c = Calendar::every_day(); let ts = [t(1, d(3, 10), d(3, 12)), t(2, d(3, 1), d(3, 2))];
        let go = |kind, lag| shift(&ts, &[Edge { from: 1, to: 2, kind, lag }], 1, Mode::Strict, c)[0].clone();
        assert_eq!(go(Dep::SS, 1), t(2, d(3, 11), d(3, 12))); assert_eq!(go(Dep::FF, 0), t(2, d(3, 11), d(3, 12)));
        assert_eq!(go(Dep::SF, 0), t(2, d(3, 8), d(3, 9))); assert_eq!(go(Dep::FS, 2), t(2, d(3, 15), d(3, 16)));
    }
}
