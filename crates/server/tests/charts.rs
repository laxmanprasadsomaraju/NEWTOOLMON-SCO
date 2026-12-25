//! How charts look, which ones suit some data, and what stands out in it.
mod common;
#[path = "common/biz.rs"] mod biz;
use axum::http::Method;
use biz::id;
use common::{T, boot};
use serde_json::{Value, json};

/// Deals of nine clients: 900, 800 … 100, one each.
async fn nine(t: &T) -> Vec<Value> { let mut out = vec![]; for i in 1..=9 { let c = t.company(&format!("Client {i}")).await; t.post("/r/deals", json!({"name": format!("Deal {i}"), "value": 1000 - i * 100, "company_id": c["id"], "source": if i % 2 == 0 { "Web" } else { "Event" }})).await; out.push(c); } out }
fn ask(kind: &str, look: Value) -> Value { json!({"type": kind, "settings": {"query": {"source": "deals", "measure": "sum:value", "group_by": ["company_id"]}, "look": look}}) }
fn shown(v: &Value) -> Vec<(String, f64)> { v["data"]["rows"].as_array().unwrap().iter().map(|r| (r["company_id_label"].as_str().unwrap_or("–").to_string(), r["value"].as_f64().or_else(|| r["value"].as_str().and_then(|s| s.parse().ok())).unwrap())).collect() }

#[tokio::test]
async fn a_look_is_kept_and_checked_wherever_it_is_saved() {
    let t = boot().await; let c = t.get("/dashboards/catalog").await; let keys: Vec<&str> = c["look"]["settings"].as_array().unwrap().iter().map(|s| s["key"].as_str().unwrap()).collect(); for k in ["palette", "values", "labels.show", "legend.place", "value_axis.scale", "top", "columns", "rules"] { assert!(keys.contains(&k), "{k}"); } assert_eq!(t.get("/charts/look").await, c["look"]);
    let look = json!({"palette": "vivid", "labels": {"show": "all", "share": true}, "top": 3}); let def = |l: Value| json!({"name": "D", "look": {"palette": "calm"}, "refresh": 5, "widgets": [{"type": "bar", "settings": ask("bar", l)["settings"]}]});
    let bad = t.post("/dashboards/check", def(json!({"palete": "vivid", "labels": {"show": "al"}}))).await; let p = bad["problems"].as_array().unwrap(); assert_eq!(p.len(), 2, "{bad}"); assert!(p.iter().any(|p| p["at"] == "widgets[0].settings.look.palete" && p["message"].as_str().unwrap().contains("Did you mean `palette`"))); assert!(p.iter().any(|p| p["at"] == "widgets[0].settings.look.labels.show" && p["choices"][1] == "all"));
    let made = t.post("/dashboards/build", def(look.clone())).await; let d = &made["definition"]; assert_eq!(d["widgets"][0]["settings"]["look"], look); assert_eq!((d["look"]["palette"].as_str(), d["refresh"].as_i64()), (Some("calm"), Some(5))); let f = t.post(&format!("/dashboards/{}/figures", id(&made)), json!({})).await; assert_eq!(f["look"]["palette"], "calm");
    // The same rules when a record is written on its own.
    let w = d["widgets"][0]["id"].as_str().unwrap(); t.fails(Method::PATCH, &format!("/r/widgets/{w}"), json!({"settings": {"look": {"color": "red"}}}), 422).await; t.fails(Method::PATCH, &format!("/r/dashboards/{}", id(&made)), json!({"settings": {"look": {"palette": "x"}}}), 422).await; t.fails(Method::PATCH, &format!("/r/dashboards/{}", id(&made)), json!({"settings": {"refresh": 2}}), 422).await;
    t.fails(Method::POST, "/r/saved_reports", json!({"name": "R", "type": "bar", "settings": ask("bar", json!({"top": 0}))["settings"]}), 422).await;
    let r = t.post("/r/saved_reports", json!({"name": "R", "type": "bar", "settings": {"query": {"source": "deals", "measure": {"agg": "sum", "field": "value"}, "group_by": [{"field": "company_id"}]}, "look": {"top": 2, "columns": [{"key": "value", "label": "Worth"}]}}})).await; nine(&t).await;
    let v = t.get(&format!("/saved_reports/{}/run", id(&r))).await; assert_eq!(v["rows"].as_array().unwrap().len(), 3); assert_eq!(v["columns"][0]["label"], "Worth"); assert_eq!(v["all_columns"][1]["label"], "Total value");
}

