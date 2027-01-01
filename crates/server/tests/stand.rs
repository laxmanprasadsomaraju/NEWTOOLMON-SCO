//! A page shown to people outside: what others changed on it waits for whoever shared it.
mod common;
#[path = "common/biz.rs"] mod biz;
#[path = "common/sign.rs"] mod sign;
use axum::{body::Body, http::{Method, Request}};
use biz::id;
use common::{T, boot};
use common::Leaks as _;
use serde_json::{Value, json};
use tower::ServiceExt;

const NOTE: &str = "This part isn’t available here";
struct Desk { t: T, bob: T, a: Value, b: Value, d: String, r: String, own: String, linked: String }
fn sum(client: Option<&Value>) -> Value { let mut q = json!({"source": "deals", "measure": "sum:value"}); if let Some(c) = client { q["filter"] = json!({"field": "company_id", "op": "eq", "value": c["id"]}); } json!({"query": q}) }
fn narrowed(f: Value) -> Value { json!({"controls": [{"key": "client", "kind": "record", "of": "companies", "label": "Client"}], "filters": f}) }
/// 1200 with one client, 300 with the other. Bob works with the first one only, and may change the dashboard and the report on it.
async fn desk() -> Desk {
    let t = boot().await; let (a, b) = (t.company("Harbour").await, t.company("Quiet client").await); for (n, c, v) in [("One", &a, 1200), ("Two", &b, 300)] { t.post("/r/deals", json!({"name": n, "value": v, "company_id": c["id"]})).await; }
    let bundle = t.post("/org/bundles", json!({"name": "Harbour only", "reach": "assigned", "company_ids": [a["id"]], "grants": ["crm:write", "work:write"]})).await; let bob = t.member("bob", "custom", &[]).await; t.put(&format!("/org/members/{}/bundles", bob.user), json!({"bundle_ids": [bundle["id"]]})).await;
    let r = id(&t.post("/saved_reports", json!({"name": "Harbour total", "type": "number", "visibility": "main", "settings": sum(Some(&a))})).await).to_string();
    let v = t.post("/dashboards/build", json!({"name": "For the client", "visibility": "main", "everyone": "edit", "widgets": [{"type": "number", "title": "Own", "settings": sum(Some(&a))}, {"settings": {"report_id": r}, "title": "Followed"}, {"type": "text", "title": "Words", "settings": {"text": "Hello"}}]})).await; let d = id(&v).to_string();
    let w = t.get(&format!("/dashboards/{d}/definition")).await; let at = |n: &str| w["widgets"].as_array().unwrap().iter().find(|x| x["title"] == n).unwrap_or_else(|| panic!("{w}"))["id"].as_str().unwrap().to_string(); let (own, linked) = (at("Own"), at("Followed")); Desk { t, bob, a, b, d, r, own, linked }
}
impl Desk {
    async fn share(&self, kind: &str, page: &str) -> Value { self.t.post("/share-links", json!({"object_type": kind, "object_id": page})).await }
    /// What each part shows to a visitor: its first figure, or null, and whether there is a note.
    async fn seen(&self, l: &Value) -> Vec<(Value, bool)> { let v = self.t.post(&format!("/public/share/{}", l["token"].as_str().unwrap()), json!({})).await; v["object"]["widgets"].as_array().unwrap().iter().filter(|w| w["type"] != "text").map(|w| (w["data"]["rows"][0]["value"].clone(), w["note"] == NOTE)).collect() }
    async fn waiting(&self, l: &Value) -> Vec<String> { self.t.get(&format!("/share-links/{}/waiting", id(l))).await["parts"].as_array().unwrap().iter().map(|p| p["title"].as_str().unwrap().to_string()).collect() }
    async fn yes(&self, l: &Value) { self.t.post(&format!("/share-links/{}/confirm", id(l)), json!({})).await; }
    async fn told(&self) -> i64 { sqlx::query_scalar("select count(*) from notifications where kind = 'share'").fetch_one(&mut *self.t.system().await.c).await.unwrap() }
}
fn n(v: &Value) -> f64 { if v.is_null() { -1.0 } else { biz::n(v) } }

