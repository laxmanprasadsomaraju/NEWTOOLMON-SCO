//! Colleagues cover for somebody who is away, or take over for good.
mod common; mod kit;
#[path = "common/biz.rs"] mod biz;
use axum::http::Method;
use chrono::{Datelike, Days, NaiveDate, Utc};
use common::{T, boot};
use keystead_server::business::cover;
use serde_json::{Value, json};

/// A Monday at least a week ahead, so that nothing has begun yet.
fn monday() -> NaiveDate { let t = Utc::now().date_naive() + Days::new(8); t + Days::new((7 - t.weekday().num_days_from_monday() as u64) % 7) }
fn on(n: u64) -> NaiveDate { monday() + Days::new(n) }
fn piece<'a>(v: &'a Value, kind: &str) -> &'a Value { v["pieces"].as_array().unwrap().iter().find(|p| p["kind"] == kind).unwrap_or_else(|| panic!("no {kind} in {v}")) }
fn key(v: &Value) -> String { v["key"].as_str().unwrap().into() }
async fn owners(t: &T, i: uuid::Uuid) -> Vec<String> { kit::read(t, i).await["cells"]["owner"].as_array().map(|l| l.iter().map(|x| x["id"].as_str().unwrap().to_string()).collect()).unwrap_or_default() }
/// Hours booked on somebody in these days, day by day.
async fn load(t: &T, u: &T, a: NaiveDate, z: NaiveDate) -> Vec<f64> { let v = t.get(&format!("/planner?from={a}&to={z}")).await; let p = v["people"].as_array().unwrap().iter().find(|p| p["user"]["id"] == u.user).unwrap().clone(); a.iter_days().take_while(|d| *d <= z).map(|d| p["days"][d.to_string()]["booked"].as_f64().unwrap_or(0.0)).collect() }
async fn away(t: &T, u: &T, a: NaiveDate, z: NaiveDate) -> String { t.post("/r/time_off", json!({"user_id": u.user, "start_date": a, "end_date": z, "status": "approved", "kind": "vacation"})).await["id"].as_str().unwrap().into() }
/// Moves a plan into the past as if days had gone by, and lets the server do what is due.
async fn days_pass(t: &T, plan: &Value, n: i64) { t.sql(&format!("update cover_plans set start_date = start_date - {n}, end_date = end_date - {n} where id = '{}'", plan["id"].as_str().unwrap())).await; }
struct Shop { t: T, ann: T, bob: T, cat: T, project: Value, board: kit::Board }
async fn shop() -> Shop {
    let t = boot().await; let (ann, bob, cat) = (t.member("ann", "member", &[]).await, t.member("bob", "member", &[]).await, t.member("cat", "member", &[]).await); let board = kit::board(&t, "main").await;
    let project = t.post("/r/projects", json!({"name": "Site", "board_id": board.id})).await; Shop { t, ann, bob, cat, project, board }
}

/// For what has to begin today, which may be a Saturday.
async fn every_day(t: &T, who: &[&T]) { for u in who { t.post("/r/work_schedules", json!({"user_id": u.user, "starts_on": "2020-01-01", "hours": [8, 8, 8, 8, 8, 8, 8]})).await; } }

#[tokio::test]
async fn a_booking_is_cut_shared_and_comes_back_whole() {
    let Shop { t, ann, bob, cat, project, .. } = shop().await;
    // Three weeks at 6 h a day; away in the middle one, which has a public holiday on its Wednesday.
    let b = t.post("/r/bookings", json!({"user_id": ann.user, "project_id": project["id"], "start_date": on(0), "end_date": on(18), "hours_per_day": 6, "note": "Design"})).await; t.post("/r/holidays", json!({"name": "Fair", "date": on(9)})).await;
    let off = away(&t, &ann, on(7), on(11)).await; let w = t.get(&format!("/cover/work?time_off_id={off}")).await; let p = piece(&w, "booking"); num!(p["hours"], 24); assert_eq!(w["summary"]["text"], "24 booked hours", "{w}");
    let ask = json!({"time_off_id": off, "pieces": [{"key": key(p), "choice": "give", "to": [{"user_id": bob.user, "hours": 15}, {"user_id": cat.user}]}]});
    let see = t.post("/cover/preview", ask.clone()).await; assert_eq!(see["ok"], true, "{see}"); num!(see["money"]["price_difference"], 0); let before = kit::one(&t, "select count(*) n from cover_plans").await; assert_eq!(before["n"], 0, "looking saves nothing");
    let plan = t.post("/cover", ask.clone()).await; assert_eq!((plan["status"].as_str(), piece(&plan, "booking")["state"].as_str()), (Some("planned"), Some("given")), "{plan}");
    assert_eq!(load(&t, &ann, on(0), on(18)).await, [6., 6., 6., 6., 6., 0., 0., 0., 0., 0., 0., 0., 0., 0., 6., 6., 6., 6., 6.]); assert_eq!(load(&t, &bob, on(7), on(11)).await, [3.75, 3.75, 0., 3.75, 3.75]); assert_eq!(load(&t, &cat, on(7), on(11)).await, [2.25, 2.25, 0., 2.25, 2.25]);
    assert_eq!(t.get(&format!("/cover/work?time_off_id={off}")).await["pieces"], json!([]), "covered now"); t.fails(Method::POST, "/cover", ask, 409).await;
    // Two days longer into the next week, then back to what was asked, then taken back altogether.
    let at = format!("/cover/{}", plan["id"].as_str().unwrap()); let v = t.post(&format!("{at}/extend"), json!({"end_date": on(15)})).await; assert_eq!(v["end_date"], json!(on(15)), "{v}"); assert_eq!(load(&t, &ann, on(14), on(18)).await, [0., 0., 6., 6., 6.]); let l: f64 = load(&t, &bob, on(7), on(18)).await.iter().sum(); assert!((l - 22.5).abs() < 0.05, "{l}");
    // Time off that is shortened takes its cover along.
    t.patch(&format!("/r/time_off/{off}"), json!({"end_date": on(8)})).await; assert_eq!(load(&t, &ann, on(7), on(18)).await, [0., 0., 0., 6., 6., 0., 0., 6., 6., 6., 6., 6.]); assert_eq!(load(&t, &bob, on(7), on(11)).await, [3.75, 3.75, 0., 0., 0.]);
    let v = t.post(&format!("{at}/undo"), json!({})).await; assert_eq!(v["status"], "undone"); assert_eq!(load(&t, &bob, on(0), on(18)).await.iter().sum::<f64>(), 0.0);
    let l = kit::one(&t, "select count(*) n, min(start_date) a, max(end_date) z, max(measure) m, max(hours_per_day) h, (max(id::text)) id from bookings where deleted_at is null").await; assert_eq!((&l["n"], &l["a"], &l["z"], &l["m"], &l["id"]), (&json!(1), &json!(on(0)), &json!(on(18)), &json!("hours"), &b["id"]), "one booking as before: {l}");
}

