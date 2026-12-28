//! Agents work within their own limits and never beyond their person's, over every door; what needs a yes waits for one.
mod common;
mod kit;
#[path = "common/biz.rs"] mod biz;
use axum::http::Method;
use common::{T, boot, enc};
use kit::*;
use serde_json::{Value, json};

/// Sets up an agent and hands back its id and key.
async fn agent(t: &T, body: Value) -> (String, String) {
    let a = t.post("/agents", body).await; let id = a["id"].as_str().unwrap().to_string();
    let k = t.post(&format!("/agents/{id}/key"), json!({})).await; (id, k["key"].as_str().unwrap().to_string())
}
async fn rules(t: &T, r: Value) -> (String, String) { agent(t, json!({"name": "Helper", "rules": r})).await }
async fn by(t: &T, key: &str, m: Method, path: &str, body: Value) -> (u16, Value) { let (s, _, v) = raw(t, m, path, &[("authorization", &format!("Bearer {key}"))], body).await; (s.as_u16(), v) }
async fn get(t: &T, key: &str, path: &str) -> (u16, Value) { by(t, key, Method::GET, path, Value::Null).await }
async fn post(t: &T, key: &str, path: &str, body: Value) -> (u16, Value) { by(t, key, Method::POST, path, body).await }
async fn mcp(t: &T, key: &str, method: &str, params: Value) -> Value { post(t, key, "/mcp", json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params})).await.1["result"].clone() }
async fn tool(t: &T, key: &str, name: &str, args: Value) -> Value { mcp(t, key, "tools/call", json!({"name": name, "arguments": args})).await }
async fn company(t: &T, name: &str) -> String { t.post("/r/companies", json!({"name": name})).await["id"].as_str().unwrap().into() }

#[tokio::test]
async fn levels_hold_over_rest_and_mcp_and_the_history_names_the_agent() {
    let t = boot().await; let c = company(&t, "Acme Ltd").await;
    let (id, k) = rules(&t, json!({"areas": {"crm": "create", "work": "view"}})).await;
    let (s, me) = get(&t, &k, "/auth/me").await; assert_eq!((s, &me["agent"]["name"], &me["agent"]["works_for"]), (200, &json!("Helper"), &json!("Owner")), "{me}");
    assert_eq!(get(&t, &k, &format!("/r/companies/{c}")).await.0, 200);
    let (s, v) = post(&t, &k, "/r/companies", json!({"name": "New"})).await; assert_eq!(s, 201, "{v}");
    for (m, p, b) in [(Method::PATCH, format!("/r/companies/{c}"), json!({"name": "X"})), (Method::DELETE, format!("/r/companies/{c}"), Value::Null), (Method::GET, "/r/documents".into(), Value::Null), (Method::GET, "/org/bundles".into(), Value::Null), (Method::POST, "/r/companies/bulk".into(), json!({"update": [{"id": c, "name": "X"}]})), (Method::POST, "/r/tasks".into(), json!({}))] {
        let (s, v) = by(&t, &k, m.clone(), &p, b).await; assert_eq!(s, 403, "{m} {p} {v}"); }
    let (_, v) = by(&t, &k, Method::PATCH, &format!("/r/companies/{c}"), json!({"name": "X"})).await;
    assert_eq!(v["error"]["code"], "agent_not_allowed"); assert!(v["error"]["message"].as_str().unwrap().contains("Owner can change what “Helper” may do"), "{v}");
    // The same words through the protocol, and a list without what it can't use.
    let r = tool(&t, &k, "update_record", json!({"resource": "companies", "id": c, "data": {"name": "X"}})).await; assert_eq!(r["isError"], true); assert!(r["content"][0]["text"].as_str().unwrap().contains("but not change it"), "{r}");
    let names: Vec<String> = mcp(&t, &k, "tools/list", json!({})).await["tools"].as_array().unwrap().iter().map(|x| x["name"].as_str().unwrap().into()).collect();
    assert!(names.contains(&"list_boards".into()) && names.contains(&"create_record".into()), "{names:?}"); for n in ["delete_record", "update_item", "send_document", "create_access_bundle", "publish_workflow"] { assert!(!names.contains(&n.into()), "{n}"); }
    // History: by the agent, for the person.
    let ev = t.get("/events?object_type=company").await; let e = ev["data"].as_array().unwrap().iter().find(|e| e["title"] == "New").unwrap().clone(); assert_eq!((&e["agent_name"], &e["actor_name"], &e["agent_id"]), (&json!("Helper"), &json!("Owner"), &json!(id)));
    let a = t.get(&format!("/agents/{id}/calls")).await; assert!(a["data"].as_array().unwrap().iter().any(|c| c["outcome"] == "refused" && c["note"].as_str().unwrap().contains("not change it")), "{a}"); assert_eq!(a["changes"][0]["title"], "New"); assert!(a["days"][0]["calls"].as_i64().unwrap() > 5);
    assert_eq!(t.get("/r/companies").await["total"], 2);
}

#[tokio::test]
async fn never_more_than_the_person_also_after_their_rights_shrink() {
    let t = boot().await; company(&t, "Acme Ltd").await; let m = join(&t, "mia@example.com", "member").await;
    let (_, k) = agent(&m, json!({"name": "All", "template": "full"})).await;
    assert_eq!(get(&t, &k, "/r/companies").await.0, 200); assert_eq!(get(&t, &k, "/r/documents").await.0, 403, "a member has no finance"); assert_eq!(get(&t, &k, "/org/bundles").await.0, 403);
    t.patch(&format!("/org/members/{}", m.user), json!({"role": "viewer"})).await;
    assert_eq!(post(&t, &k, "/r/companies", json!({"name": "N"})).await.0, 403); assert_eq!(get(&t, &k, "/r/companies").await.0, 200);
    t.patch(&format!("/org/members/{}", m.user), json!({"role": "custom"})).await; assert_eq!(get(&t, &k, "/r/companies").await.0, 403);
    t.patch(&format!("/org/members/{}", m.user), json!({"active": false})).await; assert_eq!(get(&t, &k, "/auth/me").await.0, 401);
}

