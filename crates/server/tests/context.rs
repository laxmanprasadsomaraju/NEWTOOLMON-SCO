//! The context catalogue: it describes what is there, with the reader's rights, and people, files and agents add to it safely.
mod common;
#[path = "common/biz.rs"] mod biz;
use axum::http::Method;
use biz::*;
use common::{T, boot};
use common::Leaks as _;
use serde_json::{Value, json};

fn at<'a>(v: &'a Value, list: &str, r: &str) -> &'a Value { v[list].as_array().unwrap_or_else(|| panic!("no {list} in {v}")).iter().find(|x| x["ref"] == r).unwrap_or_else(|| panic!("no {r} in {list}: {}", v[list])) }
async fn table(t: &T, r: &str) -> Value { t.get(&format!("/context/table?ref={r}")).await }
async fn note(t: &T, about: &str, kind: &str, more: Value) -> Value { let mut b = json!({"about": about, "kind": kind}); for (k, v) in more.as_object().unwrap() { b[k] = v.clone(); } t.post("/context-notes", b).await }
/// Work on a board with a status, an amount and an owner, a private board, a client with a quote, and a metric.
struct World { open: String, closed: String }
async fn world(t: &T) -> World {
    let st = json!({"options": [{"id": "todo", "label": "To do"}, {"id": "ok", "label": "Shipped", "done": true}]});
    let open = t.board("Site work", &[("state", "status", st.clone()), ("fee", "number", json!({"unit": "EUR"})), ("who", "people", json!({})), ("mail", "email", json!({}))], &[("Wireframes", json!({"state": "todo", "fee": 100, "mail": "ada@private.example"})), ("Launch", json!({"state": "ok", "fee": 300}))]).await;
    let closed = t.board("Layoffs", &[("state", "status", st), ("severance", "number", json!({}))], &[("Quiet plan", json!({"severance": 5}))]).await;
    t.sql(&format!("update boards set visibility = 'private' where id = '{closed}'; insert into metrics (key, name, source, measure, filter, description) values ('fees_open', 'Open fees', 'board:{open}', '{{\"agg\":\"sum\",\"field\":\"cells.fee\"}}', '{{\"field\":\"cells.state\",\"op\":\"eq\",\"value\":\"todo\"}}', null)")).await;
    let client = t.company("Globex").await; t.doc("quote", &client, &[("Design", 1.0, 900.0, 0.0)]).await; World { open, closed }
}

#[tokio::test]
async fn it_describes_itself() {
    let t = boot().await; let w = world(&t).await; let b = format!("board:{}", w.open); let v = t.get("/context?detail=full").await;
    assert!(v["organisation"]["currency"].is_string() && v["organisation"]["timezone"].is_string(), "{}", v["organisation"]);
    let c = at(&v, "tables", "companies"); assert_eq!((&c["rows"], &c["kind"]), (&json!(1), &json!("business"))); assert!(c["row"].is_string() && c["about"].is_string(), "{c}");
    let s = at(&v, "tables", &b); assert_eq!((&s["rows"], &s["name"]), (&json!(2), &json!("Site work"))); let f = |k: &str| at(s, "fields", &format!("{b}.{k}")).clone();
    let state = f("state"); let l: Vec<&str> = state["choices"].as_array().unwrap().iter().map(|c| c["label"].as_str().unwrap()).collect(); assert_eq!(l, ["To do", "Shipped"]); assert_eq!(state["choices"][1]["done"], true);
    let fee = f("fee"); num!(fee["lowest"], 100); num!(fee["highest"], 300); num!(fee["filled"], 100); let mail = f("mail"); num!(mail["filled"], 50); assert_eq!(mail["personal"], true);
    assert!(!v.to_string().contains("private.example") && !v.to_string().contains("pay@client.example"), "personal values are never samples");
    let m = at(&v, "metrics", "metric:fees_open"); let d = m["definition"].as_str().unwrap(); assert!(d.to_lowercase().contains("fee") && d.contains("To do"), "{d}");
    assert!(v["links"].as_array().unwrap().iter().any(|l| l["from"] == "documents" && l["to"] == "companies"), "{}", v["links"]);
    // Always current: a new field and a renamed table are there at once.
    t.patch(&format!("/boards/{}", w.open), json!({"name": "Web work"})).await; assert_eq!(table(&t, &b).await["name"], "Web work");
    t.fails(Method::GET, "/context/table?ref=ghosts", Value::Null, 404).await; t.fails(Method::GET, "/context?detail=all", Value::Null, 422).await;
}

#[tokio::test]
async fn nobody_learns_of_what_they_cannot_open() {
    let t = boot().await; let w = world(&t).await; let b = format!("board:{}", w.closed);
    note(&t, &b, "description", json!({"body": "Who has to go"})).await; note(&t, &b, "caution", json!({"body": "Tell nobody about severance"})).await; note(&t, &format!("{b}.severance"), "term", json!({"title": "Golden handshake", "body": "Severance"})).await;
    note(&t, "org", "example", json!({"title": "How much severance", "query": {"source": b, "measure": {"agg": "sum", "field": "cells.severance"}}})).await; note(&t, "documents", "rule", json!({"body": "Invoices over 5000 need two people"})).await;
    let words = ["Layoffs", "everance", "handshake", "has to go", &w.closed]; let own = t.get("/context?detail=full").await.to_string(); assert!(own.contains("Layoffs") && own.contains("handshake"));
    let (member, guest, scoped) = (t.member("mia", "member", &[]).await, t.member("gus", "guest", &[]).await, t.member("sam", "member", &[]).await);
    t.sql(&format!("insert into board_members (board_id, user_id, access) values ('{}', '{}', 'viewer')", w.open, scoped.user)).await;
    for who in [&member, &scoped, &guest] {
        for p in ["/context?detail=full", "/context/find?q=layoffs%20severance%20handshake", "/context/gaps?limit=500", "/context/history", "/context-notes", "/context/export?format=markdown&tables=all", "/context/export?format=json&tables=all", "/context/export?format=osi&tables=all", "/context/export?format=csv&tables=all"] {
            let (s, v) = who.req(Method::GET, p, Value::Null).await; assert!(s.is_success() || s == 403, "{p} {s} {v}"); if p.contains("find") && s.is_success() { let mut v = v; v["question"] = Value::Null; v["not_understood"] = Value::Null; v["understood"] = Value::Null; // the words of the question itself
                for x in words { assert!(!v.to_string().contains(x), "{p} tells of {x}: {v}"); } continue; }
            for x in words { assert!(!v.to_string().contains(x), "{p} tells of {x}: {v}"); }
        }
        // Hidden and made up look the same.
        for p in ["/context/table?ref=", "/context/lineage?ref=", "/context/suggest?about=", "/context/history?about="] { let (a, x) = who.req(Method::GET, &format!("{p}{b}"), Value::Null).await; let ghost = format!("board:{}", uuid::Uuid::new_v4()); let (z, y) = who.req(Method::GET, &format!("{p}{ghost}"), Value::Null).await; assert!(!a.is_success(), "{p}"); assert_eq!((a, x.to_string().replace(&b, "")), (z, y.to_string().replace(&ghost, "")), "{p}"); }
        let (a, _) = who.req(Method::POST, "/context-notes/certify", json!({"about": b})).await; let (z, _) = who.req(Method::POST, "/context-notes/certify", json!({"about": format!("board:{}", uuid::Uuid::new_v4())})).await; assert!(!a.is_success()); assert_eq!(a, z);
    }
    // No finance access: no invoices, no rule about them, and nothing about how many there are.
    let v = member.get("/context?detail=full").await.to_string(); for x in ["\"ref\":\"documents", "need two people"] { assert!(!v.contains(x), "{x}: …{}…", v.find(x).map(|i| v.chars().skip(i.saturating_sub(500)).take(700).collect::<String>()).unwrap_or_default()); }
    // A guest sees counts of what they may open, not of what there is.
    let (s, v) = guest.req(Method::GET, "/context", Value::Null).await; if s.is_success() { assert!(v["tables"].as_array().unwrap().iter().all(|x| x["ref"] != format!("board:{}", w.open).as_str()), "{v}"); }

}

