//! Utilisation targets: whose counts, from when, and who may see them. March 2026: the 2nd is a Monday; nobody has days off, so a week is 40 h.
mod common;
#[path = "common/biz.rs"] mod biz;
use axum::http::Method;
use biz::{id, n};
use common::{T, boot};
use serde_json::{Value, json};

fn fig(v: &Value, k: &str) -> Value { v["figures"].as_array().unwrap().iter().find(|f| f["key"] == k).unwrap_or_else(|| panic!("no {k} in {v}"))["value"].clone() }
async fn set(t: &T, b: Value) -> Value { t.post("/r/utilisation_targets", b).await }
async fn week(t: &T, user: &str, a: &str, z: &str) -> Value { t.get(&format!("/time/figures?from={a}&to={z}&user_id={user}")).await }
async fn role(t: &T, user: &str, role: &Value) { t.sql(&format!("insert into people_profiles (user_id) values ('{user}') on conflict (org_id, user_id) do nothing; update people_profiles set job_role_id = '{}' where user_id = '{user}'", id(role))).await }

#[tokio::test]
async fn person_before_role_before_everybody() {
    let t = boot().await; let m = t.member("mia", "member", &[]).await; let r = t.post("/r/job_roles", json!({"name": "Consultant"})).await; role(&t, &m.user, &r).await; let (a, z) = ("2026-03-02", "2026-03-08");
    // Nothing set is no target, and not one of 0 %.
    let v = week(&t, &m.user, a, z).await; for k in ["target_pct", "target_hours", "target_diff"] { assert!(fig(&v, k).is_null(), "{k}: {v}"); }
    let mine = |v: &Value| v["people"].as_array().unwrap().iter().find(|p| p["name"] == "mia").unwrap().clone();
    set(&t, json!({"pct": 50})).await; num!(fig(&week(&t, &m.user, a, z).await, "target_hours"), 20); assert_eq!(mine(&t.get("/time/targets").await)["via"], "company");
    set(&t, json!({"pct": 60, "job_role_id": r["id"]})).await; num!(fig(&week(&t, &m.user, a, z).await, "target_hours"), 24);
    let own = set(&t, json!({"pct": 70, "user_id": m.user})).await; m.post("/r/time_entries", json!({"date": "2026-03-03", "minutes": 480, "billable": true})).await;
    let v = week(&t, &m.user, a, z).await; num!(fig(&v, "target_pct"), 70); num!(fig(&v, "target_hours"), 28); num!(fig(&v, "target_diff"), -20); assert_eq!(mine(&t.get("/time/targets").await)["via"], "person");
    // 0 % is a target; none is none, even where the role has one; and back to the role's.
    let path = format!("/r/utilisation_targets/{}", id(&own)); t.patch(&path, json!({"pct": 0})).await; let v = week(&t, &m.user, a, z).await; num!(fig(&v, "target_hours"), 0); num!(fig(&v, "target_diff"), 8);
    t.patch(&path, json!({"kind": "none"})).await; assert!(fig(&week(&t, &m.user, a, z).await, "target_pct").is_null()); t.patch(&path, json!({"kind": "wider"})).await; num!(fig(&week(&t, &m.user, a, z).await, "target_pct"), 60);
    t.fails(Method::POST, "/r/utilisation_targets", json!({"pct": 60, "job_role_id": r["id"]}), 409).await; t.fails(Method::POST, "/r/utilisation_targets", json!({"pct": 101}), 422).await; t.fails(Method::POST, "/r/utilisation_targets", json!({"user_id": m.user}), 422).await; t.fails(Method::POST, "/r/utilisation_targets", json!({"pct": 1, "user_id": m.user, "job_role_id": r["id"]}), 422).await;
}

