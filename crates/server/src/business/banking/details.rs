//! Where suppliers and staff are paid. Kept encrypted, shown by their last digits, and every change is written down: the usual
//! fraud is a letter that says "our account has changed".
use super::{mark, writes};
use crate::{ctx::{Ctx, Tx}, business::util::*, error::{Error, Result, bad, field, not_found}, events::{self, Ev}, sealed, security};
use axum::{Json, extract::{Path, Query}, http::StatusCode};
use keystead_core::bank::iban;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

/// Whose: a supplier or a colleague.
#[derive(Clone, Copy)] pub enum Whose { Company(Uuid), Person(Uuid) }
impl Whose {
    fn of(kind: &str, id: Uuid) -> Result<Whose> { match kind { "companies" => Ok(Whose::Company(id)), "people" => Ok(Whose::Person(id)), _ => bad("Use companies or people") } }
    fn ids(self) -> (Option<Uuid>, Option<Uuid>) { match self { Whose::Company(c) => (Some(c), None), Whose::Person(u) => (None, Some(u)) } }
}
/// Finance keeps everybody's; each person keeps their own. Never an agent.
async fn enter(tx: &mut Tx, w: Whose) -> Result<String> {
    if tx.who.agent.is_some() { return Err(Error::Forbidden("Bank details are only shown to people".into())); }
    if !matches!(w, Whose::Person(u) if Some(u) == tx.who.user) { writes(tx)?; }
    let name: Option<String> = match w { Whose::Company(c) => sqlx::query_scalar("select name from companies where id = $1 and deleted_at is null").bind(c).fetch_optional(&mut *tx.c).await?, Whose::Person(u) => sqlx::query_scalar("select u.name from users u join memberships m on m.user_id = u.id and m.org_id = cur_org() where u.id = $1").bind(u).fetch_optional(&mut *tx.c).await? };
    name.ok_or_else(|| not_found(if matches!(w, Whose::Company(_)) { "company" } else { "person" }))
}
#[derive(Deserialize)] pub struct Show { #[serde(default)] reveal: bool }
pub async fn get_h(ctx: Ctx, Path((kind, id)): Path<(String, Uuid)>, Query(q): Query<Show>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let w = Whose::of(&kind, id)?; let name = enter(&mut tx, w).await?; let v = shown(&ctx, &mut tx, w, &name, q.reveal).await?;
    if q.reveal && !v["iban"].is_null() && !matches!(w, Whose::Person(u) if Some(u) == tx.who.user) { security::log::add(&mut tx, "bank_details_shown", if w.ids().0.is_some() { "company" } else { "user" }, Some(id), &name, json!({"account": v["hint"]})); }
    tx.commit().await?; Ok(Json(v))
}
async fn shown(ctx: &Ctx, tx: &mut Tx, w: Whose, name: &str, reveal: bool) -> Result<Value> {
    let (c, u) = w.ids(); let row: Option<Value> = sqlx::query_scalar("select jsonb_build_object('holder', d.holder, 'iban', d.secret, 'hint', d.hint, 'bic', d.bic, 'changed_at', d.changed_at, 'changed_by', b.name) from bank_details d left join users b on b.id = d.changed_by where (d.company_id = $1 or d.user_id = $2) and d.deleted_at is null").bind(c).bind(u).fetch_optional(&mut *tx.c).await?;
    let changes: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('at', c.created_at, 'by', u.name, 'from', c.before_hint, 'to', c.after_hint, 'note', c.note) from bank_detail_changes c left join users u on u.id = c.created_by where c.company_id = $1 or c.user_id = $2 order by c.created_at desc limit 50").bind(c).bind(u).fetch_all(&mut *tx.c).await?;
    let mut v = row.clone().unwrap_or_else(|| json!({"holder": null, "iban": null, "hint": null, "bic": null, "changed_at": null, "changed_by": null}));
    v["iban"] = match (reveal, v["iban"].as_str()) { (true, Some(s)) => iban::grouped(&sealed::open(&ctx.app, s)?).into(), _ => Value::Null };
    v["set"] = row.is_some().into(); v["name"] = name.into(); v["changes"] = changes.into(); Ok(v)
}
#[derive(Deserialize)] #[serde(deny_unknown_fields)] pub struct New { iban: String, #[serde(default)] bic: Option<String>, #[serde(default)] holder: Option<String>, /** How it was checked, e.g. "called them". */ #[serde(default)] note: Option<String> }
pub async fn put_h(ctx: Ctx, Path((kind, id)): Path<(String, Uuid)>, Json(b): Json<New>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let w = Whose::of(&kind, id)?; let name = enter(&mut tx, w).await?; let (c, u) = w.ids();
    let n = iban::check(&b.iban).or_else(|e| field("iban", e))?; let bic = match b.bic.as_deref().map(str::trim).filter(|x| !x.is_empty()) { Some(x) => Some(iban::check_bic(x).or_else(|e| field("bic", e))?), None => None };
    let clean = |s: &Option<String>, k: &str, max: usize| match s.as_deref().map(str::trim).filter(|x| !x.is_empty()) { Some(x) if x.chars().count() > max => field(k, format!("Use up to {max} characters")), x => Ok(x.map(str::to_string)) }; let (holder, note) = (clean(&b.holder, "holder", 70)?, clean(&b.note, "note", 500)?);
    let (hint, hash) = (iban::mask(&n), mark(&ctx.app, &n));
    let old: Option<(Uuid, String, String)> = sqlx::query_as("select id, hint, hash from bank_details where (company_id = $1 or user_id = $2) and deleted_at is null for update").bind(c).bind(u).fetch_optional(&mut *tx.c).await?;
    let moved = old.as_ref().is_none_or(|o| o.2 != hash); let was = old.as_ref().map(|o| o.1.clone());
    match &old {
        Some(o) => sqlx::query("update bank_details set secret = $2, hint = $3, hash = $4, bic = $5, holder = $6, changed_by = cur_user(), changed_at = case when hash = $4 then changed_at else now() end where id = $1").bind(o.0).bind(sealed::seal(&ctx.app, &n)?).bind(&hint).bind(&hash).bind(&bic).bind(&holder).execute(&mut *tx.c).await?,
        None => sqlx::query("insert into bank_details (company_id, user_id, secret, hint, hash, bic, holder, changed_by) values ($1, $2, $3, $4, $5, $6, $7, cur_user())").bind(c).bind(u).bind(sealed::seal(&ctx.app, &n)?).bind(&hint).bind(&hash).bind(&bic).bind(&holder).execute(&mut *tx.c).await?,
    };
    if moved { changed(&mut tx, w, &name, was.as_deref(), Some(&hint), note.as_deref()).await?; }
    let v = shown(&ctx, &mut tx, w, &name, false).await?; tx.commit().await?; Ok(Json(v))
}
async fn changed(tx: &mut Tx, w: Whose, name: &str, from: Option<&str>, to: Option<&str>, note: Option<&str>) -> Result<()> {
    let (c, u) = w.ids(); sqlx::query("insert into bank_detail_changes (company_id, user_id, before_hint, after_hint, note) values ($1, $2, $3, $4, $5)").bind(c).bind(u).bind(from).bind(to).bind(note).execute(&mut *tx.c).await?;
    let (kind, id) = match w { Whose::Company(c) => ("company", c), Whose::Person(u) => ("user", u) };
    security::log::add(tx, "bank_details_changed", kind, Some(id), name, json!({"from": from, "to": to, "note": note}));
    if let Whose::Company(c) = w { events::emit(tx, Ev { verb: "updated", object_type: "company", object_id: c, board_id: None, title: Some(name), data: json!({"changes": {"bank_details": {"from": from, "to": to}}}) }).await?; }
    // Whoever it is paid to would notice first when somebody else changed it.
    if let Whose::Person(u) = w && Some(u) != tx.who.user { notify(tx, u, "security", "Your bank details for repayments were changed", Some(&match to { Some(t) => format!("Repayments now go to {t}. Tell an admin if that is not yours."), None => "They were removed.".into() }), ("user", u), "/settings/profile").await?; }
    Ok(())
}
pub async fn remove_h(ctx: Ctx, Path((kind, id)): Path<(String, Uuid)>) -> Result<StatusCode> {
    let mut tx = ctx.tx().await?; let w = Whose::of(&kind, id)?; let name = enter(&mut tx, w).await?; let (c, u) = w.ids();
    let old: Option<String> = sqlx::query_scalar("delete from bank_details where company_id = $1 or user_id = $2 returning hint").bind(c).bind(u).fetch_optional(&mut *tx.c).await?;
    if let Some(o) = old { changed(&mut tx, w, &name, Some(&o), None, None).await?; } tx.commit().await?; Ok(StatusCode::NO_CONTENT)
}
/// Everybody with bank details, by their last digits.
pub async fn list_h(ctx: Ctx) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; writes(&tx)?; if tx.who.agent.is_some() { return Err(Error::Forbidden("Bank details are only shown to people".into())); }
    let rows: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('kind', case when d.company_id is null then 'people' else 'companies' end, 'id', coalesce(d.company_id, d.user_id), 'name', coalesce(c.name, u.name), 'holder', d.holder, 'account', d.hint, 'changed_at', d.changed_at, 'changed_by', b.name) from bank_details d left join companies c on c.id = d.company_id left join users u on u.id = d.user_id left join users b on b.id = d.changed_by where d.deleted_at is null order by coalesce(c.name, u.name) limit 5000").fetch_all(&mut *tx.c).await?;
    Ok(Json(json!({"data": rows})))
}
