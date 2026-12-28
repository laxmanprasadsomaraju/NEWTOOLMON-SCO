//! Emergency stop: every door shuts at once where it is kept, owners always get in, and what was paused one by one stays paused.
mod common; mod kit;
#[path = "common/biz.rs"] mod biz;
#[path = "common/sign.rs"] mod sign;
use axum::{body::Body, http::{Method as M, Request, StatusCode as S}};
use common::{T, boot};
use futures::StreamExt;
use keystead_server::{ctx::{Tx, Who}, platform::mail};
use kit::*;
use serde_json::{Value, json};
use tower::ServiceExt;

async fn stop(t: &T, kinds: &[&str]) { t.post("/org/stops", json!({"kinds": kinds, "password": PASSWORD})).await; }
async fn stop_project(t: &T, p: &Value) { t.post("/org/stops", json!({"kinds": ["project"], "project_id": p["id"], "password": PASSWORD})).await; }
async fn go(t: &T, more: Value) { let ids: Vec<Value> = t.get("/org/stops").await["on"].as_array().unwrap().iter().map(|s| s["id"].clone()).collect(); let mut b = json!({"ids": ids, "password": PASSWORD}); b.as_object_mut().unwrap().extend(more.as_object().unwrap().clone()); t.post("/org/stops/end", b).await; }
fn last(v: &Value) -> String { v.as_str().unwrap_or_else(|| panic!("no address in {v}")).rsplit('/').next().unwrap().into() }
async fn n(t: &T, q: &str) -> i64 { one(t, &format!("select count(*)::int as n from {q}")).await["n"].as_i64().unwrap() }
async fn get(t: &T, p: &str) -> S { t.req(M::GET, p, Value::Null).await.0 }
async fn bearer(t: &T, k: &str, p: &str) -> (S, Value) { let (s, _, v) = raw(t, M::GET, p, &[("authorization", &format!("Bearer {k}"))], Value::Null).await; (s, v) }
async fn login(t: &T, email: &str) -> (S, Value) { let (s, _, v) = raw(t, M::POST, "/auth/login", &[], json!({"email": email, "password": PASSWORD})).await; (s, v) }
async fn guest(t: &T, company: &Value) -> T {
    let inv = t.post(&format!("/companies/{}/portal/people", company["id"].as_str().unwrap()), json!({"email": "ana@client.test"})).await;
    let (s, h, v) = raw(t, M::POST, &format!("/auth/invite/{}", last(&inv["url"])), &[], json!({"name": "Ana", "password": PASSWORD})).await; assert!(s.is_success(), "{v}");
    T { cookie: session(&h), user: v["user_id"].as_str().unwrap().into(), ..t.fork() }
}
async fn doc(t: &T) -> Value { t.post("/r/docs", json!({"title": "Plan"})).await }

