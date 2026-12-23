//! Shorthand for agreement tests: drafting, and people who sign without an account.
#![allow(dead_code)]
use super::{biz::{id, uid}, common::T};
use axum::{body::Body, http::{Method, Request, StatusCode, header}};
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

pub const PIXEL: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
pub struct Reply { pub status: StatusCode, pub bytes: Vec<u8>, pub cookie: Option<String> }
impl Reply { pub fn json(&self) -> Value { serde_json::from_slice(&self.bytes).unwrap_or(Value::Null) } }

/// Someone holding a signing link. Nothing but the token identifies them.
#[derive(Clone)] pub struct Signer { pub router: axum::Router, pub token: String, pub grant: Option<String>, pub cookie: Option<String> }
impl Signer {
    pub async fn raw(&self, m: Method, path: &str, ty: &str, body: Vec<u8>) -> Reply {
        let mut r = Request::builder().method(m).uri(format!("/api/v1/public/sign/{}{path}", self.token)).header(header::CONTENT_TYPE, ty).header("x-keystead", "1").header("user-agent", "Test/1");
        if let Some(g) = &self.grant { r = r.header("x-sign-grant", g); }
        if let Some(c) = &self.cookie { r = r.header("cookie", c); }
        let r = self.router.clone().oneshot(r.body(Body::from(body)).unwrap()).await.unwrap();
        let cookie = r.headers().get(header::SET_COOKIE).map(|h| h.to_str().unwrap().to_string());
        Reply { status: r.status(), cookie, bytes: axum::body::to_bytes(r.into_body(), 64 << 20).await.unwrap().to_vec() }
    }
    pub async fn try_(&self, m: Method, path: &str, body: Value) -> (u16, Value) { let r = self.raw(m, path, "application/json", if body.is_null() { vec![] } else { body.to_string().into_bytes() }).await; (r.status.as_u16(), r.json()) }
    pub async fn get(&self) -> Value { let (s, v) = self.try_(Method::GET, "", Value::Null).await; assert_eq!(s, 200, "{v}"); v }
    pub async fn state(&self) -> String { self.get().await["state"].as_str().unwrap().to_string() }
    pub async fn ok(&self, m: Method, path: &str, body: Value) -> Value { let (s, v) = self.try_(m.clone(), path, body).await; assert!((200..300).contains(&s), "{m} {path} → {s} {v}"); v }
    pub async fn no(&self, m: Method, path: &str, body: Value, want: u16) -> Value { let (s, v) = self.try_(m.clone(), path, body).await; assert_eq!(s, want, "{m} {path} → {v}"); v }
    pub async fn view(&self) -> Value { self.ok(Method::POST, "/view", json!({"pages": {"1": 1500}})).await }
    pub async fn unlock(&mut self, body: Value) -> Value { let v = self.ok(Method::POST, "/unlock", body).await; self.grant = v["grant"].as_str().map(str::to_string); v }
    pub async fn body(&self, values: Value) -> Value { let v = self.get().await; json!({"consent": true, "disclosure_version": v["disclosure"]["version"], "language": v["disclosure"]["language"], "signature": {"method": "typed", "text": v["recipient"]["name"]}, "values": values}) }
    /// Opens the document and signs it.
    pub async fn sign(&self) -> Value { self.view().await; let b = self.body(json!({})).await; self.ok(Method::POST, "/finish", b).await }
}

