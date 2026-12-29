//! Somebody leaves: one action that ends every way in and everything that works in their name, and hands on what the company still needs.
//!
//! [`cut`] is the only way access ends, whoever asks: the dialog, the older calls that switch off or remove, and the company's directory.
use super::{audit, become_who, handover, notify::{How, Notice, send}, org::{keep_an_owner, may_manage, remove_everywhere, target_role}, visible};
use crate::{boards::search::open_with, ctx::{App, Ctx, Tx, Who}, error::{Error, Result, field}, security::name_of};
use axum::{Json, Router, extract::Path, routing::get};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/org/members/{user_id}/leave", get(show).post(leave)) }

struct Kind { key: &'static str, label: &'static str,
    /// `id, title, note, object type, object id` of everything live, `$1` being the person. The object decides whether an admin may read the title.
    find: &'static str,
    /// Ends all of them except `$2`. None: they stay when nobody takes them.
    end: Option<&'static str>,
    /// Puts `$2` in the place of `$1` on `$3`.
    hand: Option<&'static str>,
    /// Goes to the colleague unless somebody says otherwise.
    by_default: bool }
/// What happens to things that belong to the company when nobody takes them.
fn without(key: &str) -> &'static str { match key {
    "reports" => "Still sent, unless they are private", "automations" => "Keep running, but can't add or change records", "recurring" => "Tasks stop at their next date, invoices go on", "forms" => "Stay open",
    "webhooks" => "Switched off", _ => "End" } }