#[tokio::test]
async fn tasks_change_hands_on_the_first_day_and_come_back_after_the_last() {
    let Shop { t, ann, bob, cat, board, .. } = shop().await; let today = Utc::now().date_naive(); let mk = async |n: &str| kit::item(&t, &board, json!({"name": n, "cells": {"owner": [{"id": ann.user}], "span": {"start": on(1), "end": on(1)}}})).await;
    let (open, done, moved, both, late) = (mk("Open").await, mk("Done").await, mk("Moved").await, mk("Both").await, mk("Late").await); kit::set(&t, both, json!({"owner": [{"id": ann.user}, {"id": cat.user}]})).await; let far = kit::item(&t, &board, json!({"name": "Far", "cells": {"owner": [{"id": ann.user}], "span": {"start": on(60), "end": on(60)}}})).await;
    let w = t.get(&format!("/cover/work?user_id={}&from={}&to={}", ann.user, on(0), on(4))).await; assert_eq!(w["summary"]["tasks"], 5, "not what is due later: {w}");
    let give = |i: uuid::Uuid| json!({"key": format!("task:{i}"), "choice": "give", "to": [{"user_id": bob.user}]}); let bad = json!({"user_id": ann.user, "start_date": on(0), "end_date": on(4), "pieces": [{"key": format!("task:{late}"), "choice": "later", "date": on(2)}]}); t.fails(Method::POST, "/cover", bad, 422).await;
    let plan = t.post("/cover", json!({"user_id": ann.user, "start_date": on(0), "end_date": on(4), "note": "Thank you", "pieces": [give(open), give(done), give(moved), give(both), {"key": format!("task:{late}"), "choice": "later", "date": on(9)}]})).await;
    assert_eq!(owners(&t, open).await, [ann.user.as_str()], "not before the first day"); assert_eq!(kit::read(&t, late).await["cells"]["span"]["end"], json!(on(9))); cover::run_due(&t.app).await.unwrap(); assert_eq!(owners(&t, open).await, [ann.user.as_str()]);
    assert_eq!(bob.get("/cover/mine").await["tasks"][open.to_string()]["user"]["name"], "ann"); let n = |v: Value| v["data"].as_array().unwrap().iter().filter(|x| x["title"].as_str().is_some_and(|t| t.starts_with("You cover for ann"))).count(); assert_eq!(n(bob.get("/notifications").await), 1);
    let gap = (on(0) - today).num_days(); days_pass(&t, &plan, gap).await; assert_eq!(cover::run_due(&t.app).await.unwrap(), 1); assert_eq!(cover::run_due(&t.app).await.unwrap(), 0, "once");
    assert_eq!(owners(&t, open).await, [bob.user.as_str()]); assert_eq!(owners(&t, both).await, [bob.user.as_str(), cat.user.as_str()]); assert_eq!(owners(&t, far).await, [ann.user.as_str()]);
    // Meanwhile: one finished, one given to somebody else, and Bob writes something on the open one.
    kit::set(&t, done, json!({"status": "done"})).await; kit::set(&t, moved, json!({"owner": [{"id": cat.user}]})).await; kit::set(&t, open, json!({"status": "doing", "points": 5})).await;
    days_pass(&t, &plan, 5).await; let (a, b) = tokio::join!(cover::run_due(&t.app), cover::run_due(&t.app)); assert_eq!(a.unwrap() + b.unwrap(), 1, "two servers, one return");
    assert_eq!((owners(&t, open).await, owners(&t, done).await, owners(&t, moved).await, owners(&t, both).await), (vec![ann.user.clone()], vec![bob.user.clone()], vec![cat.user.clone()], vec![ann.user.clone(), cat.user.clone()]));
    let c = kit::read(&t, open).await["cells"].clone(); assert_eq!((&c["status"], &c["points"]), (&json!("doing"), &json!(5)), "what the colleague did stays"); let v = t.get(&format!("/cover/{}", plan["id"].as_str().unwrap())).await; assert_eq!((&v["status"], &v["result"]["finished"], &v["result"]["back"], &v["result"]["stayed"]), (&json!("ended"), &json!(1), &json!(2), &json!(1)), "{v}");
    assert!(ann.get("/notifications").await.to_string().contains("Your work is back with you")); t.fails(Method::POST, &format!("/cover/{}/end", plan["id"].as_str().unwrap()), json!({}), 409).await;
}