#[tokio::test]
async fn a_changed_part_waits_until_the_maker_says_yes() {
    let k = desk().await; let (t, bob) = (&k.t, &k.bob); let l = k.share("dashboard", &k.d).await; let s = k.seen(&l).await; assert!(s.iter().all(|x| n(&x.0) == 1200.0 && !x.1), "{s:?}");
    // The same figures whoever looks: nothing to wait for. Words, titles and places aren't figures.
    bob.patch(&format!("/r/widgets/{}", k.own), json!({"title": "Our work", "x": 4})).await; let s = k.seen(&l).await; assert!(s.iter().all(|x| n(&x.0) == 1200.0), "{s:?}"); assert_eq!(k.told().await, 0);
    // Another question.
    bob.patch(&format!("/r/widgets/{}", k.own), json!({"settings": sum(None)})).await; let s = k.seen(&l).await; assert_eq!(s.iter().filter(|x| x.1 && x.0.is_null()).count(), 1, "{s:?}"); assert_eq!(k.waiting(&l).await, ["Our work"]);
    let v = t.post(&format!("/public/share/{}", l["token"].as_str().unwrap()), json!({})).await; assert!(!v.to_string().leaks("1500") && !v.to_string().contains("company_id"), "{v}"); let list = t.get(&format!("/share-links?object_type=dashboard&object_id={}", k.d)).await; assert_eq!((&list["data"][0]["waiting"], &list["data"][0]["changed_by"][0]["name"]), (&json!(true), &json!("bob")), "{list}"); assert!(list["data"][0]["stood"].is_null());
    // One word to the maker, however often it is opened, also through a second link.
    k.seen(&l).await; assert_eq!(k.told().await, 1);
    // After something waited, the next change waits whatever it says, so opening the page answers no questions.
    bob.patch(&format!("/r/widgets/{}", k.own), json!({"settings": sum(Some(&k.a))})).await; let s = k.seen(&l).await; assert!(s.iter().any(|x| x.1), "{s:?}");
    // Not theirs to confirm; a stale look isn't enough either.
    assert!(matches!(bob.req(Method::POST, &format!("/share-links/{}/confirm", id(&l)), json!({})).await.0.as_u16(), 403 | 404)); assert!(matches!(bob.req(Method::GET, &format!("/share-links/{}/waiting", id(&l)), Value::Null).await.0.as_u16(), 403 | 404));
    let w = t.get(&format!("/share-links/{}/waiting", id(&l))).await; bob.patch(&format!("/r/widgets/{}", k.own), json!({"settings": sum(None)})).await; t.fails(Method::POST, &format!("/share-links/{}/confirm", id(&l)), json!({"as_of": w["as_of"]}), 409).await;
    k.yes(&l).await; let s = k.seen(&l).await; assert!(s.iter().any(|x| n(&x.0) == 1500.0) && s.iter().all(|x| !x.1), "{s:?}"); assert_eq!(k.waiting(&l).await, Vec::<String>::new());
    // And waits again after the next change, with a new word to the maker.
    bob.patch(&format!("/r/widgets/{}", k.own), json!({"settings": sum(Some(&k.b))})).await; let s = k.seen(&l).await; assert!(s.iter().any(|x| x.1) && !s.iter().any(|x| n(&x.0) == 300.0), "{s:?}"); assert_eq!(k.told().await, 2);
    // Changing the page oneself is standing by it.
    t.patch(&format!("/r/widgets/{}", k.own), json!({"settings": sum(None)})).await; let s = k.seen(&l).await; assert!(s.iter().any(|x| n(&x.0) == 1500.0) && s.iter().all(|x| !x.1), "{s:?}");
}