#[tokio::test]
async fn people_improve_it() {
    let t = boot().await; let w = world(&t).await; let b = format!("board:{}", w.open); let fee = format!("{b}.fee");
    // A draft from the facts, accepted, then changed. The board shows the same words.
    let d = t.get(&format!("/context/suggest?about={b}")).await; assert!(d["body"].as_str().unwrap().contains("One row") && !d["because"].as_array().unwrap().is_empty());
    let n = note(&t, &b, "description", json!({"body": d["body"], "origin": "suggestion"})).await; assert_eq!((&n["origin"], &t.get(&format!("/boards/{}", w.open)).await["board"]["description"]), (&json!("suggestion"), &d["body"]));
    t.patch(&format!("/context-notes/{}", id(&n)), json!({"body": "Everything we build for the site"})).await; let v = table(&t, &b).await; assert_eq!(v["about"], "Everything we build for the site");
    // Certified by a person; changing the text shows it is no longer what they agreed to.
    let c = t.post("/context-notes/certify", json!({"about": b})).await; assert_eq!(c["certified"]["by"], "Owner"); assert!(c["certified"]["outdated"].is_null());
    t.patch(&format!("/boards/{}", w.open), json!({"description": "Something else"})).await; assert_eq!(table(&t, &b).await["certified"]["outdated"], true);
    // History knows each step and brings one back.
    let h = t.get(&format!("/context/history?about={b}")).await; let l = h["data"].as_array().unwrap(); let kinds: Vec<&str> = l.iter().map(|x| x["action"].as_str().unwrap()).collect(); assert_eq!(kinds, ["certified", "changed", "added"], "{h}"); assert_eq!(l[1]["by"], "Owner");
    t.post(&format!("/context-history/{}/restore", id(&l[1])), json!({})).await; assert_eq!(table(&t, &b).await["about"], d["body"]);
    // A field, a word and a rule. A rule about a field comes with its table.
    note(&t, &fee, "description", json!({"body": "What the client pays, without tax"})).await; note(&t, &fee, "caution", json!({"body": "Old rows hold hours"})).await; let v = table(&t, &b).await; assert_eq!(at(&v, "fields", &fee)["meaning"], "What the client pays, without tax"); assert!(v["notes"].to_string().contains("Old rows hold hours"));
    // An example has to run. Nobody certifies nothing, and a rule needs words.
    t.fails(Method::POST, "/context-notes", json!({"kind": "example", "title": "Fees", "query": {"source": b, "measure": {"agg": "sum", "field": "cells.nope"}}}), 422).await; t.fails(Method::POST, "/context-notes", json!({"about": "companies.phone", "kind": "rule"}), 422).await; t.fails(Method::POST, "/context-notes/certify", json!({"about": format!("{b}.who")}), 422).await;
    // Someone who may only read can't write, through any door.
    let m = t.member("vic", "viewer", &[]).await; for (x, p, body) in [(Method::POST, "/context-notes".to_string(), json!({"about": b, "kind": "description", "body": "x"})), (Method::PATCH, format!("/context-notes/{}", id(&n)), json!({"body": "x"})), (Method::DELETE, format!("/context-notes/{}", id(&n)), Value::Null), (Method::POST, "/context-notes/certify".into(), json!({"about": b})), (Method::POST, "/context-notes".into(), json!({"kind": "rule", "body": "x"}))] { let (s, v) = m.req(x, &p, body).await; assert!(s == 403 || s == 404, "{p} {s} {v}"); }
    // The gaps say what to fill first, and go once filled.
    let g = t.get(&format!("/context/gaps?ref={b}&limit=500")).await; assert!(g["data"].as_array().unwrap().iter().all(|x| x["title"].is_string() && x["why"].is_string()), "{g}"); assert!(!g["data"].as_array().unwrap().iter().any(|x| x["ref"] == fee.as_str() && x["fix"] == "describe"), "{g}");
    let worth: Vec<i64> = g["data"].as_array().unwrap().iter().map(|x| x["worth"].as_i64().unwrap()).collect(); assert!(worth.windows(2).all(|x| x[0] >= x[1]), "{worth:?}");
}

#[tokio::test]
async fn a_question_finds_what_matters() {
    let t = boot().await; let w = world(&t).await; let b = format!("board:{}", w.open); note(&t, "org", "term", json!({"title": "Burn", "body": "Fees still open", "synonyms": ["runway"]})).await; note(&t, &b, "rule", json!({"body": "Fees leave out tax"})).await;
    note(&t, &b, "example", json!({"title": "What are the open fees of the site?", "query": {"source": b, "measure": {"agg": "sum", "field": "cells.fee"}}})).await;
    let v = t.get("/context/find?q=how%20much%20is%20the%20open%20fee%20on%20site%20work").await; assert_eq!(v["tables"][0]["ref"], b.as_str(), "{v}"); assert_eq!(v["metrics"][0]["key"], "fees_open"); assert!(!v["tables"][0]["why"].as_array().unwrap().is_empty());
    assert!(v["rules"].to_string().contains("leave out tax") && v["examples"].to_string().contains("open fees")); assert!(v["tables"].as_array().unwrap().len() <= 4);
    assert_eq!(v["tables"], t.get("/context/find?q=how%20much%20is%20the%20open%20fee%20on%20site%20work").await["tables"], "the same question, the same answer");
    let v = t.get("/context/find?q=how%20many%20deals%20did%20we%20win").await; assert_eq!((&v["metrics"][0]["key"], &v["not_understood"]), (&json!("won_deals"), &json!([])), "{v}");
    assert!(t.get("/context/find?q=runway").await["words"].to_string().contains("Burn")); let small = t.get("/context/find?q=fee&max_chars=1500").await; assert!(small["text"].as_str().unwrap().chars().count() <= 1500, "the text for a prompt keeps to its size");
    t.fails(Method::GET, "/context/find?q=%20", Value::Null, 422).await;
}

#[tokio::test]
async fn where_a_field_comes_from_and_goes() {
    let t = boot().await; let w = world(&t).await; let b = format!("board:{}", w.open);
    t.sql(&format!("insert into automations (name, board_id, enabled, trigger, actions) values ('Close it', '{}', true, '{{\"type\":\"item_created\"}}', '[{{\"type\":\"set_status\",\"column\":\"state\",\"value\":\"ok\"}}]')", w.open)).await;
    let v = t.get(&format!("/context/lineage?ref={b}.state")).await; assert!(v["filled_by"].to_string().contains("Close it"), "{v}"); assert!(v["used_by"].to_string().contains("Open fees"), "{v}"); for e in v["edges"].as_array().unwrap() { for k in ["from", "to"] { assert!(v["nodes"].as_array().unwrap().iter().any(|n| n["id"] == e[k]), "an edge to nowhere: {e} in {v}"); } }
    let v = t.get("/context/lineage?ref=metric:fees_open").await; assert!(v["nodes"].to_string().contains(&format!("{b}.fee")), "{v}");
    // How others automate is for those who manage.
    let m = t.member("mia", "member", &[]).await; assert!(!m.get(&format!("/context/lineage?ref={b}.state")).await.to_string().contains("Close it"));
}

