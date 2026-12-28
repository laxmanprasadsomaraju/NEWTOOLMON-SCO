//! Bookings as hours a day, a share of the day or hours in all. March 2026: the 2nd is a Monday.
mod common;
#[path = "common/biz.rs"] mod biz;
use axum::http::Method;
use biz::id;
use common::{T, boot};
use serde_json::{Value, json};

async fn row(t: &T, user: &str, a: &str, z: &str) -> Value { t.get(&format!("/planner?from={a}&to={z}")).await["people"].as_array().unwrap().iter().find(|p| p["user"]["id"] == user).unwrap().clone() }

#[tokio::test]
async fn what_was_meant_survives_other_dates_and_days_off() {
    let t = boot().await; let m = t.member("mia", "member", &[]).await; let p = t.post("/r/projects", json!({"name": "Site"})).await; let (a, z) = ("2026-03-02", "2026-03-08");
    // Monday to Wednesday 8 h, Thursday 4 h, Friday free.
    t.post("/r/work_schedules", json!({"user_id": m.user, "starts_on": "2026-01-01", "hours": [8, 8, 8, 4, 0, 0, 0]})).await;
    let look = async |by: &str, n: f64, z: &str| t.get(&format!("/bookings/preview?user_id={}&start_date={a}&end_date={z}&measure={by}&amount={n}", m.user)).await;
    let v = look("share", 50.0, z).await; num!(v["days"], 4); num!(v["minutes"], 14 * 60); assert_eq!(v["skipped"].as_array().unwrap().len(), 0); let v = look("total", 14.0, z).await; num!(v["days"], 4); num!(v["minutes"], 840); num!(v["free_minutes"], 28 * 60);
    let s = t.post("/r/bookings", json!({"user_id": m.user, "project_id": p["id"], "start_date": a, "end_date": z, "share": 50})).await; assert_eq!(s["measure"], "share"); let r = row(&t, &m.user, a, z).await; num!(r["days"]["2026-03-02"]["booked"], 4); num!(r["days"]["2026-03-05"]["booked"], 2); assert!(r["days"]["2026-03-06"]["booked"].as_f64() == Some(0.0)); num!(r["bookings"][0]["days"]["2026-03-05"], 2); t.del(&format!("/r/bookings/{}", id(&s))).await;
    // 14 h over 28 h of work: half of each day. A day off on Tuesday: the same 14 h over the 20 h that are left.
    let b = t.post("/r/bookings", json!({"user_id": m.user, "project_id": p["id"], "start_date": a, "end_date": z, "total_hours": 14})).await; assert_eq!(b["measure"], "total"); let path = format!("/r/bookings/{}", id(&b)); num!(row(&t, &m.user, a, z).await["days"]["2026-03-02"]["booked"], 4);
    t.sql(&format!("insert into time_off (user_id, start_date, end_date, status) values ('{}', '2026-03-03', '2026-03-03', 'approved')", m.user)).await; let r = row(&t, &m.user, a, z).await; num!(r["days"]["2026-03-02"]["booked"], 5.6); num!(r["days"]["2026-03-03"]["booked"], 0); num!(r["days"]["2026-03-05"]["booked"], 2.8);
    let v = look("total", 14.0, z).await; num!(v["days"], 3); assert_eq!(v["skipped"][0], json!({"date": "2026-03-03", "why": "Time off"})); assert_eq!(v["too_full"].as_array().unwrap().len(), 3);
    // Moved to end on Monday the 9th: still 14 h, over 28 h.
    t.patch(&path, json!({"end_date": "2026-03-09"})).await; num!(row(&t, &m.user, a, "2026-03-09").await["days"]["2026-03-09"]["booked"], 4); let f = t.get(&format!("/time/figures?from={a}&to=2026-03-09&user_id={}", m.user)).await; num!(f["figures"].as_array().unwrap().iter().find(|x| x["key"] == "planned").unwrap()["value"], 14);
    // Setting hours a day, as older programs do, means just that from then on.
    let b = t.patch(&path, json!({"hours_per_day": 3})).await; assert_eq!((b["measure"].as_str(), b["total_hours"].is_null()), (Some("hours"), true)); num!(row(&t, &m.user, a, z).await["days"]["2026-03-05"]["booked"], 3);
    for bad in [json!({"share": 101}), json!({"share": 0}), json!({"measure": "total"}), json!({"total_hours": 500}), json!({"hours_per_day": 25})] { let mut b = json!({"user_id": m.user, "project_id": p["id"], "start_date": a, "end_date": z}); b.as_object_mut().unwrap().extend(bad.as_object().unwrap().clone()); t.fails(Method::POST, "/r/bookings", b, 422).await; }
}

#[tokio::test]
async fn one_booking_becomes_two() {
    let t = boot().await; let (m, k) = (t.member("mia", "member", &[]).await, t.member("kai", "member", &[]).await); let p = t.post("/r/projects", json!({"name": "Site"})).await;
    let b = t.post("/r/bookings", json!({"user_id": m.user, "project_id": p["id"], "start_date": "2026-03-02", "end_date": "2026-03-13", "total_hours": 40, "tentative": true, "note": "Design"})).await; let path = format!("/bookings/{}/split", id(&b));
    let v = t.post(&path, json!({"on": "2026-03-05", "user_id": k.user})).await; num!(v["first"]["total_hours"], 12); num!(v["second"]["total_hours"], 28); assert_eq!((v["first"]["end_date"].as_str(), v["second"]["start_date"].as_str(), v["second"]["user_id"].as_str(), v["second"]["note"].as_str(), v["second"]["tentative"].as_bool()), (Some("2026-03-04"), Some("2026-03-05"), Some(k.user.as_str()), Some("Design"), Some(true)));
    t.fails(Method::POST, &path, json!({"on": "2026-03-02"}), 422).await; t.fails(Method::POST, &path, json!({"on": "2026-03-20"}), 422).await;
    // People without the right to plan don't, and a guest sees nothing of it.
    m.fails(Method::POST, &path, json!({"on": "2026-03-03"}), 403).await; let g = t.member("gil", "guest", &[]).await; let s = g.req(Method::GET, &format!("/bookings/preview?user_id={}&start_date=2026-03-02&end_date=2026-03-04&amount=8", m.user), Value::Null).await.0; assert!(s.is_client_error());
    // Nobody chosen yet: the usual week counts, without its holidays.
    t.post("/r/holidays", json!({"name": "Fair", "date": "2026-03-03"})).await; let v = t.get("/bookings/preview?start_date=2026-03-02&end_date=2026-03-08&measure=share&amount=50").await; num!(v["days"], 4); num!(v["minutes"], 960);
    let words = t.get("/context/find?q=hours%20in%20all%20booked").await; assert!(words.to_string().contains("bookings"), "{words}");
}
