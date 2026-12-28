//! Workflows from draft to finished run: branches, waits, repeats, approvals, versions, retries, and never twice.
mod common; mod kit;
use axum::http::{Method, StatusCode};
use common::{T, boot};
use kit::*;
use serde_json::{Value, json};

/// Makes and publishes a workflow. Returns its id.
async fn flow(t: &T, b: Option<&Board>, triggers: Value, steps: Value, more: Value) -> String {
    let mut d = json!({"triggers": triggers, "flow": steps}); for (k, v) in more.as_object().into_iter().flatten() { d[k] = v.clone(); }
    let a = t.post("/automations", json!({"name": "Flow", "kind": "workflow", "board_id": b.map(|b| b.id), "draft": d})).await;
    assert_eq!((&a["enabled"], &a["version"]), (&json!(false), &json!(0)));
    let id = a["id"].as_str().unwrap().to_string();
    let p = t.post(&format!("/automations/{id}/publish"), json!({"note": "first"})).await;
    assert_eq!((&p["enabled"], &p["version"], &p["draft"]), (&json!(true), &json!(1), &Value::Null));
    id
}
async fn all(t: &T, id: &str) -> Vec<Value> { t.get(&format!("/automation-runs?automation_id={id}&status=running,waiting,ok,failed,stopped,cancelled")).await["data"].as_array().unwrap().clone() }
async fn last(t: &T, id: &str) -> Value { let r = all(t, id).await; t.get(&format!("/automation-runs/{}", r.first().expect("a run")["id"])).await }
fn steps(run: &Value) -> Vec<(String, String)> { run["steps"].as_array().unwrap().iter().map(|s| (s["path"].as_str().unwrap().into(), s["status"].as_str().unwrap().into())).collect() }
fn s(l: &[(&str, &str)]) -> Vec<(String, String)> { l.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect() }
/// Lets everything that waits be due.
async fn later(t: &T) {
    sql(t, "update automation_run_steps set detail = detail || case when detail ? 'until' and detail->>'until' is not null then '{\"until\": \"2020-01-01T00:00:00Z\"}'::jsonb else '{}' end || case when detail->>'deadline' is not null then '{\"deadline\": \"2020-01-01T00:00:00Z\"}'::jsonb else '{}' end where status = 'waiting'").await;
    sql(t, "update automation_runs set wake_at = now() - interval '1 second' where status = 'waiting'").await; run(t).await;
}
async fn comments(t: &T, i: uuid::Uuid) -> Vec<String> { t.get(&format!("/updates?object_type=item&object_id={i}")).await["data"].as_array().unwrap().iter().map(|u| u["body_text"].as_str().unwrap().to_string()).collect() }
fn say(id: &str, body: &str) -> Value { json!({"id": id, "type": "post_update", "body": body}) }

#[tokio::test]
async fn a_run_branches_waits_and_goes_on_with_fresh_values() {
    let t = boot().await; let b = board(&t, "main").await;
    let id = flow(&t, Some(&b), json!([{"type": "item_created"}, {"type": "status_changed", "column": "status", "to": "done"}]), json!([
        {"id": "size", "type": "if", "branches": [{"name": "Big", "conditions": {"field": "points", "op": "gt", "value": 5}, "steps": [
            {"id": "deep", "type": "if", "branches": [{"conditions": {"field": "points", "op": "gt", "value": 50}, "steps": [say("huge", "huge")]}], "else": [say("big", "big {column.points}")]}]},
            {"name": "Small", "conditions": {"field": "points", "op": "gt", "value": 0}, "steps": [say("small", "small"), {"id": "end", "type": "stop", "reason": "Too small: {column.points}"}]}],
            "else": [say("none", "none")]},
        {"id": "pause", "type": "wait", "mode": "time", "amount": 2, "unit": "days"},
        say("after", "after: {item.name} {column.points}")]), json!({})).await;
    let i = item(&t, &b, json!({"name": "A", "cells": {"points": 10}})).await; run(&t).await;
    let r = last(&t, &id).await;
    assert_eq!((r["status"].as_str(), steps(&r)), (Some("waiting"), s(&[("size", "ok"), ("deep", "ok"), ("big", "ok"), ("pause", "waiting")])), "{r}");
    assert_eq!(r["steps"][0]["detail"]["branch"], 0); assert_eq!(comments(&t, i).await, ["big 10"]);
    run(&t).await; assert_eq!(comments(&t, i).await.len(), 1); // not yet
    set(&t, i, json!({"points": 99})).await; later(&t).await;
    let r = last(&t, &id).await; assert_eq!(r["status"], "ok", "{r}");
    assert!(comments(&t, i).await.contains(&"after: A 99".to_string()));
    // The second trigger, the second branch, and an early end.
    let j = item(&t, &b, json!({"name": "B", "cells": {"points": 1}})).await; run(&t).await;
    let r = last(&t, &id).await; assert_eq!((r["status"].as_str(), r["error"].as_str(), steps(&r)), (Some("stopped"), Some("Too small: 1"), s(&[("size", "ok"), ("small", "ok"), ("end", "ok")])));
    set(&t, j, json!({"status": "done", "points": 0})).await; run(&t).await;
    assert_eq!(all(&t, &id).await.len(), 3); assert!(comments(&t, j).await.contains(&"none".into()));
}