#[tokio::test]
async fn pausing_ending_and_limits_take_effect_at_once() {
    let t = boot().await; let (id, k) = rules(&t, json!({"areas": {"crm": "change"}, "daily_calls": 6, "daily_changes": 2})).await;
    t.patch(&format!("/agents/{id}"), json!({"status": "paused"})).await; let (s, v) = get(&t, &k, "/r/companies").await; assert_eq!((s, &v["error"]["code"]), (403, &json!("agent_paused")));
    t.patch(&format!("/agents/{id}"), json!({"status": "active"})).await;
    for n in ["A", "B"] { assert_eq!(post(&t, &k, "/r/companies", json!({"name": n})).await.0, 201); }
    let (s, v) = post(&t, &k, "/r/companies", json!({"name": "C"})).await; assert_eq!((s, &v["error"]["code"]), (429, &json!("daily_limit")), "{v}"); assert_eq!(t.get("/r/companies").await["total"], 2, "the third was undone");
    // Many at once count each, and none of them stays when they don't fit.
    assert_eq!(post(&t, &k, "/r/companies/bulk", json!({"create": [{"name": "D"}, {"name": "E"}]})).await.0, 429);
    get(&t, &k, "/r/companies").await; get(&t, &k, "/r/companies").await; assert_eq!(get(&t, &k, "/r/companies").await.0, 429);
    // Together from many sides it still can't overshoot.
    let (_, k2) = rules(&t, json!({"areas": {"crm": "change"}, "daily_changes": 3})).await; let rs = futures::future::join_all((0..10).map(|i| { let (t, k2) = (t.fork(), k2.clone()); async move { post(&t, &k2, "/r/contacts", json!({"first_name": format!("P{i}")})).await.0 } })).await;
    assert_eq!(rs.iter().filter(|s| **s == 201).count(), 3, "{rs:?}");
    sql(&t, &format!("update agents set expires_at = now() - interval '1 minute' where id = '{id}'")).await; assert_eq!(get(&t, &k, "/auth/me").await.1["error"]["code"], "agent_ended");
    let (id, k) = agent(&t, json!({"name": "Gone", "template": "full"})).await; t.del(&format!("/agents/{id}")).await; assert_eq!(get(&t, &k, "/auth/me").await.0, 401);
    assert_eq!(t.req(Method::PATCH, &format!("/agents/{id}"), json!({"status": "active"})).await.0, 409);
}

#[tokio::test]
async fn chosen_clients_projects_and_boards_are_all_it_sees() {
    let t = boot().await; let (a, b) = (company(&t, "Alpha").await, company(&t, "Beta").await);
    let pa = t.post("/r/projects", json!({"name": "Alpha site", "company_id": a})).await["id"].as_str().unwrap().to_string(); t.post("/r/projects", json!({"name": "Beta site", "company_id": b})).await;
    let (b1, b2) = (board(&t, "main").await, board(&t, "main").await); let secret = item(&t, &b2, json!({"name": "Secret plan", "group_id": b2.g1})).await; item(&t, &b1, json!({"name": "Open plan", "group_id": b1.g1})).await;
    t.post("/r/docs", json!({"title": "Secret page"})).await;
    let (_, k) = rules(&t, json!({"areas": {"crm": "delete", "projects": "delete", "work": "delete", "reports": "view", "finance": "view"}, "acts": {"delete": "yes"}, "projects": [pa], "boards": [b1.id]})).await;
    let names = |v: &Value| v["data"].as_array().unwrap().iter().map(|x| x["name"].as_str().unwrap_or("").to_string()).collect::<Vec<_>>();
    assert_eq!(names(&get(&t, &k, "/r/projects").await.1), ["Alpha site"]); assert_eq!(names(&get(&t, &k, "/r/companies").await.1), ["Alpha"]);
    assert_eq!(get(&t, &k, &format!("/r/companies/{b}")).await.0, 404); assert_eq!(get(&t, &k, &format!("/boards/{}", b2.id)).await.0, 404); assert_eq!(get(&t, &k, &format!("/boards/{}", b1.id)).await.0, 200);
    assert_eq!(get(&t, &k, &format!("/items/{secret}")).await.0, 404); assert_eq!(get(&t, &k, "/r/docs").await.1["total"], 0);
    for p in ["/search?q=secret", "/search?q=beta", "/my-work", "/events"] { let (s, v) = get(&t, &k, p).await; assert_eq!(s, 200, "{p} {v}"); assert!(!v["data"].to_string().contains("Secret") && !v["data"].to_string().contains("Beta"), "{p} {v}"); }
    let (_, v) = post(&t, &k, "/query", json!({"source": "projects", "measure": {"fn": "count"}})).await; assert!(!v.to_string().contains("Beta"), "{v}");
    // Neither changing something there nor hanging something new on it gets out.
    assert_eq!(by(&t, &k, Method::PATCH, &format!("/items/{secret}"), json!({"name": "x"})).await.0, 404);
    let (s, v) = post(&t, &k, "/r/projects", json!({"name": "Mine", "company_id": b})).await; assert!(matches!(s, 403 | 422), "{s} {v}"); let (s, v) = post(&t, &k, "/r/companies", json!({"name": "Gamma"})).await; assert_eq!(s, 403, "{v}");
    let (s, v) = post(&t, &k, "/items/batch", json!({"ids": [secret], "action": "delete"})).await; assert!(s >= 400, "{s} {v}"); assert_eq!(read(&t, secret).await["deleted_at"], Value::Null);
    // An agent can only be pointed at what its person can open.
    let (s, _) = t.req(Method::POST, "/agents", json!({"name": "X", "rules": {"projects": [uuid::Uuid::new_v4()]}})).await; assert_eq!(s, 422);
}