const KINDS: &[Kind] = &[
    Kind { key: "sessions", label: "Signed in", by_default: false, hand: None, find: "select id, null::text, null::text, null::text, null::uuid from sessions where user_id = $1 and org_id = cur_org() and expires_at > now()",
        end: Some("delete from sessions where user_id = $1 and org_id = cur_org() and id <> all($2)") },
    Kind { key: "tokens", label: "Access tokens", by_default: false, hand: None, find: "select id, name, null, null, null::uuid from api_tokens where user_id = $1 and org_id = cur_org() and revoked_at is null and agent_id is null and coalesce(expires_at > now(), true)",
        end: Some("update api_tokens set revoked_at = now() where user_id = $1 and org_id = cur_org() and revoked_at is null and id <> all($2)") },
    Kind { key: "agents", label: "Agents and their keys", by_default: false, hand: None, find: "select id, name, null, null, null::uuid from agents where user_id = $1 and status <> 'ended' and deleted_at is null",
        end: Some("update agents set status = 'ended' where user_id = $1 and status <> 'ended' and id <> all($2)") },
    Kind { key: "calendar_feeds", label: "Calendar addresses", by_default: false, hand: None, find: "select id, null, null, null, null::uuid from calendar_feeds where user_id = $1 and deleted_at is null",
        end: Some("delete from calendar_feeds where user_id = $1 and id <> all($2)") },
    Kind { key: "booking_links", label: "Booking pages", by_default: false, hand: None, find: "select id, name, null, null, null::uuid from booking_links where user_id = $1 and enabled and deleted_at is null",
        end: Some("update booking_links set enabled = false, deleted_at = now() where user_id = $1 and deleted_at is null and id <> all($2)") },
    Kind { key: "calendars", label: "Connected calendars", by_default: false, hand: None, find: "select id, name, null, null, null::uuid from calendar_sources where user_id = $1 and deleted_at is null",
        end: Some("delete from calendar_sources where user_id = $1 and id <> all($2)") },
    Kind { key: "mailboxes", label: "Connected mailboxes", by_default: false, hand: None, find: "select id, email, null, null, null::uuid from mailboxes where user_id = $1",
        end: Some("delete from mailboxes where user_id = $1 and id <> all($2)") },
    Kind { key: "ai", label: "Their own AI key", by_default: false, hand: None, find: "select id, provider, null, null, null::uuid from ai_connections where user_id = $1 and deleted_at is null",
        end: Some("delete from ai_connections where user_id = $1 and id <> all($2)") },
    Kind { key: "onboarding", label: "Their own onboarding", by_default: false, hand: None, find: "select id, null, null, null, null::uuid from onboarding_journeys where user_id = $1 and purpose <> 'leaving' and status in ('active','paused') and deleted_at is null",
        end: Some("update onboarding_journeys set status = 'ended', ended_on = org_today(), why = 'They left' where user_id = $1 and purpose <> 'leaving' and status in ('active','paused') and id <> all($2)") },
    Kind { key: "invites", label: "Invitations they sent", by_default: false, hand: None, find: "select id, email, null, null, null::uuid from invites where invited_by = $1 and org_id = cur_org() and accepted_at is null and expires_at > now()",
        end: Some("delete from invites where invited_by = $1 and org_id = cur_org() and accepted_at is null and id <> all($2)") },
    // The address of a link stays the same when a colleague takes it, so whoever leaves still knows it. That has to be a choice.
    Kind { key: "links", label: "Public links", by_default: false, find: "select id, null, case when expires_at is null then 'No end date' else 'Until ' || expires_at::date end, object_type, object_id from share_links where created_by = $1 and deleted_at is null and coalesce(expires_at > now(), true)",
        end: Some("update share_links set deleted_at = now() where created_by = $1 and deleted_at is null and id <> all($2)"), hand: Some("update share_links set created_by = $2 where created_by = $1 and id = any($3)") },
    Kind { key: "agreement_forms", label: "Public agreement forms", by_default: false, find: "select template_id, t.name, null, 'agreement_template', template_id from agreement_form_links f join agreement_templates t on t.id = f.template_id where f.run_as = $1",
        end: Some("delete from agreement_form_links where run_as = $1 and template_id <> all($2)"), hand: Some("update agreement_form_links set run_as = $2 where run_as = $1 and template_id = any($3)") },
    Kind { key: "webhooks", label: "Webhooks", by_default: false, find: "select id, substring(url from '^https?://([^/:?#]+)'), null, null, null::uuid from webhooks where created_by = $1 and active and deleted_at is null",
        end: Some("update webhooks set active = false where created_by = $1 and active and id <> all($2)"), hand: Some("update webhooks set created_by = $2 where created_by = $1 and id = any($3)") },
    Kind { key: "schedules", label: "Dashboards they send by email", by_default: true, find: "select id, null, case when outside <> '{}' then 'Also to ' || array_to_string(outside, ', ') end, 'dashboard', dashboard_id from dashboard_schedules where user_id = $1 and enabled and deleted_at is null",
        end: Some("update dashboard_schedules set enabled = false where user_id = $1 and enabled and id <> all($2)"), hand: Some("update dashboard_schedules set user_id = $2 where user_id = $1 and id = any($3)") },
    Kind { key: "alerts", label: "Alerts", by_default: true, find: "select id, name, null, 'alert', id from alerts where owner_id = $1 and enabled and deleted_at is null",
        end: Some("update alerts set enabled = false where owner_id = $1 and enabled and id <> all($2)"), hand: Some("update alerts set owner_id = $2 where owner_id = $1 and id = any($3)") },
    Kind { key: "reports", label: "Reports sent by email", by_default: true, find: "select id, name, null, 'saved_report', id from saved_reports where created_by = $1 and every <> 'never' and deleted_at is null", end: None, hand: Some("update saved_reports set created_by = $2 where created_by = $1 and id = any($3)") },
    Kind { key: "automations", label: "Automations", by_default: true, find: "select id, name, null, 'automation', id from automations where run_as = $1 and enabled and deleted_at is null", end: None, hand: Some("update automations set run_as = $2, agent_id = null where run_as = $1 and id = any($3)") },
    Kind { key: "recurring", label: "Recurring tasks and invoices", by_default: true, find: "select id, name, null, null, null::uuid from recurring_rules where created_by = $1 and active and deleted_at is null", end: None, hand: Some("update recurring_rules set created_by = $2 where created_by = $1 and id = any($3)") },
    Kind { key: "forms", label: "Public forms on boards", by_default: true, find: "select id, title, null, 'board', board_id from forms where created_by = $1 and active and deleted_at is null", end: None, hand: Some("update forms set created_by = $2 where created_by = $1 and id = any($3)") },
];

