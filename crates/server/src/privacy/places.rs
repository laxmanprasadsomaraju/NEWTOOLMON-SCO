//! What each place asks for: days to answer a request, and the clocks that start when data is lost.
use crate::error::{Result, field};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::LazyLock;

#[derive(Debug, Serialize, Deserialize)]
pub struct Place { pub code: String, pub name: String, pub request_days: i64, #[serde(default)] pub authority: Option<Authority>, #[serde(default)] pub people: Option<String>,
    /// The people affected are told whatever the risk.
    #[serde(default)] pub people_always: bool, pub checked: bool, pub note: String }
#[derive(Debug, Serialize, Deserialize)]
pub struct Authority { #[serde(default)] hours: Option<i64>, #[serde(default)] days: Option<i64>, from: String, #[serde(default)] from_people: Option<i64> }

pub static PLACES: LazyLock<Vec<Place>> = LazyLock::new(|| serde_json::from_str(include_str!("../../data/privacy_places.json")).expect("privacy_places.json"));
pub fn place(code: &str) -> Option<&'static Place> { PLACES.iter().find(|p| p.code == code) }
pub fn known(at: &str, code: &str) -> Result<()> { if place(code).is_some() { Ok(()) } else { field(at, "Pick a place from the list") } }
pub fn due(received: NaiveDate, code: Option<&str>) -> NaiveDate { received + Duration::days(code.and_then(place).map_or(30, |p| p.request_days)) }

pub struct Facts { pub discovered: DateTime<Utc>, pub assessed: Option<DateTime<Utc>>, pub affected: Option<i64>, pub high_risk: bool, pub authority_told: Option<DateTime<Utc>>, pub people_told: Option<DateTime<Utc>> }
fn state(due: Option<DateTime<Utc>>, told: Option<DateTime<Utc>>, now: DateTime<Utc>) -> &'static str {
    match (due, told) { (Some(d), Some(t)) if t > d => "late", (_, Some(_)) => "done", (Some(d), None) if d < now => "overdue", (Some(_), None) => "running", (None, None) => "waiting" }
}
/// One entry per deadline and place. It says what to look at; it never reports anything to anyone.
pub fn clocks(codes: &[String], f: &Facts, now: DateTime<Utc>) -> Vec<Value> {
    let mut out = vec![];
    for p in codes.iter().filter_map(|c| place(c)) {
        let mut push = |who: &str, due: Option<DateTime<Utc>>, state: &str, text: &str| out.push(json!({"place": p.code, "name": p.name, "who": who, "due": due, "state": state, "text": text, "checked": p.checked}));
        match &p.authority {
            Some(a) => {
                let start = if a.from == "assessed" { f.assessed } else { Some(f.discovered) };
                let due = start.map(|s| s + a.hours.map_or_else(|| Duration::days(a.days.unwrap_or(3)), Duration::hours));
                let below = a.from_people.is_some_and(|n| f.affected.is_some_and(|x| x < n)) && !f.high_risk;
                push("authority", due.filter(|_| !below), if below && f.authority_told.is_none() { "maybe" } else { state(due, f.authority_told, now) }, &p.note);
            }
            None => push("authority", None, if f.authority_told.is_some() { "done" } else { "unknown" }, &p.note),
        }
        let must = f.high_risk || p.people_always;
        push("people", None, if f.people_told.is_some() { "done" } else if p.people.is_none() || !p.checked { "unknown" } else if must { "now" } else { "maybe" }, p.people.as_deref().unwrap_or("Not checked"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn deadlines_differ_by_place() {
        let d: NaiveDate = "2026-01-10".parse().unwrap();
        assert_eq!((due(d, Some("EU")), due(d, Some("IN")), due(d, None)), ("2026-02-09".parse().unwrap(), "2026-04-10".parse().unwrap(), "2026-02-09".parse().unwrap()));
        let t = |s: &str| s.parse::<DateTime<Utc>>().unwrap();
        let mut f = Facts { discovered: t("2026-01-01T10:00:00Z"), assessed: None, affected: Some(20), high_risk: false, authority_told: None, people_told: None };
        let c = |f: &Facts, code: &str, now: &str| clocks(&[code.into()], f, t(now));
        let eu = c(&f, "EU", "2026-01-02T10:00:00Z"); assert_eq!((eu[0]["due"].as_str().unwrap(), &eu[0]["state"], &eu[1]["state"]), ("2026-01-04T10:00:00Z", &json!("running"), &json!("maybe")));
        assert_eq!(c(&f, "EU", "2026-01-05T10:00:00Z")[0]["state"], "overdue");
        assert_eq!(c(&f, "IN", "2026-01-02T10:00:00Z")[1]["state"], "now");
        assert_eq!(c(&f, "SG", "2026-01-02T10:00:00Z")[0]["state"], "maybe");
        f.affected = Some(500); assert_eq!(c(&f, "SG", "2026-01-02T10:00:00Z")[0]["state"], "waiting", "counts from the assessment");
        f.assessed = Some(t("2026-01-08T00:00:00Z")); assert_eq!(c(&f, "SG", "2026-01-09T10:00:00Z")[0]["due"], "2026-01-11T00:00:00Z");
        f.authority_told = Some(t("2026-01-06T00:00:00Z")); assert_eq!(c(&f, "EU", "2026-01-09T10:00:00Z")[0]["state"], "late");
        assert_eq!(c(&f, "JP", "2026-01-09T10:00:00Z")[1]["state"], "unknown");
    }
}