#[tokio::test]
async fn waits_end_when_it_happens_or_when_time_is_up() {
    let t = boot().await; let b = board(&t, "main").await;
    let id = flow(&t, Some(&b), json!([{"type": "item_created"}]), json!([
        {"id": "done", "type": "wait", "mode": "condition", "conditions": {"field": "status", "op": "eq", "value": "done"}, "timeout_amount": 3, "timeout_unit": "days", "timeout": [say("late", "late"), {"id": "x", "type": "stop"}]},
        {"id": "talk", "type": "wait", "mode": "event", "on": {"type": "update_posted"}},
        {"id": "day", "type": "wait", "mode": "date", "field": "due", "offset_days": 1, "at": "09:00"},
        say("end", "end")]), json!({})).await;
    let i = item(&t, &b, json!({"name": "A"})).await; let j = item(&t, &b, json!({"name": "B"})).await; run(&t).await;
    set(&t, i, json!({"status": "doing"})).await; run(&t).await;
    assert!(all(&t, &id).await.iter().all(|r| r["status"] == "waiting"));
    set(&t, i, json!({"status": "done"})).await; run(&t).await;
    let of = async |x: uuid::Uuid| { let r = t.get(&format!("/automation-runs?automation_id={id}&object_id={x}")).await; t.get(&format!("/automation-runs/{}", r["data"][0]["id"])).await };
    assert_eq!(steps(&of(i).await), s(&[("done", "ok"), ("talk", "waiting")]));
    t.post("/updates", json!({"object_type": "item", "object_id": i, "body_text": "hi"})).await; run(&t).await;
    let r = of(i).await; assert_eq!((steps(&r), r["steps"][2]["detail"]["until"].clone()), (s(&[("done", "ok"), ("talk", "ok"), ("day", "waiting")]), Value::Null));
    // The date is set while it waits, and lies in the past.
    set(&t, i, json!({"due": "2020-01-01"})).await; run(&t).await;
    assert_eq!(of(i).await["status"], "ok"); assert!(comments(&t, i).await.contains(&"end".into()));
    later(&t).await;
    let r = of(j).await; assert_eq!((r["status"].as_str(), steps(&r)), (Some("stopped"), s(&[("done", "ok"), ("late", "ok"), ("x", "ok")])));
}

#[tokio::test]
async fn repeats_go_through_subitems_and_records() {
    let t = boot().await; let b = board(&t, "main").await;
    let id = flow(&t, Some(&b), json!([{"type": "button_clicked", "column": "go"}]), json!([
        {"id": "subs", "type": "for_each", "over": "subitems", "conditions": {"field": "name", "op": "ne", "value": "skip"}, "steps": [
            {"id": "say", "type": "post_update", "target": "each", "body": "Hello {each.name} of {item.name}"},
            {"id": "nap", "type": "wait", "mode": "time", "amount": 1, "unit": "hours"}]},
        say("end", "all told")]), json!({})).await;
    let i = item(&t, &b, json!({"name": "P"})).await; let mut subs = vec![];
    for n in ["one", "skip", "two"] { subs.push(item(&t, &b, json!({"name": n, "parent_id": i})).await); }
    t.post(&format!("/items/{i}/buttons/go/click"), json!({})).await; run(&t).await;
    assert_eq!((comments(&t, subs[0]).await, comments(&t, subs[2]).await.len()), (vec!["Hello one of P".to_string()], 0));
    // One disappears while the run waits: that round is skipped, the run goes on.
    t.del(&format!("/items/{}", subs[2])).await; later(&t).await;
    let r = last(&t, &id).await; assert_eq!(r["status"], "ok", "{r}");
    assert!(steps(&r).contains(&("subs#1/say".into(), "skipped".into())), "{r}"); assert_eq!(comments(&t, i).await, ["all told"]);
}

