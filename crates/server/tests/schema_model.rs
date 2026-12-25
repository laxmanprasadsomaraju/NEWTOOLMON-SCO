//! One data model, many tables: types and boards stay the same, values travel along links, and the whole of it is a document.
mod common;
#[path = "common/biz.rs"] mod biz;
use axum::http::Method;
use biz::{id, n};
use common::{T, boot};
use serde_json::{Value, json};

async fn make(t: &T, ty: Value) -> (Value, Value) { let o = t.post("/r/object_types", ty).await; let b = t.post(&format!("/object-types/{}/board", id(&o)), json!({})).await; (o, b) }
async fn col(t: &T, b: &Value, key: &str) -> Value { t.get(&format!("/boards/{}", id(b))).await["columns"].as_array().unwrap().iter().find(|c| c["key"] == key).cloned().unwrap_or_default() }
async fn prop(t: &T, o: &Value, key: &str) -> Value { t.get(&format!("/r/object_types/{}", id(o))).await["properties"].as_array().unwrap().iter().find(|c| c["key"] == key).cloned().unwrap_or_default() }
async fn add(t: &T, b: &Value, name: &str, cells: Value) -> Value { t.post(&format!("/boards/{}/items", id(b)), json!({"name": name, "cells": cells})).await }
async fn one(t: &T, i: &Value) -> Value { let v = t.get(&format!("/items/{}", id(i))).await; if v["item"].is_object() { v["item"].clone() } else { v } }

#[tokio::test(flavor = "multi_thread")]
async fn a_column_and_its_property_are_one_thing() {
    let t = boot().await;
    let (car, a) = make(&t, json!({"key": "car", "name": "Car", "properties": [{"key": "plate", "name": "Plate", "type": "text"}, {"key": "state", "name": "State", "type": "enum", "of": ["In use", "Sold"]}, {"key": "km", "name": "Km", "type": "text"}, {"key": "twice", "name": "Twice", "type": "formula", "expression": "{Km} & \"!\""}]})).await;
    let b = t.post(&format!("/object-types/{}/board", id(&car)), json!({"name": "Other cars"})).await;
    let (x, y) = (add(&t, &a, "A", json!({"state": "in_use", "km": "120"})).await, add(&t, &b, "B", json!({"state": "sold", "km": "many"})).await);
    // From a table: a new column, a new name, new choices.
    let c = t.post(&format!("/boards/{}/columns", id(&a)), json!({"name": "Seats", "type": "number", "settings": {"unit": "p", "min": 1}})).await;
    let p = prop(&t, &car, c["key"].as_str().unwrap()).await; assert_eq!((&p["type"], &p["unit"], &p["min"]), (&json!("num"), &json!("p"), &json!(1)));
    assert_eq!(col(&t, &b, "seats").await["settings"]["min"], 1);
    t.patch(&format!("/columns/{}", id(&col(&t, &a, "km").await)), json!({"name": "Mileage"})).await;
    assert_eq!(col(&t, &b, "km").await["name"], "Mileage"); assert_eq!(prop(&t, &car, "km").await["name"], "Mileage"); assert_eq!(prop(&t, &car, "twice").await["expression"], "{Mileage} & \"!\""); assert_eq!(col(&t, &b, "twice").await["settings"]["expression"], "{Mileage} & \"!\"");
    let mut opts = col(&t, &a, "state").await["settings"]["options"].as_array().unwrap().clone(); opts[1]["label"] = "Gone".into(); opts.push(json!({"label": "Stolen", "color": "#e5484d"}));
    t.patch(&format!("/columns/{}", id(&col(&t, &a, "state").await)), json!({"settings": {"options": opts}})).await;
    assert_eq!(prop(&t, &car, "state").await["of"], json!(["In use", "Gone", "Stolen"])); assert_eq!(col(&t, &b, "state").await["settings"]["options"].as_array().unwrap().len(), 3); assert_eq!(one(&t, &y).await["cells"]["state"], "sold", "a renamed choice keeps its id");
    // From the type: a new type converts what can be read as one, on every table; looks stay local.
    t.patch(&format!("/columns/{}", id(&col(&t, &a, "plate").await)), json!({"width": 300})).await;
    let mut props = t.get(&format!("/r/object_types/{}", id(&car))).await["properties"].as_array().unwrap().clone(); for p in &mut props { if p["key"] == "km" { *p = json!({"key": "km", "name": "Mileage", "type": "num"}); } else if p["key"] == "plate" { p["unique"] = true.into(); p["pattern"] = "[A-Z]{2} \\d+".into(); } }
    t.patch(&format!("/r/object_types/{}", id(&car)), json!({"properties": props})).await;
    assert_eq!(n(&one(&t, &x).await["cells"]["km"]), 120.0); assert_eq!(one(&t, &y).await["cells"]["km"], Value::Null); assert_eq!(col(&t, &a, "plate").await["width"], 300); assert_ne!(col(&t, &b, "plate").await["width"], 300);
    let last = t.get("/model/history?type=car&field=km&limit=1").await["data"][0].clone(); assert_eq!((&last["action"], n(&last["effect"]["converted"]), n(&last["effect"]["cleared"]), &last["by"]), (&json!("field_changed"), 1.0, 1.0, &json!("Owner")));
    // Unique across tables of one type, and shaped as asked.
    t.patch(&format!("/items/{}", id(&x)), json!({"cells": {"plate": "ZH 1"}})).await; t.fails(Method::PATCH, &format!("/items/{}", id(&y)), json!({"cells": {"plate": "ZH 1"}}), 422).await; t.fails(Method::PATCH, &format!("/items/{}", id(&y)), json!({"cells": {"plate": "nope"}}), 422).await;
    // Someone who may not edit the model can still add a column for themselves, but not change what is shared.
    let m = t.member("mia", "member", &[]).await; t.put(&format!("/boards/{}/members", id(&a)), json!([{"user_id": m.user, "access": "owner"}])).await;
    let (s, _) = m.req(Method::PATCH, &format!("/columns/{}", id(&col(&t, &a, "plate").await)), json!({"name": "Sign"})).await; 
    if m.req(Method::GET, "/me", Value::Null).await.1["permissions"]["ontology"] == "write" { assert!(s.is_success()); } else { assert_eq!(s, 403); let c = m.post(&format!("/boards/{}/columns", id(&a)), json!({"name": "Mine", "type": "text"})).await; assert!(prop(&t, &car, c["key"].as_str().unwrap()).await.is_null()); m.patch(&format!("/columns/{}", id(&col(&t, &a, "plate").await)), json!({"width": 200})).await;
        t.post("/model", json!({"changes": [{"op": "adopt_column", "column_id": c["id"]}]})).await; assert_eq!(col(&t, &b, "mine").await["type"], "text"); }
    // The first table of a type that says nothing yet defines it.
    let free = t.board("Tools", &[("price", "number", json!({"unit": "CHF"})), ("who", "people", json!({}))], &[]).await; let tool = t.post("/r/object_types", json!({"key": "tool", "name": "Tool"})).await;
    t.patch(&format!("/boards/{free}"), json!({"object_type_id": tool["id"]})).await; assert!(!prop(&t, &tool, "price").await.is_null() && !prop(&t, &tool, "who").await.is_null());
}

