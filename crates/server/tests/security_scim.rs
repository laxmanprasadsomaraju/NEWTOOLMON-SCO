//! Provisioning by an organisation's directory.
mod common; mod idp; mod kit;
use axum::http::{Method as M, StatusCode as S};
use common::T;
use idp::{Dns, boot, own};
use kit::{join, one, raw};
use serde_json::{Value, json};

struct Dir<'a> { t: &'a T, token: String }
impl Dir<'_> {
    async fn call(&self, m: M, p: &str, b: Value) -> (S, Value) { let (s, h, v) = raw(self.t, m, &format!("/scim/v2{p}"), &[("authorization", &format!("Bearer {}", self.token)), ("content-type", "application/scim+json")], b).await; if s != S::NO_CONTENT { assert_eq!(h["content-type"], "application/scim+json"); } (s, v) }
    async fn ok(&self, m: M, p: &str, b: Value) -> Value { let (s, v) = self.call(m.clone(), p, b).await; assert!(s.is_success(), "{m} {p} {s} {v}"); v }
    async fn add(&self, mail: &str) -> String { self.ok(M::POST, "/Users", json!({"schemas": ["urn:ietf:params:scim:schemas:core:2.0:User"], "userName": mail, "name": {"givenName": "Ada", "familyName": "Lovelace"}, "externalId": "x1", "active": true})).await["id"].as_str().unwrap().into() }
}
async fn directory(t: &T, d: &Dns) -> Dir<'static> { own(t, d, "corp.example").await; let token = t.post("/org/scim", json!({})).await["token"].as_str().unwrap().to_string(); Dir { t: Box::leak(Box::new(t.fork())), token } }
fn set(path: &str, value: Value) -> Value { json!({"schemas": ["urn:ietf:params:scim:api:messages:2.0:PatchOp"], "Operations": [{"op": "Replace", "path": path, "value": value}]}) }

#[tokio::test]
async fn the_token_opens_only_this_door() {
    let (t, d) = boot().await; let s = directory(&t, &d).await;
    assert!(!t.get("/org/scim").await.to_string().contains(&s.token)); assert_eq!(one(&t, &format!("select count(*)::int as n from org_security where to_jsonb(org_security)::text like '%{}%'", &s.token[15..])).await["n"], 0, "only a hash is kept");
    for (h, v) in [("authorization", "Bearer nope"), ("x", "y")] { let (c, _, b) = raw(&t, M::GET, "/scim/v2/Users", &[(h, v)], Value::Null).await; assert_eq!((c, b["status"].as_str()), (S::UNAUTHORIZED, Some("401"))); }
    assert_eq!(raw(&t, M::GET, "/scim/v2/Users", &[("cookie", &t.cookie)], Value::Null).await.0, S::UNAUTHORIZED); assert_eq!(raw(&t, M::GET, "/org/members", &[("authorization", &format!("Bearer {}", s.token))], Value::Null).await.0, S::UNAUTHORIZED);
    let a = join(&t, "adm@home.example", "admin").await; assert_eq!(a.req(M::POST, "/org/scim", json!({})).await.0, S::FORBIDDEN);
    // A new token, with the old one kept for an hour; then switched off altogether.
    let new = t.post("/org/scim", json!({"keep_old_hours": 1})).await["token"].as_str().unwrap().to_string(); s.ok(M::GET, "/Users", Value::Null).await; let n = Dir { t: s.t, token: new }; n.ok(M::GET, "/Users", Value::Null).await;
    t.post("/org/scim", json!({})).await; assert_eq!(n.call(M::GET, "/Users", Value::Null).await.0, S::UNAUTHORIZED); t.del("/org/scim").await;
    let c = Dir { t: s.t, token: t.post("/org/scim", json!({})).await["token"].as_str().unwrap().into() }; for p in ["/ServiceProviderConfig", "/ResourceTypes", "/Schemas"] { assert!(c.ok(M::GET, p, Value::Null).await["schemas"].is_array()); }
}

