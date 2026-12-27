//! A formula as people read it (`{Client › Owner}`) and as it is stored (`{company_id.owner_id}`).
use super::{Def, FIELDS, WITHIN, sql::R};
use crate::{ctx::Tx, error::Result, insight::fields::{Known, Source}};
use keystead_core::formula::{At, Formula, Node, Wrong};
use std::collections::HashMap;

/// Every field in a formula, with its place.
pub fn places(f: &Formula) -> Vec<(String, String, At)> { fn go(n: &Node, out: &mut Vec<(String, String, At)>) { match n { Node::Lit(..) => {} Node::Ref(r, p, at) => out.push((r.clone(), p.clone(), *at)), Node::Neg(a) => go(a, out), Node::Bin(_, a, b, _) => { go(a, out); go(b, out) } Node::Call(_, a, _) => a.iter().for_each(|x| go(x, out)) } } let mut l = vec![]; go(f.node(), &mut l); l.sort_by_key(|x| x.2.from); l }
/// The formula with other names in the same places, and where each now stands: (now, before).
pub fn renamed(src: &str, places: &[(String, String, At)], to: &dyn Fn(&str) -> String) -> (String, Vec<(At, At)>) {
    let c: Vec<char> = src.chars().collect(); let (mut out, mut at, mut moved) = (String::new(), 0, vec![]);
    for (n, part, p) in places { out.extend(&c[at..p.from]); let from = out.chars().count(); out.push('{'); out.push_str(&to(n)); if !part.is_empty() { out.push('#'); out.push_str(part); } out.push('}'); moved.push((At { from, to: out.chars().count() }, *p)); at = p.to; }
    out.extend(&c[at..]); (out, moved)
}
/// Where something in the stored text stands in what was typed.
pub fn back(at: At, moved: &[(At, At)]) -> At { let one = |p: usize, end: bool| match moved.iter().rev().find(|(now, _)| if end { now.from < p } else { now.from <= p }) { None => p, Some((now, was)) if p < now.to || end && p == now.to => if end { was.to } else { was.from }, Some((now, was)) => was.to + (p - now.to) }; At { from: one(at.from, false), to: one(at.to, true) } }

/// What the formula says with keys instead of names, where each key came from, and the names. A field the reader has no right to is as unknown as one that doesn't exist.
pub struct Keyed { pub formula: String, pub moved: Vec<(At, At)>, pub names: HashMap<String, String> }
pub async fn keyed(tx: &mut Tx, source: &str, own: &[Def], src: &str) -> Result<R<Keyed>> {
    let f = match Formula::read(src) { Ok(f) => f, Err(w) => return Ok(Err(w)) }; let places = places(&f); let all = f.refs();
    if all.len() > FIELDS { return Ok(Err(Wrong { message: format!("A formula can read at most {FIELDS} fields"), at: f.node().at() })); }
    let first = Source::whole_with(tx, source, &all, own).await?; let (_, base) = Source::known(tx, source, None).await?; let mut keys: HashMap<String, String> = HashMap::new(); let mut names = HashMap::new(); let mut seen: HashMap<String, Vec<Known>> = HashMap::from([(String::new(), base)]);
    for (n, _, at) in &places {
        if keys.contains_key(n) { continue; }
        let (key, name) = if let Some(f) = first.field(tx, n) { (n.clone(), f.name) } else if first.worked.total(n) { (n.clone(), first.worked.names[&n[WITHIN.len()..]].clone()) }
            else if let Some((k, name)) = first.worked.names.iter().find(|x| same(x.1, n)) { (format!("{WITHIN}{k}"), name.clone()) }
            else { match walk(tx, source, n, &mut seen).await? { Some(x) => x, None => return Ok(Err(Wrong { message: format!("There is no field `{}` you can use here", n.chars().take(80).collect::<String>()), at: *at })) } };
        keys.insert(n.clone(), key.clone()); names.insert(key, name);
    }
    let (formula, moved) = renamed(src.trim_end(), &places, &|n| keys.get(n).cloned().unwrap_or_else(|| n.into())); Ok(Ok(Keyed { formula: formula.trim_start_matches(|c: char| c.is_whitespace()).to_string(), moved: shift(moved, formula.chars().take_while(|c| c.is_whitespace()).count()), names }))
}
fn shift(l: Vec<(At, At)>, by: usize) -> Vec<(At, At)> { l.into_iter().map(|(n, w)| (At { from: n.from - by, to: n.to - by }, w)).collect() }
fn same(a: &str, b: &str) -> bool { a.trim().to_lowercase() == b.trim().to_lowercase() }
/// `Client › Owner`, one link after the other.
async fn walk(tx: &mut Tx, source: &str, path: &str, seen: &mut HashMap<String, Vec<Known>>) -> Result<Option<(String, String)>> {
    let steps: Vec<&str> = path.split(['›', '>']).map(str::trim).collect(); if steps.len() > 4 { return Ok(None); } let (mut via, mut said) = (String::new(), vec![]);
    for (i, s) in steps.iter().enumerate() {
        if !seen.contains_key(&via) { let l = Source::known(tx, source, Some(&via)).await?.1; seen.insert(via.clone(), l); }
        let Some(k) = seen[&via].iter().find(|k| same(&k.name, s) || k.key.rsplit('.').next() == Some(s)) else { return Ok(None) }; said.push(k.name.clone());
        if i + 1 == steps.len() { return Ok(Some((k.key.clone(), said.join(" › ")))); }
        if k.link.is_none() { return Ok(None); } via = k.key.clone();
    } Ok(None)
}
/// For reading: names where they are plain and only one field has them, keys elsewhere.
pub fn shown(formula: &str, names: &HashMap<String, String>, all: &[String]) -> String {
    let Ok(f) = Formula::read(formula) else { return formula.into() };
    renamed(formula, &places(&f), &|k| match names.get(k) { Some(n) if !n.contains(['{', '}', '#']) && !n.trim().is_empty() && all.iter().filter(|x| same(x, n)).count() <= 1 && !names.iter().any(|(o, x)| o != k && same(x, n)) => n.clone(), _ => k.into() }).0
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn places_move_with_the_names() {
        let src = "{Client › Owner} & {Name#start} + 1"; let f = Formula::read(src).unwrap(); let (out, moved) = renamed(src, &places(&f), &|n| if n == "Name" { "n".into() } else { "company_id.owner_id".into() }); assert_eq!(out, "{company_id.owner_id} & {n#start} + 1");
        let at = |s: &str, t: &str| { let i = s[..s.find(t).unwrap()].chars().count(); At { from: i, to: i + t.chars().count() } }; let b = |t: &str| { let x = back(at(&out, t), &moved); (x.from, x.to) };
        let w = |t: &str| { let a = at(src, t); (a.from, a.to) }; assert_eq!(b("1"), w("1")); assert_eq!(b("{n#start}"), w("{Name#start}")); assert_eq!(b("{company_id.owner_id}"), w("{Client › Owner}")); assert_eq!(b(&out), w(src));
    }
}
