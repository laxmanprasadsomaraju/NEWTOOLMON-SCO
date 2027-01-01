//! Each test gets its own database and talks to the real router, so tests run in parallel.
#![allow(dead_code)]
use axum::{Router, body::Body, http::{Method, Request, StatusCode}};
use keystead_server::{config::Config, ctx::App};
use serde_json::{Value, json};
use sqlx::Executor;
use tower::ServiceExt;

pub struct T { pub app: App, pub router: Router, pub cookie: String, pub org: String, pub user: String, pub own: std::sync::Arc<Own> }

/// The database and folder of one test. They go when the last client of the test does; KEEP_TEST_DATABASES=1 leaves them to look at.
pub struct Own { base: String, name: String, dir: String }
impl Drop for Own {
    fn drop(&mut self) {
        if std::env::var("KEEP_TEST_DATABASES").is_ok() { return; }
        let (base, name) = (self.base.clone(), self.name.clone()); let _ = std::fs::remove_dir_all(&self.dir);
        // A thread of its own: the runtime of the test is already on its way out.
        let _ = std::thread::spawn(move || { let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return }; rt.block_on(async { if let Ok(c) = sqlx::PgPool::connect(&base).await { let _ = c.execute(format!("drop database if exists {name} with (force)").as_str()).await; } }) }).join();
    }
}

pub async fn boot() -> T {
    let base = std::env::var("TEST_DATABASE_URL").unwrap_or_else(|_| "postgres://keystead:keystead@localhost/postgres".into());
    let name = format!("ks_test_{}", uuid::Uuid::new_v4().simple());
    let admin = sqlx::PgPool::connect(&base).await.expect("test Postgres");
    admin.execute(format!("create database {name}").as_str()).await.unwrap();
    // The first migration locks thousands of objects. Four at a time, across all test processes, fits a default Postgres.
    let mut gate = admin.acquire().await.unwrap();
    sqlx::query("select pg_advisory_lock(7411, $1)").bind((uuid::Uuid::new_v4().as_u128() % 4) as i32).execute(&mut *gate).await.unwrap();
    let url = format!("{}/{name}", base.rsplit_once('/').unwrap().0);
    let own = std::sync::Arc::new(Own { base: base.clone(), dir: std::env::temp_dir().join(&name).display().to_string(), name });
    let cfg = Config { database_url: url, bind: String::new(), public_url: "http://localhost:3000".into(), data_dir: own.dir.clone(), erased_list: format!("{}/erased.list", own.dir), backup_every_hours: 24, releases_url: None, secure_cookies: false, open_signup: true, smtp_url: None, mail_from: "t@example.com".into(), proxy_secret: None, secret_key: None, allow_private_egress: true, sso_private_hosts: vec![], ai_private_hosts: vec![], mail_providers_url: None, metrics_token: None, virus_scanner: None, import_space: 20 << 30 };
    let app = keystead_server::connect(cfg).await.unwrap();
    drop(gate); admin.close().await;
    let router = keystead_server::router(app.clone());
    let mut t = T { app, router, cookie: String::new(), org: String::new(), user: String::new(), own };
    t.signup("owner@example.com", "Acme").await; t
}
impl T {
    /// Registers a new org and makes this client its owner.
    pub async fn signup(&mut self, email: &str, org: &str) {
        let req = Request::post("/api/v1/auth/register").header("content-type", "application/json").body(Body::from(json!({"name": "Owner", "email": email, "password": "correct horse battery", "org_name": org}).to_string())).unwrap();
        let res = self.router.clone().oneshot(req).await.unwrap(); assert_eq!(res.status(), StatusCode::CREATED);
        self.cookie = res.headers()["set-cookie"].to_str().unwrap().split(';').next().unwrap().to_string();
        let v: Value = serde_json::from_slice(&axum::body::to_bytes(res.into_body(), 1 << 20).await.unwrap()).unwrap();
        self.org = v["org_id"].as_str().unwrap().into(); self.user = v["user_id"].as_str().unwrap().into();
    }
    pub fn fork(&self) -> T { T { app: self.app.clone(), router: self.router.clone(), cookie: self.cookie.clone(), org: self.org.clone(), user: self.user.clone(), own: self.own.clone() } }
    /// Path is relative to /api/v1. Returns (status, body or null).
    pub async fn req(&self, m: Method, path: &str, body: Value) -> (StatusCode, Value) {
        let mut r = Request::builder().method(m).uri(format!("/api/v1{path}")).header("cookie", &self.cookie).header("x-keystead", "1");
        let sent = std::env::var("KEYSTEAD_RECORD").ok().map(|d| (d, r.method_ref().map(|m| m.to_string()).unwrap_or_default(), body.clone()));
        let b = if body.is_null() { Body::empty() } else { r = r.header("content-type", "application/json"); Body::from(body.to_string()) };
        let res = self.router.clone().oneshot(r.body(b).unwrap()).await.unwrap();
        let s = res.status(); let bytes = axum::body::to_bytes(res.into_body(), 1 << 26).await.unwrap();
        let v = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        // Real calls and answers, from which `tools/openapi-shapes.mjs` learns the schemas and examples of openapi.json.
        if let Some((dir, m, b)) = sent && s.is_success() { use std::io::Write; let line = json!({"m": m, "p": path, "s": s.as_u16(), "b": b, "r": v}).to_string(); if line.len() < 200_000 { let f = std::fs::OpenOptions::new().create(true).append(true).open(format!("{dir}/{}.ndjson", std::process::id())); if let Ok(mut f) = f { let _ = f.write_all(format!("{line}\n").as_bytes()); } } }
        (s, v)
    }
    async fn ok(&self, m: Method, p: &str, b: Value) -> Value { let (s, v) = self.req(m.clone(), p, b).await; assert!(s.is_success(), "{m} {p} → {s} {v}"); v }
    pub async fn get(&self, p: &str) -> Value { self.ok(Method::GET, p, Value::Null).await }
    pub async fn post(&self, p: &str, b: Value) -> Value { self.ok(Method::POST, p, b).await }
    pub async fn patch(&self, p: &str, b: Value) -> Value { self.ok(Method::PATCH, p, b).await }
    pub async fn put(&self, p: &str, b: Value) -> Value { self.ok(Method::PUT, p, b).await }
    pub async fn del(&self, p: &str) -> Value { self.ok(Method::DELETE, p, Value::Null).await }
}
/// Percent-encodes a JSON filter for a query string.
pub fn enc(v: Value) -> String { v.to_string().bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect() }

/// Whether a text gives away a number that should stay hidden. An id or the fraction of a second may have the same digits by chance; that is no leak.
pub trait Leaks { fn leaks(&self, secret: &str) -> bool; }
impl Leaks for str {
    fn leaks(&self, secret: &str) -> bool {
        let id = |c: Option<char>| c.is_some_and(|c| c.is_ascii_hexdigit());
        self.match_indices(secret).any(|(i, w)| { let (before, after) = (self[..i].chars().next_back(), self[i + w.len()..].chars().next()); !(id(before) || id(after) || before == Some('.') || before == Some('-') && after == Some('-')) })
    }
}
#[test]
fn a_number_in_an_id_is_no_leak() {
    for t in ["be9f0e24-4711-4eca-854a-28306c8bb85d", "2026-12-28T17:20:02.4711+00:00", "f4711a"] { assert!(!t.leaks("4711"), "{t}"); }
    for t in ["4711", "\"n\":4711}", "\"4711.00\"", "€4711", "be9f0e24-4711-4eca and 4711"] { assert!(t.leaks("4711"), "{t}"); }
}
