//! What people cost and are sold for: levels, prices from a day on, what differs in a project, why a price applies, and changing many.
mod common;
mod kit;
#[path = "common/biz.rs"] mod biz;
use axum::http::Method;
use biz::{id, n, uid};
use chrono::{Days, NaiveDate};
use common::{T, boot, enc};
use common::Leaks as _;
use kit::raw;
use serde_json::{Value, json};

/// A file sent as it is. (status, bytes)
async fn file(t: &T, m: Method, path: &str, body: String) -> (u16, String) {
    let r = axum::http::Request::builder().method(m).uri(format!("/api/v1{path}")).header("cookie", &t.cookie).header("x-keystead", "1").header("content-type", "text/csv").body(axum::body::Body::from(body)).unwrap();
    let r = tower::ServiceExt::oneshot(t.router.clone(), r).await.unwrap(); (r.status().as_u16(), String::from_utf8_lossy(&axum::body::to_bytes(r.into_body(), 1 << 26).await.unwrap()).into_owned())
}
fn plus(d: NaiveDate, n: i64) -> NaiveDate { if n < 0 { d - Days::new(n.unsigned_abs()) } else { d + Days::new(n as u64) } }
async fn why(t: &T, q: &str) -> Value { t.get(&format!("/rates/explain?{q}")).await }
async fn person(t: &T, name: &str) -> Value { t.get("/rates/people").await["people"].as_array().unwrap().iter().find(|p| p["name"] == name).unwrap_or_else(|| panic!("no {name}")).clone() }
async fn price(t: &T, user: &str, b: Value) -> Value { t.put(&format!("/rates/people/{user}"), b).await }
async fn project(t: &T, b: Value) -> Value { let mut v = json!({"name": "Site", "billing": "time_materials", "status": "active"}); v.as_object_mut().unwrap().extend(b.as_object().unwrap().clone()); t.post("/r/projects", v).await }
async fn log(t: &T, p: &Value, on: NaiveDate, more: Value) -> Value { let mut b = json!({"date": on, "minutes": 60, "billable": true, "project_id": p["id"]}); b.as_object_mut().unwrap().extend(more.as_object().unwrap().clone()); t.post("/r/time_entries", b).await }
/// What the entry says and what the reasons say, as (price, cost).
async fn kept(t: &T, e: &Value) -> (f64, f64) { let e = t.reload("time_entries", e).await; ((n(&e["bill_rate"]) * 100.0).round() / 100.0, n(&e["cost_rate"])) }

#[tokio::test]
async fn the_nearest_price_wins_and_says_which_it_beat() {
    let t = boot().await; let m = t.member("mia", "member", &[]).await; let co = t.company("Globex").await; let u = m.user.clone(); let today = t.today().await;
    let senior = t.post("/r/job_levels", json!({"name": "Senior", "bill_rate": 90, "cost_rate": 45})).await; let dev = t.post("/r/job_roles", json!({"name": "Developer"})).await;
    price(&t, &u, json!({"job_level_id": senior["id"]})).await; t.sql(&format!("update people_profiles set job_role_id = '{}' where user_id = '{u}'", id(&dev))).await;
    let p = project(&t, json!({"company_id": co["id"]})).await; let q = format!("user_id={u}&project_id={}", id(&p)); let now = async |src: &str, want: f64| { let v = why(&t, &q).await; assert_eq!(v["price_source"], src, "{v}"); num!(v["price"], want); v };
    // Level, then role, then the person's own, then the default card, then the client's card, then what was agreed on the project.
    let v = now("level", 90.0).await; num!(v["cost"], 45); num!(v["margin_pct"], 50); assert_eq!(v["cost_source"], "level");
    t.patch(&format!("/r/job_roles/{}", id(&dev)), json!({"bill_rate": 100, "cost_rate": 50})).await; num!(now("role", 100.0).await["cost"], 50);
    price(&t, &u, json!({"bill_rate": 110, "cost_rate": 55})).await; num!(now("person", 110.0).await["cost"], 55);
    let card = t.post("/r/rate_cards", json!({"name": "Usual", "is_default": true})).await; let row = async |c: &Value, b: Value| { let mut v = json!({"rate_card_id": c["id"]}); v.as_object_mut().unwrap().extend(b.as_object().unwrap().clone()); t.post("/r/rates", v).await };
    row(&card, json!({"job_level_id": senior["id"], "hourly": 120})).await; now("card", 120.0).await;
    row(&card, json!({"job_role_id": dev["id"], "hourly": 125})).await; now("card", 125.0).await; row(&card, json!({"job_role_id": dev["id"], "job_level_id": senior["id"], "hourly": 130})).await; now("card", 130.0).await;
    let theirs = t.post("/r/rate_cards", json!({"name": "Globex", "company_id": co["id"]})).await; row(&theirs, json!({"job_level_id": senior["id"], "hourly": 140})).await; now("client_card", 140.0).await;
    let on = t.post("/r/project_members", json!({"project_id": p["id"], "user_id": u, "bill_rate": 1200, "bill_per": "day", "day_hours": 7.5})).await; let v = now("project", 160.0).await;
    let rules: Vec<&str> = v["rules"].as_array().unwrap().iter().map(|r| r["source"].as_str().unwrap()).collect(); assert_eq!(rules, ["project", "client_card", "card", "card", "card", "person", "role", "level"], "{v}"); assert_eq!(v["rules"].as_array().unwrap().iter().filter(|r| r["wins"] == true).count(), 1);
    assert_eq!(v["rules"][0]["object"]["id"], on["id"]); assert!(v["rules"][0]["label"].as_str().unwrap().contains("1200 a day of 7.5 hours"), "{v}"); assert!(v["summary"].as_str().unwrap().starts_with("160 "), "{v}");
    // What is logged gets just that, and tells the same.
    let e = log(&m, &p, today, json!({})).await; assert_eq!(kept(&t, &e).await, (160.0, 55.0)); let v = why(&t, &format!("time_entry_id={}", id(&e))).await; assert_eq!(v["kept"]["same"], true, "{v}");
    // Another level in this project alone.
    let junior = t.post("/r/job_levels", json!({"name": "Junior", "bill_rate": 60})).await; row(&card, json!({"job_level_id": junior["id"], "hourly": 70})).await; t.patch(&format!("/r/project_members/{}", id(&on)), json!({"bill_rate": null, "job_level_id": junior["id"], "job_role_id": null, "cost_rate": 58})).await;
    let v = why(&t, &q).await; assert_eq!((v["level"]["name"].as_str(), v["cost_source"].as_str()), (Some("Junior"), Some("project")), "{v}"); num!(v["price"], 125); num!(v["cost"], 58); let v = why(&t, &format!("user_id={u}")).await; assert_eq!(v["level"]["name"], "Senior"); num!(v["cost"], 55);
    t.fails(Method::DELETE, &format!("/r/job_levels/{}", id(&senior)), Value::Null, 409).await; t.fails(Method::GET, "/rates/explain", Value::Null, 422).await;
}

