//! The timesheet offers the work somebody was given, before any hour is on it, and says what an entry would become.
mod common;
#[path = "common/biz.rs"] mod biz;
use axum::http::Method;
use biz::id;
use chrono::{Datelike, Days, NaiveDate};
use common::{T, boot};
use serde_json::{Value, json};

fn list(v: &Value) -> &Vec<Value> { v.as_array().unwrap_or_else(|| panic!("not a list: {v}")) }
fn monday(d: NaiveDate) -> NaiveDate { d - Days::new(d.weekday().num_days_from_monday() as u64) }
fn row<'a>(w: &'a Value, name: &str) -> Option<&'a Value> { list(&w["rows"]).iter().find(|r| r["item"]["name"] == name || r["item"].is_null() && r["project"]["name"] == name) }
fn must<'a>(w: &'a Value, name: &str) -> &'a Value { row(w, name).unwrap_or_else(|| panic!("no row {name} in {}", w["rows"])) }
fn why(r: &Value) -> Vec<&str> { list(&r["why"]).iter().filter_map(Value::as_str).collect() }
fn status() -> Value { json!({"options": [{"id": "todo", "label": "To do"}, {"id": "done", "label": "Finished", "done": true}]}) }
async fn board(t: &T, name: &str, items: &[(&str, Value)]) -> String { t.board(name, &[("status", "status", status()), ("who", "people", json!({})), ("due", "date", json!({})), ("hours", "number", json!({"unit": "h"}))], items).await }

/// A client's project run by `lead`, with a board whose tasks belong to mia, to kai, to nobody, and one that is finished.
struct Job { t: T, lead: T, mia: T, kai: T, project: Value, client: Value, mon: NaiveDate }
async fn job() -> Job {
    let t = boot().await; let (lead, mia, kai) = (t.member("lead", "manager", &[]).await, t.member("mia", "member", &[]).await, t.member("kai", "member", &[]).await); let mon = monday(t.today().await);
    let me = |u: &T| json!([{"id": u.user}]); let client = t.company("Globex").await;
    let b = board(&t, "Rollout", &[("Draft the plan", json!({"who": me(&mia), "due": {"date": mon - Days::new(3)}, "hours": 10, "status": "todo"})), ("Interview users", json!({"who": me(&mia)})), ("Old work", json!({"who": me(&mia), "status": "done"})), ("Kai's part", json!({"who": me(&kai)})), ("Nobody's", json!({}))]).await;
    let project = lead.post("/r/projects", json!({"name": "Rollout", "company_id": client["id"], "board_id": b, "manager_id": lead.user, "budget_hours": 100})).await;
    lead.post("/r/project_members", json!({"project_id": project["id"], "user_id": mia.user})).await;
    Job { t, lead, mia, kai, project, client, mon }
}

#[tokio::test]
async fn the_timesheet_starts_with_the_work_somebody_was_given() {
    let j = job().await; let (mia, mon) = (&j.mia, j.mon); let w = mia.get("/time/week").await;
    let r = must(&w, "Draft the plan"); assert_eq!(why(r), ["assigned"]); assert_eq!((&r["project"]["id"], &r["client"]["name"]), (&j.project["id"], &json!("Globex")));
    assert_eq!((&r["due"], &r["overdue"]), (&json!(mon - Days::new(3)), &json!(true))); assert_eq!((&r["planned_minutes"], &r["logged_minutes"], &r["left_minutes"]), (&json!(600), &json!(0), &json!(600))); assert_eq!(r["days"], json!({}));
    let r = must(&w, "Interview users"); assert_eq!((&r["due"], &r["overdue"], &r["planned_minutes"], &r["left_minutes"]), (&Value::Null, &json!(false), &Value::Null, &Value::Null));
    let r = must(&w, "Rollout"); assert_eq!(why(r), ["member"]); assert_eq!((&r["planned_minutes"], &r["left_minutes"]), (&json!(6000), &json!(6000)));
    for n in ["Old work", "Kai's part", "Nobody's"] { assert!(row(&w, n).is_none(), "{n}"); }
    assert_eq!(w["minutes"], 0); assert_eq!(w["open"]["total"], 3);
    // Hours turn the row into one with hours, and count for everybody on the task.
    let item = mia.item("Draft the plan").await; mia.post("/r/time_entries", json!({"item_id": item, "minutes": 120, "date": mon})).await; j.lead.post("/r/time_entries", json!({"item_id": item, "minutes": 60, "date": mon})).await;
    let w = mia.get("/time/week").await; let r = must(&w, "Draft the plan"); assert_eq!(list(&w["rows"]).iter().filter(|r| r["item"]["name"] == "Draft the plan").count(), 1);
    assert_eq!((&r["logged_minutes"], &r["my_minutes"], &r["left_minutes"], &r["days"][mon.to_string()]["minutes"]), (&json!(180), &json!(120), &json!(420), &json!(120))); assert_eq!(why(r), ["assigned"]);
    // A finished task stays where it has hours and is offered nowhere else.
    let done = mia.post(&format!("/time/tasks/{item}/done"), Value::Null).await; assert_eq!(done["done"], true);
    assert_eq!(must(&mia.get("/time/week").await, "Draft the plan")["done"], true); let next = mia.get(&format!("/time/week?start={}", mon + Days::new(7))).await; assert!(row(&next, "Draft the plan").is_none());
    mia.fails(Method::POST, &format!("/time/tasks/{item}/done"), Value::Null, 409).await;
    assert_eq!(list(&mia.get("/time/week?open=false").await["rows"]).len(), 1);
}

