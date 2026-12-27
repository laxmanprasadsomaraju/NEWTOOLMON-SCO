//! Folders and lists of dashboards and reports, and who may do what with a report. A folder must never open what lies in it.
mod common;
#[path = "common/biz.rs"] mod biz;
use axum::http::Method;
use biz::id;
use common::{T, boot};
use serde_json::{Value, json};

async fn report(t: &T, name: &str, vis: &str) -> String { let r = t.post("/saved_reports", json!({"name": name, "type": "number", "visibility": vis, "settings": {"query": {"source": "deals"}}})).await; id(&r).to_string() }
async fn dash(t: &T, name: &str, vis: &str) -> String { let r = t.post("/dashboards/build", json!({"name": name, "visibility": vis, "widgets": []})).await; id(&r).to_string() }
async fn folder(t: &T, b: Value) -> String { id(&t.post("/report-folders", b).await).to_string() }
async fn put(t: &T, f: Option<&str>, l: &[(&str, &str)]) -> Value { t.post("/pages/batch", json!({"action": "move", "folder_id": f, "items": l.iter().map(|(k, i)| json!({"kind": k, "id": i})).collect::<Vec<_>>()})).await }
fn names(v: &Value) -> Vec<String> { v["data"].as_array().unwrap().iter().map(|x| x["name"].as_str().unwrap().to_string()).collect() }

#[tokio::test]
async fn reports_have_the_same_access_as_dashboards() {
    let t = boot().await; let (ann, max, vic) = (t.member("ann", "member", &["crm:write"]).await, t.member("max", "member", &["crm:write"]).await, t.member("vic", "viewer", &["crm:read"]).await); let r = report(&ann, "Hers", "private").await; let at = format!("/saved_reports/{r}"); let acc = format!("{at}/access");
    // Private is private, also for those who run the place.
    for w in [&t, &max, &vic] { w.fails(Method::GET, &format!("/r{at}"), Value::Null, 404).await; w.fails(Method::GET, &acc, Value::Null, 404).await; } for w in [&t, &max] { w.fails(Method::PUT, &acc, json!({"visibility": "main"}), 404).await; }
    ann.put(&acc, json!({"people": [{"user_id": max.user, "level": "view"}, {"user_id": vic.user, "level": "share"}]})).await; max.get(&format!("{at}/run")).await; assert_eq!(max.get(&acc).await["mine"], "view"); assert_eq!(vic.get(&acc).await["mine"], "view", "who only views never gets more");
    for (m, p, b) in [(Method::PATCH, at.clone(), json!({"name": "x"})), (Method::PATCH, format!("/r{at}"), json!({"name": "x"})), (Method::PUT, acc.clone(), json!({"everyone": "share"})), (Method::DELETE, format!("/r{at}"), Value::Null), (Method::GET, format!("/history/saved_report/{r}"), Value::Null), (Method::POST, "/share-links".into(), json!({"object_type": "saved_report", "object_id": r}))] { assert_eq!(max.req(m, &p, b).await.0, 403, "{p}"); }
    ann.put(&acc, json!({"people": [{"user_id": max.user, "level": "edit"}]})).await; max.patch(&at, json!({"name": "Ours"})).await; max.fails(Method::PATCH, &at, json!({"visibility": "main"}), 403).await; max.fails(Method::PATCH, &format!("/r{at}"), json!({"everyone": "share"}), 403).await; max.fails(Method::POST, "/share-links", json!({"object_type": "saved_report", "object_id": r}), 403).await; max.fails(Method::DELETE, &format!("/r{at}"), Value::Null, 403).await; vic.fails(Method::GET, &format!("/r{at}"), Value::Null, 404).await;
    // For all, looking only; then with sharing.
    ann.put(&acc, json!({"visibility": "main", "everyone": "view", "people": []})).await; max.get(&format!("/r{at}")).await; max.fails(Method::PATCH, &at, json!({"name": "x"}), 403).await; ann.put(&acc, json!({"everyone": "share"})).await; assert_eq!(max.get(&acc).await["mine"], "share");
    let g = t.member("gus", "guest", &[]).await; assert!(!g.req(Method::GET, &format!("/r{at}"), Value::Null).await.0.is_success()); let mut other = t.fork(); other.signup("else@example.com", "Other").await; other.fails(Method::GET, &acc, Value::Null, 404).await; let e = other.user.clone(); ann.fails(Method::PUT, &acc, json!({"people": [{"user_id": e, "level": "view"}]}), 422).await; ann.fails(Method::PUT, &acc, json!({"people": [{"user_id": g.user, "level": "view"}]}), 422).await;
    ann.fails(Method::PUT, &acc, json!({"everyone": "none"}), 422).await;
    // Teams, and dashboards that everyone may share.
    let team = t.post("/r/teams", json!({"name": "North"})).await; t.sql(&format!("insert into team_members (team_id, user_id) values ('{}', '{}')", id(&team), max.user)).await; let mine = report(&ann, "For the team", "private").await; ann.put(&format!("/saved_reports/{mine}/access"), json!({"people": [{"team_id": id(&team), "level": "edit"}]})).await; assert_eq!(max.get(&format!("/saved_reports/{mine}/access")).await["mine"], "edit");
    let d = dash(&ann, "D", "main").await; ann.put(&format!("/dashboards/{d}/access"), json!({"everyone": "share"})).await; assert_eq!(max.get(&format!("/dashboards/{d}/access")).await["mine"], "share");
}