#[tokio::test]
async fn cover_of_the_cover_goes_back_to_whom_it_belongs() {
    let Shop { t, ann, bob, cat, board, .. } = shop().await; every_day(&t, &[&ann, &bob, &cat]).await; let today = Utc::now().date_naive(); let i = kit::item(&t, &board, json!({"name": "One", "cells": {"owner": [{"id": ann.user}], "span": {"start": today, "end": today}}})).await;
    let plan = async |who: &T, to: &T, z: u64| t.post("/cover", json!({"user_id": who.user, "start_date": today, "end_date": today + Days::new(z), "pieces": [{"key": format!("task:{i}"), "choice": "give", "to": [{"user_id": to.user}]}]})).await;
    let first = plan(&ann, &bob, 9).await; assert_eq!((first["status"].as_str(), owners(&t, i).await), (Some("active"), vec![bob.user.clone()]), "it begins today");
    // Ann is away, so Bob can't hand it to her when he goes too.
    let back = json!({"user_id": bob.user, "start_date": today, "end_date": today + Days::new(4), "pieces": [{"key": format!("task:{i}"), "choice": "give", "to": [{"user_id": ann.user}]}]}); t.fails(Method::POST, "/cover", back, 422).await;
    let second = plan(&bob, &cat, 7).await; assert_eq!(owners(&t, i).await, [cat.user.as_str()]);
    t.post(&format!("/cover/{}/end", first["id"].as_str().unwrap()), json!({})).await; assert_eq!(owners(&t, i).await, [ann.user.as_str()], "straight to her"); t.post(&format!("/cover/{}/end", second["id"].as_str().unwrap()), json!({})).await; assert_eq!(owners(&t, i).await, [ann.user.as_str()], "and it stays with her");
}

#[tokio::test]
async fn suggestions_fit_and_say_what_doesnt() {
    let Shop { t, ann, bob, cat, project, .. } = shop().await; let role = t.post("/r/job_roles", json!({"name": "Designer"})).await; for u in [&ann, &bob] { t.sql(&format!("insert into people_profiles (user_id, job_role_id, skills) values ('{}', '{}', '{{Drawing}}') on conflict (org_id, user_id) where deleted_at is null do update set job_role_id = excluded.job_role_id, skills = excluded.skills", u.user, role["id"].as_str().unwrap())).await; }
    // Cat works three days of 4 h, Bob is booked for half of each day, the owner is away.
    t.post("/r/work_schedules", json!({"user_id": cat.user, "starts_on": "2026-01-01", "hours": [4, 4, 4, 0, 0, 0, 0]})).await; t.post("/r/bookings", json!({"user_id": bob.user, "project_id": project["id"], "start_date": on(0), "end_date": on(4), "hours_per_day": 4})).await; away(&t, &t, on(0), on(4)).await;
    t.post("/r/bookings", json!({"user_id": ann.user, "project_id": project["id"], "start_date": on(0), "end_date": on(4), "hours_per_day": 8})).await; let q = json!({"user_id": ann.user, "start_date": on(0), "end_date": on(4)});
    let w = t.get(&format!("/cover/work?user_id={}&from={}&to={}", ann.user, on(0), on(4))).await; let k = key(piece(&w, "booking")); let mut c = q.clone(); c["key"] = json!(k); let c = t.post("/cover/candidates", c).await; let l = c["candidates"].as_array().unwrap(); assert_eq!(l[0]["user"]["id"], bob.user, "{c}"); num!(l[0]["free_before"], 20); num!(l[0]["free_after"], -20); assert!(l[0]["reasons"].to_string().contains("Designer") && l[0]["reasons"].to_string().contains("Drawing"), "{}", l[0]);
    let gone = l.iter().find(|x| x["user"]["id"] == t.user).unwrap(); assert_eq!((&gone["can"], &gone["why_not"]), (&json!(false), &json!("Is away then")));
    let s = t.post("/cover/suggest", q.clone()).await; let to = &s["pieces"][0]["to"]; num!(to[0]["hours"], 20); num!(to[1]["hours"], 12); assert!(s["nobody"][0]["why"].as_str().unwrap().starts_with("8 of 40 h"), "{s}"); assert!(s["people"].as_array().unwrap().iter().all(|p| p["too_full"] == json!([])), "nobody is filled up: {s}");
    // What it proposes can be saved as it is; the rest stays with her and stays open.
    let mut a = q; a["pieces"] = json!([{"key": k, "choice": "give", "to": to}]); let p = t.post("/cover/preview", a.clone()).await; num!(p["uncovered"]["hours"], 8); t.post("/cover", a).await; num!(json!(load(&t, &ann, on(0), on(4)).await.iter().sum::<f64>()), 8); assert_eq!(load(&t, &cat, on(0), on(4)).await, [4., 4., 4., 0., 0.]);
}

