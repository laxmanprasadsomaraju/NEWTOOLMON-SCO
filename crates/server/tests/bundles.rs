//! Bundles and reach: what someone is given, and that nothing outside it shows through anywhere.
mod common; mod kit;
use axum::http::StatusCode;
use common::{T, boot};
use kit::*;
use serde_json::{Value, json};

fn id(v: &Value) -> &str { v["id"].as_str().unwrap() }
async fn status(t: &T, m: &str, p: &str, b: Value) -> StatusCode { t.req(m.parse().unwrap(), p, b).await.0 }
fn names(v: &Value) -> Vec<String> { let mut n: Vec<String> = v["data"].as_array().unwrap().iter().map(|x| x["name"].as_str().unwrap().to_string()).collect(); n.sort(); n }
struct World { t: T, ann: T, near: Value, far: Value, near_project: Value, far_project: Value, far_invoice: Value, far_board: Board }
/// Two clients, each with a project, a board, an invoice, time and a deal. Ann is a member of the first project only.
async fn world() -> World {
    let t = boot().await; let ann = join(&t, "ann@example.com", "member").await; let mut made = vec![];
    for n in ["Near", "Far"] {
        let c = t.post("/r/companies", json!({"name": n})).await; let b = board(&t, "main").await;
        let p = t.post("/r/projects", json!({"name": format!("{n} project"), "company_id": c["id"], "board_id": b.id, "budget_hours": 10})).await;
        t.post("/r/contacts", json!({"first_name": n, "last_name": "Person", "company_id": c["id"]})).await; t.post("/r/deals", json!({"name": format!("{n} deal"), "company_id": c["id"], "value": 100})).await;
        t.post("/r/time_entries", json!({"project_id": p["id"], "date": "2026-03-01", "minutes": 60})).await;
        let d = t.post("/r/documents", json!({"kind": "invoice", "company_id": c["id"], "project_id": p["id"]})).await; t.put(&format!("/documents/{}/lines", id(&d)), json!([{"name": "Secret work", "quantity": 1, "unit_price": 777}])).await;
        made.push((c, p, d, b));
    }
    let (far, far_project, far_invoice, far_board) = made.pop().unwrap(); let (near, near_project, _, _) = made.pop().unwrap();
    t.post("/r/project_members", json!({"project_id": near_project["id"], "user_id": ann.user})).await;
    World { t, ann, near, far, near_project, far_project, far_invoice, far_board }
}

#[tokio::test]
async fn someone_with_their_own_clients_sees_nothing_else() {
    let w = world().await; let (t, ann) = (&w.t, &w.ann);
    assert_eq!(names(&ann.get("/r/companies").await), ["Far", "Near"], "without a bundle nothing changes");
    let b = t.post("/org/bundles", json!({"name": "Consultant", "reach": "assigned", "grants": ["finance:read", "projects:write"]})).await;
    t.put(&format!("/org/bundles/{}/holders", id(&b)), json!({"user_ids": [ann.user]})).await;
    assert_eq!(names(&ann.get("/r/companies").await), ["Near"]); assert_eq!(names(&ann.get("/r/projects").await), ["Near project"]); assert_eq!(names(&ann.get("/r/deals").await), Vec::<String>::new());
    assert_eq!(ann.get("/r/contacts").await["total"], 1); assert_eq!(ann.get("/r/documents").await["total"], 1); assert_eq!(ann.get("/r/document_lines").await["total"], 1);
    for p in [format!("/r/companies/{}", id(&w.far)), format!("/r/projects/{}", id(&w.far_project)), format!("/r/documents/{}", id(&w.far_invoice)), format!("/documents/{}/full", id(&w.far_invoice)), format!("/boards/{}", w.far_board.id)] {
        assert_eq!(status(ann, "GET", &p, Value::Null).await, StatusCode::NOT_FOUND, "{p}");
    }
    // Writing by id is no way in either, nor is joining the project yourself.
    assert_eq!(status(ann, "PATCH", &format!("/r/projects/{}", id(&w.far_project)), json!({"name": "Mine"})).await, StatusCode::NOT_FOUND);
    assert!(!status(ann, "POST", "/r/project_members", json!({"project_id": w.far_project["id"], "user_id": ann.user})).await.is_success());
    assert_eq!(names(&ann.get("/r/projects").await), ["Near project"]);
    // Everything that adds up, searches or looks back.
    for p in ["/reports/profitability?from=2026-01-01&to=2026-12-31", "/reports/time?from=2026-01-01&to=2026-12-31&group_by=project", "/reports/receivables-aging", "/reports/sales-pipeline", "/search?q=Far", "/search?q=project", "/events", "/boards"] {
        let v = ann.get(p).await.to_string(); assert!(!v.contains("Far") && !v.contains(id(&w.far_project)) && !v.contains(&w.far_board.id.to_string()), "{p}: {v}");
    }
    // Their own work still flows: a project they start is theirs.
    let p = ann.post("/r/projects", json!({"name": "New", "company_id": w.near["id"]})).await; assert_eq!(ann.get(&format!("/r/projects/{}", id(&p))).await["name"], "New");
    // Agreements and rooms follow their client; one that names nobody's client is the team's, and one they are named on is theirs.
    for (n, c) in [("Near terms", &w.near), ("Far terms", &w.far)] { t.post("/r/agreements", json!({"title": n, "visibility": "team", "company_id": c["id"], "project_id": if n == "Near terms" { w.near_project["id"].clone() } else { Value::Null }})).await; t.post("/r/rooms", json!({"name": n, "company_id": c["id"]})).await; }
    t.post("/r/agreements", json!({"title": "House rules", "visibility": "team"})).await; t.post("/r/agreements", json!({"title": "Named", "visibility": "team", "company_id": w.far["id"], "collaborator_ids": [ann.user]})).await;
    let v = ann.get("/r/agreements").await; let mut got: Vec<&str> = v["data"].as_array().unwrap().iter().map(|a| a["title"].as_str().unwrap()).collect(); got.sort(); assert_eq!(got, ["House rules", "Named", "Near terms"]); assert_eq!(ann.get("/r/rooms").await["total"], 0);
    // The rest of the organisation is unaffected.
    assert_eq!(t.get("/r/projects").await["total"], 3);
}

