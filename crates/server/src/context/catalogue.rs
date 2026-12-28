//! What there is and what it means, worked out from the data model, the boards, what people wrote and what uses what.
//! Everything is read with the caller's rights, so nobody learns of a table, field or name they couldn't open.
use super::{notes::{self, Note}, uses::{self, Flow, Use}, words};
use crate::{ctx::Tx, crud, error::{Result, not_found}, insight::{fields::{VISIBLE, humanise}, formulas::kept, ontology::{readable, singular}}};
use chrono::{DateTime, Utc};
use keystead_core::{caps::{Access, Module}, columns::{self, ColumnType}, registry::{self, Kind, REGISTRY}};
use serde::Serialize;
use serde_json::{Value, json};
use std::{collections::HashMap, sync::LazyLock};
use uuid::Uuid;

/// Tables that describe other tables. What they hold is in the catalogue itself.
pub const HIDDEN: &[&str] = &["object_types", "link_types", "links", "metrics", "custom_fields", "favorites", "widgets"];

fn no(b: &bool) -> bool { !*b }
pub type List = Vec<String>;
#[derive(Clone, Debug, Default, Serialize)]
pub struct Table {
    /// `companies`, `board:<id>` or `type:<key>`.
    #[serde(rename = "ref")] pub at: String,
    /// `business`, `board`, `type` or `outside`: kept in another system and only described here.
    pub kind: &'static str, pub name: String,
    /// What one row is.
    pub row: String,
    #[serde(skip_serializing_if = "Option::is_none")] pub about: Option<String>,
    /// Who the description is from: `built-in`, `people`, `import`.
    #[serde(skip_serializing_if = "Option::is_none")] pub about_from: Option<&'static str>,
    #[serde(skip_serializing_if = "List::is_empty")] pub also: List,
    /// What to pass as `source` when asking for figures. Empty when it can't be asked about directly.
    #[serde(skip_serializing_if = "Option::is_none")] pub source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub place: Option<String>, /** `system:<key>` of an outside table, and what to say about its figures. */ #[serde(skip_serializing_if = "Option::is_none")] pub system: Option<String>, #[serde(skip_serializing_if = "Option::is_none")] pub notice: Option<&'static str>, /** Who made an outside table: people, import or agent. */ #[serde(skip_serializing_if = "Option::is_none")] pub origin: Option<&'static str>,
    pub url: String, #[serde(skip_serializing_if = "Option::is_none")] pub rows: Option<i64>, #[serde(skip_serializing_if = "Option::is_none")] pub changed_at: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")] pub owner: Option<Value>, #[serde(skip_serializing_if = "Option::is_none")] pub certified: Option<Value>,
    /// 0 to 100: how much depends on it, with the reasons.
    pub weight: i64, #[serde(skip_serializing_if = "List::is_empty")] pub why: List,
    #[serde(skip_serializing_if = "List::is_empty")] pub boards: List,
    #[serde(skip_serializing_if = "Vec::is_empty")] pub fields: Vec<Field>,
    #[serde(skip_serializing_if = "no")] pub can_edit: bool,
    #[serde(skip)] pub board: Option<Uuid>, #[serde(skip)] pub id: Option<Uuid>, #[serde(skip)] pub given: List,
}
#[derive(Clone, Debug, Default, Serialize)]
pub struct Field {
    #[serde(rename = "ref")] pub at: String, pub key: String, pub name: String,
    /// In plain words: `Amount of money`, `Choice`, `Link to Companies`.
    #[serde(rename = "type")] pub ty: String,
    #[serde(skip_serializing_if = "Option::is_none")] pub meaning: Option<String>, #[serde(skip_serializing_if = "Option::is_none")] pub meaning_from: Option<&'static str>,
    #[serde(skip_serializing_if = "List::is_empty")] pub also: List,
    #[serde(skip_serializing_if = "Vec::is_empty")] pub choices: Vec<Choice>, #[serde(skip_serializing_if = "Option::is_none")] pub unit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub links_to: Option<String>,
    /// How it is worked out, when nobody types it in.
    #[serde(skip_serializing_if = "Option::is_none")] pub worked_out: Option<String>, #[serde(skip_serializing_if = "List::is_empty")] pub from: List,
    #[serde(skip_serializing_if = "no")] pub required: bool, #[serde(skip_serializing_if = "no")] pub unique: bool, #[serde(skip_serializing_if = "no")] pub readonly: bool,
    /// The type of an outside field, as `POST /context/outside` takes it.
    #[serde(rename = "kind", skip_serializing_if = "Option::is_none")] pub stored: Option<&'static str>,
    /// Says something about a person. Its values never appear in the catalogue.
    #[serde(skip_serializing_if = "no")] pub personal: bool,
    /// Can be used in questions: grouped by, filtered on or added up.
    #[serde(skip_serializing_if = "no")] pub askable: bool,
    #[serde(skip_serializing_if = "Option::is_none")] pub owner: Option<Value>, #[serde(skip_serializing_if = "Option::is_none")] pub certified: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")] pub filled: Option<f64>, #[serde(skip_serializing_if = "Option::is_none")] pub lowest: Option<Value>, #[serde(skip_serializing_if = "Option::is_none")] pub highest: Option<Value>,
    #[serde(skip_serializing_if = "List::is_empty")] pub used_by: List,
    /// `{key, formula, kind}` of a formula kept for this table, as it is written.
    #[serde(skip_serializing_if = "Option::is_none")] pub formula: Option<Value>,
    /// Whether a kept formula is worked out for each `record`, or only for `totals`.
    #[serde(skip_serializing_if = "Option::is_none")] pub level: Option<&'static str>, #[serde(skip_serializing_if = "Option::is_none")] pub made_by: Option<String>,
    #[serde(skip)] pub raw: String, #[serde(skip)] pub id: Option<Uuid>, #[serde(skip)] pub custom: bool, #[serde(skip)] pub sub: bool,
}
impl Field {
    /// What someone agrees to: the words, and for a kept formula also how it is worked out.
    pub fn agreed(&self) -> Option<String> { let m = self.meaning.clone()?; Some(match &self.formula { Some(k) => format!("{m}\n{}", k["formula"].as_str().unwrap_or_default()), None => m }) }
    pub fn node(&self) -> &'static str { if self.formula.is_some() { "formula" } else { "field" } }
}
#[derive(Clone, Debug, Default, Serialize)] pub struct Choice { pub value: String, pub label: String, #[serde(skip_serializing_if = "Option::is_none")] pub rows: Option<i64>, #[serde(skip_serializing_if = "no")] pub done: bool }
/// Fields whose values are the same on both sides of a link.
#[derive(Clone, Debug, Default, Serialize, serde::Deserialize)] pub struct Pair { pub from: String, pub to: String }
/// A system outside this one, described only.
#[derive(Clone, Debug, Default, Serialize)]
pub struct System {
    #[serde(rename = "ref")] pub at: String, pub key: String, pub name: String, pub kind: String, #[serde(skip_serializing_if = "Option::is_none")] pub link: Option<String>, #[serde(skip_serializing_if = "Option::is_none")] pub about: Option<String>, #[serde(skip_serializing_if = "Option::is_none")] pub about_from: Option<&'static str>, #[serde(skip_serializing_if = "List::is_empty")] pub also: List,
    #[serde(skip_serializing_if = "Option::is_none")] pub owner: Option<Value>, #[serde(skip_serializing_if = "Option::is_none")] pub certified: Option<Value>, /** Only for people who may change the data model. */ pub restricted: bool, pub tables: usize, pub origin: &'static str, #[serde(skip)] pub id: Uuid,
}
#[derive(Clone, Debug, Default, Serialize)] pub struct Link { #[serde(skip_serializing_if = "Option::is_none")] pub id: Option<Uuid>, /** A row on one side is the same thing as a row on the other. */ #[serde(skip_serializing_if = "no")] pub same: bool, #[serde(skip_serializing_if = "Vec::is_empty")] pub on: Vec<Pair>, pub from: String, pub to: String, pub name: String, #[serde(skip_serializing_if = "Option::is_none")] pub field: Option<String>, /** `many_one`, `many_many`, … */ pub cardinality: String, #[serde(skip_serializing_if = "Option::is_none")] pub about: Option<String> }
#[derive(Clone, Debug, Serialize)]
pub struct Metric {
    #[serde(rename = "ref")] pub at: String, pub key: String, pub name: String, #[serde(skip_serializing_if = "Option::is_none")] pub about: Option<String>, #[serde(skip_serializing_if = "Option::is_none")] pub about_from: Option<&'static str>, #[serde(skip_serializing_if = "List::is_empty")] pub also: List,
    /// The exact definition in words.
    pub definition: String, pub source: String, pub measure: Value, pub filter: Value, pub dimensions: List, pub format: String,
    #[serde(skip_serializing_if = "Option::is_none")] pub owner: Option<Value>, #[serde(skip_serializing_if = "Option::is_none")] pub certified: Option<Value>,
    pub weight: i64, #[serde(skip_serializing_if = "List::is_empty")] pub used_by: List,
    /// Why it can't be worked out any more.
    #[serde(skip_serializing_if = "Option::is_none")] pub broken: Option<String>, #[serde(skip)] pub id: Uuid,
}
#[derive(Clone, Debug, Serialize)]
pub struct Basics { pub name: String, pub currency: String, pub timezone: String, pub week_starts: &'static str, pub working_days: List, pub hours_per_day: f64, pub today: String, #[serde(skip)] pub first_day: i32 }

pub struct Catalogue { pub systems: Vec<System>, pub org: Basics, pub tables: Vec<Table>, pub links: Vec<Link>, pub metrics: Vec<Metric>, pub notes: Vec<Note>, pub uses: Vec<Use>, pub flows: Vec<Flow>, /** What the caller may change about built-in tables, metrics and words. */ pub writes: bool }

/// Things that hold for every table, said once.
pub const EVERYWHERE: &[&str] = &[
    "Every table also has created_at, updated_at and created_by, and rows people deleted are left out.",
    "Fields ending in _base are in the organisation's own currency. Add those up; the same field without _base is in the currency of its row.",
    "Time is kept in minutes. Percentages are written as 25 for 25%.",
    "Quotes, invoices, credit notes, orders and bills are all in documents: always choose the kind.",
];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

impl Catalogue {
    /// The structure without row counts; [`super::profile`] adds those.
    pub async fn load(tx: &mut Tx) -> Result<Catalogue> {
        tx.who.need(Module::Ontology, Access::Read)?;
        let org = basics(tx).await?; let writes = tx.who.can(Module::Ontology, Access::Write);
        let (mut tables, mut links) = (vec![], vec![]);
        type Custom = (Uuid, String, String, String, String, Value, bool);
        let custom: Vec<Custom> = sqlx::query_as("select id, resource, key, name, type, settings, required from custom_fields where deleted_at is null order by position, name").fetch_all(&mut *tx.c).await?;
        for r in REGISTRY.iter().filter(|r| !HIDDEN.contains(&r.key) && readable(tx, r.key)) {
            let w = words::table(r.key); let mut fields = vec![];
            for f in r.fields.iter().filter(|f| !crud::hides(&tx.who, r, f.name)) {
                let to = match f.kind { Kind::Ref(t) | Kind::Refs(t) => Some(t), _ => None }.filter(|t| *t == "users" || registry::get(t).is_some_and(|_| readable(tx, t)) || matches!(*t, "boards" | "items" | "files"));
                let (meaning, from) = words::field(r.key, f.name).map_or((None, &[][..]), |(t, f)| (Some(t.to_string()), f));
                let from: List = from.iter().filter(|s| s.split_once('.').is_some_and(|(t, f)| readable(tx, t) && registry::get(t).is_some_and(|r| !crud::hides(&tx.who, r, f)))).map(|s| s.to_string()).collect();
                if let Some(t) = to.filter(|t| known(t)) { links.push(Link { from: r.key.into(), to: t.into(), name: humanise(f.name), field: Some(f.name.into()), cardinality: if matches!(f.kind, Kind::Refs(_)) { "many_many" } else { "many_one" }.into(), about: None, ..Default::default() }); }
                fields.push(Field { at: format!("{}.{}", r.key, f.name), key: f.name.into(), name: humanise(f.name), ty: kind_words(&f.kind, f.name), meaning_from: meaning.is_some().then_some("built-in"), meaning,
                    choices: match &f.kind { Kind::Enum(v) => v.iter().map(|v| Choice { value: v.to_string(), label: humanise(v), ..Default::default() }).collect(), _ => vec![] }, unit: matches!(f.kind, Kind::Money).then(|| if f.name.ends_with("_base") || r.field("currency").is_none() { org.currency.clone() } else { "currency of the row".into() }),
                    links_to: to.map(Into::into), worked_out: (!from.is_empty()).then(|| format!("Worked out from {}", from.iter().map(|f| f.replace('.', " › ").replace('_', " ")).collect::<Vec<_>>().join(", "))), from, required: f.required, readonly: f.readonly, personal: personal(r.key, f.name),
                    askable: !matches!(f.kind, Kind::Json), raw: raw(&f.kind).into(), ..Default::default() });
            }
            for (id, _, key, name, ty, s, required) in custom.iter().filter(|c| c.1 == r.key) { let mut f = column_field(&format!("{}.custom.{key}", r.key), &format!("custom.{key}"), name, ty, s); f.required = *required; f.id = Some(*id); f.custom = true; fields.push(f); }
            tables.push(Table { at: r.key.into(), kind: "business", name: r.label.into(), row: w.map_or_else(|| humanise(r.singular), |w| w.row.into()), about: w.map(|w| w.about.into()), about_from: w.map(|_| "built-in"), also: w.map(|w| w.also.iter().map(|s| s.to_string()).collect()).unwrap_or_default(),
                source: Some(r.key.into()), place: Some(if r.module == Module::Crm { "Clients".into() } else { humanise(r.module.key()) }), url: list_url(r.key), fields, can_edit: writes, ..Default::default() });
        }
        if tx.who.can(Module::Work, Access::Read) { tables.push(tasks(writes)); links.push(Link { from: "tasks".into(), to: "projects".into(), name: "Project".into(), field: Some("project_id".into()), cardinality: "many_one".into(), about: None, ..Default::default() }); tables.push(people(writes)); }
        links.retain(|l| tables.iter().any(|t| t.at == l.to));
        boards(tx, &mut tables, &mut links, writes).await?; formulas(tx, &mut tables, &org).await?;
        let mut c = Catalogue { systems: vec![], metrics: metrics(tx, &tables, &org).await?, notes: vec![], uses: vec![], flows: vec![], org, tables, links, writes };
        super::outside::load(tx, &mut c).await?;
        c.flows = uses::flows(tx, &c).await?; c.uses = uses::uses(tx, &c).await?;
        c.notes = notes::load(tx).await?; c.annotate(); c.weigh();
        Ok(c)
    }
    pub fn table(&self, at: &str) -> Option<&Table> { self.tables.iter().find(|t| t.at == at) }
    /// A field and its table, by `companies.kind`, `board:<id>.status` or `companies.custom.segment`.
    pub fn field(&self, at: &str) -> Option<(&Table, &Field)> { let (t, _) = at.split_once('.')?; let t = self.table(t)?; Some((t, t.fields.iter().find(|f| f.at == at)?)) }
    pub fn system(&self, at: &str) -> Option<&System> { self.systems.iter().find(|s| s.at == at) }
    pub fn metric(&self, key: &str) -> Option<&Metric> { self.metrics.iter().find(|m| m.key == key) }
    /// The readable name of anything a note can be about, or nothing when the caller can't see it.
    pub fn name(&self, at: &str) -> Option<String> {
        if at == "org" { return Some(self.org.name.clone()); }
        if let Some(k) = at.strip_prefix("metric:") { return self.metric(k).map(|m| m.name.clone()); }
        if at.starts_with("system:") { return self.system(at).map(|s| s.name.clone()); }
        self.table(at).map(|t| t.name.clone()).or_else(|| self.field(at).map(|(t, f)| format!("{} › {}", t.name, f.name)))
    }
    pub fn need(&self, at: &str) -> Result<String> { self.name(at).ok_or_else(|| not_found(&format!("`{}`", at.chars().take(120).collect::<String>()))) }
    /// Lays what people wrote over what was worked out.
    fn annotate(&mut self) {
        let all = std::mem::take(&mut self.notes); let (mine, notes): (Vec<Note>, Vec<Note>) = all.into_iter().partition(|n| n.kind == "description");
        for n in &mine {
            let (from, owner, body) = (n.from(), n.owner.clone(), Some(n.body.clone()).filter(|b| !b.is_empty()));
            let stamp = |now: Option<&str>| n.certified(now);
            if let Some(k) = n.about.strip_prefix("metric:") { if let Some(m) = self.metrics.iter_mut().find(|m| m.key == k) { m.owner = owner; if let Some(c) = stamp(m.about.as_deref()) { m.certified = Some(c); }
                if m.about.is_some() { m.about_from = Some(from); } } }
            else if let Some(s) = self.systems.iter_mut().find(|s| s.at == n.about) { s.owner = owner; s.also = n.synonyms.clone(); s.certified = stamp(s.about.as_deref()); if s.about.is_some() { s.about_from = Some(from); } }
            else if let Some(t) = self.tables.iter_mut().find(|t| t.at == n.about) { if body.is_some() { t.about = body; }
                if t.about.is_some() && (!n.body.is_empty() || t.kind != "business") { t.about_from = Some(from); }
                if owner.is_some() { t.owner = owner; } t.also = merged(&t.also, &n.synonyms); t.given = n.synonyms.clone(); if let Some(c) = stamp(t.about.as_deref()) { t.certified = Some(c); } }
            else if let Some(f) = self.tables.iter_mut().flat_map(|t| t.fields.iter_mut()).find(|f| f.at == n.about) { let native = f.id.is_some() && !f.custom || f.stored.is_some(); if body.is_some() { f.meaning = body; }
                if f.meaning.is_some() && (!n.body.is_empty() || native) { f.meaning_from = Some(from); } f.owner = owner; f.also = merged(&f.also, &n.synonyms); f.certified = stamp(f.agreed().as_deref()); }
        }
        // A rule about something the caller can't see would tell them that it exists.
        self.notes = notes.into_iter().filter(|n| self.name(&n.about).is_some() && n.query.as_ref().is_none_or(|q| q["source"].as_str().is_none_or(|s| self.tables.iter().any(|t| t.source.as_deref() == Some(s))))).collect();
        for n in &mut self.notes { n.about_name = None; }
        let names: Vec<Option<String>> = self.notes.iter().map(|n| self.name(&n.about)).collect();
        for (n, name) in self.notes.iter_mut().zip(names) { n.about_name = name; }
    }
    /// How much each thing matters, from who relies on it.
    fn weigh(&mut self) {
        let score = |u: &Use| match u.kind { "dashboard" if u.lead => 9, "dashboard" => 5, "goal" => 5, "metric" => 4, "report" => 3, "alert" => 2, _ => 1 };
        let label = |k: &str, n: usize| match (k, n) { ("dashboard", 1) => "on a dashboard".into(), ("dashboard", n) => format!("on {n} dashboards"), (k, 1) => format!("used by {} {k}", if k.starts_with('a') { "an" } else { "a" }), (k, n) => format!("used by {n} {k}s") };
        let why = |us: &[&Use]| { let mut out: List = vec![]; if let Some(u) = us.iter().find(|u| u.lead) { out.push(format!("on “{}”, which leads the organisation's figures", u.name)); }
            for k in ["dashboard", "metric", "goal", "report", "alert", "automation", "form"] { let n = us.iter().filter(|u| u.kind == k).count(); if n > 0 { out.push(label(k, n)); } } out };
        let top = |s: i64| (100.0 * (1.0 - (-(s as f64) / 25.0).exp())).round() as i64;
        for m in &mut self.metrics { let us: Vec<&Use> = self.uses.iter().filter(|u| u.metrics.contains(&m.key)).collect(); m.weight = top(us.iter().map(|u| score(u)).sum::<i64>() + if m.certified.is_some() { 6 } else { 0 }); m.used_by = us.iter().map(|u| u.said()).collect(); }
        let through: HashMap<&str, i64> = self.metrics.iter().fold(HashMap::new(), |mut a, m| { *a.entry(m.source.as_str()).or_default() += m.weight / 12; a });
        for t in &mut self.tables {
            let us: Vec<&Use> = self.uses.iter().filter(|u| u.touches(&t.at)).collect(); let s: i64 = us.iter().map(|u| score(u)).sum(); let extra = through.get(t.at.as_str()).copied().unwrap_or(0);
            t.weight = top(s + extra + if t.certified.is_some() { 6 } else { 0 }); t.why = why(&us); if t.certified.is_some() { t.why.push("certified".into()); }
            for f in &mut t.fields { f.used_by = us.iter().filter(|u| u.reads(&t.at, &f.key)).map(|u| u.said()).collect(); }
        }
    }
    pub fn json(&self, full: bool) -> Value {
        let tables: Vec<Value> = self.tables.iter().map(|t| { let mut v = json!(t); if !full && let Some(o) = v.as_object_mut() { o.shift_remove("fields"); o.insert("field_count".into(), t.fields.len().into()); } v }).collect();
        json!({"organisation": self.org, "everywhere": EVERYWHERE, "systems": self.systems, "tables": tables, "links": self.links, "metrics": self.metrics, "words": self.words(), "rules": self.notes.iter().filter(|n| matches!(n.kind.as_str(), "rule" | "caution")).map(super::notes::Note::view).collect::<Vec<_>>(), "examples": self.notes.iter().filter(|n| n.kind == "example").map(super::notes::Note::view).collect::<Vec<_>>(), "can_edit": self.writes})
    }
    /// The words people use and what each one means here.
    pub fn words(&self) -> Vec<Value> {
        let mut out: Vec<Value> = self.notes.iter().filter(|n| n.kind == "term").map(|n| { let mut v = json!({"word": n.title, "means": n.body, "about": (n.about != "org").then(|| n.about.clone()), "about_name": n.about_name.clone().filter(|_| n.about != "org"), "also": n.synonyms, "from": n.from(), "note_id": n.id}); if let Some(c) = n.certified(Some(&n.body)) { v["certified"] = c; } v }).collect();
        let mut add = |w: &str, at: &str, name: &str, from: &str| out.push(json!({"word": w, "about": at, "about_name": name, "from": from}));
        for m in &self.metrics { for w in &m.also { add(w, &m.at, &m.name, "metric"); } }
        for s in &self.systems { for w in &s.also { add(w, &s.at, &s.name, "people"); } }
        for t in &self.tables {
            for w in &t.also { add(w, &t.at, &t.name, if t.given.contains(w) { "people" } else { t.kind }); }
            for f in &t.fields { for w in &f.also { add(w, &f.at, &format!("{} › {}", t.name, f.name), "people"); } }
        }
        out
    }
}
fn merged(a: &[String], b: &[String]) -> List { let mut v = b.to_vec(); for x in a { if !v.iter().any(|y| y.eq_ignore_ascii_case(x)) { v.push(x.clone()); } } v }
fn known(t: &str) -> bool { t == "users" || registry::get(t).is_some() && !HIDDEN.contains(&t) }

async fn basics(tx: &mut Tx) -> Result<Basics> {
    let (name, currency, timezone, week, days, hours, today): (String, String, String, i32, Vec<i32>, f64, String) = sqlx::query_as("select name, base_currency, timezone, week_start, workdays, hours_per_day::float8, org_today()::text from orgs where id = cur_org()").fetch_one(&mut *tx.c).await?;
    let day = |d: i32| DAYS[(d - 1).rem_euclid(7) as usize];
    Ok(Basics { name, currency, timezone, week_starts: day(week), working_days: days.into_iter().map(|d| day(d).into()).collect(), hours_per_day: hours, today, first_day: week })
}
/// Where the app shows a table.
fn list_url(k: &str) -> String { match k { "companies" | "contacts" | "deals" | "projects" | "agreements" | "documents" | "products" | "expenses" | "retainers" | "rooms" | "dashboards" | "docs" | "goals" => format!("/{k}"), "time_entries" | "timesheets" => "/time".into(), "time_off" => "/time-off".into(), "saved_reports" => "/reports".into(), k => format!("/r/{k}") } }
fn raw(k: &Kind) -> &'static str { match k { Kind::Text => "text", Kind::Long => "long", Kind::Int => "int", Kind::Num => "num", Kind::Money => "money", Kind::Pct => "pct", Kind::Date => "date", Kind::Datetime => "datetime", Kind::Bool => "bool", Kind::Json => "json", Kind::Tags => "tags", Kind::Uuid => "uuid", Kind::Enum(_) => "enum", Kind::Ref(_) => "ref", Kind::Refs(_) => "refs" } }
/// The name of a table for people, also when it isn't in the registry.
pub fn table_name(t: &str) -> String { registry::get(t).map(|r| r.label.to_string()).or_else(|| registry::SPECIAL.iter().find(|s| s.0 == t).map(|s| s.2.to_string())).unwrap_or_else(|| humanise(singular(t))) }
fn kind_words(k: &Kind, name: &str) -> String {
    match k { Kind::Text => "Text".into(), Kind::Long => "Long text".into(), Kind::Int if name == "minutes" => "Minutes".into(), Kind::Int => "Whole number".into(), Kind::Num if name.contains("hours") => "Hours".into(), Kind::Num => "Number".into(), Kind::Money => "Amount of money".into(), Kind::Pct => "Percent".into(), Kind::Date => "Date".into(), Kind::Datetime => "Date and time".into(), Kind::Bool => "Yes or no".into(),
        Kind::Json => "Details".into(), Kind::Tags => "Labels".into(), Kind::Uuid => "Reference".into(), Kind::Enum(_) => "Choice".into(), Kind::Ref("users") => "Person".into(), Kind::Refs("users") => "People".into(), Kind::Ref(t) | Kind::Refs(t) => format!("Link to {}", table_name(t)) }
}

/// Whether a field says something about a person, from the register of personal data and, for fields people made, from its type and name.
pub fn personal(table: &str, key: &str) -> bool {
    use crate::privacy::map::K;
    static MAP: LazyLock<HashMap<(&'static str, &'static str), bool>> = LazyLock::new(|| crate::privacy::map::MAP.iter().flat_map(|t| t.cols.iter().map(|c| ((t.name, c.0), matches!(c.1, K::Email | K::Addr | K::Own | K::Contact)))).collect());
    MAP.get(&(table, key)).copied().unwrap_or(false) || matches!(table, "people_profiles" | "users") || matches!((table, key), ("contacts", "first_name" | "last_name" | "name" | "birthday" | "position" | "phone") | ("agreement_recipients", "name" | "phone")) || telling(key)
}
/// Whether a name alone says that a field is about a person. For tables nobody here can look into.
pub fn personal_name(name: &str) -> bool { telling(name) || name.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| matches!(w, "email" | "mail" | "phone" | "mobile" | "surname" | "firstname" | "lastname" | "birthplace" | "nationality") || w == "address") || { let k = name.to_lowercase().replace([' ', '-'], "_"); ["first_name", "last_name", "full_name"].iter().any(|x| k.contains(x)) } }
fn telling(name: &str) -> bool {
    let n = name.to_lowercase();
    n.split(|c: char| !c.is_alphanumeric()).any(|w| matches!(w, "salary" | "salaries" | "wage" | "wages" | "payroll" | "birthday" | "birthdate" | "birth" | "dob" | "age" | "iban" | "ssn" | "passport" | "gender" | "religion" | "medical" | "sick" | "illness" | "diagnosis" | "disability" | "gehalt" | "geburtstag" | "geburtsdatum"))
}