#[tokio::test(flavor = "multi_thread")]
async fn values_travel_along_links() {
    let t = boot().await; let acme = t.post("/r/companies", json!({"name": "Acme", "phone": "123", "owner_id": t.user})).await;
    let types = json!([{"key": "car", "name": "Car", "fields": [{"key": "plate", "name": "Plate", "type": "text"}, {"key": "client", "name": "Client", "type": "record", "of": "companies"}, {"key": "phone", "name": "Phone", "type": "lookup", "through": "client", "field": "phone"}, {"key": "cost", "name": "Cost", "type": "lookup", "through": "service.car", "field": "price", "agg": "sum", "filter": {"field": "state", "op": "ne", "value": "void"}}]},
        {"key": "service", "name": "Service", "fields": [{"key": "car", "name": "Car", "type": "object", "of": "car", "on_delete": "refuse"}, {"key": "price", "name": "Price", "type": "num"}, {"key": "state", "name": "State", "type": "enum", "of": ["Done", "Void"]}, {"key": "tel", "name": "Tel", "type": "lookup", "through": "car", "field": "phone"}, {"key": "vat", "name": "With tax", "type": "formula", "expression": "{Price} * 1.1"}]}]);
    t.post("/model", json!({"document": {"types": types}, "boards": false})).await; let ids = t.get("/r/object_types?sort=key").await["data"].clone();
    let cars = t.post(&format!("/object-types/{}/board", id(&ids[0])), json!({})).await; assert!(col(&t, &cars, "cost").await.is_null(), "waits for services"); let serv = t.post(&format!("/object-types/{}/board", id(&ids[1])), json!({})).await;
    assert!(!col(&t, &cars, "cost").await.is_null(), "the lookup joined once services had a table");
    let car = add(&t, &cars, "Van", json!({"client": [id(&acme)]})).await; let mut l = vec![]; for (p, s) in [(100, "done"), (50, "done"), (900, "void")] { l.push(add(&t, &serv, "S", json!({"car": [id(&car)], "price": p, "state": s})).await); }
    let cost = async |t: &T| { let q = t.post(&format!("/boards/{}/items/query", id(&cars)), json!({})).await; q["data"][0]["computed"]["cost"].clone() };
    assert_eq!(n(&cost(&t).await), 150.0); t.patch(&format!("/items/{}", id(&l[1])), json!({"cells": {"price": 70}})).await; assert_eq!(n(&cost(&t).await), 170.0);
    let s = t.post(&format!("/boards/{}/items/query", id(&serv)), json!({})).await; assert_eq!(s["data"][0]["computed"]["tel"][0]["text"], "123", "two links away");
    t.patch(&format!("/r/companies/{}", id(&acme)), json!({"phone": "456"})).await; assert_eq!(t.post(&format!("/boards/{}/items/query", id(&serv)), json!({})).await["data"][0]["computed"]["tel"][0]["text"], "456");
    // From a business record back to what links to it, and across to another record.
    let f = |k: &str, s: Value| json!({"resource": "companies", "key": k, "name": k, "type": "lookup", "settings": s});
    t.post("/r/custom_fields", f("cars", json!({"through": "car.client", "field": "name", "agg": "count"}))).await; t.post("/r/custom_fields", f("spent", json!({"through": "car.client", "field": "cost", "agg": "sum"}))).await; t.post("/r/custom_fields", f("boss", json!({"through": "owner_id", "field": "name"}))).await;
    let c = t.get(&format!("/r/companies/{}", id(&acme))).await["custom"].clone(); assert_eq!((n(&c["cars"]), n(&c["spent"]), &c["boss"][0]["text"]), (1.0, 170.0, &json!("Owner")));
    t.patch(&format!("/r/companies/{}", id(&acme)), json!({"custom": c, "name": "Acme 2"})).await; t.post("/r/companies", json!({"name": "Zed"})).await;
    let v = t.get(&format!("/r/companies?sort=-custom.spent&filter={}", common::enc(json!({"field": "custom.spent", "op": "gt", "value": 10})))).await; assert_eq!((n(&v["total"]), &v["data"][0]["name"]), (1.0, &json!("Acme 2")));
    let v = t.post("/query", json!({"source": "companies", "measure": {"agg": "sum", "field": "custom.spent"}})).await; assert_eq!(n(&v["rows"][0]["value"]), 170.0);
    // Computed columns in questions: totals, groups, filters.
    let q = async |b: &Value, m: Value| { let mut m = m; m["source"] = format!("board:{}", id(b)).into(); t.post("/query", m).await["rows"].clone() };
    assert_eq!(n(&q(&cars, json!({"measure": {"agg": "sum", "field": "cost"}})).await[0]["value"]), 170.0); assert!((n(&q(&serv, json!({"measure": {"agg": "sum", "field": "vat"}, "filter": {"field": "vat", "op": "lt", "value": 500}})).await[0]["value"]) - 187.0).abs() < 0.01);
    assert_eq!(q(&serv, json!({"measure": {"agg": "count"}, "group_by": [{"field": "tel"}]})).await, json!([{"tel": "456", "value": 3}]));
    // What the reader may not open isn't there.
    let m = t.member("mia", "member", &[]).await; t.sql(&format!("update boards set visibility = 'private' where id = '{}'", id(&serv))).await; assert!(cost(&m).await.is_null() || n(&cost(&m).await) == 0.0); 
    // Loops, dead ends and long ways are refused.
    let step = |f: Value, ty: &str| json!({"changes": [{"op": "set_field", "type": ty, "field": f}]});
    let e = t.fails(Method::POST, "/model", step(json!({"key": "loop", "name": "Loop", "type": "lookup", "through": "service.car", "field": "back"}), "car"), 422).await; assert!(e.to_string().contains("back"), "{e}");
    let both = json!({"changes": [step(json!({"key": "aa", "name": "Aa", "type": "lookup", "through": "service.car", "field": "bb"}), "car")["changes"][0], step(json!({"key": "bb", "name": "Bb", "type": "lookup", "through": "car", "field": "aa"}), "service")["changes"][0]]}); t.fails(Method::POST, "/model", both, 422).await;
    // Links and deletion.
    t.fails(Method::DELETE, &format!("/items/{}", id(&car)), Value::Null, 409).await; t.post("/model", step(json!({"key": "car", "on_delete": "clear"}), "service")).await;
    t.del(&format!("/items/{}", id(&car))).await; let left = one(&t, &l[0]).await["cells"]["car"].clone(); assert!(left.is_null() || left == json!([]), "{left}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_model_is_a_document() {
    let t = boot().await; let list = t.get("/model/templates").await; assert!(list["data"].as_array().unwrap().len() >= 12); assert_eq!(t.get("/model/templates?q=garage%20fleet").await["data"][0]["key"], "vehicles");
    // Looking first changes nothing.
    let p = t.post("/model/preview", json!({"template": "vehicles"})).await; assert!(p["changes"].as_array().unwrap().iter().any(|c| c["action"] == "type_added" && c["type_key"] == "vehicle")); assert_eq!((p["boards"].as_array().unwrap().len(), &p["waiting"]), (3, &json!([]))); assert_eq!(n(&t.get("/r/object_types").await["total"]), 0.0); assert_eq!(n(&t.get("/model/history").await["total"]), 0.0);
    // Every model we ship works, with every field in place, even all in one organisation.
    for m in list["data"].as_array().unwrap() { let r = t.post("/model", json!({"template": m["key"]})).await; assert_eq!(r["waiting"], json!([]), "{}", m["key"]); assert_eq!(r["boards"].as_array().unwrap().len(), m["types"].as_array().unwrap().len()); }
    let doc = t.get("/model").await; let again = t.post("/model/preview", json!({"document": doc})).await; assert_eq!(again["changes"], json!([]), "writing back what was read changes nothing");
    // Into an empty organisation it gives the same model.
    let mut o = t.fork(); o.signup("other@example.com", "Rival").await; let mut d = doc.clone(); d["name"] = "Copy".into(); let r = o.post("/model", json!({"document": d})).await; assert_eq!(r["waiting"], json!([])); let there = o.get("/model").await; assert_eq!(there["types"].as_array().unwrap().len(), doc["types"].as_array().unwrap().len()); let strip = |d: &Value, k: &str| d["types"].as_array().unwrap().iter().find(|t| t["key"] == k).unwrap()["fields"].clone(); assert_eq!(strip(&there, "vehicle"), strip(&doc, "vehicle"));
    // Part of it, and changes by step with what they cost.
    let only = o.get("/model?types=ticket").await; assert_eq!(only["types"].as_array().unwrap().len(), 1); assert_eq!(only["record_fields"][0]["key"], "open_tickets");
    let gone = |f: &str| json!({"changes": [{"op": "remove_field", "type": "vehicle_service", "field": f, "columns": true}]}); let e = o.fails(Method::POST, "/model/preview", gone("cost"), 422).await; assert!(e.to_string().contains("Service cost"), "a lookup elsewhere reads it: {e}"); o.post("/model/preview", gone("garage")).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn changes_say_what_they_cost() {
    let t = boot().await; let (_, b) = make(&t, json!({"key": "part", "name": "Part", "properties": [{"key": "size", "name": "Size", "type": "text"}, {"key": "dbl", "name": "Double", "type": "formula", "expression": "{Size} & {Size}"}]})).await; let c = col(&t, &b, "size").await;
    for (n, s) in [("A", json!("5")), ("B", json!("big")), ("C", Value::Null)] { add(&t, &b, n, json!({"size": s})).await; }
    let v = t.post(&format!("/columns/{}/preview", id(&c)), json!({"type": "number", "required": true})).await; assert_eq!((n(&v["effect"]["converted"]), n(&v["effect"]["cleared"]), n(&v["effect"]["blank"]), n(&v["filled"])), (1.0, 1.0, 2.0, 2.0), "{v}"); assert_eq!(v["used_by"], json!([{"kind": "formula", "name": "Double"}])); assert_eq!(col(&t, &b, "size").await["type"], "text");
    assert_eq!(n(&t.post(&format!("/columns/{}/preview", id(&c)), json!({"delete": true})).await["effect"]["cleared"]), 2.0);
    // Ranges and patterns hold for new values; old ones stay until edited.
    let v = t.post(&format!("/columns/{}/preview", id(&c)), json!({"settings": {"pattern": "\\d+"}})).await; assert_eq!(n(&v["effect"]["outside"]), 1.0);
    let v = t.post("/model/preview", json!({"changes": [{"op": "set_field", "type": "part", "field": {"key": "size", "type": "num"}}]})).await; assert_eq!((n(&v["changes"][0]["effect"]["converted"]), n(&v["changes"][0]["effect"]["cleared"])), (1.0, 1.0));
    // A formula stops its field from going; without it, the column goes to the trash with its values.
    let gone = |f: &str| json!({"changes": [{"op": "remove_field", "type": "part", "field": f, "columns": true}]}); t.post("/model", gone("dbl")).await; let r = t.post("/model", gone("size")).await; assert_eq!(n(&r["changes"][0]["effect"]["cleared"]), 2.0); assert!(col(&t, &b, "size").await.is_null());
    // The same field again brings the values back.
    t.post("/model", json!({"changes": [{"op": "set_field", "type": "part", "field": {"key": "size", "name": "Size", "type": "text"}}]})).await; assert!(!col(&t, &b, "size").await.is_null()); assert_eq!(n(&t.post(&format!("/columns/{}/preview", id(&c)), json!({"delete": true})).await["filled"]), 2.0);
    let v = t.member("vic", "viewer", &[]).await; v.fails(Method::POST, "/model", json!({"template": "vehicles"}), 403).await; v.fails(Method::POST, "/model/preview", json!({"template": "vehicles"}), 403).await;
    for bad in [json!({}), json!({"template": "nope"}), json!({"document": []}), json!({"document": {"types": [{"key": "x"}]}}), json!({"changes": [{"op": "dance"}]}), json!({"document": {"types": [{"key": "a", "name": "A", "parent": "b"}, {"key": "b", "name": "B", "parent": "a"}]}}), json!({"document": {"types": [{"key": "a", "name": "A", "fields": [{"key": "l", "name": "L", "type": "object", "of": "ghost"}]}]}})] { let (s, e) = t.req(Method::POST, "/model", bad.clone()).await; assert!(s.is_client_error(), "{bad} {e}"); }
}

/// Tables that belong together sit in one folder, which is their database: a ready-made model brings its own, a table added beside another joins it.
#[tokio::test(flavor = "multi_thread")]
async fn tables_of_one_database_stay_together() {
    let t = boot().await; let at = async |b: &str| t.get(&format!("/boards/{b}")).await["board"].clone();
    let p = t.post("/model/preview", json!({"template": "vehicles"})).await; assert!(!p["boards"].as_array().unwrap().is_empty()); assert_eq!(t.get("/r/folders").await["total"], 0, "looking makes nothing");
    let r = t.post("/model", json!({"template": "vehicles"})).await; let mut home = Value::Null;
    for b in r["boards"].as_array().unwrap() { let v = at(b["id"].as_str().unwrap()).await; assert!(v["folder_id"].is_string()); if home.is_null() { home = v["folder_id"].clone(); } assert_eq!(v["folder_id"], home); }
    let first = r["boards"][0]["id"].as_str().unwrap(); let more = t.post("/model", json!({"document": {"types": [{"key": "depot", "name": "Depot"}]}, "beside": first})).await; assert_eq!(at(more["boards"][0]["id"].as_str().unwrap()).await["folder_id"], home);
    // One on its own becomes the first of a database.
    let (_, solo) = make(&t, json!({"key": "tool", "name": "Tool", "plural": "Tools", "properties": [{"key": "note", "name": "Note", "type": "text"}]})).await; let more = t.post("/model", json!({"document": {"types": [{"key": "loan", "name": "Loan"}]}, "beside": id(&solo)})).await;
    let f = at(id(&solo)).await["folder_id"].clone(); assert!(f.is_string() && f != home); assert_eq!(at(more["boards"][0]["id"].as_str().unwrap()).await["folder_id"], f); assert_eq!(t.get(&format!("/r/folders/{}", f.as_str().unwrap())).await["name"], "Tools");
    // Same name, same database; a member who may not change the model makes nothing.
    let again = t.post("/model", json!({"document": {"types": [{"key": "shelf", "name": "Shelf"}]}, "folder": "tools"})).await; assert_eq!(at(again["boards"][0]["id"].as_str().unwrap()).await["folder_id"], f);
    t.member("mo", "viewer", &[]).await.fails(Method::POST, "/model", json!({"document": {"types": [{"key": "x", "name": "X"}]}, "beside": id(&solo)}), 403).await;
    // How a column adds up is each table's own affair.
    let c = col(&t, &solo, "note").await; t.patch(&format!("/columns/{}", id(&c)), json!({"settings": {"footer": "unique"}})).await; assert_eq!(col(&t, &solo, "note").await["settings"]["footer"], "unique");
    let ty = t.get("/r/object_types?sort=key").await["data"].as_array().unwrap().iter().find(|x| x["key"] == "tool").unwrap().clone(); assert!(!ty["properties"].to_string().contains("unique")); t.fails(Method::PATCH, &format!("/columns/{}", id(&c)), json!({"settings": {"footer": "magic"}}), 422).await;
}
