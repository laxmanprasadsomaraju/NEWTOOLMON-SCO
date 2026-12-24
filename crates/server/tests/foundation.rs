mod common;
use axum::http::{Method, StatusCode};
use common::{boot, enc};
use keystead_core::registry::{Kind, REGISTRY};
use serde_json::{Value, json};

#[tokio::test]
async fn registry_matches_the_database() {
    let t = boot().await;
    for r in REGISTRY.iter() {
        // A read-only field may also be computed: a function that takes the row.
        let cols: Vec<(String, String)> = sqlx::query_as("select column_name::text, data_type::text from information_schema.columns where table_schema='core' and table_name=$1 union all select p.proname::text, format_type(p.prorettype, null) from pg_proc p join pg_type y on p.pronargs = 1 and y.oid = p.proargtypes[0] join pg_class c on c.oid = y.typrelid where c.relkind = 'r' and c.relname = $1").bind(r.key).fetch_all(&t.app.pool).await.unwrap();
        for f in &r.fields {
            let (_, ty) = cols.iter().find(|c| c.0 == f.name).unwrap_or_else(|| panic!("{}.{} missing in SQL", r.key, f.name));
            let want: &[&str] = match f.kind { Kind::Text | Kind::Long | Kind::Enum(_) => &["text"], Kind::Int => &["integer"], Kind::Num => &["numeric", "double precision"], Kind::Money | Kind::Pct => &["numeric"], Kind::Date => &["date"], Kind::Datetime => &["timestamp with time zone"], Kind::Bool => &["boolean"], Kind::Json => &["jsonb"], Kind::Tags | Kind::Refs(_) => &["ARRAY"], Kind::Uuid | Kind::Ref(_) => &["uuid"] };
            assert!(want.contains(&ty.as_str()), "{}.{} is {ty}, registry says {:?}", r.key, f.name, f.kind);
        }
        t.get(&format!("/r/{}", r.key)).await; // every resource lists
    }
}
#[tokio::test]
async fn every_tenant_table_forces_row_security() {
    let t = boot().await;
    let open: Vec<String> = sqlx::query_scalar("select c.relname::text from pg_class c join pg_namespace n on n.oid=c.relnamespace join pg_attribute a on a.attrelid=c.oid and a.attname='org_id' where n.nspname='core' and c.relkind='r' and not c.relforcerowsecurity order by 1").fetch_all(&t.app.pool).await.unwrap();
    assert_eq!(open, ["api_tokens", "invites", "memberships", "sessions"], "identity tables only");
}
#[tokio::test]
async fn crud_filter_labels_and_events() {
    let t = boot().await;
    let co = t.post("/r/companies", json!({"name": "Globex", "tags": ["vip"], "payment_terms_days": 30})).await;
    let c = t.post("/r/contacts", json!({"first_name": "Ada", "last_name": "L", "company_id": co["id"]})).await;
    assert_eq!(c["name"], "Ada L"); assert_eq!(c["_labels"]["company_id"], "Globex");
    let c = t.patch(&format!("/r/contacts/{}", c["id"].as_str().unwrap()), json!({"position": "CTO"})).await; // single column
    assert_eq!(c["position"], "CTO");
    t.patch(&format!("/r/contacts/{}", c["id"].as_str().unwrap()), json!({"position": "CEO", "email": "a@b.co"})).await;
    let hit = t.get(&format!("/r/companies?filter={}", enc(json!({"and": [{"field": "tags", "op": "contains", "value": "vip"}, {"field": "payment_terms_days", "op": "gte", "value": 30}, {"field": "created_at", "op": "within", "value": "today"}]})))).await;
    assert_eq!(hit["total"], 1);
    assert_eq!(t.get(&format!("/r/companies?filter={}", enc(json!({"field": "industry", "op": "ne", "value": "x"})))).await["total"], 1);
    let slim = &t.get("/r/contacts?fields=first_name,company_id").await["data"][0];
    assert_eq!(slim.as_object().unwrap().len(), 4, "{slim}"); assert_eq!(slim["_labels"]["company_id"], "Globex");
    assert_eq!(t.req(Method::GET, "/r/contacts?fields=id,org_id", Value::Null).await.0, StatusCode::BAD_REQUEST);
    for (path, body) in [("/r/companies", json!({"name": "X", "nope": 1})), ("/r/companies", json!({})), ("/r/companies", json!({"name": "X", "kind": "alien"})), ("/r/contacts", json!({"first_name": "X", "company_id": uuid::Uuid::new_v4()})), ("/r/documents", json!({"kind": "invoice", "currency": "USD", "total": 5}))] {
        assert_eq!(t.req(Method::POST, path, body.clone()).await.0, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    }
    assert_eq!(t.req(Method::GET, &format!("/r/companies?filter={}", enc(json!({"field": "name; drop table items", "op": "eq", "value": 1}))), Value::Null).await.0, StatusCode::BAD_REQUEST);
    t.del(&format!("/r/companies/{}", co["id"].as_str().unwrap())).await;
    assert_eq!(t.get("/r/companies").await["total"], 0); assert_eq!(t.get("/r/companies?trashed=true").await["total"], 1);
    t.post(&format!("/r/companies/{}/restore", co["id"].as_str().unwrap()), Value::Null).await;
    assert_eq!(t.get("/r/companies").await["total"], 1);
}
#[tokio::test]
async fn organisations_cannot_see_or_reference_each_other() {
    let a = boot().await; let mut b = a.fork(); b.signup("other@example.com", "Rival").await;
    let co = a.post("/r/companies", json!({"name": "Secret"})).await; let id = co["id"].as_str().unwrap();
    assert_eq!(b.get("/r/companies").await["total"], 0);
    for (m, body) in [(Method::GET, Value::Null), (Method::PATCH, json!({"name": "x"})), (Method::DELETE, Value::Null)] { assert_eq!(b.req(m, &format!("/r/companies/{id}"), body).await.0, StatusCode::NOT_FOUND); }
    assert_eq!(b.req(Method::POST, "/r/contacts", json!({"first_name": "M", "company_id": id})).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(b.req(Method::POST, "/r/projects", json!({"name": "M", "manager_id": a.user})).await.0, StatusCode::UNPROCESSABLE_ENTITY);
}
#[tokio::test]
async fn cookie_writes_need_the_csrf_header_and_logins_lock() {
    use tower::ServiceExt;
    let t = boot().await;
    let r = axum::http::Request::post("/api/v1/r/companies").header("cookie", &t.cookie).header("content-type", "application/json").body(axum::body::Body::from("{\"name\":\"x\"}")).unwrap();
    assert_eq!(t.router.clone().oneshot(r).await.unwrap().status(), StatusCode::FORBIDDEN);
    for _ in 0..8 { assert_eq!(t.req(Method::POST, "/auth/login", json!({"email": "owner@example.com", "password": "wrong"})).await.0, StatusCode::UNPROCESSABLE_ENTITY); }
    assert_eq!(t.req(Method::POST, "/auth/login", json!({"email": "owner@example.com", "password": "correct horse battery"})).await.0, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn members_read_teams_and_custom_field_definitions_but_only_admins_change_them() {
    let t = boot().await; let mut m = t.fork();
    m.signup("member@example.com", "Elsewhere").await;
    for (role, read) in [("member", 200), ("viewer", 200), ("guest", 403)] {
        sqlx::query("update memberships set role = $1 where user_id = $2::uuid and org_id = $3::uuid").bind(role).bind(&m.user).bind(&m.org).execute(&t.app.pool).await.unwrap();
        for r in ["teams", "custom_fields"] {
            assert_eq!(m.req(Method::GET, &format!("/r/{r}"), Value::Null).await.0, read, "{role} reading {r}");
            assert_eq!(m.req(Method::POST, &format!("/r/{r}"), json!({"name": "x", "resource": "companies", "key": "x", "type": "text"})).await.0, 403, "{role} writing {r}");
        }
    }
}

#[tokio::test]
async fn unreadable_bodies_are_refused_as_json() {
    let t = boot().await;
    let (s, v) = t.req(Method::POST, "/auth/login", json!({"password": 5})).await;
    assert!(s.is_client_error() && v["error"]["code"] == "bad_request" && v["error"]["message"].as_str().is_some_and(|m| m.starts_with("The request body isn't right")), "{s} {v}");
}
