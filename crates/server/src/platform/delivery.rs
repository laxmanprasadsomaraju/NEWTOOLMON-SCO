//! How each person wants to be told: which kinds, by which channel, at what hours. And the way out of every mail.
use super::{mail::{self, Mail}, notify};
use crate::{ctx::{App, Ctx, Tx, Who}, error::{Error, Result, field, not_found}};
use axum::{Json, Router, extract::Path, http::StatusCode, routing::{get, post}};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Datelike, NaiveDate, NaiveTime, TimeDelta, Utc};
use chrono_tz::Tz;
use hmac::{Hmac, Mac};
use keystead_core::recur;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::Sha256;
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new().route("/notification-settings", get(mine).put(save_mine)).route("/org/notification-settings", get(ours).put(save_ours))
        .route("/notification-settings/stopped", get(stopped).post(resume)).route("/notifications/{id}/why", get(why)).route("/notifications/{id}/stop", post(stop))
        .route("/public/unsubscribe/{token}", get(unsubscribe_info).post(unsubscribe))
}

pub struct Kind { pub key: &'static str, pub label: &'static str, pub about: &'static str, /** now | digest | off */ email: &'static str }
const fn k(key: &'static str, label: &'static str, about: &'static str, email: &'static str) -> Kind { Kind { key, label, about, email } }
pub const KINDS: &[Kind] = &[
    k("mention", "Mentions", "Someone writes @you", "now"), k("assigned", "Assignments", "You become responsible for something", "now"), k("comment_assigned", "Assigned comments", "A comment is handed to you", "now"),
    k("comment", "Comments", "New comments on what you follow", "off"), k("approval", "Approvals", "Someone needs your yes or no, or answered yours", "now"), k("automation", "Automations", "What automations and workflows tell you", "now"),
    k("alert", "Alerts", "Alerts you or a manager set up", "now"), k("document", "Invoices and documents", "Overdue invoices, new recurring documents", "off"), k("decision", "Client decisions", "A client accepts, declines or signs", "off"),
    k("booking", "Bookings", "Somebody books, moves or cancels a meeting on one of your booking links", "now"), k("onboarding", "Onboarding", "Your first weeks, steps for people you help, and one summary a day of what is due", "now"), k("meeting", "Meetings", "A reminder before a meeting starts", "off"), k("timesheet", "Timesheets", "Weeks submitted, approved or sent back", "off"), k("time_off", "Time off", "Requests and their answers", "off"), k("client_message", "Client messages", "A client writes in their portal", "off"), k("privacy", "Privacy requests", "Someone asks about their data", "off"),
];
fn kind(key: &str) -> Option<&'static Kind> { KINDS.iter().find(|k| k.key == key) }