/// A column of a board or a field an organisation added: both keep their type and choices the same way.
fn column_field(at: &str, key: &str, name: &str, ty: &str, s: &Value) -> Field {
    let c = ColumnType::parse(ty); let multiple = s["multiple"] == true;
    let choices: Vec<Choice> = if matches!(ty, "status" | "dropdown") { columns::options(s).iter().map(|o| { let id = o["id"].as_str().unwrap_or_default(); Choice { value: id.into(), label: o["label"].as_str().unwrap_or(id).into(), rows: None, done: ty == "status" && columns::is_done(s, id) } }).collect() } else { vec![] };
    let words = match ty { "status" | "dropdown" if !multiple => "Choice".to_string(), "dropdown" => "Choices".into(), "people" => "People".into(), "relation" => "Link to items".into(), "record" => s["resource"].as_str().map_or("Link".into(), |r| format!("Link to {}", table_name(r))), "checkbox" | "bool" => "Yes or no".into(), "money" | "currency" => "Amount of money".into(), "pct" | "progress" => "Percent".into(), "int" => "Whole number".into(), "num" => "Number".into(), "timeline" => "From and until".into(), "mirror" => "Shown from connected items".into(), "rollup" => "Added up from subitems".into(), _ => c.map_or_else(|| humanise(ty), |c| c.label().into()) };
    Field { at: at.into(), key: key.into(), name: name.into(), ty: words, choices, unit: s["unit"].as_str().filter(|u| !u.is_empty()).map(Into::into), links_to: match ty { "people" => Some("users".into()), "record" => s["resource"].as_str().map(Into::into), _ => None },
        readonly: c.is_some_and(ColumnType::readonly), personal: matches!(ty, "email" | "phone" | "location") || telling(name), askable: !matches!(ty, "button" | "file"), raw: ty.into(), ..Default::default() }
}

