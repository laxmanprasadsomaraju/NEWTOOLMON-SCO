//! Shorthand for business and insight tests.
#![allow(dead_code)]
use super::common::T;
use axum::http::{Method, StatusCode};
use keystead_server::ctx::{Tx, Who, hash_token};
use serde_json::{Value, json};
use uuid::Uuid;

pub fn id(v: &Value) -> &str { v["id"].as_str().unwrap_or_else(|| panic!("no id in {v}")) }
pub fn uid(s: &str) -> Uuid { s.parse().unwrap() }
/// Money and quantities as a number, whichever way they were sent.
pub fn n(v: &Value) -> f64 { v.as_f64().or_else(|| v.as_str()?.parse().ok()).unwrap_or_else(|| panic!("not a number: {v}")) }
#[macro_export] macro_rules! num { ($v:expr, $want:expr) => { let v = &$v; assert!((biz::n(v) - ($want as f64)).abs() < 1e-6, "{} = {v}, expected {}", stringify!($v), $want) } }

impl T {
    pub async fn fails(&self, m: Method, path: &str, body: Value, want: u16) -> Value { let (s, v) = self.req(m.clone(), path, body).await; assert_eq!(s, StatusCode::from_u16(want).unwrap(), "{m} {path} → {v}"); v }
    pub async fn system(&self) -> Tx { let mut w = Who::system(uid(&self.org), "system"); w.user = Some(uid(&self.user)); Tx::begin(&self.app.pool, w).await.unwrap() }
    /// Runs SQL inside the organisation.
    pub async fn sql(&self, q: &str) { let mut tx = self.system().await; sqlx::raw_sql(q).execute(&mut *tx.c).await.unwrap(); tx.commit().await.unwrap(); }
    /// Another person in the same organisation, signed in.
    pub async fn member(&self, name: &str, role: &str, grants: &[&str]) -> T {
        let user: Uuid = sqlx::query_scalar("insert into users (email, name, password_hash) values ($1, $2, 'x') returning id").bind(format!("{name}@example.com")).bind(name).fetch_one(&self.app.pool).await.unwrap();
        sqlx::query("insert into memberships (org_id, user_id, role, grants) values ($1, $2, $3, $4)").bind(uid(&self.org)).bind(user).bind(role).bind(grants).execute(&self.app.pool).await.unwrap();
        let token = format!("test-{user}");
        sqlx::query("insert into sessions (token_hash, user_id, org_id, expires_at) values ($1, $2, $3, now() + interval '1 day')").bind(hash_token(&token)).bind(user).bind(uid(&self.org)).execute(&self.app.pool).await.unwrap();
        let mut t = self.fork(); t.user = user.to_string(); t.cookie = format!("{}={token}", self.cookie.split('=').next().unwrap()); t
    }
    pub async fn company(&self, name: &str) -> Value { self.post("/r/companies", json!({"name": name, "payment_terms_days": 14, "email": "pay@client.example"})).await }
    /// A draft with lines of (name, quantity, unit price, tax rate).
    pub async fn doc(&self, kind: &str, company: &Value, lines: &[(&str, f64, f64, f64)]) -> Value {
        let d = self.post("/r/documents", json!({"kind": kind, "company_id": company["id"]})).await;
        self.put(&format!("/documents/{}/lines", id(&d)), json!(lines.iter().map(|l| json!({"name": l.0, "quantity": l.1, "unit_price": l.2, "tax_rate": l.3})).collect::<Vec<_>>())).await["document"].clone()
    }
    pub async fn act(&self, d: &Value, action: &str, body: Value) -> Value { self.post(&format!("/documents/{}/{action}", id(d)), body).await }
    pub async fn refuse(&self, d: &Value, action: &str, body: Value, want: u16) -> Value { self.fails(Method::POST, &format!("/documents/{}/{action}", id(d)), body, want).await }
    pub async fn reload(&self, table: &str, v: &Value) -> Value { self.get(&format!("/r/{table}/{}", id(v))).await }
    pub async fn today(&self) -> chrono::NaiveDate { let mut tx = self.system().await; sqlx::query_scalar("select org_today()").fetch_one(&mut *tx.c).await.unwrap() }
    /// A board with the given (key, type, settings) columns and (name, cells) items. Returns its id.
    pub async fn board(&self, name: &str, cols: &[(&str, &str, Value)], items: &[(&str, Value)]) -> String {
        let mut tx = self.system().await;
        let b: Uuid = sqlx::query_scalar("insert into boards (name, workspace_id) select $1, id from workspaces limit 1 returning id").bind(name).fetch_one(&mut *tx.c).await.unwrap();
        let g: Uuid = sqlx::query_scalar("insert into groups (board_id, name) values ($1, 'Todo') returning id").bind(b).fetch_one(&mut *tx.c).await.unwrap();
        for (i, (k, ty, s)) in cols.iter().enumerate() { sqlx::query("insert into columns (board_id, key, name, type, settings, position) values ($1,$2,$2,$3,$4,$5)").bind(b).bind(k).bind(ty).bind(s).bind(i as f64).execute(&mut *tx.c).await.unwrap(); }
        for (i, (nm, cells)) in items.iter().enumerate() { sqlx::query("insert into items (board_id, group_id, name, seq, cells) values ($1,$2,$3,$4,$5)").bind(b).bind(g).bind(nm).bind(i as i64 + 1).bind(cells).execute(&mut *tx.c).await.unwrap(); }
        tx.commit().await.unwrap(); b.to_string()
    }
    pub async fn item(&self, name: &str) -> String { let mut tx = self.system().await; sqlx::query_scalar::<_, Uuid>("select id from items where name = $1").bind(name).fetch_one(&mut *tx.c).await.unwrap().to_string() }
}