#[tokio::test]
async fn percentages_come_off_once_and_surcharges_go_on_top() {
    let t = boot().await; let u = t.user.clone(); let co = t.company("Globex").await; price(&t, &u, json!({"bill_rate": 100, "cost_rate": 40})).await; let p = project(&t, json!({"company_id": co["id"]})).await;
    let weekend = t.post("/r/work_types", json!({"name": "Weekend", "billable": true, "surcharge_pct": 50})).await; let q = format!("user_id={u}&project_id={}", id(&p)); let at = async |want: f64| { let v = why(&t, &q).await; num!(v["price"], want); v };
    t.patch(&format!("/r/companies/{}", id(&co)), json!({"rate_discount_pct": 5})).await; at(95.0).await; t.patch(&format!("/r/projects/{}", id(&p)), json!({"rate_discount_pct": 10})).await; at(90.0).await;
    let m = t.post("/r/project_members", json!({"project_id": p["id"], "user_id": u, "discount_pct": 20})).await; at(80.0).await; let v = why(&t, &format!("{q}&work_type_id={}", id(&weekend))).await; num!(v["price"], 120); num!(v["cost"], 40); assert_eq!(v["steps"].as_array().unwrap().len(), 3, "{v}");
    // 0 % here means none, although the project gives one; an agreed price has nothing taken off but still costs more at weekends.
    let path = format!("/r/project_members/{}", id(&m)); t.patch(&path, json!({"discount_pct": 0})).await; at(100.0).await; t.fails(Method::PATCH, &path, json!({"discount_pct": 10, "bill_rate": 70}), 422).await; t.patch(&path, json!({"discount_pct": null, "bill_rate": 70})).await; at(70.0).await; num!(why(&t, &format!("{q}&work_type_id={}", id(&weekend))).await["price"], 105);
    // A card that has a price for weekends already means it.
    t.del(&path).await; let card = t.post("/r/rate_cards", json!({"name": "Theirs", "company_id": co["id"]})).await; t.post("/r/rates", json!({"rate_card_id": card["id"], "work_type_id": weekend["id"], "hourly": 200})).await; num!(why(&t, &format!("{q}&work_type_id={}", id(&weekend))).await["price"], 180);
    for (r, i, k, bad) in [("companies", id(&co), "rate_discount_pct", 101), ("projects", id(&p), "rate_discount_pct", -1), ("work_types", id(&weekend), "surcharge_pct", -5)] { t.fails(Method::PATCH, &format!("/r/{r}/{i}"), json!({k: bad}), 422).await; }
}

#[tokio::test]
async fn a_price_counts_from_its_day_and_nothing_old_moves() {
    let t = boot().await; let m = t.member("mia", "member", &[]).await; let u = m.user.clone(); let today = t.today().await; let p = project(&t, json!({})).await;
    // As before: written on the profile. The first one counts for the time before it as well.
    let prof = t.post("/r/people_profiles", json!({"user_id": u, "cost_rate": 50, "bill_rate": 100})).await; let old = log(&m, &p, plus(today, -20), json!({})).await; assert_eq!(kept(&t, &old).await, (100.0, 50.0)); let mine = kept(&t, &old).await;
    let v = price(&t, &u, json!({"starts_on": plus(today, 10), "cost_rate": 62, "bill_rate": 140, "note": "Promotion"})).await; let l = v["over_time"].as_array().unwrap(); assert_eq!((l.len(), l[0]["state"].as_str(), l[1]["state"].as_str()), (2, Some("coming"), Some("now")), "{v}"); num!(v["now"]["cost"], 50); num!(v["now"]["next"]["bill_rate"], 140);
    let q = |d: i64| format!("user_id={u}&on={}", plus(today, d)); num!(why(&t, &q(9)).await["price"], 100); num!(why(&t, &q(10)).await["price"], 140); num!(why(&t, &q(400)).await["cost"], 62); num!(why(&t, &q(-400)).await["price"], 100); num!(t.reload("people_profiles", &prof).await["bill_rate"], 100);
    // Only what is said changes; the rest is as it was the day before. The same day again corrects it.
    let v = price(&t, &u, json!({"starts_on": plus(today, 20), "cost_rate": 65})).await; num!(v["over_time"][0]["bill_rate"], 140); let v = price(&t, &u, json!({"starts_on": plus(today, 20), "cost_rate": 66})).await; assert_eq!(v["over_time"].as_array().unwrap().len(), 3); num!(v["over_time"][0]["cost_rate"], 66);
    t.fails(Method::POST, "/r/person_rates", json!({"user_id": u, "starts_on": plus(today, 20), "cost_rate": 1}), 422).await; t.fails(Method::PUT, &format!("/rates/people/{u}"), json!({"bill_rate": -1}), 422).await; t.fails(Method::PUT, &format!("/rates/people/{u}"), json!({"price": 1}), 422).await;
    // On the profile: from today. Work logged for a day before keeps yesterday's price, and what is logged stays.
    t.patch(&format!("/r/people_profiles/{}", id(&prof)), json!({"bill_rate": 110})).await; assert_eq!(kept(&t, &old).await, mine); num!(why(&t, &q(-1)).await["price"], 100); num!(why(&t, &q(0)).await["price"], 110); num!(why(&t, &q(10)).await["price"], 140);
    let l = log(&m, &p, plus(today, -1), json!({})).await; assert_eq!(kept(&t, &l).await.0, 100.0); let l = log(&m, &p, today, json!({})).await; assert_eq!(kept(&t, &l).await.0, 110.0);
    // The day comes: the profile follows, without a new row of its own.
    t.sql(&format!("alter table person_rates disable trigger shown; update person_rates set starts_on = starts_on - 1 where user_id = '{u}' and starts_on = org_today(); update person_rates set starts_on = org_today() where user_id = '{u}' and starts_on = org_today() + 10; alter table person_rates enable trigger shown")).await;
    num!(t.reload("people_profiles", &prof).await["bill_rate"], 110); keystead_server::business::rates::upkeep(&t.app).await.unwrap();
    num!(t.reload("people_profiles", &prof).await["bill_rate"], 140); assert_eq!(t.get(&format!("/rates/people/{u}")).await["over_time"].as_array().unwrap().len(), 4);
    // Taking a price back opens the one before.
    let l = t.get(&format!("/rates/people/{u}")).await; let now = l["over_time"].as_array().unwrap().iter().find(|x| x["state"] == "now").unwrap().clone(); t.del(&format!("/r/person_rates/{}", id(&now))).await; num!(person(&t, "mia").await["price"], 110);
}

