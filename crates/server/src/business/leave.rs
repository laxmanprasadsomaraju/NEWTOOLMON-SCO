//! How much leave somebody has, has taken and has left, per kind and year.
//! Days are counted from the person's own working days, so holidays and days they don't work never use any up.
use super::util::*;
use crate::{ctx::{App, Ctx, Tx}, error::{Error, Result, field}};
use axum::{Json, Router, extract::Query, routing::get};
use chrono::{Datelike, NaiveDate};
use keystead_core::caps::{Access, Module};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/leave", get(own_h)).route("/leave/team", get(team_h)).route("/leave/check", get(check_h)) }
const KINDS: &[&str] = &["vacation", "sick", "parental", "public_holiday", "other"];

fn manage(tx: &Tx) -> Result<()> { if tx.who.manages() { Ok(()) } else { Err(Error::Forbidden("Only managers set how much leave people have".into())) } }
pub fn before_write(tx: &Tx, b: &Body, old: Option<&Value>) -> Result<()> {
    manage(tx)?;
    if let Some(x) = text(b, "carry_until") && NaiveDate::parse_from_str(&format!("2001-{x}"), "%Y-%m-%d").is_err() { return field("carry_until", "Use month and day, like 03-31"); }
    if old.is_some() && ["user_id", "kind"].iter().any(|k| changes(b, old, k)) { return field("kind", "Add a new one instead"); }
    Ok(())
}
pub fn before_delete(tx: &Tx) -> Result<()> { manage(tx) }

#[derive(Clone, sqlx::FromRow)] struct Policy { kind: String, from_year: i32, days: Decimal, carry_max: Decimal, carry_until: Option<String>, over: String }
/// A request that isn't stored yet, looked at as if it were.
#[derive(Clone, Default)] pub struct Ask { pub user: Uuid, pub kind: String, pub start: NaiveDate, pub end: NaiveDate, pub half: bool, /** The stored request this one replaces. */ pub instead_of: Option<Uuid> }
/// Used days of one person, kind and year, split at the day carried days run out.
#[derive(Default, Clone, Copy)] struct Used { before: Decimal, after: Decimal }
impl Used {
    fn add(&mut self, n: Decimal, early: bool) { if early { self.before += n } else { self.after += n } }
    fn plus(self, o: Used) -> Used { Used { before: self.before + o.before, after: self.after + o.after } }
    /// What is left of the year's own days: carried days go first, while they last.
    fn own_left(self, days: Decimal, carried: Decimal) -> Decimal { days - (self.before - carried).max(Decimal::ZERO) - self.after }
}
#[derive(Default, Clone, Copy)] struct Days { taken: Used, booked: Used, requested: Used, asked: Used }
/// (person, kind, year, days, carried, note)
type Own = (Uuid, String, i32, Option<Decimal>, Option<Decimal>, Option<String>);
/// (person, day, share of a working day, kind, status, still to come)
type Off = (Uuid, NaiveDate, Decimal, String, String, bool);

pub fn half_days(n: Decimal) -> Decimal { (n * Decimal::TWO).round_dp_with_strategy(0, rust_decimal::RoundingStrategy::MidpointAwayFromZero) / Decimal::TWO }

