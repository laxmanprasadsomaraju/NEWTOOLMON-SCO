//! Which documents somebody has to approve before they count, and who.
//!
//! The rules are looked at when a document leaves draft, whoever or whatever moves it, so no other way out needs to know them.
//! Reasons name the rule and never the document's own cost or margin.
use super::{caps, documents::{Doc, KINDS, noun}, util::*};
use crate::{ctx::{App, Ctx, Tx, Who}, error::{Error, Result, field}};
use axum::{Json, Router, extract::Path, routing::get};
use chrono::NaiveDate;
use keystead_core::{caps::{Access, Module}, money};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/approvals", get(mine_h)).route("/approvals/stand-ins", get(stand_ins_h).put(stand_in_h)).route("/approval-rules/{id}/check", get(try_h)) }

#[derive(Debug, Clone, sqlx::FromRow)] struct Rule { id: Uuid, name: String, kinds: Vec<String>, company_id: Option<Uuid>, discount_over: Option<Decimal>, margin_under: Option<Decimal>, total_over: Option<Decimal>, steps: Value }
#[derive(Debug, Clone, Deserialize)] struct Step { #[serde(default)] approver_ids: Vec<Uuid>, #[serde(default)] need: Need }
#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)] #[serde(rename_all = "snake_case")] enum Need { All, #[default] Any }
/// One thing that has to be signed off.
#[derive(Debug, Clone)] pub struct Reason { rule: Option<Uuid>, kind: Option<&'static str>, pub text: String, steps: Vec<Step> }

fn steps(v: &Value) -> Vec<Step> { serde_json::from_value(v.clone()).unwrap_or_default() }
const ABLE: &str = "select m.user_id from memberships m where m.org_id = cur_org() and m.active and (m.role in ('owner','admin','manager') or (m.grants || m.bundle_grants) && '{finance:read,finance:write}')";
/// People who may see documents and so may be asked about one.
pub async fn able(tx: &mut Tx, ids: &[Uuid]) -> Result<bool> { let n: i64 = sqlx::query_scalar(&format!("select count(*) from ({ABLE}) x where user_id = any($1)")).bind(ids).fetch_one(&mut *tx.c).await?; Ok(n == ids.iter().collect::<std::collections::BTreeSet<_>>().len() as i64) }

fn manage(tx: &Tx) -> Result<()> { if tx.who.manages() || tx.who.system { Ok(()) } else { Err(Error::Forbidden("Only managers decide what needs approval".into())) } }
pub async fn rule_rules(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    manage(tx)?; if old.is_none() { b.retain(|k, v| !(v.is_null() && matches!(k.as_str(), "active" | "kinds" | "steps"))); }
    if text(b, "name").is_some_and(|n| n.trim().is_empty()) { return field("name", "Give the rule a name"); }
    range(b, "discount_over", 0, 100)?; range(b, "margin_under", -1000, 100)?; range(b, "total_over", 0, 999_999_999_999)?; range(b, "remind_days", 1, 60)?;
    if let Some(k) = b.get("kinds").and_then(Value::as_array) && k.iter().any(|k| !k.as_str().is_some_and(|k| KINDS.contains(&k))) { return field("kinds", format!("Choose from {}", KINDS.join(", "))); }
    if let Some(s) = b.get("steps") {
        let Ok(all) = serde_json::from_value::<Vec<Step>>(s.clone()) else { return field("steps", "Give steps like [{\"approver_ids\": [], \"need\": \"any\"}]") };
        if all.is_empty() || all.len() > 5 { return field("steps", "A rule has one to five steps"); }
        for s in &all { if s.approver_ids.len() > 20 { return field("steps", "Name at most 20 people in a step"); }
        if !able(tx, &s.approver_ids).await? { return field("steps", "Approvers need access to finance"); } }
        b.insert("steps".into(), all.iter().map(|s| json!({"approver_ids": s.approver_ids, "need": if s.need == Need::All { "all" } else { "any" }})).collect());
    }
    Ok(())
}
pub fn before_delete(tx: &Tx) -> Result<()> { manage(tx) }

