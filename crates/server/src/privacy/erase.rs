//! Erasing a person: one transaction that clears their own records, points every reference at a placeholder and
//! replaces mentions everywhere else. The preview is the same run, rolled back, so it can't differ from the real thing.
use super::{signers, keep::{self, Held, Kept}, map::{K, MAP, Rows}, person::{Catalog, Keys, Person, about, linked, mentioned}};
use crate::{ctx::Tx, error::{Error, Result}};
use serde::Serialize;
use uuid::Uuid;

#[derive(Debug, Serialize)] pub struct Goes { pub what: &'static str, pub how: &'static str, pub count: u64 }
#[derive(Debug, Serialize)] pub struct Stays { pub what: String, pub count: usize, pub why: String, pub until: Option<chrono::NaiveDate> }
#[derive(Debug, Default, Serialize)] pub struct Report { pub goes: Vec<Goes>, pub stays: Vec<Stays>, pub notes: Vec<String>, #[serde(skip)] pub touched: Vec<Uuid>, #[serde(skip)] pub noted: Option<Uuid> }

/// Columns that tie a row to a protected record. `$8` is protected by a rule, `$9` by a hold.
fn guard(cat: &Catalog, t: &str) -> (String, String) {
    let list = |cols: &[&str], p: &str| { let v: Vec<String> = cols.iter().filter(|c| cat.ty(t, c) == Some("uuid")).map(|c| format!("t.{c} = any({p})")).collect(); if v.is_empty() { "false".to_string() } else { format!("coalesce({}, false)", v.join(" or ")) } };
    let rule: &[&str] = if t == "files" { &["id", "object_id"] } else { &["id", "document_id", "agreement_id"] };
    // Sent agreements are covered by hashes; their signers are cleared separately.
    let sent = match t { "agreements" => " or t.version > 0", "agreement_fields" | "agreement_recipients" => " or t.agreement_id in (select id from agreements where version > 0)", _ => "" };
    (format!("({}{sent})", list(rule, "$8")), list(&["id", "document_id", "agreement_id", "object_id", "related_id"], "$9"))
}

struct Pass<'a> { cat: &'a Catalog, keys: &'a Keys, stand_in: Option<Uuid>, ids: Vec<String>, kept: Vec<Uuid>, held: Vec<Uuid> }
impl Pass<'_> {
    /// Runs a statement that ends in `returning` an id as text, and returns those ids.
    async fn run(&self, tx: &mut Tx, sql: &str) -> Result<Vec<Option<String>>> {
        Ok(self.keys.on_scalar(sqlx::query_scalar(sql)).bind(self.stand_in).bind(&self.ids).bind(&self.kept).bind(&self.held).fetch_all(&mut *tx.c).await?)
    }
}

/// Call inside a transaction; nothing is final until it commits. After that, [`again::flush`](super::again::flush) writes down outside the database that it happened.
pub async fn erase(tx: &mut Tx, p: &Person) -> Result<Report> { let mut r = carry(tx, p).await?; r.noted = Some(super::again::note(tx, p).await?); Ok(r) }
/// The erasing itself.
pub async fn carry(tx: &mut Tx, p: &Person) -> Result<Report> {
    let cat = Catalog::load(tx).await?;
    if p.member { return Err(Error::Conflict("This person still has an account here. Remove them under Settings → Members first.".into())); }
    let held = keep::held(tx, &cat).await?;
    if let Some(name) = keep::hold_on(tx, p, &held).await? { return Err(Error::Conflict(format!("A legal hold covers this person: “{name}”. Nothing can be erased until it is released."))); }
    let keys = p.keys();
    let mut out = Report { notes: p.notes.clone(), ..Default::default() };
    sqlx::query("select set_config('app.privacy', 'on', true), set_config('app.erase', 'on', true)").execute(&mut *tx.c).await?;

    let kept = protected(tx, &cat, &keys, &held, &mut out).await?;
    let stand_in = if p.users.is_empty() { None } else { Some(placeholder(tx).await?) };
    let pass = Pass { cat: &cat, keys: &keys, stand_in, ids: p.users.iter().chain(&p.contacts).map(Uuid::to_string).collect(), kept, held: held.ids.clone() };

    // A document that stays must still say who it was for.
    sqlx::query("update documents d set kept_contact = coalesce(kept_contact, c.name) from contacts c where c.id = d.contact_id and c.id = any($1) and (d.id = any($2) or d.id = any($3))").bind(&p.contacts).bind(&pass.kept).bind(&pass.held).execute(&mut *tx.c).await?;
    sole_trader(tx, p, &pass, &mut out).await?;
    signers::erase(tx, &keys, &pass.kept, &pass.held, &mut out).await?;
    own_rows(tx, &pass, &mut out).await?;
    history(tx, &pass, &p.contacts, &mut out).await?;
    references(tx, &pass, &mut out).await?;
    super::mirror::erase(tx, p, &mut out).await?;
    let n = crate::security::log::erase(tx, &p.users, &p.contacts, &p.emails).await?;
    if n > 0 { out.goes.push(Goes { what: "Security log", how: "emptied; the entries themselves stay", count: n }); }
    sqlx::query("update sso_connections set test = null where exists (select 1 from unnest($1::text[]) e where strpos(lower(test::text), e) > 0)").bind(&p.emails).execute(&mut *tx.c).await?;
    accounts(tx, p, &mut out).await?;
    sqlx::query("select set_config('app.privacy', '', true), set_config('app.erase', '', true)").execute(&mut *tx.c).await?;
    Ok(out)
}

