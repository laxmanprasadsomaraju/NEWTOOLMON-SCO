//! What owners see about the server: backups, practice restores, updates. Nothing is said that wasn't written down.
mod common; mod kit;
use axum::{Json, Router, http::{Method as M, StatusCode as S}, routing::get};
use common::{T, boot};
use keystead_server::{ctx::App, platform::server};
use kit::*;
use serde_json::{Value, json};

async fn ran(t: &T, kind: &str, ago: &str, ok: bool, detail: &str) { sql(t, &format!("insert into server_runs (kind, started_at, finished_at, ok, bytes, detail) values ('{kind}', now() - interval '{ago}', now() - interval '{ago}', {ok}, 1000, '{detail}')")).await; }

#[tokio::test]
async fn backups_are_shown_as_they_were() {
    let t = boot().await; let ann = join(&t, "ann@example.com", "admin").await; assert_eq!(ann.req(M::GET, "/org/server", Value::Null).await.0, S::FORBIDDEN);
    let v = t.get("/org/server").await; assert_eq!((&v["backup"]["last"], &v["backup"]["late"], &v["practice"], &v["look"]["on"], &v["alone"]), (&Value::Null, &json!(true), &Value::Null, &json!(false), &json!(true)), "never is late: {v}"); assert_eq!(v["version"], env!("CARGO_PKG_VERSION"));
    let point = async || t.get("/org/security").await["checklist"].as_array().unwrap().iter().find(|c| c["id"] == "backups").unwrap()["ok"].clone(); assert_eq!(point().await, false);
    ran(&t, "backup", "35 hours", true, "first").await; let v = t.get("/org/server").await; assert_eq!((&v["backup"]["late"], &v["backup"]["last"]["bytes"]), (&json!(false), &json!(1000))); assert_eq!(point().await, true);
    // One that failed since is said, and doesn't make the last good one any younger.
    ran(&t, "backup", "1 hour", false, "It failed while copying the files").await; let v = t.get("/org/server").await; assert_eq!((&v["backup"]["last"]["ok"], &v["backup"]["last"]["detail"], &v["backup"]["good"]["detail"], &v["backup"]["late"]), (&json!(false), &json!("It failed while copying the files"), &json!("first"), &json!(false)));
    sql(&t, "update server_runs set finished_at = now() - interval '37 hours' where detail = 'first'").await; assert_eq!(t.get("/org/server").await["backup"]["late"], true);
    ran(&t, "practice", "2 days", true, "3 people").await; assert_eq!(t.get("/org/server").await["practice"]["detail"], "3 people");
    // With other organisations on the same server, sizes and details are nobody's business.
    let mut o = t.fork(); o.signup("else@example.com", "Other").await; for x in [&t, &o] { let v = x.get("/org/server").await; assert_eq!((&v["backup"]["last"]["bytes"], &v["practice"]["detail"], &v["practice"]["ok"]), (&Value::Null, &Value::Null, &json!(true))); }
}

#[tokio::test]
async fn looking_for_updates_is_asked_for_and_says_nothing_about_us() {
    let mut t = boot().await; let asked: std::sync::Arc<std::sync::Mutex<Vec<String>>> = Default::default(); let log = asked.clone(); let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap(); let port = l.local_addr().unwrap().port();
    let r = Router::new().route("/latest", get(move |u: axum::http::Uri, h: axum::http::HeaderMap| { let log = log.clone(); async move { log.lock().unwrap().push(format!("{u} {h:?}")); Json(json!({"tag_name": "v9.1.0", "body": "Faster **boards**", "html_url": "https://releases.example/9", "published_at": "2030-01-01T00:00:00Z"})) } })); tokio::spawn(async move { axum::serve(l, r).await.unwrap() });
    let mut cfg = (*t.app.cfg).clone(); cfg.releases_url = Some(format!("http://127.0.0.1:{port}/latest")); t.app.cfg = cfg.into(); t.router = keystead_server::router(App { api: Default::default(), ..t.app.clone() });
    server::run_due(&t.app).await.unwrap(); assert!(asked.lock().unwrap().is_empty(), "nobody asked for it"); let ann = join(&t, "ann@example.com", "admin").await; for (m, p, b) in [(M::PATCH, "/org/server", json!({"look_for_updates": true})), (M::POST, "/org/server/look", json!({}))] { assert_eq!(ann.req(m, p, b).await.0, S::FORBIDDEN); }
    t.patch("/org/server", json!({"look_for_updates": true})).await; server::run_due(&t.app).await.unwrap(); server::run_due(&t.app).await.unwrap(); assert_eq!(asked.lock().unwrap().len(), 1, "once a day");
    let v = t.get("/org/server").await["look"].clone(); assert_eq!((&v["newest"], &v["newer"], &v["notes"], &v["on"]), (&json!("9.1.0"), &json!(true), &json!("Faster **boards**"), &json!(true)), "{v}");
    let v = t.post("/org/server/look", json!({})).await; assert_eq!(v["look"]["ok"], true); let said = asked.lock().unwrap().join("\n").to_lowercase(); for w in ["acme", "localhost:3000", "owner", env!("CARGO_PKG_VERSION"), &t.org, "cookie"] { assert!(!said.contains(w), "{w}: {said}"); }
    // What can't be reached is said, not guessed.
    let mut cfg = (*t.app.cfg).clone(); cfg.releases_url = Some("http://127.0.0.1:1/latest".into()); t.app.cfg = cfg.into(); t.router = keystead_server::router(App { api: Default::default(), ..t.app.clone() });
    let v = t.post("/org/server/look", json!({})).await["look"].clone(); assert_eq!((&v["ok"], &v["newer"], &v["newest"]), (&json!(false), &json!(false), &Value::Null), "{v}"); assert!(v["error"].as_str().unwrap().contains("can't be reached"));
}
