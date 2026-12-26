//! Questions with several figures, plain rows, fields through links, filters on both sides and subtotals. Nobody learns more than they may see.
mod common;
#[path = "common/biz.rs"] mod biz;
use axum::http::Method;
use biz::id;
use common::{T, boot};
use serde_json::{Value, json};

async fn ask(t: &T, q: Value) -> Value { t.post("/query", q).await }
fn rows(v: &Value) -> Vec<Value> { v["rows"].as_array().unwrap().clone() }
/// Each row as "label or value/figure/figure".
fn lines(v: &Value, group: &str) -> Vec<String> { rows(v).iter().map(|r| { let l = &r[format!("{group}_label")]; let l = if l.is_null() { &r[group] } else { l }; std::iter::once(l.as_str().map_or(l.to_string(), String::from)).chain((1..9).map(|i| r[if i == 1 { "value".into() } else { format!("value_{i}") }].clone()).take_while(|v| !v.is_null()).map(|v| biz::n(&v).to_string())).collect::<Vec<_>>().join("/") }).collect() }

/// Two clients with owners of their own, three projects, time on each.
async fn world(t: &T) -> (Value, Value, T) {
    let ann = t.member("ann", "member", &[]).await;
    let a = t.post("/r/companies", json!({"name": "Globex", "owner_id": ann.user, "industry": "Energy", "credit_limit": 500})).await; let b = t.post("/r/companies", json!({"name": "Initech", "owner_id": t.user, "industry": "Software"})).await;
    for (name, c, h, m, amount) in [("Site", &a, 10, 120, 1000), ("App", &a, 20, 60, 3000), ("Care", &b, 5, 30, 500)] {
        let p = t.post("/r/projects", json!({"name": name, "company_id": c["id"], "budget_hours": h, "budget_amount": amount, "start_date": "2026-03-01", "due_date": if name == "Care" { "2026-02-01" } else { "2026-04-01" }})).await;
        for billable in [true, false] { t.post("/r/time_entries", json!({"project_id": p["id"], "company_id": c["id"], "minutes": if billable { m } else { 10 }, "date": "2026-03-05", "billable": billable, "note": if billable { json!("did it") } else { Value::Null }})).await; }
    }
    t.post("/r/projects", json!({"name": "Inside", "budget_hours": 1})).await;
    (a, b, ann)
}

#[tokio::test]
async fn several_figures_and_the_old_single_one() {
    let t = boot().await; world(&t).await; let g = json!(["project_id"]);
    let old = ask(&t, json!({"source": "time_entries", "measure": {"agg": "sum", "field": "minutes"}, "group_by": g})).await;
    assert_eq!(old["columns"], json!([{"key": "project_id", "label": "Project"}, {"key": "value", "label": "Total time", "format": "minutes"}]));
    let new = ask(&t, json!({"source": "time_entries", "measures": ["sum:minutes", {"agg": "avg", "field": "minutes", "label": "Mean", "format": "number"}, "count", {"field": "note"}], "group_by": g})).await;
    assert_eq!(lines(&new, "project_id"), ["Site/130/65/2/1", "App/70/35/2/1", "Care/40/20/2/1"]);
    assert_eq!(new["columns"][1], json!({"key": "value", "label": "Total time", "format": "minutes", "agg": "sum", "field": "minutes"})); assert_eq!((new["columns"][2]["label"].as_str(), new["columns"][2]["format"].as_str(), new["columns"][4]["agg"].as_str()), (Some("Mean"), Some("number"), Some("count")));
    for (a, b) in rows(&old).iter().zip(rows(&new)) { assert_eq!((&a["project_id"], &a["value"]), (&b["project_id"], &b["value"])); }
    // A field without a way to add it up: numbers are summed, the rest is counted.
    let by = ask(&t, json!({"source": "projects", "measures": ["budget_hours", "name"], "group_by": ["company_id"]})).await; assert_eq!(lines(&by, "company_id"), ["Globex/30/2", "Initech/5/1", "Empty/1/1"]);
    let e = t.fails(Method::POST, "/query", json!({"source": "projects", "measures": ["sum:name"], "group_by": ["company_id"]}), 400).await; assert!(e.to_string().contains("can't be measured with sum"), "{e}");
    t.fails(Method::POST, "/query", json!({"source": "projects"}), 400).await;
}

