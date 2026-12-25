//! Generic REST for every registry resource. Domain rules plug in through [`crate::hooks`].
use crate::{boards::lookup, ctx::{App, Ctx, Tx, Who}, error::{Error, Result, bad, field, not_found}, events::{self, Ev}, hooks, insight::late, sqlfilter::{self, Target, Ty}};
use axum::{Json, Router, extract::{Path, Query}, http::StatusCode, routing::{get, post}};
use keystead_core::{caps::{Access, Module}, filter::Filter, registry::{self, Kind, REGISTRY, Resource}};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::{Postgres, QueryBuilder};
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new()
        .route("/r/{resource}", get(list_h).post(create_h))
        .route("/r/{resource}/{id}", get(get_h).patch(update_h).delete(delete_h))
        .route("/r/{resource}/{id}/restore", post(restore_h))
        .route("/r/{resource}/bulk", post(bulk_h))
}

pub fn resource(key: &str) -> Result<&'static Resource> { registry::get(key).ok_or_else(|| not_found(&format!("Resource `{key}`"))) }

#[derive(Debug, Default, Deserialize)]
pub struct ListQ {
    /// JSON filter AST.
    pub filter: Option<String>, pub q: Option<String>, pub sort: Option<String>,
    pub limit: Option<i64>, pub offset: Option<i64>, #[serde(default)] pub trashed: bool,
    /// Comma-separated subset of fields to return, so trees and pickers needn't load rich-text bodies.
    pub fields: Option<String>,
}

pub fn target(r: &Resource, name: &str) -> Option<Target> {
    match name { "id" | "created_by" => return Some(Target { expr: format!("t.{name}"), ty: Ty::Uuid }), "created_at" | "updated_at" => return Some(Target { expr: format!("t.{name}"), ty: Ty::Datetime }), _ => {} }
    if let Some(k) = name.strip_prefix("custom.") {
        return k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_').then(|| Target { expr: format!("(t.custom->>'{k}')"), ty: Ty::Text });
    }
    // Questions about who is on a project, answered from its team and the work on its board.
    if r.key == "projects" { match name {
        "mine" => return Some(Target { expr: "mine(t)".into(), ty: Ty::Bool }),
        "people" | "roles" | "my_roles" => return Some(Target { expr: format!("{}_on(t)", name), ty: Ty::List }),
        _ => {} } }
    let f = r.field(name)?;
    let e = format!("t.{name}");
    Some(match f.kind {
        Kind::Int | Kind::Num | Kind::Money | Kind::Pct => Target { expr: e, ty: Ty::Num },
        Kind::Date => Target { expr: e, ty: Ty::Date }, Kind::Datetime => Target { expr: e, ty: Ty::Datetime },
        Kind::Bool => Target { expr: e, ty: Ty::Bool }, Kind::Ref(_) | Kind::Uuid => Target { expr: e, ty: Ty::Uuid },
        Kind::Tags | Kind::Refs(_) => Target { expr: format!("to_jsonb({e})"), ty: Ty::List },
        Kind::Json => return None,
        _ => Target { expr: e, ty: Ty::Text },
    })
}

/// Whoever runs the work decides what is tracked about it: managers add and change fields. Removing one takes its values off every record, so that stays with admins.
pub fn may_write(who: &Who, r: &Resource) -> Result<()> { if r.key == "custom_fields" && who.manages() { return Ok(()); } who.need(r.module, Access::Write) }
/// Teams and custom-field definitions are managed by admins, but every member needs them to fill in forms.
pub fn may_read(who: &Who, r: &Resource) -> Result<()> { if matches!(r.key, "teams" | "custom_fields") && who.role != "guest" { return Ok(()); } who.need(r.module, Access::Read) }
/// Rates and budgets the caller may neither see, filter, sort nor set.
pub fn hides(who: &Who, r: &Resource, name: &str) -> bool { !who.manages() && !who.can(Module::Finance, Access::Read) && registry::commercial(r.key).contains(&name) }
/// [`target`], limited to what the caller may see: sorting by a hidden field would reveal it.
pub fn visible_target(who: &Who, r: &Resource, name: &str) -> Option<Target> { if hides(who, r, name) { None } else { target(r, name) } }
/// Events are read by people with different access than whoever caused them, so they never carry commercial fields.
pub(crate) fn public(r: &Resource, mut row: Value) -> Value {
    for f in registry::commercial(r.key) { if let Some(m) = row.as_object_mut() { m.shift_remove(*f); }
        if let Some(m) = row.get_mut("_labels").and_then(Value::as_object_mut) { m.shift_remove(*f); } }
    row
}