#[tokio::test]
async fn a_folder_opens_nothing() {
    let t = boot().await; let (ann, max) = (t.member("ann", "member", &["crm:write"]).await, t.member("max", "member", &["crm:write"]).await);
    let f = folder(&ann, json!({"name": "Clients", "visibility": "main", "everyone": "edit"})).await; let sub = folder(&ann, json!({"name": "North", "parent_id": f})).await; let (open, hush, d) = (report(&ann, "Open one", "main").await, report(&ann, "Hush hush", "private").await, dash(&ann, "Quiet board", "private").await);
    let done = put(&ann, Some(&sub), &[("saved_report", &open), ("saved_report", &hush), ("dashboard", &d)]).await; assert_eq!(done["done"].as_array().unwrap().len(), 3);
    // The folder comes with the topmost one's access, its content with its own.
    let l = max.get("/report-folders").await; let of = |l: &Value, i: &str| l["folders"].as_array().unwrap().iter().find(|x| x["id"] == i).cloned(); assert_eq!((&of(&l, &sub).unwrap()["level"], &of(&l, &sub).unwrap()["count"]), (&json!("edit"), &json!(1)), "only what they can open is counted"); assert_eq!(of(&ann.get("/report-folders").await, &sub).unwrap()["count"], 3);
    let p = max.get(&format!("/pages?folder={sub}")).await; assert_eq!((names(&p), &p["total"]), (vec!["Open one".into()], &json!(1))); for q in ["/pages?q=hush", "/pages?q=quiet"] { assert_eq!(max.get(q).await["total"], 0); } max.fails(Method::GET, &format!("/r/saved_reports/{hush}"), Value::Null, 404).await; max.fails(Method::GET, &format!("/r/dashboards/{d}"), Value::Null, 404).await;
    // What can't be seen can't be moved either, and the answer doesn't tell whether it exists.
    let e = put(&max, Some(&f), &[("saved_report", &hush), ("saved_report", &uuid::Uuid::new_v4().to_string())]).await; assert_eq!(e["done"], json!([])); assert_eq!(e["refused"][0]["why"], e["refused"][1]["why"]); assert_eq!(ann.get(&format!("/pages?folder={sub}")).await["total"], 3);
    // Giving somebody the folder doesn't give them the reports. Neither does moving a folder under a shared one.
    ann.put(&format!("/report-folders/{f}/access"), json!({"people": [{"user_id": max.user, "level": "share"}]})).await; max.fails(Method::GET, &format!("/r/saved_reports/{hush}"), Value::Null, 404).await; assert_eq!(max.get(&format!("/report-folders/{sub}/access")).await["from"]["name"], "Clients"); ann.fails(Method::PUT, &format!("/report-folders/{sub}/access"), json!({"visibility": "private"}), 422).await;
    // A folder of one's own is one's own.
    let own = folder(&max, json!({"name": "Mine"})).await; for w in [&t, &ann] { assert!(of(&w.get("/report-folders").await, &own).is_none()); w.fails(Method::GET, &format!("/pages?folder={own}"), Value::Null, 404).await; w.fails(Method::PATCH, &format!("/report-folders/{own}"), json!({"name": "x"}), 404).await; w.fails(Method::POST, "/report-folders", json!({"name": "x", "parent_id": own}), 404).await; w.fails(Method::DELETE, &format!("/report-folders/{own}"), Value::Null, 404).await; }
    // Put into my folder as well: others find it where it was. Moved without: it leaves the shared one, since max may change that.
    max.post("/pages/batch", json!({"action": "move", "keep": true, "folder_id": own, "items": [{"kind": "saved_report", "id": open}]})).await; assert_eq!(ann.get(&format!("/pages?folder={sub}")).await["total"], 3); let two = max.get("/pages?q=Open").await; assert_eq!(two["data"][0]["folders"].as_array().unwrap().len(), 2); assert_eq!(ann.get("/pages?q=Open").await["data"][0]["folders"].as_array().unwrap().len(), 1, "nobody hears of my folder");
    ann.put(&format!("/report-folders/{f}/access"), json!({"everyone": "view", "people": []})).await; put(&max, None, &[("saved_report", &open)]).await; assert_eq!(ann.get(&format!("/pages?folder={sub}")).await["total"], 3, "not out of a folder one may only look into"); assert_eq!(max.get(&format!("/pages?folder={own}")).await["total"], 0); max.fails(Method::POST, "/pages/batch", json!({"action": "move", "folder_id": f, "items": [{"kind": "saved_report", "id": open}]}), 403).await;
    let vic = t.member("vic", "viewer", &["crm:read"]).await; vic.fails(Method::POST, "/report-folders", json!({"name": "x"}), 403).await; let gus = t.member("gus", "guest", &[]).await; assert!(!gus.req(Method::GET, "/report-folders", Value::Null).await.1.to_string().contains("Clients")); assert!(!gus.req(Method::GET, "/pages", Value::Null).await.1.to_string().contains("Open one"));
    let mut other = t.fork(); other.signup("else@example.com", "Other").await; assert_eq!((&other.get("/pages").await["total"], &other.get("/report-folders").await["folders"]), (&json!(0), &json!([]))); other.fails(Method::GET, &format!("/pages?folder={f}"), Value::Null, 404).await; other.fails(Method::POST, "/report-folders", json!({"name": "x", "parent_id": f}), 404).await; other.fails(Method::DELETE, &format!("/report-folders/{f}"), Value::Null, 404).await;
}

