//! Everything that can point at a record, read from the database itself so that a new table is covered the day it is made.
//!
//! A foreign key says where it points. Ids without one (`object_id`, lists, JSON) don't, but ids are unique across all
//! tables, so replacing an exact id there can't hit anything else. What must keep the old id is listed in [`STAYS`];
//! a test insists that every id column without a foreign key is in one of the two lists.
use crate::{ctx::Tx, error::Result};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

/// Columns that go on naming the merged record, and why.
pub const STAYS: &[(&str, &str)] = &[
    ("agent_requests.*", "what somebody was shown and answered"), ("assistant_turns.*", "what was asked and answered then"), ("ai_uses.*", "a log"), ("ai_connections.limits", "what a model takes, not a record"), ("agent_marks.*", "tasks and schedules, which are never merged"), ("onboarding_plans.*", "names documents, roles and people, which are never merged"), ("onboarding_versions.*", "published versions stay as they were"), ("onboarding_journeys.*", "names plans and colleagues"), ("onboarding_steps.*", "names documents and colleagues"), ("onboarding_answers.*", "what somebody answered"), ("onboarding_faq.*", "names a page"), ("cover_plans.*", "names colleagues, boards and projects as they were opened"), ("cover_pieces.to_ids", "names colleagues"), ("cover_pieces.hours", "numbers"),
    ("events.*", "history: read together with the kept record's through with_merged()"),
    ("agreement_versions.*", "what was sent is covered by a hash"), ("agreement_events.*", "evidence can't change"),
    ("agreements.content", "text that may be signed"), ("agreements.variables", "text that may be signed"), ("agreement_fields.*", "part of what is signed"), ("agreement_progress.*", "answers of a signer"),
    ("agreement_recipients.consent", "evidence"), ("agreement_recipients.signature", "evidence"), ("agreement_views.*", "evidence"), ("agreement_links.*", "names a signer"),
    ("webhook_deliveries.*", "already sent"), ("automation_runs.detail", "a log"), ("automation_run_steps.*", "a log"), ("notifications.source_id", "a workflow or an alert"), ("notification_mail.source_id", "a workflow or an alert"), ("alert_states.*", "names a reader"), ("import_rows.*", "the file as it was"), ("import_jobs.*", "the file as it was"), ("bulk_jobs.options", "how a file is read"), ("bulk_rejects.data", "the file as it was"),
    ("activities.repeats", "days of the calendar"), ("activities.reminders", "minutes"), ("activities.guests", "addresses"), ("doc_versions.*", "old versions stay as written"), ("context_history.*", "earlier texts stay as written"), ("baselines.*", "a plan as it was"),
    ("commission_lines.source_id", "an invoice or a payment, which are never merged"), ("deals.score_rules", "rules, not records"), ("contacts.score_rules", "rules, not records"), ("companies.score_rules", "rules, not records"), ("mail_series.steps", "texts of mails"), ("rate_changes.*", "what was set for whom that day"), ("legal_holds.*", "a held record can't be merged; a lifted hold is history"), ("calendar_events.*", "another program's calendar"), ("restricted_records.*", "a restricted record can't be merged"),
    ("duplicate_index.*", "kept by its trigger"), ("duplicate_keys.*", "kept by its trigger"), ("duplicate_pairs.*", "handled by the merge"), ("duplicate_rules.*", "names fields"), ("merges.*", "leads old ids to new ones"),
    ("booking_links.hours", "times of the week"), ("companies.address", "an address"), ("documents.kept_company", "details as they were"), ("documents.kept_design", "how it looked when it was issued"), ("signing_settings.*", "a certificate"), ("security_log.*", "a chained log can't change"), ("record_views.source", "names a table"), ("context_tables.fields", "names fields"), ("context_links.pairs", "names fields"), ("context_links.from_ref", "names a table"), ("context_links.to_ref", "names a table"), ("formulas.source", "names a table"), ("formulas.formula", "names fields"), ("formula_authors.*", "who changed a formula, by version"), ("report_versions.*", "earlier versions stay as they were"), ("report_authors.*", "who changed a page, by version"), ("share_links.stood", "version numbers of pages"), ("share_links.held", "version numbers of pages"), ("dashboard_schedules.stood", "version numbers of pages"), ("dashboard_schedules.held", "version numbers of pages"), ("export_files.*", "a file as it was made"), ("sso_connections.*", "how people sign in"), ("org_security.*", "rules"), ("bank_imports.columns", "how a file is read"),
];
/// Columns without a foreign key in which ids are replaced.
pub const MOVES: &[&str] = &[
    "formulas.editors", "dashboard_schedules.filters", "report_folder_items.object_id", "report_shares.object_id", "dashboard_schedules.recipients", "addresses.object_id", "report_opens.object_id", "record_views.view",
    "agents.rules", "schema_changes.before", "schema_changes.after", "schema_changes.effect", "access_requests.object_id", "cover_pieces.object_id", "cover_pieces.before", "cover_pieces.after", "access_requests.deciders", "access_bundles.company_ids", "access_bundles.project_ids", "activities.attendee_ids", "activities.resource_ids", "agreements.collaborator_ids", "agreements.reader_ids", "agreements.reminders", "agreements.kickoff", "agreement_templates.content", "agreement_templates.roles", "agreement_templates.fields", "agreement_templates.settings",
    "approvals.object_id", "automations.trigger", "automations.triggers", "automations.flow", "automations.draft", "automations.settings", "automation_versions.triggers", "automation_versions.conditions", "automation_versions.flow", "automation_versions.settings", "automation_runs.object_id", "automation_runs.state", "automation_runs.wait_for", "workflow_approvals.object_id", "alerts.settings", "alerts.recipients", "alerts.channels", "automations.conditions", "automations.actions", "automations.state", "context_notes.query", "boards.settings", "clauses.content", "columns.settings", "columns.view_restricted_to", "custom_fields.settings", "dashboards.settings", "docs.content", "docs.object_id",
    "document_lines.source_line_id", "document_designs.settings", "document_designs.before", "document_designs.after", "email_outbox.related_id", "email_outbox.file_ids", "external_ids.object_id", "favorites.object_id", "filter_sets.choices", "files.object_id", "files.replaces_id", "files.annotations", "forms.settings", "invites.bundle_ids", "invites.portal", "invites.boards", "items.cells", "items.description", "key_results.source",
    "approval_rules.steps", "documents.grid", "client_orders.project_ids", "client_orders.levels", "projects.cap_levels",
    "links.from_id", "links.to_id", "links.data", "memberships.reach_companies", "memberships.reach_projects", "metrics.measure", "metrics.filter", "notifications.object_id", "notifications.earlier", "notification_mail.object_id", "object_types.properties", "portal_messages.file_ids", "portal_people.project_ids", "products.components",
    "recurring_rules.template", "recurring_rules.rrule", "retainer_periods.invoice_id", "room_entries.ref_id", "saved_reports.settings", "score_rules.filter", "saved_reports.recipients", "share_links.object_id", "sprints.stats", "subscriptions.object_id", "templates.content", "time_blocks.team_ids", "time_blocks.user_ids", "time_policies.settings", "time_rules.match", "timesheet_reminders.recipients", "timesheet_reminders.settings", "timesheet_reminders.ran", "timesheets.issues", "work_schedules.hours", "updates.object_id", "updates.parent_id", "updates.body", "updates.mentions", "views.settings", "widgets.settings",
];
/// The columns every table has; `custom` holds what an organisation added and is searched everywhere.
pub fn standard(c: &str) -> bool { matches!(c, "id" | "org_id" | "created_by" | "custom") }
pub fn stays(table: &str, col: &str) -> bool { STAYS.iter().any(|(s, _)| s.split_once('.').is_some_and(|(t, c)| t == table && (c == "*" || c == col))) }