#[tokio::test]
async fn half_days_give_half_the_hours() {
    let Shop { t, ann, bob, project, .. } = shop().await; t.post("/r/bookings", json!({"user_id": ann.user, "project_id": project["id"], "start_date": on(0), "end_date": on(1), "hours_per_day": 8})).await;
    let off = t.post("/r/time_off", json!({"user_id": ann.user, "start_date": on(0), "end_date": on(0), "half_day": true, "status": "approved"})).await; let at = format!("/cover/work?time_off_id={}", off["id"].as_str().unwrap()); let w = t.get(&at).await; num!(piece(&w, "booking")["hours"], 4);
    t.post("/cover", json!({"time_off_id": off["id"], "pieces": [{"key": key(piece(&w, "booking")), "choice": "give", "to": [{"user_id": bob.user}]}]})).await; assert_eq!((load(&t, &ann, on(0), on(1)).await, load(&t, &bob, on(0), on(1)).await), (vec![4., 8.], vec![4., 0.])); assert_eq!(t.get(&at).await["summary"]["hours"], 0.0);
    // Refused after all: everything is as it was.
    t.post(&format!("/time-off/{}/reject", off["id"].as_str().unwrap()), json!({})).await; assert_eq!((load(&t, &ann, on(0), on(1)).await, load(&t, &bob, on(0), on(1)).await), (vec![8., 8.], vec![0., 0.]));
}

#[tokio::test]
async fn who_may_and_who_is_asked() {
    let Shop { t, ann, bob, cat, project, board } = shop().await; let i = kit::item(&t, &board, json!({"name": "One", "cells": {"owner": [{"id": ann.user}], "span": {"start": on(1), "end": on(1)}}})).await; t.post("/r/bookings", json!({"user_id": ann.user, "project_id": project["id"], "start_date": on(0), "end_date": on(4), "hours_per_day": 2})).await;
    let look = format!("/cover/work?user_id={}&from={}&to={}", ann.user, on(0), on(4)); assert_eq!(bob.req(Method::GET, &look, Value::Null).await.0, 403); let g = t.member("gil", "guest", &[]).await; assert!(g.req(Method::GET, &look, Value::Null).await.0.is_client_error());
    // Whoever manages the project decides about that project only.
    t.patch(&format!("/r/projects/{}", project["id"].as_str().unwrap()), json!({"manager_id": cat.user})).await; let other = kit::item(&t, &kit::board(&t, "main").await, json!({"name": "Elsewhere", "cells": {"owner": [{"id": ann.user}], "span": {"start": on(1), "end": on(1)}}})).await;
    let v = cat.get(&look).await; assert_eq!((&v["summary"]["tasks"], &v["hidden"], &v["all"]), (&json!(1), &json!(1), &json!(false)), "{v}"); cat.fails(Method::POST, "/cover", json!({"user_id": ann.user, "start_date": on(0), "end_date": on(4), "pieces": [{"key": format!("task:{other}"), "choice": "give", "to": [{"user_id": bob.user}]}]}), 409).await;
    // Ann asks Bob herself. Nothing moves until he agrees; Cat has no say.
    let w = ann.get(&look).await; let pieces: Vec<Value> = w["pieces"].as_array().unwrap().iter().filter(|p| ["booking", "task"].contains(&p["kind"].as_str().unwrap())).map(|p| json!({"key": p["key"], "choice": "give", "to": [{"user_id": bob.user}]})).collect(); let ask = json!({"user_id": ann.user, "start_date": on(0), "end_date": on(4), "pieces": pieces});
    let p = ann.post("/cover", ask.clone()).await; assert_eq!((&p["status"], &p["can"]["accept"]), (&json!("proposed"), &json!(false)), "{p}"); assert!(p.get("money").is_none() && ann.post("/cover/preview", json!({"start_date": on(20), "end_date": on(21)})).await.get("money").is_none()); let at = format!("/cover/{}", p["id"].as_str().unwrap());
    assert_eq!(load(&t, &bob, on(0), on(4)).await.iter().sum::<f64>(), 0.0); ann.fails(Method::POST, &format!("{at}/accept"), json!({}), 403).await; assert!(cat.req(Method::POST, &format!("{at}/accept"), json!({})).await.0.is_client_error()); assert!(bob.get("/notifications").await.to_string().contains("ann asks you to cover"));
    let v = bob.post(&format!("{at}/accept"), json!({})).await; assert_eq!(v["status"], "planned", "{v}"); assert_eq!(load(&t, &bob, on(0), on(4)).await.iter().sum::<f64>(), 10.0); assert_eq!(owners(&t, i).await, [ann.user.as_str()]);
    ann.post(&format!("{at}/end"), json!({})).await; let p = ann.post("/cover", ask.clone()).await; let v = bob.post(&format!("/cover/{}/decline", p["id"].as_str().unwrap()), json!({"note": "On a trip"})).await; assert_eq!(v["status"], "declined"); assert!(ann.get("/notifications").await.to_string().contains("bob can't cover for you"));
    // Without the rule her word is enough.
    t.patch("/org", json!({"settings": {"cover_needs_yes": false}})).await; assert_eq!(ann.post("/cover", ask).await["status"], "planned"); let l = bob.get("/cover?status=open").await; assert_eq!(l["data"].as_array().unwrap().len(), 1); assert_eq!(cat.get("/cover").await["data"], json!([]));
    // Another organisation knows nothing of it.
    let mut o = t.fork(); o.signup("else@example.com", "Other").await; assert_eq!(o.get("/cover").await["data"], json!([])); o.fails(Method::GET, &at, Value::Null, 404).await; o.fails(Method::POST, &format!("{at}/undo"), json!({}), 404).await; assert!(o.req(Method::GET, &look, Value::Null).await.0.is_client_error());
}

