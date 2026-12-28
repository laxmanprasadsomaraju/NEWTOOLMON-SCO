//! What a plan says: phases with numbered steps. The same shape is the draft, every published version, and a file that travels.
//! Everything here is worked out without the database, so it can be read and tested by itself.
use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use uuid::Uuid;

pub const KINDS: &[&str] = &["read", "watch", "do", "confirm", "questions", "upload", "meet", "sign"];
pub const WHO: &[&str] = &["newcomer", "buddy", "manager", "person", "role", "team"];
/// What a step can show. Things of our own are kept by id, so their own access goes on counting; the rest is an address.
pub const OWN: &[&str] = &["doc", "file", "folder", "board", "item", "agreement_template"];
const MOST_STEPS: usize = 300;

fn field<T>(at: impl AsRef<str>, m: impl Into<String>) -> Result<T> { crate::error::field(at.as_ref(), m) }
fn yes() -> bool { true }
fn new_id() -> Uuid { Uuid::new_v4() }
fn is_false(b: &bool) -> bool { !*b }
fn zero(n: &i32) -> bool { *n == 0 }

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)] #[serde(deny_unknown_fields)]
pub struct Content { #[serde(default)] pub phases: Vec<Phase> }
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)] #[serde(deny_unknown_fields)]
pub struct Phase {
    #[serde(default = "new_id")] pub id: Uuid, pub name: String,
    /// First and last day of the phase, counted from the first day at work. Negative is before it.
    #[serde(default)] pub day: i32, #[serde(default, skip_serializing_if = "Option::is_none")] pub until: Option<i32>,
    /// Steps come one after the other instead of in any order.
    #[serde(default, skip_serializing_if = "is_false")] pub ordered: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")] pub intro: String, #[serde(default)] pub steps: Vec<Step>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)] #[serde(deny_unknown_fields)]
pub struct Step {
    /// Stays the same in every version: progress, questions and reports hang on it.
    #[serde(default = "new_id")] pub id: Uuid, #[serde(default = "a_do")] pub kind: String, pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")] pub text: String, #[serde(default, skip_serializing_if = "zero")] pub minutes: i32, #[serde(default = "yes")] pub required: bool,
    #[serde(default)] pub who: Who, #[serde(default, skip_serializing_if = "Option::is_none")] pub due: Option<Due>,
    /// Whose yes it needs before it counts as done: buddy or manager.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub yes: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")] pub materials: Vec<Material>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")] pub questions: Vec<Question>,
    /// Share of right answers that is enough, in percent, and how often somebody may try. A survey has neither.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub pass: Option<i32>, #[serde(default, skip_serializing_if = "Option::is_none")] pub tries: Option<i32>, #[serde(default, skip_serializing_if = "is_false")] pub survey: bool,
    /// The step this was copied from, so that two plans with the same step don't ask for it twice.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub same_as: Option<Uuid>,
}
fn a_do() -> String { "do".into() }
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)] #[serde(deny_unknown_fields)]
pub struct Who { pub kind: String, /** The person, job role or team. */ #[serde(default, skip_serializing_if = "Option::is_none")] pub id: Option<Uuid> }
impl Default for Who { fn default() -> Self { Who { kind: "newcomer".into(), id: None } } }
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)] #[serde(deny_unknown_fields)]
pub struct Due { pub n: i32, /** workdays or days */ #[serde(default = "workdays")] pub unit: String }
fn workdays() -> String { "workdays".into() }
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)] #[serde(deny_unknown_fields)]
pub struct Material {
    #[serde(default = "new_id")] pub id: Uuid, /** One of [`OWN`], or `link` or `video`. */ pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub of: Option<Uuid>, #[serde(default, skip_serializing_if = "Option::is_none")] pub url: Option<String>,
    #[serde(default)] pub title: String, /** Of a document when the plan was published. */ #[serde(default, skip_serializing_if = "Option::is_none")] pub version: Option<i32>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)] #[serde(deny_unknown_fields)]
pub struct Question { #[serde(default = "new_id")] pub id: Uuid, pub text: String, /** one, many, text or scale (1 to 5) */ #[serde(default = "a_one")] pub kind: String, #[serde(default, skip_serializing_if = "Vec::is_empty")] pub options: Vec<Choice>, #[serde(default, skip_serializing_if = "is_false")] pub optional: bool }
fn a_one() -> String { "one".into() }
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)] #[serde(deny_unknown_fields)]
pub struct Choice { #[serde(default = "new_id")] pub id: Uuid, pub text: String, #[serde(default, skip_serializing_if = "is_false")] pub right: bool }

impl Material { fn target(&self) -> Option<String> { self.of.map(|o| o.to_string()).or_else(|| self.url.as_ref().map(|u| u.trim().trim_end_matches('/').to_lowercase())) } }
impl Step {
    /// Two plans that ask for the same thing ask once: the same step, the same document to read, or the same words for the same person.
    fn marks(&self) -> Vec<String> {
        let mut l = vec![format!("id:{}", self.same_as.unwrap_or(self.id)), format!("id:{}", self.id), format!("{}:{}:{}:{:?}", self.kind, self.who.kind, self.title.trim().to_lowercase(), self.who.id)];
        if let (true, [m]) = (matches!(self.kind.as_str(), "read" | "watch" | "confirm" | "sign"), &self.materials[..]) && let Some(t) = m.target() { l.push(format!("{}:{}:{t}", self.kind, self.who.kind)); } l
    }
    /// For whoever answers: the questions without what is right.
    pub fn for_the_person(&self) -> Value { let mut v = json!(self); for q in v["questions"].as_array_mut().into_iter().flatten() { for o in q["options"].as_array_mut().into_iter().flatten() { if let Some(o) = o.as_object_mut() { o.remove("right"); } } } v }
}

impl Content {
    pub fn read(v: &Value) -> Content { serde_json::from_value(v.clone()).unwrap_or_default() }
    pub fn steps(&self) -> impl Iterator<Item = &Step> { self.phases.iter().flat_map(|p| &p.steps) }
    pub fn steps_mut(&mut self) -> impl Iterator<Item = &mut Step> { self.phases.iter_mut().flat_map(|p| &mut p.steps) }
    pub fn find(&self, id: Uuid) -> Option<&Step> { self.steps().find(|s| s.id == id) }
    pub fn count(&self) -> i32 { self.steps().count() as i32 }
    pub fn minutes(&self) -> i32 { self.steps().map(|s| s.minutes).sum() }

