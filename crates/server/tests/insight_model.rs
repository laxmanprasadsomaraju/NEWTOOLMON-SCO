mod common;
#[path = "common/biz.rs"] mod biz;
use axum::http::Method;
use biz::id;
use common::boot;
use serde_json::{Value, json};

#[tokio::test]
async fn queries_over_resources() {
    let t = boot().await;
    for (n, k, tags) in [("A", "client", json!(["vip", "eu"])), ("B", "client", json!(["eu"])), ("C", "supplier", json!([]))] { t.post("/r/companies", json!({"name": n, "kind": k, "tags": tags, "owner_id": t.user, "payment_terms_days": 10})).await; }
    let v = t.post("/query", json!({"source": "companies", "measure": {"agg": "count"}, "group_by": [{"field": "kind"}]})).await;
    assert_eq!(v["columns"].as_array().unwrap().iter().map(|c| c["key"].as_str().unwrap()).collect::<Vec<_>>(), ["kind", "value"]);
    assert_eq!(v["rows"][0], json!({"kind": "client", "kind_label": "Client", "value": 2}));
    let v = t.post("/query", json!({"source": "companies", "measure": {"agg": "sum", "field": "payment_terms_days"}, "group_by": [{"field": "owner_id"}, {"field": "created_at", "bucket": "month"}]})).await;
    assert_eq!(v["rows"][0]["owner_id_label"], "Owner"); num!(v["rows"][0]["value"], 30); assert_eq!(v["rows"][0]["created_at"].as_str().unwrap().len(), 7);
    let v = t.post("/query", json!({"source": "companies", "measure": {"agg": "count"}, "group_by": [{"field": "tags"}], "filter": {"field": "kind", "op": "eq", "value": "client"}, "sort": [{"field": "value", "desc": true}], "limit": 1})).await;
    assert_eq!(v["rows"], json!([{"tags": "eu", "value": 2}]));
    for q in [json!({"source": "users; drop", "measure": {"agg": "count"}}), json!({"source": "sessions", "measure": {"agg": "count"}}), json!({"source": "companies", "measure": {"agg": "sum", "field": "name"}}), json!({"source": "companies", "measure": {"agg": "count"}, "group_by": [{"field": "name) --"}]}),
        json!({"source": "companies", "measure": {"agg": "sum"}}), json!({"source": "companies", "measure": {"agg": "count"}, "group_by": [{"field": "created_at", "bucket": "fortnight"}]}), json!({"source": "companies", "measure": {"agg": "count"}, "sort": [{"field": "org_id"}]}), json!({"source": "companies", "measure": {"agg": "count"}, "filter": {"field": "org_id", "op": "eq", "value": "x"}})] {
        t.fails(Method::POST, "/query", q, 400).await;
    }
    let mut b = t.fork(); b.signup("other@example.com", "Rival").await; num!(b.post("/query", json!({"source": "companies", "measure": {"agg": "count"}})).await["rows"][0]["value"], 0);
}

#[tokio::test]
async fn queries_over_boards() {
    let t = boot().await; let m = t.member("mia", "member", &[]).await;
    let opts = json!({"options": [{"id": "todo", "label": "To do", "color": "#111111"}, {"id": "done", "label": "Done", "color": "#222222"}]});
    let b = t.board("Work", &[("state", "status", opts), ("est", "number", json!({})), ("who", "people", json!({})), ("due", "date", json!({})), ("span", "timeline", json!({})), ("ok", "checkbox", json!({})), ("calc", "formula", json!({})), ("it's", "text", json!({}))], &[
        ("One", json!({"state": "todo", "est": 2, "who": [{"type": "user", "id": t.user}, {"type": "user", "id": m.user}], "due": {"date": "2026-03-04"}, "span": {"start": "2026-03-01", "end": "2026-03-09"}, "ok": true})),
        ("Two", json!({"state": "done", "est": 5, "who": [{"type": "user", "id": t.user}], "due": {"date": "2026-04-04"}})), ("Three", json!({"state": "gone", "est": 8})), ("Four", json!({}))]).await;
    let q = async |v: Value| { let mut v = v; v["source"] = format!("board:{b}").into(); t.post("/query", v).await };
    let v = q(json!({"measure": {"agg": "sum", "field": "est"}, "group_by": [{"field": "state"}], "sort": [{"field": "value"}]})).await; let r = v["rows"].as_array().unwrap(); assert_eq!(r.len(), 4);
    let todo = r.iter().find(|x| x["state"] == "todo").unwrap(); assert_eq!((&todo["state_label"], &todo["state_color"]), (&json!("To do"), &json!("#111111")));
    let v = q(json!({"measure": {"agg": "median", "field": "cells.est"}})).await; num!(v["rows"][0]["value"], 5);
    let v = q(json!({"measure": {"agg": "count"}, "group_by": [{"field": "who"}], "filter": {"field": "who", "op": "not_empty"}})).await; assert_eq!(v["rows"][0], json!({"who": t.user, "who_label": "Owner", "value": 2}));
    let v = q(json!({"measure": {"agg": "count"}, "group_by": [{"field": "due", "bucket": "quarter"}]})).await; assert_eq!(v["rows"][0]["due"], "2026-Q1");
    let v = q(json!({"measure": {"agg": "max", "field": "span.end"}})).await; assert_eq!(v["rows"][0]["value"], "2026-03-09");
    let v = q(json!({"measure": {"agg": "count"}, "filter": {"field": "ok", "op": "eq", "value": true}})).await; num!(v["rows"][0]["value"], 1);
    let p = json!({"source": format!("board:{b}"), "measure": {"agg": "sum", "field": "calc"}}); t.fails(Method::POST, "/query", p, 400).await;
    // Restricted columns and closed boards stay closed.
    t.sql(&format!("update columns set view_restricted_to = array['{}']::uuid[] where board_id = '{b}' and key = 'est'", t.user)).await;
    let est = json!({"source": format!("board:{b}"), "measure": {"agg": "sum", "field": "est"}}); t.post("/query", est.clone()).await; m.fails(Method::POST, "/query", est, 400).await;
    let filter = json!({"source": format!("board:{b}"), "measure": {"agg": "count"}, "filter": {"field": "cells.est", "op": "gt", "value": 4}}); m.fails(Method::POST, "/query", filter, 400).await;
    t.sql(&format!("update boards set visibility = 'private' where id = '{b}'")).await; m.fails(Method::POST, "/query", json!({"source": format!("board:{b}"), "measure": {"agg": "count"}}), 404).await;
}