#[tokio::test]
async fn bookings_put_work_in_the_week_they_are_in() {
    let j = job().await; let (mia, mon) = (&j.mia, j.mon); let other = j.lead.post("/r/projects", json!({"name": "Audit"})).await; let item = mia.item("Nobody's").await;
    j.lead.post("/r/bookings", json!({"user_id": mia.user, "project_id": other["id"], "start_date": mon, "end_date": mon + Days::new(6), "hours_per_day": 3})).await;
    j.lead.post("/r/bookings", json!({"user_id": mia.user, "project_id": j.project["id"], "item_id": item, "start_date": mon + Days::new(1), "end_date": mon + Days::new(1), "hours_per_day": 4, "tentative": true})).await;
    let w = mia.get("/time/week").await; let r = must(&w, "Audit"); assert_eq!((why(r), &r["booked_minutes"], &r["tentative"]), (vec!["booked"], &json!(900), &json!(false)));
    let r = must(&w, "Nobody's"); assert_eq!((why(r), &r["booked_minutes"], &r["tentative"]), (vec!["booked"], &json!(240), &json!(true)));
    let w = mia.get(&format!("/time/week?start={}", mon + Days::new(7))).await; assert!(row(&w, "Audit").is_none() && row(&w, "Nobody's").is_none());
    // Projects that are over are offered only when somebody is booked on them.
    j.lead.patch(&format!("/r/projects/{}", id(&j.project)), json!({"status": "completed"})).await; assert!(list(&mia.get("/time/week").await["rows"]).iter().all(|r| !(r["item"].is_null() && r["project"]["name"] == "Rollout")));
}

#[tokio::test]
async fn nobody_reads_work_they_may_not_see() {
    let j = job().await; let (t, mia, kai, lead) = (&j.t, &j.mia, &j.kai, &j.lead); let of = |u: &T| format!("/time/week?user_id={}", u.user);
    assert!(row(&kai.get("/time/week").await, "Draft the plan").is_none()); assert!(row(&kai.get("/time/week").await, "Rollout").is_none()); kai.fails(Method::GET, &of(mia), Value::Null, 403).await;
    assert!(row(&lead.get(&of(mia)).await, "Draft the plan").is_some());
    // A board of mia's own: she sees her task on it, her manager doesn't.
    let b = board(t, "Private notes", &[("Secret task", json!({"who": [{"id": mia.user}]}))]).await; t.sql(&format!("update boards set visibility = 'private', created_by = '{}' where id = '{b}'", mia.user)).await;
    assert!(row(&mia.get("/time/week").await, "Secret task").is_some()); assert!(!lead.get(&of(mia)).await.to_string().contains("Secret task"));
    // A board only the manager may open: naming mia on it shows her nothing, and doesn't pretend she could log there.
    let b = board(t, "Board room", &[("Hidden task", json!({"who": [{"id": mia.user}]}))]).await; t.sql(&format!("update boards set visibility = 'private', created_by = '{}' where id = '{b}'", lead.user)).await;
    assert!(!mia.get("/time/week").await.to_string().contains("Hidden task")); assert!(row(&lead.get(&of(mia)).await, "Hidden task").is_none());
    // Someone who has left gets no offers.
    t.sql(&format!("update memberships set active = false where user_id = '{}'", mia.user)).await; assert!(list(&lead.get(&of(mia)).await["rows"]).is_empty());
}

