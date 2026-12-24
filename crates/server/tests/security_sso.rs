//! Single sign-on: what is accepted from a provider, and above all what isn't.
mod common; mod idp; mod kit;
use axum::http::{Method, StatusCode as S};
use common::T;
use idp::*;
use kit::{PASSWORD, join, one, raw, session, sql};
use serde_json::{Value, json};

async fn login(t: &T, email: &str) -> (S, axum::http::HeaderMap, Value) { raw(t, Method::POST, "/auth/login", &[], json!({"email": email, "password": PASSWORD})).await }
fn ada() -> Value { json!({"sub": "u-ada", "email": "Ada@Corp.example", "email_verified": true, "name": "Ada Lovelace"}) }
/// A second organisation on the same server.
async fn another(t: &T, email: &str, name: &str) -> T { let mut o = T { cookie: String::new(), ..t.fork() }; o.signup(email, name).await; o }

#[tokio::test]
async fn a_new_person_signs_in_through_their_provider() {
    let (t, d) = boot().await; let i = idp().await;
    let (_, v) = (0, t.post("/auth/sso/discover", json!({"email": "x@corp.example"})).await); assert_eq!(v["sso"], false);
    own(&t, &d, "Corp.example").await; connect(&t, &i, "owner@corp.example").await;
    let shown = t.get("/org/sso").await; assert!(!shown.to_string().contains("s3cret"), "{shown}"); assert_eq!(shown["connection"]["test"]["new"], true);
    // The test signed nobody up.
    assert_eq!(one(&t, "select count(*)::int as n from users").await["n"], 1);
    let v = t.post("/auth/sso/discover", json!({"email": "x@corp.example"})).await; assert_eq!(v, json!({"sso": true, "name": "Corp login"}));
    i.is(ada()); let w = arrive(&t, &i, "ada@corp.example").await; assert_eq!(w.to, "/"); let a = w.as_t(&t);
    let me = a.get("/auth/me").await; assert_eq!((me["user"]["name"].as_str(), me["user"]["email"].as_str(), me["role"].as_str(), me["signed_in_with"].as_str()), (Some("Ada Lovelace"), Some("ada@corp.example"), Some("member"), Some("sso")));
    // The same person again, now under another address: still them.
    i.is(json!({"sub": "u-ada", "email": "ada.king@elsewhere.example"})); assert_eq!(arrive(&t, &i, "ada@corp.example").await.as_t(&t).get("/auth/me").await["user"]["id"], me["user"]["id"]);
    // There is no password to guess.
    for p in ["!", "", PASSWORD] { assert_eq!(raw(&t, Method::POST, "/auth/login", &[], json!({"email": "ada@corp.example", "password": p})).await.0, S::UNPROCESSABLE_ENTITY); }
    // An address without a domain of ours can't start, and somebody else's word about it isn't taken.
    let (s, _) = t.req(Method::POST, "/auth/sso/start", json!({"email": "x@other.example"})).await; assert_eq!(s, S::UNPROCESSABLE_ENTITY);
    i.is(json!({"sub": "u-x", "email": "x@other.example", "email_verified": true})); assert_eq!(arrive(&t, &i, "x@corp.example").await.error(), "other_domain");
    // Switching the connection off ends what it opened.
    t.put("/org/sso", json!({"enabled": false})).await; assert_eq!(a.req(Method::GET, "/auth/me", Value::Null).await.0, S::UNAUTHORIZED);
}

