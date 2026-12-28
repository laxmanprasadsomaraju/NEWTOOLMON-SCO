//! Dashboards described as JSON: what one may contain, a check that explains itself, one call to make a whole one,
//! what each widget shows, who may do what with it and who opened it. The web app, the API, MCP and the CLI all use this.
use super::{formulas::{self, Def}, query::Step, drill::{describe, fields_of, kind_of}, fields::{Field, Label, Source}, gallery, linked, saved};
use crate::{business::{reports, util::{Body, org, week_of}}, crud, ctx::{App, Ctx, Tx}, error::{Error, Result, bad, field, not_found}, platform, sqlfilter::Ty};
use axum::{Json, Router, extract::{Path, Query}, http::StatusCode, routing::{delete, get, post}};
use chrono::{Datelike, Duration, NaiveDate};
use keystead_core::{caps::{Access, Module}, registry};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new().route("/dashboards/catalog", get(catalog_h)).route("/dashboards/check", post(check_h)).route("/dashboards/preview", post(preview_h)).route("/dashboards/build", post(build_h)).merge(gallery::routes())
        .route("/dashboards/{id}/definition", get(definition_h).put(redefine_h)).route("/dashboards/{id}/figures", post(figures_h))
        .route("/dashboards/{id}/access", get(access_h).put(set_access_h)).route("/dashboards/{id}/opened", post(opened_h)).route("/dashboards/{id}/opens", get(opens_h))
        .route("/dashboards/{id}/filter-sets", get(sets_h).post(keep_set_h)).route("/filter-sets/{id}", delete(drop_set_h))
}

// ── what a dashboard is made of ──

/// What a widget has to be told.
#[derive(Clone, Copy, PartialEq, Debug)] pub enum Shape { Measure, Records, Report, Goal, Board, MaybeBoard, Planner, Text, Url, Date, Picture }
pub struct Kind { pub key: &'static str, pub label: &'static str, pub about: &'static str, pub shape: Shape, /** Fewest and most groupings. */ pub groups: (usize, usize), pub w: i64, pub h: i64 }
const fn k(key: &'static str, label: &'static str, about: &'static str, shape: Shape, groups: (usize, usize), w: i64, h: i64) -> Kind { Kind { key, label, about, shape, groups, w, h } }
use Shape::*;
pub const KINDS: &[Kind] = &[
    k("number", "Number", "One figure. `compare` adds the change since the period before, `trend` a small line, `target` how far along it is", Measure, (0, 0), 3, 2),
    k("progress", "Progress", "One figure against `target`", Measure, (0, 0), 3, 2), k("gauge", "Gauge", "One figure on a dial that ends at `max` or `target`", Measure, (0, 0), 3, 3), k("bullet", "Target bars", "A bar per group with a mark at `target`", Measure, (1, 1), 6, 3),
    k("battery", "Battery", "Share of the whole in each status", Measure, (1, 1), 4, 2), k("countdown", "Countdown", "Days left until `date`", Date, (0, 0), 3, 2),
    k("bar", "Bar chart", "Compare groups, or a figure over time", Measure, (1, 1), 6, 4), k("hbar", "Ranking", "Groups from most to least, with long names in full", Measure, (1, 1), 6, 4), k("stacked_bar", "Stacked bars", "Groups and what they are made of. Needs two groupings, or several figures", Measure, (2, 2), 6, 4),
    k("grouped_bar", "Bars side by side", "Groups with a bar for each part, to compare the parts. Needs two groupings, or several figures", Measure, (2, 2), 6, 4), k("share_bar", "Stacked to 100%", "What each group is made of, as shares. Needs two groupings", Measure, (2, 2), 6, 4),
    k("histogram", "Histogram", "How many records fall into each step of a number, given in `measure.field`", Measure, (0, 0), 6, 4), k("box", "Box plot", "Per group the middle half of a number, the usual range and what lies far outside", Measure, (1, 1), 6, 4), k("change", "Change", "Each group in this period and in the one before, largest change first", Measure, (1, 1), 6, 4),
    k("line", "Line chart", "A trend, or several side by side", Measure, (1, 2), 6, 4), k("area", "Area chart", "A trend as volume", Measure, (1, 2), 6, 4), k("combo", "Bars with a line", "Bars for the first figure and a line for the second", Measure, (1, 1), 6, 4),
    k("multiples", "Small charts", "One small chart per value of the second grouping, all on the same scale", Measure, (2, 2), 8, 5),
    k("pie", "Pie chart", "Parts of a whole", Measure, (1, 1), 4, 4), k("donut", "Donut chart", "Parts of a whole", Measure, (1, 1), 4, 4), k("treemap", "Treemap", "Parts of a whole when there are many, by one or two groupings", Measure, (1, 2), 6, 4),
    k("funnel", "Funnel", "How much is left at each step", Measure, (1, 1), 5, 4), k("waterfall", "Waterfall", "How gains and losses add up to a total", Measure, (1, 1), 6, 4), k("sankey", "Flow", "What moves from one grouping to the other", Measure, (2, 2), 7, 5),
    k("heatmap", "Heat map", "Two groupings as a grid: the darker, the more", Measure, (2, 2), 7, 4), k("calendar_heat", "Calendar heat", "One square per day of the year. Group by a date per day", Measure, (1, 1), 9, 3), k("radar", "Radar", "Groups around a circle, to compare the shape of one or several series. Best with three to ten groups", Measure, (1, 2), 6, 5), k("scatter", "Scatter chart", "One dot per group: `query` across, `second` up, `third` as size", Measure, (1, 1), 6, 5),
    k("table", "Summary table", "Figures by up to three groupings, or records with the fields you choose when nothing is grouped", Measure, (0, 3), 6, 4), k("pivot", "Pivot table", "Rows by columns with subtotals and totals", Measure, (2, 3), 8, 5),
    k("report", "Business report", "One of the built-in reports, as a chart or a table", Report, (0, 0), 8, 5),
    k("list", "Records", "Rows from a board or any kind of record", Records, (0, 0), 6, 4), k("calendar", "Calendar", "Dated records in a month", Records, (0, 0), 6, 5), k("gantt", "Timeline", "A board's schedule and critical path", Board, (0, 0), 8, 5),
    k("workload", "Workload", "Who has room and who has too much", Planner, (0, 0), 6, 4), k("goal", "Goal", "A goal and its key results", Goal, (0, 0), 4, 3), k("activity", "Activity", "What changed, as it happens", MaybeBoard, (0, 0), 4, 4),
    k("text", "Text", "Notes and headings", Text, (0, 0), 4, 3), k("embed", "Web page", "Another web page, closed off from this one", Url, (0, 0), 6, 5), k("image", "Picture", "A picture somebody uploaded, or one from the web", Shape::Picture, (0, 0), 4, 4),
];
pub fn kind(key: &str) -> Option<&'static Kind> { KINDS.iter().find(|k| k.key == key) }
/// (name, kind, what it does, which widgets take it).
const SETTINGS: &[(&str, &str, &str, &[Shape])] = &[
    ("query", "object", "The question: {source, measures: [{agg, field, label, format, names}], group_by: [{field, bucket, label, names}], filter, having, sort, limit, subtotals, include_subitems}. Short forms work too: measures [\"sum:minutes\", \"count\"], group_by [\"date:month\"]. One figure alone can be `measure`. A summary table without a grouping lists records with the fields in `measures`. Fields of linked records have a dot: company_id.owner_id", &[Measure]),
    ("metric", "text", "Key of a metric your organisation has defined, instead of `query`", &[Measure]), ("metric_group", "text", "One of the metric's groupings, when the widget needs one", &[Measure]),
    ("second", "object", "A second figure over the same source and groupings: {measure, filter, label}. For combo and scatter. Two or three `measures` do the same", &[Measure]), ("third", "object", "A third figure, shown as size in a scatter chart", &[Measure]),
    ("format", "text", "How figures are written: number, money, percent, minutes or hours. Left out, it follows the field", &[Measure]),
    ("target", "number", "The figure to reach", &[Measure, Report]), ("max", "number", "Where a gauge ends", &[Measure]), ("compare", "yes_no", "Also show the period before", &[Measure, Report]), ("trend", "yes_no", "Add a small line of the last periods to a number", &[Measure]),
    ("lines", "list", "Lines across a chart: [{value, label, color}], such as a target or a limit, or {of: average, median, lowest or highest} for one that follows the figures", &[Measure, Report]), ("notes", "list", "Remarks on a chart: [{at, text}], where `at` is the group it belongs to, such as 2026-03", &[Measure]),
    ("report", "object", "{name, group_by, view: chart | table | number, column}. `number` shows the total of `column`. Names are under `reports`", &[Report]),
    ("source", "text", "Where the records come from", &[Records]), ("filter", "object", "Only these records", &[Records]), ("columns", "list", "Fields to show", &[Records]), ("sort", "text", "Field to sort by, `-` in front for largest first", &[Records]), ("limit", "number", "How many rows at most", &[Records, MaybeBoard]),
    ("date_field", "text", "Field that the dashboard's period applies to. Left out, the source's own date", &[Measure, Records]), ("person_field", "text", "Field that the dashboard's people apply to", &[Measure, Records]),
    ("board_id", "text", "Id of a board", &[Board, MaybeBoard]), ("goal_id", "text", "Id of a goal", &[Goal]), ("text", "text", "Plain text, one paragraph per line; `# ` starts a heading", &[Text]), ("content", "object", "Rich text, instead of `text`", &[Text]), ("url", "text", "Address that starts with https://", &[Url, Shape::Picture]), ("file_id", "text", "Id of an uploaded picture, instead of `url`. Upload it with object_type `dashboard` and the dashboard's id, so whoever opens the dashboard sees it", &[Shape::Picture]), ("alt", "text", "What the picture shows, for people who can't see it", &[Shape::Picture]), ("fit", "text", "contain: all of it. cover: fills the widget, edges may be cut", &[Shape::Picture]), ("date", "text", "YYYY-MM-DD", &[Date]), ("label", "text", "What happens on that day, or a caption", &[Date, Measure, Records]),
    ("records", "object", "How the records behind a figure are laid out: {columns: [fields, also linked ones], sort: \"-due,name\", filter}. Left out, a new widget starts with the way you kept last for this table", &[Measure, Report, Records]),
    ("change", "object", "Whether people can change values where it shows records: {on: true, fields: [only these]}. Everybody changes only what they may change anyway. Left out, only those who may change the report itself can", &[Measure, Report, Records]),
    ("look", "object", "How it is drawn: colours, labels, axes, order, names of columns. Its settings are under `look` in this answer", &[Measure, Report, Records]), ("unit", "text", "A word after the figure", &[Measure]),
];
/// Marks a formula worked out on totals among the fields.
const TOTAL: &str = "totals";
const AGGS: &[(&str, &str)] = &[("count", "How many there are"), ("sum", "Total of a number"), ("avg", "Average of a number"), ("median", "Middle value of a number"), ("min", "Lowest number or first date"), ("max", "Highest number or last date"), ("count_distinct", "How many different values")];
pub const BUCKETS: &[&str] = &["day", "week", "month", "quarter", "year"];
pub const PERIODS: &[&str] = &["this_week", "last_week", "this_month", "last_month", "this_quarter", "last_quarter", "this_year", "last_30", "last_90", "next_30", "custom"];
const EVERY: &[i64] = &[0, 1, 5, 15, 30, 60];
const FORMATS: &[&str] = &["number", "money", "percent", "minutes", "hours"];
/// (kind, what it holds, how a choice is written).
const FILTERS: &[(&str, &str, &str)] = &[("period", "A stretch of time", "{\"period\": \"this_month\"} or {\"period\": \"custom\", \"from\": \"…\", \"to\": \"…\"}"), ("person", "People", "[person ids]"), ("record", "Records of one kind, named in `of`, such as projects or companies", "[record ids]"), ("choice", "Values of the field in `field`, such as a status", "[values]")];
/// Without its own list a dashboard has these.
pub fn usual() -> Value { json!([{"key": "period", "kind": "period", "label": "Period"}, {"key": "people", "kind": "person", "label": "People"}, {"key": "project", "kind": "record", "of": "projects", "label": "Project"}]) }

/// What is wrong, where, and what would be right.
pub struct Problem { pub at: String, pub message: String, pub choices: Vec<String> }
impl Problem {
    fn json(&self) -> Value { let mut v = json!({"at": self.at, "message": self.message}); if !self.choices.is_empty() { v["choices"] = json!(self.choices); } v }
    fn said(&self) -> String { format!("{}: {}{}", self.at, self.message, if self.choices.is_empty() { String::new() } else { format!(". Choose from {}", self.choices.join(", ")) }) }
}
#[derive(Default)] struct Notes { found: Vec<Problem> }
impl Notes {
    fn look(&mut self, at: &str, v: &Value, table: &'static [(&'static str, super::look::Takes, &'static str)]) { for w in super::look::check(at, v, table) { let w_key = w.got.as_deref().is_some_and(|g| w.at.ends_with(&format!(".{g}"))); match w.got { Some(g) => self.pick(w.at, &g, if w_key { "setting" } else { "choice" }, &w.from), None => self.say(w.at, w.message) } } }
    fn say(&mut self, at: impl Into<String>, message: impl Into<String>) { self.found.push(Problem { at: at.into(), message: message.into(), choices: vec![] }); }
    fn pick(&mut self, at: impl Into<String>, got: &str, what: &str, from: &[&str]) {
        let near = nearest(got, from).map_or(String::new(), |n| format!(". Did you mean `{n}`?")); let mut choices: Vec<String> = from.iter().map(|s| s.to_string()).collect(); choices.truncate(60);
        self.found.push(Problem { at: at.into(), message: if got.is_empty() { format!("Say which {what}") } else { format!("There is no {what} `{got}`{near}") }, choices });
    }
}
/// The known word closest to what was typed, when it is close enough to be meant.
fn nearest<'a>(got: &str, from: &[&'a str]) -> Option<&'a str> {
    let g = got.to_lowercase(); if g.is_empty() { return None; }
    let far = |a: &str, b: &str| { let b: Vec<char> = b.chars().collect(); let mut row: Vec<usize> = (0..=b.len()).collect(); for (i, x) in a.chars().enumerate() { let mut last = row[0]; row[0] = i + 1; for (j, y) in b.iter().enumerate() { let next = (row[j + 1] + 1).min(row[j] + 1).min(last + (x != *y) as usize); last = row[j + 1]; row[j + 1] = next; } } row[b.len()] };
    from.iter().map(|w| (if w.starts_with(&g) || g.starts_with(w) || w.trim_end_matches("_id") == g { 1 } else { far(&g, w) }, *w)).filter(|(d, w)| *d <= 1 + w.len() / 3).min_by_key(|x| x.0).map(|x| x.1)
}
pub const SOURCES: &[&str] = &["tasks", "projects", "time_entries", "deals", "documents", "expenses", "payments", "companies", "contacts", "activities", "agreements", "obligations", "risks", "project_phases", "bookings", "time_off", "goals", "key_results", "retainers", "budget_targets", "rooms", "document_lines", "products", "onboarding_journeys", "onboarding_steps"];