#[tokio::test]
async fn a_figure_comes_with_its_evidence() {
    let t = boot().await; let w = world(&t).await; let b = format!("board:{}", w.open); let q = json!({"source": b, "measure": {"agg": "sum", "field": "cells.fee"}, "group_by": [{"field": "cells.state"}]});
    let plain = t.post("/query", q.clone()).await; assert!(plain["evidence"].is_null(), "only when asked for"); let mut ask = q.clone(); ask["evidence"] = true.into(); let v = t.post("/query", ask).await; assert_eq!(v["rows"], plain["rows"]); let e = &v["evidence"];
    assert_eq!(e["rows"], 2); assert!(e["definition"].is_string() && e["as_of"].is_string() && e["fresh_at"].is_string()); assert_eq!(e["records"]["total"], 2); assert!(e["records"]["shown"][0]["url"].as_str().unwrap().starts_with('/'));
    // Each line has its own filter, and asking with it gives the same number of rows.
    for g in e["groups"].as_array().unwrap() { let r = t.post("/query", json!({"source": b, "measure": {"agg": "sum", "field": "cells.fee"}, "filter": g["filter"]})).await; num!(r["rows"][0]["value"], n(&g["value"])); assert_eq!(g["rows"], 1); }
    let r = &e["recheck"]; let again = t.post(r["path"].as_str().unwrap(), r["body"].clone()).await; assert_eq!((&again["evidence"]["id"], &again["evidence"]["fingerprint"]), (&e["id"], &e["fingerprint"]));
    let m = t.get("/metrics/fees_open/value?evidence=true").await; num!(m["value"], 100); assert_eq!((&m["evidence"]["rows"], &m["evidence"]["metric"]), (&json!(1), &json!("fees_open"))); assert!(m["evidence"]["records"]["shown"].to_string().contains("Wireframes"));
    let item = t.item("Wireframes").await; t.patch(&format!("/items/{item}"), json!({"cells": {"fee": 150}})).await; assert_ne!(t.get("/metrics/fees_open/value?evidence=true").await["evidence"]["fingerprint"], m["evidence"]["fingerprint"], "a changed answer shows");
    let r = t.get("/reports/receivables-aging?evidence=true").await; assert!(r["evidence"]["sources"].as_array().is_some_and(|s| !s.is_empty()), "{r}");
}

#[tokio::test]
async fn out_and_in_again() {
    let t = boot().await; let w = world(&t).await; let b = format!("board:{}", w.open); note(&t, &b, "description", json!({"body": "Everything for the site"})).await; note(&t, &format!("{b}.fee"), "description", json!({"body": "Paid by the client"})).await; note(&t, "org", "rule", json!({"body": "Money is without tax"})).await; note(&t, "org", "term", json!({"title": "Burn", "body": "Fees still open", "synonyms": ["runway"]})).await;
    for f in ["markdown", "json", "csv", "osi", "dbt", "openmetadata", "atlas", "unity"] {
        let e = t.get(&format!("/context/export?format={f}")).await; let c = e["content"].as_str().unwrap(); assert!(c.contains("Everything for the site") && c.contains("Paid by the client"), "{f}: {c}");
        // What we wrote ourselves reads back without a single change.
        let r = t.post("/context/import", json!({"content": c, "name": e["name"]})).await; assert_eq!((&r["dry_run"], &r["counts"]["change"], &r["counts"]["add"], &r["counts"]["unclear"]), (&json!(true), &json!(0), &json!(0), &json!(0)), "{f}: {r}");
    }
    // Another organisation with the same board takes it over: first shown, then done, and marked as coming from outside.
    let md = t.get("/context/export?format=markdown").await["content"].clone(); let mut o = t.fork(); o.signup("else@example.com", "Else").await; let ob = o.board("Site work", &[("fee", "number", json!({}))], &[("One", json!({"fee": 1}))]).await; let at_b = format!("board:{ob}"); let send = |x: Value| { let mut b = json!({"content": md, "name": "acme.md"}); for (k, v) in x.as_object().unwrap() { b[k] = v.clone(); } b };
    let r = o.post("/context/import", send(json!({}))).await; assert!(n(&r["counts"]["add"]) >= 4.0, "{r}"); assert!(table(&o, &at_b).await["about"].is_null(), "a dry run writes nothing");
    let done = o.post("/context/import", send(json!({"dry_run": false, "stamp": r["stamp"]}))).await; assert_eq!(done["done"]["added"], r["counts"]["add"]); let v = table(&o, &at_b).await; assert_eq!((&v["about"], &v["about_from"]), (&json!("Everything for the site"), &json!("import")), "{v}");
    let f = o.get("/context/find?q=burn").await; assert_eq!(f["words"][0]["unconfirmed"], true, "{f}"); assert!(o.get("/context/gaps?kind=unconfirmed").await["total"].as_i64().unwrap() > 0);
    // Someone's own words stay unless they say otherwise.
    o.patch(&format!("/boards/{ob}"), json!({"description": "Ours"})).await; let r = o.post("/context/import", send(json!({}))).await; assert_eq!(r["counts"]["change"], 1); let row = r["rows"].as_array().unwrap().iter().find(|x| x["action"] == "change").unwrap().clone(); assert_eq!((&row["now"], &row["then"]), (&json!("Ours"), &json!("Everything for the site")));
    o.fails(Method::POST, "/context/import", send(json!({"dry_run": false, "stamp": done["stamp"]})), 409).await; o.post("/context/import", send(json!({"dry_run": false}))).await; assert_eq!(table(&o, &at_b).await["about"], "Ours"); o.post("/context/import", send(json!({"dry_run": false, "replace": [row["n"]]}))).await; assert_eq!(table(&o, &at_b).await["about"], "Everything for the site");
    // A plain list of words from a spreadsheet, and a file that has nothing for us.
    let r = o.post("/context/import", json!({"content": "term,definition,synonyms\nChurn,Clients who leave,attrition;loss\nBurn,Something else,", "name": "words.csv", "dry_run": false})).await; assert_eq!((&r["counts"]["add"], &r["counts"]["change"]), (&json!(1), &json!(1)), "{r}"); assert!(o.get("/context/find?q=attrition").await["words"].to_string().contains("Clients who leave"));
    o.fails(Method::POST, "/context/import", json!({"content": "hello"}), 422).await; o.fails(Method::POST, "/context/import", json!({"content": "{\"a\":"}), 422).await;
    // Only those who may export and edit do so.
    let m = t.member("vic", "viewer", &[]).await; let r = m.req(Method::POST, "/context/import", json!({"content": "term,definition\nX,Y", "dry_run": false})).await; assert!(r.1["done"]["added"].as_i64().unwrap_or(0) == 0, "{r:?}");
}