#[tokio::test]
async fn people_come_change_and_go() {
    let (t, d) = boot().await; let s = directory(&t, &d).await; let id = s.add("Ada@corp.example").await; let path = format!("/Users/{id}");
    let u = s.ok(M::GET, &path, Value::Null).await; assert_eq!((u["userName"].as_str(), u["displayName"].as_str(), u["active"].as_bool(), u["externalId"].as_str()), (Some("ada@corp.example"), Some("Ada Lovelace"), Some(true), Some("x1")));
    let (c, v) = s.call(M::POST, "/Users", json!({"userName": "ADA@corp.example"})).await; assert_eq!((c, v["scimType"].as_str()), (S::CONFLICT, Some("uniqueness")));
    let find = async |f: &str| s.ok(M::GET, &format!("/Users?filter={}", url::form_urlencoded::byte_serialize(f.as_bytes()).collect::<String>()), Value::Null).await["totalResults"].as_i64().unwrap();
    assert_eq!((find("userName eq \"ADA@CORP.example\"").await, find("externalId eq \"x1\"").await, find("externalId eq \"X1\"").await, find("userName eq \"x' or 1=1 --\"").await), (1, 1, 0, 0));
    assert_eq!(s.call(M::GET, "/Users?filter=password%20eq%20%22x%22", Value::Null).await.0, S::BAD_REQUEST);
    let p = s.ok(M::GET, "/Users?count=1&startIndex=2", Value::Null).await; assert_eq!((p["totalResults"].as_i64(), p["itemsPerPage"].as_i64(), p["startIndex"].as_i64()), (Some(2), Some(1), Some(2)));
    s.ok(M::PATCH, &path, set("name.familyName", json!("King"))).await; assert_eq!(s.ok(M::GET, &path, Value::Null).await["displayName"], "Ada King"); s.ok(M::PATCH, &path, set("userName", json!("ada.king@corp.example"))).await;
    // Outside the organisation's own domains there is nothing to say.
    assert_eq!(s.call(M::PATCH, &path, set("userName", json!("ada@bank.example"))).await.0, S::BAD_REQUEST); assert_eq!(s.call(M::POST, "/Users", json!({"userName": "x@bank.example"})).await.0, S::BAD_REQUEST);
    // Switching off ends everything at once. One directory says it with a word, another with an object.
    let bob = join(&t, "bob@corp.example", "member").await; let tok = bob.post("/auth/tokens", json!({"name": "x"})).await["token"].as_str().unwrap().to_string(); let bobs = format!("/Users/{}", bob.user);
    s.ok(M::PATCH, &bobs, set("active", json!("False"))).await; assert_eq!(bob.req(M::GET, "/auth/me", Value::Null).await.0, S::UNAUTHORIZED); let auth = format!("Bearer {tok}");
    s.ok(M::PATCH, &bobs, json!({"Operations": [{"op": "replace", "value": {"active": true}}]})).await; assert_eq!(raw(&t, M::GET, "/auth/me", &[("authorization", &auth)], Value::Null).await.0, S::UNAUTHORIZED, "coming back doesn't bring old tokens back");
    s.ok(M::DELETE, &bobs, Value::Null).await; assert_eq!(s.call(M::GET, &bobs, Value::Null).await.0, S::NOT_FOUND); assert_eq!(s.ok(M::POST, "/Users", json!({"userName": "bob@corp.example"})).await["id"], json!(bob.user), "the same person comes back");
    let u = s.ok(M::PUT, &path, json!({"userName": "ada@corp.example", "displayName": "Ada L", "active": false})).await; assert_eq!((u["active"].as_bool(), u["externalId"].is_null()), (Some(false), true));
    let log = t.get("/org/audit-log?object_type=member").await; assert!(log["data"].as_array().unwrap().iter().any(|e| e["source"] == "scim" && e["action"] == "updated"), "{log}");
}

