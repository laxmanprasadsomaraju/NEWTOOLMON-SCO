//! What dashboards tell to whom, over time: public links, old versions, mails after somebody left, links to files, and history begun on a filled database.
mod common;
#[path = "common/biz.rs"] mod biz;
use axum::http::Method;
use biz::id;
use common::{T, boot};
use serde_json::{Value, json};

async fn count(t: &T, sql: &str) -> i64 { sqlx::query_scalar(sql).fetch_one(&mut *t.system().await.c).await.unwrap() }

#[tokio::test]
async fn a_public_link_tells_what_it_shows_and_nothing_else() {
    let t = boot().await; let (a, b) = (t.company("Harbour").await, t.company("Quiet client").await); for (n, c, v) in [("One", &a, 1200), ("Two", &b, 300)] { t.post("/r/deals", json!({"name": n, "value": v, "company_id": c["id"]})).await; }
    let d = t.post("/dashboards/build", json!({"name": "For Harbour", "visibility": "main", "look": {"values": {"Harbour": "#0b5d8a", "Quiet client": "#ffd400"}}, "filters": [{"key": "client", "kind": "record", "of": "companies", "label": "Hush"}], "start_with": {"client": [a["id"]]},
        "widgets": [{"type": "bar", "title": "By client", "settings": {"query": {"source": "deals", "measure": "sum:value", "group_by": ["company_id"]}, "look": {"values": {"Quiet client": "#ffd400"}, "order": ["Quiet client", "Harbour"]}}}]})).await; let me = id(&d).to_string();
    t.patch(&format!("/r/dashboards/{me}"), json!({"description": "An older secret"})).await; t.patch(&format!("/r/dashboards/{me}"), json!({"description": "Now"})).await;
    // Exact addresses only: a pattern would let in whoever gets a subdomain later.
    let new = |embed: Value| json!({"object_type": "dashboard", "object_id": me, "name": "For Harbour", "password": "tide-1", "embed": embed});
    for bad in ["*.example.com", "https://*.example.com", "https://*", "*", "http://example.com", "https://example.com/page", "https://example.com; script-src *", "https://a.example.com https://b.example.com", "'self'", "localhost"] { let e = t.fails(Method::POST, "/share-links", new(json!([bad])), 422).await; assert!(e["error"]["message"].as_str().unwrap().contains("isn’t a website"), "{bad}: {e}"); }
    let l = t.post("/share-links", new(json!(["https://www.Harbour.example"]))).await; let token = l["token"].as_str().unwrap().to_string(); assert!(token.starts_with("for-harbour-") && token.len() > 40, "{token}");
    assert_eq!(t.get(&format!("/public/share/{token}/frame")).await, json!({"sites": ["https://www.harbour.example"]}));
    // Without the password: nothing, not even the name.
    let e = t.fails(Method::POST, &format!("/public/share/{token}"), json!({}), 422).await; assert!(!e.to_string().contains("Harbour"), "{e}");
    let v = t.post(&format!("/public/share/{token}"), json!({"password": "tide-1", "embedded": true})).await; let text = v.to_string(); assert!(text.contains("Harbour") && text.contains("1200"));
    for no in ["Quiet", "#ffd400", "300", "Hush", "older secret", "tide-1", "password", token.as_str(), "harbour.example", "created_by", "history", "schedule", b["id"].as_str().unwrap(), t.user.as_str()] { assert!(!text.contains(no), "“{no}” got out: {text}"); }
    // Who made links sees them; who may only edit doesn't get working addresses to hand on.
    let ann = t.member("ann", "member", &["crm:write"]).await; t.put(&format!("/dashboards/{me}/access"), json!({"people": [{"user_id": ann.user, "level": "edit"}]})).await; let at = format!("/share-links?object_type=dashboard&object_id={me}"); ann.fails(Method::GET, &at, Value::Null, 403).await; ann.fails(Method::POST, "/share-links", new(json!([])), 403).await; assert_eq!(t.get(&at).await["data"][0]["views"], 1);
    // The list of openings names the link by its number, never by its secret, and is for admins.
    let o = t.get(&format!("/report-opens?object_id={me}&source=embed")).await; assert_eq!((&o["total"], &o["data"][0]["link_id"], &o["data"][0]["user_id"]), (&json!(1), &l["id"], &Value::Null)); assert!(!o.to_string().contains(&token)); ann.fails(Method::GET, "/report-opens", Value::Null, 403).await; assert!(!ann.get(&format!("/dashboards/{me}/opens")).await.to_string().contains(&token));
    assert_eq!(count(&t, &format!("select count(*) from security_log where detail::text like '%{token}%'")).await, 0, "the secret is not in the log");
    // Taken back, or not allowed any more: gone, and no website may show it.
    t.patch("/org/security", json!({"links": "nobody"})).await; assert_eq!(t.get(&format!("/public/share/{token}/frame")).await, json!({"sites": []})); t.fails(Method::POST, &format!("/public/share/{token}"), json!({"password": "tide-1"}), 404).await; t.patch("/org/security", json!({"links": "anyone"})).await;
    t.del(&format!("/share-links/{}", id(&l))).await; assert_eq!(t.get(&format!("/public/share/{token}/frame")).await, json!({"sites": []})); t.fails(Method::POST, &format!("/public/share/{token}"), json!({"password": "tide-1"}), 404).await;
}

