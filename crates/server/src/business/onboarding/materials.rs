//! What a step shows. Things of our own stay where they are and keep their own access: being part of a plan never opens them to anybody.
use super::{content::{Content, Material}, *};
use crate::{crud, error::field};

/// The type other modules know it by.
fn object(kind: &str) -> &str { match kind { "folder" => "folder", k => k } }
async fn there(tx: &mut Tx, m: &Material) -> Result<bool> {
    let Some(of) = m.of else { return Ok(true) }; let t = match m.kind.as_str() { "doc" => "docs", "file" => "files", "folder" => "folders", "board" => "boards", "item" => "items", "agreement_template" => "agreement_templates", _ => return Ok(false) };
    Ok(sqlx::query_scalar(&format!("select exists(select 1 from {t} where id = $1 and deleted_at is null)")).bind(of).fetch_one(&mut *tx.c).await?)
}
pub(super) async fn may_open(tx: &mut Tx, m: &Material) -> Result<bool> {
    match (m.kind.as_str(), m.of) { (_, None) => Ok(true), ("file", Some(f)) => crate::boards::files::may_open(tx, f).await, (k, Some(o)) => platform::visible(tx, object(k), o).await }
}
/// Can this person open it, with the rights they have now?
async fn opens_for(tx: &mut Tx, user: Uuid, m: &Material) -> Result<bool> {
    let Some(them) = platform::member(tx, user).await? else { return Ok(false) }; let me = platform::become_who(tx, them).await?; let r = may_open(tx, m).await; platform::become_who(tx, me).await?; r
}
/// Everything a page needs to show materials to whoever asks. A title of our own comes from the thing itself, and only when it can be opened.
pub(super) async fn shown(tx: &mut Tx, l: &[Material]) -> Result<Vec<Value>> {
    let mut out = vec![];
    for m in l {
        let mut v = json!(m); if let Some(of) = m.of {
            let there = there(tx, m).await?; let open = there && may_open(tx, m).await?; v["there"] = json!(there); v["open"] = json!(open);
            if open {
                let t = platform::title_of(tx, object(&m.kind), of).await?; v["name"] = json!(t); if m.title.is_empty() { v["title"] = json!(t); }
                if m.kind == "file" { let (mime, size, newer): (String, i64, Option<Uuid>) = sqlx::query_as("select mime, size, (select n.id from files n where n.replaces_id = f.id and n.deleted_at is null order by n.version desc limit 1) from files f where id = $1").bind(of).fetch_one(&mut *tx.c).await?; v["mime"] = json!(mime); v["size"] = json!(size); v["newer"] = json!(newer); }
                if m.kind == "doc" { let (n, u): (i32, DateTime<Utc>) = sqlx::query_as("select version, updated_at from docs where id = $1").bind(of).fetch_one(&mut *tx.c).await?; v["now"] = json!(n); v["updated_at"] = json!(u); }
                v["path"] = json!(match m.kind.as_str() { "doc" => format!("/docs/{of}"), "file" => format!("/api/v1/files/{of}/content"), "board" => format!("/boards/{of}"), "folder" => format!("/w?folder={of}"), "item" => match platform::board_of(tx, "item", of).await? { Some(b) => format!("/boards/{b}?item={of}"), None => String::new() }, _ => String::new() });
            } else if m.title.is_empty() { v["title"] = json!(if there { "Something you can't open yet" } else { "Something that is no longer there" }); }
        } else { v["there"] = json!(true); v["open"] = json!(true); if m.title.is_empty() { v["title"] = json!(m.url.as_deref().and_then(|u| url::Url::parse(u).ok()).and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_string()))); } }
        out.push(v);
    } Ok(out)
}
/// Only what the caller can open may be linked, so that a plan never tells of things its author doesn't know.
pub(super) async fn may_link(tx: &mut Tx, new: &Content, old: &Content) -> Result<()> {
    let had: BTreeSet<Uuid> = old.steps().flat_map(|s| &s.materials).filter_map(|m| m.of).collect();
    for m in new.steps().flat_map(|s| &s.materials).filter(|m| m.of.is_some_and(|o| !had.contains(&o))) { if !there(tx, m).await? || !may_open(tx, m).await? { return field("content", "One of the materials isn't there or you can't open it"); } } Ok(())
}
/// Things in a plan that many people here can't open, or that are gone or have changed since the plan was published.
pub(super) async fn worth_a_look(tx: &mut Tx, c: &Content) -> Result<Vec<Value>> {
    let mut l = vec![];
    for s in c.steps() { for m in &s.materials {
        let Some(of) = m.of else { continue }; let mut say = |what: &str, text: String, fix: Option<&str>| l.push(json!({"stops": false, "what": what, "step": s.id, "material": m.id, "of": of, "kind": m.kind, "text": text, "fix": fix}));
        if !there(tx, m).await? { say("gone", format!("“{}” shows something that was deleted", s.title), None); continue; }
        if !may_open(tx, m).await? { say("closed", format!("“{}” shows something you can't open. Ask whoever looks after it whether new people can.", s.title), None); continue; }
        let closed: Option<(bool, Option<Uuid>)> = match m.kind.as_str() {
            "doc" => sqlx::query_as("select d.visibility = 'private', d.created_by from docs d left join workspaces w on w.id = d.workspace_id where d.id = $1 and (d.visibility = 'private' or w.visibility = 'closed')").bind(of).fetch_optional(&mut *tx.c).await?,
            "board" => sqlx::query_as("select b.visibility = 'private', null::uuid from boards b left join workspaces w on w.id = b.workspace_id where b.id = $1 and (b.visibility = 'private' or w.visibility = 'closed')").bind(of).fetch_optional(&mut *tx.c).await?,
            "file" => sqlx::query_as("select false, null::uuid from files f where f.id = $1 and f.object_id is null").bind(of).fetch_optional(&mut *tx.c).await?, _ => None };
        let title = platform::title_of(tx, object(&m.kind), of).await?;
        if let Some((private, by)) = closed { let mine = private && m.kind == "doc" && by.is_some() && by == tx.who.user; say("closed", if private { format!("“{title}” is private, so a new person can't open it") } else { format!("“{title}” is only open to some people here") }, mine.then_some("open")); }
        if let ("doc", Some(v)) = (m.kind.as_str(), m.version) { let now: i32 = sqlx::query_scalar("select version from docs where id = $1").bind(of).fetch_one(&mut *tx.c).await?; if now > v { say("changed", format!("“{title}” has changed since the plan was published"), (s.kind == "confirm").then_some("ask_again")); } }
        if m.kind == "file" { let newer: Option<Uuid> = sqlx::query_scalar("select id from files where replaces_id = $1 and deleted_at is null order by version desc limit 1").bind(of).fetch_optional(&mut *tx.c).await?; if newer.is_some() { say("changed", format!("There is a newer version of “{title}”"), Some("newer")); } }
    } } Ok(l)
}
/// What this person couldn't open today. Asked before they start, so that nobody is stuck in front of a closed door.
pub(super) async fn hidden_from(tx: &mut Tx, user: Uuid, l: &[&content::Step]) -> Result<Vec<Value>> {
    let mut out = vec![]; for s in l.iter().filter(|s| s.who.kind == "newcomer") { for m in s.materials.iter().filter(|m| m.of.is_some() && m.kind != "agreement_template") { if there(tx, m).await? && !opens_for(tx, user, m).await? { let t = if may_open(tx, m).await? { platform::title_of(tx, object(&m.kind), m.of.unwrap_or_default()).await? } else { String::new() }; out.push(json!({"step": s.title, "kind": m.kind, "of": m.of, "title": t})); } } } Ok(out)
}
/// Which version of each document is there right now. Kept with a published plan and with every confirmation.
pub(super) async fn stamp(tx: &mut Tx, l: &mut [Material]) -> Result<()> { for m in l.iter_mut().filter(|m| m.kind == "doc") { m.version = sqlx::query_scalar("select version from docs where id = $1").bind(m.of).fetch_optional(&mut *tx.c).await?; } Ok(()) }
/// Opens a private document of the caller's own to everybody here. Said out loud, never done in passing.
pub(super) async fn open_up(tx: &mut Tx, doc: Uuid) -> Result<()> {
    let mine: Option<bool> = sqlx::query_scalar("select created_by = cur_user() from docs where id = $1 and deleted_at is null").bind(doc).fetch_optional(&mut *tx.c).await?;
    if mine != Some(true) { return Err(Error::Forbidden("Only whoever wrote a private document can open it to others".into())); } crud::update(tx, crud::resource("docs")?, doc, json!({"visibility": "main"})).await.map(|_| ())
}
