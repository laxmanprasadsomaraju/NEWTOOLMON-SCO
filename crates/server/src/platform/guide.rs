//! Finding your way: what is still to be set up, and how each page and each whole job works. The texts are the ones people read
//! in the app, so an assistant explains the product in the same words.
use crate::ctx::{App, Ctx};
use crate::error::Result;
use axum::{Json, Router, extract::Query, routing::get};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::LazyLock;

pub fn routes() -> Router<App> { Router::new().route("/setup", get(setup)).route("/guides", get(guides)) }

/// (key, the question in SQL that ticks it off). Steps are judged by what exists, never by what somebody clicked.
const ORG: &[(&str, &str)] = &[
    ("company", "exists(select 1 from events where object_type = 'org' and verb = 'updated')"),
    ("details", "exists(select 1 from orgs where id = cur_org() and settings->'branding'->>'bank_details' <> '' and settings->'branding' ? 'address')"),
    ("people", "(select count(*) from memberships where active) > 1 or exists(select 1 from invites)"),
    ("access", "exists(select 1 from access_bundles where deleted_at is null)"),
    ("boards", "exists(select 1 from boards where deleted_at is null)"),
    ("import", "exists(select 1 from import_jobs where status = 'done')"),
    ("rates", "exists(select 1 from people_profiles where bill_rate > 0) or exists(select 1 from job_levels where bill_rate > 0 and deleted_at is null) or exists(select 1 from rate_cards where deleted_at is null)"),
    ("clients", "exists(select 1 from companies where deleted_at is null)"),
    ("project", "exists(select 1 from projects where deleted_at is null)"),
    ("signing", "exists(select 1 from agreement_templates where deleted_at is null) or exists(select 1 from agreements where deleted_at is null)"),
    ("automate", "exists(select 1 from automations where deleted_at is null)"),
    ("alerts", "exists(select 1 from alerts where deleted_at is null)"),
    ("duplicates", "exists(select 1 from merges) or exists(select 1 from duplicate_pairs where dismissed_at is not null)"),
    ("protection", "exists(select 1 from org_security where session_hours is not null or idle_minutes is not null or cardinality(ip_ranges) > 0) or exists(select 1 from sso_connections where enabled)"),
    ("dashboard", "exists(select 1 from dashboards where deleted_at is null)"),
    ("two_factor", "exists(select 1 from users where id = cur_user() and mfa)"),
];
const MINE: &[(&str, &str)] = &[
    ("two_factor", "exists(select 1 from users where id = cur_user() and mfa)"),
    ("time", "exists(select 1 from time_entries where user_id = cur_user() and deleted_at is null)"),
    ("comment", "exists(select 1 from updates where created_by = cur_user())"),
    ("notifications", "exists(select 1 from users where id = cur_user() and settings ? 'notifications')"),
    ("tools", "exists(select 1 from api_tokens where user_id = cur_user())"),
];
async fn setup(ctx: Ctx) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    let mut lists = [Value::Null, Value::Null];
    for (n, steps) in [ORG, MINE].into_iter().enumerate() {
        if n == 0 && ctx.who.admin().is_err() { continue; }
        let sql = format!("select array[{}]", steps.iter().map(|s| format!("coalesce(({}), false)", s.1)).collect::<Vec<_>>().join(", "));
        let done: Vec<bool> = sqlx::query_scalar(&sql).fetch_one(&mut *tx.c).await?;
        let mut all: Vec<Value> = steps.iter().zip(done).map(|(s, d)| json!({"key": s.0, "done": d})).collect();
        if n == 0 { all.push(json!({"key": "email", "done": ctx.app.cfg.smtp_url.is_some()})); }
        lists[n] = json!(all);
    }
    let [org, mine] = lists; Ok(Json(json!({"org": org, "mine": mine})))
}

static PAGES: LazyLock<Value> = LazyLock::new(|| serde_json::from_str(include_str!("../../../../apps/web/src/content/guides.json")).expect("guides.json is valid"));
static CASES: LazyLock<Vec<Value>> = LazyLock::new(|| serde_json::from_str(include_str!("../../../../apps/web/src/content/use-cases.json")).expect("use-cases.json is valid"));
#[derive(Deserialize)] struct Ask { #[serde(default)] q: String }
/// Every word has to be somewhere; words in the title count most.
fn score(words: &[String], title: &str, rest: &str) -> Option<usize> {
    let (t, r) = (title.to_lowercase(), rest.to_lowercase());
    words.iter().map(|w| if t.contains(w.as_str()) { Some(3) } else if r.contains(w.as_str()) { Some(1) } else { None }).sum()
}
fn search(q: &str) -> Vec<Value> {
    let words: Vec<String> = q.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 2 && !matches!(*w, "how" | "the" | "and" | "for" | "can" | "does" | "with")).map(Into::into).collect();
    let mut hits: Vec<(usize, Value)> = Vec::new();
    for c in CASES.iter() { if let Some(s) = score(&words, c["title"].as_str().unwrap_or(""), &c.to_string()) { let mut c = c.clone(); c["kind"] = json!("use_case"); c["url"] = json!(format!("/help/how-to/{}", c["id"].as_str().unwrap_or(""))); hits.push((s * 2 + 1, c)); } }
    for (page, g) in PAGES.as_object().into_iter().flatten() { if let Some(s) = score(&words, g["title"].as_str().unwrap_or(""), &g.to_string()) { hits.push((s * 2, json!({"kind": "page", "page": page, "title": g["title"], "what": g["what"], "steps": g["steps"]}))); } }
    hits.sort_by_key(|h| std::cmp::Reverse(h.0)); hits.into_iter().map(|h| h.1).take(if words.is_empty() { 200 } else { 8 }).collect()
}
async fn guides(_: Ctx, Query(a): Query<Ask>) -> Json<Value> { Json(json!({"data": search(&a.q)})) }

#[cfg(test)]
mod tests {
    use super::*;
    /// A guide that points at a button which no longer exists is worse than none.
    #[test] fn guides_point_at_real_controls_and_real_use_cases() {
        let map: Vec<Value> = serde_json::from_str(include_str!("../ui-map.json")).unwrap(); let kind = |id: &str| map.iter().find(|c| c["id"] == id).map(|c| c["kind"].as_str().unwrap().to_string());
        let mut bad = Vec::new();
        for (page, g) in PAGES.as_object().unwrap() {
            for s in g["steps"].as_array().unwrap() { if let Some(id) = s["at"].as_str() { // The search box of a list of choices is named after the list.
                let tab = id.rsplit_once('.').is_some_and(|(p, last)| match kind(p).as_deref() { Some("tabs") => true, Some("choice") => last == "search", _ => false }); if kind(id).is_none() && !tab && !id.starts_with("shell.") && !id.starts_with("nav.") { bad.push(format!("{page}: {id}")); } } }
            for c in g["cases"].as_array().unwrap() { if !CASES.iter().any(|x| x["id"] == *c) { bad.push(format!("{page}: use case {c}")); } }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }
    #[test] fn answers_how_to_questions() { assert_eq!(search("log time")[0]["title"].as_str().map(|t| t.to_lowercase().contains("time")), Some(true)); assert!(search("zebra crossing").is_empty()); assert!(search("").len() > 40); }
}