/// Rows of every board as one table, the way questions about work see them.
fn tasks(writes: bool) -> Table {
    let w = words::table("tasks"); let f = |key: &str, name: &str, ty: &str, raw: &str, to: Option<&str>| Field { at: format!("tasks.{key}"), key: key.into(), name: name.into(), ty: ty.into(), meaning: words::field("tasks", key).map(|m| m.0.to_string()), meaning_from: Some("built-in"), links_to: to.map(Into::into), readonly: true, askable: true, raw: raw.into(), ..Default::default() };
    Table { at: "tasks".into(), kind: "business", name: "Tasks".into(), row: w.map_or("", |w| w.row).into(), about: w.map(|w| w.about.into()), about_from: Some("built-in"), also: w.map(|w| w.also.iter().map(|s| s.to_string()).collect()).unwrap_or_default(), source: Some("tasks".into()), place: Some("Work".into()), url: "/my-work".into(), can_edit: writes,
        fields: vec![f("name", "Name", "Text", "text", None), f("board_id", "Board", "Link to Boards", "ref", Some("boards")), f("project_id", "Project", "Link to Projects", "ref", Some("projects")), f("status", "Status", "Text", "text", None), f("done", "Done", "Yes or no", "bool", None), f("assignee", "Person", "People", "refs", Some("users")), f("due", "Due", "Date", "date", None), f("overdue", "Overdue", "Yes or no", "bool", None), f("created_at", "Created", "Date and time", "datetime", None)], ..Default::default() }
}
fn people(writes: bool) -> Table {
    let w = words::table("users"); let f = |key: &str, name: &str| Field { at: format!("users.{key}"), key: key.into(), name: name.into(), ty: "Text".into(), meaning: words::field("users", key).map(|m| m.0.to_string()), meaning_from: Some("built-in"), readonly: true, personal: true, raw: "text".into(), ..Default::default() };
    Table { at: "users".into(), kind: "business", name: "People".into(), row: w.map_or("", |w| w.row).into(), about: w.map(|w| w.about.into()), about_from: Some("built-in"), also: w.map(|w| w.also.iter().map(|s| s.to_string()).collect()).unwrap_or_default(), place: Some("Work".into()), url: "/settings/members".into(), fields: vec![f("name", "Name"), f("email", "Email")], can_edit: writes, ..Default::default() }
}