#[tokio::test]
async fn everything_outside_shuts_and_opens() {
    let t = boot().await; let b = board(&t, "main").await; let c = t.post("/r/companies", json!({"name": "Acme"})).await; let ana = guest(&t, &c).await; let d = doc(&t).await;
    let mut doors: Vec<(M, String, Value)> = vec![];
    let share = last(&t.post("/share-links", json!({"object_type": "doc", "object_id": d["id"]})).await["url"]); doors.push((M::POST, format!("/public/share/{share}"), json!({})));
    let gone = t.post("/share-links", json!({"object_type": "board", "object_id": b.id})).await; let was_off = last(&gone["url"]); t.del(&format!("/share-links/{}", gone["id"].as_str().unwrap())).await;
    doors.push((M::GET, format!("/public/calendar/{}", last(&t.post("/calendar-feed", json!({})).await["url"])), Value::Null));
    let f = t.post(&format!("/boards/{}/forms", b.id), json!({"title": "Ask", "settings": {"fields": [{"column": "points"}]}})).await; doors.push((M::GET, format!("/public/forms/{}", f["token"].as_str().unwrap()), Value::Null)); doors.push((M::POST, format!("/public/forms/{}", f["token"].as_str().unwrap()), json!({"answers": {"name": "x", "points": 1}})));
    let l = t.post("/calendar/booking-links", json!({"name": "Call"})).await; doors.push((M::GET, format!("/public/booking/{}", last(&l["url"])), Value::Null));
    let r = t.post("/r/rooms", json!({"name": "Welcome"})).await; doors.push((M::GET, format!("/public/rooms/{}", last(&t.put(&format!("/rooms/{}/share", r["id"].as_str().unwrap()), json!({})).await["url"])), Value::Null));
    let a = t.sent(json!({"title": "Terms", "company_id": c["id"]}), &[sign::person("Ada", 1)]).await; let to = a["recipients"][0]["id"].as_str().unwrap();
    let url = t.post(&format!("/agreements/{}/recipients/{to}/link", a["agreement"]["id"].as_str().unwrap()), json!({})).await["url"].clone(); doors.push((M::GET, format!("/public/sign/{}", last(&url)), Value::Null));
    doors.push((M::GET, format!("/public/privacy/{}", one(&t, "select slug from orgs where id = cur_org()").await["slug"].as_str().unwrap()), Value::Null));
    for (m, p, body) in &doors { let (s, _, v) = raw(&t, m.clone(), p, &[], body.clone()).await; assert!(s.is_success(), "{m} {p} {s} {v}"); }
    let items = n(&t, "items").await; assert_eq!(get(&ana, "/portal").await, S::OK);

    stop(&t, &["outside"]).await;
    for (m, p, body) in &doors { let (s, _, v) = raw(&t, m.clone(), p, &[], body.clone()).await; assert_eq!((s, &v["error"]["code"], &v["error"]["field"]), (S::SERVICE_UNAVAILABLE, &json!("stopped"), &json!("outside")), "{m} {p} {v}"); }
    // Being signed in as the owner doesn't open a public address either: it would look as if it worked.
    assert_eq!(t.req(M::POST, &format!("/public/share/{share}"), json!({})).await.0, S::SERVICE_UNAVAILABLE);
    assert_eq!(n(&t, "items").await, items); assert_eq!(get(&ana, "/portal").await, S::FORBIDDEN); assert_eq!(login(&t, "ana@client.test").await.0, S::FORBIDDEN);
    for p in ["/r/companies", "/boards", "/org/members"] { assert_eq!(get(&t, p).await, S::OK, "people inside work on"); }
    assert_eq!(t.get("/auth/me").await["stops"][0]["kind"], "outside");

    go(&t, json!({})).await; for (m, p, body) in &doors { assert!(raw(&t, m.clone(), p, &[], body.clone()).await.0.is_success(), "{m} {p}"); }
    assert_eq!(get(&ana, "/portal").await, S::OK); assert_eq!(raw(&t, M::POST, &format!("/public/share/{was_off}"), &[], json!({})).await.0, S::NOT_FOUND, "what was taken back stays so");
}