    /// Keeps a draft in shape. Unfinished is fine here; [`problems`](Self::problems) says what stands in the way of publishing.
    pub fn check(&mut self) -> Result<()> {
        if self.phases.len() > 30 { return field("content", "Use up to 30 phases"); }
        if self.count() as usize > MOST_STEPS { return field("content", format!("Use up to {MOST_STEPS} steps in one plan")); }
        let mut seen = HashSet::new();
        for (i, p) in self.phases.iter_mut().enumerate() {
            let at = format!("phases.{i}"); short(&mut p.name, 120, &format!("{at}.name"))?; long(&p.intro, &format!("{at}.intro"))?;
            if !seen.insert(p.id) { p.id = Uuid::new_v4(); seen.insert(p.id); }
            if !(-365..=730).contains(&p.day) || p.until.is_some_and(|u| u < p.day || u > 1095) { return field(format!("{at}.day"), "The end of a phase can't be before its start"); }
            for (n, s) in p.steps.iter_mut().enumerate() {
                let at = format!("{at}.steps.{n}"); short(&mut s.title, 200, &format!("{at}.title"))?; long(&s.text, &format!("{at}.text"))?;
                if !seen.insert(s.id) { s.id = Uuid::new_v4(); seen.insert(s.id); }
                one_of(&s.kind, KINDS, &format!("{at}.kind"))?; one_of(&s.who.kind, WHO, &format!("{at}.who"))?; if let Some(y) = &s.yes { one_of(y, &["buddy", "manager"], &format!("{at}.yes"))?; }
                if !(0..=10_000).contains(&s.minutes) { return field(format!("{at}.minutes"), "Use up to 10,000 minutes"); }
                if let Some(d) = &s.due { one_of(&d.unit, &["workdays", "days"], &format!("{at}.due"))?; if !(-250..=730).contains(&d.n) { return field(format!("{at}.due"), "Choose a day between 250 before and 730 after the first day"); } }
                if s.pass.is_some_and(|x| !(1..=100).contains(&x)) { return field(format!("{at}.pass"), "Use 1 to 100 percent"); }
                if s.tries.is_some_and(|x| !(1..=20).contains(&x)) { return field(format!("{at}.tries"), "Use 1 to 20 tries"); }
                if s.materials.len() > 20 || s.questions.len() > 50 { return field(at, "Use up to 20 materials and 50 questions in one step"); }
                for (k, m) in s.materials.iter_mut().enumerate() {
                    let at = format!("{at}.materials.{k}"); short(&mut m.title, 300, &format!("{at}.title"))?;
                    if OWN.contains(&m.kind.as_str()) { m.url = None; if m.of.is_none() { return field(at, "Choose what to show"); } }
                    else if matches!(m.kind.as_str(), "link" | "video") { m.of = None; let u = m.url.as_deref().unwrap_or("").trim().to_string(); if !web(&u) { return field(format!("{at}.url"), "Use an address that starts with https://"); } m.url = Some(u); }
                    else { return field(format!("{at}.kind"), format!("`{}` can't be shown in a step", m.kind)); }
                }
                for (k, q) in s.questions.iter_mut().enumerate() {
                    let at = format!("{at}.questions.{k}"); short(&mut q.text, 1000, &format!("{at}.text"))?; one_of(&q.kind, &["one", "many", "text", "scale"], &format!("{at}.kind"))?; if q.options.len() > 20 { return field(at, "Use up to 20 answers to choose from"); }
                    if !matches!(q.kind.as_str(), "one" | "many") { q.options.clear(); } for (o, c) in q.options.iter_mut().enumerate() { short(&mut c.text, 500, &format!("{at}.options.{o}.text"))?; }
                }
            }
        }
        Ok(())
    }
    /// What has to be put right before people can follow it, and what is only worth a look.
    pub fn problems(&self) -> Vec<Value> {
        let mut l = vec![]; let mut say = |stops: bool, step: Option<Uuid>, phase: Option<Uuid>, text: String| l.push(json!({"stops": stops, "step": step, "phase": phase, "text": text}));
        if self.count() == 0 { say(true, None, None, "Add at least one step".into()); }
        for p in &self.phases {
            if p.name.trim().is_empty() { say(true, None, Some(p.id), "A phase has no name".into()); }
            for s in &p.steps {
                let t = if s.title.trim().is_empty() { "A step".to_string() } else { format!("“{}”", s.title) }; let mut stop = |x: &str| say(true, Some(s.id), Some(p.id), format!("{t} {x}"));
                if s.title.trim().is_empty() { stop("has no title"); }
                if matches!(s.who.kind.as_str(), "person" | "role" | "team") && s.who.id.is_none() { stop("doesn't say who does it"); }
                if matches!(s.kind.as_str(), "read" | "watch" | "confirm") && s.materials.is_empty() && s.text.trim().is_empty() { stop(if s.kind == "watch" { "has no video yet" } else { "has nothing to read yet" }); }
                if s.kind == "watch" && !s.materials.is_empty() && !s.materials.iter().any(|m| matches!(m.kind.as_str(), "video" | "file" | "link")) { stop("has no video yet"); }
                if s.kind == "sign" && !s.materials.iter().any(|m| m.kind == "agreement_template") { stop("needs an agreement template"); }
                if s.kind == "questions" {
                    if s.questions.is_empty() { stop("has no questions yet"); }
                    if s.yes.as_deref() == Some("buddy") { stop("can't be checked by the buddy: answers are only for the person and their manager"); }
                    for q in &s.questions { if q.text.trim().is_empty() { stop("has a question without words"); }
                    if matches!(q.kind.as_str(), "one" | "many") { if q.options.len() < 2 || q.options.iter().any(|o| o.text.trim().is_empty()) { stop("has a question that needs at least two answers to choose from"); } else if !s.survey && q.options.iter().any(|o| o.right) && q.kind == "one" && q.options.iter().filter(|o| o.right).count() > 1 { stop("has a question with more than one right answer where only one can be chosen"); } } }
                }
                if matches!(s.kind.as_str(), "questions" | "upload" | "confirm") && s.who.kind != "newcomer" && s.kind != "upload" { stop("asks for something only the new person can give"); }
                if s.required && s.yes.is_none() && s.kind == "do" && s.minutes > 480 { say(false, Some(s.id), Some(p.id), format!("{t} takes more than a day. Smaller steps are easier to finish.")); }
            }
        }
        let long: i32 = self.phases.iter().filter(|p| p.day <= 0 && p.until.is_some_and(|u| (0..=1).contains(&u))).flat_map(|p| &p.steps).filter(|s| s.who.kind == "newcomer").map(|s| s.minutes).sum();
        if long > 360 { say(false, None, None, format!("The first day has {} hours of steps. People remember more when it is spread out.", long / 60)); } l
    }
}
fn short(s: &mut String, max: usize, at: &str) -> Result<()> { *s = s.chars().filter(|c| !c.is_control()).collect::<String>().trim().to_string(); if s.chars().count() > max { return field(at, format!("Use up to {max} characters")); } Ok(()) }
fn long(s: &str, at: &str) -> Result<()> { if s.chars().count() > 10_000 { return field(at, "Use up to 10,000 characters"); } Ok(()) }
fn one_of(v: &str, of: &[&str], at: &str) -> Result<()> { if of.contains(&v) { Ok(()) } else { field(at, format!("Use one of {}", of.join(", "))) } }
pub fn web(u: &str) -> bool { u.len() <= 2000 && url::Url::parse(u).is_ok_and(|x| matches!(x.scheme(), "https" | "http") && x.has_host()) && !u.chars().any(|c| c.is_whitespace() || c.is_control()) }

// ───────────── two versions side by side ─────────────
/// What differs, step by step, in words an editor would use.
pub fn compare(old: &Content, new: &Content) -> Value {
    let place = |c: &Content| -> HashMap<Uuid, (String, usize)> { c.phases.iter().flat_map(|p| p.steps.iter().enumerate().map(move |(i, s)| (s.id, (p.name.clone(), i)))).collect() }; let (a, b) = (place(old), place(new)); let mut out = vec![];
    for s in new.steps() {
        let at = &b[&s.id].0;
        match old.find(s.id) {
            None => out.push(json!({"what": "added", "step": s.id, "title": s.title, "phase": at})),
            Some(o) => { let mut l = differs(o, s); if a[&s.id].0 != *at { l.push(json!({"field": "phase", "from": a[&s.id].0, "to": at})); }
            if !l.is_empty() { out.push(json!({"what": "changed", "step": s.id, "title": s.title, "phase": at, "changes": l})); } }
        }
    }
    for s in old.steps().filter(|s| !b.contains_key(&s.id)) { out.push(json!({"what": "dropped", "step": s.id, "title": s.title, "phase": a[&s.id].0})); }
    // Order is one statement, not one for every step that slid down.
    let both = |c: &Content, o: &HashMap<Uuid, (String, usize)>| c.steps().map(|s| s.id).filter(|i| o.contains_key(i)).collect::<Vec<_>>(); let moved = both(old, &b) != both(new, &a);
    let phases: Vec<Value> = { let (x, y): (BTreeMap<Uuid, &Phase>, BTreeMap<Uuid, &Phase>) = (old.phases.iter().map(|p| (p.id, p)).collect(), new.phases.iter().map(|p| (p.id, p)).collect());
        y.iter().filter_map(|(k, p)| match x.get(k) { None => Some(json!({"what": "added", "name": p.name})), Some(o) if (&o.name, o.day, o.until, o.ordered, &o.intro) != (&p.name, p.day, p.until, p.ordered, &p.intro) => Some(json!({"what": "changed", "name": p.name, "was": o.name})), _ => None }).chain(x.iter().filter(|(k, _)| !y.contains_key(*k)).map(|(_, p)| json!({"what": "dropped", "name": p.name}))).collect() };
    let n = |w: &str| out.iter().filter(|x| x["what"] == w).count(); let (add, chg, drop) = (n("added"), n("changed"), n("dropped"));
    json!({"steps": out, "phases": phases, "moved": moved, "added": add, "changed": chg, "dropped": drop, "same": out.is_empty() && phases.is_empty() && !moved})
}
fn differs(a: &Step, b: &Step) -> Vec<Value> {
    let (x, y) = (json!(a), json!(b)); let mut l = vec![];
    for (k, f) in [("title", "title"), ("kind", "kind"), ("text", "explanation"), ("minutes", "minutes"), ("required", "required"), ("who", "who"), ("due", "when"), ("yes", "yes"), ("materials", "materials"), ("questions", "questions"), ("pass", "pass"), ("tries", "tries"), ("survey", "survey")] {
        // The version of a document moves by itself with every publication; that isn't an edit.
        let clean = |v: &Value| { let mut v = v[k].clone(); if k == "materials" { for m in v.as_array_mut().into_iter().flatten() { if let Some(m) = m.as_object_mut() { m.remove("version"); m.remove("id"); } } } v };
        let (p, q) = (clean(&x), clean(&y)); if p != q { l.push(if matches!(k, "materials" | "questions" | "text") { json!({"field": f}) } else { json!({"field": f, "from": p, "to": q}) }); }
    } l
}
pub fn same_step(a: &Step, b: &Step) -> bool { differs(a, b).is_empty() }

// ───────────── several plans as one list ─────────────
#[derive(Debug, Clone)] pub struct Placed { pub plan: Uuid, pub phase: String, pub day: i32, pub until: Option<i32>, pub ordered: bool, pub phase_no: i32, pub no: i32, pub step: Step }
/// Puts plans together: phases of the same name become one, steps that are in two plans stay once. Gives back the titles left out, too.
pub fn merge(plans: &[(Uuid, Content)]) -> (Vec<Placed>, Vec<String>) {
    struct Ph<'a> { name: &'a str, day: i32, until: Option<i32>, ordered: bool, steps: Vec<(Uuid, Step)> }
    let mut phases: Vec<Ph> = vec![]; let mut seen: HashMap<String, (usize, usize)> = HashMap::new(); let mut doubles = vec![];
    for (plan, c) in plans { for p in &c.phases {
        let at = match phases.iter().position(|x| x.name.trim().to_lowercase() == p.name.trim().to_lowercase()) { Some(i) => { phases[i].ordered |= p.ordered; phases[i].until = phases[i].until.max(p.until); i } None => { phases.push(Ph { name: &p.name, day: p.day, until: p.until, ordered: p.ordered, steps: vec![] }); phases.len() - 1 } };
        for s in &p.steps {
            let marks = s.marks(); if let Some((i, k)) = marks.iter().find_map(|m| seen.get(m)).copied() { phases[i].steps[k].1.required |= s.required; doubles.push(s.title.clone()); continue; }
            for m in marks { seen.insert(m, (at, phases[at].steps.len())); } phases[at].steps.push((*plan, s.clone()));
        }
    } }
    let mut order: Vec<usize> = (0..phases.len()).collect(); order.sort_by_key(|i| (phases[*i].day, phases[*i].until.unwrap_or(i32::MAX), *i));
    let mut out = vec![]; for (pn, i) in order.into_iter().enumerate() { let p = &phases[i]; for (n, (plan, s)) in p.steps.iter().enumerate() { out.push(Placed { plan: *plan, phase: p.name.to_string(), day: p.day, until: p.until, ordered: p.ordered, phase_no: pn as i32, no: n as i32, step: s.clone() }); } }
    (out, doubles)
}

