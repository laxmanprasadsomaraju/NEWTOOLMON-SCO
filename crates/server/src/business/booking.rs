//! Booking links: a page on which somebody without an account picks a free time.
//!
//! What a page may use is worked out by the system; what it writes is written with the owner's own rights, so a link
//! stops working when its owner leaves or loses access. The page learns free times and nothing about the others.
use super::{free, rules, util::notify};
use crate::{agreements::public::org as sender, auth::valid_email, crud, ctx::{App, Ctx, Tx, Who, new_token}, error::{Error, Result, bad, field, not_found}, platform::{self, calendar::Cal, limits::Client, mail::{self, Mail, Purpose}}};
use axum::{Json, Router, extract::{Path, Query, State}, http::{StatusCode, header}, response::{IntoResponse, Response}, routing::{get, post}};
use chrono::{DateTime, Datelike, Days, NaiveDate, NaiveTime, TimeDelta, Utc};
use chrono_tz::Tz;
use keystead_core::{caps::{Access, Module}, ical, slots::{self, Span}};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new().route("/calendar/booking-links", get(list_h).post(add_h)).route("/calendar/booking-links/{id}", get(one_h).patch(change_h).delete(remove_h))
        .route("/public/booking/{token}", get(page_h).post(book_h)).route("/public/booked/{token}", get(booked_h)).route("/public/booked/{token}/move", post(move_h)).route("/public/booked/{token}/cancel", post(cancel_h)).route("/public/booked/{token}/calendar.ics", get(ics_h))
}

// ── for the owner ──

const SHOWN: &str = "jsonb_build_object('id', l.id, 'name', l.name, 'about', l.about, 'place', l.place, 'enabled', l.enabled, 'minutes', l.minutes, 'before_minutes', l.before_minutes, 'after_minutes', l.after_minutes, 'notice_minutes', l.notice_minutes, 'days_ahead', l.days_ahead, 'hours', l.hours, 'url', $1 || l.token,
    'bookings', (select coalesce(jsonb_agg(jsonb_build_object('id', b.id, 'activity_id', a.id, 'name', b.name, 'email', b.email, 'note', b.note, 'start', a.starts_at, 'end', a.ends_at) order by a.starts_at), '[]') from booked_meetings b join activities a on a.id = b.activity_id and a.deleted_at is null where b.link_id = l.id and a.ends_at > now()))";
fn base(app: &App) -> &str { app.cfg.public_url.trim_end_matches('/') }
/// Only people inside, and only those who may write meetings: the page writes with their rights.
fn may(who: &Who) -> Result<()> { who.need(Module::Time, Access::Read)?; who.need(Module::Crm, Access::Write)?; if who.role == "guest" { return Err(Error::Forbidden("Booking links are for people inside the organisation".into())); } Ok(()) }
async fn shown(tx: &mut Tx, app: &App, id: Uuid) -> Result<Value> { sqlx::query_scalar(&format!("select {SHOWN} from booking_links l where l.id = $2 and l.user_id = cur_user() and l.deleted_at is null")).bind(format!("{}/book/", base(app))).bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Booking link")) }
async fn list_h(ctx: Ctx) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; may(&tx.who)?;
    let v: Vec<Value> = sqlx::query_scalar(&format!("select {SHOWN} from booking_links l where l.user_id = cur_user() and l.deleted_at is null order by l.created_at, l.id")).bind(format!("{}/book/", base(&ctx.app))).fetch_all(&mut *tx.c).await?; Ok(Json(json!({"data": v})))
}
async fn one_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; may(&tx.who)?; Ok(Json(shown(&mut tx, &ctx.app, id).await?)) }