#[tokio::test]
async fn bundles_add_up_and_follow_teams() {
    let w = world().await; let (t, ann) = (&w.t, &w.ann);
    let narrow = t.post("/org/bundles", json!({"name": "Consultant", "reach": "assigned"})).await; let far = t.post("/org/bundles", json!({"name": "Far account", "company_ids": [w.far["id"]], "grants": ["finance:read"]})).await;
    let team = t.post("/r/teams", json!({"name": "Delivery"})).await;
    t.put(&format!("/org/members/{}/bundles", ann.user), json!({"bundle_ids": [narrow["id"]]})).await; assert_eq!(names(&ann.get("/r/companies").await), ["Near"]);
    assert_eq!(status(ann, "GET", "/r/documents", Value::Null).await, StatusCode::FORBIDDEN);
    t.put(&format!("/org/bundles/{}/holders", id(&far)), json!({"user_ids": [], "team_ids": [team["id"]]})).await; assert_eq!(names(&ann.get("/r/companies").await), ["Near"]);
    t.put(&format!("/teams/{}/members", id(&team)), json!({"user_ids": [ann.user]})).await;
    assert_eq!(names(&ann.get("/r/companies").await), ["Far", "Near"]); assert_eq!(names(&ann.get("/r/deals").await), ["Far deal"]); assert_eq!(ann.get("/r/documents").await["total"], 2);
    let e = t.get(&format!("/org/members/{}/access", ann.user)).await; assert_eq!((&e["reach"], &e["sees"]["companies"]["total"], &e["bundles"].as_array().unwrap().len()), (&json!("assigned"), &json!(2), &2), "{e}");
    let fin = e["modules"].as_array().unwrap().iter().find(|m| m["module"] == "finance").unwrap(); assert_eq!((&fin["access"], &fin["from"]), (&json!("read"), &json!(["Far account"])));
    // Leaving the team, or the team going, takes it all back.
    t.put(&format!("/teams/{}/members", id(&team)), json!({"user_ids": []})).await; assert_eq!(names(&ann.get("/r/companies").await), ["Near"]);
    // A colleague's clients come with a team reach.
    let bob = join(t, "bob@example.com", "member").await; t.put(&format!("/teams/{}/members", id(&team)), json!({"user_ids": [ann.user, bob.user]})).await; t.put(&format!("/org/bundles/{}/holders", id(&far)), json!({"user_ids": []})).await;
    let shared = t.post("/org/bundles", json!({"name": "Team lead", "reach": "team"})).await; t.put(&format!("/org/members/{}/bundles", bob.user), json!({"bundle_ids": [shared["id"]]})).await; assert_eq!(names(&bob.get("/r/projects").await), ["Near project"]);
}

