//! Boards, columns and items through the HTTP API.
mod common;
use axum::http::{Method, StatusCode};
use common::{T, boot, enc};
use common::Leaks as _;
use serde_json::{Value, json};

async fn status(t: &T, m: Method, p: &str, b: Value) -> (u16, Value) { let (s, v) = t.req(m, p, b).await; (s.as_u16(), v) }
async fn board(t: &T) -> (String, Value) { let b = t.post("/boards", json!({"name": "Work", "key_prefix": "W"})).await; let id = b["id"].as_str().unwrap().to_string(); let f = t.get(&format!("/boards/{id}")).await; (id, f) }
async fn col(t: &T, b: &str, body: Value) -> Value { t.post(&format!("/boards/{b}/columns"), body).await }
async fn item(t: &T, b: &str, name: &str, cells: Value) -> Value { t.post(&format!("/boards/{b}/items"), json!({"name": name, "cells": cells})).await }
async fn query(t: &T, b: &str, q: Value) -> Value { t.post(&format!("/boards/{b}/items/query"), q).await }
fn s(v: &Value) -> &str { v.as_str().unwrap() }

/// Joins the first org with a role, as an accepted invitation would.
async fn join(t: &T, email: &str, role: &str) -> T {
    let mut u = t.fork(); u.signup(email, "Other").await; let mut c = keystead_server::ctx::Tx::all_orgs(&t.app.pool).await.unwrap(); let (org, id) = (uuid::Uuid::parse_str(&t.org).unwrap(), uuid::Uuid::parse_str(&u.user).unwrap());
    sqlx::query("insert into memberships (org_id, user_id, role) values ($1,$2,$3)").bind(org).bind(id).bind(role).execute(&mut *c).await.unwrap();
    sqlx::query("update sessions set org_id = $1 where user_id = $2").bind(org).bind(id).execute(&mut *c).await.unwrap(); c.commit().await.unwrap(); u.org = t.org.clone(); u
}

