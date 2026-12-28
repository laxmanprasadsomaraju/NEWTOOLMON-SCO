//! The graph: what is connected to what, where each edge comes from, and that nothing hidden shows through.
mod common;
#[path = "common/biz.rs"] mod biz;
use axum::http::Method;
use biz::*;
use common::{T, boot};
use common::Leaks as _;
use serde_json::{Value, json};

fn ids(g: &Value) -> Vec<String> { g["nodes"].as_array().unwrap().iter().map(|n| n["id"].as_str().unwrap().to_string()).collect() }
fn edge<'a>(g: &'a Value, from: &str, to: &str, key: &str) -> &'a Value { g["edges"].as_array().unwrap().iter().find(|e| e["from"] == from && e["to"] == to && e["key"] == key).unwrap_or_else(|| panic!("no {key} from {from} to {to} in {g}")) }
fn sound(g: &Value) { let n = ids(g); let mut u = n.clone(); u.sort(); u.dedup(); assert_eq!(u.len(), n.len(), "a record twice: {g}"); for e in g["edges"].as_array().into_iter().flatten() { assert!(n.contains(&e["from"].as_str().unwrap().into()) && n.contains(&e["to"].as_str().unwrap().into()), "an edge to nowhere: {e}"); assert!(e["source"]["id"].is_string() && e["source"]["field"].is_string() && e["source"]["type"].is_string(), "{e}"); } }
async fn around(t: &T, ty: &str, id: &str, q: &str) -> Value { let g = t.get(&format!("/graph/{ty}/{id}{q}")).await; sound(&g); g }
/// A client with a deal, a contact, a quote, a project and its board, and a private board linked to all of it.
struct World { client: String, contact: String, deal: String, quote: String, project: String, open: String, closed: String, seen: String, secret: String }
async fn world(t: &T) -> World {
    let c = t.company("Globex").await; let s = |v: &Value| id(v).to_string();
    let contact = s(&t.post("/r/contacts", json!({"first_name": "Ada", "last_name": "Byron", "company_id": c["id"]})).await); let deal = s(&t.post("/r/deals", json!({"name": "New site", "company_id": c["id"], "contact_id": contact})).await);
    let quote = s(&t.doc("quote", &c, &[("Design", 1.0, 987654.0, 0.0)]).await);
    let open = t.board("Site work", &[("who", "people", json!({})), ("client", "record", json!({"resource": "companies"}))], &[("Wireframes", json!({}))]).await; let closed = t.board("Layoffs", &[("who", "people", json!({})), ("client", "record", json!({"resource": "companies"}))], &[("Quiet plan", json!({}))]).await;
    let (seen, secret) = (t.item("Wireframes").await, t.item("Quiet plan").await); for i in [&seen, &secret] { t.patch(&format!("/items/{i}"), json!({"cells": {"client": [c["id"]], "who": [{"id": t.user}]}})).await; }
    let project = s(&t.post("/r/projects", json!({"name": "Website", "company_id": c["id"], "deal_id": deal, "board_id": open, "manager_id": t.user})).await);
    t.sql(&format!("update boards set visibility = 'private' where id = '{closed}'")).await;
    World { client: s(&c), contact, deal, quote, project, open, closed, seen, secret }
}