/// `select_sql` narrowed to the requested fields. Names are checked against the registry before reaching SQL.
fn projection(r: &Resource, who: &Who, fields: Option<&str>) -> Result<String> {
    let Some(list) = fields.filter(|f| !f.trim().is_empty()) else { return Ok(select_sql(r, who)) };
    let mut keep = vec!["'id'".to_string(), "'_labels'".into()];
    for f in list.split(',').map(str::trim) {
        if !matches!(f, "id" | "created_at" | "updated_at" | "created_by" | "deleted_at" | "custom") && r.field(f).is_none() { return bad(format!("Unknown field `{f}`")); }
        keep.push(format!("'{f}'"));
    }
    Ok(format!("(select jsonb_object_agg(e.key, e.value) from jsonb_each({}) e where e.key in ({}))", select_sql(r, who), keep.join(",")))
}

/// Title of the row `x.id = {id}` in `to`, or null when the caller may not know it. `None` when they never may.
pub fn label_sql(who: &Who, to: &str, id: &str) -> Option<String> {
    let title = registry::title_of(to)?;
    let module = registry::get(to).map_or(Module::Work, |r| r.module);
    if !matches!(to, "job_roles" | "users" | "teams") && !who.can(module, Access::Read) { return None; }
    let seen = match to { "boards" => " and board_access(x.id) <> 'none'", "items" => " and board_access(x.board_id) <> 'none'", "dashboards" => " and dashboard_access(x.id) <> 'none'", "docs" => " and (x.visibility <> 'private' or x.created_by = cur_user()) and sees_workspace(x.workspace_id)", "saved_reports" => " and (x.visibility <> 'private' or x.created_by = cur_user())", "folders" => " and sees_workspace(x.workspace_id)", "workspaces" => " and sees_workspace(x.id)", _ => "" };
    Some(format!("(select x.{title}::text from {to} x where x.id = {id}{seen})"))
}

/// SELECT of the row as JSON plus `_labels` for its references.
fn select_sql(r: &Resource, who: &Who) -> String {
    let labels: Vec<String> = r.fields.iter().filter(|f| !hides(who, r, f.name)).filter_map(|f| match f.kind {
        Kind::Ref(to) => Some(format!("'{}', {}", f.name, label_sql(who, to, &format!("t.{}", f.name))?)),
        _ => None,
    }).collect();
    let hidden: String = r.fields.iter().filter(|f| hides(who, r, f.name)).map(|f| format!(" - '{}'", f.name)).collect();
    let computed: String = COMPUTED.iter().filter(|c| c.0 == r.key).flat_map(|c| c.1).map(|f| format!(" || jsonb_build_object('{f}', t.{f})")).collect();
    format!("(to_jsonb(t) - 'org_id'{hidden}{computed} || jsonb_build_object('_labels', jsonb_strip_nulls(jsonb_build_object({}))))", labels.join(","))
}

/// Rows that stop existing when their parent is deleted: (table, parent, column).
const PARENTS: &[(&str, &str, &str)] = &[
    ("document_lines", "documents", "document_id"), ("payments", "documents", "document_id"), ("project_phases", "projects", "project_id"), ("project_members", "projects", "project_id"),
    ("deal_stages", "pipelines", "pipeline_id"), ("rates", "rate_cards", "rate_card_id"), ("retainer_periods", "retainers", "retainer_id"), ("key_results", "goals", "goal_id"), ("widgets", "dashboards", "dashboard_id"),
    ("agreement_recipients", "agreements", "agreement_id"), ("agreement_fields", "agreements", "agreement_id"), ("obligations", "agreements", "agreement_id"), ("room_entries", "rooms", "room_id"),
];
/// Fields that depend on today's date: SQL functions read as columns, so `to_jsonb(row)` doesn't include them.
const COMPUTED: &[(&str, &[&str])] = &[("agreements", &["lifecycle", "renewal_date"])];