/// A recipient with a signature field and one text field.
pub fn person(name: &str, order: i32) -> Value { json!({"id": Uuid::new_v4(), "name": name, "email": format!("{}@sign.example", name.to_lowercase()), "sign_order": order}) }
pub fn doc(nodes: &[&str]) -> Value { json!({"type": "doc", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "We agree."}]}, {"type": "paragraph", "content": nodes.iter().map(|n| json!({"type": "field", "attrs": {"id": n}})).collect::<Vec<_>>()}]}) }
impl T {
    /// A complete draft: every signer has a signature field and an optional note.
    pub async fn draft(&self, more: Value, people: &[Value]) -> Value {
        let mut b = json!({"title": "Test agreement", "governing_law": "DE", "content": doc(&people.iter().enumerate().filter(|(_, p)| p["role"].as_str().is_none_or(|r| r == "signer")).flat_map(|(i, _)| [format!("s{i}"), format!("n{i}")]).collect::<Vec<_>>().iter().map(String::as_str).collect::<Vec<_>>())});
        for (k, v) in more.as_object().into_iter().flatten() { b[k] = v.clone(); }
        let a = self.post("/r/agreements", b).await;
        self.put(&format!("/agreements/{}/recipients", id(&a)), json!(people)).await;
        let fs: Vec<Value> = people.iter().enumerate().filter(|(_, p)| p["role"].as_str().is_none_or(|r| r == "signer")).flat_map(|(i, p)| [json!({"id": Uuid::new_v4(), "recipient_id": p["id"], "kind": "signature", "label": "Sign", "node_id": format!("s{i}")}), json!({"id": Uuid::new_v4(), "recipient_id": p["id"], "kind": "text", "label": "Note", "required": false, "node_id": format!("n{i}")})]).collect();
        self.put(&format!("/agreements/{}/fields", id(&a)), json!(fs)).await
    }
    pub async fn sent(&self, more: Value, people: &[Value]) -> Value { let v = self.draft(more, people).await; self.post(&format!("/agreements/{}/send", id(&v["agreement"])), json!({})).await }
    pub fn signer(&self, url: &str) -> Signer { Signer { router: self.router.clone(), token: url.rsplit('/').next().unwrap().trim().to_string(), grant: None, cookie: None } }
    /// The link in the newest mail to this person.
    pub async fn mailed(&self, name: &str) -> Option<Signer> {
        let mut tx = self.system().await;
        let b: Option<String> = sqlx::query_scalar("select body_text from email_outbox where to_email = $1 and body_text like '%/sign/%' order by created_at desc, id desc limit 1").bind(format!("{}@sign.example", name.to_lowercase())).fetch_optional(&mut *tx.c).await.unwrap();
        b.map(|b| self.signer(b.split_whitespace().rfind(|w| w.contains("/sign/")).unwrap()))
    }
    pub async fn mail_count(&self, name: &str) -> i64 { let mut tx = self.system().await; sqlx::query_scalar("select count(*) from email_outbox where to_email = $1").bind(format!("{}@sign.example", name.to_lowercase())).fetch_one(&mut *tx.c).await.unwrap() }
    pub async fn agreement(&self, a: &Value) -> Value { self.get(&format!("/agreements/{}/full", id(&a["agreement"]))).await }
    pub async fn jobs(&self) { keystead_server::agreements::jobs::run_due(&self.app).await.unwrap(); }
    /// How often something is in the evidence.
    pub async fn logged(&self, a: &Value, kind: &str) -> i64 { let mut tx = self.system().await; sqlx::query_scalar("select count(*) from agreement_events where agreement_id = $1 and kind = $2").bind(uid(id(&a["agreement"]))).bind(kind).fetch_one(&mut *tx.c).await.unwrap() }
    pub async fn bytes(&self, path: &str) -> Reply {
        let r = self.router.clone().oneshot(Request::builder().uri(format!("/api/v1{path}")).header("cookie", &self.cookie).body(Body::empty()).unwrap()).await.unwrap();
        Reply { status: r.status(), cookie: None, bytes: axum::body::to_bytes(r.into_body(), 64 << 20).await.unwrap().to_vec() }
    }
}
/// A multipart form with text parts and one file.
pub fn form(parts: &[(&str, &str)], name: &str, bytes: &[u8]) -> (String, Vec<u8>) {
    let mut b = vec![]; for (k, v) in parts { b.extend(format!("--XX\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n").into_bytes()); }
    b.extend(format!("--XX\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n").into_bytes()); b.extend(bytes); b.extend(b"\r\n--XX--\r\n");
    ("multipart/form-data; boundary=XX".into(), b)
}