#[tokio::test]
async fn order_and_the_largest_ones_are_the_same_for_everyone() {
    let t = boot().await; let c = nine(&t).await; let get = async |k: &str, l: Value| t.post("/dashboards/preview", ask(k, l)).await;
    let v = get("bar", json!({"top": 3})).await; assert_eq!(shown(&v), [("Client 1".into(), 900.0), ("Client 2".into(), 800.0), ("Client 3".into(), 700.0), ("Other".into(), 2100.0)]); assert_eq!(v["data"]["left"]["groups"], 6); assert_eq!(v["data"]["rows"][3]["_other"], 6);
    assert_eq!(shown(&get("bar", json!({"top": 3, "rest": "hide", "sort": "value"})).await), [("Client 3".into(), 700.0), ("Client 2".into(), 800.0), ("Client 1".into(), 900.0)]);
    let v = shown(&get("bar", json!({"sort": "name", "order": [c[4]["id"]]})).await); assert_eq!((v[0].0.as_str(), v[1].0.as_str(), v[8].0.as_str()), ("Client 5", "Client 1", "Client 9"));
    // Averages can't be added up, so the rest is worked out from its records.
    let mut q = ask("bar", json!({"top": 1})); q["settings"]["query"]["measure"] = json!("avg:value"); assert_eq!(shown(&t.post("/dashboards/preview", q).await)[1], ("Other".into(), 450.0));
    // With two groupings the rest keeps its parts.
    let mut q = ask("stacked_bar", json!({"top": 1})); q["settings"]["query"]["group_by"] = json!(["company_id", "source"]); let v = t.post("/dashboards/preview", q).await; let other: Vec<_> = v["data"]["rows"].as_array().unwrap().iter().filter(|r| r["_other"].is_number()).map(|r| (r["source"].as_str().unwrap().to_string(), r["value"].as_i64().unwrap())).collect(); assert_eq!(other.len(), 2, "{v}"); assert!(other.contains(&("Web".into(), 2000)) && other.contains(&("Event".into(), 1600)));
}

#[tokio::test]
async fn colours_stay_with_their_group_when_a_filter_changes() {
    let t = boot().await; let c = nine(&t).await; let get = async |f: Value| { let mut q = ask("donut", json!({})); q["filters"] = f; q["controls"] = json!([{"key": "client", "kind": "record", "of": "companies", "label": "Client"}]); t.post("/dashboards/preview", q).await };
    let all = get(json!({})).await; let few = get(json!({"client": [c[1]["id"], c[4]["id"]]})).await; assert_eq!(few["data"]["rows"].as_array().unwrap().len(), 2); assert_eq!(all["slots"].as_array().unwrap().len(), 8); assert_eq!(all["slots"], few["slots"]);
    assert!(t.post("/dashboards/preview", ask("bar", json!({}))).await["slots"].is_null());
}

#[tokio::test]
async fn single_values_are_spread_out_and_open_to_their_records() {
    let t = boot().await; nine(&t).await; let h = t.post("/dashboards/preview", json!({"type": "histogram", "settings": {"query": {"source": "deals", "measure": "median:value"}, "look": {"bins": 4}}})).await; let r = h["data"]["rows"].as_array().unwrap(); assert_eq!(r.iter().map(|r| r["value"].as_i64().unwrap()).sum::<i64>(), 9); assert_eq!((r[0]["from"].as_i64(), r[0]["to"].as_i64()), (Some(0), Some(200)), "{h}"); assert_eq!(h["data"]["spread"]["middle"], 500); assert_eq!(h["ask"]["query"]["source"], "deals");
    let b = t.post("/dashboards/preview", json!({"type": "box", "settings": {"query": {"source": "deals", "measure": "median:value", "group_by": ["source"]}}})).await; let e = b["data"]["rows"].as_array().unwrap().iter().find(|r| r["source"] == "Event").unwrap().clone(); assert_eq!((e["low"].as_i64(), e["value"].as_i64(), e["high"].as_i64(), e["count"].as_i64()), (Some(100), Some(500), Some(900), Some(5)), "{b}");
    assert_eq!(t.post("/dashboards/preview", json!({"type": "histogram", "settings": {"query": {"source": "deals", "measure": "median:value", "filter": {"field": "value", "op": "gt", "value": 99999}}}})).await["data"]["rows"], json!([])); let c = t.post("/dashboards/check", json!({"name": "x", "widgets": [{"type": "histogram", "settings": {"query": {"source": "deals"}}}]})).await; assert!(c["problems"][0]["message"].as_str().unwrap().contains("Name the number"), "{c}");
}