#[tokio::test]
async fn metrics_mean_the_same_everywhere() {
    let t = boot().await; let c = t.company("Globex").await; let today = t.today().await;
    let i = t.doc("invoice", &c, &[("Work", 1.0, 600.0, 10.0)]).await; t.act(&i, "send", Value::Null).await; t.doc("invoice", &c, &[("Draft", 1.0, 9.0, 0.0)]).await;
    let all = t.get("/r/metrics?limit=100").await; assert!(all["total"].as_i64().unwrap() >= 15);
    for m in all["data"].as_array().unwrap() {
        let k = m["key"].as_str().unwrap(); assert_eq!(m["certified"], true);
        t.get(&format!("/metrics/{k}/value")).await; t.get(&format!("/metrics/{k}/value?group_by=month&from=2026-01-01&to=2027-12-31")).await;
        for d in m["dimensions"].as_array().unwrap() { t.get(&format!("/metrics/{k}/value?group_by={}", d.as_str().unwrap())).await; }
    }
    num!(t.get("/metrics/invoiced/value").await["value"], 600); num!(t.get("/metrics/receivables/value").await["value"], 660);
    num!(t.get(&format!("/metrics/invoiced/value?from={today}&to={today}")).await["value"], 600); num!(t.get("/metrics/invoiced/value?to=2020-01-01").await["value"], 0);
    let g = t.get("/metrics/invoiced/value?group_by=company_id").await; assert_eq!(g["rows"][0]["company_id_label"], "Globex");
    t.fails(Method::GET, "/metrics/invoiced/value?group_by=intro", Value::Null, 400).await; t.fails(Method::GET, "/metrics/nope/value", Value::Null, 404).await;
    let mk = |key: &str, m: Value, dims: Value| json!({"key": key, "name": "Mine", "source": "companies", "measure": m, "dimensions": dims});
    t.fails(Method::POST, "/r/metrics", mk("x", json!({"agg": "sum", "field": "nope"}), json!([])), 422).await; t.fails(Method::POST, "/r/metrics", mk("x", json!({"agg": "count"}), json!(["nope"])), 422).await; t.fails(Method::POST, "/r/metrics", mk("Bad key", json!({"agg": "count"}), json!([])), 422).await;
    t.post("/r/metrics", mk("clients_now", json!({"agg": "count"}), json!(["kind"]))).await; num!(t.get("/metrics/clients_now/value").await["value"], 1);
    // A metric never shows more than its reader may see.
    t.member("mia", "member", &[]).await.fails(Method::GET, "/metrics/invoiced/value", Value::Null, 403).await;
}