/// Row visibility beyond tenancy: own-rows, private docs, and rows hanging off a board the caller can't open.
pub(crate) fn push_visible(q: &mut QueryBuilder<'_, Postgres>, tx: &Tx, r: &Resource) {
    if let Some((_, p, c)) = PARENTS.iter().find(|p| p.0 == r.key) { q.push(format!(" and exists (select 1 from {p} p where p.id = t.{c} and p.deleted_at is null)")); }
    if tx.who.system { return; }
    let finance = tx.who.can(Module::Finance, Access::Read);
    if let (Some(o), true) = (r.owner, r.private_rows) && (r.key == "favorites" || !(tx.who.manages() || matches!(r.key, "time_entries" | "expenses") && finance)) {
        // Whoever is asked to approve a sheet can read it.
        q.push(if r.key == "timesheets" { " and (t.user_id = cur_user() or exists (select 1 from timesheet_steps s where s.timesheet_id = t.id and s.reviewer_id = cur_user()))".to_string() } else { format!(" and t.{o} = cur_user()") });
    }
    // Who sees a private agreement is wider (managers, collaborators, people asked to sign): its `readers` policy decides.
    if r.key == "dashboards" { q.push(" and dashboard_access(t.id) <> 'none'"); }
    if !matches!(r.key, "agreements" | "dashboards") && matches!(r.field("visibility").map(|f| &f.kind), Some(Kind::Enum(v)) if v.contains(&"private")) { q.push(" and (t.visibility <> 'private' or t.created_by = cur_user())"); }
    if r.key == "widgets" { q.push(" and dashboard_access(t.dashboard_id) <> 'none'"); }
    if r.key == "workspaces" { q.push(" and sees_workspace(t.id)"); } else if r.key != "dashboards" && r.field("workspace_id").is_some() { q.push(" and sees_workspace(t.workspace_id)"); }
    if matches!(r.key, "recurring_rules" | "templates") && !finance { q.push(" and t.kind <> 'document'"); }
    if r.key == "recurring_rules" { q.push(" and (t.kind <> 'item' or exists (select 1 from boards b where b.id::text = t.template->>'board_id' and board_access(b.id) <> 'none'))"); }
    if r.key == "docs" { q.push(" and case t.object_type when 'item' then exists (select 1 from items i where i.id = t.object_id and board_access(i.board_id) <> 'none') when 'board' then board_access(t.object_id) <> 'none' else true end"); }
    if r.key == "links" {
        // A link says something about both ends and about the column it was made in.
        q.push(" and (t.column_id is null or exists (select 1 from columns c where c.id = t.column_id and (coalesce(cardinality(c.view_restricted_to), 0) = 0 or cur_user() = any(c.view_restricted_to))))");
        let closed: Vec<String> = registry::REGISTRY.iter().filter(|x| !tx.who.can(x.module, Access::Read)).flat_map(|x| [x.key.to_string(), x.singular.to_string()]).collect();
        for end in ["from", "to"] {
            q.push(format!(" and t.{end}_type <> all(")).push_bind(closed.clone()).push(format!(") and case when t.{end}_type in ('item', 'items') then exists (select 1 from items i where i.id = t.{end}_id and board_access(i.board_id) <> 'none') when t.{end}_type in ('board', 'boards') then board_access(t.{end}_id) <> 'none' when t.{end}_type in ('doc', 'docs') then exists (select 1 from docs d where d.id = t.{end}_id and (d.visibility <> 'private' or d.created_by = cur_user()) and sees_workspace(d.workspace_id)) else true end"));
        }
    }
    if r.key == "sprints" { q.push(" and board_access(t.board_id) <> 'none'"); }
}

