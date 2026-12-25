//! Leave: what somebody has, takes and has left.
mod common; mod kit;
#[path = "common/biz.rs"] mod biz;
use axum::http::Method;
use biz::id;
use chrono::{Datelike, NaiveDate};
use common::{T, boot};
use serde_json::{Value, json};

fn d(y: i32, m: u32, day: u32) -> NaiveDate { NaiveDate::from_ymd_opt(y, m, day).unwrap() }
fn kind(v: &Value, k: &str) -> Value { v["kinds"].as_array().unwrap().iter().find(|x| x["kind"] == k).cloned().unwrap_or(Value::Null) }
async fn off(t: &T, who: &str, kind: &str, a: NaiveDate, b: NaiveDate, status: &str) { t.sql(&format!("insert into time_off (user_id, kind, start_date, end_date, status) values ('{who}', '{kind}', '{a}', '{b}', '{status}')")).await }
/// The first Monday on or after a day.
fn monday(mut x: NaiveDate) -> NaiveDate { while x.weekday().num_days_from_monday() != 0 { x = x.succ_opt().unwrap(); } x }

#[tokio::test]
async fn days_are_counted_from_what_somebody_works() {
    let t = boot().await; let y = t.today().await.year(); let mia = t.member("mia", "member", &[]).await; let last = y - 1;
    assert_eq!(kind(&mia.get("/leave").await, "vacation"), Value::Null, "nothing is worked out until somebody sets a rule");
    t.post("/r/leave_policies", json!({"kind": "vacation", "from_year": last, "days": 25, "carry_max": 5, "carry_until": "03-31"})).await; num!(kind(&mia.get("/leave").await, "vacation")["allowance"], 25);
    // Monday to Friday with a holiday on Wednesday takes four days, the weekend none.
    let mon = monday(d(last, 6, 1)); t.post("/r/holidays", json!({"name": "Fair", "date": mon + chrono::Days::new(2)})).await; off(&t, &mia.user, "vacation", mon, mon + chrono::Days::new(6), "approved").await;
    let v = kind(&mia.get(&format!("/leave?year={last}")).await, "vacation"); num!(v["taken"], 4); num!(v["left"], 21);
    // Ill on one of them: that day is given back.
    off(&t, &mia.user, "sick", mon, mon, "approved").await; let v = mia.get(&format!("/leave?year={last}")).await; num!(kind(&v, "vacation")["taken"], 3); num!(kind(&v, "sick")["taken"], 1); assert_eq!(kind(&v, "sick")["allowance"], Value::Null);
    // 22 are left, five move on, and what isn't used by the end of March is gone.
    let v = kind(&mia.get(&format!("/leave?year={y}")).await, "vacation"); num!(v["carried"], 5); let gone = t.today().await > d(y, 3, 31); num!(v[if gone { "lost" } else { "carried_left" }], 5); num!(v["left"], if gone { 25 } else { 30 });
    // Two days in January come out of the carried ones, so the year's own stay whole.
    let jan = monday(d(y, 1, 8)); off(&t, &mia.user, "vacation", jan, jan + chrono::Days::new(1), "approved").await; let v = kind(&mia.get("/leave").await, "vacation"); num!(v["left"], if gone { 25 } else { 28 });
    // Three days a week give three fifths; somebody who starts in July gets half a year, in half days.
    let kai = t.member("kai", "member", &[]).await; t.sql(&format!("insert into work_schedules (user_id, starts_on, hours) values ('{}', '2020-01-01', '[8,8,8,0,0,0,0]')", kai.user)).await;
    let v = kind(&kai.get("/leave").await, "vacation"); let n = biz::n(&v["allowance"]); assert!((14.5..=15.5).contains(&n), "{v}"); assert_eq!(v["part"]["works"].as_i64().map(|w| (150..=158).contains(&w)), Some(true));
    let new = t.member("new", "member", &[]).await; t.sql(&format!("insert into people_profiles (user_id, start_date) values ('{0}', '{1}') on conflict do nothing; update people_profiles set start_date = '{1}' where user_id = '{0}'", new.user, d(y, 7, 1))).await;
    let v = kind(&new.get("/leave").await, "vacation"); let n = biz::n(&v["allowance"]); assert!((12.0..=13.0).contains(&n) && (n * 2.0).fract() == 0.0, "{v}");
    // An exception for one person and year replaces the rule.
    let a = t.post("/r/leave_allowances", json!({"user_id": new.user, "kind": "vacation", "year": y, "days": 20, "carried": 1.5})).await; let v = kind(&new.get("/leave").await, "vacation"); num!(v["allowance"], 20); num!(v["carried"], 1.5);
    t.del(&format!("/r/leave_allowances/{}", id(&a))).await; assert_ne!(kind(&new.get("/leave").await, "vacation")["allowance"], "20");
    // A new rule from this year on leaves last year as it was.
    t.post("/r/leave_policies", json!({"kind": "vacation", "from_year": y, "days": 30, "carry_max": 0})).await; num!(kind(&mia.get(&format!("/leave?year={last}")).await, "vacation")["allowance"], 25); let v = kind(&mia.get("/leave").await, "vacation"); num!(v["allowance"], 30); num!(v["carried"], 0);
}

