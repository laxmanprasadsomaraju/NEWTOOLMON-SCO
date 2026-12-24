//! The shape of a workflow: nested steps, where a run is in them, and whether they make sense when published.
use super::{catalog::{self, ACTIONS, FLOW, TRIGGERS}, validate::{self, Check, Each}};
use crate::{ctx::{App, Tx}, error::{Error, Result, field}, platform};
use chrono::NaiveDate;
use keystead_core::{caps::Access, filter::Filter, filter_eval, recur, registry};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

/// What is published, kept per version and edited as a draft.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)] #[serde(default, deny_unknown_fields)]
pub struct Flow { pub triggers: Vec<Value>, pub conditions: Value, pub flow: Vec<Value>, pub settings: Value }
#[derive(Debug, Clone, Serialize)] pub struct Problem { /** `null` for the workflow itself, `trigger.<n>`, or a step's id */ pub step: Option<String>, pub field: String, pub message: String }

const MAX_STEPS: usize = 100;
const MAX_NESTING: usize = 6;
/// Parts of a step that hold other steps or are checked on their own.
const OUTSIDE: &[&str] = &["id", "note", "conditions", "branches", "else", "steps", "timeout", "approved", "declined", "on"];

fn list<'a>(v: &'a Value, k: &str) -> &'a [Value] { v[k].as_array().map(Vec::as_slice).unwrap_or_default() }
/// The lists of steps inside a step, each with its name.
pub fn inside(s: &Value) -> Vec<(String, &[Value])> {
    match s["type"].as_str().unwrap_or("") {
        "if" => list(s, "branches").iter().enumerate().map(|(i, b)| (i.to_string(), list(b, "steps"))).chain([("else".to_string(), list(s, "else"))]).collect(),
        "for_each" => vec![("steps".into(), list(s, "steps"))], "wait" => vec![("timeout".into(), list(s, "timeout"))],
        "approval" => vec![("approved".into(), list(s, "approved")), ("declined".into(), list(s, "declined"))],
        _ => vec![],
    }
}
/// Whether some step works on the item that started the workflow. A scheduled one then runs once per matching item.
pub fn needs_item(steps: &[Value]) -> bool {
    steps.iter().any(|s| {
        let ty = s["type"].as_str().unwrap_or("");
        let own = catalog::find(&ACTIONS, ty).is_some_and(|x| x.item && !matches!(s["target"].as_str(), Some("created" | "each")))
            || ty == "wait" && s["mode"] != "time" || ty == "if" && s["subject"] != "each" || ty == "for_each" && matches!(s["over"].as_str(), Some("subitems" | "linked"));
        own || inside(s).iter().any(|(_, l)| if ty == "for_each" { l.iter().any(|x| needs_item(std::slice::from_ref(x)) && x["type"] != "if") } else { needs_item(l) })
    })
}

// ── where a run is ──
/// A step that has been dealt with. `detail` says which way it went.
#[derive(Debug, Clone)] pub struct Done { pub ok: bool, pub detail: Value }
#[derive(Debug, PartialEq)]
pub enum Next<'a> { /** the innermost repeat and which of its items */ Step { path: String, step: &'a Value, each: Option<(String, usize)> }, Stopped, End }
/// Walks from the top past everything that is done. Nothing but the list of finished steps says where a run is, so it
/// can be picked up by any server at any time.
pub fn next<'a>(steps: &'a [Value], prefix: &str, each: Option<(String, usize)>, done: &HashMap<String, Done>) -> Next<'a> {
    for s in steps {
        let path = format!("{prefix}{}", s["id"].as_str().unwrap_or("?"));
        let Some(d) = done.get(&path).filter(|d| d.ok) else { return Next::Step { path, step: s, each } };
        let went = |k: &str| d.detail[k].as_str().unwrap_or("").to_string();
        let taken: &[Value] = match s["type"].as_str().unwrap_or("") {
            "stop" => return Next::Stopped,
            "if" => match &d.detail["branch"] { Value::Number(n) => s["branches"].get(n.as_u64().unwrap_or(0) as usize).map(|b| list(b, "steps")).unwrap_or_default(), Value::String(_) => list(s, "else"), _ => &[] },
            "wait" if d.detail["timed_out"] == true => list(s, "timeout"),
            "approval" => list(s, if went("decision") == "approved" { "approved" } else { "declined" }),
            "for_each" => {
                for i in 0..list(&d.detail, "ids").len() { match next(list(s, "steps"), &format!("{path}#{i}/"), Some((path.clone(), i)), done) { Next::End => {} o => return o } }
                &[]
            }
            _ => &[],
        };
        match next(taken, prefix, each.clone(), done) { Next::End => {} o => return o }
    }
    Next::End
}