type Found = (Uuid, Option<String>, Option<String>, Option<String>, Option<Uuid>);
async fn found(tx: &mut Tx, k: &Kind, user: Uuid) -> Result<Vec<Found>> { Ok(sqlx::query_as(&format!("select * from ({}) x(id, title, note, kind, object) order by 2 nulls last, 1", k.find)).bind(user).fetch_all(&mut *tx.c).await?) }

/// What was ended, handed on and left running, by kind.
#[derive(Default)] pub(crate) struct Cut { ended: Vec<Value>, handed: Vec<Value>, stays: Vec<Value>, refused: Vec<Value> }
impl Cut {
    fn counts(l: &[Value]) -> Map<String, Value> { l.iter().filter_map(|x| Some((x["key"].as_str()?.to_string(), x["count"].clone()))).collect() }
    /// For the log: numbers, never names.
    pub(crate) fn note(&self) -> Value { json!({"ended": Self::counts(&self.ended), "handed_on": Self::counts(&self.handed), "goes_on": Self::counts(&self.stays)}) }
    fn words(&self) -> String { self.ended.iter().map(|x| format!("{}: {}", x["label"].as_str().unwrap_or(""), x["count"])).collect::<Vec<_>>().join(", ") }
}

/// Ends access through this organisation, and all that acts in the person's name. `on` goes to the colleague instead, as far as they may have it.
/// The account itself and other organisations are not ours to touch: passwords and passkeys stay with the person and open nothing here any more.
pub(crate) async fn cut(tx: &mut Tx, user: Uuid, to: Option<(Uuid, &Who)>, on: &[Uuid]) -> Result<Cut> {
    // Private things end too, though the admin can't see them.
    let me = become_who(tx, Who { user: tx.who.user, ..Who::system(tx.who.org, tx.who.source) }).await?;
    // First of all, so that nothing is held while waiting for calls that are just being finished.
    sqlx::query("select 1 from webhooks where created_by = $1 order by id for update").bind(user).execute(&mut *tx.c).await?;
    let mut out = Cut::default();
    for k in KINDS {
        let mut goes = vec![]; let all = found(tx, k, user).await?;
        if let (Some(sql), Some((colleague, them))) = (k.hand, to) {
            for f in all.iter().filter(|f| on.contains(&f.0)) {
                match may_take(tx, them, k.key, f).await? { Ok(()) => goes.push(f.0), Err(why) => out.refused.push(json!({"key": k.key, "label": k.label, "id": f.0, "why": why})) }
            }
            if !goes.is_empty() {
                sqlx::query(sql).bind(user).bind(colleague).bind(&goes).execute(&mut *tx.c).await?;
                // What an agent of theirs had set up is the colleague's own from here on: that agent ends.
                sqlx::query("delete from agent_marks where object_id = any($1)").bind(&goes).execute(&mut *tx.c).await?;
                out.handed.push(json!({"key": k.key, "label": k.label, "count": goes.len()}));
            }
        }
        if let Some(sql) = k.end { sqlx::query(sql).bind(user).bind(&goes).execute(&mut *tx.c).await?; }
        let n = all.len() - goes.len();
        if n > 0 { (if k.end.is_some() { &mut out.ended } else { &mut out.stays }).push(json!({"key": k.key, "label": k.label, "count": n})); }
    }
    sqlx::query("update api_tokens set revoked_at = now() where org_id = cur_org() and revoked_at is null and agent_id in (select id from agents where user_id = $1)").bind(user).execute(&mut *tx.c).await?;
    sqlx::query("update agent_requests set status = 'withdrawn', body = null, finished_at = now() where user_id = $1 and status in ('pending','approved')").bind(user).execute(&mut *tx.c).await?;
    // Mail about work that was still on its way to them. Codes and account security belong to the person.
    sqlx::query("delete from notification_mail where user_id = $1").bind(user).execute(&mut *tx.c).await?;
    sqlx::query("update email_outbox set status = 'suppressed', body_text = '', body_html = null, error = 'This person has left' where status = 'queued' and purpose <> 'essential' and lower(to_email) = (select lower(email) from users where id = $1)").bind(user).execute(&mut *tx.c).await?;
    become_who(tx, me).await?; Ok(out)
}
/// Whether the colleague could have made this themselves, or in words why not.
async fn may_take(tx: &mut Tx, them: &Who, key: &str, f: &Found) -> Result<std::result::Result<(), String>> {
    let me = become_who(tx, them.clone()).await?;
    let r = match (key, f.3.as_deref(), f.4) {
        ("links" | "forms", Some(k), Some(o)) => match super::can_edit(tx, k, o).await { Ok(()) => super::share::decides(tx, k, o).await, e => e },
        ("schedules" | "reports" | "automations", Some(k), Some(o)) => super::need_visible(tx, k, o).await,
        ("webhooks", ..) => match sqlx::query_scalar::<_, Option<Uuid>>("select board_id from webhooks where id = $1").bind(f.0).fetch_optional(&mut *tx.c).await?.flatten() { Some(b) => super::need_board_editor(tx, b).await, None => tx.who.admin() },
        ("agreement_forms", ..) => tx.who.need(keystead_core::caps::Module::Agreements, keystead_core::caps::Access::Write),
        _ => Ok(()),
    };
    become_who(tx, me).await?;
    match r { Ok(()) => Ok(Ok(())), Err(e) if e.parts().0.is_client_error() => Ok(Err("Your colleague has no right to this".into())), Err(e) => Err(e) }
}

