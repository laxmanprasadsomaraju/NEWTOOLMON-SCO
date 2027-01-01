//! Uploads go past the virus scanner first, whichever way they come in. The scanner here is a stand-in that speaks ClamAV's protocol.
mod common; mod kit;
use axum::{body::{Body, to_bytes}, http::{Request, StatusCode as S}};
use common::{T, boot};
use kit::one;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::TcpListener};
use tower::ServiceExt;

/// Finds "WORM" and complains about "ODD". Keeps what it was asked about.
async fn scanner() -> (String, Arc<Mutex<Vec<Vec<u8>>>>) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap(); let at = l.local_addr().unwrap().to_string(); let seen = Arc::new(Mutex::new(vec![])); let keep = seen.clone();
    tokio::spawn(async move { loop { let (mut s, _) = l.accept().await.unwrap(); let keep = keep.clone(); tokio::spawn(async move {
        let mut cmd = vec![]; loop { let c = s.read_u8().await.unwrap(); if c == 0 { break; } cmd.push(c); }
        if cmd == b"zPING" { s.write_all(b"PONG\0").await.unwrap(); return; } assert_eq!(cmd, b"zINSTREAM");
        let mut all = vec![]; loop { let n = s.read_u32().await.unwrap() as usize; if n == 0 { break; } let mut b = vec![0; n]; s.read_exact(&mut b).await.unwrap(); all.extend(b); }
        let has = |w: &[u8]| all.windows(w.len()).any(|x| x == w); let say: &[u8] = if has(b"WORM") { b"stream: Test.Worm-1 FOUND\0" } else if has(b"ODD") { b"INSTREAM size limit exceeded. ERROR\0" } else { b"stream: OK\0" };
        s.write_all(say).await.unwrap(); keep.lock().unwrap().push(all);
    }); } });
    (at, seen)
}
fn with(t: &T, at: &str) -> T { let mut n = t.fork(); let mut c = (*t.app.cfg).clone(); c.virus_scanner = Some(at.into()); n.app.cfg = Arc::new(c); n.router = keystead_server::router(n.app.clone()); n }
async fn upload(t: &T, path: &str, field: &str, bytes: &[u8]) -> (S, Value) {
    let mut b = format!("--x\r\nContent-Disposition: form-data; name=\"{field}\"; filename=\"report.txt\"\r\n\r\n").into_bytes(); b.extend(bytes); b.extend(b"\r\n--x\r\nContent-Disposition: form-data; name=\"answers\"\r\n\r\n{\"name\":\"Hello\"}\r\n--x--\r\n");
    let r = t.router.clone().oneshot(Request::post(format!("/api/v1{path}")).header("cookie", &t.cookie).header("x-keystead", "1").header("content-type", "multipart/form-data; boundary=x").body(Body::from(b)).unwrap()).await.unwrap(); let s = r.status(); (s, serde_json::from_slice(&to_bytes(r.into_body(), 1 << 20).await.unwrap()).unwrap_or_default())
}
async fn logged(t: &T) -> Vec<Value> { t.get("/org/audit-log?action=virus_found").await["data"].as_array().unwrap().clone() }
fn left(t: &T) -> usize { std::fs::read_dir(format!("{}/files/tmp", t.app.cfg.data_dir)).map_or(0, |d| d.count()) }

