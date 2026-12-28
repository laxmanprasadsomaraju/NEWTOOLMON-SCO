//! Takes connections. Who opens one and then says nothing, or sends a letter a minute, doesn't keep it.
use axum::{Router, body::{Body, Bytes}, extract::ConnectInfo, http::Request};
use futures::StreamExt;
use hyper_util::{rt::{TokioExecutor, TokioIo, TokioTimer}, server::{conn::auto::Builder, graceful::GracefulShutdown}, service::TowerToHyperService};
use std::{convert::Infallible, future::Future, sync::Arc, time::Duration};
use tokio::{net::TcpListener, sync::Semaphore, time::{Instant, timeout_at}};
use tower::ServiceExt;

#[derive(Clone, Copy)]
pub struct Patience {
    /// For the first lines of a request, and for the next request on a connection that stays open.
    pub head: Duration,
    /// For a body to begin with, and then for every so many bytes that came.
    pub body: Duration, pub bytes_a_second: u64,
    /// How many connections at once. Further ones wait at the door until one ends.
    pub most: usize,
}
impl Default for Patience { fn default() -> Self { Patience { head: Duration::from_secs(60), body: Duration::from_secs(60), bytes_a_second: 1024, most: 10_000 } } }

/// A body that comes far too slowly ends with an error, however much of it is still promised.
fn hurried(body: Body, p: Patience) -> Body {
    let start = Instant::now();
    Body::from_stream(futures::stream::unfold((body.into_data_stream(), 0u64), move |(mut s, got)| async move {
        let end = start + p.body + Duration::from_secs(got / p.bytes_a_second.max(1));
        let next: Result<Bytes, axum::Error> = match timeout_at(end, s.next()).await { Ok(None) => return None, Ok(Some(b)) => b, Err(_) => Err(axum::Error::new(std::io::Error::new(std::io::ErrorKind::TimedOut, "the request came too slowly"))) };
        let got = got + next.as_ref().map_or(0, |b| b.len() as u64); Some((next, (s, got)))
    }))
}

pub async fn serve(l: TcpListener, app: Router, p: Patience, stop: impl Future<Output = ()>) {
    let room = Arc::new(Semaphore::new(p.most)); let open = GracefulShutdown::new();
    let mut http = Builder::new(TokioExecutor::new());
    http.http1().timer(TokioTimer::new()).header_read_timeout(p.head);
    http.http2().timer(TokioTimer::new()).keep_alive_interval(p.head).enable_connect_protocol();
    tokio::pin!(stop);
    loop {
        let place = tokio::select! { x = room.clone().acquire_owned() => match x { Ok(x) => x, Err(_) => break }, () = &mut stop => break };
        let (io, from) = tokio::select! { x = l.accept() => match x {
            Ok(x) => x,
            // Out of file handles, for example: a moment later there may be some again.
            Err(e) => { tracing::warn!(error = %e, "a connection could not be taken"); tokio::time::sleep(Duration::from_millis(200)).await; continue }
        }, () = &mut stop => break };
        let app = app.clone();
        let service = tower::service_fn(move |r: Request<hyper::body::Incoming>| {
            let app = app.clone();
            async move {
                let empty = hyper::body::Body::is_end_stream(r.body());
                let mut r = r.map(|b| { let b = Body::new(b); if empty { b } else { hurried(b, p) } }); r.extensions_mut().insert(ConnectInfo(from));
                Ok::<_, Infallible>(app.oneshot(r).await.unwrap_or_else(|e| match e {}))
            }
        });
        let c = open.watch(http.serve_connection_with_upgrades(TokioIo::new(io), TowerToHyperService::new(service)).into_owned());
        tokio::spawn(async move { if let Err(e) = c.await { tracing::debug!(error = %e, "a connection ended early"); } drop(place); });
    }
    drop(l); open.shutdown().await;
}