/// Works out what stays, adds it to the report and returns the ids a rule protects.
async fn protected(tx: &mut Tx, cat: &Catalog, keys: &Keys, held: &Held, out: &mut Report) -> Result<Vec<Uuid>> {
    let mut ids = vec![];
    for (table, rows) in [("documents", keep::documents(tx).await?), ("agreements", keep::agreements(tx).await?)] {
        let t = MAP.iter().find(|t| t.name == table).expect("in the map");
        let theirs: Vec<Uuid> = keys.on_scalar(sqlx::query_scalar(&format!("select t.id from {table} t where {} or {}{}", linked(cat, t), mentioned(cat, t), if table == "agreements" { format!(" or t.id in (select t.agreement_id from agreement_recipients t where {})", about(MAP.iter().find(|t| t.name == "agreement_recipients").expect("in the map"))) } else { String::new() }))).fetch_all(&mut *tx.c).await?;
        report_kept(t.label, rows.into_iter().filter(|r| theirs.contains(&r.id)).collect(), &mut ids, out);
    }
    if !held.ids.is_empty() {
        for t in MAP.iter().filter(|t| cat.ty(t.name, "id") == Some("uuid") && cat.scope(t.name) != "false") {
            let n: i64 = keys.on_scalar(sqlx::query_scalar(&format!("select count(*) from {} t where {} and t.id = any($6) and ({} or {} or {})", t.name, cat.scope(t.name), about(t), linked(cat, t), mentioned(cat, t)))).bind(&held.ids).fetch_one(&mut *tx.c).await?;
            if n > 0 { out.stays.push(Stays { what: t.label.into(), count: n as usize, why: "Under a legal hold".into(), until: None }); }
        }
    }
    Ok(ids)
}
fn report_kept(what: &str, rows: Vec<Kept>, ids: &mut Vec<Uuid>, out: &mut Report) {
    let mut reasons: Vec<String> = rows.iter().map(|r| r.why.clone()).collect(); reasons.sort(); reasons.dedup();
    for why in reasons {
        let same: Vec<&Kept> = rows.iter().filter(|r| r.why == why).collect();
        out.stays.push(Stays { what: what.into(), count: same.len(), until: same.iter().filter_map(|r| r.until).max(), why });
    }
    ids.extend(rows.iter().map(|r| r.id));
}

/// Takes the person's place wherever a member is referenced, so hours and history still add up.
async fn placeholder(tx: &mut Tx) -> Result<Uuid> {
    Ok(sqlx::query_scalar("insert into users (id, email, name, password_hash, color) select i, 'removed-' || i || '@removed.invalid', 'Removed person', '!', '#8b8d98' from gen_random_uuid() i returning id").fetch_one(&mut *tx.c).await?)
}