#[tokio::test]
async fn a_file_with_a_virus_is_refused_and_noted() {
    let (at, seen) = scanner().await; let t = with(&boot().await, &at); let big: Vec<u8> = (0..300_000u32).flat_map(u32::to_le_bytes).collect();
    let (s, v) = upload(&t, "/files", "file", &big).await; assert_eq!(s, S::CREATED, "{v}"); assert!(seen.lock().unwrap()[0] == big, "it was shown the whole file");
    let (s, v) = upload(&t, "/files", "file", b"a WORM in here").await; assert_eq!((s, v["error"]["code"].as_str(), v["error"]["field"].as_str()), (S::UNPROCESSABLE_ENTITY, Some("virus_found"), Some("file"))); assert!(v["error"]["message"].as_str().unwrap().contains("Test.Worm-1"));
    assert_eq!(one(&t, "select count(*)::int as n from files").await["n"], 1); assert_eq!(left(&t), 0, "nothing stays on the disk");
    let l = logged(&t).await; assert_eq!(l.len(), 1); assert_eq!((&l[0]["actor_id"], &l[0]["data"]), (&json!(t.user), &json!({"file": "report.txt", "found": "Test.Worm-1"})));
    assert_eq!(upload(&t, "/files", "file", b"ODD").await.0, S::SERVICE_UNAVAILABLE); assert_eq!(logged(&t).await.len(), 1);
    // An electronic invoice comes as text in JSON, not as an upload.
    use base64::{Engine, engine::general_purpose::STANDARD}; let (s, v) = t.req(axum::http::Method::POST, "/bills/from-e-invoice", json!({"name": "bill.xml", "data": STANDARD.encode("<WORM/>")})).await; assert_eq!((s, v["error"]["code"].as_str()), (S::UNPROCESSABLE_ENTITY, Some("virus_found")), "{v}");
    let (s, v) = upload(&t, "/agreements/upload", "file", b"%PDF-1.4 WORM").await; assert_eq!((s, v["error"]["code"].as_str()), (S::UNPROCESSABLE_ENTITY, Some("virus_found")), "{v}");
}
#[tokio::test]
async fn while_the_scanner_is_silent_nothing_is_taken_in() {
    let t = boot().await; let point = async |t: &T| t.get("/org/security").await["checklist"].as_array().unwrap().iter().find(|c| c["id"] == "viruses").unwrap()["ok"].clone();
    assert_eq!(upload(&t, "/files", "file", b"a WORM in here").await.0, S::CREATED, "without a scanner nothing is checked"); assert_eq!(point(&t).await, false);
    let gone = with(&t, "127.0.0.1:1"); let (s, v) = upload(&gone, "/files", "file", b"fine").await; assert_eq!((s, v["error"]["code"].as_str()), (S::SERVICE_UNAVAILABLE, Some("not_checked"))); assert_eq!(point(&gone).await, false);
    // What came before the scanner did is found on request, and left where it is.
    let (at, _) = scanner().await; let now = with(&t, &at); assert_eq!(point(&now).await, true); upload(&now, "/files", "file", b"fine").await;
    let r = keystead_server::scan::all(&now.app).await.unwrap(); assert!(r.contains("Test.Worm-1: “report.txt” of") && r.ends_with("2 files looked at, 1 with a virus, 0 couldn't be checked"), "{r}"); assert_eq!(one(&t, "select count(*)::int as n from files").await["n"], 2);
}
#[tokio::test]
async fn strangers_files_are_checked_too() {
    let (at, _) = scanner().await; let t = with(&boot().await, &at);
    let b = t.post("/boards", json!({"name": "Requests"})).await; let b = b["id"].as_str().unwrap().to_string(); let c = t.post(&format!("/boards/{b}/columns"), json!({"name": "Papers", "type": "file"})).await; let key = c["key"].as_str().unwrap().to_string();
    let f = t.post(&format!("/boards/{b}/forms"), json!({"title": "Ask us", "settings": {"fields": [{"column": key}]}})).await; let to = format!("/public/forms/{}", f["token"].as_str().unwrap());
    let mut out = t.fork(); out.app.cfg = t.app.cfg.clone(); out.router = t.router.clone(); out.cookie = String::new();
    let (s, v) = upload(&out, &to, &key, b"a WORM in here").await; assert_eq!((s, v["error"]["code"].as_str()), (S::UNPROCESSABLE_ENTITY, Some("virus_found")), "{v}"); assert_eq!(one(&t, "select count(*)::int as n from items where name = 'Hello'").await["n"], 0);
    let l = logged(&t).await; assert_eq!((l.len(), &l[0]["actor_id"]), (1, &Value::Null)); let (s, v) = upload(&out, &to, &key, b"fine").await; assert_eq!(s, S::CREATED, "{v}");
}
