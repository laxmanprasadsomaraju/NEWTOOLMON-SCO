//! Reminders for time that isn't in yet: sent where people are, on days they work, until it is done.
use super::{timesheets, util::*};
use crate::{ctx::{App, Tx, Who}, error::{Error, Result, field}, platform::notify::{self, How, Notice}};
use chrono::{Days, NaiveDate, NaiveTime, Utc};
use chrono_tz::Tz;
use keystead_core::timesheet::period_of;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use uuid::Uuid;

/// `after_days`: from the period's last day, so 0 is that day itself and 1 the day after it.
#[derive(Debug, Clone, Deserialize)] #[serde(default, deny_unknown_fields)]
pub struct Settings { after_days: i64, at: String, repeat_days: i64, times: i32, escalate_after: Option<i32>, inbox: bool, email: bool, periods_back: i32 }
impl Default for Settings { fn default() -> Self { Settings { after_days: 1, at: "09:00".into(), repeat_days: 1, times: 3, escalate_after: None, inbox: true, email: true, periods_back: 2 } } }

pub fn before_write(tx: &Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    if !tx.who.manages() { return Err(Error::Forbidden("Only managers set reminders for time".into())); }
    let v = after(b, old, "settings"); let s: Settings = if v.is_null() { Settings::default() } else { match serde_json::from_value(v.clone()) { Ok(s) => s, Err(e) => return field("settings", format!("These settings can't be read: {e}")) } };
    if NaiveTime::parse_from_str(&s.at, "%H:%M").is_err() { return field("settings", "Use a time like 09:00"); }
    if !(-6..=31).contains(&s.after_days) || !(1..=14).contains(&s.repeat_days) || !(1..=10).contains(&s.times) || !(1..=8).contains(&s.periods_back) || s.escalate_after.is_some_and(|n| n < 1 || n > s.times) { return field("settings", "Remind up to 10 times, every 1 to 14 days, for up to 8 periods, and tell the manager after one of those"); }
    if !s.inbox && !s.email { return field("settings", "Choose the inbox, mail or both"); }
    let ok = after(b, old, "recipients").as_array().is_none_or(|a| a.iter().all(|r| matches!(r["kind"].as_str(), Some("user" | "team" | "role")) && r["id"].is_string()));
    if !ok { return field("recipients", "Name people, teams or roles: {\"kind\": \"team\", \"id\": \"…\"}"); }
    // A changed reminder looks again today.
    if old.is_some() { b.insert("ran".into(), json!({})); }
    Ok(())
}