/// A company that is the person: same address and same name. Its contact details are theirs.
async fn sole_trader(tx: &mut Tx, p: &Person, pass: &Pass<'_>, out: &mut Report) -> Result<()> {
    let rows: Vec<(Uuid, bool)> = sqlx::query_as("select c.id, exists (select 1 from documents d where d.company_id = c.id and d.id = any($3)) or c.id = any($4) from companies c where lower(c.email) = any($1) and lower(c.name) = any($2)")
        .bind(&p.emails).bind(p.names.iter().map(|n| n.to_lowercase()).collect::<Vec<_>>()).bind(kept_all(tx).await?).bind(&pass.held).fetch_all(&mut *tx.c).await?;
    let (stay, go): (Vec<_>, Vec<_>) = rows.into_iter().partition(|r| r.1);
    if !stay.is_empty() { out.stays.push(Stays { what: "Companies".into(), count: stay.len(), why: "The name and address are on documents that have to be kept".into(), until: None }); }
    let ids: Vec<Uuid> = go.iter().map(|r| r.0).collect();
    if !ids.is_empty() {
        sqlx::query("update companies set name = 'Removed person', email = null, phone = null, website = null, vat_number = null, reg_number = null, e_address = null, buyer_reference = null, address = '{}', notes = null, custom = '{}' where id = any($1)").bind(&ids).execute(&mut *tx.c).await?;
        out.goes.push(Goes { what: "Companies", how: "details cleared", count: ids.len() as u64 }); out.touched.extend(ids);
    }
    Ok(())
}
async fn kept_all(tx: &mut Tx) -> Result<Vec<Uuid>> { Ok(keep::documents(tx).await?.into_iter().map(|k| k.id).collect()) }

/// Rows about the person: deleted or emptied, as the map says.
async fn own_rows(tx: &mut Tx, pass: &Pass<'_>, out: &mut Report) -> Result<()> {
    for t in MAP.iter() {
        // Comments on their record and files attached to it are about them, whoever wrote them.
        let rows = if matches!(t.name, "updates" | "files") { Rows::Delete } else { t.rows };
        let scope = pass.cat.scope(t.name);
        if scope == "false" { continue; }
        let (rule, hold) = guard(pass.cat, t.name);
        let which = match rows { Rows::DropMentions => format!("({} or {} or {})", about(t), linked(pass.cat, t), mentioned(pass.cat, t)), Rows::Delete | Rows::Clear(_) => about(t), Rows::Scrub | Rows::Apart => continue };
        // Some tables tie a copy to the person's record only by its id.
        let which = if t.name == "external_ids" { format!("({which} or t.object_id = any($2) or t.object_id = any($3))") } else { which };
        let id = if pass.cat.ty(t.name, "id") == Some("uuid") { "t.id::text" } else { "null::text" };
        let tail = format!("where {scope} and {which} and not {rule} and not {hold} returning {id}");
        let (sql, how) = match rows { Rows::Clear(set) => (format!("update {} t set {set} {tail}", t.name), "details cleared"), _ => (format!("delete from {} t {tail}", t.name), "deleted") };
        let ids = pass.run(tx, &sql).await?;
        if !ids.is_empty() { out.goes.push(Goes { what: t.label, how, count: ids.len() as u64 }); out.touched.extend(ids.into_iter().flatten().filter_map(|i| i.parse::<Uuid>().ok())); }
    }
    Ok(())
}

/// Copies of those rows in the activity log and what was sent or run because of them: the fact stays, the content goes.
async fn history(tx: &mut Tx, pass: &Pass<'_>, contacts: &[Uuid], out: &mut Report) -> Result<()> {
    let ids: Vec<Uuid> = out.touched.iter().chain(contacts).copied().collect();
    let gone: Vec<String> = ids.iter().map(Uuid::to_string).collect();
    let n = sqlx::query("update events set title = case when title is not null then 'Removed person' end, data = '{}' where object_id = any($1) and not (object_id = any($2)) and (title is not null or data <> '{}')").bind(&ids).bind(&pass.held).execute(&mut *tx.c).await?.rows_affected();
    if n > 0 { out.goes.push(Goes { what: "Activity log", how: "content removed", count: n }); }
    sqlx::query("delete from webhook_deliveries where payload->'object'->>'id' = any($1)").bind(&gone).execute(&mut *tx.c).await?;
    sqlx::query("update automation_runs set detail = jsonb_build_object('object_id', detail->'object_id') where detail->>'object_id' = any($1)").bind(&gone).execute(&mut *tx.c).await?;
    // A run about someone who is gone has nothing left to do, and mustn't remember what it knew.
    sqlx::query("update automation_run_steps s set summary = null, detail = '{}' from automation_runs r where r.id = s.run_id and r.object_id = any($1)").bind(&ids).execute(&mut *tx.c).await?;
    sqlx::query("update workflow_approvals set title = 'Removed person', message = null, status = case when status = 'pending' then 'cancelled' else status end where object_id = any($1)").bind(&ids).execute(&mut *tx.c).await?;
    sqlx::query("update automation_runs set state = '{}', title = null, error = null, wait_for = null, wake_at = null, finished_at = coalesce(finished_at, now()), status = case when status in ('running','waiting') then 'cancelled' else status end where object_id = any($1)").bind(&ids).execute(&mut *tx.c).await?;
    sqlx::query("delete from notification_mail where object_id = any($1)").bind(&ids).execute(&mut *tx.c).await?;
    Ok(())
}