pub async fn list(tx: &mut Tx, r: &Resource, lq: &ListQ) -> Result<Value> {
    may_read(&tx.who, r)?;
    let filter = match &lq.filter { Some(s) => Filter::parse(&serde_json::from_str(s).map_err(|e| Error::Bad(format!("filter is not JSON: {e}")))?).map_err(Error::Bad)?, None => Filter::ALL };
    let sort = lq.sort.as_deref().filter(|s| !s.is_empty()).unwrap_or(r.sort);
    let asked: Vec<&str> = keystead_core::matching::fields(&filter).into_iter().chain(sort.split(',').map(|s| s.strip_prefix('-').unwrap_or(s))).filter_map(|n| n.strip_prefix("custom.")).collect();
    let found = if asked.is_empty() { Default::default() } else { late::record_fields(tx, r.key, &asked).await? };
    let reach = |who: &Who, n: &str| found.get(n).cloned().or_else(|| visible_target(who, r, n));
    let build = |q: &mut QueryBuilder<'_, Postgres>, tx: &Tx| -> Result<()> {
        q.push(format!(" from {} t where t.deleted_at is {}", r.key, if lq.trashed { "not null" } else { "null" }));
        push_visible(q, tx, r);
        q.push(" and "); sqlfilter::push(q, &filter, &|n| reach(&tx.who, n))?;
        if let Some(s) = lq.q.as_deref().filter(|s| !s.trim().is_empty()) {
            let s = format!("%{}%", s.trim().replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
            q.push(" and (false");
            for f in r.fields.iter().filter(|f| matches!(f.kind, Kind::Text | Kind::Long)) { q.push(format!(" or t.{}::text ilike ", f.name)); q.push_bind(s.clone()); }
            q.push(")");
        }
        Ok(())
    };
    let mut cq = QueryBuilder::new("select count(*)"); build(&mut cq, tx)?;
    let total: i64 = cq.build_query_scalar().fetch_one(&mut *tx.c).await?;
    let mut q = QueryBuilder::new(format!("select {}", projection(r, &tx.who, lq.fields.as_deref())?)); build(&mut q, tx)?;
    q.push(" order by ");
    for s in sort.split(',') {
        let (n, desc) = s.strip_prefix('-').map(|n| (n, true)).unwrap_or((s, false));
        let t = reach(&tx.who, n).ok_or_else(|| Error::Bad(format!("Unknown sort field `{n}`")))?;
        q.push(format!("{} {} nulls last, ", t.expr, if desc { "desc" } else { "asc" }));
    }
    q.push("t.id limit "); q.push_bind(lq.limit.unwrap_or(100).clamp(1, 1000)); q.push(" offset "); q.push_bind(lq.offset.unwrap_or(0).max(0));
    let mut data: Vec<Value> = q.build_query_scalar().fetch_all(&mut *tx.c).await?; if let Some(r) = registry::get(r.key) { lookup::fill(tx, r, &mut data).await?; }
    Ok(json!({"data": data, "total": total}))
}

pub async fn fetch(tx: &mut Tx, r: &Resource, id: Uuid) -> Result<Value> {
    may_read(&tx.who, r)?;
    let mut q = QueryBuilder::new(format!("select {} from {} t where t.deleted_at is null and t.id = ", select_sql(r, &tx.who), r.key));
    q.push_bind(id); push_visible(&mut q, tx, r);
    q.build_query_scalar().fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found(r.singular))
}

/// Checks that a referenced row exists *in this organisation* (foreign keys alone ignore tenancy).
pub async fn check_ref(tx: &mut Tx, to: &str, id: Uuid) -> Result<bool> {
    if to == "files" { return crate::boards::files::may_open(tx, id).await; } // naming a file on a record shows it to everyone who sees the record
    let sql = if to == "users" { "select exists(select 1 from memberships where user_id = $1 and org_id = cur_org())".to_string() }
        else if to == "boards" { "select exists(select 1 from boards where id = $1 and board_access(id) <> 'none')".into() }
        else if to == "items" { "select exists(select 1 from items where id = $1 and board_access(board_id) <> 'none')".into() }
        else if to == "workspaces" && !tx.who.system { "select exists(select 1 from workspaces where id = $1 and sees_workspace(id))".into() }
        else { registry::title_of(to).ok_or_else(|| Error::Bad(format!("Unknown reference {to}")))?; format!("select exists(select 1 from {to} where id = $1)") };
    Ok(sqlx::query_scalar(&sql).bind(id).fetch_one(&mut *tx.c).await?)
}

/// Where the id of a merged record leads now.
pub(crate) async fn merged(tx: &mut Tx, to: &str, id: Uuid) -> Result<Option<Uuid>> { if !crate::duplicates::covers(to) { return Ok(None); } Ok(sqlx::query_scalar("select merged_into($1)").bind(id).fetch_one(&mut *tx.c).await?) }

