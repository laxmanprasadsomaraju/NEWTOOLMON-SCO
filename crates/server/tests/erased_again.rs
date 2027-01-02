//! Somebody was erased, and then a backup from before is put back: they are gone again before anybody signs in.
mod common; mod kit;
use axum::http::{Method as M, StatusCode as S};
use common::{T, boot};
use keystead_server::{ctx::App, privacy::again};
use kit::*;
use serde_json::{Value, json};
use sqlx::Executor;

/// A backup that remembers everything as it is now. Closes the test's connections, because Postgres copies only what nobody uses, and opens them again.
async fn backup(t: &mut T) -> String {
    let url = t.app.cfg.database_url.clone(); let (base, name) = url.rsplit_once('/').unwrap(); let copy = format!("{name}_b"); t.app.pool.close().await;
    let c = sqlx::PgPool::connect(&format!("{base}/postgres")).await.unwrap(); c.execute(format!("create database {copy} template {name}").as_str()).await.unwrap(); c.close().await;
    open(t, &url).await; format!("{base}/{copy}")
}
async fn open(t: &mut T, url: &str) { let mut cfg = (*t.app.cfg).clone(); cfg.database_url = url.into(); let app: App = keystead_server::connect(cfg).await.unwrap(); t.router = keystead_server::router(app.clone()); t.app = app; }
async fn restore(t: &mut T, url: &str) { t.app.pool.close().await; open(t, url).await; }
async fn done(t: &mut T, copy: &str) { t.app.pool.close().await; let (base, name) = copy.rsplit_once('/').unwrap(); let c = sqlx::PgPool::connect(&format!("{base}/postgres")).await.unwrap(); c.execute(format!("drop database {name} with (force)").as_str()).await.unwrap(); }
async fn dump(t: &T) -> String {
    let mut x = tx(t).await; let mut out = String::new(); let tables: Vec<String> = sqlx::query_scalar("select relname::text from pg_class where relnamespace = 'core'::regnamespace and relkind = 'r' and relname <> '_sqlx_migrations'").fetch_all(&mut *x.c).await.unwrap();
    for n in tables { let r: Option<Value> = sqlx::query_scalar(&format!("select jsonb_agg(t) from {n} t")).fetch_one(&mut *x.c).await.unwrap(); if let Some(r) = r { out += &format!("{n}: {r}\n"); } } out.to_lowercase()
}
fn list(t: &T) -> String { std::fs::read_to_string(&t.app.cfg.erased_list).unwrap_or_default() }

