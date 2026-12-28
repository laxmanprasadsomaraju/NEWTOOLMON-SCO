//! The MCP endpoint in both protocol eras, and that tools have exactly the caller's rights.
mod common;
use axum::{body::Body, http::{Request, StatusCode}};
use common::{T, boot};
use serde_json::{Value, json};
use tower::ServiceExt;

async fn token(t: &T, scope: &str) -> String {
    let k = format!("ks_pat_{scope}_{}", uuid::Uuid::new_v4().simple());
    let mut tx = keystead_server::ctx::Tx::begin(&t.app.pool, keystead_server::ctx::Who::system(t.org.parse().unwrap(), "system")).await.unwrap();
    sqlx::query("insert into api_tokens (org_id, user_id, name, token_hash, prefix, scope) values (cur_org(),$1::uuid,'t',$2,'ks_pat',$3)").bind(&t.user).bind(keystead_server::ctx::hash_token(&k)).bind(scope).execute(&mut *tx.c).await.unwrap(); tx.commit().await.unwrap(); k
}
async fn send(t: &T, tok: &str, headers: &[(&str, &str)], body: Value) -> (StatusCode, Value) {
    let mut r = Request::post("/api/v1/mcp").header("authorization", format!("Bearer {tok}")).header("content-type", "application/json"); for (k, v) in headers { r = r.header(*k, *v); }
    let res = t.router.clone().oneshot(r.body(Body::from(body.to_string())).unwrap()).await.unwrap(); let s = res.status();
    (s, serde_json::from_slice(&axum::body::to_bytes(res.into_body(), 1 << 26).await.unwrap()).unwrap_or(Value::Null))
}
async fn call(t: &T, tok: &str, name: &str, args: Value) -> Value { let (s, v) = send(t, tok, &[], json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": args}})).await; assert_eq!(s, 200, "{v}"); v["result"].clone() }

#[tokio::test]
async fn handshake_lists_and_notifications() {
    let t = boot().await; let k = token(&t, "write").await; let rpc = |m: &str, p: Value| json!({"jsonrpc": "2.0", "id": "a", "method": m, "params": p});
    let (_, v) = send(&t, &k, &[], rpc("initialize", json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "c", "version": "1"}}))).await; assert_eq!(v["result"]["protocolVersion"], "2025-06-18"); assert_eq!(v["id"], "a");
    let (_, v) = send(&t, &k, &[], rpc("initialize", json!({"protocolVersion": "1999-01-01"}))).await; assert_eq!(v["result"]["protocolVersion"], "2025-11-25");
    assert_eq!(send(&t, &k, &[], json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).await, (StatusCode::ACCEPTED, Value::Null));
    let (_, v) = send(&t, &k, &[("mcp-protocol-version", "2025-06-18")], rpc("tools/list", json!({}))).await; let tools = v["result"]["tools"].as_array().unwrap(); assert!(tools.len() >= 45); assert!(tools.iter().all(|x| x["inputSchema"]["type"] == "object")); assert_eq!(tools.iter().find(|x| x["name"] == "delete_record").unwrap()["annotations"]["destructiveHint"], true);
    let (_, v) = send(&t, &k, &[], json!([rpc("ping", json!({})), {"jsonrpc": "2.0", "method": "notifications/x"}])).await; assert_eq!(v.as_array().unwrap().len(), 1);
    let (_, v) = send(&t, &k, &[], rpc("nope", json!({}))).await; assert_eq!(v["error"]["code"], -32601);
    let (_, v) = send(&t, &k, &[], rpc("resources/read", json!({"uri": "keystead://schema"}))).await; assert!(v["result"]["contents"][0]["text"].as_str().unwrap().contains("companies"));
    let (_, v) = send(&t, &k, &[], rpc("resources/read", json!({"uri": "keystead://record/../x"}))).await; assert_eq!(v["error"]["code"], -32002);
    let (_, v) = send(&t, &k, &[], rpc("prompts/get", json!({"name": "project_health", "arguments": {"project": "Site"}}))).await; assert!(v["result"]["messages"][0]["content"]["text"].as_str().unwrap().contains("project Site"));
    let (_, v) = send(&t, &k, &[], rpc("prompts/get", json!({"name": "project_health"}))).await; assert_eq!(v["error"]["code"], -32602);
}