#[tokio::test]
async fn asking_first_waits_shows_what_and_runs_once() {
    let t = boot().await; let c = company(&t, "Acme Ltd").await; let (id, k) = rules(&t, json!({"areas": {"crm": "delete"}, "acts": {"delete": "ask", "bulk": "ask"}})).await;
    let (s, v) = by(&t, &k, Method::DELETE, &format!("/r/companies/{c}"), Value::Null).await; assert_eq!(s, 202, "{v}"); let r = v["approval"]["id"].as_str().unwrap().to_string();
    assert_eq!(v["approval"]["summary"], "Delete company “Acme Ltd”"); assert_eq!(t.get("/r/companies").await["total"], 1);
    // Asked again, it is the same question. The person hears about it once, though it is their own agent.
    assert_eq!(by(&t, &k, Method::DELETE, &format!("/r/companies/{c}"), Value::Null).await.1["approval"]["id"], json!(r));
    let n = t.get("/notifications").await; let n: Vec<&Value> = n["data"].as_array().unwrap().iter().filter(|n| n["object_type"] == "agent_request").collect(); assert_eq!(n.len(), 1, "{n:?}"); assert!(n[0]["title"].as_str().unwrap().contains("Helper asks: Delete company"));
    assert_eq!(get(&t, &k, &format!("/agent-requests/{r}")).await.1["status"], "pending");
    // No key can answer: not the agent's, not the person's own.
    assert_eq!(post(&t, &k, &format!("/agent-requests/{r}/decide"), json!({"decision": "approve"})).await.0, 403);
    let pat = t.post("/auth/tokens", json!({"name": "mine"})).await["token"].as_str().unwrap().to_string(); assert_eq!(post(&t, &pat, &format!("/agent-requests/{r}/decide"), json!({"decision": "approve"})).await.0, 403);
    let other = join(&t, "mia@example.com", "member").await; assert_eq!(other.req(Method::POST, &format!("/agent-requests/{r}/decide"), json!({"decision": "approve"})).await.0, 404); assert_eq!(other.req(Method::GET, &format!("/agent-requests/{r}"), Value::Null).await.0, 404);
    // Two answers at the same moment: one counts, and it happens once.
    let url = format!("/agent-requests/{r}/decide"); let (x, y) = tokio::join!(t.req(Method::POST, &url, json!({"decision": "approve"})), t.req(Method::POST, &url, json!({"decision": "approve"})));
    let mut st = [x.0.as_u16(), y.0.as_u16()]; st.sort(); assert_eq!(st, [200, 409], "{x:?} {y:?}");
    let v = get(&t, &k, &format!("/agent-requests/{r}")).await.1; assert_eq!((&v["status"], &v["answer_status"]), (&json!("done"), &json!(204)), "{v}"); assert_eq!(t.get("/r/companies").await["total"], 0);
    let e = t.get("/events?object_type=company").await; assert_eq!((&e["data"][0]["verb"], &e["data"][0]["agent_id"]), (&json!("deleted"), &json!(id)));
    // Declined: nothing happens, and the agent reads why.
    let c = company(&t, "Beta").await; let (_, v) = by(&t, &k, Method::DELETE, &format!("/r/companies/{c}"), Value::Null).await; let r = v["approval"]["id"].as_str().unwrap().to_string();
    t.post(&format!("/agent-requests/{r}/decide"), json!({"decision": "decline", "note": "We still need it"})).await; let v = get(&t, &k, &format!("/agent-requests/{r}")).await.1; assert_eq!((&v["status"], &v["note"]), (&json!("declined"), &json!("We still need it"))); assert_eq!(t.get("/r/companies").await["total"], 1);
}

