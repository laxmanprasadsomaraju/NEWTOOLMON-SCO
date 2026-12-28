//! Runs the real binary against a real server on a free port.
#[path = "../../server/tests/common/mod.rs"] mod common;
#[path = "../../server/tests/ai/mod.rs"] mod ai;
use axum::{Json, Router, routing::{get, post}};
use common::{T, boot};
use serde_json::{Value, json};
use std::{path::PathBuf, process::Stdio};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

struct Cli { url: String, token: String, dir: PathBuf }
impl Drop for Cli { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.dir); } }
struct Out { code: i32, out: String, err: String }
async fn listen(r: Router) -> String { let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap(); let u = format!("http://{}", l.local_addr().unwrap()); tokio::spawn(async move { axum::serve(l, r).await.unwrap() }); u }
async fn cli(t: &T, scope: &str) -> Cli {
    let token = format!("ks_pat_{}", uuid::Uuid::new_v4().simple());
    let mut tx = keystead_server::ctx::Tx::begin(&t.app.pool, keystead_server::ctx::Who::system(t.org.parse().unwrap(), "system")).await.unwrap();
    sqlx::query("insert into api_tokens (org_id, user_id, name, token_hash, prefix, scope) values (cur_org(),$1::uuid,'t',$2,'ks_pat',$3)").bind(&t.user).bind(keystead_server::ctx::hash_token(&token)).bind(scope).execute(&mut *tx.c).await.unwrap(); tx.commit().await.unwrap();
    Cli { url: listen(t.router.clone()).await, token, dir: dir() }
}
fn dir() -> PathBuf { let d = std::env::temp_dir().join(format!("ks_cli_{}", uuid::Uuid::new_v4().simple())); std::fs::create_dir(&d).unwrap(); d }
impl Cli {
    fn cmd(&self, args: &[&str]) -> tokio::process::Command { let mut c = tokio::process::Command::new(env!("CARGO_BIN_EXE_keystead")); c.args(args).env("KEYSTEAD_CONFIG_DIR", &self.dir).env_remove("KEYSTEAD_ALLOW_HTTP").env("KEYSTEAD_URL", &self.url).env("KEYSTEAD_TOKEN", &self.token).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true); c }
    async fn finish(mut c: tokio::process::Command, input: &str) -> Out { let mut p = c.spawn().unwrap(); let _ = p.stdin.take().unwrap().write_all(input.as_bytes()).await; let o = p.wait_with_output().await.unwrap(); Out { code: o.status.code().unwrap(), out: String::from_utf8(o.stdout).unwrap(), err: String::from_utf8(o.stderr).unwrap() } }
    async fn run(&self, args: &[&str]) -> Out { Self::finish(self.cmd(args), "").await }
    async fn json(&self, args: &[&str]) -> Value { let mut a = vec!["--json"]; a.extend(args); let o = self.run(&a).await; assert_eq!(o.code, 0, "{args:?}: {}", o.err); serde_json::from_str(&o.out).unwrap() }
    fn file(&self, name: &str, body: &str) -> String { let p = self.dir.join(name); std::fs::write(&p, body).unwrap(); p.display().to_string() }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_catalogue_is_read_and_filled() {
    let t = boot().await; let c = cli(&t, "write").await; t.post("/r/companies", json!({"name": "Globex"})).await;
    let o = c.run(&["catalogue", "show"]).await; assert!(o.code == 0 && o.out.contains("Companies"), "{} {}", o.out, o.err); assert!(c.run(&["catalogue", "table", "deals"]).await.out.contains("Value")); assert!(c.run(&["catalogue", "find", "deals", "won"]).await.out.contains("Deals won"));
    let o = c.run(&["catalogue", "describe", "companies.name"]).await; assert!(o.code == 0 && o.err.contains("Nothing was saved"), "{}", o.err); assert_eq!(c.run(&["catalogue", "describe", "companies.phone", "The switchboard"]).await.code, 0); assert!(c.run(&["catalogue", "table", "companies"]).await.out.contains("The switchboard"));
    // An agent's words are marked as such until someone stands behind them.
    let n = c.json(&["catalogue", "notes", "--about", "companies.phone"]).await; assert_eq!((&n["data"][0]["origin"], &n["data"][0]["unconfirmed"]), (&json!("agent"), &json!(true))); assert_eq!(c.run(&["catalogue", "uncertify", "companies.phone"]).await.code, 0); assert!(c.run(&["catalogue", "history", "--about", "companies.phone"]).await.out.contains("uncertified"));
    let f = c.file("words.csv", "term,definition\nChurn,Clients who leave\n"); let o = c.run(&["catalogue", "import", &f]).await; assert!(o.out.contains("Churn") && o.err.contains("Nothing was changed"), "{} {}", o.out, o.err); assert!(c.run(&["catalogue", "import", &f, "--yes"]).await.out.contains("1 added")); assert!(c.run(&["catalogue", "export"]).await.out.contains("Clients who leave"));
    // Many at once: listed first, done with --yes, and an agreement is for people.
    let l = r#"[{"ref":"deals.value","body":"Before tax"},{"ref":"deals.source","body":"Who sent them"}]"#; let o = c.run(&["catalogue", "many", l]).await; assert!(o.code == 0 && o.out.contains("Who sent them") && o.err.contains("Nothing was changed"), "{} {}", o.out, o.err); assert!(!c.run(&["catalogue", "table", "deals"]).await.out.contains("Who sent them"));
    let f = c.file("many.json", l); assert!(c.run(&["catalogue", "many", &format!("@{f}"), "--yes"]).await.out.contains("2 changed")); assert!(c.run(&["catalogue", "table", "deals"]).await.out.contains("Who sent them")); assert_ne!(c.run(&["catalogue", "many", r#"[{"ref":"deals.value","certified":true}]"#, "--yes"]).await.code, 0); assert_ne!(c.run(&["catalogue", "many", "{}"]).await.code, 0);
    // The first context: what can be answered, what would be written down, and then it is.
    let o = c.run(&["catalogue", "start"]).await; assert!(o.code == 0 && o.out.contains("consulting") && o.err.contains("Answer what you can"), "{} {}", o.out, o.err); let a = r#"{"does":"We plan energy supply","names":{"companies":"Members"}}"#; let o = c.run(&["catalogue", "start", a]).await; assert!(o.code == 0 && o.out.contains("We plan energy supply") && o.err.contains("Nothing was changed"), "{} {}", o.out, o.err); assert!(!c.run(&["catalogue", "export"]).await.out.contains("We plan energy supply"));
    assert!(c.run(&["catalogue", "start", a, "--yes"]).await.out.contains("added")); assert!(c.run(&["catalogue", "export"]).await.out.contains("We plan energy supply")); let f = c.file("talk.txt", "Mandate: Work for one client\nHello\n"); let to = c.dir.join("draft.json").display().to_string(); let o = c.run(&["catalogue", "start", "--text", &f, "--out", &to]).await; assert!(o.code == 0 && o.err.contains("1 line"), "{} {}", o.out, o.err); assert!(c.run(&["catalogue", "import", &to]).await.out.contains("Mandate"));
    // A token that may only read can't write.
    let r = cli(&t, "read").await; for a in [&["catalogue", "many", l, "--yes"][..], &["catalogue", "start", a, "--yes"]] { assert_ne!(r.run(a).await.code, 0); } assert_ne!(r.run(&["catalogue", "note", "rule", "Be nice"]).await.code, 0); assert_eq!(r.run(&["catalogue", "gaps"]).await.code, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_are_set_up_followed_and_stopped() {
    let t = boot().await; let c = cli(&t, "write").await; let firm = t.post("/r/companies", json!({"name": "Globex"})).await["id"].as_str().unwrap().to_string();
    let o = c.run(&["agents", "templates", "invoice"]).await; assert!(o.code == 0 && o.out.contains("Looks at"), "{} {}", o.out, o.err);
    let a = c.json(&["agents", "new", "Tidier", "--rules", r#"{"areas": {"crm": "delete"}, "acts": {"delete": "ask"}}"#, "--until", "2099-01-01"]).await; let id = a["id"].as_str().unwrap().to_string(); assert!(a["expires_at"].as_str().unwrap().starts_with("2099-01-01"), "{a}");
    assert!(c.run(&["agents", "list"]).await.out.contains("Tidier")); assert!(c.run(&["agents", "sees", &id]).await.out.contains("Globex")); let o = c.run(&["agents", "show", &id]).await; assert!(o.out.contains("Asks first"), "{}", o.out);
    // With its own key it asks, and can't be more than it is.
    let key = t.post(&format!("/agents/{id}/key"), json!({})).await["key"].as_str().unwrap().to_string(); let me = Cli { url: c.url.clone(), token: key, dir: dir() };
    let o = me.run(&["delete", "companies", &firm]).await; assert!(o.code == 6 && o.err.contains("Waiting for a yes"), "{} {} {}", o.code, o.out, o.err); assert_ne!(me.run(&["agents", "new", "Twin", "--template", "look-only"]).await.code, 0);
    let more = me.json(&["agents", "ask-more", "--why", "To plan calls", "--area", "projects=view"]).await; let l = c.run(&["agents", "requests"]).await; assert!(l.out.contains("Globex") && l.out.contains("Tidier"), "{} {}", l.out, l.err); let r = more["id"].as_str().unwrap(); assert!(c.run(&["agents", "requests", r]).await.out.contains("To plan calls")); assert_eq!(me.run(&["agents", "withdraw", r]).await.code, 0);
    let log = c.run(&["agents", "log", &id, "--outcome", "asked"]).await; assert!(log.out.contains("asked"), "{}", log.out);
    assert_eq!(c.run(&["agents", "pause", &id]).await.code, 0); assert_ne!(me.run(&["list", "companies"]).await.code, 0); assert_eq!(c.run(&["agents", "resume", &id]).await.code, 0); assert_eq!(me.run(&["list", "companies"]).await.code, 0); assert_eq!(c.run(&["agents", "end", &id]).await.code, 0); assert_ne!(me.run(&["list", "companies"]).await.code, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_graph_is_walked() {
    let t = boot().await; let c = cli(&t, "read").await; let g = t.post("/r/companies", json!({"name": "Globex"})).await; let p = t.post("/r/projects", json!({"name": "Website", "company_id": g["id"]})).await; let (g, p) = (g["id"].as_str().unwrap(), p["id"].as_str().unwrap());
    let o = c.run(&["graph", "show", "company", g]).await; assert!(o.code == 0 && o.out.contains("Website (project)") && o.out.contains("project.company_id"), "{} {}", o.out, o.err); assert_eq!(c.json(&["graph", "show", "company", g, "--kinds", "deal"]).await["edges"], json!([]));
    assert_eq!(c.json(&["graph", "path", &format!("project:{p}"), &format!("company:{g}")]).await["steps"], 1); assert!(c.run(&["graph", "find", "webs"]).await.out.contains(p)); assert!(c.run(&["graph", "recent"]).await.out.contains("Globex"));
    assert_ne!(c.run(&["graph", "show", "company", p]).await.code, 0);
}
#[tokio::test(flavor = "multi_thread")]
async fn duplicates_are_found_and_merged() {
    let t = boot().await; let c = cli(&t, "write").await; let r = cli(&t, "read").await;
    let a = c.json(&["create", "companies", "name=Globex", "website=globex.example"]).await; let b = c.json(&["create", "companies", "name=Globex Ltd", "website=www.globex.example", "phone=0113 496 0000"]).await; let (a, b) = (a["id"].as_str().unwrap(), b["id"].as_str().unwrap());
    let o = r.run(&["duplicates", "check", "companies", "website=https://globex.example"]).await; assert!(o.code == 0 && o.out.contains("certain") && o.out.contains(a), "{} {}", o.out, o.err);
    assert_eq!(c.run(&["duplicates", "scan"]).await.code, 0); let v = r.json(&["duplicates", "list", "companies"]).await; assert_eq!((&v["total"], &v["data"][0]["level"]), (&json!(1), &json!("certain"))); let pair = v["data"][0]["id"].as_str().unwrap();
    assert_eq!(c.run(&["duplicates", "dismiss", pair]).await.code, 0); assert_eq!(c.json(&["duplicates", "list"]).await["total"], 0); assert_eq!(c.run(&["duplicates", "reopen", pair]).await.code, 0);
    let o = c.run(&["duplicates", "merge", "companies", a, b, "--preview"]).await; assert!(o.code == 0 && o.err.contains("goes into"), "{}", o.err); assert_ne!(r.run(&["duplicates", "merge", "companies", a, b, "--yes"]).await.code, 0);
    let o = c.run(&["duplicates", "merge", "companies", a, b]).await; assert!(o.code == 2 && o.err.contains("--yes") && o.err.contains("0113"), "{}", o.err);
    let v = c.json(&["duplicates", "merge", "companies", a, b, "--yes"]).await; assert_eq!(c.json(&["get", "companies", b]).await["id"], a);
    assert_eq!(c.run(&["duplicates", "undo", v["merge_id"].as_str().unwrap()]).await.code, 0); assert_eq!(c.json(&["get", "companies", b]).await["id"], b); assert!(c.run(&["duplicates", "merges"]).await.out.contains("undone"));
    assert!(c.run(&["duplicates", "merge-certain", "companies", "--yes"]).await.out.starts_with("Merged 1"));
    let f = c.file("clients.csv", "Name,Website\nGlobex,globex.example\nInitech,\nInitech Ltd,\n"); let o = c.run(&["import", "file", &f, "--into", "companies", "--preview"]).await; assert!(o.err.contains("1 new, 1 already here, 1 unsure") && o.err.contains("row:2"), "{}", o.err);
    c.json(&["import", "file", &f, "--into", "companies", "--existing", "ask", "--yes"]).await; assert_eq!(c.json(&["list", "companies"]).await["total"], 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn records_from_creation_to_deletion() {
    let t = boot().await; let c = cli(&t, "write").await;
    c.json(&["create", "custom_fields", "resource=companies", "key=tier", "name=Tier", "type=text"]).await;
    let v = c.json(&["create", "companies", "name=Globex", "phone=0123", "payment_terms_days=30", "tags=a, b", "custom.tier=gold"]).await; assert_eq!((&v["phone"], &v["payment_terms_days"], &v["tags"], &v["custom"]["tier"]), (&json!("0123"), &json!(30), &json!(["a", "b"]), &json!("gold"))); let id = v["id"].as_str().unwrap();
    let v = c.json(&["update", "companies", id, "phone="]).await; assert!(v["phone"].is_null());
    c.json(&["create", "companies", "--data", r#"{"name":"Evil \u001b[2J Corp"}"#]).await;
    let o = c.run(&["list", "companies", "--sort", "-name"]).await; assert!(o.out.starts_with("NAME") && o.out.contains(id) && !o.out.contains('\u{1b}'), "{}", o.out);
    let v = c.json(&["list", "companies", "--filter", r#"{"field":"name","op":"eq","value":"Globex"}"#]).await; assert_eq!(v["total"], 1);
    assert!(c.run(&["schema", "companies"]).await.out.contains("required")); assert!(c.run(&["get", "companies", id]).await.out.contains("Globex"));
    assert_eq!(c.run(&["delete", "companies", id]).await.code, 0); let o = c.run(&["get", "companies", id]).await; assert_eq!((o.code, o.out.as_str()), (4, "")); assert!(o.err.contains("not found"));
    let v = c.json(&["call", "list_records", "--args", r#"{"resource":"companies"}"#]).await; assert_eq!(v["total"], 1); assert!(c.run(&["tools"]).await.out.contains("query_items")); assert_eq!(c.json(&["tools", "search"]).await["effect"], "read");
    c.json(&["time", "log", "1h30m", "--note", "Review", "--date", "2026-01-05"]).await; assert_eq!(t.get("/r/time_entries").await["data"][0]["minutes"], 90);
}

#[tokio::test(flavor = "multi_thread")]
async fn exit_codes_and_sign_in() {
    let t = boot().await; let c = cli(&t, "read").await;
    assert_eq!(c.run(&["create", "companies", "name=X"]).await.code, 1); assert_eq!(c.run(&["create", "companies", "nme=X"]).await.code, 2); assert_eq!(c.run(&["frobnicate"]).await.code, 2); assert_eq!(c.run(&["list", "nothings"]).await.code, 4);
    let o = Cli { url: c.url.clone(), token: "bad".into(), dir: dir() }.run(&["whoami"]).await; assert_eq!(o.code, 3); let o = Cli { url: "http://127.0.0.1:1".into(), token: "x".into(), dir: dir() }.run(&["whoami"]).await; assert_eq!(o.code, 5, "{}", o.err);
    let bare = |args: &[&str]| { let mut k = c.cmd(args); k.env_remove("KEYSTEAD_URL").env_remove("KEYSTEAD_TOKEN"); k };
    assert_eq!(Cli::finish(bare(&["whoami"]), "").await.code, 3);
    let o = Cli::finish(bare(&["login", "--url", "http://work.example.com"]), "tok\n").await; assert_eq!(o.code, 2); assert!(o.err.contains("isn't encrypted"));
    let o = Cli::finish(bare(&["login", "--url", &c.url]), &format!("{}\n", c.token)).await; assert_eq!(o.code, 0, "{}", o.err); assert!(!o.out.contains(&c.token));
    #[cfg(unix)] { use std::os::unix::fs::PermissionsExt; assert_eq!(std::fs::metadata(c.dir.join("config.json")).unwrap().permissions().mode() & 0o777, 0o600); }
    let o = Cli::finish(bare(&["whoami"]), "").await; assert_eq!(o.code, 0); assert!(o.out.contains("owner@example.com") && o.out.contains("Acme"), "{}", o.out);
    // A saved token never goes to a server named by the environment.
    let mut k = bare(&["whoami"]); k.env("KEYSTEAD_URL", "http://127.0.0.1:1"); assert_eq!(Cli::finish(k, "").await.code, 3);
    assert_eq!(Cli::finish(bare(&["logout"]), "").await.code, 0); assert_eq!(Cli::finish(bare(&["whoami"]), "").await.code, 3); assert!(Cli::finish(bare(&["completions", "bash"]), "").await.out.contains("keystead"));
}

#[tokio::test(flavor = "multi_thread")]
async fn imports_files_and_bundles() {
    let t = boot().await; let c = cli(&t, "write").await; let f = c.file("people.csv", "First name,Last name,Email\nAda,Lovelace,ada@x.io\nAlan,Turing,alan@x.io\n");
    let o = c.run(&["import", "file", &f, "--preview"]).await; assert_eq!(o.code, 0, "{}", o.err); assert!(o.out.contains("first_name") && o.err.contains("2 rows")); assert_eq!(t.get("/r/contacts").await["total"], 0);
    let v = c.json(&["import", "file", &f, "--yes"]).await; assert_eq!(v["stats"]["created"], 2); let id = v["id"].as_str().unwrap(); assert!(c.run(&["import", "list"]).await.out.contains(id)); assert!(c.run(&["import", "status", id]).await.out.contains("created 2"));
    let o = c.run(&["import", "rollback", id]).await; assert!(o.out.contains("2 contact"), "{}", o.out); assert_eq!(t.get("/r/contacts").await["total"], 0);
    let bad = c.file("time.csv", "User,Date,Hours,Description\nghost@x.io,2026-01-05,2,Boo\n"); let o = c.run(&["import", "file", &bad, "--into", "time_entries", "-y"]).await; assert_eq!(o.code, 1); assert!(o.err.contains("isn't a member"), "{}", o.err);
    let b = c.file("b.json", r#"{"source":"old","records":[{"type":"company","external_id":1,"data":{"name":"Acme"}}]}"#);
    assert!(c.run(&["import", "bundle", &b, "--dry-run"]).await.out.contains("Dry run. Created 1")); assert_eq!(c.run(&["import", "bundle", &b]).await.code, 0); assert_eq!(c.json(&["import", "bundle", &b]).await["unchanged"], 1); assert!(c.run(&["import", "sources"]).await.out.contains("csv"));
}

#[tokio::test(flavor = "multi_thread")]
async fn agent_over_pipes() {
    let t = boot().await; let c = cli(&t, "write").await; let mut p = c.cmd(&["mcp"]).spawn().unwrap(); let mut i = p.stdin.take().unwrap(); let mut o = BufReader::new(p.stdout.take().unwrap()).lines();
    let mut ask = async |m: Value| { i.write_all(format!("{m}\n").as_bytes()).await.unwrap(); serde_json::from_str::<Value>(&o.next_line().await.unwrap().unwrap()).unwrap() };
    let v = ask(json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": "c", "version": "1"}}})).await; assert_eq!(v["result"]["serverInfo"]["name"], "keystead");
    let v = ask(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "create_record", "arguments": {"resource": "companies", "data": {"name": "Pipe"}}}})).await; assert_eq!(v["result"]["structuredContent"]["name"], "Pipe");
    let v = ask(json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "get_schema", "arguments": {}, "_meta": {"io.modelcontextprotocol/protocolVersion": "2026-07-28"}}})).await; assert_eq!((&v["id"], &v["result"]["resultType"]), (&json!(3), &json!("complete")));
    i.write_all(b"not json\n").await.unwrap(); drop(i); let v: Value = serde_json::from_str(&o.next_line().await.unwrap().unwrap()).unwrap(); assert_eq!(v["error"]["code"], -32700); assert!(o.next_line().await.unwrap().is_none()); assert!(p.wait().await.unwrap().success());
    let c = Cli { url: c.url.clone(), token: "revoked".into(), dir: dir() }; let o = Cli::finish(c.cmd(&["mcp"]), "{\"jsonrpc\":\"2.0\",\"id\":9,\"method\":\"ping\"}\n").await; let v: Value = serde_json::from_str(&o.out).unwrap(); assert_eq!((&v["id"], &v["error"]["code"]), (&json!(9), &json!(-32603)));
}

/// Board routes belong to another module, so this checks the client against the shapes in docs/API.md.
#[tokio::test(flavor = "multi_thread")]
async fn board_commands_translate_names_to_ids() {
    let b = json!({"board": {"id": "b1", "name": "Website"}, "groups": [{"id": "g1", "name": "Doing"}], "columns": [{"key": "status", "name": "Status", "type": "status", "scope": "item", "settings": {"options": [{"id": "o1", "label": "Done"}]}}, {"key": "due", "name": "Due date", "type": "date", "scope": "item", "settings": {}}, {"key": "owner", "name": "Owner", "type": "people", "scope": "item", "settings": {"multiple": true}}]});
    let r = Router::new().route("/api/v1/boards", get(|| async { Json(json!([{"id": "b1", "name": "Website"}, {"id": "b2", "name": "Twin"}, {"id": "b3", "name": "twin"}])) })).route("/api/v1/boards/b1", get(move || async move { Json(b) }))
        .route("/api/v1/org/members", get(|| async { Json(json!([{"user_id": "u1", "email": "a@x.io", "name": "Ann"}])) })).route("/api/v1/boards/b1/items", post(|Json(b): Json<Value>| async { Json(b) }))
        .route("/api/v1/boards/b1/items/query", post(|Json(b): Json<Value>| async move { assert_eq!(b["group_id"], "g1"); Json(json!({"data": [{"id": "i1", "name": "Header", "cells": {"status": "o1", "due": {"date": "2026-02-01"}}}], "total": 1})) }));
    let c = Cli { url: listen(r).await, token: "t".into(), dir: dir() };
    let v = c.json(&["items", "create", "website", "Fix header", "status=done", "Due date=2026-02-01", "owner=a@x.io", "--group", "doing"]).await; assert_eq!(v, json!({"name": "Fix header", "cells": {"status": "o1", "due": {"date": "2026-02-01"}, "owner": [{"id": "u1", "kind": "user"}]}, "group_id": "g1"}));
    let o = c.run(&["items", "list", "Website", "--group", "Doing"]).await; assert!(o.out.contains("Done") && o.out.contains("2026-02-01") && o.out.contains("i1"), "{}{}", o.out, o.err);
    let o = c.run(&["items", "create", "Website", "X", "status=Nope"]).await; assert_eq!(o.code, 2); assert!(o.err.contains("Options: Done")); assert_eq!(c.run(&["items", "list", "Twin"]).await.code, 2); assert_eq!(c.run(&["boards", "Missing"]).await.code, 4); assert!(c.run(&["boards", "b1"]).await.out.contains("Due date"));
}

#[tokio::test(flavor = "multi_thread")]
async fn large_files_go_in_and_whole_lists_come_out() {
    let t = boot().await; keystead_server::bulk::spawn(&t.app); let c = cli(&t, "write").await;
    let mut s = String::from("external_id,name,phone,Rep\n"); for i in 0..2500 { s += &format!("{i},Firm {i},{i},x\n"); } s += "x,,1,x\n"; let f = c.file("clients.csv", &s); let fix = c.dir.join("fix.csv").display().to_string();
    let o = c.run(&["import", &f, "--into", "companies"]).await; assert!(o.code != 0 && o.err.contains("Rep"), "{}", o.err); assert_eq!(t.get("/r/companies").await["total"], 0);
    let o = c.run(&["import", &f, "--into", "companies", "--source", "old", "--map", "Rep=skip", "--rejected", &fix]).await; assert!(o.code == 1 && o.out.contains("created 2500") && o.out.contains("rejected 1"), "{} {}", o.out, o.err);
    let bad = std::fs::read_to_string(&fix).unwrap(); assert!(bad.contains("external_id,name,phone,Rep,_row,_field,_error") && bad.contains("2501,name"), "{bad}"); std::fs::write(&fix, bad.replace("x,,1", "x,Last,1")).unwrap();
    let o = c.run(&["import", &fix, "--into", "companies", "--source", "old", "--map", "Rep=skip", "--upsert"]).await; assert_eq!((o.code, o.out.contains("created 1")), (0, true), "{} {}", o.out, o.err);
    let out = c.dir.join("all.csv").display().to_string(); assert_eq!(c.run(&["export", "companies", "-o", &out, "--sort", "name"]).await.code, 0); assert_eq!(std::fs::read_to_string(&out).unwrap().lines().count(), 2502);
    let o = c.run(&["export", "companies", "--format", "ndjson", "--filter", r#"{"field":"name","op":"eq","value":"Last"}"#]).await; assert_eq!(o.out.lines().count(), 1, "{}", o.err);
    let l = c.json(&["import", "jobs"]).await; let id = l["data"].as_array().unwrap().iter().find(|j| j["created"] == 2500).unwrap()["id"].as_str().unwrap().to_string();
    let o = c.run(&["import", "job", &id, "--undo"]).await; assert!(o.out.contains("undone"), "{} {}", o.out, o.err); assert_eq!(t.get("/r/companies").await["total"], 1);
    let r = cli(&t, "read").await; assert_ne!(r.run(&["import", &f, "--into", "companies"]).await.code, 0); assert_eq!(c.run(&["import"]).await.code, 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_question_is_answered_with_its_sources() {
    let t = boot().await; let c = cli(&t, "write").await; let a = ai::ai().await; t.post("/r/companies", json!({"name": "Globex"})).await;
    assert!(c.run(&["ask", "Hi"]).await.err.contains("switched off")); assert!(c.run(&["assistant", "status"]).await.out.starts_with("Off"));
    let o = Cli::finish(c.cmd(&["assistant", "connect", "anthropic", "--address", &a.url]), "sk-secret-key\n").await; assert!(o.code == 0 && o.out.contains("Nothing was sent") && !o.out.contains("sk-secret"), "{} {}", o.out, o.err);
    assert!(c.run(&["assistant", "test"]).await.out.contains("answers")); let o = c.run(&["assistant", "set", "enabled=true", "month_cost=50", "person_tokens=none"]).await; assert!(o.out.starts_with("On") && o.out.contains("Questions go to Anthropic"), "{} {}", o.out, o.err);
    a.plan([ai::call("list_records", json!({"resource": "companies"})), ai::say("You have one company, Globex [S1].\nIt is worth 98765.")]); let o = c.run(&["ask", "which", "companies?"]).await;
    assert!(o.code == 0 && o.out.contains("You have one company") && o.out.contains("Sources") && o.err.contains("98765 is in none of the sources"), "{} {}", o.out, o.err); let h = c.run(&["assistant", "chats", "globex"]).await; assert!(h.out.contains("which companies?"), "{}", h.out);
    a.plan([ai::say("Yes.")]); let id = c.json(&["assistant", "chats"]).await["data"][0]["id"].as_str().unwrap().to_string(); let v = c.json(&["ask", "Sure?", "--chat", &id]).await; assert_eq!((&v["status"], &v["chat_id"]), (&json!("done"), &json!(id)));
    let first = c.json(&["assistant", "show", &id]).await["turns"][0]["id"].as_str().unwrap().to_string(); assert!(c.run(&["assistant", "source", &first, "1"]).await.out.contains("Globex")); assert!(c.run(&["assistant", "usage"]).await.out.contains("claude-opus-5-6"));
    assert_eq!(c.run(&["assistant", "forget", &id]).await.code, 0); assert_eq!(c.json(&["assistant", "chats"]).await["total"], 0); assert_eq!(c.run(&["assistant", "disconnect"]).await.code, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn formulas_are_tried_kept_changed_and_used() {
    let t = boot().await; let (c, r) = (cli(&t, "write").await, cli(&t, "read").await); for (n, v) in [("One", 1000), ("Two", 500)] { t.post("/r/deals", json!({"name": n, "value": v})).await; }
    assert!(r.run(&["formula", "functions"]).await.out.contains("DATE_DIFF")); let o = r.run(&["formula", "check", "deals", "{Value} * 2"]).await; assert!(o.code == 0 && o.out.contains("each record") && o.out.contains("2000"), "{} {}", o.out, o.err); let o = r.run(&["formula", "check", "deals", "1 + {Nope}"]).await; assert!(o.out.contains("\n    ^\n") && o.out.contains("no field"), "{}", o.out);
    assert_eq!(r.json(&["formula", "check", "deals", "{formula.a} + 1", "--formula-too", "a={value}", "--kind", "text", "--name", "N", "--filter", r#"{"field": "name", "op": "eq", "value": "One"}"#]).await["examples"]["count"], 1); assert!(r.json(&["formula", "check", "deals", "1", "--no-examples"]).await.get("examples").is_none()); assert_eq!(r.run(&["formula", "suggest", "deals"]).await.code, 0);
    let q = r.json(&["query", "deals", "--show", "formula.mean", "--formula", "mean:money=SUM({value}) / COUNT_RECORDS()"]).await; assert_eq!(q["rows"][0]["value"], 750, "{q}");
    assert_ne!(r.run(&["formula", "keep", "deals", "Twice", "{value} * 2"]).await.code, 0); let k = c.json(&["formula", "keep", "deals", "Twice", "{value} * 2", "--kind", "money", "--key", "twice", "--description", "Double", "--editors", "me"]).await; let id = k["id"].as_str().unwrap().to_string(); assert_eq!((&k["key"], &k["kind"], &k["editors"]), (&json!("twice"), &json!("money"), &json!([])));
    assert!(r.run(&["formula", "list", "deals"]).await.out.contains("Twice")); t.post("/r/saved_reports", json!({"name": "Uses it", "type": "query", "settings": {"query": {"source": "deals", "measures": ["sum:formula.twice"]}}})).await; assert!(r.json(&["formula", "show", &id]).await["uses"].to_string().contains("Uses it"));
    let o = c.run(&["formula", "change", &id, "--formula", "{value} * 3"]).await; assert!(o.code == 1 && o.err.contains("Uses it"), "{} {}", o.code, o.err); let v = c.json(&["formula", "change", &id, "--formula", "{value} * 3", "--name", "Thrice", "--kind", "number", "--editors", "all", "--anyway"]).await; assert_eq!((&v["name"], &v["editors"]), (&json!("Thrice"), &Value::Null));
    assert_eq!(c.run(&["formula", "delete", &id]).await.code, 1); assert_eq!(c.run(&["formula", "delete", &id, "--anyway"]).await.code, 0); assert_eq!(r.run(&["formula", "show", &id]).await.code, 4);
    // From a sentence, once the organisation has an assistant.
    assert_ne!(c.run(&["formula", "describe", "deals", "twice the value"]).await.code, 0); let a = ai::ai().await; t.put("/assistant/connection", json!({"provider": "anthropic", "address": a.url, "key": "k", "model": "claude-opus-5-6"})).await; t.post("/assistant/connection/test", json!({})).await; t.patch("/assistant/settings", json!({"enabled": true})).await;
    a.plan([ai::say(r#"{"name": "Twice", "formula": "{value} * 2", "kind": "money"}"#)]); let v = c.json(&["formula", "describe", "deals", "twice the value"]).await; assert_eq!(v["formula"], "{value} * 2", "{v}");
}
