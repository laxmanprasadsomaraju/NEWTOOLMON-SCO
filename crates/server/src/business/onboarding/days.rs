//! When a step is due: working days of the person it is about, counted from their first day.
use super::{content::Due, *};
use chrono::{Datelike, Days};

pub(super) struct Calendar { start: NaiveDate, /** Working days in order. */ work: Vec<NaiveDate> }
/// The person's own schedule and holidays from the first day on; before it, and for somebody without an account, the organisation's usual days.
pub(super) async fn calendar(tx: &mut Tx, user: Option<Uuid>, start: NaiveDate) -> Result<Calendar> {
    let (a, z) = (start - Days::new(400), start + Days::new(1100)); let mut work: Vec<NaiveDate> = sqlx::query_scalar("select day from usual_days($1, $2) where base > 0 order by day").bind(a).bind(z).fetch_all(&mut *tx.c).await?;
    if let Some(u) = user { let own: Vec<NaiveDate> = sqlx::query_scalar("select day from people_days($2, $3) where user_id = $1 and contract - holiday > 0 order by day").bind(u).bind(start).bind(z).fetch_all(&mut *tx.c).await?; if !own.is_empty() { work.retain(|d| *d < start); work.extend(own); } }
    if work.len() < 100 { work = a.iter_days().take_while(|d| *d <= z).filter(|d| d.weekday().number_from_monday() < 6).collect(); } Ok(Calendar { start, work })
}
impl Calendar {
    fn on_or_after(&self, d: NaiveDate) -> NaiveDate { self.work.iter().find(|w| **w >= d).copied().unwrap_or(d) }
    fn on_or_before(&self, d: NaiveDate) -> NaiveDate { self.work.iter().rev().find(|w| **w <= d).copied().unwrap_or(d) }
    fn shift(&self, n: i32) -> NaiveDate { if n < 0 { self.start - Days::new(n.unsigned_abs().into()) } else { self.start + Days::new(n as u64) } }
    /// The step's own day, or else the end of its phase.
    pub(super) fn due(&self, due: Option<&Due>, day: i32, until: Option<i32>) -> NaiveDate {
        match due {
            Some(d) if d.unit == "days" => { let x = self.shift(d.n); if d.n < 0 { self.on_or_before(x) } else { self.on_or_after(x) } }
            Some(d) => { let first = self.work.iter().position(|w| *w >= self.start).unwrap_or(0) as i64; let i = first + i64::from(d.n); usize::try_from(i).ok().and_then(|i| self.work.get(i)).copied().unwrap_or_else(|| self.shift(d.n)) }
            None => { let end = until.unwrap_or(day); if end < 0 { return self.on_or_before(self.shift(end)); } let x = self.on_or_before(self.shift(end)); if x < self.start { self.on_or_after(self.start) } else { x } }
        }
    }
    /// So many working days from a day on.
    pub(super) fn later(&self, from: NaiveDate, n: usize) -> NaiveDate { self.work.iter().filter(|w| **w > from).nth(n.saturating_sub(1)).copied().unwrap_or(from + Days::new(n as u64)) }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn d(s: &str) -> NaiveDate { s.parse().unwrap() }
    #[test]
    fn days_are_counted_from_the_first_day() {
        // Starts on a Thursday; Friday is a holiday.
        let c = Calendar { start: d("2027-01-07"), work: d("2026-12-01").iter_days().take(120).filter(|x| x.weekday().number_from_monday() < 6 && *x != d("2027-01-08")).collect() }; let due = |n: i32, u: &str| c.due(Some(&Due { n, unit: u.into() }), 0, None);
        assert_eq!((due(0, "workdays"), due(1, "workdays"), due(-1, "workdays")), (d("2027-01-07"), d("2027-01-11"), d("2027-01-06"))); assert_eq!((due(2, "days"), due(30, "days"), due(-4, "days")), (d("2027-01-11"), d("2027-02-08"), d("2027-01-01")));
        assert_eq!((c.due(None, 0, Some(0)), c.due(None, 0, Some(2)), c.due(None, -14, Some(-1)), c.due(None, 0, Some(6))), (d("2027-01-07"), d("2027-01-07"), d("2027-01-06"), d("2027-01-13")));
    }
}