/// Documents a client may have: who they were made out to must not change any more.
pub const ISSUED: &str = "t.status not in ('draft', 'pending_approval', 'approved')";

#[derive(Debug, Clone, Copy, PartialEq)] pub enum Holds { One, List, Json }
/// A column to look in, with what identifies a row of its table.
#[derive(Debug, Clone)] pub struct Place { pub table: String, pub col: String, pub holds: Holds, pub key: Vec<String>, /** Two rows can't both point at one record. */ pub unique: bool }

/// Every column that may hold the id of a record of this table.
pub async fn places(tx: &mut Tx, target: &str) -> Result<Vec<Place>> {
    type Row = (String, String, String, bool, Option<Vec<String>>, bool);
    let rows: Vec<Row> = sqlx::query_as("select c.relname::text, a.attname::text, t.typname::text, k.to_us is not null as linked,
          (select array_agg(p.attname::text order by p.attnum) from pg_index i join pg_attribute p on p.attrelid = c.oid and p.attnum = any(i.indkey) where i.indrelid = c.oid and i.indisprimary),
          exists (select 1 from pg_index i where i.indrelid = c.oid and i.indisunique and (a.attnum = any(i.indkey) or pg_get_indexdef(i.indexrelid) ~ ('\\m' || a.attname || '\\M')))
        from pg_class c join pg_attribute a on a.attrelid = c.oid and a.attnum > 0 and not a.attisdropped and a.attgenerated = '' join pg_type t on t.oid = a.atttypid
        left join lateral (select bool_or(f.confrelid = ('core.' || $1)::regclass) or null as to_us, count(*) as n from pg_constraint f where f.conrelid = c.oid and f.contype = 'f' and a.attnum = any(f.conkey)) k on true
        where c.relnamespace = 'core'::regnamespace and c.relkind in ('r', 'p') and t.typname in ('uuid', '_uuid', 'jsonb') and (k.n = 0 or k.to_us) and a.attname not in ('id', 'org_id', 'created_by')
          and exists (select 1 from pg_attribute o where o.attrelid = c.oid and o.attname = 'org_id')
        order by 1, a.attnum").bind(target).fetch_all(&mut *tx.c).await?;
    Ok(rows.into_iter().filter(|r| !stays(&r.0, &r.1)).filter_map(|(table, col, ty, _, key, unique)| Some(Place { holds: match ty.as_str() { "uuid" => Holds::One, "_uuid" => Holds::List, _ => Holds::Json }, key: key?, table, col, unique })).collect())
}

/// One change, written so that undoing it touches only what still is as the merge left it.
/// `k`: keys of rows whose single id was replaced. `b`/`a`: a whole value before and after. `gone`: a row removed as a repeat.
type Move = Value;
pub struct Moved { pub moves: Vec<Move>, /** Rows per table. */ pub counts: BTreeMap<String, BTreeSet<String>>, pub ids: Vec<Uuid> }

fn key_sql(p: &Place) -> String { format!("jsonb_build_array({})", p.key.iter().map(|k| format!("t.{k}")).collect::<Vec<_>>().join(", ")) }
/// Rows whose key is in `$n`, compared as text because keys mix ids and words.
/// Ids are read as whatever type the table has: most are uuids, runs and waiting mail are numbered.
fn with_key(table: &str, key: &[String], n: usize) -> String {
    if key == ["id"] { return format!("t.id = any(array(select (jsonb_populate_record(null::{table}, jsonb_build_object('id', x->0))).id from unnest(${n}::jsonb[]) x))"); }
    format!("jsonb_build_array({}) = any(${n}::jsonb[])", key.iter().map(|k| format!("t.{k}")).collect::<Vec<_>>().join(", "))
}
fn holds(p: &Place) -> String { match p.holds { Holds::One => format!("t.{} = $1::uuid", p.col), Holds::List => format!("$1::uuid = any(t.{})", p.col), Holds::Json => format!("t.{}::text like '%' || $1::text || '%'", p.col) } }

/// How many rows point at the record, as whoever is asking sees it.
pub async fn count(tx: &mut Tx, places: &[Place], id: Uuid) -> Result<i64> {
    let mut n = 0; for p in places { n += sqlx::query_scalar::<_, i64>(&format!("select count(*) from {} t where t.org_id = cur_org() and {}", p.table, holds(p))).bind(id).fetch_one(&mut *tx.c).await?; } Ok(n)
}

/// Points everything at `into`. A row that would then say the same as another goes.
pub async fn repoint(tx: &mut Tx, places: &[Place], from: Uuid, into: Uuid) -> Result<Moved> {
    let mut out = Moved { moves: vec![], counts: BTreeMap::new(), ids: vec![] };
    for p in places {
        let (t, c) = (&p.table, &p.col); let k = key_sql(p);
        let mut done: Vec<Value> = vec![];
        // Outside ids stay tied to the merged record's job so that rolling that import back can't take the kept record.
        if t == "external_ids" {
            let rows: Vec<Value> = sqlx::query_scalar("with old as (select * from external_ids where org_id = cur_org() and object_id = $1 for update) update external_ids e set object_id = $2, job_id = null, alias = true from old where (e.org_id, e.source, e.external_type, e.external_id) = (old.org_id, old.source, old.external_type, old.external_id) returning jsonb_build_object('t', 'external_ids', 'ext', to_jsonb(old))").bind(from).bind(into).fetch_all(&mut *tx.c).await?;
            for r in &rows { out.counts.entry(t.clone()).or_default().insert(r["ext"]["external_id"].to_string()); } out.moves.extend(rows); continue;
        }
        match p.holds {
            Holds::One if !p.unique => {
                done = sqlx::query_scalar(&format!("update {t} t set {c} = $2 where t.org_id = cur_org() and t.{c} = $1 returning {k}")).bind(from).bind(into).fetch_all(&mut *tx.c).await?;
                if !done.is_empty() { out.moves.push(json!({"t": t, "c": c, "key": p.key, "k": done})); }
            }
            Holds::One => {
                let rows: Vec<(Value, Value)> = sqlx::query_as(&format!("select {k}, to_jsonb(t) from {t} t where t.org_id = cur_org() and t.{c} = $1 for update")).bind(from).fetch_all(&mut *tx.c).await?;
                let mut moved = vec![];
                for (key, row) in rows {
                    sqlx::query("savepoint move").execute(&mut *tx.c).await?;
                    match sqlx::query_scalar::<_, Value>(&format!("update {t} t set {c} = $1 where t.org_id = cur_org() and {} returning {k}", with_key(t, &p.key, 2))).bind(into).bind(vec![key.clone()]).fetch_optional(&mut *tx.c).await {
                        Ok(new) => { sqlx::query("release savepoint move").execute(&mut *tx.c).await?; moved.extend(new); done.push(key); }
                        Err(sqlx::Error::Database(d)) if d.is_unique_violation() => {
                            sqlx::query("rollback to savepoint move").execute(&mut *tx.c).await?;
                            if t == "portal_people" { combine_logins(tx, from, into, &row, &mut out.moves).await?; }
                            sqlx::query(&format!("delete from {t} t where t.org_id = cur_org() and {}", with_key(t, &p.key, 1))).bind(vec![key.clone()]).execute(&mut *tx.c).await?;
                            out.moves.push(json!({"t": t, "gone": row})); done.push(key);
                        }
                        Err(e) => return Err(e.into()),
                    }
                }
                if !moved.is_empty() { out.moves.push(json!({"t": t, "c": c, "key": p.key, "k": moved})); }
            }
            Holds::List | Holds::Json => {
                let new = if p.holds == Holds::List { format!("array(select x from (select distinct on (y) y as x, n from (select case when x = $1::uuid then $2::uuid else x end as y, n from unnest(old.{c}) with ordinality u(x, n)) z order by y, n) w order by n)") } else { format!("merge_id(old.{c}, $1::text, $2::text)") };
                let on = p.key.iter().map(|k| format!("t.{k} = old.{k}")).collect::<Vec<_>>().join(" and ");
                let rows: Vec<(Value, Value, Value)> = sqlx::query_as(&format!("with old as (select t.* from {t} t where t.org_id = cur_org() and {} for update) update {t} t set {c} = {new} from old where {on} and t.org_id = cur_org() returning {k}, to_jsonb(old.{c}), to_jsonb(t.{c})", holds(p))).bind(from).bind(into).fetch_all(&mut *tx.c).await?;
                for (key, b, a) in rows { if a != b { out.moves.push(json!({"t": t, "c": c, "key": p.key, "k": [key], "b": b, "a": a})); done.push(key); } }
            }
        }
        if !done.is_empty() {
            if p.key == ["id"] { out.ids.extend(done.iter().filter_map(|k| k[0].as_str()?.parse::<Uuid>().ok())); }
            out.counts.entry(t.clone()).or_default().extend(done.iter().map(Value::to_string));
        }
    }
    Ok(out)
}
/// Someone who can sign in for both clients keeps everything either login allowed. No list of projects means all of them.
async fn combine_logins(tx: &mut Tx, from: Uuid, into: Uuid, lost: &Value, moves: &mut Vec<Move>) -> Result<()> {
    let user: Option<Uuid> = lost["user_id"].as_str().and_then(|s| s.parse().ok());
    let was: Value = sqlx::query_scalar("select to_jsonb(p) from portal_people p where company_id = $1 and user_id = $2 for update").bind(into).bind(user).fetch_one(&mut *tx.c).await?;
    // “All projects” of one client must not become all projects of both: spell out what each login covered.
    sqlx::query("with had as (select p.company_id, p.finance, p.decide, coalesce(p.project_ids, array(select id from projects where company_id = p.company_id and deleted_at is null)) as ids, p.project_ids is null as every from portal_people p where p.user_id = $1 and p.company_id in ($2, $3))
        update portal_people p set finance = (select bool_or(finance) from had), decide = (select bool_or(decide) from had), project_ids = case when (select bool_and(every) from had) then null else array(select distinct x from had, unnest(ids) x) end where p.user_id = $1 and p.company_id = $3").bind(user).bind(from).bind(into).execute(&mut *tx.c).await?;
    moves.push(json!({"t": "portal_people", "login": was})); Ok(())
}

/// Puts back what [`repoint`] did, newest first. Returns how many places had been changed since and were left alone.
pub async fn revert(tx: &mut Tx, moves: &[Move], from: Uuid, into: Uuid, at: chrono::DateTime<chrono::Utc>) -> Result<i64> {
    let mut left = 0;
    for m in moves.iter().rev() {
        // Names come from our own record of the merge, but are checked all the same before they become SQL.
        let word = |v: &Value| v.as_str().filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).map(String::from).ok_or_else(|| anyhow::anyhow!("bad move {m}"));
        let t = word(&m["t"])?;
        if let Some(e) = m.get("ext") {
            let n = sqlx::query("update external_ids e set object_id = $2, job_id = (select id from import_jobs where id = o.job_id), alias = o.alias from jsonb_populate_record(null::external_ids, $1) o where (e.org_id, e.source, e.external_type, e.external_id) = (cur_org(), o.source, o.external_type, o.external_id) and e.object_id = $3").bind(e).bind(from).bind(into).execute(&mut *tx.c).await?.rows_affected();
            left += i64::from(n == 0); continue;
        }
        if let Some(row) = m.get("gone") { sqlx::query(&format!("insert into {t} select * from jsonb_populate_record(null::{t}, $1) on conflict do nothing")).bind(row).execute(&mut *tx.c).await?; continue; }
        if let Some(p) = m.get("login") { sqlx::query("update portal_people p set finance = o.finance, decide = o.decide, project_ids = o.project_ids from jsonb_populate_record(null::portal_people, $1) o where p.user_id = o.user_id and p.company_id = o.company_id").bind(p).execute(&mut *tx.c).await?; continue; }
        let c = word(&m["c"])?; let key: Vec<String> = m["key"].as_array().into_iter().flatten().map(&word).collect::<Result<_, _>>()?;
        let ks: Vec<Value> = m["k"].as_array().cloned().unwrap_or_default(); let n = ks.len() as i64;
        let done = if m.get("a").is_some() {
            let n = sqlx::query(&format!("update {t} t set {c} = (jsonb_populate_record(null::{t}, jsonb_build_object('{c}', $2::jsonb))).{c} where t.org_id = cur_org() and {} and to_jsonb(t.{c}) = $3", with_key(&t, &key, 1))).bind(&ks).bind(&m["b"]).bind(&m["a"]).execute(&mut *tx.c).await?.rows_affected();
            // Edited since. If the kept record wasn't in there before, every mention of it came from the merge.
            if n == 0 && m["b"].is_object() && !m["b"].to_string().contains(&into.to_string()) { sqlx::query(&format!("update {t} t set {c} = merge_id(t.{c}, $2::text, $3::text) where t.org_id = cur_org() and {}", with_key(&t, &key, 1))).bind(&ks).bind(into).bind(from).execute(&mut *tx.c).await?.rows_affected() } else { n }
        } else {
            // What was invoiced to the kept client since is part of that invoice and stays with it.
            let keep = match (t.as_str(), c.as_str()) { ("documents", "company_id") => format!(" and (not ({ISSUED}) or t.kept_company is not null)"), ("documents", "contact_id") => format!(" and (not ({ISSUED}) or t.kept_contact is not null)"), ("time_entries" | "expenses", _) => " and not exists (select 1 from document_lines l join documents d on d.id = l.document_id where l.id = t.document_line_id and d.created_at > $4)".into(), _ => String::new() };
            sqlx::query(&format!("update {t} t set {c} = $2 where t.org_id = cur_org() and {} and t.{c} = $3 and $4::timestamptz is not null{keep}", with_key(&t, &key, 1))).bind(&ks).bind(from).bind(into).bind(at).execute(&mut *tx.c).await?.rows_affected()
        } as i64;
        left += n - done;
    }
    Ok(left)
}
