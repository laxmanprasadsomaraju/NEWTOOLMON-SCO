mod common; mod kit;
use axum::http::{Method, StatusCode};
use common::boot;
use kit::*;
use serde_json::{Value, json};

#[tokio::test]
async fn every_item_trigger_fires_once_and_only_for_its_cause() {
    let t = boot().await; let b = board(&t, "main").await;
    let other = join(&t, "ann@example.com", "member").await;
    let note = |n: &str| json!([{"type": "post_update", "body": n}]);
    let mut autos = vec![];
    for tr in [json!({"type": "item_created"}), json!({"type": "subitem_created"}), json!({"type": "name_changed"}), json!({"type": "item_moved", "group_id": b.g2}), json!({"type": "status_changed", "column": "status", "to": "Done"}), json!({"type": "status_changed", "from": "done", "to": "todo"}), json!({"type": "column_changed", "column": "points", "to": 5}), json!({"type": "person_assigned", "user_id": other.user}), json!({"type": "button_clicked", "column": "go"}), json!({"type": "all_subitems_done"}), json!({"type": "dependency_done"}), json!({"type": "update_posted"}), json!({"type": "file_added", "column": "files"}), json!({"type": "form_submitted"}), json!({"type": "timer_stopped"}), json!({"type": "time_tracked"})] {
        let k = tr["type"].as_str().unwrap().to_string(); autos.push((k.clone(), auto(&t, &b, tr, if k == "update_posted" { json!([{"type": "notify", "to": ["creator"], "message": "x"}]) } else { note(&k) }).await));
    }
    let count = async |k: &str| { let mut n = 0; for (name, a) in &autos { if name == k { n += runs(&t, a).await.len(); } } n };

    let a = item(&t, &b, json!({"name": "A", "cells": {"points": 1}})).await; run(&t).await;
    assert_eq!((count("item_created").await, count("subitem_created").await, count("form_submitted").await), (1, 0, 0));
    let s1 = item(&t, &b, json!({"name": "s1", "parent_id": a})).await; let s2 = item(&t, &b, json!({"name": "s2", "parent_id": a})).await; run(&t).await;
    assert_eq!((count("item_created").await, count("subitem_created").await), (1, 2));
    set(&t, s1, json!({"substatus": "done"})).await; run(&t).await; assert_eq!(count("all_subitems_done").await, 0);
    set(&t, s2, json!({"substatus": "done"})).await; run(&t).await; assert_eq!(count("all_subitems_done").await, 1);
    let first = item(&t, &b, json!({"name": "first"})).await; let second = item(&t, &b, json!({"name": "second"})).await;
    let waits = item(&t, &b, json!({"name": "waits", "cells": {"deps": [{"id": first, "type": "FS"}, {"id": second, "type": "FS"}]}})).await;
    set(&t, first, json!({"status": "done"})).await; run(&t).await; assert_eq!(count("dependency_done").await, 0);
    set(&t, second, json!({"status": "done"})).await; run(&t).await; assert_eq!(count("dependency_done").await, 1);
    assert_eq!(t.get(&format!("/updates?object_type=item&object_id={waits}")).await["data"].as_array().unwrap().iter().filter(|u| u["body_text"] == "dependency_done").count(), 1);
    assert_eq!(count("status_changed").await, 2);
    set(&t, first, json!({"status": "todo"})).await; run(&t).await; assert_eq!(count("status_changed").await, 3);
    set(&t, a, json!({"points": 4})).await; run(&t).await; let base = count("column_changed").await; set(&t, a, json!({"points": 5})).await; run(&t).await; assert_eq!(count("column_changed").await, base + 1);
    set(&t, a, json!({"owner": [{"id": t.user, "kind": "user"}]})).await; run(&t).await; assert_eq!(count("person_assigned").await, 0);
    set(&t, a, json!({"owner": [{"id": t.user, "kind": "user"}, {"id": other.user, "kind": "user"}]})).await; run(&t).await; assert_eq!(count("person_assigned").await, 1);
    { let mut x = tx(&t).await; keystead_server::automation::items::update(&mut x, a, json!({"name": "A2", "group_id": b.g2})).await.unwrap(); x.commit().await.unwrap(); } run(&t).await;
    assert_eq!((count("name_changed").await, count("item_moved").await), (1, 1));
    t.post(&format!("/items/{a}/buttons/go/click"), json!({})).await; run(&t).await; assert_eq!(count("button_clicked").await, 1);
    assert_eq!(t.req(Method::POST, &format!("/items/{a}/buttons/status/click"), json!({})).await.0, StatusCode::NOT_FOUND);
    emit(&t, "file_added", "item", a, Some(b.id), json!({"file_id": a, "column_key": "files"})).await; emit(&t, "timer_stopped", "item", a, Some(b.id), json!({"minutes": 3})).await; run(&t).await;
    assert_eq!((count("file_added").await, count("timer_stopped").await, count("time_tracked").await), (1, 1, 1));
    t.post("/updates", json!({"object_type": "item", "object_id": s1, "body_text": "hi"})).await; let before = count("update_posted").await; run(&t).await; assert_eq!(count("update_posted").await, before + 1);
    { let mut w = who(&t, "owner"); w.source = "form"; let mut x = keystead_server::ctx::Tx::begin(&t.app.pool, w).await.unwrap(); keystead_server::automation::items::create(&mut x, b.id, json!({"name": "F"})).await.unwrap(); x.commit().await.unwrap(); } run(&t).await;
    assert_eq!(count("form_submitted").await, 1);
    // Nothing left over, and nothing runs a second time.
    let total = one(&t, "select count(*) n from automation_runs").await; run(&t).await; run(&t).await; assert_eq!(total, one(&t, "select count(*) n from automation_runs").await);
    assert_eq!(one(&t, "select count(*) n from automation_runs where status <> 'ok'").await["n"], 0, "{}", one(&t, "select detail from automation_runs where status <> 'ok'").await);
}