/// Discounts given: on lines, on the whole, and on offers also as lines that take something off.
async fn discount(tx: &mut Tx, d: &Doc) -> Result<Decimal> {
    let (full, off): (Decimal, Decimal) = sqlx::query_as("select coalesce(sum(round(quantity * unit_price, 2)) filter (where quantity * unit_price > 0), 0), coalesce(sum(round(quantity * unit_price, 2) - amount * (100 - $2) / 100) filter (where quantity * unit_price > 0), 0) - coalesce(sum(amount) filter (where amount < 0 and source_line_id is null and $3), 0) from document_lines where document_id = $1 and deleted_at is null and (not optional or selected)")
        .bind(d.id).bind(d.discount_pct).bind(matches!(d.kind.as_str(), "quote" | "order" | "contract")).fetch_one(&mut *tx.c).await?;
    Ok(if full <= Decimal::ZERO { Decimal::ZERO } else { off / full * Decimal::ONE_HUNDRED })
}
impl Rule {
    fn holds(&self, d: &Doc, discount: Decimal) -> bool {
        // Something sold for nothing that costs something has the worst margin there is.
        let margin = if d.subtotal > Decimal::ZERO { (d.subtotal - d.cost_total) / d.subtotal * Decimal::ONE_HUNDRED } else if d.cost_total > Decimal::ZERO { Decimal::from(-1000) } else { Decimal::ONE_HUNDRED };
        (self.kinds.is_empty() || self.kinds.contains(&d.kind)) && self.company_id.is_none_or(|c| d.company_id == Some(c)) && self.discount_over.is_none_or(|x| discount > x) && self.margin_under.is_none_or(|x| margin < x)
            && self.total_over.is_none_or(|x| money::to_base(d.subtotal, d.fx_rate).unwrap_or(d.subtotal) > x)
    }
}
/// Everything about this document that needs somebody's approval, satisfied or not.
/// Read past what the caller may see: a rule somebody doesn't know of holds for their document all the same.
pub async fn reasons(tx: &mut Tx, d: &Doc) -> Result<Vec<Reason>> {
    let rules: Vec<Rule> = sqlx::query_as("select id, name, kinds, company_id, discount_over, margin_under, total_over, steps from document_rules($1)").bind(d.id).fetch_all(&mut *tx.c).await?;
    let mut out = vec![]; if !rules.is_empty() { let off = discount(tx, d).await?; out.extend(rules.into_iter().filter(|r| r.holds(d, off)).map(|r| Reason { rule: Some(r.id), kind: None, steps: steps(&r.steps), text: r.name })); }
    if caps::excess(tx, d, false).await?.iter().any(|x| x.project.cap.cap_then == "approval") { out.push(Reason { rule: None, kind: Some("over_cap"), text: "It goes over an agreed maximum".into(), steps: vec![Step { approver_ids: vec![], need: Need::Any }] }); }
    Ok(out)
}
/// What still has to be approved.
pub async fn open_reasons(tx: &mut Tx, d: &Doc) -> Result<Vec<Reason>> {
    let all = reasons(tx, d).await?; if all.is_empty() { return Ok(all); }
    let done: Vec<(Option<Uuid>, Option<String>)> = sqlx::query_as("select rule_id, reason from approvals where object_type = 'document' and object_id = $1 and deleted_at is null group by 1, 2 having bool_or(status = 'approved') and bool_and(status = 'approved')").bind(d.id).fetch_all(&mut *tx.c).await?;
    Ok(all.into_iter().filter(|r| !done.iter().any(|x| x.0 == r.rule && x.1.as_deref() == r.kind)).collect())
}
/// Keeps a document in until everybody who has to has agreed. What a manager brings in from another system comes as it was there.
pub async fn gate(tx: &mut Tx, d: &Doc) -> Result<()> {
    if tx.who.source == "import" && tx.who.manages() && sqlx::query_scalar("select exists (select 1 from events where object_type = 'document' and object_id = $1 and verb = 'created' and source = 'import')").bind(d.id).fetch_one(&mut *tx.c).await? { return Ok(()); }
    let open = open_reasons(tx, d).await?; if open.is_empty() { return Ok(()); }
    Err(Error::Conflict(format!("This has to be approved first: {}. Request approval.", open.iter().map(|r| r.text.as_str()).collect::<Vec<_>>().join("; "))))
}
/// Whether somebody without an account may look at it: not while it waits for a yes.
pub async fn private(tx: &mut Tx, doc: Uuid) -> Result<bool> { let d = super::documents::peek(tx, doc).await?; Ok(matches!(d.status.as_str(), "draft" | "pending_approval" | "approved") && !open_reasons(tx, &d).await?.is_empty()) }