#[tokio::test]
async fn the_last_owner_stays_and_other_organisations_are_out_of_reach() {
    let (t, d) = boot().await; let s = directory(&t, &d).await; let me = format!("/Users/{}", t.user);
    for (m, b) in [(M::PATCH, set("active", json!(false))), (M::DELETE, Value::Null)] { assert_eq!(s.call(m, &me, b).await.0, S::CONFLICT); } t.get("/auth/me").await;
    let mut o = T { cookie: String::new(), ..t.fork() }; o.signup("zoe@corp.example", "Other").await;
    assert_eq!(s.call(M::GET, &format!("/Users/{}", o.user), Value::Null).await.0, S::NOT_FOUND); assert_eq!(s.call(M::DELETE, &format!("/Users/{}", o.user), Value::Null).await.0, S::NOT_FOUND);
    // Zoe registered on her own and never showed the address is hers.
    assert_eq!(s.call(M::POST, "/Users", json!({"userName": "zoe@corp.example"})).await.0, S::CONFLICT);
    kit::sql(&t, &format!("update users set email_verified_at = now() where id = '{}'", o.user)).await; s.ok(M::POST, "/Users", json!({"userName": "zoe@corp.example", "displayName": "Renamed"})).await;
    // Her account is hers: the directory can't rename or readdress it, only decide about its place here.
    let z = format!("/Users/{}", o.user); s.ok(M::PATCH, &z, set("displayName", json!("Renamed"))).await; assert_eq!(o.get("/auth/me").await["user"]["name"], "Owner"); assert_eq!(s.call(M::PATCH, &z, set("userName", json!("z@corp.example"))).await.0, S::CONFLICT);
    s.ok(M::DELETE, &z, Value::Null).await; o.get("/auth/me").await;
    let g = join(&t, "guest@corp.example", "guest").await; assert_eq!(s.call(M::GET, &format!("/Users/{}", g.user), Value::Null).await.0, S::NOT_FOUND); assert_eq!(s.call(M::POST, "/Users", json!({"userName": "guest@corp.example"})).await.0, S::CONFLICT);
}

#[tokio::test]
async fn groups_carry_teams_and_bundles() {
    let (t, d) = boot().await; let s = directory(&t, &d).await; let (a, b) = (s.add("ada@corp.example").await, s.ok(M::POST, "/Users", json!({"userName": "bob@corp.example"})).await["id"].as_str().unwrap().to_string());
    let team = t.post("/r/teams", json!({"name": "Design"})).await["id"].clone(); let inside = async || t.get("/org/members").await.as_array().unwrap().iter().filter(|m| m["team_ids"].as_array().unwrap().contains(&team)).count();
    let g = s.ok(M::POST, "/Groups", json!({"displayName": "Designers", "members": [{"value": a}]})).await["id"].as_str().unwrap().to_string(); let path = format!("/Groups/{g}");
    assert_eq!(s.call(M::POST, "/Groups", json!({"displayName": "designers"})).await.0, S::CONFLICT);
    t.patch(&format!("/org/directory-groups/{g}"), json!({"team_id": team})).await; assert_eq!(inside().await, 1);
    s.ok(M::PATCH, &path, json!({"Operations": [{"op": "Add", "path": "members", "value": [{"value": b}]}]})).await; assert_eq!(inside().await, 2);
    // Two groups give the same team: leaving one keeps it.
    let h = s.ok(M::POST, "/Groups", json!({"displayName": "Leads", "members": [{"value": a}]})).await["id"].as_str().unwrap().to_string(); t.patch(&format!("/org/directory-groups/{h}"), json!({"team_id": team})).await;
    s.ok(M::PATCH, &path, json!({"Operations": [{"op": "remove", "path": format!("members[value eq \"{a}\"]")}]})).await; assert_eq!(inside().await, 2);
    s.ok(M::PUT, &path, json!({"displayName": "Artists", "members": []})).await; assert_eq!(inside().await, 1); s.ok(M::DELETE, &format!("/Groups/{h}"), Value::Null).await; assert_eq!(inside().await, 0);
    assert_eq!(s.call(M::PATCH, &path, json!({"Operations": [{"op": "add", "path": "members", "value": [{"value": uuid::Uuid::new_v4()}]}]})).await.0, S::BAD_REQUEST);
    assert_eq!(s.ok(M::GET, "/Groups?filter=displayName%20eq%20%22artists%22&excludedAttributes=members", Value::Null).await["Resources"][0]["members"], Value::Null);
    assert_eq!(t.req(M::DELETE, &format!("/org/directory-groups/{g}"), Value::Null).await.0, S::BAD_REQUEST);
}