#[tokio::test]
async fn projects_hold_periods_and_gaps_fall_back_to_the_person() {
    let t = boot().await; let m = t.member("mia", "member", &[]).await; let u = m.user.clone(); let today = t.today().await; let p = project(&t, json!({"currency": "EUR"})).await; let d = |n| plus(today, n);
    // Somebody without a profile: priced through the project alone.
    let first = t.post("/r/project_members", json!({"project_id": p["id"], "user_id": u, "bill_rate": 80, "starts_on": d(-30), "ends_on": d(-10)})).await; let q = |n| format!("user_id={u}&project_id={}&on={}", id(&p), d(n));
    num!(why(&t, &q(-10)).await["price"], 80); let v = why(&t, &q(-9)).await; num!(v["price"], 0); assert_eq!(v["gaps"], json!(["no_cost"])); assert!(v["price_source"].is_null());
    price(&t, &u, json!({"cost_rate": 40, "bill_rate": 90})).await; num!(why(&t, &q(-9)).await["price"], 90);
    // Twice on the project, one inside the other: the one that began last counts, then the first again.
    t.patch(&format!("/r/project_members/{}", id(&first)), json!({"ends_on": null})).await; t.post("/r/project_members", json!({"project_id": p["id"], "user_id": u, "bill_rate": 95, "starts_on": d(-5), "ends_on": d(5)})).await;
    for (n, want) in [(-31, 90), (-30, 80), (-6, 80), (-5, 95), (5, 95), (6, 80)] { num!(why(&t, &q(n)).await["price"], want); }
    t.fails(Method::PATCH, &format!("/r/project_members/{}", id(&first)), json!({"ends_on": d(-40)}), 422).await; t.fails(Method::PATCH, &format!("/r/project_members/{}", id(&first)), json!({"day_hours": 30}), 422).await;
    let v = person(&t, "mia").await; assert_eq!((v["projects"].as_array().unwrap().len(), v["projects"][0]["name"].as_str()), (2, Some("Site")), "{v}");
}

#[tokio::test]
async fn cards_and_projects_in_other_money() {
    let t = boot().await; let u = t.user.clone(); let base = t.get("/rates/people").await["currency"].as_str().unwrap().to_string(); let other = if base == "USD" { "EUR" } else { "USD" }; let co = t.company("Globex").await;
    t.post("/r/exchange_rates", json!({"currency": other, "rate": 0.5, "date": "2020-01-01"})).await; let p = project(&t, json!({"company_id": co["id"], "currency": other})).await;
    let c = t.post("/r/rate_cards", json!({"name": "Abroad", "company_id": co["id"], "currency": other})).await; t.post("/r/rates", json!({"rate_card_id": c["id"], "user_id": u, "hourly": 200})).await; let q = format!("user_id={u}&project_id={}", id(&p));
    let v = why(&t, &q).await; num!(v["price"], 100); num!(v["project_price"]["amount"], 200); assert_eq!(v["project_price"]["currency"], other);
    t.post("/r/project_members", json!({"project_id": p["id"], "user_id": u, "bill_rate": 300, "cost_rate": 70})).await; let v = why(&t, &q).await; num!(v["price"], 150); num!(v["cost"], 70);
}