#[tokio::test]
async fn private_boards_are_counted_and_doors_close_again() {
    let Shop { t, ann, bob, .. } = shop().await; every_day(&t, &[&bob]).await; let today = Utc::now().date_naive(); let b = kit::board(&t, "private").await; t.sql(&format!("insert into board_members (board_id, user_id, access) values ('{}', '{}', 'editor')", b.id, ann.user)).await;
    let i = kit::item(&t, &b, json!({"name": "Secret plan", "cells": {"owner": [{"id": ann.user}], "span": {"start": today, "end": today}}})).await; let adm = t.member("ada", "admin", &[]).await; let look = format!("/cover/work?user_id={}&from={today}&to={}", ann.user, today + Days::new(3)); let v = adm.get(&look).await; assert_eq!((&v["summary"]["tasks"], &v["hidden"]), (&json!(0), &json!(1)), "{v}"); assert!(!v.to_string().contains("Secret"));
    let mut ask = json!({"user_id": ann.user, "start_date": today, "end_date": today + Days::new(3), "pieces": [{"key": format!("task:{i}"), "choice": "give", "to": [{"user_id": bob.user}]}]}); let p = t.post("/cover/preview", ask.clone()).await; assert_eq!((&p["needs_access"][0]["may_add"], &p["ok"]), (&json!(true), &json!(true)), "{p}");
    let s = t.post("/cover/suggest", json!({"user_id": ann.user, "start_date": today, "end_date": today + Days::new(3)})).await; assert!(!s["pieces"].to_string().contains(&bob.user), "never somebody who can't open it: {s}");
    t.fails(Method::POST, "/cover", ask.clone(), 422).await; ask["add_access"] = json!(true); let plan = t.post("/cover", ask).await; assert_eq!(owners(&t, i).await, [bob.user.as_str()]); assert_eq!(bob.get(&format!("/boards/{}", b.id)).await["board"]["id"], json!(b.id));
    assert_eq!(adm.get(&format!("/cover/{}", plan["id"].as_str().unwrap())).await["pieces"][0]["title"], Value::Null, "an admin who isn't on the board learns no title");
    t.post(&format!("/cover/{}/end", plan["id"].as_str().unwrap()), json!({})).await; assert_eq!(owners(&t, i).await, [ann.user.as_str()]); assert!(bob.req(Method::GET, &format!("/boards/{}", b.id), Value::Null).await.0.is_client_error(), "the door is closed again");
}