/// Certifying is for people: a program may not do it in any way, only take it back.
#[tokio::test]
async fn programs_do_not_certify() {
    let t = boot().await; let w = world(&t).await; let b = format!("board:{}", w.open);
    note(&t, &b, "description", json!({"body": "What we build"})).await; t.post("/context-notes/certify", json!({"about": b})).await;
    // A program may not certify in any way, only take it back.
    let made = |name: &'static str| json!({"key": name, "name": name, "certified": true});
    for (path, body) in [("/context-notes/certify", json!({"about": b})), ("/r/object_types", made("by_program"))] { assert_eq!(by_token(&t, path, body).await.0, 403, "{path}"); }
    assert_eq!(by_token(&t, "/context-notes/certify", json!({"about": b, "certified": false})).await.0, 200); assert!(table(&t, &b).await["certified"].is_null());
}
/// A call with an access token that may write.
async fn by_token(t: &T, path: &str, body: Value) -> (u16, Value) {
    use axum::{body::Body, http::Request}; use tower::ServiceExt;
    let k = t.post("/auth/tokens", json!({"name": "program", "scope": "write"})).await["token"].as_str().unwrap().to_string();
    let r = t.router.clone().oneshot(Request::post(format!("/api/v1{path}")).header("authorization", format!("Bearer {k}")).header("content-type", "application/json").body(Body::from(body.to_string())).unwrap()).await.unwrap();
    let st = r.status().as_u16(); (st, serde_json::from_slice(&axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap()).unwrap_or_default())
}

/// Formulas kept for a table are part of what the company knows: found, explained, traced, certified and taken elsewhere.
#[tokio::test]
async fn kept_formulas_are_known() {
    let t = boot().await; let client = t.company("Globex").await; t.post("/r/projects", json!({"name": "Site", "company_id": client, "budget_amount": 1000, "budget_hours": 10})).await;
    let new = async |t: &T, b: Value| t.post("/formulas", b).await; let base = new(&t, json!({"source": "projects", "name": "Hourly worth", "key": "worth", "formula": "{budget_amount} / {budget_hours}", "kind": "money", "description": "What an hour brings in"})).await; new(&t, json!({"source": "projects", "name": "Worth with client", "key": "both", "formula": "CONCAT({company_id.name}, {formula.worth})"})).await; new(&t, json!({"source": "projects", "name": "Overall", "key": "overall", "formula": "SUM({budget_amount}) / SUM({budget_hours})"})).await;
    let rep = t.post("/r/saved_reports", json!({"name": "Worth report", "type": "table", "settings": {"query": {"source": "projects", "measures": ["formula.mine"], "group_by": ["name"], "formulas": [{"key": "mine", "formula": "SUM({formula.worth})"}]}}})).await;
    let p = table(&t, "projects").await; let f = |v: &Value, k: &str| v["fields"].as_array().unwrap().iter().find(|f| f["key"] == format!("formula.{k}")).cloned().unwrap_or_default(); let w = f(&p, "worth");
    assert_eq!((&w["name"], &w["meaning"], &w["type"], &w["level"], &w["from"], &w["formula"]["formula"]), (&json!("Hourly worth"), &json!("What an hour brings in"), &json!("Amount of money"), &json!("record"), &json!(["projects.budget_amount", "projects.budget_hours"]), &json!("{budget_amount} / {budget_hours}")), "{w}"); assert!(w["made_by"].is_string() && w["unit"].is_string() && w["used_by"].to_string().contains("Worth report"), "{w}"); assert_eq!(f(&p, "overall")["level"], "totals"); assert!(f(&p, "both")["from"].to_string().contains("companies.name"), "{p}");
    // Found by its words, traced both ways, and missed when nobody explains it.
    let q = t.get("/context/find?q=hourly%20worth").await; assert_eq!(q["tables"][0]["ref"], "projects", "{q}"); assert!(q["text"].as_str().unwrap().contains("formula.worth") && q["text"].as_str().unwrap().contains("Formula:"), "{q}");
    let l = t.get("/context/lineage?ref=projects.budget_amount").await; let has = |a: &str, b: &str| l["edges"].as_array().unwrap().iter().any(|e| e["from"] == a && e["to"].as_str().unwrap().contains(b)); assert!(has("projects.budget_amount", "projects.formula.worth") && has("projects.formula.worth", "projects.formula.both") && l["nodes"].as_array().unwrap().iter().any(|n| n["kind"] == "report" && n["name"] == "Worth report") && l["nodes"].as_array().unwrap().iter().any(|n| n["kind"] == "formula"), "{l}");
    let g = t.get("/context/gaps?ref=projects.formula.both&kind=no_description").await; assert_eq!(g["total"], 1, "{g}");
    // Described and certified where it is read. Another formula is no longer what they agreed to.
    note(&t, "projects.formula.worth", "description", json!({"body": "Money for one hour", "synonyms": ["rate gained"]})).await; assert_eq!(t.get(&format!("/formulas/{}", id(&base))).await["description"], "Money for one hour"); t.post("/context-notes/certify", json!({"about": "projects.formula.worth"})).await; let w = f(&table(&t, "projects").await, "worth"); assert!(w["certified"]["outdated"].is_null() && !w["certified"].is_null(), "{w}");
    let at = format!("/formulas/{}", id(&base)); t.patch(&at, json!({"formula": "{budget_amount} / {budget_hours} * 2", "anyway": true})).await; assert_eq!(f(&table(&t, "projects").await, "worth")["certified"]["outdated"], true);
    let h = t.get("/context/history?about=projects.formula.worth").await; let c = h["data"].as_array().unwrap().iter().find(|x| x["kind"] == "formula" && x["action"] == "changed").unwrap().clone(); assert_eq!(c["before"]["formula"], "{budget_amount} / {budget_hours}", "{h}");
    let back = format!("/context-history/{}/restore", id(&c)); t.fails(Method::POST, &back, json!({}), 409).await; t.post(&format!("{back}?anyway=true"), json!({})).await; let w = f(&table(&t, "projects").await, "worth"); assert_eq!((&w["formula"]["formula"], &w["certified"]["outdated"]), (&json!("{budget_amount} / {budget_hours}"), &Value::Null), "{w}");
    // Every format brings them back unchanged; the ones with room for a formula carry it to somebody else, whichever comes first in the file.
    for k in ["markdown", "json", "csv", "osi", "dbt", "openmetadata", "atlas", "unity"] {
        let e = t.get(&format!("/context/export?format={k}")).await; let text = e["content"].as_str().unwrap(); assert!(text.contains("Money for one hour"), "{k}"); let r = t.post("/context/import", json!({"content": text, "name": "x"})).await; assert_eq!((&r["counts"]["change"], &r["counts"]["add"]), (&json!(0), &json!(0)), "{k}: {}", r["rows"].as_array().unwrap().iter().filter(|r| r["action"] == "add" || r["action"] == "change").map(|r| r.to_string()).collect::<String>());
        if !["json", "osi", "dbt", "unity"].contains(&k) { continue; } let mut o = t.fork(); o.signup(&format!("{k}@example.com"), k).await; let send = |x: Value| { let mut b = json!({"content": text, "name": "x"}); for (k, v) in x.as_object().unwrap() { b[k] = v.clone(); } b };
        let r = o.post("/context/import", send(json!({}))).await; assert_eq!(r["rows"].as_array().unwrap().iter().filter(|r| r["what"] == "formula" && r["action"] == "add").count(), 3, "{k}: {r}"); assert_eq!(o.get("/formulas").await["total"], 0, "a look makes nothing"); o.post("/context/import", send(json!({"dry_run": false, "stamp": r["stamp"]}))).await;
        let v = table(&o, "projects").await; assert_eq!((&f(&v, "worth")["formula"], &f(&v, "worth")["meaning"], &f(&v, "both")["formula"]), (&json!({"key": "worth", "formula": "{budget_amount} / {budget_hours}", "kind": "money"}), &json!("Money for one hour"), &f(&table(&t, "projects").await, "both")["formula"]), "{k}: {v}");
        // Somebody's own stays as it is, and is pointed out.
        let mine = o.get("/formulas?source=projects").await["data"].as_array().unwrap().iter().find(|x| x["key"] == "worth").unwrap().clone(); o.patch(&format!("/formulas/{}", id(&mine)), json!({"formula": "1", "anyway": true})).await; let r = o.post("/context/import", send(json!({"dry_run": false, "replace": "all"}))).await; assert!(r["rows"].as_array().unwrap().iter().any(|r| r["what"] == "formula" && r["action"] == "skip" && r["why"].as_str().unwrap().contains("differently")), "{k}: {r}"); assert_eq!(f(&table(&o, "projects").await, "worth")["formula"]["formula"], "1");
    }
    // Who may not read a field of it hears nothing about it, anywhere.
    let bob = t.member("bob", "member", &[]).await; t.sql(&format!("update memberships set grants = '{{projects:write,work:write,crm:read,reports:read,exports:read,ontology:read}}' where user_id = '{}'", bob.user)).await; note(&t, "projects.formula.worth", "rule", json!({"body": "Never tell clients"})).await;
    let (s, v) = bob.req(Method::GET, "/context/table?ref=projects", Value::Null).await; assert_eq!(s, 200, "{v}"); let mut all = v.to_string(); assert!(!all.contains("budget_amount"), "bob must not see money for this to say something");
    for p in ["/context?detail=full", "/context/find?q=hourly%20worth%20money", "/context/gaps?limit=500", "/context/history", "/context-notes", "/context/export?format=json&tables=all", "/context/export?format=unity&tables=all", "/context/lineage?ref=projects.budget_hours", "/context/lineage?ref=projects"] { let (s, v) = bob.req(Method::GET, p, Value::Null).await; assert_eq!(s, 200, "{p}: {v}"); if p.contains("find") { let mut v = v; v["question"] = Value::Null; v["understood"] = Value::Null; v["not_understood"] = Value::Null; all.push_str(&v.to_string()); } else { all.push_str(&v.to_string()); } }
    for no in ["formula.worth", "Hourly worth", "Money for one hour", "rate gained", "Never tell clients", "budget_amount", "formula.both"] { assert!(!all.contains(no), "bob reads {no}"); } bob.fails(Method::GET, "/context/lineage?ref=projects.formula.worth", Value::Null, 404).await; bob.fails(Method::POST, &back, json!({}), 404).await;
    let other = { let mut o = t.fork(); o.signup("far@example.com", "Far").await; o }; other.fails(Method::GET, "/context/lineage?ref=projects.formula.worth", Value::Null, 404).await; let _ = rep;
}