#[tokio::test]
async fn plain_rows_with_the_columns_you_choose() {
    let t = boot().await; world(&t).await;
    let v = ask(&t, json!({"source": "projects", "measures": [{"field": "name", "label": "Job"}, "company_id", "company_id.industry", "budget_hours"], "sort": ["-budget_hours"], "limit": 3})).await;
    assert_eq!(v["plain"], true); assert_eq!(v["count"], 4); let r = rows(&v); assert_eq!(r.len(), 3);
    assert_eq!((r[0]["name"].as_str(), r[0]["company_id_label"].as_str(), r[0]["company_id.industry"].as_str()), (Some("App"), Some("Globex"), Some("Energy"))); assert_eq!(r[0]["_record"]["type"], "projects");
    assert_eq!(v["columns"][0]["label"], "Job"); assert_eq!(v["columns"][2]["label"], "Company › Industry");
    // Empty ones first or last, on a field that isn't shown.
    let first = |s: &str| json!({"source": "projects", "measures": ["name"], "sort": [s]}); assert_eq!(rows(&ask(&t, first("due_date:first")).await)[0]["name"], "Inside"); assert_eq!(rows(&ask(&t, first("-due_date")).await)[3]["name"], "Inside");
    assert_eq!(rows(&ask(&t, json!({"source": "projects", "measures": ["name"], "sort": [{"field": "due_date", "desc": true, "empty": "first"}]})).await)[0]["name"], "Inside");
}

#[tokio::test]
async fn fields_through_links_never_multiply_rows() {
    let t = boot().await; let (_, _, ann) = world(&t).await;
    let v = ask(&t, json!({"source": "time_entries", "measures": ["sum:minutes", "count"], "group_by": ["project_id.company_id.owner_id"]})).await; assert_eq!(v["columns"][0]["label"], "Project › Company › Owner"); assert_eq!(rows(&v)[0]["project_id.company_id.owner_id"], json!(ann.user)); assert_eq!(rows(&v).iter().map(|r| r["value"].clone()).collect::<Vec<_>>(), [json!(200), json!(40)]);
    let all = ask(&t, json!({"source": "time_entries", "measures": ["sum:minutes", "count", "sum:project_id.budget_hours"]})).await; assert_eq!((biz::n(&all["rows"][0]["value"]), biz::n(&all["rows"][0]["value_2"]), biz::n(&all["rows"][0]["value_3"])), (240.0, 6.0, 70.0));
    let f = |op: &str, v: Value| json!({"source": "projects", "measures": ["count"], "filter": {"field": "company_id.owner_id", "op": op, "value": v}}); assert_eq!(ask(&t, f("in", json!([ann.user]))).await["rows"][0]["value"], 2); assert_eq!(ask(&t, f("empty", Value::Null)).await["rows"][0]["value"], 1);
    // Sorted by the name behind the link, and by a figure through one.
    let s = ask(&t, json!({"source": "projects", "measures": ["count"], "group_by": ["company_id.industry"], "sort": ["company_id.industry"]})).await; assert_eq!(lines(&s, "company_id.industry"), ["Energy/2", "Software/1", "null/1"]);
    // Every date, status and period works on the other side as well.
    let s = ask(&t, json!({"source": "time_entries", "measures": ["count"], "group_by": ["project_id.due_date:month", "project_id.status"]})).await; assert_eq!(rows(&s).len(), 2);
    let e = t.fails(Method::POST, "/query", json!({"source": "projects", "measures": ["count"], "group_by": ["company_id.shoe_size"]}), 400).await; assert!(e.to_string().contains("Unknown field `company_id.shoe_size`"));
    t.fails(Method::POST, "/query", json!({"source": "projects", "measures": ["count"], "group_by": ["company_id.parent_id.parent_id.parent_id.name"]}), 400).await;
}

