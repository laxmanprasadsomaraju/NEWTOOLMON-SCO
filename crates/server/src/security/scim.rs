//! SCIM 2.0: an organisation's directory adds, changes and switches off people here by itself.
//!
//! The token speaks for one organisation. It can only name addresses in that organisation's proven domains, and an account that
//! somebody already has is only taken in when its address is known to be theirs; the directory never gets to change such an account.
use super::{directory, domains, owner};
use crate::{ctx::{App, Ctx, Tx, Who, hash_token, new_token}, error::{Error, Result}, platform::{self, limits::Client}};
use axum::{Json, Router, extract::{FromRequestParts, Path, Query}, http::{StatusCode, header, request::Parts}, response::{IntoResponse, Response}, routing::get};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

const USER: &str = "urn:ietf:params:scim:schemas:core:2.0:User"; const GROUP: &str = "urn:ietf:params:scim:schemas:core:2.0:Group";
pub fn routes() -> Router<App> {
    Router::new()
        .route("/org/scim", get(show).post(rotate).delete(off))
        .route("/scim/v2/ServiceProviderConfig", get(config)).route("/scim/v2/ResourceTypes", get(kinds)).route("/scim/v2/Schemas", get(schemas))
        .route("/scim/v2/Users", get(users).post(create_user)).route("/scim/v2/Users/{id}", get(user).put(put_user).patch(patch_user).delete(delete_user))
        .route("/scim/v2/Groups", get(groups).post(create_group)).route("/scim/v2/Groups/{id}", get(group).put(put_group).patch(patch_group).delete(delete_group))
}

// ── the token, for owners ──
async fn show(ctx: Ctx) -> Result<Json<Value>> {
    ctx.who.admin()?; let mut tx = ctx.tx().await?;
    let v: Option<Value> = sqlx::query_scalar("select jsonb_build_object('on', scim_hash is not null, 'prefix', scim_prefix, 'made_at', scim_made_at, 'last_used_at', scim_used_at, 'previous_until', case when scim_old_until > now() then scim_old_until end, 'people', (select count(*) from directory_people where removed_at is null)) from org_security").fetch_optional(&mut *tx.c).await?;
    let mut v = v.unwrap_or_else(|| json!({"on": false})); v["url"] = base(&ctx.app).into(); Ok(Json(v))
}
fn base(app: &App) -> String { format!("{}/api/v1/scim/v2", app.cfg.public_url.trim_end_matches('/')) }
#[derive(Default, Deserialize)] struct Rotate { /** Hours the previous token goes on working, so the provider can be changed over without a gap. */ #[serde(default)] keep_old_hours: i32 }
async fn rotate(ctx: Ctx, Json(b): Json<Rotate>) -> Result<Json<Value>> {
    owner(&ctx)?; if !(0..=72).contains(&b.keep_old_hours) { return crate::error::field("keep_old_hours", "Use 0 to 72 hours"); }
    let token = new_token("ks_scim_"); let mut tx = ctx.tx().await?;
    sqlx::query("insert into org_security default values on conflict do nothing").execute(&mut *tx.c).await?;
    sqlx::query("update org_security set scim_old_hash = case when $3 > 0 then scim_hash end, scim_old_until = case when $3 > 0 and scim_hash is not null then now() + make_interval(hours => $3) end, scim_hash = $1, scim_prefix = $2, scim_made_at = now(), scim_used_at = null where org_id = cur_org()").bind(hash_token(&token)).bind(&token[..15]).bind(b.keep_old_hours).execute(&mut *tx.c).await?;
    let org = tx.who.org; platform::audit(&mut tx, "created", "scim_token", org, "", json!({"keep_old_hours": b.keep_old_hours})).await?; tx.commit().await?;
    Ok(Json(json!({"token": token, "url": base(&ctx.app)})))
}
async fn off(ctx: Ctx) -> Result<StatusCode> {
    owner(&ctx)?; let mut tx = ctx.tx().await?;
    sqlx::query("update org_security set scim_hash = null, scim_prefix = null, scim_old_hash = null, scim_old_until = null, scim_made_at = null where org_id = cur_org()").execute(&mut *tx.c).await?;
    let org = tx.who.org; platform::audit(&mut tx, "deleted", "scim_token", org, "", json!({})).await?; tx.commit().await?; Ok(StatusCode::NO_CONTENT)
}