/// A filter written with letters is kept as what it stands for, the same as one built by clicks. A wrong one stays, for the check to name.
fn in_full(f: &mut Value) { if let Ok(v) = keystead_core::filter::spelled(f) { *f = v; } }
/// Puts short forms into full ones, so everything after this sees one shape.
pub fn spell_out(s: &mut Map<String, Value>) {
    let measure = |m: &mut Value| if let Some(t) = m.as_str() { let (a, f) = t.split_once(':').unwrap_or((t, "")); *m = if f.is_empty() { json!({"agg": a}) } else { json!({"agg": a, "field": f}) }; };
    if let Some(q) = s.get_mut("query").and_then(Value::as_object_mut) {
        for m in q.get_mut("measures").and_then(Value::as_array_mut).into_iter().flatten() { let one = m.as_str().is_some_and(|t| !t.contains(':') && t != "count"); if one { *m = json!({"field": m}); } else { measure(m); } }
        // Whoever knows only one figure reads the first.
        match q.get("measures").map(|m| m.get(0).cloned()) { Some(Some(m)) => { q.insert("measure".into(), m.as_object().map(|m| m.iter().filter(|(k, v)| matches!(k.as_str(), "agg" | "field") && !v.is_null()).map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default()); if q["measure"]["agg"].is_null() { q["measure"] = json!({"agg": "count"}); } } Some(None) => { q.remove("measures"); } None => {} }
        if let Some(m) = q.get_mut("measure") { measure(m); } else { q.insert("measure".into(), json!({"agg": "count"})); }
        for k in ["filter", "having"] { if let Some(f) = q.get_mut(k) { in_full(f); } }
        if let Some(t) = q.get("sort").and_then(Value::as_str) { let l: Vec<&str> = t.split(',').map(str::trim).filter(|x| !x.is_empty()).collect(); let l = json!(l); q.insert("sort".into(), l); }
        if q.get("group_by").is_some_and(|g| g.is_string() || g.is_object()) { let g = q["group_by"].take(); q.insert("group_by".into(), json!([g])); }
        for g in q.get_mut("group_by").and_then(Value::as_array_mut).into_iter().flatten() { if let Some(t) = g.as_str() { let (f, b) = t.split_once(':').unwrap_or((t, "")); *g = if b.is_empty() { json!({"field": f}) } else { json!({"field": f, "bucket": b}) }; } }
    }
    if let Some(f) = s.get_mut("filter") { in_full(f); }
    for k in ["second", "third"] { if let Some(f) = s.get_mut(k).and_then(|x| x.get_mut("filter")) { in_full(f); }
    if let Some(m) = s.get_mut(k).and_then(|x| x.get_mut("measure")) { measure(m); } }
    if let Some(t) = s.remove("text").as_ref().and_then(Value::as_str) {
        let par = |l: &str| { let (head, l) = l.strip_prefix("# ").map_or((false, l), |l| (true, l)); let text = if l.trim().is_empty() { json!([]) } else { json!([{"type": "text", "text": l}]) }; if head { json!({"type": "heading", "attrs": {"level": 2}, "content": text}) } else { json!({"type": "paragraph", "content": text}) } };
        s.entry("content").or_insert_with(|| json!({"type": "doc", "content": t.lines().take(400).map(par).collect::<Vec<_>>()}));
    }
}
/// "a, b and c".
pub fn together(l: &[String]) -> String { match l { [] => String::new(), [a] => a.clone(), [rest @ .., z] => format!("{} and {z}", rest.join(", ")) } }
/// How many figures of one question a kind of widget can show.
pub fn most(kind: &str) -> usize { match kind { "table" => 40, "combo" => 2, "scatter" => 3, "bar" | "hbar" | "stacked_bar" | "grouped_bar" | "share_bar" | "line" | "area" | "multiples" | "radar" => 8, _ => 1 } }
/// What must hold for any widget, however it is saved. `widgets` written record by record are held to this.
fn sane(b: &Body) -> Result<()> {
    if let Some(s) = b.get("settings") { super::records::Records::read("settings.records", &s["records"])?; super::change::read("settings.change", &s["change"])?; }
    if let Some(t) = b.get("type").and_then(Value::as_str) && kind(t).is_none() { let all: Vec<&str> = KINDS.iter().map(|k| k.key).collect(); let mut r = Notes::default(); r.pick("type", t, "kind of widget", &all); return field("type", format!("{}. Choose from {}", r.found[0].message, all.join(", "))); }
    if let Some(s) = b.get("settings") { if !(s.is_object() || s.is_null()) { return field("settings", "Send settings as an object"); }
        if s.to_string().len() > 200_000 { return field("settings", "That widget holds too much"); }
        super::look::must("settings.look", &s["look"], super::look::LOOK)?;
        if s["query"].is_object() && s["query"]["source"].is_string() { let mut m = s.as_object().unwrap().clone(); spell_out(&mut m); for k in ["filter", "having"] { keystead_core::filter::spelled(&m["query"][k]).map_err(|e| Error::Field { field: "settings".into(), message: format!("query.{k}: {e}") })?; } serde_json::from_value::<super::query::Query>(m["query"].clone()).map_err(|e| Error::Field { field: "settings".into(), message: format!("The question isn't valid: {e}") })?; } }
    Ok(())
}

pub struct Checked { pub head: Map<String, Value>, pub widgets: Vec<Value>, pub problems: Vec<Problem> }
/// Drops the settings a kind of widget has no use for, and groupings it can't show.
pub fn fitting(to: &str, s: &mut Value) {
    let Some(k) = kind(to) else { return }; if let Some(m) = s.as_object_mut() { m.retain(|n, _| matches!(n.as_str(), "reach" | "color" | "unit" | "filters") || SETTINGS.iter().any(|x| x.0 == n && x.3.contains(&k.shape))); }
    let many = s["query"]["measures"].as_array().map_or(1, |m| m.len().min(most(to))); if let Some(g) = s.pointer_mut("/query/group_by").and_then(Value::as_array_mut) { g.truncate(if many > 1 && to != "table" { 1 } else { k.groups.1 }); }
    if let Some(m) = s.pointer_mut("/query/measures").and_then(Value::as_array_mut) { m.truncate(most(to)); }
}
/// Reads a definition, fills in what may be left out (sizes, places, titles) and tries every widget as the reader.
pub async fn check(tx: &mut Tx, spec: &Value) -> Result<Checked> {
    let mut r = Notes::default(); let Some(spec) = spec.as_object() else { return field("definition", "Send the dashboard as an object: {name, filters, widgets}") };
    const HEAD: &[&str] = &["name", "description", "workspace_id", "visibility", "everyone", "filters", "start_with", "widgets", "template", "icon", "refresh", "look"];
    for k in spec.keys().filter(|k| !HEAD.contains(&k.as_str())) { r.pick(k.as_str(), k, "setting", HEAD); }
    let mut head: Map<String, Value> = spec.iter().filter(|(k, v)| matches!(k.as_str(), "name" | "description" | "workspace_id" | "visibility" | "everyone") && !v.is_null()).map(|(k, v)| (k.clone(), v.clone())).collect();
    if head.get("name").and_then(Value::as_str).is_none_or(|n| n.trim().is_empty()) { r.say("name", "Give the dashboard a name"); }
    let mut settings = Map::new(); let mut keys: Vec<(String, String)> = vec![];
    if let Some(list) = spec.get("filters").filter(|f| !f.is_null()) {
        let Some(list) = list.as_array() else { return field("filters", "Send filters as a list: [{key, kind, label}]") };
        if list.len() > 20 { r.say("filters", "Use at most 20 filters"); }
        for (i, f) in list.iter().enumerate() {
            let at = format!("filters[{i}]"); let kinds: Vec<&str> = FILTERS.iter().map(|f| f.0).collect(); let kind = f["kind"].as_str().unwrap_or_default(); let key = f["key"].as_str().unwrap_or_default();
            if !kinds.contains(&kind) { r.pick(format!("{at}.kind"), kind, "kind of filter", &kinds); }
            if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') { r.say(format!("{at}.key"), "Give each filter a short key of letters, digits and _"); } else if keys.iter().any(|k| k.0 == key) { r.say(format!("{at}.key"), format!("`{key}` is used twice")); }
            if kind == "record" { let of = f["of"].as_str().unwrap_or_default(); if registry::title_of(of).is_none() { r.pick(format!("{at}.of"), of, "kind of record", SOURCES); } }
            if !(f["about"].is_null() || f["about"].as_str().is_some_and(|t| t.chars().count() <= 300)) { r.say(format!("{at}.about"), "Explain the filter in up to 300 characters"); }
            if !(f["locked"].is_null() || f["locked"].is_boolean()) { r.say(format!("{at}.locked"), "true or false: readers see the value from start_with and can't change it"); }
            if kind == "choice" && f["field"].as_str().is_none_or(str::is_empty) { r.say(format!("{at}.field"), "Say which field the choices are of, such as status"); }
            keys.push((key.into(), kind.into()));
        }
        settings.insert("controls".into(), json!(list));
    } else { keys = usual().as_array().unwrap().iter().map(|f| (f["key"].as_str().unwrap().to_string(), f["kind"].as_str().unwrap().to_string())).collect(); }
    if let Some(v) = spec.get("start_with").filter(|v| !v.is_null()) {
        if let Some(p) = v["period"].as_str() && !PERIODS.contains(&p) { r.pick("start_with.period", p, "period", PERIODS); }
        let known: Vec<&str> = ["period", "from", "to", "users", "project_id", "more", "tables"].into_iter().chain(keys.iter().map(|k| k.0.as_str())).collect(); let mut start = Map::new(); let mut more = Map::new();
        for (k, x) in v.as_object().into_iter().flatten() { if !known.contains(&k.as_str()) { r.pick(format!("start_with.{k}"), k, "filter", &known); } else if matches!(k.as_str(), "period" | "from" | "to" | "users" | "project_id" | "more" | "tables") { start.insert(k.clone(), x.clone()); } else { match k.as_str() { "people" => start.insert("users".into(), x.clone()), "project" => start.insert("project_id".into(), x[0].clone()), _ => more.insert(k.clone(), x.clone()) }; } }
        if !more.is_empty() { start.insert("more".into(), more.into()); } settings.insert("filters".into(), start.into());
    }
    if let Some(l) = spec.get("look") { r.look("look", l, super::look::PAGE); }
    if spec.get("refresh").is_some_and(|v| !v.is_null() && !v.as_i64().is_some_and(|n| EVERY.contains(&n))) { r.say("refresh", "Refresh every 0, 1, 5, 15, 30 or 60 minutes; 0 is only by hand"); }
    for k in ["icon", "refresh", "look"] { if let Some(v) = spec.get(k).filter(|v| !v.is_null()) { settings.insert(k.into(), v.clone()); } }
    head.insert("settings".into(), settings.into());

    let list = spec.get("widgets").cloned().unwrap_or_else(|| json!([])); let Some(list) = list.as_array() else { return field("widgets", "Send widgets as a list") };
    if list.len() > 60 { r.say("widgets", "Use at most 60 widgets on one dashboard"); }
    let mut widgets = vec![]; let all: Vec<&str> = KINDS.iter().map(|k| k.key).collect();
    for (i, w) in list.iter().take(60).enumerate() {
        let at = format!("widgets[{i}]"); if linked::is_link(&w["settings"]) { widgets.push(check_link(tx, &mut r, &at, w, &keys, spec.get("filters").filter(|f| f.is_array()).unwrap_or(&usual())).await?); continue; }
        const PARTS: &[&str] = &["type", "title", "settings", "filters", "x", "y", "w", "h", "id"];
        for k in w.as_object().into_iter().flat_map(|m| m.keys()).filter(|k| !PARTS.contains(&k.as_str())) { r.pick(format!("{at}.{k}"), k, "part of a widget", PARTS); }
        let t = w["type"].as_str().unwrap_or_default(); let Some(kd) = kind(t) else { r.pick(format!("{at}.type"), t, "kind of widget", &all); continue };
        let mut s = w["settings"].as_object().cloned().unwrap_or_default(); let before = r.found.len(); spell_out(&mut s);
        let takes: Vec<&str> = SETTINGS.iter().filter(|x| x.3.contains(&kd.shape)).map(|x| x.0).chain(["reach", "color", "unit"]).collect();
        for k in s.keys().filter(|k| !takes.contains(&k.as_str())) { r.pick(format!("{at}.settings.{k}"), k, &format!("setting of a {t} widget"), &takes); }
        if let Some(f) = s.get("format").and_then(Value::as_str) && !FORMATS.contains(&f) { r.pick(format!("{at}.settings.format"), f, "format", FORMATS); }
        if let Some(l) = s.get("look") { r.look(&format!("{at}.settings.look"), l, super::look::LOOK); }
        // Which filters reach this widget, and through which field.
        if let Some(f) = w.get("filters").and_then(Value::as_object) { for (k, v) in f { if !keys.iter().any(|x| x.0 == *k) { let known: Vec<&str> = keys.iter().map(|k| k.0.as_str()).collect(); r.pick(format!("{at}.filters.{k}"), k, "filter on this dashboard", &known); }
            if !(v.is_string() || *v == json!(false)) { r.say(format!("{at}.filters.{k}"), "Name the field it applies to, or false to leave this widget out"); } } s.insert("reach".into(), json!(f)); }
        check_widget(tx, &mut r, &at, kd, &s).await?;
        if r.found.len() == before {
            // It reads well: try it, so nobody finds out later that it doesn't work.
            sqlx::query("savepoint trying").execute(&mut *tx.c).await?;
            if let Err(e) = answer(tx, kd, &s, &json!({}), spec.get("filters").filter(|f| f.is_array()).unwrap_or(&usual()), true, &Value::Null).await { if e.parts().0.is_server_error() { return Err(e); } sqlx::query("rollback to savepoint trying").execute(&mut *tx.c).await?; r.say(format!("{at}.settings"), e.parts().2); }
        }
        let size = |k: &str, d: i64, hi: i64| w[k].as_i64().unwrap_or(d).clamp(1, hi);
        widgets.push(json!({"type": t, "title": w["title"].as_str().unwrap_or(if kd.shape == Text { "" } else { kd.label }), "settings": s, "x": w["x"], "y": w["y"], "w": size("w", kd.w, 12), "h": size("h", kd.h, 40)}));
    }
    place(&mut widgets); Ok(Checked { head, widgets, problems: r.found })
}
/// A saved report on the dashboard: it exists, may be opened and works here. One that was there before stays, also when this reader can't open it.
async fn check_link(tx: &mut Tx, r: &mut Notes, at: &str, w: &Value, keys: &[(String, String)], controls: &Value) -> Result<Value> {
    for k in w["settings"].as_object().into_iter().flat_map(|m| m.keys()).filter(|k| !matches!(k.as_str(), "report_id" | "reach")) { r.say(format!("{at}.settings.{k}"), "A linked report has no settings of its own here. Change the report, or add it as a copy"); }
    let mut set = json!({"report_id": w["settings"]["report_id"]}); let reach = if w["filters"].is_object() { &w["filters"] } else { &w["settings"]["reach"] };
    for (k, v) in reach.as_object().into_iter().flatten() { if !keys.iter().any(|x| x.0 == *k) { let known: Vec<&str> = keys.iter().map(|k| k.0.as_str()).collect(); r.pick(format!("{at}.filters.{k}"), k, "filter on this dashboard", &known); }
        if !(v.is_string() || *v == json!(false)) { r.say(format!("{at}.filters.{k}"), "Name the field it applies to, or false to leave this widget out"); } } if reach.is_object() { set["reach"] = reach.clone(); }
    let mut shown = json!({"type": w["type"], "title": w["title"], "settings": set}); linked::real(tx, &mut shown).await?; let k = kind(shown["type"].as_str().unwrap_or_default());
    if linked::gone(&shown) { if w["id"].is_null() { r.say(format!("{at}.settings.report_id"), linked::GONE); } } else if let (Some(k), Some(s)) = (k, shown["settings"].as_object()) {
        let mut s = s.clone(); spell_out(&mut s); sqlx::query("savepoint trying").execute(&mut *tx.c).await?;
        if let Err(e) = answer(tx, k, &s, &json!({}), controls, true, &Value::Null).await { if e.parts().0.is_server_error() { return Err(e); } sqlx::query("rollback to savepoint trying").execute(&mut *tx.c).await?; r.say(format!("{at}.settings"), e.parts().2); }
    }
    let size = |n: &str, d: i64, hi: i64| w[n].as_i64().unwrap_or(d).clamp(1, hi); Ok(json!({"type": k.map_or("table", |k| k.key), "title": w["title"], "settings": set, "x": w["x"], "y": w["y"], "w": size("w", k.map_or(6, |k| k.w), 12), "h": size("h", k.map_or(4, |k| k.h), 40)}))
}
/// Widgets without a place go left to right, then down.
pub fn place(widgets: &mut [Value]) {
    let n = |v: &Value| v.as_i64(); let mut top = widgets.iter().filter_map(|w| Some(n(&w["y"])? + n(&w["h"])?)).max().unwrap_or(0); let (mut x, mut row) = (0, 0);
    for w in widgets.iter_mut() {
        let (wide, high) = (n(&w["w"]).unwrap(), n(&w["h"]).unwrap());
        if let (Some(a), Some(b)) = (n(&w["x"]), n(&w["y"])) { w["x"] = a.clamp(0, 12 - wide).into(); w["y"] = b.max(0).into(); continue; }
        if x + wide > 12 { x = 0; top += row; row = 0; }
        w["x"] = x.into(); w["y"] = top.into(); x += wide; row = row.max(high);
    }
}
/// The full form of widgets written in short forms, for whoever draws them without making them first.
pub fn full(widgets: &mut [Value]) { for w in widgets { if let Some(s) = w["settings"].as_object_mut() { spell_out(s); }
    if let Some(f) = w.as_object_mut().and_then(|m| m.remove("filters")) { w["settings"]["reach"] = f; } } }
async fn check_widget(tx: &mut Tx, r: &mut Notes, at: &str, k: &Kind, s: &Map<String, Value>) -> Result<()> {
    let text = |k: &str| s.get(k).and_then(Value::as_str).unwrap_or_default();
    match k.shape {
        Measure if s.contains_key("metric") => { let key = text("metric"); let all: Vec<String> = sqlx::query_scalar("select key from metrics where deleted_at is null order by key").fetch_all(&mut *tx.c).await?; if !all.iter().any(|x| x == key) { r.pick(format!("{at}.settings.metric"), key, "metric", &all.iter().map(String::as_str).collect::<Vec<_>>()); } else if k.groups.0 > 0 && text("metric_group").is_empty() { r.say(format!("{at}.settings.metric_group"), "This widget needs something to group by"); } }
        Measure => {
            let q = &s.get("query").cloned().unwrap_or_default(); let src = q["source"].as_str().unwrap_or_default(); let at = format!("{at}.settings.query");
            let Some(fields) = source(tx, r, &format!("{at}.source"), src, &names_in(&json!(s)), &formulas::within(&json!(s))).await? else { return Ok(()) };
            // Those that add up by themselves can be shown and nothing else.
            let (totals, fields): (Vec<_>, Vec<_>) = fields.into_iter().partition(|f| f.1.format == Some(TOTAL)); let total = |n: &str| totals.iter().any(|f| f.0 == n);
            if q["formulas"].is_array() { match serde_json::from_value::<Vec<Def>>(q["formulas"].clone()).map_err(|e| e.to_string()).and_then(|l| formulas::sound(&l).map(|_| l)) { Err(m) => r.say(format!("{at}.formulas"), m), Ok(l) => for (i, m) in formulas::check::wrong(tx, src, &l).await? { r.say(format!("{at}.formulas[{i}].formula"), format!("{}: {m}", l[i].called())); } } }
            let names: Vec<&str> = fields.iter().map(|f| f.0.as_str()).collect(); let find = |n: &str| fields.iter().find(|f| f.0 == n).map(|f| &f.1);
            let several = q["measures"].as_array().filter(|l| !l.is_empty()); let many = several.map_or(1, Vec::len); let first: Vec<(String, &Value)> = several.map_or_else(|| vec![(format!("{at}.measure"), &q["measure"])], |l| l.iter().enumerate().map(|(i, m)| (format!("{at}.measures[{i}]"), m)).collect());
            if many > most(k.key) { r.say(format!("{at}.measures"), if most(k.key) == 1 { format!("A {} widget shows one figure, not {many}", k.key) } else { format!("A {} widget shows up to {} figures, not {many}", k.key, most(k.key)) }); }
            for (at, m) in first.into_iter().chain(["second", "third"].into_iter().filter_map(|k| s.get(k).map(|x| (format!("{}.{k}.measure", at.trim_end_matches(".query")), &x["measure"])))) {
                if let Some(f) = m["field"].as_str().filter(|f| total(f)) { if !(m["agg"].is_null() || m["agg"] == "formula") { r.say(format!("{at}.agg"), format!("`{f}` is worked out on totals already. Leave `agg` out")); } continue; }
                if several.is_some() && m["agg"].is_null() { let f = m["field"].as_str().unwrap_or_default(); if find(f).is_none() { r.pick(format!("{at}.field"), f, &format!("field of `{src}`"), &names); } continue; } let agg = m["agg"].as_str().unwrap_or_default(); let aggs: Vec<&str> = AGGS.iter().map(|a| a.0).collect(); if !aggs.contains(&agg) { r.pick(format!("{at}.agg"), agg, "way to measure", &aggs); continue; }
                if agg == "count" && m["field"].is_null() { continue; } let f = m["field"].as_str().unwrap_or_default(); let numbers: Vec<&str> = fields.iter().filter(|(_, f)| match agg { "min" | "max" => matches!(f.target.ty, Ty::Num | Ty::Date | Ty::Datetime), "count_distinct" => f.target.ty != Ty::List, "count" => true, _ => f.target.ty == Ty::Num }).map(|f| f.0.as_str()).collect();
                if find(f).is_none() { r.pick(format!("{at}.field"), f, &format!("field of `{src}`"), &numbers); } else if !numbers.contains(&f) { r.found.push(Problem { at: format!("{at}.field"), message: format!("`{f}` can't be measured with {agg}"), choices: numbers.iter().map(|s| s.to_string()).collect() }); }
            }
            if matches!(k.key, "histogram" | "box") && q["measure"]["field"].as_str().is_none_or(str::is_empty) { r.say(format!("{at}.measure"), "Name the number whose values to spread out: \"median:minutes\""); }
            let groups = q["group_by"].as_array().cloned().unwrap_or_default();
            // Figures side by side stand where the parts of a second grouping would.
            let side = many > 1 && groups.len() == 1 && matches!(k.key, "stacked_bar" | "grouped_bar" | "share_bar" | "multiples"); if many > 1 && groups.len() > 1 && k.key != "table" { r.say(format!("{at}.group_by"), "With several figures there is room for one grouping. A table takes up to three"); }
            if !side && groups.len() < k.groups.0 || groups.len() > k.groups.1 { r.say(format!("{at}.group_by"), match k.groups { (0, 0) => format!("A {} widget shows one figure and takes no grouping", k.key), (a, b) if a == b => format!("A {} widget needs {a} grouping{}, not {}", k.key, if a == 1 { "" } else { "s" }, groups.len()), (a, b) => format!("A {} widget needs {a} to {b} groupings, not {}", k.key, groups.len()) }); }
            for (i, g) in groups.iter().enumerate() {
                let (at, n) = (format!("{at}.group_by[{i}]"), g["field"].as_str().unwrap_or_default());
                match find(n) { None if total(n) => r.say(format!("{at}.field"), format!("`{n}` is worked out on totals, so nothing can be grouped by it")), None => r.pick(format!("{at}.field"), n, &format!("field of `{src}`"), &names), Some(f) => if let Some(b) = g["bucket"].as_str() { if !BUCKETS.contains(&b) { r.pick(format!("{at}.bucket"), b, "period", BUCKETS); } else if !matches!(f.target.ty, Ty::Date | Ty::Datetime) { r.say(format!("{at}.bucket"), format!("`{n}` isn't a date, so it can't be grouped by {b}")); } } }
            }
            if k.key == "scatter" && many < 2 && !s.contains_key("second") { r.say(format!("{}.second", at.trim_end_matches(".query")), "A scatter chart needs a second figure, in `measures` or as {\"measure\": \"sum:…\"}"); }
        }
        Records => { if let Some(fields) = source(tx, r, &format!("{at}.settings.source"), text("source"), &names_in(&json!(s)), &formulas::within(&json!(s))).await? { let names: Vec<&str> = fields.iter().map(|f| f.0.as_str()).collect(); for (i, c) in s.get("columns").and_then(Value::as_array).into_iter().flatten().enumerate() { let c = c.as_str().unwrap_or_default(); if !names.contains(&c) { r.pick(format!("{at}.settings.columns[{i}]"), c, &format!("field of `{}`", text("source")), &names); } } } }
        Report => { let d = s.get("report").cloned().unwrap_or_default(); let n = d["name"].as_str().unwrap_or_default(); let all = reports::readable(tx);
            match all.iter().find(|x| x.0 == n) { None => r.pick(format!("{at}.settings.report.name"), n, "report you can open", &all.iter().map(|x| x.0).collect::<Vec<_>>()), Some(x) => if let Some(g) = d["group_by"].as_str() && !x.2.contains(&g) { r.pick(format!("{at}.settings.report.group_by"), g, "grouping of this report", x.2); } }
            if let Some(v) = d["view"].as_str() && !["chart", "table", "number"].contains(&v) { r.pick(format!("{at}.settings.report.view"), v, "view", &["chart", "table", "number"]); }
            if d["view"] == "number" && !d["column"].is_string() { r.say(format!("{at}.settings.report.column"), "Say which column's total to show"); } }
        Goal | Board => { let (k, table) = if k.shape == Goal { ("goal_id", "goals") } else { ("board_id", "boards") }; let ok = match text(k).parse::<Uuid>() { Ok(id) => crud::check_ref(tx, table, id).await?, _ => false }; if !ok { r.say(format!("{at}.settings.{k}"), format!("Give the id of one of the {table} you can see")); } }
        Url => if !text("url").starts_with("https://") { r.say(format!("{at}.settings.url"), "Give an address that starts with https://"); },
        Shape::Picture => { let file = text("file_id"); if !file.is_empty() { let ok = match file.parse() { Ok(i) => crate::boards::files::may_open(tx, i).await?, Err(_) => false }; if !ok { r.say(format!("{at}.settings.file_id"), "Give the id of a picture you may open"); } } else if !text("url").starts_with("https://") { r.say(format!("{at}.settings.url"), "Upload a picture and give its `file_id`, or an address that starts with https://"); }
        if !matches!(text("fit"), "" | "contain" | "cover") { r.pick(format!("{at}.settings.fit"), text("fit"), "way to fit", &["contain", "cover"]); } }
        Date if text("date").parse::<NaiveDate>().is_err() => r.say(format!("{at}.settings.date"), "Give the date as YYYY-MM-DD"),
        _ => {}
    }
    Ok(())
}
/// The table a widget asks.
pub fn source_of(s: &Map<String, Value>) -> Option<&str> { s.get("query").and_then(|q| q["source"].as_str()).or(s.get("source").and_then(Value::as_str)) }
/// Every word in some settings that could name a field, so that only the computed columns among them are worked out.
pub fn names_in(v: &Value) -> Vec<String> {
    match v { Value::String(s) => s.trim_start_matches('-').split(':').map(String::from).collect(), Value::Array(a) => a.iter().flat_map(names_in).collect(), Value::Object(m) => m.values().flat_map(names_in).collect(), _ => vec![] }
}
/// The source's fields, or a problem when it doesn't exist or isn't open to the reader.
async fn source(tx: &mut Tx, r: &mut Notes, at: &str, name: &str, also: &[String], own: &[Def]) -> Result<Option<Vec<(String, Field)>>> {
    if name.is_empty() || !(name.starts_with("board:") || name == "tasks" || registry::get(name).is_some()) { r.pick(at, name, "source", SOURCES); return Ok(None); }
    match Source::whole_with(tx, name, also, own).await { Ok(s) => { let mut l = fields_of(tx, &s).await?; l.extend(s.worked.names.iter().filter(|k| s.worked.total(&format!("{}{}", formulas::WITHIN, k.0))).map(|(k, n)| (format!("{}{k}", formulas::WITHIN), Field { name: n.clone(), target: crate::sqlfilter::Target { expr: String::new(), ty: Ty::Num }, label: Label::None, format: Some(TOTAL) }))); Ok(Some(l)) }, Err(e) if !e.parts().0.is_server_error() => { r.say(at, e.parts().2); Ok(None) } Err(e) => Err(e) }
}

// ── filters: which field of a widget each one applies to ──

/// The source's own business date, or when the record was made. `defaultDate` in the web app gives the same answer.
pub fn date_of(fields: &[(String, Field)]) -> Option<&str> {
    let dates: Vec<&str> = fields.iter().filter(|f| kind_of(&f.1) == "date" && !f.0.starts_with(formulas::WITHIN)).map(|f| f.0.as_str()).collect();
    ["date", "issue_date", "starts_at", "start_date", "due_date", "expected_close", "due", "timeline"].iter().find(|k| dates.contains(k)).copied().or_else(|| dates.iter().find(|k| !matches!(**k, "created_at" | "updated_at")).copied()).or_else(|| dates.iter().find(|k| **k == "created_at").copied())
}
pub fn person_of(fields: &[(String, Field)]) -> Option<&str> {
    let people: Vec<&str> = fields.iter().filter(|f| matches!(f.1.label, Label::People) || matches!(&f.1.label, Label::Row(t) if t == "users")).map(|f| f.0.as_str()).collect();
    ["assignee", "user_id", "owner_id", "manager_id"].iter().find(|k| people.contains(k)).copied().or_else(|| people.iter().find(|k| **k != "created_by").copied()).or(people.first().copied())
}
/// The field of a source that says the same as a field of another: the same client, the same person, the same date.
fn twin(x: &Field, src: &str, fields: &[(String, Field)]) -> Option<String> {
    match &x.label {
        Label::Row(t) if t == src => Some("id".into()), Label::Row(t) => fields.iter().find(|f| matches!(&f.1.label, Label::Row(o) if o == t)).map(|f| f.0.clone()), Label::People => person_of(fields).map(Into::into),
        _ if matches!(x.target.ty, Ty::Date | Ty::Datetime) => date_of(fields).map(Into::into), _ => None,
    }
}
/// What was chosen for a filter, from the shape the web app keeps in the address.
pub fn chosen<'a>(c: &Value, f: &'a Value) -> Option<&'a Value> {
    let key = c["key"].as_str()?; let v = match key { "period" => return f["period"].is_string().then_some(f), "people" => &f["users"], "project" if f["project_id"].is_string() => &f["project_id"], _ => &f["more"][key] };
    (!v.is_null() && v.as_array().is_none_or(|a| !a.is_empty()) && v.as_str().is_none_or(|s| !s.is_empty())).then_some(v)
}
/// What a widget shows, as a table, with the filters that reached it and those that couldn't. `None` in `data`: only the app draws it.
/// `me` in a filter stands for whoever is reading, so one dashboard shows each person their own.
pub fn mine(f: &Value, me: Option<Uuid>) -> Value {
    let mut f = f.clone(); let put = |v: &mut Value| if let Some(l) = v.as_array_mut() { for x in l.iter_mut().filter(|x| **x == "me") { *x = json!(me); } };
    put(&mut f["users"]); if let Some(m) = f["more"].as_object_mut() { m.values_mut().for_each(put); } f
}
pub async fn answer(tx: &mut Tx, k: &Kind, s: &Map<String, Value>, f: &Value, controls: &Value, trying: bool, within: &Value) -> Result<Value> {
    let f = &if f.is_object() { mine(f, tx.who.user) } else { f.clone() };
    if matches!(k.shape, Text | Url | Shape::Picture | Date | Planner | Board | MaybeBoard) { return Ok(json!({"data": null, "settings": s})); }
    if k.shape == Goal { let id = s.get("goal_id").and_then(Value::as_str).and_then(|i| i.parse().ok()).ok_or_else(|| Error::Bad("Choose a goal".into()))?; let g = crud::fetch(tx, crud::resource("goals")?, id).await?; let kr: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('name', name, 'kind', kind, 'start', start_value, 'target', target_value, 'current', current_value) from key_results where goal_id = $1 and deleted_at is null order by created_at").bind(id).fetch_all(&mut *tx.c).await?; return Ok(json!({"data": {"goal": g, "key_results": kr}})); }
    let o = org(tx).await?; let (mut with, mut used, mut left) = (vec![], vec![], vec![]); let (mut span, mut who) = (None, reports::Only::default());
    let reach = s.get("reach").cloned().unwrap_or_default(); let mut settings = Value::Object(s.clone());
    let src = s.get("query").and_then(|q| q["source"].as_str()).or(s.get("source").and_then(Value::as_str)).unwrap_or_default().to_string();
    let metric: Option<Value> = match s.get("metric").and_then(Value::as_str) { Some(m) => Some(sqlx::query_scalar("select to_jsonb(m) from metrics m where key = $1 and deleted_at is null").bind(m).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Metric"))?), None => None };
    let src = metric.as_ref().and_then(|m| m["source"].as_str()).map_or(src, String::from);
    if let Some(m) = &metric { let g = s.get("metric_group").and_then(Value::as_str); settings["query"] = json!({"source": src, "measure": m["measure"], "filter": m["filter"], "group_by": g.into_iter().map(|g| { let (f, b) = g.split_once(':').unwrap_or((g, "")); if b.is_empty() { json!({"field": f}) } else { json!({"field": f, "bucket": b}) } }).collect::<Vec<_>>()}); }
    let fields = if k.shape == Report { vec![] } else { 
        // A filter can go by a formula kept for the table that the widget itself doesn't use.
        let mut asked = names_in(&settings); asked.extend(controls.as_array().into_iter().flatten().filter(|c| c["source"].as_str().is_none_or(|o| o == src)).filter_map(|c| c["field"].as_str().map(String::from)));
        let s = Source::open_with(tx, &src, &asked, &[], &formulas::within(&settings)).await?; fields_of(tx, &s).await?
    };
    for c in controls.as_array().into_iter().flatten() {
        let Some(v) = chosen(c, f) else { continue }; let key = c["key"].as_str().unwrap_or_default(); let ids: Vec<Value> = v.as_array().cloned().unwrap_or_else(|| vec![v.clone()]);
        if k.shape == Report {
            // A built-in report takes a period, one person, one project and one client.
            let one = || (ids.len() == 1).then(|| ids[0].as_str()?.parse::<Uuid>().ok()).flatten(); let left_out = reach[key] == json!(false);
            let took = !left_out && match (c["kind"].as_str(), c["of"].as_str()) { (Some("period"), _) => { span = saved::span(v, o.today, o.week_start); span.is_some() } (Some("person"), _) => { who.user = one(); who.user.is_some() } (Some("record"), Some("projects")) => { who.project = one(); who.project.is_some() } (Some("record"), Some("companies")) => { who.company = one(); who.company.is_some() } _ => false };
            if took { used.push(json!({"key": key})); } else { left.push(key.to_string()); } continue;
        }
        let at = match super::filters::lands(c, &reach, s, &src, &fields) { Some(a) => Some(a.to_string()), None if reach[key].is_null() => super::filters::through(tx, &src, c).await?, None => None }; let Some(at) = at else { left.push(key.to_string()); continue }; let at = at.as_str();
        if c["kind"] == "period" { let Some((a, z)) = saved::span(v, o.today, o.week_start) else { continue }; with.push(json!({"field": at, "op": "between", "value": [a, if fields.iter().any(|f| f.0 == at && f.1.target.ty == Ty::Datetime) { json!(format!("{z}T23:59:59Z")) } else { json!(z) }]})); }
        else { with.push(json!({"field": at, "op": "in", "value": ids})); }
        used.push(json!({"key": key, "field": at}));
    }
    // What was clicked in another chart narrows this one too, wherever it has the same kind of field.
    let mut path = vec![];
    for c in f["cross"].as_array().into_iter().flatten().take(8) {
        let step: Step = serde_json::from_value(c.clone()).map_err(|e| Error::Bad(e.to_string()))?; let from = c["source"].as_str().unwrap_or_default(); let at = if from == src { Some(step.field.clone()) } else { let label = Source::open(tx, from, std::slice::from_ref(&step.field), &[]).await?.field(tx, &step.field); label.and_then(|x| twin(&x, &src, &fields)) };
        let took = if k.shape == Report { let id = step.value.as_str().and_then(|v| v.parse().ok()); let label = Source::open(tx, from, std::slice::from_ref(&step.field), &[]).await?.field(tx, &step.field).map(|f| f.label); match (label, id) { (Some(Label::People), Some(i)) => { who.user = Some(i); true } (Some(Label::Row(t)), Some(i)) if t == "projects" => { who.project = Some(i); true } (Some(Label::Row(t)), Some(i)) if t == "companies" => { who.company = Some(i); true } _ => false } }
            else if let Some(at) = at { path.push(Step { field: at, ..step }); true } else { false };
        if !took { left.push(c["key"].as_str().unwrap_or("selection").to_string()); }
    }
    // A change needs two stretches of time. Without a period it is the last 90 days against the 90 before.
    if k.key == "change" && !used.iter().any(|u| u["key"] == "period") && let Some(at) = s.get("date_field").and_then(Value::as_str).or_else(|| date_of(&fields)) { let a = o.today - Duration::days(89); with.push(json!({"field": at, "op": "between", "value": [a, if fields.iter().any(|f| f.0 == at && f.1.target.ty == Ty::Datetime) { json!(format!("{}T23:59:59Z", o.today)) } else { json!(o.today) }]})); used.push(json!({"key": "period", "field": at, "assumed": "last_90"})); }
    if within.as_object().is_some_and(|m| !m.is_empty()) { with.push(within.clone()); }
    if !path.is_empty() && settings["query"].is_object() { settings["query"]["path"] = json!(path.iter().map(|p| json!({"field": p.field, "bucket": p.bucket, "value": p.value})).collect::<Vec<_>>()); }
    if trying { if settings["query"].is_object() { settings["query"]["limit"] = json!(1); } else { settings["limit"] = json!(1); } }
    let whole = |with: &[Value], own: &Value| { let mut l = with.to_vec(); if own.as_object().is_some_and(|m| !m.is_empty()) { l.push(own.clone()); }
        if l.is_empty() { json!({}) } else { json!({"and": l}) } };
    if k.shape == Records {
        // Lists open the same way as the records behind a figure, so every kind of source works alike.
        let q: super::query::Query = serde_json::from_value(json!({"source": src, "measure": {"agg": "count"}, "filter": whole(&with, &settings["filter"])})).map_err(|e| Error::Bad(e.to_string()))?;
        let title = registry::get(&src).map_or("name", |r| if r.field(r.title).is_some() { r.title } else { r.fields[0].name }); let mut columns: Vec<String> = settings["columns"].as_array().into_iter().flatten().filter_map(|c| c.as_str().map(String::from)).collect(); if !columns.is_empty() && !columns.iter().any(|c| c == title) { columns.insert(0, title.into()); }
        if let Some(d) = s.get("date_field").and_then(Value::as_str).or_else(|| (k.key == "calendar").then(|| date_of(&fields)).flatten()) && !columns.iter().any(|c| c == d) { if columns.is_empty() { columns.push(title.into()); } columns.push(d.into()); }
        let ask = super::drill::Ask { path, columns, sort: settings["sort"].as_str().map(Into::into), limit: Some(settings["limit"].as_i64().unwrap_or(50).clamp(1, 500)), ..Default::default() }; let mut d = super::drill::query_drill(tx, &q, &ask).await?;
        return Ok(json!({"data": {"columns": d["columns"].take(), "rows": d["rows"].take(), "total": d["count"], "title": title}, "filters": used, "left_out": left, "ask": {"query": {"source": src, "measure": {"agg": "count"}, "filter": q.filter, "path": ask.path.iter().map(|p| json!({"field": p.field, "bucket": p.bucket, "value": p.value})).collect::<Vec<_>>()}}}));
    }
    let mut data = super::look::table(tx, k.key, &settings, with.clone(), span, &who).await?;
    if let Some(c) = s.get("report").and_then(|r| r["column"].as_str()) { let all: Vec<&str> = data["columns"].as_array().into_iter().flatten().filter_map(|c| c["key"].as_str()).collect(); if !all.contains(&c) { return bad(format!("This report has no column `{c}`. Choose from {}", all.join(", "))); } }
    // A funnel goes in the order of the stages, not from the fullest one down.
    if k.key == "funnel" && settings["look"]["sort"].as_str().is_none_or(|x| x == "auto") && settings["look"]["order"].is_null() && settings["query"]["group_by"][0]["field"] == "stage_id" && let Some(rows) = data["rows"].as_array_mut() {
        let order: Vec<String> = sqlx::query_scalar("select id::text from deal_stages order by pipeline_id, position").fetch_all(&mut *tx.c).await?; rows.sort_by_key(|r| r["stage_id"].as_str().and_then(|s| order.iter().position(|o| o == s)).unwrap_or(usize::MAX));
    }
    for x in ["second", "third"] { if let Some(m) = s.get(x) { let mut t = settings.clone(); t["query"]["measure"] = m["measure"].clone(); if m["filter"].is_object() { t["query"]["filter"] = super::drill::both(&t["query"]["filter"], &m["filter"]); } let mut got = saved::table(tx, &t, with.clone(), span, &who).await?; data[x] = got["rows"].take(); data[format!("{x}_format")] = got["columns"].as_array().into_iter().flatten().find(|c| c["key"] == "value").map_or(Value::Null, |c| c["format"].clone()); } }
    // Bars with a line and dots read their other figures under these names.
    if matches!(k.key, "combo" | "scatter") && settings["query"]["group_by"][0]["field"].is_string() { let g = settings["query"]["group_by"][0]["field"].as_str().unwrap_or_default().to_string();
        for (i, x) in [(1, "second"), (2, "third")] { let key = super::query::key(i); if s.contains_key(x) { continue; } let Some(c) = data["columns"].as_array().into_iter().flatten().find(|c| c["key"] == key.as_str()).cloned() else { continue }; data[x] = data["rows"].as_array().into_iter().flatten().map(|r| json!({g.clone(): r[&g], "value": r[&key]})).collect(); data[format!("{x}_format")] = c["format"].clone(); data[format!("{x}_label")] = c["label"].clone(); } }
    let mut out = json!({"filters": used, "left_out": left}); let narrowed = !with.is_empty() || settings["query"]["path"].is_array(); if !trying { let slots = super::look::slots(tx, k.key, &settings, &data, narrowed).await?; if !slots.is_null() { out["slots"] = slots; } }
    let yes = |x: &str| !trying && (s.get(x) == Some(&json!(true)) || (x == "compare" && k.key == "change"));
    // The same number of days just before, for "compared with".
    let period = with.iter().position(|w| w["op"] == "between" && used.iter().any(|u| u["field"] == w["field"] && u["key"] == "period")); let days = period.and_then(|i| Some((i, with[i]["value"][0].as_str()?[..10].parse::<NaiveDate>().ok()?, with[i]["value"][1].as_str()?[..10].parse::<NaiveDate>().ok()?)));
    if yes("compare") && let Some((a, z)) = span.or(days.map(|d| (d.1, d.2))) {
        let n = (z - a).num_days() + 1; let (pa, pz) = (a - Duration::days(n), a - Duration::days(1)); let mut w = with.clone(); if let Some((i, ..)) = days { w[i]["value"] = json!([pa, if with[i]["value"][1].as_str().is_some_and(|v| v.len() > 10) { json!(format!("{pz}T23:59:59Z")) } else { json!(pz) }]); }
        let mut p = saved::table(tx, &settings, w, span.map(|_| (pa, pz)), &who).await?; out["before"] = json!({"from": pa, "to": pz, "rows": p["rows"].take(), "columns": p["columns"].take(), "totals": p["totals"].take()});
    }
    if yes("trend") && k.key == "number" && settings["query"].is_object() && let Some(at) = days.map(|d| with[d.0]["field"].as_str().unwrap_or_default().to_string()).or_else(|| s.get("date_field").and_then(Value::as_str).or(date_of(&fields)).map(String::from)) {
        let today = o.today; let (mut w, a, z) = match days { Some((_, a, z)) => (with.clone(), a, z.min(today).max(a)), None => (with.clone(), today - Duration::days(364), today) }; if days.is_none() { w.push(json!({"field": at, "op": "between", "value": [a, format!("{z}T23:59:59Z")[..if fields.iter().any(|f| f.0 == at && f.1.target.ty == Ty::Datetime) { 20 } else { 10 }]]})); }
        let n = (z - a).num_days(); let bucket = if n <= 31 { "day" } else if n <= 120 { "week" } else { "month" }; let mut t = settings.clone(); t["query"]["group_by"] = json!([{"field": at, "bucket": bucket}]); t["query"]["limit"] = json!(400); let got = saved::table(tx, &t, w, None, &who).await?;
        // Days without anything count as zero, so the line doesn't skip them.
        let mut points = vec![]; let mut d = match bucket { "week" => week_of(a, o.week_start), "month" => a.with_day(1).unwrap_or(a), _ => a }; while d <= z && points.len() < 400 { let key = if bucket == "month" { d.format("%Y-%m").to_string() } else { d.to_string() }; let v = got["rows"].as_array().into_iter().flatten().find(|r| r[&at] == key.as_str()).map_or(json!(0), |r| r["value"].clone()); points.push(json!({"at": key, "value": v})); d = match bucket { "week" => d + Duration::days(7), "month" => d.checked_add_months(chrono::Months::new(1)).unwrap_or(z + Duration::days(1)), _ => d + Duration::days(1) }; }
        out["trend"] = json!({"bucket": bucket, "points": points});
    }
    // The question as it was asked, filters included: send it to a drill to see what is behind any part of it.
    out["ask"] = if let Some(r) = settings["report"]["name"].as_str() { json!({"report": r, "from": data["from"], "to": data["to"], "group_by": data["group_by"], "project_id": who.project, "company_id": who.company, "user_id": who.user}) } else { let mut q = settings["query"].clone(); q["filter"] = whole(&with, &q["filter"]); formulas::only_used(&mut q);
        // Said outright: whoever opens a figure leaves the groups out, and a field alone would then mean its rows.
        if q["measures"].is_array() && let Ok(w) = serde_json::from_value::<super::query::Query>(q.clone()) { let w = w.ready(tx).await?; if !w.plain() { let w = w.settled(tx).await?; for (m, x) in q["measures"].as_array_mut().into_iter().flatten().zip(&w.measures) { if let (Some(m), Some(a)) = (m.as_object_mut(), x.agg) { m.insert("agg".into(), json!(a.key())); } } } }
        json!({"query": q}) };
    out["data"] = data; Ok(out)
}

// ── building ──

#[derive(Deserialize)] struct Which { source: Option<String> }
/// Everything a dashboard can be made of. With `source`, the fields of that one instead.
async fn catalog_h(ctx: Ctx, Query(w): Query<Which>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?;
    if let Some(name) = w.source {
        let src = Source::whole(&mut tx, &name, &[]).await?; let fields = fields_of(&mut tx, &src).await?;
        return Ok(Json(json!({"source": name, "fields": fields.iter().map(|(k, f)| describe(k, f)).collect::<Vec<_>>(), "filters": {"period": date_of(&fields), "person": person_of(&fields)}})));
    }
    let boards: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('key', 'board:' || b.id, 'label', b.name, 'about', 'A board. Its columns are the fields') from boards b where b.deleted_at is null and board_access(b.id) <> 'none' order by b.name limit 200").fetch_all(&mut *tx.c).await?;
    let mut sources = vec![json!({"key": "tasks", "label": "Tasks", "about": "Items of every board you can open, with their status, people and date under one name"})];
    sources.extend(SOURCES.iter().filter_map(|s| registry::get(s)).filter(|r| crud::may_read(&tx.who, r).is_ok()).map(|r| json!({"key": r.key, "label": r.label}))); sources.extend(boards);
    let metrics: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('key', key, 'label', name, 'about', description, 'source', source, 'groups', dimensions) from metrics where deleted_at is null order by name").fetch_all(&mut *tx.c).await?;
    let brands: Vec<Value> = super::look::brands(&mut tx).await?.as_array().into_iter().flatten().map(|b| json!({"palette": format!("brand:{}", b["key"].as_str().unwrap_or_default()), "name": b["name"], "colors": b["colors"]})).collect();
    Ok(Json(json!({
        "how": "Send {name, filters, start_with, widgets} to POST /dashboards/check to see what is wrong, or to POST /dashboards/build to make it. Get the fields of a source with ?source=its key. Widgets without x and y are placed for you on a grid of 12 columns.",
        "widget_types": KINDS.iter().map(|k| json!({"type": k.key, "label": k.label, "about": k.about, "groups": {"min": k.groups.0, "max": k.groups.1}, "size": {"w": k.w, "h": k.h}, "settings": SETTINGS.iter().filter(|s| s.3.contains(&k.shape)).map(|s| s.0).collect::<Vec<_>>()})).collect::<Vec<_>>(),
        "settings": SETTINGS.iter().map(|s| json!({"key": s.0, "kind": s.1, "about": s.2})).collect::<Vec<_>>(),
        "measures": AGGS.iter().map(|a| json!({"key": a.0, "about": a.1})).collect::<Vec<_>>(), "buckets": BUCKETS, "periods": PERIODS, "formats": FORMATS, "look": super::look::describe(), "brand_palettes": brands,
        "filters": {"kinds": FILTERS.iter().map(|f| json!({"kind": f.0, "about": f.1, "choice": f.2})).collect::<Vec<_>>(), "shape": "{key, kind, label, about, of, source, field, links, locked}. `about` explains it to readers. With locked true readers see its value from start_with and can't change it, wherever the dashboard is shown. With links true it also finds its field through links: a client filter reaches hours by their project", "usual": usual(), "me": "In a filter for people, `me` stands for whoever opens the dashboard", "reach": "A widget's own `filters` say which field each filter applies to: {\"period\": \"due_date\", \"people\": false}. A name can follow links: {\"client\": \"project_id.company_id\"}. Left out, the obvious field is used; false leaves the widget out."},
        "query_filter": "{\"field\", \"op\", \"value\"} or {\"and\": [...]}, {\"or\": [...]}, {\"not\": ...}. op: eq ne gt gte lt lte contains not_contains starts_with in not_in empty not_empty between within",
        "sources": sources, "reports": reports::readable(&tx).iter().map(|r| json!({"name": r.0, "label": r.1, "group_by": r.2, "how": r.3})).collect::<Vec<_>>(), "metrics": metrics, "example": example(),
    })))
}
fn example() -> Value { json!({
    "name": "Delivery this quarter", "filters": [{"key": "period", "kind": "period", "label": "Period"}, {"key": "client", "kind": "record", "of": "companies", "label": "Client"}], "start_with": {"period": "this_quarter"},
    "widgets": [
        {"type": "number", "title": "Hours", "settings": {"query": {"source": "time_entries", "measure": "sum:minutes"}, "format": "minutes", "compare": true}},
        {"type": "bar", "title": "Hours by project", "settings": {"query": {"source": "time_entries", "measure": "sum:minutes", "group_by": ["project_id"]}, "format": "minutes"}},
        {"type": "report", "title": "Margin by client", "settings": {"report": {"name": "profitability", "group_by": "company", "view": "chart"}}, "filters": {"client": false}},
        {"type": "list", "title": "Due next", "settings": {"source": "projects", "columns": ["company_id", "due_date"], "sort": "due_date"}, "filters": {"period": "due_date"}}]
}) }
async fn check_h(ctx: Ctx, Json(b): Json<Value>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let c = check(&mut tx, &b).await?;
    Ok(Json(json!({"ok": c.problems.is_empty(), "problems": c.problems.iter().map(Problem::json).collect::<Vec<_>>(), "definition": c.widgets.iter().fold({ let mut h = Value::Object(c.head); h["widgets"] = json!([]); h }, |mut h, w| { h["widgets"].as_array_mut().unwrap().push(w.clone()); h })})))
}
/// Widgets that were there stay the same ones: by their id, or by kind and title when none is given.
async fn refill(tx: &mut Tx, id: Uuid, widgets: Vec<Value>, given: &Value) -> Result<()> {
    let r = crud::resource("widgets")?; let (_, mut old) = load(tx, id).await?; let mut taken: Vec<Option<Uuid>> = vec![None; widgets.len()]; let uid = |o: &Value| o["id"].as_str().and_then(|i| i.parse().ok());
    for (i, t) in taken.iter_mut().enumerate() { if let Some(g) = given["widgets"][i]["id"].as_str() && let Some(k) = old.iter().position(|o| o["id"] == g) { *t = uid(&old.remove(k)); } }
    for (w, t) in widgets.iter().zip(taken.iter_mut()).filter(|x| x.1.is_none()) { if let Some(k) = old.iter().position(|o| o["type"] == w["type"] && o["title"].as_str().unwrap_or_default() == w["title"].as_str().unwrap_or_default()) { *t = uid(&old.remove(k)); } }
    for o in &old { if let Some(i) = uid(o) { sqlx::query("update widgets set deleted_at = now() where id = $1").bind(i).execute(&mut *tx.c).await?; } }
    for (mut w, t) in widgets.into_iter().zip(taken) { match t { Some(i) => { for k in ["title", "settings"] { if w.get(k).is_none() { w[k] = if k == "title" { Value::Null } else { json!({}) }; } } crud::update(tx, r, i, w).await?; } None => { w["dashboard_id"] = json!(id); crud::insert(tx, r, w).await?; } } }
    super::versions::touch(tx, "dashboard", id); Ok(())
}
async fn fill(tx: &mut Tx, id: Uuid, widgets: Vec<Value>) -> Result<()> {
    let r = crud::resource("widgets")?; for mut w in widgets { w["dashboard_id"] = json!(id); crud::insert(tx, r, w).await?; } Ok(())
}
fn refuse(problems: &[Problem]) -> Result<()> { refuse_as(problems, str::to_string) }
/// The same, with places named the way the caller sent them.
pub fn refuse_as(problems: &[Problem], named: impl Fn(&str) -> String) -> Result<()> { let problems: Vec<Problem> = problems.iter().map(|p| Problem { at: named(&p.at), message: p.message.clone(), choices: p.choices.clone() }).collect(); let problems = &problems[..]; match problems { [] => Ok(()), [p, rest @ ..] => field(&p.at, if rest.is_empty() { p.said() } else { format!("{} (and {} more: {})", p.said(), rest.len(), rest.iter().take(8).map(Problem::said).collect::<Vec<_>>().join("; ")) }) } }
/// Makes a dashboard with its filters and widgets, or nothing at all.
async fn build_h(ctx: Ctx, Json(b): Json<Value>) -> Result<(StatusCode, Json<Value>)> { let mut tx = ctx.tx().await?; let v = build(&mut tx, b).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(v))) }
pub async fn build(tx: &mut Tx, mut b: Value) -> Result<Value> {
    tx.who.need_on(crud::resource("dashboards")?, Access::Write)?;
    if let Some(key) = b["template"].as_str().map(String::from) { let mut t = gallery::open(tx, &key).await?; for (k, v) in b.as_object_mut().unwrap() { if k != "template" && !v.is_null() { t[k] = v.take(); } } b = t; }
    let c = check(tx, &b).await?; refuse(&c.problems)?;
    let d = crud::insert(tx, crud::resource("dashboards")?, Value::Object(c.head)).await?; let id: Uuid = d["id"].as_str().unwrap().parse().unwrap(); fill(tx, id, c.widgets).await?;
    let out = definition(tx, id).await?;
    Ok(json!({"id": id, "url": platform::mail::absolute(&platform::path_of("dashboard", id, None)), "definition": out}))
}
pub async fn load(tx: &mut Tx, id: Uuid) -> Result<(Value, Vec<Value>)> {
    let d = crud::fetch(tx, crud::resource("dashboards")?, id).await?;
    Ok((d, sqlx::query_scalar("select jsonb_build_object('id', id, 'type', type, 'title', title, 'settings', settings, 'x', x, 'y', y, 'w', w, 'h', h) from widgets where dashboard_id = $1 and deleted_at is null order by y, x").bind(id).fetch_all(&mut *tx.c).await?))
}
pub async fn definition(tx: &mut Tx, id: Uuid) -> Result<Value> {
    let (d, widgets) = load(tx, id).await?; let mut out = json!({"name": d["name"], "description": d["description"], "workspace_id": d["workspace_id"], "visibility": d["visibility"], "everyone": d["everyone"], "filters": controls(&d), "start_with": d["settings"]["filters"]}); for k in ["icon", "refresh", "look"] { if !d["settings"][k].is_null() { out[k] = d["settings"][k].clone(); } }
    out["widgets"] = widgets.into_iter().map(|mut w| { if let Some(s) = w["settings"].as_object_mut() && let Some(r) = s.remove("reach") { w["filters"] = r; } w }).collect(); Ok(out)
}
pub fn controls(d: &Value) -> Value { let c = &d["settings"]["controls"]; if c.is_array() { c.clone() } else { usual() } }
async fn definition_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; Ok(Json(definition(&mut tx, id).await?)) }
/// Replaces the whole dashboard with a new definition. Its address, access and history stay.
async fn redefine_h(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<Value>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; let v = redefine(&mut tx, id, &b).await?; tx.commit().await?; Ok(Json(v)) }
pub async fn redefine(tx: &mut Tx, id: Uuid, b: &Value) -> Result<Value> {
    load(tx, id).await?; need(tx, id, "edit").await?; let mut c = check(tx, b).await?; refuse(&c.problems)?;
    let old = crud::fetch(tx, crud::resource("dashboards")?, id).await?; for k in ["visibility", "everyone", "workspace_id"] { if c.head.get(k) == Some(&old[k]) { c.head.remove(k); } }
    crud::update(tx, crud::resource("dashboards")?, id, Value::Object(c.head)).await?; refill(tx, id, c.widgets, b).await?;
    Ok(json!({"id": id, "definition": definition(tx, id).await?}))
}
/// A filter can also be given by its key, the way a definition names it.
pub fn by_key(filters: &mut Value, controls: &Value) {
    if let Some(m) = filters.as_object_mut() { let mut more = m.get("more").and_then(Value::as_object).cloned().unwrap_or_default(); for c in controls.as_array().into_iter().flatten().filter_map(|c| c["key"].as_str()) { if c != "period" && let Some(v) = m.remove(c) { match c { "people" => { m.insert("users".into(), v); } "project" => { m.insert("project_id".into(), if v.is_array() { v[0].clone() } else { v }); } _ => { more.insert(c.into(), v); } } } } if !more.is_empty() { m.insert("more".into(), more.into()); } }
}
#[derive(Deserialize, Default)] #[serde(default)] pub struct Figures { /** As kept in the address: {period, from, to, users, project_id, more: {key: [...]}}. */ pub filters: Value, /** Only these widgets. */ pub widgets: Vec<Uuid> }
/// The filters a dashboard is shown with: what was sent, or what it starts with, with the locked ones held to their value.
pub fn choices(d: &Value, sent: Value) -> (Value, Value) { let stored = &d["settings"]["filters"]; let controls = controls(d); let mut f = if sent.is_object() { sent } else { stored.clone() }; by_key(&mut f, &controls); super::locks::hold(&mut f, &controls, stored); (f, controls) }
/// Every widget's figures at once, for people who read a dashboard without opening it.
pub async fn figures(tx: &mut Tx, id: Uuid, b: Figures) -> Result<Value> {
    let (d, widgets) = load(tx, id).await?; let (filters, controls) = choices(&d, b.filters); let mut out = vec![];
    for mut w in widgets { let wid = w["id"].as_str().and_then(|i| i.parse().ok()); if !b.widgets.is_empty() && !wid.is_some_and(|i| b.widgets.contains(&i)) { continue; }
        linked::real(tx, &mut w).await?; if linked::gone(&w) { out.push(json!({"id": w["id"], "type": w["type"], "title": w["title"], "linked": w["linked"], "error": linked::GONE})); continue; }
        let (Some(k), Some(s)) = (w["type"].as_str().and_then(kind), w["settings"].as_object()) else { continue }; let mut s = s.clone(); spell_out(&mut s);
        sqlx::query("savepoint reading_widget").execute(&mut *tx.c).await?; let mut o = json!({"id": w["id"], "type": w["type"], "title": w["title"]}); if !w["linked"].is_null() { o["linked"] = w["linked"].clone(); o["settings"] = w["settings"].clone(); }
        match answer(tx, k, &s, &filters, &controls, false, &Value::Null).await { Ok(a) => for (k, v) in a.as_object().unwrap() { o[k] = v.clone(); }, Err(e) if e.parts().0.is_server_error() => return Err(e), Err(e) => { sqlx::query("rollback to savepoint reading_widget").execute(&mut *tx.c).await?; o["error"] = e.parts().2.into(); } }
        out.push(o);
    }
    Ok(json!({"id": id, "name": d["name"], "filters": filters, "look": d["settings"]["look"], "widgets": out}))
}
async fn figures_h(ctx: Ctx, Path(id): Path<Uuid>, b: Option<Json<Figures>>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; Ok(Json(figures(&mut tx, id, b.map(|b| b.0).unwrap_or_default()).await?)) }

