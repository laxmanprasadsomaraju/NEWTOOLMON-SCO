//! A populated board, extra members, and a fake receiver for outgoing calls.
#![allow(dead_code)]
use super::common::T;
use axum::{body::{Body, Bytes}, http::{HeaderMap, Method, Request, StatusCode}};
use keystead_server::{automation::{self, items}, ctx::{Tx, Who}};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use tower::ServiceExt;
use uuid::Uuid;

pub fn id(v: &Value) -> Uuid { v.as_str().unwrap_or_else(|| panic!("not an id: {v}")).parse().unwrap() }
pub fn who(t: &T, role: &str) -> Who { Who { org: t.org.parse().unwrap(), user: Some(t.user.parse().unwrap()), role: role.into(), grants: vec![], source: "user", depth: 0, system: false, reach: Default::default(), agent: None } }
pub async fn tx(t: &T) -> Tx { Tx::begin(&t.app.pool, who(t, "owner")).await.unwrap() }
/// Runs one statement as the organisation's system user.
pub async fn sql(t: &T, q: &str) { let mut x = Tx::begin(&t.app.pool, Who::system(t.org.parse().unwrap(), "system")).await.unwrap(); sqlx::query(q).execute(&mut *x.c).await.unwrap_or_else(|e| panic!("{q}: {e}")); x.commit().await.unwrap(); }
pub async fn one(t: &T, q: &str) -> Value { let mut x = Tx::begin(&t.app.pool, Who::system(t.org.parse().unwrap(), "system")).await.unwrap(); sqlx::query_scalar::<_, Value>(&format!("select coalesce((select to_jsonb(x) from ({q}) x limit 1), 'null')")).fetch_one(&mut *x.c).await.unwrap_or_else(|e| panic!("{q}: {e}")) }

/// Requests with full control over headers. Returns status, headers and body.
pub async fn raw(t: &T, m: Method, path: &str, headers: &[(&str, &str)], body: Value) -> (StatusCode, HeaderMap, Value) {
    let mut r = Request::builder().method(m).uri(format!("/api/v1{path}")).header("content-type", "application/json");
    for (k, v) in headers { r = r.header(*k, *v); }
    let res = t.router.clone().oneshot(r.body(if body.is_null() { Body::empty() } else { Body::from(body.to_string()) }).unwrap()).await.unwrap();
    let (s, h) = (res.status(), res.headers().clone());
    (s, h, serde_json::from_slice(&axum::body::to_bytes(res.into_body(), 1 << 24).await.unwrap()).unwrap_or(Value::Null))
}
pub fn session(h: &HeaderMap) -> String { h["set-cookie"].to_str().unwrap().split(';').next().unwrap().into() }
pub const PASSWORD: &str = "correct horse battery";

/// Invites and signs in another member.
pub async fn join(t: &T, email: &str, role: &str) -> T {
    let inv = t.post("/org/invites", json!({"email": email, "role": role})).await;
    let token = inv["url"].as_str().unwrap().rsplit('/').next().unwrap().to_string();
    let (s, h, v) = raw(t, Method::POST, &format!("/auth/invite/{token}"), &[], json!({"name": email.split('@').next().unwrap(), "password": PASSWORD})).await;
    assert!(s.is_success(), "{s} {v}");
    T { cookie: session(&h), user: v["user_id"].as_str().unwrap().into(), ..t.fork() }
}