#[tokio::test]
async fn a_status_of_ones_own_is_found_through_a_link() {
    let t = boot().await; world(&t).await; let s = t.post("/r/project_statuses", json!({"name": "Waiting", "counts_as": "on_hold", "color": "#aa0000"})).await; let p = t.get("/r/projects?q=Care").await["data"][0].clone(); t.patch(&format!("/r/projects/{}", id(&p)), json!({"status_id": s["id"]})).await;
    let v = ask(&t, json!({"source": "time_entries", "measures": ["count"], "group_by": ["project_id.status"]})).await; assert!(rows(&v).iter().any(|r| r["project_id.status_label"] == "Waiting"), "{v}");
    for want in [json!("on_hold"), s["id"].clone()] { let v = ask(&t, json!({"source": "time_entries", "measures": ["count"], "filter": {"field": "project_id.status", "op": "eq", "value": want}})).await; assert_eq!(v["rows"][0]["value"], 2, "{want}"); }
}

/// Every way a value could be learned: shown, grouped, measured, filtered, sorted, in plain rows and in the records behind a figure.
async fn closed(t: &T, source: &str, field: &str) {
    for q in [json!({"measures": ["count"], "group_by": [field]}), json!({"measures": [{"agg": "max", "field": field}]}), json!({"measures": ["count"], "filter": {"field": field, "op": "gt", "value": 1}}), json!({"measures": ["count"], "filter": {"field": "id", "op": "ne", "value": {"field": field}}}), json!({"measures": [field]}), json!({"measures": ["id"], "sort": [field]}), json!({"measures": ["count"], "path": [{"field": field, "value": 1}]})] {
        let mut q = q; q["source"] = json!(source); let e = t.fails(Method::POST, "/query", q.clone(), 400).await; assert!(e.to_string().contains(&format!("`{field}`")), "{q}: {e}");
    }
    let q = json!({"source": source, "measures": ["count"]}); for ask in [json!({"columns": [field]}), json!({"sort": field}), json!({"filter": {"field": field, "op": "not_empty"}}), json!({"group_by": field})] { let mut b = ask; b["query"] = q.clone(); t.fails(Method::POST, "/query/drill", b, 400).await; }
}

#[tokio::test]
async fn money_behind_a_link_stays_hidden_without_finance() {
    let t = boot().await; let (_, _, ann) = world(&t).await;
    closed(&ann, "time_entries", "project_id.budget_amount").await; closed(&ann, "projects", "budget_amount").await;
    // What isn't money is open, and the same question works for someone who sees it all.
    ask(&ann, json!({"source": "time_entries", "measures": ["max:project_id.budget_hours"]})).await; assert_eq!(biz::n(&ask(&t, json!({"source": "time_entries", "measures": ["max:project_id.budget_amount"]})).await["rows"][0]["value"]), 3000.0);
}

#[tokio::test]
async fn a_table_someone_has_no_access_to_ends_the_way() {
    let t = boot().await; world(&t).await; let bob = t.member("bob", "member", &[]).await; let b = t.post("/org/bundles", json!({"name": "Hours only", "reach": "all", "grants": ["work:read", "projects:read", "time:read"]})).await; t.put(&format!("/org/members/{}/bundles", bob.user), json!({"bundle_ids": [b["id"]]})).await;
    let (s, _) = bob.req(Method::GET, "/r/companies", Value::Null).await; if s.as_u16() == 200 { panic!("bob reads clients, so this proves nothing"); }
    closed(&bob, "projects", "company_id.industry").await; closed(&bob, "projects", "company_id.owner_id.name").await;
}