#[derive(Deserialize, Default)] pub struct Preview { #[serde(rename = "type")] pub kind: String, #[serde(default)] pub settings: Value, #[serde(default)] pub filters: Value, /** The dashboard's filters; the usual ones when left out. */ #[serde(default)] pub controls: Value, /** One more filter over the widget's own source. */ #[serde(default)] pub within: Value, /** The dashboard it is on: its filters and locks hold then. */ #[serde(default)] pub dashboard_id: Option<Uuid>, /** Which widget. Who may not change the dashboard sees it as it is kept. */ #[serde(default)] pub widget: Option<Uuid> }
/// What one widget would show, without a dashboard. The web app draws every widget from this.
async fn preview_h(ctx: Ctx, Json(b): Json<Preview>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; Ok(Json(preview(&mut tx, b).await?)) }
pub async fn preview(tx: &mut Tx, mut b: Preview) -> Result<Value> {
    if let Some(id) = b.dashboard_id {
        let (d, all) = load(tx, id).await?; let level = level(tx, id).await?; let sent = b.filters.take(); let sent = if sent.is_object() { sent } else { json!({}) }; (b.filters, b.controls) = choices(&d, sent);
        if !matches!(level.as_str(), "edit" | "share") || (b.settings.is_null() && b.widget.is_some()) {
            let mut w = all.into_iter().find(|w| b.widget.is_some_and(|i| w["id"] == i.to_string().as_str())).ok_or_else(|| not_found("Widget"))?; linked::real(tx, &mut w).await?; if linked::gone(&w) { return Err(not_found("Report")); }
            // How many rows fit is up to the screen, everything else to the dashboard.
            if w["settings"].is_object() && let Some(n) = b.settings["limit"].as_i64() && kind(&b.kind).is_some_and(|k| k.shape == Records) { w["settings"]["limit"] = n.clamp(1, 500).into(); }
            b.kind = w["type"].as_str().unwrap_or_default().into(); b.settings = w["settings"].take();
        }
    }
    if linked::is_link(&b.settings) { let mut w = json!({"settings": b.settings.take()}); linked::real(tx, &mut w).await?; if linked::gone(&w) { return Err(not_found("Report")); } b.kind = w["type"].as_str().unwrap_or_default().into(); b.settings = w["settings"].take(); }
    let k = kind(&b.kind).ok_or_else(|| Error::Field { field: "type".into(), message: format!("There is no widget type `{}`", b.kind) })?; let controls = if b.controls.is_array() { b.controls } else { usual() };
    let mut s = b.settings.as_object().cloned().unwrap_or_default(); spell_out(&mut s); let mut f = if b.filters.is_object() { b.filters } else { json!({}) }; by_key(&mut f, &controls); answer(tx, k, &s, &f, &controls, false, &b.within).await
}