/// A finance system with its customers and invoices, and how they belong to what is here.
async fn finance(t: &T) -> String {
    let s = t.post("/context/systems", json!({"name": "Finance system", "key": "finance", "kind": "finance", "link": "https://finance.example/app", "about": "Books are kept here"})).await; assert_eq!((&s["ref"], &s["origin"]), (&json!("system:finance"), &json!("people")), "{s}");
    let c = t.post("/context/outside", json!({"system": "finance", "name": "Customers", "row": "a customer", "about": "Everybody we bill", "also": ["debtors"], "fields": [{"name": "VAT no", "key": "vat", "required": true, "unique": true}, {"name": "Contact mail"}, {"name": "Standing", "type": "choice", "choices": [{"value": "a", "label": "Active"}, {"value": "x", "label": "Blocked"}]}, {"name": "Dunning level", "key": "dunning", "type": "whole", "meaning": "How often we reminded them"}, {"name": "Overdue total", "key": "overdue", "type": "figure", "unit": "EUR", "definition": "sum of open invoices past due"}]})).await; assert_eq!(c["ref"], "outside:finance:customers", "{c}");
    t.post("/context/outside", json!({"system": "system:finance", "name": "Invoices", "fields": ["Number", {"name": "Net", "type": "money"}]})).await;
    let l = t.post("/context/links", json!({"from": "outside:finance:customers", "to": "companies", "same": true, "on": [{"from": "vat", "to": "vat_number"}]})).await; t.post("/context/links", json!({"from": "outside:finance:invoices", "to": "outside:finance:customers", "name": "Customer"})).await; id(&l).to_string()
}
const CUSTOMERS: &str = "outside:finance:customers";

#[tokio::test]
async fn other_systems_are_described_without_data() {
    let t = boot().await; t.company("Globex").await; let link = finance(&t).await; let v = table(&t, CUSTOMERS).await; let f = |v: &Value, k: &str| at(v, "fields", &format!("{CUSTOMERS}.{k}")).clone();
    assert_eq!((&v["kind"], &v["place"], &v["name"], &v["also"]), (&json!("outside"), &json!("Finance system"), &json!("Customers"), &json!(["debtors"])), "{v}"); assert!(v["rows"].is_null() && v["notice"].as_str().unwrap().contains("no live data"), "{v}"); assert_eq!((&f(&v, "contact_mail")["personal"], &f(&v, "standing")["choices"][1]["label"], &f(&v, "overdue")["kind"]), (&json!(true), &json!("Blocked"), &json!("figure")), "{v}");
    let ours = table(&t, "companies").await; let l = ours["links"].as_array().unwrap().iter().find(|l| l["id"] == link.as_str()).unwrap(); assert!(l["said"].as_str().unwrap().contains("the same as Customers"), "{l}");
    // An assistant hears where the answer is, and that it isn't here.
    let q = t.get("/context/find?q=dunning%20level%20of%20debtors").await; let text = q["text"].as_str().unwrap(); assert_eq!(q["tables"][0]["ref"], CUSTOMERS, "{q}"); assert!(text.contains("outside Keystead") && text.contains("never give figures") && text.contains("the same as Compan"), "{text}"); let q = t.get("/context/find?q=companies").await; assert!(q["text"].as_str().unwrap().contains("Connected:"), "{q}");
    let (s, x) = t.req(Method::POST, "/query", json!({"source": CUSTOMERS, "measure": {"agg": "count"}})).await; assert!(s.is_client_error(), "nothing can be asked there: {x}");
    let l = t.get("/context/lineage?ref=companies").await; assert!(l["nodes"].as_array().unwrap().iter().any(|n| n["kind"] == "outside" && n["id"] == CUSTOMERS), "{l}"); let g = t.get("/context/gaps?limit=500&ref=outside:finance:invoices").await; assert!(g["data"].as_array().unwrap().iter().any(|g| g["kind"] == "no_description"), "{g}");
    // Described, certified, ruled and explained like anything else.
    note(&t, &format!("{CUSTOMERS}.standing"), "description", json!({"body": "Whether we still deliver"})).await; note(&t, CUSTOMERS, "rule", json!({"body": "Leave out blocked ones"})).await; note(&t, "system:finance", "description", json!({"body": "The office books here"})).await; t.post("/context-notes/certify", json!({"about": CUSTOMERS})).await;
    let v = table(&t, CUSTOMERS).await; assert_eq!(f(&v, "standing")["meaning"], "Whether we still deliver"); assert!(!v["certified"].is_null() && v["notes"].to_string().contains("Leave out blocked"), "{v}"); assert_eq!(t.get("/context/systems").await["data"][0]["about"], "The office books here");
    // Only what is sent changes, and every change goes back.
    let p = format!("/context/outside/{CUSTOMERS}"); t.patch(&p, json!({"fields": [{"key": "dunning", "name": "Reminders"}, {"name": "City"}], "remove_fields": ["overdue"]})).await; let v = table(&t, CUSTOMERS).await; assert_eq!((&f(&v, "dunning")["name"], &f(&v, "dunning")["meaning"], v["fields"].as_array().unwrap().len()), (&json!("Reminders"), &json!("How often we reminded them"), 5), "{v}");
    let last = async |t: &T, about: &str, kind: &str, action: &str| { let h = t.get(&format!("/context/history?about={about}")).await; h["data"].as_array().unwrap().iter().find(|x| x["kind"] == kind && x["action"] == action).unwrap_or_else(|| panic!("no {kind} {action}: {h}")).clone() };
    let h = last(&t, CUSTOMERS, "table", "changed").await; t.post(&format!("/context-history/{}/restore", id(&h)), json!({})).await; let v = table(&t, CUSTOMERS).await; assert_eq!((&f(&v, "dunning")["name"], &f(&v, "overdue")["unit"]), (&json!("Dunning level"), &json!("EUR")), "{v}");
    t.fails(Method::DELETE, "/context/systems/finance", Value::Null, 409).await; t.del("/context/systems/finance?anyway=true").await; assert_eq!(t.get("/context/systems").await["total"], 0); t.fails(Method::GET, &format!("/context/table?ref={CUSTOMERS}"), Value::Null, 404).await;
    let all = t.get("/context/history?limit=100").await; for (about, kind) in [("system:finance", "system"), (CUSTOMERS, "table"), ("outside:finance:invoices", "table"), (CUSTOMERS, "link")] { let h = all["data"].as_array().unwrap().iter().find(|x| x["about"] == about && x["kind"] == kind && x["action"] == "removed").unwrap_or_else(|| panic!("{kind} {about}: {all}")).clone(); t.post(&format!("/context-history/{}/restore", id(&h)), json!({})).await; }
    let v = table(&t, CUSTOMERS).await; assert!(v["links"].as_array().unwrap().iter().any(|l| l["other"] == "companies" && l["same"] == true) && f(&v, "standing")["meaning"] == "Whether we still deliver", "{v}");
}