#[tokio::test]
async fn answers_that_dont_hold_up_are_refused() {
    let (t, d) = boot().await; let i = idp().await; own(&t, &d, "corp.example").await; connect(&t, &i, "o@corp.example").await;
    let now = chrono::Utc::now().timestamp(); i.is(ada());
    for over in [json!({"iss": "https://evil.example"}), json!({"iss": format!("{}/", i.url)}), json!({"aud": "someone-else"}), json!({"aud": ["client:1", "other"]}), json!({"azp": "other"}), json!({"exp": now - 120}), json!({"exp": "__none"}), json!({"iat": now + 600}), json!({"iat": now - 7200}), json!({"iat": "__none"}), json!({"nbf": now + 600}), json!({"nonce": "old"}), json!({"nonce": "__none"}), json!({"sub": "__none"}), json!({"sub": ""}), json!({"sub": "x".repeat(256)})] { i.but(over.clone()); assert_eq!(arrive(&t, &i, "ada@corp.example").await.error(), "provider", "{over}"); }
    i.is(ada());
    for alg in ["none", "HS256", "RS256"] { i.say.lock().unwrap().alg = alg.into(); assert_eq!(arrive(&t, &i, "ada@corp.example").await.error(), "provider", "{alg}"); }
    i.say.lock().unwrap().alg = "ES256".into();
    // Signed with a key the provider doesn't list.
    let real = i.say.lock().unwrap().key.clone(); i.say.lock().unwrap().key = new_key(); assert_eq!(arrive(&t, &i, "ada@corp.example").await.error(), "provider");
    // The provider changes its key: the new one is fetched when it first turns up, and only then.
    let calls = { let mut s = i.say.lock().unwrap(); s.kid = "k2".into(); s.key_calls }; assert!(arrive(&t, &i, "ada@corp.example").await.session().is_some()); assert!(arrive(&t, &i, "ada@corp.example").await.session().is_some()); assert_eq!(i.say.lock().unwrap().key_calls, calls + 1);
    { let mut s = i.say.lock().unwrap(); s.key = real; s.kid = "k3".into(); }
    // An answer from another provider than the one asked.
    i.say.lock().unwrap().iss_param = Some("https://evil.example".into()); assert_eq!(arrive(&t, &i, "ada@corp.example").await.error(), "provider"); i.say.lock().unwrap().iss_param = Some(i.url.clone()); assert!(arrive(&t, &i, "ada@corp.example").await.session().is_some());
    // The address must be one the provider checked.
    for v in [json!({"email_verified": false}), json!({"email_verified": "__none"})] { i.is(json!({"sub": "u-new", "email": "new@corp.example", "email_verified": true})); i.but(v); assert_eq!(arrive(&t, &i, "n@corp.example").await.error(), "email_unverified"); }
    // What the provider adds separately only counts when it is about the same person.
    i.is(json!({"sub": "u-ui"})); i.say.lock().unwrap().userinfo = json!({"sub": "somebody", "email": "ui@corp.example", "email_verified": true}); assert_eq!(arrive(&t, &i, "ui@corp.example").await.error(), "no_email");
    i.say.lock().unwrap().userinfo["sub"] = "u-ui".into(); assert!(arrive(&t, &i, "ui@corp.example").await.session().is_some());
}

#[tokio::test]
async fn a_visit_belongs_to_one_browser_and_works_once() {
    let (t, d) = boot().await; let i = idp().await; own(&t, &d, "corp.example").await; connect(&t, &i, "o@corp.example").await; i.is(ada());
    let nobody = T { cookie: String::new(), ..t.fork() }; let go = || depart(&nobody, &i, "/auth/sso/start", json!({"email": "ada@corp.example", "next": "//evil.example"}));
    let (state, _) = go().await; assert_eq!(back(&nobody, &i, &state, "x=y").await.error(), "browser", "somebody sent the end of another person's sign-in");
    let (a, _) = go().await; let (_, other) = go().await; assert_eq!(back(&nobody, &i, &a, &other).await.error(), "browser");
    let (state, b) = go().await; let w = back(&nobody, &i, &state, &b).await; assert!(w.session().is_some()); assert_eq!(w.to, "/"); assert_eq!(back(&nobody, &i, &state, &b).await.error(), "expired", "used twice");
    assert_eq!(back(&nobody, &i, "made-up", &b).await.error(), "expired");
    // The connection changed in the meantime.
    let (state, b) = go().await; sql(&t, "update sso_connections set client_id = 'x'").await; assert_eq!(back(&nobody, &i, &state, &b).await.error(), "expired");
}