#[derive(Debug, Clone, Copy, PartialEq)] pub enum Email { Now, Digest, Off }
/// A person's choices over the organisation's defaults over ours.
#[derive(Clone)] pub struct Prefs { own: Value, org: Value, pub tz: Tz }
impl Prefs {
    pub async fn load(tx: &mut Tx, user: Uuid) -> Result<Prefs> {
        let (own, org, mine, theirs): (Value, Value, Option<String>, String) = sqlx::query_as("select coalesce(u.settings->'notifications', '{}'), coalesce(o.settings->'notifications', '{}'), u.timezone, o.timezone from users u, orgs o where u.id = $1 and o.id = cur_org()").bind(user).fetch_one(&mut *tx.c).await?;
        Ok(Prefs { own, org, tz: mine.as_deref().unwrap_or(&theirs).parse().or_else(|_| theirs.parse()).unwrap_or(Tz::UTC) })
    }
    fn part(&self, key: &str) -> &Value { if self.own[key].is_null() { &self.org[key] } else { &self.own[key] } }
    pub fn inbox(&self, key: &str) -> bool { [&self.own, &self.org].iter().find_map(|v| v[key]["inbox"].as_bool()).unwrap_or(true) }
    pub fn email(&self, key: &str) -> Email {
        // true and false are how this was stored before there was a digest.
        let read = |v: &Value| match v { Value::Bool(true) => Some(Email::Now), Value::Bool(false) => Some(Email::Off), Value::String(s) => match s.as_str() { "now" => Some(Email::Now), "digest" => Some(Email::Digest), "off" => Some(Email::Off), _ => None }, _ => None };
        [&self.own, &self.org].iter().find_map(|v| read(&v[key]["email"])).unwrap_or(match kind(key).map(|k| k.email) { Some("now") => Email::Now, _ => Email::Off })
    }
    /// The first moment from `now` on at which mail may go out: after a pause, outside quiet hours, on a working day.
    pub fn free_at(&self, now: DateTime<Utc>) -> DateTime<Utc> {
        let mut t = self.own["pause_until"].as_str().and_then(|s| s.parse::<DateTime<Utc>>().ok()).map_or(now, |p| p.max(now));
        let q = self.part("quiet");
        if q["on"] != true { return t; }
        let (from, to) = (time(&q["from"], (18, 0)), time(&q["to"], (8, 0)));
        let days: Vec<u64> = q["days"].as_array().map(|d| d.iter().filter_map(Value::as_u64).collect()).filter(|d: &Vec<u64>| !d.is_empty()).unwrap_or_else(|| vec![1, 2, 3, 4, 5]);
        for _ in 0..10 {
            let l = t.with_timezone(&self.tz); let c = l.time();
            let quiet = if from < to { from <= c && c < to } else if from > to { c >= from || c < to } else { false };
            if !quiet && days.contains(&u64::from(l.weekday().number_from_monday())) { return t; }
            // On to the next end of the quiet hours.
            let day = if c < to { l.date_naive() } else { l.date_naive() + TimeDelta::days(1) };
            t = crate::automation::worker::instant(self.tz, day.and_time(to));
        }
        t
    }
    pub fn next_digest(&self, now: DateTime<Utc>) -> DateTime<Utc> {
        let d = self.part("digest"); let at = time(&d["at"], (8, 0)); let weekly = d["every"] == "week"; let on = d["weekday"].as_u64().unwrap_or(1);
        let l = now.with_timezone(&self.tz);
        for n in 0..8 { let day: NaiveDate = l.date_naive() + TimeDelta::days(n); let t = crate::automation::worker::instant(self.tz, day.and_time(at)); if t > now && (!weekly || u64::from(day.weekday().number_from_monday()) == on) { return self.free_at(t); } }
        now + TimeDelta::days(1)
    }
    fn show(&self) -> Value {
        let word = |e: Email| match e { Email::Now => "now", Email::Digest => "digest", Email::Off => "off" };
        let or = |key: &str, d: Value| { let mut d = d; if let (Some(m), Some(v)) = (d.as_object_mut(), self.part(key).as_object()) { m.extend(v.clone()); } d };
        json!({"kinds": KINDS.iter().map(|k| json!({"key": k.key, "label": k.label, "about": k.about, "inbox": self.inbox(k.key), "email": word(self.email(k.key))})).collect::<Vec<_>>(),
            "digest": or("digest", json!({"every": "day", "at": "08:00", "weekday": 1})), "quiet": or("quiet", json!({"on": false, "from": "18:00", "to": "08:00", "days": [1, 2, 3, 4, 5]})), "pause_until": self.own["pause_until"], "timezone": self.tz.name()})
    }
}
fn time(v: &Value, or: (u32, u32)) -> NaiveTime { recur::time_of(&json!({"at": v}), "at", or).unwrap_or_else(|_| NaiveTime::from_hms_opt(or.0, or.1, 0).unwrap_or_default()) }