#[tokio::test]
async fn item_actions_do_what_they_say() {
    let t = boot().await; let b = board(&t, "main").await; let b2 = board(&t, "main").await;
    let ann = join(&t, "ann@example.com", "member").await; let bob = join(&t, "bob@example.com", "member").await;
    let today = one(&t, "select (now() at time zone timezone)::date::text d from orgs").await["d"].as_str().unwrap().parse::<chrono::NaiveDate>().unwrap();
    let click = json!({"type": "button_clicked", "column": "go"});
    let go = async |cells: Value, actions: Value| { let a = auto(&t, &b, click.clone(), actions).await; let i = item(&t, &b, json!({"name": "Site \"A\"", "cells": cells})).await; t.post(&format!("/items/{i}/buttons/go/click"), json!({})).await; run(&t).await; let r = runs(&t, &a).await; t.del(&format!("/automations/{}", a["id"].as_str().unwrap())).await; (i, r[0].clone()) };

    let (i, r) = go(json!({"points": 2}), json!([{"type": "set_status", "value": "Done"}, {"type": "set_date", "column": "due", "offset_days": 3}, {"type": "set_date", "column": "span"}, {"type": "increase_number", "column": "points", "by": 1.5}, {"type": "assign", "people": ["creator", ann.user]}, {"type": "set_column", "column": "email", "value": "x@y.zz"}, {"type": "clear_column", "column": "email"}, {"type": "move_to_group", "group_id": b.g2}, {"type": "post_update", "body": "{item.name} is {column.status} for {column.owner} on {today}"}])).await;
    assert_eq!(r["status"], "ok", "{r}"); let v = read(&t, i).await; let c = &v["cells"];
    assert_eq!((&c["status"], &c["due"]["date"], &c["span"]["start"], &c["points"], &v["group_id"], &c["email"]), (&json!("done"), &json!(today + chrono::Days::new(3)), &json!(today), &json!(3.5), &json!(b.g2), &Value::Null));
    assert_eq!(c["owner"].as_array().unwrap().len(), 2);
    let said = t.get(&format!("/updates?object_type=item&object_id={i}")).await["data"][0]["body_text"].as_str().unwrap().to_string();
    assert!(said.starts_with("Site \"A\" is Done for ") && said.contains("ann") && said.ends_with(&format!("on {today}")), "{said}");

    let (i, r) = go(json!({"points": 2}), json!([{"type": "create_item", "name": "Follow up: {item.name}", "cells": {"points": "{column.points}"}}, {"type": "connect_item", "column": "link", "item_id": "{created.id}"}, {"type": "set_status", "value": "doing", "target": "created"}, {"type": "create_subitem", "name": "step", "cells": {"substatus": "To do"}}, {"type": "duplicate_item"}, {"type": "create_doc", "title": "{item.name} brief", "body": "One\n\nTwo", "column": "brief"}])).await;
    assert_eq!(r["status"], "ok", "{r}"); let v = read(&t, i).await;
    let made = read(&t, id(&v["cells"]["link"][0])).await; assert_eq!((&made["name"], &made["cells"]["points"], &made["cells"]["status"]), (&json!("Follow up: Site \"A\""), &json!(2), &json!("doing")));
    assert_eq!(one(&t, &format!("select name, cells from items where parent_id = '{i}'")).await["cells"]["substatus"], "todo");
    assert_eq!(one(&t, "select count(*) n from items where name = 'Site \"A\" (copy)'").await["n"], 1);
    let doc = t.get(&format!("/r/docs/{}", v["cells"]["brief"].as_str().unwrap())).await; assert_eq!(doc["title"], "Site \"A\" brief"); assert!(doc["content"].to_string().contains("Two"));

    let (i, _) = go(json!({"status": "todo", "points": 9}), json!([{"type": "move_to_board", "board_id": b2.id}])).await; let v = read(&t, i).await;
    assert_eq!((id(&v["board_id"]), id(&v["group_id"]), &v["cells"]["points"]), (b2.id, b2.g1, &json!(9)));
    let (i, _) = go(json!({}), json!([{"type": "archive_item"}])).await; assert!(!read(&t, i).await["archived_at"].is_null());
    let (i, _) = go(json!({}), json!([{"type": "delete_item"}])).await; assert!(!read(&t, i).await["deleted_at"].is_null());

    // Timers belong to whoever clicked.
    let (i, r) = go(json!({}), json!([{"type": "start_timer"}])).await; assert_eq!(r["status"], "ok", "{r}");
    assert_eq!(id(&one(&t, &format!("select user_id from time_entries where item_id = '{i}' and running")).await["user_id"]), id(&json!(t.user)));
    let a = auto(&t, &b, json!({"type": "name_changed"}), json!([{"type": "stop_timer"}])).await;
    { let mut x = tx(&t).await; keystead_server::automation::items::update(&mut x, i, json!({"name": "n"})).await.unwrap(); x.commit().await.unwrap(); } run(&t).await;
    assert_eq!(runs(&t, &a).await[0]["status"], "ok"); assert_eq!(one(&t, "select count(*) n from time_entries where running").await["n"], 0);

    // Dates of everything downstream move once, however many paths lead there.
    let first = item(&t, &b, json!({"name": "1", "cells": {"due": {"date": "2026-01-01"}}})).await;
    let mid = item(&t, &b, json!({"name": "2", "cells": {"due": {"date": "2026-01-02"}, "deps": [{"id": first, "type": "FS"}]}})).await;
    let last = item(&t, &b, json!({"name": "3", "cells": {"span": {"start": "2026-01-03", "end": "2026-01-05"}, "deps": [{"id": first, "type": "FS"}, {"id": mid, "type": "FS"}]}})).await;
    auto(&t, &b, json!({"type": "column_changed", "column": "due"}), json!([{"type": "shift_dependents"}])).await; run(&t).await;
    set(&t, first, json!({"due": {"date": "2026-01-08"}})).await; run(&t).await;
    assert_eq!(read(&t, mid).await["cells"]["due"]["date"], "2026-01-09"); assert_eq!(read(&t, last).await["cells"]["span"], json!({"start": "2026-01-10", "end": "2026-01-12"}));

    // Taking turns skips people who left.
    let rr = auto(&t, &b, json!({"type": "item_created"}), json!([{"type": "round_robin", "column": "owner", "user_ids": [ann.user, bob.user]}])).await;
    let mut got = vec![]; for n in ["x", "y", "z"] { let i = item(&t, &b, json!({"name": n})).await; run(&t).await; got.push(read(&t, i).await["cells"]["owner"][0]["id"].as_str().unwrap().to_string()); }
    assert_eq!(got, [ann.user.clone(), bob.user.clone(), ann.user.clone()]);
    t.patch(&format!("/org/members/{}", bob.user), json!({"active": false})).await; let i = item(&t, &b, json!({"name": "w"})).await; run(&t).await;
    assert_eq!(read(&t, i).await["cells"]["owner"][0]["id"], json!(ann.user)); assert_eq!(runs(&t, &rr).await.len(), 4);
}

