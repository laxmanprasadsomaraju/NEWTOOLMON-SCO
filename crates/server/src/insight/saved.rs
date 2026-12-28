//! Reports people keep: opened by anyone they are shared with, and mailed on a schedule. Always computed with the reader's rights.
use super::{export, query::{self, Query}};
use crate::{business::{reports, util::{Body, dec, org, week_of}}, context::evidence, crud, ctx::{App, Ctx, Tx, Who}, error::{Error, Result, bad, field, not_found}, platform::{self, mail}};
use axum::{Json, Router, extract::{Path, Query as Params}, routing::{get, post}};
use chrono::{Datelike, Days, Duration, Months, NaiveDate};
use keystead_core::registry;
use rust_decimal::Decimal;
use serde_json::{Map, Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/saved_reports/{id}/run", get(run_h)).route("/saved_reports/{id}/send", post(send_h)) }

/// The next day it goes out, strictly after `d`: tomorrow, the first day of next week, or the first of next month.
fn next(every: &str, d: NaiveDate, week_start: i32) -> Option<NaiveDate> {
    match every { "day" => d.checked_add_days(Days::new(1)), "week" => week_of(d, week_start).checked_add_days(Days::new(7)), "month" => d.with_day(1)?.checked_add_months(Months::new(1)), _ => None }
}
pub async fn before_write(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    let now = |k: &str| b.get(k).or_else(|| old.map(|o| &o[k])).cloned().unwrap_or_default();
    let (s, every, people) = (now("settings"), now("every"), now("recipients"));
    if !s.is_object() { return field("settings", "Say what the report shows"); }
    if s.to_string().len() > 60_000 { return field("settings", "That report is too large"); }
    if super::linked::is_link(&s) { return field("settings", "A report can't stand for another one. Copy its settings instead"); }
    super::look::must("settings.look", &s["look"], super::look::LOOK)?; super::change::read("settings.change", &s["change"])?;
    if b.contains_key("settings") && s["query"]["source"].is_string() { let mut m = s.as_object().unwrap().clone(); super::dashboards::spell_out(&mut m); b.insert("settings".into(), m.into()); } let s = b.get("settings").cloned().unwrap_or(s);
    if !s["query"].is_null() { serde_json::from_value::<Query>(s["query"].clone()).map_err(|e| Error::Bad(format!("The report's question isn't valid: {e}")))?; }
    let mut ids: Vec<Uuid> = people.as_array().into_iter().flatten().filter_map(|x| x.as_str()?.parse().ok()).collect(); ids.sort(); ids.dedup();
    if b.contains_key("recipients") {
        if ids.len() > 100 { return field("recipients", "Send it to at most 100 people"); }
        let known: i64 = sqlx::query_scalar("select count(*) from memberships where org_id = cur_org() and active and role <> 'guest' and user_id = any($1)").bind(&ids).fetch_one(&mut *tx.c).await?;
        if known != ids.len() as i64 { return field("recipients", "Everyone who gets it must be in your team"); }
    }
    let every = every.as_str().unwrap_or("never"); if every != "never" && ids.is_empty() { return field("recipients", "Choose who gets it"); }
    if b.contains_key("every") { let o = org(tx).await?; b.insert("next_send".into(), json!(next(every, o.today, o.week_start))); }
    Ok(())
}

/// The days a period stands for on `today`. The web app's `rangeOf` gives the same answers.
pub fn span(f: &Value, today: NaiveDate, week_start: i32) -> Option<(NaiveDate, NaiveDate)> {
    let day = |n: i64| today.checked_add_signed(Duration::days(n)); let week = week_of(today, week_start); let month = today.with_day(1)?; let quarter = month.with_month(month.month0() / 3 * 3 + 1)?;
    let until = |a: NaiveDate, m: u32| a.checked_add_months(Months::new(m)).and_then(|d| d.pred_opt()); let back = |a: NaiveDate, m: u32| a.checked_sub_months(Months::new(m));
    Some(match f["period"].as_str()? {
        "this_week" => (week, week.checked_add_days(Days::new(6))?), "last_week" => (week.checked_sub_days(Days::new(7))?, week.pred_opt()?),
        "this_month" => (month, until(month, 1)?), "last_month" => (back(month, 1)?, month.pred_opt()?), "this_quarter" => (quarter, until(quarter, 3)?), "last_quarter" => (back(quarter, 3)?, quarter.pred_opt()?),
        "this_year" => (month.with_month(1)?, NaiveDate::from_ymd_opt(today.year(), 12, 31)?), "last_30" => (day(-29)?, today), "last_90" => (day(-89)?, today), "next_30" => (today, day(29)?),
        "custom" => (f["from"].as_str()?.parse().ok()?, f["to"].as_str()?.parse().ok()?), _ => return None,
    })
}
/// The people and project chosen for a report, with "me" filled in, its period, and what they add to its own filter.
fn chosen(s: &Value, me: Option<Uuid>, today: NaiveDate, week_start: i32) -> (Value, Option<(NaiveDate, NaiveDate)>, Vec<Value>) {
    let f = if s["filters"].is_object() { super::dashboards::mine(&s["filters"], me) } else { Value::Null }; let span = span(&f, today, week_start); let source = s["query"]["source"].as_str().or(s["source"].as_str()).unwrap_or_default(); let mut with = vec![];
    if let (Some((a, z)), Some(k)) = (span, s["date_field"].as_str()) { let z = if k.ends_with("_at") { json!(format!("{z}T23:59:59Z")) } else { json!(z) }; with.push(json!({"field": k, "op": "between", "value": [a, z]})); }
    if let (Some(u), Some(k)) = (f["users"].as_array().filter(|u| !u.is_empty()), s["person_field"].as_str()) { with.push(json!({"field": k, "op": "in", "value": u})); }
    if let Some(p) = f["project_id"].as_str() { with.push(json!({"field": if source == "projects" { "id" } else { "project_id" }, "op": "eq", "value": p})); }
    (f, span, with)
}
fn all(with: &[Value], own: &Value) -> Value { let mut l = with.to_vec(); if own.as_object().is_some_and(|m| !m.is_empty()) { l.push(own.clone()); }
                if l.is_empty() { json!({}) } else { json!({"and": l}) } }
/// The question a saved report asks. One that lists records counts them.
async fn asked(tx: &mut Tx, r: &Value) -> Result<Query> {
    let (s, o) = (&r["settings"], org(tx).await?); let (_, _, with) = chosen(s, tx.who.user, o.today, o.week_start); let lists = s["query"].is_null();
    let mut q = if lists { json!({"source": s["source"], "measure": {"agg": "count"}}) } else { s["query"].clone() }; q["filter"] = all(&with, if lists { &s["filter"] } else { &s["query"]["filter"] }); serde_json::from_value(q).map_err(|e| Error::Bad(e.to_string()))
}
/// The report as a plain table: `{columns, rows, from, to, currency}`.
async fn compute(tx: &mut Tx, r: &Value) -> Result<Value> {
    let s = &r["settings"]; let o = org(tx).await?; let (f, span, with) = chosen(s, tx.who.user, o.today, o.week_start); let id = |v: &Value| v.as_str().and_then(|x| x.parse().ok());
    let only = reports::Only { user: f["users"].as_array().filter(|u| u.len() == 1).and_then(|u| id(&u[0])), project: id(&f["project_id"]), company: None };
    super::look::table(tx, r["type"].as_str().unwrap_or_default(), s, with, span, &only).await
}
/// What a report or widget shows, narrowed by `with`. Built-in reports take a period and `only` instead.
pub async fn table(tx: &mut Tx, s: &Value, with: Vec<Value>, span: Option<(NaiveDate, NaiveDate)>, only: &reports::Only) -> Result<Value> {
    let o = org(tx).await?; let source = s["query"]["source"].as_str().or(s["source"].as_str()).unwrap_or_default();
    let mut out = if let Some(name) = s["report"]["name"].as_str() {
        reports::build(tx, name, reports::Q::of(span, s["report"]["group_by"].as_str(), only)).await?
    } else if !s["query"].is_null() {
        let mut q = s["query"].clone(); q["filter"] = all(&with, &s["query"]["filter"]); query::run(tx, &serde_json::from_value(q).map_err(|e| Error::Bad(e.to_string()))?).await?
    } else if let Some(res) = registry::get(source) {
        let q = crud::ListQ { filter: Some(all(&with, &s["filter"]).to_string()), sort: s["sort"].as_str().map(Into::into), limit: Some(s["limit"].as_i64().unwrap_or(200).clamp(1, 500)), ..Default::default() };
        let found = crud::list(tx, res, &q).await?; let mut keys: Vec<&str> = vec![res.title];
        keys.extend(s["columns"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|k| *k != res.title)); if keys.len() == 1 { keys.extend(res.fields.iter().map(|f| f.name).filter(|k| *k != res.title).take(5)); }
        let rows: Vec<Value> = found["data"].as_array().into_iter().flatten().map(|x| Value::Object(keys.iter().map(|k| (k.to_string(), if x["_labels"][*k].is_null() { x[*k].clone() } else { x["_labels"][*k].clone() })).collect::<Map<_, _>>())).collect();
        json!({"columns": keys.iter().map(|k| json!({"key": k, "label": super::fields::humanise(k)})).collect::<Vec<_>>(), "rows": rows})
    } else if !source.is_empty() {
        // Tasks and boards: the same rows a figure opens to, with names in place of ids.
        let q: query::Query = serde_json::from_value(json!({"source": source, "measure": {"agg": "count"}, "filter": all(&with, &s["filter"])})).map_err(|e| Error::Bad(e.to_string()))?; let mut columns: Vec<String> = s["columns"].as_array().into_iter().flatten().filter_map(|c| c.as_str().map(String::from)).collect(); if !columns.is_empty() && !columns.iter().any(|c| c == "name") { columns.insert(0, "name".into()); }
        let d = super::drill::query_drill(tx, &q, &super::drill::Ask { columns, sort: s["sort"].as_str().map(Into::into), limit: Some(s["limit"].as_i64().unwrap_or(200).clamp(1, 500)), ..Default::default() }).await?; json!({"columns": d["columns"], "rows": d["rows"]})
    } else { return bad("Open this report in Keystead to see it"); };
    if let Some((a, z)) = span { out["from"] = json!(a); out["to"] = json!(z); }
    out["currency"] = json!(o.base); Ok(out)
}
async fn load(tx: &mut Tx, id: Uuid) -> Result<Value> { crud::fetch(tx, crud::resource("saved_reports")?, id).await }
#[derive(serde::Deserialize)] struct RunQ { #[serde(default)] evidence: bool }
async fn run_h(ctx: Ctx, Path(id): Path<Uuid>, Params(p): Params<RunQ>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let r = load(&mut tx, id).await?; let mut v = compute(&mut tx, &r).await?; if !p.evidence { return Ok(Json(v)); }
    let about = evidence::About { kind: "report", title: r["name"].as_str().unwrap_or_default().into(), metric: None, again: ("GET", format!("/saved_reports/{id}/run?evidence=true"), Value::Null) };
    v["evidence"] = match r["settings"]["report"]["name"].as_str() { Some(n) => evidence::of_report(&mut tx, n, &super::fields::humanise(&n.replace('-', "_")), &v, about).await?, None => { let q = asked(&mut tx, &r).await?; evidence::of_query(&mut tx, &q, &v, about).await? } }; Ok(Json(v))
}

fn grouped(d: Decimal, places: usize) -> String {
    let s = format!("{:.places$}", d.abs().round_dp(places as u32)); let (a, b) = s.split_once('.').unwrap_or((&s, "")); let n = a.len();
    let a: String = a.chars().enumerate().flat_map(|(i, c)| (i > 0 && (n - i) % 3 == 0).then_some(',').into_iter().chain([c])).collect();
    format!("{}{a}{}{b}", if d.is_sign_negative() && !d.is_zero() { "-" } else { "" }, if b.is_empty() { "" } else { "." })
}
pub fn cell(v: &Value, format: &str, currency: &str) -> String {
    match (dec(v), format) {
        (Some(d), "money") => format!("{} {currency}", grouped(d, 2)), (Some(d), "percent") => format!("{}%", d.round_dp(1).normalize()),
        (Some(d), "minutes") => { let m = d.round_dp(0).normalize().to_string().parse::<i64>().unwrap_or(0); format!("{}:{:02}", m / 60, m % 60) }
        (Some(d), "number" | "hours") => grouped(d, d.round_dp(2).normalize().scale().min(2) as usize),
        _ => match v { Value::Null | Value::Object(_) => String::new(), Value::String(s) => s.chars().take(200).collect(), Value::Array(a) => a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "), v => v.to_string() },
    }
}
/// Works it out as one person and queues their mail. Someone who may not see what it is about gets nothing.
async fn mail_to(tx: &mut Tx, id: Uuid, user: Uuid) -> Result<bool> {
    let Some(them) = platform::member(tx, user).await?.filter(|w| w.role != "guest") else { return Ok(false) };
    let me = platform::become_who(tx, them).await?; sqlx::query("savepoint reading").execute(&mut *tx.c).await?;
    // Their own rights also decide whether they may open it: a private report goes only to whoever made it.
    let got = match load(tx, id).await { Ok(r) => compute(tx, &r).await.map(|v| (r, v)), Err(e) => Err(e) };
    // The file is made with the same rights, and only for people who may export.
    let attach = got.as_ref().ok().and_then(|g| g.0["attach"].as_str()).filter(|a| *a != "none").map(String::from); let may = crate::security::policy(&mut tx.c, tx.who.org, Some(user)).await?.may("exports", &tx.who.role).is_ok(); let ask = export::Ask { what: "report".into(), id: Some(id), format: attach.clone().unwrap_or_default(), ..Default::default() };
    let sheet = if attach.is_some() && may { Some(export::gather(tx, &ask).await) } else { None };
    if got.is_err() || sheet.as_ref().is_some_and(Result::is_err) { sqlx::query("rollback to savepoint reading").execute(&mut *tx.c).await?; }
    platform::become_who(tx, me).await?;
    let (r, v) = match got { Ok(v) => v, Err(e) if e.parts().0.is_server_error() => return Err(e), Err(_) => return Ok(false) };
    let files = match sheet { Some(Ok(s)) => vec![export::keep(tx, &export::draw(s, export::options(&ask)?).await?, user).await?], Some(Err(e)) if e.parts().0.is_server_error() => return Err(e), _ => vec![] };
    let email: String = sqlx::query_scalar("select email from users where id = $1").bind(user).fetch_one(&mut *tx.c).await?;
    let cols: Vec<&Value> = v["columns"].as_array().into_iter().flatten().collect(); let rows = v["rows"].as_array().cloned().unwrap_or_default(); let currency = v["currency"].as_str().unwrap_or_default();
    let line = |x: &Value| cols.iter().map(|c| { let k = c["key"].as_str().unwrap_or_default(); let l = &x[format!("{k}_label")]; cell(if l.is_null() { &x[k] } else { l }, c["format"].as_str().unwrap_or("text"), currency) }).collect::<Vec<_>>();
    let head = cols.iter().map(|c| (c["label"].as_str().unwrap_or_default().to_string(), matches!(c["format"].as_str(), Some("money" | "number" | "percent" | "hours" | "minutes")))).collect(); let name = r["name"].as_str().unwrap_or("Report");
    let when = match (v["from"].as_str(), v["to"].as_str()) { (Some(a), Some(z)) => format!("{a} to {z}. "), _ => String::new() };
    let body = format!("{when}{}", match rows.len() { 0 => "There is nothing to report this time.".into(), n if n > 50 => format!("The first 50 of {n} lines."), _ => String::new() }); let url = mail::absolute(&platform::path_of("saved_report", id, None));
    mail::queue(tx, mail::Mail { to: &email, subject: name, heading: name, body: body.trim(), button: Some(("Open report", &url)), table: (!rows.is_empty()).then(|| (head, rows.iter().take(50).map(line).collect())), sensitive: false, related: Some(("saved_report", id)), files: &files, ..Default::default() }).await?;
    Ok(true)
}
/// Sends it to the caller now, so a schedule can be looked at before others get it.
async fn send_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; load(&mut tx, id).await?; let sent = mail_to(&mut tx, id, ctx.user).await?; tx.commit().await?;
    if sent { Ok(Json(json!({"sent": 1}))) } else { Err(not_found("Report")) }
}
/// Mails what is due. Each report is one transaction that moves its date first, so it goes out once however many servers run.
pub async fn run_due(app: &App) -> Result<usize> {
    let mut all = Tx::all_orgs(&app.pool).await?; let mut n = 0;
    let due: Vec<(Uuid, Uuid)> = sqlx::query_as("select org_id, id from saved_reports where every <> 'never' and deleted_at is null and next_send <= current_date + 1 and not org_held(org_id) order by next_send limit 500").fetch_all(&mut *all).await?; drop(all);
    for (o, id) in due {
        let r = async {
            let mut tx = Tx::begin(&app.pool, Who::system(o, "system")).await?; let org = org(&mut tx).await?;
            let row: Option<(String, Vec<Uuid>)> = sqlx::query_as("select every, recipients from saved_reports where id = $1 and deleted_at is null and next_send <= $2 for update skip locked").bind(id).bind(org.today).fetch_optional(&mut *tx.c).await?;
            let Some((every, people)) = row else { return Ok(0) }; let mut n = 0;
            sqlx::query("update saved_reports set next_send = $2 where id = $1").bind(id).bind(next(&every, org.today, org.week_start)).execute(&mut *tx.c).await?;
            if crate::agents::later::of(&mut tx, "saved_reports", id).await?.is_some() {
                let by: Option<Uuid> = sqlx::query_scalar("select a.user_id from agent_marks m join agents a on a.id = m.agent_id where m.kind = 'saved_reports' and m.object_id = $1").bind(id).fetch_optional(&mut *tx.c).await?;
                if crate::agents::later::still(&mut tx, by, "saved_reports", id, ("POST", "/saved_reports", &json!({"every": every}))).await?.is_err() { tx.commit().await?; return Ok(0); }
            }
            for p in people { n += mail_to(&mut tx, id, p).await? as usize; }
            tx.commit().await?; Ok::<_, Error>(n)
        }.await;
        match r { Ok(x) => n += x, Err(e) => tracing::error!(org = %o, report = %id, error = ?e, "sending a report failed") }
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn d(s: &str) -> NaiveDate { s.parse().unwrap() }
    #[test] fn dates() {
        let t = d("2026-12-23");
        for (p, a, z) in [("this_week", "2026-12-21", "2026-12-27"), ("last_month", "2026-11-01", "2026-11-30"), ("this_quarter", "2026-10-01", "2026-12-31"), ("last_quarter", "2026-07-01", "2026-09-30"), ("this_year", "2026-01-01", "2026-12-31"), ("last_30", "2026-11-24", "2026-12-23")] { assert_eq!(span(&json!({"period": p}), t, 1), Some((d(a), d(z))), "{p}"); }
        assert_eq!(span(&json!({}), t, 1), None); assert_eq!((next("day", t, 1), next("week", t, 1), next("month", t, 1), next("never", t, 1)), (Some(d("2026-12-24")), Some(d("2026-12-28")), Some(d("2027-01-01")), None));
    }
    #[test] fn figures() {
        for (v, f, want) in [(json!("-1234567.5"), "money", "-1,234,567.50 EUR"), (json!(95), "minutes", "1:35"), (json!(12.5), "percent", "12.5%"), (json!(1000), "number", "1,000"), (json!("2026-01"), "date", "2026-01")] { assert_eq!(cell(&v, f, "EUR"), want); }
    }
}
