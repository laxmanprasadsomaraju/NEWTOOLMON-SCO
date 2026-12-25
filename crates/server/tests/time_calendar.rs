//! Calendar, connected calendars, suggestions, conflicts, submitting and reminding.
mod common;
#[path = "common/biz.rs"] mod biz;
use axum::{Router, http::{HeaderMap, Method, StatusCode}, routing::get};
use biz::id;
use chrono::{DateTime, Days, NaiveDate, TimeDelta, Utc};
use common::{T, boot};
use keystead_server::business::{feeds, reminders};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Told = Arc<Mutex<(String, u16, usize)>>;
/// A calendar on another server: its text, the status it answers with, and how often it was read in full.
async fn calendar(text: &str) -> (String, Told) {
    let s: Told = Arc::new(Mutex::new((text.into(), 200, 0))); let h = s.clone();
    let app = Router::new().route("/cal.ics", get(move |head: HeaderMap| { let h = h.clone(); async move { let mut s = h.lock().unwrap(); if s.1 != 200 { return (StatusCode::from_u16(s.1).unwrap(), HeaderMap::new(), String::new()); } let tag = format!("\"{}\"", s.0.len()); let mut out = HeaderMap::new(); out.insert("etag", tag.parse().unwrap()); if head.get("if-none-match").is_some_and(|t| *t == *tag) { return (StatusCode::NOT_MODIFIED, out, String::new()); } s.2 += 1; (StatusCode::OK, out, s.0.clone()) } }))
        .route("/moved.ics", get(|| async { (StatusCode::FOUND, [("location", "/cal.ics")]) })).route("/page", get(|| async { "<html>Sign in</html>" }));
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap(); let at = l.local_addr().unwrap(); tokio::spawn(async move { axum::serve(l, app).await.unwrap() }); (format!("http://{at}"), s)
}
fn stamp(t: DateTime<Utc>) -> String { t.format("%Y%m%dT%H%M%SZ").to_string() }
fn event(uid: &str, title: &str, a: DateTime<Utc>, minutes: i64, more: &str) -> String { format!("BEGIN:VEVENT\r\nUID:{uid}\r\nDTSTART:{}\r\nDTEND:{}\r\nSUMMARY:{title}\r\n{more}END:VEVENT\r\n", stamp(a), stamp(a + TimeDelta::minutes(minutes))) }
fn cal(events: &[String]) -> String { format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nX-WR-CALNAME:Work\r\n{}END:VCALENDAR\r\n", events.concat()) }
/// Last Monday at least a week ago, so everything in its week is over.
async fn monday(t: &T) -> NaiveDate { use chrono::Datelike; let d = t.today().await; d - Days::new(d.weekday().num_days_from_monday() as u64 + 7) }
fn at(d: NaiveDate, h: u32, m: u32) -> DateTime<Utc> { d.and_hms_opt(h, m, 0).unwrap().and_utc() }
fn rows(v: &Value) -> &Vec<Value> { v["data"].as_array().unwrap() }
fn kinds(v: &Value) -> Vec<&str> { v["issues"].as_array().unwrap().iter().map(|i| i["kind"].as_str().unwrap()).collect() }
async fn quiet(t: &T) { t.put("/time/policy", json!({"settings": {"gaps": "off"}})).await; }

async fn count(t: &T, q: &str) -> i64 { let mut tx = t.system().await; sqlx::query_scalar(q).fetch_one(&mut *tx.c).await.unwrap() }

#[tokio::test]
async fn a_connected_calendar_stays_private_and_up_to_date() {
    let t = boot().await; let m = t.member("mia", "member", &[]).await; let mon = monday(&t).await;
    let (url, server) = calendar(&cal(&[event("a", "Call with Globex", at(mon, 9, 0), 60, ""), event("b", "Doctor", at(mon, 11, 0), 30, "CLASS:PRIVATE\r\n"), event("c", "Lunch", at(mon, 12, 0), 30, "ATTENDEE;PARTSTAT=DECLINED:mailto:mia@example.com\r\n")])).await;
    for bad in ["not an address", "ftp://x.test/a.ics", "https://user:pw@x.test/a.ics"] { m.fails(Method::POST, "/calendar/sources", json!({"address": bad}), 422).await; }
    m.fails(Method::POST, "/calendar/sources", json!({"address": format!("{url}/page")}), 400).await;
    let s = m.post("/calendar/sources", json!({"address": format!("{url}/moved.ics")})).await; assert_eq!((&s["name"], &s["events"], &s["share"]), (&json!("Work"), &json!(3), &json!("busy"))); assert!(!s.to_string().contains("moved.ics"));
    // The address is unreadable in the database and out of reach for everybody else, the owner included.
    let raw: String = { let mut x = t.system().await; sqlx::query_scalar("select address from calendar_sources").fetch_one(&mut *x.c).await.unwrap() }; assert!(raw.starts_with("v1:"));
    assert!(rows(&t.get("/calendar/sources").await).is_empty()); t.fails(Method::PATCH, &format!("/calendar/sources/{}", id(&s)), json!({"share": "details"}), 404).await; t.fails(Method::DELETE, &format!("/calendar/sources/{}", id(&s)), Value::Null, 404).await; t.fails(Method::GET, "/r/calendar_events", Value::Null, 404).await;
    let path = format!("/calendar?from={mon}&to={mon}&user_ids={}&layers=events", m.user); let titles = |v: &Value| v["blocks"].as_array().unwrap().iter().map(|b| b["title"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    let mut own = titles(&m.get(&path).await); own.sort(); assert_eq!(own, ["Call with Globex", "Doctor"]);
    let seen = t.get(&path).await; assert_eq!(titles(&seen), ["Busy", "Busy"]); assert!(!seen.to_string().contains("Globex") && !seen.to_string().contains("Doctor"));
    m.patch(&format!("/calendar/sources/{}", id(&s)), json!({"share": "details"})).await; let mut seen = titles(&t.get(&path).await); seen.sort(); assert_eq!(seen, ["Busy", "Call with Globex"]);
    // Read again: unchanged, changed, gone, and back.
    assert_eq!(feeds::run_due(&t.app).await.unwrap(), 0); let due = "update calendar_sources set next_sync_at = now()";
    t.sql(due).await; assert_eq!(feeds::run_due(&t.app).await.unwrap(), 1); assert_eq!(server.lock().unwrap().2, 1);
    server.lock().unwrap().0 = cal(&[event("a", "Call with Globex, longer", at(mon, 9, 0), 90, "")]); t.sql(due).await; feeds::run_due(&t.app).await.unwrap(); assert_eq!(titles(&m.get(&path).await), ["Call with Globex, longer"]);
    server.lock().unwrap().1 = 404; t.sql(due).await; feeds::run_due(&t.app).await.unwrap(); let s = &rows(&m.get("/calendar/sources").await)[0].clone(); assert!(s["last_error"].as_str().unwrap().contains("no calendar") && s["events"] == 1, "{s}");
    server.lock().unwrap().1 = 200; let s = m.post(&format!("/calendar/sources/{}/sync", id(s)), Value::Null).await; assert!(s["last_error"].is_null());
    assert!(!t.get("/org/export").await.to_string().contains("Globex")); // The organisation's copy leaves private calendars out.
    m.del(&format!("/calendar/sources/{}", id(&s))).await; assert!(titles(&m.get(&path).await).is_empty());
}

#[tokio::test]
async fn meetings_become_time_once() {
    let t = boot().await; quiet(&t).await; let m = t.member("mia", "member", &[]).await; let mon = monday(&t).await; let c = t.company("Globex").await;
    t.post("/r/contacts", json!({"first_name": "Mina", "company_id": c["id"], "email": "mina@globex.test"})).await; let p = t.post("/r/projects", json!({"name": "Relaunch", "company_id": c["id"], "status": "active"})).await; let q = t.post("/r/projects", json!({"name": "Internal work", "status": "active"})).await;
    let (url, _) = calendar(&cal(&[event("a", "Weekly", at(mon, 9, 0), 60, "ATTENDEE;PARTSTAT=ACCEPTED:mailto:Eve@globex.test\r\n"), event("b", "Team stand-up", at(mon, 10, 0), 15, ""), event("c", "Gym", at(mon, 18, 0), 60, ""), event("maybe", "Maybe", at(mon, 13, 0), 60, "STATUS:TENTATIVE\r\n"), event("late", "Release", at(mon, 22, 0), 240, ""), event("next", "Later", Utc::now() + TimeDelta::hours(3), 60, "")])).await;
    m.post("/calendar/sources", json!({"address": url.clone() + "/cal.ics"})).await;
    // The same meeting is in the CRM too: it counts once.
    m.post("/r/activities", json!({"kind": "meeting", "subject": "weekly", "starts_at": at(mon, 9, 0), "ends_at": at(mon, 10, 0), "company_id": c["id"], "owner_id": m.user})).await;
    m.post("/time/rules", json!({"name": "Stand-ups", "match": {"words": ["stand-up"]}, "project_id": q["id"], "billable": false})).await; m.post("/time/rules", json!({"match": {"words": ["gym"]}, "skip": true})).await; m.fails(Method::POST, "/time/rules", json!({"match": {}, "skip": true}), 422).await;
    let path = format!("/time/suggestions?from={mon}&to={}", mon + Days::new(1)); let v = m.get(&path).await; let d = rows(&v);
    assert_eq!(d.iter().map(|s| (s["title"].as_str().unwrap(), s["project_name"].as_str())).collect::<Vec<_>>(), [("weekly", Some("Relaunch")), ("Team stand-up", Some("Internal work")), ("Release", None)]); assert_eq!(d[1]["why"], "Your rule “Stand-ups”");
    assert!(rows(&t.get(&path).await).is_empty()); assert_eq!(m.get("/r/time_entries").await["total"], 0); // nothing is written by looking
    let out = m.post("/time/log", json!({"all": true, "from": mon, "to": mon + Days::new(1)})).await; assert_eq!(out["logged"].as_array().unwrap().len(), 2); num!(out["logged"][0]["minutes"], 60); assert_eq!(out["logged"][1]["billable"], false);
    // Past midnight it becomes two entries, one for each day.
    let late = d[2]["origin"].clone(); let out = m.post("/time/log", json!({"entries": [{"origin": late, "project_id": p["id"]}]})).await; let l = out["logged"].as_array().unwrap(); assert_eq!(l.iter().map(|e| (e["date"].clone(), e["minutes"].clone())).collect::<Vec<_>>(), [(json!(mon), json!(120)), (json!(mon + Days::new(1)), json!(120))]);
    // Again, by several at once: nothing is logged twice.
    let mut set = tokio::task::JoinSet::new(); for _ in 0..4 { let (m, late) = (m.fork(), late.clone()); set.spawn(async move { m.post("/time/log", json!({"entries": [{"origin": late}]})).await }); } for r in set.join_all().await { assert_eq!((r["logged"].as_array().unwrap().len(), &r["skipped"][0]["reason"]), (0, &json!("Already logged"))); }
    assert_eq!(m.get("/r/time_entries").await["total"], 4); assert!(rows(&m.get(&path).await).is_empty());
    // Logged differently: a shorter one, and a stretch nobody planned.
    let entry = l[0]["id"].as_str().unwrap(); m.del(&format!("/r/time_entries/{entry}")).await; m.del(&format!("/r/time_entries/{}", l[1]["id"].as_str().unwrap())).await;
    let out = m.post("/time/log", json!({"entries": [{"origin": late, "minutes": 45, "note": "Watched it"}, {"started_at": at(mon, 14, 0), "ended_at": at(mon, 15, 30), "project_id": p["id"]}]})).await; num!(out["logged"][0]["minutes"], 45); num!(out["logged"][1]["minutes"], 90); assert_eq!(out["logged"][0]["ended_at"].as_str().unwrap().parse::<DateTime<Utc>>().unwrap(), at(mon, 22, 45));
    // Next week's stand-up is known already, and one that wasn't work goes away and comes back.
    m.post("/r/activities", json!({"kind": "call", "subject": "Watched it", "starts_at": at(mon + Days::new(1), 9, 0), "ends_at": at(mon + Days::new(1), 9, 30), "owner_id": m.user})).await; let v = m.get(&path).await; let o = rows(&v)[0]["origin"].clone();
    m.post("/time/skip", json!({"origins": [o]})).await; assert!(rows(&m.get(&path).await).is_empty()); m.post("/time/skip", json!({"origins": [o], "undo": true})).await; assert_eq!(rows(&m.get(&path).await).len(), 1);
}

#[tokio::test]
async fn bookings_and_plans_fill_the_sheet() {
    let t = boot().await; let mon = monday(&t).await; let p = t.post("/r/projects", json!({"name": "Site"})).await;
    t.post("/r/bookings", json!({"user_id": t.user, "project_id": p["id"], "start_date": mon, "end_date": mon + Days::new(6), "hours_per_day": 6})).await; t.post("/r/time_entries", json!({"project_id": p["id"], "date": mon, "minutes": 120})).await; let plan = t.post("/r/time_entries", json!({"project_id": p["id"], "date": mon + Days::new(1), "minutes": 60, "status": "planned", "note": "Draft"})).await;
    let v = t.get(&format!("/time/suggestions?from={mon}&to={}", mon + Days::new(6))).await; let got: Vec<_> = rows(&v).iter().map(|s| (s["kind"].as_str().unwrap(), s["minutes"].as_i64().unwrap())).collect(); assert_eq!(got, [("booking", 240), ("booking", 300), ("planned", 60), ("booking", 360), ("booking", 360), ("booking", 360)]);
    t.post("/time/log", json!({"all": true, "from": mon, "to": mon + Days::new(6)})).await; assert_eq!(t.reload("time_entries", &plan).await["status"], "confirmed"); let w = t.get(&format!("/time/week?start={mon}")).await; num!(w["minutes"], 30 * 60); assert!(w["suggestions"].as_array().unwrap().is_empty()); num!(w["expected_minutes"], 2400);
}

#[tokio::test]
async fn conflicts_are_settled_before_submitting() {
    let t = boot().await; quiet(&t).await; let m = t.member("mia", "member", &[]).await; let mon = monday(&t).await; let d = |n: u64| mon + Days::new(n);
    let e = async |note: &str, day: u64, a: u32, z: u32| m.post("/r/time_entries", json!({"note": note, "started_at": at(d(day), a, 0), "ended_at": at(d(day), z, 0)})).await;
    let (a, b) = (e("A", 0, 9, 12).await, e("B", 0, 11, 13).await); e("C", 1, 9, 17).await; let (_x, y) = (e("X", 2, 9, 12).await, e("Y", 2, 10, 11).await); t.post("/r/holidays", json!({"name": "Fair", "date": d(1)})).await;
    for (s, h) in [("One", 9), ("Two", 9)] { m.post("/r/activities", json!({"kind": "meeting", "subject": s, "starts_at": at(d(3), h, 0), "ends_at": at(d(3), h + 1, 0), "owner_id": m.user})).await; }
    let check = format!("/timesheets/check?start={mon}"); let v = m.get(&check).await; assert_eq!(kinds(&v), ["overlap", "day_off", "overlap", "meetings"]); assert_eq!(v["blocking"], 0); assert_eq!(v["suggestions"]["count"], 2);
    // Only a warning: it can be submitted, and whoever approves it reads what is open and why.
    let s = m.post("/timesheets/submit", json!({"week_start": mon, "reason": "Will fix it"})).await; assert_eq!((&s["status"], s["issues"].as_array().unwrap().len()), (&json!("submitted"), 4)); assert_eq!(s["issues"][0]["reason"], "Will fix it");
    t.put("/time/policy", json!({"settings": {"gaps": "off", "conflicts": "block"}})).await; let v = m.fails(Method::POST, "/timesheets/submit", json!({"week_start": mon}), 409).await; assert_eq!((&v["error"]["code"], v["error"]["issues"].as_array().unwrap().len()), (&json!("unsettled"), 4));
    let i = |v: &Value, n: usize| v["issues"][n]["key"].clone(); let settle = async |b: Value| m.post("/timesheets/settle", json!({"start": mon, "answers": [b]})).await;
    // Shared in half: 9–11:30 and 11:30–13.
    let v = settle(json!({"key": i(&v["error"], 0), "action": "split"})).await; num!(m.reload("time_entries", &a).await["minutes"], 150); num!(m.reload("time_entries", &b).await["minutes"], 90); assert_eq!(kinds(&v), ["day_off", "overlap", "meetings"]);
    m.fails(Method::POST, "/timesheets/settle", json!({"start": mon, "answers": [{"key": i(&v, 0), "action": "both_real"}]}), 422).await; m.fails(Method::POST, "/timesheets/settle", json!({"start": mon, "answers": [{"key": i(&v, 0), "action": "split"}]}), 422).await;
    let v = settle(json!({"key": i(&v, 0), "action": "both_real", "reason": "Go-live"})).await; assert_eq!(v["settled"][0]["reason"], "Go-live");
    // Y stays whole inside X, which goes on around it: 9–10 and 11–12.
    let v = settle(json!({"key": i(&v, 0), "action": "shorten", "keep": id(&y)})).await; assert_eq!(kinds(&v), ["meetings"]); num!(v["minutes"], 240 + 480 + 180);
    let keep = v["issues"][0]["about"][1]["origin"].clone(); let v = settle(json!({"key": i(&v, 0), "action": "keep_one", "keep": keep})).await; assert!(kinds(&v).is_empty()); assert_eq!(v["suggestions"]["count"], 1);
    let s = m.post("/timesheets/submit", json!({"week_start": mon})).await; assert_eq!((s["issues"].as_array().unwrap().len(), &s["issues"][0]["reason"]), (1, &json!("Go-live")));
    // An answer covers what it was given for. More time on the holiday asks again.
    m.post("/r/time_entries", json!({"note": "D", "date": d(1), "minutes": 30})).await; assert_eq!(kinds(&m.get(&check).await), ["day_off"]);
    m.fails(Method::GET, &format!("/timesheets/check?user_id={}", t.user), Value::Null, 403).await; assert_eq!(kinds(&t.get(&format!("{check}&user_id={}", m.user)).await), ["day_off"]);
}

#[tokio::test]
async fn managers_decide_the_rules() {
    let t = boot().await; let m = t.member("mia", "member", &[]).await; let mon = monday(&t).await; let p = t.post("/r/projects", json!({"name": "Strict"})).await; let team = t.post("/r/teams", json!({"name": "Studio"})).await;
    t.sql(&format!("insert into team_members (team_id, user_id) values ('{}', '{}')", id(&team), m.user)).await;
    m.fails(Method::PUT, "/time/policy", json!({"settings": {}}), 403).await; m.fails(Method::POST, "/r/time_policies", json!({"settings": {}}), 403).await; t.fails(Method::PUT, "/time/policy", json!({"settings": {"round_to": 7}}), 422).await; t.fails(Method::PUT, "/time/policy", json!({"settings": {"rounding": 15}}), 422).await; t.fails(Method::PUT, "/time/policy", json!({"team_id": team["id"], "settings": {"period": "month"}}), 422).await;
    t.put("/time/policy", json!({"settings": {"round_to": 15, "round_how": "up", "gaps": "off"}})).await; t.put("/time/policy", json!({"team_id": team["id"], "settings": {"max_day_minutes": 600}})).await; t.put("/time/policy", json!({"project_id": p["id"], "settings": {"require": ["note", "work_type"], "round_to": 30}})).await;
    let log = async |b: Value| m.post("/r/time_entries", b).await; num!(log(json!({"date": mon, "minutes": 16})).await["minutes"], 30); let e = log(json!({"date": mon, "minutes": 31, "project_id": p["id"]})).await; num!(e["minutes"], 60);
    let v = m.fails(Method::POST, "/r/time_entries", json!({"date": mon, "minutes": 540}), 422).await; assert_eq!(v["error"]["message"], format!("That would make 10 h 30 min on {mon}. The most for one day is 10 h.")); num!(t.post("/r/time_entries", json!({"date": mon, "minutes": 700})).await["minutes"], 705);
    let v = m.fails(Method::POST, "/timesheets/submit", json!({"week_start": mon}), 409).await; assert_eq!(v["error"]["issues"][0]["message"], "“Strict” needs a type of work and a note"); let w = t.get("/r/work_types").await["data"][0].clone(); m.patch(&format!("/r/time_entries/{}", id(&e)), json!({"note": "Done", "work_type_id": w["id"]})).await; m.post("/timesheets/submit", json!({"week_start": mon})).await;
    // Time from before the lock is only for managers.
    t.put("/time/policy", json!({"settings": {"lock_after_days": 2}})).await; m.fails(Method::POST, "/r/time_entries", json!({"date": mon, "minutes": 15}), 409).await; t.post("/r/time_entries", json!({"date": mon, "minutes": 15})).await;
    // A month at a time.
    t.put("/time/policy", json!({"settings": {"period": "month", "gaps": "off"}})).await; let s = t.post("/timesheets/submit", json!({"week_start": "2026-02-17"})).await; assert_eq!((&s["week_start"], &s["period_end"]), (&json!("2026-02-01"), &json!("2026-02-28")));
}

#[tokio::test]
async fn project_managers_and_managers_approve_in_turn() {
    let t = boot().await; quiet(&t).await; let (m, pm, boss) = (t.member("mia", "member", &[]).await, t.member("pam", "member", &[]).await, t.member("bo", "manager", &[]).await); let mon = monday(&t).await;
    let p = t.post("/r/projects", json!({"name": "Site", "manager_id": pm.user})).await; let q = t.post("/r/projects", json!({"name": "Secret"})).await; t.put("/time/policy", json!({"settings": {"approver": "both", "gaps": "off"}})).await;
    let e = m.post("/r/time_entries", json!({"date": mon, "minutes": 60, "project_id": p["id"]})).await; m.post("/r/time_entries", json!({"date": mon, "minutes": 60, "project_id": q["id"], "note": "hush"})).await;
    let s = m.post("/timesheets/submit", json!({"week_start": mon})).await; let path = |a: &str| format!("/timesheets/{}/{a}", id(&s)); assert_eq!(s["steps"].as_array().unwrap().len(), 2); assert_eq!(pm.get("/notifications").await["data"][0]["title"], format!("mia submitted the week of {mon}"));
    boss.fails(Method::POST, &path("approve"), Value::Null, 409).await; t.member("kai", "member", &[]).await.fails(Method::GET, &path("review"), Value::Null, 404).await; m.fails(Method::POST, &path("approve"), Value::Null, 403).await;
    let v = pm.get(&path("review")).await; assert_eq!((v["entries"].as_array().unwrap().len(), &v["can_approve"]), (1, &json!(true))); assert!(!v.to_string().contains("hush")); let o = pm.get(&format!("/timesheets/overview?start={mon}")).await; assert_eq!(rows(&o).iter().find(|r| r["name"] == "mia").unwrap()["can_approve"], true); assert!(rows(&o).iter().all(|r| r["name"] != "bo"));
    assert_eq!(pm.post(&path("approve"), Value::Null).await["status"], "submitted"); assert_eq!(t.reload("time_entries", &e).await["status"], "confirmed"); assert_eq!(boss.post(&path("approve"), Value::Null).await["status"], "approved"); assert_eq!(t.reload("time_entries", &e).await["status"], "approved");
    // Sent back with a remark on a line, which goes once the line is changed.
    boss.post(&path("reject"), json!({"comments": [{"entry_id": e["id"], "note": "Which page?"}]})).await; assert_eq!(m.reload("time_entries", &e).await["review_note"], "Which page?"); m.patch(&format!("/r/time_entries/{}", id(&e)), json!({"note": "Home page"})).await; assert!(m.reload("time_entries", &e).await["review_note"].is_null());
    // Several at once, and nobody approves their own.
    t.put("/time/policy", json!({"settings": {"gaps": "off"}})).await; let a = m.post("/timesheets/submit", json!({"week_start": mon})).await; let b = boss.post("/timesheets/submit", json!({"week_start": mon})).await; let r = boss.post("/timesheets/approve", json!({"ids": [a["id"], b["id"]]})).await; assert_eq!((r["approved"].as_array().unwrap().len(), &r["failed"][0]["message"]), (1, &json!("Somebody else has to approve your own time")));
    t.put("/time/policy", json!({"settings": {"approver": "none", "gaps": "off"}})).await; assert_eq!(m.post("/timesheets/submit", json!({"week_start": mon - Days::new(7)})).await["status"], "approved");
}

#[tokio::test]
async fn reminders_reach_whoever_is_late() {
    let t = boot().await; quiet(&t).await; let (m, k, off) = (t.member("mia", "member", &[]).await, t.member("kai", "member", &[]).await, t.member("ola", "member", &[]).await); let mon = monday(&t).await; let today = t.today().await;
    // Everybody works every day here, so the test doesn't depend on the day it runs.
    for u in [&t.user, &m.user, &k.user, &off.user] { t.sql(&format!("insert into work_schedules (user_id, starts_on, hours) values ('{u}', '2020-01-01', '[8,8,8,8,8,8,8]')")).await; } t.sql(&format!("insert into time_off (user_id, start_date, end_date, status) values ('{}', '{today}', '{today}', 'approved')", off.user)).await;
    k.post("/r/time_entries", json!({"date": mon, "minutes": 60})).await; k.post("/timesheets/submit", json!({"week_start": mon})).await;
    m.fails(Method::POST, "/r/timesheet_reminders", json!({"name": "x"}), 403).await; t.fails(Method::POST, "/r/timesheet_reminders", json!({"name": "x", "settings": {"at": "late"}}), 422).await;
    let refs = json!([{"kind": "role", "id": "member"}]); let r = t.post("/r/timesheet_reminders", json!({"name": "Weekly", "recipients": refs, "settings": {"at": "00:00", "after_days": 1, "times": 2, "repeat_days": 1, "escalate_after": 2, "periods_back": 1, "email": false}})).await;
    let mine = async |x: &T| x.get("/notifications").await["data"].as_array().unwrap().iter().filter(|n| n["kind"] == "timesheet").count();
    assert_eq!(reminders::run_due(&t.app).await.unwrap(), 1); assert_eq!(reminders::run_due(&t.app).await.unwrap(), 0); assert_eq!((mine(&m).await, mine(&k).await, mine(&off).await), (1, 0, 0)); let n = m.get("/notifications").await["data"][0].clone(); assert_eq!((&n["url"], &n["body"]), (&json!(format!("/time?start={mon}")), &json!("0 min of 56 h logged.")));
    // The next day: the second and last time, and the manager hears of it.
    let yesterday = "update timesheet_nudges set last_at = last_at - interval '1 day'; update timesheet_reminders set ran = '{}'"; let before = mine(&t).await; t.sql(yesterday).await; assert_eq!(reminders::run_due(&t.app).await.unwrap(), 1); assert_eq!(mine(&t).await, before + 1); t.sql(yesterday).await; assert_eq!(reminders::run_due(&t.app).await.unwrap(), 0);
    t.patch(&format!("/r/timesheet_reminders/{}", id(&r)), json!({"enabled": false})).await;
    // By hand: once an hour, and only those who are missing.
    let ask = json!({"start": mon, "message": "Payroll runs today."}); m.fails(Method::POST, "/timesheets/nudge", ask.clone(), 403).await; assert_eq!(t.post("/timesheets/nudge", ask.clone()).await["reminded"].as_array().unwrap().len(), 2); assert!(t.post("/timesheets/nudge", ask).await["reminded"].as_array().unwrap().is_empty()); assert_eq!(mine(&m).await, 3);
    let o = t.get(&format!("/timesheets/overview?start={mon}")).await; assert_eq!((&o["counts"]["submitted"], &o["counts"]["missing"]), (&json!(1), &json!(3)));
}

#[tokio::test]
async fn the_calendar_shows_everything_at_once() {
    let t = boot().await; let m = t.member("mia", "member", &[]).await; let mon = monday(&t).await; let d = |n: u64| (mon + Days::new(n)).to_string(); let u = json!([{"id": m.user, "kind": "user"}]); let p = t.post("/r/projects", json!({"name": "Site", "manager_id": m.user, "due_date": d(4)})).await;
    t.board("Tasks", &[("who", "people", json!({})), ("when", "date", json!({}))], &[("Timed", json!({"who": u, "when": {"date": d(0), "time": "14:00"}})), ("Due", json!({"who": u, "when": {"date": d(1)}}))]).await;
    t.post("/r/bookings", json!({"user_id": m.user, "project_id": p["id"], "start_date": d(0), "end_date": d(4), "hours_per_day": 4})).await; let off = m.post("/r/time_off", json!({"kind": "sick", "note": "flu", "start_date": d(3), "end_date": d(3)})).await; t.post(&format!("/time-off/{}/approve", id(&off)), Value::Null).await;
    t.post("/r/time_blocks", json!({"name": "Company day", "start_date": d(2), "end_date": d(2), "start_time": "13:00", "end_time": "17:00"})).await; t.fails(Method::POST, "/r/time_blocks", json!({"name": "x", "start_date": d(2), "end_date": d(2), "start_time": "13:00"}), 422).await; m.fails(Method::POST, "/r/time_blocks", json!({"name": "x", "start_date": d(2), "end_date": d(2)}), 403).await;
    t.post("/r/activities", json!({"kind": "meeting", "subject": "Kick-off", "starts_at": at(mon, 9, 0), "ends_at": at(mon, 10, 0), "attendee_ids": [m.user]})).await; m.post("/r/time_entries", json!({"date": d(0), "minutes": 60, "note": "Own work"})).await; m.post("/r/time_entries", json!({"note": "Later", "status": "planned", "started_at": at(mon, 15, 0), "ended_at": at(mon, 16, 0)})).await;
    let c = t.post("/holiday-calendars/import", json!({"name": "Ours", "content": format!("date,name\n{},Fair", d(1)), "is_default": true})).await; assert_eq!(c["added"], 1);
    let path = format!("/calendar?from={}&to={}&user_ids={}", d(0), d(6), m.user); let v = m.get(&path).await; let mut got: Vec<(&str, &str)> = v["blocks"].as_array().unwrap().iter().map(|b| (b["kind"].as_str().unwrap(), b["title"].as_str().unwrap())).collect(); got.sort();
    assert_eq!(got, [("block", "Company day"), ("booking", "Site"), ("deadline", "Due"), ("deadline", "Site is due"), ("holiday", "Fair"), ("meeting", "Kick-off"), ("planned", "Later"), ("task", "Timed"), ("time", "Own work"), ("time_off", "Sick")]);
    let day = |n: usize| &v["days"][n]; num!(day(0)["expected"], 8); num!(day(1)["expected"], 0); num!(day(2)["expected"], 4); num!(day(3)["expected"], 0); num!(day(0)["minutes"], 60); let kick = v["blocks"].as_array().unwrap().iter().find(|b| b["title"] == "Kick-off").unwrap(); assert_eq!(kick["suggestion"]["minutes"], 60);
    // A colleague sees that somebody is away and booked, never why, nor their time.
    let k = t.member("kai", "member", &[]).await.get(&path).await; let s = k.to_string(); assert!(!s.contains("flu") && !s.contains("Sick") && !s.contains("Own work") && s.contains("Away")); assert!(k["days"][0]["minutes"].is_null()); t.fails(Method::GET, "/calendar?layers=weather", Value::Null, 422).await;
}

#[tokio::test]
async fn holidays_follow_the_person() {
    let t = boot().await; let (m, k) = (t.member("mia", "member", &[]).await, t.member("kai", "member", &[]).await); let y = { use chrono::Datelike; t.today().await.year() };
    let a = t.get("/holiday-calendars/available").await; assert!(rows(&a).len() > 200); m.fails(Method::POST, "/holiday-calendars/from-country", json!({"country": "DE"}), 403).await; t.fails(Method::POST, "/holiday-calendars/from-country", json!({"country": "XX"}), 422).await;
    let de = t.post("/holiday-calendars/from-country", json!({"country": "de", "region": "BY", "is_default": true})).await; let gb = t.post("/holiday-calendars/from-country", json!({"country": "GB", "region": "ENG"})).await; assert_eq!((&de["name"], &gb["name"]), (&json!("Germany, Bayern"), &json!("United Kingdom, England"))); t.fails(Method::POST, "/holiday-calendars/from-country", json!({"country": "DE", "region": "BY"}), 422).await;
    t.put(&format!("/holiday-calendars/{}/people", id(&gb)), json!({"user_ids": [k.user]})).await;
    // All Saints' Day is a holiday in Bavaria only, Boxing Day in both.
    let off = async |who: &T, day: String| t.get(&format!("/calendar?from={day}&to={day}&user_ids={}&layers=holidays", who.user)).await["days"][0]["holiday"].clone(); assert_eq!(off(&m, format!("{y}-11-01")).await, "All Saints' Day"); assert!(off(&k, format!("{y}-11-01")).await.is_null()); assert_eq!(off(&k, format!("{y}-12-26")).await, "Boxing Day");
    // One that was removed doesn't come back with the yearly update.
    let h = { let mut x = t.system().await; let v: Value = sqlx::query_scalar(&format!("select to_jsonb(h) from holidays h where calendar_id = '{}' and date = '{y}-11-01'", id(&de))).fetch_one(&mut *x.c).await.unwrap(); v }; t.del(&format!("/r/holidays/{}", id(&h))).await; t.sql(&format!("delete from holidays where calendar_id = '{}' and date >= '{}-01-01'", id(&de), y + 2)).await; assert!(keystead_server::business::holidays::upkeep(&t.app).await.unwrap() > 5); assert!(off(&m, format!("{y}-11-01")).await.is_null());
}

/// An assistant does the same as the person, through tools alone.
#[tokio::test]
async fn an_assistant_can_do_the_whole_week() {
    let t = boot().await; quiet(&t).await; let m = t.member("mia", "member", &[]).await; let mon = monday(&t).await; let p = t.post("/r/projects", json!({"name": "Site"})).await;
    m.post("/r/activities", json!({"kind": "meeting", "subject": "Kick-off", "starts_at": at(mon, 9, 0), "ends_at": at(mon, 10, 0), "owner_id": m.user})).await;
    let tool = async |who: &T, name: &str, args: Value| -> Value { let r = who.post("/mcp", json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": args}})).await["result"].clone(); if r["isError"] == true { Value::Null } else { r["structuredContent"].clone() } };
    let s = tool(&m, "suggest_time", json!({"from": mon, "to": mon})).await; assert_eq!(s["data"][0]["title"], "Kick-off");
    let l = tool(&m, "log_suggested_time", json!({"entries": [{"origin": s["data"][0]["origin"], "project_id": p["id"]}]})).await; assert_eq!(l["logged"][0]["minutes"], 60); assert_eq!(tool(&m, "check_timesheet", json!({"start": mon})).await["minutes"], 60); assert_eq!(tool(&m, "submit_timesheet", json!({"week_start": mon})).await["status"], "submitted");
    let o = tool(&t, "timesheet_overview", json!({"start": mon})).await; let sheet = rows(&o).iter().find(|r| r["name"] == "mia").unwrap()["timesheet_id"].clone(); assert_eq!(tool(&t, "approve_timesheets", json!({"ids": [sheet]})).await["approved"][0], sheet);
    let f = tool(&m, "time_figures", json!({"from": mon, "to": mon})).await; num!(f["figures"].as_array().unwrap().iter().find(|f| f["key"] == "logged").unwrap()["value"], 1); assert!(tool(&m, "set_time_policy", json!({"settings": {}})).await.is_null()); // Only managers.
    tool(&t, "add_holiday_calendar", json!({"country": "FR", "is_default": true})).await; assert_eq!(rows(&tool(&t, "holiday_calendars", json!({})).await)[0]["name"], "France"); assert!(tool(&m, "calendar", json!({"from": mon, "to": mon})).await["blocks"].as_array().unwrap().len() >= 2);
}

#[tokio::test]
async fn open_tasks_are_planned_or_moved() {
    let t = boot().await; let m = t.member("mia", "member", &[]).await; let today = t.today().await; let b = t.post("/boards", json!({"name": "Launch"})).await; let full = t.get(&format!("/boards/{}", id(&b))).await;
    let col = |ty: &str| full["columns"].as_array().unwrap().iter().find(|c| c["type"] == ty).map(|c| c["key"].as_str().unwrap().to_string()); let make = async |ty: &str| match col(ty) { Some(k) => k, None => t.post(&format!("/boards/{}/columns", id(&b)), json!({"name": ty, "type": ty})).await["key"].as_str().unwrap().to_string() };
    let (who, when) = (make("people").await, make("date").await); let who = &who; let when = &when;
    let item = async |name: &str, date: Option<Value>| { let mut c = json!({who.clone(): [{"id": m.user}]}); if let Some(d) = date { c[when.as_str()] = d; } t.post(&format!("/boards/{}/items", id(&b)), json!({"name": name, "cells": c})).await };
    let late = item("Late", Some(json!({"date": today - Days::new(3)}))).await; let timed = item("Timed", Some(json!({"date": today + Days::new(2), "time": "15:00"}))).await; let none = item("Some day", None).await; t.post(&format!("/boards/{}/items", id(&b)), json!({"name": "Not mine"})).await;
    let names = |v: &Value| rows(v).iter().map(|i| i["name"].as_str().unwrap().to_string()).collect::<Vec<_>>(); let v = m.get("/time/tasks").await;
    assert_eq!(names(&v), ["Late", "Timed", "Some day"]); assert_eq!((&v["unplanned"], &rows(&v)[0]["overdue"], &rows(&v)[1]["overdue"]), (&json!(3), &json!(true), &json!(false)));
    // Planned, it moves behind the others, stands in the calendar and isn't logged.
    let s = at(today + Days::new(1), 10, 0); let p = m.post(&format!("/time/tasks/{}/plan", id(&late)), json!({"start": s, "minutes": 90})).await; assert_eq!((&p["planned"][0]["status"], &p["planned"][0]["minutes"]), (&json!("planned"), &json!(90)));
    let v = m.get("/time/tasks").await; assert_eq!(names(&v), ["Timed", "Some day", "Late"]); assert_eq!(rows(&v)[2]["planned_minutes"], 90); let days = |a: NaiveDate, z: NaiveDate| format!("/calendar?from={a}&to={z}");
    let c = m.get(&days(today, today + Days::new(2))).await; assert!(c["blocks"].as_array().unwrap().iter().any(|b| b["kind"] == "planned" && b["title"] == "Late"));
    m.fails(Method::POST, &format!("/time/tasks/{}/plan", id(&late)), json!({"start": s, "end": s}), 422).await;
    // A new date shows on that day; the clock time stays.
    m.put(&format!("/time/tasks/{}/due", id(&none)), json!({"date": today + Days::new(1)})).await; let c = m.get(&days(today + Days::new(1), today + Days::new(1))).await; assert!(c["blocks"].as_array().unwrap().iter().any(|b| b["kind"] == "deadline" && b["title"] == "Some day"));
    let v = m.put(&format!("/time/tasks/{}/due", id(&timed)), json!({"date": today + Days::new(4)})).await; assert_eq!(v["cells"][when.as_str()], json!({"date": today + Days::new(4), "time": "15:00"}));
    // Who can't see the board can neither plan nor move, and who may only look can't move.
    let o = t.member("oli", "member", &[]).await; t.patch(&format!("/boards/{}", id(&b)), json!({"visibility": "private"})).await; o.fails(Method::POST, &format!("/time/tasks/{}/plan", id(&late)), json!({"start": s}), 404).await; o.fails(Method::PUT, &format!("/time/tasks/{}/due", id(&late)), json!({"date": today}), 404).await; assert!(rows(&o.get("/time/tasks").await).is_empty());
    t.sql(&format!("insert into board_members (org_id, board_id, user_id, access) select org_id, id, '{}', 'viewer' from boards where id = '{}' on conflict do nothing", o.user, id(&b))).await; o.fails(Method::PUT, &format!("/time/tasks/{}/due", id(&late)), json!({"date": today}), 403).await;
}

/// Somebody from outside on a board has no calendar, stands in nobody's, and is never reminded or counted.
#[tokio::test]
async fn people_from_outside_stay_outside() {
    let t = boot().await; let g = t.member("gil", "guest", &[]).await; let mon = monday(&t).await; let end = mon + Days::new(6); let team = t.post("/r/teams", json!({"name": "All"})).await;
    t.sql(&format!("insert into team_members (org_id, team_id, user_id) select org_id, id, '{}' from teams where id = '{}'", g.user, id(&team))).await;
    t.post("/r/activities", json!({"kind": "meeting", "subject": "Hush", "starts_at": at(mon, 9, 0), "ends_at": at(mon, 10, 0), "attendee_ids": [g.user]})).await;
    let span = format!("from={mon}&to={end}");
    for p in [format!("/calendar?{span}"), format!("/calendar?{span}&team_id={}", id(&team)), "/calendar/sources".into(), format!("/time/suggestions?{span}"), "/time/tasks".into(), format!("/time/week?start={mon}"), format!("/timesheets/check?start={mon}"), format!("/timesheets/overview?start={mon}"), format!("/time/figures?{span}"), "/time/policy".into(), "/time/rules".into(), "/holiday-calendars".into(), "/planner".into(), "/r/time_blocks".into(), "/r/activities".into(), "/r/timesheet_reminders".into()] {
        let (s, v) = g.req(Method::GET, &p, Value::Null).await; assert!(s.is_client_error() && !v.to_string().contains("Hush"), "{p}: {s} {v}");
    }
    for p in [format!("/calendar?{span}&user_ids={}", g.user), format!("/calendar?{span}&team_id={}", id(&team)), format!("/timesheets/overview?start={mon}"), format!("/time/figures?{span}")] { let v = t.get(&p).await; let seen = v["people"].as_array().or(v["data"].as_array()).cloned().unwrap_or_default(); assert!(!seen.iter().any(|x| x["id"] == json!(g.user) || x["user_id"] == json!(g.user)), "{p}: {v}"); }
    let count = "select count(*) from notifications where user_id = '".to_string() + &g.user.to_string() + "'"; t.post("/timesheets/nudge", json!({"start": mon})).await;
    t.post("/r/timesheet_reminders", json!({"name": "Weekly", "recipients": [], "settings": {"at": "00:00", "after_days": 1, "times": 2, "repeat_days": 1, "periods_back": 1, "email": false}})).await; reminders::run_due(&t.app).await.unwrap();
    let n: i64 = { let mut x = t.system().await; sqlx::query_scalar(&count).fetch_one(&mut *x.c).await.unwrap() }; assert_eq!(n, 0);
}

#[tokio::test]
async fn finding_things_and_seeing_who_is_away() {
    let t = boot().await; let (m, k) = (t.member("mia", "member", &[]).await, t.member("kai", "member", &[]).await); let mon = monday(&t).await; let (url, _) = calendar(&cal(&[event("a", "Harvest review", at(mon, 9, 0), 60, "")])).await;
    let s = m.post("/calendar/sources", json!({"address": format!("{url}/cal.ics"), "emails": ["Mia@studio.example"]})).await; m.post("/r/time_entries", json!({"date": mon, "minutes": 30, "note": "50% harvest notes"})).await;
    assert_eq!(rows(&m.get("/calendar/sources").await)[0]["account"], "mia@studio.example"); assert!(s["id"].is_string());
    let found = |v: Value| rows(&v).iter().map(|h| h["title"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    let mut f = found(m.get("/calendar/search?q=harvest").await); f.sort(); assert_eq!(f, ["50% harvest notes", "Harvest review"]); assert_eq!(found(m.get("/calendar/search?q=0%25").await), ["50% harvest notes"]); assert!(found(m.get("/calendar/search?q=h").await).is_empty());
    assert!(found(k.get("/calendar/search?q=harvest").await).is_empty(), "only your own"); let g = t.member("gil", "guest", &[]).await; g.fails(Method::GET, "/calendar/search?q=harvest", Value::Null, 403).await;
    // When a colleague is away: their name and the days, never why. Only what is agreed, and only when asked for.
    t.sql(&format!("insert into time_off (user_id, start_date, end_date, status, kind, note) values ('{0}', '{mon}', '{mon}', 'approved', 'sick', 'flu'), ('{1}', '{mon}', '{mon}', 'requested', 'vacation', null)", k.user, t.user)).await;
    let path = format!("/calendar?from={mon}&to={mon}"); let away = |v: &Value| v["blocks"].as_array().unwrap().iter().filter(|b| b["kind"] == "away").cloned().collect::<Vec<_>>();
    assert!(away(&m.get(&path).await).is_empty()); let v = m.get(&format!("{path}&team_time_off=true")).await; let a = away(&v); assert_eq!(a.len(), 1); assert_eq!(a[0]["title"], "kai"); assert!(!v.to_string().contains("flu") && !v.to_string().to_lowercase().contains("sick"));
}

#[tokio::test]
async fn a_time_everybody_can_make() {
    use chrono::Datelike;
    let t = boot().await; let (a, b, g) = (t.member("ann", "member", &[]).await, t.member("ben", "member", &[]).await, t.member("gil", "guest", &[]).await); let today = t.today().await; let mon = today + Days::new(7 + 7 - today.weekday().num_days_from_monday() as u64);
    let ask = |more: &str| format!("/calendar/free?user_ids={}&from={mon}&to={mon}&minutes=60{more}", b.user); let starts = |v: &Value| v["slots"].as_array().unwrap().iter().map(|s| s["start"].as_str().unwrap()[11..16].to_string()).collect::<Vec<_>>();
    // Nine to six with an hour's break in it: seventeen starts for an hour, on the half hour.
    let v = a.get(&ask("")).await; assert_eq!(starts(&v).len(), 17, "{v}"); assert_eq!((starts(&v)[0].as_str(), starts(&v)[16].as_str()), ("09:00", "17:00"));
    // Ben's private calendar, a meeting of Ann's, planned work, blocked hours.
    let (url, _) = calendar(&cal(&[event("x", "Doctor Moss", at(mon, 9, 0), 60, "CLASS:PRIVATE\r\n"), event("y", "Reminder", at(mon, 10, 0), 60, "TRANSP:TRANSPARENT\r\n")])).await; b.post("/calendar/sources", json!({"address": format!("{url}/cal.ics")})).await;
    t.post("/r/activities", json!({"kind": "meeting", "subject": "Board", "starts_at": at(mon, 11, 0), "ends_at": at(mon, 12, 0), "attendee_ids": [a.user]})).await; b.post("/r/time_entries", json!({"started_at": at(mon, 13, 0), "ended_at": at(mon, 14, 0), "status": "planned"})).await;
    t.post("/r/time_blocks", json!({"name": "All hands", "start_date": mon, "end_date": mon, "start_time": "15:00", "end_time": "16:00", "lowers_hours": false})).await;
    let v = a.get(&ask("")).await; assert_eq!(starts(&v), ["10:00", "12:00", "14:00", "16:00", "16:30", "17:00"], "{v}"); for w in ["Doctor", "Moss", "Board", "hands"] { assert!(!v.to_string().contains(w)); }
    // Another zone: Ben starts at nine in New York.
    t.sql(&format!("update users set timezone = 'America/New_York' where id = '{}'", b.user)).await; let v = a.get(&ask("")).await; assert!(starts(&v).iter().all(|s| s.as_str() >= "13:00" && s.as_str() <= "17:00"), "{v}"); t.sql(&format!("update users set timezone = 'UTC' where id = '{}'", b.user)).await;
    // Half a day off is no offer, and neither is a holiday.
    t.sql(&format!("insert into time_off (user_id, start_date, end_date, status, half_day) values ('{}', '{mon}', '{mon}', 'approved', true)", b.user)).await; assert!(starts(&a.get(&ask("")).await).is_empty()); let tue = mon + Days::new(1); let day = format!("/calendar/free?from={tue}&to={tue}"); assert!(!starts(&a.get(&day).await).is_empty()); t.post("/r/holidays", json!({"name": "Day", "date": tue})).await; assert!(starts(&a.get(&day).await).is_empty());
    // Nothing in the past, nobody from outside, and nobody from outside asking.
    a.fails(Method::GET, &format!("/calendar/free?from={}&to={}", mon - Days::new(60), mon - Days::new(59)), Value::Null, 422).await; a.fails(Method::GET, &format!("/calendar/free?user_ids={}", g.user), Value::Null, 422).await; g.fails(Method::GET, "/calendar/free", Value::Null, 403).await;
}

#[tokio::test]
async fn a_client_books_moves_and_cancels() {
    let t = boot().await; let (m, k) = (t.member("mia", "member", &[]).await, t.member("kai", "member", &[]).await); let mon = monday(&t).await + Days::new(21); let tue = mon + Days::new(1);
    let hours = json!({"mon": [["09:00", "12:00"]], "tue": [["09:00", "10:00"]], "sat": [["10:00", "11:00"]]});
    for bad in [json!({"name": " "}), json!({"name": "X", "minutes": 2}), json!({"name": "X", "hours": {"mon": [["12:00", "09:00"]]}}), json!({"name": "X", "hours": {"moon": []}}), json!({"name": "X", "hours": {"mon": []}})] { m.fails(Method::POST, "/calendar/booking-links", bad, 422).await; }
    let l = m.post("/calendar/booking-links", json!({"name": "First call", "place": "https://call.example/mia", "minutes": 30, "before_minutes": 15, "after_minutes": 15, "days_ahead": 60, "hours": hours})).await; let token = l["url"].as_str().unwrap().rsplit('/').next().unwrap().to_string();
    let path = format!("/public/booking/{token}"); let day = |d: NaiveDate| format!("{path}?from={d}&to={d}&timezone=UTC"); let mut anyone = t.fork(); anyone.cookie = Default::default();
    let slots = |v: &Value| v["slots"].as_array().unwrap().iter().map(|s| s.as_str().unwrap()[11..16].to_string()).collect::<Vec<_>>();
    assert_eq!(slots(&anyone.get(&day(mon)).await), ["09:00", "09:30", "10:00", "10:30", "11:00", "11:30"]);
    // What fills the time stays secret; a quarter of an hour is kept free on both sides.
    m.post("/r/activities", json!({"kind": "meeting", "subject": "Secret merger", "starts_at": at(mon, 10, 0), "ends_at": at(mon, 10, 30)})).await; let v = anyone.get(&day(mon)).await; assert_eq!(slots(&v), ["09:00", "11:00", "11:30"]); assert!(!v.to_string().contains("merger") && v["place"].is_null() && v["email"].is_null());
    // Their own time zone: Monday nine o'clock in London is still Sunday in Honolulu.
    let v = anyone.get(&format!("{path}?from={0}&to={0}&timezone=Pacific/Honolulu", mon - Days::new(1))).await; assert_eq!(slots(&v), ["09:00"]);
    let co = t.post("/r/companies", json!({"name": "Bakery", "email": "hello@bakery.example"})).await; let fill = |s: DateTime<Utc>, e: &str| json!({"start": s, "name": "Rosa Klein", "email": e, "note": "About the oven", "timezone": "Europe/Berlin"});
    anyone.fails(Method::POST, &path, fill(at(mon, 10, 0), "rosa@bakery.example"), 409).await; anyone.fails(Method::POST, &path, fill(at(mon, 9, 10), "rosa@bakery.example"), 409).await; anyone.fails(Method::POST, &path, fill(at(mon, 9, 0), "rosa"), 422).await;
    // Two people want the same time at the same moment: one gets it.
    let (x, y) = tokio::join!(anyone.req(Method::POST, &path, fill(at(mon, 11, 0), "rosa@bakery.example")), anyone.req(Method::POST, &path, fill(at(mon, 11, 0), "ben@bakery.example"))); let mut codes = [x.0.as_u16(), y.0.as_u16()]; codes.sort(); assert_eq!(codes, [201, 409]); let b = if x.0 == StatusCode::CREATED { x.1 } else { y.1 };
    assert_eq!(slots(&anyone.get(&day(mon)).await), ["09:00"]); let own = format!("/public/booked/{}", b["token"].as_str().unwrap()); assert_eq!((b["status"].as_str(), b["place"].as_str()), (Some("booked"), Some("https://call.example/mia")));
    let a = rows(&m.get("/r/activities?q=First").await)[0].clone(); assert_eq!(a["company_id"], co["id"]); assert!(a["contact_id"].is_string()); assert_eq!(a["owner_id"], json!(m.user)); let c = m.get(&format!("/r/contacts/{}", a["contact_id"].as_str().unwrap())).await; assert_eq!((c["name"].as_str(), c["company_id"].clone()), (Some("Rosa Klein"), co["id"].clone()));
    let inbox = m.get("/notifications").await.to_string(); assert!(inbox.contains("Rosa Klein booked") && inbox.contains("About the oven")); let mails = |w: &'static str| format!("select count(*) from email_outbox where subject like '{w}%'"); assert_eq!(count(&t, &mails("Booked: First call with mia")).await, 1);
    // Moving: its own time counts as free, the old one opens up again, and both sides hear of it.
    let v = anyone.get(&format!("{own}?from={mon}&to={tue}&timezone=UTC")).await; assert_eq!(slots(&v), ["09:00", "11:00", "11:30", "09:00", "09:30"]);
    anyone.fails(Method::POST, &format!("{own}/move"), json!({"start": at(mon, 10, 0)}), 409).await; let v = anyone.post(&format!("{own}/move"), json!({"start": at(tue, 9, 30)})).await; assert!(v["start"].as_str().unwrap().starts_with(&tue.to_string())); assert_eq!(slots(&anyone.get(&day(mon)).await), ["09:00", "11:00", "11:30"]);
    assert_eq!(count(&t, &mails("New time:")).await, 1); m.patch(&format!("/r/activities/{}", id(&a["id"])), json!({"body": "Notes"})).await; assert_eq!(count(&t, &mails("New time:")).await, 1); m.patch(&format!("/r/activities/{}", id(&a["id"])), json!({"starts_at": at(tue, 9, 0), "ends_at": at(tue, 9, 30)})).await; assert_eq!(count(&t, &mails("New time:")).await, 2);
    // Switched off: no page and no moving, but cancelling still works. Then it is over for good.
    let link = format!("/calendar/booking-links/{}", id(&l["id"])); m.patch(&link, json!({"enabled": false})).await; anyone.fails(Method::GET, &path, Value::Null, 404).await; anyone.fails(Method::POST, &path, fill(at(mon, 9, 0), "a@b.example"), 404).await; let v = anyone.get(&own).await; assert_eq!((v["can_move"].as_bool(), v["can_cancel"].as_bool()), (Some(false), Some(true)));
    let v = anyone.post(&format!("{own}/cancel"), json!({"reason": "Oven works"})).await; assert_eq!(v["status"], "cancelled"); anyone.fails(Method::POST, &format!("{own}/cancel"), json!({}), 409).await; assert!(m.get("/notifications").await.to_string().contains("Oven works")); assert_eq!(count(&t, &mails("Cancelled:")).await, 1); m.fails(Method::GET, &format!("/r/activities/{}", id(&a["id"])), Value::Null, 404).await;
    // A known address becomes no second contact.
    m.patch(&link, json!({"enabled": true})).await; anyone.post(&path, fill(at(mon, 9, 0), c["email"].as_str().unwrap())).await; assert_eq!(count(&t, "select count(*) from contacts where last_name = 'Klein'").await, 1);
    // Somebody else's link is none of a colleague's business, guests have none, and a holiday or leaving closes it.
    k.fails(Method::PATCH, &link, json!({"enabled": false}), 404).await; assert!(rows(&k.get("/calendar/booking-links").await).is_empty()); let g = t.member("gil", "guest", &[]).await; g.fails(Method::GET, "/calendar/booking-links", Value::Null, 403).await;
    t.post("/r/holidays", json!({"name": "Day", "date": tue})).await; assert!(slots(&anyone.get(&day(tue)).await).is_empty()); t.sql(&format!("update memberships set active = false where user_id = '{}'", m.user)).await; anyone.fails(Method::GET, &path, Value::Null, 404).await;
    for _ in 0..40 { let _ = anyone.req(Method::GET, "/public/booking/bk_guess", Value::Null).await; } anyone.fails(Method::GET, "/public/booking/bk_guess", Value::Null, 429).await;
}