// ── choosing ──
/// {kinds: {<kind>: {inbox?, email?}}, digest?, quiet?, pause_until?}. Only what is sent changes.
fn accepted(b: &Map<String, Value>, old: &Value, own: bool) -> Result<Value> {
    let mut out = old.as_object().cloned().unwrap_or_default();
    let clock = |at: &str, v: &Value| if v.is_null() || v.is_string() && recur::time_of(&json!({"at": v}), "at", (0, 0)).is_ok() { Ok(()) } else { field(at, "Use a time such as 08:00") };
    let day = |v: &Value| v.as_u64().is_some_and(|d| (1..=7).contains(&d));
    for (key, v) in b {
        match key.as_str() {
            "kinds" => for (name, c) in v.as_object().ok_or_else(|| Error::Field { field: "kinds".into(), message: "Must be an object".into() })? {
                if kind(name).is_none() { return field(&format!("kinds.{name}"), "There is no such kind of notification"); }
                let mut now = out.get(name).and_then(Value::as_object).cloned().unwrap_or_default();
                for (ch, x) in c.as_object().into_iter().flatten() {
                    let ok = match ch.as_str() { "inbox" => x.is_boolean(), "email" => matches!(x.as_str(), Some("now" | "digest" | "off")), _ => false };
                    if !ok { return field(&format!("kinds.{name}.{ch}"), "inbox is true or false; email is now, digest or off"); }
                    now.insert(ch.clone(), x.clone());
                }
                out.insert(name.clone(), now.into());
            },
            "digest" => {
                if !matches!(v["every"].as_str(), None | Some("day" | "week")) { return field("digest.every", "Use day or week"); }
                if !v["weekday"].is_null() && !day(&v["weekday"]) { return field("digest.weekday", "1 is Monday, 7 is Sunday"); }
                clock("digest.at", &v["at"])?;
                out.insert(key.clone(), json!({"every": v["every"].as_str().unwrap_or("day"), "at": v["at"].as_str().unwrap_or("08:00"), "weekday": v["weekday"].as_u64().unwrap_or(1)}));
            }
            "quiet" => {
                clock("quiet.from", &v["from"])?; clock("quiet.to", &v["to"])?;
                let days = v["days"].as_array().cloned().unwrap_or_else(|| (1..6).map(Value::from).collect());
                if days.is_empty() || !days.iter().all(day) { return field("quiet.days", "Choose at least one working day"); }
                out.insert(key.clone(), json!({"on": v["on"] == true, "from": v["from"].as_str().unwrap_or("18:00"), "to": v["to"].as_str().unwrap_or("08:00"), "days": days}));
            }
            "pause_until" if own => {
                if !(v.is_null() || v.as_str().is_some_and(|s| s.parse::<DateTime<Utc>>().is_ok_and(|t| t < Utc::now() + TimeDelta::days(366)))) { return field("pause_until", "Pick a moment within the next year"); }
                out.insert(key.clone(), v.clone());
            }
            _ => return field(key, format!("Unknown setting `{key}`")),
        }
    }
    Ok(out.into())
}
async fn mine(ctx: Ctx) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; Ok(Json(Prefs::load(&mut tx, ctx.user).await?.show())) }
async fn save_mine(ctx: Ctx, Json(b): Json<Map<String, Value>>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    let old: Value = sqlx::query_scalar("select coalesce(settings->'notifications', '{}') from users where id = $1 for no key update").bind(ctx.user).fetch_one(&mut *tx.c).await?;
    sqlx::query("update users set settings = settings || jsonb_build_object('notifications', $2::jsonb) where id = $1").bind(ctx.user).bind(accepted(&b, &old, true)?).execute(&mut *tx.c).await?;
    retime(&mut tx, ctx.user).await?;
    let v = Prefs::load(&mut tx, ctx.user).await?.show();
    tx.commit().await?;
    Ok(Json(v))
}
/// Mail already waiting follows the new choices.
async fn retime(tx: &mut Tx, user: Uuid) -> Result<()> {
    let p = Prefs::load(tx, user).await?; let now = Utc::now();
    sqlx::query("update notification_mail set due_at = case when digest then $2 else $3 end where user_id = $1").bind(user).bind(p.next_digest(now)).bind(p.free_at(now)).execute(&mut *tx.c).await?;
    for k in KINDS { if p.email(k.key) == Email::Off { sqlx::query("delete from notification_mail where user_id = $1 and kind = $2").bind(user).bind(k.key).execute(&mut *tx.c).await?; } }
    Ok(())
}
async fn defaults(tx: &mut Tx) -> Result<Value> {
    let (org, tz): (Value, String) = sqlx::query_as("select coalesce(settings->'notifications', '{}'), timezone from orgs where id = cur_org()").fetch_one(&mut *tx.c).await?;
    Ok(Prefs { own: json!({}), org, tz: tz.parse().unwrap_or(Tz::UTC) }.show())
}
async fn ours(ctx: Ctx) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; tx.who.admin()?; Ok(Json(defaults(&mut tx).await?)) }
async fn save_ours(ctx: Ctx, Json(b): Json<Map<String, Value>>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.admin()?;
    let (old, name): (Value, String) = sqlx::query_as("select coalesce(settings->'notifications', '{}'), name from orgs where id = cur_org() for no key update").fetch_one(&mut *tx.c).await?;
    let new = accepted(&b, &old, false)?;
    sqlx::query("update orgs set settings = settings || jsonb_build_object('notifications', $1::jsonb) where id = cur_org()").bind(&new).execute(&mut *tx.c).await?;
    let org = tx.who.org;
    super::audit(&mut tx, "updated", "org", org, &name, json!({"changes": {"notification_defaults": {"from": old, "to": new}}})).await?;
    let v = defaults(&mut tx).await?;
    tx.commit().await?;
    Ok(Json(v))
}