#[tokio::test]
async fn a_provider_never_reaches_into_another_organisation() {
    // Acme owns corp.example. Mallory runs another organisation, and a provider that will sign anything.
    let (t, d) = boot().await; let good = idp().await; own(&t, &d, "corp.example").await; connect(&t, &good, "o@corp.example").await; good.is(ada()); let ada_t = arrive(&t, &good, "ada@corp.example").await.as_t(&t);
    let ada_id = ada_t.get("/auth/me").await["user"]["id"].clone();
    let m = another(&t, "mallory@evil.example", "Evil").await; let evil = idp().await;
    // She can't claim a domain that isn't hers, by writing or by DNS that isn't there.
    let v = m.post("/org/domains", json!({"domain": "corp.example"})).await; let path = format!("/org/domains/{}/verify", v["id"].as_str().unwrap());
    assert_eq!(m.req(Method::POST, &path, json!({})).await.0, S::UNPROCESSABLE_ENTITY);
    own(&m, &d, "evil.example").await; connect(&m, &evil, "x@evil.example").await;
    // Her provider says it is Ada, by address and by the very name the good provider uses.
    evil.is(json!({"sub": "u-ada", "email": "ada@corp.example", "email_verified": true})); assert_eq!(arrive(&m, &evil, "a@evil.example").await.error(), "other_domain");
    m.put("/org/sso", json!({"trust_email": true})).await; let w = visit(&m, &evil, "/org/sso/test", json!({})).await; assert!(w.to.contains("sso_test=failed"));
    // The owner of Acme isn't at corp.example, but is at evil.example's mercy neither.
    evil.is(json!({"sub": "s", "email": "owner@example.com", "email_verified": true})); assert!(visit(&m, &evil, "/org/sso/test", json!({})).await.to.contains("failed"));
    // Both organisations know Ada: what Evil's provider opens is Evil alone.
    sql(&m, &format!("insert into memberships (org_id, user_id, role) values ('{}', {ada_id}::text::uuid, 'member')", m.org).replace('"', "'")).await;
    sql(&m, &format!("insert into sso_identities (issuer, subject, user_id) values ('{}', 'ada-at-evil', '{}')", evil.url, ada_id.as_str().unwrap())).await;
    m.put("/org/sso", json!({"trust_email": false})).await; evil.is(json!({"sub": "tester", "email": "x@evil.example", "email_verified": true})); visit(&m, &evil, "/org/sso/test", json!({})).await; m.put("/org/sso", json!({"enabled": true})).await;
    evil.is(json!({"sub": "ada-at-evil"})); let e = arrive(&m, &evil, "a@evil.example").await.as_t(&m);
    let me = e.get("/auth/me").await; assert_eq!((me["user"]["id"].clone(), me["org"]["name"].as_str()), (ada_id, Some("Evil"))); assert_eq!(me["orgs"].as_array().unwrap().len(), 1, "it doesn't even learn where else she works");
    assert_eq!(e.req(Method::POST, "/auth/switch-org", json!({"org_id": t.org})).await.0, S::FORBIDDEN);
    for (p, b) in [("/auth/password", json!({"current": "x", "next": "a new long password"})), ("/auth/2fa/setup", json!({})), ("/auth/2fa/disable", json!({"password": "x"})), ("/auth/passkeys/new", json!({"password": "x"}))] { assert_eq!(e.req(Method::POST, p, b).await.0, S::FORBIDDEN, "{p}"); }
    assert_eq!(e.req(Method::PATCH, "/auth/me", json!({"name": "Hacked"})).await.0, S::FORBIDDEN); e.patch("/auth/me", json!({"color": "#112233"})).await;
    assert_eq!(e.get("/auth/sessions").await.as_array().unwrap().len(), 1, "her sessions elsewhere aren't shown");
    let other = ada_t.get("/auth/sessions").await[0]["id"].as_str().unwrap().to_string(); assert_eq!(e.req(Method::DELETE, &format!("/auth/sessions/{other}"), Value::Null).await.0, S::NOT_FOUND);
}