/// Everything the person has here, and what happens to it by default.
async fn show(ctx: Ctx, Path(user): Path<Uuid>) -> Result<Json<Value>> {
    ctx.who.admin()?; let mut tx = ctx.tx().await?; let (role, active) = target_role(&mut tx, user).await?; let mut list = vec![];
    for k in KINDS {
        let system = Who { user: tx.who.user, ..Who::system(tx.who.org, tx.who.source) };
        let me = become_who(&mut tx, system).await?; let all = found(&mut tx, k, user).await; become_who(&mut tx, me).await?; let all = all?; if all.is_empty() { continue; }
        let mut things = vec![];
        let ids: Vec<Uuid> = all.iter().map(|f| f.0).collect(); let agents: Vec<Uuid> = sqlx::query_scalar("select object_id from agent_marks where object_id = any($1) union select id from automations where id = any($1) and agent_id is not null").bind(&ids).fetch_all(&mut *tx.c).await?;
        if k.hand.is_some() { for (id, title, note, kind, object) in all.iter().take(200) {
            // Admins learn that something private is there, not what it is called.
            let seen = match (kind.as_deref(), object) { (Some(k), Some(o)) => visible(&mut tx, k, *o).await?, _ => true };
            let title = match (seen, title, kind.as_deref(), object) { (false, ..) => None, (_, Some(t), ..) => Some(t.clone()), (_, None, Some(k), Some(o)) => Some(super::title_of(&mut tx, k, *o).await?), _ => None };
            things.push(json!({"id": id, "title": title, "note": note, "object_type": kind, "object_id": object.filter(|_| seen), "by_agent": agents.contains(id), "hand_over": k.by_default}));
        } }
        list.push(json!({"key": k.key, "label": k.label, "count": all.len(), "can_hand_over": k.hand.is_some(), "ends": k.end.is_some(), "without": without(k.key), "things": things}));
    }
    let name = name_of(&mut tx, user).await?; let work = handover::left_open(&mut tx, user).await?;
    let last_owner = role == "owner" && active && keep_an_owner(&mut tx, user).await.is_err();
    Ok(Json(json!({"user_id": user, "name": name, "role": role, "active": active, "last_owner": last_owner, "has": list, "work": work})))
}

