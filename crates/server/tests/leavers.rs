//! Somebody leaves: every way in and all that works in their name ends, and what the company needs goes to a colleague.
mod common; mod kit;
use axum::http::{Method as M, StatusCode as S};
use common::{T, boot};
use kit::*;
use serde_json::{Value, json};

struct Left { ann: T, bob: T, b: Board, token: String, agent: String, link: String, link_id: String, feed: String, hook: String, page: String }
/// Ann, who has one of everything.
async fn ann_with_everything(t: &T) -> Left {
    let ann = join(t, "ann@example.com", "admin").await; let bob = join(t, "bob@example.com", "manager").await; let b = board(t, "main").await; let last = |v: &Value| v["url"].as_str().unwrap().rsplit('/').next().unwrap().to_string();
    let token = ann.post("/auth/tokens", json!({"name": "Script", "scope": "write"})).await["token"].as_str().unwrap().to_string();
    let a = ann.post("/agents", json!({"name": "Helper", "template": "look-only"})).await; let agent = ann.post(&format!("/agents/{}/key", a["id"].as_str().or(a["agent"]["id"].as_str()).unwrap_or_else(|| panic!("{a}"))), json!({})).await; let agent = agent["token"].as_str().or(agent["key"].as_str()).unwrap_or_else(|| panic!("{agent}")).to_string();
    let l = ann.post("/share-links", json!({"object_type": "board", "object_id": b.id})).await; let feed = last(&ann.post("/calendar-feed", json!({})).await);
    let hook = ann.post("/webhooks", json!({"url": "https://hooks.example.com/x", "board_id": b.id})).await["id"].as_str().unwrap().to_string();
    let page = ann.post("/calendar/booking-links", json!({"name": "Meet Ann"})).await["id"].as_str().unwrap().to_string();
    ann.post("/org/invites", json!({"email": "private@example.com", "role": "admin"})).await;
    auto(&ann, &b, json!({"type": "item_created"}), json!([{"type": "notify", "to": "creator", "message": "Hi"}])).await;
    ann.post("/r/projects", json!({"name": "Live", "manager_id": ann.user, "status": "active"})).await; run(t).await;
    Left { link: last(&l), link_id: l["id"].as_str().unwrap().into(), ann, bob, b, token, agent, feed, hook, page }
}
async fn opens(t: &T, link: &str) -> S { raw(t, M::POST, &format!("/public/share/{link}"), &[], json!({})).await.0 }
async fn code(t: &T, path: &str, headers: &[(&str, &str)]) -> S { raw(t, M::GET, path, headers, Value::Null).await.0 }
impl Left {
    async fn all_dead(&self, t: &T) {
        assert_eq!(code(t, "/auth/me", &[("cookie", &self.ann.cookie)]).await, S::UNAUTHORIZED);
        for k in [&self.token, &self.agent] { assert_eq!(code(t, "/auth/me", &[("authorization", &format!("Bearer {k}"))]).await, S::UNAUTHORIZED); }
        assert_eq!(code(t, &format!("/public/calendar/{}", self.feed), &[]).await, S::NOT_FOUND); assert_eq!(one(t, &format!("select enabled from booking_links where id = '{}'", self.page)).await["enabled"], false);
        assert_eq!(one(t, "select count(*)::int as n from invites where accepted_at is null").await["n"], 0); assert_eq!(one(t, "select status from agents").await["status"], "ended");
    }
}