pub(crate) async fn validate(tx: &mut Tx, r: &Resource, body: &mut Map<String, Value>, creating: bool) -> Result<()> {
    // Rows round-tripped from a GET carry these; ignore rather than reject.
    for k in ["id", "_labels", "created_at", "updated_at", "created_by", "deleted_at", "org_id"] { body.remove(k); }
    let keys: Vec<String> = body.keys().cloned().collect();
    for k in keys {
        if k == "custom" { hooks::validate_custom(tx, r.key, &mut body[&k], creating).await?; continue; }
        let Some(f) = r.field(&k) else { return field(&k, format!("Unknown field `{k}`")) };
        if hides(&tx.who, r, f.name) { return Err(Error::Forbidden(format!("You don't have access to `{k}`"))); }
        if f.readonly { return field(&k, format!("`{k}` is calculated and can't be set")); }
        let v = &body[&k];
        if v.is_null() { if f.required { return field(&k, format!("`{k}` is required")); } continue; }
        match &f.kind {
            Kind::Enum(opts) => if !v.as_str().is_some_and(|s| opts.contains(&s)) { return field(&k, format!("`{k}` must be one of {}", opts.join(", "))); },
            Kind::Ref(to) => {
                let id = v.as_str().and_then(|s| Uuid::parse_str(s).ok());
                match id { Some(id) if check_ref(tx, to, id).await? => { if let Some(now) = merged(tx, to, id).await? { body.insert(k, now.to_string().into()); } }, _ => return field(&k, format!("`{k}` doesn't match an existing record")) }
            }
            Kind::Text | Kind::Long => match v { Value::String(s) if f.required && s.trim().is_empty() => return field(&k, format!("`{k}` can't be empty")), Value::String(_) => {}, _ => return field(&k, format!("`{k}` must be text")) },
            Kind::Bool => if !v.is_boolean() { return field(&k, format!("`{k}` must be true or false")); },
            Kind::Int | Kind::Num | Kind::Money | Kind::Pct => {
                let ok = v.is_number() || v.as_str().is_some_and(|s| s.parse::<rust_decimal::Decimal>().is_ok());
                if !ok { return field(&k, format!("`{k}` must be a number")); }
            }
            Kind::Tags | Kind::Refs(_) => if !v.as_array().is_some_and(|a| a.iter().all(Value::is_string)) { return field(&k, format!("`{k}` must be a list of text")); },
            Kind::Date => if !v.as_str().is_some_and(|s| s.parse::<chrono::NaiveDate>().is_ok()) { return field(&k, format!("`{k}` must be a date (YYYY-MM-DD)")); },
            Kind::Datetime => if !v.as_str().is_some_and(|s| chrono::DateTime::parse_from_rfc3339(s).is_ok()) { return field(&k, format!("`{k}` must be an ISO 8601 date-time")); },
            Kind::Uuid => if !v.as_str().is_some_and(|s| Uuid::parse_str(s).is_ok()) { return field(&k, format!("`{k}` must be an id")); },
            Kind::Json => {}
        }
    }
    if creating { for f in r.fields.iter().filter(|f| f.required) { if body.get(f.name).is_none_or(Value::is_null) { return field(f.name, format!("`{}` is required", f.name)); } } }
    Ok(())
}

fn own_row_rule(tx: &Tx, r: &Resource, row: &Value) -> Result<()> {
    let Some(o) = r.owner else { return Ok(()) };
    if tx.who.manages() && r.key != "favorites" { return Ok(()); }
    match row.get(o).and_then(Value::as_str) { None => Ok(()), Some(u) if Some(u.to_string()) == tx.who.user.map(|x| x.to_string()) => Ok(()), _ => Err(Error::Forbidden(format!("You can only change your own {}", r.label.to_lowercase()))) }
}

/// Server-side writes of read-only columns go through this too; it trusts its caller and skips validation.
pub async fn write_raw(tx: &mut Tx, r: &Resource, id: Option<Uuid>, body: &Map<String, Value>) -> Result<Uuid> {
    let cols: Vec<&str> = body.keys().filter_map(|k| if k == "custom" { Some("custom") } else { r.field(k).map(|f| f.name) }).collect();
    let list = cols.join(", ");
    let sql = match (id, cols.is_empty()) {
        (Some(id), true) => return Ok(id),
        (Some(_), false) => format!("update {0} t set ({list}) = (select {1} from jsonb_populate_record(null::{0}, $2) p) where t.id = $1 returning t.id", r.key, cols.iter().map(|c| if *c == "custom" { "t.custom || p.custom".into() } else { format!("p.{c}") }).collect::<Vec<_>>().join(", ")),
        (None, true) => format!("insert into {} (id) values (coalesce($1, gen_random_uuid())) returning id", r.key),
        (None, false) => format!("insert into {0} ({list}) select {list} from jsonb_populate_record(null::{0}, $2) p where $1::uuid is null returning id", r.key),
    };
    // A single-column row assignment needs ROW().
    let sql = if id.is_some() && cols.len() == 1 { sql.replacen(&format!("({list}) = (select"), &format!("{list} = (select"), 1) } else { sql };
    let q = sqlx::query_scalar(&sql).bind(id);
    let q = if cols.is_empty() { q } else { q.bind(Value::Object(body.clone())) };
    q.fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found(r.singular))
}