/// The story told and the price that counts are worked out in two places; whatever is thrown at them, they agree.
#[tokio::test]
async fn the_reasons_and_the_price_agree() {
    let t = boot().await; let today = t.today().await; let mut seed = 7u64; let mut roll = move |n: u64| { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (seed >> 33) % n };
    let mut users = vec![t.user.clone()]; for i in 0..4 { users.push(t.member(&format!("p{i}"), "member", &[]).await.user); }
    let mut sql = String::from("insert into exchange_rates (currency, rate, date) values ('CHF', 0.7, '2020-01-01');"); let ids: Vec<Vec<uuid::Uuid>> = (0..5).map(|_| (0..3).map(|_| uuid::Uuid::new_v4()).collect()).collect(); let (roles, levels, cos, types, pros) = (&ids[0], &ids[1], &ids[2], &ids[3], &ids[4]);
    let opt = |on: bool, v: String| if on { v } else { "null".into() }; let q = |u: &uuid::Uuid| format!("'{u}'");
    for i in 0..3 { sql += &format!("insert into job_roles (id, name, bill_rate, cost_rate) values ('{}', 'R{i}', {}, {}); insert into job_levels (id, name, bill_rate, cost_rate) values ('{}', 'L{i}', {}, {}); insert into companies (id, name, rate_discount_pct) values ('{}', 'C{i}', {}); insert into work_types (id, name, surcharge_pct) values ('{}', 'T{i}', {});", roles[i], roll(2) * 71, roll(2) * 31, levels[i], roll(2) * 61, roll(2) * 29, cos[i], opt(roll(2) == 0, "7.5".into()), types[i], opt(roll(2) == 0, "33".into()));
        sql += &format!("insert into projects (id, name, company_id, billing, currency, rate_discount_pct) values ('{}', 'P{i}', '{}', 'time_materials', {}, {});", pros[i], cos[i], opt(i == 1, "'CHF'".into()), opt(roll(2) == 0, "12".into())); }
    for (i, u) in users.iter().enumerate() { sql += &format!("insert into people_profiles (user_id, job_role_id) values ('{u}', {}) on conflict (org_id, user_id) do update set job_role_id = excluded.job_role_id;", opt(i != 2, q(&roles[i % 3])));
        for d in [-60i64, 5] { if roll(4) > 0 { sql += &format!("insert into person_rates (user_id, starts_on, job_level_id, cost_rate, bill_rate) values ('{u}', '{}', {}, {}, {});", plus(today, d), opt(roll(3) > 0, q(&levels[roll(3) as usize])), roll(2) * 47, roll(2) * 83); } }
        for p in pros { for _ in 0..roll(3) { let a = roll(40) as i64 - 20; let kind = roll(3); sql += &format!("insert into project_members (project_id, user_id, job_role_id, job_level_id, bill_rate, bill_per, day_hours, discount_pct, cost_rate, starts_on, ends_on) values ('{p}', '{u}', {}, {}, {}, '{}', {}, {}, {}, {}, {});", opt(roll(3) == 0, q(&roles[roll(3) as usize])), opt(roll(3) == 0, q(&levels[roll(3) as usize])), opt(kind == 0, "810".into()), if roll(2) == 0 { "day" } else { "hour" }, opt(roll(2) == 0, "7.5".into()), opt(kind == 1, (roll(3) * 10).to_string()), opt(roll(4) == 0, "52.5".into()), opt(roll(2) == 0, format!("'{}'", plus(today, a))), opt(roll(2) == 0, format!("'{}'", plus(today, a + 15)))); } } }
    for (c, co) in cos.iter().enumerate().take(3) { let k = uuid::Uuid::new_v4(); sql += &format!("insert into rate_cards (id, name, is_default, company_id, currency, valid_from) values ('{k}', 'K{c}', {}, {}, {}, {});", c == 0, opt(c > 0, q(co)), opt(c == 2, "'CHF'".into()), opt(c == 1, format!("'{today}'")));
        for r in 0..6 { sql += &format!("insert into rates (rate_card_id, user_id, job_role_id, job_level_id, work_type_id, hourly) values ('{k}', {}, {}, {}, {}, {});", opt(roll(4) == 0, format!("'{}'", users[roll(5) as usize])), opt(roll(2) == 0, q(&roles[roll(3) as usize])), opt(roll(2) == 0, q(&levels[roll(3) as usize])), opt(roll(2) == 0, q(&types[roll(3) as usize])), 100 + r * 7); } }
    t.sql(&sql).await; let mut seen = std::collections::HashSet::new();
    for i in 0..400 { let who = match roll(8) { 0 => format!("job_role_id={}&job_level_id={}", roles[roll(3) as usize], levels[roll(3) as usize]), 1 => format!("job_level_id={}", levels[roll(3) as usize]), _ => format!("user_id={}", users[roll(5) as usize]) };
        let v = why(&t, &format!("{who}{}{}&on={}", if roll(5) > 0 { format!("&project_id={}", pros[roll(3) as usize]) } else { String::new() }, if roll(2) == 0 { format!("&work_type_id={}", types[roll(3) as usize]) } else { String::new() }, plus(today, roll(50) as i64 - 25))).await;
        let told = v["steps"].as_array().unwrap().last().map_or(0.0, |s| n(&s["amount"])); assert!((told - n(&v["price"])).abs() < 0.011, "{i}: {v}"); let cost = v["cost_rules"].as_array().unwrap().first().map_or(0.0, |s| n(&s["amount"])); assert!((cost - n(&v["cost"])).abs() < 0.006, "{i}: {v}"); seen.insert(v["price_source"].to_string()); }
    assert!(seen.len() >= 5, "too little tried: {seen:?}");
}