#[derive(Default, Deserialize)] #[serde(default, deny_unknown_fields)] struct Set {
    name: Option<String>, about: Option<String>, place: Option<String>, enabled: Option<bool>, minutes: Option<i32>, before_minutes: Option<i32>, after_minutes: Option<i32>, notice_minutes: Option<i32>, days_ahead: Option<i32>,
    /// Weekday (mon … sun) to a list of [from, to]. An empty object: the owner's own working hours.
    hours: Option<Value>,
}
const DAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
fn clock(s: &str) -> Option<NaiveTime> { NaiveTime::parse_from_str(s, "%H:%M").ok() }
/// The hours of one weekday, as given.
fn hours_of(h: &Value, day: &str) -> Vec<(NaiveTime, NaiveTime)> { h[day].as_array().into_iter().flatten().filter_map(|p| Some((clock(p[0].as_str()?)?, clock(p[1].as_str()?)?))).collect() }
impl Set {
    fn check(&self) -> Result<()> {
        if self.name.as_ref().is_some_and(|n| n.trim().is_empty() || n.chars().count() > 120) { return field("name", "Give it a name of up to 120 characters"); }
        if self.about.as_ref().is_some_and(|n| n.chars().count() > 2000) { return field("about", "Use up to 2000 characters"); }
        if self.place.as_ref().is_some_and(|n| n.chars().count() > 500) { return field("place", "Use up to 500 characters"); }
        for (k, v, lo, hi) in [("minutes", self.minutes, 5, 480), ("before_minutes", self.before_minutes, 0, 240), ("after_minutes", self.after_minutes, 0, 240), ("notice_minutes", self.notice_minutes, 0, 86400), ("days_ahead", self.days_ahead, 1, 365)] { if v.is_some_and(|v| !(lo..=hi).contains(&v)) { return field(k, format!("Between {lo} and {hi}")); } }
        let Some(h) = &self.hours else { return Ok(()) }; let Some(m) = h.as_object() else { return field("hours", "Give each weekday (mon to sun) a list of [from, to]") };
        for (d, l) in m { let n = l.as_array().map_or(0, Vec::len); let got = hours_of(h, d); if !DAYS.contains(&d.as_str()) || !l.is_array() || n > 6 || got.len() != n || got.iter().any(|(a, b)| a >= b) { return field("hours", "Give each weekday (mon to sun) a list of [from, to], like [\"09:00\", \"12:00\"]"); } }
        if !m.is_empty() && DAYS.iter().all(|d| hours_of(h, d).is_empty()) { return field("hours", "Leave at least one day open"); }
        Ok(())
    }
}
async fn add_h(ctx: Ctx, Json(b): Json<Set>) -> Result<(StatusCode, Json<Value>)> {
    ctx.may("links")?; let mut tx = ctx.tx().await?; may(&tx.who)?; b.check()?; let Some(name) = b.name.as_deref().map(str::trim) else { return field("name", "Give it a name of up to 120 characters") };
    let n: i64 = sqlx::query_scalar("select count(*) from booking_links where user_id = cur_user() and deleted_at is null").fetch_one(&mut *tx.c).await?; if n >= 20 { return bad("You can have up to 20 booking links"); }
    let id: Uuid = sqlx::query_scalar("insert into booking_links (user_id, token, name) values (cur_user(), $1, $2) returning id").bind(new_token("bk_")).bind(name).fetch_one(&mut *tx.c).await?;
    save(&mut tx, id, &b).await?; crate::agents::later::mark(&mut tx, "booking_link", id).await?; platform::audit(&mut tx, "created", "booking_link", id, name, json!({})).await?; let v = shown(&mut tx, &ctx.app, id).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(v)))
}
async fn save(tx: &mut Tx, id: Uuid, b: &Set) -> Result<()> {
    sqlx::query("update booking_links set name = coalesce($2, name), about = case when $3::text is null then about else nullif(trim($3), '') end, place = case when $4::text is null then place else nullif(trim($4), '') end, enabled = coalesce($5, enabled), minutes = coalesce($6, minutes), before_minutes = coalesce($7, before_minutes), after_minutes = coalesce($8, after_minutes), notice_minutes = coalesce($9, notice_minutes), days_ahead = coalesce($10, days_ahead), hours = case when $11::jsonb is null then hours else nullif($11, '{}') end where id = $1")
        .bind(id).bind(b.name.as_deref().map(str::trim)).bind(&b.about).bind(&b.place).bind(b.enabled).bind(b.minutes).bind(b.before_minutes).bind(b.after_minutes).bind(b.notice_minutes).bind(b.days_ahead).bind(&b.hours).execute(&mut *tx.c).await?; Ok(())
}
async fn change_h(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Set>) -> Result<Json<Value>> {
    if b.enabled == Some(true) { ctx.may("links")?; }
    let mut tx = ctx.tx().await?; may(&tx.who)?; b.check()?; let old = shown(&mut tx, &ctx.app, id).await?; save(&mut tx, id, &b).await?; if ctx.who.agent.is_some() || b.enabled != Some(false) { crate::agents::later::mark(&mut tx, "booking_link", id).await?; }
    if b.enabled.is_some_and(|e| old["enabled"] != e) { platform::audit(&mut tx, "updated", "booking_link", id, old["name"].as_str().unwrap_or_default(), json!({"enabled": b.enabled})).await?; }
    let v = shown(&mut tx, &ctx.app, id).await?; tx.commit().await?; Ok(Json(v))
}
/// The page closes for good. What was booked stays in the calendar and can still be cancelled by its own link.
async fn remove_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> {
    let mut tx = ctx.tx().await?; let name: Option<String> = sqlx::query_scalar("delete from booking_links where id = $1 and user_id = cur_user() returning name").bind(id).fetch_optional(&mut *tx.c).await?;
    platform::audit(&mut tx, "deleted", "booking_link", id, &name.ok_or_else(|| not_found("Booking link"))?, json!({})).await?; tx.commit().await?; Ok(StatusCode::NO_CONTENT)
}