type Row = (Uuid, String, Value, Value, Value);
/// Runs what is due everywhere. Each time zone is looked at once a day, after the hour the reminder names.
pub async fn run_due(app: &App) -> Result<usize> {
    let orgs: Vec<Uuid> = { let mut all = Tx::all_orgs(&app.pool).await?; sqlx::query_scalar("select distinct org_id from timesheet_reminders where enabled and deleted_at is null").fetch_all(&mut *all).await? };
    let mut n = 0;
    for org in orgs { let r = async { let mut tx = Tx::begin(&app.pool, Who::system(org, "system")).await?; let n = run(&mut tx).await?; tx.commit().await?; Ok::<_, Error>(n) }.await; match r { Ok(k) => n += k, Err(e) => tracing::error!(%org, error = ?e, "reminding people of their time failed") } }
    Ok(n)
}
async fn run(tx: &mut Tx) -> Result<usize> {
    let rows: Vec<Row> = sqlx::query_as("select id, about, recipients, settings, ran from timesheet_reminders where enabled and deleted_at is null for update skip locked").fetch_all(&mut *tx.c).await?; let mut n = 0;
    for (id, about, recipients, settings, mut ran) in rows {
        let s: Settings = serde_json::from_value(settings).unwrap_or_default(); let at = NaiveTime::parse_from_str(&s.at, "%H:%M").unwrap_or_default();
        let refs: Vec<(String, String)> = recipients.as_array().into_iter().flatten().filter_map(|r| Some((r["kind"].as_str()?.to_string(), r["id"].as_str()?.to_string()))).collect();
        let named = if refs.is_empty() { vec![] } else { notify::people(tx, &refs).await? };
        let people: Vec<(Uuid, Option<String>, String)> = sqlx::query_as("select m.user_id, u.timezone, o.timezone from memberships m join users u on u.id = m.user_id join orgs o on o.id = m.org_id where m.org_id = cur_org() and m.active and m.role <> 'guest' and ($1 or m.user_id = any($2))").bind(refs.is_empty()).bind(&named).fetch_all(&mut *tx.c).await?;
        let mut zones: BTreeMap<String, Vec<Uuid>> = BTreeMap::new(); for (u, own, org) in people { let z = own.filter(|z| z.parse::<Tz>().is_ok()).unwrap_or(org); zones.entry(z).or_default().push(u); }
        let mut changed = false;
        for (z, users) in zones {
            let now = Utc::now().with_timezone(&z.parse::<Tz>().unwrap_or(Tz::UTC)); let today = now.date_naive(); if now.time() < at || ran[&z] == json!(today) { continue; }
            ran[&z] = json!(today); changed = true; n += remind(tx, id, &about, &s, &users, today).await?;
        }
        if changed { sqlx::query("update timesheet_reminders set ran = $2 where id = $1").bind(id).bind(ran).execute(&mut *tx.c).await?; }
    }
    Ok(n)
}
async fn remind(tx: &mut Tx, reminder: Uuid, about: &str, s: &Settings, users: &[Uuid], today: NaiveDate) -> Result<usize> {
    let policy = super::rules::org_policy(tx).await?.period; let start = org(tx).await?.week_start; let mut n = 0; let (mut a, mut z) = period_of(today, policy, start);
    for _ in 0..=s.periods_back {
        if today >= z + chrono::TimeDelta::days(s.after_days) {
            // Nobody hears about it on a day off, for a period they didn't work in, or once it is in.
            let due: Vec<(Uuid, i32, Option<bool>)> = sqlx::query_as("select d.user_id, coalesce(n.sent, 0), n.escalated_at is not null from (select user_id, sum(capacity) want from people_days($3, $4) where user_id = any($2) group by 1 having sum(capacity) > 0) d
                left join timesheets t on t.user_id = d.user_id and t.week_start = $3 and t.deleted_at is null left join timesheet_nudges n on n.reminder_id = $1 and n.user_id = d.user_id and n.period_start = $3
                where coalesce(t.status, 'open') not in ('submitted','approved') and (select capacity from people_days($5, $5) x where x.user_id = d.user_id) > 0 and coalesce(n.sent, 0) < $6 and (n.last_at is null or person_date(d.user_id, n.last_at) + $7 <= $5)
                  and ($8 = 'unsubmitted' or coalesce((select sum(minutes) from time_entries e where e.user_id = d.user_id and e.date between $3 and $4 and e.deleted_at is null and e.status <> 'planned'), 0) < round(d.want * 60))").bind(reminder).bind(users).bind(a).bind(z).bind(today).bind(s.times).bind(s.repeat_days as i32).bind(about).fetch_all(&mut *tx.c).await?;
            for (u, sent, told) in due {
                timesheets::ask(tx, u, a, z, None, s.inbox, s.email).await?; n += 1; let sent = sent + 1; let up = s.escalate_after.is_some_and(|k| sent >= k) && told != Some(true);
                sqlx::query("insert into timesheet_nudges (reminder_id, user_id, period_start, sent, last_at, escalated_at) values ($1, $2, $3, $4, now(), case when $5 then now() end) on conflict (reminder_id, user_id, period_start) do update set sent = excluded.sent, last_at = now(), escalated_at = coalesce(timesheet_nudges.escalated_at, excluded.escalated_at)").bind(reminder).bind(u).bind(a).bind(sent).bind(up).execute(&mut *tx.c).await?;
                if up { escalate(tx, u, a, sent, s).await?; }
            }
        }
        let Some(before) = a.checked_sub_days(Days::new(1)) else { break }; (a, z) = period_of(before, policy, start);
    }
    Ok(n)
}
async fn escalate(tx: &mut Tx, user: Uuid, from: NaiveDate, sent: i32, s: &Settings) -> Result<()> {
    let to: Vec<Uuid> = sqlx::query_scalar("select coalesce(p.manager_id, m.user_id) from memberships m left join people_profiles p on p.user_id = $1 and p.deleted_at is null where m.org_id = cur_org() and m.active and m.role in ('owner','admin','manager') and m.user_id <> $1 group by 1").bind(user).fetch_all(&mut *tx.c).await?;
    let name: String = sqlx::query_scalar("select name from users where id = $1").bind(user).fetch_one(&mut *tx.c).await?;
    let title = format!("{name} hasn't submitted the time from {}", from.format("%-d %B")); let body = format!("They were reminded {sent} {}.", if sent == 1 { "time" } else { "times" });
    notify::send(tx, &to, Notice { kind: "timesheet", title: &title, body: Some(&body), object_type: "user", object_id: user }, How { at: Some(&format!("/time?tab=approvals&start={from}")), inbox: s.inbox, email: s.email, ..Default::default() }).await.map(|_| ())
}
