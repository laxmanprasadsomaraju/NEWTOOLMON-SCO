//! Reports about booked hours and time off. Their rows are summed from the very facts a figure opens to, so both always agree.
use super::{Col, Params, Report, chart, drill, heading};
use crate::{ctx::Tx, error::Result};
use serde_json::Value;

type Lines = &'static [(&'static str, &'static str, &'static str)];
async fn sum(tx: &mut Tx, name: &str, p: &Params, cols: Lines) -> Result<(Vec<Col>, Vec<Value>)> {
    let (key, label) = drill::dim(name, p, p.group).unwrap_or_default(); let f = drill::facts(name, p, false); let exact = |k: &str| drill::made(name, p.group, k).map(|m| m.exact()).unwrap_or_default();
    let fields = cols.iter().map(|c| { let (e, shown) = exact(c.0); format!("'{0}', {shown}, '_{0}', {e}", c.0) }).collect::<Vec<_>>().join(", "); let first = exact(cols[0].0).0;
    let sort = if matches!(p.group, "week" | "month") { "k nulls last".into() } else if p.group.ends_with("_week") { "l, k".into() } else { format!("{first} desc nulls last, l, k") };
    let rows = sqlx::query_scalar(&format!("select jsonb_build_object('id', k, 'name', l, {fields}) from (select ({key})::text as k, ({label})::text as l, fact.* from {}) fact group by k, l order by {sort}", f.from)).fetch_all(&mut *tx.c).await?;
    let mut out: Vec<Col> = vec![("name", heading(p.group), "text")]; out.extend(cols); Ok((out, rows))
}
/// Hours free from here on: what people have, less what they are booked for.
pub async fn availability(tx: &mut Tx, p: &Params) -> Result<Report> {
    let (cols, rows) = sum(tx, "availability", p, &[("capacity_hours", "Available", "hours"), ("booked_hours", "Booked", "hours"), ("free_hours", "Free", "hours"), ("booked_pct", "Utilisation ahead", "percent"), ("tentative_hours", "Not certain yet", "hours")]).await?;
    Ok(Report { cols, rows, sum: &["capacity_hours", "booked_hours", "free_hours", "tentative_hours"], ratio: &[("booked_pct", "booked_hours", "capacity_hours")], chart: chart("bar", "name", &[("booked_hours", "Booked"), ("free_hours", "Free")]), ..Default::default() })
}
pub async fn planned(tx: &mut Tx, p: &Params) -> Result<Report> {
    let (cols, rows) = sum(tx, "planned-vs-actual", p, &[("planned_hours", "Booked", "hours"), ("own_hours", "Planned in the calendar", "hours"), ("hours", "Actual", "hours"), ("over_hours", "More or less than booked", "hours"), ("done_pct", "Actual of booked", "percent")]).await?;
    Ok(Report { cols, rows, sum: &["planned_hours", "own_hours", "hours", "over_hours"], ratio: &[("done_pct", "hours", "planned_hours")], chart: chart("bar", "name", &[("planned_hours", "Booked"), ("hours", "Actual")]), ..Default::default() })
}
pub async fn time_off(tx: &mut Tx, p: &Params) -> Result<Report> {
    let (cols, rows) = sum(tx, "time-away", p, &[("days_off", "Days", "number"), ("hours_off", "Hours", "hours"), ("days_asked", "Days waiting for an answer", "number")]).await?;
    Ok(Report { cols, rows, sum: &["days_off", "hours_off", "days_asked"], ratio: &[], chart: chart(if p.group == "month" { "bar" } else { "hbar" }, "name", &[("days_off", "Days")]), ..Default::default() })
}