#[tokio::test]
async fn descriptions_of_other_systems_keep_to_their_readers() {
    let t = boot().await; t.company("Globex").await; let link = finance(&t).await;
    // Never a way in, never nonsense.
    for (p, b) in [("/context/systems", json!({"name": "A", "link": "https://me:pw@x.example"})), ("/context/systems", json!({"name": "A", "link": "https://x.example/?api_key=1"})), ("/context/systems", json!({"name": "A", "link": "https://x.example/#access_token=1"})), ("/context/systems", json!({"name": "A", "link": "javascript:alert(1)"})), ("/context/systems", json!({"name": "", "kind": "finance"})), ("/context/systems", json!({"name": "A", "kind": "secret"})), ("/context/outside", json!({"system": "finance", "name": "B", "fields": [{"name": "x", "type": "sql"}]})), ("/context/links", json!({"from": "companies", "to": "projects", "same": true})), ("/context/links", json!({"from": CUSTOMERS, "to": "companies", "on": [{"from": "nope", "to": "name"}]}))] { let (s, v) = t.req(Method::POST, p, b.clone()).await; assert_eq!(s, 422, "{b}: {v}"); }
    t.fails(Method::POST, "/context/outside", json!({"system": "finance", "name": "Customers"}), 409).await; t.fails(Method::POST, "/context/outside", json!({"system": "ghost", "name": "X"}), 404).await;
    t.post("/context/systems", json!({"name": "Payroll", "restricted": true, "about": "Wages of everybody"})).await; t.post("/context/outside", json!({"system": "payroll", "name": "Wages", "fields": ["Gross wage"]})).await; t.post("/context/links", json!({"from": "companies", "to": "outside:payroll:wages", "name": "Paid staff"})).await; note(&t, "outside:payroll:wages", "rule", json!({"body": "Wages are secret"})).await; note(&t, "outside:payroll:wages.gross_wage", "term", json!({"title": "Grosspay", "body": "Before tax"})).await;
    let bob = t.member("bob", "member", &[]).await; t.sql(&format!("update memberships set grants = '{{crm:read,reports:read,exports:read,ontology:read}}' where user_id = '{}'", bob.user)).await; let mut said = String::new();
    for p in ["/context?detail=full", "/context/systems", "/context/table?ref=companies", "/context/lineage?ref=companies", "/context/gaps?limit=500", "/context/history?limit=200", "/context-notes", "/context/find?q=companies%20staff", "/context/export?format=json&tables=all", "/context/export?format=markdown&tables=all", "/context/export?format=csv&tables=all", "/context/export?format=osi&tables=all", "/context/export?format=unity&tables=all", "/context/export?format=dbt&tables=all"] { let (s, v) = bob.req(Method::GET, p, Value::Null).await; assert_eq!(s, 200, "{p}: {v}"); let mut v = v; if p == "/context/systems" { v["kinds"] = Value::Null; } let v = v.to_string(); for no in ["ayroll", "Wages", "wages", "wage", "Grosspay", "Paid staff"] { assert!(!v.contains(no), "{p} tells bob of {no}: {v}"); } said.push_str(&v); } assert!(said.contains(CUSTOMERS), "what isn't restricted is there");
    for r in ["/context/table?ref=outside:payroll:wages", "/context/lineage?ref=outside:payroll:wages", "/context/suggest?about=outside:payroll:wages"] { bob.fails(Method::GET, r, Value::Null, 404).await; }
    for (m, p, b) in [(Method::POST, "/context/systems".to_string(), json!({"name": "C"})), (Method::PATCH, "/context/systems/finance".into(), json!({"name": "C"})), (Method::DELETE, "/context/systems/finance?anyway=true".into(), Value::Null), (Method::POST, "/context/outside".into(), json!({"system": "finance", "name": "C"})), (Method::PATCH, format!("/context/outside/{CUSTOMERS}"), json!({"name": "C"})), (Method::DELETE, format!("/context/outside/{CUSTOMERS}"), Value::Null), (Method::POST, "/context/links".into(), json!({"from": CUSTOMERS, "to": "companies"})), (Method::DELETE, format!("/context/links/{link}"), Value::Null)] { let (s, v) = bob.req(m, &p, b).await; assert_eq!(s, 403, "{p}: {v}"); }
    // Another organisation has none of it.
    let mut o = t.fork(); o.signup("far@example.com", "Far").await; assert_eq!(o.get("/context/systems").await["total"], 0); for p in [format!("/context/outside/{CUSTOMERS}"), format!("/context/links/{link}"), "/context/systems/finance".into()] { o.fails(Method::DELETE, &p, Value::Null, 404).await; o.fails(Method::PATCH, &p, json!({"name": "C"}), 404).await; } o.post("/context/systems", json!({"name": "Finance", "key": "finance"})).await; assert_eq!(t.get("/context/systems").await["total"], 2);
    // A program may propose. It is marked, and only a person can say it is right.
    let (s, v) = by_token(&t, "/context/outside", json!({"system": "finance", "name": "Payments", "about": "Money that came in"})).await; assert_eq!(s, 201, "{v}"); let r = v["ref"].as_str().unwrap().to_string(); assert_eq!(table(&t, &r).await["origin"], "agent"); assert_eq!(by_token(&t, "/context-notes/certify", json!({"about": r})).await.0, 403); let g = t.get("/context/gaps?limit=500").await; assert!(g["data"].as_array().unwrap().iter().any(|x| x["kind"] == "unconfirmed" && x["ref"] == r.as_str()), "{g}");
}