#[tokio::test]
async fn one_action_ends_everything_and_hands_on_the_rest() {
    let t = boot().await; let l = ann_with_everything(&t).await; let at = format!("/org/members/{}/leave", l.ann.user);
    assert_eq!(opens(&t, &l.link).await, S::OK); assert_eq!(code(&t, "/auth/me", &[("authorization", &format!("Bearer {}", l.token))]).await, S::OK);
    let v = t.get(&at).await; let of = |k: &str| v["has"].as_array().unwrap().iter().find(|x| x["key"] == k).unwrap_or_else(|| panic!("no {k} in {v}")).clone();
    for k in ["sessions", "tokens", "agents", "calendar_feeds", "booking_links", "invites", "links", "webhooks", "automations"] { assert_eq!(of(k)["count"], 1, "{k}"); }
    assert_eq!((&of("links")["things"][0]["hand_over"], &of("links")["things"][0]["title"], &of("automations")["things"][0]["hand_over"]), (&json!(false), &json!("Tasks"), &json!(true)), "an address the leaver knows only goes on when somebody says so"); assert_eq!(v["work"]["total"], 1, "{v}");
    assert!(!v.to_string().contains(&l.token) && !v.to_string().contains(&l.link));
    // Who may not, and what can't be.
    assert_eq!(l.bob.req(M::GET, &at, Value::Null).await.0, S::FORBIDDEN); assert_eq!(l.bob.req(M::POST, &at, json!({})).await.0, S::FORBIDDEN); assert_eq!(l.ann.req(M::POST, &at, json!({})).await.0, S::CONFLICT, "not oneself");
    for b in [json!({"to": l.ann.user}), json!({"to": uuid::Uuid::new_v4()}), json!({"hand_over": [l.link_id]}), json!({"to": l.bob.user, "work": ["passwords"]})] { assert!(t.req(M::POST, &at, b.clone()).await.0.is_client_error(), "{b}"); }
    assert_eq!(l.ann.req(M::POST, &format!("/org/members/{}/leave", t.user), json!({})).await.0, S::FORBIDDEN, "an admin can't end an owner");
    assert_eq!(code(&t, "/auth/me", &[("cookie", &l.ann.cookie)]).await, S::OK, "a refusal changes nothing");
    // The client still needs the link: Bob takes it, along with the automation and the project.
    let mut take: Vec<Value> = of("automations")["things"].as_array().unwrap().iter().map(|x| x["id"].clone()).collect(); take.push(json!(l.link_id));
    let r = t.post(&at, json!({"to": l.bob.user, "hand_over": take})).await; assert_eq!((&r["work"]["total"], &r["work_error"], &r["refused"], &r["removed"]), (&json!(1), &Value::Null, &json!([]), &json!(false)), "{r}");
    l.all_dead(&t).await; assert_eq!(opens(&t, &l.link).await, S::OK); assert_eq!(one(&t, "select created_by from share_links").await["created_by"], l.bob.user.as_str());
    assert_eq!(one(&t, "select run_as from automations").await["run_as"], l.bob.user.as_str()); assert_eq!(one(&t, &format!("select active from webhooks where id = '{}'", l.hook)).await["active"], false);
    let log = t.get("/org/audit-log?object_type=member&action=updated").await; let e = &log["data"][0]["data"]; assert_eq!((&e["leaves"], &e["ended"]["tokens"], &e["ended"]["agents"], &e["handed_on"]["links"]), (&json!(true), &json!(1), &json!(1), &json!(1)), "{log}");
    // Coming back brings the account, not the old keys.
    t.patch(&format!("/org/members/{}", l.ann.user), json!({"active": true})).await; let (s, h, _) = raw(&t, M::POST, "/auth/login", &[], json!({"email": "ann@example.com", "password": PASSWORD})).await; assert_eq!(s, S::OK);
    assert_eq!(code(&t, "/auth/me", &[("cookie", &session(&h))]).await, S::OK); for k in [&l.token, &l.agent] { assert_eq!(code(&t, "/auth/me", &[("authorization", &format!("Bearer {k}"))]).await, S::UNAUTHORIZED); }
    // And out again, this time for good.
    let r = t.post(&at, json!({"remove": true})).await; assert_eq!(r["removed"], true, "{r}"); assert!(!t.get("/org/members").await.to_string().contains("ann@example.com")); assert_eq!(code(&t, "/auth/me", &[("cookie", &session(&h))]).await, S::UNAUTHORIZED);
}

#[tokio::test]
async fn the_older_ways_end_just_as_much() {
    for remove in [false, true] {
        let t = boot().await; let l = ann_with_everything(&t).await; let at = format!("/org/members/{}", l.ann.user);
        if remove { t.del(&at).await; } else { t.patch(&at, json!({"active": false})).await; }
        l.all_dead(&t).await; assert_eq!(opens(&t, &l.link).await, S::NOT_FOUND); assert_eq!(one(&t, &format!("select active from webhooks where id = '{}'", l.hook)).await["active"], false);
        let _ = l.b.id;
    }
}

#[tokio::test]
async fn a_colleague_only_gets_what_they_may_have() {
    let t = boot().await; let l = ann_with_everything(&t).await; let eve = join(&t, "eve@example.com", "viewer").await;
    let r = t.post(&format!("/org/members/{}/leave", l.ann.user), json!({"to": eve.user, "hand_over": [l.link_id, l.hook], "work": []})).await;
    assert_eq!(r["refused"].as_array().unwrap().len(), 2, "{r}"); assert_eq!(opens(&t, &l.link).await, S::NOT_FOUND, "nobody may have it, so it ends"); l.all_dead(&t).await;
    // The last owner stays.
    let v = t.get(&format!("/org/members/{}/leave", t.user)).await; assert_eq!(v["last_owner"], true);
}

/// Calls that fail are being finished, one of them switches the webhook off, and its owner is let go in that moment.
#[tokio::test]
async fn leaving_never_gets_caught_in_calls_that_are_going_out() {
    let t = boot().await; let bob = join(&t, "bob@example.com", "admin").await;
    for n in 0..12 {
        let who = join(&t, &format!("ann{n}@example.com"), "admin").await; let hook = who.post("/webhooks", json!({"url": "http://127.0.0.1:9/x", "events": ["*"]})).await["id"].as_str().unwrap().to_string();
        sql(&t, &format!("update webhooks set failures = 1000000 where id = '{hook}'")).await;
        sql(&t, &format!("insert into webhook_deliveries (org_id, webhook_id, payload) select '{}', '{hook}', '{{}}' from generate_series(1, 40)", t.org)).await;
        let at = format!("/org/members/{}/leave", who.user);
        let (sent, left) = tokio::join!(keystead_server::automation::webhooks::run_due(&t.app), async { tokio::time::sleep(std::time::Duration::from_millis(n * 5)).await; t.req(M::POST, &at, json!({"to": bob.user})).await });
        sent.unwrap(); assert_eq!(left.0, S::OK, "{}", left.1);
    }
}