#[tokio::test]
async fn filters_reports_and_old_versions_count_as_changes() {
    let k = desk().await; let (t, bob) = (&k.t, &k.bob); let l = k.share("dashboard", &k.d).await; let single = k.share("saved_report", &k.r).await; assert_eq!(n(&k.seen(&single).await[0].0), 1200.0);
    // The report behind it.
    bob.patch(&format!("/r/saved_reports/{}", k.r), json!({"settings": sum(None)})).await; let s = k.seen(&l).await; assert_eq!(s.iter().filter(|x| x.1).count(), 1, "{s:?}"); assert!(!s.iter().any(|x| n(&x.0) == 1500.0)); assert_eq!(k.waiting(&l).await, ["Followed"]); assert_eq!(k.seen(&single).await, [(Value::Null, true)]);
    k.yes(&l).await; assert!(k.seen(&l).await.iter().any(|x| n(&x.0) == 1500.0)); assert!(k.seen(&single).await[0].1, "each page has its own yes"); k.yes(&single).await; assert_eq!(n(&k.seen(&single).await[0].0), 1500.0);
    // Another report in its place: the page changed, and so did everything on it.
    let other = id(&t.post("/saved_reports", json!({"name": "Quiet total", "type": "number", "visibility": "main", "settings": sum(Some(&k.b))})).await).to_string();
    bob.patch(&format!("/r/widgets/{}", k.linked), json!({"settings": {"report_id": other}})).await; let s = k.seen(&l).await; assert!(!s.iter().any(|x| n(&x.0) == 300.0) && s.iter().any(|x| x.1), "{s:?}"); k.yes(&l).await; assert!(k.seen(&l).await.iter().any(|x| n(&x.0) == 300.0));
    // The dashboard's filter.
    t.patch(&format!("/r/widgets/{}", k.own), json!({"settings": sum(None)})).await; bob.patch(&format!("/r/dashboards/{}", k.d), json!({"settings": narrowed(json!({"client": [k.a["id"]]}))})).await; let before = k.seen(&l).await; assert!(!before.iter().any(|x| n(&x.0) == 300.0), "{before:?}");
    bob.patch(&format!("/r/dashboards/{}", k.d), json!({"settings": narrowed(json!({}))})).await; let s = k.seen(&l).await; assert!(!s.iter().any(|x| n(&x.0) == 1500.0) && s.iter().any(|x| x.1), "{s:?}"); k.yes(&l).await;
    // Going back to a version is a change by whoever goes back.
    bob.patch(&format!("/r/widgets/{}", k.own), json!({"settings": sum(Some(&k.a))})).await; k.yes(&l).await; let h = bob.get(&format!("/history/dashboard/{}", k.d)).await; let back = h["data"].as_array().unwrap().iter().map(|v| v["n"].as_i64().unwrap()).filter(|x| *x < h["now"].as_i64().unwrap()).max().unwrap();
    bob.post(&format!("/history/dashboard/{}/{back}/restore", k.d), json!({})).await; let s = k.seen(&l).await; assert!(!s.iter().any(|x| n(&x.0) == 1500.0) && s.iter().any(|x| x.1), "{s:?}");
}

#[tokio::test]
async fn nobody_slips_out_of_the_list_of_authors() {
    let k = desk().await; let (t, bob) = (&k.t, &k.bob); let l = k.share("dashboard", &k.d).await; bob.patch(&format!("/r/widgets/{}", k.own), json!({"settings": sum(None)})).await;
    // Old versions are thinned out; who changed the page stays.
    t.sql(&format!("delete from report_versions where object_id = '{}' and created_by = '{}'", k.d, bob.user)).await; assert!(k.seen(&l).await.iter().any(|x| x.1));
    // Gone from the organisation, their changes still wait.
    k.yes(&l).await; bob.patch(&format!("/r/widgets/{}", k.own), json!({"settings": sum(Some(&k.a))})).await; let s = k.seen(&l).await; assert!(s.iter().all(|x| !x.1), "{s:?}"); t.sql(&format!("update memberships set active = false where user_id = '{}'", bob.user)).await; assert!(k.seen(&l).await.iter().any(|x| x.1));
    // The maker's own rights count each time.
    let k = desk().await; let ann = k.t.member("ann", "manager", &[]).await; k.t.put(&format!("/dashboards/{}/access", k.d), json!({"visibility": "main", "everyone": "share"})).await; let l = ann.post("/share-links", json!({"object_type": "dashboard", "object_id": k.d})).await; assert!(k.seen(&l).await.iter().all(|x| n(&x.0) == 1200.0));
    k.bob.patch(&format!("/r/widgets/{}", k.own), json!({"settings": sum(None)})).await; assert!(k.seen(&l).await.iter().any(|x| x.1));
    // Somebody else who may share says yes and stands for it from then on.
    k.yes(&l).await; assert!(k.seen(&l).await.iter().any(|x| n(&x.0) == 1500.0)); let by: String = sqlx::query_scalar("select created_by::text from share_links where id = $1::uuid").bind(id(&l)).fetch_one(&mut *k.t.system().await.c).await.unwrap(); assert_eq!(by, k.t.user);
    let mine = ann.post("/share-links", json!({"object_type": "dashboard", "object_id": k.d})).await; assert!(k.seen(&mine).await.iter().any(|x| n(&x.0) == 1500.0)); k.t.sql(&format!("update memberships set role = 'custom', grants = '{{}}' where user_id = '{}'", ann.user)).await; let s = k.seen(&mine).await; assert!(s.iter().all(|x| x.0.is_null()), "{s:?}");
}