#[tokio::test]
async fn long_lists_are_cut_and_rows_can_be_hidden() {
    let j = job().await; let mia = &j.mia; let who = json!([{"id": mia.user}]); let many: Vec<(String, Value)> = (0..50).map(|i| (format!("Task {i:02}"), json!({"who": who}))).collect();
    board(&j.t, "Backlog", &many.iter().map(|(n, c)| (n.as_str(), c.clone())).collect::<Vec<_>>()).await;
    let w = mia.get("/time/week").await; assert_eq!((list(&w["rows"]).len(), &w["open"]["total"], &w["open"]["more"]), (40, &json!(53), &json!(13))); assert_eq!(w["rows"][0]["item"]["name"], "Draft the plan"); assert_eq!(list(&mia.get("/time/week?all=true").await["rows"]).len(), 53);
    assert_eq!(w["open"]["clients"][0]["name"], "Globex"); assert_eq!(list(&w["open"]["projects"]).len(), 1);
    let item = mia.item("Draft the plan").await; mia.patch("/auth/me", json!({"settings": {"timesheet": {"hidden": [item]}}})).await;
    let w = mia.get("/time/week").await; assert!(row(&w, "Draft the plan").is_none()); assert_eq!(w["open"]["hidden"], 1); assert_eq!(must(&mia.get("/time/week?all=true").await, "Draft the plan")["hidden"], true);
    assert!(row(&j.lead.get(&format!("/time/week?user_id={}", mia.user)).await, "Draft the plan").is_some()); // it is only out of her own way
    mia.post("/r/time_entries", json!({"item_id": item, "minutes": 30, "date": j.mon})).await; assert!(row(&mia.get("/time/week").await, "Draft the plan").is_some()); // hours never hide
}

#[tokio::test]
async fn the_server_says_what_an_entry_will_be() {
    let j = job().await; let (mia, t) = (&j.mia, &j.t); let item = mia.item("Draft the plan").await; let types = t.get("/r/work_types").await["data"].as_array().unwrap().clone(); let paid = types.iter().find(|w| w["billable"] == true).unwrap().clone(); let free = t.post("/r/work_types", json!({"name": "Travel", "billable": false})).await;
    let d = mia.get(&format!("/time/defaults?item_id={item}")).await; assert_eq!((&d["project"]["id"], &d["work_type"], &d["billable"]), (&j.project["id"], &Value::Null, &json!(true))); assert!(d["billable_why"].as_str().is_some_and(|s| !s.is_empty())); assert_eq!(d["can_finish"], true);
    let e = mia.post("/r/time_entries", json!({"item_id": item, "work_type_id": free["id"], "minutes": 15, "date": j.mon - Days::new(7)})).await; assert_eq!(e["billable"], false);
    let d = mia.get(&format!("/time/defaults?item_id={item}")).await; assert_eq!((&d["work_type"]["id"], &d["billable"]), (&free["id"], &json!(false))); assert!(d["billable_why"].as_str().unwrap().contains("Travel"));
    assert_eq!(must(&mia.get("/time/week").await, "Draft the plan")["work_type"]["id"], free["id"]); // so a typed cell becomes the same
    let d = mia.get(&format!("/time/defaults?item_id={item}&work_type_id={}", id(&paid))).await; assert_eq!((&d["work_type"]["id"], &d["billable"]), (&paid["id"], &json!(true)));
    assert_eq!(mia.get(&format!("/time/defaults?item_id={item}&work_type_id=none")).await["billable"], true);
    j.lead.patch(&format!("/r/projects/{}", id(&j.project)), json!({"billing": "non_billable"})).await; let d = mia.get(&format!("/time/defaults?item_id={item}&work_type_id={}", id(&paid))).await; assert_eq!(d["billable"], false); assert_eq!(mia.post("/r/time_entries", json!({"item_id": item, "work_type_id": paid["id"], "minutes": 15})).await["billable"], false);
    // The rules of the project are part of the answer, so they are read before anything is saved.
    j.lead.put("/time/policy", json!({"project_id": j.project["id"], "settings": {"require": ["note"], "round_to": 15}})).await; let d = mia.get(&format!("/time/defaults?project_id={}", id(&j.project))).await; assert_eq!((&d["policy"]["require"], &d["policy"]["round_to"]), (&json!(["note"]), &json!(15)));
    t.put("/time/policy", json!({"settings": {"require": ["item"]}})).await; assert!(row(&mia.get("/time/week").await, "Rollout").is_none()); // work without a task can't be handed in, so it isn't offered
    mia.fails(Method::GET, &format!("/time/defaults?user_id={}", j.kai.user), Value::Null, 403).await; mia.fails(Method::GET, &format!("/time/defaults?item_id={}", uuid::Uuid::new_v4()), Value::Null, 404).await; mia.fails(Method::GET, "/time/defaults?work_type_id=x", Value::Null, 422).await;
}

