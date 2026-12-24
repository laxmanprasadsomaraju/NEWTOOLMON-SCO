//! "Tell me when…", how people want to be told, and that nobody learns of what they can't open.
mod common; mod kit;
use axum::http::{Method, StatusCode};
use common::{T, boot};
use kit::*;
use serde_json::{Value, json};

async fn titles(t: &T) -> Vec<String> { t.get("/notifications").await["data"].as_array().unwrap().iter().filter(|n| n["kind"] == "alert").map(|n| n["title"].as_str().unwrap().to_string()).collect() }
async fn check(t: &T) { sql(t, "update alerts set next_check_at = now() where next_check_at is not null").await; run(t).await; }
async fn hide(t: &T, b: &Board, key: &str) { sql(t, &format!("update columns set view_restricted_to = array['{}']::uuid[] where board_id = '{}' and key = '{key}'", t.user, b.id)).await; }
async fn mails(t: &T, to: &str) -> i64 { one(t, &format!("select count(*) n from email_outbox where to_email = '{to}' and purpose <> 'essential'")).await["n"].as_i64().unwrap() }

#[tokio::test]
async fn a_change_reaches_those_who_may_see_it() {
    let t = boot().await; let b = board(&t, "main").await;
    let (ann, bob, eve) = (join(&t, "ann@example.com", "manager").await, join(&t, "bob@example.com", "member").await, join(&t, "eve@example.com", "member").await);
    let s = json!({"board_id": b.id, "field": "status", "to": "done", "conditions": {"field": "points", "op": "gte", "value": 5}});
    let mine = bob.post("/alerts", json!({"name": "Big ones done", "kind": "change", "settings": s})).await; assert_eq!((&mine["shared"], &mine["can_edit"]), (&json!(false), &json!(true)));
    ann.post("/alerts", json!({"name": "Team", "kind": "change", "settings": s, "shared": true, "recipients": [{"kind": "user", "id": t.user}, {"kind": "role", "id": "member"}]})).await;
    let (i, j) = (item(&t, &b, json!({"name": "Small", "cells": {"points": 1}})).await, item(&t, &b, json!({"name": "Large", "cells": {"points": 8}})).await); run(&t).await;
    set(&t, i, json!({"status": "done"})).await; set(&t, j, json!({"status": "doing"})).await; run(&t).await; assert!(titles(&bob).await.is_empty());
    set(&t, j, json!({"status": "done"})).await; run(&t).await;
    assert_eq!((titles(&bob).await.len(), titles(&eve).await, titles(&t).await.len(), titles(&ann).await.len()), (2, vec!["Large: Status is now Done".to_string()], 0, 0)); // the owner did it themselves
    // Members can't tell others, or look into someone else's.
    assert_eq!(bob.req(Method::POST, "/alerts", json!({"name": "x", "kind": "change", "settings": s, "shared": true, "recipients": [{"kind": "user", "id": eve.user}]})).await.0, StatusCode::FORBIDDEN);
    assert_eq!(t.req(Method::GET, &format!("/alerts/{}", mine["id"].as_str().unwrap()), Value::Null).await.0, StatusCode::NOT_FOUND);
    assert_eq!((eve.get("/alerts").await["total"].clone(), eve.get("/alerts").await["data"][0]["can_edit"].clone()), (json!(1), json!(false)));
    // A column that is hidden from them says nothing, neither as news nor as a condition.
    hide(&t, &b, "points").await; set(&t, j, json!({"status": "todo"})).await; set(&t, j, json!({"status": "done"})).await; run(&t).await;
    assert_eq!((titles(&bob).await.len(), titles(&eve).await.len()), (2, 1));
    assert_eq!(bob.req(Method::POST, "/alerts", json!({"name": "x", "kind": "change", "settings": s})).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    // A private board is not there for them.
    let p = board(&t, "private").await; assert!(bob.req(Method::POST, "/alerts", json!({"name": "x", "kind": "change", "settings": {"board_id": p.id, "field": "status"}})).await.0.is_client_error());
}

#[tokio::test]
async fn a_threshold_speaks_once_until_it_recovers() {
    let t = boot().await; let bob = join(&t, "bob@example.com", "member").await;
    let co = t.post("/r/companies", json!({"name": "Globex"})).await;
    let p = t.post("/r/projects", json!({"name": "Relaunch", "company_id": co["id"], "status": "active", "budget_hours": 10})).await; let pid = p["id"].as_str().unwrap();
    let hours = async |h: f64| { let d = one(&t, "select org_today()::text d").await["d"].clone(); t.post("/r/time_entries", json!({"project_id": pid, "date": d, "minutes": (h * 60.0) as i64, "note": "x"})).await; };
    let a = t.post("/alerts", json!({"name": "Budgets", "kind": "threshold", "settings": {"measure": {"type": "project_budget"}, "op": "above", "value": 80, "recover": 70}, "channels": {"inbox": true, "email": true}})).await;
    hours(5.0).await; run(&t).await; assert!(titles(&t).await.is_empty());
    hours(4.0).await; check(&t).await; check(&t).await; check(&t).await;
    assert_eq!((titles(&t).await, mails(&t, "owner@example.com").await), (vec!["Relaunch: 90%".to_string()], 1));
    let set = async |h: i64| { t.patch(&format!("/r/projects/{pid}"), json!({"budget_hours": h})).await; check(&t).await; };
    set(12).await; assert_eq!(t.get(&format!("/alerts/{}", a["id"].as_str().unwrap())).await["active"], 1); // 75%: under the line, not yet recovered
    set(10).await; assert_eq!(titles(&t).await.len(), 1);
    set(20).await; assert_eq!(t.get(&format!("/alerts/{}", a["id"].as_str().unwrap())).await["active"], 0);
    set(10).await; let n = t.get("/notifications").await["data"][0].clone(); assert_eq!((n["count"].as_i64(), n["earlier"][0]["title"].as_str()), (Some(2), Some("Relaunch: 90%")), "{n}");
    // Everyone gets their own answer. An amount is not for people without access to money.
    let q = t.post("/r/projects", json!({"name": "Fixed", "company_id": co["id"], "status": "active", "budget_amount": 100})).await;
    let pv = |v: Value| v["values"].as_array().unwrap().iter().map(|x| x["name"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    let body = json!({"kind": "threshold", "settings": {"measure": {"type": "project_budget"}, "op": "above", "value": 0}});
    let _ = q; assert!(!pv(bob.post("/alerts/preview", body.clone()).await).contains(&"Fixed".to_string()));
    assert!(t.post("/alerts/preview", body).await["values"][0]["crosses"] == true);
    // Wrong settings are refused where they are.
    for (s, f) in [(json!({"measure": {"type": "project_budget"}, "op": "above", "value": 80, "recover": 90}), "settings.recover"), (json!({"measure": {"type": "project_budget"}, "op": "above"}), "settings.value"), (json!({"measure": {"type": "x"}, "op": "above", "value": 1}), "settings.measure")] {
        let (c, v) = t.req(Method::POST, "/alerts", json!({"name": "x", "kind": "threshold", "settings": s})).await; assert_eq!((c, v["error"]["field"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some(f)), "{v}");
    }
}

#[tokio::test]
async fn every_measure_works() {
    let t = boot().await; let b = board(&t, "main").await; item(&t, &b, json!({"name": "Old"})).await;
    let co = t.post("/r/companies", json!({"name": "Globex"})).await;
    let d = t.post("/r/deals", json!({"name": "Slow", "company_id": co["id"], "value": 10, "currency": "EUR"})).await;
    sql(&t, &format!("update deals set created_at = now() - interval '20 days' where id = '{}'", d["id"].as_str().unwrap())).await;
    let see = async |m: Value| t.post("/alerts/preview", json!({"kind": "threshold", "settings": {"measure": m, "op": "above", "value": -1}})).await;
    assert_eq!(see(json!({"type": "deal_stuck"})).await["values"][0]["value"].as_f64(), Some(20.0));
    assert_eq!(see(json!({"type": "no_update", "board_id": b.id})).await["values"][0]["name"], "Old");
    assert_eq!(see(json!({"type": "no_update", "resource": "companies"})).await["values"][0]["name"], "Globex");
    assert_eq!(see(json!({"type": "metric", "key": "open_deals"})).await["values"][0]["value"].as_f64(), Some(1.0));
    for m in ["overdue_count", "overdue_amount", "utilisation", "retainer_used"] { see(json!({"type": m})).await; }
    see(json!({"type": "report", "name": "utilization", "group_by": "user", "column": "utilization_pct", "each": true})).await;
    assert_eq!(t.get("/alerts/measures").await.as_array().unwrap().len(), 9);
}

#[tokio::test]
async fn summaries_and_chat() {
    let t = boot().await; let b = board(&t, "main").await; let bob = join(&t, "bob@example.com", "member").await; let sink = sink().await;
    item(&t, &b, json!({"name": "Write offer"})).await; item(&t, &b, json!({"name": "Call"})).await;
    let p = { let mut x = tx(&t).await; let id: uuid::Uuid = sqlx::query_scalar("insert into boards (workspace_id, name, visibility, key_prefix) select workspace_id, 'Secret', 'private', 'SEC' from boards limit 1 returning id").fetch_one(&mut *x.c).await.unwrap(); x.commit().await.unwrap(); id };
    let a = t.post("/alerts", json!({"name": "Monday", "kind": "summary", "shared": true, "recipients": [{"kind": "user", "id": bob.user}], "channels": {"inbox": true, "chat": true}, "chat_url": sink.url,
        "settings": {"every": {"unit": "week", "weekday": 1, "at": "08:00"}, "metrics": ["open_deals"], "lists": [{"title": "To do", "board_id": b.id}, {"board_id": p}]}})).await; let at = format!("/alerts/{}", a["id"].as_str().unwrap());
    assert_eq!((&a["chat_host"], a.get("chat_url")), (&json!("127.0.0.1"), None)); assert!(!one(&t, "select chat_url from alerts").await["chat_url"].as_str().unwrap().contains("127.0.0.1"));
    run(&t).await; assert!(titles(&bob).await.is_empty()); check(&t).await;
    let n = bob.get("/notifications").await["data"][0].clone(); let text = n["body"].as_str().unwrap();
    assert!(text.contains("To do: 2") && text.contains("- Write offer") && !text.contains("Secret"), "{text}");
    let got = sink.got.lock().unwrap().clone(); let sent: Value = serde_json::from_slice(&got[0].1).unwrap();
    assert!(sent["text"].as_str().unwrap().starts_with("Monday\n") && sent["text"].as_str().unwrap().contains("Secret: 0"), "{sent}"); assert_eq!(sent.as_object().unwrap().len(), 1);
    // The other format, and a sample of it.
    t.patch(&at, json!({"chat_format": "json"})).await; assert_eq!(t.post(&format!("{at}/send-test"), json!({})).await["sent_to"], json!(["you", "chat"])); run(&t).await;
    let v: Value = serde_json::from_slice(&sink.got.lock().unwrap()[1].1).unwrap(); assert_eq!((v["type"].as_str(), v["title"].as_str(), v["alert"]["name"].as_str()), (Some("alert"), Some("Test: Monday"), Some("Monday")));
    // Bob has had enough of this one; others aren't affected.
    let nid = n["id"].as_str().unwrap(); let why = bob.get(&format!("/notifications/{nid}/why")).await; assert!(why["text"].as_str().unwrap().contains("Monday") && why["stops"][0]["what"] == "source", "{why}");
    bob.req(Method::POST, &format!("/notifications/{nid}/stop"), json!({"what": "source"})).await; let before = bob.get("/notifications").await["data"][0]["count"].clone(); check(&t).await;
    assert_eq!(bob.get("/notifications").await["data"][0]["count"], before); assert_eq!(bob.get(&at).await["muted"], true);
    let l = bob.get("/notification-settings/stopped").await; assert_eq!(l["data"][0]["title"], "Monday", "{l}"); let back = json!({"object_type": "alert", "object_id": l["data"][0]["object_id"]});
    assert_eq!(t.get("/notification-settings/stopped").await["total"], 0); assert_eq!(bob.req(Method::POST, "/notification-settings/stopped", back.clone()).await.0, StatusCode::NO_CONTENT); assert_eq!(bob.get(&at).await["muted"], false);
    assert_eq!(bob.req(Method::POST, "/notification-settings/stopped", back).await.0, StatusCode::NOT_FOUND);
    assert_eq!(bob.req(Method::PATCH, &at, json!({"name": "x"})).await.0, StatusCode::NOT_FOUND);
    t.del(&at).await; assert_eq!(t.get("/alerts").await["total"], 0);
}

async fn mention(t: &T, b: &Board, whom: &T, text: &str) { let i = item(t, b, json!({"name": text})).await; let mut x = tx(t).await; let to = [whom.user.parse().unwrap()]; keystead_server::platform::notify::notify(&mut x, &to, keystead_server::platform::notify::Notice { kind: "mention", title: text, body: None, object_type: "item", object_id: i }).await.unwrap(); x.commit().await.unwrap(); }
#[tokio::test]
async fn mail_waits_for_the_hours_people_keep() {
    let t = boot().await; let b = board(&t, "main").await; let bob = join(&t, "bob@example.com", "member").await; let to = "bob@example.com";
    let s = bob.get("/notification-settings").await; let row = |s: &Value, k: &str| s["kinds"].as_array().unwrap().iter().find(|x| x["key"] == k).unwrap().clone();
    assert_eq!((row(&s, "mention")["email"].as_str(), row(&s, "comment")["email"].as_str(), row(&s, "comment")["inbox"].as_bool()), (Some("now"), Some("off"), Some(true)));
    let base = mails(&t, to).await; mention(&t, &b, &bob, "first").await; assert_eq!(mails(&t, to).await, base + 1);
    bob.put("/notification-settings", json!({"pause_until": (chrono::Utc::now() + chrono::TimeDelta::days(2)).to_rfc3339()})).await;
    mention(&t, &b, &bob, "second").await; let shut = board(&t, "main").await; mention(&t, &shut, &bob, "third").await; run(&t).await; assert_eq!(mails(&t, to).await, base + 1);
    // Back early: what waited comes in one mail, without what they may no longer see.
    sql(&t, &format!("update boards set visibility = 'private' where id = '{}'", shut.id)).await;
    mention(&t, &b, &bob, "fourth").await;
    bob.put("/notification-settings", json!({"pause_until": null})).await; sql(&t, "update notification_mail set due_at = now()").await; run(&t).await;
    let m = one(&t, "select * from email_outbox order by created_at desc").await; let text = m["body_text"].as_str().unwrap();
    assert_eq!((m["subject"].as_str(), mails(&t, to).await), (Some("2 updates for you"), base + 2)); assert!(text.contains("second") && text.contains("fourth") && !text.contains("third"), "{text}");
    // The organisation's choice counts until someone makes their own; nonsense is refused.
    t.put("/org/notification-settings", json!({"kinds": {"mention": {"email": "digest"}, "comment": {"inbox": false}}})).await;
    let s = bob.get("/notification-settings").await; assert_eq!((row(&s, "mention")["email"].as_str(), row(&s, "comment")["inbox"].as_bool()), (Some("digest"), Some(false)));
    bob.put("/notification-settings", json!({"kinds": {"mention": {"email": "now"}}})).await; assert_eq!(row(&bob.get("/notification-settings").await, "mention")["email"], "now");
    assert_eq!(bob.req(Method::PUT, "/org/notification-settings", json!({})).await.0, StatusCode::FORBIDDEN);
    for bad in [json!({"kinds": {"x": {}}}), json!({"kinds": {"mention": {"email": "often"}}}), json!({"quiet": {"on": true, "days": []}}), json!({"digest": {"at": "25:00"}}), json!({"nope": 1})] { assert_eq!(bob.req(Method::PUT, "/notification-settings", bad.clone()).await.0, StatusCode::UNPROCESSABLE_ENTITY, "{bad}"); }
    // Mail that has to arrive doesn't ask.
    bob.put("/notification-settings", json!({"pause_until": (chrono::Utc::now() + chrono::TimeDelta::days(2)).to_rfc3339()})).await;
    let n = one(&t, "select count(*) n from email_outbox").await["n"].as_i64().unwrap(); t.req(Method::POST, "/auth/forgot", json!({"email": to})).await; tokio::time::sleep(std::time::Duration::from_millis(1500)).await; assert_eq!(one(&t, "select count(*) n from email_outbox").await["n"], n + 1);
    assert_eq!(one(&t, "select unsubscribe from email_outbox order by created_at desc").await["unsubscribe"], Value::Null);
}

#[tokio::test]
async fn one_click_ends_a_kind_of_mail() {
    let t = boot().await; let b = board(&t, "main").await; let bob = join(&t, "bob@example.com", "member").await; let to = "bob@example.com";
    mention(&t, &b, &bob, "first").await;
    let m = one(&t, "select * from email_outbox order by created_at desc").await; let link = m["unsubscribe"].as_str().unwrap().to_string(); let token = link.rsplit('/').next().unwrap().to_string();
    assert!(link.starts_with("http://localhost:3000/api/v1/public/unsubscribe/")); assert!(m["body_text"].as_str().unwrap().contains(&format!("/unsubscribe/{token}")));
    let (s, _, v) = raw(&t, Method::GET, &format!("/public/unsubscribe/{token}"), &[], Value::Null).await; assert_eq!((s, v["email"].as_str(), v["kind_label"].as_str()), (StatusCode::OK, Some("b…@example.com"), Some("Mentions")));
    let form = [("content-type", "application/x-www-form-urlencoded")];
    let mut broken = token.clone(); broken.replace_range(0..1, if token.starts_with('a') { "b" } else { "a" });
    assert_eq!(raw(&t, Method::POST, &format!("/public/unsubscribe/{broken}"), &form, Value::Null).await.0, StatusCode::NOT_FOUND);
    let (s, _, v) = raw(&t, Method::POST, &format!("/public/unsubscribe/{token}"), &form, Value::Null).await; assert_eq!((s, v["stopped"].as_str()), (StatusCode::OK, Some("kind")), "{v}");
    let n = mails(&t, to).await; mention(&t, &b, &bob, "second").await; assert_eq!(mails(&t, to).await, n);
    assert_eq!(bob.get("/notifications").await["data"].as_array().unwrap().len(), 2); // still in the inbox
}

#[tokio::test]
async fn repeats_fold_into_one_line() {
    let t = boot().await; let b = board(&t, "main").await; let bob = join(&t, "bob@example.com", "member").await;
    auto(&t, &b, json!({"type": "column_changed", "column": "points"}), json!([{"type": "notify", "to": [bob.user], "message": "{item.name} is at {column.points}"}])).await;
    let i = item(&t, &b, json!({"name": "A"})).await; for n in 1..=5 { set(&t, i, json!({"points": n})).await; run(&t).await; }
    let n = bob.get("/notifications").await["data"].clone(); assert_eq!((n.as_array().unwrap().len(), n[0]["count"].as_i64(), n[0]["title"].as_str()), (1, Some(5), Some("A is at 5")), "{n}");
    assert_eq!(n[0]["earlier"].as_array().unwrap().len(), 4);
    let why = bob.get(&format!("/notifications/{}/why", n[0]["id"].as_str().unwrap())).await; assert!(why["text"].as_str().unwrap().contains("automation"), "{why}");
    bob.post("/notifications/read", json!({"all": true})).await;
    set(&t, i, json!({"points": 9})).await; run(&t).await; assert_eq!(bob.get("/notifications").await["data"].as_array().unwrap().len(), 2);
}
