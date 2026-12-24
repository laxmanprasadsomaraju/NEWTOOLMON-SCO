//! What the people who run the server ask it.
mod common; mod kit;
use axum::http::{Method, StatusCode as S};
use serde_json::Value;
use std::sync::Arc;

#[tokio::test]
async fn ready_and_measured() {
    let mut t = common::boot().await; let get = async |t: &common::T, p: &str, h: &[(&str, &str)]| kit::raw(t, Method::GET, p, h, Value::Null).await;
    let (s, _, v) = get(&t, "/ready", &[]).await; assert_eq!((s, v["database"].as_bool()), (S::OK, Some(true)));
    assert_eq!(get(&t, "/metrics", &[("authorization", "Bearer ")]).await.0, S::NOT_FOUND, "off unless a token is set");
    let mut c = (*t.app.cfg).clone(); c.metrics_token = Some("m-token".into()); t.app.cfg = Arc::new(c); t.router = keystead_server::router(t.app.clone());
    for h in [vec![], vec![("authorization", "Bearer nope")], vec![("cookie", t.cookie.as_str())]] { assert_eq!(get(&t, "/metrics", &h).await.0, S::UNAUTHORIZED); }
    assert_eq!(get(&t, "/metrics", &[("authorization", "Bearer m-token")]).await.0, S::OK);
    t.app.pool.close().await; assert_eq!(get(&t, "/ready", &[]).await.0, S::SERVICE_UNAVAILABLE);
}