#[tokio::test]
async fn a_target_that_changes_counts_for_its_own_days() {
    let t = boot().await; let m = t.member("mia", "member", &[]).await; let (a, z) = ("2026-03-02", "2026-03-15");
    // 50 % for five days, 80 % for five: 20 + 32 = 52 of 80 h, which is 65 %. A day off in the second week leaves 72 h: 20 + 25.6 = 45.6 h, 63.33 %.
    set(&t, json!({"pct": 50, "user_id": m.user})).await; set(&t, json!({"pct": 80, "user_id": m.user, "starts_on": "2026-03-09"})).await;
    let v = week(&t, &m.user, a, z).await; num!(fig(&v, "target_hours"), 52); num!(fig(&v, "target_pct"), 65);
    t.sql(&format!("insert into time_off (user_id, start_date, end_date, status) values ('{}', '2026-03-10', '2026-03-10', 'approved')", m.user)).await; let v = week(&t, &m.user, a, z).await; num!(fig(&v, "target_hours"), 45.6); num!(fig(&v, "target_pct"), 63.33);
    // The report says the same for the person, by week and in total, and opens to the days behind it.
    let r = t.get(&format!("/reports/utilization?from={a}&to={z}&user_id={}", m.user)).await; num!(r["rows"][0]["target_hours"], 45.6); num!(r["totals"]["target_pct"], 63.33); num!(r["totals"]["target_diff"], -45.6);
    let w = t.get(&format!("/reports/utilization?from={a}&to={z}&user_id={}&group_by=week", m.user)).await; num!(w["rows"][0]["target_pct"], 50); num!(w["rows"][1]["target_pct"], 80); num!(w["totals"]["target_hours"], 45.6);
    let r = t.get(&format!("/reports/team-performance?from={a}&to={z}&group_by=user&user_id={}", m.user)).await; num!(r["rows"][0]["target_hours"], 45.6);
    let d = t.post("/reports/utilization/drill", json!({"report": {"from": a, "to": z, "user_id": m.user}, "column": "target_hours"})).await; assert!(d.to_string().contains("45.6"), "{d}");
    // A target that only starts on the way: the days before count neither for nor against it.
    let k = t.member("kai", "member", &[]).await; set(&t, json!({"pct": 100, "user_id": k.user, "starts_on": "2026-03-09"})).await; k.post("/r/time_entries", json!({"date": "2026-03-02", "minutes": 480, "billable": true})).await; let v = week(&t, &k.user, a, z).await; num!(fig(&v, "target_pct"), 100); num!(fig(&v, "target_hours"), 40); num!(fig(&v, "target_diff"), -40);
    let p = t.get(&format!("/planner?from={a}&to={z}")).await; let row = p["people"].as_array().unwrap().iter().find(|x| x["user"]["name"] == "kai").unwrap(); assert!(row["days"]["2026-03-06"]["target"].is_null()); num!(row["days"]["2026-03-09"]["target"], 8);
}

#[tokio::test]
async fn old_weeks_keep_the_role_somebody_had() {
    let t = boot().await; let m = t.member("mia", "member", &[]).await; let (jr, sr) = (t.post("/r/job_roles", json!({"name": "Junior"})).await, t.post("/r/job_roles", json!({"name": "Senior"})).await); role(&t, &m.user, &sr).await;
    set(&t, json!({"pct": 80, "job_role_id": jr["id"]})).await; set(&t, json!({"pct": 60, "job_role_id": sr["id"]})).await;
    // Only today's role is known: it stands in for March, and the answer says so.
    let v = week(&t, &m.user, "2026-03-02", "2026-03-08").await; num!(fig(&v, "target_pct"), 60); assert_eq!(v["roles_known"], false);
    t.sql(&format!("delete from job_role_history where user_id = '{0}'; insert into job_role_history (user_id, job_role_id, since) values ('{0}', '{1}', '2026-01-01'), ('{0}', '{2}', '2026-03-09')", m.user, id(&jr), id(&sr))).await;
    let v = week(&t, &m.user, "2026-03-02", "2026-03-08").await; num!(fig(&v, "target_pct"), 80); assert_eq!(v["roles_known"], true); num!(fig(&week(&t, &m.user, "2026-03-02", "2026-03-15").await, "target_pct"), 70);
}

#[tokio::test]
async fn the_profile_and_the_targets_agree() {
    let t = boot().await; let m = t.member("mia", "member", &[]).await; let day = |n: i64, d: chrono::NaiveDate| (d + chrono::Duration::days(n)).to_string(); let today = t.today().await;
    t.sql(&format!("insert into people_profiles (user_id) values ('{}') on conflict do nothing", m.user)).await; let find = async || t.get("/r/people_profiles?limit=100").await["data"].as_array().unwrap().iter().find(|p| p["user_id"] == m.user.as_str()).unwrap().clone();
    let p = find().await; assert!(p["billable_target"].is_null()); let path = format!("/r/people_profiles/{}", id(&p)); t.patch(&path, json!({"billable_target": 65})).await;
    let l = t.get("/r/utilisation_targets").await; assert_eq!((l["data"].as_array().unwrap().len(), l["data"][0]["starts_on"].as_str()), (1, Some(day(0, today).as_str()))); num!(l["data"][0]["pct"], 65);
    // One for later leaves today's alone and is shown as coming.
    set(&t, json!({"pct": 80, "user_id": m.user, "starts_on": day(30, today)})).await; num!(find().await["billable_target"], 65); let v = t.get(&format!("/time/targets?user_id={}", m.user)).await; num!(v["people"][0]["pct"], 65); num!(v["people"][0]["next"]["pct"], 80); assert_eq!(v["people"][0]["next"]["starts_on"], day(30, today).as_str());
    t.patch(&format!("/r/utilisation_targets/{}", id(&l["data"][0])), json!({"pct": 55})).await; num!(find().await["billable_target"], 55); t.patch(&path, json!({"billable_target": null})).await; assert!(t.get(&format!("/time/targets?user_id={}", m.user)).await["people"][0]["pct"].is_null());
}