#[tokio::test]
async fn people_decide_and_only_the_ones_asked() {
    let t = boot().await; let b = board(&t, "main").await;
    let (ann, bob, eve) = (join(&t, "ann@example.com", "manager").await, join(&t, "bob@example.com", "manager").await, join(&t, "eve@example.com", "member").await);
    let ask = |rule: &str, more: Value| { let mut s = json!({"id": "ok", "type": "approval", "title": "Do {item.name}?", "message": "Worth {column.points}", "approvers": [{"kind": "user", "id": ann.user}, {"kind": "user", "id": bob.user}], "rule": rule, "approved": [say("yes", "yes by {approval.by}")], "declined": [say("no", "no: {approval.note}")]}); for (k, v) in more.as_object().unwrap() { s[k] = v.clone(); } json!([s, say("end", "end")]) };
    let id = flow(&t, Some(&b), json!([{"type": "item_created"}]), ask("all", json!({})), json!({})).await;
    let i = item(&t, &b, json!({"name": "A", "cells": {"points": 3}})).await; run(&t).await;
    let mine = ann.get("/workflow-approvals?status=pending").await; let ap = mine["data"][0]["id"].as_str().unwrap().to_string();
    assert_eq!((&mine["data"][0]["title"], &mine["data"][0]["message"], &mine["total"]), (&json!("Do A?"), &json!("Worth 3"), &json!(1)));
    let n = ann.get("/notifications").await["data"][0].clone(); assert_eq!((&n["kind"], n["url"].as_str().unwrap()), (&json!("approval"), format!("/inbox?tab=approvals&approval={ap}").as_str()));
    let mail = one(&t, "select * from email_outbox where to_email = 'ann@example.com' and subject = 'Do A?'").await; assert!(mail["body_text"].as_str().unwrap().contains(&format!("approval={ap}")), "{mail}");
    let decide = |who: &T, ap: &str, d: &str, note: Value| { let (w, p) = (who.fork(), format!("/workflow-approvals/{ap}/decide")); let b = json!({"decision": d, "note": note}); async move { w.req(Method::POST, &p, b).await } };
    assert_eq!(decide(&eve, &ap, "approved", Value::Null).await.0, StatusCode::NOT_FOUND);
    assert_eq!(eve.get("/workflow-approvals").await["total"], 0);
    assert!(decide(&t, &ap, "approved", Value::Null).await.0.is_client_error()); // sees it, wasn't asked
    assert!(decide(&ann, &ap, "maybe", Value::Null).await.0.is_client_error());
    assert!(decide(&ann, &ap, "approved", Value::Null).await.0.is_success()); run(&t).await;
    assert_eq!(last(&t, &id).await["status"], "waiting");
    assert_eq!(decide(&ann, &ap, "declined", Value::Null).await.0, StatusCode::CONFLICT);
    assert!(decide(&bob, &ap, "approved", Value::Null).await.0.is_success()); run(&t).await;
    let c = comments(&t, i).await; assert!(c.contains(&"yes by ann and bob".into()) && c.contains(&"end".into()), "{c:?}");
    // One no is enough, and it carries its reason.
    let j = item(&t, &b, json!({"name": "B"})).await; run(&t).await;
    let ap = bob.get("/workflow-approvals?status=pending").await["data"][0]["id"].as_str().unwrap().to_string();
    decide(&bob, &ap, "declined", json!("Too dear")).await; run(&t).await;
    assert!(comments(&t, j).await.contains(&"no: Too dear".into())); assert_eq!(decide(&ann, &ap, "approved", Value::Null).await.0, StatusCode::CONFLICT);
    // Nobody answers: reminded, then someone else is asked, then time is up.
    let id = flow(&t, Some(&b), json!([{"type": "name_changed"}]), ask("any", json!({"due_amount": 2, "due_unit": "days", "remind_amount": 1, "remind_unit": "days", "escalate_to": [{"kind": "role", "id": "owner"}], "on_due": "decline"})), json!({})).await;
    t.patch(&format!("/items/{j}"), json!({"name": "C"})).await; run(&t).await;
    let before = ann.get("/notifications").await["data"].as_array().unwrap().len();
    sql(&t, "update workflow_approvals set remind_at = now() - interval '1 minute' where status = 'pending'").await; sql(&t, "update automation_runs set wake_at = now() where status = 'waiting'").await; run(&t).await;
    assert_eq!(ann.get("/notifications").await["data"].as_array().unwrap().len(), before + 1);
    let due = async || { sql(&t, "update workflow_approvals set due_at = now() - interval '1 minute' where status = 'pending'").await; sql(&t, "update automation_runs set wake_at = now() where status = 'waiting'").await; run(&t).await; };
    due().await; assert_eq!(t.get("/workflow-approvals?status=pending").await["data"][0]["title"], "Do C?");
    due().await; let r = last(&t, &id).await; assert_eq!(r["status"], "ok", "{r}"); assert!(comments(&t, j).await.iter().any(|c| c.starts_with("no:")));
}

