//! People who open a connection and keep it: no head, half a head, a body a letter at a time, and more connections than there is room for.
use axum::{Router, body::Bytes, extract::ConnectInfo, routing::{get, post}};
use keystead_server::door::{Patience, serve};
use std::{net::SocketAddr, time::{Duration, Instant}};
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::{TcpListener, TcpStream}};

async fn up(most: usize) -> (SocketAddr, tokio::sync::oneshot::Sender<()>, tokio::task::JoinHandle<()>) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap(); let at = l.local_addr().unwrap(); let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let app = Router::new().route("/who", get(|ConnectInfo(a): ConnectInfo<SocketAddr>| async move { a.ip().to_string() })).route("/len", post(|b: Bytes| async move { b.len().to_string() }));
    let p = Patience { head: Duration::from_secs(1), body: Duration::from_secs(1), bytes_a_second: 1000, most };
    (at, stop, tokio::spawn(serve(l, app, p, async move { let _ = stopped.await; })))
}
/// What comes back until the other side hangs up, and how long that took.
async fn say(at: SocketAddr, first: &[u8], then: &[u8], every: Duration) -> (String, Duration) {
    let t = Instant::now(); let (mut r, mut w) = TcpStream::connect(at).await.unwrap().into_split(); w.write_all(first).await.unwrap(); let then = then.to_vec();
    let more = tokio::spawn(async move { for b in then { tokio::time::sleep(every).await; if w.write_all(&[b]).await.is_err() { break; } } std::future::pending::<()>().await; });
    let mut out = vec![]; let _ = tokio::time::timeout(Duration::from_secs(8), r.read_to_end(&mut out)).await; more.abort(); (String::from_utf8_lossy(&out).into(), t.elapsed())
}
#[tokio::test(flavor = "multi_thread")]
async fn nobody_holds_a_connection_by_being_slow() {
    let (at, _stop, _s) = up(100).await; let ms = Duration::from_millis;
    let long = vec![b'a'; 60];
    let silent = say(at, b"", b"", ms(1)); let half = say(at, b"GET /who HTTP/1.1\r\nHost: x\r\n", b"", ms(1)); let drip = say(at, b"GET /who HTTP/1.1\r\nHost: x\r\nX-A: ", &long, ms(100));
    let body = say(at, b"POST /len HTTP/1.1\r\nHost: x\r\nContent-Length: 60\r\n\r\n", &long, ms(100)); let idle = say(at, b"GET /who HTTP/1.1\r\nHost: x\r\n\r\n", b"", ms(1));
    let (silent, half, drip, body, idle) = tokio::join!(silent, half, drip, body, idle);
    for (n, (said, took)) in [("silent", &silent), ("half a head", &half), ("a head letter by letter", &drip), ("a body letter by letter", &body), ("idle", &idle)] { assert!(*took < Duration::from_secs(4), "{n} was kept for {took:?}: {said}"); }
    assert!(body.0.starts_with("HTTP/1.1 4"), "{}", body.0); assert!(idle.0.starts_with("HTTP/1.1 200") && idle.0.ends_with("127.0.0.1"), "{}", idle.0);
}
#[tokio::test(flavor = "multi_thread")]
async fn a_long_body_that_keeps_coming_gets_through() {
    let (at, _stop, _s) = up(100).await; let mut c = TcpStream::connect(at).await.unwrap(); c.write_all(b"POST /len HTTP/1.1\r\nHost: x\r\nConnection: close\r\nContent-Length: 6000\r\n\r\n").await.unwrap();
    // Two seconds and a half, longer than the time given to begin with, but fast enough.
    for _ in 0..6 { c.write_all(&[b'a'; 1000]).await.unwrap(); tokio::time::sleep(Duration::from_millis(400)).await; }
    let mut s = String::new(); c.read_to_string(&mut s).await.unwrap(); assert!(s.starts_with("HTTP/1.1 200") && s.ends_with("6000"), "{s}");
}
#[tokio::test(flavor = "multi_thread")]
async fn a_full_house_empties_by_itself_and_stopping_waits_for_nobody_idle() {
    let (at, stop, server) = up(5).await; let mut held = vec![]; for _ in 0..40 { held.push(TcpStream::connect(at).await.unwrap()); }
    drop(held.split_off(5)); let (said, took) = say(at, b"GET /who HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n", b"", Duration::from_millis(1)).await; assert!(said.starts_with("HTTP/1.1 200"), "{said}"); assert!(took < Duration::from_secs(6), "{took:?}");
    stop.send(()).unwrap(); tokio::time::timeout(Duration::from_secs(4), server).await.unwrap().unwrap(); assert!(TcpStream::connect(at).await.is_err());
}