// ── mail that waits ──
pub struct Line<'a> { pub kind: &'a str, pub title: &'a str, pub body: Option<&'a str>, pub object_type: &'a str, pub object_id: Uuid, pub url: &'a str, pub source: Option<(&'a str, Uuid)> }
/// Mails one person about something, now or when they want it.
pub async fn email(tx: &mut Tx, user: Uuid, address: &str, prefs: &Prefs, l: &Line<'_>, repeated: bool) -> Result<()> {
    let now = Utc::now();
    let (digest, due) = match prefs.email(l.kind) { Email::Off => return Ok(()), Email::Digest => (true, prefs.next_digest(now)), Email::Now => (false, prefs.free_at(now)) };
    // The same thing again within minutes goes out together instead of one by one.
    let due = if repeated && due <= now { now + TimeDelta::minutes(10) } else { due };
    if due > now {
        sqlx::query("insert into notification_mail (user_id, kind, title, body, object_type, object_id, url, source_type, source_id, digest, due_at) values ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)")
            .bind(user).bind(l.kind).bind(l.title).bind(l.body).bind(l.object_type).bind(l.object_id).bind(l.url).bind(l.source.map(|s| s.0)).bind(l.source.map(|s| s.1)).bind(digest).bind(due).execute(&mut *tx.c).await?;
        return Ok(());
    }
    let (url, out) = (mail::absolute(l.url), way_out(tx.who.org, user, Some(l.kind), l.source));
    let why = because(tx, l.kind, l.source).await?;
    mail::queue(tx, Mail { to: address, subject: l.title, heading: l.title, body: l.body.unwrap_or(""), button: Some(("Open", &url)), related: Some((l.object_type, l.object_id)), stop: Some((&why, &out)), ..Default::default() }).await?;
    Ok(())
}
#[derive(sqlx::FromRow)] struct Waiting { kind: String, title: String, body: Option<String>, object_type: String, object_id: Uuid, url: String, source_type: Option<String>, source_id: Option<Uuid>, digest: bool }
/// Sends what has waited long enough: one mail per person, with only what they may still see.
pub async fn run_due(app: &App) -> Result<usize> {
    let mut sent = 0;
    loop {
        let mut c = Tx::all_orgs(&app.pool).await?;
        let next: Option<(Uuid, Uuid)> = sqlx::query_as("select org_id, user_id from notification_mail where due_at <= now() order by due_at limit 1").fetch_optional(&mut *c).await?;
        drop(c);
        let Some((org, user)) = next else { return Ok(sent) };
        let mut tx = Tx::begin(&app.pool, Who::system(org, "system")).await?;
        // Deleting is the claim: a second server waits here and then finds nothing.
        let mut rows: Vec<Waiting> = sqlx::query_as("with gone as (delete from notification_mail where user_id = $1 and due_at <= now() returning *) select * from gone order by id").bind(user).fetch_all(&mut *tx.c).await?;
        if super::member(&mut tx, user).await?.is_none() { rows.clear(); }
        let mut lines: Vec<(Waiting, usize)> = vec![];
        for r in rows {
            if !super::visible_to(&mut tx, user, &r.object_type, r.object_id).await? { continue; }
            match lines.iter_mut().find(|(x, _)| x.kind == r.kind && x.object_id == r.object_id && x.source_id == r.source_id) { Some(l) => { l.1 += 1; l.0.title = r.title; l.0.body = r.body; } None => lines.push((r, 1)) }
        }
        if !lines.is_empty() {
            let to: String = sqlx::query_scalar("select email from users where id = $1").bind(user).fetch_one(&mut *tx.c).await?;
            if let [(l, 1)] = lines.as_slice() && !l.digest {
                let source = l.source_type.as_deref().zip(l.source_id);
                let (url, out) = (mail::absolute(&l.url), way_out(org, user, Some(&l.kind), source)); let why = because(&mut tx, &l.kind, source).await?;
                mail::queue(&mut tx, Mail { to: &to, subject: &l.title, heading: &l.title, body: l.body.as_deref().unwrap_or(""), button: Some(("Open", &url)), related: Some((&l.object_type, l.object_id)), stop: Some((&why, &out)), ..Default::default() }).await?;
            } else {
                let n: usize = lines.iter().map(|l| l.1).sum(); let heading = if n == 1 { "One update for you".to_string() } else { format!("{n} updates for you") };
                let list: Vec<(String, String, String)> = lines.iter().take(60).map(|(l, n)| (if *n > 1 { format!("{} (and {} more)", l.title, n - 1) } else { l.title.clone() }, l.body.clone().unwrap_or_default().chars().take(200).collect(), mail::absolute(&l.url))).collect();
                let url = mail::absolute("/inbox"); let out = way_out(org, user, None, None);
                mail::queue(&mut tx, Mail { to: &to, subject: &heading, heading: &heading, body: if lines.len() > 60 { "The first 60; the rest is in your inbox." } else { "" }, list, button: Some(("Open inbox", &url)), stop: Some(("You get this summary because of your notification settings.", &out)), ..Default::default() }).await?;
            }
            sent += 1;
        }
        tx.commit().await?;
    }
}

// ── why, and stop ──
async fn source_name(tx: &mut Tx, s: Option<(&str, Uuid)>) -> Result<Option<String>> {
    let Some((kind, id)) = s else { return Ok(None) };
    let table = match kind { "automation" => "automations", "alert" => "alerts", _ => return Ok(None) };
    Ok(sqlx::query_scalar(&format!("select name from {table} where id = $1")).bind(id).fetch_optional(&mut *tx.c).await?)
}
async fn because(tx: &mut Tx, key: &str, source: Option<(&str, Uuid)>) -> Result<String> {
    let name = source_name(tx, source).await?;
    Ok(match (key, name) {
        (_, Some(n)) if source.is_some_and(|s| s.0 == "alert") => format!("You get this because the alert \"{n}\" includes you."),
        (_, Some(n)) => format!("You get this because the automation \"{n}\" tells you."),
        ("mention", _) => "You get this because someone mentioned you.".into(), ("assigned" | "comment_assigned", _) => "You get this because it was assigned to you.".into(),
        ("comment", _) => "You get this because you follow this.".into(), ("approval", _) => "You get this because you are part of an approval.".into(),
        (k, _) => format!("You get this because {} are switched on for you.", kind(k).map_or("such notifications".into(), |k| k.label.to_lowercase())),
    })
}
#[derive(sqlx::FromRow)] struct Told { kind: String, object_type: Option<String>, object_id: Option<Uuid>, source_type: Option<String>, source_id: Option<Uuid> }
async fn told(tx: &mut Tx, id: Uuid) -> Result<Told> { sqlx::query_as("select kind, object_type, object_id, source_type, source_id from notifications where id = $1 and user_id = cur_user()").bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Notification")) }
async fn why(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    let t = told(&mut tx, id).await?; let source = t.source_type.as_deref().zip(t.source_id);
    let p = Prefs::load(&mut tx, ctx.user).await?; let label = kind(&t.kind).map_or(t.kind.as_str(), |k| k.label);
    let mut stops = vec![];
    if source.is_some() && source_name(&mut tx, source).await?.is_some() { stops.push(json!({"what": "source", "label": if source.is_some_and(|s| s.0 == "alert") { "Stop this alert for me" } else { "Nothing more from this automation" }})); }
    // A mention or an assignment gets through a mute, so offering one would promise too much.
    if t.object_id.is_some() && !matches!(t.kind.as_str(), "mention" | "assigned" | "comment_assigned") { stops.push(json!({"what": "object", "label": "Stop following this"})); }
    if p.email(&t.kind) != Email::Off { stops.push(json!({"what": "email", "label": format!("No more emails about {}", label.to_lowercase())})); }
    if p.inbox(&t.kind) { stops.push(json!({"what": "kind", "label": format!("Nothing at all about {}", label.to_lowercase())})); }
    Ok(Json(json!({"text": because(&mut tx, &t.kind, source).await?, "kind": t.kind, "kind_label": label, "stops": stops})))
}
#[derive(Deserialize)] struct Stop { what: String }
async fn stop(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Stop>) -> Result<StatusCode> {
    let mut tx = ctx.tx().await?;
    let t = told(&mut tx, id).await?;
    match b.what.as_str() {
        "source" | "object" => { let (Some(k), Some(i)) = (if b.what == "source" { (t.source_type, t.source_id) } else { (t.object_type, t.object_id) }) else { return field("what", "There is nothing to stop here") }; notify::mute(&mut tx, ctx.user, &k, i).await?; }
        "email" => set_kind(&mut tx, ctx.user, &t.kind, json!({"email": "off"})).await?,
        "kind" => set_kind(&mut tx, ctx.user, &t.kind, json!({"email": "off", "inbox": false})).await?,
        _ => return field("what", "Use source, object, email or kind"),
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
/// What this person stopped, so it can be taken back.
async fn stopped(ctx: Ctx) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    let rows: Vec<(String, Uuid)> = sqlx::query_as("select object_type, object_id from subscriptions where user_id = cur_user() and muted order by object_type, object_id limit 200").fetch_all(&mut *tx.c).await?;
    let mut out = vec![];
    for (kind, id) in rows {
        let title = match source_name(&mut tx, Some((&kind, id))).await? { Some(n) => n, None if super::visible(&mut tx, &kind, id).await? => super::title_of(&mut tx, &kind, id).await?, None => continue };
        if !title.is_empty() { out.push(json!({"object_type": kind, "object_id": id, "title": title})); }
    }
    Ok(Json(json!({"total": out.len(), "data": out})))
}
#[derive(Deserialize)] #[serde(deny_unknown_fields)] struct Resume { object_type: String, object_id: Uuid }
/// Needs no look at the object: whatever comes afterwards is checked when it is sent.
async fn resume(ctx: Ctx, Json(b): Json<Resume>) -> Result<StatusCode> {
    let mut tx = ctx.tx().await?;
    if sqlx::query("update subscriptions set muted = false where user_id = cur_user() and object_type = $1 and object_id = $2 and muted").bind(&b.object_type).bind(b.object_id).execute(&mut *tx.c).await?.rows_affected() == 0 { return Err(not_found("That")); }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
async fn set_kind(tx: &mut Tx, user: Uuid, key: &str, to: Value) -> Result<()> {
    let old: Value = sqlx::query_scalar("select coalesce(settings->'notifications', '{}') from users where id = $1 for no key update").bind(user).fetch_one(&mut *tx.c).await?;
    let mut b = Map::new(); b.insert("kinds".into(), json!({key: to}));
    sqlx::query("update users set settings = settings || jsonb_build_object('notifications', $2::jsonb) where id = $1").bind(user).bind(accepted(&b, &old, true)?).execute(&mut *tx.c).await?;
    sqlx::query("delete from notification_mail where user_id = $1 and kind = $2").bind(user).bind(key).execute(&mut *tx.c).await?;
    Ok(())
}

/// What an unsubscribe link stands for. It only ever makes things quieter, and only for the person it was sent to.
#[derive(Serialize, Deserialize)] struct Out { o: Uuid, u: Uuid, #[serde(default, skip_serializing_if = "Option::is_none")] k: Option<String>, #[serde(default, skip_serializing_if = "Option::is_none")] s: Option<(String, Uuid)>, /** A schedule and the address outside that it goes to. */ #[serde(default, skip_serializing_if = "Option::is_none")] x: Option<(Uuid, String)>, /** An email series that runs with a contact. */ #[serde(default, skip_serializing_if = "Option::is_none")] m: Option<Uuid> }
fn sign(body: &str) -> String {
    let key = mail::KEY.get().copied().unwrap_or_default();
    let mut m = match Hmac::<Sha256>::new_from_slice(&key) { Ok(m) => m, Err(_) => unreachable!("any length is a key") };
    m.update(b"unsubscribe:"); m.update(body.as_bytes()); URL_SAFE_NO_PAD.encode(m.finalize().into_bytes())
}
fn way_out(org: Uuid, user: Uuid, kind: Option<&str>, source: Option<(&str, Uuid)>) -> String {
    let body = URL_SAFE_NO_PAD.encode(json!(Out { o: org, u: user, k: kind.map(Into::into), s: source.map(|(k, i)| (k.into(), i)), x: None, m: None }).to_string());
    format!("{body}.{}", sign(&body))
}
/// For someone without an account who gets a dashboard regularly.
pub fn outside_way_out(org: Uuid, schedule: Uuid, address: &str) -> String { let body = URL_SAFE_NO_PAD.encode(json!(Out { o: org, u: Uuid::nil(), k: None, s: None, x: Some((schedule, address.into())), m: None }).to_string()); format!("{body}.{}", sign(&body)) }
/// For a contact who gets an email series.
pub fn series_way_out(org: Uuid, run: Uuid) -> String { let body = URL_SAFE_NO_PAD.encode(json!(Out { o: org, u: Uuid::nil(), k: None, s: None, x: None, m: Some(run) }).to_string()); format!("{body}.{}", sign(&body)) }
fn read(token: &str) -> Result<Out> {
    let bad = || not_found("That link");
    let (body, sig) = token.split_once('.').ok_or_else(bad)?;
    if !bool::from(subtle::ConstantTimeEq::ct_eq(sig.as_bytes(), sign(body).as_bytes())) { return Err(bad()); }
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(body).map_err(|_| bad())?).map_err(|_| bad())
}
fn hidden(email: &str) -> String { let (a, b) = email.split_once('@').unwrap_or((email, "")); format!("{}…@{b}", a.chars().take(1).collect::<String>()) }
async fn unsubscribe_info(axum::extract::State(app): axum::extract::State<App>, client: super::limits::Client, Path(token): Path<String>) -> Result<Json<Value>> {
    app.limits.take("unsubscribe", &client.ip, 60, 60)?;
    let out = read(&token)?; let mut tx = Tx::begin(&app.pool, Who::system(out.o, "system")).await?;
    if let Some(run) = out.m { let Some((_, email, org)) = crate::mailbox::series::contact_of(&mut tx, run).await? else { return Err(not_found("That link")) }; return Ok(Json(json!({"email": email.as_deref().map(hidden), "kind": null, "kind_label": null, "outside": true, "source": null, "from": org}))); }
    if let Some((s, a)) = &out.x { let name: Option<String> = sqlx::query_scalar("select d.name from dashboard_schedules s join dashboards d on d.id = s.dashboard_id where s.id = $1 and $2 = any(s.outside)").bind(s).bind(a).fetch_optional(&mut *tx.c).await?; return Ok(Json(json!({"email": hidden(a), "kind": null, "kind_label": null, "outside": true, "source": name}))); }
    let email: String = sqlx::query_scalar("select email from users where id = $1").bind(out.u).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("That link"))?;
    let source = out.s.as_ref().map(|(k, i)| (k.as_str(), *i));
    Ok(Json(json!({"email": hidden(&email), "kind": out.k, "kind_label": out.k.as_deref().and_then(kind).map(|k| k.label), "source": source_name(&mut tx, source).await?})))
}
#[derive(Deserialize, Default)] struct How { #[serde(default)] what: Option<String> }
/// Mail programs post here without a body (RFC 8058), which means this kind of mail.
async fn unsubscribe(axum::extract::State(app): axum::extract::State<App>, client: super::limits::Client, Path(token): Path<String>, body: axum::body::Bytes) -> Result<Json<Value>> {
    app.limits.take("unsubscribe", &client.ip, 60, 60)?;
    let out = read(&token)?; let b: How = serde_json::from_slice(&body).unwrap_or_default();
    let mut tx = Tx::begin(&app.pool, Who::system(out.o, "system")).await?;
    if let Some(run) = out.m { crate::mailbox::series::leave(&mut tx, run).await?; tx.commit().await?; return Ok(Json(json!({"stopped": "all"}))); }
    if let Some((s, a)) = &out.x { crate::insight::schedules::leave(&mut tx, *s, a).await?; tx.commit().await?; return Ok(Json(json!({"stopped": "all"}))); }
    if super::member(&mut tx, out.u).await?.is_none() { return Err(not_found("That link")); }
    let done = match (b.what.as_deref(), &out.k, &out.s) {
        (Some("source"), _, Some((k, i))) => { notify::mute(&mut tx, out.u, k, *i).await?; "source" }
        (Some("all"), ..) | (None, None, _) => { for k in KINDS { set_kind(&mut tx, out.u, k.key, json!({"email": "off"})).await?; } "all" }
        (None | Some("kind"), Some(k), _) => { set_kind(&mut tx, out.u, k, json!({"email": "off"})).await?; "kind" }
        _ => return field("what", "Use kind, source or all"),
    };
    tx.commit().await?;
    Ok(Json(json!({"stopped": done})))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(own: Value) -> Prefs { Prefs { own, org: json!({"mention": {"email": "digest"}}), tz: "Europe/Berlin".parse().unwrap() } }
    fn t(s: &str) -> DateTime<Utc> { s.parse().unwrap() }
    #[test]
    fn choices_layer() {
        assert_eq!((p(json!({})).email("mention"), p(json!({"mention": {"email": false}})).email("mention"), p(json!({})).email("assigned"), p(json!({})).email("comment")), (Email::Digest, Email::Off, Email::Now, Email::Off));
        assert!(p(json!({})).inbox("mention") && !p(json!({"mention": {"inbox": false}})).inbox("mention"));
    }
    #[test]
    fn quiet_hours_hold_until_a_working_morning() {
        let q = p(json!({"quiet": {"on": true, "from": "18:00", "to": "08:00", "days": [1, 2, 3, 4, 5]}}));
        assert_eq!(q.free_at(t("2026-01-07T10:00:00Z")), t("2026-01-07T10:00:00Z")); // Wednesday, 11:00
        assert_eq!(q.free_at(t("2026-01-07T19:00:00Z")), t("2026-01-08T07:00:00Z")); // evening → next morning
        assert_eq!(q.free_at(t("2026-01-09T19:00:00Z")), t("2026-01-12T07:00:00Z")); // Friday evening → Monday
        assert_eq!(p(json!({"pause_until": "2026-02-01T00:00:00Z"})).free_at(t("2026-01-07T10:00:00Z")), t("2026-02-01T00:00:00Z"));
    }
    #[test]
    fn digests_come_at_their_time() {
        assert_eq!(p(json!({})).next_digest(t("2026-01-07T10:00:00Z")), t("2026-01-08T07:00:00Z"));
        assert_eq!(p(json!({"digest": {"every": "week", "weekday": 5, "at": "09:30"}})).next_digest(t("2026-01-07T10:00:00Z")), t("2026-01-09T08:30:00Z"));
    }
    #[test]
    fn a_link_cant_be_made_up() {
        let l = way_out(Uuid::nil(), Uuid::nil(), Some("mention"), None);
        assert!(read(&l).is_ok_and(|o| o.k.as_deref() == Some("mention")));
        let other = URL_SAFE_NO_PAD.encode(json!({"o": Uuid::nil(), "u": Uuid::from_u128(1), "k": "mention"}).to_string());
        assert!(read(&format!("{other}.{}", l.split_once('.').unwrap().1)).is_err());
    }
}