#[tokio::test]
async fn asking_for_more_than_is_left() {
    let t = boot().await; let y = t.today().await.year() + 1; let mia = t.member("mia", "member", &[]).await; let boss = t.member("bo", "manager", &[]).await;
    let rule = t.post("/r/leave_policies", json!({"kind": "vacation", "from_year": y, "days": 6})).await; let mon = monday(d(y, 5, 1)); let plus = |n: u64| mon + chrono::Days::new(n); let ask = |a: u64, b: u64| json!({"kind": "vacation", "start_date": plus(a), "end_date": plus(b)});
    let v = mia.get(&format!("/leave/check?start_date={}&end_date={}", plus(0), plus(7))).await; num!(v["days"], 6); assert_eq!((&v["blocked"], &v["message"]), (&json!(false), &Value::Null));
    let v = mia.get(&format!("/leave/check?start_date={}&end_date={}", plus(0), plus(8))).await; num!(v["over_by"], 1); assert_eq!(v["blocked"], true); assert_eq!(v["message"], format!("That takes 7 days, 1 more than is left for {y}"));
    mia.fails(Method::POST, "/r/time_off", ask(0, 8), 422).await;
    // Two requests at the same moment can't both take the last days.
    let (a, b) = tokio::join!(mia.req(Method::POST, "/r/time_off", ask(0, 4)), mia.req(Method::POST, "/r/time_off", ask(14, 18))); let mut codes = [a.0.as_u16(), b.0.as_u16()]; codes.sort(); assert_eq!(codes, [201, 422]);
    let first = if a.0 == 201 { a.1 } else { b.1 }; let v = kind(&mia.get(&format!("/leave?year={y}")).await, "vacation"); num!(v["requested"], 5); num!(v["left"], 6); num!(v["available"], 1);
    // Changing a request counts the changed one, not both. Approving moves the days from asked to booked.
    mia.patch(&format!("/r/time_off/{}", id(&first)), json!({"half_day": true})).await; num!(kind(&mia.get(&format!("/leave?year={y}")).await, "vacation")["requested"], 2.5); boss.post(&format!("/time-off/{}/approve", id(&first)), json!({})).await;
    let v = kind(&mia.get(&format!("/leave?year={y}")).await, "vacation"); num!(v["booked"], 2.5); num!(v["left"], 3.5);
    // A manager can give more, another kind has no rule, and a softer rule only says so.
    boss.post("/r/time_off", json!({"user_id": mia.user, "kind": "vacation", "start_date": plus(28), "end_date": plus(39), "status": "approved"})).await; num!(kind(&mia.get(&format!("/leave?year={y}")).await, "vacation")["left"], -6.5);
    mia.post("/r/time_off", json!({"kind": "sick", "start_date": plus(0), "end_date": plus(30)})).await; mia.fails(Method::POST, "/r/time_off", ask(42, 42), 422).await; t.patch(&format!("/r/leave_policies/{}", id(&rule)), json!({"over": "warn"})).await; mia.post("/r/time_off", ask(42, 42)).await;
    assert_eq!(mia.get(&format!("/leave/check?start_date={}&end_date={}", plus(49), plus(49))).await["blocked"], false);
}