// ── the protocol ──
/// An error the way SCIM wants it told.
struct Fault(StatusCode, Option<&'static str>, String);
type R<T> = std::result::Result<T, Fault>;
fn fault<T>(s: StatusCode, kind: &'static str, m: impl Into<String>) -> R<T> { Err(Fault(s, Some(kind), m.into())) }
fn invalid<T>(m: impl Into<String>) -> R<T> { fault(StatusCode::BAD_REQUEST, "invalidValue", m) }
fn missing<T>(what: &str, id: impl std::fmt::Display) -> R<T> { Err(Fault(StatusCode::NOT_FOUND, None, format!("{what} {id} not found"))) }
impl From<Error> for Fault { fn from(e: Error) -> Self { let (s, _, m, _) = e.parts(); if s.is_server_error() { tracing::error!(error = ?e, "scim"); } Self(s, None, m) } }
impl From<sqlx::Error> for Fault { fn from(e: sqlx::Error) -> Self { Error::from(e).into() } }
fn answer(s: StatusCode, v: Value) -> Response { (s, [(header::CONTENT_TYPE, "application/scim+json")], v.to_string()).into_response() }
impl IntoResponse for Fault { fn into_response(self) -> Response { let mut v = json!({"schemas": ["urn:ietf:params:scim:api:messages:2.0:Error"], "status": self.0.as_u16().to_string(), "detail": self.2}); if let Some(k) = self.1 { v["scimType"] = k.into(); } let mut r = answer(self.0, v); if self.0 == StatusCode::UNAUTHORIZED { r.headers_mut().insert(header::WWW_AUTHENTICATE, header::HeaderValue::from_static("Bearer")); } r } }

/// A provider that showed its token. Acts as the organisation, not as a person.
struct Directory { app: App, org: Uuid }
impl Directory { async fn tx(&self) -> R<Tx> { Ok(Tx::begin(&self.app.pool, Who::system(self.org, "scim")).await?) } }
impl FromRequestParts<App> for Directory {
    type Rejection = Fault;
    async fn from_request_parts(p: &mut Parts, app: &App) -> R<Self> {
        let Ok(client) = Client::from_request_parts(p, app).await; super::remember(&client, None);
        let no = || Fault(StatusCode::UNAUTHORIZED, None, "The token is missing or no longer valid".into());
        let t = p.headers.get(header::AUTHORIZATION).and_then(|h| h.to_str().ok()).and_then(|h| h.strip_prefix("Bearer ").or_else(|| h.strip_prefix("bearer "))).ok_or_else(no)?;
        let mut c = Tx::all_orgs(&app.pool).await?;
        let org: Option<Uuid> = sqlx::query_scalar("update org_security set scim_used_at = now() where scim_hash = $1 or (scim_old_hash = $1 and scim_old_until > now()) returning org_id").bind(hash_token(t)).fetch_optional(&mut *c).await?; c.commit().await?;
        match org { Some(org) => { app.limits.take("scim", &org.to_string(), 3000, 60)?; Ok(Self { app: app.clone(), org }) } None => { app.limits.take("scim-token", &client.ip, 60, 300)?; Err(no()) } }
    }
}

async fn config(d: Directory) -> Response {
    let yes = json!({"supported": true}); let no = json!({"supported": false});
    answer(StatusCode::OK, json!({"schemas": ["urn:ietf:params:scim:schemas:core:2.0:ServiceProviderConfig"], "patch": yes, "bulk": {"supported": false, "maxOperations": 0, "maxPayloadSize": 0}, "filter": {"supported": true, "maxResults": 200}, "changePassword": no, "sort": no, "etag": no,
        "authenticationSchemes": [{"type": "oauthbearertoken", "name": "Bearer token", "description": "The token shown once under Settings, Security", "primary": true}], "meta": {"resourceType": "ServiceProviderConfig", "location": format!("{}/ServiceProviderConfig", base(&d.app))}}))
}
fn listing(all: Vec<Value>, total: i64, start: i64) -> Response { answer(StatusCode::OK, json!({"schemas": ["urn:ietf:params:scim:api:messages:2.0:ListResponse"], "totalResults": total, "startIndex": start, "itemsPerPage": all.len(), "Resources": all})) }
async fn kinds(d: Directory) -> Response {
    let one = |n: &str, e: &str, s: &str| json!({"schemas": ["urn:ietf:params:scim:schemas:core:2.0:ResourceType"], "id": n, "name": n, "endpoint": e, "schema": s, "meta": {"resourceType": "ResourceType", "location": format!("{}/ResourceTypes/{n}", base(&d.app))}});
    listing(vec![one("User", "/Users", USER), one("Group", "/Groups", GROUP)], 2, 1)
}
async fn schemas(_: Directory) -> Response {
    let a = |n: &str, t: &str, required: bool, m: &str, u: &str| json!({"name": n, "type": t, "multiValued": false, "required": required, "caseExact": false, "mutability": m, "returned": "default", "uniqueness": u});
    let many = |n: &str, m: &str, sub: Value| json!({"name": n, "type": "complex", "multiValued": true, "required": false, "mutability": m, "returned": "default", "subAttributes": sub});
    listing(vec![
        json!({"schemas": ["urn:ietf:params:scim:schemas:core:2.0:Schema"], "id": USER, "name": "User", "description": "A member", "attributes": [a("userName", "string", true, "readWrite", "server"), a("externalId", "string", false, "readWrite", "none"), a("displayName", "string", false, "readWrite", "none"), a("active", "boolean", false, "readWrite", "none"),
            {"name": "name", "type": "complex", "multiValued": false, "required": false, "mutability": "readWrite", "returned": "default", "subAttributes": [a("formatted", "string", false, "readWrite", "none"), a("givenName", "string", false, "readWrite", "none"), a("familyName", "string", false, "readWrite", "none")]},
            many("emails", "readWrite", json!([a("value", "string", false, "readWrite", "none"), a("primary", "boolean", false, "readWrite", "none")])), many("groups", "readOnly", json!([a("value", "string", false, "readOnly", "none"), a("display", "string", false, "readOnly", "none")]))]}),
        json!({"schemas": ["urn:ietf:params:scim:schemas:core:2.0:Schema"], "id": GROUP, "name": "Group", "description": "A group that can give a team or an access bundle", "attributes": [a("displayName", "string", true, "readWrite", "server"), a("externalId", "string", false, "readWrite", "none"), many("members", "readWrite", json!([a("value", "string", false, "immutable", "none")]))]}),
    ], 2, 1)
}

#[derive(Deserialize)] #[serde(rename_all = "camelCase")] struct Page { filter: Option<String>, start_index: Option<i64>, count: Option<i64>, excluded_attributes: Option<String> }
/// `attribute operator "value"`, joined by `and`. That is what directories send; anything else is refused rather than ignored.
fn filter(s: Option<&str>, col: impl Fn(&str) -> Option<(&'static str, bool)>) -> R<(String, Vec<String>)> {
    let bad = || Fault(StatusCode::BAD_REQUEST, Some("invalidFilter"), "Use filters such as userName eq \"ada@example.com\", joined by and".into());
    let mut rest = s.unwrap_or("").trim(); let (mut sql, mut binds) = (String::from("true"), vec![]);
    while !rest.is_empty() {
        let (attr, r) = rest.split_once(' ').ok_or_else(bad)?; let (op, r) = r.trim_start().split_once(' ').ok_or_else(bad)?; let r = r.trim_start();
        let (value, r): (String, &str) = if r.starts_with('"') { let mut it = serde_json::Deserializer::from_str(r).into_iter::<String>(); let v = it.next().and_then(|v| v.ok()).ok_or_else(bad)?; (v, &r[it.byte_offset()..]) } else { let (v, r) = r.split_once(' ').unwrap_or((r, "")); (v.into(), r) };
        let (c, exact) = col(&attr.to_lowercase()).ok_or_else(bad)?; let n = binds.len() + 1;
        sql += &match (op.to_lowercase().as_str(), exact) { ("eq", true) => format!(" and {c} = ${n}"), ("eq", _) => format!(" and lower({c}) = lower(${n})"), ("ne", _) => format!(" and {c} is distinct from ${n}"), ("co", false) => format!(" and strpos(lower({c}), lower(${n})) > 0"), ("sw", false) => format!(" and starts_with(lower({c}), lower(${n}))"), _ => return Err(bad()) };
        binds.push(value); let r = r.trim_start();
        if r.is_empty() { break; }
        if !r.get(..4).is_some_and(|a| a.eq_ignore_ascii_case("and ")) { return Err(bad()); } rest = r[4..].trim_start(); if rest.is_empty() { return Err(bad()); }
    }
    Ok((sql, binds))
}

// ── people ──
/// Everyone but guests, whom clients and boards bring in and no directory knows.
const PEOPLE: &str = "from memberships m join users u on u.id = m.user_id left join directory_people d on d.org_id = m.org_id and d.user_id = m.user_id where m.org_id = cur_org() and m.role <> 'guest' and d.removed_at is null";
async fn people(tx: &mut Tx, app: &App, cond: &str, binds: &[String], page: (i64, i64)) -> R<Vec<Value>> {
    let sql = format!("select jsonb_build_object('schemas', array['{USER}'], 'id', u.id, 'externalId', d.external_id, 'userName', u.email, 'displayName', u.name, 'name', jsonb_build_object('formatted', u.name, 'givenName', split_part(u.name, ' ', 1), 'familyName', substr(u.name, length(split_part(u.name, ' ', 1)) + 2)), 'active', m.active,
        'emails', jsonb_build_array(jsonb_build_object('value', u.email, 'type', 'work', 'primary', true)), 'groups', (select coalesce(jsonb_agg(jsonb_build_object('value', g.id, 'display', g.name) order by g.name), '[]') from directory_members x join directory_groups g on g.id = x.group_id and g.source = 'scim' where x.user_id = u.id),
        'meta', jsonb_build_object('resourceType', 'User', 'created', m.created_at, 'lastModified', coalesce(d.updated_at, m.created_at), 'location', '{}/Users/' || u.id)) {PEOPLE} and {cond} order by m.created_at, u.id limit {} offset {}", base(app).replace('\'', "''"), page.0, page.1);
    let mut q = sqlx::query_scalar(&sql); for b in binds { q = q.bind(b); }
    let mut rows: Vec<Value> = q.fetch_all(&mut *tx.c).await?;
    for r in &mut rows { if r["externalId"].is_null() && let Some(o) = r.as_object_mut() { o.remove("externalId"); } }
    Ok(rows)
}
fn pages(p: &Page) -> (i64, i64) { (p.count.unwrap_or(100).clamp(0, 200), p.start_index.unwrap_or(1).max(1)) }
async fn users(d: Directory, Query(p): Query<Page>) -> R<Response> {
    let (cond, binds) = filter(p.filter.as_deref(), |a| Some(match a { "username" | "emails" | "emails.value" => ("u.email", false), "externalid" => ("d.external_id", true), "id" => ("u.id::text", false), "displayname" | "name.formatted" => ("u.name", false), "active" => ("m.active::text", false), _ => return None }))?;
    let mut tx = d.tx().await?; let (n, start) = pages(&p); let sql = format!("select count(*) {PEOPLE} and {cond}"); let mut q = sqlx::query_scalar(&sql); for b in &binds { q = q.bind(b); }
    let total: i64 = q.fetch_one(&mut *tx.c).await?; let rows = people(&mut tx, &d.app, &cond, &binds, (n, start - 1)).await?;
    Ok(listing(rows, total, start))
}
fn uuid(kind: &str, s: &str) -> R<Uuid> { s.parse().or_else(|_| missing(kind, s)) }
async fn one(tx: &mut Tx, app: &App, id: Uuid) -> R<Value> { match people(tx, app, "u.id::text = $1", &[id.to_string()], (1, 0)).await?.pop() { Some(v) => Ok(v), None => missing("User", id) } }
async fn user(d: Directory, Path(id): Path<String>) -> R<Response> { let id = uuid("User", &id)?; let mut tx = d.tx().await?; Ok(answer(StatusCode::OK, one(&mut tx, &d.app, id).await?)) }

/// What a directory says about somebody. None: it didn't say.
#[derive(Default)] struct Person { email: Option<String>, name: Option<String>, external: Option<Option<String>>, active: Option<bool> }
fn yes(v: &Value) -> Option<bool> { match v { Value::Bool(b) => Some(*b), Value::String(s) if s.eq_ignore_ascii_case("true") => Some(true), Value::String(s) if s.eq_ignore_ascii_case("false") => Some(false), _ => None } }
/// Attribute names count the same in any case.
fn field_of<'a>(v: &'a Value, k: &str) -> &'a Value { v.as_object().and_then(|o| o.iter().find(|(n, _)| n.eq_ignore_ascii_case(k))).map_or(&Value::Null, |x| x.1) }
fn read(v: &Value) -> R<Person> {
    let s = |v: &Value| v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let mut mail = s(field_of(v, "userName")).filter(|m| m.contains('@'));
    if mail.is_none() && let Some(list) = field_of(v, "emails").as_array() { mail = list.iter().find(|e| yes(field_of(e, "primary")) == Some(true)).or(list.first()).and_then(|e| s(field_of(e, "value"))); }
    if mail.is_none() && !field_of(v, "userName").is_null() { return invalid("userName must be an email address"); }
    let n = field_of(v, "name"); let parts = [s(field_of(n, "givenName")), s(field_of(n, "familyName"))].into_iter().flatten().collect::<Vec<_>>().join(" ");
    let active = match field_of(v, "active") { Value::Null => None, a => match yes(a) { Some(b) => Some(b), None => return invalid("active must be true or false") } };
    Ok(Person { email: mail.map(|m| m.to_lowercase()), name: s(field_of(v, "displayName")).or_else(|| s(field_of(n, "formatted"))).or(Some(parts).filter(|p| !p.is_empty())), external: (!field_of(v, "externalId").is_null()).then(|| s(field_of(v, "externalId"))), active })
}
async fn our_domain(tx: &mut Tx, mail: &str) -> R<()> {
    if !crate::auth::valid_email(mail) { return invalid("userName must be an email address"); }
    if domains::ours(tx, mail).await? { Ok(()) } else { invalid(format!("{} isn't in a domain this organisation has verified", mail)) }
}
async fn lock(tx: &mut Tx) -> R<()> { sqlx::query("select pg_advisory_xact_lock(7218, hashtext(cur_org()::text))").execute(&mut *tx.c).await?; Ok(()) }
async fn create_user(d: Directory, Json(b): Json<Value>) -> R<Response> {
    let p = read(&b)?; let Some(mail) = p.email.clone() else { return invalid("userName is required") };
    let mut tx = d.tx().await?; lock(&mut tx).await?; our_domain(&mut tx, &mail).await?;
    #[allow(clippy::type_complexity)]
    let found: Option<(Uuid, bool, Option<bool>, Option<String>, bool)> = sqlx::query_as("select u.id, u.email_verified_at is not null, m.active, m.role, x.removed_at is not null from users u left join memberships m on m.user_id = u.id and m.org_id = cur_org() left join directory_people x on x.user_id = u.id and x.org_id = cur_org() where lower(u.email) = $1").bind(&mail).fetch_optional(&mut *tx.c).await?;
    let on = p.active.unwrap_or(true);
    let id = match found {
        None => { let u = directory::new_account(&mut tx, &mail, p.name.as_deref().unwrap_or("")).await?; directory::join(&mut tx, u, &mail, on, "scim").await?; u }
        Some((.., Some(role), _)) if role == "guest" => return fault(StatusCode::CONFLICT, "uniqueness", "This person is a guest here. Give them another role first."),
        // Switched off and removed before: this brings them back.
        Some((u, _, Some(false), _, true)) => { directory::set_active(&mut tx, u, on).await?; u }
        Some((_, _, Some(_), ..)) => return fault(StatusCode::CONFLICT, "uniqueness", "Somebody with this address is already a member"),
        Some((_, false, None, ..)) => return fault(StatusCode::CONFLICT, "uniqueness", "Somebody registered this address on their own and hasn't shown it is theirs. Ask them to use “Forgot password” and sign in once, then try again."),
        Some((u, true, None, ..)) => { directory::join(&mut tx, u, &mail, on, "scim").await?; u }
    };
    keep(&mut tx, id, p.external.flatten()).await?;
    let v = one(&mut tx, &d.app, id).await?; tx.commit().await?;
    let mut r = answer(StatusCode::CREATED, v.clone()); if let Ok(l) = v["meta"]["location"].as_str().unwrap_or("").parse() { r.headers_mut().insert(header::LOCATION, l); } Ok(r)
}
async fn keep(tx: &mut Tx, user: Uuid, external: Option<String>) -> R<()> { sqlx::query("insert into directory_people (user_id, external_id) values ($1, $2) on conflict (org_id, user_id) do update set external_id = excluded.external_id, removed_at = null, updated_at = now()").bind(user).bind(external.map(|e| e.chars().take(500).collect::<String>())).execute(&mut *tx.c).await?; Ok(()) }
/// Does this account exist only for this organisation? If not, its name and address aren't ours to change.
async fn only_here(tx: &mut Tx, user: Uuid) -> R<bool> { Ok(sqlx::query_scalar("select not exists(select 1 from memberships where user_id = $1 and org_id <> cur_org())").bind(user).fetch_one(&mut *tx.c).await?) }
async fn change(tx: &mut Tx, id: Uuid, p: Person) -> R<()> {
    let (mail, name): (String, String) = sqlx::query_as("select email, name from users where id = $1").bind(id).fetch_one(&mut *tx.c).await?;
    let next = p.email.filter(|m| *m != mail.to_lowercase()); let called = p.name.map(|n| n.chars().filter(|c| !c.is_control()).take(200).collect::<String>()).filter(|n| *n != name);
    if let Some(m) = &next {
        our_domain(tx, m).await?;
        if !domains::ours(tx, &mail).await? || !only_here(tx, id).await? { return fault(StatusCode::CONFLICT, "mutability", "This person uses their account elsewhere too, so only they can change its address"); }
        let taken: bool = sqlx::query_scalar("select exists(select 1 from users where lower(email) = $1)").bind(m).fetch_one(&mut *tx.c).await?; if taken { return fault(StatusCode::CONFLICT, "uniqueness", "Another account has this address"); }
        // Links sent to the old address must not open the account under its new one.
        sqlx::query("update users set email = $2 where id = $1").bind(id).bind(m).execute(&mut *tx.c).await?; sqlx::query("delete from password_resets where user_id = $1").bind(id).execute(&mut *tx.c).await?;
    }
    // A name belongs to the person; when they are known elsewhere too, the directory's version is left out without an error.
    let called = if called.is_some() && only_here(tx, id).await? { called } else { None };
    if let Some(n) = &called { sqlx::query("update users set name = $2 where id = $1").bind(id).bind(n).execute(&mut *tx.c).await?; }
    if next.is_some() || called.is_some() { platform::audit(tx, "updated", "member", id, called.as_deref().unwrap_or(&name), json!({"changes": {"email": next.as_ref().map(|n| json!({"from": mail, "to": n})), "name": called.as_ref().map(|n| json!({"from": name, "to": n}))}})).await?; }
    if let Some(x) = p.external { keep(tx, id, x).await?; } else { sqlx::query("update directory_people set updated_at = now() where user_id = $1").bind(id).execute(&mut *tx.c).await?; }
    if let Some(on) = p.active { directory::set_active(tx, id, on).await?; }
    Ok(())
}
async fn put_user(d: Directory, Path(id): Path<String>, Json(b): Json<Value>) -> R<Response> {
    let id = uuid("User", &id)?; let mut p = read(&b)?; if p.email.is_none() { return invalid("userName is required"); }
    if p.external.is_none() { p.external = Some(None); }
    let mut tx = d.tx().await?; lock(&mut tx).await?; one(&mut tx, &d.app, id).await?; change(&mut tx, id, p).await?;
    let v = one(&mut tx, &d.app, id).await?; tx.commit().await?; Ok(answer(StatusCode::OK, v))
}
struct Op { kind: String, path: String, value: Value }
fn ops(b: &Value) -> R<Vec<Op>> {
    let Some(list) = field_of(b, "Operations").as_array() else { return fault(StatusCode::BAD_REQUEST, "invalidSyntax", "Operations is required") }; if list.len() > 1000 { return invalid("Too many operations"); }
    list.iter().map(|o| { let kind = field_of(o, "op").as_str().unwrap_or("").to_lowercase(); if !matches!(kind.as_str(), "add" | "replace" | "remove") { return fault(StatusCode::BAD_REQUEST, "invalidSyntax", "op must be add, replace or remove"); } Ok(Op { kind, path: field_of(o, "path").as_str().unwrap_or("").trim().into(), value: field_of(o, "value").clone() }) }).collect()
}
async fn patch_user(d: Directory, Path(id): Path<String>, Json(b): Json<Value>) -> R<Response> {
    let id = uuid("User", &id)?; let mut tx = d.tx().await?; lock(&mut tx).await?; let now = one(&mut tx, &d.app, id).await?;
    let mut doc = json!({}); let mut part = json!({});
    for o in ops(&b)? {
        // Either one attribute by path, or an object of them; some directories put paths in that object's names.
        let set: Vec<(String, Value)> = if o.path.is_empty() { o.value.as_object().map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default() } else { vec![(o.path.clone(), o.value)] };
        for (path, v) in set {
            let v = if o.kind == "remove" { Value::Null } else { v }; let p = path.strip_prefix(USER).map_or(path.as_str(), |p| p.trim_start_matches(':')).to_lowercase();
            match p.as_str() {
                "active" => { if v.is_null() { return invalid("active can't be removed"); } doc["active"] = v } "username" => { if !v.as_str().is_some_and(|s| s.contains('@')) { return invalid("userName must be an email address"); } doc["userName"] = v } "displayname" | "name.formatted" => doc["displayName"] = v, "externalid" => doc["externalId"] = if v.is_null() { "".into() } else { v },
                "name.givenname" => part["givenName"] = v, "name.familyname" => part["familyName"] = v, "name" => { for k in ["givenName", "familyName", "formatted"] { if !field_of(&v, k).is_null() { part[k] = field_of(&v, k).clone(); } } }
                // The address is the userName. Others are neither kept nor refused.
                _ => {}
            }
        }
    }
    if field_of(&doc, "displayName").is_null() && part.as_object().is_some_and(|m| !m.is_empty()) { for k in ["givenName", "familyName"] { if part.get(k).is_none() { part[k] = now["name"][k].clone(); } } doc["name"] = part; }
    change(&mut tx, id, read(&doc)?).await?;
    let v = one(&mut tx, &d.app, id).await?; tx.commit().await?; Ok(answer(StatusCode::OK, v))
}
/// Removing somebody switches them off and hides them from the directory. What they made stays, under their name.
async fn delete_user(d: Directory, Path(id): Path<String>) -> R<StatusCode> {
    let id = uuid("User", &id)?; let mut tx = d.tx().await?; lock(&mut tx).await?; one(&mut tx, &d.app, id).await?;
    directory::set_active(&mut tx, id, false).await?;
    let all: Vec<Uuid> = sqlx::query_scalar("select g.id from directory_groups g join directory_members m on m.group_id = g.id where g.source = 'scim' and m.user_id = $1").bind(id).fetch_all(&mut *tx.c).await?; for g in all { directory::leave(&mut tx, g, &[id]).await?; }
    sqlx::query("insert into directory_people (user_id, removed_at) values ($1, now()) on conflict (org_id, user_id) do update set removed_at = now(), updated_at = now()").bind(id).execute(&mut *tx.c).await?;
    tx.commit().await?; Ok(StatusCode::NO_CONTENT)
}

// ── groups ──
async fn sets(tx: &mut Tx, app: &App, cond: &str, binds: &[String], page: (i64, i64), with: bool) -> R<Vec<Value>> {
    let who = if with { "|| jsonb_build_object('members', (select coalesce(jsonb_agg(jsonb_build_object('value', u.id, 'display', u.name) order by u.id), '[]') from directory_members m join users u on u.id = m.user_id where m.group_id = g.id))" } else { "" };
    let sql = format!("select jsonb_strip_nulls(jsonb_build_object('schemas', array['{GROUP}'], 'id', g.id, 'externalId', g.external_id, 'displayName', g.name, 'meta', jsonb_build_object('resourceType', 'Group', 'created', g.created_at, 'lastModified', g.updated_at, 'location', '{}/Groups/' || g.id)) {who}) from directory_groups g where g.source = 'scim' and {cond} order by g.created_at, g.id limit {} offset {}", base(app).replace('\'', "''"), page.0, page.1);
    let mut q = sqlx::query_scalar(&sql); for b in binds { q = q.bind(b); } Ok(q.fetch_all(&mut *tx.c).await?)
}
async fn groups(d: Directory, Query(p): Query<Page>) -> R<Response> {
    let (cond, binds) = filter(p.filter.as_deref(), |a| Some(match a { "displayname" => ("g.name", false), "externalid" => ("g.external_id", true), "id" => ("g.id::text", false), _ => return None }))?;
    let mut tx = d.tx().await?; let (n, start) = pages(&p); let sql = format!("select count(*) from directory_groups g where g.source = 'scim' and {cond}"); let mut q = sqlx::query_scalar(&sql); for b in &binds { q = q.bind(b); }
    let total: i64 = q.fetch_one(&mut *tx.c).await?; let with = !p.excluded_attributes.as_deref().unwrap_or("").to_lowercase().contains("members");
    let rows = sets(&mut tx, &d.app, &cond, &binds, (n, start - 1), with).await?; Ok(listing(rows, total, start))
}
async fn set(tx: &mut Tx, app: &App, id: Uuid) -> R<Value> { match sets(tx, app, "g.id::text = $1", &[id.to_string()], (1, 0), true).await?.pop() { Some(v) => Ok(v), None => missing("Group", id) } }
async fn group(d: Directory, Path(id): Path<String>) -> R<Response> { let id = uuid("Group", &id)?; let mut tx = d.tx().await?; Ok(answer(StatusCode::OK, set(&mut tx, &d.app, id).await?)) }
async fn who(tx: &mut Tx, v: &Value) -> R<Vec<Uuid>> {
    let list: Vec<&Value> = match v { Value::Null => vec![], Value::Array(a) => a.iter().collect(), o => vec![o] }; let mut ids = vec![];
    for m in list { match (m.as_str().or_else(|| field_of(m, "value").as_str())).and_then(|s| s.parse::<Uuid>().ok()) { Some(u) => ids.push(u), None => return invalid("Members are given by the id of a user") } }
    ids.sort(); ids.dedup();
    let n: i64 = sqlx::query_scalar("select count(*) from memberships where org_id = cur_org() and role <> 'guest' and user_id = any($1)").bind(&ids).fetch_one(&mut *tx.c).await?;
    if n == ids.len() as i64 { Ok(ids) } else { invalid("A member isn't a user here") }
}
fn title(v: &Value) -> R<String> { match v.as_str().map(str::trim) { Some(s) if !s.is_empty() && s.len() <= 300 => Ok(s.into()), _ => invalid("displayName is required") } }
fn twice(e: sqlx::Error) -> Fault { match &e { sqlx::Error::Database(d) if d.code().as_deref() == Some("23505") => Fault(StatusCode::CONFLICT, Some("uniqueness"), "There is already a group with this name".into()), _ => e.into() } }
async fn create_group(d: Directory, Json(b): Json<Value>) -> R<Response> {
    let name = title(field_of(&b, "displayName"))?; let mut tx = d.tx().await?; lock(&mut tx).await?;
    let id: Uuid = sqlx::query_scalar("insert into directory_groups (source, name, external_id) values ('scim', $1, $2) returning id").bind(&name).bind(field_of(&b, "externalId").as_str()).fetch_one(&mut *tx.c).await.map_err(twice)?;
    platform::audit(&mut tx, "created", "directory_group", id, &name, json!({})).await?;
    let m = who(&mut tx, field_of(&b, "members")).await?; directory::enter(&mut tx, id, &m).await?;
    let v = set(&mut tx, &d.app, id).await?; tx.commit().await?; Ok(answer(StatusCode::CREATED, v))
}
async fn name_group(tx: &mut Tx, id: Uuid, name: &str) -> R<()> { sqlx::query("update directory_groups set name = $2, updated_at = now() where id = $1").bind(id).bind(name).execute(&mut *tx.c).await.map_err(twice)?; Ok(()) }
async fn put_group(d: Directory, Path(id): Path<String>, Json(b): Json<Value>) -> R<Response> {
    let id = uuid("Group", &id)?; let name = title(field_of(&b, "displayName"))?; let mut tx = d.tx().await?; lock(&mut tx).await?; set(&mut tx, &d.app, id).await?;
    name_group(&mut tx, id, &name).await?; sqlx::query("update directory_groups set external_id = $2 where id = $1").bind(id).bind(field_of(&b, "externalId").as_str()).execute(&mut *tx.c).await?;
    let m = who(&mut tx, field_of(&b, "members")).await?; directory::replace(&mut tx, id, &m).await?;
    let v = set(&mut tx, &d.app, id).await?; tx.commit().await?; Ok(answer(StatusCode::OK, v))
}
async fn patch_group(d: Directory, Path(id): Path<String>, Json(b): Json<Value>) -> R<Response> {
    let id = uuid("Group", &id)?; let mut tx = d.tx().await?; lock(&mut tx).await?; set(&mut tx, &d.app, id).await?;
    for o in ops(&b)? {
        let sets: Vec<(String, Value)> = if o.path.is_empty() { o.value.as_object().map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default() } else { vec![(o.path.clone(), o.value)] };
        for (path, v) in sets {
            let low = path.to_lowercase();
            match (low.as_str(), o.kind.as_str()) {
                ("displayname", "add" | "replace") => name_group(&mut tx, id, &title(&v)?).await?,
                ("externalid", _) => { sqlx::query("update directory_groups set external_id = $2 where id = $1").bind(id).bind(v.as_str()).execute(&mut *tx.c).await?; }
                ("members", "add") => { let m = who(&mut tx, &v).await?; directory::enter(&mut tx, id, &m).await?; }
                ("members", "replace") => { let m = who(&mut tx, &v).await?; directory::replace(&mut tx, id, &m).await?; }
                ("members", _) if v.is_null() => directory::replace(&mut tx, id, &[]).await?,
                ("members", _) => { let m: Vec<Uuid> = v.as_array().map_or(std::slice::from_ref(&v), Vec::as_slice).iter().filter_map(|m| m.as_str().or_else(|| field_of(m, "value").as_str())?.parse().ok()).collect(); directory::leave(&mut tx, id, &m).await?; }
                // members[value eq "…"]
                (p, "remove") if p.starts_with("members[") => match p.split('"').nth(1).and_then(|s| s.parse::<Uuid>().ok()) { Some(u) => directory::leave(&mut tx, id, &[u]).await?, None => return fault(StatusCode::BAD_REQUEST, "invalidPath", "Use members[value eq \"id\"]") },
                ("id" | "schemas" | "meta", _) => {}
                _ => return fault(StatusCode::BAD_REQUEST, "invalidPath", format!("{path} can't be changed")),
            }
        }
    }
    let v = set(&mut tx, &d.app, id).await?; tx.commit().await?; Ok(answer(StatusCode::OK, v))
}
async fn delete_group(d: Directory, Path(id): Path<String>) -> R<StatusCode> { let id = uuid("Group", &id)?; let mut tx = d.tx().await?; lock(&mut tx).await?; set(&mut tx, &d.app, id).await?; directory::drop_group(&mut tx, id).await?; tx.commit().await?; Ok(StatusCode::NO_CONTENT) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filters_are_understood_or_refused() {
        let f = |s: &str| filter(Some(s), |a| match a { "username" => Some(("u.email", false)), "externalid" => Some(("d.x", true)), _ => None }).ok();
        assert_eq!(f("userName eq \"A@b.c\""), Some(("true and lower(u.email) = lower($1)".into(), vec!["A@b.c".into()])));
        assert_eq!(f("userName sw \"a\" and externalId eq \"x \\\" y\"").unwrap().1, vec!["a".to_string(), "x \" y".into()]);
        for bad in ["userName", "userName eq", "nickname eq \"x\"", "userName eq \"x\" or userName eq \"y\"", "userName pr", "userName eq \"x\" and ", "userName gt \"x\"", "userName eq \"x"] { assert!(f(bad).is_none(), "{bad}"); }
    }
}