// ── who may do what ──

const LEVELS: [&str; 4] = ["none", "view", "edit", "share"];
pub async fn level(tx: &mut Tx, id: Uuid) -> Result<String> { Ok(sqlx::query_scalar("select dashboard_access($1)").bind(id).fetch_one(&mut *tx.c).await?) }
/// Refuses unless the reader may do this much. Someone who can't see it hears that there is nothing there.
pub async fn need(tx: &mut Tx, id: Uuid, want: &str) -> Result<()> {
    let has = level(tx, id).await?; let rank = |l: &str| LEVELS.iter().position(|x| *x == l); if rank(&has) >= rank(want) { return Ok(()); }
    if has == "none" { return Err(not_found("Dashboard")); }
    Err(Error::Forbidden(match want { "share" => "Only its owner, admins and people allowed to share it can do that", _ => "You can look at this dashboard but not change it. Ask its owner, or make your own copy" }.into()))
}
pub async fn before_write(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    if let Some(s) = b.get("settings") { if !(s.is_object() || s.is_null()) { return field("settings", "Send settings as an object"); }
        if s.to_string().len() > 60_000 { return field("settings", "That is too much to keep with a dashboard"); }
        super::look::must("settings.look", &s["look"], super::look::PAGE)?; if !(s["refresh"].is_null() || s["refresh"].as_i64().is_some_and(|n| EVERY.contains(&n))) { return field("settings", "Refresh every 0, 1, 5, 15, 30 or 60 minutes; 0 is only by hand"); } }
    let Some(o) = old else { return Ok(()) }; let id = o["id"].as_str().and_then(|i| i.parse().ok()).unwrap_or_default();
    need(tx, id, if ["visibility", "everyone", "workspace_id"].iter().any(|k| b.get(*k).is_some_and(|v| *v != o[*k])) { "share" } else { "edit" }).await
}
pub async fn before_widget(tx: &mut Tx, b: &mut Body, old: Option<&Value>) -> Result<()> {
    sane(b)?; for d in [old.map(|o| &o["dashboard_id"]), b.get("dashboard_id")].into_iter().flatten().filter_map(|v| v.as_str()?.parse().ok()) { need(tx, d, "edit").await?; } Ok(())
}
#[derive(Deserialize)] struct Person { #[serde(default)] user_id: Option<Uuid>, #[serde(default)] team_id: Option<Uuid>, level: String }
#[derive(Deserialize)] struct AccessIn { #[serde(default)] visibility: Option<String>, #[serde(default)] everyone: Option<String>, #[serde(default)] people: Option<Vec<Person>> }
async fn access_of(tx: &mut Tx, id: Uuid) -> Result<Value> {
    let (d, _) = load(tx, id).await?; let level = level(tx, id).await?;
    let people: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('user_id', s.user_id, 'team_id', s.team_id, 'level', s.level, 'name', coalesce((select name from users where id = s.user_id), (select name from teams where id = s.team_id))) from dashboard_shares s where s.dashboard_id = $1 order by s.created_at").bind(id).fetch_all(&mut *tx.c).await?;
    Ok(json!({"mine": level, "owner_id": d["created_by"], "visibility": d["visibility"], "everyone": d["everyone"], "people": people, "can": {"edit": matches!(level.as_str(), "edit" | "share"), "share": level == "share"}, "levels": [{"key": "view", "label": "Look", "about": "Open it, filter it, open the records behind a figure, export"}, {"key": "edit", "label": "Change", "about": "Also add, change and remove widgets and filters, and see who opened it"}, {"key": "share", "label": "Change and share", "about": "Also decide who has access, and delete it"}]}))
}
async fn access_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; Ok(Json(access_of(&mut tx, id).await?)) }
async fn set_access_h(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<AccessIn>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; tx.who.need_on(crud::resource("dashboards")?, Access::Write)?; need(&mut tx, id, "share").await?;
    let mut head = Map::new(); if let Some(v) = b.visibility { head.insert("visibility".into(), v.into()); }
    if let Some(v) = b.everyone { head.insert("everyone".into(), v.into()); }
    if !head.is_empty() { crud::update(&mut tx, crud::resource("dashboards")?, id, Value::Object(head)).await?; }
    if let Some(people) = b.people {
        if people.len() > 200 { return field("people", "Name at most 200 people and teams"); }
        sqlx::query("delete from dashboard_shares where dashboard_id = $1").bind(id).execute(&mut *tx.c).await?;
        for p in people {
            if !["view", "edit", "share"].contains(&p.level.as_str()) { return field("people", "Each person's level is view, edit or share"); }
            let ok: bool = match (p.user_id, p.team_id) { (Some(u), None) => sqlx::query_scalar("select exists(select 1 from memberships where user_id = $1 and org_id = cur_org() and active and role <> 'guest')").bind(u).fetch_one(&mut *tx.c).await?, (None, Some(t)) => sqlx::query_scalar("select exists(select 1 from teams where id = $1 and deleted_at is null)").bind(t).fetch_one(&mut *tx.c).await?, _ => return field("people", "Name a person or a team") };
            if !ok { return field("people", "Everyone you share with must be in your team"); }
            sqlx::query("insert into dashboard_shares (dashboard_id, user_id, team_id, level) values ($1, $2, $3, $4)").bind(id).bind(p.user_id).bind(p.team_id).bind(p.level).execute(&mut *tx.c).await?;
        }
    }
    let title = platform::title_of(&mut tx, "dashboard", id).await?; let out = access_of(&mut tx, id).await?;
    crate::events::emit(&mut tx, crate::events::Ev { verb: "shared", object_type: "dashboard", object_id: id, board_id: None, title: Some(&title), data: json!({"visibility": out["visibility"], "everyone": out["everyone"], "people": out["people"].as_array().map_or(0, Vec::len)}) }).await?;
    tx.commit().await?; Ok(Json(out))
}
/// Counts one opening per person at most every few minutes, so going back and forth isn't a crowd.
async fn opened_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> {
    let mut tx = ctx.tx().await?; need(&mut tx, id, "view").await?; super::opens::add(&mut tx, "dashboard", id).await?;
    tx.commit().await?; Ok(StatusCode::NO_CONTENT)
}
async fn opens_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; need(&mut tx, id, "edit").await?; Ok(Json(super::opens::of(&mut tx, "dashboard", id).await?)) }