#[tokio::test]
async fn a_yes_covers_what_was_shown_and_what_still_holds() {
    let t = boot().await; let c = company(&t, "Acme Ltd").await; let (id, k) = rules(&t, json!({"areas": {"crm": "delete"}, "acts": {"delete": "ask"}})).await;
    let ask = || async { by(&t, &k, Method::DELETE, &format!("/r/companies/{c}"), Value::Null).await.1["approval"]["id"].as_str().unwrap().to_string() }; let r = ask().await;
    t.patch(&format!("/r/companies/{c}"), json!({"name": "Acme Holding"})).await;
    let (s, v) = t.req(Method::POST, &format!("/agent-requests/{r}/decide"), json!({"decision": "approve"})).await; assert_eq!(s, 409, "{v}"); assert_eq!(t.get(&format!("/agent-requests/{r}")).await["title"], "Delete company “Acme Holding”");
    // Limits tightened in between win over the yes.
    t.patch(&format!("/agents/{id}"), json!({"rules": {"areas": {"crm": "view"}}})).await; let v = t.post(&format!("/agent-requests/{r}/decide"), json!({"decision": "approve"})).await; assert_eq!(v["status"], "failed", "{v}"); assert_eq!(t.get("/r/companies").await["total"], 1);
    t.patch(&format!("/agents/{id}"), json!({"rules": {"areas": {"crm": "delete"}, "acts": {"delete": "ask"}}})).await; let r = ask().await; t.patch(&format!("/agents/{id}"), json!({"status": "paused"})).await; assert_eq!(t.req(Method::POST, &format!("/agent-requests/{r}/decide"), json!({"decision": "approve"})).await.0, 403); assert_eq!(t.get("/r/companies").await["total"], 1);
    t.patch(&format!("/agents/{id}"), json!({"status": "active"})).await; let r = ask().await; assert_eq!(post(&t, &k, &format!("/agent-requests/{r}/withdraw"), json!({})).await.1["status"], "withdrawn"); assert_eq!(t.req(Method::POST, &format!("/agent-requests/{r}/decide"), json!({"decision": "approve"})).await.0, 409);
    let r = ask().await; sql(&t, &format!("update agent_requests set expires_at = now() where id = '{r}'")).await; assert_eq!(t.req(Method::POST, &format!("/agent-requests/{r}/decide"), json!({"decision": "approve"})).await.0, 409); assert_eq!(t.get(&format!("/agent-requests/{r}")).await["status"], "expired");
}

#[tokio::test]
async fn no_way_around_through_many_at_once_imports_or_other_routes() {
    let t = boot().await; let ids: Vec<String> = { let mut v = vec![]; for n in ["A", "B", "C"] { v.push(company(&t, n).await); } v }; let b = board(&t, "main").await; let i = item(&t, &b, json!({"name": "One", "group_id": b.g1})).await;
    let (_, k) = rules(&t, json!({"areas": {"crm": "change", "work": "change", "projects": "view"}, "acts": {"bulk": "ask"}})).await;
    assert_eq!(post(&t, &k, "/r/companies/bulk", json!({"delete": ids})).await.0, 403); assert_eq!(post(&t, &k, "/items/batch", json!({"ids": [i], "action": "delete"})).await.0, 403);
    assert_eq!(post(&t, &k, "/duplicates/merge", json!({"resource": "companies", "keep_id": ids[0], "merge_id": ids[1]})).await.0, 403);
    // An import of kinds it may not touch, in a call it may make.
    let rec = |ty: &str, n: usize| json!({"source": "x", "records": (0..n).map(|i| json!({"type": ty, "external_id": format!("{ty}{i}"), "data": {"name": format!("N{i}")}})).collect::<Vec<_>>()});
    let (s, v) = post(&t, &k, "/import/bundle", rec("projects", 1)).await; assert!(s >= 400 || v["errors"].as_array().is_some_and(|e| !e.is_empty()) || v["failed"].as_i64().unwrap_or(0) > 0, "{s} {v}"); assert_eq!(t.get("/r/projects").await["total"], 0, "{v}");
    let (s, v) = post(&t, &k, "/r/companies/bulk", json!({"create": (0..11).map(|i| json!({"name": format!("N{i}")})).collect::<Vec<_>>()})).await; assert_eq!(s, 202, "{v}"); assert_eq!(v["approval"]["summary"], "Add 11 companies");
    let (s, v) = post(&t, &k, "/import/bundle", rec("companies", 11)).await; assert_eq!(s, 202, "{v}"); assert_eq!(t.get("/r/companies").await["total"], 3);
    // Credentials, the full export and other people's sessions stay closed whatever the limits say.
    let (_, f) = agent(&t, json!({"name": "All", "template": "full"})).await;
    for (m, p, b) in [(Method::POST, "/auth/tokens", json!({"name": "x"})), (Method::POST, "/auth/password", json!({})), (Method::PATCH, "/org/security", json!({})), (Method::POST, "/auth/switch-org", json!({"org_id": t.org})), (Method::DELETE, "/org/sso", Value::Null)] { let (s, v) = by(&t, &f, m, p, b).await; assert_eq!((s, &v["error"]["code"]), (403, &json!("person_only")), "{p} {v}"); }
    assert_eq!(get(&t, &f, "/org/export").await.0, 403);
    // Something the table doesn't know is closed, not open.
    assert_eq!(get(&t, &f, "/nothing/here").await.0, 403);
}