#[tokio::test]
async fn for_good_goes_to_several_and_logged_time_stays() {
    let Shop { t, ann, bob, cat, project, board } = shop().await; let today = Utc::now().date_naive(); t.patch(&format!("/r/projects/{}", project["id"].as_str().unwrap()), json!({"manager_id": ann.user, "status": "active"})).await; t.patch(&format!("/org/members/{}", bob.user), json!({"role": "manager"})).await;
    let (x, y) = (kit::item(&t, &board, json!({"name": "X", "cells": {"owner": [{"id": ann.user}]}})).await, kit::item(&t, &board, json!({"name": "Y", "cells": {"owner": [{"id": ann.user}]}})).await);
    let start = today - Days::new(14); t.post("/r/bookings", json!({"user_id": ann.user, "project_id": project["id"], "start_date": start, "end_date": today + Days::new(13), "hours_per_day": 5})).await; ann.post("/r/time_entries", json!({"project_id": project["id"], "date": today - Days::new(3), "minutes": 90})).await; let past = load(&t, &ann, start, today - Days::new(1)).await;
    let w = t.get(&format!("/cover/work?user_id={}&for_good=true", ann.user)).await; assert_eq!((&w["summary"]["tasks"], w["pieces"].as_array().unwrap().iter().any(|p| p["kind"] == "projects")), (&json!(2), true), "{w}"); let k = key(piece(&w, "booking"));
    let body = json!({"user_id": ann.user, "for_good": true, "pieces": [{"key": format!("task:{x}"), "choice": "give", "to": [{"user_id": bob.user}]}, {"key": format!("task:{y}"), "choice": "open"}, {"key": k, "choice": "give", "to": [{"user_id": cat.user}]}, {"key": format!("projects:{}", project["id"].as_str().unwrap()), "choice": "give", "to": [{"user_id": bob.user}]}]});
    // Sent twice at the same moment: one of them wins.
    let (a, b) = tokio::join!(t.req(Method::POST, "/cover", body.clone()), t.req(Method::POST, "/cover", body.clone())); let mut s = [a.0.as_u16(), b.0.as_u16()]; s.sort(); assert_eq!(s, [201, 409], "{} {}", a.1, b.1); let v = if a.0 == 201 { a.1 } else { b.1 };
    assert_eq!((&v["status"], owners(&t, x).await, owners(&t, y).await), (&json!("ended"), vec![bob.user.clone()], vec![]), "{v}"); assert_eq!(t.get(&format!("/r/projects/{}", project["id"].as_str().unwrap())).await["manager_id"], bob.user);
    assert_eq!(load(&t, &ann, start, today - Days::new(1)).await, past, "what was is not rewritten"); assert_eq!(load(&t, &ann, today, today + Days::new(13)).await.iter().sum::<f64>(), 0.0); assert!(load(&t, &cat, today, today + Days::new(13)).await.iter().sum::<f64>() > 40.0); assert_eq!(kit::one(&t, "select user_id from time_entries").await["user_id"], ann.user);
    let v = t.post(&format!("/cover/{}/undo", v["id"].as_str().unwrap()), json!({})).await; assert_eq!((&v["status"], owners(&t, x).await, owners(&t, y).await), (&json!("undone"), vec![ann.user.clone()], vec![ann.user.clone()]), "{v}"); assert_eq!(kit::one(&t, "select count(*) n from bookings where deleted_at is null").await["n"], 1);
}

#[tokio::test]
async fn meetings_repeating_work_and_approvals_come_along() {
    let Shop { t, ann, bob, board, .. } = shop().await; let today = Utc::now().date_naive(); let noon = |d: NaiveDate| format!("{d}T12:00:00Z"); let z = today + Days::new(6);
    // Nobody takes over a meeting on a day they don't work.
    let met = (1..).map(|n| today + Days::new(n)).find(|d| d.weekday().num_days_from_monday() < 5).unwrap();
    let m = t.post("/r/activities", json!({"kind": "meeting", "subject": "Weekly", "owner_id": ann.user, "starts_at": noon(met), "ends_at": format!("{met}T13:00:00Z")})).await;
    let r = t.post("/r/recurring_rules", json!({"name": "Backup", "kind": "item", "rrule": {"freq": "daily"}, "next_run": today + Days::new(1), "template": {"board_id": board.id, "name": "Backup", "cells": {"owner": [{"id": ann.user}]}}})).await;
    let w = t.get(&format!("/cover/work?user_id={}&from={today}&to={z}", ann.user)).await; let pieces: Vec<Value> = ["meeting", "recurring"].iter().map(|k| json!({"key": key(piece(&w, k)), "choice": "give", "to": [{"user_id": bob.user}]})).collect(); let plan = t.post("/cover", json!({"user_id": ann.user, "start_date": today, "end_date": z, "pieces": pieces})).await;
    let of = async |k: &str, v: &Value| t.get(&format!("/r/{k}/{}", v["id"].as_str().unwrap())).await; assert_eq!(of("activities", &m).await["owner_id"], bob.user); assert_eq!(of("recurring_rules", &r).await["template"]["cells"]["owner"][0]["id"], bob.user);
    // What the rule makes while she is away goes back with the rest.
    t.sql("update recurring_rules set next_run = current_date").await; kit::run(&t).await; let i: uuid::Uuid = kit::one(&t, "select id from items where name = 'Backup'").await["id"].as_str().unwrap().parse().unwrap(); assert_eq!(owners(&t, i).await, [bob.user.as_str()]);
    t.post(&format!("/cover/{}/end", plan["id"].as_str().unwrap()), json!({})).await; assert_eq!((owners(&t, i).await, of("activities", &m).await["owner_id"].clone()), (vec![ann.user.clone()], json!(ann.user))); assert_eq!(of("recurring_rules", &r).await["template"]["cells"]["owner"][0]["id"], ann.user);
}