#[tokio::test]
async fn old_versions_keep_what_the_reader_may_not_open() {
    let t = boot().await; let (a, b) = (t.company("Harbour").await, t.company("Quiet client").await); let secret = t.post("/boards", json!({"name": "Board of the board", "visibility": "private"})).await; let secret = secret["board"]["id"].as_str().or(secret["id"].as_str()).unwrap().to_string();
    let q = json!({"query": {"source": "deals", "measure": "sum:value", "group_by": ["source"]}}); let d = t.post("/dashboards/build", json!({"name": "Ours", "visibility": "main", "widgets": [{"type": "bar", "title": "Deals", "settings": q}]})).await; let me = id(&d).to_string(); let w = t.get(&format!("/dashboards/{me}/definition")).await["widgets"][0]["id"].as_str().unwrap().to_string();
    let ann = t.member("ann", "member", &["crm:write"]).await; t.put(&format!("/dashboards/{me}/access"), json!({"people": [{"user_id": ann.user, "level": "edit"}]})).await; let h = format!("/history/dashboard/{me}");
    // The owner narrows it to something private for a while, and takes that out again.
    t.patch(&format!("/r/widgets/{w}"), json!({"settings": {"source": "items", "board_id": secret}})).await; t.patch(&format!("/r/widgets/{w}"), json!({"settings": q})).await; let l = ann.get(&h).await; assert_eq!((l["data"].as_array().unwrap().len(), &l["now"]), (3, &json!(3)), "{l}");
    let v = ann.get(&format!("{h}/2")).await; assert!(v["snapshot"].is_null() && v["closed"].is_string() && !v.to_string().contains(&secret), "{v}"); let v = ann.get(&format!("{h}/1?with=2")).await; assert!(!v.to_string().contains(&secret), "{v}");
    let e = ann.fails(Method::POST, &format!("{h}/2/restore"), Value::Null, 403).await; assert!(e["error"]["message"].as_str().unwrap().contains("may not open")); assert!(t.get(&format!("{h}/2")).await.to_string().contains(&secret)); ann.post(&format!("{h}/1/restore"), Value::Null).await;
    // Somebody who works with one client finds their own steps only.
    let bundle = t.post("/org/bundles", json!({"name": "Harbour only", "reach": "assigned", "company_ids": [a["id"]], "grants": ["crm:write", "work:write"]})).await; let bob = t.member("bob", "member", &[]).await; t.put(&format!("/org/members/{}/bundles", bob.user), json!({"bundle_ids": [bundle["id"]]})).await;
    t.put(&format!("/dashboards/{me}/access"), json!({"people": [{"user_id": bob.user, "level": "edit"}]})).await; t.patch(&format!("/r/dashboards/{me}"), json!({"name": "Quiet client and others", "settings": {"look": {"values": {"Quiet client": "#ffd400"}}, "filters": {"client": [b["id"]]}}})).await; t.patch(&format!("/r/dashboards/{me}"), json!({"name": "Ours", "settings": {}})).await;
    let l = bob.get(&h).await; assert_eq!(l["data"], json!([]), "{l}"); for n in 1..=6 { let (s, v) = bob.req(Method::GET, &format!("{h}/{n}"), Value::Null).await; assert!(s == 404 && !v.to_string().contains("Quiet"), "{n}: {s} {v}"); } bob.fails(Method::POST, &format!("{h}/5/restore"), Value::Null, 404).await;
    bob.patch(&format!("/r/dashboards/{me}"), json!({"name": "Mine now"})).await; let l = bob.get(&h).await; assert_eq!(l["data"].as_array().unwrap().len(), 2, "theirs, and what it was right before: {l}"); assert!(l["data"][1]["words"].to_string().contains("Ours"));
}