// ── filters people keep ──

async fn sets(tx: &mut Tx, id: Uuid) -> Result<Vec<Value>> { Ok(sqlx::query_scalar("select jsonb_build_object('id', id, 'name', name, 'choices', choices, 'shared', shared, 'starts', starts and user_id = cur_user(), 'mine', user_id = cur_user(), 'by', (select name from users u where u.id = s.user_id)) from filter_sets s where dashboard_id = $1 and deleted_at is null and (shared or user_id = cur_user()) order by user_id <> cur_user(), name").bind(id).fetch_all(&mut *tx.c).await?) }
async fn sets_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; need(&mut tx, id, "view").await?; Ok(Json(json!(sets(&mut tx, id).await?))) }
#[derive(Deserialize)] struct SetIn { #[serde(default)] id: Option<Uuid>, name: String, #[serde(default)] choices: Value, #[serde(default)] shared: bool, #[serde(default)] starts: bool }
/// Keeps the current choices under a name. `starts`: open the dashboard like this from now on, for me only.
async fn keep_set_h(ctx: Ctx, Path(id): Path<Uuid>, Json(b): Json<SetIn>) -> Result<(StatusCode, Json<Value>)> {
    let mut tx = ctx.tx().await?; need(&mut tx, id, "view").await?; let name = b.name.trim();
    if name.is_empty() || name.chars().count() > 80 { return field("name", "Give it a name of up to 80 characters"); }
    if !b.choices.is_object() || b.choices.to_string().len() > 20_000 { return field("choices", "Send the filters as an object"); }
    if b.shared { need(&mut tx, id, "edit").await?; }
    if b.starts { sqlx::query("update filter_sets set starts = false where dashboard_id = $1 and user_id = cur_user() and starts").bind(id).execute(&mut *tx.c).await?; }
    let n: i64 = sqlx::query_scalar("select count(*) from filter_sets where dashboard_id = $1 and user_id = cur_user()").bind(id).fetch_one(&mut *tx.c).await?; if n >= 50 && b.id.is_none() { return bad("Keep at most 50 sets on one dashboard"); }
    let done = match b.id { Some(s) => sqlx::query("update filter_sets set name = $3, choices = $4, shared = $5, starts = $6 where id = $1 and dashboard_id = $2 and user_id = cur_user()").bind(s).bind(id).bind(name).bind(&b.choices).bind(b.shared).bind(b.starts), None => sqlx::query("insert into filter_sets (id, dashboard_id, user_id, name, choices, shared, starts) values ($1, $2, cur_user(), $3, $4, $5, $6)").bind(Uuid::new_v4()).bind(id).bind(name).bind(&b.choices).bind(b.shared).bind(b.starts) }.execute(&mut *tx.c).await?;
    if done.rows_affected() == 0 { return Err(not_found("Filter set")); } let out = sets(&mut tx, id).await?; tx.commit().await?; Ok((StatusCode::CREATED, Json(json!(out))))
}
async fn drop_set_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<StatusCode> { let mut tx = ctx.tx().await?; let n = sqlx::query("delete from filter_sets where id = $1 and user_id = cur_user()").bind(id).execute(&mut *tx.c).await?.rows_affected(); if n == 0 { return Err(not_found("Filter set")); } tx.commit().await?; Ok(StatusCode::NO_CONTENT) }

