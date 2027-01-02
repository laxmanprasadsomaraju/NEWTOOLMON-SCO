pub mod agents;
pub mod agreements;
pub mod assistant;
pub mod auth;
pub mod automation;
pub mod boards;
pub mod business;
pub mod config;
pub mod crud;
pub mod ctx;
pub mod door;
pub mod duplicates;
pub mod egress;
pub mod error;
pub mod events;
pub mod hooks;
pub mod context;
pub mod insight;
pub mod mailbox;
pub mod mcp;
pub mod migrate;
pub mod ops;
pub mod platform;
pub mod portal;
pub mod privacy;
pub mod scan;
pub mod sealed;
pub mod security;
pub mod seed;
pub mod sqlfilter;
pub mod bulk; pub mod wire;

use anyhow::{Context, Result, bail};
use axum::{Json, Router, extract::DefaultBodyLimit, http::{HeaderValue, header}, routing::get};
use ctx::App;
use serde_json::json;
use sqlx::postgres::{PgConnectOptions, PgListener, PgPoolOptions};
use std::{str::FromStr, sync::Arc};
use tower_http::{compression::CompressionLayer, set_header::SetResponseHeaderLayer, trace::TraceLayer};

/// No single statement runs longer. Imports and exports work in portions that are far below.
pub const LONGEST: &str = "2min";
pub async fn connect(cfg: config::Config) -> Result<App> {
    let base = PgConnectOptions::from_str(&cfg.database_url)?;
    let boot = PgPoolOptions::new().max_connections(1).connect_with(base.clone()).await.context("connecting to Postgres")?;
    sqlx::query("create schema if not exists core").execute(&boot).await?;
    // Superusers silently bypass row-level security, which would disable tenant isolation.
    let bypass: bool = sqlx::query_scalar("select rolsuper or rolbypassrls from pg_roles where rolname = current_user").fetch_one(&boot).await?;
    if bypass { bail!("DATABASE_URL uses a role that bypasses row-level security. Use a non-superuser role."); }
    boot.close().await;
    // Our statements are many-branched and return few rows: compiling them took 15 seconds where running them took half of one.
    let base = base.options([("search_path", "core,public"), ("jit", "off")]);
    // An update may have to rewrite large tables, so it takes the time it needs.
    let update = PgPoolOptions::new().max_connections(1).connect_with(base.clone()).await?; sqlx::migrate!("./migrations").run(&update).await?; update.close().await;
    // Everything after that has a limit, or a few very expensive questions would hold every connection and stop the work of all the others.
    let pool = PgPoolOptions::new().max_connections(20).connect_with(base.options([("statement_timeout", LONGEST)])).await?;
    let _ = platform::mail::PUBLIC_URL.set(cfg.public_url.clone());
    let key = sealed::key(cfg.secret_key.as_deref(), &cfg.data_dir)?;
    let _ = platform::mail::KEY.set(key);
    let (live, _) = tokio::sync::broadcast::channel(4096);
    let _ = security::log::KEY.set(security::log::key(&key));
    let http = reqwest::Client::builder().timeout(std::time::Duration::from_secs(30)).redirect(reqwest::redirect::Policy::none()).user_agent("Keystead").build()?;
    let app = App { api: Default::default(), limits: Default::default(), pool, cfg: Arc::new(cfg), http, live, key, dns: Arc::new(security::domains::Dns) };
    sealed::migrate(&app).await?;
    Ok(app)
}

/// Fans Postgres notifications out to in-process subscribers. Works across several server instances.
pub async fn listen(app: App) {
    loop {
        if let Ok(mut l) = PgListener::connect_with(&app.pool).await && l.listen("events").await.is_ok() {
            while let Ok(n) = l.recv().await { if let Ok(v) = serde_json::from_str(n.payload()) { let _ = app.live.send(Arc::new(v)); } }
        }
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
}

/// Background loops. Each claims work with `for update skip locked`, so running several servers is safe.
pub fn spawn_workers(app: &App) {
    tokio::spawn(listen(app.clone()));
    platform::spawn(app);
    automation::spawn(app);
    privacy::spawn(app);
    agreements::spawn(app);
    agents::spawn(app); assistant::spawn(app);
    duplicates::scan::spawn(app);
    security::spawn(app);
    tokio::spawn(business::jobs::run(app.clone())); bulk::spawn(app);
}

pub fn router(app: App) -> Router {
    let api = Router::new()
        .route("/health", get(|| async { Json(json!({"ok": true, "version": env!("CARGO_PKG_VERSION")})) }))
        .route("/schema", get(crud::schema_h))
        .merge(ops::routes())
        .merge(auth::routes())
        .merge(agents::routes()).merge(assistant::routes())
        .merge(agreements::routes())
        .merge(boards::routes())
        .merge(platform::routes())
        .merge(automation::routes()).merge(mailbox::routes())
        .merge(crud::routes())
        .merge(bulk::routes())
        .merge(migrate::routes())
        .merge(duplicates::routes())
        .merge(business::routes())
        .merge(insight::routes()).merge(context::routes())
        .merge(portal::routes())
        .merge(privacy::routes())
        .merge(security::routes());
    let api = api.layer(axum::middleware::map_response(plain_refusal));
    // Last: MCP tools call back into every route merged above.
    let gate = axum::middleware::from_fn_with_state(app.clone(), agents::gate); let all = app.clone();
    let inner = api.with_state(app.clone()).layer(gate.clone());
    // Calls made on somebody's behalf from inside go through the same gate.
    let _ = app.api.set(inner.clone().layer(DefaultBodyLimit::max(50 * 1024 * 1024)).layer(axum::middleware::from_fn(security::origin)));
    let api = mcp::attach(app, inner, gate).layer(axum::middleware::from_fn(security::origin));
    // Around the router rather than on it: a body with many rows is led to another route than the one it was sent to.
    let api = tower::ServiceBuilder::new().layer(axum::middleware::from_fn_with_state(all, wire::layer)).service(api);
    // A fault in one route answers like any other error instead of dropping the connection. What went wrong stays in the server's own log.
    let api = tower::ServiceBuilder::new().layer(tower_http::catch_panic::CatchPanicLayer::custom(|_: Box<dyn std::any::Any + Send>| axum::response::IntoResponse::into_response(error::Error::Internal(anyhow::anyhow!("a route panicked"))))).service(api);
    Router::new().nest_service("/api/v1", api)
        .layer(DefaultBodyLimit::max(10 * 1024 * 1024))
        .layer(SetResponseHeaderLayer::if_not_present(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff")))
        .layer(SetResponseHeaderLayer::if_not_present(header::CACHE_CONTROL, HeaderValue::from_static("no-store")))
        .layer(CompressionLayer::new()).layer(TraceLayer::new_for_http())
}

/// A body or parameter the framework can't read is refused in plain text. Callers get the same shape as for every other error.
async fn plain_refusal(r: axum::response::Response) -> axum::response::Response {
    use axum::response::IntoResponse;
    let plain = r.headers().get(header::CONTENT_TYPE).is_some_and(|v| v.as_bytes().starts_with(b"text/plain"));
    if !r.status().is_client_error() || !plain { return r; }
    let status = r.status(); let text = axum::body::to_bytes(r.into_body(), 4096).await.unwrap_or_default();
    let text = String::from_utf8_lossy(&text); let message = text.strip_prefix("Failed to deserialize the JSON body into the target type: ").map(|t| format!("The request body isn't right: {t}")).unwrap_or_else(|| text.to_string());
    (status, axum::Json(serde_json::json!({"error": {"code": "bad_request", "message": message, "field": null}}))).into_response()
}