#[tokio::test]
async fn an_agent_cannot_widen_itself_or_make_a_stronger_one() {
    let t = boot().await; let (id, k) = rules(&t, json!({"areas": {"access": "change", "crm": "view"}, "acts": {"access": "yes"}})).await;
    for r in [json!({"areas": {"crm": "delete"}}), json!({"areas": {"crm": "view"}, "acts": {"send": "yes"}, "daily_calls": null})] { let (s, v) = post(&t, &k, "/agents", json!({"name": "Bigger", "rules": r})).await; assert_eq!(s, 403, "{v}"); }
    let (s, v) = post(&t, &k, "/agents", json!({"name": "Full", "template": "full"})).await; assert_eq!(s, 403, "{v}");
    assert_eq!(by(&t, &k, Method::PATCH, &format!("/agents/{id}"), json!({"rules": {"areas": {"crm": "delete"}}})).await.0, 403); assert_eq!(by(&t, &k, Method::PATCH, &format!("/agents/{id}"), json!({"expires_at": null})).await.0, 403);
    let (s, v) = post(&t, &k, "/agents", json!({"name": "Smaller", "rules": {"areas": {"crm": "view"}}})).await; assert_eq!(s, 201, "{v}"); let small = v["id"].as_str().unwrap().to_string(); assert_eq!(post(&t, &k, &format!("/agents/{small}/key"), json!({})).await.0, 403);
    // An admin may rein in a colleague's agent, not strengthen it, and not take its key.
    let m = join(&t, "mia@example.com", "member").await; let (mid, _) = agent(&m, json!({"name": "Mia's", "rules": {"areas": {"crm": "change"}}})).await;
    assert_eq!(t.req(Method::PATCH, &format!("/agents/{mid}"), json!({"rules": {"areas": {"crm": "delete"}}})).await.0, 403); t.patch(&format!("/agents/{mid}"), json!({"rules": {"areas": {"crm": "view"}}})).await; t.patch(&format!("/agents/{mid}"), json!({"status": "paused"})).await;
    assert_eq!(t.req(Method::POST, &format!("/agents/{mid}/key"), json!({})).await.0, 403); assert_eq!(m.req(Method::GET, &format!("/agents/{id}"), Value::Null).await.0, 404); assert_eq!(m.req(Method::GET, "/agents?all=true", Value::Null).await.0, 403);
    // Rules nobody defined.
    for r in [json!({"areas": {"moon": "view"}}), json!({"areas": {"crm": "own"}}), json!({"acts": {"fly": "yes"}}), json!({"tools": ["rm"]}), json!({"daily_calls": -1}), json!({"extra": 1})] { assert_eq!(t.req(Method::POST, "/agents", json!({"name": "X", "rules": r})).await.0, 422, "{r}"); }
}

#[tokio::test]
async fn limited_to_some_tools_the_other_calls_are_closed_too() {
    let t = boot().await; company(&t, "Acme Ltd").await; let (_, k) = rules(&t, json!({"areas": {"crm": "delete", "work": "delete"}, "acts": {"delete": "yes"}, "tools": ["list_records", "search"]})).await;
    let names: Vec<String> = mcp(&t, &k, "tools/list", json!({})).await["tools"].as_array().unwrap().iter().map(|x| x["name"].as_str().unwrap().into()).collect(); assert_eq!(names.len(), 7, "{names:?}");
    assert_eq!(get(&t, &k, "/r/companies").await.0, 200); let (s, v) = post(&t, &k, "/r/companies", json!({"name": "N"})).await; assert_eq!(s, 403); assert!(v["error"]["message"].as_str().unwrap().contains("None of the tools")); assert_eq!(get(&t, &k, "/boards").await.0, 403);
    let r = tool(&t, &k, "call_api", json!({"method": "GET", "path": "/boards"})).await; assert_eq!(r["isError"], true, "{r}");
}

#[tokio::test]
async fn money_stays_out_of_sight_without_finance() {
    let t = boot().await; let p = t.post("/r/projects", json!({"name": "Site", "budget_amount": 5000})).await; let id = p["id"].as_str().unwrap();
    let (_, k) = rules(&t, json!({"areas": {"projects": "change", "reports": "view", "crm": "view", "time": "view"}})).await; let (_, v) = get(&t, &k, &format!("/r/projects/{id}")).await; assert_eq!(v["name"], "Site"); assert!(v.get("budget_amount").is_none(), "{v}");
    let (s, v) = get(&t, &k, "/reports/profitability").await; assert_eq!(s, 403, "{v}"); let (_, k) = agent(&t, json!({"name": "A", "template": "analyst"})).await; assert_eq!(get(&t, &k, "/reports/profitability").await.0, 200);
    let (s, v) = get(&t, &k, "/reports/profitability?format=csv").await; assert_eq!(s, 202, "{v}"); let r = v["approval"]["id"].as_str().unwrap();
    // A download is handed over when the agent comes back for it, once.
    let d = t.post(&format!("/agent-requests/{r}/decide"), json!({"decision": "approve"})).await; assert_eq!((&d["status"], &d["repeat_the_call"]), (&json!("approved"), &json!(true))); assert_eq!(get(&t, &k, "/reports/profitability?format=csv").await.0, 200); assert_eq!(get(&t, &k, "/reports/profitability?format=csv").await.0, 202);
}

#[tokio::test]
async fn what_an_agent_automates_keeps_its_limits() {
    let t = boot().await; let b = board(&t, "main").await; let (id, k) = rules(&t, json!({"areas": {"work": "change", "automation": "change"}, "acts": {"automation": "yes", "send": "ask"}})).await;
    let make = |acts: Value| json!({"board_id": b.id, "name": "r", "trigger": {"type": "item_created"}, "actions": acts});
    let (s, a) = post(&t, &k, "/automations", make(json!([{"type": "delete_item"}]))).await; assert_eq!(s, 201, "{a}");
    let i = item(&t, &b, json!({"name": "Keep me", "group_id": b.g1})).await; run(&t).await; assert_eq!(read(&t, i).await["deleted_at"], Value::Null); let r = runs(&t, &a).await; assert_eq!(r[0]["status"], "failed", "{r:?}"); assert!(r[0].to_string().contains("not delete from it"), "{r:?}");
    let (_, e) = post(&t, &k, "/automations", make(json!([{"type": "send_email", "to": "x@client.example", "subject": "s", "body": "b"}]))).await; let i2 = item(&t, &b, json!({"name": "Two", "group_id": b.g1})).await; run(&t).await; let r = runs(&t, &e).await; assert_eq!(r[0]["status"], "failed", "{r:?}"); assert!(one(&t, "select 1 as x from email_outbox where to_email = 'x@client.example'").await.is_null());
    let _ = i2; let (_, n) = post(&t, &k, "/automations", make(json!([{"type": "post_update", "body": "hello"}]))).await; let i3 = item(&t, &b, json!({"name": "Three", "group_id": b.g1})).await; run(&t).await; assert_eq!(runs(&t, &n).await[0]["status"], "ok"); let _ = i3;
    // Saved again by the person, it is theirs. Paused, what the agent set up stops too.
    t.patch(&format!("/automations/{}", a["id"].as_str().unwrap()), json!({"actions": [{"type": "post_update", "body": "bye"}, {"type": "delete_item"}]})).await; t.patch(&format!("/agents/{id}"), json!({"status": "paused"})).await;
    let i4 = item(&t, &b, json!({"name": "Four", "group_id": b.g1})).await; run(&t).await; assert_ne!(read(&t, i4).await["deleted_at"], Value::Null); assert!(runs(&t, &n).await[0].to_string().contains("is paused"));
    // Without the yes, it can draft but not switch on.
    let (_, k) = rules(&t, json!({"areas": {"work": "view", "automation": "change"}, "acts": {}})).await; assert_eq!(post(&t, &k, "/automations", make(json!([{"type": "post_update", "body": "x"}]))).await.0, 403);
}