#[tokio::test]
async fn agents_keep_their_limits_and_workflows_hear_of_it() {
    let Shop { t, ann, bob, board, .. } = shop().await; every_day(&t, &[&bob]).await; let today = Utc::now().date_naive(); let i = kit::item(&t, &board, json!({"name": "One", "cells": {"owner": [{"id": ann.user}], "span": {"start": today, "end": today}}})).await;
    let key = async |rules: Value| { let a = t.post("/agents", json!({"name": "Helper", "rules": rules})).await; t.post(&format!("/agents/{}/key", a["id"].as_str().unwrap()), json!({})).await["key"].as_str().unwrap().to_string() };
    let call = async |k: &str, m: Method, p: &str, b: Value| { let a = format!("Bearer {k}"); let (s, _, v) = kit::raw(&t, m, p, &[("authorization", a.as_str())], b).await; (s.as_u16(), v) };
    let days = json!({"user_id": ann.user, "start_date": today, "end_date": today + Days::new(2)}); let mut ask = days.clone(); ask["pieces"] = json!([{"key": format!("task:{i}"), "choice": "give", "to": [{"user_id": bob.user}]}]);
    let looks = key(json!({"areas": {"work": "view", "resourcing": "view"}})).await; let at = format!("/cover/work?user_id={}&start_date={today}&end_date={}", ann.user, today + Days::new(2)); let (s, v) = call(&looks, Method::GET, &at, Value::Null).await; assert_eq!((s, v["pieces"].as_array().map(Vec::len), &v["pieces"][0]["why_not"]), (200, Some(1), &json!("You can only view this board")), "{v}"); assert_eq!(call(&looks, Method::POST, "/cover", ask.clone()).await.0, 403);
    let asks = key(json!({"areas": {"work": "change", "resourcing": "change"}, "acts": {"bulk": "ask"}})).await; let (s, v) = call(&asks, Method::POST, "/cover/suggest", days).await; assert_eq!((s, v["pieces"].as_array().map(Vec::len)), (200, Some(1)), "{v}"); let (s, v) = call(&asks, Method::POST, "/cover", ask.clone()).await; assert_eq!(s, 202, "{v}"); assert_eq!(owners(&t, i).await, [ann.user.as_str()], "a person says yes first");
    let auto = t.post("/automations", json!({"name": "Tell", "trigger": {"type": "cover_started"}, "actions": [{"type": "notify", "to": [t.user], "message": "Cover has begun for {record.person}"}]})).await;
    let does = key(json!({"areas": {"work": "change", "resourcing": "change"}, "acts": {"bulk": "yes"}, "daily_changes": 50})).await; let (s, v) = call(&does, Method::POST, "/cover", ask).await; assert_eq!(s, 201, "{v}"); assert_eq!(owners(&t, i).await, [bob.user.as_str()]);
    kit::run(&t).await; let runs = kit::runs(&t, &auto).await; assert!(t.get("/notifications").await.to_string().contains("Cover has begun for ann"), "{runs:?}");
}

#[tokio::test]
async fn time_off_that_is_cancelled_or_refused_gives_everything_back() {
    let Shop { t, ann, bob, project, .. } = shop().await; let b = t.post("/r/bookings", json!({"user_id": ann.user, "project_id": project["id"], "start_date": on(0), "end_date": on(11), "hours_per_day": 6})).await;
    for gone in [true, false] {
        let off = away(&t, &ann, on(0), on(4)).await; let w = t.get(&format!("/cover/work?time_off_id={off}")).await; let plan = t.post("/cover", json!({"time_off_id": off, "pieces": [{"key": key(piece(&w, "booking")), "choice": "give", "to": [{"user_id": bob.user}]}]})).await; assert_eq!(load(&t, &bob, on(0), on(4)).await.iter().sum::<f64>(), 30.0);
        if gone { t.del(&format!("/r/time_off/{off}")).await; } else { t.patch(&format!("/r/time_off/{off}"), json!({"status": "rejected"})).await; }
        let v = t.get(&format!("/cover/{}", plan["id"].as_str().unwrap())).await; assert!(!["planned", "active", "proposed"].contains(&v["status"].as_str().unwrap()), "{v}");
        assert_eq!((load(&t, &ann, on(0), on(4)).await, load(&t, &bob, on(0), on(4)).await), (vec![6.; 5], vec![0.; 5])); let l = kit::one(&t, "select count(*) n, max(id::text) id from bookings where deleted_at is null").await; assert_eq!((&l["n"], &l["id"]), (&json!(1), &b["id"]), "one booking as before: {l}");
    }
}