// ── for whoever has the link ──

#[derive(sqlx::FromRow)] struct Link { id: Uuid, user_id: Uuid, name: String, about: Option<String>, place: Option<String>, minutes: i32, before_minutes: i32, after_minutes: i32, notice_minutes: i32, days_ahead: i32, hours: Option<Value> }
#[derive(sqlx::FromRow)] struct Booked { id: Uuid, link_id: Option<Uuid>, activity_id: Uuid, user_id: Uuid, title: String, place: Option<String>, name: String, timezone: String, cancelled_at: Option<DateTime<Utc>>, starts_at: Option<DateTime<Utc>>, ends_at: Option<DateTime<Utc>>, gone: bool }
const BOOKED: &str = "select b.id, b.link_id, b.activity_id, b.user_id, b.title, b.place, b.name, b.timezone, b.cancelled_at, a.starts_at, a.ends_at, a.deleted_at is not null as gone from booked_meetings b join activities a on a.id = b.activity_id where b.token = $1";
/// Finds the organisation a token belongs to. A wrong token costs more, so nobody can go through them.
async fn enter(app: &App, client: &Client, table: &str, token: &str) -> Result<Tx> {
    app.limits.take("booking", &client.ip, 300, 900)?; let mut c = Tx::all_orgs(&app.pool).await?;
    let org: Option<Uuid> = sqlx::query_scalar(&format!("select org_id from {table} where token = $1 and deleted_at is null and org_gate(org_id, null)->>'links' <> 'nobody'")).bind(token).fetch_optional(&mut *c).await?; drop(c);
    let Some(org) = org else { app.limits.take("booking_unknown", &client.ip, 30, 900)?; return Err(not_found("Page")) }; Tx::begin(&app.pool, Who::system(org, "form")).await
}
/// The owner as they are now. None once they left or may no longer write meetings.
async fn owner(tx: &mut Tx, user: Uuid, link: Option<Uuid>) -> Result<Who> { let mut w = crate::agents::later::behind_if_on(tx, Some(user), "booking_link", link.unwrap_or_default()).await?.ok_or_else(|| not_found("Page"))?; w.source = tx.who.source; may(&w).map_err(|_| not_found("Page"))?; Ok(w) }
async fn link(tx: &mut Tx, by: &str, key: &str) -> Result<Link> {
    let l: Link = sqlx::query_as(&format!("select * from booking_links where {by}::text = $1 and enabled and deleted_at is null")).bind(key).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Page"))?; owner(tx, l.user_id, Some(l.id)).await?; Ok(l)
}
async fn host(tx: &mut Tx, user: Uuid) -> Result<String> { Ok(sqlx::query_scalar("select name from users where id = $1").bind(user).fetch_one(&mut *tx.c).await?) }