#[tokio::test]
async fn agents_and_tokens_stand_still() {
    let t = boot().await; let b = board(&t, "main").await; let k = t.post("/auth/tokens", json!({"name": "Script", "scope": "write"})).await["token"].as_str().unwrap().to_string();
    let a = t.post("/agents", json!({"name": "Helper", "rules": {"areas": {"work": "change", "crm": "change", "automation": "delete"}, "acts": {"automation": "yes"}}})).await; let a_id = a["id"].as_str().unwrap().to_string(); let g = { let v = t.post(&format!("/agents/{a_id}/key"), json!({})).await; v["token"].as_str().or(v["key"].as_str()).unwrap().to_string() };
    let p = t.post("/agents", json!({"name": "Paused", "template": "look-only"})).await["id"].as_str().unwrap().to_string(); t.patch(&format!("/agents/{p}"), json!({"status": "paused"})).await;
    // Something the agent set up, which goes on without it.
    let (s, _, v) = raw(&t, M::POST, "/automations", &[("authorization", &format!("Bearer {g}"))], json!({"board_id": b.id, "name": "Hello", "trigger": {"type": "item_created"}, "actions": [{"type": "set_column", "column": "points", "value": 5}]})).await; assert!(s.is_success(), "{v}");
    let first = item(&t, &b, json!({"name": "One"})).await; run(&t).await; assert_eq!(read(&t, first).await["cells"]["points"], 5);
    stop(&t, &["agents"]).await;
    for k in [&k, &g] {
        let (s, v) = bearer(&t, k, "/r/companies").await; assert_eq!((s, &v["error"]["code"]), (S::FORBIDDEN, &json!("stopped")), "{v}");
        let r = Request::post("/api/v1/mcp").header("authorization", format!("Bearer {k}")).header("content-type", "application/json").body(Body::from(json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}).to_string())).unwrap(); assert_eq!(t.router.clone().oneshot(r).await.unwrap().status(), S::FORBIDDEN);
    }
    // The person borrowing an agent's limits in the app stands still too.
    assert_ne!(raw(&t, M::GET, "/r/companies", &[("cookie", &t.cookie), ("x-keystead", "1"), ("authorization", &format!("Bearer {g}"))], Value::Null).await.0, S::OK);
    let second = item(&t, &b, json!({"name": "Two"})).await; run(&t).await; assert_ne!(read(&t, second).await["cells"]["points"], 5, "what an agent set up waits with it");
    assert_eq!(get(&t, "/r/companies").await, S::OK);
    go(&t, json!({})).await; for k in [&k, &g] { assert_eq!(bearer(&t, k, "/r/companies").await.0, S::OK); }
    assert_eq!(one(&t, &format!("select status from agents where id = '{p}'")).await["status"], "paused"); assert_eq!(one(&t, &format!("select status from agents where id = '{a_id}'")).await["status"], "active");
}