#[tokio::test]
async fn a_salary_becomes_a_cost_with_every_step_shown_and_is_only_kept_when_asked() {
    let t = boot().await; let m = t.member("mia", "member", &[]).await; let boss = t.member("boss", "manager", &[]).await; let fin = t.member("fin", "member", &["finance:write"]).await;
    let v = t.post("/rates/cost", json!({"salary": 60000, "employer_pct": 25, "extra_costs": 5000, "weekly_hours": 40, "holiday_days": 10, "vacation_days": 25, "sick_days": 5, "billable_pct": 80, "margin_pct": 50, "round": 1})).await;
    // 80,000 a year; 40 × 365/7 = 2,085.71 h less 40 days of 8 h = 1,765.71 h; 45.31 an hour worked; 1,412.57 h billed; 56.63; twice that.
    num!(v["cost_rate"], 45.31); num!(v["bill_rate"], 113); let keys: Vec<&str> = v["steps"].as_array().unwrap().iter().map(|s| s["key"].as_str().unwrap()).collect(); assert_eq!(keys, ["total", "paid_hours", "off_hours", "worked_hours", "billable_hours", "cost_worked", "cost_billable", "price"]);
    num!(t.post("/rates/cost", json!({"salary": 60000, "employer_pct": 25, "extra_costs": 5000, "weekly_hours": 40, "holiday_days": 10, "vacation_days": 25, "sick_days": 5, "billable_pct": 80, "over": "billable"})).await["cost_rate"], 56.63);
    // Half the week for half the pay costs the same an hour; it comes from their own schedule.
    let full = t.post("/rates/cost", json!({"user_id": m.user, "salary": 60000})).await; num!(full["inputs"]["weekly_hours"], 40); t.post("/r/work_schedules", json!({"user_id": m.user, "starts_on": "2020-01-01", "hours": [8, 8, 4, 0, 0, 0, 0]})).await;
    for n in 0..7 { let on = chrono::Utc::now().date_naive() + Days::new(n); num!(t.post("/rates/cost", json!({"user_id": m.user, "salary": 30000, "on": on})).await["inputs"]["weekly_hours"], 20); }
    let half = t.post("/rates/cost", json!({"user_id": m.user, "salary": 30000})).await; let w = n(&half["inputs"]["weekly_hours"]); assert!((w - 20.0).abs() < 0.2, "{half}"); assert!((n(&half["cost_rate"]) - n(&full["cost_rate"])).abs() < 1.0, "{} {}", half["cost_rate"], full["cost_rate"]); assert_eq!(half["from"]["weekly_hours"], "schedule");
    let v = t.post("/rates/cost", json!({"day_rate": 640, "day_hours": 8, "margin_pct": 20, "round": 5})).await; num!(v["cost_rate"], 80); num!(v["bill_rate"], 100); for b in [json!({}), json!({"salary": 1, "day_rate": 1}), json!({"salary": 1, "vacation_days": 365}), json!({"salary": 1, "margin_pct": 100}), json!({"salary": 1, "round": 3})] { t.fails(Method::POST, "/rates/cost", b, 422).await; }
    // Nothing of that was stored. Keeping it is for people who look after finance; a manager may work out but not read.
    let path = format!("/rates/salaries/{}", m.user); assert_eq!(t.get(&path).await["kept"], false); fin.put(&path, json!({"salary": 60000, "employer_pct": 25})).await; num!(t.get(&path).await["salary"], 60000); for x in [&boss, &m] { x.fails(Method::GET, &path, Value::Null, 403).await; x.fails(Method::PUT, &path, json!({"salary": 1}), 403).await; }
    let row: (String,) = sqlx::query_as("select secret from person_salaries").fetch_one(&mut *t.system().await.c).await.unwrap(); assert!(!row.0.leaks("60000")); assert_eq!(t.get(&format!("/rates/people/{}", m.user)).await["salary_kept"], true); assert_eq!(boss.get(&format!("/rates/people/{}", m.user)).await["salary_kept"], false);
    let a = t.post("/agents", json!({"name": "Helper", "template": "full"})).await; let k = t.post(&format!("/agents/{}/key", id(&a)), json!({})).await["key"].as_str().unwrap().to_string(); let (s, _, v) = raw(&t, Method::GET, &path, &[("authorization", &format!("Bearer {k}"))], Value::Null).await; assert_eq!(s, 403, "{v}");
    let log = t.get("/org/audit-log?limit=50").await.to_string(); assert!(log.contains("salary_shown") && !log.leaks("60000"), "{log}"); t.del(&path).await; assert_eq!(t.get(&path).await["kept"], false);
}