#[tokio::test]
async fn what_a_company_uses_travels_with_it() {
    let t = boot().await; t.company("Globex").await; finance(&t).await; note(&t, CUSTOMERS, "rule", json!({"body": "Leave out blocked ones"})).await; let before = table(&t, CUSTOMERS).await;
    let fields = |v: &Value| v["fields"].as_array().unwrap().iter().map(|f| ["key", "name", "kind", "meaning", "unit", "worked_out", "required", "unique", "personal"].map(|k| f[k].clone()).to_vec()).collect::<Vec<_>>();
    for k in ["markdown", "json", "csv", "osi", "dbt", "openmetadata", "atlas", "unity"] {
        let e = t.get(&format!("/context/export?format={k}")).await; let text = e["content"].as_str().unwrap(); assert!(text.contains("Everybody we bill") && text.contains("How often we reminded them"), "{k}"); let r = t.post("/context/import", json!({"content": text, "name": "x"})).await; assert_eq!((&r["counts"]["add"], &r["counts"]["change"]), (&json!(0), &json!(0)), "{k}: {}", r["rows"].as_array().unwrap().iter().filter(|r| r["action"] == "add" || r["action"] == "change").map(|r| r.to_string()).collect::<String>());
        if !["json", "osi", "dbt", "unity"].contains(&k) { continue; } let mut o = t.fork(); o.signup(&format!("{k}2@example.com"), k).await; let r = o.post("/context/import", json!({"content": text, "name": "x"})).await; assert_eq!(o.get("/context/systems").await["total"], 0, "a look makes nothing"); assert!(r["rows"].as_array().unwrap().iter().any(|r| r["what"] == "table" && r["action"] == "add" && r["ref"] == CUSTOMERS), "{k}: {r}");
        o.post("/context/import", json!({"content": text, "name": "x", "dry_run": false, "stamp": r["stamp"]})).await; let v = table(&o, CUSTOMERS).await; let about = v["about"].as_str().unwrap(); assert_eq!((if k == "json" { about } else { about.trim_end_matches('.') }, &v["origin"]), ("Everybody we bill", &json!("import")), "{k}: {v}"); assert_eq!(at(&v, "fields", &format!("{CUSTOMERS}.dunning"))["meaning"], "How often we reminded them", "{k}");
        if k == "json" { assert_eq!((fields(&v), &v["row"], &v["also"]), (fields(&before), &before["row"], &before["also"])); assert!(v["notes"].to_string().contains("Leave out blocked") && v["links"].as_array().unwrap().iter().any(|l| l["other"] == "companies" && l["same"] == true && l["on"][0]["to"] == "vat_number"), "{v}"); let s = &o.get("/context/systems").await["data"][0]; assert_eq!((&s["name"], &s["about"], &s["link"]), (&json!("Finance system"), &json!("Books are kept here"), &json!("https://finance.example/app"))); }
        let r = o.post("/context/import", json!({"content": text, "name": "x"})).await; assert_eq!(r["counts"]["add"], 0, "{k} twice: {r}");
    }
    // A catalogue of somebody else: what isn't here can become a described system instead of being dropped.
    let far = json!({"name": "orders", "catalog_name": "shop", "schema_name": "sales", "comment": "Every order of the web shop", "columns": [{"name": "order_no", "type_text": "string", "comment": "Number on the parcel"}, {"name": "total", "type_text": "decimal(18,2)"}, {"name": "placed_at", "type_text": "timestamp"}]}); let text = json!({"tables": [far]}).to_string();
    let r = t.post("/context/import", json!({"content": text, "name": "shop.json"})).await; assert_eq!(r["unknown"], json!([{"name": "orders", "fields": 3}]), "{r}");
    let r = t.post("/context/import", json!({"content": text, "name": "shop.json", "system": "Web shop"})).await; let r = t.post("/context/import", json!({"content": text, "name": "shop.json", "system": "Web shop", "dry_run": false, "stamp": r["stamp"]})).await; assert!(r["done"]["added"].as_i64().unwrap() >= 2, "{r}"); let v = table(&t, "outside:web_shop:orders").await; let kinds: Vec<&str> = v["fields"].as_array().unwrap().iter().map(|f| f["kind"].as_str().unwrap()).collect(); assert_eq!((kinds, &v["place"], &v["origin"]), (vec!["text", "number", "datetime"], &json!("Web shop"), &json!("import")), "{v}");
    // Left out is left out, with everything that hangs on it.
    let o = { let mut o = t.fork(); o.signup("skip@example.com", "Skip").await; o }; let r = o.post("/context/import", json!({"content": text, "name": "shop.json", "system": "Web shop"})).await; let n = r["rows"].as_array().unwrap().iter().find(|r| r["what"] == "table").unwrap()["n"].clone(); o.post("/context/import", json!({"content": text, "name": "shop.json", "system": "Web shop", "dry_run": false, "stamp": r["stamp"], "skip": [n]})).await; o.fails(Method::GET, "/context/table?ref=outside:web_shop:orders", Value::Null, 404).await;
    // The first line of a list is enough, and nothing below it is kept.
    let list = "Employee no;Family name;Joined on;Hours a week\n4711;Lovelace-Private;2024-02-01;38.5\n4712;Hopper-Private;2023-05-01;40\n"; t.fails(Method::POST, "/context/import", json!({"content": list, "format": "header", "name": "Staff.csv"}), 422).await; let send = json!({"content": list, "format": "header", "name": "Staff.csv", "system": "People system", "dry_run": false}); t.post("/context/import", send).await;
    let v = t.get("/context?detail=full").await; let s = v["tables"].as_array().unwrap().iter().find(|t| t["place"] == "People system").unwrap_or_else(|| panic!("{v}")); assert_eq!(s["fields"].as_array().unwrap().len(), 4, "{s}"); assert_eq!(s["fields"][2]["kind"], "date", "{s}");
    for (at, said) in [("catalogue", v.to_string()), ("history", t.get("/context/history?limit=200").await.to_string())] { for w in ["-Private", "Lovelace", "Hopper", "4711"] { let near = said.find(w).filter(|_| said.leaks(w)).map(|i| said[i.saturating_sub(200)..].chars().take(400).collect::<String>()); assert!(near.is_none(), "{at} has {w}: {near:?}"); } }
}

