//! Whether a formula works, said while it is written: what is wrong and where, on what level it works, and its answer for a few real records.
use super::{Def, KINDS, WITHIN, gather, names::{back, keyed, shown}, sound};
use crate::{ctx::{App, Ctx, Tx}, error::{Error, Result}, insight::{fields::Source, query::{self, Query}}};
use axum::{Json, Router, routing::{get, post}};
use keystead_core::{formula::{At, Formula, Node, Op}, functions};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;

pub fn routes() -> Router<App> { Router::new().route("/formulas/check", post(check_h)).route("/formulas/functions", get(functions_h)) }
async fn functions_h(_ctx: Ctx) -> Json<Value> { Json(json!({"functions": functions::catalogue(), "kinds": KINDS, "units": ["days", "weeks", "months", "quarters", "years", "hours", "minutes"], "patterns": ["MMM D, YYYY", "D MMMM YYYY", "YYYY-MM-DD", "MMMM YYYY", "#,##0", "#,##0.00", "0%"]})) }

#[derive(Deserialize)] #[serde(deny_unknown_fields)]
pub struct Ask { pub source: String, pub formula: String, /** Its key when it is being changed. */ #[serde(default)] pub key: Option<String>, #[serde(default)] pub name: Option<String>, #[serde(default)] pub kind: Option<String>, /** The other formulas of the same report. */ #[serde(default)] pub formulas: Vec<Def>, /** Narrows the examples the way the report is narrowed. */ #[serde(default)] pub filter: Value, /** Answers for a few records come with it unless this is false. */ #[serde(default = "yes")] pub examples: bool }
fn yes() -> bool { true }
async fn check_h(ctx: Ctx, Json(a): Json<Ask>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; Ok(Json(match look(&mut tx, &a, a.examples).await? { Ok(f) => f.said, Err((message, at)) => json!({"ok": false, "message": message, "at": {"from": at.from, "to": at.to}}) })) }

pub struct Found { pub def: Def, pub said: Value }
/// `Err` is something wrong with the formula, for whoever is writing it.
pub async fn look(tx: &mut Tx, a: &Ask, try_it: bool) -> Result<std::result::Result<Found, (String, At)>> {
    // A formula somebody is still typing must never hold up anything else.
    sqlx::query("select set_config('statement_timeout', '8000', true)").execute(&mut *tx.c).await?;
    let mut key = a.key.clone().unwrap_or_else(|| "this_formula".into()); if !super::valid(&key) { key = "this_formula".into(); } let whole = At { from: 0, to: a.formula.chars().count() };
    let mut own: Vec<Def> = a.formulas.iter().filter(|d| d.key != key).cloned().collect(); sound(&own).map_err(Error::Bad)?;
    let mut def = Def { key: key.clone(), name: a.name.clone().unwrap_or_default(), formula: a.formula.clone(), kind: a.kind.clone().filter(|k| !k.is_empty()) }; if let Err(m) = sound(std::slice::from_ref(&def)) { return Ok(Err((m, whole))); }
    // It may be read by formulas it reads itself, so those are worked out with it in place.
    let around: Vec<Def> = own.iter().cloned().chain([def.clone()]).collect(); let k = match keyed(tx, &a.source, &own, &a.formula).await? { Ok(k) => k, Err(w) => { if let Some(l) = loops(tx, &a.source, &around, &key).await? { return Ok(Err((l, w.at))); } return Ok(Err((w.message, w.at))); } };
    def.formula = k.formula.clone(); own.push(def.clone()); if let Some(l) = loops(tx, &a.source, &own, &key).await? { return Ok(Err((l, whole))); }
    let name = format!("{WITHIN}{key}"); let src = Source::open_with(tx, &a.source, std::slice::from_ref(&name), &[], &own).await?;
    if let Some(w) = src.worked.wrong.get(&key) { return Ok(Err((w.message.clone(), back(w.at, &k.moved)))); }
    let total = src.worked.total(&name); if src.field(tx, &name).is_none() && !total { return Ok(Err(("This formula can't be worked out. The formulas it reads build on each other too deeply".into(), whole))); }
    let (field, guess, all) = { let f = if total { src.worked.over(tx, &src, &name, "m", &mut vec![])?.1 } else { src.field(tx, &name).ok_or_else(|| Error::Bad("That formula can't be worked out".into()))? }; (f, src.worked.guess.get(&key).copied().unwrap_or("text"), src.names(tx).await?.iter().filter_map(|n| src.field(tx, n)).map(|f| f.name).collect::<Vec<_>>()) };
    let kinds: Vec<&str> = match field.target.ty { crate::sqlfilter::Ty::Num => vec!["number", "money", "percent", "time", "text"], crate::sqlfilter::Ty::Bool => vec!["yes_no", "text"], crate::sqlfilter::Ty::Date | crate::sqlfilter::Ty::Datetime => vec!["date", "text"], _ => match guess { "text" => vec!["text"], g => vec!["text", g] } };
    let parsed = Formula::parse(&def.formula).map_err(Error::Bad)?; let reads: Vec<Value> = parsed.refs().iter().map(|r| json!({"key": r, "label": k.names.get(r)})).collect();
    let mut said = json!({"ok": true, "formula": def.formula, "shown": shown(&def.formula, &k.names, &all), "level": if total { "totals" } else { "record" }, "level_said": if total { "Worked out on totals: once for each group, and once for everything together" } else { "Worked out for each record. Groups then add up, average or count the answers" }, "kind": def.kind.as_deref().unwrap_or(guess), "guessed": guess, "kinds": kinds, "format": field.format, "reads": reads});
    if !total && def.kind.as_deref().unwrap_or(guess) == "percent" && let Some(b) = summed(parsed.node(), &|r| src.field(tx, r).is_some_and(|f| f.target.ty == crate::sqlfilter::Ty::Num)) { said["better"] = json!({"formula": b, "shown": shown(&b, &k.names, &all), "why": "Percentages of single records can't be added up. Divided after adding up, this is right for every group and for everything"}); }
    if try_it { said["examples"] = examples(tx, a, &own, &name, total, src.title(), &parsed).await?; }
    Ok(Ok(Found { def, said }))
}
/// The answer for a few records, or for all of them where it is worked out on totals.
async fn examples(tx: &mut Tx, a: &Ask, own: &[Def], name: &str, total: bool, title: &str, f: &Formula) -> Result<Value> {
    let filter = if a.filter.is_object() { a.filter.clone() } else { json!({}) };
    if total { let q: Query = serde_json::from_value(json!({"source": a.source, "measures": [{"field": name}], "filter": filter, "formulas": own})).map_err(|e| Error::Bad(e.to_string()))?; let r = query::run(tx, &q).await?; return Ok(json!({"all": r["rows"][0]["value"], "format": r["columns"][0]["format"]})); }
    let mut show = vec![title.to_string()]; for r in f.refs() { if show.len() < 4 && !show.contains(&r) { show.push(r); } } show.push(name.into());
    // Records that have an answer say more than those without.
    for with in [true, false] { let filter = if with { crate::insight::drill::both(&filter, &json!({"field": name, "op": "not_empty"})) } else { filter.clone() }; let q: Query = serde_json::from_value(json!({"source": a.source, "measures": show.iter().map(|s| json!({"field": s})).collect::<Vec<_>>(), "filter": filter, "limit": 5, "formulas": own})).map_err(|e| Error::Bad(e.to_string()))?; let r = query::run(tx, &q).await?; if !with || r["rows"].as_array().is_some_and(|l| !l.is_empty()) { return Ok(json!({"columns": r["columns"], "rows": r["rows"], "count": r["count"]})); } }
    Ok(Value::Null)
}
/// Formulas that read each other in a circle, in words.
async fn loops(tx: &mut Tx, source: &str, own: &[Def], key: &str) -> Result<Option<String>> {
    let mut defs = own.to_vec(); if own.iter().any(|d| d.formula.contains(WITHIN)) { for d in super::of_table(tx, source).await? { if !defs.iter().any(|o| o.key == d.key) { defs.push(d); } } }
    let deps: HashMap<String, Vec<String>> = defs.iter().filter_map(|d| Some((d.key.clone(), Formula::parse(&d.formula).ok()?.refs().iter().filter_map(|r| r.strip_prefix(WITHIN).map(String::from)).collect()))).collect();
    // Only a circle this one is part of, or that it reads, is this one's problem.
    let mut reach = vec![key.to_string()]; let mut i = 0; while i < reach.len() { for d in deps.get(&reach[i]).cloned().unwrap_or_default() { if !reach.contains(&d) { reach.push(d); } } i += 1; }
    let deps = deps.into_iter().filter(|d| reach.contains(&d.0)).collect(); let Some(p) = keystead_core::formula::cycle(&deps) else { return Ok(None) }; if !p.contains(&key.to_string()) { return Ok(Some("This reads formulas that read each other in a circle".into())); }
    // A kept one is named as it stands in the table, and only to somebody who may read all of it.
    let others: Vec<String> = p.iter().filter(|k| !own.iter().any(|d| d.key == **k)).map(|k| format!("{WITHIN}{k}")).collect(); let src = Source::open_with(tx, source, &others, &[], &[]).await?;
    let called = |k: &String| match own.iter().find(|d| d.key == *k) { Some(d) => d.called(), None => { let n = format!("{WITHIN}{k}"); if src.worked.total(&n) || src.field(tx, &n).is_some() { defs.iter().find(|d| d.key == *k).map_or(k.clone(), Def::called) } else { "a formula you can't open".into() } } };
    Ok(Some(format!("These formulas read each other in a circle: {}", p.iter().map(called).collect::<Vec<_>>().join(" → "))))
}
/// `{a} / {b}` as `SUM({a}) / SUM({b})`, where both sides are amounts of a record.
fn summed(n: &Node, num: &dyn Fn(&str) -> bool) -> Option<String> {
    match n {
        Node::Bin(Op::Div, a, b, _) => side(a, num).zip(side(b, num)).map(|(a, b)| format!("{a} / {b}")), Node::Call(f, a, _) if f == "DIVIDE" => side(&a[0], num).zip(side(&a[1], num)).map(|(a, b)| format!("{a} / {b}")),
        Node::Call(f, a, _) if f == "ROUND" => { let i = summed(&a[0], num)?; Some(match a.get(1) { Some(Node::Lit(v, _)) => format!("ROUND({i}, {})", v.text()), None => format!("ROUND({i})"), _ => return None }) } _ => None,
    }
}
/// Each amount added up by itself: a sum of differences is the difference of the sums, and every part stays visible.
fn side(n: &Node, num: &dyn Fn(&str) -> bool) -> Option<String> { match n { Node::Ref(r, p, _) if p.is_empty() && num(r) => Some(format!("SUM({{{r}}})")), Node::Bin(op @ (Op::Add | Op::Sub), a, b, _) => Some(format!("({} {} {})", side(a, num)?, if *op == Op::Add { "+" } else { "-" }, side(b, num)?)), _ => None } }

/// The formulas a report or widget brings, each checked: (index, what is wrong).
pub async fn wrong(tx: &mut Tx, source: &str, own: &[Def]) -> Result<Vec<(usize, String)>> {
    let mut out = vec![]; let names: Vec<String> = own.iter().map(|d| format!("{WITHIN}{}", d.key)).collect(); let src = Source::open_with(tx, source, &names, &[], own).await?; let set = gather(tx, source, &names, own, false).await?;
    for (i, d) in own.iter().enumerate() { if let Err(m) = Formula::parse(&d.formula) { out.push((i, m)); } else if let Some(w) = src.worked.wrong.get(&d.key) { out.push((i, w.message.clone())); } else if !set.list.iter().any(|r| r.def.key == d.key) { out.push((i, loops(tx, source, own, &d.key).await?.unwrap_or_else(|| "It reads a formula that isn't there".into()))); } } Ok(out)
}