#[tokio::test]
async fn leave_is_private_and_managers_set_it() {
    let t = boot().await; let y = t.today().await.year(); let co = t.company("Globex").await; let (mia, kai, boss, fin, guest, viewer) = (t.member("mia", "member", &[]).await, t.member("kai", "member", &[]).await, t.member("bo", "manager", &[]).await, t.member("fin", "member", &["finance:write"]).await, t.member("gus", "guest", &[]).await, t.member("vic", "viewer", &[]).await);
    let rule = boss.post("/r/leave_policies", json!({"kind": "vacation", "from_year": y, "days": 25})).await; let extra = boss.post("/r/leave_allowances", json!({"user_id": mia.user, "kind": "vacation", "year": y, "days": 28, "note": "Agreed in her contract"})).await;
    for w in [&mia, &kai, &fin] {
        w.fails(Method::POST, "/r/leave_policies", json!({"kind": "sick", "from_year": y, "days": 99}), 403).await; w.fails(Method::PATCH, &format!("/r/leave_policies/{}", id(&rule)), json!({"days": 99}), 403).await; w.fails(Method::DELETE, &format!("/r/leave_policies/{}", id(&rule)), Value::Null, 403).await;
        w.fails(Method::POST, "/r/leave_allowances", json!({"user_id": w.user, "kind": "vacation", "year": y, "days": 99}), 403).await; w.fails(Method::GET, "/leave/team", Value::Null, 403).await;
    }
    mia.fails(Method::DELETE, &format!("/r/leave_allowances/{}", id(&extra)), Value::Null, 403).await; num!(kind(&mia.get("/leave").await, "vacation")["allowance"], 28);
    for w in [&kai, &fin] { w.fails(Method::GET, &format!("/leave?user_id={}", mia.user), Value::Null, 403).await; w.fails(Method::GET, &format!("/leave/check?user_id={}&start_date={y}-05-01&end_date={y}-05-02", mia.user), Value::Null, 403).await; assert!(!w.get("/r/leave_allowances").await.to_string().contains("contract")); }
    num!(kind(&boss.get(&format!("/leave?user_id={}", mia.user)).await, "vacation")["allowance"], 28); let v = boss.get("/leave/team").await; assert!(v["people"].as_array().unwrap().iter().all(|p| p["user_id"] != guest.user.as_str())); assert_eq!(v["people"].as_array().unwrap().iter().filter(|p| !kind(p, "vacation").is_null()).count(), 6);
    let inv = t.post(&format!("/companies/{}/portal/people", id(&co)), json!({"email": "ana@globex.test"})).await; let token = inv["url"].as_str().unwrap().rsplit('/').next().unwrap().to_string(); let (_, h, v) = kit::raw(&t, Method::POST, &format!("/auth/invite/{token}"), &[], json!({"name": "Ana", "password": kit::PASSWORD})).await;
    let ana = T { cookie: kit::session(&h), user: v["user_id"].as_str().unwrap().into(), ..t.fork() }; for w in [&guest, &viewer, &ana] { w.fails(Method::GET, "/leave", Value::Null, 403).await; w.fails(Method::GET, "/r/leave_policies", Value::Null, 403).await; }
    let mut other = t.fork(); other.signup("elsewhere@x.test", "Elsewhere").await; assert!(other.get("/r/leave_policies").await["data"].as_array().unwrap().is_empty()); assert!(kind(&other.get(&format!("/leave?user_id={}", mia.user)).await, "vacation").is_null());
    t.fails(Method::POST, "/r/leave_policies", json!({"kind": "sick", "from_year": y, "days": 5, "carry_until": "31-03"}), 422).await; t.fails(Method::POST, "/r/leave_policies", json!({"kind": "vacation", "from_year": y, "days": 5}), 409).await;
}