#[tokio::test]
async fn sending_to_a_client_shows_who_and_what_first() {
    let t = boot().await; let c = company(&t, "Acme Ltd").await; let p = t.post("/r/contacts", json!({"first_name": "Ann", "last_name": "Lee", "email": "ann@client.example", "company_id": c})).await;
    let d = t.post("/r/documents", json!({"kind": "quote", "company_id": c, "contact_id": p["id"]})).await; let id = d["id"].as_str().unwrap(); t.put(&format!("/documents/{id}/lines"), json!([{"name": "Work", "quantity": 1, "unit_price": 100}])).await;
    let (_, k) = agent(&t, json!({"name": "Sales", "template": "sales"})).await; let r = tool(&t, &k, "send_document", json!({"id": id, "confirm": true})).await;
    assert_eq!(r["isError"], false, "{r}"); assert!(r["content"][0]["text"].as_str().unwrap().starts_with("Nothing has happened yet"), "{r}"); assert!(r["structuredContent"]["approval"].is_object());
    let q = t.get("/agent-requests?status=pending&mine=true").await; let q = &q["data"][0]; assert!(q["preview"].to_string().contains("ann@client.example"), "{q}"); assert_eq!(q["acts"][0]["key"], "send"); assert!(one(&t, "select 1 as x from email_outbox where to_email = 'ann@client.example'").await.is_null());
    let v = t.post(&format!("/agent-requests/{}/decide", q["id"].as_str().unwrap()), json!({"decision": "approve"})).await; assert!(matches!(v["status"].as_str(), Some("done" | "failed")), "{v}");
}

#[tokio::test]
async fn an_assistant_inside_the_product_goes_through_the_same_gate() {
    let t = boot().await; let c = company(&t, "Acme Ltd").await; let a = t.post("/agents", json!({"name": "In", "rules": {"areas": {"crm": "delete"}, "acts": {"delete": "ask"}}})).await; let (org, id) = (t.org.parse().unwrap(), a["id"].as_str().unwrap().parse().unwrap());
    let client = || keystead_server::platform::limits::Client { ip: "10.0.0.1".into(), agent: None, known: true }; let run = |tool: &'static str, args: Value| keystead_server::agents::run_tool(&t.app, org, id, client(), tool, Box::leak(Box::new(args)));
    let (s, v) = run("list_records", json!({"resource": "companies"})).await.unwrap(); assert_eq!((s.as_u16(), &v["total"]), (200, &json!(1)), "{v}"); let (s, _) = run("list_boards", json!({})).await.unwrap(); assert_eq!(s, 403);
    let (s, v) = run("delete_record", json!({"resource": "companies", "id": c})).await.unwrap(); assert_eq!(s, 202, "{v}"); assert_eq!(t.get("/r/companies").await["total"], 1);
    // Another organisation's agent can't be named.
    assert!(keystead_server::agents::run_tool(&t.app, uuid::Uuid::new_v4(), id, client(), "whoami", &json!({})).await.is_ok_and(|r| r.0 == 401));
}

#[tokio::test]
async fn templates_and_the_contract_are_covered() {
    let t = boot().await; let v = t.get("/agent-templates?q=invoice").await; assert_eq!(v["data"][0]["key"], "finance"); let w = &v["data"][0]["words"]; assert!(w["never"].as_array().unwrap().contains(&json!("Contact people outside")) && w["asks"].as_array().unwrap().contains(&json!("Move money")), "{w}");
    assert!(t.get("/agent-templates").await["total"].as_i64().unwrap() >= 20); let b = t.get("/bundle-templates?q=analyst").await; assert_eq!(b["data"][0]["words"]["reports_only"], json!(["Clients and deals", "Time and expenses", "Quotes, invoices and money"]));
    let c = t.post("/agents/check", json!({"template": "look-only"})).await; assert!(c["tools"].as_array().unwrap().iter().all(|x| x["name"] != "create_record"), "{c}");
    // Every call in the contract is weighed, or an agent couldn't make it and nobody would know why.
    let missing: Vec<String> = keystead_server::platform::openapi::operations().into_iter().filter(|(m, p)| keystead_core::agents::needs(m, p, "", &Value::Null).is_none()).map(|(m, p)| format!("{m} {p}")).collect(); assert!(missing.is_empty(), "{missing:#?}");
    // What the screens call is in the contract too, so whatever a control does can be done without it.
    let ops = keystead_server::platform::openapi::operations(); let mut gaps: Vec<String> = keystead_server::platform::ui_map::calls().into_iter().filter(|(_, c)| { let (m, p) = c.split_once(' ').unwrap(); !p.starts_with("/public/") && !ops.iter().any(|(om, op)| om == m && keystead_server::platform::ui_map::like(op, p)) }).map(|(id, c)| format!("{c}  {id}")).collect(); gaps.sort(); gaps.dedup(); assert!(gaps.is_empty(), "{gaps:#?}");
    let f = t.get("/operations?q=add%20view%20to%20board").await; assert!(f["data"].as_array().unwrap().iter().take(5).any(|o| o["path"] == "/boards/{id}/views" && o["method"] == "POST"), "{f}");
}