// ───────────── small edits, for agents and for changing many at once ─────────────
#[derive(Debug, Clone, Deserialize)] #[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    AddPhase { name: String, #[serde(default)] day: Option<i32>, #[serde(default)] until: Option<i32>, #[serde(default)] at: Option<usize> },
    ChangePhase { id: Uuid, set: Value }, MovePhase { id: Uuid, to: usize }, RemovePhase { id: Uuid }, CopyPhase { id: Uuid },
    /** `at` counts from 1; without it the step goes last. */ AddStep { phase: Uuid, step: Value, #[serde(default)] at: Option<usize> },
    ChangeStep { id: Uuid, set: Value }, ChangeSteps { ids: Vec<Uuid>, set: Value }, MoveStep { id: Uuid, #[serde(default)] phase: Option<Uuid>, to: usize }, RemoveStep { id: Uuid }, CopyStep { id: Uuid },
}
fn gone<T>(what: &str) -> Result<T> { Err(Error::Conflict(format!("That {what} isn't in the plan any more. Look at it again."))) }
fn put<T: Serialize + serde::de::DeserializeOwned>(old: &T, set: &Value, at: &str) -> Result<T> {
    let mut v = json!(old); let Some(m) = set.as_object() else { return field(at, "Send the fields to change") }; if m.contains_key("id") { return field(at, "The id of a step or phase never changes"); }
    for (k, x) in m { v[k] = x.clone(); } from(v, at)
}
fn from<T: serde::de::DeserializeOwned>(v: Value, at: &str) -> Result<T> { serde_json::from_value(v).map_err(|e| Error::Field { field: at.into(), message: format!("That isn't understood: {e}") }) }
fn copied(s: &Step) -> Step { Step { id: Uuid::new_v4(), same_as: None, title: format!("{} (copy)", s.title), ..s.clone() } }
impl Content {
    fn at(&self, id: Uuid) -> Option<(usize, usize)> { self.phases.iter().enumerate().find_map(|(p, x)| x.steps.iter().position(|s| s.id == id).map(|s| (p, s))) }
    fn phase(&self, id: Uuid) -> Result<usize> { match self.phases.iter().position(|p| p.id == id) { Some(i) => Ok(i), None => gone("phase") } }
    pub fn edit(&mut self, e: Edit) -> Result<()> {
        let spot = |n: usize, len: usize| n.saturating_sub(1).min(len);
        match e {
            Edit::AddPhase { name, day, until, at } => { let day = day.unwrap_or_else(|| self.phases.last().map_or(0, |p| p.until.map_or(p.day, |u| u + 1))); let i = at.map_or(self.phases.len(), |a| spot(a, self.phases.len())); self.phases.insert(i, Phase { id: Uuid::new_v4(), name, day, until, ordered: false, intro: String::new(), steps: vec![] }); }
            Edit::ChangePhase { id, set } => { let i = self.phase(id)?; if set.get("steps").is_some() { return field("set", "Change steps one by one"); } self.phases[i] = put(&self.phases[i], &set, "set")?; }
            Edit::MovePhase { id, to } => { let i = self.phase(id)?; let p = self.phases.remove(i); let n = spot(to, self.phases.len()); self.phases.insert(n, p); }
            Edit::RemovePhase { id } => { let i = self.phase(id)?; self.phases.remove(i); }
            Edit::CopyPhase { id } => { let i = self.phase(id)?; let p = &self.phases[i]; let c = Phase { id: Uuid::new_v4(), name: format!("{} (copy)", p.name), steps: p.steps.iter().map(|s| Step { title: s.title.clone(), ..copied(s) }).collect(), ..p.clone() }; self.phases.insert(i + 1, c); }
            Edit::AddStep { phase, step, at } => { let i = self.phase(phase)?; let s: Step = from(step, "step")?; let l = &mut self.phases[i].steps; let n = at.map_or(l.len(), |a| spot(a, l.len())); l.insert(n, s); }
            Edit::ChangeStep { id, set } => { let Some((p, s)) = self.at(id) else { return gone("step") }; self.phases[p].steps[s] = put(&self.phases[p].steps[s], &set, "set")?; }
            Edit::ChangeSteps { ids, set } => for id in ids { let Some((p, s)) = self.at(id) else { return gone("step") }; self.phases[p].steps[s] = put(&self.phases[p].steps[s], &set, "set")?; },
            Edit::MoveStep { id, phase, to } => { let Some((p, s)) = self.at(id) else { return gone("step") }; let q = match phase { Some(x) => self.phase(x)?, None => p }; let x = self.phases[p].steps.remove(s); let n = spot(to, self.phases[q].steps.len()); self.phases[q].steps.insert(n, x); }
            Edit::RemoveStep { id } => { let Some((p, s)) = self.at(id) else { return gone("step") }; self.phases[p].steps.remove(s); }
            Edit::CopyStep { id } => { let Some((p, s)) = self.at(id) else { return gone("step") }; let c = copied(&self.phases[p].steps[s]); self.phases[p].steps.insert(s + 1, c); }
        } Ok(())
    }
    /// New ids for a copy of the whole plan. Each step remembers where it came from.
    pub fn renewed(mut self) -> Content { for p in &mut self.phases { p.id = Uuid::new_v4(); for s in &mut p.steps { s.same_as = Some(s.same_as.unwrap_or(s.id)); s.id = Uuid::new_v4(); } } self }
}

// ───────────── steps from a table ─────────────
/// Steps with the phase they belong to, and the columns nobody understood.
type Read = (Vec<(String, Step)>, Vec<String>);
/// One step for each row. Headings are found by their words, in any order; whatever isn't understood is said, not guessed.
pub fn from_rows(rows: &[serde_json::Map<String, Value>]) -> Result<Read> {
    const COLS: &[(&str, &[&str])] = &[("title", &["step", "task", "title", "name", "what", "to do", "todo", "item", "activity"]), ("phase", &["phase", "stage", "when phase", "section", "week", "part"]), ("text", &["description", "explanation", "details", "text", "how"]), ("url", &["link", "url", "address", "document", "video", "material"]),
        ("who", &["who", "owner", "responsible", "by", "done by"]), ("day", &["day", "due", "days", "after days", "due day"]), ("minutes", &["minutes", "time", "duration", "min"]), ("required", &["required", "must", "mandatory"]), ("kind", &["kind", "type"])];
    let Some(first) = rows.first() else { return field("rows", "There are no rows") }; let mut heads: Vec<&String> = first.keys().collect(); for r in rows { for k in r.keys() { if !heads.contains(&k) { heads.push(k); } } }
    let find = |k: &str| COLS.iter().find(|c| c.0 == k).and_then(|c| c.1.iter().find_map(|w| heads.iter().find(|h| h.trim().to_lowercase() == **w))).copied();
    let cols: HashMap<&str, &String> = COLS.iter().filter_map(|c| find(c.0).map(|h| (c.0, h))).collect(); if !cols.contains_key("title") { return field("rows", "One column has to be called “Step” or “Task”"); }
    let (mut out, mut unsure) = (vec![], vec![]);
    for (n, r) in rows.iter().enumerate() {
        let s = |k: &str| cols.get(k).and_then(|h| r.get(*h)).map(|v| match v { Value::String(s) => s.trim().to_string(), Value::Null => String::new(), v => v.to_string() }).filter(|s| !s.is_empty()); let Some(title) = s("title") else { continue }; let line = n + 1;
        let mut x = Step { id: Uuid::new_v4(), kind: "do".into(), title, text: s("text").unwrap_or_default(), minutes: 0, required: true, who: Who::default(), due: None, yes: None, materials: vec![], questions: vec![], pass: None, tries: None, survey: false, same_as: None };
        if let Some(u) = s("url") { if web(&u) { let video = is_video(&u); x.kind = if video { "watch" } else { "read" }.into(); x.materials.push(Material { id: Uuid::new_v4(), kind: if video { "video" } else { "link" }.into(), of: None, url: Some(u), title: String::new(), version: None }); } else { unsure.push(format!("Row {line}: “{u}” isn't an address")); } }
        if let Some(k) = s("kind").map(|k| k.to_lowercase()) { match k.as_str() { "read" | "watch" | "do" | "confirm" | "upload" | "meet" => x.kind = k, _ => unsure.push(format!("Row {line}: the kind “{k}” isn't known, so it is something to do")) } }
        if let Some(w) = s("who").map(|w| w.to_lowercase()) { match w.as_str() { "buddy" | "mentor" => x.who.kind = "buddy".into(), "manager" | "lead" | "boss" => x.who.kind = "manager".into(), "newcomer" | "new person" | "new hire" | "employee" | "me" => {} _ => unsure.push(format!("Row {line}: choose who “{w}” is")) } }
        if let Some(d) = s("day") { match d.trim_start_matches(['d', 'D']).trim_start_matches("ay").trim().parse::<f64>() { Ok(d) if d.abs() < 731.0 => x.due = Some(Due { n: d as i32, unit: "days".into() }), _ => unsure.push(format!("Row {line}: “{d}” isn't a number of days")) } }
        if let Some(m) = s("minutes") { match m.split_whitespace().next().unwrap_or("").parse::<f64>() { Ok(v) if (0.0..=10_000.0).contains(&v) => x.minutes = if m.contains('h') { (v * 60.0) as i32 } else { v as i32 }, _ => unsure.push(format!("Row {line}: “{m}” isn't a number of minutes")) } }
        if let Some(m) = s("required") { x.required = !matches!(m.to_lowercase().as_str(), "no" | "false" | "0" | "optional" | "n"); }
        out.push((s("phase").unwrap_or_default(), x)); if out.len() > MOST_STEPS { return field("rows", format!("Use up to {MOST_STEPS} rows")); }
    }
    if out.is_empty() { return field("rows", "No row has a name for its step"); } Ok((out, unsure))
}
/// Rows pasted from a spreadsheet (tabs) or a text file (commas or semicolons, quotes allowed).
pub fn rows_of(text: &str) -> Vec<serde_json::Map<String, Value>> {
    let first = text.lines().next().unwrap_or(""); let sep = ['\t', ';', ','].into_iter().find(|c| first.contains(*c)).unwrap_or(','); let (mut rows, mut row, mut cell, mut quoted) = (vec![], vec![], String::new(), false); let mut it = text.chars().peekable();
    while let Some(c) = it.next() { match c { '"' if quoted && it.peek() == Some(&'"') => { cell.push('"'); it.next(); } '"' if quoted || cell.is_empty() => quoted = !quoted, c if c == sep && !quoted => row.push(std::mem::take(&mut cell)), '\r' if !quoted => {} '\n' if !quoted => { row.push(std::mem::take(&mut cell)); rows.push(std::mem::take(&mut row)); } c => cell.push(c) } }
    if !cell.is_empty() || !row.is_empty() { row.push(cell); rows.push(row); } let mut rows = rows.into_iter(); let Some(head) = rows.next() else { return vec![] };
    rows.map(|r| head.iter().cloned().zip(r.into_iter().map(Value::String)).filter(|(h, _)| !h.trim().is_empty()).collect()).collect()
}
/// The same places `lib/embeds.ts` shows inside a page.
pub fn is_video(u: &str) -> bool { url::Url::parse(u).ok().and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_string())).is_some_and(|h| ["youtube.com", "youtu.be", "vimeo.com", "loom.com"].iter().any(|v| h == *v || h.ends_with(&format!(".{v}")))) || [".mp4", ".webm", ".mov"].iter().any(|e| u.to_lowercase().split(['?', '#']).next().unwrap_or("").ends_with(e)) }