/// Everybody's balance for a year, worked out from the first year there is a rule for, because what is left moves on.
async fn balances(tx: &mut Tx, people: &[Uuid], year: i32, ask: Option<&Ask>) -> Result<BTreeMap<Uuid, Vec<Value>>> {
    let today = org(tx).await?.today;
    let rules: Vec<Policy> = sqlx::query_as("select kind, from_year, days, carry_max, carry_until, over from leave_policies where deleted_at is null and from_year <= $1 order by from_year desc").bind(year).fetch_all(&mut *tx.c).await?;
    let first = rules.iter().map(|p| p.from_year).min().unwrap_or(year); let (from, to) = (NaiveDate::from_ymd_opt(first, 1, 1), NaiveDate::from_ymd_opt(year, 12, 31)); let (Some(from), Some(to)) = (from, to) else { return field("year", "Choose a year") };
    let own: Vec<Own> = sqlx::query_as("select user_id, kind, year, days, carried, note from leave_allowances where deleted_at is null and user_id = any($1) and year between $2 and $3").bind(people).bind(first).bind(year).fetch_all(&mut *tx.c).await?;
    // Working days of each person beside those of the organisation: half the days of the week give half the leave, a start in July half a year's.
    let share: Vec<(Uuid, i32, i64, i64)> = sqlx::query_as("select user_id, extract(year from day)::int, count(*) filter (where contract > 0), count(*) filter (where extract(isodow from day)::int = any((select workdays from orgs where id = cur_org())::int[])) from people_days($1, $2) where user_id = any($3) group by 1, 2").bind(from).bind(to).bind(people).fetch_all(&mut *tx.c).await?;
    let a = ask.cloned().unwrap_or_default();
    let off: Vec<Off> = sqlx::query_as("with o as (select user_id, kind, status, start_date, end_date, half_day from time_off where user_id = any($3) and status <> 'rejected' and deleted_at is null and start_date <= $2 and end_date >= $1 and id is distinct from $4
            union all select $5, $6, 'asked', $7, $8, $9 where $10),
          d as (select d.user_id, d.day, 1 - d.holiday / d.contract as open, o.kind, o.status, o.half_day half, bool_or(o.kind = 'sick' and o.status = 'approved' and not o.half_day) over (partition by d.user_id, d.day) ill
            from people_days($1, $2) d join o on o.user_id = d.user_id and d.day between o.start_date and o.end_date where d.contract > 0 group by d.user_id, d.day, d.contract, d.holiday, o.kind, o.status, o.half_day)
        select user_id, day, round(max(open * case when half then 0.5 else 1 end), 4), kind, status, day > $11 from d where open > 0 and (kind <> 'vacation' or not ill) group by user_id, day, kind, status").bind(from).bind(to).bind(people).bind(a.instead_of).bind(a.user).bind(&a.kind).bind(a.start).bind(a.end).bind(a.half).bind(ask.is_some()).bind(today).fetch_all(&mut *tx.c).await?;
    let last = |k: &str, y: i32| rules.iter().find(|p| p.kind == k && p.from_year <= y); let until = |k: &str, y: i32| last(k, y).and_then(|p| p.carry_until.as_deref()).and_then(|m| { let d: Vec<u32> = m.split('-').filter_map(|x| x.parse().ok()).collect(); NaiveDate::from_ymd_opt(y, *d.first()?, *d.get(1)?).or_else(|| NaiveDate::from_ymd_opt(y, 2, 28)) });
    let mut seen: HashMap<_, Vec<(&str, Decimal)>> = HashMap::new(); for x in &off { seen.entry((x.0, x.1, x.3.as_str())).or_default().push((x.4.as_str(), x.2)); }
    let mut used: BTreeMap<(Uuid, &str, i32), Days> = BTreeMap::new();
    for (who, day, n, kind, status, ahead) in &off {
        // Asked for and already agreed on the same day is one day off, not two.
        if status != "approved" && seen[&(*who, *day, kind.as_str())].iter().any(|(s, m)| (*s == "approved" || status == "asked" && *s == "requested") && m >= n) { continue; }
        let y = day.year(); let early = until(kind, y).is_none_or(|u| *day <= u); let d = used.entry((*who, KINDS.iter().find(|k| **k == kind).unwrap_or(&"other"), y)).or_default();
        match (status.as_str(), ahead) { ("approved", false) => &mut d.taken, ("approved", true) => &mut d.booked, ("asked", _) => &mut d.asked, _ => &mut d.requested }.add(*n, early);
    }
    let (zero, mut out) = (Decimal::ZERO, BTreeMap::new());
    for who in people { let mut list = vec![]; for kind in KINDS {
        let mut left_before = zero;
        for y in first..=year {
            let u = used.get(&(*who, kind, y)).copied().unwrap_or_default(); let agreed = u.taken.plus(u.booked); let sum = |x: Used| x.before + x.after;
            let mine = own.iter().find(|o| o.0 == *who && o.1 == *kind && o.2 == y);
            let Some(p) = last(kind, y) else { if y == year && (sum(agreed) + sum(u.requested) + sum(u.asked)) > zero { list.push(json!({"kind": kind, "allowance": null, "taken": sum(u.taken), "booked": sum(u.booked), "requested": sum(u.requested), "asked": sum(u.asked)})); } continue };
            let (works, usual) = share.iter().find(|s| s.0 == *who && s.1 == y).map_or((0, 0), |s| (s.2, s.3));
            let full = if usual > 0 { half_days(p.days * Decimal::from(works) / Decimal::from(usual)) } else { zero }; let days = mine.and_then(|o| o.3).unwrap_or(full);
            let carried = mine.and_then(|o| o.4).unwrap_or(left_before.min(p.carry_max)); let own_left = agreed.own_left(days, carried); left_before = own_left.max(zero);
            if y < year { continue; }
            let end = until(kind, y); let spare = (carried - agreed.before).max(zero); let gone = end.is_some_and(|e| today > e); let usable = |x: Used| if gone { zero } else { (carried - x.before).max(zero) };
            let with = agreed.plus(u.requested); let after = with.plus(u.asked);
            list.push(json!({"kind": kind, "allowance": days, "full_year": p.days, "part": (works != usual).then(|| json!({"works": works, "usual": usual})), "own": mine.is_some(), "note": mine.and_then(|o| o.5.as_ref()), "carried": carried, "carried_until": end, "carried_left": if gone { zero } else { spare }, "lost": if gone { spare } else { zero },
                "taken": sum(u.taken), "booked": sum(u.booked), "requested": sum(u.requested), "left": own_left + usable(agreed), "available": with.own_left(days, carried) + usable(with),
                "asked": sum(u.asked), "over_by": (-after.own_left(days, carried)).max(zero), "over": p.over}));
        }
    } out.insert(*who, list); }
    Ok(out)
}