#[tokio::test]
async fn people_can_be_given_change_without_delete_and_reports_without_records() {
    let t = boot().await; let c = company(&t, "Acme Ltd").await; let give = |g: Value| json!({"name": uuid::Uuid::new_v4().to_string(), "grants": g, "reach": "all"});
    let m = join(&t, "mia@example.com", "member").await; let hand = |b: Value, u: String| { let t = t.fork(); async move { let b = t.post("/org/bundles", b).await; t.put(&format!("/org/members/{u}/bundles"), json!({"bundle_ids": [b["id"]]})).await; } }; t.patch(&format!("/org/members/{}", m.user), json!({"role": "custom"})).await;
    hand(give(json!(["crm:edit", "work:edit"])), m.user.clone()).await; m.patch(&format!("/r/companies/{c}"), json!({"name": "Acme"})).await; let (s, v) = m.req(Method::DELETE, &format!("/r/companies/{c}"), Value::Null).await; assert_eq!(s, 403, "{v}");
    let b = board(&t, "main").await; let i = item(&t, &b, json!({"name": "One", "group_id": b.g1})).await; m.patch(&format!("/items/{i}"), json!({"name": "Two"})).await; let (s, v) = m.req(Method::DELETE, &format!("/items/{i}"), Value::Null).await; assert_eq!(s, 403, "{v}"); let (s, _) = m.req(Method::POST, "/items/batch", json!({"ids": [i], "action": "delete"})).await; assert_ne!(s, 200); assert_eq!(read(&t, i).await["deleted_at"], Value::Null);
    hand(give(json!(["finance:analytics"])), m.user.clone()).await; assert_eq!(m.req(Method::GET, "/r/documents", Value::Null).await.0, 403); m.get("/reports/revenue-recognition").await; let a = t.get(&format!("/org/members/{}/access", m.user)).await; assert!(a["modules"].as_array().unwrap().iter().any(|x| x["module"] == "finance" && x["access"] == "analytics"));
    let _ = enc(json!({}));
}

/// A meeting with guests from outside is mail to them, so an agent that has to ask before it writes to clients asks here too: for a new one, a moved one and one called off.
#[tokio::test]
async fn inviting_guests_to_a_meeting_is_writing_to_them() {
    let t = boot().await; let (_, k) = rules(&t, json!({"areas": {"crm": "delete"}, "acts": {"send": "ask", "delete": "yes"}})).await; let (_, no) = agent(&t, json!({"name": "Quiet", "rules": {"areas": {"crm": "delete"}, "acts": {"delete": "yes"}}})).await;
    let meet = |g: Value| json!({"kind": "meeting", "subject": "Kick-off", "starts_at": "2031-03-03T09:00:00Z", "ends_at": "2031-03-03T10:00:00Z", "guests": g}); let guest = json!([{"email": "ann@client.example"}]);
    let count = || async { let mut tx = t.system().await; sqlx::query_as::<_, (i64, i64)>("select (select count(*) from email_outbox where to_email = 'ann@client.example'), (select count(*) from activities where deleted_at is null)").fetch_one(&mut *tx.c).await.unwrap() };
    assert_eq!(post(&t, &k, "/r/activities", meet(json!([]))).await.0, 201); let (s, v) = post(&t, &k, "/r/activities", meet(guest.clone())).await; assert_eq!(s, 202, "{v}"); assert_eq!(post(&t, &no, "/r/activities", meet(guest.clone())).await.0, 403); assert_eq!(count().await, (0, 1));
    let a = t.post("/r/activities", meet(guest)).await; let p = format!("/calendar/meetings/{}", a["id"].as_str().unwrap()); assert_eq!(count().await, (1, 2));
    assert_eq!(by(&t, &k, Method::PATCH, &p, json!({"starts_at": "2031-03-04T09:00:00Z"})).await.0, 202); assert_eq!(by(&t, &k, Method::DELETE, &p, Value::Null).await.0, 202); assert_eq!(by(&t, &no, Method::PATCH, &p, json!({"starts_at": "2031-03-04T09:00:00Z"})).await.0, 403); assert_eq!(count().await, (1, 2));
}