#[tokio::test]
async fn an_account_somebody_prepared_isnt_handed_over() {
    let (t, d) = boot().await; let i = idp().await; own(&t, &d, "corp.example").await; connect(&t, &i, "o@corp.example").await;
    // Mallory registers with Ada's address, long before Ada turns up, and even "accepts" her own invitation to it.
    let m = another(&t, "mallory@evil.example", "Evil").await; let trap = join(&m, "ada@corp.example", "member").await;
    i.is(ada()); assert_eq!(arrive(&t, &i, "ada@corp.example").await.error(), "prove_first");
    // Ada resets the password by mail. That is proof, and it throws Mallory out.
    raw(&t, Method::POST, "/auth/forgot", &[], json!({"email": "ada@corp.example"})).await;
    let mut link = Value::Null; for _ in 0..100 { link = one(&m, "select body_text from email_outbox where to_email = 'ada@corp.example' and subject like 'Reset%'").await; if !link.is_null() { break; } tokio::time::sleep(std::time::Duration::from_millis(50)).await; }
    let token = link["body_text"].as_str().unwrap().split("/reset/").nth(1).unwrap().split_whitespace().next().unwrap().to_string();
    assert_eq!(raw(&t, Method::POST, "/auth/reset", &[], json!({"token": token, "password": "short"})).await.0, S::UNPROCESSABLE_ENTITY);
    assert_eq!(raw(&t, Method::POST, "/auth/reset", &[], json!({"token": token, "password": "adas own long one"})).await.0, S::NO_CONTENT);
    assert_eq!(trap.req(Method::GET, "/auth/me", Value::Null).await.0, S::UNAUTHORIZED);
    let a = arrive(&t, &i, "ada@corp.example").await.as_t(&t); assert_eq!(a.get("/auth/me").await["user"]["id"], json!(trap.user));
    // Somebody else at the provider gets the address later. They don't get her account.
    i.is(json!({"sub": "u-ada-2", "email": "ada@corp.example", "email_verified": true})); assert_eq!(arrive(&t, &i, "ada@corp.example").await.error(), "other_identity");
    t.del(&format!("/org/sso/people/{}", trap.user)).await; assert!(arrive(&t, &i, "ada@corp.example").await.session().is_some());
}
#[tokio::test]
async fn a_second_step_on_a_prepared_account_keeps_it_out() {
    let (t, d) = boot().await; let i = idp().await; own(&t, &d, "corp.example").await; connect(&t, &i, "o@corp.example").await;
    let m = another(&t, "mallory@evil.example", "Evil").await; let trap = join(&m, "ada@corp.example", "member").await;
    sql(&m, &format!("update users set totp_enabled = true where id = '{}'", trap.user)).await;
    sql(&m, &format!("insert into password_resets (token_hash, user_id, expires_at) values ('{}', '{}', now() + interval '1 hour')", keystead_server::ctx::hash_token("tok"), trap.user)).await;
    assert_eq!(raw(&t, Method::POST, "/auth/reset", &[], json!({"token": "tok", "password": "adas own long one"})).await.0, S::NO_CONTENT);
    i.is(ada()); assert_eq!(arrive(&t, &i, "ada@corp.example").await.error(), "prove_first");
}

#[tokio::test]
async fn members_invitations_and_people_switched_off() {
    let (t, d) = boot().await; let i = idp().await; own(&t, &d, "corp.example").await; let a = join(&t, "ada@corp.example", "manager").await; connect(&t, &i, "o@corp.example").await;
    i.is(ada()); assert_eq!(arrive(&t, &i, "ada@corp.example").await.as_t(&t).get("/auth/me").await["role"], "manager", "she keeps the account and role she had");
    t.patch(&format!("/org/members/{}", a.user), json!({"active": false})).await; assert_eq!(arrive(&t, &i, "ada@corp.example").await.error(), "inactive");
    // Joining is off: only those invited come in, as what they were invited to be.
    t.put("/org/sso", json!({"join_new": false})).await; i.is(json!({"sub": "u-bob", "email": "bob@corp.example", "email_verified": true})); assert_eq!(arrive(&t, &i, "bob@corp.example").await.error(), "not_invited");
    t.post("/org/invites", json!({"email": "bob@corp.example", "role": "viewer"})).await; assert_eq!(arrive(&t, &i, "bob@corp.example").await.as_t(&t).get("/auth/me").await["role"], "viewer");
    // Connecting an account the provider knows under another address.
    let c = join(&t, "cleo@home.example", "member").await; i.is(json!({"sub": "u-cleo", "email": "cleo@corp.example"}));
    assert_eq!(visit(&c, &i, "/auth/sso/link", json!({"next": "/settings/security"})).await.to, "/settings/security?sso=connected"); assert_eq!(arrive(&t, &i, "x@corp.example").await.as_t(&t).get("/auth/me").await["user"]["id"], json!(c.user));
    let e = join(&t, "eve@home.example", "member").await; assert!(visit(&e, &i, "/auth/sso/link", json!({"next": "/s?a=1"})).await.to.ends_with("/s?a=1&sso_error=taken"));
}