#[tokio::test]
async fn a_no_leaves_everything_where_it_is() {
    let Shop { t, ann, bob, cat, project, board } = shop().await; t.post("/r/bookings", json!({"user_id": ann.user, "project_id": project["id"], "start_date": on(0), "end_date": on(4), "hours_per_day": 6})).await; let i = kit::item(&t, &board, json!({"name": "Report", "cells": {"owner": [{"id": ann.user}], "span": {"start": on(1), "end": on(1)}}})).await;
    let w = ann.get(&format!("/cover/work?user_id={}&from={}&to={}", ann.user, on(0), on(4))).await; let plan = ann.post("/cover", json!({"user_id": ann.user, "start_date": on(0), "end_date": on(4), "pieces": [{"key": key(piece(&w, "booking")), "choice": "give", "to": [{"user_id": bob.user}]}, {"key": format!("task:{i}"), "choice": "give", "to": [{"user_id": bob.user}]}]})).await;
    assert_eq!(plan["status"], "proposed", "{plan}"); let at = format!("/cover/{}", plan["id"].as_str().unwrap()); assert_eq!(load(&t, &ann, on(0), on(4)).await, [6.; 5]);
    assert!(cat.req(Method::POST, &format!("{at}/decline"), json!({})).await.0.is_client_error(), "nobody asked Cat");
    let v = bob.post(&format!("{at}/decline"), json!({"note": "Away myself"})).await; assert_eq!(v["status"], "declined", "{v}"); assert_eq!((load(&t, &ann, on(0), on(4)).await, load(&t, &bob, on(0), on(4)).await), (vec![6.; 5], vec![0.; 5]));
    let told = ann.get("/notifications").await; assert!(told["data"].as_array().unwrap().iter().any(|n| n.to_string().contains("Away myself")), "{told}");
    days_pass(&t, &plan, (on(0) - Utc::now().date_naive()).num_days()).await; cover::run_due(&t.app).await.unwrap(); assert_eq!(owners(&t, i).await, [ann.user.as_str()]); assert!(bob.req(Method::POST, &format!("{at}/accept"), json!({})).await.0.is_client_error(), "a no is a no");
    // The work is open again, so somebody else can be asked.
    let w = t.get(&format!("/cover/work?user_id={}&from={}&to={}", ann.user, on(0), on(4))).await; assert_eq!(w["pieces"].as_array().unwrap().len(), 2, "{w}");
}

#[tokio::test]
async fn a_helper_who_goes_away_too_shows_up_again() {
    let Shop { t, ann, bob, cat, project, .. } = shop().await; t.post("/r/bookings", json!({"user_id": ann.user, "project_id": project["id"], "start_date": on(0), "end_date": on(4), "hours_per_day": 6})).await;
    let annoff = away(&t, &ann, on(0), on(4)).await; let w = t.get(&format!("/cover/work?time_off_id={annoff}")).await; let first = t.post("/cover", json!({"time_off_id": annoff, "pieces": [{"key": key(piece(&w, "booking")), "choice": "give", "to": [{"user_id": bob.user}]}]})).await;
    let off = away(&t, &bob, on(2), on(4)).await; let needs = t.get("/cover/needs?days=60").await; let n = needs["data"].as_array().unwrap().iter().find(|n| n["user_id"] == bob.user).unwrap_or_else(|| panic!("{needs}")); num!(n["summary"]["hours"], 18);
    let w = t.get(&format!("/cover/work?time_off_id={off}")).await; let second = t.post("/cover", json!({"time_off_id": off, "pieces": [{"key": key(piece(&w, "booking")), "choice": "give", "to": [{"user_id": cat.user}]}]})).await;
    assert_eq!((load(&t, &bob, on(0), on(4)).await, load(&t, &cat, on(0), on(4)).await), (vec![6., 6., 0., 0., 0.], vec![0., 0., 6., 6., 6.])); let sum = async || { let mut s = 0.0; for u in [&ann, &bob, &cat] { s += load(&t, u, on(0), on(4)).await.iter().sum::<f64>(); } s }; assert_eq!(sum().await, 30.0);
    // Ann's holiday falls through while two have her work: she has all of it again, and nobody has it twice.
    t.del(&format!("/r/time_off/{annoff}")).await; assert_eq!((load(&t, &ann, on(0), on(4)).await, sum().await), (vec![6.; 5], 30.0)); assert!(cat.get("/notifications").await.to_string().contains("Booked hours you had for bob went back")); let v = t.get(&format!("/cover/{}", first["id"].as_str().unwrap())).await; assert_eq!((&v["status"], &piece(&v, "booking")["state"]), (&json!("undone"), &json!("back")), "{v}"); let _ = t.req(Method::POST, &format!("/cover/{}/undo", second["id"].as_str().unwrap()), json!({})).await; assert_eq!((load(&t, &ann, on(0), on(4)).await, sum().await), (vec![6.; 5], 30.0));
}

#[tokio::test]
async fn a_free_day_of_the_helper_is_no_reason_to_keep_the_work() {
    let Shop { t, ann, bob, project, .. } = shop().await; t.post("/r/bookings", json!({"user_id": ann.user, "project_id": project["id"], "start_date": on(0), "end_date": on(4), "hours_per_day": 6})).await;
    let off = away(&t, &ann, on(0), on(4)).await; let w = t.get(&format!("/cover/work?time_off_id={off}")).await; t.post("/cover", json!({"time_off_id": off, "pieces": [{"key": key(piece(&w, "booking")), "choice": "give", "to": [{"user_id": bob.user}]}]})).await;
    away(&t, &bob, on(1), on(1)).await; t.del(&format!("/r/time_off/{off}")).await; assert_eq!((load(&t, &ann, on(0), on(4)).await, load(&t, &bob, on(0), on(4)).await), (vec![6.; 5], vec![0.; 5]));
}