async fn boards(tx: &mut Tx, tables: &mut Vec<Table>, links: &mut Vec<Link>, writes: bool) -> Result<()> {
    type Row = (Uuid, String, Option<String>, String, Option<Uuid>, Option<String>, Option<String>, String, String, Option<Uuid>);
    let rows: Vec<Row> = sqlx::query_as("select b.id, b.name, nullif(trim(b.description), ''), b.item_name, b.object_type_id, w.name, (select p.name from projects p where p.board_id = b.id and p.deleted_at is null order by p.created_at limit 1), b.access, b.permissions, b.created_by
        from (select *, board_access(id) as access from boards where deleted_at is null and archived_at is null) b join workspaces w on w.id = b.workspace_id where b.access <> 'none' order by b.name, b.id").fetch_all(&mut *tx.c).await?;
    let ids: Vec<Uuid> = rows.iter().map(|b| b.0).collect(); let projects = readable(tx, "projects");
    type Col = (Uuid, Uuid, String, String, String, Option<String>, Value, bool, bool);
    let cols: Vec<Col> = sqlx::query_as(&format!("select c.id, c.board_id, c.key, c.name, c.type, nullif(trim(c.description), ''), c.settings, c.required, c.scope = 'subitem' from columns c where c.board_id = any($1) and c.deleted_at is null and {VISIBLE} order by c.scope, c.position, c.created_at")).bind(&ids).fetch_all(&mut *tx.c).await?;
    let mut of: HashMap<Uuid, Vec<Col>> = HashMap::new(); for c in cols { of.entry(c.1).or_default().push(c); }
    for (id, name, about, item, _, space, project, access, mode, _) in &rows {
        let at = format!("board:{id}"); let mine = of.get(id).map(Vec::as_slice).unwrap_or_default();
        let mut fields = vec![Field { at: format!("{at}.name"), key: "name".into(), name: "Name".into(), ty: "Text".into(), meaning: Some(format!("What the {} is called", item.to_lowercase())), meaning_from: Some("built-in"), required: true, askable: true, raw: "text".into(), ..Default::default() }];
        for (cid, _, key, name, ty, about, s, required, sub) in mine {
            let mut f = column_field(&format!("{at}.{}{key}", if *sub { "sub." } else { "" }), key, name, ty, s); f.id = Some(*cid); f.meaning = about.clone(); f.meaning_from = about.as_ref().map(|_| "people"); f.required = *required; f.sub = *sub; if *sub { f.askable = false; f.key = format!("sub.{key}"); f.name = format!("{name} (subitems)"); }
            let col = |k: &str, sub: bool| mine.iter().find(|c| c.2 == k && c.8 == sub);
            match ty.as_str() {
                "formula" => { let e = s["expression"].as_str().unwrap_or_default(); if !e.is_empty() { f.worked_out = Some(format!("Formula: {}", e.chars().take(500).collect::<String>())); }
                    if let Ok(p) = keystead_core::formula::Formula::parse(e) { f.from = p.refs().iter().filter_map(|r| mine.iter().find(|c| c.8 == *sub && (c.3.eq_ignore_ascii_case(r) || c.2 == *r))).map(|c| format!("{at}.{}{}", if *sub { "sub." } else { "" }, c.2)).collect(); } }
                "rollup" => if let Some(c) = s["source_column"].as_str().and_then(|k| col(k, true)) { f.from = vec![format!("{at}.sub.{}", c.2)]; f.worked_out = Some(format!("{} of “{}” over the subitems", agg(s), c.3)); },
                "mirror" => if let Some(r) = s["relation_column"].as_str().and_then(|k| col(k, *sub)) { let k = s["source_column"].as_str().unwrap_or_default(); f.from = std::iter::once(format!("{at}.{}{}", if *sub { "sub." } else { "" }, r.2)).chain(r.6["board_ids"].as_array().into_iter().flatten().filter_map(|b| b.as_str()?.parse::<Uuid>().ok()).filter(|b| of.get(b).is_some_and(|l| l.iter().any(|c| c.2 == k && !c.8))).map(|b| format!("board:{b}.{k}"))).collect(); f.worked_out = Some(format!("Taken from the items connected in “{}”", r.3)); },
                "relation" => for b in s["board_ids"].as_array().into_iter().flatten().filter_map(|b| b.as_str()?.parse::<Uuid>().ok()).filter(|b| ids.contains(b)) { links.push(Link { from: at.clone(), to: format!("board:{b}"), name: name.clone(), field: Some(key.clone()), cardinality: "many_many".into(), about: None, ..Default::default() }); if f.links_to.is_none() { f.links_to = Some(format!("board:{b}")); } },
                "record" | "people" => if let Some(t) = f.links_to.clone().filter(|t| t == "users" || tables.iter().any(|x| x.at == *t)) { links.push(Link { from: at.clone(), to: t, name: name.clone(), field: Some(key.clone()), cardinality: "many_many".into(), about: None, ..Default::default() }); } else { f.links_to = None; },
                _ => {}
            }
            fields.push(f);
        }
        if projects && project.is_some() { links.push(Link { from: "projects".into(), to: at.clone(), name: "Board".into(), field: Some("board_id".into()), cardinality: "many_one".into(), about: None, ..Default::default() }); }
        tables.push(Table { kind: "board", name: name.clone(), row: item.clone(), about_from: about.as_ref().map(|_| "people"), about: about.clone(), source: Some(at.clone()), place: Some(match project { Some(p) if projects => format!("{} · project {p}", space.as_deref().unwrap_or_default()), _ => space.clone().unwrap_or_default() }), url: format!("/boards/{id}"), fields, can_edit: access == "owner" || access == "editor" && mode == "edit", board: Some(*id), id: Some(*id), at, ..Default::default() });
    }
    type Kind = (Uuid, String, String, Option<String>, Option<String>, Vec<String>, Value, bool, Option<Uuid>, Option<String>);
    let types: Vec<Kind> = sqlx::query_as("select o.id, o.key, o.name, o.plural, nullif(trim(o.description), ''), o.synonyms, o.properties, o.certified, o.owner_id, u.name from object_types o left join users u on u.id = o.owner_id where o.deleted_at is null order by o.name").fetch_all(&mut *tx.c).await?;
    for (id, key, name, plural, about, also, props, certified, owner, owner_name) in types {
        let at = format!("type:{key}"); let mine: Vec<&Row> = rows.iter().filter(|b| b.4 == Some(id)).collect();
        let mut fields: Vec<Field> = props.as_array().into_iter().flatten().filter_map(|p| { let k = p["key"].as_str()?; let mut f = column_field(&format!("{at}.{k}"), k, p["name"].as_str().unwrap_or(k), p["type"].as_str().unwrap_or("text"), &p["settings"]); f.meaning = p["description"].as_str().filter(|d| !d.is_empty()).map(Into::into); f.meaning_from = f.meaning.as_ref().map(|_| "people"); f.askable = false; Some(f) }).collect();
        for b in &mine { for c in of.get(&b.0).into_iter().flatten().filter(|c| !c.8) { if !fields.iter().any(|f| f.key == c.2) { let mut f = column_field(&format!("{at}.{}", c.2), &c.2, &c.3, &c.4, &c.6); f.meaning = c.5.clone(); f.meaning_from = f.meaning.as_ref().map(|_| "people"); f.askable = false; f.links_to = f.links_to.filter(|t| t == "users" || tables.iter().any(|x| x.at == *t)); fields.push(f); } } }
        tables.push(Table { kind: "type", name: plural.unwrap_or_else(|| name.clone()), row: name, about_from: about.as_ref().map(|_| "people"), about, also, url: format!("/ontology?type={key}"), owner: owner.map(|o| json!({"id": o, "name": owner_name})), certified: certified.then(|| json!({})), boards: mine.iter().map(|b| format!("board:{}", b.0)).collect(), fields, can_edit: writes, id: Some(id), at, ..Default::default() });
    }
    type Own = (String, String, String, String, Option<String>);
    let own: Vec<Own> = sqlx::query_as("select name, from_type, to_type, cardinality, description from link_types where deleted_at is null order by name").fetch_all(&mut *tx.c).await?;
    let place = |k: &str| crate::insight::ontology::table(k).map_or_else(|| format!("type:{k}"), Into::into);
    for (name, from, to, cardinality, about) in own { let (from, to) = (place(&from), place(&to)); if tables.iter().any(|t| t.at == from) && tables.iter().any(|t| t.at == to) { links.push(Link { from, to, name, field: None, cardinality, about, ..Default::default() }); } }
    Ok(())
}
fn agg(s: &Value) -> &'static str { match s["agg"].as_str().unwrap_or("sum") { "avg" | "average" => "Average", "min" => "Lowest", "max" => "Highest", "count" => "Number", "median" => "Median", "list" => "List", _ => "Total" } }

/// The fields behind a name in a question or a formula: the field itself, or through a link the link and what it leads to.
pub fn reach(tables: &[Table], at: &str, name: &str) -> List {
    let mut out = vec![]; let (mut at, mut name) = (at.to_string(), name.to_string());
    for _ in 0..8 {
        let Some(t) = tables.iter().find(|t| t.at == at) else { break }; let k = plain(&name); if let Some(f) = t.fields.iter().find(|f| f.key == k) { out.push(f.at.clone()); break; }
        let Some((f, rest)) = k.match_indices('.').find_map(|(p, _)| t.fields.iter().find(|f| f.key == k[..p] && f.links_to.is_some()).map(|f| (f, k[p + 1..].to_string()))) else { break };
        out.push(f.at.clone()); at = f.links_to.clone().unwrap_or_default(); name = rest;
    } out
}
/// Formulas kept for a table are fields of it, for whoever may read everything in them.
async fn formulas(tx: &mut Tx, tables: &mut [Table], org: &Basics) -> Result<()> {
    for k in kept::for_context(tx).await? {
        let Some(i) = tables.iter().position(|t| t.source.as_deref() == k["source"].as_str()) else { continue }; let at = tables[i].at.clone(); let s = |n: &str| k[n].as_str().map(String::from); let kind = k["kind"].as_str().unwrap_or("number"); let totals = k["level"] == "totals"; let raw_text = s("formula").unwrap_or_default();
        let (ty, raw) = match kind { "text" => ("Text", "text"), "percent" => ("Percent", "pct"), "money" => ("Amount of money", "money"), "time" => ("Minutes", "num"), "date" => ("Date", "date"), "yes_no" => ("Yes or no", "bool"), _ => ("Number", "num") };
        tables[i].fields.push(Field { at: format!("{at}.{}", s("field").unwrap_or_default()), key: s("field").unwrap_or_default(), name: s("name").unwrap_or_default(), ty: ty.into(), raw: raw.into(), meaning: s("description"), meaning_from: k["description"].is_string().then_some("people"), unit: match kind { "money" => Some(org.currency.clone()), "time" => Some("minutes".into()), "percent" => Some("%".into()), _ => None },
            worked_out: Some(format!("Formula{}: {}", if totals { " for totals" } else { "" }, s("shown").unwrap_or_default().chars().take(500).collect::<String>())), readonly: true, askable: !totals, level: Some(if totals { "totals" } else { "record" }), made_by: s("made_by"), formula: Some(json!({"key": k["key"], "formula": raw_text, "kind": k["set_kind"]})), id: k["id"].as_str().and_then(|x| x.parse().ok()), ..Default::default() });
    }
    // What each one reads, once all of them are there: they may read each other.
    let from: Vec<(usize, usize, List)> = tables.iter().enumerate().flat_map(|(i, t)| t.fields.iter().enumerate().filter_map(move |(j, f)| Some((i, j, t.at.clone(), f.formula.as_ref()?["formula"].as_str()?.to_string())))).map(|(i, j, at, e)| (i, j, keystead_core::formula::Formula::parse(&e).map(|p| p.refs()).unwrap_or_default().iter().flat_map(|r| reach(tables, &at, r)).fold(vec![], |mut v: List, x| { if !v.contains(&x) { v.push(x); } v }))).collect();
    for (i, j, l) in from { tables[i].fields[j].from = l; } Ok(())
}
async fn metrics(tx: &mut Tx, tables: &[Table], org: &Basics) -> Result<Vec<Metric>> {
    type Row = (Uuid, String, String, Option<String>, String, Value, Vec<String>, Value, String, Vec<String>, bool);
    let rows: Vec<Row> = sqlx::query_as("select id, key, name, nullif(trim(description), ''), source, measure, dimensions, filter, format, synonyms, certified from metrics where deleted_at is null order by name").fetch_all(&mut *tx.c).await?;
    let mut out = vec![];
    for (id, key, name, about, source, measure, dimensions, filter, format, also, certified) in rows {
        // Without its table, a metric is a name for something the caller may not know about.
        let Some(t) = tables.iter().find(|t| t.source.as_deref() == Some(&source)) else { continue };
        let missing = |k: &str| !k.is_empty() && !matches!(k, "id" | "created_at" | "updated_at" | "created_by" | "group_id" | "parent_id") && !t.fields.iter().any(|f| f.key == plain(k));
        let mut gone: Vec<String> = [measure["field"].as_str(), measure["date_field"].as_str()].into_iter().flatten().map(Into::into).chain(dimensions.iter().cloned()).chain(uses::filter_fields(&filter)).filter(|k| missing(k)).collect(); gone.sort(); gone.dedup();
        out.push(Metric { at: format!("metric:{key}"), definition: define(t, &measure, &filter, &format, org), key, name, about_from: about.as_ref().map(|_| "people"), about, also, source, measure, filter, dimensions, format, owner: None, certified: certified.then(|| json!({})), weight: 0, used_by: vec![], broken: (!gone.is_empty()).then(|| format!("{} no longer has {}", t.name, gone.iter().map(|g| format!("“{g}”")).collect::<Vec<_>>().join(", "))), id });
    }
    Ok(out)
}
/// `cells.status` and `due.start` name the same columns as `status` and `due`.
pub fn plain(k: &str) -> &str { if k.contains(crate::insight::formulas::WITHIN) { return k; } let k = k.strip_prefix("cells.").unwrap_or(k); k.split_once(':').map_or(k, |x| x.0).trim_end_matches(".start").trim_end_matches(".end") }

/// A stored question in one sentence: “Total of Value base of Deals where Closed at is empty”.
pub fn define(t: &Table, measure: &Value, filter: &Value, format: &str, org: &Basics) -> String {
    let field = measure["field"].as_str().map(|k| name_of(t, k)); let f = field.as_deref().unwrap_or("rows");
    let what = match measure["agg"].as_str().unwrap_or("count") { "count" => format!("Number of {}", t.name.to_lowercase()), "sum" => format!("Total of {f} of {}", t.name.to_lowercase()), "avg" => format!("Average {f} of {}", t.name.to_lowercase()), "min" => format!("Lowest {f} of {}", t.name.to_lowercase()), "max" => format!("Highest {f} of {}", t.name.to_lowercase()), "median" => format!("Median {f} of {}", t.name.to_lowercase()), "count_distinct" => format!("Number of different {f} of {}", t.name.to_lowercase()), o => o.into() };
    let cond = say(t, filter); let unit = match format { "money" => format!(", in {}", org.currency), "minutes" => ", in minutes".into(), "percent" => ", in percent".into(), _ => String::new() };
    let date = measure["date_field"].as_str().map(|d| format!(". Counts in the period of {}", name_of(t, d))).unwrap_or_default();
    format!("{what}{}{unit}{date}", if cond.is_empty() { String::new() } else { format!(" where {cond}") })
}
fn name_of(t: &Table, k: &str) -> String { t.fields.iter().find(|f| f.key == plain(k)).map_or_else(|| humanise(k), |f| f.name.clone()) }
/// A filter in words. What can't be said exactly is shown as it is stored, never left out.
pub fn say(t: &Table, f: &Value) -> String {
    let Some(m) = f.as_object().filter(|m| !m.is_empty()) else { return String::new() };
    let join = |l: &Value, w: &str| { let v: Vec<String> = l.as_array().into_iter().flatten().map(|x| say(t, x)).filter(|s| !s.is_empty()).collect(); if v.len() > 1 && w == " or " { format!("({})", v.join(w)) } else { v.join(w) } };
    if let Some(l) = m.get("and") { return join(l, " and "); }
                if let Some(l) = m.get("or") { return join(l, " or "); }
                if let Some(n) = m.get("not") { return format!("not ({})", say(t, n)); }
    let Some(k) = m.get("field").and_then(Value::as_str) else { return f.to_string() };
    let field = t.fields.iter().find(|x| x.key == plain(k)); let name = name_of(t, k); let v = m.get("value").unwrap_or(&Value::Null);
    let one = |v: &Value| match v { Value::String(s) => field.and_then(|f| f.choices.iter().find(|c| c.value == *s)).map(|c| format!("“{}”", c.label)).unwrap_or_else(|| if s.starts_with('@') { format!("{s} days from today").replace("@0 days from ", "") } else { s.replace('_', " ") }), Value::Bool(b) => if *b { "yes" } else { "no" }.into(), Value::Null => "empty".into(), v => v.to_string() };
    let many = |w: &str| match v { Value::Array(a) => a.iter().map(one).collect::<Vec<_>>().join(w), v => one(v) };
    match m.get("op").and_then(Value::as_str).unwrap_or("eq") {
        "eq" => format!("{name} is {}", one(v)), "ne" | "neq" => format!("{name} is not {}", one(v)), "in" | "any_of" => format!("{name} is {}", many(" or ")), "not_in" | "none_of" => format!("{name} is not {}", many(" or ")),
        "empty" => format!("{name} is empty"), "not_empty" => format!("{name} is filled in"), "gt" => format!("{name} is more than {}", one(v)), "gte" => format!("{name} is at least {}", one(v)), "lt" => format!("{name} is less than {}", one(v)), "lte" => format!("{name} is at most {}", one(v)),
        "between" => format!("{name} is between {}", many(" and ")), "not_contains" => format!("{name} doesn't contain {}", many(" or ")), "contains" => format!("{name} contains {}", many(" or ")), "within" => format!("{name} is {}", match v { Value::Object(m) => m.iter().next().map(|(k, n)| format!("in the {} {n} days", k.trim_end_matches("_days"))).unwrap_or_default(), Value::String(s) if s == "overdue" => "past".into(), v => one(v) }), "starts_with" => format!("{name} starts with {}", one(v)), op => format!("{name} {} {}", op.replace('_', " "), many(", ")),
    }
}