#[tokio::test]
async fn folders_move_and_come_back() {
    let t = boot().await; let ann = t.member("ann", "member", &["crm:write"]).await; let a = folder(&t, json!({"name": "A", "visibility": "main", "everyone": "edit"})).await; let b = folder(&t, json!({"name": "B", "parent_id": a})).await; let c = folder(&t, json!({"name": "C", "parent_id": b})).await; let r = report(&t, "R", "main").await; put(&t, Some(&c), &[("saved_report", &r)]).await;
    for (x, into) in [(&a, &a), (&a, &c), (&b, &c)] { t.fails(Method::PATCH, &format!("/report-folders/{x}"), json!({"parent_id": into}), 422).await; }
    // Who may only change a folder doesn't decide where it stands.
    ann.patch(&format!("/report-folders/{b}"), json!({"name": "B2"})).await; ann.fails(Method::PATCH, &format!("/report-folders/{b}"), json!({"parent_id": null}), 403).await; ann.fails(Method::DELETE, &format!("/report-folders/{b}"), Value::Null, 403).await;
    let (mut deep, mut last) = (c.clone(), c.clone()); for n in 4..=6 { last = deep.clone(); deep = folder(&t, json!({"name": format!("L{n}"), "parent_id": deep})).await; } t.fails(Method::POST, "/report-folders", json!({"name": "too deep", "parent_id": deep}), 422).await; let x = folder(&t, json!({"name": "X"})).await; let _y = folder(&t, json!({"name": "Y", "parent_id": x})).await; t.fails(Method::PATCH, &format!("/report-folders/{x}"), json!({"parent_id": last}), 422).await;
    t.del(&format!("/report-folders/{b}")).await; let l = ann.get("/report-folders").await; assert_eq!(l["folders"].as_array().unwrap().len(), 1); assert_eq!(names(&ann.get("/pages?folder=none").await), ["R"], "the report is still there"); t.fails(Method::GET, &format!("/pages?folder={c}"), Value::Null, 404).await;
    assert!(t.get("/report-folders?trashed=true").await.to_string().contains("B2")); t.post(&format!("/report-folders/{b}/restore"), json!({})).await; assert_eq!(names(&ann.get(&format!("/pages?folder={c}")).await), ["R"]);
    // A folder whose place is gone comes back on its own, seen by nobody else.
    t.del(&format!("/report-folders/{b}")).await; t.del(&format!("/report-folders/{a}")).await; t.post(&format!("/report-folders/{b}/restore"), json!({})).await; assert_eq!(ann.get("/report-folders").await["folders"], json!([])); assert!(t.get("/report-folders").await["folders"].as_array().unwrap().iter().any(|f| f["id"] == b.as_str() && f["parent_id"].is_null() && f["visibility"] == "private"));
}