#[tokio::test]
async fn many_at_once_with_a_look_first_and_a_way_back() {
    let t = boot().await; let today = t.today().await; let on = plus(today, 10); let co = t.company("Globex").await; let (a, b, c) = (t.member("ana", "member", &[]).await, t.member("ben", "member", &[]).await, t.member("cem", "member", &[]).await); let role = t.post("/r/job_roles", json!({"name": "Dev", "bill_rate": 80, "cost_rate": 30})).await;
    price(&t, &a.user, json!({"cost_rate": 50, "bill_rate": 103})).await; price(&t, &b.user, json!({"cost_rate": 60, "bill_rate": 120})).await; price(&t, &b.user, json!({"starts_on": plus(on, 5), "bill_rate": 150})).await; t.sql(&format!("insert into people_profiles (user_id, job_role_id) values ('{}', '{}')", c.user, id(&role))).await;
    let p = project(&t, json!({"company_id": co["id"], "budget_amount": 450, "due_date": plus(on, 60)})).await; let wd = (0..7).map(|i| plus(on, i)).find(|d| !matches!(chrono::Datelike::weekday(d), chrono::Weekday::Sat | chrono::Weekday::Sun)).unwrap();
    a.post("/r/time_entries", json!({"project_id": p["id"], "date": wd, "minutes": 240, "status": "planned", "billable": true})).await; let old = log(&a, &p, today, json!({})).await;
    let card = t.post("/r/rate_cards", json!({"name": "Globex", "company_id": t.company("Other").await["id"]})).await; t.post("/r/rates", json!({"rate_card_id": card["id"], "job_role_id": role["id"], "hourly": 100})).await;
    let ask = json!({"starts_on": on, "who": {"everybody": true}, "price": {"pct": 5}, "round": 1, "rate_card_ids": [card["id"]]}); let v = t.post("/rates/changes/preview", ask.clone()).await;
    let ana = v["people"].as_array().unwrap().iter().find(|x| x["name"] == "ana").unwrap(); num!(ana["price"]["to"], 108); assert_eq!(v["people"].as_array().unwrap().len(), 2, "{v}"); let left = v["left_alone"].as_array().unwrap().iter().find(|x| x["name"] == "cem").unwrap(); assert!(left["notes"][0].as_str().unwrap().contains("role"), "{left}");
    assert!(v["people"].as_array().unwrap().iter().any(|x| x["name"] == "ben" && x["notes"][0].as_str().unwrap().contains("which stays"))); let pr = &v["projects"][0]; num!(pr["value"]["from"], 412); num!(pr["value"]["to"], 432); assert_eq!(pr["over_budget"], json!({"from": true, "to": true})); num!(v["rate_cards"][0]["changes"][0]["to"], 105);
    // Looking changed nothing.
    assert_eq!(t.get("/r/rate_changes").await["total"], 0); num!(why(&t, &format!("user_id={}&on={on}", a.user)).await["price"], 103);
    let mut go = ask.clone(); go["key"] = v["key"].clone(); price(&t, &a.user, json!({"bill_rate": 110})).await; t.fails(Method::POST, "/rates/changes", go.clone(), 409).await; go["key"] = t.post("/rates/changes/preview", ask).await["key"].clone(); let ch = t.post("/rates/changes", go).await;
    let q = |u: &str, d: NaiveDate| format!("user_id={u}&on={d}"); num!(why(&t, &q(&a.user, plus(on, -1))).await["price"], 110); num!(why(&t, &q(&a.user, on)).await["price"], 116); num!(why(&t, &q(&b.user, on)).await["price"], 126); num!(why(&t, &q(&b.user, plus(on, 5))).await["price"], 150); assert_eq!(kept(&t, &old).await.0, 103.0);
    assert_eq!(t.get("/r/rate_cards").await["total"], 2); assert_eq!(t.reload("rate_cards", &card).await["valid_to"], json!(plus(on, -1)));
    // Undone: all but what somebody set by hand since.
    price(&t, &b.user, json!({"starts_on": on, "bill_rate": 130})).await; let u = t.put(&format!("/rates/changes/{}/undo", id(&ch)), json!({})).await; assert_eq!(u["kept"], json!(["ben"])); num!(why(&t, &q(&a.user, on)).await["price"], 110); num!(why(&t, &q(&b.user, on)).await["price"], 130); assert_eq!(t.get("/r/rate_cards").await["total"], 1); assert!(t.reload("rate_cards", &card).await["valid_to"].is_null());
    t.fails(Method::PUT, &format!("/rates/changes/{}/undo", id(&ch)), json!({}), 409).await;
    // Once it has begun there is no way back; levels, amounts and people without one of their own.
    let l = t.post("/r/job_levels", json!({"name": "Lead"})).await; price(&t, &c.user, json!({"job_level_id": l["id"]})).await; let now = t.post("/rates/changes", json!({"starts_on": today, "who": {"job_level_ids": [l["id"]]}, "price": {"add": 5}, "own_for_all": true})).await; num!(person(&t, "cem").await["own_price"], 85); t.fails(Method::PUT, &format!("/rates/changes/{}/undo", id(&now)), json!({}), 409).await;
    for b in [json!({"starts_on": plus(today, -1), "who": {"everybody": true}, "price": {"pct": 5}}), json!({"starts_on": on, "who": {"everybody": true}}), json!({"starts_on": on, "price": {"pct": 5}}), json!({"starts_on": on, "who": {"everybody": true}, "price": {"pct": 5, "add": 1}}), json!({"starts_on": on, "who": {"everybody": true}, "price": {"pct": 501}})] { t.fails(Method::POST, "/rates/changes/preview", b, 422).await; }
}

#[tokio::test]
async fn open_time_can_get_the_price_it_should_have_had() {
    let t = boot().await; let m = t.member("mia", "member", &[]).await; let today = t.today().await; let p = project(&t, json!({})).await; price(&t, &m.user, json!({"cost_rate": 50, "bill_rate": 100})).await;
    let open = log(&m, &p, plus(today, -3), json!({})).await; let done = log(&m, &p, plus(today, -2), json!({})).await; let before = log(&m, &p, plus(today, -9), json!({})).await; t.sql(&format!("update time_entries set status = 'approved' where id = '{}'", id(&done))).await;
    let l = t.get(&format!("/rates/people/{}", m.user)).await; t.patch(&format!("/r/person_rates/{}", id(&l["over_time"][0])), json!({"bill_rate": 120})).await; assert_eq!(kept(&t, &open).await.0, 100.0); let v = why(&t, &format!("time_entry_id={}", id(&open))).await; assert_eq!(v["kept"]["same"], false); num!(v["kept"]["price"], 100); num!(v["price"], 120);
    let ask = json!({"from": plus(today, -5)}); let v = t.post("/rates/reprice/preview", ask.clone()).await; assert_eq!((v["entries"].clone(), v["closed"].clone()), (json!(1), json!(1)), "{v}"); num!(v["value"]["to"], 120); assert_eq!(kept(&t, &open).await.0, 100.0);
    m.fails(Method::POST, "/rates/reprice", ask.clone(), 403).await; t.fails(Method::POST, "/rates/reprice", json!({"from": plus(today, -5), "key": "x"}), 409).await; let mut go = ask.clone(); go["key"] = v["key"].clone(); let r = t.post("/rates/reprice", go.clone()).await;
    assert_eq!([kept(&t, &open).await.0, kept(&t, &done).await.0, kept(&t, &before).await.0], [120.0, 100.0, 100.0]); t.fails(Method::POST, "/rates/reprice", ask, 409).await; t.fails(Method::PUT, &format!("/rates/changes/{}/undo", r["change_id"].as_str().unwrap()), json!({}), 409).await;
}