#[tokio::test]
async fn others_do_not_see_somebodys_target() {
    let t = boot().await; let (mia, kai, fin, boss) = (t.member("mia", "member", &[]).await, t.member("kai", "member", &[]).await, t.member("fin", "member", &["finance:read"]).await, t.member("bo", "manager", &[]).await); let (r, other) = (t.post("/r/job_roles", json!({"name": "Consultant"})).await, t.post("/r/job_roles", json!({"name": "Partner"})).await); role(&t, &mia.user, &r).await; role(&t, &kai.user, &r).await;
    set(&t, json!({"pct": 41})).await; set(&t, json!({"pct": 42, "job_role_id": r["id"]})).await; set(&t, json!({"pct": 43, "job_role_id": other["id"]})).await; let own = boss.post("/r/utilisation_targets", json!({"pct": 44, "user_id": mia.user, "note": "Agreed in spring"})).await; let path = format!("/r/utilisation_targets/{}", id(&own));
    let pcts = async |w: &T| { let mut l: Vec<i64> = w.get("/r/utilisation_targets").await["data"].as_array().unwrap().iter().map(|x| n(&x["pct"]) as i64).collect(); l.sort(); l };
    assert_eq!(pcts(&mia).await, [41, 42, 44]); assert_eq!(pcts(&kai).await, [41, 42]); assert_eq!(pcts(&fin).await, [41, 42, 43, 44]); assert_eq!(pcts(&boss).await, [41, 42, 43, 44]);
    kai.fails(Method::GET, &path, Value::Null, 404).await; kai.fails(Method::GET, &format!("/time/targets?user_id={}", mia.user), Value::Null, 403).await; let v = kai.get("/time/targets").await; assert_eq!(v["people"].as_array().unwrap().len(), 1); assert_eq!(v["roles"].as_array().unwrap().len(), 1); num!(v["people"][0]["pct"], 42); assert!(!v.to_string().contains(&mia.user) && !v.to_string().contains("Agreed in spring"));
    let p = kai.get("/planner").await; let of = |u: &str| p["people"].as_array().unwrap().iter().find(|x| x["user"]["id"] == u).unwrap()["days"].as_object().unwrap().values().any(|d| !d["target"].is_null()); assert!(!of(&mia.user)); assert!(of(&kai.user));
    // Setting them is for managers, their own included, and so is taking one out of the trash.
    for w in [&mia, &fin] { w.fails(Method::POST, "/r/utilisation_targets", json!({"pct": 1, "user_id": w.user}), 403).await; w.fails(Method::PATCH, &path, json!({"pct": 1}), 403).await; w.fails(Method::DELETE, &path, Value::Null, 403).await; }
    boss.del(&path).await; mia.fails(Method::POST, &format!("{path}/restore"), Value::Null, 403).await; boss.post(&format!("{path}/restore"), Value::Null).await;
    // The week shows how far they are; the events of others' targets stay out of sight.
    mia.post("/r/time_entries", json!({"minutes": 60, "billable": true})).await; let w = mia.get("/time/week").await; num!(w["target"]["pct"], 44); num!(w["target"]["billable_minutes"], 60); num!(mia.get("/time/my-week").await["target"]["pct"], 44); assert!(!kai.get("/events?limit=100").await.to_string().contains("Agreed in spring"));
}

#[tokio::test]
async fn the_company_context_knows_targets() {
    let t = boot().await; let kai = t.member("kai", "member", &[]).await; let g = t.member("gil", "guest", &[]).await; set(&t, json!({"pct": 60})).await;
    let found = t.get("/context/find?q=utilisation%20target").await; assert!(found.to_string().contains("utilisation_targets"), "{found}"); assert!(kai.get("/context").await.to_string().contains("tilisation target"));
    let r = g.req(Method::GET, "/context/find?q=utilisation%20target", Value::Null).await; assert!(!r.1.to_string().contains("utilisation_targets"), "{}", r.1);
}