#[tokio::test]
async fn lists_say_who_made_and_changed_what() {
    let t = boot().await; let ann = t.member("ann", "member", &["crm:write"]).await; let (r, d, p) = (report(&t, "Margin 100%", "main").await, dash(&t, "Board", "main").await, report(&ann, "Private one", "private").await); ann.patch(&format!("/saved_reports/{r}"), json!({"description": "Changed by Ann"})).await;
    let v = ann.get("/pages?sort=-changed").await; assert_eq!(v["total"], 3); assert_eq!(v["data"][0]["name"], "Margin 100%"); assert_eq!((&v["data"][0]["by"], &v["data"][0]["changed_by"], &v["data"][0]["level"], &v["data"][0]["mine"]), (&json!(t.user), &json!(ann.user), &json!("edit"), &json!(false)));
    assert_eq!(names(&ann.get("/pages?by=me").await), ["Private one"]); assert_eq!(names(&ann.get("/pages?by=others&kind=dashboard").await), ["Board"]); assert_eq!(names(&ann.get("/pages?access=private").await), ["Private one"]); assert_eq!(names(&ann.get("/pages?q=100%25").await), ["Margin 100%"]); assert_eq!(names(&ann.get("/pages?q=%25").await), ["Margin 100%"]); assert_eq!(names(&ann.get("/pages?limit=1&offset=1").await), ["Margin 100%"]);
    for bad in ["sort=id;drop", "by=nobody", "access=all", "kind=board", "folder=x"] { let s = ann.req(Method::GET, &format!("/pages?{bad}"), Value::Null).await.0; assert_eq!(s, 422, "{bad}"); }
    // Several at once: what isn't allowed stays and is said.
    let all = json!([{"kind": "saved_report", "id": r}, {"kind": "dashboard", "id": d}, {"kind": "saved_report", "id": p}]); let x = ann.post("/pages/batch", json!({"action": "delete", "items": all})).await; assert_eq!((&x["done"], x["refused"].as_array().unwrap().len()), (&json!([p]), 2)); assert_eq!(names(&ann.get("/pages?trashed=true").await), ["Private one"]); assert_eq!(t.get("/pages?trashed=true").await["total"], 0, "nobody sees another's private trash");
    assert_eq!(t.post("/pages/batch", json!({"action": "restore", "items": [{"kind": "saved_report", "id": p}]})).await["done"], json!([])); ann.post("/pages/batch", json!({"action": "restore", "items": [{"kind": "saved_report", "id": p}]})).await; assert_eq!(ann.get("/pages").await["total"], 3); t.fails(Method::POST, "/pages/batch", json!({"action": "burn", "items": all}), 422).await; t.fails(Method::POST, "/pages/batch", json!({"action": "move", "items": []}), 422).await;
}