#[derive(Default, Deserialize)] #[serde(default)] struct Q { user_id: Option<Uuid>, year: Option<i32> }
fn whose(tx: &Tx, user: Option<Uuid>) -> Result<Uuid> { let me = tx.who.uid()?; let u = user.unwrap_or(me); if u != me && !tx.who.manages() { return Err(Error::Forbidden("You can only see your own leave".into())); } Ok(u) }
async fn year_of(tx: &mut Tx, y: Option<i32>) -> Result<i32> { let now = org(tx).await?.today.year(); let y = y.unwrap_or(now); if (now - 30..=now + 3).contains(&y) { Ok(y) } else { field("year", "Choose a year closer to now") } }
async fn own_h(ctx: Ctx, Query(q): Query<Q>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Time, Access::Read)?; let who = whose(&tx, q.user_id)?; let year = year_of(&mut tx, q.year).await?;
    let mut v = balances(&mut tx, &[who], year, None).await?; Ok(Json(json!({"user_id": who, "year": year, "kinds": v.remove(&who)})))
}
async fn team_h(ctx: Ctx, Query(q): Query<Q>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Time, Access::Read)?; if !tx.who.manages() { return Err(Error::Forbidden("Only managers see everybody's leave".into())); } let year = year_of(&mut tx, q.year).await?;
    let people: Vec<(Uuid, String)> = sqlx::query_as("select u.id, u.name from memberships m join users u on u.id = m.user_id where m.org_id = cur_org() and m.active and m.role <> 'guest' order by u.name, u.id").fetch_all(&mut *tx.c).await?;
    let mut v = balances(&mut tx, &people.iter().map(|p| p.0).collect::<Vec<_>>(), year, None).await?;
    Ok(Json(json!({"year": year, "people": people.into_iter().map(|(id, name)| json!({"user_id": id, "name": name, "kinds": v.remove(&id)})).collect::<Vec<_>>()})))
}

