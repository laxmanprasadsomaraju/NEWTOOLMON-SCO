//! Small helpers shared by the business features.
use crate::{ctx::Tx, crud, error::{Error, Result, field}, events::{self, Ev}};
use chrono::{Datelike, Days, NaiveDate};
use rust_decimal::Decimal;
use serde_json::{Map, Value, json};
use uuid::Uuid;

pub type Body = Map<String, Value>;

pub fn text<'a>(b: &'a Body, k: &str) -> Option<&'a str> { b.get(k).and_then(Value::as_str) }
pub fn id(v: &Value) -> Option<Uuid> { v.as_str().and_then(|s| s.parse().ok()) }
pub fn date(v: &Value) -> Option<NaiveDate> { v.as_str().and_then(|s| s.parse().ok()) }
/// Exact: the shortest decimal text of a JSON number, never its binary value.
pub fn dec(v: &Value) -> Option<Decimal> {
    match v { Value::String(s) => s.parse().ok(), Value::Number(n) => { let s = n.to_string(); s.parse().ok().or_else(|| Decimal::from_scientific(&s).ok()) } _ => None }
}
/// The value a row will have once `body` is applied.
pub fn after<'a>(body: &'a Body, old: Option<&'a Value>, k: &str) -> &'a Value { body.get(k).or_else(|| old.and_then(|o| o.get(k))).unwrap_or(&Value::Null) }
/// Whether this write gives `k` a new value.
pub fn changes(body: &Body, old: Option<&Value>, k: &str) -> bool { body.get(k).is_some_and(|v| match old { None => !v.is_null(), Some(o) => !same(v, o.get(k).unwrap_or(&Value::Null)) }) }
fn same(a: &Value, b: &Value) -> bool { a == b || matches!((dec(a), dec(b)), (Some(x), Some(y)) if x == y) }

pub fn range(b: &Body, k: &str, lo: i64, hi: i64) -> Result<()> {
    if let Some(d) = b.get(k).and_then(dec) && (d < lo.into() || d > hi.into()) { return field(k, format!("`{k}` must be between {lo} and {hi}")); }
    Ok(())
}
pub fn currency(b: &mut Body, k: &str) -> Result<()> {
    if let Some(c) = text(b, k) {
        let c = c.trim().to_uppercase();
        if c.len() != 3 || !c.bytes().all(|x| x.is_ascii_uppercase()) { return field(k, "Use a 3-letter currency code"); }
        b.insert(k.into(), c.into());
    }
    Ok(())
}
pub fn in_order(b: &Body, old: Option<&Value>, from: &str, to: &str) -> Result<()> {
    if let (Some(a), Some(z)) = (date(after(b, old, from)), date(after(b, old, to))) && z < a { return field(to, "The end can't be before the start"); }
    Ok(())
}

