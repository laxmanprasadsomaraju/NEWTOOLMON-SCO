//! A dashboard made, changed, filtered, exported, shared and brought back by a client that only knows the tools.
mod common;
#[path = "common/biz.rs"] mod biz;
use axum::{body::Body, http::{Request, header}};
use biz::id;
use common::{T, boot};
use serde_json::{Value, json};
use tower::ServiceExt;

struct Chat<'a> { t: &'a T, key: String }
impl Chat<'_> {
    async fn new(t: &T) -> Chat<'_> {
        let key = format!("ks_pat_write_{}", uuid::Uuid::new_v4().simple()); let mut tx = t.system().await;
        sqlx::query("insert into api_tokens (org_id, user_id, name, token_hash, prefix, scope) values (cur_org(), $1::uuid, 'Assistant', $2, 'ks_pat', 'write')").bind(&t.user).bind(keystead_server::ctx::hash_token(&key)).execute(&mut *tx.c).await.unwrap(); tx.commit().await.unwrap(); Chat { t, key }
    }
    async fn raw(&self, method: &str, params: Value) -> Value {
        let r = Request::post("/api/v1/mcp").header(header::AUTHORIZATION, format!("Bearer {}", self.key)).header(header::CONTENT_TYPE, "application/json").body(Body::from(json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string())).unwrap();
        let res = self.t.router.clone().oneshot(r).await.unwrap(); let v: Value = serde_json::from_slice(&axum::body::to_bytes(res.into_body(), 1 << 26).await.unwrap()).unwrap(); assert!(v["error"].is_null(), "{v}"); v["result"].clone()
    }
    async fn ok(&self, tool: &str, args: Value) -> Value { let r = self.raw("tools/call", json!({"name": tool, "arguments": args})).await; assert_eq!(r["isError"], false, "{tool}: {}", r["content"][0]["text"]); r["structuredContent"].clone() }
    async fn no(&self, tool: &str, args: Value, says: &str) { let r = self.raw("tools/call", json!({"name": tool, "arguments": args})).await; let m = r["content"][0]["text"].as_str().unwrap_or_default(); assert!(r["isError"] == true && m.contains(says), "{tool}: {m}"); }
}