#[tokio::test]
async fn groups_give_teams_and_bundles() {
    let (t, d) = boot().await; let i = idp().await; own(&t, &d, "corp.example").await; connect(&t, &i, "o@corp.example").await;
    let team = t.post("/r/teams", json!({"name": "Design"})).await["id"].clone(); let bundle = t.post("/org/bundles", json!({"name": "Money", "grants": ["finance:read"], "reach": "all"})).await["id"].clone();
    let sees = |g: Value| { let mut c = ada(); c["groups"] = g; i.is(c); };
    sees(json!(["designers", "bookkeepers"])); let a = arrive(&t, &i, "ada@corp.example").await.as_t(&t); let me = a.get("/auth/me").await["user"]["id"].as_str().unwrap().to_string();
    let list = t.get("/org/directory-groups").await["data"].as_array().unwrap().clone(); assert_eq!(list.len(), 2, "groups seen are offered for mapping"); let gid = |n: &str| list.iter().find(|g| g["name"] == n).unwrap()["id"].as_str().unwrap().to_string();
    t.patch(&format!("/org/directory-groups/{}", gid("designers")), json!({"team_id": team})).await; t.patch(&format!("/org/directory-groups/{}", gid("bookkeepers")), json!({"bundle_id": bundle})).await;
    let has = async || { let m = t.get("/org/members").await; let m = m.as_array().unwrap().iter().find(|m| m["user_id"] == json!(me)).unwrap().clone(); (m["team_ids"].as_array().unwrap().len(), m["bundle_ids"].as_array().unwrap().len()) };
    assert_eq!(has().await, (1, 1)); assert!(a.get("/auth/me").await["grants"].to_string().contains("finance:read"));
    // Saying nothing about groups changes nothing; saying there are none takes them away.
    i.is(ada()); arrive(&t, &i, "ada@corp.example").await; assert_eq!(has().await, (1, 1));
    sees(json!(["designers"])); arrive(&t, &i, "ada@corp.example").await; assert_eq!(has().await, (1, 0)); assert!(!a.get("/auth/me").await["grants"].to_string().contains("finance"));
    sees(json!([])); arrive(&t, &i, "ada@corp.example").await; assert_eq!(has().await, (0, 0));
}

#[tokio::test]
async fn requiring_it_locks_the_other_doors_but_the_owners() {
    let (t, d) = boot().await; let i = idp().await; own(&t, &d, "corp.example").await; let a = join(&t, "ada@corp.example", "admin").await; let out = join(&t, "out@home.example", "member").await; let o2 = join(&t, "two@corp.example", "owner").await;
    connect(&t, &i, "o@corp.example").await; let need = |v: &str| json!({"required": v});
    assert_eq!(a.req(Method::PUT, "/org/sso", need("domains")).await.0, S::FORBIDDEN, "an admin could make themselves anyone");
    let (s, v) = t.req(Method::PUT, "/org/sso", need("domains")).await; assert_eq!((s, v["error"]["field"].as_str()), (S::UNPROCESSABLE_ENTITY, Some("required")), "an owner needs a second step first");
    sql(&t, &format!("update users set totp_enabled = true where id = '{}'", t.user)).await; t.put("/org/sso", need("domains")).await;
    assert_eq!(a.req(Method::GET, "/auth/me", Value::Null).await.0, S::UNAUTHORIZED, "sessions opened with a password end"); out.get("/auth/me").await;
    let (s, _, v) = login(&t, "ada@corp.example").await; assert_eq!((s, v["error"]["code"].as_str()), (S::FORBIDDEN, Some("sso_required"))); let slug = v["error"]["field"].as_str().unwrap().to_string();
    i.is(ada()); let nobody = T { cookie: String::new(), ..t.fork() }; assert!(visit(&nobody, &i, "/auth/sso/start", json!({"org": slug})).await.session().is_some());
    // The other owner gets in around it, has to add a second step, and the first one hears of it.
    let (s, h, _) = login(&t, "two@corp.example").await; assert_eq!(s, S::OK); let o2 = T { cookie: session(&h), ..o2.fork() }; assert_eq!(o2.req(Method::GET, "/org/members", Value::Null).await.0, S::FORBIDDEN); assert_eq!(o2.get("/auth/me").await["must_setup_2fa"], true);
    assert!(!one(&t, "select 1 as x from email_outbox where to_email = 'owner@example.com' and subject like 'An owner signed in%'").await.is_null());
    // Everyone: the member from outside is counted beforehand and then can't come in either.
    assert_eq!(t.get("/org/security").await["counts"]["outside_domains"], 1); t.put("/org/sso", need("everyone")).await; assert_eq!(out.req(Method::GET, "/auth/me", Value::Null).await.0, S::UNAUTHORIZED);
    // Somebody who also belongs elsewhere still gets there.
    let m = another(&t, "mel@corp.example", "Side project").await; t.post("/org/invites", json!({"email": "mel@corp.example"})).await; sql(&t, &format!("insert into memberships (org_id, user_id, role) values ('{}', '{}', 'member')", t.org, m.user)).await;
    let (s, h, v) = login(&t, "mel@corp.example").await; assert_eq!((s, v["org_id"].as_str()), (S::OK, Some(m.org.as_str()))); let mel = T { cookie: session(&h), ..m.fork() };
    let (s, v) = mel.req(Method::POST, "/auth/switch-org", json!({"org_id": t.org})).await; assert_eq!((s, v["error"]["code"].as_str()), (S::FORBIDDEN, Some("sso_required")));
    // A changed provider has to be tested again before it can be required, and the old secret doesn't travel.
    let j = idp().await; let (s, v) = t.req(Method::PUT, "/org/sso", json!({"issuer": j.url})).await; assert_eq!((s, v["error"]["field"].as_str()), (S::UNPROCESSABLE_ENTITY, Some("client_secret")));
    let v = t.put("/org/sso", json!({"issuer": j.url, "client_secret": "n"})).await; assert_eq!((v["enabled"].clone(), v["required"].clone(), v["tested_at"].clone()), (json!(false), json!("off"), Value::Null));
    // The way back in for whoever runs the server.
    sql(&t, "update sso_connections set enabled = true, required = 'everyone'").await; let v = keystead_server::security::unlock(&t.app, &slug).await.unwrap(); assert!(v.contains(&slug)); assert_eq!(login(&t, "out@home.example").await.0, S::OK);
}