/// The context of a company: an agent drafts it and changes many texts, a person agrees to them.
#[tokio::test]
async fn the_context_is_drafted_by_agents_and_agreed_by_people() {
    let t = boot().await; let (_, k) = rules(&t, json!({"areas": {"ontology": "change", "crm": "view", "finance": "view"}, "acts": {"bulk": "ask"}})).await;
    let made = async |n: &str, a: Value| { let v = tool(&t, &k, n, a).await; assert_eq!(v["isError"], false, "{n}: {v}"); v["structuredContent"].clone() };
    assert_eq!(made("context_questions", json!({})).await["begun"], false); let d = made("draft_context", json!({"does": "We plan energy supply", "names": {"companies": "Members"}, "words": [{"word": "Mandate", "means": "Work for one client"}]})).await; assert!(d["content"].as_str().unwrap().contains("Mandate"), "{d}");
    let x = made("draft_context_from_text", json!({"text": "Travel is never billed.\nHello"})).await; assert!(x["left"] == 1 && x["content"].as_str().unwrap().contains("Travel is never billed."), "{x}"); assert_eq!(t.get("/context/start").await["begun"], false, "a draft keeps nothing");
    // Its own model is there to read; the key of the organisation isn't spent by it.
    let (s, v) = post(&t, &k, "/context/start/text", json!({"text": "A: b", "assistant": true})).await; assert_eq!((s, &v["error"]["code"]), (403, &json!("person_only")), "{v}");
    // Few go through and are marked as an agent's; agreeing to one, alone or among others, is refused as a whole.
    let v = made("change_context", json!({"changes": [{"ref": "deals.value", "body": "Before tax"}]})).await; assert_eq!(v["changed"], 1); let f = async |r: &str| t.get("/context/table?ref=deals").await["fields"].as_array().unwrap().iter().find(|f| f["ref"] == r).unwrap().clone(); assert_eq!(f("deals.value").await["meaning_from"], "agent");
    for l in [json!([{"ref": "deals.value", "certified": true}]), json!([{"ref": "deals.value", "body": "After tax"}, {"ref": "deals", "certified": true}])] { let (s, v) = post(&t, &k, "/context/many", json!({"changes": l})).await; assert_eq!((s, &v["error"]["code"]), (403, &json!("person_only")), "{v}"); } let now = f("deals.value").await; assert!(now["meaning"] == "Before tax" && now["certified"].is_null(), "{now}");
    let (_, full) = agent(&t, json!({"name": "All", "template": "full"})).await; assert_eq!(post(&t, &full, "/context/many", json!({"changes": [{"ref": "deals.value", "certified": true}]})).await.0, 403);
    // Taking back somebody's agreement and removing weigh what they weigh alone.
    let n = t.post("/context-notes", json!({"kind": "rule", "body": "Weekends count"})).await["id"].clone(); for c in [json!({"ref": "deals.value", "certified": false}), json!({"id": n, "remove": true})] { assert_eq!(post(&t, &k, "/context/many", json!({"changes": [c]})).await.0, 403, "{c}"); }
    // Many wait for a yes, which shows every one of them.
    let keys = ["name", "value", "stage_id", "company_id", "contact_id", "currency", "source", "notes", "tags", "owner_id", "probability"]; let l: Vec<Value> = keys.iter().map(|x| json!({"ref": format!("deals.{x}"), "body": format!("Text of {x}")})).collect();
    let (s, v) = post(&t, &k, "/context/many", json!({"changes": l})).await; assert_eq!((s, &v["approval"]["summary"]), (202, &json!("Change 11 descriptions and notes")), "{v}"); let id = v["approval"]["id"].as_str().unwrap().to_string(); assert_eq!(f("deals.value").await["meaning"], "Before tax");
    let seen = t.get("/agent-requests").await; assert!(keys.iter().all(|x| seen.to_string().contains(&format!("Text of {x}"))), "{seen}");
    let v = t.post(&format!("/agent-requests/{id}/decide"), json!({"decision": "approve"})).await; assert_eq!(f("deals.value").await["meaning"], "Text of value", "{v}"); assert_eq!(f("deals.value").await["meaning_from"], "agent");
    // Systems kept elsewhere: described, not removed and not shown to more people.
    made("add_outside_system", json!({"name": "Pay desk", "kind": "payroll", "restricted": true})).await; let r = made("add_outside_table", json!({"system": "pay_desk", "name": "Runs", "fields": [{"name": "Day", "type": "date"}]})).await["ref"].as_str().unwrap().to_string(); assert_eq!(made("list_outside_systems", json!({})).await["total"], 1);
    for (m, p, b) in [(Method::PATCH, "/context/systems/pay_desk".to_string(), json!({"restricted": false})), (Method::DELETE, "/context/systems/pay_desk?anyway=true".into(), Value::Null), (Method::PATCH, format!("/context/outside/{r}"), json!({"remove_fields": ["day"]})), (Method::DELETE, format!("/context/outside/{r}"), Value::Null)] { let (s, v) = by(&t, &k, m, &p, b).await; assert_eq!(s, 403, "{p} {v}"); }
    // An agent that only reads, or can't see the area, neither drafts nor changes; nor does it hear of the tools.
    for r in [json!({"areas": {"ontology": "view"}}), json!({"areas": {"crm": "delete"}})] { let (_, k) = rules(&t, r).await; for (p, b) in [("/context/start", json!({"does": "x"})), ("/context/start/text", json!({"text": "A: b"})), ("/context/many", json!({"changes": [{"ref": "deals", "body": "x"}]}))] { assert_eq!(post(&t, &k, p, b).await.0, 403, "{p}"); } let v = mcp(&t, &k, "tools/list", json!({})).await.to_string(); assert!(!v.contains("\"draft_context\"") && !v.contains("\"change_context\"")); }
    // The person's own rights come first.
    let m = join(&t, "mia@example.com", "member").await; let (_, mk) = agent(&m, json!({"name": "Hers", "rules": {"areas": {"ontology": "change"}}})).await; for (p, b) in [("/context/start", json!({"does": "x"})), ("/context/many", json!({"changes": [{"ref": "deals", "body": "x"}]}))] { assert_eq!(post(&t, &mk, p, b).await.0, 403, "{p}"); }
}