#[tokio::test]
async fn a_change_compares_with_the_period_before() {
    let t = boot().await; let a = t.company("Globex").await; let p = t.post("/r/projects", json!({"name": "Site", "company_id": a["id"]})).await; for (m, d) in [(60, "2026-03-02"), (20, "2026-02-10")] { t.post("/r/time_entries", json!({"project_id": p["id"], "minutes": m, "date": d})).await; }
    let q = |f: Value| json!({"type": "change", "settings": {"query": {"source": "time_entries", "measure": "sum:minutes", "group_by": ["project_id"]}}, "filters": f}); let v = t.post("/dashboards/preview", q(json!({"period": "custom", "from": "2026-03-01", "to": "2026-03-31"}))).await; num!(v["data"]["rows"][0]["value"], 60); num!(v["before"]["rows"][0]["value"], 20);
    let v = t.post("/dashboards/preview", q(json!({}))).await; assert_eq!(v["filters"][0]["assumed"], "last_90"); assert!(v["before"]["from"].is_string());
}

#[tokio::test]
async fn charts_are_suggested_with_a_reason_and_within_the_readers_rights() {
    let t = boot().await; assert!(t.post("/charts/suggest", json!({"query": ask("bar", json!({}))["settings"]["query"]})).await["none"].is_string()); nine(&t).await;
    let v = t.post("/charts/suggest", json!({"query": ask("bar", json!({}))["settings"]["query"]})).await; let l = v["charts"].as_array().unwrap(); assert!(l.len() >= 4); assert_eq!(l[0]["type"], "hbar", "{v}"); assert!(l.iter().all(|c| c["why"].as_str().unwrap().ends_with('.'))); assert!(v["poor"].as_array().unwrap().iter().any(|p| p["type"] == "donut" && p["why"].as_str().unwrap().contains("too many"))); assert_eq!(v["data"]["records"], 9);
    // Every one of them can be drawn as it is.
    for (from, body) in [("query", json!({"query": ask("bar", json!({}))["settings"]["query"], "limit": 20})), ("source", json!({"source": "deals", "limit": 20})), ("time", json!({"query": {"source": "deals", "group_by": ["created_at:month"]}, "limit": 20}))] { let v = t.post("/charts/suggest", body).await; assert!(!v["charts"].as_array().unwrap().is_empty(), "{from}"); let w: Vec<Value> = v["charts"].as_array().unwrap().iter().map(|c| json!({"type": c["type"], "title": c["title"], "settings": c["settings"]})).collect(); let c = t.post("/dashboards/check", json!({"name": from, "widgets": w})).await; assert_eq!(c["ok"], true, "{from}: {}", c["problems"]); }
    // An amount of time is added up, a rate per hour never is.
    let p = t.post("/r/projects", json!({"name": "Site"})).await; for d in 1..=3 { t.post("/r/time_entries", json!({"project_id": p["id"], "date": format!("2026-0{d}-03"), "minutes": 60 * d})).await; }
    let v = t.post("/charts/suggest", json!({"source": "time_entries"})).await; let said = v["charts"].as_array().unwrap().iter().map(|c| c["title"].as_str().unwrap()).collect::<Vec<_>>().join(", "); assert!(said.contains("Total time by month") && !said.contains("Total bill rate"), "{said}");
    let v = t.post("/charts/suggest", json!({"query": {"source": "time_entries", "measure": "sum:bill_rate", "group_by": ["date:month"]}})).await; assert!(v["charts"].as_array().unwrap().iter().all(|c| !["area", "waterfall", "stacked_bar"].contains(&c["type"].as_str().unwrap())), "{v}");
    t.fails(Method::POST, "/charts/suggest", json!({}), 422).await; let g = t.member("gus", "guest", &[]).await; assert_ne!(g.req(Method::POST, "/charts/suggest", json!({"source": "documents"})).await.0, 200); assert_ne!(g.req(Method::POST, "/charts/findings", json!({"type": "bar", "settings": {"query": {"source": "documents", "group_by": ["status"]}}})).await.0, 200);
}