/// Whether the reader would see anything in this widget: a template leaves out the rest.
pub fn open_to(tx: &Tx, w: &Value) -> bool {
    let s = &w["settings"]; if let Some(n) = s["report"]["name"].as_str() { return reports::readable(tx).iter().any(|r| r.0 == n); }
    match s["query"]["source"].as_str().or(s["source"].as_str()) { Some("tasks") => tx.who.can(Module::Work, Access::Read), Some(k) => registry::get(k).is_some_and(|r| crud::may_read(&tx.who, r).is_ok()), None => w["type"] != "workload" || tx.who.can(Module::Resourcing, Access::Read) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn typos_are_understood() { for (got, want) in [("minuts", "minutes"), ("project", "project_id"), ("statu", "status")] { assert_eq!(nearest(got, &["minutes", "project_id", "status", "billable"]), Some(want)); } assert_eq!(nearest("zebra", &["minutes", "status"]), None); }
    #[test] fn widgets_find_their_place() { let mut w = vec![json!({"w": 6, "h": 4}), json!({"w": 6, "h": 2}), json!({"w": 4, "h": 2})]; place(&mut w); assert_eq!((w[1]["x"].as_i64(), w[1]["y"].as_i64(), w[2]["x"].as_i64(), w[2]["y"].as_i64()), (Some(6), Some(0), Some(0), Some(4))); }
    #[test] fn short_forms_become_full() { let mut s = json!({"query": {"source": "tasks", "group_by": "due:week"}, "text": "# Hi\nthere"}).as_object().unwrap().clone(); spell_out(&mut s); assert_eq!(s["query"]["group_by"], json!([{"field": "due", "bucket": "week"}])); assert_eq!(s["query"]["measure"], json!({"agg": "count"})); assert_eq!(s["content"]["content"][0]["type"], "heading"); }
}