/// Everywhere else: ids point at the placeholder, addresses go, and text says "Removed person".
async fn references(tx: &mut Tx, pass: &Pass<'_>, out: &mut Report) -> Result<()> {
    let cat = pass.cat;
    for t in MAP.iter().filter(|t| t.rows != Rows::Apart && cat.scope(t.name) != "false") {
        let (mut all, mut only_ids) = (vec![], vec![]);
        for (c, k) in cat.cols(t) {
            let member = match k {
                K::Who | K::User => Some(format!("{c} = case when t.{c} = any($2) then $6 else t.{c} end")),
                K::Users => Some(format!("{c} = case when t.{c} && $2 then array(select distinct case when x = any($2) then $6 else x end from unnest(t.{c}) x) else t.{c} end")),
                _ => None,
            };
            if let Some(m) = member { only_ids.push(m.clone()); all.push(m); continue; }
            match (k, cat.ty(t.name, c)) {
                (K::Addr, _) => all.push(format!("{c} = case when lower(t.{c}) = any($1) then null else t.{c} end")),
                (K::Own | K::Text | K::Texts | K::Json, Some("jsonb")) => { let j = format!("scrub_json(t.{c}, $4, $7)"); all.push(format!("{c} = case when $6 is null then {j} else swap_ids({j}, (select array_agg(x::text) from unnest($2) x), $6::text) end")); }
                (K::Own | K::Text | K::Texts, Some("_text")) => all.push(format!("{c} = array(select scrub_text(x, $4) from unnest(t.{c}) x)")),
                (K::Own | K::Text | K::Texts, Some("text")) => all.push(format!("{c} = scrub_text(t.{c}, $4)")),
                _ => {}
            }
        }
        if t.name == "events" { let m = "object_id = case when t.object_id = any($2) then $6 else t.object_id end".to_string(); only_ids.push(m.clone()); all.push(m); }
        let (rule, hold) = guard(cat, t.name);
        let who = t.of(&[K::Who]).first().map_or("false".into(), |c| format!("coalesce(t.{c} = any($2), false)"));
        let hit = format!("({who} or {} or {})", linked(cat, t), mentioned(cat, t));
        let mut n = 0;
        // What a rule protects keeps its content; only the link to the account changes.
        for (set, filter) in [(all, format!("not {rule}")), (only_ids, rule.clone())] {
            if set.is_empty() || filter == "(false)" || (filter == rule && pass.stand_in.is_none()) { continue; }
            n += pass.run(tx, &format!("update {} t set {} where {} and {hit} and {filter} and not {hold} returning null::text", t.name, set.join(", "), cat.scope(t.name))).await?.len();
        }
        if n > 0 && !out.goes.iter().any(|g| g.what == t.label) { out.goes.push(Goes { what: t.label, how: "mentions replaced", count: n as u64 }); }
    }
    Ok(())
}

/// The sign-in account is shared by all organisations on this server, so it goes only when nobody refers to it any more.
async fn accounts(tx: &mut Tx, p: &Person, out: &mut Report) -> Result<()> {
    if p.users.is_empty() { return Ok(()); }
    let cat = Catalog::load(tx).await?;
    // Asks one yes-or-no question across organisations; the answer isn't shown to anyone.
    sqlx::query("select set_config('app.system', 'on', true)").execute(&mut *tx.c).await?;
    for u in &p.users {
        let mut used = false;
        for t in MAP.iter().filter(|t| !matches!(t.name, "users" | "sessions" | "api_tokens" | "password_resets" | "passkeys" | "auth_ceremonies")) {
            let cols: Vec<String> = cat.cols(t).iter().filter(|c| matches!(c.1, K::Who | K::User)).map(|c| format!("t.{} = $1", c.0)).collect();
            if !cols.is_empty() { used |= sqlx::query_scalar::<_, bool>(&format!("select exists(select 1 from {} t where {})", t.name, cols.join(" or "))).bind(u).fetch_one(&mut *tx.c).await?; }
        }
        if !used { sqlx::query("delete from users where id = $1").bind(u).execute(&mut *tx.c).await?; }
    }
    sqlx::query("select set_config('app.system', '', true)").execute(&mut *tx.c).await?;
    out.notes.push("The sign-in account is deleted too, unless it is also used outside this organisation.".into());
    Ok(())
}