/// Why a filter doesn't hold, as the comparisons that failed.
pub fn unmet(f: &Filter, get: &dyn Fn(&str) -> Value, today: NaiveDate) -> Vec<Value> {
    match f {
        Filter::And { and } => and.iter().flat_map(|x| unmet(x, get, today)).collect(),
        f if filter_eval::matches(f, get, today).unwrap_or(false) => vec![],
        Filter::Or { or } => or.iter().flat_map(|x| unmet(x, get, today)).collect(),
        Filter::Cond { field, op, value } => vec![json!({"field": field, "op": op, "value": value, "is": get(field)})],
        _ => vec![],
    }
}

// ── is it right? ──
/// Gives every step an id of its own. The first to use one keeps it.
pub fn identify(steps: &mut [Value], ids: &mut HashSet<String>) {
    for s in steps.iter_mut().filter(|s| s.is_object()) {
        let own = s["id"].as_str().filter(|i| !i.is_empty() && i.len() <= 40 && i.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')) && !ids.contains(*i)).map(str::to_string);
        let id = own.unwrap_or_else(|| (1..).map(|n| format!("s{n}")).find(|n| !ids.contains(n)).unwrap_or_default());
        ids.insert(id.clone()); s["id"] = id.into();
        for b in s.get_mut("branches").and_then(Value::as_array_mut).into_iter().flatten() { if let Some(l) = b.get_mut("steps").and_then(Value::as_array_mut) { identify(l, ids); } }
        for k in ["else", "steps", "timeout", "approved", "declined"] { if let Some(l) = s.get_mut(k).and_then(Value::as_array_mut) { identify(l, ids); } }
    }
}
/// Finds everything wrong at once, so the editor can show it where it is. Labels are resolved to ids on the way.
pub async fn check(app: &App, tx: &mut Tx, board: Option<Uuid>, f: &mut Flow) -> Result<Vec<Problem>> {
    match board { Some(b) => validate::may_automate(tx, b).await?, None => if !tx.who.manages() { return Err(Error::Forbidden("Only managers can create workflows that aren't on a board".into())); } }
    identify(&mut f.flow, &mut HashSet::new());
    let mut out = vec![];
    let mut say = |step: Option<String>, field: &str, message: String| out.push(Problem { step, field: field.into(), message });
    if f.triggers.is_empty() { say(None, "triggers", "Choose what starts this workflow".into()); }
    if f.triggers.len() > 10 { say(None, "triggers", "Use at most 10 triggers".into()); }
    if f.triggers.iter().filter(|t| matches!(t["type"].as_str(), Some("every" | "record_schedule"))).count() > 1 { say(None, "triggers", "Use one schedule per workflow".into()); }
    if f.flow.is_empty() { say(None, "flow", "Add at least one step".into()); }
    if !matches!(f.settings["repeat"].as_str(), None | Some("always" | "one_at_a_time" | "once")) { say(None, "settings", "repeat is always, one_at_a_time or once".into()); }
    let mut c = Check::new(app, tx, board);
    let mut resources: Vec<Option<String>> = vec![];
    let mut itemless = board.is_none();
    for (i, t) in f.triggers.iter_mut().enumerate() {
        let ty = t["type"].as_str().unwrap_or("").to_string(); let at = Some(format!("trigger.{i}"));
        let Some(spec) = catalog::find(&TRIGGERS, &ty) else { out.push(Problem { step: at, field: "type".into(), message: "Choose what starts this".into() }); continue };
        if spec.scope == "board" && board.is_none() { out.push(Problem { step: at.clone(), field: "type".into(), message: "This trigger needs a board".into() }); continue; }
        if let Some(p) = problem(c.step(spec, t, "").await, at.clone())? { out.push(p); }
        else if matches!(ty.as_str(), "every" | "record_schedule") && let Err(m) = recur::next_slot(t, chrono::Utc::now().naive_utc()) { out.push(Problem { step: at, field: "unit".into(), message: m }); }
        if spec.scope == "global" || ty == "webhook_received" { itemless = true; }
        resources.push(t["resource"].as_str().map(str::to_string));
    }
    // With triggers of different kinds there is no one record type to speak of.
    let same = resources.first().cloned().flatten().filter(|r| resources.iter().all(|x| x.as_deref() == Some(r)));
    if resources.iter().any(Option::is_some) && same.is_none() { out.push(Problem { step: None, field: "triggers".into(), message: "All triggers must be about the same type of record".into() }); }
    c.trigger_resource = same;
    if let Some(mut p) = problem(c.conditions(&f.conditions).await, None)? { p.field = "conditions".into(); out.push(p); }
    c.writing = true;
    let mut w = Walk { c, out, count: 0, itemless, resource_board: board };
    let mut flow = std::mem::take(&mut f.flow);
    w.steps(&mut flow, 0).await?;
    let (count, mut out) = (w.count, w.out);
    f.flow = flow;
    if count > MAX_STEPS { out.push(Problem { step: None, field: "flow".into(), message: format!("Use at most {MAX_STEPS} steps") }); }
    if let Some(b) = board && let Some(h) = validate::hidden_in(tx, b, &serde_json::to_string(f).unwrap_or_default()).await? { out.push(Problem { step: None, field: "flow".into(), message: format!("You don't have access to column `{h}`") }); }
    Ok(out)
}
/// A refusal becomes something to show; anything else is a real error.
fn problem(r: Result<()>, step: Option<String>) -> Result<Option<Problem>> {
    match r {
        Ok(()) => Ok(None),
        Err(Error::Field { field, message }) => Ok(Some(Problem { step, field: field.trim_start_matches('.').split('.').next().unwrap_or("").into(), message })),
        Err(e) if e.parts().0.is_client_error() => Ok(Some(Problem { step, field: String::new(), message: e.parts().2 })),
        Err(e) => Err(e),
    }
}
struct Walk<'a> { c: Check<'a>, out: Vec<Problem>, count: usize, itemless: bool, resource_board: Option<Uuid> }
impl Walk<'_> {
    fn say(&mut self, id: &str, field: &str, message: impl Into<String>) { self.out.push(Problem { step: Some(id.into()), field: field.into(), message: message.into() }); }
    async fn steps(&mut self, steps: &mut [Value], depth: usize) -> Result<()> {
        for s in steps.iter_mut() { Box::pin(self.one(s, depth)).await?; }
        Ok(())
    }
    /// A branch may not be taken, so what it creates can't be counted on afterwards.
    async fn branch(&mut self, v: Option<&mut Value>, depth: usize) -> Result<()> {
        let Some(l) = v.and_then(Value::as_array_mut) else { return Ok(()) };
        let created = self.c.created;
        self.steps(l, depth + 1).await?;
        self.c.created = created;
        Ok(())
    }
    async fn one(&mut self, s: &mut Value, depth: usize) -> Result<()> {
        self.count += 1;
        if self.count > MAX_STEPS { return Ok(()); }
        if !s.is_object() { self.out.push(Problem { step: None, field: "flow".into(), message: "A step must be an object".into() }); return Ok(()); }
        let id = s["id"].as_str().unwrap_or("").to_string();
        if depth > MAX_NESTING { self.say(&id, "", format!("Nest steps at most {MAX_NESTING} deep")); return Ok(()); }
        let ty = s["type"].as_str().unwrap_or("").to_string();
        let action = catalog::find(&ACTIONS, &ty);
        let Some(spec) = action.or_else(|| catalog::find(&FLOW, &ty)) else { self.say(&id, "type", "Choose what this step does"); return Ok(()) };
        // The plain settings go through the same check as those of a simple automation.
        let mut plain: Map<String, Value> = s.as_object().cloned().unwrap_or_default(); plain.retain(|k, _| !OUTSIDE.contains(&k.as_str()));
        let mut plain = Value::Object(plain);
        let on = s["target"].as_str().unwrap_or("item").to_string();
        let free = action.is_none();
        self.c.writing = !free;
        if action.is_some_and(|a| a.item) {
            match on.as_str() {
                "created" if self.c.created.is_none() => { self.say(&id, "target", "No earlier step creates an item"); return Ok(()); }
                "each" if !matches!(self.c.each, Some(Each::Item(_))) => { self.say(&id, "target", "This only works inside a repeat over items"); return Ok(()); }
                "item" | "parent" if self.itemless => { self.say(&id, "target", if self.c.home.is_none() { "There is no item here: this workflow isn't about a board" } else { "One of the triggers brings no item. Apply this to an item a step creates" }); return Ok(()); }
                _ => {}
            }
        }
        if let Some(p) = problem(self.c.step(spec, &mut plain, "").await, Some(id.clone()))? { self.out.push(p); }
        for (k, v) in plain.as_object().into_iter().flatten() { s[k] = v.clone(); }
        s.as_object_mut().into_iter().for_each(|m| m.retain(|k, v| !v.is_null() || k == "else"));
        self.c.writing = true;
        match ty.as_str() {
            "create_item" => { let b = s["board_id"].as_str().and_then(|s| s.parse().ok()).or(self.c.home); if b.is_none() { self.say(&id, "board_id", "Choose a board"); } self.c.created = b; }
            "create_subitem" | "duplicate_item" => self.c.created = match (on.as_str(), &self.c.each) { ("created", _) => self.c.created, ("each", Some(Each::Item(b))) => *b, _ => self.c.home },
            "wait" => self.wait(s, &id, depth).await?,
            "if" => {
                let each = s["subject"] == "each" || s["subject"].is_null() && self.c.each.is_some();
                if each && self.c.each.is_none() { self.say(&id, "subject", "This isn't inside a repeat"); }
                if list(s, "branches").is_empty() { self.say(&id, "branches", "Add a condition"); }
                if list(s, "branches").len() > 10 { self.say(&id, "branches", "Use at most 10 branches"); }
                for i in 0..list(s, "branches").len().min(10) {
                    let cond = s["branches"][i]["conditions"].clone();
                    if cond.as_object().is_none_or(Map::is_empty) { self.say(&id, &format!("branches.{i}"), "Say when this path is taken"); }
                    let (r, b) = self.about(each); let checked = self.c.conditions_on(&cond, r.as_deref(), b).await;
                    if let Some(mut p) = problem(checked, Some(id.clone()))? { p.field = format!("branches.{i}"); self.out.push(p); }
                    self.branch(s["branches"][i].get_mut("steps"), depth).await?;
                }
                self.branch(s.get_mut("else"), depth).await?;
            }
            "for_each" => self.repeat(s, &id, depth).await?,
            "approval" => {
                if list(s, "approvers").is_empty() && !self.out.iter().any(|p| p.step.as_deref() == Some(&id) && p.field == "approvers") { self.say(&id, "approvers", "Choose who decides"); }
                if s["escalate_to"].is_array() && s["due_amount"].is_null() { self.say(&id, "due_amount", "Say after how long to ask someone else"); }
                self.branch(s.get_mut("approved"), depth).await?; self.branch(s.get_mut("declined"), depth).await?;
            }
            _ => {}
        }
        Ok(())
    }
    fn about(&self, each: bool) -> (Option<String>, Option<Uuid>) { match (&self.c.each, each) { (Some(Each::Record(r)), true) => (Some(r.clone()), None), (Some(Each::Item(b)), true) => (None, *b), _ => (self.c.trigger_resource.clone(), self.resource_board) } }
    async fn wait(&mut self, s: &mut Value, id: &str, depth: usize) -> Result<()> {
        match s["mode"].as_str().unwrap_or("") {
            "time" => if !s["amount"].as_f64().is_some_and(|n| n > 0.0 && n <= 3650.0) { self.say(id, "amount", "Say how long to wait"); } else if s["unit"].is_null() { self.say(id, "unit", "Choose minutes, hours, days or weeks"); },
            "date" => {
                let key = s["field"].as_str().unwrap_or("").to_string();
                let fits = match &self.c.trigger_resource {
                    Some(r) => registry::get(r).and_then(|r| r.field(&key)).is_some_and(|f| matches!(f.kind, registry::Kind::Date | registry::Kind::Datetime)),
                    None => match self.c.home { Some(b) => validate::columns(self.c.tx, b).await?.iter().any(|c| c.key == key && matches!(c.ty.as_str(), "date" | "timeline")), None => false },
                };
                if !fits { self.say(id, "field", "Choose a date to wait for"); }
            }
            "condition" => {
                if s["conditions"].as_object().is_none_or(Map::is_empty) { self.say(id, "conditions", "Say what to wait for"); }
                let cond = s["conditions"].clone(); let (r, b) = self.about(false); let checked = self.c.conditions_on(&cond, r.as_deref(), b).await;
                if let Some(mut p) = problem(checked, Some(id.into()))? { p.field = "conditions".into(); self.out.push(p); }
            }
            "event" => {
                let ty = s["on"]["type"].as_str().unwrap_or("").to_string();
                match catalog::find(&TRIGGERS, &ty).filter(|t| !matches!(t.ty, "every" | "date_arrives" | "record_schedule" | "record_date_arrives" | "webhook_received" | "record_created" | "item_created")) {
                    None => self.say(id, "on", "Choose what to wait for"),
                    Some(t) if (t.scope == "board") == self.itemless => self.say(id, "on", "That can't happen to what started this workflow"),
                    Some(t) => { self.c.writing = false; let mut on = s["on"].clone(); let r = self.c.step(t, &mut on, "").await; self.c.writing = true; s["on"] = on; if let Some(mut p) = problem(r, Some(id.into()))? { p.field = format!("on.{}", p.field); self.out.push(p); } }
                }
            }
            _ => {}
        }
        if s["mode"] != "time" && self.itemless && self.c.trigger_resource.is_none() { self.say(id, "mode", "There is no item or record to watch here"); }
        if s["timeout_amount"].is_number() { if s["timeout_unit"].is_null() { self.say(id, "timeout_unit", "Choose minutes, hours, days or weeks"); } }
        else if !list(s, "timeout").is_empty() { self.say(id, "timeout_amount", "Say when to give up"); }
        self.branch(s.get_mut("timeout"), depth).await
    }
    async fn repeat(&mut self, s: &mut Value, id: &str, depth: usize) -> Result<()> {
        if s["limit"].is_number() && !s["limit"].as_f64().is_some_and(|n| (1.0..=200.0).contains(&n)) { self.say(id, "limit", "Repeat for 1 to 200"); }
        let (over, itemless) = (s["over"].as_str().unwrap_or("").to_string(), self.itemless);
        let each = match over.as_str() {
            "subitems" | "linked" if itemless => { self.say(id, "over", "There is no item here"); None }
            "subitems" => Some(Each::Item(self.c.home)),
            "linked" => {
                let key = s["column"].as_str().unwrap_or("");
                if key.is_empty() { self.say(id, "column", "Choose the column that links the items"); }
                let col = match self.c.home { Some(b) => validate::columns(self.c.tx, b).await?.into_iter().find(|c| c.key == key), None => None };
                Some(Each::Item(col.and_then(|c| c.settings["board_ids"].as_array().filter(|b| b.len() == 1).and_then(|b| b[0].as_str()?.parse().ok()))))
            }
            "items" => { let b = s["board_id"].as_str().and_then(|x| x.parse().ok()).or(self.c.home); if b.is_none() { self.say(id, "board_id", "Choose a board"); } Some(Each::Item(b)) }
            "records" => match s["resource"].as_str().and_then(registry::get) {
                None => { self.say(id, "resource", "Choose a type of record"); None }
                Some(r) => {
                    if !self.c.tx.who.can(r.module, Access::Read) { self.say(id, "resource", "You don't have access to these records"); }
                    if let Some(f) = s["field"].as_str() && !r.field(f).is_some_and(|f| matches!(f.kind, registry::Kind::Ref(to) if Some(to) == self.c.trigger_resource.as_deref())) { self.say(id, "field", "Choose the field that points at the record that started this"); }
                    Some(Each::Record(r.key.into()))
                }
            },
            _ => None,
        };
        let outer = std::mem::replace(&mut self.c.each, each);
        let (r, b) = self.about(true); let cond = s["conditions"].clone(); let checked = self.c.conditions_on(&cond, r.as_deref(), b).await;
        if let Some(mut p) = problem(checked, Some(id.into()))? { p.field = "conditions".into(); self.out.push(p); }
        if list(s, "steps").is_empty() { self.say(id, "steps", "Add a step to repeat"); }
        self.branch(s.get_mut("steps"), depth).await?;
        self.c.each = outer;
        Ok(())
    }
}
/// The first problem as an error, for callers that want all or nothing.
pub fn refuse(problems: &[Problem]) -> Result<()> {
    match problems.first() { None => Ok(()), Some(p) => field(&[p.step.as_deref().unwrap_or(""), &p.field].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join("."), &p.message) }
}
/// Whether whoever stands behind a run may still do this here.
pub async fn still_may(tx: &mut Tx, author: Option<Uuid>, board: Option<Uuid>, text: &str) -> Result<Option<String>> {
    let who = match author { Some(u) => platform::member(tx, u).await?, None => None };
    let Some(who) = who else { return Ok(Some("Whoever published this workflow has left. Publish it again to take it over.".into())) };
    let me = platform::become_who(tx, who).await?;
    let ok = match board { Some(b) => match validate::may_automate(tx, b).await { Ok(()) => Ok(validate::hidden_in(tx, b, text).await?.is_none()), Err(e) if e.parts().0.is_client_error() => Ok(false), Err(e) => Err(e) }, None => Ok(tx.who.manages()) };
    platform::become_who(tx, me).await?;
    Ok((!ok?).then(|| "Whoever published this workflow may no longer do this here. Publish it again to take it over.".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(steps: &Value, done: &[(&str, Value)]) -> String {
        let done = done.iter().map(|(p, d)| (p.to_string(), Done { ok: true, detail: d.clone() })).collect();
        match next(steps.as_array().unwrap(), "", None, &done) { Next::Step { path, .. } => path, Next::Stopped => "stopped".into(), Next::End => "end".into() }
    }
    #[test]
    fn a_run_finds_its_place() {
        let f = json!([{"id": "a", "type": "notify"}, {"id": "b", "type": "if", "branches": [{"steps": [{"id": "c", "type": "stop"}]}, {"steps": [{"id": "d", "type": "notify"}]}], "else": [{"id": "e", "type": "notify"}]},
            {"id": "f", "type": "for_each", "steps": [{"id": "g", "type": "notify"}]}, {"id": "h", "type": "approval", "approved": [{"id": "i", "type": "notify"}], "declined": []}]);
        let n = Value::Null;
        assert_eq!(at(&f, &[]), "a");
        assert_eq!(at(&f, &[("a", n.clone())]), "b");
        assert_eq!(at(&f, &[("a", n.clone()), ("b", json!({"branch": 0}))]), "c");
        assert_eq!(at(&f, &[("a", n.clone()), ("b", json!({"branch": 0})), ("c", n.clone())]), "stopped");
        assert_eq!(at(&f, &[("a", n.clone()), ("b", json!({"branch": "else"}))]), "e");
        let past = [("a", n.clone()), ("b", json!({"branch": null}))];
        assert_eq!(at(&f, &past), "f");
        let looped = [past.as_slice(), &[("f", json!({"ids": ["x", "y"]})), ("f#0/g", n.clone())]].concat();
        assert_eq!(at(&f, &looped), "f#1/g");
        let through = [looped.as_slice(), &[("f#1/g", n.clone()), ("h", json!({"decision": "declined"}))]].concat();
        assert_eq!(at(&f, &through), "end");
    }
    #[test]
    fn says_which_comparison_failed() {
        let f = Filter::parse(&json!({"and": [{"field": "amount", "op": "gt", "value": 500}, {"field": "status", "op": "eq", "value": "sent"}]})).unwrap();
        let row = json!({"amount": 300, "status": "sent"});
        let why = unmet(&f, &|k| row[k].clone(), "2026-01-01".parse().unwrap());
        assert_eq!(why, vec![json!({"field": "amount", "op": "gt", "value": 500, "is": 300})]);
    }
}
