//! Secrets at rest, what a password reset ends, and bytes nobody refers to any more.
mod common; mod kit;
use axum::http::{Method, StatusCode};
use common::{T, boot};
use keystead_server::{ctx::Tx, sealed};
use kit::*;
use serde_json::{Value, json};
use std::path::PathBuf;

async fn everywhere(t: &T, q: &str) -> u64 { let mut c = Tx::all_orgs(&t.app.pool).await.unwrap(); let n = sqlx::query(q).execute(&mut *c).await.unwrap().rows_affected(); c.commit().await.unwrap(); n }

#[tokio::test]
async fn secrets_are_unreadable_in_the_database_and_never_returned() {
    let t = boot().await; let b = board(&t, "main").await; let web = sink().await;
    let totp = t.post("/auth/2fa/setup", json!({})).await["secret"].as_str().unwrap().to_string();
    let hook = t.post("/webhooks", json!({"url": web.url})).await; let secret = hook["secret"].as_str().unwrap();
    let a = auto(&t, &b, json!({"type": "webhook_received"}), json!([{"type": "create_item", "name": "x"}])).await; let url = a["hook_url"].as_str().unwrap().to_string(); let token = url.rsplit('/').next().unwrap();
    let raw_rows = one(&t, "select (select jsonb_agg(u) from users u) u, (select jsonb_agg(w) from webhooks w) w, (select jsonb_agg(a) from automations a) a").await.to_string();
    for s in [totp.as_str(), secret, token] { assert!(!raw_rows.contains(s), "stored readable"); }
    let stored = one(&t, "select secret from webhooks").await["secret"].as_str().unwrap().to_string(); assert_eq!(sealed::open(&t.app, &stored).unwrap(), secret);
    let list = t.get("/automations").await.to_string() + &t.get("/webhooks").await.to_string() + &t.get("/org/export").await.to_string() + &t.get("/auth/me").await.to_string();
    for s in [totp.as_str(), secret, token, stored.as_str(), "hook_hash"] { assert!(!list.contains(s), "{s} was returned"); }

    // The address works, and a new one replaces it.
    let call = async |u: &str| raw(&t, Method::POST, u.split("/api/v1").nth(1).unwrap(), &[], json!({})).await.0;
    assert_eq!(call(&url).await, StatusCode::ACCEPTED);
    let id = a["id"].as_str().unwrap(); t.patch(&format!("/automations/{id}"), json!({"name": "Renamed", "actions": [{"type": "create_item", "name": "y"}]})).await; assert_eq!(call(&url).await, StatusCode::ACCEPTED, "saving keeps the address");
    let next = t.post(&format!("/automations/{id}/address"), json!({})).await["hook_url"].as_str().unwrap().to_string();
    assert_eq!((call(&url).await, call(&next).await), (StatusCode::NOT_FOUND, StatusCode::ACCEPTED));
}

#[tokio::test]
async fn secrets_from_older_versions_are_sealed_at_start() {
    let t = boot().await;
    everywhere(&t, "update users set totp_secret = 'JBSWY3DPEHPK3PXP'").await; everywhere(&t, &format!("insert into webhooks (org_id, url, secret) values ('{}', 'https://x.test', 'whsec_old')", t.org)).await;
    let again = keystead_server::connect((*t.app.cfg).clone()).await.unwrap();
    let r = one(&t, "select (select totp_secret from users) u, (select secret from webhooks) w").await;
    assert_eq!((sealed::open(&again, r["u"].as_str().unwrap()).unwrap().as_str(), sealed::open(&again, r["w"].as_str().unwrap()).unwrap().as_str()), ("JBSWY3DPEHPK3PXP", "whsec_old"));
    let key = std::fs::read_to_string(PathBuf::from(&t.app.cfg.data_dir).join("secret.key")).unwrap(); assert_eq!(key.len(), 64);
    let mut cfg = (*t.app.cfg).clone(); cfg.secret_key = Some("short".into()); assert!(keystead_server::connect(cfg).await.is_err(), "a weak key is refused");
}

