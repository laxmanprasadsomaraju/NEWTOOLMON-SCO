use keystead_server::{config::Config, connect, door, router, spawn_workers};

/// Room for each thread. A workflow that sets off others goes deep, and builds without optimisation need about 1 MB of it. Tests get the same in `.cargo/config.toml`.
const STACK: usize = 8 << 20;

fn main() -> anyhow::Result<()> { tokio::runtime::Builder::new_multi_thread().enable_all().thread_stack_size(STACK).build()?.block_on(serve()) }

async fn serve() -> anyhow::Result<()> {
    let log = tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info,sqlx=warn".into()));
    if std::env::var("LOG_FORMAT").is_ok_and(|f| f == "json") { log.json().init() } else { log.init() }
    let cfg = Config::from_env()?;
    let bind = cfg.bind.clone();
    let app = connect(cfg).await?;
    // `keystead-server unlock <organisation>`: a way back in for owners who locked themselves out.
    let mut args = std::env::args().skip(1);
    match (args.next().as_deref(), args.next()) {
        (Some("unlock"), org) => { let org = org.unwrap_or_default(); println!("{}", keystead_server::security::unlock(&app, &org).await?); return Ok(()); }
        // What `deploy/restore.sh` ends with. On failure nothing is to be started.
        (Some("erase-again"), None) => { println!("{}", keystead_server::privacy::again::run(&app).await?); return Ok(()); }
        (Some("scan-files"), None) => { println!("{}", keystead_server::scan::all(&app).await?); return Ok(()); }
        // A database can come back in other ways than with our script, so every start goes through the list as well.
        (None, _) => match keystead_server::privacy::again::run(&app).await { Ok(s) => tracing::info!("{s}"), Err(e) => tracing::error!(error = ?e, "people who were erased may be back: run `keystead-server erase-again`") },
        _ => anyhow::bail!("Usage: keystead-server [unlock <short name of the organisation> | erase-again | scan-files]"),
    }
    spawn_workers(&app);
    let l = tokio::net::TcpListener::bind(&bind).await?;
    tracing::info!("listening on http://{bind}");
    door::serve(l, router(app), door::Patience::default(), asked_to_stop()).await;
    Ok(())
}

/// Ctrl-C or the signal containers are stopped with. Requests under way get a few seconds; pages kept open for live updates would never end by themselves.
async fn asked_to_stop() {
    let mut term = match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) { Ok(s) => s, Err(_) => { let _ = tokio::signal::ctrl_c().await; return; } };
    tokio::select! { _ = tokio::signal::ctrl_c() => {}, _ = term.recv() => {} }
    tracing::info!("stopping");
    tokio::spawn(async { tokio::time::sleep(std::time::Duration::from_secs(8)).await; std::process::exit(0) });
}