#[tokio::test]
async fn going_back_opens_nothing_again() {
    let t = boot().await; let d = t.post("/dashboards/build", json!({"name": "Open", "visibility": "main", "widgets": [{"type": "text", "settings": {"text": "Hi"}}]})).await; let me = id(&d).to_string(); let ann = t.member("ann", "member", &[]).await; let at = format!("/dashboards/{me}/access");
    let l = t.post("/share-links", json!({"object_type": "dashboard", "object_id": me})).await; let token = l["token"].as_str().unwrap().to_string(); let s = t.post(&format!("/dashboards/{me}/schedules"), json!({"every": "day", "outside": ["someone@else.example"]})).await; assert_eq!(ann.get(&at).await["mine"].as_str().map(|m| m != "none"), Some(true));
    t.patch(&format!("/r/dashboards/{me}"), json!({"name": "Closed"})).await; t.put(&at, json!({"visibility": "private", "people": []})).await; t.del(&format!("/share-links/{}", id(&l))).await; t.del(&format!("/dashboard-schedules/{}", id(&s))).await;
    let r = t.post(&format!("/history/dashboard/{me}/1/restore"), Value::Null).await; assert_eq!(t.get(&format!("/r/dashboards/{me}")).await["name"], "Open");
    let closed = async || { assert_eq!(t.get(&format!("/r/dashboards/{me}")).await["visibility"], "private"); ann.fails(Method::GET, &format!("/r/dashboards/{me}"), Value::Null, 404).await; ann.fails(Method::GET, &format!("/history/dashboard/{me}"), Value::Null, 404).await; t.fails(Method::POST, &format!("/public/share/{token}"), json!({}), 404).await; assert_eq!(t.get(&format!("/dashboards/{me}/schedules")).await["data"], json!([])); };
    closed().await; t.post(&format!("/history/dashboard/{me}/{}/restore", r["undo"]), Value::Null).await; assert_eq!(t.get(&format!("/r/dashboards/{me}")).await["name"], "Closed"); closed().await;
}

