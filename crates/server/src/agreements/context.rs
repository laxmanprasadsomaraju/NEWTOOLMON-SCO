//! Everything around one record in a single answer, for a page and for an agent alike. Nothing here widens access: each part
//! is read through the same checks as its own screen.
use crate::{business::util, crud, ctx::{Ctx, Tx}, error::{Result, not_found}, insight::graph::{self, Kind}, platform::{self, feed}};
use axum::{Json, extract::Path};
use keystead_core::{caps::{Access, Module}, registry};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;

/// Linked records by table.
type Around = BTreeMap<&'static str, Vec<Uuid>>;

pub async fn context_h(ctx: Ctx, Path((ty, id)): Path<(String, Uuid)>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; Ok(Json(context(&mut tx, &ty, id).await?)) }
pub async fn context(tx: &mut Tx, ty: &str, id: Uuid) -> Result<Value> {
    let kind = graph::resolve(tx, ty).await?.ok_or_else(|| not_found(&format!("Object type `{ty}`")))?; let me = graph::visible(tx, &kind, &[id]).await?.pop().ok_or_else(|| not_found(ty))?; let table = kind.table();
    let mut record = if registry::get(table).is_some() { crud::fetch(tx, crud::resource(table)?, id).await? } else { json!({"id": id, "title": me.title}) };
    let labels = record.as_object_mut().and_then(|m| m.remove("labels")).unwrap_or_else(|| json!({}));

    // One step out, grouped by how it is connected.
    let edges = graph::step(tx, table, &[id], true).await?; let mut far: HashMap<&'static str, Vec<Uuid>> = HashMap::new();
    let end = |e: &graph::Edge| if e.from.1 == id && e.from.0 == table { e.to } else { e.from };
    for e in &edges { let (t, i) = end(e); let v = far.entry(t).or_default(); if !v.contains(&i) { v.push(i); } }
    let mut nodes: HashMap<Uuid, Value> = HashMap::new(); let mut around: Around = BTreeMap::new();
    for (t, ids) in far { for n in graph::visible(tx, &Kind::Table(t), &ids).await? { around.entry(t).or_default().push(n.id); nodes.insert(n.id, json!({"id": n.id, "type": n.kind, "title": n.title, "url": platform::path_of(&n.kind, n.id, None)})); } }
    around.entry(table).or_default().push(id);
    let mut links: Vec<Value> = vec![];
    for e in &edges {
        let Some(n) = nodes.get(&end(e).1) else { continue }; let out = e.from.1 == id;
        let name = if out { e.name.clone() } else { registry::get(e.from.0).map(|r| r.label.to_string()).unwrap_or_else(|| e.name.clone()) }; let key = if out { e.key.clone() } else { format!("{}~", e.key) };
        match links.iter_mut().find(|l| l["key"] == key.as_str()) { Some(l) => if let Some(a) = l["items"].as_array_mut() && !a.contains(n) { a.push(n.clone()); }, None => links.push(json!({"key": key, "name": name, "items": [n]})) }
    }

    let agreements = agreements(tx, &around, table).await?; let open = open(tx, &around, &agreements).await?; let money = money(tx, table, id).await?; let people = people(tx, &around, &record).await?;
    let mut out = json!({"record": record, "labels": labels, "links": links, "open": open, "agreements": agreements, "people": people, "recent": recent(tx, &around).await?, "actions": actions(tx, table, id, &record).await?});
    if let Some(m) = money { out["money"] = m; } out["type"] = me.kind.into(); out["title"] = me.title.into(); Ok(out)
}