#[tokio::test]
async fn a_client_and_everything_around_it() {
    let t = boot().await; let w = world(&t).await; let g = around(&t, "company", &w.client, "").await; let n = ids(&g);
    for x in [&w.contact, &w.deal, &w.quote, &w.project, &w.seen, &w.secret] { assert!(n.contains(x), "{x} missing in {g}"); } assert_eq!(n[0], w.client);
    // Every edge names the record and field that hold it.
    assert_eq!(edge(&g, &w.deal, &w.client, "deal.company_id")["source"], json!({"type": "deal", "id": w.deal, "field": "company_id"}));
    assert_eq!(edge(&g, &w.project, &w.deal, "project.deal_id")["name"], "Deal", "neighbours are joined up among themselves");
    let e = g["edges"].as_array().unwrap().iter().find(|e| e["from"] == w.seen.as_str() && e["to"] == w.client.as_str()).unwrap(); assert_eq!(e["source"], json!({"type": "item", "id": w.seen, "field": "client"}));
    let p = g["nodes"].as_array().unwrap().iter().find(|x| x["id"] == w.project.as_str()).unwrap(); assert_eq!((&p["type"], &p["title"], &p["url"]), (&json!("project"), &json!("Website"), &json!(format!("/projects/{}", w.project)))); assert!(p["updated_at"].is_string() && p["detail"].is_string() && g["web"].is_string() && g["at"].is_string());
    assert!(!g.to_string().leaks("987654"), "prices stay in the documents");
    // Two steps: the project's board, and the person on the item.
    let g = around(&t, "company", &w.client, "?depth=2").await; assert!(ids(&g).contains(&w.open)); edge(&g, &w.project, &w.open, "project.board_id"); edge(&g, &w.seen, &t.user, "item.who");
    // Only the kinds asked for, and a clear no to a made-up one.
    let g = around(&t, "company", &w.client, "?kinds=deals,contact").await; assert_eq!((g["nodes"].as_array().unwrap().len(), g["kinds"].clone()), (3, json!(["deal", "contact"]))); t.fails(Method::GET, &format!("/graph/company/{}?kinds=ghosts", w.client), Value::Null, 422).await;
    t.fails(Method::GET, &format!("/graph/ghost/{}", w.client), Value::Null, 404).await; t.fails(Method::GET, &format!("/graph/company/{}", uuid::Uuid::new_v4()), Value::Null, 404).await;
}
#[tokio::test]
async fn what_was_left_out_is_counted() {
    let t = boot().await; let w = world(&t).await; for i in 0..20 { t.post("/r/contacts", json!({"first_name": format!("C{i}"), "company_id": w.client})).await; }
    let g = around(&t, "company", &w.client, "?kinds=contact&each=5").await; assert_eq!(ids(&g).len(), 6); assert_eq!(g["truncated"], true);
    let m = &g["more"][0]; assert_eq!((&m["id"], &m["key"], &m["type"], &m["count"], &m["total"]), (&json!(w.client), &json!("contact.company_id"), &json!("contact"), &json!(16), &json!(21)));
    let g = around(&t, "company", &w.client, "?kinds=contact&each=100").await; assert_eq!((ids(&g).len(), &g["truncated"], &g["more"]), (22, &json!(false), &json!([])));
    // A limit takes a few of each kind before many of one.
    let g = around(&t, "company", &w.client, "?limit=6&each=50").await; assert_eq!(ids(&g).len(), 6); assert!(ids(&g).contains(&w.project) && ids(&g).contains(&w.deal)); assert_eq!(g["truncated"], true);
}
#[tokio::test]
async fn mentions_files_and_docs() {
    let t = boot().await; let w = world(&t).await; let mia = t.member("mia", "member", &[]).await;
    let body = json!({"type": "doc", "content": [{"type": "paragraph", "content": [{"type": "mention", "attrs": {"id": mia.user, "label": "Mia"}}, {"type": "text", "text": "see the deal", "marks": [{"type": "link", "attrs": {"href": format!("/deals?deal={}", w.deal)}}]}]}]});
    let u = t.post("/updates", json!({"object_type": "project", "object_id": w.project, "body": body})).await; let d = t.post("/r/docs", json!({"title": "Brief", "content": body, "object_type": "item", "object_id": w.seen})).await;
    t.sql(&format!("insert into files (org_id, created_by, object_type, object_id, name, mime, size, storage_key, sha256) values ('{}', '{}', 'project', '{}', 'plan.pdf', 'application/pdf', 1, 'k', 's')", t.org, t.user, w.project)).await;
    let g = around(&t, "project", &w.project, "").await; assert_eq!(edge(&g, &w.project, &mia.user, "mention")["source"], json!({"type": "update", "id": u["id"], "field": "body"})); edge(&g, &w.project, &w.deal, "mention");
    let f = g["nodes"].as_array().unwrap().iter().find(|n| n["title"] == "plan.pdf").unwrap(); edge(&g, f["id"].as_str().unwrap(), &w.project, "file.object_id"); edge(&around(&t, "file", f["id"].as_str().unwrap(), "").await, f["id"].as_str().unwrap(), &w.project, "file.object_id");
    let g = around(&t, "deal", &w.deal, "").await; edge(&g, &w.project, &w.deal, "mention"); edge(&g, id(&d), &w.deal, "mention");
    let g = around(&t, "item", &w.seen, "").await; edge(&g, id(&d), &w.seen, "doc.object_id"); let g = around(&t, "user", &mia.user, "").await; edge(&g, &w.project, &mia.user, "mention"); edge(&g, id(&d), &mia.user, "mention");
    let g = around(&t, "user", &t.user, "").await; edge(&g, &w.project, &t.user, "project.manager_id"); edge(&g, &w.seen, &t.user, "item.people");
}
#[tokio::test]
async fn how_two_records_are_connected() {
    let t = boot().await; let w = world(&t).await; let other = t.company("Initech").await; let far = t.post("/r/contacts", json!({"first_name": "Bill", "company_id": other["id"]})).await;
    let path = async |a: String, b: String, q: &str| t.get(&format!("/graph/path?from={a}&to={b}{q}")).await;
    let p = path(format!("item:{}", w.seen), format!("deal:{}", w.deal), "").await; assert_eq!((&p["found"], &p["steps"], &p["through_people"]), (&json!(true), &json!(2), &json!(false)), "{p}"); assert_eq!((ids(&p)[0].clone(), ids(&p)[2].clone()), (w.seen.clone(), w.deal.clone())); assert_eq!(p["edges"].as_array().unwrap().len(), 2); sound(&p);
    let p = path(format!("contact:{}", w.contact), format!("board:{}", w.open), "").await; assert_eq!(p["found"], true); assert_eq!(p["steps"], 3, "{p}"); sound(&p);
    let p = path(format!("deal:{}", w.deal), format!("contact:{}", id(&far)), "").await; assert_eq!((&p["found"], &p["complete"], &p["edges"]), (&json!(false), &json!(true), &json!([])), "{p}");
    // Only through a person, and it says so.
    t.patch(&format!("/r/companies/{}", id(&other)), json!({"owner_id": t.user})).await; let p = path(format!("project:{}", w.project), format!("company:{}", id(&other)), "").await; assert_eq!((&p["found"], &p["through_people"], &p["steps"]), (&json!(true), &json!(true), &json!(2)), "{p}");
    let p = path(format!("item:{}", w.seen), format!("deal:{}", w.deal), "&max=1").await; assert_eq!(p["found"], false); let p = path(format!("deal:{}", w.deal), format!("deal:{}", w.deal), "").await; assert_eq!((&p["found"], &p["steps"]), (&json!(true), &json!(0)));
    t.fails(Method::GET, "/graph/path?from=x&to=y", Value::Null, 422).await; t.fails(Method::GET, &format!("/graph/path?from=deal:{0}&to=deal:{0}&max=9", w.deal), Value::Null, 400).await;
}
#[tokio::test]
async fn finding_a_record_and_somewhere_to_begin() {
    let t = boot().await; let w = world(&t).await; let g = t.get("/graph/search?q=web").await; assert_eq!(ids(&g), std::slice::from_ref(&w.project)); assert_eq!(ids(&t.get("/graph/search?q=byron").await), std::slice::from_ref(&w.contact));
    assert!(ids(&t.get("/graph/search?q=New%20site&kinds=company").await).is_empty()); assert!(ids(&t.get("/graph/search?q=x").await).is_empty()); assert_eq!(ids(&t.get("/graph/search?q=100%25").await).len(), 0);
    let g = t.get("/graph").await; sound(&g); for x in [&w.client, &w.project, &w.deal] { assert!(ids(&g).contains(x), "{g}"); } edge(&g, &w.project, &w.client, "project.company_id");
    let n = |k: &str| g["counts"].as_array().unwrap().iter().find(|c| c["type"] == k).map(|c| c["count"].clone()); assert_eq!((n("company"), n("item"), n("contact")), (Some(json!(1)), Some(json!(2)), Some(json!(1)))); assert_eq!(ids(&t.get("/graph?limit=3").await).len(), 3);
}

