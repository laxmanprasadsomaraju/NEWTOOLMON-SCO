//! Whole dashboards as JSON: made in one call, explained when wrong, filtered, shared and counted.
mod common;
#[path = "common/biz.rs"] mod biz;
use axum::http::Method;
use biz::id;
use common::boot;
use serde_json::{Value, json};

#[tokio::test]
async fn the_catalog_is_enough_to_make_a_dashboard() {
    let t = boot().await; let c = t.get("/dashboards/catalog").await;
    let d = t.post("/dashboards/build", c["example"].clone()).await; let def = &d["definition"]; assert_eq!(def["widgets"].as_array().unwrap().len(), 4); assert_eq!(def["filters"][1]["of"], "companies"); assert_eq!(def["widgets"][2]["filters"]["client"], false);
    // What comes out goes back in.
    let mut again = def.clone(); again["name"] = json!("Changed"); let id = d["id"].as_str().unwrap(); let r = t.put(&format!("/dashboards/{id}/definition"), again).await; assert_eq!(r["definition"]["name"], "Changed"); assert_eq!(r["definition"]["widgets"].as_array().unwrap().len(), 4);
    let f = t.get("/dashboards/catalog?source=time_entries").await; assert!(f["fields"].as_array().unwrap().iter().any(|x| x["key"] == "minutes" && x["sum"] == true)); assert_eq!(f["filters"]["period"], "date"); assert_eq!(f["filters"]["person"], "user_id");
    for s in c["sources"].as_array().unwrap() { let v = t.get(&format!("/dashboards/catalog?source={}", s["key"].as_str().unwrap())).await; assert!(!v["fields"].as_array().unwrap().is_empty(), "{s}"); }
}

#[tokio::test]
async fn mistakes_are_explained_where_they_are() {
    let t = boot().await; let one = |w: Value| json!({"name": "X", "widgets": [w]});
    for (w, at, says) in [
        (json!({"type": "barr"}), "widgets[0].type", "Did you mean `bar`"), (json!({"type": "bar", "settings": {"query": {"source": "time_entrys", "group_by": ["date:month"]}}}), "widgets[0].settings.query.source", "Did you mean `time_entries`"),
        (json!({"type": "bar", "settings": {"query": {"source": "time_entries", "measure": "sum:minuts", "group_by": ["project"]}}}), "widgets[0].settings.query.measure.field", "Did you mean `minutes`"),
        (json!({"type": "bar", "settings": {"query": {"source": "time_entries"}}}), "widgets[0].settings.query.group_by", "needs 1 grouping"), (json!({"type": "bar", "settings": {"query": {"source": "deals", "group_by": ["stage_id:month"]}}}), "widgets[0].settings.query.group_by[0].bucket", "isn't a date"),
        (json!({"type": "number", "settings": {"query": {"source": "deals"}, "colour": 1}}), "widgets[0].settings.colour", "no setting"), (json!({"type": "report", "settings": {"report": {"name": "profit"}}}), "widgets[0].settings.report.name", "no report"),
        (json!({"type": "report", "settings": {"report": {"name": "wip", "view": "number", "column": "nope"}}}), "widgets[0].settings", "no column"), (json!({"type": "number", "settings": {"query": {"source": "deals", "filter": {"field": "nope", "op": "eq", "value": 1}}}}), "widgets[0].settings", "nope"),
        (json!({"type": "list", "settings": {"source": "deals", "columns": ["valu"]}}), "widgets[0].settings.columns[0]", "Did you mean `value`"), (json!({"type": "number", "settings": {"query": {"source": "deals"}}, "filters": {"clients": "company_id"}}), "widgets[0].filters.clients", "no filter"),
    ] { let c = t.post("/dashboards/check", one(w.clone())).await; assert_eq!(c["ok"], false, "{w}"); let p = &c["problems"][0]; assert_eq!(p["at"], at, "{p}"); assert!(p["message"].as_str().unwrap().contains(says), "{p}"); t.fails(Method::POST, "/dashboards/build", one(w), 422).await; }
    assert_eq!(t.get("/r/dashboards").await["total"], 0); t.fails(Method::POST, "/dashboards/build", json!({"widgets": []}), 422).await;
}