pub struct Board { pub id: Uuid, pub g1: Uuid, pub g2: Uuid }
pub async fn board(t: &T, visibility: &str) -> Board {
    let mut x = tx(t).await;
    let ws: Uuid = match sqlx::query_scalar("select id from workspaces where deleted_at is null order by created_at limit 1").fetch_optional(&mut *x.c).await.unwrap() { Some(w) => w, None => sqlx::query_scalar("insert into workspaces (name) values ('Main') returning id").fetch_one(&mut *x.c).await.unwrap() };
    let b: Uuid = sqlx::query_scalar("insert into boards (workspace_id, name, visibility, key_prefix) values ($1, 'Tasks', $2, 'TSK') returning id").bind(ws).bind(visibility).fetch_one(&mut *x.c).await.unwrap();
    let mut groups = vec![];
    for (i, n) in ["Open", "Closed"].iter().enumerate() { groups.push(sqlx::query_scalar::<_, Uuid>("insert into groups (board_id, name, position) values ($1,$2,$3) returning id").bind(b).bind(n).bind(i as f64).fetch_one(&mut *x.c).await.unwrap()); }
    let status = json!({"options": [{"id": "todo", "label": "To do"}, {"id": "doing", "label": "Working"}, {"id": "done", "label": "Done", "done": true}]});
    for (i, (key, ty, settings, scope)) in [("status", "status", status.clone(), "item"), ("owner", "people", json!({}), "item"), ("due", "date", json!({}), "item"), ("span", "timeline", json!({}), "item"), ("points", "number", json!({}), "item"), ("deps", "dependency", json!({}), "item"), ("link", "relation", json!({}), "item"), ("go", "button", json!({"label": "Go"}), "item"), ("email", "email", json!({}), "item"), ("brief", "doc", json!({}), "item"), ("files", "file", json!({}), "item"), ("substatus", "status", status.clone(), "subitem")].into_iter().enumerate() {
        sqlx::query("insert into columns (board_id, key, name, type, settings, scope, position) values ($1,$2,initcap($2),$3,$4,$5,$6)").bind(b).bind(key).bind(ty).bind(settings).bind(scope).bind(i as f64).execute(&mut *x.c).await.unwrap();
    }
    x.commit().await.unwrap();
    Board { id: b, g1: groups[0], g2: groups[1] }
}
pub async fn item(t: &T, b: &Board, body: Value) -> Uuid { let mut x = tx(t).await; let v = items::create(&mut x, b.id, body).await.unwrap(); x.commit().await.unwrap(); id(&v["id"]) }
pub async fn set(t: &T, i: Uuid, cells: Value) { let mut x = tx(t).await; items::update(&mut x, i, json!({"cells": cells})).await.unwrap(); x.commit().await.unwrap(); }
pub async fn read(t: &T, i: Uuid) -> Value { one(t, &format!("select * from items where id = '{i}'")).await }
pub async fn emit(t: &T, verb: &str, kind: &str, object: Uuid, board: Option<Uuid>, data: Value) { let mut x = tx(t).await; keystead_server::events::emit(&mut x, keystead_server::events::Ev { verb, object_type: kind, object_id: object, board_id: board, title: Some("x"), data }).await.unwrap(); x.commit().await.unwrap(); }
pub async fn run(t: &T) { automation::run_due(&t.app).await.unwrap(); }
pub async fn auto(t: &T, b: &Board, trigger: Value, actions: Value) -> Value { t.post("/automations", json!({"board_id": b.id, "name": trigger["type"], "trigger": trigger, "actions": actions})).await }
pub async fn runs(t: &T, a: &Value) -> Vec<Value> { t.get(&format!("/automations/{}/runs", a["id"].as_str().unwrap())).await["data"].as_array().unwrap().clone() }

/// A local HTTP server that records what it is sent and answers with a chosen status.
#[derive(Clone)] pub struct Sink { pub url: String, pub got: Arc<Mutex<Vec<(HeaderMap, Bytes)>>>, pub status: Arc<Mutex<u16>> }
pub async fn sink() -> Sink {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let s = Sink { url: format!("http://127.0.0.1:{}/in", l.local_addr().unwrap().port()), got: Default::default(), status: Arc::new(Mutex::new(200)) };
    let me = s.clone();
    let app = axum::Router::new().fallback(move |h: HeaderMap, b: Bytes| { let me = me.clone(); async move { me.got.lock().unwrap().push((h, b)); let s = *me.status.lock().unwrap(); (StatusCode::from_u16(s).unwrap(), [("location", "http://127.0.0.1:1/")]) } });
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    s
}