#[derive(Clone)] pub struct Org { pub base: String, pub week_start: i32, pub locked_until: Option<NaiveDate>, pub today: NaiveDate, pub name: String }
/// Limits that hold for a document hold for whoever sends it, also where they can't see what sets the limit. Between `aside` and
/// [`back`] a check reads everything of the organisation; what it then says may name only what [`in_sight`] confirms.
pub struct Aside(String, String);
pub async fn aside(tx: &mut Tx) -> Result<Aside> {
    let (reach, scope) = sqlx::query_as("select coalesce(current_setting('app.reach', true), ''), coalesce(current_setting('app.agent_scope', true), '')").fetch_one(&mut *tx.c).await?;
    sqlx::query("select set_config('app.reach', '', true), set_config('app.agent_scope', '', true)").execute(&mut *tx.c).await?; Ok(Aside(reach, scope))
}
pub async fn back(tx: &mut Tx, a: Aside) -> Result<()> { sqlx::query("select set_config('app.reach', $1, true), set_config('app.agent_scope', $2, true)").bind(a.0).bind(a.1).execute(&mut *tx.c).await?; Ok(()) }
pub async fn in_sight(tx: &mut Tx, table: &'static str, id: Uuid) -> Result<bool> { Ok(sqlx::query_scalar(&format!("select exists (select 1 from {table} where id = $1)")).bind(id).fetch_one(&mut *tx.c).await?) }

pub async fn org(tx: &mut Tx) -> Result<Org> {
    crate::wire::memo::once(|| "org".into(), async {
        let (base, week_start, locked_until, today, name) = sqlx::query_as("select base_currency, week_start, time_locked_until, org_today(), name from orgs where id = cur_org()").fetch_one(&mut *tx.c).await?;
        Ok(Org { base, week_start, locked_until, today, name })
    }).await
}
/// First day of the week containing `d`. `week_start` is an ISO weekday (Monday = 1); 0 also means Sunday.
pub fn week_of(d: NaiveDate, week_start: i32) -> NaiveDate {
    let back = (d.weekday().number_from_monday() as i32 - week_start).rem_euclid(7);
    d.checked_sub_days(Days::new(back as u64)).unwrap_or(d)
}

pub async fn fx(tx: &mut Tx, currency: Option<&str>, on: NaiveDate) -> Result<Option<Decimal>> { Ok(sqlx::query_scalar("select fx_rate($1, $2)").bind(currency).bind(on).fetch_one(&mut *tx.c).await?) }
pub fn no_rate<T>(k: &str, currency: &str) -> Result<T> { field(k, format!("There is no exchange rate for {currency}. Add one first.")) }

/// Next number in a gap-free sequence. The counter row stays locked until commit, so a rollback returns the number.
pub async fn next_number(tx: &mut Tx, table: &str, scope: Option<&str>, prefix: &str, year: i32) -> Result<String> {
    loop {
        let n: i64 = sqlx::query_scalar("insert into counters (key, value) values ($1, 1) on conflict (org_id, key) do update set value = counters.value + 1 returning value").bind(format!("{}:{year}", scope.unwrap_or(table))).fetch_one(&mut *tx.c).await?;
        let number = format!("{prefix}-{year}-{n:04}");
        // Skips numbers someone typed in by hand or imported.
        let taken: bool = sqlx::query_scalar(&format!("select exists(select 1 from {table} where number = $1 {})", if scope.is_some() { "and kind = $2" } else { "and $2::text is null" })).bind(&number).bind(scope).fetch_one(&mut *tx.c).await?;
        if !taken { return Ok(number); }
    }
}

/// Writes computed columns, recording the change like any other. Callers have already checked permission and rules.
pub async fn system_update(tx: &mut Tx, resource: &str, row: Uuid, values: Value) -> Result<()> {
    let r = crud::resource(resource)?;
    let sql = format!("select to_jsonb(t) - 'org_id' from {resource} t where id = $1");
    let old: Value = sqlx::query_scalar(&sql).bind(row).fetch_one(&mut *tx.c).await?;
    let Value::Object(values) = values else { return Err(Error::Internal(anyhow::anyhow!("system_update needs an object"))) };
    crud::write_raw(tx, r, Some(row), &values).await?;
    let new: Value = sqlx::query_scalar(&sql).bind(row).fetch_one(&mut *tx.c).await?;
    let changes = events::diff(&crud::public(r, old), &crud::public(r, new.clone()));
    if changes != json!({}) { events::emit(tx, Ev { verb: "updated", object_type: r.singular, object_id: row, board_id: None, title: new[r.title].as_str(), data: json!({"changes": changes}) }).await?; }
    Ok(())
}

/// Tells a colleague something needs them. Never notifies people about their own actions.
pub async fn notify(tx: &mut Tx, user: Uuid, kind: &str, title: &str, body: Option<&str>, (object_type, object_id): (&str, Uuid), url: &str) -> Result<()> {
    crate::platform::notify::notify_at(tx, &[user], crate::platform::notify::Notice { kind, title, body, object_type, object_id }, Some(url)).await.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn weeks_start_where_the_organisation_says() {
        let d = |s: &str| s.parse::<NaiveDate>().unwrap();
        assert_eq!(week_of(d("2026-12-23"), 1), d("2026-12-21")); assert_eq!(week_of(d("2026-12-21"), 1), d("2026-12-21"));
        assert_eq!(week_of(d("2026-12-23"), 0), d("2026-12-20")); assert_eq!(week_of(d("2026-12-20"), 7), d("2026-12-20")); assert_eq!(week_of(d("2026-12-23"), 6), d("2026-12-19"));
    }
    #[test]
    fn money_is_read_exactly() { assert_eq!(dec(&json!(0.1)).unwrap().to_string(), "0.1"); assert_eq!(dec(&json!("33.335")).unwrap().to_string(), "33.335"); assert!(dec(&json!(true)).is_none()); }
}
