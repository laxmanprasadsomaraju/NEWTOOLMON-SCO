use keystead_server::{config::Config, connect, router, spawn_workers};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info,sqlx=warn".into())).init();
    let cfg = Config::from_env()?;
    let bind = cfg.bind.clone();
    let app = connect(cfg).await?;
    // `keystead-server unlock <organisation>`: a way back in for owners who locked themselves out.
    let mut args = std::env::args().skip(1);
    match (args.next().as_deref(), args.next()) {
        (Some("unlock"), Some(org)) => { println!("{}", keystead_server::security::unlock(&app, &org).await?); return Ok(()); }
        (None, _) => {}
        _ => anyhow::bail!("Usage: keystead-server [unlock <short name of the organisation>]"),
    }
    spawn_workers(&app);
    let l = tokio::net::TcpListener::bind(&bind).await?;
    tracing::info!("listening on http://{bind}");
    axum::serve(l, router(app).into_make_service_with_connect_info::<std::net::SocketAddr>()).with_graceful_shutdown(async { let _ = tokio::signal::ctrl_c().await; }).await?;
    Ok(())
}