pub async fn insert(tx: &mut Tx, r: &Resource, body: Value) -> Result<Value> {
    may_write(&tx.who, r)?;
    let Value::Object(mut body) = body else { return bad("Send a JSON object") };
    body.retain(|_, v| !v.is_null()); // let column defaults apply
    validate(tx, r, &mut body, true).await?;
    own_row_rule(tx, r, &Value::Object(body.clone()))?;
    hooks::before_write(tx, r, &mut body, None).await?;
    let id = write_raw(tx, r, None, &body).await?;
    hooks::after_write(tx, r, id, None).await?;
    let row = fetch(tx, r, id).await?;
    let title = row.get(r.title).and_then(Value::as_str);
    events::emit(tx, Ev { verb: "created", object_type: r.singular, object_id: id, board_id: board_of(&row), title, data: json!({"after": public(r, row.clone())}) }).await?;
    Ok(row)
}

pub async fn update(tx: &mut Tx, r: &Resource, id: Uuid, body: Value) -> Result<Value> {
    may_write(&tx.who, r)?;
    let Value::Object(mut body) = body else { return bad("Send a JSON object") };
    sqlx::query(&format!("select 1 from {} where id = $1 for update", r.key)).bind(id).execute(&mut *tx.c).await?;
    let old = fetch(tx, r, id).await?;
    own_row_rule(tx, r, &old)?;
    // Forms PATCH the row they were given: unchanged read-only fields are not an attempt to set them.
    body.retain(|k, v| !(r.field(k).is_some_and(|f| f.readonly) && old.get(k) == Some(v)));
    validate(tx, r, &mut body, false).await?;
    own_row_rule(tx, r, &Value::Object(body.clone()))?;
    hooks::before_write(tx, r, &mut body, Some(&old)).await?;
    write_raw(tx, r, Some(id), &body).await?;
    hooks::after_write(tx, r, id, Some(&old)).await?;
    let row = fetch(tx, r, id).await?;
    let changes = events::diff(&public(r, old.clone()), &public(r, row.clone()));
    if changes != json!({}) || events::diff(&old, &row) != json!({}) {
        events::emit(tx, Ev { verb: "updated", object_type: r.singular, object_id: id, board_id: board_of(&row), title: row.get(r.title).and_then(Value::as_str), data: json!({"changes": changes}) }).await?;
    }
    Ok(row)
}

pub async fn delete(tx: &mut Tx, r: &Resource, id: Uuid) -> Result<()> {
    tx.who.need(r.module, Access::Write)?;
    // Whoever still holds the old id means a record that is gone, not the one it became part of.
    if merged(tx, r.key, id).await?.is_some() { return Err(Error::Conflict(format!("This {} was merged into another one. Delete that one if you mean it.", r.singular))); }
    let old = fetch(tx, r, id).await?;
    own_row_rule(tx, r, &old)?;
    hooks::before_delete(tx, r, id, &old).await?; crate::boards::leaving(tx, &[id]).await?;
    sqlx::query(&format!("update {} set deleted_at = now() where id = $1", r.key)).bind(id).execute(&mut *tx.c).await?;
    hooks::after_delete(tx, r, id, &old).await?;
    events::emit(tx, Ev { verb: "deleted", object_type: r.singular, object_id: id, board_id: board_of(&old), title: old.get(r.title).and_then(Value::as_str), data: json!({"before": public(r, old.clone())}) }).await?;
    Ok(())
}

pub async fn restore(tx: &mut Tx, r: &Resource, id: Uuid) -> Result<Value> {
    tx.who.need(r.module, Access::Write)?;
    if merged(tx, r.key, id).await?.is_some() { return Err(Error::Conflict(format!("This {} was merged into another one. Undo the merge to get it back.", r.singular))); }
    sqlx::query(&format!("update {} set deleted_at = null where id = $1", r.key)).bind(id).execute(&mut *tx.c).await?;
    let row = fetch(tx, r, id).await?;
    own_row_rule(tx, r, &row)?;
    hooks::after_write(tx, r, id, None).await?;
    events::emit(tx, Ev { verb: "restored", object_type: r.singular, object_id: id, board_id: board_of(&row), title: row.get(r.title).and_then(Value::as_str), data: json!({}) }).await?;
    Ok(row)
}
fn board_of(row: &Value) -> Option<Uuid> { row.get("board_id").and_then(Value::as_str).and_then(|s| s.parse().ok()) }