#[tokio::test]
async fn whoever_was_erased_stays_erased() {
    let mut t = boot().await; let c = t.post("/r/companies", json!({"name": "Client Ltd", "notes": "Ask Ann Lee"})).await; let ann = t.post("/r/contacts", json!({"first_name": "Ann", "last_name": "Lee", "email": "ann@client.test", "company_id": c["id"]})).await["id"].clone();
    let bob = t.post("/r/contacts", json!({"first_name": "Bob", "last_name": "Stone", "email": "bob@client.test"})).await["id"].clone(); let old = t.post("/r/contacts", json!({"first_name": "Olga", "last_name": "Older", "email": "olga@client.test"})).await["id"].clone();
    let kim = join(&t, "kim@example.com", "admin").await; let hold = t.post("/r/legal_holds", json!({"name": "Dispute", "person_email": "ann@client.test"})).await;
    // Zoe is only an address on a mail.
    sql(&t, "insert into email_outbox (org_id, to_email, subject, body_text) values (cur_org(), 'zoe@client.test', 'Dear Zoe', 'x')").await;
    let copy = backup(&mut t).await;

    t.patch(&format!("/r/legal_holds/{}", hold["id"].as_str().unwrap()), json!({"ends_on": "2020-01-01"})).await; t.del(&format!("/org/members/{}", kim.user)).await;
    for e in ["ann@client.test", "kim@example.com", "zoe@client.test"] { t.post("/privacy/erase", json!({"email": e, "confirm": true})).await; }
    sql(&t, &format!("update contacts set created_at = now() - interval '9 years', updated_at = now() - interval '9 years' where id = {}", old.to_string().replace('"', "'"))).await;
    let l = list(&t); assert_eq!(l.lines().count(), 3, "{l}"); for w in ["ann", "client.test", "kim", "zoe", "lee"] { assert!(!l.to_lowercase().contains(w), "{w} in {l}"); } assert!(l.contains(ann.as_str().unwrap()) && l.contains(&kim.user));
    assert_eq!(one(&t, "select count(*)::int as n from erasures where keys <> '{}'").await["n"], 0, "the database keeps no more than that it was done");
    // The preview erases nobody, so it notes nobody.
    t.post("/privacy/erase-preview", json!({"email": "bob@client.test"})).await; assert_eq!(list(&t), l);
    assert!(again::run(&t.app).await.unwrap().starts_with("Erased again: 0"), "nothing to do where nothing was put back");

    restore(&mut t, &copy).await; let d = dump(&t).await; for w in ["ann lee", "kim@example.com", "zoe@client.test"] { assert!(d.contains(w), "{w}"); }
    // Ann's address can't be recognised, as after a restore with another secret key: her record is enough, also where the backup still has the hold.
    let l: String = l.lines().map(|x| if x.contains(ann.as_str().unwrap()) { x.split(' ').map(|w| if w.starts_with("e:") { format!("e:{}", "0".repeat(64)) } else { w.into() }).collect::<Vec<_>>().join(" ") } else { x.into() } + "\n").collect(); std::fs::write(&t.app.cfg.erased_list, &l).unwrap();
    let said = again::run(&t.app).await.unwrap(); assert_eq!(said, "Erased again: 3 people.");
    let d = dump(&t).await; for w in ["ann lee", "ann@client.test", "kim@example.com", "zoe@client.test"] { assert!(!d.contains(w), "{w} in {}", d.lines().filter(|l| l.contains(w)).map(|l| &l[..l.len().min(300)]).collect::<Vec<_>>().join("\n")); }
    assert!(d.contains("bob@client.test"), "nobody else"); assert_eq!(t.get(&format!("/r/contacts/{}", bob.as_str().unwrap())).await["name"], "Bob Stone");
    let kim = T { cookie: kim.cookie.clone(), ..t.fork() }; assert_eq!(kim.req(M::GET, "/auth/me", Value::Null).await.0, S::UNAUTHORIZED); assert!(!raw(&t, M::POST, "/auth/login", &[], json!({"email": "kim@example.com", "password": PASSWORD})).await.0.is_success());
    // Once is enough, and a line that is there twice counts once.
    std::fs::write(&t.app.cfg.erased_list, l.repeat(2)).unwrap(); assert!(again::run(&t.app).await.unwrap().starts_with("Erased again: 0"));
    // Somebody new with that address isn't the one who was erased.
    t.post("/r/contacts", json!({"first_name": "Ann", "last_name": "Newer", "email": "ann@client.test"})).await; again::run(&t.app).await.unwrap(); assert_eq!(t.get("/r/contacts?q=Newer").await["total"], 1);
    // A list that can't be read is an error, never "nobody".
    std::fs::write(&t.app.cfg.erased_list, "1 what is this\n").unwrap(); assert!(again::run(&t.app).await.unwrap_err().to_string().contains("Line 1"));
    done(&mut t, &copy).await;
}

#[tokio::test]
async fn a_list_that_cant_be_written_is_tried_again() {
    let mut t = boot().await; t.post("/r/contacts", json!({"first_name": "Ann", "last_name": "Lee", "email": "ann@client.test"})).await; let good = t.app.cfg.erased_list.clone();
    let mut cfg = (*t.app.cfg).clone(); cfg.erased_list = "/proc/nowhere/erased.list".into(); t.app.cfg = cfg.clone().into(); t.router = keystead_server::router(App { api: Default::default(), ..t.app.clone() });
    t.post("/privacy/erase", json!({"email": "ann@client.test", "confirm": true})).await; assert_eq!(one(&t, "select count(*)::int as n from erasures where written_at is null").await["n"], 1);
    // The erasure tries it on its own as well. While that holds the line, there is nothing left to do here.
    let mut told = false; for _ in 0..100 { told = again::flush(&t.app).await.is_err(); if told { break; } tokio::time::sleep(std::time::Duration::from_millis(20)).await; } assert!(told);
    sql(&t, "update erasures set at = now() - interval '5 minutes'").await; assert_eq!(t.get("/org/server").await["erased_waiting"], 1, "owners see that something waits");
    cfg.erased_list = good; t.app.cfg = cfg.into(); assert_eq!(again::flush(&t.app).await.unwrap(), 1); assert_eq!(list(&t).lines().count(), 1); assert_eq!(again::flush(&t.app).await.unwrap(), 0);
}