#[tokio::test]
async fn a_whole_life_through_the_tools() {
    let t = boot().await; let c = Chat::new(&t).await;
    for (n, v) in [("Harbour", 1500), ("Globex", 900)] { let co = c.ok("create_record", json!({"resource": "companies", "data": {"name": n}})).await; for k in 0..2 { c.ok("create_record", json!({"resource": "deals", "data": {"name": format!("{n} {k}"), "company_id": co["id"], "value": v}})).await; } }
    // Every tool says what it does to people's things.
    let l = c.raw("tools/list", json!({})).await; let hint = |n: &str, k: &str| l["tools"].as_array().unwrap().iter().find(|x| x["name"] == n).unwrap_or_else(|| panic!("{n}"))["annotations"][k].clone(); for n in ["edit_dashboard", "delete_dashboard", "restore_version", "schedule_dashboard", "create_public_link", "delete_public_link", "edit_report", "delete_report"] { assert_eq!(hint(n, "destructiveHint"), true, "{n}"); } for n in ["page_history", "export_file", "list_dashboards", "compare_versions", "read_dashboard"] { assert_eq!(hint(n, "readOnlyHint"), true, "{n}"); }

    // Made, with a mistake that says what would be right.
    c.no("create_dashboard", json!({"name": "Sales", "widgets": [{"type": "bar", "settings": {"query": {"source": "deals", "measure": "sum:valeu", "group_by": ["company_id"]}}}]}), "Did you mean `value`").await;
    let made = c.ok("create_dashboard", json!({"name": "Sales", "filters": [{"key": "client", "kind": "record", "of": "companies", "label": "Client"}], "widgets": [{"type": "number", "title": "Total", "settings": {"query": {"source": "deals", "measure": "sum:value"}}}, {"type": "bar", "title": "By client", "settings": {"query": {"source": "deals", "measure": "sum:value", "group_by": ["company_id"]}}}]})).await; let d = id(&made).to_string(); let w = |n: usize| made["definition"]["widgets"][n]["id"].clone();
    assert_eq!(c.ok("list_dashboards", json!({"q": "Sal"})).await["data"][0]["id"], json!(d));

    // One widget changed, moved and resized; the other makes room and stays itself.
    let e = c.ok("edit_dashboard", json!({"id": d, "name": "Sales 2026", "change": [{"id": w(1), "type": "hbar", "x": 0, "y": 0, "w": 12, "h": 5, "settings": {"look": {"palette": "earth"}}}], "add": [{"type": "text", "title": "Note", "settings": {"text": "Hello"}}]})).await; let ws = e["definition"]["widgets"].as_array().unwrap(); assert_eq!(ws.len(), 3);
    let by = |i: &Value| ws.iter().find(|x| x["id"] == *i).unwrap(); assert_eq!((&by(&w(1))["type"], &by(&w(1))["settings"]["query"]["source"], &by(&w(1))["settings"]["look"]["palette"], &by(&w(1))["y"]), (&json!("hbar"), &json!("deals"), &json!("earth"), &json!(0))); assert_eq!(by(&w(0))["y"], 5, "it was in the way");
    c.no("edit_dashboard", json!({"id": d, "change": [{"id": "nope"}]}), "By client").await; c.no("edit_dashboard", json!({"id": d, "change": [{"id": w(1), "settings": {"look": {"palette": "eart"}}}]}), "change[0].settings.look").await; c.no("edit_dashboard", json!({"id": d, "add": [{"type": "bra"}]}), "add[0].type").await;

    // Filtered and read, then as files.
    let harbour = c.ok("list_records", json!({"resource": "companies", "q": "Harbour"})).await["data"][0]["id"].clone(); let f = json!({"client": [harbour]}); let r = c.ok("read_dashboard", json!({"id": d, "filters": f})).await; assert!(r["widgets"].to_string().contains("3000") && !r["widgets"].to_string().contains("Globex"), "{r}");
    for format in ["pdf", "xlsx", "csv", "svg"] { let x = c.ok("export_file", json!({"what": "dashboard", "id": d, "format": format, "filters": f, "as": "link"})).await; let url = x["url"].as_str().unwrap(); let path = url.split("/api/v1").nth(1).unwrap_or_else(|| panic!("{x}")); let res = t.router.clone().oneshot(Request::get(format!("/api/v1{path}")).header(header::AUTHORIZATION, format!("Bearer {}", c.key)).body(Body::empty()).unwrap()).await.unwrap(); assert_eq!(res.status(), 200, "{format}"); }
    assert!(c.ok("export_file", json!({"what": "draft", "name": "Quick", "type": "bar", "settings": {"query": {"source": "deals", "measure": "count", "group_by": ["company_id"]}}, "format": "csv", "as": "base64"})).await["base64"].is_string());

    // A report kept, changed and run.
    let rep = c.ok("save_report", json!({"name": "Clients", "type": "bar", "settings": {"query": {"source": "deals", "measure": "count", "group_by": ["company_id"]}}, "filters": {"period": "this_year"}})).await; c.no("edit_report", json!({"id": rep["id"], "settings": {"query": {"group_by": ["compny_id"]}}}), "company_id").await;
    let rep2 = c.ok("edit_report", json!({"id": rep["id"], "type": "pie", "settings": {"query": {"measure": "sum:value"}}})).await; assert_eq!((&rep2["type"], &rep2["settings"]["query"]["measure"]["field"], &rep2["settings"]["filters"]["period"]), (&json!("pie"), &json!("value"), &json!("this_year"))); assert!(c.ok("run_saved_report", json!({"id": rep["id"]})).await["rows"].is_array());

    // Addresses: the old one still leads there.
    c.no("set_page_address", json!({"object_type": "dashboard", "object_id": d, "name": "Sales 2026"}), "sales-2026").await; for n in ["sales-2026", "sales"] { c.ok("set_page_address", json!({"object_type": "dashboard", "object_id": d, "name": n})).await; } let a = c.ok("page_address", json!({"object_type": "dashboard", "object_id": d})).await; assert_eq!((&a["name"], &a["before"]), (&json!("sales"), &json!(["sales-2026"]))); assert_eq!(t.get("/addresses/sales-2026").await["name"], "sales"); c.no("set_page_address", json!({"object_type": "saved_report", "object_id": rep["id"], "name": "sales"}), "already").await;

    // Sending and sharing outside wait for a yes.
    let plan = json!({"id": d, "every": "week", "weekday": 1, "outside": ["client@else.example"], "filters": f}); c.no("schedule_dashboard", plan.clone(), "confirm").await; let mut plan = plan; plan["confirm"] = true.into(); let s = c.ok("schedule_dashboard", plan).await; assert_eq!(c.ok("list_dashboard_schedules", json!({"id": d})).await["data"].as_array().unwrap().len(), 1); c.ok("delete_dashboard_schedule", json!({"id": s["id"]})).await;
    c.no("create_public_link", json!({"object_type": "dashboard", "object_id": d}), "confirm").await; let k = c.ok("create_public_link", json!({"object_type": "dashboard", "object_id": d, "name": "Sales for Harbour", "embed": ["www.client.com"], "confirm": true})).await; let token = k["token"].as_str().unwrap(); assert!(token.starts_with("sales-for-harbour-") && token.len() > 64); c.ok("delete_public_link", json!({"id": k["id"]})).await; assert_eq!(t.req(axum::http::Method::POST, &format!("/public/share/{token}"), json!({})).await.0, 404);

    // History says who and through what, and goes back and forth.
    let h = c.ok("page_history", json!({"kind": "dashboard", "id": d})).await; let v = h["data"].as_array().unwrap(); assert_eq!(v.len(), 2, "{h}"); assert_eq!((&v[0]["source"], &v[0]["through"], &v[1]["words"][0]), (&json!("agent"), &json!("Assistant"), &json!("Created"))); assert!(v[0]["words"].to_string().contains("Renamed from “Sales” to “Sales 2026”"), "{h}");
    assert!(c.ok("compare_versions", json!({"kind": "dashboard", "id": d, "version": 1})).await["changes"].to_string().contains("Added “Note”")); let back = c.ok("restore_version", json!({"kind": "dashboard", "id": d, "version": 1})).await; let now = c.ok("get_dashboard", json!({"id": d})).await; assert_eq!((now["name"].as_str(), now["widgets"].as_array().unwrap().len()), (Some("Sales"), 2));
    c.ok("restore_version", json!({"kind": "dashboard", "id": d, "version": back["undo"]})).await; assert_eq!(c.ok("get_dashboard", json!({"id": d})).await["widgets"].as_array().unwrap().len(), 3);

    // Copied, thrown away and brought back.
    let copy = c.ok("duplicate_dashboard", json!({"id": d})).await; assert_eq!(copy["name"], "Sales 2026 copy"); c.ok("delete_dashboard", json!({"id": copy["id"]})).await; c.no("get_dashboard", json!({"id": copy["id"]}), "not found").await; c.ok("restore_dashboard", json!({"id": copy["id"]})).await; assert_eq!(c.ok("get_dashboard", json!({"id": copy["id"]})).await["widgets"].as_array().unwrap().len(), 3);
    c.ok("delete_report", json!({"id": rep["id"]})).await; c.ok("restore_report", json!({"id": rep["id"]})).await;

    // All of it is on record.
    let log = c.ok("list_security_log", json!({"limit": 200})).await.to_string(); for a in ["exported", "shared", "unshared", "went_back", "address_changed"] { assert!(log.contains(&format!("\"{a}\"")), "{a}: {log}"); }
}