#[tokio::test]
async fn messages_records_and_calls_leave_the_board() {
    let t = boot().await; let b = board(&t, "main").await; let ann = join(&t, "ann@example.com", "member").await; let web = sink().await;
    run(&t).await; let hook = auto(&t, &b, json!({"type": "webhook_received"}), json!([{"type": "create_item", "name": "{payload.order.title}", "cells": {"points": "{payload.order.qty}"}}, {"type": "notify", "to": [ann.user], "message": "New order: {created.name}"}, {"type": "send_email", "to": "{payload.email}, nonsense, creator", "subject": "Got\nit", "body": "Order <b>{payload.order.title}</b>"}, {"type": "create_record", "resource": "companies", "values": {"name": "{payload.company}"}}, {"type": "call_webhook", "url": web.url, "body": {"title": "{payload.order.title}", "n": "{payload.order.qty}"}}])).await;
    let path = hook["hook_url"].as_str().unwrap().split("/api/v1").nth(1).unwrap().to_string();
    let (s, _, _) = raw(&t, Method::POST, &path, &[], json!({"order": {"title": "Bolts {today}", "qty": 7}, "email": "buyer@shop.test", "company": "Shop"})).await; assert_eq!(s, StatusCode::ACCEPTED);
    run(&t).await; let r = runs(&t, &hook).await; assert_eq!(r[0]["status"], "ok", "{}", r[0]);
    // Text that arrives from outside is never read as a template.
    let i = one(&t, "select name, cells from items").await; assert_eq!((&i["name"], &i["cells"]["points"]), (&json!("Bolts {today}"), &json!(7)));
    assert_eq!(ann.get("/notifications").await["data"][0]["title"], "New order: Bolts {today}");
    let mail = one(&t, "select * from email_outbox where to_email = 'buyer@shop.test'").await; assert_eq!(mail["subject"], "Got it"); assert!(mail["body_html"].as_str().unwrap().contains("&lt;b&gt;"));
    assert_eq!(t.get("/r/companies").await["data"][0]["name"], "Shop");
    { let got = web.got.lock().unwrap(); assert_eq!(serde_json::from_slice::<Value>(&got[0].1).unwrap(), json!({"title": "Bolts {today}", "n": 7})); }
    assert_eq!(raw(&t, Method::POST, "/public/hooks/hook_nope", &[], json!({})).await.0, StatusCode::NOT_FOUND);
    t.patch(&format!("/automations/{}", hook["id"].as_str().unwrap()), json!({"enabled": false})).await; assert_eq!(raw(&t, Method::POST, &path, &[], json!({})).await.0, StatusCode::NOT_FOUND);

    // Record automations: react to a field reaching a value, and write back with the author's rights.
    let g = t.post("/automations", json!({"name": "risk", "trigger": {"type": "record_changed", "resource": "projects", "field": "health", "to": "at_risk"}, "conditions": {"field": "name", "op": "contains", "value": "Big"}, "actions": [{"type": "update_record", "resource": "projects", "values": {"description": "Check {record.name}"}}, {"type": "notify", "to": [ann.user], "message": "{record.name} at risk"}]})).await;
    let (big, small) = (t.post("/r/projects", json!({"name": "Big one"})).await, t.post("/r/projects", json!({"name": "Small"})).await);
    for p in [&big, &small] { t.patch(&format!("/r/projects/{}", p["id"].as_str().unwrap()), json!({"health": "at_risk"})).await; } run(&t).await;
    assert_eq!(runs(&t, &g).await.len(), 1, "{:?}", runs(&t, &g).await); assert_eq!(t.get(&format!("/r/projects/{}", big["id"].as_str().unwrap())).await["description"], "Check Big one");
    sql(&t, &format!("update automations set run_as = null where id = '{}'", g["id"].as_str().unwrap())).await;
    t.patch(&format!("/r/projects/{}", big["id"].as_str().unwrap()), json!({"health": "on_track"})).await; t.patch(&format!("/r/projects/{}", big["id"].as_str().unwrap()), json!({"health": "at_risk"})).await; run(&t).await;
    assert_eq!(runs(&t, &g).await[0]["status"], "failed");
}