/// A mail server that takes everything and counts.
async fn post_office() -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap(); let port = l.local_addr().unwrap().port(); let got: std::sync::Arc<std::sync::Mutex<Vec<String>>> = Default::default(); let log = got.clone();
    tokio::spawn(async move { loop { let (s, _) = l.accept().await.unwrap(); let log = log.clone(); tokio::spawn(async move { let (r, mut w) = s.into_split(); let mut r = BufReader::new(r).lines(); let mut data = false; let _ = w.write_all(b"220 hi\r\n").await;
        while let Ok(Some(line)) = r.next_line().await { let up = line.to_uppercase(); if let Some(a) = up.strip_prefix("RCPT TO:") { log.lock().unwrap().push(a.trim_matches(['<', '>']).to_lowercase()); }
            let say = if data { if line == "." { data = false; "250 ok\r\n" } else { continue } } else if up.starts_with("EHLO") { "250 localhost\r\n" } else if up == "DATA" { data = true; "354 go\r\n" } else { "250 ok\r\n" }; let _ = w.write_all(say.as_bytes()).await; } }); } });
    (format!("smtp://127.0.0.1:{port}"), got)
}
#[tokio::test]
async fn nothing_starts_or_leaves_until_it_may() {
    for waiting in ["send", "throw_away"] {
        let mut t = boot().await; let (url, got) = post_office().await; let mut cfg = (*t.app.cfg).clone(); cfg.smtp_url = Some(url); t.app.cfg = cfg.into(); let web = sink().await; let b = board(&t, "main").await; run(&t).await;
        let a = auto(&t, &b, json!({"type": "item_created"}), json!([{"type": "set_column", "column": "points", "value": 5}, {"type": "send_email", "to": "client@else.test", "subject": "Hi", "body": "Hi"}])).await;
        let off = auto(&t, &b, json!({"type": "item_created"}), json!([{"type": "set_column", "column": "status", "value": "done"}])).await; t.patch(&format!("/automations/{}", off["id"].as_str().unwrap()), json!({"enabled": false})).await;
        let daily = auto(&t, &b, json!({"type": "every", "unit": "day", "at": "09:00"}), json!([{"type": "create_item", "name": "Daily"}])).await;
        let hook = auto(&t, &b, json!({"type": "webhook_received"}), json!([{"type": "create_item", "name": "Called"}])).await; let path = hook["hook_url"].as_str().unwrap().split("/api/v1").nth(1).unwrap().to_string();
        t.post("/webhooks", json!({"url": web.url, "board_id": b.id})).await; t.post("/r/recurring_rules", json!({"kind": "item", "name": "Weekly", "template": {"board_id": b.id, "name": "Again"}, "rrule": {"freq": "weekly"}, "next_run": "2020-01-01"})).await;
        // One mail was on its way when the stop came.
        assert!(raw(&t, M::POST, "/auth/forgot", &[], json!({"email": "owner@example.com"})).await.0.is_success()); sql(&t, "insert into email_outbox (org_id, to_email, subject, body_text, purpose) values (cur_org(), 'report@else.test', 'Weekly figures', 'x', 'other')").await;
        stop(&t, &["sending"]).await; sql(&t, &format!("update automations set next_run_at = now() - interval '1 minute' where id = '{}'", daily["id"].as_str().unwrap())).await;
        let i = item(&t, &b, json!({"name": "New"})).await; run(&t).await; mail::run_due(&t.app).await.unwrap(); keystead_server::insight::saved::run_due(&t.app).await.unwrap(); keystead_server::insight::schedules::run_due(&t.app).await.unwrap(); keystead_server::business::jobs::run_due(&t.app).await.unwrap();
        assert_ne!(read(&t, i).await["cells"]["points"], 5); assert_eq!(n(&t, "items").await, 1, "no schedule, no repeat"); assert!(web.got.lock().unwrap().is_empty(), "no webhook"); assert!(runs(&t, &a).await.is_empty());
        assert!(!got.lock().unwrap().iter().any(|x| x == "report@else.test"), "{got:?}"); assert!(got.lock().unwrap().iter().any(|x| x == "owner@example.com"), "what people need to get in still goes");
        let (s, _, v) = raw(&t, M::POST, &path, &[], json!({})).await; assert_eq!((s, &v["error"]["code"]), (S::SERVICE_UNAVAILABLE, &json!("stopped")), "{v}");
        go(&t, json!({"waiting": waiting})).await; sql(&t, "update email_outbox set next_attempt_at = now() where status = 'queued'").await; run(&t).await; mail::run_due(&t.app).await.unwrap();
        let sent = got.lock().unwrap().iter().any(|x| x == "report@else.test"); let hooks = web.got.lock().unwrap().iter().any(|(_, b)| String::from_utf8_lossy(b).contains(&i.to_string()));
        if waiting == "send" { assert!(sent && hooks, "{got:?}"); } else { assert!(!hooks, "thrown away"); }
        assert_eq!((n(&t, "items where name = 'Daily'").await, n(&t, "items where name = 'Again'").await), (1, 1), "once, not once for each time missed");
        let j = item(&t, &b, json!({"name": "Later"})).await; run(&t).await; let c = read(&t, j).await["cells"].clone(); assert_eq!(c["points"], 5); assert_ne!(c["status"], "done", "paused before, paused after"); assert!(raw(&t, M::POST, &path, &[], json!({})).await.0.is_success());
    }
}