#[tokio::test]
async fn records_out_of_reach_are_as_if_there_were_none() {
    let t = boot().await; let (a, b, _) = world(&t).await; let cy = t.member("cy", "member", &[]).await;
    // Sees one client and what belongs to it. A project of the other they are on by name still says nothing about its client.
    let bundle = t.post("/org/bundles", json!({"name": "One client", "reach": "assigned", "company_ids": [a["id"]], "grants": ["crm:read", "projects:read", "time:read", "work:read"]})).await; t.put(&format!("/org/members/{}/bundles", cy.user), json!({"bundle_ids": [bundle["id"]]})).await;
    let v = ask(&cy, json!({"source": "projects", "measures": ["count"], "group_by": ["company_id.name"]})).await; assert_eq!(lines(&v, "company_id.name"), ["Globex/2"]);
    let care = t.get("/r/projects?q=Care").await["data"][0].clone(); let d = t.post("/r/deals", json!({"name": "Renewal", "company_id": b["id"], "value": 777, "owner_id": t.user})).await; t.patch(&format!("/r/projects/{}", id(&care)), json!({"deal_id": d["id"]})).await; t.post("/r/project_members", json!({"project_id": care["id"], "user_id": cy.user})).await;
    let v = ask(&cy, json!({"source": "projects", "measures": ["sum:deal_id.value", "count:deal_id.name", "count"], "group_by": ["deal_id.name"]})).await; assert_eq!(lines(&v, "deal_id.name"), ["null/0/0/3"], "{v}");
    for op in [json!({"field": "deal_id.value", "op": "gt", "value": 1}), json!({"field": "deal_id.name", "op": "contains", "value": "Ren"})] { assert_eq!(ask(&cy, json!({"source": "projects", "measures": ["count"], "filter": op})).await["rows"][0]["value"], 0); assert_eq!(ask(&t, json!({"source": "projects", "measures": ["count"], "filter": op})).await["rows"][0]["value"], 1); }
}

#[tokio::test]
async fn a_client_login_another_organisation_and_an_agent() {
    let t = boot().await; let (_, _, _) = world(&t).await;
    let guest = t.member("guest", "guest", &[]).await; let (s, _) = guest.req(Method::POST, "/query", json!({"source": "projects", "measures": ["company_id.name"]})).await; assert!(s.as_u16() >= 400);
    let mut other = t.fork(); other.signup("else@example.org", "Else").await; let v = ask(&other, json!({"source": "projects", "measures": ["count"], "group_by": ["company_id.name"]})).await; assert!(rows(&v).iter().all(|r| r["company_id.name"].is_null() || !["Globex", "Initech"].contains(&r["company_id.name"].as_str().unwrap())), "{v}");
}

#[tokio::test]
async fn filters_on_fields_and_figures() {
    let t = boot().await; world(&t).await; let q = |f: Value| json!({"source": "projects", "measures": ["count"], "filter": f}); let c = |f: Value| { let q = q(f); let t = &t; async move { ask(t, q).await["rows"][0]["value"].as_i64().unwrap() } };
    // One field against another.
    assert_eq!(c(json!({"field": "due_date", "op": "lt", "value": {"field": "start_date"}})).await, 1); assert_eq!(c(json!({"field": "company_id.owner_id", "op": "eq", "value": {"field": "created_by"}})).await, 1); t.fails(Method::POST, "/query", q(json!({"field": "due_date", "op": "lt", "value": {"field": "budget_hours"}})), 400).await;
    let cond = json!([{"field": "budget_hours", "op": "gt", "value": 6}, {"field": "company_id.industry", "op": "eq", "value": "Energy"}, {"field": "name", "op": "eq", "value": "Inside"}]);
    assert_eq!(c(json!({"where": cond, "logic": "(A and B) or C"})).await, 3); assert_eq!(c(json!({"where": cond, "logic": "A and B and not C"})).await, 2); let e = t.fails(Method::POST, "/query", q(json!({"where": cond, "logic": "(A and B"})), 400).await; assert!(e.to_string().contains("bracket is missing"));
    // After grouping.
    let h = |h: Value| json!({"source": "time_entries", "measures": ["sum:minutes", "count"], "group_by": ["project_id"], "having": h});
    assert_eq!(lines(&ask(&t, h(json!({"field": "sum:minutes", "op": "gt", "value": 50}))).await, "project_id"), ["Site/130/2", "App/70/2"]); assert_eq!(lines(&ask(&t, h(json!({"field": "value", "op": "lte", "value": 70}))).await, "project_id"), ["App/70/2", "Care/40/2"]);
    assert_eq!(rows(&ask(&t, h(json!({"field": "value", "op": "lt", "value": {"field": "value_2"}}))).await).len(), 0); t.fails(Method::POST, "/query", h(json!({"field": "avg:minutes", "op": "gt", "value": 1})), 400).await;
}

