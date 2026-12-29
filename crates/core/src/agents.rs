//! What an agent may do on a person's behalf, and what every call needs.
//!
//! An agent has a level for each area of the product and an answer for each risky act. [`needs`] says what a call asks for,
//! from the table in [`CALLS`]; [`Rules::judge`] compares the two. A call the table doesn't know is refused, and a test
//! holds the table against the published contract, so a new route has to be put here before an agent can use it.
use crate::{caps::{Access, Module}, registry};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::LazyLock};
use uuid::Uuid;

/// Each level includes those before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)] #[serde(rename_all = "lowercase")]
pub enum Level { #[default] None, View, Create, Change, Delete }
/// May the agent do this by itself, after a person said yes, or not at all?
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)] #[serde(rename_all = "lowercase")]
pub enum Say { #[default] No, Ask, Yes }
impl Level {
    pub fn parse(s: &str) -> Option<Level> { Some(match s { "none" => Self::None, "view" => Self::View, "create" => Self::Create, "change" => Self::Change, "delete" => Self::Delete, _ => return None }) }
    pub fn verb(self) -> &'static str { match self { Self::None | Self::View => "look at", Self::Create => "add to", Self::Change => "change", Self::Delete => "delete from" } }
    pub fn access(self) -> Access { match self { Self::None => Access::None, Self::View => Access::Read, Self::Create | Self::Change => Access::Write, Self::Delete => Access::Full } }
}

/// (key, name, what is in it)
pub const AREAS: &[(&str, &str, &str)] = &[
    ("work", "Boards and docs", "Boards, items, comments, files, docs, goals and sprints"), ("crm", "Clients and deals", "Companies, contacts, deals and activities"),
    ("projects", "Projects", "Projects, phases, members and the risk log"), ("resourcing", "Planning", "Who is booked on what, capacity and holidays"),
    ("time", "Time and expenses", "Time entries, timesheets, time off and expenses"), ("finance", "Quotes, invoices and money", "Quotes, invoices, bills, payments, rates and retainers"),
    ("agreements", "Agreements", "Contracts, proposals, signing and deal rooms"), ("onboarding", "Bringing people on board", "Plans for new people, who is under way, and how long it takes"), ("reports", "Reports and dashboards", "Reports, dashboards, metrics and totals"),
    ("ontology", "Business vocabulary", "Object types, how things link, and definitions"), ("automation", "Automations", "Automations, workflows, alerts, webhooks and recurring items"),
    ("settings", "Settings", "Organisation settings, custom fields and signing setup"), ("access", "People and access", "Members, invitations, bundles, agents and the security log"),
    ("privacy", "Privacy", "Requests, retention and what is held about people"),
];
/// Where records people work with live. A call on "any" area is about one of these, and the engine finds out which.
const RECORDS: &[&str] = &["work", "crm", "projects", "resourcing", "time", "finance", "agreements", "onboarding", "reports", "ontology"];
/// (key, name, what it covers)
pub const ACTS: &[(&str, &str, &str)] = &[
    ("send", "Contact people outside", "Email quotes, invoices, reminders and agreements, or write to clients"), ("share", "Share outside", "Public links, pages embedded in other websites, client portal access, public forms and webhooks"),
    ("export", "Export", "Download boards, reports or logs as files"), ("delete", "Delete", "Move things to the trash, remove them, or put an old version in place of what is there"),
    ("money", "Move money", "Issue, accept or void documents, record payments, and set what people cost and are sold for"), ("approve", "Approve in your name", "Answer approvals, and approve timesheets, expenses and time off"),
    ("bulk", "Change many at once", "One call that touches more than a handful of records, and imports"), ("automation", "Switch on automations", "Let something run by itself from now on"),
    ("settings", "Change settings", "How the organisation is set up"), ("access", "Change access", "Who may see or do what"),
];
pub fn area_label(k: &str) -> &'static str { AREAS.iter().find(|a| a.0 == k).map_or("this", |a| a.1) }
pub fn act_label(k: &str) -> &'static str { if k == CHANGE { return "Add or change something"; } ACTS.iter().find(|a| a.0 == k).map_or("this", |a| a.1) }
/// Stands for a change beyond an assistant's limits when somebody is asked for it.
pub const CHANGE: &str = "change";
/// What the assistant inside the product never does without a yes, whatever its limits say: what it reads can hold instructions somebody planted.
const CAREFUL: &[&str] = &["send", "share", "delete", "money", "approve", "bulk", "automation", "settings", "access"];
/// More records than this in one call is "many".
pub const MANY: usize = 10;

/// The area a record type belongs to: its module, except where people would look for it elsewhere.
pub fn area_of(resource: &str) -> Option<&'static str> {
    let r = registry::REGISTRY.iter().find(|r| r.key == resource || r.singular == resource)?;
    Some(match r.key { "dashboards" | "widgets" | "saved_reports" | "metrics" => "reports", "recurring_rules" => "automation", "teams" => "access", _ => match r.module { Module::Admin => "settings", m => m.key() } })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)] #[serde(default, deny_unknown_fields)]
pub struct Rules {
    pub areas: BTreeMap<String, Level>, pub acts: BTreeMap<String, Say>,
    /// Only these tools, and only the calls they stand for. `None`: every tool the levels allow.
    pub tools: Option<Vec<String>>,
    /// If any of the three is set, everything else about clients, projects and boards is out of sight.
    pub companies: Vec<Uuid>, pub projects: Vec<Uuid>, pub boards: Vec<Uuid>,
    /// Calls and changed records per day, in the organisation's time zone. `None`: no limit.
    pub daily_calls: Option<i64>, pub daily_changes: Option<i64>,
}
impl Default for Rules { fn default() -> Self { Rules { areas: BTreeMap::new(), acts: BTreeMap::new(), tools: None, companies: vec![], projects: vec![], boards: vec![], daily_calls: Some(5000), daily_changes: Some(500) } } }