/// Money through every door: nobody without finance reads what a colleague costs or is sold for.
#[tokio::test]
async fn prices_stay_with_finance_whichever_door_is_tried() {
    let t = boot().await; let today = t.today().await; let (m, other) = (t.member("mia", "member", &[]).await, t.member("lou", "member", &[]).await); let reader = t.member("rita", "member", &["finance:read"]).await; let guest = t.member("gus", "guest", &[]).await; let co = t.company("Globex").await;
    let l = t.post("/r/job_levels", json!({"name": "Senior", "bill_rate": 777.25, "cost_rate": 333.25})).await; price(&t, &m.user, json!({"cost_rate": 333.25, "bill_rate": 777.25, "job_level_id": l["id"]})).await; let p = project(&t, json!({"company_id": co["id"], "rate_discount_pct": 33.25})).await; let pm = t.post("/r/project_members", json!({"project_id": p["id"], "user_id": m.user, "bill_rate": 777.25, "cost_rate": 333.25, "note": "x"})).await; let e = log(&m, &p, today, json!({})).await;
    let ch = t.post("/rates/changes", json!({"starts_on": plus(today, 3), "who": {"everybody": true}, "price": {"to": 777.25}, "cost": {"pct": 0.01}})).await; let clean = |v: &Value, at: &str| { let s = v.to_string(); assert!(!s.contains("777.25") && !s.contains("333.25") && !s.contains("333.28") && !s.contains("33.25"), "{at}: {s}"); };
    let u = &m.user; let paths = ["/rates/people".into(), format!("/rates/people/{u}"), format!("/rates/explain?user_id={u}"), format!("/rates/explain?time_entry_id={}", id(&e)), "/rates/settings".to_string(), "/r/person_rates".into(), "/r/job_levels".into(), "/r/rate_changes".into(), format!("/r/rate_changes/{}", id(&ch)), "/r/project_members".into(), format!("/r/project_members/{}", id(&pm)), "/r/projects".into(), "/r/companies".into(), "/people".into(), "/events?limit=100".into(), format!("/events?object_type=project_member&object_id={}", id(&pm)), format!("/r/project_members?filter={}", enc(json!({"field": "cost_rate", "op": "eq", "value": 333.25}))), "/r/project_members/export".into(), "/r/person_rates/export".into(), "/r/time_entries".into(), "/r/people_profiles".into(), "/reports/team-performance?group_by=level".into(), "/reports/utilization?group_by=level".into()];
    for who in [&m, &other, &guest] { for p in &paths { let (_, b) = file(who, Method::GET, p, String::new()).await; clean(&json!(b), p); }
        for (p, b) in [("/rates/changes/preview", json!({"starts_on": plus(today, 3), "who": {"everybody": true}, "price": {"pct": 1}})), ("/rates/reprice/preview", json!({"from": today})), ("/rates/cost", json!({"salary": 1})), ("/rates/changes", json!({"starts_on": plus(today, 3), "who": {"everybody": true}, "price": {"pct": 1}}))] { who.fails(Method::POST, p, b, 403).await; } who.fails(Method::PUT, &format!("/rates/people/{u}"), json!({"bill_rate": 1}), 403).await; }
    // Whoever reads finance sees it and can't change it.
    num!(person(&reader, "mia").await["price"], 777.25); reader.fails(Method::PUT, &format!("/rates/people/{u}"), json!({"bill_rate": 1}), 403).await; reader.fails(Method::POST, "/rates/changes", json!({"starts_on": plus(today, 3), "who": {"everybody": true}, "price": {"pct": 1}}), 403).await;
    // Their own price, when the organisation says so; never the cost, never somebody else's.
    t.put("/rates/settings", json!({"own_price": true})).await; let v = m.get("/rates/people").await; assert_eq!(v["people"].as_array().unwrap().len(), 1, "{v}"); num!(v["people"][0]["price"], 777.25); assert!(!v.to_string().contains("333.25")); let v = m.get(&format!("/rates/explain?user_id={u}")).await; num!(v["price"], 777.25); assert!(!v.to_string().contains("333.25"), "{v}"); other.fails(Method::GET, &format!("/rates/explain?user_id={u}"), Value::Null, 403).await;
    // Another organisation knows none of them.
    let mut far = t.fork(); far.signup("far@example.com", "Far").await; for p in [format!("/rates/people/{u}"), format!("/rates/explain?user_id={u}"), format!("/r/job_levels/{}", id(&l))] { let (s, v) = far.req(Method::GET, &p, Value::Null).await; assert_eq!(s, 404, "{p} {v}"); } far.fails(Method::PUT, &format!("/rates/people/{u}"), json!({"bill_rate": 1}), 404).await; assert_eq!(far.get("/rates/people").await["people"].as_array().unwrap().len(), 1); far.fails(Method::POST, "/r/person_rates", json!({"user_id": u, "bill_rate": 1}), 422).await;
}

