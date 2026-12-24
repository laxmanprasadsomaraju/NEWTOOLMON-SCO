//! Live imports: the real HTTP client against a local server answering in the shapes the services document.
mod common;
use axum::{Json, Router, body::Bytes, extract::State, http::{HeaderMap, Method, StatusCode, Uri}, response::{IntoResponse, Response}};
use common::{T, boot};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Reply = (u16, Vec<(&'static str, String)>, Value);
type Handler = Arc<dyn Fn(&str, &str, &HeaderMap, &Value) -> Reply + Send + Sync>;
#[derive(Clone)] struct Mock { h: Handler, calls: Arc<Mutex<Vec<String>>> }
async fn answer(State(m): State<Mock>, _: Method, uri: Uri, headers: HeaderMap, body: Bytes) -> Response {
    let body: Value = serde_json::from_slice(&body).unwrap_or_default();
    let n = { let mut c = m.calls.lock().unwrap(); c.push(uri.to_string()); c.len() };
    // Every service limits requests at some point; the second call always runs into it.
    if n == 2 { return (StatusCode::TOO_MANY_REQUESTS, [("retry-after", "0")], Json(json!({"err": "Rate limit reached"}))).into_response(); }
    let (s, hs, v) = (m.h)(uri.path(), uri.query().unwrap_or_default(), &headers, &body);
    let mut r = (StatusCode::from_u16(s).unwrap(), Json(v)).into_response(); for (k, v) in hs { r.headers_mut().insert(k, v.parse().unwrap()); } r
}
async fn mock(f: impl Fn(&str, &str, &HeaderMap, &Value) -> Reply + Send + Sync + 'static) -> (String, Arc<Mutex<Vec<String>>>) {
    let calls = Arc::new(Mutex::new(vec![])); let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap(); let url = format!("http://{}", l.local_addr().unwrap());
    let app = Router::new().fallback(answer).with_state(Mock { h: Arc::new(f), calls: calls.clone() }); tokio::spawn(async move { axum::serve(l, app).await.unwrap() }); (url, calls)
}
fn ok(v: Value) -> Reply { (200, vec![], v) }
async fn wait(t: &T, id: &str, busy: &str) -> Value { for _ in 0..1200 { let j = t.get(&format!("/import/{id}")).await; if j["status"] != busy { return j; } tokio::time::sleep(std::time::Duration::from_millis(50)).await; } panic!("{id} stayed {busy}") }
async fn import(t: &T, source: &str, url: &str, creds: Value) -> (Value, Value) {
    let j = t.post("/import/analyze", json!({"source": source, "credentials": creds, "options": {"base_url": url}})).await; let id = j["job_id"].as_str().unwrap().to_string();
    let j = wait(t, &id, "analyzing").await; assert_eq!(j["status"], "draft", "{j}");
    t.post(&format!("/import/{id}/run"), json!({"mapping": {}})).await; let d = wait(t, &id, "running").await; assert_eq!(d["status"], "done", "{d}"); (j, d)
}
async fn sql(t: &T, q: &str) -> Value {
    let mut tx = keystead_server::ctx::Tx::begin(&t.app.pool, keystead_server::ctx::Who::system(t.org.parse().unwrap(), "system")).await.unwrap();
    sqlx::query_scalar(&format!("select coalesce(jsonb_agg(x), '[]') from ({q}) x")).fetch_one(&mut *tx.c).await.unwrap()
}
/// Nothing we store may contain what the user typed as a credential.
async fn no_secrets(t: &T, secret: &str) { for table in ["import_jobs", "import_rows", "external_ids", "events"] { assert_eq!(sql(t, &format!("select 1 from {table} x where to_jsonb(x)::text like '%{secret}%'")).await, json!([]), "{table}"); } }

fn monday(path: &str, _: &str, h: &HeaderMap, b: &Value) -> Reply {
    // Files come from storage that must never be sent the token.
    if let Some(n) = path.strip_prefix("/dl/") { assert!(h.get("authorization").is_none()); return (200, vec![], json!(format!("file {n}"))); }
    if h.get("authorization").map(|v| v.as_bytes()) != Some(b"mtok-123") { return (401, vec![], json!({"errors": [{"message": "Not Authenticated"}]})); }
    assert_eq!(h["api-version"], "2026-10"); let q = b["query"].as_str().unwrap(); let page = b["variables"]["page"].as_i64();
    let cv = |id: &str, ty: &str, text: Value, value: Value| json!({"id": id, "type": ty, "text": text, "value": if value.is_null() { value } else { value.to_string().into() }, "column": {"title": "Sub status"}});
    let item = |id: &str, name: &str, cells: Vec<Value>| json!({"id": id, "name": name, "group": {"id": "g2", "title": "Later"}, "column_values": cells, "subitems": []});
    if q.contains("assets(ids: $ids)") { let me = h["host"].to_str().unwrap(); return ok(json!({"data": {"assets": b["variables"]["ids"].as_array().unwrap().iter().filter(|i| **i != "901").map(|i| json!({"id": i, "public_url": format!("http://{me}/dl/{}", i.as_str().unwrap())})).collect::<Vec<_>>()}})); }
    let data = if q.contains("users(") { json!({"users": [{"id": "7", "name": "Owner", "email": "owner@example.com"}]}) }
    else if q.contains("items(ids: $ids") {
        // As the real one does: a request for much is refused for good, whatever hint it carries.
        if b["variables"]["limit"].as_i64() > Some(1) { return (200, vec![], json!({"errors": [{"message": "Too complex", "extensions": {"code": "REQUEST_MAX_COMPLEXITY_EXCEEDED", "retry_in_seconds": 60}}]})); }
        let said = if b["variables"]["ids"][0] == "101" { json!([{"id": "u2", "text_body": "Later", "created_at": "2026-01-03T00:00:00Z", "creator": null, "assets": [{"id": "902", "name": "photo.png"}], "replies": []}, {"id": "u1", "text_body": "First", "created_at": "2026-01-02T00:00:00Z", "creator": {"name": "Owner", "email": "owner@example.com"}, "replies": [{"id": "r1", "text_body": "Reply", "created_at": "2026-01-02T01:00:00Z", "creator": {"name": "Zed", "email": "zed@x.io"}}]}]) } else { json!([]) };
        json!({"items": [{"id": b["variables"]["ids"][0], "updates": said}]}) }
    // A trial account's whole minute is worth less than a big page.
    else if q.contains("items_page") && b["variables"]["limit"].as_i64() > Some(20) { return (429, vec![], json!({"errors": [{"message": "Complexity budget exhausted", "extensions": {"code": "COMPLEXITY_BUDGET_EXHAUSTED", "complexity": 2_400_000, "complexity_budget_limit": 1_000_000, "retry_in_seconds": 30}}]})); }
    else if q.contains("next_items_page") { assert_eq!(b["variables"]["cursor"], "CUR"); json!({"next_items_page": {"cursor": null, "items": [item("103", "Second page", vec![])]}}) }
    else if q.contains("items_page") {
        if b["variables"]["ids"][0] == "2" { json!({"boards": [{"items_page": {"cursor": null, "items": [item("201", "Client A", vec![])]}}]}) } else {
        let mut i = item("101", "Launch", vec![
            json!({"id": "status", "type": "status", "text": "Done", "value": "{\"index\":1}", "label": "Done", "is_done": true, "label_style": {"color": "#00c875"}}),
            cv("people", "people", json!("Owner"), json!({"personsAndTeams": [{"id": 7, "kind": "person"}, {"id": 9, "kind": "team"}]})), cv("date4", "date", json!("2026-03-01 09:30"), json!({"date": "2026-03-01", "time": "09:30:00"})), cv("tl", "timeline", json!("x"), json!({"from": "2026-01-01", "to": "2026-01-09"})),
            cv("num", "numbers", json!("1250.5"), json!("1250.5")), cv("drop", "dropdown", json!("Red, Blue"), json!({"ids": [1, 2]})), cv("chk", "checkbox", json!("v"), json!({"checked": true})), cv("mail", "email", json!("a@b.co"), json!({"email": "a@b.co", "text": "Mail"})), cv("lnk", "link", json!("Site - https://x.io"), json!({"url": "https://x.io", "text": "Site"})),
            json!({"id": "rel", "type": "board_relation", "text": null, "value": null, "linked_item_ids": ["201"]}), json!({"id": "dep", "type": "dependency", "text": null, "value": null, "linked_item_ids": ["103"]}), json!({"id": "mir", "type": "mirror", "text": null, "value": null, "display_value": "frozen"}), cv("cty", "country", json!("Germany"), json!({"countryCode": "DE", "countryName": "Germany"})),
            json!({"id": "fil", "type": "file", "text": "https://x/protected/plan.txt", "value": "{}", "files": [{"__typename": "FileAssetValue", "asset_id": "900", "name": "plan.txt"}, {"__typename": "FileAssetValue", "asset_id": "901", "name": "gone.txt"}, {"__typename": "FileLinkValue", "name": "Brief", "url": "https://drive.example/brief"}]})]);
        i["subitems"] = json!([{"id": "111", "name": "Step", "column_values": [{"id": "s1", "type": "status", "text": "Stuck", "value": "{}", "label": "Stuck", "is_done": false, "label_style": {"color": "#df2f4a"}, "column": {"title": "Sub status"}}]}]);
        json!({"boards": [{"items_page": {"cursor": "CUR", "items": [i]}}]}) } }
    else { assert_eq!(page, Some(1)); let c = |id: &str, t: &str, ty: &str, s: Value| json!({"id": id, "title": t, "type": ty, "settings": s});
        json!({"boards": [
        {"id": "1", "name": "Projects", "type": "board", "item_terminology": "project", "workspace": {"id": "55", "name": "Delivery"}, "groups": [{"id": "g2", "title": "Later", "color": "#fdab3d", "position": "200"}, {"id": "g1", "title": "Now", "color": "#00c875", "position": "100"}],
         "columns": [c("fil", "Files", "file", json!({})), c("name", "Name", "name", json!({})), c("status", "Status", "status", json!({"labels": [{"id": 1, "label": "Done", "color": 1, "hex": "#00c875", "index": 1, "is_done": true}, {"id": 2, "label": "Stuck", "color": 2, "hex": "#df2f4a", "index": 0, "is_done": false}]})), c("people", "Owner", "people", json!({})), c("date4", "Date", "date", json!({})), c("tl", "Dates", "timeline", json!({})), c("num", "Budget", "numbers", json!({"unit": {"symbol": "€", "direction": "left"}})), c("drop", "Colours", "dropdown", json!({"labels": [{"id": 1, "label": "Red"}, {"id": 2, "label": "Blue"}]})), c("chk", "OK", "checkbox", json!({})), c("mail", "Mail", "email", json!({})), c("lnk", "Link", "link", json!({})), c("rel", "Client", "board_relation", json!({"boardIds": [2]})), c("dep", "Depends", "dependency", json!({})), c("mir", "Mirror", "mirror", json!({})), c("cty", "Country", "country", json!({})), c("subitems", "Subitems", "subtasks", json!({}))]},
        {"id": "3", "name": "Subitems of Projects", "type": "sub_items_board", "groups": [], "columns": []}, {"id": "2", "name": "Clients", "type": "board", "workspace": null, "groups": [{"id": "topics", "title": "All", "color": "#fff"}], "columns": [c("name", "Name", "name", json!({}))]}]}) };
    ok(json!({"data": data}))
}

#[tokio::test]
async fn boards_with_everything_on_them() {
    let t = boot().await; let (url, _) = mock(monday).await;
    let (j, d) = import(&t, "monday", &url, json!({"token": "mtok-123"})).await; assert_eq!(j["tables"].as_array().unwrap().len(), 2, "{j}"); assert_eq!((&d["stats"]["created"], &d["stats"]["failed"]), (&json!(4), &json!(0)), "{d}"); assert_eq!(d["errors"], json!([{"table": "Projects", "row": 1, "column": "Files", "message": "“gone.txt” wasn't copied: it is no longer there", "severity": "warning"}]));
    // Files: on the item's file column, on a comment, and as a link. The one that vanished there is only a warning.
    assert_eq!((&d["stats"]["files"], &d["stats"]["files_total"]), (&json!(2), &json!(3)), "{d}"); assert_eq!(j["tables"][0]["files"], 3);
    let f = sql(&t, "select f.id, f.object_type as on, f.column_key as col, f.name, coalesce(i.name, u.body_text) as what from files f left join items i on i.id = f.object_id left join updates u on u.id = f.object_id order by f.name desc").await;
    assert_eq!(f.as_array().unwrap().iter().map(|x| (x["on"].as_str().unwrap(), x["col"].as_str(), x["name"].as_str().unwrap(), x["what"].as_str().unwrap())).collect::<Vec<_>>(), [("item", Some("files"), "plan.txt", "Launch"), ("update", None, "photo.png", "Later")]);
    assert_eq!(t.get(&format!("/files/{}/content", f[0]["id"].as_str().unwrap())).await, json!("file 900"));
    assert_eq!(sql(&t, "select cells->>'files_links' as l from items where name = 'Launch'").await, json!([{"l": "Brief: https://drive.example/brief"}]));
    let b = sql(&t, "select b.name, b.item_name, w.name as ws from boards b join workspaces w on w.id = b.workspace_id order by b.name desc").await; assert_eq!(b[0], json!({"name": "Projects", "item_name": "project", "ws": "Delivery"}));
    assert_eq!(sql(&t, "select 1 from boards b where not exists (select 1 from views v where v.board_id = b.id and v.is_default)").await, json!([]), "a board without a view opens empty");
    let i = sql(&t, "select i.id, i.name, i.cells, p.name as parent, g.name as grp from items i left join items p on p.id = i.parent_id left join groups g on g.id = i.group_id order by i.name").await; // Client A, Launch, Second page, Step
    let c = &i[1]["cells"]; assert_eq!(i[1]["grp"], "Later"); assert_eq!(c["date"], json!({"date": "2026-03-01", "time": "09:30"})); assert_eq!(c["dates"], json!({"start": "2026-01-01", "end": "2026-01-09"})); assert_eq!(c["budget"], 1250.5); assert_eq!(c["colours"].as_array().unwrap().len(), 2); assert_eq!(c["owner"], json!([{"id": t.user, "kind": "user"}])); assert_eq!(c["link"], json!({"url": "https://x.io", "text": "Site"})); assert_eq!(c["country"], "DE");
    assert_eq!(c["client"], json!([i[0]["id"]])); assert_eq!(c["depends"][0]["id"], i[2]["id"]); assert!(c["mirror"].is_null()); assert_eq!(i[3]["parent"], "Launch"); assert!(i[3]["cells"]["sub_status"].is_string());
    let st = sql(&t, "select settings from columns where key = 'status'").await; assert_eq!(st[0]["settings"]["options"].as_array().unwrap().len(), 2); let o = &st[0]["settings"]["options"]; assert_eq!((&o[0]["label"], &o[0]["color"], &o[1]["label"], &o[1]["color"]), (&json!("Stuck"), &json!("#df2f4a"), &json!("Done"), &json!("#00c875")));
    let u = sql(&t, "select u.body_text, p.body_text as re from updates u left join updates p on p.id = u.parent_id order by u.created_at").await; assert_eq!(u, json!([{"body_text": "First", "re": null}, {"body_text": "zed@x.io wrote:\nReply", "re": "First"}, {"body_text": "Later", "re": null}]));
    no_secrets(&t, "mtok-123").await;
    let (_, d) = import(&t, "monday", &url, json!({"token": "mtok-123"})).await; assert_eq!((&d["stats"]["created"], &d["stats"]["updated"], &d["stats"]["skipped"]), (&json!(0), &json!(0), &json!(4)), "{d}"); assert_eq!(sql(&t, "select 1 from updates").await.as_array().unwrap().len(), 3); assert_eq!((&d["stats"]["files"], &d["stats"]["files_total"], sql(&t, "select 1 from files").await.as_array().unwrap().len()), (&json!(0), &json!(1), 2), "only the missing one is asked for again");
    // Without files, the column keeps their addresses as text. Undoing an import takes its files along.
    let o = boot().await; let j = o.post("/import/analyze", json!({"source": "monday", "credentials": {"token": "mtok-123"}, "options": {"base_url": url, "include_files": false}})).await; let id = j["job_id"].as_str().unwrap().to_string(); let j = wait(&o, &id, "analyzing").await; assert_eq!((&j["tables"][0]["files"], &j["tables"][0]["columns"][4]["suggested_type"]), (&json!(0), &json!("long_text")), "{}", j["tables"][0]["columns"]);
    let id = sql(&t, "select id from import_jobs order by created_at limit 1").await[0]["id"].as_str().unwrap().to_string(); t.post(&format!("/import/{id}/rollback"), json!({})).await; assert_eq!(sql(&t, "select 1 from files where deleted_at is null").await, json!([]));
}

#[tokio::test]
async fn wrong_credentials_and_pinned_hosts() {
    let t = boot().await; let (url, _) = mock(monday).await; let go = async |b: Value| t.req(Method::POST, "/import/analyze", b).await;
    let (s, v) = go(json!({"source": "monday", "credentials": {"token": "wrong-one"}, "options": {"base_url": url}})).await; assert_eq!((s.as_u16(), &v["error"]["field"]), (422, &json!("credentials")), "{v}"); assert!(!v.to_string().contains("wrong-one")); assert_eq!(t.get("/import").await["data"][0]["status"], "failed");
    for (b, f) in [(json!({"source": "monday", "credentials": {}}), "token"), (json!({"source": "nope"}), "source"), (json!({"source": "monday", "credentials": {"token": "a\r\nX: y"}}), "token"), (json!({"source": "scoro", "credentials": {"api_key": "k", "company_account_id": "c", "subdomain": "a@b"}}), "subdomain")] { let (s, v) = go(b).await; assert_eq!((s.as_u16(), &v["error"]["field"]), (422, &json!(f)), "{v}"); }
}

fn clickup(path: &str, q: &str, h: &HeaderMap, _: &Value) -> Reply {
    assert_eq!(h["authorization"], "pk_1"); let u = json!({"id": 5, "username": "Owner", "email": "owner@example.com"});
    ok(match path.strip_prefix("/api/v2").unwrap() {
        "/team" => json!({"teams": [{"id": "9", "name": "T", "members": [{"user": u}]}]}), "/team/9/space" => json!({"spaces": [{"id": "s", "name": "Ops"}]}), "/space/s/list" => json!({"lists": [{"id": "L1", "name": "Tasks"}]}), "/space/s/folder" => json!({"folders": [{"id": "f", "name": "F"}]}), "/folder/f/list" => json!({"lists": [{"id": "L2", "name": "Empty"}]}),
        "/list/L1" | "/list/L2" => json!({"id": "L1", "statuses": [{"status": "to do", "type": "open", "color": "#d3d3d3"}, {"status": "complete", "type": "closed", "color": "#6bc950"}]}),
        "/list/L1/field" | "/list/L2/field" => json!({"fields": [{"id": "cf1", "name": "Tier", "type": "drop_down", "type_config": {"options": [{"id": "o0", "name": "Gold", "color": "#ffcc00", "orderindex": 0}, {"id": "o1", "name": "Silver", "color": null, "orderindex": 1}]}}, {"id": "cf2", "name": "Areas", "type": "labels", "type_config": {"options": [{"id": "l1", "label": "North", "color": null}]}}, {"id": "cf3", "name": "Fee", "type": "currency", "type_config": {"currency_type": "EUR"}}]}),
        "/list/L2/task" => json!({"tasks": [], "last_page": true}),
        "/list/L1/task" if q.contains("page=0") => json!({"last_page": false, "tasks": [
            {"id": "child", "name": "Child", "parent": "abc", "status": {"status": "to do", "color": "#d3d3d3"}, "assignees": [], "tags": [], "custom_fields": [], "dependencies": []},
            {"id": "abc", "name": "Parent", "text_content": "Body\ntext", "status": {"status": "complete", "color": "#6bc950"}, "priority": {"priority": "urgent", "color": "#f50000"}, "assignees": [u], "tags": [{"name": "x", "tag_bg": "#000000"}], "due_date": "1772323200000", "start_date": null, "time_estimate": 5400000, "points": 3, "parent": null, "dependencies": [{"task_id": "abc", "depends_on": "zzz"}], "custom_fields": [{"id": "cf1", "name": "Tier", "type": "drop_down", "type_config": {"options": [{"id": "o0", "name": "Gold", "color": "#ffcc00", "orderindex": 0}]}, "value": 0}, {"id": "cf2", "name": "Areas", "type": "labels", "type_config": {"options": [{"id": "l1", "label": "North"}]}, "value": ["l1"]}, {"id": "cf3", "name": "Fee", "type": "currency", "type_config": {}, "value": "99.5"}, {"id": "cf4", "name": "Unset", "type": "date", "type_config": {}}]}]}),
        "/list/L1/task" => json!({"last_page": true, "tasks": [{"id": "zzz", "name": "Blocker", "status": {"status": "to do"}, "parent": null, "custom_fields": []}]}),
        "/task/abc/comment" => json!({"comments": [{"id": "90", "comment_text": "Hi", "user": u, "date": "1767225600000"}]}), p if p.ends_with("/comment") => json!({"comments": []}),
        "/team/9/time_entries" => { assert!(q.contains("assignee=5")); if q.contains(&format!("end_date={}", chrono::Utc::now().timestamp_millis() / 10_000_000)) { json!({"data": [{"id": "t1", "task": {"id": "abc"}, "user": u, "billable": false, "start": "1767225600000", "duration": "5400000", "description": "Worked"}, {"id": "t2", "user": u, "start": "1767225600000", "duration": "-1767225600", "description": "running"}]}) } else { json!({"data": []}) } }
        p => panic!("unexpected {p}"),
    })
}
#[tokio::test]
async fn lists_tasks_and_tracked_time() {
    let t = boot().await; let (url, calls) = mock(clickup).await; let (j, d) = import(&t, "clickup", &url, json!({"token": "pk_1"})).await;
    assert_eq!(j["tables"].as_array().unwrap().len(), 3, "{j}"); assert_eq!((&d["stats"]["created"], &d["stats"]["failed"]), (&json!(4), &json!(0)), "{d}"); assert_eq!(calls.lock().unwrap().iter().filter(|c| c.contains("/list/L1/task")).count(), 2);
    let i = sql(&t, "select i.id, i.name, i.cells, p.name as parent from items i left join items p on p.id = i.parent_id order by i.name").await; let c = &i[2]["cells"];
    assert_eq!(i[1]["parent"], "Parent"); assert_eq!(c["due_date"]["date"], "2026-03-01"); assert_eq!(c["estimate_h"], 1.5, "{c}"); assert_eq!(c["fee"], 99.5); assert_eq!(c["dependencies"][0]["id"], i[0]["id"]); assert!(c["tier"].is_string() && c["areas"].is_array());
    let s = sql(&t, "select c.settings from columns c join boards b on b.id = c.board_id where c.key = 'status' and b.name = 'Tasks' and c.scope = 'item'").await; assert!(s[0]["settings"]["options"].as_array().unwrap().iter().any(|o| o["label"] == "complete" && o["done"] == true && o["color"] == "#6bc950"), "{s}");
    assert_eq!(sql(&t, "select minutes, billable, item_id, date from time_entries").await, json!([{"minutes": 90, "billable": false, "item_id": i[2]["id"], "date": "2026-01-01"}]));
}

fn asana(path: &str, q: &str, h: &HeaderMap, _: &Value) -> Reply {
    assert_eq!(h["authorization"], "Bearer pat"); let list = |v: Value| json!({"data": v, "next_page": null});
    let task = |id: &str, name: &str, subs: i64| json!({"gid": id, "name": name, "completed": false, "num_subtasks": subs, "memberships": [{"project": {"gid": "other"}, "section": {"gid": "s9", "name": "Elsewhere"}}, {"project": {"gid": "p"}, "section": {"gid": "s1", "name": "Doing"}}], "tags": [{"name": "vip"}], "dependencies": [], "custom_fields": []});
    ok(match path.strip_prefix("/api/1.0").unwrap() {
        "/workspaces" => list(json!([{"gid": "w", "name": "HQ"}])), "/users" => list(json!([{"gid": "u", "name": "Owner", "email": "owner@example.com"}])), "/projects" => list(json!([{"gid": "p", "name": "Website"}])), "/projects/p/sections" => list(json!([{"gid": "s0", "name": "To do"}, {"gid": "s1", "name": "Doing"}])),
        "/projects/p/custom_field_settings" => list(json!([{"custom_field": {"gid": "c1", "name": "Stage", "resource_subtype": "enum", "enum_options": [{"name": "Alpha", "color": "red", "enabled": true}]}}])),
        "/tasks" if q.contains("offset=next") => { let mut x = task("2", "Two", 0); x["dependencies"] = json!([{"gid": "1"}]); list(json!([x])) }
        "/tasks" => { let mut x = task("1", "One", 1); x["assignee"] = json!({"gid": "u", "name": "Owner"}); x["due_on"] = "2026-04-01".into(); x["notes"] = "Note".into(); x["custom_fields"] = json!([{"gid": "c1", "name": "Stage", "resource_subtype": "enum", "enum_value": {"name": "Alpha", "color": "red"}}, {"gid": "c2", "name": "Score", "resource_subtype": "number", "number_value": 4.5}]); json!({"data": [x], "next_page": {"offset": "next", "path": "/tasks", "uri": "x"}}) }
        "/tasks/1/subtasks" => list(json!([{"gid": "11", "name": "Sub", "completed": true, "num_subtasks": 0, "memberships": []}])),
        "/tasks/1/stories" => list(json!([{"gid": "st1", "resource_subtype": "assigned", "text": "assigned"}, {"gid": "st2", "resource_subtype": "comment_added", "text": "Hello", "created_at": "2026-01-01T10:00:00.000Z", "created_by": {"gid": "u", "name": "Owner"}}])), p if p.ends_with("/stories") => list(json!([])), p => panic!("unexpected {p}"),
    })
}
#[tokio::test]
async fn projects_sections_and_subtasks() {
    let t = boot().await; let (url, _) = mock(asana).await; let (_, d) = import(&t, "asana", &url, json!({"token": "pat"})).await; assert_eq!((&d["stats"]["created"], &d["stats"]["warnings"]), (&json!(3), &json!(0)), "{d}");
    let i = sql(&t, "select i.id, i.name, i.cells, p.name as parent, g.name as grp from items i left join items p on p.id = i.parent_id left join groups g on g.id = i.group_id order by i.name").await;
    assert_eq!((&i[0]["grp"], &i[1]["parent"], &i[1]["cells"]["completed"]), (&json!("Doing"), &json!("One"), &json!(true)), "{i}"); assert_eq!(i[0]["cells"]["score"], 4.5); assert!(i[0]["cells"]["stage"].is_string()); assert_eq!(i[0]["cells"]["assignee"][0]["id"], json!(t.user)); assert_eq!(i[2]["cells"]["dependencies"][0]["id"], i[0]["id"]);
    assert_eq!(sql(&t, "select body_text from updates").await, json!([{"body_text": "Hello"}]));
}

fn scoro(path: &str, _: &str, _: &HeaderMap, b: &Value) -> Reply {
    let err = |c: &str, m: &str| ok(json!({"status": "ERROR", "statusCode": c, "messages": {"error": [m]}, "data": null})); if b["apiKey"] != "SK-secret" { return err("401", "Invalid apiKey"); }
    assert_eq!(b["detailed_response"], true); let page = b["page"].as_i64().unwrap();
    let data = match path { "/api/v2/users/list" => json!([{"id": 3, "email": "owner@example.com", "full_name": "Owner"}]),
        "/api/v2/contacts/list" => json!([{"contact_id": 1, "contact_type": "company", "name": "Acme", "is_client": 1, "vatno": "EE1", "manager_id": 3, "means_of_contact": {"email": ["hi@acme.io"], "phone": ["+1"], "website": ["https://acme.io"]}, "addresses": [{"street": "Main 1", "city": "Tallinn", "country": "est"}], "custom_fields": {"c_segment": "A"}}, {"contact_id": 2, "contact_type": "person", "name": "Ada", "lastname": "Lovelace", "birthday": "0000-00-00", "related_companies": [{"related_company_id": 1}], "means_of_contact": {"email": ["ada@acme.io"]}}]),
        // 25 a page: a full one means asking for the next.
        "/api/v2/products/list" => if page == 1 { json!((1..=25).map(|i| json!({"product_id": i, "code": format!("P{i}"), "name": format!("Product {i}"), "price": "10.00", "buying_price": "4"})).collect::<Vec<_>>()) } else { json!([{"product_id": 26, "code": "P26", "name": "Last", "price": 5}]) },
        "/api/v2/projects/list" => json!({"8": {"project_id": 8, "project_name": "Site", "company_id": 1, "status": "inprogress", "manager_id": 3, "date": "2026-01-01", "deadline": "2026-06-30", "duration": "100:00:00", "phases": [{"id": 80, "type": "phase", "title": "Design", "start_date": "2026-01-01", "end_date": "2026-02-01"}]}}),
        "/api/v2/tasks/list" => json!([{"event_id": 41, "event_name": "Sketch", "parent_id": 40, "is_completed": 1, "related_users": [3]}, {"event_id": 40, "event_name": "Design home", "parent_id": 0, "description": "<p>Make &amp; ship</p><p>it</p>", "is_completed": 0, "status_name": "Doing", "priority_id": 1, "datetime_due": "2026-02-01T00:00:00+02:00", "duration_planned": "02:30:00", "project_id": 8, "company_id": 1, "related_users": [3]}]),
        "/api/v2/quotes/list" => json!([{"id": 60, "no": 5, "quote_name": "Site quote", "status": "approved", "date": "2026-01-02", "deadline": "2026-01-30", "currency": "EUR", "company_id": 1, "person_id": 2, "lines": [{"product_id": 1, "product_name": "Product 1", "amount": 2, "price": 100, "vat": 20, "unit": "h"}]}]),
        "/api/v2/invoices/list" => json!([{"id": 70, "no": 1001, "status": "paid", "is_sent": 1, "date": "2026-01-10", "deadline": "2026-01-24", "currency": "EUR", "currency_rate": 1, "company_id": 1, "project_id": 8, "paid_sum": "240.00", "lines": [{"product_id": 1, "comment": "Phase one", "amount": 2, "price": 100, "vat": 20}, {"product_id": 0, "product_name": "Travel", "amount": 1, "price": 0}]}]),
        "/api/v2/timeEntries/list" => json!([{"time_entry_id": 90, "event_id": 40, "event_type": "task", "user_id": 3, "duration": "01:15:00", "time_entry_date": "2026-01-15", "billable_time_type": "billable", "description": "Sketching"}]), p => panic!("unexpected {p}") };
    ok(json!({"status": "OK", "statusCode": "200", "messages": null, "data": data}))
}
#[tokio::test]
async fn a_whole_business_with_links_between_everything() {
    let t = boot().await; t.post("/r/exchange_rates", json!({"currency": "EUR", "date": "2025-01-01", "rate": 1.1})).await; let (url, _) = mock(scoro).await; let creds = json!({"subdomain": "acme", "company_account_id": "acme", "api_key": "SK-secret"}); let (_, d) = import(&t, "scoro", &url, creds.clone()).await;
    assert_eq!((&d["stats"]["created"], &d["stats"]["failed"], &d["errors"]), (&json!(2 + 26 + 1 + 1 + 2 + 2 + 1), &json!(0), &json!([])), "{d}");
    let c = t.get("/r/companies").await; assert_eq!(c["total"], 1); let c = &c["data"][0]; assert_eq!((&c["email"], &c["custom"]["segment"], &c["address"]["city"]), (&json!("hi@acme.io"), &json!("A"), &json!("Tallinn"))); assert_eq!(t.get("/r/contacts").await["data"][0]["_labels"]["company_id"], "Acme"); assert_eq!(t.get("/r/products").await["total"], 26);
    let p = &t.get("/r/projects").await["data"][0]; assert_eq!((&p["status"], &p["_labels"]["company_id"]), (&json!("active"), &json!("Acme"))); assert_eq!(t.get("/r/project_phases").await["data"][0]["project_id"], p["id"]);
    let i = sql(&t, "select i.id, i.name, i.cells, i.description, p.name as parent from items i left join items p on p.id = i.parent_id order by i.name").await; assert_eq!(i[0]["cells"]["project"], json!([p["id"]])); assert_eq!(i[0]["cells"]["planned_h"], 2.5, "{i}"); assert_eq!(i[0]["description"]["content"][0]["content"][0]["text"], "Make & ship"); assert_eq!(i[1]["parent"], "Design home");
    let docs = t.get("/r/documents?sort=kind").await; assert_eq!((&docs["data"][0]["status"], &docs["data"][0]["number"], &docs["data"][1]["status"]), (&json!("paid"), &json!("1001"), &json!("accepted")), "{docs}"); assert_eq!(docs["data"][0]["_labels"]["project_id"], "Site"); assert_eq!(t.get("/r/payments").await["data"][0]["amount"], 240.0);
    let l = sql(&t, "select l.name, l.tax_rate, p.code from document_lines l join documents d on d.id = l.document_id left join products p on p.id = l.product_id where d.kind = 'invoice' order by l.position").await; assert_eq!((&l[0]["name"], &l[0]["code"], &l[1]["name"]), (&json!("Phase one"), &json!("P1"), &json!("Travel")));
    assert_eq!(sql(&t, "select minutes, item_id from time_entries").await, json!([{"minutes": 75, "item_id": i[0]["id"]}])); no_secrets(&t, "SK-secret").await;
    let (j, d) = import(&t, "scoro", &url, creds).await; assert_eq!((&d["stats"]["created"], &d["stats"]["updated"], &d["stats"]["failed"]), (&json!(0), &json!(0), &json!(0)), "{d}"); let _ = j;
    let first = t.get("/import").await["data"][1]["id"].as_str().unwrap().to_string(); let r = t.post(&format!("/import/{first}/rollback"), json!({})).await; assert_eq!(r["kept"], 0, "{r}"); for x in ["companies", "documents", "document_lines", "payments", "projects", "products", "time_entries", "custom_fields"] { assert_eq!(t.get(&format!("/r/{x}")).await["total"], 0, "{x}"); }
}
#[tokio::test]
async fn errors_inside_a_successful_answer() {
    let t = boot().await; let (url, _) = mock(scoro).await; let (s, v) = t.req(Method::POST, "/import/analyze", json!({"source": "scoro", "credentials": {"subdomain": "a", "company_account_id": "a", "api_key": "nope"}, "options": {"base_url": url}})).await; assert_eq!((s.as_u16(), &v["error"]["field"]), (422, &json!("credentials")), "{v}");
}