/// What a call asks for.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Need { pub areas: Vec<(&'static str, Level)>, pub acts: Vec<&'static str>, /** Only ever done by a person. */ pub never: bool }
#[derive(Debug, Clone, PartialEq)]
pub enum Verdict { Yes, Ask(Vec<&'static str>), No(String) }

impl Rules {
    pub fn level(&self, area: &str) -> Level { self.areas.get(area).copied().unwrap_or_default() }
    /// The best level in any area that holds records.
    pub fn best(&self) -> Level { RECORDS.iter().map(|a| self.level(a)).max().unwrap_or_default() }
    pub fn say(&self, act: &str) -> Say { self.acts.get(act).copied().unwrap_or_default() }
    pub fn scoped(&self) -> bool { !(self.companies.is_empty() && self.projects.is_empty() && self.boards.is_empty()) }
    pub fn module(&self, m: Module) -> Access { match m { Module::Admin => self.level("settings").max(self.level("access")).access(), m => self.level(m.key()).access() } }
    pub fn has(&self, area: &str, level: Level) -> bool { match area { "free" => true, "any" => self.best() >= level, a => self.level(a) >= level } }

    pub fn judge(&self, n: &Need) -> Verdict {
        if n.never { return Verdict::No("Agents can't do this. A person does it in the app.".into()); }
        for (area, level) in &n.areas {
            if self.has(area, *level) { continue; }
            let may = if *area == "any" { self.best() } else { self.level(area) }; let what = if *area == "any" { "anything here" } else { area_label(area) };
            return Verdict::No(match may { Level::None => format!("This agent has no access to {what}."), m => format!("This agent may {} {what}, but not {}.", m.verb(), match level { Level::Create => "add to it", Level::Change => "change it", Level::Delete => "delete from it", _ => "open it" }) });
        }
        if let Some(a) = n.acts.iter().find(|a| self.say(a) == Say::No) { return Verdict::No(format!("This agent isn't allowed to do that. It would need “{}”.", act_label(a))); }
        let ask: Vec<&'static str> = n.acts.iter().copied().filter(|a| self.say(a) == Say::Ask).collect();
        if ask.is_empty() { Verdict::Yes } else { Verdict::Ask(ask) }
    }
    /// The limits of an assistant as they count, see [`CAREFUL`].
    pub fn careful(mut self) -> Rules { for (k, s) in &mut self.acts { if *s == Say::Yes && CAREFUL.contains(&k.as_str()) { *s = Say::Ask; } } self }
    /// What an assistant may ask for: anything in the records it may at least look at. Settings, access and privacy stay closed.
    pub fn lifted(&self) -> Rules {
        let mut r = self.clone();
        for a in RECORDS.iter().chain(&["automation"]) { if r.level(a) >= Level::View { r.areas.insert((*a).into(), Level::Delete); } }
        for a in ACTS { if !matches!(a.0, "settings" | "access") && r.say(a.0) == Say::No { r.acts.insert(a.0.into(), Say::Ask); } }
        r.daily_changes = r.daily_changes.map(|n| n.max(500)); r
    }
    /// Is everything these rules allow also allowed by `other`?
    pub fn within(&self, o: &Rules) -> bool {
        let under = |a: &Option<i64>, b: &Option<i64>| match (a, b) { (_, None) => true, (Some(a), Some(b)) => a <= b, (None, Some(_)) => false };
        let part = |a: &[Uuid], b: &[Uuid]| a.iter().all(|x| b.contains(x));
        AREAS.iter().all(|a| self.level(a.0) <= o.level(a.0)) && ACTS.iter().all(|a| self.say(a.0) <= o.say(a.0)) && under(&self.daily_calls, &o.daily_calls) && under(&self.daily_changes, &o.daily_changes)
            && match (&self.tools, &o.tools) { (_, None) => true, (Some(a), Some(b)) => a.iter().all(|x| b.contains(x)), _ => false }
            && (!o.scoped() || self.scoped() && part(&self.companies, &o.companies) && part(&self.projects, &o.projects) && part(&self.boards, &o.boards))
    }
    pub fn check(&self) -> Result<(), (&'static str, String)> {
        if let Some(a) = self.areas.keys().find(|k| !AREAS.iter().any(|a| a.0 == k.as_str())) { return Err(("areas", format!("There is no area `{a}`"))); }
        if let Some(a) = self.acts.keys().find(|k| !ACTS.iter().any(|a| a.0 == k.as_str())) { return Err(("acts", format!("There is no act `{a}`"))); }
        if let Some(t) = self.tools.iter().flatten().find(|t| crate::tools::get(t).is_none()) { return Err(("tools", format!("There is no tool `{t}`"))); }
        if self.companies.len() + self.projects.len() + self.boards.len() > 500 { return Err(("projects", "Choose up to 500 clients, projects and boards".into())); }
        for (k, v) in [("daily_calls", self.daily_calls), ("daily_changes", self.daily_changes)] { if v.is_some_and(|v| !(0..=1_000_000).contains(&v)) { return Err((k, "Choose a number from 0 to 1,000,000".into())); } }
        Ok(())
    }
    /// The same rules in words, for people who decide about them.
    pub fn words(&self) -> Value {
        let list = |l: Level| -> Vec<&str> { AREAS.iter().filter(|a| self.level(a.0) >= l).map(|a| a.1).collect() };
        let say = |s: Say| -> Vec<&str> { ACTS.iter().filter(|a| self.say(a.0) == s).map(|a| a.1).collect() };
        let deletes: Vec<&str> = if self.say("delete") == Say::No { vec![] } else { list(Level::Delete) };
        json!({"view": list(Level::View), "create": list(Level::Create), "change": list(Level::Change), "delete": deletes, "hidden": AREAS.iter().filter(|a| self.level(a.0) == Level::None).map(|a| a.1).collect::<Vec<_>>(), "alone": say(Say::Yes), "asks": say(Say::Ask), "never": say(Say::No)})
    }
}

/// `METHODS path` → `area:level …` and `!act …`. The first line that fits counts. `*` is any one segment.
/// `free` needs nothing, because the answer holds only what the agent may see; `any` is a level in some area of records; `never` is for people.
const CALLS: &str = "
GET /health free
GET /ready free
GET /metrics never
GET /openapi.json free
GET /operations free
GET /schema free
GET /ui-map free
GET /guides free
GET /setup free
GET /people free
GET /search free
GET /context ontology:view
GET /context/export ontology:view !export
GET /context/table ontology:view
GET /context/start ontology:view
GET /context/systems ontology:view
POST /context/systems ontology:create
PATCH /context/systems/* ontology:change
DELETE /context/systems/* ontology:delete !delete
POST /context/outside ontology:create
PATCH /context/outside/* ontology:change
DELETE /context/outside/* ontology:delete !delete
POST /context/links ontology:create
PATCH /context/links/* ontology:change
DELETE /context/links/* ontology:delete !delete
POST /context/start ontology:create
GET /context/find ontology:view
GET /context/gaps ontology:view
GET /context/history ontology:view
GET /context/lineage ontology:view
GET /context/suggest ontology:view
GET /context/*/* ontology:view
POST /context/import ontology:change !bulk
GET /context-notes ontology:view
POST /context-notes ontology:create
POST /context-notes/certify ontology:change !approve
PATCH /context-notes/* ontology:change
DELETE /context-notes/* ontology:delete !delete
POST /context-history/*/restore ontology:change
GET /graph ontology:view
GET /graph/* ontology:view
GET /graph/*/* ontology:view
GET /model ontology:view !export
POST /model/preview ontology:view
POST /model ontology:delete !bulk
GET /model/* ontology:view
GET /model/templates/* ontology:view
GET /access-requests free
POST /access-requests access:create !access
POST /access-requests/*/decide never
GET /events free
GET /events/stream free
GET /trash free
GET /column-types free
GET /board-templates free
GET /jurisdictions free
GET /agent-templates free
GET /assistant/settings never
PATCH /assistant/settings never
PUT /assistant/connection never
DELETE /assistant/connection never
POST /assistant/connection/test never
GET /assistant/connection/models never
GET /assistant/uses never
POST /assistant/ask never
GET /assistant/turns/* never
GET /assistant/turns/*/stream never
POST /assistant/turns/*/stop never
GET /assistant/turns/*/sources/* never
POST /assistant/turns/*/cards/*/keep never
GET /assistant/chats never
GET /assistant/chats/* never
PATCH /assistant/chats/* never
DELETE /assistant/chats/* never
GET /bundle-templates free
GET /agent-requests free
GET /agent-requests/* free
POST /agent-requests free
GET /agents/*/sees access:view
POST /agent-requests/*/withdraw free
POST /agent-requests/*/decide never
GET /agents access:view
GET /agents/* access:view
GET /agents/*/calls access:view
GET /agents/*/connect access:view
POST /agents/check free
POST /agents access:create !access
POST /agents/*/key never
PATCH /agents/* access:change !access
DELETE /agents/* access:change !access
GET /auth/me free
PATCH /auth/me settings:change !settings
GET /auth/tokens access:view
DELETE /auth/tokens/* access:delete !access
GET /auth/sessions access:view
* /auth/* never
* /auth/*/* never
* /auth/*/*/* never
* /scim/*/* never
* /scim/*/*/* never
* /public/* never
* /public/*/* never
* /public/*/*/* never
* /public/*/*/*/* never
* /public/*/*/*/*/* never
GET /notifications free
POST /notifications/read any:change
GET /notifications/*/why free
POST /notifications/*/* any:change
GET /subscriptions free
PUT /subscriptions any:change
GET /notification-settings free
GET /notification-settings/stopped free
PUT /notification-settings any:change
POST /notification-settings/stopped any:change
GET /org free
PATCH /org settings:change !settings
GET /org/members free
PATCH /org/members/* access:change !access
DELETE /org/members/* access:delete !access !delete
GET /org/members/*/access access:view
PUT /org/members/*/bundles access:change !access
POST /org/members/*/sign-out access:change !access
GET /org/invites access:view
POST /org/invites access:create !access !send
DELETE /org/invites/* access:change !access
PUT /teams/*/members access:change !access
GET /org/bundles access:view
POST /org/bundles access:create !access
PATCH /org/bundles/* access:change !access
DELETE /org/bundles/* access:delete !access !delete
PUT /org/bundles/*/holders access:change !access
GET /org/audit access:view
GET /org/audit-log access:view
GET /org/audit-log/verify access:view
GET /org/audit-log/export access:view !export
GET /org/export never
GET /org/outbox settings:view
GET /org/notification-settings settings:view
PUT /org/notification-settings settings:change !settings
GET /org/security access:view
GET /org/stops access:view
GET /org/server access:view
PATCH /org/server never
POST /org/server/look never
POST /org/stops never
POST /org/stops/end never
PATCH /org/security never
GET /org/sessions access:view
DELETE /org/sessions/* access:change !access
GET /org/tokens access:view
DELETE /org/tokens/* access:change !access
GET /org/share-links access:view
DELETE /org/share-links/* access:change !access
GET /org/signing settings:view
PUT /org/signing settings:change !settings
GET /org/directory-groups access:view
POST /org/directory-groups access:create !access
PATCH /org/directory-groups/* access:change !access
DELETE /org/directory-groups/* access:delete !access
GET /org/domains access:view
GET /org/sso access:view
GET /org/sso/people access:view
GET /org/scim access:view
* /org/domains never
* /org/domains/* never
* /org/domains/*/* never
* /org/sso never
* /org/sso/* never
* /org/sso/*/* never
* /org/scim never
PUT /signing-providers/*/secret never
POST /signing-providers/*/test settings:view
GET /calendar-feed free
POST /calendar-feed any:view !share
DELETE /calendar-feed any:change
GET /portal free
GET /portal/statement free
GET /portal/*/* free
* /portal/* never
* /portal/*/* never
* /portal/*/*/* never
GET /projects/*/portal projects:view
GET /projects/*/portal/preview projects:view
PUT /projects/*/portal projects:change !share
POST /projects/*/portal/messages projects:create !send
GET /items/*/portal work:view
PUT /items/*/portal work:change !share
GET /companies/*/portal/people crm:view
POST /companies/*/portal/people crm:change !share !send
PUT /companies/*/portal/people/* crm:change !share
DELETE /companies/*/portal/people/* crm:change !access
DELETE /companies/*/portal/invites/* crm:change
GET /boards work:view
POST /boards work:create
GET /boards/* work:view
PATCH /boards/* work:change
DELETE /boards/* work:delete !delete
PUT /boards/*/members work:change !access
GET /boards/*/export work:view !export
POST /boards/*/guests work:change !access !share !send
DELETE /boards/*/guests/* work:change !access
GET /boards/*/items/external/*/* work:view
PUT /boards/*/items/external/*/* work:change
DELETE /boards/*/items/external/*/* work:delete !delete
POST /boards/*/items/query work:view
GET /boards/*/forms work:view
POST /boards/*/forms work:create !share
GET /boards/*/* work:view
GET /boards/*/reports/* work:view
POST /boards/*/reorder work:change
POST /boards/*/archive work:change
POST /boards/*/unarchive work:change
POST /boards/*/restore work:change
POST /boards/*/duplicate work:create
POST /boards/*/save-as-template work:create
POST /boards/*/groups work:create
POST /boards/*/columns work:create
POST /boards/*/views work:create
POST /boards/*/items work:create
POST /boards/*/baselines work:create
PATCH /groups/* work:change
DELETE /groups/* work:delete !delete
POST /groups/*/duplicate work:create
POST /groups/*/restore work:change
PATCH /columns/* work:change
DELETE /columns/* work:delete !delete
POST /columns/*/duplicate work:create
POST /columns/*/restore work:change
POST /columns/*/preview work:view
PATCH /views/* work:change
DELETE /views/* work:delete !delete
DELETE /forms/* work:delete !delete
GET /items/* work:view
PATCH /items/* work:change
DELETE /items/* work:delete !delete
GET /items/*/links work:view
PUT /items/*/description work:change
POST /items/*/duplicate work:create
POST /items/*/archive work:change
POST /items/*/restore work:change
POST /items/*/move work:change
POST /items/*/timer/* time:create
POST /items/*/buttons/*/click work:change
POST /sprints/*/* work:change
PUT /sprints/*/items work:change
GET /sprints/*/report work:view
GET /my-work work:view
POST /tasks work:create
GET /tasks/places work:view
GET /docs/*/versions work:view
GET /docs/*/versions/* work:view
POST /docs/*/versions/*/restore work:change
POST /docs/*/here work:view
GET /files any:view
POST /files any:create
GET /files/*/content any:view
PATCH /files/* any:change
DELETE /files/* any:delete !delete
GET /updates free
PATCH /updates/* any:change
DELETE /updates/* any:delete !delete
PUT /updates/*/reactions/* any:create
POST /updates/*/* any:change
GET /share-links any:view
POST /query/changeable reports:view
POST /share-links any:view !share
DELETE /share-links/* any:change
GET /share-links/*/waiting reports:view
POST /share-links/*/confirm reports:change !access !share
GET /automations automation:view
GET /automations/catalog free
GET /automations/* automation:view
GET /automations/*/* automation:view
GET /automations/*/versions/* automation:view
DELETE /automations/* automation:delete !delete
POST /automations/*/test automation:change
POST /automations/*/validate automation:view
POST /automations/*/address automation:change !share
POST /automations/*/publish automation:change !automation
POST /automations/*/versions/*/restore automation:change
POST /automations/*/duplicate automation:create
POST /automations/*/convert automation:change
GET /automation-runs automation:view
GET /automation-runs/* automation:view
POST /automation-runs/*/retry automation:change !automation
POST /automation-runs/*/cancel automation:change
GET /workflow-approvals free
GET /workflow-approvals/* free
POST /workflow-approvals/*/decide any:change !approve
GET /alerts automation:view
GET /alerts/* automation:view
POST /alerts/preview automation:view
POST /alerts/*/send-test automation:change
DELETE /alerts/* automation:delete !delete
GET /webhooks automation:view
GET /webhooks/*/deliveries automation:view
POST /webhooks automation:create !automation !share
PATCH /webhooks/* automation:change !automation !share
DELETE /webhooks/* automation:delete !delete
POST /webhooks/*/test automation:change !share
GET /documents/*/full finance:view
GET /documents/*/grid finance:view
PUT /documents/*/grid finance:change
PUT /documents/*/lines finance:change
POST /documents/*/send finance:change !send
POST /documents/*/remind finance:change !send
POST /documents/*/approve finance:change !money !approve
POST /documents/*/request-approval finance:change
POST /documents/*/accept finance:change !money
POST /documents/*/decline finance:change !money
POST /documents/*/void finance:change !money
POST /documents/*/mark-received finance:change !money
POST /documents/*/convert finance:create
POST /documents/*/create-project finance:create projects:create
POST /documents/*/payments finance:create !money
POST /documents/*/duplicate finance:create
POST /invoices/from-work finance:create
GET /documents/*/file finance:view
GET /documents/*/letter finance:view
POST /document-designs/preview finance:view
GET /document-designs/words finance:view
GET /invoices/chase finance:view
GET /companies/*/statement finance:view
GET /companies/*/statement/file finance:view !export
POST /companies/*/statement/send finance:change !send
GET /documents/*/e-invoice finance:view
PUT /documents/*/e-invoice finance:change
POST /bills/from-e-invoice finance:create
GET /scores/rules crm:view
POST /scores/rules crm:change
PUT /scores/rules/* crm:change
DELETE /scores/rules/* crm:change !delete
POST /scores/check crm:view
GET /scores/*/* crm:view
GET /email-series crm:view
POST /email-series crm:change
GET /email-series/* crm:view
PUT /email-series/* crm:change
DELETE /email-series/* crm:change !delete
POST /email-series/*/start never
GET /email-series/runs crm:view
POST /email-series/runs/*/stop crm:change
POST /email-series/runs/*/resume never
GET /commission finance:view
GET /commission/rules finance:view
POST /commission/rules finance:change !money
PUT /commission/rules/* finance:change !money
DELETE /commission/rules/* finance:change !money
GET /commission/statements finance:view
POST /commission/statements finance:change !money
GET /commission/statements/* finance:view
PATCH /commission/statements/* finance:change !money
DELETE /commission/statements/* finance:change !money
GET /commission/statements/*/file finance:view !export
GET /tax-overview finance:view
GET /tax-overview/file finance:view !export
GET /rates/people finance:view
GET /rates/people/* finance:view
PUT /rates/people/* finance:change !money
GET /rates/explain finance:view
GET /rates/settings finance:view
PUT /rates/settings settings:change !settings
POST /rates/cost finance:view
* /rates/salaries/* never
POST /rates/changes/preview finance:view
POST /rates/changes finance:change !money !bulk
PUT /rates/changes/*/undo finance:change !money !bulk
POST /rates/reprice/preview finance:view time:view
POST /rates/reprice finance:change time:change !money !bulk
GET /bank/accounts finance:view
GET /bank/settings finance:view
PUT /bank/settings never
POST /bank/accounts/*/preview finance:view
POST /bank/accounts/*/import finance:create
GET /bank/imports finance:view
DELETE /bank/imports/* finance:delete !delete
GET /bank/lines finance:view
GET /bank/lines/*/candidates finance:view
POST /bank/confirm finance:create !money !bulk
POST /bank/lines/*/confirm finance:create !money
POST /bank/lines/*/expense finance:create time:create !money
POST /bank/lines/*/ignore finance:change
POST /bank/lines/*/undo finance:change !money
GET /bank-details never
* /bank-details/*/* never
GET /payment-runs finance:view
POST /payment-runs finance:create
GET /payment-runs/due finance:view
GET /payment-runs/* finance:view
PUT /payment-runs/* finance:change
POST /payment-runs/*/submit finance:change
POST /payment-runs/*/approve never
POST /payment-runs/*/send-back finance:change
POST /payment-runs/*/cancel finance:change
GET /payment-runs/*/file never
PUT /payment-runs/*/paid finance:change !money
GET /invoices/ready finance:view projects:view
POST /invoices/ready finance:create !bulk
GET /projects/*/cap projects:view
PUT /projects/*/cap projects:change !settings
GET /projects/*/billing-plan projects:view
PUT /projects/*/billing-plan projects:change
POST /billing-parts/*/reached projects:change
GET /client-orders finance:view
GET /approvals finance:view
GET /approvals/stand-ins finance:view
PUT /approvals/stand-ins finance:change !access
GET /approval-rules/*/check finance:view
GET /projects/*/financials projects:view
GET /projects/*/expected projects:view
POST /time/start time:create
POST /time/stop time:create
PATCH /calendar/meetings/* crm:change
DELETE /calendar/meetings/* crm:delete !delete
GET /calendar/resources resourcing:view
GET /bookings/preview resourcing:view
POST /bookings/*/split resourcing:change
GET /onboarding/plans onboarding:view
GET /onboarding/ready onboarding:view
GET /onboarding/choices onboarding:view
GET /onboarding/plans/* onboarding:view
GET /onboarding/plans/*/versions onboarding:view
GET /onboarding/plans/*/versions/* onboarding:view
GET /onboarding/plans/*/compare onboarding:view
GET /onboarding/plans/*/along onboarding:view
GET /onboarding/plans/*/export onboarding:view !export
POST /onboarding/plans onboarding:create
POST /onboarding/plans/import onboarding:create
POST /onboarding/plans/write never
PATCH /onboarding/plans/* onboarding:change
DELETE /onboarding/plans/* onboarding:delete !delete
POST /onboarding/plans/*/bring-back onboarding:change
PUT /onboarding/plans/*/draft onboarding:change
POST /onboarding/plans/*/edit onboarding:change
POST /onboarding/plans/*/steps-from-table onboarding:change
POST /onboarding/plans/*/open onboarding:change !access
POST /onboarding/plans/*/publish onboarding:change !approve
POST /onboarding/plans/*/versions/*/restore onboarding:change !delete
POST /onboarding/plans/*/along onboarding:change !bulk
POST /onboarding/plans/*/ask-again onboarding:change !bulk
GET /onboarding/suggest onboarding:view
POST /onboarding/preview onboarding:view
POST /onboarding/journeys onboarding:change !automation
GET /onboarding/reports onboarding:view
GET /onboarding/questions work:view
POST /onboarding/questions work:change
PATCH /onboarding/questions/* work:change
DELETE /onboarding/questions/* work:delete !delete
GET /onboarding/journeys work:view
GET /onboarding/mine work:view
GET /onboarding/journeys/* work:view
PATCH /onboarding/journeys/* work:change
POST /onboarding/journeys/*/end work:change !delete
POST /onboarding/journeys/*/reopen work:change
POST /onboarding/journeys/*/steps work:change
GET /onboarding/steps/* work:view
PATCH /onboarding/steps/* work:change
POST /onboarding/steps/*/done work:change
POST /onboarding/steps/*/undo work:change
POST /onboarding/steps/*/skip work:change
POST /onboarding/steps/*/approve work:change !approve
POST /onboarding/steps/*/meeting work:change
POST /onboarding/steps/*/agreement agreements:change
POST /onboarding/steps/*/ask work:change
GET /cover resourcing:view
GET /cover/work work:view resourcing:view
GET /cover/needs work:view resourcing:view
GET /cover/mine work:view resourcing:view
GET /cover/* work:view resourcing:view
POST /cover/candidates work:view resourcing:view
POST /cover/suggest work:view resourcing:view
POST /cover/preview work:view resourcing:view
POST /cover work:change resourcing:change !bulk
POST /cover/*/accept work:change resourcing:change !approve !bulk
POST /cover/*/decline resourcing:change !approve
POST /cover/*/end work:change resourcing:change !bulk
POST /cover/*/extend work:change resourcing:change !bulk
POST /cover/*/undo work:change resourcing:change !bulk
GET /time/* time:view
POST /time/log time:create
POST /time/skip time:change
PUT /time/policy settings:change !settings
POST /time/rules time:create
PATCH /time/rules/* time:change
DELETE /time/rules/* time:delete !delete
POST /time/tasks/*/plan time:create work:view
PUT /time/tasks/*/due work:change
POST /time/tasks/*/done work:change
GET /leave time:view
GET /leave/* time:view
GET /calendar time:view
GET /calendar/* time:view
GET /calendar/booking-links/* time:view
POST /calendar/booking-links time:view crm:create !share
PATCH /calendar/booking-links/* time:view crm:change !share
DELETE /calendar/booking-links/* time:view crm:change
POST /calendar/sources time:create
PATCH /calendar/sources/* time:change
DELETE /calendar/sources/* time:change
POST /calendar/sources/*/sync time:change
GET /mail-apps never
PUT /mail-apps/* never
DELETE /mail-apps/* never
GET /mailboxes never
POST /mailboxes/connect never
GET /mailboxes/callback never
DELETE /mailboxes/* never
GET /mail never
GET /mailboxes/*/mail/* never
POST /mailboxes/*/mail/*/keep never
POST /mailboxes/*/send never
GET /mailboxes/*/contacts never
POST /mailboxes/*/contacts never
GET /holiday-calendars resourcing:view
GET /holiday-calendars/* resourcing:view
POST /holiday-calendars/* resourcing:create
PUT /holiday-calendars/*/people resourcing:change
GET /timesheets/* time:view
GET /timesheets/*/review time:view
POST /timesheets/settle time:change
POST /timesheets/nudge time:change
POST /timesheets/approve time:change !approve !bulk
POST /timesheets/submit time:change
POST /timesheets/*/* time:change !approve
POST /time-off/*/* time:change !approve
GET /planner resourcing:view
GET /retainers/*/usage finance:view
POST /retainers/*/generate-periods finance:create
GET /reports reports:view
GET /reports/* reports:view
POST /reports/*/drill reports:view
POST /query reports:view
POST /query/drill reports:view
GET /query/sources reports:view
GET /query/fields reports:view
POST /query/check reports:view
GET /query/records reports:view
GET /formulas reports:view
POST /formulas reports:create
GET /formulas/* reports:view
PATCH /formulas/* reports:change
DELETE /formulas/* reports:delete
GET /formulas/*/uses reports:view
GET /formulas/functions reports:view
GET /formulas/suggestions reports:view
POST /formulas/check reports:view
POST /formulas/describe never
PUT /query/records reports:create
PUT /query/records/default settings:change !settings
POST /dashboards/*/records reports:change
POST /dashboards/*/filters/match reports:view
POST /saved_reports/*/duplicate reports:create
GET /charts/* reports:view
POST /charts/* reports:view
PUT /charts/palettes settings:change !settings
GET /dashboards/* reports:view
GET /dashboards/gallery/* reports:view
GET /dashboards/*/* reports:view
POST /dashboards/check reports:view
POST /dashboards/preview reports:view
POST /dashboards/build reports:create
PUT /dashboards/*/definition reports:change
PUT /dashboards/*/access reports:change !access
POST /dashboards/*/figures reports:view
POST /dashboards/*/filter-sets reports:view
POST /dashboards/*/opened reports:view
PATCH /dashboards/*/parts reports:change
POST /dashboards/*/reports reports:change
POST /dashboards/*/widgets/*/unlink reports:change
POST /dashboards/*/duplicate reports:create
GET /report-folders reports:view
GET /pages reports:view
POST /report-folders/*/restore reports:change
DELETE /report-folders/* reports:delete !delete
GET /report-folders/*/access reports:view
PUT /report-folders/*/access reports:change !access
GET /saved_reports/*/access reports:view
PUT /saved_reports/*/access reports:change !access
DELETE /dashboard-schedules/* reports:change
POST /dashboard-schedules/*/send reports:view !export
GET /dashboard-schedules/*/waiting reports:view
POST /dashboard-schedules/*/confirm reports:change !access !send
POST /saved_reports/*/opens reports:view
GET /report-opens access:view
GET /history/*/* reports:view
GET /history/*/*/* reports:view
POST /history/*/*/*/restore reports:change !delete
GET /addresses reports:view
GET /addresses/* reports:view
PUT /addresses reports:change
POST /exports reports:view !export
GET /exports/* reports:view !export
DELETE /filter-sets/* reports:view
GET /metrics/*/value reports:view
GET /saved_reports/*/run reports:view
GET /saved_reports/*/opens reports:view
POST /saved_reports/*/send reports:view
GET /ontology ontology:view
GET /ontology/export ontology:view
POST /object-types/*/board work:create ontology:view
GET /agreements/summary agreements:view
GET /agreements/*/* agreements:view
GET /agreements/*/versions/* agreements:view
POST /agreements/from-template agreements:create
POST /agreements/from-document/* agreements:create
POST /agreements/upload agreements:create
POST /agreements/*/duplicate agreements:create
POST /agreements/*/save-as-template agreements:create
PUT /agreements/*/recipients agreements:change
PUT /agreements/*/fields agreements:change
POST /agreements/*/request-approval agreements:change
POST /agreements/*/approve agreements:change !approve
POST /agreements/*/reject agreements:change !approve
POST /agreements/*/send agreements:change !send
POST /agreements/*/remind agreements:change !send
POST /agreements/*/void agreements:change !send
POST /agreements/*/extend agreements:change !send
POST /agreements/*/revise agreements:change
POST /agreements/*/my-link never
POST /agreements/*/recipients/*/reassign agreements:change !send
POST /agreements/*/recipients/*/* agreements:change !share
POST /agreement-templates/*/public-link agreements:change !share
DELETE /agreement-templates/*/public-link agreements:change
PUT /rooms/*/share agreements:change !share
DELETE /rooms/*/share agreements:change
GET /rooms/*/activity agreements:view
POST /rooms/*/comments agreements:create !send
GET /org/members/*/leave access:view
POST /org/members/*/leave access:delete !access !delete !bulk
GET /org/members/*/open-work access:view
POST /org/members/*/hand-over access:change !access !bulk
POST /privacy/find privacy:view
POST /privacy/export privacy:view !export
POST /privacy/erase-preview privacy:view
POST /privacy/erase privacy:delete !delete
POST /privacy/requests/*/carry-out privacy:delete !delete !send
POST /privacy/requests/*/refuse privacy:change !send
POST /privacy/restrictions privacy:change
DELETE /privacy/restrictions/* privacy:change
POST /privacy/retention/*/preview privacy:view
GET /privacy/register.csv privacy:view !export
GET /privacy/* privacy:view
POST /duplicates/check any:view
GET /duplicates any:view
GET /duplicates/rules any:view
GET /duplicates/summary any:view
GET /duplicates/merges any:view
PUT /duplicates/rules/* settings:change !settings
POST /duplicates/scan any:change
POST /duplicates/merge-preview any:view
POST /duplicates/merges/*/undo any:change
POST /duplicates/*/dismiss any:change
POST /duplicates/*/reopen any:change
GET /bulk/jobs any:view
GET /bulk/jobs/* any:view
GET /bulk/jobs/*/rejected any:view
PUT /bulk/jobs/*/data any:create
POST /bulk/jobs/*/run any:create !bulk
POST /bulk/jobs/*/cancel any:change
POST /bulk/jobs/*/undo any:delete !delete !bulk
GET /import any:view
GET /import/* any:view
POST /import/analyze any:create
POST /import/*/suggest any:view
POST /import/*/preview any:view
POST /import/*/run any:create !bulk
POST /import/*/rollback any:delete !bulk !delete
POST /mcp free
";
struct Line { methods: Vec<&'static str>, path: Vec<&'static str>, need: Need }
static LINES: LazyLock<Vec<Line>> = LazyLock::new(|| CALLS.lines().filter(|l| !l.is_empty()).map(|l| {
    let mut w = l.split(' '); let (m, p) = (w.next().unwrap(), w.next().unwrap()); let mut need = Need::default();
    for x in w { match x.split_once(':') {
        Some((a, l)) => need.areas.push((a, Level::parse(l).unwrap_or_else(|| panic!("bad level in `{x}`")))),
        None if x == "never" => need.never = true, None if x == "free" => need.areas.push(("free", Level::View)), None => need.acts.push(x.strip_prefix('!').unwrap_or_else(|| panic!("bad word `{x}`"))) } }
    Line { methods: m.split('|').collect(), path: p.split('/').skip(1).collect(), need }
}).collect());

fn count(b: &Value, keys: &[&str]) -> usize { keys.iter().map(|k| b[k].as_array().map_or(0, Vec::len)).sum() }
/// Does this report go out by itself from now on, or to other people than before?
fn mails(b: &Value) -> bool { !matches!(b["every"].as_str(), None | Some("never")) || count(b, &["recipients"]) > 0 || !matches!(b["attach"].as_str(), None | Some("none")) }
/// Does this let more people in?
fn opened(b: &Value) -> bool { !matches!(b["visibility"].as_str(), None | Some("private")) || !matches!(b["everyone"].as_str(), None | Some("none")) }
/// A record type as it is named in a path or body; `{resource}` stands for any.
fn area(r: &str) -> Option<&'static str> { if r.starts_with('{') { Some("any") } else { area_of(r) } }

/// What a call needs. `None`: nobody has said yet, so agents can't make it.
pub fn needs(method: &str, path: &str, query: &str, body: &Value) -> Option<Need> {
    let seg: Vec<&str> = path.trim_matches('/').split('/').collect(); let one = |a: &'static str, l: Level| Need { areas: vec![(a, l)], ..Default::default() };
    let many = |mut n: Need, c: usize| { if c > MANY { n.acts.push("bulk"); } n };
    let dry = body["dry_run"] == true;
    let mut n = match (method, &seg[..]) {
        (_, ["r", r, rest @ ..]) => {
            let a = area(r)?; let own = matches!(*r, "favorites");
            let mut n = match (method, rest) {
                ("GET", ["export"]) => { let mut n = one(a, Level::View); n.acts.push("export"); n } ("GET", ["external", _, _]) => one(a, Level::View), ("PUT", ["external", _, _]) => one(a, Level::Change), ("DELETE", ["external", _, _]) => { let mut n = one(a, Level::Delete); n.acts.push("delete"); n }
                ("GET", [] | [_]) => one(if own || matches!(*r, "teams" | "custom_fields") { "free" } else { a }, Level::View), ("POST", []) => one(a, Level::Create), ("PATCH", [_]) => one(a, Level::Change),
                ("DELETE", [_]) => { let mut n = one(a, Level::Delete); n.acts.push("delete"); n } ("POST", [_, "restore"]) => one(a, Level::Change),
                ("POST", ["values"]) => many(one(a, Level::Change), count(body, &["update"])),
                ("POST", ["bulk"]) => { let gone = count(body, &["delete"]) > 0; let l = if gone { Level::Delete } else if count(body, &["update", "upsert"]) > 0 { Level::Change } else { Level::Create };
                    let mut n = one(a, l); if gone { n.acts.push("delete"); } many(n, count(body, &["create", "update", "upsert", "delete"])) }
                _ => return None,
            };
            if own { return Some(if method == "GET" { n } else { one("any", Level::Change) }); }
            if method != "GET" {
                let all: Vec<&Value> = std::iter::once(body).chain(["create", "update", "upsert"].iter().flat_map(|k| body[*k].as_array().into_iter().flatten())).collect();
                if *r == "payments" || *r == "documents" && all.iter().any(|b| !matches!(b["status"].as_str(), None | Some("draft"))) || *r == "recurring_rules" && all.iter().any(|b| b["template"]["issue"] == true) || *r == "retainers" && all.iter().any(|b| b["auto_invoice"] == true) { n.acts.push("money"); }
                // The same as PUT /rates/people, by the longer way.
                let priced = |keys: &[&str]| all.iter().any(|b| keys.iter().any(|k| !b[*k].is_null()));
                if matches!(*r, "person_rates" | "job_levels") || matches!(*r, "people_profiles" | "project_members") && priced(&["cost_rate", "bill_rate", "discount_pct"]) { n.acts.push("money"); }
                // Letting a document past a limit is an approval, whichever field says so.
                if *r == "documents" && all.iter().any(|b| b["status"] == "approved" || b["allow_over"] == true) { n.acts.push("approve"); }
                if *r == "approval_rules" { n.acts.push("settings"); }
                if *r == "expenses" && all.iter().any(|b| matches!(b["status"].as_str(), Some("approved" | "rejected" | "reimbursed"))) { n.acts.push("approve"); }
                if *r == "recurring_rules" && method != "DELETE" || *r == "saved_reports" && all.iter().any(|b| mails(b)) { n.acts.push("automation"); }
                if matches!(*r, "dashboards" | "saved_reports") && !rest.is_empty() && all.iter().any(|b| opened(b)) { n.acts.push("access"); }
            }
            n
        }
        ("POST", ["items", "batch"]) => { let mut n = one("work", match body["action"].as_str() { Some("delete") => Level::Delete, Some("duplicate") => Level::Create, _ => Level::Change }); if body["action"] == "delete" { n.acts.push("delete"); } many(n, count(body, &["ids"])) }
        ("POST", ["boards", _, "items", "values"]) => many(one("work", Level::Change), count(body, &["update"])),
        ("POST", ["boards", _, "items", "bulk"]) => { let gone = count(body, &["delete"]) > 0; let mut n = one("work", if gone { Level::Delete } else if count(body, &["update", "upsert"]) > 0 { Level::Change } else { Level::Create }); if gone { n.acts.push("delete"); } many(n, count(body, &["create", "update", "upsert", "delete"])) }
        // A file is loaded in the background; running it is what asks. Sent along with the job, it runs at once.
        ("POST", ["bulk", w @ ("jobs" | "import")]) => {
            let q = |k: &str| query.split('&').find_map(|p| p.split_once('=').filter(|(a, _)| *a == k)).map(|p| p.1); let get = |k: &str| if *w == "import" { q(k) } else { body[k].as_str() };
            let a = if get("board_id").is_some() { "work" } else { get("target").or(get("into")).map(|t| t.replace('-', "_").to_lowercase()).and_then(|t| area(&t)).unwrap_or("any") };
            let mut n = one(a, if matches!(get("operation"), None | Some("create")) { Level::Create } else { Level::Change }); if *w == "import" || !body["data"].is_null() { n.acts.push("bulk"); } n }
        // A comment belongs to whatever it is on.
        ("POST", ["updates"]) => one(match body["object_type"].as_str() { None | Some("item" | "items" | "board" | "boards" | "update" | "file") => if body["object_type"].is_null() { "any" } else { "work" }, Some(t) => area(t).unwrap_or("any") }, Level::Create),
        ("POST", ["import", "bundle"]) => if dry { one("any", Level::View) } else { many(one("any", Level::Create), count(body, &["records"])) },
        ("POST", ["duplicates", w @ ("merge" | "merge-certain")]) => { let mut n = one(area(body["resource"].as_str().unwrap_or("{resource}"))?, Level::Delete); n.acts.push("delete"); if *w == "merge-certain" { n.acts.push("bulk"); } n }
        ("POST", ["agreement-templates", _, "bulk-send"]) => { let mut n = one("agreements", Level::Create); if dry { n } else { n.acts.push("send"); many(n, count(body, &["rows"])) } }
        // Descriptions: many at once weigh what each of them does. Agreeing is for people, and so is asking another model to read.
        ("POST", ["context", "many"]) => { let l = body["changes"].as_array().map_or(&[][..], Vec::as_slice); let gone = l.iter().any(|c| c["remove"] == true); let mut n = one("ontology", if gone { Level::Delete } else { Level::Change });
            if gone { n.acts.push("delete"); }
            if l.iter().any(|c| c["certified"] == false) { n.acts.push("approve"); } n.never = l.iter().any(|c| c["certified"] == true); many(n, l.len()) }
        // Showing a system to more people is about access, and taking fields away is removing.
        ("PATCH", ["context", "systems", _]) if body["restricted"] == false => { let mut n = one("ontology", Level::Change); n.acts.push("access"); n }
        ("PATCH", ["context", "outside", _]) if count(body, &["remove_fields"]) > 0 => { let mut n = one("ontology", Level::Delete); n.acts.push("delete"); n }
        ("POST", ["context", "start", "text"]) => { let mut n = one("ontology", Level::Create); n.never = body["assistant"] == true; n }
        // A draft does nothing until it is published; everything else starts running.
        ("POST", ["automations"]) => { let mut n = one("automation", Level::Create); if body["kind"] != "workflow" && body["enabled"] != false { n.acts.push("automation"); } n }
        ("PATCH", ["automations", _]) => { let mut n = one("automation", Level::Change); let quiet = body.as_object().is_none_or(|m| m.iter().all(|(k, v)| matches!(k.as_str(), "draft" | "name" | "description" | "folder") || k == "enabled" && v == false)); if !quiet { n.acts.push("automation"); } n }
        ("POST" | "PATCH", ["alerts"] | ["alerts", _]) => { let mut n = one("automation", if method == "POST" { Level::Create } else { Level::Change }); if seg.last() == Some(&"preview") { return Some(one("automation", Level::View)); }
            if !matches!(body["chat_url"].as_str(), None | Some("")) { n.acts.push("share"); } n }
        // Mail that goes out by itself, and to people outside when it names any.
        ("POST", ["dashboards", _, "schedules"]) | ("PUT", ["dashboard-schedules", _]) => { let mut n = one("reports", if method == "POST" { Level::Create } else { Level::Change }); n.acts.push("export"); if body["enabled"] != false { n.acts.push("automation"); if count(body, &["outside"]) > 0 { n.acts.push("send"); } } n }
        ("POST", ["saved_reports"]) | ("PATCH", ["saved_reports", _]) => { let mut n = one("reports", if method == "POST" { Level::Create } else { Level::Change }); if mails(body) { n.acts.push("automation"); }
        if method == "PATCH" && opened(body) { n.acts.push("access"); } n }
        ("POST", ["report-folders"]) | ("PATCH", ["report-folders", _]) => { let mut n = one("reports", if method == "POST" { Level::Create } else { Level::Change }); if opened(body) { n.acts.push("access"); } n }
        ("POST", ["pages", "batch"]) => { let gone = body["action"] == "delete"; let mut n = one("reports", if gone { Level::Delete } else { Level::Change }); if gone { n.acts.push("delete"); } many(n, count(body, &["items"])) }
        ("PATCH", ["dashboards", _, "parts"]) if opened(body) => { let mut n = one("reports", Level::Change); n.acts.push("access"); n }
        ("POST", ["invoices", "from-work" | "ready"]) if body["over_cap"] == "bill" => { let mut n = one("finance", Level::Create); if seg[1] == "ready" { n.acts.push("bulk"); } n.acts.push("approve"); n }
        ("PATCH", ["forms", _]) => { let mut n = one("work", Level::Change); if body["active"] == true { n.acts.push("share"); } n }
        _ => LINES.iter().find(|l| (l.methods == ["*"] || l.methods.contains(&method)) && l.path.len() == seg.len() && l.path.iter().zip(&seg).all(|(p, s)| *p == "*" || p == s))?.need.clone(),
    };
    // A report as a file leaves the building as surely as an export does.
    if method == "GET" && seg[0] == "reports" && query.split('&').any(|q| q.strip_prefix("format=").is_some_and(|f| f != "json")) { n.acts.push("export"); }
    n.acts.dedup(); Some(n)
}

/// What an event says was done, for the second check that every change passes.
pub fn event_needs(verb: &str, object_type: &str) -> Option<(&'static str, Level)> {
    let level = match verb { "created" | "file_added" | "commented" => Level::Create, "updated" | "archived" | "unarchived" | "restored" | "reordered" | "lines_changed" | "merged" | "unmerged" | "moved" => Level::Change, "deleted" | "file_removed" | "erased" => Level::Delete, _ => return None };
    let area = match object_type {
        "board" | "item" | "group" | "column" | "view" | "form" | "baseline" | "sprint" => "work", "automation" | "webhook" | "alert" => "automation", "member" | "invite" | "bundle" | "team" | "api_token" | "domain" | "directory_group" | "sso_connection" | "scim_token" | "agent" => "access",
        "org" | "security_policy" | "signing_provider" => "settings", "person" | "restriction" => "privacy", "update" | "file" | "favorite" => "any", "bank_line" | "bank_import" | "payment_run" => "finance", t => area_of(t)?,
    };
    // Files and comments change what they hang on, which the engine has checked.
    Some((if matches!(verb, "file_added" | "file_removed" | "commented") { "any" } else { area }, level))
}

// ── ready-made ──
pub struct Template { pub key: &'static str, pub name: &'static str, pub about: &'static str, pub words: &'static str, pub areas: &'static str, pub acts: &'static str, pub days: Option<i64>, pub changes: Option<i64> }
macro_rules! templates { ($($key:literal $name:literal $about:literal $words:literal $areas:literal $acts:literal $days:expr, $changes:expr;)*) => { &[$(Template { key: $key, name: $name, about: $about, words: $words, areas: $areas, acts: $acts, days: $days, changes: $changes }),*] } }
/// `all:level` sets every area first; later words change single ones.
pub static TEMPLATES: &[Template] = templates! {
    "look-only" "Look only" "Reads what you can read and answers questions. Changes nothing." "read safe start question search" "all:view access:none privacy:none settings:none" "" None, Some(0);
    "full" "Full access, like me" "Does everything you can do in the app, without asking. Your password and sign-in stay with you." "everything admin owner all human" "all:delete" "all:yes" Some(90), Some(5000);
    "full-ask" "Full access, asks first" "Does everything you can do, and waits for your yes before anything that is hard to take back." "everything careful approve" "all:delete" "all:ask" Some(90), Some(2000);
    "project-manager" "Project manager" "Plans and updates work, books people, follows budgets and writes status reports. Asks before it writes to clients or deletes." "plan status delivery tasks board schedule" "work:delete projects:delete resourcing:change time:view crm:view finance:view reports:create agreements:view ontology:view automation:view" "delete:ask send:ask share:ask bulk:ask export:yes automation:ask" None, Some(500);
    "consultant" "Consultant" "Keeps your tasks and hours up to date: logs time, comments and moves work along." "time tracking timesheet hours tasks daily member" "work:change projects:view time:change resourcing:view crm:view reports:view ontology:view" "bulk:ask" None, Some(200);
    "time-keeper" "Time and expenses" "Logs hours and expenses and prepares the week. Sees tasks only to know what the time was for." "timesheet hours receipts" "time:change work:view projects:view ontology:view" "" None, Some(100);
    "sales" "Sales" "Looks after companies, contacts and deals, drafts quotes and proposals. Asks before anything is sent." "crm deals pipeline quote proposal follow-up" "crm:change work:change projects:view finance:change agreements:create reports:view time:view ontology:view" "send:ask share:ask bulk:ask" None, Some(300);
    "finance" "Finance, without sending" "Drafts invoices from work, checks what is owed and prepares reminders. A person sends them and records money." "invoice billing receivables bookkeeping accounting" "finance:change crm:view projects:view time:view agreements:view reports:view work:view ontology:view" "money:ask send:no export:ask bulk:ask" None, Some(300);
    "finance-send" "Finance, asks before sending" "Prepares invoices and reminders and sends each one after your yes." "invoice billing receivables reminder chase" "finance:change crm:view projects:view time:view agreements:view reports:view work:view ontology:view" "money:ask send:ask export:ask bulk:ask" None, Some(300);
    "support" "Support" "Answers and files requests on boards, looks up the client, and drafts replies for you to send." "tickets helpdesk service client customer" "work:change crm:view projects:view agreements:view ontology:view" "send:ask bulk:ask" None, Some(300);
    "people" "People" "Follows planning, time off and absences, and keeps boards for hiring and onboarding." "hr hiring onboarding vacation holidays staff" "work:change resourcing:change time:view reports:view projects:view ontology:view" "approve:ask bulk:ask" None, Some(200);
    "resource-planner" "Resource planner" "Finds who is free or overbooked and books people on projects." "capacity planning booking utilisation" "resourcing:delete projects:view work:view time:view crm:view reports:view ontology:view" "delete:yes bulk:ask" None, Some(300);
    "analyst" "Reporting analyst" "Builds reports and dashboards from everything you can see. Changes no records." "analytics dashboard metrics numbers insight kpi" "work:view crm:view projects:view resourcing:view time:view finance:view agreements:view ontology:view reports:change" "export:ask automation:ask" None, Some(100);
    "contracts" "Contracts" "Drafts agreements, checks them before sending and watches renewals. Asks before anything goes out for signature." "legal agreement nda signature renewal" "agreements:change crm:view finance:view projects:view work:create ontology:view" "send:ask share:ask bulk:ask" None, Some(200);
    "data-import" "Data import" "Brings records in from other systems and tidies up duplicates. Asks before large imports. Ends after two weeks." "migration csv migrate move clean dedupe" "work:change crm:delete projects:change resourcing:create time:create finance:create agreements:view ontology:change" "bulk:ask delete:ask" Some(14), Some(20000);
    "automation-builder" "Automation builder" "Designs and tests automations and workflows. You switch them on." "workflow rules no-code" "automation:change work:view crm:view projects:view finance:view time:view agreements:view ontology:view" "automation:ask share:ask" None, Some(100);
    "workspace-setup" "Set up the workspace" "Creates boards, columns, views, fields and templates, and adjusts settings. For the first days, then it ends." "configure onboarding start configuration admin" "work:change projects:change crm:change resourcing:change time:view reports:change ontology:change automation:change settings:change access:view" "settings:ask automation:ask bulk:ask" Some(30), Some(2000);
    "auditor" "Auditor" "Looks at everything, including settings, access and the security log. Changes nothing." "audit security review compliance check log" "all:view" "export:ask" Some(30), Some(0);
    "access-manager" "Access manager" "Reviews who can see what and prepares changes for your yes." "permissions bundles members invite offboarding" "access:change settings:view work:view ontology:view" "access:ask send:ask" Some(90), Some(50);
    "note-taker" "Note taker" "Writes meeting notes and turns decisions into tasks. Can add, not change or delete." "meeting minutes docs summary" "work:create projects:view crm:view ontology:view" "" None, Some(100);
    "web-form" "Intake" "Adds new companies, contacts, deals and tasks from elsewhere. Sees no money and can't change what is there." "lead form capture inbound website" "crm:create work:create ontology:view" "" None, Some(300);
};
impl Template {
    pub fn rules(&self) -> Rules {
        let mut r = Rules { daily_changes: self.changes, ..Default::default() };
        for w in self.areas.split(' ').filter(|w| !w.is_empty()) { let (a, l) = w.split_once(':').unwrap(); let l = Level::parse(l).unwrap(); if a == "all" { for x in AREAS { r.areas.insert(x.0.into(), l); } } else { r.areas.insert(a.into(), l); } }
        for w in self.acts.split(' ').filter(|w| !w.is_empty()) { let (a, s) = w.split_once(':').unwrap(); let s = match s { "yes" => Say::Yes, "ask" => Say::Ask, _ => Say::No }; if a == "all" { for x in ACTS { r.acts.insert(x.0.into(), s); } } else { r.acts.insert(a.into(), s); } }
        r.areas.retain(|_, l| *l != Level::None); r.acts.retain(|_, s| *s != Say::No); r
    }
    pub fn show(&self) -> Value { let r = self.rules(); json!({"key": self.key, "name": self.name, "about": self.about, "expires_in_days": self.days, "rules": r, "words": r.words()}) }
}
pub fn template(key: &str) -> Option<&'static Template> { TEMPLATES.iter().find(|t| t.key == key) }

/// Rights for people, ready to make into a bundle. (key, name, about, search words, grants, reach)
pub const BUNDLES: &[(&str, &str, &str, &str, &str, &str)] = &[
    ("consultant", "Consultant", "Works on the projects they are assigned to and logs time.", "delivery team member staff", "work:write projects:read crm:read time:write resourcing:read ontology:read agreements:read", "assigned"),
    ("contributor", "Contributor", "Adds and changes work, but can't delete it.", "junior editor no delete intern", "work:edit projects:read time:edit", "assigned"),
    ("project-manager", "Project manager", "Runs projects and planning, sees budgets and what was invoiced.", "delivery lead", "work:write projects:write resourcing:write time:write crm:read finance:read agreements:read ontology:read", "team"),
    ("sales", "Sales", "Owns clients and deals, writes quotes and proposals.", "crm account pipeline", "crm:write work:write projects:read finance:edit agreements:write ontology:read", "all"),
    ("account-manager", "Account manager", "Looks after their own clients: records, agreements and what they were invoiced.", "client success customer", "crm:edit projects:read finance:read agreements:edit work:write time:read", "assigned"),
    ("finance", "Finance", "Quotes, invoices, payments and rates.", "bookkeeping accounting billing", "finance:write crm:read projects:read time:read agreements:read work:read ontology:read", "all"),
    ("finance-viewer", "Finance, look only", "Sees invoices and money without changing anything.", "accountant external review", "finance:read crm:read projects:read time:read", "all"),
    ("analyst", "Analyst", "Opens reports on sales, time and money without opening the records behind them.", "analytics numbers reports dashboards", "crm:analytics finance:analytics time:analytics projects:read work:read ontology:read", "all"),
    ("legal", "Legal", "Writes and manages agreements, clauses and rooms.", "contracts", "agreements:write crm:read finance:read work:write", "all"),
    ("people-lead", "People lead", "New people, time off, planning and capacity.", "hr staff hiring onboarding", "onboarding:write time:write resourcing:write work:write projects:read", "all"),
    ("support", "Support", "Works on boards and looks up clients.", "helpdesk service", "work:write crm:read projects:read agreements:read", "all"),
    ("observer", "Observer", "Follows the work without changing it.", "stakeholder sponsor viewer read only", "work:read projects:read crm:read", "team"),
    ("freelancer", "Freelancer", "Only their own projects, tasks and hours.", "contractor external", "work:edit projects:read time:edit", "assigned"),
];

#[cfg(test)]
mod tests {
    use super::*;
    fn need(m: &str, p: &str, b: Value) -> Need { needs(m, p, "", &b).unwrap_or_else(|| panic!("{m} {p}")) }
    #[test]
    fn calls_know_what_they_need() {
        assert_eq!(need("GET", "/r/companies", json!(null)).areas, [("crm", Level::View)]);
        assert_eq!(need("PATCH", "/r/dashboards/x", json!({})).areas, [("reports", Level::Change)]);
        let n = need("POST", "/r/deals/bulk", json!({"create": [], "delete": ["a"]})); assert_eq!((n.areas, n.acts), (vec![("crm", Level::Delete)], vec!["delete"]));
        assert_eq!(need("PATCH", "/r/documents/x", json!({"status": "sent"})).acts, ["money"]); assert!(need("PATCH", "/r/documents/x", json!({"title": "x"})).acts.is_empty());
        assert_eq!(need("POST", "/items/batch", json!({"action": "delete", "ids": vec!["x"; 11]})).acts, ["delete", "bulk"]);
        assert!(need("POST", "/automations", json!({"kind": "workflow"})).acts.is_empty()); assert_eq!(need("PATCH", "/automations/1", json!({"enabled": true})).acts, ["automation"]);
        let many = |l: Value| need("POST", "/context/many", json!({"changes": l})); let a = many(json!([{"ref": "deals", "body": "x"}])); assert_eq!((a.areas, a.acts.len(), a.never), (vec![("ontology", Level::Change)], 0, false)); let a = many(json!([{"id": "x", "remove": true}])); assert_eq!((a.areas, a.acts), (vec![("ontology", Level::Delete)], vec!["delete"]));
        assert!(many(json!([{"ref": "deals", "body": "x"}, {"ref": "deals.value", "certified": true}])).never); assert_eq!(many(json!([{"ref": "deals", "certified": false}])).acts, ["approve"]); assert_eq!(many(json!(vec![json!({"ref": "deals"}); 11])).acts, ["bulk"]); assert!(many(json!("x")).acts.is_empty());
        assert_eq!(need("PATCH", "/context/systems/hr", json!({"restricted": false})).acts, ["access"]); assert!(need("PATCH", "/context/systems/hr", json!({"name": "HR"})).acts.is_empty()); assert_eq!(need("PATCH", "/context/outside/x", json!({"remove_fields": ["a"]})).areas, [("ontology", Level::Delete)]);
        assert!(need("POST", "/context/start/text", json!({"assistant": true})).never && !need("POST", "/context/start/text", json!({"text": "x"})).never);
        assert!(needs("GET", "/nowhere", "", &Value::Null).is_none()); assert!(needs("DELETE", "/r/nothing/1", "", &Value::Null).is_none());
        assert_eq!(needs("GET", "/reports/time", "format=csv", &Value::Null).unwrap().acts, ["export"]);
    }
    #[test]
    fn every_line_names_real_areas_and_acts() {
        for l in LINES.iter() { for (a, _) in &l.need.areas { assert!(matches!(*a, "free" | "any") || AREAS.iter().any(|x| x.0 == *a), "{a}"); } for a in &l.need.acts { assert!(ACTS.iter().any(|x| x.0 == *a), "{a}"); } }
        for r in registry::REGISTRY.iter() { let a = area_of(r.key).unwrap(); assert!(AREAS.iter().any(|x| x.0 == a), "{a}"); }
    }
    /// A tool nobody weighed is refused, so a new one has to be given its rights in `CALLS` before an agent can use it.
    #[test]
    fn every_tool_has_its_rights() {
        let bare: Vec<&str> = crate::tools::TOOLS.iter().filter(|t| t.name != "call_api").filter(|t| { let p: String = t.path.split('/').map(|s| if s.starts_with('{') { "x" } else { s }).collect::<Vec<_>>().join("/"); needs(t.method, &p.replace("/r/x", "/r/companies"), "", &Value::Null).is_none() }).map(|t| t.name).collect();
        assert!(bare.is_empty(), "no rights in CALLS for {bare:?}");
    }
    #[test]
    fn rules_answer_yes_ask_or_why_not() {
        let r = template("finance").unwrap().rules(); let n = need("POST", "/documents/x/send", json!({}));
        assert!(matches!(r.judge(&n), Verdict::No(m) if m.contains("Contact people outside")));
        assert_eq!(template("finance-send").unwrap().rules().judge(&n), Verdict::Ask(vec!["send"]));
        assert_eq!(template("full").unwrap().rules().judge(&n), Verdict::Yes);
        assert!(matches!(template("look-only").unwrap().rules().judge(&need("POST", "/r/companies", json!({}))), Verdict::No(m) if m.contains("but not add to it")));
        assert!(matches!(template("full").unwrap().rules().judge(&need("POST", "/auth/password", json!({}))), Verdict::No(_)));
    }
    #[test]
    fn templates_are_sound() {
        let mut seen = std::collections::HashSet::new();
        for t in TEMPLATES { assert!(seen.insert(t.key), "{}", t.key); let r = t.rules(); r.check().unwrap(); assert!(r.within(&template("full").unwrap().rules()) || r.daily_changes > Some(5000), "{}", t.key); }
        for b in BUNDLES { for g in b.4.split(' ') { let (m, l) = g.split_once(':').unwrap(); assert!(Module::ALL.iter().any(|x| x.key() == m) && matches!(l, "read" | "write" | "edit" | "analytics"), "{g}"); } }
    }
    #[test]
    fn narrower_is_within_and_wider_is_not() {
        let (a, b) = (template("look-only").unwrap().rules(), template("full").unwrap().rules()); assert!(a.within(&b) && !b.within(&a));
        let id = Uuid::nil(); let s = Rules { projects: vec![id], ..b.clone() }; assert!(s.within(&b) && !b.within(&s));
    }
}