#[tokio::test]
async fn everybody_out_but_owners() {
    let t = boot().await; keystead_server::spawn_workers(&t.app); let ann = join(&t, "ann@example.com", "admin").await; let bob = join(&t, "bob@example.com", "member").await; let second = join(&t, "zoe@example.com", "owner").await;
    let k = ann.post("/auth/tokens", json!({"name": "Script", "scope": "read"})).await["token"].as_str().unwrap().to_string(); let mine = t.post("/auth/tokens", json!({"name": "Own", "scope": "read"})).await["token"].as_str().unwrap().to_string();
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await; let r = Request::get("/api/v1/events/stream").header("cookie", &bob.cookie).body(Body::empty()).unwrap(); let mut live = t.router.clone().oneshot(r).await.unwrap().into_body().into_data_stream();
    let inv = t.post("/org/invites", json!({"email": "new@example.com", "role": "member"})).await;
    // A second server knows at once: nothing is remembered from one request to the next.
    let other = T { router: keystead_server::router(t.app.clone()), ..bob.fork() }; assert_eq!(get(&other, "/auth/me").await, S::OK);
    stop(&t, &["people"]).await;
    for x in [&ann, &bob, &other] { let (s, v) = x.req(M::GET, "/auth/me", Value::Null).await; assert_eq!((s, &v["error"]["code"], &v["error"]["field"]), (S::FORBIDDEN, &json!("stopped"), &json!("people")), "{v}"); }
    tokio::time::timeout(std::time::Duration::from_secs(10), async { while let Some(Ok(_)) = live.next().await {} }).await.expect("an open page stops hearing news within seconds");
    assert_eq!(bearer(&t, &k, "/auth/me").await.0, S::FORBIDDEN); assert_eq!(bearer(&t, &mine, "/auth/me").await.0, S::OK);
    let (s, v) = login(&t, "bob@example.com").await; assert_eq!((s, &v["error"]["code"]), (S::FORBIDDEN, &json!("stopped")), "{v}"); assert!(!raw(&t, M::POST, &format!("/auth/invite/{}", last(&inv["url"])), &[], json!({"name": "New", "password": PASSWORD})).await.0.is_success(), "an invitation opens nothing now");
    // Owners: those inside, and those who sign in now.
    for x in [&t, &second] { assert_eq!(get(x, "/r/companies").await, S::OK); } assert_eq!(login(&t, "zoe@example.com").await.0, S::OK);
    // Signing out always works.
    assert!(bob.req(M::POST, "/auth/logout", json!({})).await.0.is_success());
    go(&t, json!({})).await; assert_eq!(get(&ann, "/auth/me").await, S::OK, "back in without signing in again"); assert_eq!(login(&t, "bob@example.com").await.0, S::OK);
    // Whoever has the server's shell can open it as well.
    stop(&t, &["people"]).await; let slug = one(&t, "select slug from orgs where id = cur_org()").await["slug"].as_str().unwrap().to_string(); keystead_server::security::unlock(&t.app, &slug).await.unwrap(); assert_eq!(get(&ann, "/auth/me").await, S::OK);
}