async fn list_h(ctx: Ctx, Path(res): Path<String>, Query(q): Query<ListQ>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; Ok(Json(list(&mut tx, resource(&res)?, &q).await?)) }
async fn get_h(ctx: Ctx, Path((res, id)): Path<(String, Uuid)>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let r = resource(&res)?; let id = merged(&mut tx, r.key, id).await?.unwrap_or(id); let mut v = [fetch(&mut tx, r, id).await?]; lookup::fill(&mut tx, r, &mut v).await?; let [v] = v; Ok(Json(v)) }
async fn create_h(ctx: Ctx, Path(res): Path<String>, Json(b): Json<Value>) -> Result<(StatusCode, Json<Value>)> { let mut tx = ctx.tx().await?; let r = resource(&res)?; let mut v = [insert(&mut tx, r, b).await?]; lookup::fill(&mut tx, r, &mut v).await?; let [v] = v; tx.commit().await?; Ok((StatusCode::CREATED, Json(v))) }
async fn update_h(ctx: Ctx, Path((res, id)): Path<(String, Uuid)>, headers: axum::http::HeaderMap, Json(b): Json<Value>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; if res == "docs" { crate::platform::docs::if_match(&mut tx, id, &headers).await?; } let r = resource(&res)?; let id = merged(&mut tx, r.key, id).await?.unwrap_or(id); let mut v = [update(&mut tx, r, id, b).await?]; lookup::fill(&mut tx, r, &mut v).await?; let [v] = v; tx.commit().await?; Ok(Json(v)) }
async fn delete_h(ctx: Ctx, Path((res, id)): Path<(String, Uuid)>) -> Result<StatusCode> { let mut tx = ctx.tx().await?; delete(&mut tx, resource(&res)?, id).await?; tx.commit().await?; Ok(StatusCode::NO_CONTENT) }
async fn restore_h(ctx: Ctx, Path((res, id)): Path<(String, Uuid)>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let v = restore(&mut tx, resource(&res)?, id).await?; tx.commit().await?; Ok(Json(v)) }

/// `{"create":[..],"update":[{"id":..,..}],"delete":[id]}` — all or nothing.
#[derive(Deserialize)] struct Bulk { #[serde(default)] create: Vec<Value>, #[serde(default)] update: Vec<Value>, #[serde(default)] delete: Vec<Uuid> }
async fn bulk_h(ctx: Ctx, Path(res): Path<String>, Json(b): Json<Bulk>) -> Result<Json<Value>> {
    let r = resource(&res)?;
    if b.create.len() + b.update.len() + b.delete.len() > 1000 { return bad("At most 1000 operations per call"); }
    let mut tx = ctx.tx().await?;
    let (mut created, mut updated) = (vec![], vec![]);
    for v in b.create { created.push(insert(&mut tx, r, v).await?); }
    for v in b.update { let id = v.get("id").and_then(Value::as_str).and_then(|s| s.parse().ok()).ok_or_else(|| Error::Bad("Each update needs an id".into()))?; updated.push(update(&mut tx, r, id, v).await?); }
    let deleted = b.delete.len();
    for id in b.delete { delete(&mut tx, r, id).await?; }
    tx.commit().await?;
    Ok(Json(json!({"created": created, "updated": updated, "deleted": deleted})))
}

/// Machine-readable description of every resource the caller may read. Drives generic UI, CLI and MCP.
pub async fn schema_h(ctx: Ctx) -> Json<Value> {
    let rs: Vec<Value> = REGISTRY.iter().filter(|r| may_read(&ctx.who, r).is_ok()).map(|r| { let mut v = serde_json::to_value(r).unwrap(); if let Some(f) = v["fields"].as_array_mut() { f.retain(|f| !hides(&ctx.who, r, f["name"].as_str().unwrap_or_default())); } v["can_write"] = may_write(&ctx.who, r).is_ok().into(); v }).collect();
    Json(json!({"resources": rs, "modules": Module::ALL.iter().map(|m| json!({"key": m.key(), "read": ctx.who.can(*m, Access::Read), "write": ctx.who.can(*m, Access::Write)})).collect::<Vec<_>>()}))
}