#[tokio::test]
async fn agents_look_with_finance_and_change_only_with_a_yes() {
    let t = boot().await; let m = t.member("mia", "member", &[]).await; let on = plus(t.today().await, 9); price(&t, &m.user, json!({"cost_rate": 50, "bill_rate": 100})).await; let (yours, far) = (t.company("Globex").await, t.company("Initech").await); let hidden = project(&t, json!({"name": "Secret one", "company_id": far["id"]})).await; t.post("/r/project_members", json!({"project_id": hidden["id"], "user_id": m.user, "bill_rate": 55})).await;
    let mk = async |r: Value| { let a = t.post("/agents", json!({"name": "Helper", "rules": r})).await; t.post(&format!("/agents/{}/key", id(&a)), json!({})).await["key"].as_str().unwrap().to_string() }; let by = async |k: &str, m: Method, p: &str, b: Value| { let (s, _, v) = raw(&t, m, p, &[("authorization", &format!("Bearer {k}"))], b).await; (s.as_u16(), v) };
    let set = format!("/rates/people/{}", m.user); let raise = json!({"starts_on": on, "who": {"everybody": true}, "price": {"pct": 5}}); let none = mk(json!({"areas": {"projects": "view", "crm": "view"}})).await; for p in ["/rates/people", &format!("/rates/explain?user_id={}", m.user)] { assert_eq!(by(&none, Method::GET, p, Value::Null).await.0, 403); }
    let k = mk(json!({"areas": {"finance": "change", "projects": "view", "crm": "view"}, "companies": [yours["id"]]})).await; let (s, v) = by(&k, Method::GET, "/rates/people", Value::Null).await; assert_eq!(s, 200); assert!(!v.to_string().contains("Secret one"), "{v}"); let (s, v) = by(&k, Method::POST, "/rates/changes/preview", raise.clone()).await; assert_eq!(s, 200, "{v}"); assert_eq!(by(&k, Method::GET, &format!("/rates/explain?user_id={}&project_id={}", m.user, id(&hidden)), Value::Null).await.0, 404);
    let own = t.get(&set).await["over_time"][0]["id"].as_str().unwrap().to_string(); for (m, p, b) in [(Method::PUT, set.clone(), json!({"bill_rate": 1})), (Method::POST, "/rates/changes".into(), raise.clone()), (Method::PATCH, format!("/r/person_rates/{own}"), json!({"bill_rate": 1})), (Method::POST, "/r/person_rates".into(), json!({"user_id": t.user, "bill_rate": 1})), (Method::PUT, "/rates/settings".into(), json!({"own_price": true}))] { let (s, v) = by(&k, m, &p, b).await; assert_eq!(s, 403, "{p} {v}"); }
    let k = mk(json!({"areas": {"finance": "change"}, "acts": {"money": "yes", "bulk": "yes"}})).await; let (s, v) = by(&k, Method::PUT, &set, json!({"bill_rate": 105})).await; assert_eq!(s, 200, "{v}"); let (s, v) = by(&k, Method::POST, "/rates/changes", raise).await; assert_eq!(s, 201, "{v}");
    let (_, v) = by(&k, Method::POST, "/mcp", json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "explain_rate", "arguments": {"user_id": m.user}}})).await; assert!(v["result"]["content"][0]["text"].as_str().unwrap().contains("own price"), "{v}");
}

#[tokio::test]
async fn levels_group_reports_by_the_day_and_files_fill_prices() {
    let t = boot().await; let m = t.member("mia", "member", &[]).await; let today = t.today().await; let p = project(&t, json!({})).await; let (jr, sr) = (t.post("/r/job_levels", json!({"name": "Junior", "position": 1})).await, t.post("/r/job_levels", json!({"name": "Senior", "position": 2})).await);
    let csv = format!("user_id,starts_on,job_level_id,cost_rate,bill_rate\nmia@example.com,,Junior,40,80\nmia@example.com,{},Senior,55,120\nnobody@example.com,,,1,2\n", plus(today, -4)); let (s, b) = file(&t, Method::POST, "/bulk/import?target=person_rates", csv).await; assert_eq!(s, 202, "{b}"); while keystead_server::bulk::work(&t.app).await.unwrap() {}
    let v = t.get(&format!("/rates/people/{}", m.user)).await; assert_eq!(v["over_time"].as_array().unwrap().len(), 2, "{v} {}", t.get("/bulk/jobs").await); num!(v["now"]["price"], 120); assert_eq!(v["now"]["level"]["name"], "Senior");
    log(&m, &p, plus(today, -6), json!({})).await; log(&m, &p, plus(today, -1), json!({"minutes": 120})).await; let r = t.get(&format!("/reports/time?group_by=level&from={}&to={today}", plus(today, -10))).await; let at = |l: &str| n(&r["rows"].as_array().unwrap().iter().find(|x| x["name"] == l).unwrap_or_else(|| panic!("{r}"))["hours"]); assert_eq!((at("Junior"), at("Senior")), (1.0, 2.0)); let _ = (jr, sr, uid(&t.org));
    let (s, b) = file(&t, Method::GET, "/rates/people?format=csv", String::new()).await; assert_eq!(s, 200); assert!(b.contains("mia,Senior") && b.contains("Cost per hour"), "{b}");
}

/// The clients' grid of hours knows roles of a level, beside each other.
#[tokio::test]
async fn a_grid_prices_a_role_by_level() {
    let t = boot().await; let co = t.company("Globex").await; let r = t.post("/r/job_roles", json!({"name": "Developer", "bill_rate": 100, "cost_rate": 50})).await; let l = t.post("/r/job_levels", json!({"name": "Senior", "cost_rate": 70})).await; let c = t.post("/r/rate_cards", json!({"name": "Usual", "is_default": true})).await; for (lv, h) in [(Value::Null, 110), (l["id"].clone(), 150)] { t.post("/r/rates", json!({"rate_card_id": c["id"], "job_role_id": r["id"], "job_level_id": lv, "hourly": h})).await; }
    let q = t.doc("quote", &co, &[]).await; let v = t.put(&format!("/documents/{}/grid", id(&q)), json!({"unit": "phase", "columns": [{"key": "a", "name": "Build"}], "rows": [{"key": "x", "job_role_id": r["id"], "hours": {"a": 10}}, {"key": "y", "job_role_id": r["id"], "job_level_id": l["id"], "hours": {"a": 10}}]})).await;
    num!(v["total"]["price"], 2600); assert_eq!((v["rows"][0]["says"].as_str(), v["rows"][1]["says"].as_str()), (Some("Developer"), Some("Senior Developer")), "{v}");
    t.fails(Method::PUT, &format!("/documents/{}/grid", id(&q)), json!({"unit": "phase", "columns": [{"key": "a", "name": "Build"}], "rows": [{"user_id": t.user, "job_level_id": l["id"], "hours": {"a": 1}}]}), 422).await;
}