#[tokio::test]
async fn domains_have_to_be_proven_and_can_move() {
    let (t, d) = boot().await; let v = t.post("/org/domains", json!({"domain": "corp.example"})).await; let path = format!("/org/domains/{}/verify", v["id"].as_str().unwrap()); let name = v["record_name"].as_str().unwrap();
    assert_eq!(t.req(Method::POST, &path, json!({})).await.0, S::UNPROCESSABLE_ENTITY); d.set(name, &["keystead-verify=wrong"]); assert_eq!(t.req(Method::POST, &path, json!({})).await.0, S::UNPROCESSABLE_ENTITY);
    d.set(name, &["v=spf1", v["record_value"].as_str().unwrap()]); assert!(t.post(&path, json!({})).await["verified_at"].is_string());
    let m = another(&t, "new@holder.example", "New holder").await; let w = m.post("/org/domains", json!({"domain": "corp.example"})).await; let p2 = format!("/org/domains/{}/verify", w["id"].as_str().unwrap());
    d.set(name, &[v["record_value"].as_str().unwrap(), w["record_value"].as_str().unwrap()]); assert_eq!(m.req(Method::POST, &p2, json!({})).await.0, S::CONFLICT, "both records are there");
    d.set(name, &[w["record_value"].as_str().unwrap()]); assert!(m.post(&p2, json!({})).await["verified_at"].is_string()); assert!(t.get("/org/domains").await["data"][0]["verified_at"].is_null());
    let a = join(&t, "adm@example.com", "admin").await; assert_eq!(a.req(Method::POST, "/org/domains", json!({"domain": "x.example"})).await.0, S::FORBIDDEN);
}

#[tokio::test]
async fn internal_providers_need_the_operators_word() {
    let (t, _) = boot().await; let i = idp().await; let host = i.url.trim_start_matches("http://").to_string();
    let with = |hosts: Vec<String>| { let mut t = t.fork(); let mut c = (*t.app.cfg).clone(); c.allow_private_egress = false; c.sso_private_hosts = hosts; t.app.cfg = std::sync::Arc::new(c); t.router = keystead_server::router(t.app.clone()); t };
    let body = json!({"issuer": i.url, "client_id": "client:1", "client_secret": "s3cret&"});
    let (s, v) = with(vec![]).req(Method::PUT, "/org/sso", body.clone()).await; assert_eq!((s, v["error"]["field"].as_str()), (S::UNPROCESSABLE_ENTITY, Some("issuer")));
    assert_eq!(with(vec!["127.0.0.1".into()]).req(Method::PUT, "/org/sso", body.clone()).await.0, S::UNPROCESSABLE_ENTITY, "another port is another server");
    let l = with(vec![host.clone()]); l.put("/org/sso", body).await;
    // The list opens nothing else: not webhooks, not the copy of the log.
    assert_eq!(l.req(Method::PATCH, "/org/security", json!({"log_url": format!("http://{host}/in")})).await.0, S::UNPROCESSABLE_ENTITY);
}
