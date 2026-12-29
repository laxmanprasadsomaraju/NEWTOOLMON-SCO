//! Generic REST for every registry resource. Domain rules plug in through [`crate::hooks`].
use crate::agents::later;
use crate::{boards::lookup, ctx::{App, Ctx, Tx, Who}, error::{Error, Result, bad, field, not_found}, events::{self, Ev}, hooks, insight::late, sqlfilter::{self, Target, Ty}, wire::{batch, memo}};
use axum::{Json, Router, extract::{Path, Query}, http::StatusCode, routing::{get, post}};
use keystead_core::{caps::{Access, Module}, filter::Filter, registry::{self, Kind, REGISTRY, Resource}};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::{Postgres, QueryBuilder};
use std::collections::HashMap;
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new()
        .route("/r/{resource}", get(list_h).post(create_h))
        .route("/r/{resource}/{id}", get(get_h).patch(update_h).delete(delete_h))
        .route("/r/{resource}/{id}/restore", post(restore_h))
        .route("/r/{resource}/export", get(crate::bulk::dump::export_h))
        .route("/r/{resource}/bulk", post(batch::records_h))
        .route("/r/{resource}/external/{source}/{external_id}", get(batch::get_h).put(batch::put_h).delete(batch::delete_h))
}

pub fn resource(key: &str) -> Result<&'static Resource> { registry::get(key).ok_or_else(|| not_found(&format!("Resource `{key}`"))) }