/// Every start this link offers in a stretch of time. `but` is the meeting being moved: its own time counts as free.
async fn open(tx: &mut Tx, l: &Link, a: DateTime<Utc>, z: DateTime<Utc>, but: Option<Uuid>) -> Result<Vec<DateTime<Utc>>> {
    let now = Utc::now(); let (a, z) = (a.max(now + TimeDelta::minutes(l.notice_minutes.into())), z.min(now + TimeDelta::days(l.days_ahead.into()))); if a >= z { return Ok(vec![]); }
    let tz = rules::zone(tx, l.user_id).await?; let (from, to) = (a.with_timezone(&tz).date_naive(), z.with_timezone(&tz).date_naive());
    let spans: Vec<Span> = match &l.hours {
        None => free::workdays(tx, l.user_id, from, to).await?.into_iter().map(|d| d.1).collect(),
        // The link's own hours hold on any day but holidays; days off are taken out with everything else.
        Some(h) => { let shut: Vec<NaiveDate> = sqlx::query_scalar("select day from people_days($2, $3) where user_id = $1 and (holiday_name is not null or off > 0)").bind(l.user_id).bind(from).bind(to).fetch_all(&mut *tx.c).await?;
            from.iter_days().take_while(|d| *d <= to).filter(|d| !shut.contains(d)).flat_map(|d| hours_of(h, DAYS[d.weekday().num_days_from_monday() as usize]).into_iter().map(move |(s, e)| (ical::local(tz, d.and_time(s)), ical::local(tz, d.and_time(e))))).collect() }
    };
    let (before, after) = (TimeDelta::minutes(l.before_minutes.into()), TimeDelta::minutes(l.after_minutes.into())); let busy = free::taken(tx, l.user_id, a - before, z + after + TimeDelta::days(1), but).await?;
    let left = slots::without(&slots::merged(spans), &slots::merged(busy.into_iter().map(|(s, e)| (s - after, e + before)).collect()));
    Ok(slots::starts(&left, l.minutes.into(), if l.minutes % 30 == 0 { 30 } else { 15 }, a).into_iter().filter(|s| *s < z).collect())
}
#[derive(Default, Deserialize)] #[serde(default)] struct When { from: Option<NaiveDate>, to: Option<NaiveDate>, timezone: Option<String> }
fn zone(t: Option<&str>) -> Tz { t.and_then(|t| t.parse().ok()).unwrap_or(Tz::UTC) }
fn last_day(l: &Link, q: &When) -> NaiveDate { (Utc::now() + TimeDelta::days(l.days_ahead.into())).with_timezone(&zone(q.timezone.as_deref())).date_naive() }
async fn times(tx: &mut Tx, l: &Link, q: &When, but: Option<Uuid>) -> Result<Value> {
    let tz = zone(q.timezone.as_deref()); let from = q.from.unwrap_or_else(|| Utc::now().with_timezone(&tz).date_naive()); let to = q.to.unwrap_or(from + Days::new(30)); if to < from || (to - from).num_days() > 62 { return field("to", "Look at up to two months at once"); }
    let v = open(tx, l, ical::local(tz, from.and_time(NaiveTime::MIN)), ical::local(tz, (to + Days::new(1)).and_time(NaiveTime::MIN)), but).await?; Ok(json!(v))
}
async fn page_h(State(app): State<App>, client: Client, Path(token): Path<String>, Query(q): Query<When>) -> Result<Json<Value>> {
    let mut tx = enter(&app, &client, "booking_links", &token).await?; let l = link(&mut tx, "token", &token).await?; let slots = times(&mut tx, &l, &q, None).await?;
    Ok(Json(json!({"org": sender(&mut tx).await?, "host": host(&mut tx, l.user_id).await?, "name": l.name, "about": l.about, "minutes": l.minutes, "until": last_day(&l, &q), "slots": slots})))
}