/// Everything the graph can say, for one reader.
async fn all(t: &T, w: &World) -> String {
    let mut out = String::new();
    for p in [format!("/graph/company/{}?depth=3&kinds=all&limit=500", w.client), format!("/graph/project/{}?depth=2", w.project), format!("/graph/item/{}?depth=2", w.seen), format!("/graph/board/{}?depth=2", w.open), format!("/graph/user/{}?depth=2", t.user), "/graph".into(), "/graph?kinds=all&limit=500".into(), "/graph/search?q=quiet".into(), "/graph/search?q=layoffs".into(), "/graph/search?q=plan".into(),
        format!("/graph/path?from=item:{}&to=company:{}", w.seen, w.client), format!("/graph/item/{}", w.secret), format!("/graph/board/{}", w.closed), format!("/graph/document/{}", w.quote), format!("/graph/path?from=company:{}&to=item:{}", w.client, w.secret), format!("/graph/path?from=company:{}&to=document:{}", w.client, w.quote)] {
        let (_, v) = t.req(Method::GET, &p, Value::Null).await; if v["nodes"].is_array() { sound(&v); } out.push_str(&v.to_string());
    }
    out
}
#[tokio::test]
async fn nothing_hidden_shows_through() {
    let t = boot().await; let w = world(&t).await; let limited = t.member("mia", "member", &[]).await; let guest = t.member("gil", "guest", &[]).await;
    t.sql(&format!("insert into files (org_id, created_by, object_type, object_id, column_key, name, mime, size, storage_key, sha256) values ('{0}', '{1}', 'item', '{2}', null, 'secret-list.xlsx', 'x', 1, 'k', 's'), ('{0}', '{1}', 'item', '{3}', 'pay', 'pay-scales.xlsx', 'x', 1, 'k2', 's')", t.org, t.user, w.secret, w.seen)).await;
    t.sql(&format!("insert into columns (org_id, board_id, key, name, type, scope, view_restricted_to) values ('{0}', '{1}', 'pay', 'Pay', 'file', 'item', array['{2}'::uuid]), ('{0}', '{1}', 'boss', 'Reports to', 'people', 'item', array['{2}'::uuid])", t.org, w.open, t.user)).await;
    t.post("/r/docs", json!({"title": "Private memo", "visibility": "private", "object_type": "company", "object_id": w.client})).await; t.post("/r/risks", json!({"title": "A risk", "project_id": w.project})).await;
    let (own, theirs, outside) = (all(&t, &w).await, all(&limited, &w).await, all(&guest, &w).await);
    for x in ["Quiet plan", "secret-list", "pay-scales", "Private memo", w.quote.as_str(), "Layoffs"] { assert!(own.contains(x), "the owner sees {x}"); assert!(!theirs.contains(x), "a member sees {x}"); }
    assert!(!theirs.contains(&w.closed) && !theirs.contains("Reports to") && theirs.contains("Wireframes") && theirs.contains("Website"));
    for x in ["Globex", "Website", "Wireframes", "New site", "Byron", "Site work", w.secret.as_str(), "A risk"] { assert!(!outside.contains(x), "a guest sees {x}"); }
    t.sql(&format!("update items set seq = seq + 1000 where board_id = '{}'", w.closed)).await; // the helper numbers items itself
    // Not through a count either: the same picture as if the hidden records had never been there.
    let before = limited.get(&format!("/graph/company/{}?each=1", w.client)).await; let start = limited.get("/graph").await["counts"].clone();
    for i in 0..5 { t.post(&format!("/boards/{}/items", w.closed), json!({"name": format!("Hidden {i}"), "cells": {"client": [w.client]}})).await; } t.doc("invoice", &json!({"id": w.client}), &[("Work", 1.0, 5.0, 0.0)]).await;
    let after = limited.get(&format!("/graph/company/{}?each=1", w.client)).await; assert_eq!((&before["more"], ids(&before), &before["truncated"]), (&after["more"], ids(&after), &after["truncated"])); assert_eq!(start, limited.get("/graph").await["counts"]);
    // A hidden record and one that never was get the same answer.
    let (a, b) = (limited.req(Method::GET, &format!("/graph/item/{}", w.secret), Value::Null).await, limited.req(Method::GET, &format!("/graph/item/{}", uuid::Uuid::new_v4()), Value::Null).await); assert_eq!(a, b);
    let (a, b) = (limited.req(Method::GET, &format!("/graph/path?from=company:{}&to=item:{}", w.client, w.secret), Value::Null).await, limited.req(Method::GET, &format!("/graph/path?from=company:{}&to=item:{}", w.client, uuid::Uuid::new_v4()), Value::Null).await); assert_eq!(a, b);
    // A way that only leads through something hidden isn't a way.
    let (x, y) = (t.company("North").await, t.company("South").await); t.post(&format!("/boards/{}/items", w.closed), json!({"name": "Both", "cells": {"client": [x["id"], y["id"]]}})).await;
    let q = format!("/graph/path?from=company:{}&to=company:{}", id(&x), id(&y)); assert_eq!(t.get(&q).await["found"], true); assert_eq!(limited.get(&q).await["found"], false);
}