#[tokio::test]
async fn a_new_board_is_ready_to_use() {
    let t = boot().await; let (id, f) = board(&t).await;
    assert_eq!(f["access"], "owner"); assert_eq!(f["groups"].as_array().unwrap().len(), 1); assert_eq!(f["can"]["structure"], true);
    assert!(f["columns"].as_array().unwrap().iter().any(|c| c["key"] == "status" && c["scope"] == "item")); assert_eq!(f["views"][0]["type"], "table"); assert_eq!(f["members"][0]["access"], "owner");
    let i = item(&t, &id, "First", json!({"status": "Working on it"})).await;
    assert_eq!(i["key"], "W-1"); assert_eq!(i["cells"]["status"], "working_on_it"); assert_eq!(i["group_id"], f["groups"][0]["id"]);
    assert_eq!(item(&t, &id, "Second", json!({})).await["key"], "W-2");
    let l = t.get("/boards").await; assert_eq!(l["data"].as_array().unwrap().iter().find(|b| b["id"] == id.as_str()).unwrap()["item_count"], 2);
}
#[tokio::test]
async fn blank_template_has_only_a_table_and_accepts_an_import() {
    let t = boot().await; let b = t.post("/boards", json!({"name": "In", "template": "blank"})).await; let id = s(&b["id"]);
    let f = t.get(&format!("/boards/{id}")).await; for k in ["groups", "columns"] { assert_eq!(f[k], json!([]), "{k}"); } assert_eq!((f["views"].as_array().unwrap().len(), &f["views"][0]["type"]), (1, &json!("table")));
    let g = t.post(&format!("/boards/{id}/groups"), json!({"name": "G", "color": "#30a46c"})).await; assert_eq!(g["name"], "G");
    for scope in ["item", "subitem"] { let c = col(&t, id, json!({"name": "Size", "type": "number", "scope": scope})).await; assert_eq!(c["key"], "size"); }
    let i = item(&t, id, "a", json!({"Size": 5})).await; assert_eq!(i["cells"]["size"], 5);
}
#[tokio::test]
async fn cells_are_checked_and_versions_guard_edits() {
    let t = boot().await; let (b, _) = board(&t).await; col(&t, &b, json!({"name": "Points", "type": "number"})).await; col(&t, &b, json!({"name": "Site", "type": "link"})).await;
    let i = item(&t, &b, "x", json!({"points": "3.5", "due_date": "2026-03-01"})).await; assert_eq!(i["cells"]["points"], 3.5); assert_eq!(i["cells"]["due_date"], json!({"date": "2026-03-01"}));
    let p = format!("/items/{}", s(&i["id"]));
    for (c, f) in [(json!({"nope": 1}), "nope"), (json!({"points": "abc"}), "points"), (json!({"status": "nope"}), "status"), (json!({"site": "javascript:alert(1)"}), "site"), (json!({"owner": [{"id": "00000000-0000-0000-0000-000000000001", "kind": "user"}]}), "owner"), (json!({"due_date": "2026-02-31"}), "due_date")] {
        let (st, v) = status(&t, Method::PATCH, &p, json!({"cells": c})).await; assert_eq!((st, &v["error"]["field"]), (422, &json!(f)), "{c}");
    }
    let j = t.patch(&p, json!({"name": "y", "version": i["version"], "cells": {"points": null}})).await; assert_eq!(j["name"], "y"); assert!(j["cells"].get("points").is_none()); assert_eq!(j["version"], i["version"].as_i64().unwrap() + 1);
    assert_eq!(status(&t, Method::PATCH, &p, json!({"name": "z", "version": i["version"]})).await.0, 409);
    let same = t.patch(&p, json!({"name": "y"})).await; assert_eq!(same["version"], j["version"], "no change, no new version");
}
#[tokio::test]
async fn events_carry_what_automations_need() {
    let t = boot().await; let (b, f) = board(&t).await; let i = item(&t, &b, "x", json!({"status": "to_do"})).await; let id = s(&i["id"]);
    let g = t.post(&format!("/boards/{b}/groups"), json!({"name": "Later"})).await;
    t.patch(&format!("/items/{id}"), json!({"cells": {"status": "done"}, "group_id": g["id"]})).await;
    let mut c = keystead_server::ctx::Tx::all_orgs(&t.app.pool).await.unwrap();
    let e: Vec<(String, String, Value)> = sqlx::query_as("select verb, title, data from events where object_type = 'item' order by id").fetch_all(&mut *c).await.unwrap();
    assert_eq!(e.len(), 2); assert_eq!((e[0].0.as_str(), e[1].0.as_str(), e[1].1.as_str()), ("created", "updated", "x"));
    assert_eq!(e[1].2["changes"]["cells.status"], json!({"from": "to_do", "to": "done"})); assert_eq!(e[1].2["changes"]["group_id"], json!({"from": f["groups"][0]["id"], "to": g["id"]})); assert_eq!(e[1].2["after"]["cells"]["status"], "done");
}
#[tokio::test]
async fn filters_sorts_and_pages() {
    let t = boot().await; let (b, _) = board(&t).await; col(&t, &b, json!({"name": "Points", "type": "number"})).await; col(&t, &b, json!({"name": "Double", "type": "formula", "settings": {"expression": "{Points} * 2"}})).await;
    for n in 1..=5 { item(&t, &b, &format!("i{n}"), json!({"points": n, "status": if n % 2 == 0 { "done" } else { "to_do" }, "owner": if n == 1 { json!([{"id": t.user, "kind": "user"}]) } else { Value::Null }})).await; }
    let names = |v: &Value| v["data"].as_array().unwrap().iter().map(|i| s(&i["name"]).to_string()).collect::<Vec<_>>();
    let r = query(&t, &b, json!({"filter": {"field": "status", "op": "eq", "value": "done"}, "sort": [{"field": "points", "desc": true}]})).await; assert_eq!(names(&r), ["i4", "i2"]); assert_eq!(r["total"], 2);
    let r = query(&t, &b, json!({"filter": {"field": "double", "op": "gte", "value": 6}, "sort": [{"field": "double", "desc": true}], "limit": 2, "offset": 1})).await; assert_eq!(names(&r), ["i4", "i3"]); assert_eq!(r["total"], 3); assert_eq!(r["data"][0]["computed"]["double"], 8);
    let r = query(&t, &b, json!({"filter": {"field": "owner", "op": "contains", "value": "me"}})).await; assert_eq!(names(&r), ["i1"]);
    assert_eq!(names(&query(&t, &b, json!({"q": "w-3"})).await), ["i3"]); assert_eq!(names(&query(&t, &b, json!({"sort": [{"field": "status"}, {"field": "name", "desc": true}]})).await), ["i5", "i3", "i1", "i4", "i2"]);
    assert_eq!(query(&t, &b, json!({"limit": 2})).await["total"], 5);
    assert_eq!(status(&t, Method::POST, &format!("/boards/{b}/items/query"), json!({"filter": {"field": "x' or 1=1", "op": "eq", "value": 1}})).await.0, 400);
    let sum = t.get(&format!("/boards/{b}/summary?group_by=status&filter={}", enc(json!({"field": "points", "op": "gt", "value": 1})))).await;
    assert_eq!(sum["total"]["columns"]["points"]["sum"], 14); let d = sum["groups"].as_array().unwrap().iter().find(|g| g["key"] == "done").unwrap(); assert_eq!(d["columns"]["points"]["sum"], 6); assert_eq!(d["columns"]["double"]["sum"], 12);
}
#[tokio::test]
async fn subitems_roll_up_and_follow_their_parent() {
    let t = boot().await; let (b, _) = board(&t).await; col(&t, &b, json!({"name": "Cost", "type": "number", "scope": "subitem"})).await; col(&t, &b, json!({"name": "Total", "type": "rollup", "settings": {"source_column": "cost", "agg": "sum"}})).await;
    let p = item(&t, &b, "p", json!({})).await; let pid = s(&p["id"]);
    let mut k = vec![]; for n in [2.5, 4.0] { k.push(t.post(&format!("/boards/{b}/items"), json!({"name": "k", "parent_id": pid, "cells": {"cost": n}})).await); }
    let g = t.get(&format!("/items/{pid}")).await; assert_eq!(g["computed"]["total"], 6.5); assert_eq!(g["subitem_count"], 2);
    assert_eq!(query(&t, &b, json!({})).await["data"].as_array().unwrap().len(), 1); assert_eq!(query(&t, &b, json!({"include_subitems": true})).await["data"].as_array().unwrap().len(), 3);
    let g2 = t.post(&format!("/boards/{b}/groups"), json!({"name": "G2"})).await; t.patch(&format!("/items/{pid}"), json!({"group_id": g2["id"]})).await;
    let kid = format!("/items/{}", s(&k[0]["id"])); assert_eq!(t.get(&kid).await["group_id"], g2["id"]);
    assert_eq!(status(&t, Method::PATCH, &format!("/items/{pid}"), json!({"parent_id": k[0]["id"]})).await.0, 422, "no loops");
    t.del(&format!("/items/{pid}")).await; assert_eq!(status(&t, Method::GET, &kid, Value::Null).await.0, 404);
    t.post(&format!("/items/{pid}/restore"), json!({})).await; assert_eq!(t.get(&kid).await["name"], "k");
}
#[tokio::test]
async fn two_way_links_mirrors_and_labels() {
    let t = boot().await; let (a, _) = board(&t).await; let o = t.post("/boards", json!({"name": "Clients"})).await; let o = s(&o["id"]); col(&t, o, json!({"name": "Budget", "type": "number"})).await;
    let r = col(&t, &a, json!({"name": "Client", "type": "relation", "settings": {"board_ids": [o], "two_way": true}})).await; assert!(r["settings"]["two_way_column_id"].is_string());
    col(&t, &a, json!({"name": "Client budget", "type": "mirror", "settings": {"relation_column": "client", "source_column": "budget", "agg": "sum"}})).await;
    let c = item(&t, o, "Acme", json!({"budget": 900})).await; let i = item(&t, &a, "Site", json!({"client": [c["id"]]})).await;
    assert_eq!(i["computed"]["client_budget"], 900); assert_eq!(i["labels"][s(&c["id"])], "Acme");
    let cp = format!("/items/{}", s(&c["id"])); let back = t.get(&cp).await; assert_eq!(back["cells"]["work"], json!([i["id"]]));
    t.patch(&cp, json!({"cells": {"work": null}})).await; assert!(t.get(&format!("/items/{}", s(&i["id"]))).await["cells"].get("client").is_none());
    t.patch(&cp, json!({"cells": {"work": [i["id"]]}})).await; let l = t.get(&format!("{cp}/links")).await; assert!(l["data"].as_array().unwrap().iter().any(|x| x["title"] == "Site"));
    let other = item(&t, &a, "n", json!({})).await; assert_eq!(status(&t, Method::PATCH, &format!("/items/{}", s(&i["id"])), json!({"cells": {"client": [other["id"]]}})).await.0, 422, "wrong board");
}
#[tokio::test]
async fn changing_a_column_converts_its_values() {
    let t = boot().await; let (b, _) = board(&t).await; let c = col(&t, &b, json!({"name": "Size", "type": "text"})).await; let cp = format!("/columns/{}", s(&c["id"]));
    col(&t, &b, json!({"name": "Twice", "type": "formula", "settings": {"expression": "{Size} * 2"}})).await;
    let a = item(&t, &b, "a", json!({"size": "12"})).await; let z = item(&t, &b, "z", json!({"size": "big"})).await; let get = |i: &Value| { let p = format!("/items/{}", s(&i["id"])); let t = &t; async move { t.get(&p).await } };
    let n = t.patch(&cp, json!({"type": "number", "name": "Width"})).await; assert_eq!(n["type"], "number"); let a2 = get(&a).await; assert_eq!(a2["cells"]["size"], 12); assert_eq!(a2["computed"]["twice"], 24, "formula follows the rename"); assert!(get(&z).await["cells"].get("size").is_none());
    let d = t.patch(&cp, json!({"type": "dropdown"})).await; assert_eq!(d["settings"]["options"][0]["label"], "12"); assert!(!get(&a).await["cells"]["size"].is_null());
    t.patch(&cp, json!({"settings": {"options": [{"label": "Other"}]}})).await; assert!(get(&a).await["cells"].get("size").is_none(), "removed options leave the items");
    assert_eq!(status(&t, Method::POST, &format!("/boards/{b}/columns"), json!({"name": "Bad", "type": "formula", "settings": {"expression": "{Nope} + 1"}})).await.0, 422);
    let f = t.get(&format!("/boards/{b}")).await; let tw = f["columns"].as_array().unwrap().iter().find(|c| c["key"] == "twice").unwrap().clone(); assert_eq!(status(&t, Method::PATCH, &format!("/columns/{}", s(&tw["id"])), json!({"settings": {"expression": "{Twice}"}})).await.0, 422, "self reference");
    item(&t, &b, "v", json!({"size": "Other"})).await; t.del(&cp).await; assert!(!t.get(&format!("/boards/{b}")).await["columns"].as_array().unwrap().iter().any(|c| c["key"] == "size")); t.post(&format!("{cp}/restore"), json!({})).await;
    let r = query(&t, &b, json!({"q": "v"})).await; assert!(!r["data"][0]["cells"]["size"].is_null(), "restored with values");
    let dup = t.post(&format!("{cp}/duplicate"), json!({})).await; assert_eq!(query(&t, &b, json!({"q": "v"})).await["data"][0]["cells"][s(&dup["key"])], r["data"][0]["cells"]["size"]);
}
#[tokio::test]
async fn required_unique_locked_and_votes() {
    let t = boot().await; let (b, _) = board(&t).await; col(&t, &b, json!({"name": "Code", "type": "text", "uniq": true, "required": true})).await; col(&t, &b, json!({"name": "Rate", "type": "number", "locked": true})).await; col(&t, &b, json!({"name": "Like", "type": "vote"})).await; col(&t, &b, json!({"name": "Labels", "type": "tags"})).await;
    let i = item(&t, &b, "quick add works", json!({})).await; let p = format!("/items/{}", s(&i["id"]));
    assert_eq!(status(&t, Method::PATCH, &p, json!({"cells": {"status": "done"}})).await.1["error"]["field"], "code"); t.patch(&p, json!({"cells": {"code": "A", "status": "done"}})).await; assert_eq!(status(&t, Method::PATCH, &p, json!({"cells": {"code": null}})).await.0, 422);
    assert_eq!(status(&t, Method::POST, &format!("/boards/{b}/items"), json!({"name": "2", "cells": {"code": "A"}})).await.0, 422);
    let m = join(&t, "m@example.com", "member").await; assert_eq!(status(&m, Method::PATCH, &p, json!({"cells": {"rate": 4}})).await.0, 403);
    let v = m.patch(&p, json!({"cells": {"like": true, "labels": ["urgent", "New one"]}})).await; assert_eq!(v["cells"]["like"], json!([m.user])); assert_eq!(v["cells"]["labels"].as_array().unwrap().len(), 2);
    assert_eq!(status(&t, Method::PATCH, &p, json!({"cells": {"like": []}})).await.0, 403, "can't remove someone's vote");
}
#[tokio::test]
async fn restricted_columns_never_leak() {
    let t = boot().await; let (b, _) = board(&t).await; let c = col(&t, &b, json!({"name": "Salary", "type": "number", "view_restricted_to": [t.user]})).await; col(&t, &b, json!({"name": "Secret note", "type": "text", "view_restricted_to": [t.user]})).await; col(&t, &b, json!({"name": "Raise", "type": "formula", "settings": {"expression": "{Salary} * 2"}})).await;
    let i = item(&t, &b, "Kim", json!({"salary": 98765, "secret_note": "zebra"})).await; let p = format!("/items/{}", s(&i["id"])); assert_eq!(i["cells"]["salary"], 98765); t.patch(&p, json!({"cells": {"salary": 98766}})).await;
    let m = join(&t, "m@example.com", "member").await;
    for path in [format!("/boards/{b}"), p.clone(), format!("/boards/{b}/summary"), "/search?q=zebra".into(), format!("/boards/{b}/export?format=json")] { let v = m.get(&path).await.to_string(); assert!(!v.leaks("9876") && !v.contains("zebra") && !v.contains("alary\""), "{path}: {v}"); assert!(!v.leaks("19753"), "{path} leaks through a formula"); }
    assert!(!query(&m, &b, json!({})).await.to_string().leaks("9876")); for q in [json!({"filter": {"field": "salary", "op": "gt", "value": 1}}), json!({"sort": [{"field": "salary"}]})] { assert_eq!(status(&m, Method::POST, &format!("/boards/{b}/items/query"), q).await.0, 400); }
    assert_eq!(status(&m, Method::PATCH, &p, json!({"cells": {"salary": 1}})).await.0, 422); assert_eq!(status(&m, Method::PATCH, &format!("/columns/{}", s(&c["id"])), json!({"view_restricted_to": []})).await.0, 404);
    let mut x = keystead_server::ctx::Tx::all_orgs(&t.app.pool).await.unwrap(); let e: Vec<Value> = sqlx::query_scalar("select data from events").fetch_all(&mut *x).await.unwrap(); let e = json!(e).to_string(); assert!(!e.leaks("9876") && !e.contains("zebra")); assert!(e.contains("\"cells.salary\":{\"restricted\":true}"));
}
#[tokio::test]
async fn permissions_by_role_and_mode() {
    let t = boot().await; let (b, f) = board(&t).await; let i = item(&t, &b, "x", json!({})).await; let p = format!("/items/{}", s(&i["id"])); let bp = format!("/boards/{b}");
    let m = join(&t, "m@example.com", "member").await; let g = join(&t, "g@example.com", "guest").await; let v = join(&t, "v@example.com", "viewer").await;
    assert_eq!(m.get(&bp).await["access"], "editor"); assert_eq!(status(&g, Method::GET, &bp, Value::Null).await.0, 404); assert_eq!(status(&g, Method::GET, &p, Value::Null).await.0, 404);
    assert_eq!(status(&v, Method::PATCH, &p, json!({"name": "n"})).await.0, 403); assert_eq!(status(&v, Method::POST, "/boards", json!({"name": "n"})).await.0, 403);
    t.put(&format!("{bp}/members"), json!([{"user_id": g.user, "access": "editor"}])).await; assert_eq!(g.get(&p).await["name"], "x"); assert_eq!(status(&m, Method::PUT, &format!("{bp}/members"), json!([])).await.0, 403);
    t.patch(&bp, json!({"permissions": "content"})).await; assert_eq!(status(&m, Method::POST, &format!("{bp}/groups"), json!({"name": "n"})).await.0, 403); m.patch(&p, json!({"name": "renamed"})).await;
    t.patch(&bp, json!({"permissions": "assigned"})).await; assert_eq!(status(&m, Method::PATCH, &p, json!({"name": "no"})).await.0, 403); assert_eq!(status(&m, Method::POST, "/items/batch", json!({"ids": [i["id"]], "action": "delete"})).await.0, 403);
    t.patch(&p, json!({"cells": {"owner": [{"id": m.user, "kind": "user"}]}})).await; m.patch(&p, json!({"name": "mine"})).await;
    t.patch(&bp, json!({"permissions": "view"})).await; assert_eq!(m.get(&bp).await["access"], "viewer"); assert_eq!(status(&m, Method::PATCH, &p, json!({"name": "no"})).await.0, 403);
    t.patch(&bp, json!({"permissions": "edit", "visibility": "private"})).await; assert_eq!(status(&m, Method::GET, &bp, Value::Null).await.0, 404); assert_eq!(m.get("/boards").await["total"], 0);
    let mut out = t.fork(); out.signup("other@example.com", "Rival").await; assert_eq!(status(&out, Method::GET, &p, Value::Null).await.0, 404); assert_eq!(status(&out, Method::PATCH, &format!("/groups/{}", s(&f["groups"][0]["id"])), json!({"name": "h"})).await.0, 404);
}
#[tokio::test]
async fn views_are_shared_or_personal() {
    let t = boot().await; let (b, _) = board(&t).await; let m = join(&t, "m@example.com", "member").await; let path = format!("/boards/{b}/views"); let has = |v: Value, n: &str| v["views"].as_array().unwrap().iter().any(|x| x["name"] == n);
    let p = m.post(&path, json!({"name": "Mine", "type": "calendar", "personal": true})).await; assert!(has(m.get(&format!("/boards/{b}")).await, "Mine")); assert!(!has(t.get(&format!("/boards/{b}")).await, "Mine")); assert_eq!(status(&t, Method::DELETE, &format!("/views/{}", s(&p["id"])), Value::Null).await.0, 404);
    let l = t.post(&path, json!({"name": "Fixed", "type": "chart", "locked": true, "is_default": true})).await; assert_eq!(status(&m, Method::PATCH, &format!("/views/{}", s(&l["id"])), json!({"name": "x"})).await.0, 403);
    let f = t.get(&format!("/boards/{b}")).await; assert_eq!(f["views"].as_array().unwrap().iter().filter(|v| v["is_default"] == true).count(), 1);
    assert_eq!(status(&t, Method::POST, &path, json!({"name": "x", "type": "nope"})).await.0, 422); assert_eq!(status(&t, Method::POST, &path, json!({"name": "x", "type": "table", "settings": {"filter": {"field": "a", "op": "zap"}}})).await.0, 422);
}
#[tokio::test]
async fn bulk_move_duplicate_archive_and_reorder() {
    let t = boot().await; let (b, f) = board(&t).await; let g2 = t.post(&format!("/boards/{b}/groups"), json!({"name": "G2"})).await; let mut ids = vec![]; for n in ["a", "b", "c"] { ids.push(item(&t, &b, n, json!({"status": "done"})).await["id"].clone()); }
    let batch = |action: &str, ids: Value, patch: Value| { let t = &t; let b = json!({"ids": ids, "action": action, "patch": patch}); async move { t.post("/items/batch", b).await } };
    let r = batch("update", json!(ids), json!({"cells": {"status": "stuck"}})).await; assert!(r["data"].as_array().unwrap().iter().all(|i| i["cells"]["status"] == "stuck"));
    let r = batch("move", json!([ids[0]]), json!({"group_id": g2["id"]})).await; assert_eq!(r["data"][0]["group_id"], g2["id"]);
    let r = batch("duplicate", json!([ids[1]]), Value::Null).await; assert_eq!(r["data"][0]["name"], "b (copy)"); assert_ne!(r["data"][0]["id"], ids[1]);
    batch("archive", json!([ids[2]]), Value::Null).await; assert_eq!(query(&t, &b, json!({})).await["total"], 3); assert_eq!(query(&t, &b, json!({"archived": true})).await["total"], 1); batch("restore", json!([ids[2]]), Value::Null).await; assert_eq!(query(&t, &b, json!({})).await["total"], 4);
    assert_eq!(status(&t, Method::POST, "/items/batch", json!({"ids": [ids[0], "00000000-0000-0000-0000-000000000001"], "action": "delete"})).await.0, 404); assert_eq!(query(&t, &b, json!({})).await["total"], 4, "all or nothing");
    t.post(&format!("/boards/{b}/reorder"), json!({"items": [{"id": ids[2], "group_id": f["groups"][0]["id"], "position": 0.5}, {"id": ids[1], "group_id": g2["id"], "position": 9}]})).await;
    let r = query(&t, &b, json!({})).await; let n: Vec<&str> = r["data"].as_array().unwrap().iter().map(|i| s(&i["name"])).collect(); assert_eq!(n, ["c", "b (copy)", "a", "b"]);
    // Another board with its own option ids: labels decide.
    let o = t.post("/boards", json!({"name": "Else", "key_prefix": "E", "template": "blank"})).await; let o = s(&o["id"]); t.post(&format!("/boards/{o}/groups"), json!({"name": "In"})).await; col(&t, o, json!({"name": "Status", "type": "status", "settings": {"options": [{"id": "zz", "label": "Stuck", "color": "#e5484d"}]}})).await;
    let mv = t.post(&format!("/items/{}/move", s(&ids[0])), json!({"board_id": o})).await; assert_eq!((mv["board_id"].as_str(), mv["key"].as_str(), mv["cells"]["status"].as_str()), (Some(o), Some("E-1"), Some("zz")));
}
#[tokio::test]
async fn groups_boards_and_their_trash() {
    let t = boot().await; let (b, f) = board(&t).await; let g1 = s(&f["groups"][0]["id"]).to_string(); assert_eq!(status(&t, Method::DELETE, &format!("/groups/{g1}"), Value::Null).await.0, 409);
    let i = item(&t, &b, "x", json!({"status": "done"})).await; let g2 = t.post(&format!("/groups/{g1}/duplicate"), json!({})).await; assert_eq!(query(&t, &b, json!({"group_id": g2["id"]})).await["data"][0]["name"], "x");
    t.del(&format!("/groups/{g1}")).await; assert_eq!(query(&t, &b, json!({})).await["total"], 1); let tr = t.get("/trash").await; let kinds: Vec<&str> = tr["data"].as_array().unwrap().iter().map(|x| s(&x["type"])).collect(); assert_eq!(kinds, ["groups"], "its items come back with it");
    t.post(&format!("/groups/{g1}/restore"), json!({})).await; assert_eq!(query(&t, &b, json!({})).await["total"], 2);
    t.patch(&format!("/groups/{g1}"), json!({"archived": true})).await; assert_eq!(query(&t, &b, json!({})).await["total"], 1); t.patch(&format!("/groups/{g1}"), json!({"archived": false})).await; assert_eq!(query(&t, &b, json!({})).await["total"], 2);
    t.del(&format!("/items/{}", s(&i["id"]))).await; assert_eq!(t.get("/trash").await["data"][0]["type"], "items");
    t.post(&format!("/boards/{b}/archive"), json!({})).await; assert_eq!(t.get("/boards").await["total"], 0); assert_eq!(t.get("/boards?archived=true").await["total"], 1); assert_eq!(status(&t, Method::POST, &format!("/boards/{b}/items"), json!({"name": "n"})).await.0, 409); t.post(&format!("/boards/{b}/unarchive"), json!({})).await;
    t.del(&format!("/boards/{b}")).await; assert_eq!(status(&t, Method::GET, &format!("/boards/{b}"), Value::Null).await.0, 404); t.post(&format!("/boards/{b}/restore"), json!({})).await; t.get(&format!("/boards/{b}")).await;
}
#[tokio::test]
async fn every_template_builds_a_working_board() {
    let t = boot().await; let l = t.get("/board-templates").await; let l = l["data"].as_array().unwrap(); assert!(l.len() >= 15);
    for x in l { let b = t.post("/boards", json!({"name": x["name"], "template": x["key"]})).await; let id = s(&b["id"]); let f = t.get(&format!("/boards/{id}")).await; assert_eq!(f["columns"].as_array().unwrap().len(), x["preview"]["columns"].as_array().unwrap().len());
        let q = query(&t, id, json!({"include_subitems": true})).await; assert_eq!(q["data"].as_array().unwrap().len(), x["preview"]["items"].as_u64().unwrap() as usize, "{}", x["key"]); assert!(!q.to_string().contains("\"error\""), "{} has a failing formula: {q}", x["key"]); }
}
#[tokio::test]
async fn copies_and_saved_templates() {
    let t = boot().await; let b = t.post("/boards", json!({"name": "Plan", "template": "project_plan"})).await; let id = s(&b["id"]); let dep = |v: &Value| v["data"].as_array().unwrap().iter().find(|i| i["name"] == "Launch").unwrap()["cells"]["depends_on"].clone();
    let old = dep(&query(&t, id, json!({})).await); let c = t.post(&format!("/boards/{id}/duplicate"), json!({"with_items": true})).await; let q = query(&t, s(&c["id"]), json!({"include_subitems": true})).await; let new = dep(&q);
    assert_eq!(new.as_array().unwrap().len(), 2); assert_ne!(new[0]["id"], old[0]["id"]); assert!(q["data"].as_array().unwrap().iter().any(|i| i["id"] == new[0]["id"])); assert_eq!(item(&t, s(&c["id"]), "next", json!({})).await["key"], "PLAN-9");
    let s1 = t.post(&format!("/boards/{id}/save-as-template"), json!({"name": "Ours", "with_items": false})).await; let n = t.post("/boards", json!({"name": "From ours", "template": s1["id"]})).await; let f = t.get(&format!("/boards/{}", s(&n["id"]))).await; assert_eq!(f["groups"].as_array().unwrap().len(), 3); assert_eq!(query(&t, s(&n["id"]), json!({})).await["total"], 0);
}
#[tokio::test]
async fn column_types_are_described() { let t = boot().await; let v = t.get("/column-types").await; assert!(v.as_array().unwrap().len() >= 30); assert!(v[0]["default_settings"].is_object()); assert_eq!(status(&t, Method::GET, "/items/not-an-id", Value::Null).await.0, StatusCode::BAD_REQUEST.as_u16()); }