#[tokio::test]
async fn a_run_keeps_its_version_and_drafts_change_nothing() {
    let t = boot().await; let b = board(&t, "main").await;
    let body = |x: &str| json!([{"id": "w", "type": "wait", "mode": "time", "amount": 1, "unit": "days"}, say("s", x)]);
    let id = flow(&t, Some(&b), json!([{"type": "item_created"}]), body("one"), json!({})).await; let at = format!("/automations/{id}");
    let i = item(&t, &b, json!({"name": "A"})).await; run(&t).await;
    let draft = json!({"triggers": [{"type": "item_created"}], "flow": body("two")});
    let d = t.patch(&at, json!({"draft": draft})).await; assert_eq!((&d["version"], &d["enabled"]), (&json!(1), &json!(true)));
    let j = item(&t, &b, json!({"name": "B"})).await; run(&t).await;
    assert_eq!(t.post(&format!("{at}/publish"), json!({"note": "Second"})).await["version"], 2);
    assert_eq!(t.req(Method::POST, &format!("{at}/publish"), json!({})).await.0, StatusCode::CONFLICT);
    let k = item(&t, &b, json!({"name": "C"})).await; run(&t).await; later(&t).await;
    assert_eq!((comments(&t, i).await, comments(&t, j).await, comments(&t, k).await), (vec!["one".to_string()], vec!["one".to_string()], vec!["two".to_string()]));
    let v = t.get(&format!("{at}/versions")).await; assert_eq!((v["data"][0]["version"].as_i64(), v["data"][0]["note"].as_str(), v["data"][1]["published_by_name"].as_str()), (Some(2), Some("Second"), Some("Owner")));
    let r = t.post(&format!("{at}/versions/1/restore"), json!({})).await; assert_eq!((&r["draft"]["flow"][1]["body"], &r["version"]), (&json!("one"), &json!(2)));
    assert_eq!(t.patch(&at, json!({"draft": null})).await["draft"], Value::Null);
    let c = t.post(&format!("{at}/duplicate"), json!({})).await; assert_eq!((c["name"].as_str(), &c["enabled"], &c["draft"]["flow"][1]["body"]), (Some("Flow (copy)"), &json!(false), &json!("two")));
    assert_eq!(t.req(Method::PATCH, &format!("/automations/{}", c["id"].as_str().unwrap()), json!({"enabled": true})).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    // Folders group them.
    assert_eq!(t.patch(&at, json!({"folder": " Sales "})).await["folder"], "Sales");
    // Switched off: open runs hold, and nothing new starts. Deleted: they end.
    let l = item(&t, &b, json!({"name": "D"})).await; run(&t).await; t.patch(&at, json!({"enabled": false})).await;
    later(&t).await; assert!(comments(&t, l).await.is_empty());
    t.patch(&at, json!({"enabled": true})).await; run(&t).await; assert_eq!(comments(&t, l).await, ["two"]);
}

#[tokio::test]
async fn mistakes_are_found_where_they_are() {
    let t = boot().await; let b = board(&t, "main").await;
    let a = t.post("/automations", json!({"name": "Draft", "kind": "workflow", "board_id": b.id})).await; let at = format!("/automations/{}", a["id"].as_str().unwrap());
    let of = async |d: Value| { t.patch(&at, json!({"draft": d})).await; t.post(&format!("{at}/validate"), json!({})).await["problems"].as_array().unwrap().iter().map(|p| (p["step"].as_str().unwrap_or("-").to_string(), p["field"].as_str().unwrap().to_string())).collect::<Vec<_>>() };
    let p = |l: &[(&str, &str)]| s(l);
    assert_eq!(of(json!({})).await, p(&[("-", "triggers"), ("-", "flow")]));
    let ok = json!([{"type": "item_created"}]);
    assert_eq!(of(json!({"triggers": [{"type": "status_changed"}, {"type": "nope"}], "flow": [{"id": "a", "type": "notify", "to": ["creator"]}, {"id": "b", "type": "set_status", "value": "nowhere"}, {"id": "c", "type": "if", "branches": [{"conditions": {}, "steps": [{"id": "d", "type": "wait", "mode": "time"}]}]}]})).await.iter().map(|x| x.0.as_str()).collect::<std::collections::BTreeSet<_>>(), ["a", "b", "c", "d", "trigger.1"].into_iter().collect());
    assert!(of(json!({"triggers": ok, "flow": [say("a", "x"), say("a", "y")]})).await.is_empty()); assert_eq!(t.get(&at).await["draft"]["flow"][1]["id"], "s1"); // the same id twice
    let deep = (0..8).fold(say("x", "x"), |s, i| json!({"id": format!("i{i}"), "type": "if", "branches": [{"conditions": {"field": "name", "op": "not_empty"}, "steps": [s]}]}));
    assert!(!of(json!({"triggers": ok, "flow": [deep]})).await.is_empty());
    assert_eq!(t.req(Method::POST, &format!("{at}/publish"), json!({})).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(t.req(Method::PATCH, &at, json!({"draft": {"flow": "x"}})).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(of(json!({"triggers": ok, "flow": [say("a", "x")]})).await.is_empty());
    // Members who can't change the board can't see it either; org-wide ones are for managers.
    let eve = join(&t, "eve@example.com", "member").await;
    assert_eq!(eve.req(Method::POST, "/automations", json!({"name": "x", "kind": "workflow"})).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn nothing_happens_twice() {
    let t = boot().await; let b = board(&t, "main").await;
    let many: Vec<Value> = (0..6).map(|n| say(&format!("s{n}"), &format!("step {n}"))).collect();
    let id = flow(&t, Some(&b), json!([{"type": "item_created"}]), many.into(), json!({})).await;
    let mut items = vec![]; for n in 0..6 { items.push(item(&t, &b, json!({"name": format!("I{n}")})).await); }
    let (x, y, z) = (t.fork(), t.fork(), t.fork()); tokio::join!(run(&x), run(&y), run(&z)); run(&t).await;
    let stuck = one(&t, "select coalesce(jsonb_agg(jsonb_build_array(status, attempts, error, lease_until > now(), lease_until is null)) filter (where status <> 'ok'), '[]') runs from automation_runs").await; assert_eq!(stuck["runs"], json!([]));
    for i in &items { let mut c = comments(&t, *i).await; c.sort(); assert_eq!(c, (0..6).map(|n| format!("step {n}")).collect::<Vec<_>>()); }
    // A server that died with a lease in its hand: nobody touches the run until it has run out, then it goes on where it was.
    let r = all(&t, &id).await[0]["id"].clone();
    sql(&t, &format!("delete from automation_run_steps where run_id = {r} and path in ('s4','s5')")).await;
    sql(&t, &format!("update automation_runs set status = 'running', finished_at = null, wake_at = now(), lease_until = now() + interval '1 minute' where id = {r}")).await;
    run(&t).await; assert_eq!(t.get(&format!("/automation-runs/{r}")).await["status"], "running");
    sql(&t, &format!("update automation_runs set lease_until = now() - interval '1 second' where id = {r}")).await; run(&t).await;
    let v = t.get(&format!("/automation-runs/{r}")).await; assert_eq!((v["status"].as_str(), v["steps"].as_array().unwrap().len()), (Some("ok"), 6));
}

#[tokio::test]
async fn a_workflow_does_not_set_itself_off() {
    let t = boot().await; let b = board(&t, "main").await;
    let id = flow(&t, Some(&b), json!([{"type": "column_changed", "column": "points"}]), json!([{"id": "w", "type": "wait", "mode": "time", "amount": 1, "unit": "minutes"}, {"id": "up", "type": "increase_number", "column": "points", "by": 1}]), json!({})).await;
    let i = item(&t, &b, json!({"name": "A", "cells": {"points": 1}})).await; set(&t, i, json!({"points": 2})).await; run(&t).await; later(&t).await; later(&t).await;
    assert_eq!((all(&t, &id).await.len(), read(&t, i).await["cells"]["points"].as_f64()), (1, Some(3.0)));
    // Two that set each other off stop at the depth limit.
    let ping = flow(&t, Some(&b), json!([{"type": "status_changed", "column": "status", "to": "doing"}]), json!([{"id": "a", "type": "set_status", "column": "status", "value": "todo"}]), json!({})).await;
    flow(&t, Some(&b), json!([{"type": "status_changed", "column": "status", "to": "todo"}]), json!([{"id": "a", "type": "set_status", "column": "status", "value": "doing"}]), json!({})).await;
    set(&t, i, json!({"status": "doing"})).await; for _ in 0..12 { run(&t).await; }
    assert!((1..=5).contains(&all(&t, &ping).await.len()));
}

#[tokio::test]
async fn rights_are_checked_when_a_run_goes_on_and_a_failed_step_can_be_tried_again() {
    let t = boot().await; let b = board(&t, "private").await; let ann = join(&t, "ann@example.com", "manager").await;
    t.put(&format!("/boards/{}/members", b.id), json!([{"user_id": t.user, "access": "owner"}, {"user_id": ann.user, "access": "owner"}])).await;
    let id = flow(&ann, Some(&b), json!([{"type": "item_created"}]), json!([say("one", "one"), {"id": "w", "type": "wait", "mode": "time", "amount": 1, "unit": "days"}, say("two", "two")]), json!({})).await;
    let i = item(&t, &b, json!({"name": "A"})).await; run(&t).await;
    t.put(&format!("/boards/{}/members", b.id), json!([{"user_id": t.user, "access": "owner"}])).await; later(&t).await;
    let r = last(&t, &id).await; let rid = r["id"].clone();
    assert_eq!((r["status"].as_str(), comments(&t, i).await), (Some("failed"), vec!["one".to_string()]), "{r}"); assert!(r["error"].as_str().is_some());
    assert_eq!(ann.req(Method::GET, &format!("/automation-runs/{rid}"), Value::Null).await.0, StatusCode::NOT_FOUND);
    // The owner tries again: from the step that failed, with their own rights.
    t.post(&format!("/automation-runs/{rid}/retry"), json!({})).await; run(&t).await; later(&t).await;
    let r = last(&t, &id).await; assert_eq!((r["status"].as_str(), comments(&t, i).await.len()), (Some("ok"), 2), "{r}");
    assert_eq!(t.req(Method::POST, &format!("/automation-runs/{rid}/retry"), json!({})).await.0, StatusCode::CONFLICT);
    // Cancelled: whatever it waited for, it is over.
    let id = flow(&t, Some(&b), json!([{"type": "item_created"}]), json!([{"id": "ask", "type": "approval", "title": "Go?", "approvers": [{"kind": "user", "id": t.user}]}, say("x", "x")]), json!({})).await;
    let j = item(&t, &b, json!({"name": "B"})).await; run(&t).await; let rid = last(&t, &id).await["id"].clone();
    let c = t.post(&format!("/automation-runs/{rid}/cancel"), json!({})).await; assert_eq!((c["status"].as_str(), c["error"].as_str()), (Some("cancelled"), Some("Cancelled by Owner")));
    assert_eq!(t.get("/workflow-approvals?status=pending").await["total"], 0); later(&t).await; assert!(comments(&t, j).await.iter().all(|c| c != "x"));
    // Something that disappears ends the run without an error.
    let k = item(&t, &b, json!({"name": "C"})).await; run(&t).await; t.del(&format!("/items/{k}")).await; sql(&t, "update automation_runs set wake_at = now() where status = 'waiting'").await; run(&t).await;
    let r = last(&t, &id).await; assert_eq!((r["status"].as_str(), r["error"].as_str()), (Some("stopped"), Some("The item no longer exists")));
}

#[tokio::test]
async fn a_test_run_leaves_no_trace_and_shows_the_way_taken() {
    let t = boot().await; let b = board(&t, "main").await; let ann = join(&t, "ann@example.com", "member").await;
    let a = t.post("/automations", json!({"name": "T", "kind": "workflow", "board_id": b.id, "draft": {"triggers": [{"type": "item_created"}], "conditions": {"field": "points", "op": "gt", "value": 1}, "flow": [
        {"id": "w", "type": "wait", "mode": "time", "amount": 1, "unit": "weeks"}, {"id": "ok", "type": "approval", "title": "OK?", "approvers": [{"kind": "user", "id": ann.user}], "approved": [{"id": "st", "type": "set_status", "column": "status", "value": "done"}, {"id": "tell", "type": "notify", "to": [ann.user], "message": "hi"}, {"id": "m", "type": "send_email", "to": "x@example.com", "subject": "s", "body": "b"}], "declined": [say("no", "no")]}]}})).await;
    let at = format!("/automations/{}/test", a["id"].as_str().unwrap());
    let i = item(&t, &b, json!({"name": "A", "cells": {"points": 5, "status": "todo"}})).await;
    let r = t.post(&at, json!({"item_id": i})).await; let paths = |r: &Value| r["steps"].as_array().unwrap().iter().map(|s| s["path"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!((&r["matched"], paths(&r), r["status"].as_str()), (&json!(true), vec!["w".to_string(), "ok".into(), "st".into(), "tell".into(), "m".into()], Some("ok")), "{r}");
    assert_eq!(paths(&t.post(&at, json!({"item_id": i, "assume": {"ok": "declined"}})).await), ["w", "ok", "no"]);
    set(&t, i, json!({"points": 0})).await; let r = t.post(&at, json!({"item_id": i})).await; assert_eq!((&r["matched"], &r["why"][0]["field"]), (&json!(false), &json!("points")), "{r}");
    assert_eq!((read(&t, i).await["cells"]["status"].as_str(), comments(&t, i).await.len(), ann.get("/notifications").await["data"].as_array().unwrap().len()), (Some("todo"), 0, 0));
    for q in ["select count(*) n from automation_runs", "select count(*) n from workflow_approvals", "select count(*) n from email_outbox where to_email = 'x@example.com'"] { assert_eq!(one(&t, q).await["n"], 0, "{q}"); }
    assert_eq!(t.req(Method::POST, &at, json!({})).await.0, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn records_start_workflows_as_items_do() {
    let t = boot().await; let bob = join(&t, "bob@example.com", "manager").await;
    let co = t.post("/r/companies", json!({"name": "Globex", "email": "pay@globex.example"})).await;
    let id = flow(&t, None, json!([{"type": "record_created", "resource": "deals"}, {"type": "record_changed", "resource": "deals", "field": "value"}]), json!([
        {"id": "big", "type": "if", "branches": [{"conditions": {"field": "value", "op": "gte", "value": 1000}, "steps": [
            {"id": "p", "type": "create_record", "resource": "projects", "values": {"name": "{record.name} for {record.company}", "company_id": "{record.company_id}"}},
            {"id": "n", "type": "notify", "to": [{"kind": "user", "id": bob.user}], "message": "{record.name}: {record.value} at {record.company.email}"}]}]}]), json!({"settings": {"repeat": "one_at_a_time"}})).await;
    let d = t.post("/r/deals", json!({"name": "Big one", "company_id": co["id"], "value": 500, "currency": "EUR"})).await; run(&t).await;
    assert_eq!(last(&t, &id).await["status"], "ok"); assert_eq!(t.get("/r/projects").await["total"], 0);
    t.patch(&format!("/r/deals/{}", d["id"].as_str().unwrap()), json!({"value": 2000})).await; run(&t).await;
    let r = last(&t, &id).await; assert_eq!((r["status"].as_str(), r["object_type"].as_str(), r["title"].as_str()), (Some("ok"), Some("deal"), Some("Big one")), "{r}");
    assert_eq!(t.get("/r/projects").await["data"][0]["name"], "Big one for Globex");
    let n = bob.get("/notifications").await["data"][0]["title"].as_str().unwrap().to_string(); assert!(n.starts_with("Big one: 2") && n.ends_with("pay@globex.example"), "{n}");
    // A date on a record, from templates: chasing an invoice until it is paid.
    let inv = t.post("/r/documents", json!({"kind": "invoice", "company_id": co["id"], "currency": "EUR"})).await; let inv = inv["id"].as_str().unwrap().to_string();
    t.post("/r/document_lines", json!({"document_id": inv, "name": "Work", "quantity": 1, "unit_price": 100})).await;
    let a = t.post("/automations", json!({"name": "Chase", "kind": "workflow", "template": "invoice_chasing"})).await; let at = format!("/automations/{}", a["id"].as_str().unwrap());
    let p = t.post(&format!("{at}/publish"), json!({})).await; let chase = p["id"].as_str().unwrap().to_string();
    sql(&t, &format!("update documents set status = 'sent', number = 'INV-1', issue_date = org_today() - 14, due_date = org_today() where id = '{inv}'")).await;
    // Later than the hour the trigger names, or the moment hasn't come today.
    sql(&t, &format!("update automations set armed_at = now() - interval '1 day', trigger = trigger || '{{\"at\": \"00:00\"}}', triggers = jsonb_set(triggers, '{{0,at}}', '\"00:00\"') where id = '{chase}'")).await;
    run(&t).await; let r = last(&t, &chase).await; assert_eq!((r["status"].as_str(), steps(&r)), (Some("waiting"), s(&[("grace", "waiting")])), "{r}");
    later(&t).await; let r = last(&t, &chase).await; assert_eq!(steps(&r), s(&[("grace", "ok"), ("first", "ok"), ("week", "waiting")]), "{r}");
    assert_eq!(one(&t, "select count(*) n from email_outbox where to_email = 'pay@globex.example'").await["n"], 1);
    let owed = one(&t, &format!("select total from documents where id = '{inv}'")).await["total"].clone(); t.post(&format!("/documents/{inv}/payments"), json!({"amount": owed, "method": "bank"})).await;
    run(&t).await; let r = last(&t, &chase).await; assert_eq!(r["status"], "ok", "{r}");
}

#[tokio::test]
async fn templates_only_ask_for_what_nobody_can_know() {
    let t = boot().await; let b = board(&t, "main").await; let c = t.get("/automations/catalog").await;
    for tpl in c["templates"].as_array().unwrap() {
        let key = tpl["key"].as_str().unwrap(); let on = tpl["definition"]["triggers"][0]["type"] == "form_submitted";
        let a = t.post("/automations", json!({"name": key, "kind": "workflow", "template": key, "board_id": if on { json!(b.id) } else { Value::Null }})).await;
        let v = t.post(&format!("/automations/{}/validate", a["id"].as_str().unwrap()), json!({})).await;
        let open: Vec<&str> = v["problems"].as_array().unwrap().iter().map(|p| p["field"].as_str().unwrap()).collect();
        assert!(open.iter().all(|f| matches!(*f, "user_ids" | "to" | "column" | "conditions")), "{key}: {v}");
        assert!(open.len() <= 2, "{key}: {v}");
    }
}

#[tokio::test]
async fn a_simple_automation_grows_into_a_workflow() {
    let t = boot().await; let b = board(&t, "main").await;
    let a = auto(&t, &b, json!({"type": "item_created"}), json!([{"type": "post_update", "body": "hello"}])).await; let at = format!("/automations/{}", a["id"].as_str().unwrap());
    assert_eq!((&a["kind"], &a["version"]), (&json!("simple"), &json!(0)));
    let c = t.post(&format!("{at}/duplicate"), json!({})).await; assert_eq!((&c["kind"], &c["enabled"], &c["actions"][0]["body"]), (&json!("simple"), &json!(false), &json!("hello")));
    let w = t.post(&format!("{at}/convert"), json!({})).await; assert_eq!((&w["kind"], &w["version"], &w["enabled"]), (&json!("workflow"), &json!(1), &json!(true)));
    let i = item(&t, &b, json!({"name": "A"})).await; run(&t).await; assert_eq!(comments(&t, i).await, ["hello"]);
    assert_eq!(t.req(Method::POST, &format!("{at}/convert"), json!({})).await.0, StatusCode::CONFLICT);
}

/// Looking for work locks a row for a moment. Whoever has just been given that run waits for it, instead of leaving it until its lease ends.
#[tokio::test]
async fn a_run_somebody_else_glances_at_still_moves_on() {
    let t = boot().await; let b = board(&t, "main").await;
    let id = flow(&t, Some(&b), json!([{"type": "item_created"}]), json!([say("a", "x"), say("b", "y")]), json!({})).await;
    for n in 0..10 { item(&t, &b, json!({"name": format!("I{n}")})).await; }
    let glance = async { loop { sql(&t, "with x as (select id from automation_runs where lease_until > now() for update skip locked) select pg_sleep(0.02) from (select count(*) from x) n").await; } };
    tokio::select! { () = glance => {}, _ = run(&t) => {} }
    let n = one(&t, &format!("select count(*) filter (where status = 'ok') ok, count(*) filter (where status in ('running','waiting')) open from automation_runs where automation_id = '{id}'")).await;
    assert_eq!(n, json!({"ok": 10, "open": 0}));
}