#[derive(Debug, Default, Deserialize)]
pub struct ListQ {
    /// JSON filter AST.
    pub filter: Option<String>, pub q: Option<String>, pub sort: Option<String>,
    pub limit: Option<i64>, pub offset: Option<i64>, #[serde(default)] pub trashed: bool,
    /// Where the last page ended. Pages stay right while others add and remove rows; `offset` pages shift.
    pub cursor: Option<String>,
    /// Only what changed at or after this moment, oldest change first unless `sort` says otherwise.
    pub updated_since: Option<String>, /** Deleted rows too, with their `deleted_at`. */ #[serde(default)] pub include_deleted: bool,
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
pub fn may_write(who: &Who, r: &Resource) -> Result<()> { if r.key == "custom_fields" && who.manages() { return who.agent.as_ref().map_or(Ok(()), |_| who.need_on(r, Access::Write)); } who.need_on(r, Access::Write) }
/// Teams and custom-field definitions are managed by admins, but every member needs them to fill in forms.
pub fn may_read(who: &Who, r: &Resource) -> Result<()> { if matches!(r.key, "teams" | "custom_fields") && who.role != "guest" { return Ok(()); } who.need_on(r, Access::Read) }
/// Rates and budgets the caller may neither see, filter, sort nor set.
pub fn hides(who: &Who, r: &Resource, name: &str) -> bool { !who.money() && registry::commercial(r.key).contains(&name) }
/// [`target`], limited to what the caller may see: sorting by a hidden field would reveal it.
pub fn visible_target(who: &Who, r: &Resource, name: &str) -> Option<Target> { if hides(who, r, name) { None } else { target(r, name) } }
/// Events are read by people with different access than whoever caused them, so they never carry commercial fields.
pub(crate) fn public(r: &Resource, mut row: Value) -> Value {
    for f in registry::commercial(r.key) { if let Some(m) = row.as_object_mut() { m.shift_remove(*f); }
        if let Some(m) = row.get_mut("_labels").and_then(Value::as_object_mut) { m.shift_remove(*f); } }
    row
}
/// Pages are saved every other second while people write. Their versions keep the text; the log says that it changed.
fn wordless(r: &Resource, mut v: Value) -> Value {
    if r.key == "docs" && let Some(m) = v.as_object_mut() { m.shift_remove("content_text"); if let Some(c) = m.get_mut("content") { *c = Value::Null; } }
    v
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
    if !matches!(to, "job_roles" | "job_levels" | "users" | "teams") && !who.can(module, Access::Read) { return None; }
    let seen = match to { "boards" => " and board_access(x.id) <> 'none'", "items" => " and board_access(x.board_id) <> 'none'", "dashboards" => " and dashboard_access(x.id) <> 'none'", "docs" => " and (x.visibility <> 'private' or x.created_by = cur_user()) and sees_workspace(x.workspace_id)", "saved_reports" => " and report_access(x.id) <> 'none'", "folders" => " and sees_workspace(x.workspace_id)", "workspaces" => " and sees_workspace(x.id)", _ => "" };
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
    // Large, with costs in it, and read on its own.
    let apart = match r.key { "documents" => " - 'grid'",
        // Right answers, drafts and what somebody wrote about a person are read under /onboarding, by those who may.
        k if k.starts_with("onboarding_") => " - 'content' - 'draft' - 'note' - 'email' - 'confirmed' - 'why' - 'custom'", _ => "" };
    // Which rules counted is told with their names, by /scores/{resource}/{id}.
    format!("(to_jsonb(t) - 'org_id' - 'score_rules'{apart}{hidden}{computed} || jsonb_build_object('_labels', jsonb_strip_nulls(jsonb_build_object({}))))", labels.join(","))
}

/// Rows that stop existing when their parent is deleted: (table, parent, column).
const PARENTS: &[(&str, &str, &str)] = &[
    ("document_lines", "documents", "document_id"), ("payments", "documents", "document_id"), ("project_phases", "projects", "project_id"), ("project_members", "projects", "project_id"), ("billing_parts", "projects", "project_id"),
    ("deal_stages", "pipelines", "pipeline_id"), ("rates", "rate_cards", "rate_card_id"), ("retainer_periods", "retainers", "retainer_id"), ("key_results", "goals", "goal_id"), ("widgets", "dashboards", "dashboard_id"),
    ("agreement_recipients", "agreements", "agreement_id"), ("agreement_fields", "agreements", "agreement_id"), ("obligations", "agreements", "agreement_id"), ("room_entries", "rooms", "room_id"),
];
/// Fields that depend on today's date: SQL functions read as columns, so `to_jsonb(row)` doesn't include them.
const COMPUTED: &[(&str, &[&str])] = &[("agreements", &["lifecycle", "renewal_date"])];

/// Row visibility beyond tenancy: own-rows, private docs, and rows hanging off a board the caller can't open.
pub(crate) fn push_visible(q: &mut QueryBuilder<'_, Postgres>, tx: &Tx, r: &Resource) {
    if let Some((_, p, c)) = PARENTS.iter().find(|p| p.0 == r.key) { q.push(format!(" and exists (select 1 from {p} p where p.id = t.{c} and p.deleted_at is null)")); }
    push_allowed(q, tx, r);
}
/// [`push_visible`] without asking whether the parent still exists: what someone keeping a copy has to hear about.
fn push_allowed(q: &mut QueryBuilder<'_, Postgres>, tx: &Tx, r: &Resource) {
    if tx.who.system { return; }
    let finance = tx.who.can(Module::Finance, Access::Read);
    if let (Some(o), true) = (r.owner, r.private_rows) && (r.key == "favorites" || !(tx.who.manages() || matches!(r.key, "time_entries" | "expenses" | "utilisation_targets") && finance)) {
        // Whoever is asked to approve a sheet can read it.
        q.push(if r.key == "utilisation_targets" { " and (t.user_id = cur_user() or t.user_id is null and (t.job_role_id is null or t.job_role_id = (select p.job_role_id from people_profiles p where p.user_id = cur_user() and p.deleted_at is null)))".to_string() } else if r.key == "timesheets" { " and (t.user_id = cur_user() or exists (select 1 from timesheet_steps s where s.timesheet_id = t.id and s.reviewer_id = cur_user()))".to_string() } else { format!(" and t.{o} = cur_user()") });
    }
    // Who sees a private agreement is wider (managers, collaborators, people asked to sign): its `readers` policy decides.
    if r.key == "dashboards" { q.push(" and dashboard_access(t.id) <> 'none'"); }
    if r.key == "saved_reports" { q.push(" and report_access(t.id) <> 'none'"); }
    if !matches!(r.key, "agreements" | "dashboards" | "saved_reports") && matches!(r.field("visibility").map(|f| &f.kind), Some(Kind::Enum(v)) if v.contains(&"private")) { q.push(" and (t.visibility <> 'private' or t.created_by = cur_user())"); }
    if r.key == "widgets" { q.push(" and dashboard_access(t.dashboard_id) <> 'none'"); }
    if r.key == "workspaces" { q.push(" and sees_workspace(t.id)"); } else if r.key != "dashboards" && r.field("workspace_id").is_some() { q.push(" and sees_workspace(t.workspace_id)"); }
    if matches!(r.key, "recurring_rules" | "templates") && !finance { q.push(" and t.kind <> 'document'"); }
    if r.key == "recurring_rules" { q.push(" and (t.kind <> 'item' or exists (select 1 from boards b where b.id::text = t.template->>'board_id' and board_access(b.id) <> 'none'))"); }
    if r.key == "docs" { q.push(" and case t.object_type when 'item' then exists (select 1 from items i where i.id = t.object_id and board_access(i.board_id) <> 'none') when 'board' then board_access(t.object_id) <> 'none' else true end"); }
    if r.key == "links" {
        // A link says something about both ends and about the column it was made in.
        q.push(" and (t.column_id is null or exists (select 1 from columns c where c.id = t.column_id and (coalesce(cardinality(c.view_restricted_to), 0) = 0 or cur_user() = any(c.view_restricted_to))))");
        let closed: Vec<String> = registry::REGISTRY.iter().filter(|x| !tx.who.can_on(x, Access::Read)).flat_map(|x| [x.key.to_string(), x.singular.to_string()]).collect();
        for end in ["from", "to"] {
            q.push(format!(" and t.{end}_type <> all(")).push_bind(closed.clone()).push(format!(") and case when t.{end}_type in ('item', 'items') then exists (select 1 from items i where i.id = t.{end}_id and board_access(i.board_id) <> 'none') when t.{end}_type in ('board', 'boards') then board_access(t.{end}_id) <> 'none' when t.{end}_type in ('doc', 'docs') then exists (select 1 from docs d where d.id = t.{end}_id and (d.visibility <> 'private' or d.created_by = cur_user()) and sees_workspace(d.workspace_id)) else true end"));
        }
    }
    if r.key == "sprints" { q.push(" and board_access(t.board_id) <> 'none'"); }
}

/// `from … where` of a list: what is asked for, among what the caller may see.
fn conditions(q: &mut QueryBuilder<'_, Postgres>, tx: &Tx, r: &Resource, lq: &ListQ, filter: &Filter, since: Option<chrono::DateTime<chrono::Utc>>, reach: &dyn Fn(&Who, &str) -> Option<Target>) -> Result<()> {
    q.push(format!(" from {} t where ", r.key)).push(if lq.include_deleted { "true" } else if lq.trashed { "t.deleted_at is not null" } else { "t.deleted_at is null" });
    if lq.include_deleted { push_allowed(q, tx, r); } else { push_visible(q, tx, r); }
    if let Some(s) = since { q.push(" and t.updated_at >= ").push_bind(s); }
    q.push(" and "); sqlfilter::push(q, filter, &|n| reach(&tx.who, n))?;
    if let Some(s) = lq.q.as_deref().filter(|s| !s.trim().is_empty()) {
        let s = format!("%{}%", s.trim().replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
        q.push(" and (false");
        for f in r.fields.iter().filter(|f| matches!(f.kind, Kind::Text | Kind::Long)) { q.push(format!(" or t.{}::text ilike ", f.name)); q.push_bind(s.clone()); }
        q.push(")");
}
    Ok(())
}

/// The ids of everything a list would show over all its pages, in its order: sixteen bytes a row, however many there are.
pub async fn ids(tx: &mut Tx, r: &Resource, lq: &ListQ) -> Result<Vec<Uuid>> {
    may_read(&tx.who, r)?; let filter = parsed(lq)?; let since = lq.updated_since.as_deref().filter(|s| !s.is_empty()).map(moment).transpose()?;
    let sort = lq.sort.as_deref().filter(|s| !s.is_empty()).unwrap_or(r.sort);
    let found = late_fields(tx, r, &filter, sort).await?; let reach = |who: &Who, n: &str| found.get(n).cloned().or_else(|| visible_target(who, r, n));
    let mut q = QueryBuilder::new("select t.id"); conditions(&mut q, tx, r, lq, &filter, since, &reach)?; q.push(" order by ");
    for s in sort.split(',') { let (n, desc) = s.strip_prefix('-').map(|n| (n, true)).unwrap_or((s, false)); let t = reach(&tx.who, n).ok_or_else(|| Error::Bad(format!("Unknown sort field `{n}`")))?; q.push(format!("{} {} nulls last, ", t.expr, if desc { "desc" } else { "asc" })); }
    q.push("t.id"); Ok(q.build_query_scalar().fetch_all(&mut *tx.c).await?)
}
/// These rows as [`list`] shows them, in this order. The ids come from [`ids`] in the same transaction.
pub async fn by_ids(tx: &mut Tx, r: &'static Resource, ids: &[Uuid]) -> Result<Vec<Value>> {
    let mut rows: Vec<Value> = sqlx::query_scalar(&format!("select {} from unnest($1::uuid[]) with ordinality o(id, n) join {} t on t.id = o.id order by o.n", select_sql(r, &tx.who), r.key)).bind(ids).fetch_all(&mut *tx.c).await?;
    lookup::fill(tx, r, &mut rows).await?; Ok(rows)
}
fn parsed(lq: &ListQ) -> Result<Filter> { Ok(match &lq.filter { Some(s) => Filter::parse(&serde_json::from_str(s).map_err(|e| Error::Bad(format!("filter is not JSON: {e}")))?).map_err(Error::Bad)?, None => Filter::ALL }) }
async fn late_fields(tx: &mut Tx, r: &Resource, filter: &Filter, sort: &str) -> Result<HashMap<String, Target>> {
    let asked: Vec<&str> = keystead_core::matching::fields(filter).into_iter().chain(sort.split(',').map(|s| s.strip_prefix('-').unwrap_or(s))).filter_map(|n| n.strip_prefix("custom.")).collect();
    if asked.is_empty() { Ok(Default::default()) } else { late::record_fields(tx, r.key, &asked).await }
}

pub async fn list(tx: &mut Tx, r: &Resource, lq: &ListQ) -> Result<Value> {
    may_read(&tx.who, r)?;
    let filter = parsed(lq)?;
    let since = lq.updated_since.as_deref().filter(|s| !s.is_empty()).map(moment).transpose()?;
    let sort = lq.sort.as_deref().filter(|s| !s.is_empty()).unwrap_or(if since.is_some() { "updated_at" } else { r.sort });
    let found = late_fields(tx, r, &filter, sort).await?;
    let reach = |who: &Who, n: &str| found.get(n).cloned().or_else(|| visible_target(who, r, n));
    let build = |q: &mut QueryBuilder<'_, Postgres>, tx: &Tx| conditions(q, tx, r, lq, &filter, since, &reach);
    // The first page counts; the ones after it would only count the same rows again.
    let from = lq.cursor.as_deref().filter(|c| !c.is_empty()).map(paging::open).transpose()?;
    let total: Option<i64> = if from.is_some() { None } else { let mut cq = QueryBuilder::new("select count(*)"); build(&mut cq, tx)?; Some(cq.build_query_scalar().fetch_one(&mut *tx.c).await?) };
    let mut keys = vec![];
    for s in sort.split(',') {
        let (n, desc) = s.strip_prefix('-').map(|n| (n, true)).unwrap_or((s, false));
        let t = reach(&tx.who, n).ok_or_else(|| Error::Bad(format!("Unknown sort field `{n}`")))?;
        keys.push(paging::Key { target: t, desc });
    }
    let until: Option<chrono::DateTime<chrono::Utc>> = if since.is_some() { Some(settled(tx).await?) } else { None };
    let limit = lq.limit.unwrap_or(100).clamp(1, 1000);
    let mut q = QueryBuilder::new(format!("select {}{}, {}", projection(r, &tx.who, lq.fields.as_deref())?, if lq.include_deleted { " || jsonb_build_object('deleted_at', t.deleted_at)" } else { "" }, paging::select(&keys))); build(&mut q, tx)?;
    if let Some(c) = &from { paging::after(&mut q, &keys, c, sort)?; }
    q.push(" order by "); for k in &keys { q.push(format!("{} {} nulls last, ", k.target.expr, if k.desc { "desc" } else { "asc" })); }
    q.push("t.id limit "); q.push_bind(limit + 1); q.push(" offset "); q.push_bind(if from.is_some() { 0 } else { lq.offset.unwrap_or(0).max(0) });
    let mut rows: Vec<(Value, Vec<Option<String>>)> = q.build_query_as().fetch_all(&mut *tx.c).await?;
    let more = rows.len() as i64 > limit; rows.truncate(limit as usize);
    let next = if more { rows.last().map(|(v, k)| paging::seal(sort, k, v["id"].as_str().unwrap_or_default())) } else { None };
    let mut data: Vec<Value> = rows.into_iter().map(|r| r.0).collect(); if let Some(r) = registry::get(r.key) { lookup::fill(tx, r, &mut data).await?; }
    let mut out = json!({"data": data, "total": total, "next_cursor": next});
    if let Some(u) = until { out["synced_until"] = json!(u); }
    Ok(out)
}
pub fn moment(s: &str) -> Result<chrono::DateTime<chrono::Utc>> {
    // `+` in an address is a space unless it was escaped, and hardly anyone escapes it.
    let s = s.trim().replace(' ', "+");
    chrono::DateTime::parse_from_rfc3339(&s).map(|d| d.to_utc()).ok().or_else(|| s.parse::<chrono::NaiveDate>().ok().and_then(|d| d.and_hms_opt(0, 0, 0)).map(|d| d.and_utc())).ok_or_else(|| Error::Field { field: "updated_since".into(), message: "`updated_since` is a moment such as 2026-01-31T09:00:00Z, or a date".into() })
}
/// Up to when everything written can already be seen. Changes carry the time their transaction began, so one that is still
/// running may yet add rows from before now; asking again from this moment misses none of them.
pub async fn settled(tx: &mut Tx) -> Result<chrono::DateTime<chrono::Utc>> { Ok(sqlx::query_scalar("select least(now(), coalesce(min(xact_start), now())) from pg_stat_activity where datname = current_database() and xact_start is not null and backend_xid is not null").fetch_one(&mut *tx.c).await?) }

/// Pages that go on after a row rather than after a count of rows.
pub mod paging {
    use super::*; use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
    pub struct Key { pub target: Target, pub desc: bool }
    pub struct Cursor { sort: String, keys: Vec<Option<String>>, id: Uuid }
    /// The sort values of a row, exactly as the database compares them.
    pub fn select(keys: &[Key]) -> String { format!("array[{}]::text[]", keys.iter().map(|k| format!("({})::text", k.target.expr)).collect::<Vec<_>>().join(", ")) }
    pub fn seal(sort: &str, keys: &[Option<String>], id: &str) -> String { B64.encode(json!([sort, keys, id]).to_string()) }
    pub fn open(s: &str) -> Result<Cursor> {
        let v: Option<(String, Vec<Option<String>>, Uuid)> = B64.decode(s).ok().and_then(|b| serde_json::from_slice(&b).ok());
        v.map(|(sort, keys, id)| Cursor { sort, keys, id }).ok_or_else(|| Error::Field { field: "cursor".into(), message: "That isn't a cursor from here. Send `next_cursor` exactly as you got it, or leave it out to start over".into() })
    }
    pub fn after(q: &mut QueryBuilder<'_, Postgres>, keys: &[Key], c: &Cursor, sort: &str) -> Result<()> {
        if c.sort != sort || c.keys.len() != keys.len() { return field("cursor", "This cursor belongs to a list sorted differently. Keep `sort` the same from page to page"); }
        // Greater in the first field, or the same there and greater in the second, and so on; empty values come last.
        q.push(" and (");
        for (i, k) in keys.iter().enumerate() {
            q.push("("); for (p, v) in keys[..i].iter().zip(&c.keys) { same(q, p, v); q.push(" and "); }
            match &c.keys[i] { Some(v) => { q.push(format!("({0} {1} ", k.target.expr, if k.desc { "<" } else { ">" })); q.push_bind(v.clone()); q.push(format!("::{} or {} is null)", cast(&k.target.ty), k.target.expr)); } None => { q.push("false"); } }
            q.push(") or ");
        }
        q.push("("); for (p, v) in keys.iter().zip(&c.keys) { same(q, p, v); q.push(" and "); }
        q.push("t.id > ").push_bind(c.id).push("))"); Ok(())
    }
    fn same(q: &mut QueryBuilder<'_, Postgres>, k: &Key, v: &Option<String>) { match v { Some(v) => { q.push(format!("{} = ", k.target.expr)).push_bind(v.clone()).push(format!("::{}", cast(&k.target.ty))); } None => { q.push(format!("{} is null", k.target.expr)); } } }
    fn cast(t: &Ty) -> &'static str { match t { Ty::Num => "numeric", Ty::Date => "date", Ty::Datetime => "timestamptz", Ty::Bool => "boolean", Ty::Uuid => "uuid", Ty::List => "jsonb", Ty::Text => "text" } }
}

pub async fn fetch(tx: &mut Tx, r: &Resource, id: Uuid) -> Result<Value> {
    may_read(&tx.who, r)?;
    let mut q = QueryBuilder::new(format!("select {} from {} t where t.deleted_at is null and t.id = ", select_sql(r, &tx.who), r.key));
    q.push_bind(id); push_visible(&mut q, tx, r);
    q.build_query_scalar().fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found(r.singular))
}

/// Many of them at once; what the caller may not open is left out.
pub async fn fetch_all(tx: &mut Tx, r: &Resource, ids: &[Uuid]) -> Result<Vec<Value>> {
    may_read(&tx.who, r)?; let mut q = QueryBuilder::new(format!("select {} from {} t where t.deleted_at is null and t.id = any(", select_sql(r, &tx.who), r.key));
    q.push_bind(ids).push(")"); push_visible(&mut q, tx, r); Ok(q.build_query_scalar().fetch_all(&mut *tx.c).await?)
}

/// Checks that a referenced row exists *in this organisation* (foreign keys alone ignore tenancy).
pub async fn check_ref(tx: &mut Tx, to: &str, id: Uuid) -> Result<bool> {
    if to == "files" { return crate::boards::files::may_open(tx, id).await; } // naming a file on a record shows it to everyone who sees the record
    let sql = if to == "users" { "select exists(select 1 from memberships where user_id = $1 and org_id = cur_org())".to_string() }
        else if to == "boards" { "select exists(select 1 from boards where id = $1 and board_access(id) <> 'none')".into() }
        else if to == "items" { "select exists(select 1 from items where id = $1 and board_access(board_id) <> 'none')".into() }
        else if to == "workspaces" && !tx.who.system { "select exists(select 1 from workspaces where id = $1 and sees_workspace(id))".into() }
        else { registry::title_of(to).ok_or_else(|| Error::Bad(format!("Unknown reference {to}")))?; format!("select exists(select 1 from {to} where id = $1)") };
    memo::once(|| format!("ref:{to}:{id}"), async { Ok(sqlx::query_scalar(&sql).bind(id).fetch_one(&mut *tx.c).await?) }).await
}

/// Where the id of a merged record leads now.
pub(crate) async fn merged(tx: &mut Tx, to: &str, id: Uuid) -> Result<Option<Uuid>> { if !crate::duplicates::covers(to) { return Ok(None); } memo::once(|| format!("merged:{id}"), async { Ok(sqlx::query_scalar("select merged_into($1)").bind(id).fetch_one(&mut *tx.c).await?) }).await }

/// Lists of links, like the people at a meeting: every new one has to exist in this organisation, as single links do. What the record already
/// holds may stay, so a list with something in it that the caller can't see, or that is gone, can still be changed.
async fn check_lists(tx: &mut Tx, r: &Resource, body: &Map<String, Value>, old: Option<&Value>) -> Result<()> {
    for f in &r.fields {
        let (Kind::Refs(to), Some(Value::Array(l))) = (&f.kind, body.get(f.name)) else { continue };
        for v in l {
            if old.and_then(|o| o[f.name].as_array()).is_some_and(|had| had.contains(v)) { continue; }
            let ok = match v.as_str().and_then(|s| Uuid::parse_str(s).ok()) { Some(id) => check_ref(tx, to, id).await?, None => false };
            if !ok { return field(f.name, format!("`{}` has an entry that doesn't match an existing record", f.name)); }
        }
    }
    Ok(())
}

pub(crate) async fn validate(tx: &mut Tx, r: &Resource, body: &mut Map<String, Value>, creating: bool) -> Result<()> {
    // Rows round-tripped from a GET carry these; ignore rather than reject.
    for k in ["id", "_labels", "created_at", "updated_at", "created_by", "deleted_at", "org_id"] { body.remove(k); }
    crate::wire::accept::record(tx, r, body).await?;
    let keys: Vec<String> = body.keys().cloned().collect();
    for k in keys {
        if k == "custom" { hooks::validate_custom(tx, r.key, &mut body[&k], creating).await?; continue; }
        let Some(f) = r.field(&k) else { return field(&k, format!("Unknown field `{k}`. {} have {}", r.label, r.fields.iter().filter(|f| !f.readonly && !hides(&tx.who, r, f.name)).map(|f| f.name).collect::<Vec<_>>().join(", "))) };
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
            Kind::Text | Kind::Long => match v { Value::String(s) if f.required && s.trim().is_empty() => return field(&k, format!("`{k}` can't be empty")), Value::String(s) if f.name == "website" && !opens_a_page(s) => return field(&k, format!("`{k}` must be a web address")), Value::String(_) => {}, _ => return field(&k, format!("`{k}` must be text")) },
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
    if creating { check_lists(tx, r, body, None).await?; }
    Ok(())
}

pub(crate) fn own_row_rule(tx: &Tx, r: &Resource, row: &Value) -> Result<()> {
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
        (None, false) => format!("insert into {0} (id, {list}) select coalesce($1, gen_random_uuid()), {1} from jsonb_populate_record(null::{0}, $2) p returning id", r.key, cols.iter().map(|c| format!("p.{c}")).collect::<Vec<_>>().join(", ")),
    };
    let new = id.is_none(); let given = if new { memo::next_id() } else { id };
    // A single-column row assignment needs ROW().
    let sql = if !new && cols.len() == 1 { sql.replacen(&format!("({list}) = (select"), &format!("{list} = (select"), 1) } else { sql };
    let q = sqlx::query_scalar(&sql).bind(given);
    let q = if cols.is_empty() { q } else { q.bind(Value::Object(body.clone())) };
    q.fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found(r.singular))
}

/// Many new rows in one statement, each with its own id, date and author. Columns a row leaves out get their default.
/// It trusts its caller like [`write_raw`]: values are checked, rules applied.
pub async fn write_many(tx: &mut Tx, r: &Resource, rows: &[Map<String, Value>]) -> Result<()> {
    let defaults: HashMap<String, String> = memo::once(|| format!("defaults:{}", r.key), async { Ok(sqlx::query_as::<_, (String, String)>("select a.attname::text, pg_get_expr(d.adbin, d.adrelid) from pg_attribute a join pg_attrdef d on d.adrelid = a.attrelid and d.adnum = a.attnum where a.attrelid = $1::regclass").bind(r.key).fetch_all(&mut *tx.c).await?.into_iter().collect()) }).await?;
    let cols: Vec<&str> = ["id", "custom", "created_at", "created_by"].into_iter().chain(r.fields.iter().map(|f| f.name)).filter(|c| rows.iter().any(|b| b.contains_key(*c))).collect();
    let from = cols.iter().map(|c| match defaults.get(*c) { Some(d) => format!("coalesce(p.{c}, {d})"), None => format!("p.{c}") }).collect::<Vec<_>>().join(", ");
    sqlx::query(&format!("insert into {0} ({1}) select {from} from jsonb_populate_recordset(null::{0}, $1) p", r.key, cols.join(", "))).bind(json!(rows)).execute(&mut *tx.c).await?; Ok(())
}

/// Records that go on doing something by themselves.
const LATER: [&str; 3] = ["recurring_rules", "saved_reports", "retainers"];

pub async fn insert(tx: &mut Tx, r: &Resource, body: Value) -> Result<Value> {
    may_write(&tx.who, r)?;
    let Value::Object(mut body) = body else { return bad("Send a JSON object") };
    body.retain(|_, v| !v.is_null()); // let column defaults apply
    validate(tx, r, &mut body, true).await?; body.retain(|_, v| !v.is_null());
    own_row_rule(tx, r, &Value::Object(body.clone()))?;
    hooks::before_write(tx, r, &mut body, None).await?;
    let id = write_raw(tx, r, None, &body).await?;
    if LATER.contains(&r.key) { later::mark(tx, r.key, id).await?; }
    hooks::after_write(tx, r, id, None).await?;
    let row = fetch(tx, r, id).await?;
    let title = row.get(r.title).and_then(Value::as_str);
    events::emit(tx, Ev { verb: "created", object_type: r.singular, object_id: id, board_id: board_of(&row), title, data: json!({"after": wordless(r, public(r, row.clone()))}) }).await?;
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
    validate(tx, r, &mut body, false).await?; check_lists(tx, r, &body, Some(&old)).await?;
    own_row_rule(tx, r, &Value::Object(body.clone()))?;
    hooks::before_write(tx, r, &mut body, Some(&old)).await?;
    write_raw(tx, r, Some(id), &body).await?;
    if LATER.contains(&r.key) && later::takes_over(&body) { later::mark(tx, r.key, id).await?; }
    hooks::after_write(tx, r, id, Some(&old)).await?;
    let row = fetch(tx, r, id).await?;
    let changes = events::diff(&public(r, old.clone()), &public(r, row.clone()));
    if changes != json!({}) || events::diff(&old, &row) != json!({}) {
        events::emit(tx, Ev { verb: "updated", object_type: r.singular, object_id: id, board_id: board_of(&row), title: row.get(r.title).and_then(Value::as_str), data: json!({"changes": wordless(r, changes)}) }).await?;
    }
    Ok(row)
}

pub async fn delete(tx: &mut Tx, r: &Resource, id: Uuid) -> Result<()> {
    tx.who.need_on(r, Access::Full)?;
    // Whoever still holds the old id means a record that is gone, not the one it became part of.
    if merged(tx, r.key, id).await?.is_some() { return Err(Error::Conflict(format!("This {} was merged into another one. Delete that one if you mean it.", r.singular))); }
    let old = fetch(tx, r, id).await?;
    own_row_rule(tx, r, &old)?;
    hooks::before_delete(tx, r, id, &old).await?; crate::boards::leaving(tx, &[id]).await?;
    sqlx::query(&format!("update {} set deleted_at = now() where id = $1", r.key)).bind(id).execute(&mut *tx.c).await?;
    hooks::after_delete(tx, r, id, &old).await?;
    events::emit(tx, Ev { verb: "deleted", object_type: r.singular, object_id: id, board_id: board_of(&old), title: old.get(r.title).and_then(Value::as_str), data: json!({"before": wordless(r, public(r, old.clone()))}) }).await?;
    Ok(())
}

pub async fn restore(tx: &mut Tx, r: &Resource, id: Uuid) -> Result<Value> {
    tx.who.need_on(r, Access::Write)?;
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
async fn update_h(ctx: Ctx, Path((res, id)): Path<(String, Uuid)>, headers: axum::http::HeaderMap, Json(b): Json<Value>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; if res == "docs" { crate::platform::docs::if_match(&mut tx, id, &headers).await?; } let r = resource(&res)?; let id = merged(&mut tx, r.key, id).await?.unwrap_or(id); if r.key != "docs" { guard(&mut tx, r, id, &headers).await?; } let mut v = [update(&mut tx, r, id, b).await?]; lookup::fill(&mut tx, r, &mut v).await?; let [v] = v; tx.commit().await?; Ok(Json(v)) }
async fn delete_h(ctx: Ctx, Path((res, id)): Path<(String, Uuid)>, headers: axum::http::HeaderMap) -> Result<StatusCode> { let mut tx = ctx.tx().await?; guard(&mut tx, resource(&res)?, id, &headers).await?; delete(&mut tx, resource(&res)?, id).await?; tx.commit().await?; Ok(StatusCode::NO_CONTENT) }
async fn restore_h(ctx: Ctx, Path((res, id)): Path<(String, Uuid)>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let v = restore(&mut tx, resource(&res)?, id).await?; tx.commit().await?; Ok(Json(v)) }

/// `If-Match`: the row stays locked from here to the end of the write, so two callers can't both pass.
async fn guard(tx: &mut Tx, r: &Resource, id: Uuid, h: &axum::http::HeaderMap) -> Result<()> {
    if !h.contains_key(axum::http::header::IF_MATCH) { return Ok(()); }
    sqlx::query(&format!("select 1 from {} where id = $1 for update", r.key)).bind(id).execute(&mut *tx.c).await?;
    let row = fetch(tx, r, id).await?; crate::wire::if_match(h, &crate::wire::version(&row).unwrap_or_default())
}

/// Machine-readable description of every resource the caller may read. Drives generic UI, CLI and MCP.
pub async fn schema_h(ctx: Ctx) -> Json<Value> {
    let rs: Vec<Value> = REGISTRY.iter().filter(|r| may_read(&ctx.who, r).is_ok()).map(|r| { let mut v = serde_json::to_value(r).unwrap(); if let Some(f) = v["fields"].as_array_mut() { f.retain(|f| !hides(&ctx.who, r, f["name"].as_str().unwrap_or_default())); } v["can_write"] = may_write(&ctx.who, r).is_ok().into(); v["can_delete"] = ctx.who.can_on(r, Access::Full).into(); v }).collect();
    Json(json!({"resources": rs, "modules": Module::ALL.iter().map(|m| json!({"key": m.key(), "read": ctx.who.can(*m, Access::Read), "write": ctx.who.can(*m, Access::Write), "delete": ctx.who.can(*m, Access::Full), "analytics": ctx.who.can(*m, Access::Analytics)})).collect::<Vec<_>>()}))
}

/// A website may be written without https://, but may not be an address that runs something or opens another program.
fn opens_a_page(s: &str) -> bool {
    let s: String = s.chars().filter(|c| !c.is_control() && !c.is_whitespace()).collect::<String>().to_lowercase();
    let Some((scheme, rest)) = s.split_once(':') else { return true };
    matches!(scheme, "http" | "https") || (scheme.contains('.') && rest.starts_with(|c: char| c.is_ascii_digit())) || scheme.contains('/')
}
#[cfg(test)]
mod website {
    #[test]
    fn only_pages() { for (u, ok) in [("acme.com", true), ("https://acme.com", true), ("acme.com:8080/a", true), ("acme.com/a:b", true), ("", true), ("javascript:alert(1)", false), ("java\tScript:x", false), ("data:text/html,x", false), ("file:///etc", false), ("x.y:alert", false)] { assert_eq!(super::opens_a_page(u), ok, "{u}"); } }
}