#[tokio::test]
async fn findings_come_with_numbers_and_only_with_enough_to_go_by() {
    let t = boot().await; let a = t.company("Globex").await; let q = json!({"type": "bar", "settings": {"query": {"source": "deals", "measure": "sum:value", "group_by": ["company_id"]}}}); t.post("/r/deals", json!({"name": "Big", "value": 9000, "company_id": a["id"]})).await; let v = t.post("/charts/findings", q.clone()).await; assert_eq!((v["enough"].as_bool(), v["findings"].as_array().unwrap().len()), (Some(false), 0)); assert!(v["why"].as_str().unwrap().contains("Only one record"));
    nine(&t).await; let v = t.post("/charts/findings", q).await; assert_eq!(v["enough"], true); let f = &v["findings"][0]; assert_eq!(f["kind"], "concentration", "{v}"); assert!(f["text"].as_str().unwrap().starts_with("Globex makes up 67% of the total: 9,000.00"), "{f}"); assert!(v["caution"].as_str().unwrap().contains("don't say why"));
    // The way to the records leads to exactly that figure.
    let d = t.post("/query/drill", json!({"query": v["ask"]["query"], "path": f["path"]})).await; num!(d["value"], 9000); assert_eq!(d["count"], 1);
}

async fn with_key(t: &T, key: &str, m: Method, path: &str, b: Value) -> u16 { use tower::ServiceExt; t.router.clone().oneshot(axum::http::Request::builder().method(m).uri(format!("/api/v1{path}")).header("authorization", format!("Bearer {key}")).header("content-type", "application/json").body(axum::body::Body::from(b.to_string())).unwrap()).await.unwrap().status().as_u16() }
#[tokio::test]
async fn looking_needs_no_more_than_a_reading_key_and_links_carry_the_look() {
    let t = boot().await; let a = t.company("Globex").await; t.post("/r/deals", json!({"name": "Big", "value": 9000, "company_id": a["id"]})).await; let tok = t.post("/auth/tokens", json!({"name": "charts", "scope": "read"})).await["token"].as_str().unwrap().to_string(); let q = ask("bar", json!({}));
    for (path, body) in [("/charts/suggest", json!({"source": "deals"})), ("/charts/findings", q.clone()), ("/dashboards/preview", q.clone())] { assert_eq!(with_key(&t, &tok, Method::POST, path, body).await, 200, "{path}"); } assert_eq!(with_key(&t, &tok, Method::POST, "/r/deals", json!({"name": "No"})).await, 403);
    let d = t.post("/r/dashboards", json!({"name": "Sales", "settings": {"look": {"palette": "vivid"}}})).await; t.post("/r/widgets", json!({"dashboard_id": d["id"], "type": "donut", "title": "By client", "settings": q["settings"], "x": 0, "y": 0, "w": 6, "h": 4})).await;
    let l = t.post("/share-links", json!({"object_type": "dashboard", "object_id": id(&d)})).await; let got = t.post(&format!("/public/share/{}", l["token"].as_str().unwrap()), json!({})).await; assert_eq!(got["object"]["dashboard"]["look"]["palette"], "vivid", "{got}"); assert_eq!(got["object"]["widgets"][0]["slots"], json!([a["id"]]), "{got}");
}

#[tokio::test]
async fn a_shared_dashboard_names_only_what_it_shows() {
    let t = boot().await;
    for (n, s, v) in [("A", "Seen", 100), ("B", "Secret source", 900)] { t.post("/r/deals", json!({"name": n, "value": v, "source": s})).await; }
    let paint = json!({"Seen": "#112233", "Secret source": "#445566"});
    let d = t.post("/dashboards/build", json!({"name": "D", "look": {"values": paint}, "filters": [{"key": "source", "kind": "choice", "field": "source"}], "start_with": {"source": ["Seen"]}, "widgets": [{"type": "donut", "settings": {"query": {"source": "deals", "measure": "sum:value", "group_by": ["source"]}, "look": {"values": paint}}}]})).await;
    // Whoever may open the dashboard has both values, so that colours stay put.
    let own = t.post(&format!("/dashboards/{}/figures", id(&d)), json!({"filters": {"source": ["Seen"]}})).await; assert!(own.to_string().contains("Secret source"), "{own}");
    let l = t.post("/share-links", json!({"object_type": "dashboard", "object_id": id(&d)})).await; let got = t.post(&format!("/public/share/{}", l["token"].as_str().unwrap()), json!({})).await;
    assert!(!got.to_string().contains("Secret source"), "{got}"); let w = &got["object"]["widgets"][0]; assert_eq!(w["slots"].as_array().unwrap().len(), 2, "{got}"); assert_eq!(w["settings"]["look"]["values"], json!({"Seen": "#112233"})); assert_eq!(got["object"]["dashboard"]["look"]["values"], json!({"Seen": "#112233"}));
}