#[derive(Deserialize)] #[serde(deny_unknown_fields)]
struct Leave { #[serde(default)] to: Option<Uuid>, /** Ids of what the colleague takes over; the defaults when left out. */ #[serde(default)] hand_over: Option<Vec<Uuid>>, /** Kinds of open work; all of it when left out. */ #[serde(default)] work: Option<Vec<String>>, #[serde(default)] remove: bool }
async fn leave(ctx: Ctx, Path(user): Path<Uuid>, Json(b): Json<Leave>) -> Result<Json<Value>> {
    ctx.who.admin()?; handover::kinds(b.work.as_deref())?;
    if user == ctx.user { return Err(Error::Conflict("Ask another admin to do this for you".into())); }
    if b.to.is_none() && b.hand_over.as_ref().is_some_and(|l| !l.is_empty()) { return field("to", "Choose who takes these over"); }
    let mut tx = ctx.tx().await?; let (role, active) = target_role(&mut tx, user).await?; may_manage(&ctx.who.role, &role)?;
    if role == "owner" && active { keep_an_owner(&mut tx, user).await?; }
    let them = match b.to { Some(t) => Some((t, handover::takes(&mut tx, user, t).await?)), None => None };
    let on = match (&b.hand_over, &them) { (Some(l), _) => l.clone(), (None, None) => vec![], (None, Some(_)) => { let mut l = vec![]; for k in KINDS.iter().filter(|k| k.by_default) { l.extend(found(&mut tx, k, user).await?.into_iter().map(|f| f.0)); } l } };
    let name = name_of(&mut tx, user).await?;
    sqlx::query("update memberships set active = false where org_id = cur_org() and user_id = $1").bind(user).execute(&mut *tx.c).await?;
    let done = cut(&mut tx, user, them.as_ref().map(|(t, w)| (*t, w)), &on).await?;
    let mut data = json!({"changes": {"active": {"from": active, "to": false}}, "leaves": true, "to": b.to}); merge(&mut data, done.note());
    audit(&mut tx, "updated", "member", user, &name, data).await?;
    // Access is gone for good from here. Moving hundreds of tasks takes longer, and mustn't keep the door open or be able to open it again.
    tx.commit().await?;
    let mut work = Value::Null; let mut why = None;
    if let Some((to, _)) = them && b.work.as_ref().is_none_or(|w| !w.is_empty()) {
        let r = async { let mut tx = ctx.tx().await?; let v = handover::hand(&mut tx, user, to, b.work.as_deref()).await?; tx.commit().await?; Ok::<_, Error>(v) }.await;
        match r { Ok(v) => work = v, Err(e) => { let (s, _, m, _) = e.parts(); if s.is_server_error() { tracing::error!(error = ?e, %user, "handing over open work"); } why = Some(m); } }
    }
    // Removing somebody hides them from the lists the work is handed over from, so it waits until that has worked.
    let removed = b.remove && why.is_none();
    if removed { let mut tx = ctx.tx().await?; target_role(&mut tx, user).await?; remove_everywhere(&mut tx, user).await?; audit(&mut tx, "deleted", "member", user, &name, json!({"role": role})).await?; tx.commit().await?; }
    Ok(Json(json!({"user_id": user, "name": name, "ended": done.ended, "handed_on": done.handed, "goes_on": done.stays, "refused": done.refused, "work": work, "work_error": why, "removed": removed})))
}
pub(crate) fn merge(into: &mut Value, more: Value) { if let (Some(a), Value::Object(b)) = (into.as_object_mut(), more) { a.extend(b); } }

/// Nobody was there to choose: the company's directory switched them off. Admins hear what ended and what waits for somebody.
pub(crate) async fn tell_admins(tx: &mut Tx, user: Uuid, done: &Cut) -> Result<()> {
    let admins: Vec<Uuid> = sqlx::query_scalar("select user_id from memberships where org_id = cur_org() and active and role in ('owner','admin') and user_id <> $1").bind(user).fetch_all(&mut *tx.c).await?;
    let name = name_of(tx, user).await?; let open = open_with(tx, user).await?.len(); let ended = done.words();
    let body = [if ended.is_empty() { String::new() } else { format!("Ended: {ended}.") }, if open > 0 { format!("{open} open tasks wait for somebody.") } else { String::new() }].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
    send(tx, &admins, Notice { kind: "assigned", title: &format!("{name} was switched off by your directory"), body: Some(&body).filter(|b| !b.is_empty()).map(|b| b.as_str()), object_type: "user", object_id: user }, How { at: Some(&format!("/settings/members?leaves={user}")), ..Default::default() }).await?;
    Ok(())
}