#[tokio::test]
async fn one_project_disappears_for_everybody_but_owners() {
    let t = boot().await; let ann = join(&t, "ann@example.com", "admin").await; let c = t.post("/r/companies", json!({"name": "Acme"})).await; let ana = guest(&t, &c).await; let web = sink().await; let (b, b2) = (board(&t, "main").await, board(&t, "main").await);
    let new = |n: &str, b: &Board| json!({"name": n, "company_id": c["id"], "board_id": b.id, "manager_id": ann.user, "status": "active"}); let p = t.post("/r/projects", new("Zebra", &b)).await; let q = t.post("/r/projects", new("Okapi", &b2)).await; let pid = p["id"].as_str().unwrap().to_string();
    for (x, b) in [(&p, &b), (&q, &b2)] { t.put(&format!("/projects/{}/portal", x["id"].as_str().unwrap()), json!({"shares": ["tasks"]})).await; auto(&t, b, json!({"type": "item_created"}), json!([{"type": "set_column", "column": "points", "value": 5}])).await; }
    let i = item(&t, &b, json!({"name": "Secret plan"})).await; run(&t).await; ann.post("/r/time_entries", json!({"project_id": p["id"], "date": chrono::Utc::now().date_naive(), "minutes": 60, "note": "mine"})).await; t.post("/webhooks", json!({"url": web.url})).await;
    let share = last(&t.post("/share-links", json!({"object_type": "board", "object_id": b.id})).await["url"]); let k = t.post("/auth/tokens", json!({"name": "Own", "scope": "read"})).await["token"].as_str().unwrap().to_string();
    let quote = t.post("/r/documents", json!({"kind": "quote", "company_id": c["id"], "project_id": p["id"]})).await; t.post("/r/docs", json!({"title": "Zebra notes", "object_type": "project", "object_id": p["id"]})).await;
    let projects = async |x: &T| x.get("/r/projects").await["data"].as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(projects(&ann).await.len(), 2); assert_eq!(ana.get("/portal").await["projects"].as_array().unwrap().len(), 2); assert!(raw(&t, M::POST, &format!("/public/share/{share}"), &[], json!({})).await.0.is_success());

    stop_project(&t, &p).await; web.got.lock().unwrap().clear();
    assert_eq!(projects(&ann).await, ["Okapi"]); assert_eq!(projects(&t).await.len(), 2, "owners see to it");
    for path in [format!("/r/projects/{pid}"), format!("/boards/{}", b.id), format!("/items/{i}"), format!("/r/documents/{}", quote["id"].as_str().unwrap())] { assert_eq!(get(&ann, &path).await, S::NOT_FOUND, "{path}"); assert_eq!(get(&t, &path).await, S::OK, "{path}"); }
    assert_eq!(ann.get("/r/docs").await["total"], 0); assert!(!ann.get("/search?q=Zebra").await.to_string().contains("Zebra")); assert!(!ann.get("/search?q=Secret").await.to_string().contains("Secret plan"));
    assert!(ann.req(M::POST, &format!("/boards/{}/items", b.id), json!({"name": "x"})).await.0.is_client_error()); assert_eq!(ann.get("/r/time_entries").await["total"], 1, "one's own week stays whole");
    let v = ana.get("/portal").await; assert_eq!((v["projects"].as_array().unwrap().len(), v.to_string().contains("Zebra")), (1, false), "{v}"); assert!(!raw(&t, M::POST, &format!("/public/share/{share}"), &[], json!({})).await.0.is_success());
    let (_, v) = bearer(&t, &k, "/r/projects").await; assert_eq!(v["total"], 1, "an owner's token isn't the owner: {v}");
    let j = item(&t, &b, json!({"name": "During"})).await; let l = item(&t, &b2, json!({"name": "Elsewhere"})).await; run(&t).await; assert_ne!(read(&t, j).await["cells"]["points"], 5); assert_eq!(read(&t, l).await["cells"]["points"], 5); let heard = web.got.lock().unwrap().iter().map(|x| String::from_utf8_lossy(&x.1).to_string()).collect::<String>(); assert!(!heard.contains(&j.to_string()) && heard.contains(&l.to_string()));
    // The banner names no project to those who can't see it.
    let v = ann.get("/auth/me").await; assert!(!v["stops"].to_string().contains("Zebra"), "{}", v["stops"]);
    // Another one can be stopped as well.
    stop_project(&t, &q).await; assert!(projects(&ann).await.is_empty()); assert_eq!(t.get("/org/stops").await["on"].as_array().unwrap().len(), 2);
    go(&t, json!({})).await; assert_eq!(projects(&ann).await.len(), 2); assert_eq!(get(&ann, &format!("/items/{i}")).await, S::OK);
}

/// A new table that names a project or a board has to say what a stop means for it.
#[tokio::test]
async fn every_table_about_a_project_hides_with_it() {
    let t = boot().await; let mut c = t.app.pool.acquire().await.unwrap();
    let bare: Vec<String> = sqlx::query_scalar("select distinct c.relname::text from pg_class c join pg_attribute a on a.attrelid = c.oid and a.attname in ('project_id', 'board_id') and not a.attisdropped where c.relnamespace = 'core'::regnamespace and c.relkind = 'r' and c.relname <> 'org_stops' and not exists (select 1 from pg_policy p where p.polrelid = c.oid and p.polname in ('stopped', 'stopped_' || replace(a.attname, '_id', '')))").fetch_all(&mut *c).await.unwrap();
    assert!(bare.is_empty(), "no `stopped…` policy on {bare:?}: copy one from migration 0040");
}