#[tokio::test]
async fn only_admins_give_rights() {
    let w = world().await; let (t, ann) = (&w.t, &w.ann); let mgr = join(t, "mia@example.com", "manager").await;
    t.patch(&format!("/org/members/{}", ann.user), json!({"grants": ["admin:write"]})).await;
    let b = t.post("/org/bundles", json!({"name": "Finance", "grants": ["finance:write"]})).await; let team = t.post("/r/teams", json!({"name": "Books"})).await; t.put(&format!("/org/bundles/{}/holders", id(&b)), json!({"user_ids": [], "team_ids": [team["id"]]})).await;
    for who in [ann, &mgr] {
        for (m, p, v) in [("GET", "/org/bundles".to_string(), Value::Null), ("POST", "/org/bundles".into(), json!({"name": "x"})), ("PATCH", format!("/org/bundles/{}", id(&b)), json!({"name": "x"})), ("PUT", format!("/org/bundles/{}/holders", id(&b)), json!({"user_ids": [who.user]})), ("PUT", format!("/org/members/{}/bundles", who.user), json!({"bundle_ids": [b["id"]]})), ("PUT", format!("/teams/{}/members", id(&team)), json!({"user_ids": [who.user]})), ("GET", format!("/org/members/{}/access", t.user), Value::Null)] {
            assert_eq!(status(who, m, &p, v).await, StatusCode::FORBIDDEN, "{m} {p}");
        }
    }
    assert_eq!(ann.get(&format!("/org/members/{}/access", ann.user)).await["role"], "member");
    assert_eq!(status(t, "DELETE", &format!("/org/bundles/{}", id(&b)), Value::Null).await, StatusCode::CONFLICT);
    for bad in [json!({"name": ""}), json!({"name": "finance"}), json!({"name": "x", "grants": ["everything"]}), json!({"name": "x", "reach": "some"}), json!({"name": "x", "company_ids": [t.user]})] { assert!(status(t, "POST", "/org/bundles", bad.clone()).await.is_client_error(), "{bad}"); }
}

#[tokio::test]
async fn bundles_only_people_have_nothing_else() {
    let w = world().await; let t = &w.t; let b = t.post("/org/bundles", json!({"name": "Bookkeeper", "grants": ["finance:write"], "reach": "all"})).await;
    let inv = t.post("/org/invites", json!({"email": "kim@example.com", "role": "custom", "bundle_ids": [b["id"]]})).await; let token = inv["url"].as_str().unwrap().rsplit('/').next().unwrap().to_string();
    let (s, h, v) = raw(t, axum::http::Method::POST, &format!("/auth/invite/{token}"), &[], json!({"name": "Kim", "password": PASSWORD})).await; assert!(s.is_success(), "{v}");
    let kim = T { cookie: session(&h), user: v["user_id"].as_str().unwrap().into(), ..t.fork() };
    assert_eq!(kim.get("/r/documents").await["total"], 2); assert_eq!(status(&kim, "GET", "/r/companies", Value::Null).await, StatusCode::FORBIDDEN);
    assert_eq!(status(&kim, "GET", &format!("/boards/{}", w.far_board.id), Value::Null).await, StatusCode::NOT_FOUND);
    // The organisation's default covers whoever no bundle speaks for, and never its admins.
    t.patch("/org", json!({"default_reach": "assigned"})).await; assert_eq!(names(&w.ann.get("/r/projects").await), ["Near project"]); assert_eq!(kim.get("/r/documents").await["total"], 2); assert_eq!(t.get("/r/projects").await["total"], 2);
    let _ = &w.near_project;
}

/// Accepting an invitation happens before anyone is signed in to the organisation. It once emptied everybody's bundles there, and with them their limits.
#[tokio::test]
async fn a_newcomer_leaves_everyone_elses_rights_alone() {
    let w = world().await; let (t, ann) = (&w.t, &w.ann); let of = |v: Value| v["data"].as_array().unwrap().len();
    let b = t.post("/org/bundles", json!({"name": "Own clients", "reach": "assigned", "grants": ["finance:read"]})).await; t.put(&format!("/org/bundles/{}/holders", id(&b)), json!({"user_ids": [ann.user]})).await;
    assert_eq!(of(ann.get("/r/projects").await), 1); assert_eq!(status(ann, "GET", "/r/documents", Value::Null).await, StatusCode::OK);
    let bob = join(t, "bob@example.com", "member").await; assert_eq!(of(bob.get("/r/projects").await), 2);
    assert_eq!(of(ann.get("/r/projects").await), 1, "still limited to her own"); assert_eq!(status(ann, "GET", "/r/documents", Value::Null).await, StatusCode::OK, "still has what the bundle gives");
}