#[tokio::test]
async fn an_agents_change_has_the_agents_limits() {
    let k = desk().await; let t = &k.t; let l = k.share("dashboard", &k.d).await;
    let v = t.post("/agents", json!({"name": "Helper", "rules": {"areas": {"reports": "change", "crm": "view"}, "companies": [k.a["id"]]}})).await; let key = t.post(&format!("/agents/{}/key", id(&v)), json!({})).await; let key = key["token"].as_str().or(key["key"].as_str()).unwrap().to_string();
    let call = async |method: &str, path: String, b: Value| { let r = Request::builder().method(method).uri(format!("/api/v1{path}")).header("authorization", format!("Bearer {key}")).header("content-type", "application/json").body(Body::from(b.to_string())).unwrap(); t.router.clone().oneshot(r).await.unwrap().status().as_u16() };
    assert_eq!(call("PATCH", format!("/r/widgets/{}", k.own), json!({"settings": sum(None)})).await, 200); let s = k.seen(&l).await; assert!(s.iter().any(|x| x.1) && !s.iter().any(|x| n(&x.0) == 1500.0), "the person isn't the agent: {s:?}");
    let s = call("POST", format!("/share-links/{}/confirm", id(&l)), json!({})).await; assert!(s == 403 || s == 202, "{s}"); assert!(k.seen(&l).await.iter().any(|x| x.1)); k.yes(&l).await; assert!(k.seen(&l).await.iter().any(|x| n(&x.0) == 1500.0));
}

async fn mailed(t: &T) -> (String, String) {
    t.sql("delete from email_outbox").await; t.sql("update dashboard_schedules set next_at = now() - interval '1 minute'").await; keystead_server::insight::schedules::run_due(&t.app).await.unwrap();
    let (body, file): (String, Vec<u8>) = sqlx::query_as("select o.body_text, e.body from email_outbox o join export_files e on e.id = o.file_ids[1] where o.to_email = 'client@else.example'").fetch_one(&mut *t.system().await.c).await.unwrap();
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(file)).unwrap(); let all = (0..z.len()).filter_map(|i| std::io::read_to_string(z.by_index(i).unwrap()).ok()).collect(); (body, all)
}
#[tokio::test]
async fn mail_to_people_outside_waits_as_well() {
    let k = desk().await; let (t, bob) = (&k.t, &k.bob); let s = t.post(&format!("/dashboards/{}/schedules", k.d), json!({"every": "week", "format": "xlsx", "outside": ["client@else.example"], "recipients": [t.user]})).await;
    let (_, f) = mailed(t).await; assert!(f.contains(">1200<") && !f.contains(NOTE));
    bob.patch(&format!("/r/widgets/{}", k.own), json!({"settings": sum(None)})).await; let (_, f) = mailed(t).await; assert!(!f.contains(">1500<") && f.contains(NOTE), "held back"); assert_eq!(k.told().await, 1);
    let at = format!("/dashboard-schedules/{}", id(&s)); let w = t.get(&format!("{at}/waiting")).await; assert_eq!(w["parts"][0]["title"], "Own", "{w}"); assert!(matches!(bob.req(Method::POST, &format!("{at}/confirm"), json!({})).await.0.as_u16(), 403 | 404));
    t.post(&format!("{at}/confirm"), json!({"as_of": w["as_of"]})).await; let (_, f) = mailed(t).await; assert!(f.contains(">1500<") && !f.contains(NOTE));
    // The words over the file name clients too.
    bob.patch(&format!("/r/dashboards/{}", k.d), json!({"settings": narrowed(json!({"client": [k.b["id"]]}))})).await; let (m, f) = mailed(t).await; assert!(!m.contains("Quiet client") && !f.contains("Quiet client"), "{m}");
    // Saving the schedule is standing by the page.
    t.put(&at, json!({"every": "week", "format": "xlsx", "outside": ["client@else.example"]})).await; let (m, _) = mailed(t).await; assert!(m.contains("Quiet client"), "{m}");
}