#[derive(Deserialize)] struct Fill { start: DateTime<Utc>, name: String, email: String, #[serde(default)] note: String, #[serde(default)] timezone: String }
/// One at a time for each owner, and only a time that is still free after the wait.
async fn claim(tx: &mut Tx, l: &Link, start: DateTime<Utc>, but: Option<Uuid>) -> Result<DateTime<Utc>> {
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('booking:' || $1::text, 0))").bind(l.user_id).execute(&mut *tx.c).await?;
    if !open(tx, l, start, start + TimeDelta::minutes(1), but).await?.contains(&start) { return Err(Error::Conflict("That time is no longer free. Choose another one.".into())); }
    Ok(start + TimeDelta::minutes(l.minutes.into()))
}
async fn book_h(State(app): State<App>, client: Client, Path(token): Path<String>, Json(b): Json<Fill>) -> Result<(StatusCode, Json<Value>)> {
    let (name, email, note) = (b.name.trim(), b.email.trim().to_lowercase(), b.note.trim()); if name.is_empty() || name.chars().count() > 200 || name.chars().any(char::is_control) { return field("name", "Enter your name"); }
    if !valid_email(&email) { return field("email", "Enter a valid email address"); }
    if note.chars().count() > 2000 { return field("note", "Use up to 2000 characters"); }
    let mut tx = enter(&app, &client, "booking_links", &token).await?; let l = link(&mut tx, "token", &token).await?;
    app.limits.take("booking_make", &client.ip, 10, 3600)?; app.limits.take("booking_mail", &email, 5, 3600)?; app.limits.take("booking_day", &l.id.to_string(), 100, 86400)?;
    let end = claim(&mut tx, &l, b.start, None).await?; let tz = zone(Some(&b.timezone)); let who = owner(&mut tx, l.user_id, Some(l.id)).await?; let sys = platform::become_who(&mut tx, who).await?;
    let (contact, company) = whom(&mut tx, name, &email).await?; let body = [Some(format!("Booked by {name} ({email})")), (!note.is_empty()).then(|| note.to_string()), l.place.clone()].into_iter().flatten().collect::<Vec<_>>().join("\n\n");
    let a = crud::insert(&mut tx, crud::resource("activities")?, json!({"kind": "meeting", "subject": format!("{}: {name}", l.name), "body": body, "starts_at": b.start, "ends_at": end, "owner_id": l.user_id, "contact_id": contact, "company_id": company})).await?;
    let activity = super::util::id(&a["id"]).ok_or_else(|| not_found("Meeting"))?; let own = new_token("bm_");
    sqlx::query("insert into booked_meetings (link_id, activity_id, user_id, token, title, place, name, email, note, timezone) values ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)").bind(l.id).bind(activity).bind(l.user_id).bind(&own).bind(&l.name).bind(&l.place).bind(name).bind(&email).bind(Some(note).filter(|n| !n.is_empty())).bind(tz.name()).execute(&mut *tx.c).await?;
    platform::become_who(&mut tx, sys).await?; write(&mut tx, activity, "booked").await?; say(&mut tx, l.user_id, activity, &format!("{name} booked “{}”", l.name), b.start, Some(note)).await?;
    let v = see(&mut tx, &own).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(v)))
}
/// The contact with this address, or a new one at the company that shares its domain. The visitor never learns which.
async fn whom(tx: &mut Tx, name: &str, email: &str) -> Result<(Option<Uuid>, Option<Uuid>)> {
    if let Some((c, y)) = sqlx::query_as::<_, (Uuid, Option<Uuid>)>("select id, company_id from contacts where lower(email) = $1 and deleted_at is null order by created_at limit 1").bind(email).fetch_optional(&mut *tx.c).await? { return Ok((Some(c), y)); }
    let at = email.split_once('@').map(|x| x.1).unwrap_or_default();
    let company: Option<Uuid> = if super::suggest::FREE.contains(&at) { None } else { sqlx::query_scalar("select id from (select y.id, 0 o from companies y where y.deleted_at is null and split_part(lower(y.email), '@', 2) = $1 union all select y.id, 1 from contacts c join companies y on y.id = c.company_id and y.deleted_at is null where c.deleted_at is null and split_part(lower(c.email), '@', 2) = $1) x order by o, id limit 1").bind(at).fetch_optional(&mut *tx.c).await? };
    let (first, last) = name.split_once(' ').unwrap_or((name, "")); let made = crud::insert(tx, crud::resource("contacts")?, json!({"first_name": first, "last_name": last.trim(), "email": email, "company_id": company})).await;
    // An address that is on file where the owner can't see it is no reason to turn the visitor away.
    match made { Ok(v) => Ok((super::util::id(&v["id"]), company)), Err(Error::Conflict(_) | Error::Field { .. }) => Ok((None, company)), Err(e) => Err(e) }
}
async fn booked(tx: &mut Tx, token: &str) -> Result<Booked> { sqlx::query_as(BOOKED).bind(token).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Booking")) }
impl Booked { fn over(&self) -> bool { self.gone || self.cancelled_at.is_some() } fn past(&self) -> bool { self.starts_at.is_none_or(|s| s <= Utc::now()) } }
async fn see(tx: &mut Tx, token: &str) -> Result<Value> {
    let b = booked(tx, token).await?; let live = match b.link_id { Some(i) => link(tx, "id", &i.to_string()).await.is_ok(), None => false }; let status = if b.over() { "cancelled" } else if b.past() { "past" } else { "booked" };
    Ok(json!({"org": sender(tx).await?, "host": host(tx, b.user_id).await?, "token": token, "name": b.title, "place": b.place.as_ref().filter(|_| !b.over()), "start": b.starts_at, "end": b.ends_at, "guest": b.name, "timezone": b.timezone, "status": status, "can_move": status == "booked" && live, "can_cancel": status == "booked"}))
}
/// The booking, and the times it could move to when a stretch of days is asked for.
async fn booked_h(State(app): State<App>, client: Client, Path(token): Path<String>, Query(q): Query<When>) -> Result<Json<Value>> {
    let mut tx = enter(&app, &client, "booked_meetings", &token).await?; let mut v = see(&mut tx, &token).await?;
    if q.from.is_some() && v["can_move"] == true { let b = booked(&mut tx, &token).await?; let l = link(&mut tx, "id", &b.link_id.unwrap_or_default().to_string()).await?; v["slots"] = times(&mut tx, &l, &q, Some(b.activity_id)).await?; v["until"] = json!(last_day(&l, &q)); }
    Ok(Json(v))
}
#[derive(Deserialize)] struct Move { start: DateTime<Utc>, #[serde(default)] timezone: Option<String> }
fn still(b: &Booked) -> Result<()> { if b.over() { Err(Error::Conflict("This meeting was already cancelled".into())) } else if b.past() { Err(Error::Conflict("This meeting has already started".into())) } else { Ok(()) } }
async fn move_h(State(app): State<App>, client: Client, Path(token): Path<String>, Json(m): Json<Move>) -> Result<Json<Value>> {
    let mut tx = enter(&app, &client, "booked_meetings", &token).await?; app.limits.take("booking_change", &token, 10, 3600)?; let b = booked(&mut tx, &token).await?; still(&b)?;
    let l = link(&mut tx, "id", &b.link_id.unwrap_or_default().to_string()).await?; let end = claim(&mut tx, &l, m.start, Some(b.activity_id)).await?;
    // Somebody may have cancelled while this waited its turn.
    let b = booked(&mut tx, &token).await?; still(&b)?; if b.starts_at == Some(m.start) { return Ok(Json(see(&mut tx, &token).await?)); }
    if let Some(z) = m.timezone.as_deref().and_then(|z| z.parse::<Tz>().ok()) { sqlx::query("update booked_meetings set timezone = $2 where id = $1").bind(b.id).bind(z.name()).execute(&mut *tx.c).await?; }
    let who = owner(&mut tx, b.user_id, b.link_id).await?; let sys = platform::become_who(&mut tx, who).await?; crud::update(&mut tx, crud::resource("activities")?, b.activity_id, json!({"starts_at": m.start, "ends_at": end})).await?; platform::become_who(&mut tx, sys).await?;
    say(&mut tx, b.user_id, b.activity_id, &format!("{} moved “{}”", b.name, b.title), m.start, None).await?; let v = see(&mut tx, &token).await?; tx.commit().await?; Ok(Json(v))
}
#[derive(Default, Deserialize)] #[serde(default)] struct Stop { reason: String }
async fn cancel_h(State(app): State<App>, client: Client, Path(token): Path<String>, Json(s): Json<Stop>) -> Result<Json<Value>> {
    let why = s.reason.trim(); if why.chars().count() > 1000 { return field("reason", "Use up to 1000 characters"); }
    let mut tx = enter(&app, &client, "booked_meetings", &token).await?; app.limits.take("booking_change", &token, 10, 3600)?;
    sqlx::query("select 1 from booked_meetings where token = $1 for update").bind(&token).execute(&mut *tx.c).await?; let b = booked(&mut tx, &token).await?; still(&b)?;
    sqlx::query("update booked_meetings set cancelled_at = now() where id = $1").bind(b.id).execute(&mut *tx.c).await?;
    say(&mut tx, b.user_id, b.activity_id, &format!("{} cancelled “{}”", b.name, b.title), b.starts_at.unwrap_or_default(), Some(why)).await?;
    let who = owner(&mut tx, b.user_id, b.link_id).await?; let sys = platform::become_who(&mut tx, who).await?; crud::delete(&mut tx, crud::resource("activities")?, b.activity_id).await?; platform::become_who(&mut tx, sys).await?;
    let v = see(&mut tx, &token).await?; tx.commit().await?; Ok(Json(v))
}
async fn ics_h(State(app): State<App>, client: Client, Path(token): Path<String>) -> Result<Response> {
    let mut tx = enter(&app, &client, "booked_meetings", &token).await?; let b = booked(&mut tx, &token).await?; still(&b)?; let who = host(&mut tx, b.user_id).await?; let (Some(s), Some(e)) = (b.starts_at, b.ends_at) else { return Err(not_found("Booking")) };
    let mut c = Cal::new(); c.time(&b.activity_id.to_string(), &format!("{} with {who}", b.title), s, e, &format!("{}/booking/{token}", base(&app))); let text = c.end().replace("\r\nTRANSP:TRANSPARENT", "\r\nTRANSP:OPAQUE").replace("\r\nX-WR-CALNAME:My work", "");
    Ok(([(header::CONTENT_TYPE, "text/calendar; charset=utf-8"), (header::CONTENT_DISPOSITION, "attachment; filename=\"meeting.ics\""), (header::CACHE_CONTROL, "private, no-store")], text).into_response())
}

// ── telling both sides ──

fn when(s: DateTime<Utc>, e: Option<DateTime<Utc>>, tz: Tz) -> String { let a = s.with_timezone(&tz); format!("{}{} ({})", a.format("%A %-d %B %Y, %H:%M"), e.map(|e| format!(" to {}", e.with_timezone(&tz).format("%H:%M"))).unwrap_or_default(), tz.name().replace('_', " ")) }
async fn say(tx: &mut Tx, user: Uuid, activity: Uuid, title: &str, start: DateTime<Utc>, more: Option<&str>) -> Result<()> {
    let tz = rules::zone(tx, user).await?; let body = [Some(when(start, None, tz)), more.filter(|m| !m.is_empty()).map(str::to_string)].into_iter().flatten().collect::<Vec<_>>().join("\n");
    notify(tx, user, "booking", title, Some(&body), ("activity", activity), &format!("/calendar?date={}", start.with_timezone(&tz).date_naive())).await
}
#[derive(sqlx::FromRow)] struct Letter { id: Uuid, title: String, place: Option<String>, email: Option<String>, timezone: String, token: String, user_id: Uuid, starts_at: Option<DateTime<Utc>>, ends_at: Option<DateTime<Utc>> }
async fn write(tx: &mut Tx, activity: Uuid, what: &str) -> Result<()> {
    let l: Option<Letter> = sqlx::query_as("select b.id, b.title, b.place, b.email, b.timezone, b.token, b.user_id, a.starts_at, a.ends_at from booked_meetings b join activities a on a.id = b.activity_id where b.activity_id = $1").bind(activity).fetch_optional(&mut *tx.c).await?;
    let Some(l) = l else { return Ok(()) }; let (Some(to), Some(s)) = (&l.email, l.starts_at) else { return Ok(()) }; if s <= Utc::now() { return Ok(()); }
    let name = format!("{} with {}", l.title, host(tx, l.user_id).await?); let at = when(s, l.ends_at, zone(Some(&l.timezone))); let url = mail::absolute(&format!("/booking/{}", l.token)); let place = l.place.map(|p| format!("\n\n{p}")).unwrap_or_default(); let change = Some(("Change or cancel", url.as_str()));
    let (heading, body, button) = match what { "cancelled" => (format!("Cancelled: {name}"), format!("This meeting won't take place:\n{at}"), None), "moved" => (format!("New time: {name}"), format!("The meeting is on\n{at}{place}\n\nIf that doesn't suit you, choose another time or cancel."), change), _ => (format!("Booked: {name}"), format!("{at}{place}\n\nIf something comes up, you can choose another time or cancel."), change) };
    mail::queue(tx, Mail { to, subject: &heading, heading: &heading, body: &body, button, sensitive: true, related: Some(("booked_meeting", l.id)), purpose: Purpose::Transactional, ..Default::default() }).await?; Ok(())
}
/// Whoever moves or deletes a booked meeting, the person who booked it is told. Runs after every change to a meeting.
pub async fn changed(tx: &mut Tx, activity: Uuid, old: Option<&Value>, gone: bool) -> Result<()> {
    if gone { return write(tx, activity, "cancelled").await; }
    // Without an old row it is new, which has no booking yet, or out of the trash: then the meeting is on again.
    let Some(old) = old else { let n = sqlx::query("update booked_meetings set cancelled_at = null where activity_id = $1").bind(activity).execute(&mut *tx.c).await?.rows_affected(); return if n > 0 { write(tx, activity, "moved").await } else { Ok(()) } };
    let at = |k: &str| old[k].as_str().and_then(|s| s.parse::<DateTime<Utc>>().ok()); let (s, e): (Option<DateTime<Utc>>, Option<DateTime<Utc>>) = sqlx::query_as("select starts_at, ends_at from activities where id = $1").bind(activity).fetch_one(&mut *tx.c).await?;
    if at("starts_at") != s || at("ends_at") != e { write(tx, activity, "moved").await } else { Ok(()) }
}