#[tokio::test]
async fn a_password_reset_ends_sessions_and_tokens() {
    let t = boot().await; let tok = t.post("/auth/tokens", json!({"name": "ci"})).await["token"].as_str().unwrap().to_string(); let bearer = format!("Bearer {tok}"); let h = [("authorization", bearer.as_str())];
    assert_eq!(raw(&t, Method::GET, "/auth/me", &h, Value::Null).await.0, StatusCode::OK);
    raw(&t, Method::POST, "/auth/forgot", &[], json!({"email": "owner@example.com"})).await;
    let mut mail = Value::Null; for _ in 0..100 { mail = one(&t, "select body_text from email_outbox where subject like 'Reset%'").await; if !mail.is_null() { break; } tokio::time::sleep(std::time::Duration::from_millis(50)).await; }
    let reset = mail["body_text"].as_str().unwrap().split("/reset/").nth(1).unwrap().trim().to_string();
    assert_eq!(raw(&t, Method::POST, "/auth/reset", &[], json!({"token": reset, "password": "a brand new password"})).await.0, StatusCode::NO_CONTENT);
    assert_eq!(raw(&t, Method::GET, "/auth/me", &h, Value::Null).await.0, StatusCode::UNAUTHORIZED);
}

async fn upload(t: &T, name: &str, text: &str) -> String {
    use axum::{body::Body, http::Request}; use tower::ServiceExt;
    let body = format!("--B\r\ncontent-disposition: form-data; name=\"file\"; filename=\"{name}\"\r\n\r\n{text}\r\n--B--\r\n");
    let r = Request::post("/api/v1/files").header("cookie", &t.cookie).header("x-keystead", "1").header("content-type", "multipart/form-data; boundary=B").body(Body::from(body)).unwrap();
    let res = t.router.clone().oneshot(r).await.unwrap(); assert_eq!(res.status(), StatusCode::CREATED);
    serde_json::from_slice::<Value>(&axum::body::to_bytes(res.into_body(), 1 << 20).await.unwrap()).unwrap()["id"].as_str().unwrap().into()
}

#[tokio::test]
async fn bytes_go_once_nothing_refers_to_them() {
    let t = boot().await; let mut other = t.fork(); other.signup("b@example.com", "Other").await;
    let (mine, theirs, kept) = (upload(&t, "a.txt", "shared bytes").await, upload(&other, "b.txt", "shared bytes").await, upload(&t, "c.txt", "kept bytes").await);
    let on_disk = |t: &T| walk(&PathBuf::from(&t.app.cfg.data_dir).join("files")); assert_eq!(on_disk(&t), 2);
    let sweep = async || keystead_server::privacy::files::sweep(&t.app).await.unwrap();
    let ago = |n: i64| format!("update file_orphans set seen_at = now() - interval '{n} days'");

    t.del(&format!("/files/{mine}")).await; sweep().await; everywhere(&t, "update files set deleted_at = now() - interval '31 days' where deleted_at is not null").await; sweep().await; everywhere(&t, &ago(8)).await; sweep().await;
    assert_eq!(on_disk(&t), 2, "another organisation still has the same bytes"); assert_eq!(other.req(Method::GET, &format!("/files/{theirs}/content"), Value::Null).await.0, StatusCode::OK);
    other.del(&format!("/files/{theirs}")).await; sweep().await; everywhere(&t, "update files set deleted_at = now() - interval '31 days' where deleted_at is not null").await; sweep().await; assert_eq!(on_disk(&t), 2, "grace period");
    // Uploading the same bytes again during the grace period saves them.
    let again = upload(&t, "d.txt", "shared bytes").await; everywhere(&t, &ago(8)).await; sweep().await; assert_eq!(t.req(Method::GET, &format!("/files/{again}/content"), Value::Null).await.0, StatusCode::OK);
    everywhere(&t, &format!("delete from files where id = '{again}'")).await; sweep().await; assert_eq!(on_disk(&t), 2); everywhere(&t, &ago(8)).await; sweep().await; assert_eq!(on_disk(&t), 1);
    assert_eq!(t.req(Method::GET, &format!("/files/{kept}/content"), Value::Null).await.0, StatusCode::OK);
}
fn walk(p: &std::path::Path) -> usize { std::fs::read_dir(p).map(|d| d.flatten().map(|e| if e.path().is_dir() { walk(&e.path()) } else { 1 }).sum()).unwrap_or(0) }