#[tokio::test]
async fn per_request_metadata_is_checked_against_headers() {
    let t = boot().await; let k = token(&t, "write").await; let v0 = "2026-07-28";
    let body = |m: &str, ver: &str, extra: Value| { let mut p = json!({"_meta": {"io.modelcontextprotocol/protocolVersion": ver, "io.modelcontextprotocol/clientInfo": {"name": "c", "version": "1"}, "io.modelcontextprotocol/clientCapabilities": {}}}); p.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone()); json!({"jsonrpc": "2.0", "id": 1, "method": m, "params": p}) };
    let h = |m: &'static str| vec![("mcp-protocol-version", v0), ("mcp-method", m)];
    let (s, v) = send(&t, &k, &h("server/discover"), body("server/discover", v0, json!({}))).await; assert_eq!(s, 200); assert_eq!((&v["result"]["resultType"], &v["result"]["supportedVersions"][0]), (&json!("complete"), &json!(v0)), "{v}"); assert_eq!(v["result"]["_meta"]["io.modelcontextprotocol/serverInfo"]["name"], "keystead");
    let (s, v) = send(&t, &k, &h("tools/list"), body("server/discover", v0, json!({}))).await; assert_eq!((s.as_u16(), &v["error"]["code"]), (400, &json!(-32020)));
    let (s, v) = send(&t, &k, &[("mcp-protocol-version", "2030-01-01"), ("mcp-method", "tools/list")], body("tools/list", "2030-01-01", json!({}))).await; assert_eq!((s.as_u16(), &v["error"]["code"], &v["error"]["data"]["requested"]), (400, &json!(-32022), &json!("2030-01-01")));
    let (s, v) = send(&t, &k, &h("initialize"), body("initialize", v0, json!({}))).await; assert_eq!((s.as_u16(), &v["error"]["code"]), (404, &json!(-32601)));
    let mut hs = h("tools/call"); let b = body("tools/call", v0, json!({"name": "get_schema", "arguments": {}})); assert_eq!(send(&t, &k, &hs, b.clone()).await.0, 400); hs.push(("mcp-name", "=?base64?Z2V0X3NjaGVtYQ==?=")); let (s, v) = send(&t, &k, &hs, b).await; assert_eq!((s.as_u16(), &v["result"]["isError"]), (200, &json!(false)), "{v}");
}

#[tokio::test]
async fn tools_have_exactly_the_tokens_rights() {
    let mut t = boot().await; let (w, r) = (token(&t, "write").await, token(&t, "read").await);
    let v = call(&t, &w, "create_record", json!({"resource": "companies", "data": {"name": "Globex"}})).await; assert_eq!(v["isError"], false, "{v}"); let id = v["structuredContent"]["id"].as_str().unwrap().to_string();
    let v = call(&t, &r, "list_records", json!({"resource": "companies", "filter": {"field": "name", "op": "eq", "value": "Globex"}})).await; assert_eq!(v["structuredContent"]["total"], 1); assert!(v["content"][0]["text"].as_str().unwrap().contains("Globex"));
    for (n, a) in [("create_record", json!({"resource": "companies", "data": {"name": "X"}})), ("delete_record", json!({"resource": "companies", "id": id})), ("import_bundle", json!({"source": "x", "records": []}))] { let v = call(&t, &r, n, a).await; assert_eq!((&v["isError"], v["content"][0]["text"].as_str().unwrap().contains("read-only")), (&json!(true), true), "{n} {v}"); }
    assert_eq!(t.get("/r/companies").await["total"], 1);
    // Mistakes come back as text the model can act on.
    let v = call(&t, &w, "create_record", json!({"resource": "companies", "data": {"nme": "X"}})).await; assert_eq!((&v["isError"], v["content"][0]["text"].as_str().unwrap().starts_with("Unknown field `nme`. Companies have name, kind")), (&json!(true), true));
    let v = call(&t, &w, "get_record", json!({"resource": "companies"})).await; assert!(v["content"][0]["text"].as_str().unwrap().contains("Missing argument `id`"));
    let (_, v) = send(&t, &w, &[], json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "rm"}})).await; assert_eq!(v["error"]["code"], -32602);
    // Another organisation sees nothing.
    t.signup("b@example.com", "Rival").await; let k = token(&t, "write").await; let v = call(&t, &k, "get_record", json!({"resource": "companies", "id": id})).await; assert_eq!(v["isError"], true);
}