#[tokio::test]
async fn a_task_is_finished_only_by_those_who_may_change_it() {
    let j = job().await; let item = j.mia.item("Draft the plan").await; let path = format!("/time/tasks/{item}/done");
    let v = j.t.member("vic", "viewer", &["time:write"]).await; assert_eq!(v.get(&format!("/time/defaults?item_id={item}")).await["can_finish"], false); v.fails(Method::POST, &path, Value::Null, 403).await;
    let b = j.t.board("Plain", &[("who", "people", json!({}))], &[("No status", json!({"who": [{"id": j.mia.user}]}))]).await; let plain = j.mia.item("No status").await; assert_eq!(must(&j.mia.get("/time/week").await, "No status")["can_finish"], false); j.mia.fails(Method::POST, &format!("/time/tasks/{plain}/done"), Value::Null, 422).await;
    assert!(!b.is_empty()); assert_eq!(j.mia.post(&path, Value::Null).await["status"], "Finished"); assert_eq!(j.mia.reload_item(&item).await["cells"]["status"], "done"); let _ = &j.client;
}
trait Item { async fn reload_item(&self, i: &str) -> Value; }
impl Item for T { async fn reload_item(&self, i: &str) -> Value { self.get(&format!("/items/{i}")).await } }

#[tokio::test]
async fn a_week_without_hours_has_rows_at_once() {
    let j = job().await; let next = j.mon + Days::new(7); let of = |d: NaiveDate| format!("/time/week?start={d}"); let blank = |w: &Value| list(&w["rows"]).iter().all(|r| r["days"] == json!({}));
    // Given work is there on a Monday morning, before anything is logged; what was done lately adds nothing to it.
    let w = j.mia.get(&of(next)).await; must(&w, "Interview users"); assert!(blank(&w)); assert!(!list(&w["rows"]).iter().any(|r| why(r).contains(&"recent")));
    // Kai's only task is finished, he is no member and isn't booked: his last projects and open tasks are offered.
    let kai = &j.kai; for i in list(&j.lead.get(&format!("/r/items?q={}", "Kai")).await["data"]) { j.lead.patch(&format!("/items/{}", id(i)), json!({"cells": {"status": "done"}})).await; }
    let w = kai.get(&of(next)).await; assert!(list(&w["rows"]).is_empty(), "{}", w["rows"]);
    let (own, shut) = (j.lead.post("/r/projects", json!({"name": "Care", "manager_id": j.lead.user, "status": "active"})).await, j.lead.post("/r/projects", json!({"name": "Shut", "manager_id": j.lead.user, "status": "active"})).await);
    for (p, back) in [(&own, 0), (&own, 1), (&shut, 0), (&j.project, 60)] { j.t.sql(&format!("insert into time_entries (user_id, project_id, date, minutes, status) values ('{}', '{}', '{}', 60, 'open')", kai.user, id(p), j.mon - Days::new(back))).await; }
    j.lead.patch(&format!("/r/projects/{}", id(&shut)), json!({"status": "completed"})).await;
    let w = kai.get(&of(next)).await; let r = must(&w, "Care"); assert_eq!(why(r), ["recent"]); assert!(blank(&w)); assert!(row(&w, "Shut").is_none() && row(&w, "Rollout").is_none(), "{}", w["rows"]);
    // Logging on one of them doesn't take the others away.
    let two = j.lead.post("/r/projects", json!({"name": "Advice", "manager_id": j.lead.user, "status": "active"})).await; j.t.sql(&format!("insert into time_entries (user_id, project_id, date, minutes, status) values ('{}', '{}', '{}', 60, 'open')", kai.user, id(&two), j.mon)).await;
    kai.post("/r/time_entries", json!({"project_id": own["id"], "date": next, "minutes": 30})).await; let w = kai.get(&of(next)).await; must(&w, "Care"); must(&w, "Advice");
    // Whoever may not see a project isn't told of it here either, and somebody else's weeks count for nobody.
    assert!(row(&j.mia.get(&of(next)).await, "Care").is_none()); let (code, _) = j.mia.req(Method::GET, &format!("/time/week?start={next}&user_id={}", kai.user), Value::Null).await; assert!(code.as_u16() >= 400);
}