/// What a request would use up, year by year, and whether there is enough.
pub async fn check(tx: &mut Tx, a: &Ask) -> Result<Value> {
    if a.end < a.start || (a.end - a.start).num_days() > 730 { return field("end_date", "The last day comes after the first, at most two years later"); }
    let (mut years, mut days, mut over, mut blocked) = (vec![], Decimal::ZERO, Decimal::ZERO, false);
    for y in a.start.year()..=a.end.year() {
        let Some(k) = balances(tx, &[a.user], y, Some(a)).await?.remove(&a.user).and_then(|l| l.into_iter().find(|k| k["kind"] == a.kind.as_str())) else { continue };
        let more = dec(&k["over_by"]).unwrap_or_default(); let asked = dec(&k["asked"]).unwrap_or_default(); days += asked; if asked == Decimal::ZERO { continue; }
        // Only days this request adds are its fault.
        let more = more.min(asked); over += more; blocked |= more > Decimal::ZERO && k["over"] == "block"; years.push(json!({"year": y, "days": asked, "allowance": k["allowance"], "available": k["available"], "left_after": dec(&k["available"]).map(|x| x - asked), "over_by": more}));
    }
    let say = |n: Decimal| format!("{} {}", n.normalize(), if n == Decimal::ONE { "day" } else { "days" });
    let message = years.iter().find(|y| dec(&y["over_by"]).is_some_and(|n| n > Decimal::ZERO)).map(|y| format!("That takes {}, {} more than is left for {}", say(dec(&y["days"]).unwrap_or_default()), dec(&y["over_by"]).unwrap_or_default().normalize(), y["year"]));
    Ok(json!({"days": days, "years": years, "over_by": over, "blocked": blocked && !tx.who.manages(), "message": message}))
}
#[derive(Deserialize)] struct CheckQ { user_id: Option<Uuid>, #[serde(default)] kind: Option<String>, start_date: NaiveDate, end_date: NaiveDate, #[serde(default)] half_day: bool, instead_of: Option<Uuid> }
async fn check_h(ctx: Ctx, Query(q): Query<CheckQ>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Time, Access::Read)?; let user = whose(&tx, q.user_id)?;
    Ok(Json(check(&mut tx, &Ask { user, kind: q.kind.unwrap_or("vacation".into()), start: q.start_date, end: q.end_date, half: q.half_day, instead_of: q.instead_of }).await?))
}

/// Refuses leave there are no days for, where the rule says so. Two requests of one person wait for each other, so both can't take the last day.
pub async fn enough(tx: &mut Tx, b: &Body, old: Option<&Value>) -> Result<()> {
    if after(b, old, "status") == "rejected" || (old.is_some() && !["user_id", "kind", "start_date", "end_date", "half_day", "status"].iter().any(|k| changes(b, old, k))) { return Ok(()); }
    let (Some(user), Some(start), Some(end)) = (id(after(b, old, "user_id")), date(after(b, old, "start_date")), date(after(b, old, "end_date"))) else { return Ok(()) };
    if tx.who.manages() || !sqlx::query_scalar::<_, bool>("select exists (select 1 from leave_policies where deleted_at is null)").fetch_one(&mut *tx.c).await? { return Ok(()); }
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('leave:' || $1::text, 0))").bind(user).execute(&mut *tx.c).await?;
    let kind = after(b, old, "kind").as_str().unwrap_or("vacation").to_string(); let v = check(tx, &Ask { user, kind, start, end, half: after(b, old, "half_day") == true, instead_of: old.and_then(|o| id(&o["id"])) }).await?;
    if v["blocked"] == true { return field("end_date", format!("{}. Ask a manager if you need them anyway.", v["message"].as_str().unwrap_or("There aren't enough days left"))); }
    Ok(())
}
