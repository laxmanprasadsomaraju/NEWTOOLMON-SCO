//! Documents that repeat on a schedule.
use super::{convert::id_of, lines, recur::next_date, util::*};
use crate::{ctx::Tx, crud, error::{Error, Result, bad, field}};
use chrono::{Datelike, NaiveDate, Utc};
use keystead_core::caps::{Access, Module};
use serde_json::{Value, json};
use uuid::Uuid;

pub async fn before_write(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    if after(b, old, "kind") != "document" { return Ok(()); }
    tx.who.need(Module::Finance, Access::Write)?; // recurring rules are otherwise open to everyone who works on boards
    let Some(on) = date(after(b, old, "next_run")) else { return field("next_run", "Choose the first date") };
    let mut rule = after(b, old, "rrule").clone();
    if !rule.is_object() { return field("rrule", "Describe how often it repeats"); }
    // Pin the day, or a rule for the 31st would slide to the 28th after its first February.
    if rule["freq"] == "monthly" && rule["day"].is_null() { rule["day"] = json!(on.day()); b.insert("rrule".into(), rule.clone()); }
    if let Err(e) = next_date(&rule, on) { return field("rrule", e); }
    let active = after(b, old, "active") != &Value::Bool(false);
    if active && (old.is_none() || changes(b, old, "next_run") || changes(b, old, "active")) && (org(tx).await?.today - on).num_days() > 31 { return field("next_run", "The next date is too far in the past"); }
    if old.is_none() || changes(b, old, "template") {
        // Try it for real and take it back: the only check that can't disagree with the actual run.
        let template = after(b, old, "template").clone();
        sqlx::query("savepoint trial").execute(&mut *tx.c).await?;
        let r = Box::pin(make(tx, &template, on, None)).await;
        sqlx::query("rollback to savepoint trial").execute(&mut *tx.c).await?;
        if let Err(e) = r { let (status, _, message, f) = e.parts(); return if status.is_server_error() { Err(e) } else { field(&format!("template{}", f.map(|f| format!(".{f}")).unwrap_or_default()), message) }; }
    }
    Ok(())
}

/// Template: document fields plus `lines`, and `issue: true` to send it out of draft at once.
async fn make(tx: &mut Tx, template: &Value, on: NaiveDate, owner: Option<Uuid>) -> Result<Uuid> {
    let Some(t) = template.as_object() else { return bad("The template must be an object") };
    let mut b: Body = t.iter().filter(|(k, _)| matches!(k.as_str(), "kind" | "title" | "company_id" | "contact_id" | "project_id" | "deal_id" | "currency" | "discount_pct" | "intro" | "terms" | "reference" | "owner_id")).map(|(k, v)| (k.clone(), v.clone())).collect();
    b.insert("issue_date".into(), json!(on)); if !b.contains_key("owner_id") { b.insert("owner_id".into(), json!(owner)); }
    let r = crud::resource("documents")?;
    let doc = id_of(&crud::insert(tx, r, Value::Object(b)).await?)?;
    let rows = t.get("lines").and_then(Value::as_array).filter(|l| !l.is_empty()).ok_or_else(|| Error::Field { field: "lines".into(), message: "Add at least one line".into() })?;
    lines::replace(tx, doc, rows.iter().cloned().map(|mut l| { if let Some(o) = l.as_object_mut() { o.shift_remove("id"); } l }).collect()).await?;
    super::orders::attach(tx, doc).await?;
    if t.get("issue") == Some(&Value::Bool(true)) {
        // What needs approval asks for it instead of going out.
        let d = super::documents::load(tx, doc).await?; let to = if !super::approval::open_reasons(tx, &d).await?.is_empty() { "pending_approval" } else if d.kind == "bill" { "received" } else { "sent" };
        crud::update(tx, r, doc, json!({"status": to})).await?;
    }
    Ok(doc)
}

/// Produces the next document of a rule if it is due. Creating it and moving `next_run` on commit together, so a crash can neither skip nor repeat one.
pub async fn run(tx: &mut Tx, rule: Uuid) -> Result<Option<Uuid>> {
    type Row = (String, Value, Value, NaiveDate, Option<NaiveDate>, i32, Option<Uuid>);
    let row: Option<Row> = sqlx::query_as("select name, template, rrule, next_run, end_date, runs, created_by from recurring_rules where id = $1 and kind = 'document' and active and deleted_at is null and next_run <= org_today() for update skip locked").bind(rule).fetch_optional(&mut *tx.c).await?;
    let Some((name, template, rrule, on, end, runs, owner)) = row else { return Ok(None) };
    // It waits while the agent that set it up may not act, and catches up when it may again.
    if crate::agents::later::stopped(tx, "recurring_rules", rule).await? { return Ok(None); }
    if end.is_some_and(|e| on > e) { system_update(tx, "recurring_rules", rule, json!({"active": false})).await?; return Ok(None); }
    let doc = make(tx, &template, on, owner).await?;
    let next = next_date(&rrule, on).map_err(Error::Bad)?;
    system_update(tx, "recurring_rules", rule, json!({"next_run": next, "runs": runs + 1, "last_run_at": Utc::now(), "active": end.is_none_or(|e| next <= e)})).await?;
    if let Some(u) = owner { notify(tx, u, "document", &format!("{name}: a new document was created"), None, ("document", doc), &format!("/documents/{doc}")).await?; }
    Ok(Some(doc))
}
/// Pauses a rule that can't succeed and tells its owner why, rather than retrying forever.
pub async fn pause(tx: &mut Tx, rule: Uuid, why: &str) -> Result<()> {
    let (name, owner): (String, Option<Uuid>) = sqlx::query_as("select name, created_by from recurring_rules where id = $1 for update").bind(rule).fetch_one(&mut *tx.c).await?;
    system_update(tx, "recurring_rules", rule, json!({"active": false})).await?;
    if let Some(u) = owner { notify(tx, u, "document", &format!("{name} was paused"), Some(why), ("recurring_rule", rule), "/documents?tab=recurring").await?; }
    Ok(())
}