#[tokio::test]
async fn who_may_connect() {
    let t = boot().await; let k = token(&t, "write").await; let ping = json!({"jsonrpc": "2.0", "id": 1, "method": "ping"});
    assert_eq!(send(&t, "wrong", &[], ping.clone()).await.0, 401); assert_eq!(send(&t, &k, &[("origin", "https://evil.example")], ping.clone()).await.0, 403); assert_eq!(send(&t, &k, &[("origin", "http://localhost:3000")], ping).await.0, 200);
    let res = t.router.clone().oneshot(Request::get("/api/v1/mcp").header("authorization", format!("Bearer {k}")).body(Body::empty()).unwrap()).await.unwrap(); assert_eq!(res.status(), 405);
}

#[tokio::test]
async fn formulas_are_written_kept_and_used_by_an_agent() {
    let t = boot().await; let (w, r) = (token(&t, "write").await, token(&t, "read").await); let c = t.post("/r/companies", json!({"name": "Globex"})).await; for (n, v) in [("One", 1000), ("Two", 500)] { t.post("/r/deals", json!({"name": n, "value": v, "company_id": c["id"], "expected_close": "2026-03-02"})).await; }
    let ok = async |tok: &str, n: &str, a: Value| -> Value { let v = call(&t, tok, n, a).await; assert_eq!(v["isError"], false, "{n}: {v}"); v["structuredContent"].clone() };
    assert!(ok(&r, "list_formula_functions", json!({})).await["functions"].as_array().unwrap().iter().any(|f| f["name"] == "DATE_DIFF")); let _ = ok(&r, "suggest_formulas", json!({"source": "deals"})).await;
    let v = ok(&r, "check_formula", json!({"source": "deals", "formula": "{Value} * 2"})).await; assert!(v["ok"] == true && v["formula"] == "{value} * 2" && v["examples"]["rows"].as_array().unwrap().len() == 2, "{v}"); let v = ok(&r, "check_formula", json!({"source": "deals", "formula": "{Nope} * 2"})).await; assert!(v["ok"] == false && v["at"]["from"] == 0, "{v}");
    let v = ok(&r, "query_data", json!({"source": "deals", "measures": [{"field": "formula.avg_deal"}], "formulas": [{"key": "avg_deal", "formula": "SUM({value}) / COUNT_RECORDS()"}]})).await; assert_eq!(v["rows"][0]["value"], 750, "{v}");
    // A key for reading keeps nothing.
    let keep = json!({"source": "deals", "name": "Twice", "formula": "{value} * 2", "description": "Double"}); let v = call(&t, &r, "keep_formula", keep.clone()).await; assert_eq!(v["isError"], true); let k = ok(&w, "keep_formula", keep).await; let id = k["id"].as_str().unwrap().to_string(); assert_eq!(k["key"], "twice");
    assert_eq!(ok(&r, "list_formulas", json!({"source": "deals"})).await["total"], 1); assert_eq!(ok(&r, "get_formula", json!({"id": id})).await["uses"]["total"], 0); t.post("/r/saved_reports", json!({"name": "Uses it", "type": "query", "settings": {"query": {"source": "deals", "measures": ["sum:formula.twice"]}}})).await; assert_eq!(ok(&r, "list_formula_uses", json!({"id": id})).await["data"][0]["name"], "Uses it");
    for (n, a) in [("change_formula", json!({"id": id, "formula": "{value} * 3"})), ("delete_formula", json!({"id": id}))] { let v = call(&t, &r, n, { let mut a = a.clone(); a["anyway"] = true.into(); a }).await; assert_eq!(v["isError"], true, "{v}"); let v = call(&t, &w, n, a).await; assert!(v["isError"] == true && v["content"][0]["text"].as_str().unwrap().contains("Uses it"), "{v}"); }
    ok(&w, "change_formula", json!({"id": id, "formula": "{value} * 3", "anyway": true})).await; assert_eq!(ok(&r, "query_data", json!({"source": "deals", "measures": ["sum:formula.twice"]})).await["rows"][0]["value"], 4500); let v = call(&t, &w, "delete_formula", json!({"id": id, "anyway": true})).await; assert_eq!(v["isError"], false, "{v}"); assert_eq!(ok(&r, "list_formulas", json!({})).await["total"], 0);
}