#[tokio::test]
async fn every_ready_made_dashboard_works_and_hides_what_you_may_not_see() {
    let t = boot().await; let g = t.get("/dashboards/gallery").await; let all = g["dashboards"].as_array().unwrap(); assert!(all.len() >= 16); assert!(g["personas"].as_array().unwrap().len() >= 8, "{}", g["personas"]);
    for d in all { let key = d["key"].as_str().unwrap(); assert_eq!(d["left_out"], 0); let made = t.post("/dashboards/build", json!({"template": key})).await; assert_eq!(made["definition"]["widgets"].as_array().unwrap().len(), d["widgets"].as_array().unwrap().len(), "{key}");
        let f = t.post(&format!("/dashboards/{}/figures", made["id"].as_str().unwrap()), json!({})).await; for w in f["widgets"].as_array().unwrap() { assert!(w.get("error").is_none(), "{key}: {w}"); } }
    let ann = t.member("ann", "member", &[]).await; let g = ann.get("/dashboards/gallery").await; assert!(g["dashboards"].as_array().unwrap().iter().all(|d| d["key"] != "margin")); assert!(ann.req(Method::GET, "/dashboards/gallery/margin", Value::Null).await.0 == 404);
    let e = ann.get("/dashboards/gallery/executive").await; assert!(e["widgets"].as_array().unwrap().iter().all(|w| w["settings"]["query"]["source"] != "documents")); ann.post("/dashboards/build", json!({"template": "executive", "name": "Mine", "visibility": "private"})).await;
    assert!(t.get("/dashboards/gallery?q=signature").await["dashboards"].as_array().unwrap().iter().any(|d| d["key"] == "agreements")); assert!(!t.get("/dashboards/gallery?persona=Finance").await["dashboards"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn filters_reach_the_widgets_they_apply_to() {
    let t = boot().await; let (a, b) = (t.company("Globex").await, t.company("Initech").await); let p = t.post("/r/projects", json!({"name": "Site", "company_id": a["id"]})).await; let today = t.today().await;
    t.post("/r/time_entries", json!({"project_id": p["id"], "minutes": 60, "date": today})).await; t.post("/r/time_entries", json!({"minutes": 30, "date": "2020-01-01"})).await; for (n, c) in [("One", &a), ("Two", &b)] { t.post("/r/deals", json!({"name": n, "value": 10, "company_id": c["id"], "source": "Web"})).await; }
    let n = |title: &str, src: &str, reach: Value| json!({"type": "number", "title": title, "settings": {"query": {"source": src, "measure": if src == "time_entries" { "sum:minutes" } else { "count" }}}, "filters": reach});
    let d = t.post("/dashboards/build", json!({"name": "D", "filters": [{"key": "period", "kind": "period", "label": "Period"}, {"key": "client", "kind": "record", "of": "companies", "label": "Client"}, {"key": "from", "kind": "choice", "field": "source", "label": "Source"}], "widgets": [n("Hours", "time_entries", json!({})), n("Deals", "deals", json!({"period": false})), n("All deals", "deals", json!({"period": false, "client": false})), n("Companies", "companies", json!({"period": false})), n("Risks", "risks", json!({}))]})).await;
    let f = t.post(&format!("/dashboards/{}/figures", id(&d)), json!({"filters": {"period": "this_month", "client": [a["id"]], "from": ["Web"]}})).await; let w = &f["widgets"];
    let v = |i: usize| w[i]["data"]["rows"][0]["value"].clone(); num!(v(0), 60); num!(v(1), 1); num!(v(2), 2); num!(v(3), 1);
    assert_eq!(w[1]["filters"], json!([{"key": "client", "field": "company_id"}, {"key": "from", "field": "source"}])); assert_eq!(w[2]["left_out"], json!(["period", "client"])); assert!(w[4]["left_out"].as_array().unwrap().contains(&json!("client")));
}

#[tokio::test]
async fn a_figure_comes_with_what_was_before_and_what_is_behind() {
    let t = boot().await; let a = t.company("Globex").await; let (p, q) = (t.post("/r/projects", json!({"name": "Site", "company_id": a["id"]})).await, t.post("/r/projects", json!({"name": "App"})).await);
    for (p, m, d) in [(&p, 60, "2026-03-02"), (&p, 30, "2026-03-20"), (&q, 45, "2026-03-20"), (&p, 20, "2026-02-10")] { t.post("/r/time_entries", json!({"project_id": p["id"], "minutes": m, "date": d})).await; }
    let march = json!({"period": "custom", "from": "2026-03-01", "to": "2026-03-31"}); let w = json!({"type": "number", "settings": {"query": {"source": "time_entries", "measure": "sum:minutes"}, "compare": true, "trend": true}, "filters": march});
    let v = t.post("/dashboards/preview", w.clone()).await; num!(v["data"]["rows"][0]["value"], 135); num!(v["before"]["rows"][0]["value"], 20); assert_eq!(v["trend"]["points"].as_array().unwrap().len(), 31); num!(v["trend"]["points"][19]["value"], 75);
    let d = t.post("/query/drill", json!({"query": v["ask"]["query"]})).await; num!(d["value"], 135); assert_eq!(d["count"], 3);
    // Something clicked in one chart narrows the others wherever they know the same thing.
    let mut f = march.clone(); f["cross"] = json!([{"key": "c", "source": "time_entries", "field": "project_id", "value": p["id"]}]); let with = |mut w: Value, f: &Value| { w["filters"] = f.clone(); w };
    num!(t.post("/dashboards/preview", with(w.clone(), &f)).await["data"]["rows"][0]["value"], 90);
    let l = t.post("/dashboards/preview", with(json!({"type": "list", "settings": {"source": "projects", "columns": ["company_id"]}}), &json!({"cross": f["cross"]}))).await; assert_eq!(l["data"]["total"], 1); assert_eq!(l["data"]["rows"][0]["name"], "Site"); assert_eq!(l["data"]["rows"][0]["company_id_label"], "Globex"); assert_eq!(l["data"]["rows"][0]["_record"]["type"], "projects");
    let r = t.post("/dashboards/preview", with(json!({"type": "report", "settings": {"report": {"name": "time", "group_by": "project"}, "compare": true}}), &f)).await; num!(r["data"]["totals"]["hours"], 1.5); assert_eq!(r["ask"]["project_id"], p["id"]); assert!(r["before"]["totals"].is_object());
    assert_eq!(t.post("/dashboards/preview", with(json!({"type": "number", "settings": {"query": {"source": "time_off"}}}), &json!({"cross": f["cross"]}))).await["left_out"], json!(["c"]));
    // One more filter over the widget's own records.
    let mut n = w; n["within"] = json!({"field": "minutes", "op": "gt", "value": 40}); num!(t.post("/dashboards/preview", n).await["data"]["rows"][0]["value"], 105);
}

#[tokio::test]
async fn a_public_link_shows_what_its_maker_may_see() {
    let t = boot().await; t.company("Globex").await; let ann = t.member("ann", "manager", &[]).await; let d = ann.post("/dashboards/build", json!({"name": "Out", "widgets": [{"type": "number", "title": "Clients", "settings": {"query": {"source": "companies"}}}, {"type": "list", "settings": {"source": "companies"}}]})).await;
    let l = ann.post("/share-links", json!({"object_type": "dashboard", "object_id": d["id"]})).await; let v = t.post(&format!("/public/share/{}", l["token"].as_str().unwrap()), json!({})).await; assert_eq!(v["object"]["dashboard"]["currency"], t.get("/auth/me").await["org"]["base_currency"], "{v}"); assert!(v["object"]["dashboard"]["currency"].is_string()); let w = &v["object"]["widgets"]; num!(w[0]["data"]["rows"][0]["value"], 1); assert_eq!(w[1]["data"]["rows"][0]["name"], "Globex"); assert!(w[1]["data"]["rows"][0].get("_record").is_none(), "{w}"); assert!(w[0].get("ask").is_none());
}

#[tokio::test]
async fn looking_changing_and_sharing_are_different_rights() {
    let t = boot().await; let (ann, bob) = (t.member("ann", "member", &[]).await, t.member("bob", "manager", &[]).await); let d = ann.post("/dashboards/build", json!({"name": "Ours", "widgets": [{"type": "number", "settings": {"query": {"source": "tasks"}}}]})).await; let id = id(&d).to_string(); let at = |p: &str| format!("/dashboards/{id}{p}");
    // As before, everyone may change what everyone sees, but only its owner and admins decide who that is.
    bob.patch(&format!("/r/dashboards/{id}"), json!({"name": "Ours too"})).await; bob.fails(Method::PATCH, &format!("/r/dashboards/{id}"), json!({"visibility": "private"}), 403).await; bob.fails(Method::DELETE, &format!("/r/dashboards/{id}"), Value::Null, 403).await; bob.fails(Method::PUT, &at("/access"), json!({"everyone": "view"}), 403).await;
    ann.put(&at("/access"), json!({"everyone": "view"})).await; bob.fails(Method::PATCH, &format!("/r/dashboards/{id}"), json!({"name": "No"}), 403).await; let w = ann.get("/r/widgets").await["data"][0]["id"].as_str().unwrap().to_string();
    for (m, p, b) in [(Method::PATCH, format!("/r/widgets/{w}"), json!({"title": "x"})), (Method::DELETE, format!("/r/widgets/{w}"), Value::Null), (Method::POST, "/r/widgets".into(), json!({"dashboard_id": id, "type": "bar"})), (Method::PUT, at("/definition"), json!({"name": "x", "widgets": []})), (Method::GET, at("/opens"), Value::Null)] { bob.fails(m, &p, b, 403).await; }
    // Private, then opened up to one person and one team.
    ann.put(&at("/access"), json!({"visibility": "private"})).await; bob.fails(Method::GET, &format!("/r/dashboards/{id}"), Value::Null, 404).await; bob.fails(Method::POST, &at("/figures"), json!({}), 404).await; bob.fails(Method::GET, &at("/filter-sets"), Value::Null, 404).await; assert_eq!(bob.get("/r/widgets").await["total"], 0);
    ann.put(&at("/access"), json!({"people": [{"user_id": bob.user, "level": "view"}]})).await; assert_eq!(bob.get(&at("/access")).await["can"], json!({"edit": false, "share": false})); bob.fails(Method::PATCH, &format!("/r/widgets/{w}"), json!({"title": "x"}), 403).await;
    let team = t.post("/r/teams", json!({"name": "Leads"})).await; t.sql(&format!("insert into team_members (team_id, user_id) values ('{}', '{}')", biz::id(&team), bob.user)).await; ann.put(&at("/access"), json!({"people": [{"user_id": bob.user, "level": "view"}, {"team_id": team["id"], "level": "edit"}]})).await; bob.patch(&format!("/r/widgets/{w}"), json!({"title": "Now I can"})).await;
    ann.fails(Method::PUT, &at("/access"), json!({"people": [{"user_id": uuid::Uuid::new_v4(), "level": "view"}]}), 422).await;
    // Someone who only views never gets more.
    let vera = t.member("vera", "viewer", &[]).await; ann.put(&at("/access"), json!({"people": [{"user_id": vera.user, "level": "share"}]})).await; assert_eq!(vera.get(&at("/access")).await["mine"], "view"); vera.fails(Method::PUT, &at("/access"), json!({"everyone": "view"}), 403).await;
    // Openings, counted once in a while.
    for _ in 0..3 { let (s, _) = vera.req(Method::POST, &at("/opened"), Value::Null).await; assert_eq!(s, 204); } let o = ann.get(&at("/opens")).await; assert_eq!(o["people"][0]["name"], "vera"); assert_eq!(o["people"][0]["times"], 1); assert_eq!(o["days"].as_array().unwrap().len(), 30); vera.fails(Method::GET, &at("/opens"), Value::Null, 403).await;
}

#[tokio::test]
async fn people_keep_their_own_filters() {
    let t = boot().await; let ann = t.member("ann", "member", &[]).await; let d = t.post("/dashboards/build", json!({"name": "D", "everyone": "view"})).await; let p = format!("/dashboards/{}/filter-sets", id(&d));
    t.post(&p, json!({"name": "Ours", "choices": {"period": "this_year"}, "shared": true})).await; ann.post(&p, json!({"name": "Mine", "choices": {"period": "last_month"}, "starts": true})).await;
    let mine = ann.get(&p).await; assert_eq!(mine.as_array().unwrap().len(), 2); assert_eq!(mine[0]["name"], "Mine"); assert_eq!(mine[0]["starts"], true); let hers = t.get(&p).await; assert_eq!(hers.as_array().unwrap().len(), 1); assert_eq!(hers[0]["starts"], false);
    ann.fails(Method::POST, &p, json!({"name": "For all", "choices": {}, "shared": true}), 403).await; ann.fails(Method::DELETE, &format!("/filter-sets/{}", hers[0]["id"].as_str().unwrap()), Value::Null, 404).await; ann.post(&p, json!({"name": "Other", "choices": {}, "starts": true})).await; assert_eq!(ann.get(&p).await.as_array().unwrap().iter().filter(|s| s["starts"] == true).count(), 1);
}

#[tokio::test]
async fn me_is_whoever_is_reading() {
    let t = boot().await; let (ann, bob) = (t.member("ann", "manager", &[]).await, t.member("bob", "manager", &[]).await); let c = t.company("Globex").await; let p = t.post("/r/projects", json!({"name": "Site", "company_id": c["id"]})).await;
    for (who, m) in [(&ann, 60), (&bob, 25)] { t.post("/r/time_entries", json!({"project_id": p["id"], "user_id": who.user, "minutes": m, "date": "2026-03-02"})).await; }
    let d = ann.post("/dashboards/build", json!({"name": "Mine", "start_with": {"people": ["me"]}, "widgets": [{"type": "number", "settings": {"query": {"source": "time_entries", "measure": "sum:minutes"}}}]})).await; let at = format!("/dashboards/{}/figures", biz::id(&d));
    num!(ann.post(&at, json!({})).await["widgets"][0]["data"]["rows"][0]["value"], 60); let b = bob.post(&at, json!({})).await; num!(b["widgets"][0]["data"]["rows"][0]["value"], 25);
    num!(bob.post("/query/drill", b["widgets"][0]["ask"].clone()).await["value"], 25);
}

#[tokio::test]
async fn ready_made_dashboards_leave_no_holes() {
    let t = boot().await;
    for g in t.get("/dashboards/gallery").await["dashboards"].as_array().unwrap() {
        let d = t.get(&format!("/dashboards/gallery/{}", g["key"].as_str().unwrap())).await; let n = |v: &Value| v.as_i64().unwrap(); let mut free = std::collections::BTreeMap::<i64, i64>::new();
        for w in d["widgets"].as_array().unwrap() { for y in n(&w["y"])..n(&w["y"]) + n(&w["h"]) { *free.entry(y).or_insert(12) -= n(&w["w"]); } }
        assert!(free.values().all(|f| *f == 0), "{}: {free:?}", g["key"]); assert_eq!(free.keys().copied().collect::<Vec<_>>(), (0..free.len() as i64).collect::<Vec<_>>());
    }
}

#[tokio::test]
async fn a_funnel_follows_the_stages_and_notes_need_no_title() {
    let t = boot().await; let stages = t.get("/r/deal_stages?sort=position&limit=50").await["data"].as_array().unwrap().clone(); let (a, b) = (stages[0]["id"].clone(), stages[1]["id"].clone());
    for (n, s) in [("one", &b), ("two", &b), ("three", &a)] { t.post("/r/deals", json!({"name": n, "stage_id": s})).await; }
    let v = t.post("/dashboards/preview", json!({"type": "funnel", "settings": {"query": {"source": "deals", "measure": "count", "group_by": ["stage_id"]}}})).await; assert_eq!(v["data"]["rows"].as_array().unwrap().iter().map(|r| r["stage_id"].clone()).collect::<Vec<_>>(), [a, b]);
    let d = t.post("/dashboards/build", json!({"name": "Notes", "widgets": [{"type": "text", "settings": {"text": "# Sales"}}]})).await; assert_eq!(t.get(&format!("/dashboards/{}/definition", biz::id(&d))).await["widgets"][0]["title"].as_str().unwrap_or_default(), "");
    let c = t.req(Method::POST, "/query/drill", json!({"query": {"source": "deals", "measure": {"agg": "count"}}, "columns": ["name", "tags"], "format": "csv"})).await; assert_eq!(c.0, 200); assert!(!c.1.to_string().contains("[]"), "{}", c.1);
}