#[tokio::test]
async fn many_things_change_at_once_or_none() {
    let t = boot().await; let n = note(&t, "org", "rule", json!({"body": "Old rule"})).await; let me = t.user.clone(); let many = |l: Value| json!({"changes": l});
    let v = t.post("/context/many", many(json!([{"ref": "deals", "body": "Work we may win", "synonyms": ["chances"], "owner_id": me, "certified": true}, {"ref": "deals.value", "body": "Before tax"}, {"ref": "metric:invoiced", "synonyms": ["billed"]}, {"id": id(&n), "body": "New rule"}]))).await; assert_eq!(v["changed"], 4, "{v}");
    let d = table(&t, "deals").await; assert_eq!((&d["about"], &d["owner"]["id"]), (&json!("Work we may win"), &json!(me))); assert!(d["certified"]["outdated"].is_null() && !d["certified"].is_null() && d["also"].as_array().unwrap().contains(&json!("chances")), "{d}"); assert_eq!(at(&d, "fields", "deals.value")["meaning"], "Before tax");
    let all = t.get("/context").await; assert!(all["rules"].to_string().contains("New rule") && !all["rules"].to_string().contains("Old rule")); assert_eq!(at(&all, "metrics", "metric:invoiced")["also"], json!(["billed"]));
    // One mistake and nothing is kept; the answer says where it was.
    let (s, v) = t.req(Method::POST, "/context/many", many(json!([{"ref": "deals.value", "body": "Lost"}, {"id": id(&n), "body": ""}]))).await; assert_eq!((s.as_u16(), &v["error"]["field"]), (422, &json!("changes.1.body")), "{v}"); assert_eq!(at(&table(&t, "deals").await, "fields", "deals.value")["meaning"], "Before tax");
    for (l, code) in [(json!([]), 422), (json!([{"ref": "deals", "body": "a"}, {"ref": "deals", "body": "b"}]), 422), (json!([{"body": "a"}]), 422), (json!([{"ref": "deals", "remove": true}]), 422), (json!([{"ref": "nowhere", "body": "a"}]), 404), (Value::Array((0..201).map(|i| json!({"ref": format!("deals.f{i}"), "body": "a"})).collect()), 422)] { t.fails(Method::POST, "/context/many", many(l), code).await; }
    // Every one of them has its own line in the history and goes back alone.
    let h = t.get("/context/history?about=deals.value").await; let l = h["data"].as_array().unwrap(); assert_eq!(l.len(), 1, "{h}"); let v = t.post("/context/many", many(json!([{"id": id(&n), "remove": true}]))).await; assert_eq!(v["data"][0]["removed"], true); assert!(!t.get("/context").await["rules"].to_string().contains("New rule"));
    // Rights are those of a single change: a member may read and not write, a program may propose and not agree.
    let bob = t.member("bob", "member", &[]).await; bob.fails(Method::POST, "/context/many", many(json!([{"ref": "deals", "body": "Mine"}])), 403).await; assert_eq!(by_token(&t, "/context/many", many(json!([{"ref": "deals.value", "certified": true}]))).await.0, 403); let (s, v) = by_token(&t, "/context/many", many(json!([{"ref": "deals.value", "body": "By a program"}]))).await; assert_eq!(s, 200, "{v}"); assert_eq!(at(&table(&t, "deals").await, "fields", "deals.value")["meaning_from"], "agent");
    let mut o = t.fork(); o.signup("far@example.com", "Far").await; o.fails(Method::POST, "/context/many", many(json!([{"id": id(&n), "body": "Theirs"}])), 404).await;
}

#[tokio::test]
async fn a_company_starts_from_a_few_answers() {
    let t = boot().await; let i = t.get("/context/start").await; assert_eq!(i["begun"], false); let keys = |k: &str| i[k].as_array().unwrap().iter().map(|x| x["key"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    // Everything we offer, taken at once: each business, system and figure fits its place, and nothing is skipped.
    for b in keys("businesses") { let f = t.post("/context/start", json!({"business": b, "serves": "Towns", "systems": keys("systems").iter().map(|k| json!({"key": k})).collect::<Vec<_>>(), "figures": keys("figures"), "names": {"companies": "Members, Clients"}})).await; let r = t.post("/context/import", json!({"content": f["content"], "name": f["name"]})).await; assert_eq!((&r["counts"]["skip"], &r["counts"]["unclear"]), (&json!(0), &json!(0)), "{b}: {r}"); }
    assert_eq!(t.get("/context/start").await["begun"], false, "looking keeps nothing"); let f = t.post("/context/start", json!({"business": "consulting", "does": "We plan energy supply", "serves": "Towns in the north", "names": {"companies": "Members", "ghosts": "x", "projects": "Mandates"}, "systems": [{"key": "accounting"}, {"key": "sales"}, {"name": "Field tool"}], "figures": ["invoiced", "average_invoice"], "own_figures": ["Tonnes saved"]})).await;
    let r = t.post("/context/import", json!({"content": f["content"], "name": f["name"]})).await; let done = t.post("/context/import", json!({"content": f["content"], "name": f["name"], "dry_run": false, "stamp": r["stamp"], "replace": "all"})).await; assert!(done["done"]["added"].as_i64().unwrap() > 8, "{done}");
    let c = t.get("/context").await; let words = c["words"].to_string(); assert!(words.contains("We plan energy supply. Works for: Towns in the north.") && words.contains("Tonnes saved"), "{words}"); assert!(c["rules"].to_string().contains("The figures we look at first: Invoiced, Average invoice, Tonnes saved."), "{}", c["rules"]); assert_eq!(c["systems"].as_array().unwrap().len(), 3);
    for (r, w) in [("companies", "Members"), ("projects", "Mandates")] { assert!(at(&c, "tables", r)["also"].as_array().unwrap().contains(&json!(w)), "{r}"); } let m = at(&c, "metrics", "metric:average_invoice"); assert!(m["broken"].is_null() && m["certified"].is_null(), "{m}"); t.get("/metrics/average_invoice/value").await;
    let a = table(&t, "outside:sales_system:accounts").await; assert!(a["links"].as_array().unwrap().iter().any(|l| l["other"] == "companies" && l["same"] == true) && a["notice"].is_string(), "{a}"); assert_eq!(t.get("/context/find?q=how%20many%20members%20do%20we%20have").await["tables"][0]["ref"], "companies");
    // Nobody has agreed to any of it, and it says so, until a person does.
    let g = t.get("/context/gaps?limit=500&kind=unconfirmed").await; assert!(g["total"].as_i64().unwrap() > 8, "{g}"); assert!(c["rules"].as_array().unwrap().iter().all(|r| r["unconfirmed"] == true && r["certified"].is_null()), "{}", c["rules"]); assert_eq!(t.get("/context/start").await["begun"], true);
    // The same answers again change nothing.
    let r = t.post("/context/import", json!({"content": t.post("/context/start", json!({"business": "consulting", "does": "We plan energy supply", "serves": "Towns in the north", "names": {"companies": "Members"}, "systems": [{"key": "accounting"}]})).await["content"], "name": "again"})).await; assert_eq!((&r["counts"]["add"], &r["counts"]["change"]), (&json!(0), &json!(0)), "{r}");
    // A text without the assistant: words and rules line by line.
    let f = t.post("/context/start/text", json!({"text": "# Handbook\n- Mandate (also called case): Work for one client\nTravel is never billed.\nWe started in 2009."})).await; assert_eq!(f["left"], 1); assert!(f["content"].as_str().unwrap().contains("Travel is never billed.")); t.fails(Method::POST, "/context/start/text", json!({"text": "Hello"}), 422).await; t.fails(Method::POST, "/context/start/text", json!({"text": "a".repeat(30_001)}), 422).await;
    for b in [json!({}), json!({"systems": [{"name": "  "}]})] { t.fails(Method::POST, "/context/start", b, 400).await; } for b in [json!({"business": "ghost"}), json!({"sql": "x"})] { t.fails(Method::POST, "/context/start", b, 422).await; }
    let bob = t.member("bob", "member", &[]).await; bob.fails(Method::GET, "/context/start", Value::Null, 403).await; bob.fails(Method::POST, "/context/start", json!({"does": "x"}), 403).await; bob.fails(Method::POST, "/context/start/text", json!({"text": "A: b"}), 403).await;
}