#[tokio::test]
async fn sorting_top_and_names_of_ones_own() {
    let t = boot().await; world(&t).await;
    let v = ask(&t, json!({"source": "projects", "measures": ["count", "sum:budget_hours"], "group_by": [{"field": "company_id", "label": "Customer", "names": {"": "Our own"}}], "sort": ["sum:budget_hours"], "limit": 2})).await; assert_eq!(lines(&v, "company_id"), ["Our own/1/1", "Initech/1/5"]); assert_eq!(v["columns"][0]["label"], "Customer");
    let by = |s: &str| json!({"source": "projects", "measures": ["count"], "group_by": ["company_id"], "sort": [s]}); assert_eq!(lines(&ask(&t, by("-company_id")).await, "company_id"), ["Initech/1", "Globex/2", "Empty/1"]); assert_eq!(lines(&ask(&t, by("company_id:first")).await, "company_id")[0], "Empty/1");
    let p = ask(&t, json!({"source": "projects", "measures": ["name", {"field": "status", "names": {"planned": "Soon"}}]})).await; assert!(rows(&p).iter().all(|r| r["status"] != "planned" || r["status_label"] == "Soon"));
}

#[tokio::test]
async fn subtotals_come_from_the_records() {
    let t = boot().await; world(&t).await; let q = json!({"source": "time_entries", "measures": ["sum:minutes", "avg:minutes"], "group_by": ["company_id", "project_id"], "subtotals": true});
    let v = ask(&t, q.clone()).await; let s = v["subtotals"].as_array().unwrap(); assert_eq!((s.len(), s[0]["_level"].as_i64(), biz::n(&s[0]["value"]), biz::n(&s[0]["value_2"])), (3, Some(0), 240.0, 40.0)); let g = s.iter().find(|x| x["company_id_label"] == "Globex").unwrap(); assert_eq!((biz::n(&g["value"]), biz::n(&g["value_2"])), (200.0, 50.0));
    // Only of the lines that are left.
    let mut h = q; h["having"] = json!({"field": "value", "op": "gt", "value": 100}); let v = ask(&t, h).await; assert_eq!(biz::n(&v["subtotals"][0]["value"]), 130.0);
}

#[tokio::test]
async fn the_records_behind_one_of_several_figures() {
    let t = boot().await; world(&t).await; let q = json!({"source": "time_entries", "measures": ["sum:minutes", {"field": "note", "agg": "count"}], "group_by": ["project_id.company_id.industry"]});
    let d = t.post("/query/drill", json!({"query": q, "measure": "value_2", "path": [{"field": "project_id.company_id.industry", "value": "Energy"}], "columns": ["note", "project_id", "project_id.company_id"]})).await; assert_eq!((d["value"].as_i64(), d["count"].as_i64()), (Some(2), Some(2))); assert_eq!(d["rows"][0]["project_id.company_id_label"], "Globex");
    let d = t.post("/query/drill", json!({"query": q, "path": [{"field": "project_id.company_id.industry", "value": "Energy"}]})).await; assert_eq!((biz::n(&d["value"]), d["count"].as_i64()), (200.0, Some(4)));
}
