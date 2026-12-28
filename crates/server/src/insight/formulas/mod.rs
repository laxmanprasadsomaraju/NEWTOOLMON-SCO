//! Formulas as fields of a question. One is kept with its report (`query.formulas`) or for a whole table (table `formulas`),
//! and is asked for as `formula.<key>`. The language is the one of boards, `keystead_core::formula`; `sql.rs` turns its tree into SQL.
pub mod check; pub mod kept; pub mod names; pub mod sql; pub mod suggest;
use super::fields::{Field, Source};
use crate::{boards::model::Clock, ctx::{App, Tx}, error::{Error, Result}};
use axum::Router;
use keystead_core::formula::{Formula, Wrong};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

pub use sql::{E, Made};
/// In front of the key wherever a question names one.
pub const WITHIN: &str = "formula.";
pub const KINDS: &[&str] = &["text", "number", "percent", "money", "time", "date", "yes_no"];
/// In one question, in one formula, and how long one is.
pub const MOST: usize = 20; const FIELDS: usize = 40; const LONG: usize = 4000; const DEEP: usize = 12; const KEPT: i64 = 200;

pub fn routes() -> Router<App> { Router::new().merge(check::routes()).merge(kept::routes()).merge(suggest::routes()) }

/// A formula as it is stored. Fields stand in it by key, so a renamed field still is the same field.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)] #[serde(deny_unknown_fields)]
pub struct Def { pub key: String, #[serde(default)] pub name: String, pub formula: String, /** One of `KINDS`; by itself what the formula gives. */ #[serde(default, skip_serializing_if = "Option::is_none")] pub kind: Option<String> }
impl Def { pub fn called(&self) -> String { if self.name.trim().is_empty() { super::fields::humanise(&self.key) } else { self.name.trim().into() } } }
/// Said about a list of them before anything is worked out.
pub fn sound(l: &[Def]) -> std::result::Result<(), String> {
    if l.len() > MOST { return Err(format!("A report can hold at most {MOST} formulas")); }
    for (i, d) in l.iter().enumerate() {
        if !valid(&d.key) { return Err(format!("`{}` can't be the key of a formula. Use small letters, digits and _", d.key.chars().take(60).collect::<String>())); }
        if l[..i].iter().any(|o| o.key == d.key) { return Err(format!("There are two formulas `{}`", d.key)); }
        if d.formula.len() > LONG { return Err(format!("`{}` is too long. {LONG} characters are the most", d.key)); }
        if d.name.len() > 200 { return Err("That name is too long".into()); }
        if let Some(k) = &d.kind && !KINDS.contains(&k.as_str()) { return Err(format!("`{k}` isn't a kind of answer. Use {}", KINDS.join(", "))); }
    } Ok(())
}
pub fn valid(k: &str) -> bool { k.len() <= 60 && k.starts_with(|c: char| c.is_ascii_lowercase()) && k.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') }
/// The formulas a report, a widget or a question brings along.
pub fn within(settings: &Value) -> Vec<Def> { [&settings["query"]["formulas"], &settings["formulas"]].iter().find(|v| v.is_array()).and_then(|v| serde_json::from_value::<Vec<Def>>((*v).clone()).ok()).filter(|l| sound(l).is_ok()).unwrap_or_default() }
/// Drops the formulas a question brings but never asks for: this reader may not be allowed to see what they read.
pub fn only_used(q: &mut Value) {
    let all = within(q); if all.is_empty() { return; } let mut rest = q.clone(); if let Some(m) = rest.as_object_mut() { m.remove("formulas"); } let mut names = vec![]; kept::named(&rest, &mut names); let mut i = 0;
    while i < names.len() { if let Some(d) = names[i].strip_prefix(WITHIN).and_then(|k| all.iter().find(|d| d.key == k)) { for r in keystead_core::formula::Formula::parse(&d.formula).map(|f| f.refs()).unwrap_or_default() { if !names.contains(&r) { names.push(r); } } } i += 1; }
    if let Some(l) = q["formulas"].as_array_mut() { l.retain(|d| d["key"].as_str().is_some_and(|k| names.iter().any(|n| n.strip_prefix(WITHIN) == Some(k)))); }
}
pub async fn of_table(tx: &mut Tx, source: &str) -> Result<Vec<Def>> { Ok(sqlx::query_as::<_, (String, String, String, Option<String>)>("select key, name, formula, kind from formulas where source = $1 and deleted_at is null order by lower(name), key limit $2").bind(source).bind(KEPT).fetch_all(&mut *tx.c).await?.into_iter().map(|(key, name, formula, kind)| Def { key, name, formula, kind }).collect()) }

pub struct Ready { pub def: Def, pub formula: Formula, pub total: bool }
/// The formulas a question needs, those read by others first, and the fields they read.
#[derive(Default)] pub struct Set { pub list: Vec<Ready>, pub refs: Vec<String> }
impl Set { pub fn total(&self, name: &str) -> bool { name.strip_prefix(WITHIN).is_some_and(|k| self.list.iter().any(|r| r.def.key == k && r.total)) } }
/// `all`: also those kept for the table that nobody asked for. A formula in a loop, or one that can't be read, is as if it weren't there.
pub async fn gather(tx: &mut Tx, source: &str, asked: &[String], own: &[Def], all: bool) -> Result<Set> {
    let mut want: Vec<String> = vec![]; for n in asked { if let Some(k) = n.strip_prefix(WITHIN) && !want.iter().any(|w| w == k) { want.push(k.into()); } }
    if want.is_empty() && own.is_empty() && !all { return Ok(Set::default()); }
    let mut defs = own.to_vec(); let kept = if all || !want.is_empty() || own.iter().any(|d| d.formula.contains(WITHIN)) { of_table(tx, source).await? } else { vec![] };
    for k in kept { if !defs.iter().any(|d| d.key == k.key) { defs.push(k); } } if all { want.extend(defs.iter().map(|d| d.key.clone())); }
    let mut set = Set::default(); let mut path = vec![]; for k in &want { visit(k, &defs, &mut set, &mut path); }
    for r in &set.list { for f in r.formula.refs() { if !f.starts_with(WITHIN) && !set.refs.contains(&f) { set.refs.push(f); } } }
    // A timeline named with its start or end is two fields; both cost nothing.
    let ends: Vec<String> = set.refs.iter().flat_map(|r| [format!("{r}.start"), format!("{r}.end")]).filter(|n| n.matches('.').count() == 1).collect(); set.refs.extend(ends);
    Ok(set)
}
fn visit(k: &str, defs: &[Def], set: &mut Set, path: &mut Vec<String>) -> bool {
    if set.list.iter().any(|r| r.def.key == k) { return true; }
    if path.iter().any(|p| p == k) || path.len() >= DEEP { return false; }
    let Some(d) = defs.iter().find(|d| d.key == k) else { return false }; let Ok(formula) = Formula::parse(&d.formula) else { return false }; let refs = formula.refs(); if refs.len() > FIELDS { return false; }
    path.push(k.into()); let whole = refs.iter().filter_map(|r| r.strip_prefix(WITHIN)).all(|r| visit(r, defs, set, path)); path.pop(); if !whole { return false; }
    let total = sql::on_totals(formula.node(), &|r| set.total(r)); set.list.push(Ready { def: d.clone(), formula, total }); true
}

/// What a source knows about formulas once they are worked out for this reader.
#[derive(Default)] pub struct Worked { pub fields: Vec<(String, Field)>, pub lits: Vec<String>, pub made: HashMap<String, Made>, pub names: HashMap<String, String>, /** What each gives when nobody says. */ pub guess: HashMap<String, &'static str>, /** For whoever is writing one. Never shown to a reader of a report. */ pub wrong: HashMap<String, Wrong>, clock: Option<Clock> }
impl Worked {
    /// Only what this reader may see: a formula that reads anything else isn't there, whatever it is asked for.
    pub async fn out(tx: &mut Tx, src: &Source, set: Set) -> Result<Worked> {
        if set.list.is_empty() { return Ok(Worked::default()); }
        sqlx::query("select set_config('statement_timeout', '30000', true) where current_setting('statement_timeout') in ('0', $1)").bind(crate::LONGEST).execute(&mut *tx.c).await?;
        let clock = Clock::load(tx).await?; let mut w = Worked::default(); let tx = &*tx;
        let field = |n: &str| src.plain_field(tx, n); let label = |l: &super::fields::Label, id: &str| super::fields::label_sql(tx, l, id);
        for r in set.list {
            let mut made = Made { formula: r.formula, kind: r.def.kind.clone(), row: None }; let mut lits = w.lits.clone(); let whole = made.formula.node().at();
            let mut spare = vec![]; let mut rd = sql::Reader::new(&field, &label, &w.made, &clock, if r.total { &mut spare } else { &mut lits });
            let e = if r.total { rd.over(&made.formula, "m") } else { rd.row(&made.formula) }; if let Ok(e) = &e { w.guess.insert(r.def.key.clone(), sql::guess(e)); }
            let ok = match e.and_then(|e| rd.shaped(e, r.def.kind.as_deref(), whole)) { Err(e) => { w.wrong.insert(r.def.key.clone(), e); false } Ok(_) if r.total => true, Ok(e) => { let f = rd.field(&r.def.called(), &e); w.fields.push((format!("{WITHIN}{}", r.def.key), f)); made.row = Some(e); true } };
            if ok { w.lits = lits; w.names.insert(r.def.key.clone(), r.def.called()); w.made.insert(r.def.key, made); }
        }
        w.clock = Some(clock); Ok(w)
    }
    pub fn field(&self, name: &str) -> Option<&Field> { self.fields.iter().find(|f| f.0 == name).map(|f| &f.1) }
    pub fn total(&self, name: &str) -> bool { name.strip_prefix(WITHIN).and_then(|k| self.made.get(k)).is_some_and(|m| m.row.is_none()) }
    /// One worked out on totals: its name, its SQL over a group, and the columns `<column>_0`… it needs of each record. Those read `fx`, the SQL itself reads `fq`.
    pub fn over(&self, tx: &Tx, src: &Source, name: &str, column: &str, lits: &mut Vec<String>) -> Result<(String, Field, Vec<String>)> {
        let none = || Error::Bad(format!("Unknown field `{name}`")); let key = name.strip_prefix(WITHIN).ok_or_else(none)?; let m = self.made.get(key).ok_or_else(none)?; let clock = self.clock.as_ref().ok_or_else(none)?;
        let field = |n: &str| src.plain_field(tx, n); let label = |l: &super::fields::Label, id: &str| super::fields::label_sql(tx, l, id);
        let mut rd = sql::Reader::new(&field, &label, &self.made, clock, lits); let e = rd.over(&m.formula, column).and_then(|e| rd.shaped(e, m.kind.as_deref(), m.formula.node().at())).map_err(|w| Error::Bad(w.message))?; let picks = std::mem::take(&mut rd.picks);
        // Its times stay on the organisation's clock: nothing is grouped by them.
        let f = rd.field("", &e); Ok((self.names.get(key).cloned().unwrap_or_default(), f, picks))
    }
}