/// A formula changes figures without anybody touching the page.
#[tokio::test]
async fn a_changed_formula_waits_like_a_changed_page() {
    let k = desk().await; let (t, bob) = (&k.t, &k.bob); t.sql(&format!("update memberships set role = 'member' where user_id = '{}'", bob.user)).await;
    let base = t.post("/formulas", json!({"source": "deals", "name": "Counted", "key": "counted", "formula": "IF({value} > 1000, {value}, 0)"})).await; let top = t.post("/formulas", json!({"source": "deals", "name": "Shown", "key": "shown", "formula": "{formula.counted} * 1"})).await; t.post("/formulas", json!({"source": "companies", "name": "Unused", "key": "unused", "formula": "1"})).await;
    let q = json!({"query": {"source": "deals", "measure": "sum:formula.shown"}}); t.patch(&format!("/r/widgets/{}", k.own), json!({"settings": q})).await; t.patch(&format!("/r/saved_reports/{}", k.r), json!({"settings": q})).await;
    let (l, single) = (k.share("dashboard", &k.d).await, k.share("saved_report", &k.r).await); let all = |s: &[(Value, bool)], x: f64| s.iter().all(|y| n(&y.0) == x && !y.1); assert!(all(&k.seen(&l).await, 1200.0)); let mail = t.post(&format!("/dashboards/{}/schedules", k.d), json!({"every": "week", "format": "xlsx", "outside": ["client@else.example"], "recipients": [t.user]})).await; let (_, f) = mailed(t).await; assert!(f.contains(">1200<"));
    let base = format!("/formulas/{}", id(&base)); let set = async |who: &T, f: &str| { let v = who.patch(&base, json!({"formula": f, "anyway": true})).await; assert_eq!(v["formula"], f, "{v}"); };
    // A name is no figure, and the same figures for everyone need no yes.
    bob.patch(&base, json!({"name": "Counted deals"})).await; assert!(all(&k.seen(&l).await, 1200.0)); assert_eq!(k.told().await, 0);
    // Reached through another formula, and through the report a widget follows.
    set(bob, "{value}").await; let s = k.seen(&l).await; assert!(s.iter().all(|x| x.1 && x.0.is_null()), "{s:?}"); let mut w = k.waiting(&l).await; w.sort(); assert!(w.contains(&"Own".into()) && w.contains(&"Followed".into()), "{w:?}"); assert!(k.seen(&single).await[0].1); let (_, f) = mailed(t).await; assert!(!f.contains(">1500<") && f.contains(NOTE)); assert!(k.told().await >= 1);
    k.yes(&l).await; assert!(all(&k.seen(&l).await, 1500.0)); assert!(k.seen(&single).await[0].1, "each page has its own yes"); k.yes(&single).await; assert!(all(&k.seen(&single).await, 1500.0)); let _ = mail;
    // The next change waits again; changing it oneself is standing by it.
    set(bob, "{value} * 2").await; assert!(k.seen(&l).await.iter().all(|x| x.1)); set(t, "{value} * 3").await; assert!(all(&k.seen(&l).await, 4500.0));
    // Another formula under the key of a deleted one is somebody's change as well.
    assert!(t.req(Method::DELETE, &format!("/formulas/{}?anyway=true", id(&top)), Value::Null).await.0.is_success()); bob.post("/formulas", json!({"source": "deals", "name": "Shown", "key": "shown", "formula": "{value} * 7"})).await; let s = k.seen(&l).await; assert!(s.iter().all(|x| x.1), "{s:?}");
}

/// So does a metric, whoever changes it and wherever.
#[tokio::test]
async fn a_changed_metric_waits_like_a_changed_page() {
    let k = desk().await; let (t, bob) = (&k.t, &k.bob); t.sql(&format!("update memberships set grants = '{{crm:write,work:write,ontology:write}}' where user_id = '{}'", bob.user)).await;
    let big = |v: i32| json!({"field": "value", "op": "gt", "value": v}); let m = t.post("/r/metrics", json!({"key": "large", "name": "Large deals", "source": "deals", "measure": {"agg": "sum", "field": "value"}, "filter": big(1000)})).await; let at = format!("/r/metrics/{}", id(&m));
    let s = json!({"metric": "large"}); t.patch(&format!("/r/widgets/{}", k.own), json!({"settings": s})).await; t.patch(&format!("/r/saved_reports/{}", k.r), json!({"settings": s})).await;
    let (l, single) = (k.share("dashboard", &k.d).await, k.share("saved_report", &k.r).await); let all = |s: &[(Value, bool)], x: f64| s.iter().all(|y| n(&y.0) == x && !y.1); let v = k.seen(&l).await; assert!(all(&v, 1200.0), "{v:?}");
    // What it means in words is no figure.
    bob.patch(&at, json!({"description": "Over a thousand", "synonyms": ["big"]})).await; assert!(all(&k.seen(&l).await, 1200.0)); assert_eq!(k.told().await, 0);
    // Bob sees less than the maker, so what Bob makes of it waits.
    bob.patch(&at, json!({"filter": big(100)})).await;
    let v = k.seen(&l).await; assert!(v.iter().all(|x| x.1 && x.0.is_null()), "{v:?}"); assert!(k.seen(&single).await[0].1); assert!(k.told().await >= 1);
    k.yes(&l).await; assert!(all(&k.seen(&l).await, 1500.0)); assert!(k.seen(&single).await[0].1, "each page has its own yes");
    // Changing it oneself is standing by it.
    t.patch(&at, json!({"filter": big(1100)})).await; assert!(all(&k.seen(&l).await, 1200.0)); assert!(all(&k.seen(&single).await, 1200.0));
}