#[tokio::test]
async fn mails_stop_with_the_rights_behind_them() {
    let t = boot().await; t.company("Harbour").await; let q = json!({"query": {"source": "companies", "measure": "count", "group_by": ["name"]}}); let d = t.post("/dashboards/build", json!({"name": "Weekly", "visibility": "main", "widgets": [{"type": "table", "title": "Clients", "settings": q}]})).await; let me = id(&d).to_string();
    let (ann, bob) = (t.member("ann", "manager", &[]).await, t.member("bob", "manager", &[]).await); let give = async |level: &str| { t.put(&format!("/dashboards/{me}/access"), json!({"people": [{"user_id": ann.user, "level": level}, {"user_id": bob.user, "level": "view"}]})).await; };
    let run = async || -> Vec<(String, bool)> { t.sql("delete from email_outbox").await; t.sql("update dashboard_schedules set next_at = now() - interval '1 minute' where enabled").await; keystead_server::insight::schedules::run_due(&t.app).await.unwrap(); sqlx::query_as("select to_email, file_ids <> '{}' from email_outbox order by 1").fetch_all(&mut *t.system().await.c).await.unwrap() };
    let make = async || -> String { t.sql("delete from dashboard_schedules").await; let s = ann.post(&format!("/dashboards/{me}/schedules"), json!({"every": "day", "recipients": [bob.user], "outside": ["client@else.example"]})).await; id(&s).to_string() };
    let (inside, outside) = (("bob@example.com".to_string(), true), ("client@else.example".to_string(), true)); let only = [inside.clone()]; let state = async |s: &str| t.get(&format!("/dashboards/{me}/schedules")).await["data"].as_array().unwrap().iter().find(|x| x["id"] == s).unwrap().clone();
    give("share").await; let s = make().await; assert_eq!(run().await, [inside.clone(), outside.clone()]);
    // May no longer share it: people inside go on with their own rights, addresses outside are taken off for good.
    give("edit").await; assert_eq!(run().await, only); let x = state(&s).await; assert_eq!((&x["outside"], &x["enabled"]), (&json!([]), &json!(true))); assert!(x["last_result"].as_str().unwrap().contains("taken off")); give("share").await; assert_eq!(run().await, only, "and it doesn't come back by itself");
    // May no longer export: the same outside. People inside who may not either are told where to look, without a file.
    make().await; t.patch("/org/security", json!({"exports": "admins"})).await; assert_eq!(run().await, [("bob@example.com".to_string(), false)]); t.patch("/org/security", json!({"exports": "anyone"})).await;
    // Left the organisation: what nobody took over ends.
    let s = make().await; t.patch(&format!("/org/members/{}", ann.user), json!({"active": false})).await; assert_eq!(run().await, []); assert_eq!(state(&s).await["enabled"], false); t.patch(&format!("/org/members/{}", ann.user), json!({"active": true})).await; assert_eq!(run().await, [], "and it doesn't come back by itself");
    let s = id(&t.post(&format!("/dashboards/{me}/schedules"), json!({"every": "day", "recipients": [bob.user]})).await).to_string(); assert_eq!(run().await, only);
    // A reader who left or may no longer open it gets nothing.
    t.put(&format!("/dashboards/{me}/access"), json!({"visibility": "private", "people": []})).await; assert_eq!(run().await, []); assert!(state(&s).await["last_result"].as_str().unwrap().contains("got nothing")); t.put(&format!("/dashboards/{me}/access"), json!({"visibility": "main"})).await; t.patch(&format!("/org/members/{}", bob.user), json!({"active": false})).await; assert_eq!(run().await, []);
}

#[tokio::test]
async fn a_file_link_is_for_one_person_ten_times_and_a_quarter_of_an_hour() {
    let t = boot().await; let d = t.post("/dashboards/build", json!({"name": "File", "visibility": "main", "widgets": [{"type": "text", "settings": {"text": "Hi"}}]})).await; let ann = t.member("ann", "admin", &[]).await; let bob = t.member("bob", "member", &[]).await;
    let make = async |who: &T| -> String { let l = who.post("/exports", json!({"what": "dashboard", "id": d["id"], "format": "svg", "as": "link"})).await; let left = l["expires_at"].as_str().unwrap().parse::<chrono::DateTime<chrono::Utc>>().unwrap() - chrono::Utc::now(); assert!((13..=15).contains(&left.num_minutes()), "{left}"); l["url"].as_str().unwrap().split("/api/v1").nth(1).unwrap().to_string() };
    let at = make(&bob).await; for who in [&t, &ann] { assert_eq!(who.req(Method::GET, &at, Value::Null).await.0, 404, "not even an admin or the owner"); } let mut nobody = bob.fork(); nobody.cookie = String::new(); assert_eq!(nobody.req(Method::GET, &at, Value::Null).await.0, 401);
    for n in 0..10 { assert_eq!(bob.req(Method::GET, &at, Value::Null).await.0, 200, "{n}"); } assert_eq!(bob.req(Method::GET, &at, Value::Null).await.0, 404, "ten times are enough");
    let at = make(&bob).await; t.sql("update export_files set expires_at = now()").await; assert_eq!(bob.req(Method::GET, &at, Value::Null).await.0, 404); let at = make(&bob).await; t.patch("/org/security", json!({"exports": "admins"})).await; assert_eq!(bob.req(Method::GET, &at, Value::Null).await.0, 403, "the right was taken away meanwhile");
    // Another organisation has the address and nothing else.
    let mut far = t.fork(); far.signup("far@example.com", "Far").await; assert_eq!(far.req(Method::GET, &at, Value::Null).await.0, 404); let key = at.split("key=").nth(1).unwrap(); assert_eq!(count(&t, &format!("select count(*) from export_files where key_hash like '%{key}%'")).await, 0, "only a hash is kept");
}