#[cfg(test)]
mod tests {
    use super::*;
    fn c(v: Value) -> Content { serde_json::from_value(v).unwrap() }
    #[test]
    fn two_plans_become_one_list() {
        let doc = Uuid::new_v4(); let all = c(json!({"phases": [{"name": "First day", "steps": [{"title": "Read the handbook", "kind": "read", "materials": [{"kind": "doc", "of": doc}]}, {"title": "Say hello"}]}, {"name": "First month", "day": 7, "steps": [{"title": "Lunch"}]}]}));
        let pm = c(json!({"phases": [{"name": "Before", "day": -5, "steps": [{"title": "Order a laptop", "who": {"kind": "manager"}}]}, {"name": "first day ", "ordered": true, "steps": [{"title": "Handbook", "kind": "read", "required": true, "materials": [{"kind": "doc", "of": doc}]}, {"title": "say hello"}, {"title": "Open the planner"}]}]}));
        let (l, doubles) = merge(&[(Uuid::nil(), all), (Uuid::nil(), pm)]); let t: Vec<(&str, &str, i32)> = l.iter().map(|p| (p.phase.as_str(), p.step.title.as_str(), p.no)).collect();
        assert_eq!(t, [("Before", "Order a laptop", 0), ("First day", "Read the handbook", 0), ("First day", "Say hello", 1), ("First day", "Open the planner", 2), ("First month", "Lunch", 0)]); assert_eq!(doubles, ["Handbook", "say hello"]); assert!(l[1].ordered);
    }
    #[test]
    fn edits_and_what_they_changed() {
        let old = c(json!({"phases": [{"name": "Week", "steps": [{"title": "A"}, {"title": "B"}, {"title": "C"}]}]})); let mut new = old.clone(); let id = |c: &Content, n: usize| c.phases[0].steps[n].id;
        new.edit(Edit::MoveStep { id: id(&old, 2), phase: None, to: 1 }).unwrap(); assert_eq!(new.steps().map(|s| s.title.as_str()).collect::<Vec<_>>(), ["C", "A", "B"]); let d = compare(&old, &new); assert_eq!((&d["moved"], &d["steps"]), (&json!(true), &json!([])));
        new.edit(Edit::RemoveStep { id: id(&old, 0) }).unwrap(); new.edit(Edit::ChangeStep { id: id(&old, 1), set: json!({"minutes": 20}) }).unwrap(); new.edit(Edit::AddStep { phase: new.phases[0].id, step: json!({"title": "D"}), at: Some(1) }).unwrap(); let d = compare(&old, &new); assert_eq!((&d["added"], &d["changed"], &d["dropped"]), (&json!(1), &json!(1), &json!(1)), "{d}");
        assert!(new.edit(Edit::RemoveStep { id: Uuid::new_v4() }).is_err()); assert!(new.edit(Edit::ChangeStep { id: id(&old, 1), set: json!({"nonsense": 1}) }).is_err());
    }
    #[test]
    fn a_table_becomes_steps() {
        let t = "Task\tPhase\tOwner\tDay\tTime\tLink\nMeet the team\tFirst day\tbuddy\t1\t30 min\t\n\"Watch, then ask\"\tFirst week\t\tday 3\t1 h\thttps://youtu.be/abc\nBroken\t\tZed\tsoon\t\tnot a link"; let (l, unsure) = from_rows(&rows_of(t)).unwrap();
        assert_eq!((l.len(), l[0].1.who.kind.as_str(), l[0].1.minutes, l[1].1.kind.as_str(), l[1].1.minutes, l[1].1.title.as_str()), (3, "buddy", 30, "watch", 60, "Watch, then ask")); assert_eq!(l[1].1.due.as_ref().unwrap().n, 3); assert_eq!(unsure.len(), 3, "{unsure:?}"); assert!(from_rows(&rows_of("a,b\n1,2")).is_err());
    }
    #[test]
    fn only_real_addresses() { for u in ["javascript:alert(1)", "data:text/html,x", "file:///etc", "", "https://", "notes"] { assert!(!web(u), "{u}"); } assert!(web("https://example.com/a?b=c")); assert!(is_video("https://www.youtube.com/watch?v=1") && !is_video("https://notyoutube.com/x")); }
}