#[tokio::test]
async fn ontology_links_and_graph() {
    let t = boot().await; let m = t.member("mia", "member", &["ontology:write"]).await;
    let ty = t.post("/r/object_types", json!({"key": "machine", "name": "Machine", "properties": [{"key": "serial", "name": "Serial", "type": "text"}]})).await;
    let press = t.post("/r/object_types", json!({"key": "press", "name": "Press", "parent_key": "machine"})).await;
    for (k, v) in [("key", json!("company")), ("key", json!("Bad Key"))] { let mut b = json!({"name": "X"}); b[k] = v; t.fails(Method::POST, "/r/object_types", b, 422).await; }
    t.fails(Method::PATCH, &format!("/r/object_types/{}", id(&ty)), json!({"parent_key": "press"}), 422).await; // a loop
    let b = t.board("Presses", &[("power", "number", json!({})), ("who", "people", json!({}))], &[("P1", json!({"power": 5})), ("P2", json!({}))]).await;
    t.sql(&format!("update boards set object_type_id = '{}' where id = '{b}'", id(&press))).await; let (p1, p2) = (t.item("P1").await, t.item("P2").await);
    let o = t.get("/ontology").await; let obj = |k: &str| o["objects"].as_array().unwrap().iter().find(|x| x["key"] == k).unwrap().clone();
    assert_eq!(obj("press")["count"], 2); assert!(obj("press")["properties"].to_string().contains("power")); assert_eq!(obj("company")["source"], "companies");
    let has = |k: &str| o["links"].as_array().unwrap().iter().any(|l| l["key"] == k); assert!(has("contact.company_id") && has("item.board_id") && has("press.who"));
    let ld = t.get("/ontology/export").await; assert!(ld["@graph"].as_array().unwrap().iter().any(|x| x["@id"] == "ks:press" && x["rdfs:subClassOf"]["@id"] == "ks:machine")); assert!(t.get("/ontology/export?format=json").await["objects"].is_array());

    let lt = t.post("/r/link_types", json!({"key": "leased_to", "name": "Leased to", "inverse_name": "Leases", "from_type": "machine", "to_type": "company", "cardinality": "many_one"})).await;
    t.fails(Method::POST, "/r/link_types", json!({"key": "bad", "name": "x", "inverse_name": "y", "from_type": "ghost", "to_type": "company"}), 422).await;
    let (c1, c2) = (t.company("Globex").await, t.company("Initech").await);
    let link = |from: &str, to: &Value| json!({"type_key": "leased_to", "from_type": "press", "from_id": from, "to_type": "company", "to_id": to["id"]});
    let l = t.post("/r/links", link(&p1, &c1)).await; t.fails(Method::POST, "/r/links", link(&p1, &c2), 409).await; t.post("/r/links", link(&p2, &c1)).await;
    let mut bad = link(&p1, &c1); bad["to_id"] = json!(uuid::Uuid::new_v4()); t.del(&format!("/r/links/{}", id(&l))).await; t.fails(Method::POST, "/r/links", bad, 422).await;
    let mut bad = link(&p1, &c1); bad["type_key"] = json!("ghost"); t.fails(Method::POST, "/r/links", bad, 422).await; let mut bad = link(&p1, &c1); bad["from_type"] = json!("contact"); t.fails(Method::POST, "/r/links", bad, 422).await;
    // Racing for the one place left.
    let (a, z) = tokio::join!(t.req(Method::POST, "/r/links", link(&p1, &c1)), t.req(Method::POST, "/r/links", link(&p1, &c2))); assert_ne!(a.0.is_success(), z.0.is_success(), "{} {}", a.1, z.1);
    t.fails(Method::DELETE, &format!("/r/link_types/{}", id(&lt)), Value::Null, 409).await; t.fails(Method::DELETE, &format!("/r/object_types/{}", id(&press)), Value::Null, 409).await;

    let ct = t.post("/r/contacts", json!({"first_name": "Ada", "company_id": c1["id"]})).await; let q = t.doc("quote", &c1, &[]).await;
    let g = t.get(&format!("/graph/company/{}?depth=2", id(&c1))).await; let ids = |g: &Value| g["nodes"].as_array().unwrap().iter().map(|n| n["id"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    { let n = &g["nodes"][0]; assert_eq!((&n["id"], &n["type"], &n["title"], &n["url"]), (&c1["id"], &json!("company"), &json!("Globex"), &json!(format!("/companies/{}", id(&c1))))); } for x in [id(&ct), id(&q), &p2, &b] { assert!(ids(&g).contains(&x.to_string()), "{x} missing in {g}"); }
    assert_eq!(g["nodes"].as_array().unwrap().iter().find(|x| x["id"] == *p2).unwrap()["type"], "press");
    let e = g["edges"].as_array().unwrap(); assert!(e.iter().any(|e| e["from"] == *p2 && e["to"] == c1["id"] && e["key"] == "leased_to" && e["name"] == "Leased to")); assert!(e.iter().all(|e| ids(&g).contains(&e["from"].as_str().unwrap().to_string()) && ids(&g).contains(&e["to"].as_str().unwrap().to_string())));
    // Someone without finance access or the board sees neither, nor any trace of them.
    t.sql(&format!("update boards set visibility = 'private' where id = '{b}'")).await;
    let g = m.get(&format!("/graph/company/{}?depth=3", id(&c1))).await; for x in [id(&q), &p2, &b] { assert!(!g.to_string().contains(x), "{g}"); } assert!(ids(&g).contains(&id(&ct).to_string()));
    m.fails(Method::GET, &format!("/graph/document/{}", id(&q)), Value::Null, 404).await; m.fails(Method::GET, &format!("/graph/press/{p2}"), Value::Null, 404).await;
    assert!(!m.get("/ontology").await["objects"].as_array().unwrap().iter().any(|o| o["key"] == "document"));
    m.fails(Method::POST, "/r/links", link(&p2, &c2), 422).await;
}