#[tokio::test]
async fn failures_loops_and_repeats_are_contained() {
    let t = boot().await; let b = board(&t, "main").await;
    let bad = auto(&t, &b, json!({"type": "item_created"}), json!([{"type": "increase_number", "column": "points", "by": 1}, {"type": "connect_item", "column": "link", "item_id": "not an id"}, {"type": "increase_number", "column": "points", "by": 10}])).await;
    let i = item(&t, &b, json!({"name": "x"})).await; run(&t).await;
    let r = runs(&t, &bad).await; assert_eq!((&r[0]["status"], r[0]["detail"]["actions"].as_array().unwrap().len()), (&json!("failed"), 2)); assert_eq!(read(&t, i).await["cells"]["points"], 1, "earlier steps stay");
    assert!(t.get(&format!("/automations?board_id={}", b.id)).await["data"][0]["last_error"].as_str().unwrap().contains("connect"));
    // Delivering the event again changes nothing.
    sql(&t, "update events set processed_at = null").await; run(&t).await; assert_eq!(runs(&t, &bad).await.len(), 1);
    t.del(&format!("/automations/{}", bad["id"].as_str().unwrap())).await;

    // One that touches its own trigger runs once; two that ping-pong stop at the depth limit.
    let own = auto(&t, &b, json!({"type": "column_changed", "column": "points"}), json!([{"type": "increase_number", "column": "points"}])).await;
    set(&t, i, json!({"points": 100})).await; run(&t).await; assert_eq!(read(&t, i).await["cells"]["points"], 101); assert_eq!(runs(&t, &own).await.len(), 1);
    auto(&t, &b, json!({"type": "column_changed", "column": "points"}), json!([{"type": "increase_number", "column": "points"}])).await;
    set(&t, i, json!({"points": 0})).await; run(&t).await;
    assert!(one(&t, "select max(depth) d from events").await["d"].as_i64().unwrap() <= 5); assert!(runs(&t, &own).await.len() < 20);
    assert_eq!(one(&t, "select count(*) n from events where processed_at is null").await["n"], 0);
    // Imports don't set anything off.
    let n = runs(&t, &own).await.len(); { let mut w = who(&t, "owner"); w.source = "import"; let mut x = keystead_server::ctx::Tx::begin(&t.app.pool, w).await.unwrap(); keystead_server::automation::items::update(&mut x, i, json!({"cells": {"points": 5}})).await.unwrap(); x.commit().await.unwrap(); } run(&t).await; assert_eq!(runs(&t, &own).await.len(), n);
    // The minute cap.
    sql(&t, &format!("insert into automation_runs (automation_id, status) select '{}', 'ok' from generate_series(1, 300)", own["id"].as_str().unwrap())).await;
    set(&t, i, json!({"points": 7})).await; run(&t).await; assert!(one(&t, &format!("select last_error from automations where id = '{}'", own["id"].as_str().unwrap())).await["last_error"].as_str().unwrap().contains("300 runs"));
}