/// History begins on a database that several organisations already use.
#[tokio::test]
async fn a_filled_database_moves_over_whole() {
    use sqlx::{Executor, Row, postgres::{PgConnectOptions, PgPoolOptions}};
    let t = boot().await; let name = format!("{}_old", t.app.cfg.database_url.rsplit_once('/').unwrap().1); let admin = sqlx::PgPool::connect(&t.app.cfg.database_url).await.unwrap(); admin.execute(format!("create database {name}").as_str()).await.unwrap();
    let to: PgConnectOptions = t.app.cfg.database_url.parse().unwrap(); let pool = PgPoolOptions::new().max_connections(1).connect_with(to.database(&name).options([("search_path", "core,public")])).await.unwrap(); pool.execute("create schema core").await.unwrap();
    let all = sqlx::migrate!("./migrations"); let mut before = sqlx::migrate!("./migrations"); before.migrations = all.iter().filter(|m| m.version < 32).cloned().collect::<Vec<_>>().into(); before.run(&pool).await.unwrap();
    let mut tx = pool.begin().await.unwrap(); tx.execute("select set_config('app.system', 'on', true)").await.unwrap();
    for o in ["one", "two", "three"] { tx.execute(format!("with o as (insert into orgs (name, slug) values ('{o}', '{o}') returning id), u as (insert into users (email, name, password_hash) values ('{o}@example.com', '{o}', 'x') returning id), d as (insert into dashboards (org_id, created_by, name) select o.id, u.id, 'Board ' || n from o, u, generate_series(1, 40) n returning id, org_id, created_by), w as (insert into widgets (org_id, dashboard_id, type, title) select org_id, id, 'text', 'Note' from d), r as (insert into saved_reports (org_id, created_by, name) select o.id, u.id, 'Report' from o, u)
        insert into dashboard_opens (dashboard_id, user_id, day, times, org_id) select d.id, d.created_by, current_date - n, n + 1, d.org_id from d, generate_series(0, 24) n").as_str()).await.unwrap(); }
    tx.commit().await.unwrap(); all.run(&pool).await.unwrap();
    // The same connection: outside that step nobody is let past the organisations' walls.
    let on: Option<String> = sqlx::query_scalar("select current_setting('app.system', true)").fetch_one(&pool).await.unwrap(); assert!(on.is_none_or(|s| s.is_empty())); for x in ["report_opens", "report_versions", "dashboards"] { let n: i64 = sqlx::query_scalar(&format!("select count(*) from {x}")).fetch_one(&pool).await.unwrap(); assert_eq!(n, 0, "{x} is open to everyone"); }
    let mut tx = pool.begin().await.unwrap(); tx.execute("select set_config('app.system', 'on', true)").await.unwrap(); let rows = tx.fetch_all("select o.slug, (select count(*) from report_opens r where r.org_id = o.id), (select sum(times)::bigint from report_opens r where r.org_id = o.id), (select count(*) from report_versions v where v.org_id = o.id), (select count(*) from report_versions v join dashboards d on d.id = v.object_id where v.org_id = o.id and d.org_id = o.id and v.snapshot->'widgets'->0->>'title' = 'Note') from orgs o order by 1").await.unwrap(); assert_eq!(rows.len(), 3);
    for r in rows { assert_eq!((r.get::<i64, _>(1), r.get::<i64, _>(2), r.get::<i64, _>(3), r.get::<i64, _>(4)), (1000, 13000, 41, 40), "{}", r.get::<String, _>(0)); }
    drop(tx); pool.close().await; admin.execute(format!("drop database {name}").as_str()).await.unwrap();
}