#[tokio::test]
async fn only_owners_and_only_after_showing_it_is_them() {
    let t = boot().await; let ann = join(&t, "ann@example.com", "admin").await; let bob = join(&t, "bob@example.com", "member").await; let b = |k: &str| json!({"kinds": [k], "password": PASSWORD});
    let k = t.post("/auth/tokens", json!({"name": "Own", "scope": "write"})).await["token"].as_str().unwrap().to_string();
    assert_eq!(raw(&t, M::POST, "/org/stops", &[("authorization", &format!("Bearer {k}"))], b("outside")).await.0, S::FORBIDDEN); for x in [&ann, &bob] { assert_eq!(x.req(M::POST, "/org/stops", b("outside")).await.0, S::FORBIDDEN); } assert_eq!(get(&bob, "/org/stops").await, S::FORBIDDEN);
    for bad in [json!({"kinds": ["outside"]}), json!({"kinds": ["outside"], "password": "wrong"}), json!({"kinds": ["outside"], "code": "000000"}), json!({"kinds": [], "password": PASSWORD}), json!({"kinds": ["project"], "password": PASSWORD}), json!({"kinds": ["project"], "project_id": uuid::Uuid::new_v4(), "password": PASSWORD}), json!({"kinds": ["sun"], "password": PASSWORD})] { assert_eq!(t.req(M::POST, "/org/stops", bad.clone()).await.0, S::UNPROCESSABLE_ENTITY, "{bad}"); }
    assert_eq!(n(&t, "org_stops").await, 0);
    // Admins get the narrow right: off, but not everybody out, and not on again.
    assert_eq!(ann.req(M::PATCH, "/org/security", json!({"stop_by": "admins"})).await.0, S::FORBIDDEN); t.patch("/org/security", json!({"stop_by": "admins"})).await;
    assert_eq!(ann.req(M::POST, "/org/stops", b("people")).await.0, S::FORBIDDEN); assert_eq!(ann.req(M::POST, "/org/stops", json!({"kinds": ["outside"]})).await.0, S::UNPROCESSABLE_ENTITY); assert_eq!(ann.req(M::POST, "/org/stops", b("outside")).await.0, S::OK);
    let id = ann.get("/org/stops").await["on"][0]["id"].clone(); assert_eq!(ann.req(M::POST, "/org/stops/end", json!({"ids": [id], "password": PASSWORD})).await.0, S::FORBIDDEN);
    assert_eq!(t.req(M::POST, "/org/stops/end", json!({"ids": [id]})).await.0, S::UNPROCESSABLE_ENTITY); stop(&t, &["outside"]).await; assert_eq!(n(&t, "org_stops").await, 1, "twice is once"); go(&t, json!({})).await;
    let log = t.get("/org/audit-log?object_type=org_stop").await; let said: Vec<&str> = log["data"].as_array().unwrap().iter().map(|e| e["verb"].as_str().or(e["action"].as_str()).unwrap()).collect(); assert_eq!(said, ["resumed", "stopped"], "{log}");
    // Another organisation is none of our business.
    let mut else_ = t.fork(); else_.signup("else@example.com", "Other").await; stop(&t, &["outside", "agents", "sending", "people"]).await; assert_eq!(else_.get("/org/stops").await["on"], json!([])); let x = else_.post("/r/docs", json!({"title": "D"})).await; let l = else_.post("/share-links", json!({"object_type": "doc", "object_id": x["id"]})).await; assert!(raw(&t, M::POST, &format!("/public/share/{}", last(&l["url"])), &[], json!({})).await.0.is_success());
    // The server's own work never trips over it.
    let _ = Tx::begin(&t.app.pool, Who::system(t.org.parse().unwrap(), "system")).await.unwrap();
}