#[tokio::test]
async fn the_clock_starts_automations() {
    let t = boot().await; let b = board(&t, "main").await; sql(&t, "update orgs set timezone = 'Pacific/Auckland' where id = cur_org()").await;
    let day = async |n: i32| one(&t, &format!("select ((now() at time zone 'Pacific/Auckland')::date + {n})::text d")).await["d"].clone();
    let i = item(&t, &b, json!({"name": "due soon", "cells": {"due": {"date": day(3).await}, "status": "todo"}})).await; let done = item(&t, &b, json!({"name": "finished", "cells": {"due": {"date": day(3).await}, "status": "done"}})).await; item(&t, &b, json!({"name": "later", "cells": {"due": {"date": day(4).await}}})).await;
    let a = t.post("/automations", json!({"board_id": b.id, "name": "remind", "trigger": {"type": "date_arrives", "column": "due", "offset_days": -3, "at": "00:00"}, "conditions": {"field": "status", "op": "ne", "value": "done"}, "actions": [{"type": "increase_number", "column": "points"}]})).await; let aid = a["id"].as_str().unwrap().to_string();
    run(&t).await; assert_eq!(runs(&t, &a).await.len(), 0, "midnight passed before it was switched on");
    sql(&t, &format!("update automations set armed_at = now() - interval '3 days' where id = '{aid}'")).await; run(&t).await; run(&t).await;
    assert_eq!(runs(&t, &a).await.len(), 1); assert_eq!((&read(&t, i).await["cells"]["points"], &read(&t, done).await["cells"]["points"]), (&json!(1), &Value::Null));

    let e = t.post("/automations", json!({"board_id": b.id, "name": "sweep", "trigger": {"type": "every", "unit": "day", "at": "08:00"}, "conditions": {"field": "status", "op": "eq", "value": "todo"}, "actions": [{"type": "set_status", "value": "doing"}]})).await; let eid = e["id"].as_str().unwrap().to_string();
    let next = e["next_run_at"].as_str().unwrap().parse::<chrono::DateTime<chrono::Utc>>().unwrap(); assert_eq!(next.with_timezone(&chrono_tz::Pacific::Auckland).format("%H:%M").to_string(), "08:00"); assert!(next > chrono::Utc::now());
    let once = t.post("/automations", json!({"board_id": b.id, "name": "weekly", "trigger": {"type": "every", "unit": "week", "weekday": 1}, "actions": [{"type": "create_item", "name": "Review {today}"}]})).await;
    run(&t).await; assert_eq!(runs(&t, &e).await.len() + runs(&t, &once).await.len(), 0);
    sql(&t, "update automations set next_run_at = now() - interval '1 minute' where trigger->>'type' = 'every'").await; run(&t).await; run(&t).await;
    assert_eq!((runs(&t, &e).await.len(), runs(&t, &once).await.len()), (1, 1)); assert_eq!(read(&t, i).await["cells"]["status"], "doing"); assert_eq!(read(&t, done).await["cells"]["status"], "done");
    assert!(!one(&t, &format!("select 1 x from automations where id = '{eid}' and next_run_at > now()")).await.is_null());

    let bad = json!({"kind": "item", "name": "r", "next_run": day(0).await, "rrule": {"freq": "never"}, "template": {"board_id": b.id, "name": "Rent {today}"}}); assert_eq!(t.req(Method::POST, "/r/recurring_rules", bad.clone()).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    let mut rule = bad; rule["rrule"] = json!({"freq": "daily"}); rule["next_run"] = day(-5).await;
    let rule = t.post("/r/recurring_rules", rule).await; run(&t).await; run(&t).await;
    assert_eq!(one(&t, "select count(*) n from items where name like 'Rent %'").await["n"], 1, "one after downtime, not five"); let rule = t.get(&format!("/r/recurring_rules/{}", rule["id"].as_str().unwrap())).await; assert_eq!((&rule["next_run"], &rule["runs"]), (&day(1).await, &json!(1)));
}

#[tokio::test]
async fn you_cannot_automate_what_you_cannot_do() {
    let t = boot().await; let b = board(&t, "main").await; let secret = board(&t, "private").await; let ann = join(&t, "ann@example.com", "member").await; let view = join(&t, "view@example.com", "viewer").await;
    let make = async |who: &common::T, v: Value| who.req(Method::POST, "/automations", v).await;
    let base = |actions: Value| json!({"board_id": b.id, "name": "n", "trigger": {"type": "item_created"}, "actions": actions}); let ok = json!([{"type": "set_status", "value": "done"}]);
    assert_eq!(make(&ann, base(ok.clone())).await.0, StatusCode::CREATED); assert_eq!(make(&view, base(ok.clone())).await.0, StatusCode::FORBIDDEN);
    for a in [json!({"type": "create_item", "board_id": secret.id, "name": "x"}), json!({"type": "move_to_board", "board_id": secret.id})] { assert_eq!(make(&ann, base(json!([a]))).await.0, StatusCode::UNPROCESSABLE_ENTITY); }
    let mut v = base(ok.clone()); v["board_id"] = json!(secret.id); assert_eq!(make(&ann, v).await.0, StatusCode::NOT_FOUND);
    let (s, r) = make(&ann, base(json!([{"type": "create_record", "resource": "documents", "values": {"kind": "invoice"}}]))).await; assert_eq!(s, StatusCode::FORBIDDEN, "{r}");
    assert_eq!(make(&ann, json!({"name": "n", "trigger": {"type": "record_changed", "resource": "deals"}, "actions": [{"type": "notify", "to": ["actor"], "message": "x"}]})).await.0, StatusCode::FORBIDDEN);
    for wrong in [json!([]), json!([{"type": "explode"}]), json!([{"type": "set_status"}]), json!([{"type": "set_status", "value": "nope"}]), json!([{"type": "set_status", "value": "done", "sql": 1}]), json!([{"type": "set_column", "column": "files", "value": "x"}]), json!([{"type": "set_status", "value": "done", "target": "created"}]), json!([{"type": "call_webhook", "url": "file:///etc/passwd"}]), json!([{"type": "notify", "to": [uuid::Uuid::new_v4()], "message": "x"}]), json!([{"type": "move_to_group", "group_id": secret.g1}])] { assert_eq!(make(&t, base(wrong.clone())).await.0, StatusCode::UNPROCESSABLE_ENTITY, "{wrong}"); }
    let mut v = base(ok.clone()); v["conditions"] = json!({"field": "ghost", "op": "eq", "value": 1}); assert_eq!(make(&t, v).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    // A column hidden from the author can't be read through a message.
    sql(&t, &format!("update columns set view_restricted_to = array['{}']::uuid[] where board_id = '{}' and key = 'points'", t.user, b.id)).await;
    assert_eq!(make(&ann, base(json!([{"type": "notify", "to": ["actor"], "message": "{column.points}"}]))).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    // Private boards' automations are invisible, and so are addresses to viewers.
    let hidden = auto(&t, &secret, json!({"type": "webhook_received"}), json!([{"type": "create_item", "name": "x"}])).await; let shown = auto(&t, &b, json!({"type": "webhook_received"}), json!([{"type": "create_item", "name": "x"}])).await;
    let seen = view.get("/automations").await; assert!(!seen.to_string().contains(hidden["id"].as_str().unwrap()) && seen.to_string().contains(shown["id"].as_str().unwrap()) && !seen.to_string().contains("hook_token"), "{seen}");
    for (m, p) in [(Method::PATCH, ""), (Method::DELETE, ""), (Method::GET, "/runs")] { assert_eq!(ann.req(m, &format!("/automations/{}{p}", hidden["id"].as_str().unwrap()), json!({})).await.0, StatusCode::NOT_FOUND); }
    // Rights are checked again when records are written: the author lost theirs in between.
    let boss = join(&t, "boss@example.com", "manager").await; let (s, a) = make(&boss, base(json!([{"type": "create_record", "resource": "companies", "values": {"name": "Sneaky"}}]))).await; assert_eq!(s, StatusCode::CREATED, "{a}");
    t.patch(&format!("/org/members/{}", boss.user), json!({"role": "viewer"})).await; item(&t, &b, json!({"name": "z"})).await; run(&t).await;
    assert_eq!(runs(&t, &a).await[0]["status"], "failed"); assert_eq!(t.get("/r/companies").await["total"], 0);
}

#[tokio::test]
async fn trying_one_out_changes_nothing() {
    let t = boot().await; let b = board(&t, "main").await; let i = item(&t, &b, json!({"name": "x", "cells": {"points": 1}})).await; run(&t).await;
    let a = t.post("/automations", json!({"board_id": b.id, "name": "n", "trigger": {"type": "status_changed"}, "conditions": {"field": "points", "op": "gt", "value": 5}, "actions": [{"type": "increase_number", "column": "points"}, {"type": "send_email", "to": "a@b.co", "subject": "s", "body": "b"}, {"type": "connect_item", "column": "link", "item_id": "x"}]})).await;
    let mark = one(&t, "select (select max(id) from events) e, (select count(*) from email_outbox) m").await;
    let r = t.post(&format!("/automations/{}/test", a["id"].as_str().unwrap()), json!({"item_id": i})).await;
    assert_eq!((&r["matched"], &r["status"], r["actions"].as_array().unwrap().len()), (&json!(false), &json!("failed"), 3)); assert!(r["actions"][0]["summary"].as_str().unwrap().contains('2'));
    assert_eq!(read(&t, i).await["cells"]["points"], 1); assert_eq!(mark, one(&t, "select (select max(id) from events) e, (select count(*) from email_outbox) m").await);
    let c = t.get("/automations/catalog").await; assert!(c["recipes"].as_array().unwrap().len() >= 40); assert_eq!((c["triggers"].as_array().unwrap().len(), c["actions"].as_array().unwrap().len()), (20, 25));
}

#[tokio::test]
async fn assignment_reaches_the_inbox() {
    let t = boot().await; let b = board(&t, "main").await; let p = board(&t, "private").await; let ann = join(&t, "ann@example.com", "member").await;
    let me = json!([{"id": ann.user, "kind": "user"}]);
    item(&t, &b, json!({"name": "Mine", "cells": {"owner": me}})).await; item(&t, &p, json!({"name": "Hidden", "cells": {"owner": me}})).await; run(&t).await;
    let n = ann.get("/notifications").await; assert_eq!((n["data"].as_array().unwrap().len(), &n["data"][0]["kind"]), (1, &json!("assigned"))); assert!(n["data"][0]["title"].as_str().unwrap().ends_with("assigned you to Mine"));
    t.post("/r/companies", json!({"name": "Globex", "owner_id": ann.user})).await; run(&t).await; assert_eq!(ann.get("/notifications").await["unread"], 2);
}