/// Who is asked in a step: (who decides, for whom). Never the author, the owner or whoever asks.
async fn people(tx: &mut Tx, s: &Step, not: &[Uuid]) -> Result<(Vec<(Uuid, Option<Uuid>)>, bool)> {
    // Whoever is away hands over to their stand-in, unless that person may not decide either.
    let ask = |who: &str| format!("with able as ({ABLE}), who as ({who}), x as (select user_id, stand_in_of(user_id) as s from who),
        y as (select case when s is not null and s <> all($1) and stand_in_of(s) is null and s in (select user_id from able) then s else user_id end as a, user_id from x) select distinct on (a) a, nullif(user_id, a) from y order by a, user_id <> a");
    let managers = "select user_id from memberships where org_id = cur_org() and active and role in ('owner','admin','manager') and user_id <> all($1)";
    if !s.approver_ids.is_empty() {
        let got: Vec<(Uuid, Option<Uuid>)> = sqlx::query_as(&ask("select user_id from able where user_id = any($2) and user_id <> all($1)")).bind(not).bind(&s.approver_ids).fetch_all(&mut *tx.c).await?;
        if !got.is_empty() { return Ok((got, s.need == Need::All)); }
    }
    let got: Vec<(Uuid, Option<Uuid>)> = sqlx::query_as(&ask(managers)).bind(not).fetch_all(&mut *tx.c).await?;
    if got.is_empty() { return Err(Error::Conflict("Nobody else can approve this. Name somebody in the rule who didn’t write it.".into())); }
    Ok((got, false))
}
async fn tell(tx: &mut Tx, d: &Doc, who: Uuid, instead: Option<Uuid>, body: Option<&str>, again: bool) -> Result<()> {
    let whom: Option<String> = match instead { Some(u) => sqlx::query_scalar("select name from users where id = $1").bind(u).fetch_optional(&mut *tx.c).await?, None => None };
    notify(tx, who, "approval", &format!("{}pprove {} {}{}", if again { "Still waiting: a" } else { "A" }, noun(&d.kind), d.name(), whom.map(|w| format!(" for {w}")).unwrap_or_default()), body, ("document", d.id), &format!("/documents/{}", d.id)).await
}
/// Asks everybody who has to agree and hasn't been asked. `named`: people somebody chose, who must all agree.
/// Without a rule and without a name, any one other manager will do.
pub async fn ask(tx: &mut Tx, d: &Doc, named: &[Uuid], note: Option<&str>) -> Result<()> {
    let live: Vec<(Option<Uuid>, Option<String>)> = sqlx::query_as("select distinct rule_id, reason from approvals where object_type = 'document' and object_id = $1 and deleted_at is null").bind(d.id).fetch_all(&mut *tx.c).await?;
    let mut not: Vec<Uuid> = [d.created_by, d.owner_id, tx.who.user].into_iter().flatten().collect(); not.sort(); not.dedup(); let mut any = !live.is_empty();
    if live.is_empty() { for u in named { put(tx, d, *u, None, None, None, 1, true, note).await?; any = true; } }
    for r in reasons(tx, d).await? {
        if live.iter().any(|x| x.0 == r.rule && x.1.as_deref() == r.kind) { continue; } any = true;
        for (i, s) in r.steps.iter().enumerate() { let (who, all) = people(tx, s, &not).await?; for (u, instead) in who { put(tx, d, u, instead, r.rule, r.kind, i as i32 + 1, all, note.or(Some(&r.text))).await?; } }
    }
    if any { return Ok(()); }
    let others: Vec<Uuid> = sqlx::query_scalar("select user_id from memberships where org_id = cur_org() and active and role in ('owner','admin','manager') and user_id is distinct from cur_user()").fetch_all(&mut *tx.c).await?;
    // A sole manager signs off their own work, as long as no rule asks for somebody else.
    for u in if others.is_empty() { tx.who.user.into_iter().collect() } else { others } { put(tx, d, u, None, None, None, 1, false, note).await?; }
    Ok(())
}
#[allow(clippy::too_many_arguments)]
async fn put(tx: &mut Tx, d: &Doc, who: Uuid, instead: Option<Uuid>, rule: Option<Uuid>, reason: Option<&str>, step: i32, all: bool, note: Option<&str>) -> Result<()> {
    let first = step == 1; let asked: bool = sqlx::query_scalar("select exists (select 1 from approvals where object_type = 'document' and object_id = $1 and approver_id = $2 and status = 'pending' and deleted_at is null)").bind(d.id).bind(who).fetch_one(&mut *tx.c).await?;
    sqlx::query("insert into approvals (object_type, object_id, approver_id, stand_in_for, required, note, rule_id, reason, step, status, told_at) values ('document', $1, $2, $3, $4, $5, $6, $7, $8, $9, case when $9 = 'pending' then now() end)").bind(d.id).bind(who).bind(instead).bind(all).bind(note.filter(|_| rule.is_none() && reason.is_none())).bind(rule).bind(reason).bind(step).bind(if first { "pending" } else { "waiting" }).execute(&mut *tx.c).await?;
    if first && !asked { tell(tx, d, who, instead, note, false).await?; } Ok(())
}
/// Records the caller's answer everywhere they were asked, and moves each question on to its next step. True once nothing is open.
pub async fn answer(tx: &mut Tx, d: &Doc, status: &str, note: Option<&str>) -> Result<bool> {
    let own = tx.who.user.is_some() && (tx.who.user == d.created_by || tx.who.user == d.owner_id);
    let n = sqlx::query("update approvals set status = $2, note = coalesce($3, note), decided_at = now() where object_type = 'document' and object_id = $1 and (approver_id = cur_user() or stand_in_for = cur_user()) and status = 'pending' and deleted_at is null and not ($4 and (rule_id is not null or reason is not null))").bind(d.id).bind(status).bind(note).bind(own).execute(&mut *tx.c).await?.rows_affected();
    if n == 0 { return Err(Error::Forbidden(if own { "Somebody else has to approve this".into() } else { "You aren't one of this document's approvers".into() })); }
    if status == "rejected" { return Ok(false); }
    loop {
        // A step is done once nobody who has to is missing and somebody said yes. Others who could have are no longer asked.
        let done: Vec<(Option<Uuid>, Option<String>, i32)> = sqlx::query_as("select rule_id, reason, step from approvals where object_type = 'document' and object_id = $1 and deleted_at is null and status <> 'waiting' group by 1, 2, 3 having bool_or(status = 'approved') and not bool_or(status = 'pending' and required)").bind(d.id).fetch_all(&mut *tx.c).await?; let mut moved = false;
        for (rule, reason, step) in done {
            sqlx::query("update approvals set deleted_at = now() where object_type = 'document' and object_id = $1 and rule_id is not distinct from $2 and reason is not distinct from $3 and step = $4 and status = 'pending' and deleted_at is null").bind(d.id).bind(rule).bind(&reason).bind(step).execute(&mut *tx.c).await?;
            let next: Vec<(Uuid, Option<Uuid>)> = sqlx::query_as("update approvals set status = 'pending', told_at = now() where object_type = 'document' and object_id = $1 and rule_id is not distinct from $2 and reason is not distinct from $3 and step = $4 and status = 'waiting' and deleted_at is null returning approver_id, stand_in_for").bind(d.id).bind(rule).bind(&reason).bind(step + 1).fetch_all(&mut *tx.c).await?;
            for (u, instead) in next { moved = true; tell(tx, d, u, instead, None, false).await?; }
        }
        if !moved { break; }
    }
    hand_over(tx, Some(d.id)).await?; settled(tx, d.id).await
}
pub async fn settled(tx: &mut Tx, doc: Uuid) -> Result<bool> { Ok(sqlx::query_scalar("select count(*) filter (where status in ('pending','waiting')) = 0 and count(*) filter (where status = 'approved') > 0 from approvals where object_type = 'document' and object_id = $1 and deleted_at is null").bind(doc).fetch_one(&mut *tx.c).await?) }

/// Questions waiting for somebody who is away go to whoever stands in. Either of them can answer afterwards.
async fn hand_over(tx: &mut Tx, doc: Option<Uuid>) -> Result<()> {
    let moved: Vec<(Uuid, Uuid, Uuid)> = sqlx::query_as(&format!("update approvals a set stand_in_for = a.approver_id, approver_id = stand_in_of(a.approver_id), told_at = now() from documents d where d.id = a.object_id and a.object_type = 'document' and a.status = 'pending' and a.deleted_at is null and a.stand_in_for is null and d.status = 'pending_approval' and d.deleted_at is null and ($1::uuid is null or d.id = $1)
        and stand_in_of(a.approver_id) in ({ABLE}) and stand_in_of(a.approver_id) is distinct from d.created_by and stand_in_of(a.approver_id) is distinct from d.owner_id and stand_in_of(stand_in_of(a.approver_id)) is null returning a.object_id, a.approver_id, a.stand_in_for")).bind(doc).fetch_all(&mut *tx.c).await?;
    for (doc, who, instead) in moved { let d = super::documents::peek(tx, doc).await?; tell(tx, &d, who, Some(instead), None, false).await?; }
    Ok(())
}
/// Hands over what waits for people who are away, and reminds those who haven't answered.
pub async fn run_due(app: &App) -> Result<usize> {
    let orgs: Vec<Uuid> = { let mut all = Tx::all_orgs(&app.pool).await?; sqlx::query_scalar("select distinct org_id from approvals where object_type = 'document' and status = 'pending' and deleted_at is null").fetch_all(&mut *all).await? }; let mut told = 0;
    for org in orgs {
        let r = async {
            let mut tx = Tx::begin(&app.pool, Who::system(org, "system")).await?; hand_over(&mut tx, None).await?;
            let late: Vec<(Uuid, Uuid, Option<Uuid>)> = sqlx::query_as("update approvals a set told_at = now() from documents d where d.id = a.object_id and a.object_type = 'document' and a.status = 'pending' and a.deleted_at is null and d.status = 'pending_approval' and d.deleted_at is null and a.told_at < now() - make_interval(days => case when a.reason is not null then 3 else (select remind_days from approval_rules r where r.id = a.rule_id) end) returning a.object_id, a.approver_id, a.stand_in_for").fetch_all(&mut *tx.c).await?;
            let mut seen = std::collections::BTreeSet::new(); for (doc, who, instead) in late { if seen.insert((doc, who)) { let d = super::documents::peek(&mut tx, doc).await?; tell(&mut tx, &d, who, instead, None, true).await?; } }
            tx.commit().await?; Ok::<_, Error>(seen.len())
        }.await;
        match r { Ok(n) => told += n, Err(e) => tracing::error!(%org, error = ?e, "reminding approvers failed") }
    }
    Ok(told)
}

/// For the document's page: what has to be approved, by whom, and whether that happened.
pub async fn state(tx: &mut Tx, d: &Doc) -> Result<Value> {
    if !matches!(d.status.as_str(), "draft" | "pending_approval" | "approved") { return Ok(json!({"needed": false, "reasons": []})); }
    let all = reasons(tx, d).await?; let open = open_reasons(tx, d).await?; let mut out = vec![];
    for r in &all {
        let mut said = vec![]; for s in &r.steps { let names: Vec<String> = sqlx::query_scalar("select name from users where id = any($1) order by name").bind(&s.approver_ids).fetch_all(&mut *tx.c).await?; said.push(json!({"people": names, "need": if s.need == Need::All { "all" } else { "any" }})); }
        out.push(json!({"rule_id": r.rule, "text": r.text, "steps": said, "done": !open.iter().any(|o| o.rule == r.rule && o.kind == r.kind)}));
    }
    Ok(json!({"needed": !open.is_empty(), "reasons": out}))
}
/// Documents waiting for the caller.
async fn mine_h(ctx: Ctx) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; if !(tx.who.manages() || tx.who.can(Module::Finance, Access::Read)) { return Ok(Json(json!({"total": 0, "data": []}))); }
    let rows: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', d.id, 'kind', d.kind, 'number', d.number, 'title', d.title, 'company_id', d.company_id, 'company_name', c.name, 'total', d.total, 'currency', d.currency, 'asked_by', coalesce(d.owner_id, d.created_by), 'since', a.since, 'instead_of', a.instead_of, 'note', a.note) from (select object_id, min(told_at) as since, min(u.name) filter (where stand_in_for is distinct from cur_user()) as instead_of, min(note) as note from approvals a left join users u on u.id = a.stand_in_for where object_type = 'document' and status = 'pending' and a.deleted_at is null and (approver_id = cur_user() or stand_in_for = cur_user()) group by 1) a join documents d on d.id = a.object_id left join companies c on c.id = d.company_id where d.status = 'pending_approval' and d.deleted_at is null order by a.since limit 200").fetch_all(&mut *tx.c).await?;
    Ok(Json(json!({"total": rows.len(), "data": rows})))
}
async fn stand_ins_h(ctx: Ctx) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Finance, Access::Read)?; let all = tx.who.manages();
    let rows: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('user_id', s.user_id, 'name', u.name, 'stand_in_id', s.stand_in_id, 'stand_in_name', i.name, 'start_date', s.start_date, 'end_date', s.end_date, 'now', stand_in_of(s.user_id) is not null) from stand_ins s join users u on u.id = s.user_id join users i on i.id = s.stand_in_id where s.deleted_at is null and ($1 or s.user_id = cur_user()) order by u.name").bind(all).fetch_all(&mut *tx.c).await?;
    Ok(Json(json!({"total": rows.len(), "data": rows})))
}
#[derive(Deserialize)] struct Put { user_id: Option<Uuid>, stand_in_id: Option<Uuid>, start_date: Option<NaiveDate>, end_date: Option<NaiveDate> }
/// Somebody's own stand-in; managers can set one for others. Nobody named takes it away.
async fn stand_in_h(ctx: Ctx, Json(b): Json<Put>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Finance, Access::Read)?; let user = b.user_id.unwrap_or(ctx.user); if user != ctx.user && !tx.who.manages() { return Err(Error::Forbidden("Only managers choose who stands in for somebody else".into())); }
    if b.end_date.is_some() && b.start_date.is_none() { return field("start_date", "Choose the first day too"); }
    if b.start_date.zip(b.end_date).is_some_and(|(a, z)| z < a) { return field("end_date", "The end can't be before the start"); }
    if let Some(s) = b.stand_in_id { if s == user { return field("stand_in_id", "Choose somebody else"); }
    if !able(&mut tx, &[user]).await? { return field("user_id", "Choose somebody who approves documents"); }
    if !able(&mut tx, &[s]).await? { return field("stand_in_id", "They need access to finance"); } }
    let had: Option<Uuid> = sqlx::query_scalar("update stand_ins set deleted_at = now() where user_id = $1 and deleted_at is null returning stand_in_id").bind(user).fetch_optional(&mut *tx.c).await?;
    if let Some(s) = b.stand_in_id { sqlx::query("insert into stand_ins (user_id, stand_in_id, start_date, end_date) values ($1, $2, $3, $4)").bind(user).bind(s).bind(b.start_date).bind(b.end_date).execute(&mut *tx.c).await?; }
    let name: String = sqlx::query_scalar("select name from users where id = $1").bind(user).fetch_one(&mut *tx.c).await?;
    crate::platform::audit(&mut tx, "updated", "user", user, &name, json!({"changes": {"stand_in": {"from": had, "to": b.stand_in_id}}})).await?;
    if let Some(s) = b.stand_in_id && s != ctx.user { notify(&mut tx, s, "approval", &format!("You stand in for {name}"), Some("Documents waiting for them come to you while they are away."), ("user", user), "/inbox?tab=approvals").await?; }
    tx.commit().await?; stand_ins_h(ctx).await
}
/// Which open documents a rule would catch, so nobody has to guess.
async fn try_h(ctx: Ctx, Path(rule): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need(Module::Finance, Access::Read)?;
    let r: Rule = sqlx::query_as("select id, name, kinds, company_id, discount_over, margin_under, total_over, steps from approval_rules where id = $1 and deleted_at is null").bind(rule).fetch_optional(&mut *tx.c).await?.ok_or_else(|| crate::error::not_found("approval rule"))?;
    let docs: Vec<Doc> = sqlx::query_as("select * from documents where deleted_at is null and status not in ('void') and (cardinality($1::text[]) = 0 or kind = any($1)) and ($2::uuid is null or company_id = $2) order by issue_date desc, created_at desc limit 200").bind(&r.kinds).bind(r.company_id).fetch_all(&mut *tx.c).await?; let looked = docs.len(); let mut hit = vec![];
    for d in docs { let off = discount(&mut tx, &d).await?; if r.holds(&d, off) { hit.push(json!({"id": d.id, "kind": d.kind, "number": d.number, "title": d.title, "status": d.status})); } }
    Ok(Json(json!({"looked_at": looked, "total": hit.len(), "data": hit.into_iter().take(20).collect::<Vec<_>>()})))
}