async fn agreements(tx: &mut Tx, around: &Around, table: &str) -> Result<Vec<Value>> {
    if !tx.who.can(Module::Agreements, Access::Read) { return Ok(vec![]); }
    // Straight links, and those of the record's own quotes.
    let ids = around.get("agreements").cloned().unwrap_or_default(); let docs = if table == "documents" || table == "companies" { vec![] } else { around.get("documents").cloned().unwrap_or_default() };
    Ok(sqlx::query_scalar("select jsonb_build_object('id', a.id, 'title', a.title, 'number', a.number, 'kind', a.kind, 'status', a.status, 'lifecycle', a.lifecycle, 'expires_at', a.expires_at, 'end_date', a.end_date, 'sent_at', a.sent_at, 'completed_at', a.completed_at,
        'waiting_for', case when a.status in ('sent','viewed','partially_signed') then (select coalesce(jsonb_agg(r.name order by r.sign_order), '[]') from agreement_recipients r where r.agreement_id = a.id and r.deleted_at is null and r.role in ('signer','approver') and r.status in ('sent','viewed')) else '[]' end)
        from agreements a where a.deleted_at is null and (a.id = any($1) or a.document_id = any($2)) order by a.created_at desc limit 50").bind(ids).bind(docs).fetch_all(&mut *tx.c).await?)
}
/// What someone still has to do, soonest first.
async fn open(tx: &mut Tx, around: &Around, agreements: &[Value]) -> Result<Vec<Value>> {
    let mut out: Vec<Value> = vec![]; let (_, today) = platform::local_day(tx).await?; let of = |t: &str| around.get(t).cloned().unwrap_or_default();
    for a in agreements.iter().filter(|a| matches!(a["status"].as_str(), Some("sent" | "viewed" | "partially_signed" | "pending_approval"))) { out.push(json!({"type": "agreement", "id": a["id"], "title": a["title"], "why": if a["status"] == "pending_approval" { "Waiting for approval" } else { "Waiting for signatures" }, "due": a["expires_at"].as_str().map(|s| &s[..10.min(s.len())])})); }
    if tx.who.can(Module::Finance, Access::Read) {
        let rows: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('type', 'document', 'id', id, 'title', coalesce(number, title, kind), 'due', due_date, 'why', case when kind in ('invoice','prepayment_invoice') then case when due_date < $2 then 'Overdue' else 'Waiting for payment' end when status = 'pending_approval' then 'Waiting for approval' else 'Waiting for an answer' end) from documents where id = any($1) and deleted_at is null and ((kind in ('invoice','prepayment_invoice') and status in ('sent','viewed','partially_paid','overdue')) or (kind in ('quote','order','contract') and status in ('sent','viewed','pending_approval'))) limit 50").bind(of("documents")).bind(today).fetch_all(&mut *tx.c).await?; out.extend(rows);
    }
    let ids: Vec<Uuid> = agreements.iter().filter_map(|a| util::id(&a["id"])).collect();
    if tx.who.can(Module::Agreements, Access::Read) { out.extend(sqlx::query_scalar::<_, Value>("select jsonb_build_object('type', 'obligation', 'id', id, 'title', title, 'due', due_date, 'why', case when due_date < $2 then 'Overdue' else 'To do' end) from obligations where agreement_id = any($1) and status = 'open' and deleted_at is null limit 50").bind(ids).bind(today).fetch_all(&mut *tx.c).await?); }
    // Items that are linked or on a linked board, open and with a date.
    for mut i in crate::boards::search::open_items(tx, &of("items"), &of("boards")).await? { i["why"] = if i["due"].as_str().is_some_and(|d| d < today.to_string().as_str()) { "Overdue" } else { "To do" }.into(); out.push(i); }
    out.sort_by_key(|o| o["due"].as_str().map_or_else(|| "9999".to_string(), str::to_string)); out.truncate(50); Ok(out)
}
/// Totals in the organisation's currency, for those who may see finance.
async fn money(tx: &mut Tx, table: &str, id: Uuid) -> Result<Option<Value>> {
    let col = match table { "companies" => "company_id", "deals" => "deal_id", "projects" => "project_id", "contacts" => "contact_id", _ => return Ok(None) };
    if !tx.who.can(Module::Finance, Access::Read) { return Ok(None); }
    Ok(Some(sqlx::query_scalar(&format!("select jsonb_build_object('currency', (select base_currency from orgs where id = cur_org()),
        'quoted_open', coalesce(sum(round(subtotal * fx_rate, 2)) filter (where kind = 'quote' and status in ('sent','viewed')), 0), 'accepted', coalesce(sum(round(subtotal * fx_rate, 2)) filter (where kind in ('quote','order','contract') and status in ('accepted','closed')), 0),
        'invoiced', coalesce(sum(round(total * fx_rate, 2)) filter (where kind in ('invoice','prepayment_invoice','credit_note')), 0), 'paid', coalesce(sum(round(paid_total * fx_rate, 2)) filter (where kind in ('invoice','prepayment_invoice','credit_note')), 0),
        'outstanding', coalesce(sum(round(balance * fx_rate, 2)) filter (where kind in ('invoice','prepayment_invoice')), 0), 'overdue', coalesce(sum(round(balance * fx_rate, 2)) filter (where kind in ('invoice','prepayment_invoice') and due_date < org_today()), 0))
        from documents where {col} = $1 and deleted_at is null and status not in ('draft','void','pending_approval','approved')")).bind(id).fetch_one(&mut *tx.c).await?))
}
async fn people(tx: &mut Tx, around: &Around, record: &Value) -> Result<Vec<Value>> {
    let mut ids: Vec<Uuid> = around.get("users").cloned().unwrap_or_default(); for k in ["owner_id", "manager_id"] { if let Some(i) = util::id(&record[k]) && !ids.contains(&i) { ids.push(i); } }
    let mut out: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', u.id, 'type', 'user', 'name', u.name, 'email', u.email, 'role', u.title) from users u join memberships m on m.user_id = u.id and m.org_id = cur_org() where u.id = any($1) order by u.name limit 30").bind(ids).fetch_all(&mut *tx.c).await?;
    if tx.who.can(Module::Crm, Access::Read) { out.extend(sqlx::query_scalar::<_, Value>("select jsonb_build_object('id', id, 'type', 'contact', 'name', name, 'email', email, 'phone', phone, 'role', position) from contacts where id = any($1) and deleted_at is null order by name limit 30").bind(around.get("contacts").cloned().unwrap_or_default()).fetch_all(&mut *tx.c).await?); }
    Ok(out)
}
async fn recent(tx: &mut Tx, around: &Around) -> Result<Vec<Value>> {
    let ids: Vec<Uuid> = around.iter().filter(|(t, _)| !matches!(**t, "users" | "workspaces" | "products")).flat_map(|(_, v)| v.iter().copied()).collect();
    let mut rows: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', e.id, 'at', e.created_at, 'verb', e.verb, 'object_type', e.object_type, 'object_id', e.object_id, 'board_id', e.board_id, 'title', e.title, 'data', e.data, 'actor_name', u.name) from events e left join users u on u.id = e.actor_id where e.object_id = any($1) order by e.id desc limit 60").bind(ids).fetch_all(&mut *tx.c).await?;
    feed::redact(tx, &mut rows, true).await?; rows.truncate(20); Ok(rows)
}

/// What can be done next. Things that can't be done right now say why instead of disappearing.
async fn actions(tx: &mut Tx, table: &str, id: Uuid, r: &Value) -> Result<Vec<Value>> {
    let busy = if table == "documents" { documents_busy(tx, id).await? } else { None };
    let agreement = if table == "agreements" { Some(super::access::load(tx, id).await?) } else { None };
    let mut out = vec![]; let mut add = |name: &str, method: &str, path: String, body: Value, why: Option<&str>| { let mut a = json!({"name": name, "method": method, "path": path}); if !body.is_null() { a["body"] = body; } if let Some(w) = why { a["why_not"] = w.into(); } out.push(a); };
    let write = |m: Module| tx.who.can(m, Access::Write); let need = |m: Module, what: &'static str| (!write(m)).then_some(what); let s = r["status"].as_str().unwrap_or_default().to_string(); let ag = need(Module::Agreements, "You can't write agreements");
    match table {
        "companies" => { let l = json!({"company_id": id}); add("Add a deal", "POST", "/r/deals".into(), l.clone(), need(Module::Crm, "You can't change sales data")); add("Write a quote", "POST", "/r/documents".into(), json!({"kind": "quote", "company_id": id}), need(Module::Finance, "You can't write quotes")); add("Start an agreement", "POST", "/agreements/from-template".into(), l.clone(), ag); add("Open a room", "POST", "/r/rooms".into(), l, ag); }
        "deals" => { let l = json!({"deal_id": id, "company_id": r["company_id"]}); add("Write a quote", "POST", "/r/documents".into(), json!({"kind": "quote", "deal_id": id, "company_id": r["company_id"]}), need(Module::Finance, "You can't write quotes").or(r["company_id"].is_null().then_some("Link a company first"))); add("Start an agreement", "POST", "/agreements/from-template".into(), l.clone(), ag); add("Open a room", "POST", "/r/rooms".into(), l, ag); }
        "projects" => { add("Start an agreement", "POST", "/agreements/from-template".into(), json!({"project_id": id, "company_id": r["company_id"]}), ag); add("Log time", "POST", "/r/time_entries".into(), json!({"project_id": id}), need(Module::Time, "You can't log time")); }
        "documents" => if matches!(r["kind"].as_str(), Some("quote" | "order" | "contract")) {
            let done = matches!(s.as_str(), "accepted" | "closed" | "void").then_some("It is already settled");
            add("Get it signed", "POST", format!("/agreements/from-document/{id}"), Value::Null, ag.or(done).or(busy.is_some().then_some("It is already out for signature"))); add("Send it", "POST", format!("/documents/{id}/send"), Value::Null, need(Module::Finance, "You can't send quotes").or(done).or(busy.is_some().then_some("It is already out for signature")));
        },
        "agreements" => if let Some(a) = &agreement {
            let rights = (!super::access::may_change(tx, a)).then_some("Only the owner, collaborators and managers can change it"); let out_now = a.out() && !a.overdue(); let not_out = (!out_now).then_some("It isn't out for signature");
            let p = |x: &str| format!("/agreements/{id}/{x}"); add("Check it", "GET", p("check"), Value::Null, None);
            add("Send it", "POST", p("send"), Value::Null, rights.or((!matches!(s.as_str(), "draft" | "approved")).then_some("Only drafts can be sent"))); add("Remind them", "POST", p("remind"), Value::Null, rights.or(not_out)); add("Give more time", "POST", p("extend"), Value::Null, rights.or((!a.out()).then_some("It isn't out for signature")));
            add("Stop it", "POST", p("void"), Value::Null, rights.or((!(a.out() || matches!(s.as_str(), "pending_approval" | "approved"))).then_some("There is nothing to stop"))); add("Revise it", "POST", p("revise"), Value::Null, rights.or(matches!(s.as_str(), "draft" | "completed").then_some("Drafts can be edited directly, signed agreements not at all")));
            add("Check the evidence", "GET", p("verify"), Value::Null, None); add("Download the signed copy", "GET", p("signed.pdf"), Value::Null, a.signed_file_id.is_none().then_some("It isn't signed by everyone yet"));
        }
        _ => {}
    }
    if registry::get(table).is_some() { add("Comment", "POST", "/r/updates".into(), json!({"object_type": registry::get(table).map(|r| r.singular), "object_id": id}), None); }
    Ok(out)
}
async fn documents_busy(tx: &mut Tx, id: Uuid) -> Result<Option<String>> { Ok(sqlx::query_scalar("select quote_lock($1)").bind(id).fetch_one(&mut *tx.c).await?) }
