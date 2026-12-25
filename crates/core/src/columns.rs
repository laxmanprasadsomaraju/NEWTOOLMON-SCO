//! Column types: what a cell may hold, how it reads as text, and how one type becomes another.
#![allow(clippy::possible_missing_else, clippy::type_complexity)] // guards read best one per phrase, on one line
use crate::{formula::Formula, matching::relative_date, schedule::{Dep, week_of}, value::{AGGS, Val, dec, num, parse_date, parse_num, parse_time}};
use rust_decimal::Decimal;
use serde_json::{Map, Value, json};

macro_rules! types { ($($v:ident $key:literal $label:literal $cat:literal $icon:literal $ro:literal $settings:expr;)*) => {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)] pub enum ColumnType { $($v),* }
    impl ColumnType {
        pub const ALL: &'static [ColumnType] = &[$(ColumnType::$v),*];
        pub fn key(self) -> &'static str { match self { $(ColumnType::$v => $key),* } }
        pub fn parse(s: &str) -> Option<ColumnType> { match s { $($key => Some(ColumnType::$v),)* _ => None } }
        pub fn label(self) -> &'static str { match self { $(ColumnType::$v => $label),* } }
        pub fn category(self) -> &'static str { match self { $(ColumnType::$v => $cat),* } }
        pub fn icon(self) -> &'static str { match self { $(ColumnType::$v => $icon),* } }
        /// Read-only cells are computed (or hold nothing, for buttons) and can't be written.
        pub fn readonly(self) -> bool { match self { $(ColumnType::$v => $ro),* } }
        pub fn default_settings(self) -> Value { match self { $(ColumnType::$v => $settings),* } }
    }
}}
types! {
    Status "status" "Status" "Essentials" "circle-dot" false json!({"options": [{"id": "todo", "label": "To do", "color": "#8b8d98", "position": 0}, {"id": "working", "label": "Working on it", "color": "#f5a524", "position": 1}, {"id": "stuck", "label": "Stuck", "color": "#e5484d", "position": 2}, {"id": "done", "label": "Done", "color": "#30a46c", "done": true, "position": 3}]});
    Text "text" "Text" "Essentials" "type" false json!({});
    People "people" "People" "Essentials" "users" false json!({"multiple": true});
    Dropdown "dropdown" "Dropdown" "Essentials" "list" false json!({"options": [], "multiple": false});
    Date "date" "Date" "Essentials" "calendar" false json!({"with_time": false});
    Timeline "timeline" "Timeline" "Essentials" "calendar-range" false json!({});
    Number "number" "Number" "Essentials" "hash" false json!({"unit": "", "unit_position": "right", "footer": "sum"});
    Checkbox "checkbox" "Checkbox" "Essentials" "square-check" false json!({});
    LongText "long_text" "Long text" "Essentials" "align-left" false json!({});
    Tags "tags" "Tags" "Essentials" "tag" false json!({"options": []});
    File "file" "Files" "Essentials" "paperclip" true json!({});
    Link "link" "Link" "Contact" "link" false json!({});
    Email "email" "Email" "Contact" "mail" false json!({});
    Phone "phone" "Phone" "Contact" "phone" false json!({});
    Location "location" "Location" "Contact" "map-pin" false json!({});
    Country "country" "Country" "Contact" "flag" false json!({});
    Rating "rating" "Rating" "Progress" "star" false json!({"max": 5, "icon": "star"});
    Progress "progress" "Progress" "Progress" "loader" false json!({});
    Vote "vote" "Vote" "Progress" "thumbs-up" false json!({});
    TimeTracking "time_tracking" "Time tracking" "Progress" "timer" true json!({"footer": "sum"});
    Week "week" "Week" "Time" "calendar-days" false json!({});
    Hour "hour" "Hour" "Time" "clock" false json!({});
    Timezone "timezone" "Time zone" "Time" "globe" false json!({});
    Relation "relation" "Connected items" "Connect" "cable" false json!({"board_ids": [], "multiple": true});
    Mirror "mirror" "Mirror" "Connect" "flip-horizontal" true json!({"relation_column": "", "source_column": "", "agg": "list"});
    Rollup "rollup" "Subitem rollup" "Connect" "sigma" true json!({"source_column": "", "agg": "sum"});
    Dependency "dependency" "Dependency" "Connect" "git-branch" false json!({});
    Record "record" "Linked record" "Connect" "database" false json!({"resource": "companies", "multiple": true});
    Doc "doc" "Doc" "Connect" "file-text" false json!({});
    Formula "formula" "Formula" "Advanced" "function-square" true json!({"expression": "", "format": "auto"});
    Button "button" "Button" "Advanced" "mouse-pointer-click" true json!({"label": "Run", "color": "#5b5bd6"});
    Color "color" "Color" "Advanced" "palette" false json!({});
    AutoNumber "auto_number" "Auto number" "Advanced" "list-ordered" true json!({});
    ItemId "item_id" "Item ID" "Advanced" "fingerprint" true json!({});
    CreatedLog "created_log" "Created" "Advanced" "calendar-plus" true json!({});
    UpdatedLog "updated_log" "Last updated" "Advanced" "history" true json!({});
}
use ColumnType as T;
type R<X> = Result<X, String>;
pub const PALETTE: &[&str] = &["#8b8d98", "#5b5bd6", "#0091ff", "#30a46c", "#f5a524", "#e5484d", "#e93d82", "#8e4ec6", "#12a594", "#f76b15", "#ad7f58", "#46a758"];

/// How cells of a type compare. `List` cells match when they contain any of the operands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape { Text, Num, Date, Time, Bool, List, Option }
impl ColumnType {
    pub fn has_options(self) -> bool { matches!(self, T::Status | T::Dropdown | T::Tags) }
    pub fn shape(self, settings: &Value) -> Shape {
        match self {
            T::Status => Shape::Option, T::Dropdown => if multi(settings) { Shape::List } else { Shape::Option },
            T::Number | T::Rating | T::Progress | T::AutoNumber | T::TimeTracking => Shape::Num, T::Date | T::Timeline | T::Week => Shape::Date, T::CreatedLog | T::UpdatedLog => Shape::Time, T::Checkbox => Shape::Bool,
            T::Tags | T::People | T::Vote | T::Relation | T::Dependency | T::Record | T::File => Shape::List, _ => Shape::Text,
        }
    }
    /// Safe to ask a stranger on a public form: reveals no people, records or other boards.
    pub fn public(self) -> bool { !self.readonly() && !matches!(self, T::People | T::Vote | T::Relation | T::Dependency | T::Record | T::Doc) || self == T::File }
}

pub fn slug(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars().flat_map(char::to_lowercase) { if c.is_ascii_alphanumeric() { o.push(c) } else if !o.is_empty() && !o.ends_with('_') { o.push('_') } if o.len() >= 40 { break; } }
    o.trim_matches('_').to_string()
}
pub fn valid_key(k: &str) -> bool { (1..=63).contains(&k.len()) && k.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_') }

// ───────────── options ─────────────
pub fn options(settings: &Value) -> &[Value] { settings["options"].as_array().map(Vec::as_slice).unwrap_or_default() }
fn sget<'a>(v: &'a Value, k: &str) -> &'a str { v[k].as_str().unwrap_or("") }
fn multi(settings: &Value) -> bool { settings["multiple"].as_bool().unwrap_or(false) }
pub fn option<'a>(settings: &'a Value, id: &str) -> Option<&'a Value> { options(settings).iter().find(|o| sget(o, "id") == id) }
/// Accepts an option's id, or its label in any case, because people and scripts write labels.
pub fn option_id(settings: &Value, s: &str) -> Option<String> { option(settings, s).or_else(|| options(settings).iter().find(|o| sget(o, "label").trim().to_lowercase() == s.trim().to_lowercase())).map(|o| sget(o, "id").to_string()) }
/// Marked done, or, when a board marks nothing, named like it.
pub fn is_done(settings: &Value, id: &str) -> bool {
    let named = |o: &Value| matches!(sget(o, "label").trim().to_lowercase().as_str(), "done" | "complete" | "completed" | "closed" | "resolved" | "shipped" | "finished");
    let marked = options(settings).iter().any(|o| o["done"].as_bool() == Some(true));
    option(settings, id).is_some_and(|o| if marked { o["done"].as_bool() == Some(true) } else { named(o) })
}
/// Returns `settings` with an option for each label it lacked.
pub fn with_labels(settings: &Value, labels: &[String]) -> Value {
    let mut s = if settings.is_object() { settings.clone() } else { json!({}) };
    for l in labels { let l = l.trim(); if !l.is_empty() && option_id(&s, l).is_none() { let mut o = options(&s).to_vec(); o.push(json!({"label": l.chars().take(200).collect::<String>()})); s["options"] = o.into(); fill_options(&mut s); } }
    s
}
fn fill_options(s: &mut Value) {
    let Some(list) = s["options"].as_array().cloned() else { return };
    let mut used: Vec<String> = list.iter().filter_map(|o| o["id"].as_str().map(Into::into)).collect();
    let mut out = vec![];
    for (i, mut o) in list.into_iter().enumerate() {
        if sget(&o, "id").is_empty() { let base = Some(slug(sget(&o, "label"))).filter(|s| !s.is_empty()).unwrap_or_else(|| "option".into()); let mut id = base.clone(); let mut n = 2; while used.contains(&id) { id = format!("{base}_{n}"); n += 1; } used.push(id.clone()); o["id"] = id.into(); }
        if sget(&o, "color").is_empty() { o["color"] = PALETTE[i % PALETTE.len()].into(); }
        if !o["position"].is_number() { o["position"] = i.into(); }
        out.push(o);
    }
    s["options"] = out.into();
}

/// Checks and completes a column's settings. Unknown keys are kept: views and integrations add their own.
pub fn normalize_settings(ty: T, settings: &Value) -> R<Value> {
    let given = match settings { Value::Null => Map::new(), Value::Object(m) => m.clone(), _ => return Err("Settings must be an object".into()) };
    let mut s = ty.default_settings();
    for (k, v) in given { s[k] = v; }
    if s.to_string().len() > 200_000 { return Err("These settings are too large".into()); }
    let one_of = |s: &Value, k: &str, set: &[&str]| if s[k].is_null() || s[k].as_str().is_some_and(|x| set.contains(&x)) { Ok(()) } else { Err(format!("`{k}` must be one of {}", set.join(", "))) };
    if ty.has_options() {
        let Some(o) = s["options"].as_array() else { return Err("Options must be a list".into()) };
        if o.len() > 500 { return Err("A column can have at most 500 options".into()); }
        let mut ids = std::collections::HashSet::new();
        for x in o {
            if !x.is_object() || sget(x, "label").chars().count() > 200 || (sget(x, "label").trim().is_empty() && sget(x, "id").is_empty()) { return Err("Every option needs a label of up to 200 characters".into()); }
            if !x["id"].is_null() { let id = sget(x, "id"); if id.is_empty() || id.len() > 100 || id.contains(char::is_control) { return Err("Option ids must be short text".into()); } if !ids.insert(id) { return Err(format!("Option id `{id}` is used twice")); } }
            if !x["color"].is_null() && !hex_color(sget(x, "color")) { return Err("Option colors look like #30a46c".into()); }
        }
        fill_options(&mut s);
    }
    one_of(&s, "footer", &["sum", "avg", "min", "max", "median", "count", "filled", "empty", "unique", "percent_filled", "none"])?;
    match ty {
        T::Number => { one_of(&s, "unit_position", &["left", "right"])?; if !s["decimals"].is_null() && !s["decimals"].as_u64().is_some_and(|d| d <= 10) { return Err("`decimals` must be 0 to 10".into()); } }
        T::Rating => if !s["max"].as_u64().is_some_and(|m| (1..=10).contains(&m)) { return Err("`max` must be 1 to 10".into()); },
        T::Formula => { let e = s["expression"].as_str().ok_or("`expression` must be text")?; if !e.trim().is_empty() { Formula::parse(e)?; } }
        T::Mirror | T::Rollup => { one_of(&s, "agg", AGGS)?; for k in ["relation_column", "source_column"] { if !s[k].is_null() && !s[k].is_string() { return Err(format!("`{k}` must be a column key")); } } if !s["filter"].is_null() { crate::filter::Filter::parse(&s["filter"])?; } }
        T::Relation => if !s["board_ids"].as_array().is_some_and(|a| a.len() <= 50 && a.iter().all(is_uuid)) { return Err("`board_ids` must be a list of board ids".into()); },
        T::Record if crate::registry::title_of(sget(&s, "resource")).is_none() || sget(&s, "resource") == "items" => return Err("`resource` must be a kind of record, such as companies".into()),
        _ => {}
    }
    check_rules(ty, &s)?;
    if !s["default"].is_null() { if ty.readonly() { return Err("This column is calculated and can't have a default".into()); } s["default"] = validate(ty, &s["default"], &s).map_err(|e| format!("Default value: {e}"))?; }
    Ok(s)
}

// ───────────── rules a value must meet ─────────────
/// Types whose text can be held to a pattern.
pub fn patterned(ty: T) -> bool { matches!(ty, T::Text | T::LongText | T::Email | T::Phone | T::Link) }
/// Types that can have a lowest and highest value.
pub fn ranged(ty: T) -> bool { matches!(ty, T::Number | T::Progress | T::Date) }
fn whole(p: &str) -> R<regex::Regex> { regex::RegexBuilder::new(&format!("^(?:{p})$")).size_limit(1 << 20).build().map_err(|_| "That pattern isn't valid".to_string()) }
fn check_rules(ty: T, s: &Value) -> R<()> {
    if patterned(ty) && !s["pattern"].is_null() { let p = s["pattern"].as_str().ok_or("`pattern` must be text")?; if p.len() > 500 { return Err("That pattern is too long".into()); } whole(p)?; }
    if ty == T::Number || ty == T::Progress { let at = |k: &str| if s[k].is_null() { Ok(None) } else { number(&s[k]).map(Some).map_err(|e| format!("`{k}` {e}")) }; if let (Some(a), Some(b)) = (at("min")?, at("max")?) && a > b { return Err("The lowest value is above the highest".into()); } }
    if ty == T::Date { let at = |k: &str| if s[k].is_null() { Ok(None) } else { date(&s[k]).map(Some).map_err(|e| format!("`{k}` {e}")) }; if let (Some(a), Some(b)) = (at("min")?, at("max")?) && a > b { return Err("The first allowed day is after the last".into()); } }
    if matches!(ty, T::Relation | T::Record) && !s["on_delete"].is_null() && !s["on_delete"].as_str().is_some_and(|x| ["keep", "clear", "refuse"].contains(&x)) { return Err("`on_delete` must be keep, clear or refuse".into()); }
    Ok(())
}
/// Whether a stored value is within the column's range and pattern.
pub fn within_rules(ty: T, v: &Value, s: &Value) -> R<()> {
    if v.is_null() { return Ok(()); }
    if patterned(ty) && let Some(p) = s["pattern"].as_str().filter(|p| !p.is_empty()) {
        let t = match v { Value::Object(_) => ["url", "email", "phone"].iter().find_map(|k| v[*k].as_str()).unwrap_or(""), o => o.as_str().unwrap_or("") };
        if !whole(p)?.is_match(t) { return Err(match sget(s, "pattern_hint").trim() { "" => format!("must match the pattern {p}"), h => format!("must look like {h}") }); }
    }
    if ty == T::Number || ty == T::Progress { let n = number(v)?; if let Some(m) = dec(&s["min"]).filter(|m| n < *m) { return Err(format!("must be at least {}", m.normalize())); } if let Some(m) = dec(&s["max"]).filter(|m| n > *m) { return Err(format!("must be at most {}", m.normalize())); } }
    if ty == T::Date && let Some(d) = v["date"].as_str() { if s["min"].as_str().is_some_and(|m| d < m) { return Err(format!("must be on or after {}", sget(s, "min"))); } if s["max"].as_str().is_some_and(|m| d > m) { return Err(format!("must be on or before {}", sget(s, "max"))); } }
    Ok(())
}

// ───────────── values ─────────────
fn is_uuid(v: &Value) -> bool { v.as_str().is_some_and(|s| uuid::Uuid::parse_str(s).is_ok()) }
fn hex_color(s: &str) -> bool { s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit()) }
fn uuid(s: &str) -> R<String> { uuid::Uuid::parse_str(s.trim()).map(|u| u.to_string()).map_err(|_| "must be an id".into()) }
fn text(v: &Value, max: usize) -> R<String> { let s = match v { Value::String(s) => s.clone(), Value::Number(n) => n.to_string(), _ => return Err("must be text".into()) }; if s.chars().count() > max { return Err(format!("must be at most {max} characters")); } Ok(s.replace('\0', "")) }
fn strings(v: &Value) -> R<Vec<String>> { match v { Value::String(s) => Ok(vec![s.clone()]), Value::Array(a) if a.len() <= 1000 => a.iter().map(|x| x.as_str().or_else(|| x["id"].as_str()).map(Into::into).ok_or_else(|| "must be a list of text".to_string())).collect(), Value::Array(_) => Err("has too many entries".into()), _ => Err("must be a list".into()) } }
fn dedup(v: Vec<String>) -> Vec<String> { let mut seen = std::collections::HashSet::new(); v.into_iter().filter(|x| seen.insert(x.clone())).collect() }
fn number(v: &Value) -> R<Decimal> { if v.is_string() || v.is_number() { dec(v).ok_or_else(|| "must be a number".to_string()) } else { Err("must be a number".into()) } }
fn hour(s: &str) -> R<String> { chrono::NaiveTime::parse_from_str(s.trim(), "%H:%M").or_else(|_| chrono::NaiveTime::parse_from_str(s.trim(), "%H:%M:%S")).map(|t| t.format("%H:%M").to_string()).map_err(|_| "must be a time such as 14:30".into()) }
fn date(v: &Value) -> R<String> { v.as_str().and_then(|s| if s.len() == 10 || parse_time(s).is_some() { parse_date(s) } else { None }).map(|d| d.to_string()).ok_or_else(|| "must be a real date (YYYY-MM-DD)".into()) }
fn labelled(v: &Value, key: &str, check: &dyn Fn(&str) -> R<String>) -> R<Value> {
    if let Value::Object(m) = v { let x = m.get(key).and_then(Value::as_str).unwrap_or(""); if x.trim().is_empty() { return Ok(Value::Null); } let t = m.get("text").and_then(Value::as_str).unwrap_or("").trim(); let mut o = json!({}); o[key] = check(x.trim())?.into(); if !t.is_empty() { o["text"] = t.chars().take(500).collect::<String>().into(); } return Ok(o); }
    let s = text(v, 2000)?; if s.trim().is_empty() { Ok(Value::Null) } else { Ok(check(s.trim())?.into()) }
}
fn url(s: &str) -> R<String> {
    if s.len() > 2000 || s.contains(char::is_whitespace) || s.contains(char::is_control) { return Err("must be a web address".into()); }
    let l = s.to_lowercase();
    if ["http://", "https://", "mailto:", "tel:"].iter().any(|p| l.starts_with(p) && l.len() > p.len()) { return Ok(s.into()); }
    // Bare domains get https; any other scheme (javascript:, data:) is refused.
    if !l.contains(':') && l.contains('.') { Ok(format!("https://{s}")) } else { Err("must be a web address starting with https://".into()) }
}
fn email(s: &str) -> R<String> { let ok = s.len() < 255 && !s.contains(|c: char| c.is_whitespace() || c.is_control() || "<>\",;".contains(c)) && s.split_once('@').is_some_and(|(a, b)| !a.is_empty() && b.contains('.') && !b.contains('@') && !b.starts_with('.') && !b.ends_with('.')); if ok { Ok(s.into()) } else { Err("must be an email address".into()) } }
fn phone(s: &str) -> R<String> { let digits = s.chars().filter(char::is_ascii_digit).count(); if (3..=20).contains(&digits) && s.chars().all(|c| c.is_ascii_digit() || " +-().x/#*".contains(c)) { Ok(s.into()) } else { Err("must be a phone number".into()) } }

/// Checks a cell and returns the one stored form of it. `null`, blank text and empty lists all mean "clear".
pub fn validate(ty: T, v: &Value, settings: &Value) -> R<Value> { let v = fits(ty, v, settings)?; within_rules(ty, &v, settings)?; Ok(v) }
/// The type alone, without range and pattern: a changed column keeps values its new rules would refuse.
fn fits(ty: T, v: &Value, settings: &Value) -> R<Value> {
    if v.is_null() { return Ok(Value::Null); }
    if ty.readonly() { return Err("is calculated and can't be set".into()); }
    if v.as_str() == Some("") || v.as_array().is_some_and(Vec::is_empty) { return Ok(Value::Null); }
    let list = |v: Vec<String>| if v.is_empty() { Value::Null } else { json!(v) };
    let opt = |s: &str| option_id(settings, s).ok_or_else(|| format!("has no option `{}`", s.chars().take(60).collect::<String>()));
    let ids = |max: Option<usize>| -> R<Vec<String>> { let l = dedup(strings(v)?.iter().map(|s| uuid(s)).collect::<R<_>>()?); if max.is_some_and(|m| l.len() > m) { return Err("allows only one entry".into()); } Ok(l) };
    let single = || (settings["multiple"].as_bool() == Some(false)).then_some(1);
    Ok(match ty {
        T::Text => text(v, 10_000)?.into(), T::LongText => text(v, 100_000)?.into(),
        T::Link => labelled(v, "url", &url)?, T::Email => labelled(v, "email", &email)?, T::Phone => labelled(v, "phone", &phone)?,
        T::Number => num(number(v)?),
        T::Progress => { let n = number(v)?; if n < Decimal::ZERO || n > Decimal::ONE_HUNDRED { return Err("must be 0 to 100".into()); } num(n) }
        T::Rating => { let (n, max) = (number(v)?, Decimal::from(settings["max"].as_u64().unwrap_or(5))); if n < Decimal::ZERO || n > max || !n.fract().is_zero() { return Err(format!("must be a whole number from 0 to {max}")); } if n.is_zero() { Value::Null } else { num(n) } }
        T::Status => opt(v.as_str().ok_or("must be an option")?)?.into(),
        T::Dropdown if !multi(settings) => { let l = strings(v)?; if l.len() != 1 { return Err("allows only one option".into()); } opt(&l[0])?.into() }
        T::Dropdown | T::Tags => list(dedup(strings(v)?.iter().map(|s| opt(s)).collect::<R<_>>()?)),
        T::Checkbox => match v { Value::Bool(b) => Value::Bool(*b), Value::String(s) if s.eq_ignore_ascii_case("true") => true.into(), Value::String(s) if s.eq_ignore_ascii_case("false") => false.into(), _ => return Err("must be true or false".into()) },
        T::Date => {
            let (d, t) = match v { Value::Object(m) => (m.get("date").cloned().unwrap_or(Value::Null), m.get("time").cloned().unwrap_or(Value::Null)), Value::String(s) => (v.clone(), if s.len() > 10 { parse_time(s).map(|t| t.format("%H:%M").to_string().into()).unwrap_or(Value::Null) } else { Value::Null }), _ => return Err("must be a date".into()) };
            if d.is_null() || d == "" { return Ok(Value::Null); }
            let mut o = json!({"date": date(&d)?});
            if let Some(t) = t.as_str().filter(|t| !t.is_empty()) { o["time"] = hour(t)?.into(); }
            o
        }
        T::Timeline => { let pick = |a: &str, b: &str| if v[a].is_null() || v[a] == "" { v[b].clone() } else { v[a].clone() }; if !v.is_object() { return Err("must have a start and an end".into()); } let (a, b) = (pick("start", "end"), pick("end", "start")); if a.is_null() || a == "" { return Ok(Value::Null); } let (a, b) = (date(&a)?, date(&b)?); if b < a { return Err("must end on or after its start".into()); } json!({"start": a, "end": b}) }
        T::Week => { let d = if v.is_object() { date(&v["start"])? } else { date(v)? }; let start = parse_date(&d).ok_or("must be a real date")?; let start = if v.is_object() { start } else { week_of(start).0 }; json!({"start": start.to_string(), "end": (start + chrono::Days::new(6)).to_string()}) }
        T::Hour => hour(v.as_str().ok_or("must be a time such as 14:30")?)?.into(),
        T::People => {
            let entries = match v { Value::Array(a) => a.clone(), o => vec![o.clone()] };
            if entries.len() > 200 { return Err("has too many people".into()); }
            let mut out: Vec<Value> = vec![];
            for e in entries { let (id, kind) = match &e { Value::String(s) => (s.as_str(), "user"), o => (o["id"].as_str().ok_or("must be a list of people")?, o["kind"].as_str().unwrap_or("user")) }; if !["user", "team"].contains(&kind) { return Err("must list people or teams".into()); } let p = json!({"id": uuid(id)?, "kind": kind}); if !out.contains(&p) { out.push(p); } }
            if single().is_some() && out.len() > 1 { return Err("allows only one person".into()); }
            out.into()
        }
        T::Country => { let s = v.as_str().ok_or("must be a country code")?.trim(); COUNTRIES.iter().find(|(c, n)| c.eq_ignore_ascii_case(s) || n.eq_ignore_ascii_case(s)).map(|c| c.0.into()).ok_or("must be a country code such as DE")? }
        T::Location => {
            if let Value::String(s) = v { return Ok(json!({"address": text(&s.clone().into(), 500)?})); }
            let m = v.as_object().ok_or("must be a place")?; let mut o = json!({"address": m.get("address").map(|a| if a.is_null() { Ok(String::new()) } else { text(a, 500) }).unwrap_or(Ok(String::new()))?});
            for (k, lim) in [("lat", 90), ("lng", 180)] { if let Some(x) = m.get(k).filter(|x| !x.is_null()) { let n = number(x)?; if n.abs() > Decimal::from(lim) { return Err(format!("has an impossible {k}")); } o[k] = num(n); } }
            if o["address"] == "" && o["lat"].is_null() { Value::Null } else { o }
        }
        T::Color => { let s = v.as_str().unwrap_or("").to_lowercase(); if !hex_color(&s) { return Err("must be a color such as #30a46c".into()); } s.into() }
        T::Timezone => { let s = v.as_str().unwrap_or(""); s.parse::<chrono_tz::Tz>().map_err(|_| "must be a time zone such as Europe/Berlin")?.name().into() }
        T::Vote => list(ids(None)?), T::Relation | T::Record => list(ids(single())?), T::Doc => ids(Some(1))?.remove(0).into(),
        T::Dependency => {
            let a = match v { Value::Array(a) if a.len() <= 200 => a.clone(), Value::Array(_) => return Err("has too many entries".into()), o => vec![o.clone()] };
            let mut out: Vec<Value> = vec![];
            for e in a {
                let id = uuid(e.as_str().or_else(|| e["id"].as_str()).ok_or("must list items")?)?;
                let kind = match e.get("type") { None | Some(Value::Null) => Dep::FS, Some(t) => t.as_str().and_then(Dep::parse).ok_or("types are FS, SS, FF or SF")? };
                let lag = match e.get("lag") { None | Some(Value::Null) => 0, Some(l) => l.as_i64().filter(|l| l.abs() <= 3650).ok_or("lag must be a whole number of days")? };
                out.retain(|o| o["id"] != id.as_str()); out.push(json!({"id": id, "type": kind.key(), "lag": lag}));
            }
            out.into()
        }
        T::File | T::TimeTracking | T::Formula | T::Mirror | T::Rollup | T::AutoNumber | T::ItemId | T::CreatedLog | T::UpdatedLog | T::Button => return Err("is calculated and can't be set".into()),
    })
}

/// Whether a stored value says anything. An unticked box counts as an answer nobody gave.
pub fn is_blank(v: &Value) -> bool { match v { Value::Null | Value::Bool(false) => true, Value::String(s) => s.trim().is_empty(), Value::Array(a) => a.is_empty(), _ => false } }

/// The value as filters and sorts see it: option ids, person ids, dates.
pub fn raw(ty: T, v: &Value, settings: &Value) -> Val {
    let s = |x: &Value| x.as_str().map(|s| Val::Str(s.into())).unwrap_or(Val::Null);
    match ty.shape(settings) {
        Shape::Num => dec(v).map(Val::Num).unwrap_or(Val::Null),
        Shape::Date => v["date"].as_str().or_else(|| v["start"].as_str()).and_then(parse_date).map(Val::Date).unwrap_or(Val::Null),
        Shape::Bool => Val::Bool(v.as_bool().unwrap_or(false)),
        Shape::List => Val::List(match v { Value::Array(a) => a.iter().filter_map(|x| x.as_str().or_else(|| x["id"].as_str()).map(Into::into)).collect(), Value::String(s) => vec![s.clone()], _ => vec![] }),
        _ => match v { Value::Object(_) => Val::Str(to_text(ty, v, settings, &|_| None)), o => s(o) },
    }
}
/// The value as people and formulas read it: labels, names, dates. `names` resolves ids of people and records.
pub fn display(ty: T, v: &Value, settings: &Value, names: &dyn Fn(&str) -> Option<String>) -> Val {
    if v.is_null() { return if ty == T::Checkbox { Val::Bool(false) } else { Val::Null }; }
    let label = |id: &str| option(settings, id).map(|o| sget(o, "label").to_string());
    match (ty, raw(ty, v, settings)) {
        (T::Date, Val::Date(d)) => match v["time"].as_str().and_then(|t| chrono::NaiveTime::parse_from_str(t, "%H:%M").ok()) { Some(t) => Val::Time(d.and_time(t)), None => Val::Date(d) },
        (T::Status | T::Dropdown, Val::Str(id)) => label(&id).map(Val::Str).unwrap_or(Val::Null),
        (T::Dropdown | T::Tags, Val::List(l)) => Val::List(l.iter().filter_map(|i| label(i)).collect()),
        (T::People | T::Relation | T::Record | T::Dependency, Val::List(l)) => Val::List(l.iter().filter_map(|i| names(i)).collect()),
        (T::Vote, Val::List(l)) => Val::Num(l.len().into()),
        (T::Doc, Val::Str(id)) => names(&id).map(Val::Str).unwrap_or(Val::Null),
        (_, x) => x,
    }
}
pub fn to_text(ty: T, v: &Value, settings: &Value, names: &dyn Fn(&str) -> Option<String>) -> String {
    if v.is_null() { return String::new(); }
    let pair = |k: &str| match v { Value::Object(_) => match (sget(v, "text"), sget(v, k)) { ("", x) => x.to_string(), (t, x) => format!("{t} <{x}>") }, o => o.as_str().unwrap_or("").into() };
    match ty {
        T::Link => pair("url"), T::Email => pair("email"), T::Phone => pair("phone"),
        T::Timeline | T::Week => format!("{} – {}", sget(v, "start"), sget(v, "end")),
        T::Location => match sget(v, "address") { "" => format!("{}, {}", v["lat"], v["lng"]), a => a.into() },
        T::Country => { let c = v.as_str().unwrap_or(""); COUNTRIES.iter().find(|x| x.0 == c).map(|x| x.1).unwrap_or(c).into() }
        T::Checkbox => if v == true { "Yes".into() } else { "No".into() },
        _ => display(ty, v, settings, names).text(),
    }
}

/// Converts a stored value to another type through what it says, or None when it can't be kept.
pub fn convert(from: T, v: &Value, from_settings: &Value, to: T, to_settings: &Value, names: &dyn Fn(&str) -> Option<String>) -> Option<Value> {
    if v.is_null() || to.readonly() { return None; }
    let done = |v: Value| fits(to, &v, to_settings).ok().filter(|v| !v.is_null());
    if from == to && let Some(x) = done(v.clone()) { return Some(x); }
    let t = to_text(from, v, from_settings, names);
    match (from, to) {
        (T::Date, T::Timeline) => done(json!({"start": v["date"], "end": v["date"]})), (T::Date, T::Week) => done(v["date"].clone()), (T::Timeline | T::Week, T::Date) => done(v["start"].clone()), (T::Week, T::Timeline) => done(v.clone()),
        (T::Date, T::Hour) => done(v["time"].clone()),
        (T::Relation | T::Record, T::Dependency) | (T::Dependency, T::Relation) => None,
        (T::Email | T::Link | T::Phone, T::Email | T::Link | T::Phone | T::Text | T::LongText) => { let k = match from { T::Email => "email", T::Link => "url", _ => "phone" }; done(match v { Value::Object(_) => v[k].clone(), o => o.clone() }) }
        (T::Checkbox, T::Status) => { let id = options(to_settings).iter().find(|o| is_done(to_settings, sget(o, "id")) == (v == true)).map(|o| o["id"].clone())?; done(id) }
        (T::Status, T::Checkbox) => Some(is_done(from_settings, v.as_str()?).into()),
        (T::Status, T::Progress) => Some(if is_done(from_settings, v.as_str()?) { 100 } else { 0 }.into()),
        (_, T::Checkbox) => Some(match raw(from, v, from_settings) { Val::Num(n) => !n.is_zero(), _ => matches!(t.trim().to_lowercase().as_str(), "true" | "yes" | "y" | "1" | "x" | "done" | "✓") }.into()),
        (_, T::Number | T::Progress | T::Rating) => { let core: String = t.chars().filter(|c| c.is_ascii_digit() || ".,-".contains(*c)).collect(); let n = parse_num(&core)?; done(num(if to == T::Rating { n.round() } else { n })) }
        (_, T::Dropdown | T::Tags) => { let l: Vec<String> = labels(from, v, from_settings, names).into_iter().filter_map(|l| option_id(to_settings, &l)).collect(); if to == T::Dropdown && !multi(to_settings) { done(l.first()?.clone().into()) } else { done(json!(l)) } }
        (_, T::Date) => done(relative_date(t.trim(), Default::default()).filter(|_| !t.starts_with('@'))?.to_string().into()),
        (T::Relation | T::Record | T::People | T::Vote | T::Dependency | T::Doc, T::Relation | T::Record | T::People | T::Vote | T::Doc) => None,
        _ => done(t.trim().into()),
    }
}
/// The labels a value would need as options in an option column.
pub fn labels(from: T, v: &Value, settings: &Value, names: &dyn Fn(&str) -> Option<String>) -> Vec<String> {
    let l = match display(from, v, settings, names) { Val::List(l) => l, _ => { let t = to_text(from, v, settings, names); if from == T::Text { t.split([',', ';']).map(|s| s.trim().to_string()).collect() } else { vec![t] } } };
    l.into_iter().filter(|s| !s.trim().is_empty()).map(|s| s.trim().chars().take(200).collect()).collect()
}

/// ISO 3166-1.
pub const COUNTRIES: &[(&str, &str)] = &[("AF","Afghanistan"),("AX","Åland Islands"),("AL","Albania"),("DZ","Algeria"),("AS","American Samoa"),("AD","Andorra"),("AO","Angola"),("AI","Anguilla"),("AQ","Antarctica"),("AG","Antigua and Barbuda"),("AR","Argentina"),("AM","Armenia"),("AW","Aruba"),("AU","Australia"),("AT","Austria"),("AZ","Azerbaijan"),("BS","Bahamas"),("BH","Bahrain"),("BD","Bangladesh"),("BB","Barbados"),("BY","Belarus"),("BE","Belgium"),("BZ","Belize"),("BJ","Benin"),("BM","Bermuda"),("BT","Bhutan"),("BO","Bolivia"),("BQ","Bonaire, Sint Eustatius and Saba"),("BA","Bosnia and Herzegovina"),("BW","Botswana"),("BV","Bouvet Island"),("BR","Brazil"),("IO","British Indian Ocean Territory"),("BN","Brunei"),("BG","Bulgaria"),("BF","Burkina Faso"),("BI","Burundi"),("CV","Cabo Verde"),("KH","Cambodia"),("CM","Cameroon"),("CA","Canada"),("KY","Cayman Islands"),("CF","Central African Republic"),("TD","Chad"),("CL","Chile"),("CN","China"),("CX","Christmas Island"),("CC","Cocos Islands"),("CO","Colombia"),("KM","Comoros"),("CG","Congo"),("CD","DR Congo"),("CK","Cook Islands"),("CR","Costa Rica"),("CI","Côte d'Ivoire"),("HR","Croatia"),("CU","Cuba"),("CW","Curaçao"),("CY","Cyprus"),("CZ","Czechia"),("DK","Denmark"),("DJ","Djibouti"),("DM","Dominica"),("DO","Dominican Republic"),("EC","Ecuador"),("EG","Egypt"),("SV","El Salvador"),("GQ","Equatorial Guinea"),("ER","Eritrea"),("EE","Estonia"),("SZ","Eswatini"),("ET","Ethiopia"),("FK","Falkland Islands"),("FO","Faroe Islands"),("FJ","Fiji"),("FI","Finland"),("FR","France"),("GF","French Guiana"),("PF","French Polynesia"),("TF","French Southern Territories"),("GA","Gabon"),("GM","Gambia"),("GE","Georgia"),("DE","Germany"),("GH","Ghana"),("GI","Gibraltar"),("GR","Greece"),("GL","Greenland"),("GD","Grenada"),("GP","Guadeloupe"),("GU","Guam"),("GT","Guatemala"),("GG","Guernsey"),("GN","Guinea"),("GW","Guinea-Bissau"),("GY","Guyana"),("HT","Haiti"),("HM","Heard Island and McDonald Islands"),("VA","Holy See"),("HN","Honduras"),("HK","Hong Kong"),("HU","Hungary"),("IS","Iceland"),("IN","India"),("ID","Indonesia"),("IR","Iran"),("IQ","Iraq"),("IE","Ireland"),("IM","Isle of Man"),("IL","Israel"),("IT","Italy"),("JM","Jamaica"),("JP","Japan"),("JE","Jersey"),("JO","Jordan"),("KZ","Kazakhstan"),("KE","Kenya"),("KI","Kiribati"),("KP","North Korea"),("KR","South Korea"),("KW","Kuwait"),("KG","Kyrgyzstan"),("LA","Laos"),("LV","Latvia"),("LB","Lebanon"),("LS","Lesotho"),("LR","Liberia"),("LY","Libya"),("LI","Liechtenstein"),("LT","Lithuania"),("LU","Luxembourg"),("MO","Macao"),("MG","Madagascar"),("MW","Malawi"),("MY","Malaysia"),("MV","Maldives"),("ML","Mali"),("MT","Malta"),("MH","Marshall Islands"),("MQ","Martinique"),("MR","Mauritania"),("MU","Mauritius"),("YT","Mayotte"),("MX","Mexico"),("FM","Micronesia"),("MD","Moldova"),("MC","Monaco"),("MN","Mongolia"),("ME","Montenegro"),("MS","Montserrat"),("MA","Morocco"),("MZ","Mozambique"),("MM","Myanmar"),("NA","Namibia"),("NR","Nauru"),("NP","Nepal"),("NL","Netherlands"),("NC","New Caledonia"),("NZ","New Zealand"),("NI","Nicaragua"),("NE","Niger"),("NG","Nigeria"),("NU","Niue"),("NF","Norfolk Island"),("MK","North Macedonia"),("MP","Northern Mariana Islands"),("NO","Norway"),("OM","Oman"),("PK","Pakistan"),("PW","Palau"),("PS","Palestine"),("PA","Panama"),("PG","Papua New Guinea"),("PY","Paraguay"),("PE","Peru"),("PH","Philippines"),("PN","Pitcairn"),("PL","Poland"),("PT","Portugal"),("PR","Puerto Rico"),("QA","Qatar"),("RE","Réunion"),("RO","Romania"),("RU","Russia"),("RW","Rwanda"),("BL","Saint Barthélemy"),("SH","Saint Helena"),("KN","Saint Kitts and Nevis"),("LC","Saint Lucia"),("MF","Saint Martin"),("PM","Saint Pierre and Miquelon"),("VC","Saint Vincent and the Grenadines"),("WS","Samoa"),("SM","San Marino"),("ST","Sao Tome and Principe"),("SA","Saudi Arabia"),("SN","Senegal"),("RS","Serbia"),("SC","Seychelles"),("SL","Sierra Leone"),("SG","Singapore"),("SX","Sint Maarten"),("SK","Slovakia"),("SI","Slovenia"),("SB","Solomon Islands"),("SO","Somalia"),("ZA","South Africa"),("GS","South Georgia"),("SS","South Sudan"),("ES","Spain"),("LK","Sri Lanka"),("SD","Sudan"),("SR","Suriname"),("SJ","Svalbard and Jan Mayen"),("SE","Sweden"),("CH","Switzerland"),("SY","Syria"),("TW","Taiwan"),("TJ","Tajikistan"),("TZ","Tanzania"),("TH","Thailand"),("TL","Timor-Leste"),("TG","Togo"),("TK","Tokelau"),("TO","Tonga"),("TT","Trinidad and Tobago"),("TN","Tunisia"),("TR","Türkiye"),("TM","Turkmenistan"),("TC","Turks and Caicos Islands"),("TV","Tuvalu"),("UG","Uganda"),("UA","Ukraine"),("AE","United Arab Emirates"),("GB","United Kingdom"),("US","United States"),("UM","U.S. Outlying Islands"),("UY","Uruguay"),("UZ","Uzbekistan"),("VU","Vanuatu"),("VE","Venezuela"),("VN","Vietnam"),("VG","British Virgin Islands"),("VI","U.S. Virgin Islands"),("WF","Wallis and Futuna"),("EH","Western Sahara"),("YE","Yemen"),("ZM","Zambia"),("ZW","Zimbabwe")];

#[cfg(test)]
mod tests {
    use super::*;
    const U: &str = "0190b0a0-0000-7000-8000-000000000001";
    const U2: &str = "0190b0a0-0000-7000-8000-000000000002";
    fn opts() -> Value { normalize_settings(T::Status, &json!({"options": [{"id": "a", "label": "To do"}, {"label": "Done", "done": true}]})).unwrap() }
    fn ok(ty: T, v: Value, s: &Value) -> Value { validate(ty, &v, s).unwrap_or_else(|e| panic!("{ty:?} {v}: {e}")) }
    #[test]
    fn every_type_round_trips_its_key_and_default_settings() {
        for t in T::ALL { assert_eq!(T::parse(t.key()), Some(*t)); normalize_settings(*t, &Value::Null).unwrap_or_else(|e| panic!("{t:?}: {e}")); assert_eq!(validate(*t, &Value::Null, &Value::Null), Ok(Value::Null)); }
        assert_eq!(COUNTRIES.len(), 249);
    }
    #[test]
    fn accepted_values_have_one_stored_form() {
        let n = json!({});
        for (ty, v, want) in [
            (T::Number, json!("1,200.50"), json!(1200.5)), (T::Number, json!(3), json!(3)), (T::Text, json!(""), Value::Null), (T::Date, json!("2026-01-31"), json!({"date": "2026-01-31"})), (T::Date, json!("2026-01-31T09:00:00Z"), json!({"date": "2026-01-31", "time": "09:00"})), (T::Date, json!({"date": "2026-01-31", "time": "9:05"}), json!({"date": "2026-01-31", "time": "09:05"})),
            (T::Timeline, json!({"start": "2026-01-01"}), json!({"start": "2026-01-01", "end": "2026-01-01"})), (T::Week, json!("2026-03-04"), json!({"start": "2026-03-02", "end": "2026-03-08"})), (T::Country, json!("germany"), json!("DE")), (T::Color, json!("#AABBCC"), json!("#aabbcc")), (T::Link, json!("example.com/a"), json!("https://example.com/a")),
            (T::People, json!([U, U]), json!([{"id": U, "kind": "user"}])), (T::Dependency, json!([U]), json!([{"id": U, "type": "FS", "lag": 0}])), (T::Relation, json!([]), Value::Null), (T::Timezone, json!("Europe/Berlin"), json!("Europe/Berlin")), (T::Location, json!("Paris"), json!({"address": "Paris"})), (T::Checkbox, json!("true"), json!(true)), (T::Rating, json!(0), Value::Null), (T::Doc, json!(U), json!(U)),
        ] { assert_eq!(ok(ty, v.clone(), &n), want, "{ty:?} {v}"); }
        let s = opts(); assert_eq!(ok(T::Status, json!("done"), &s), json!("done")); assert_eq!(ok(T::Status, json!("TO DO"), &s), json!("a")); assert_eq!(ok(T::Tags, json!(["Done", "done"]), &s), json!(["done"]));
    }
    #[test]
    fn bad_values_are_refused() {
        let n = json!({});
        for (ty, v) in [(T::Number, json!("abc")), (T::Number, json!(true)), (T::Date, json!("2026-02-30")), (T::Date, json!("tomorrow")), (T::Timeline, json!({"start": "2026-02-02", "end": "2026-02-01"})), (T::Hour, json!("25:00")), (T::Country, json!("ZZ")), (T::Color, json!("red")), (T::Link, json!("javascript:alert(1)")), (T::Link, json!({"url": "data:text/html,x"})), (T::Email, json!("nope")), (T::Phone, json!("call me")), (T::Timezone, json!("Mars/Base")), (T::Relation, json!(["x"])), (T::Relation, json!({"a": 1})), (T::Dependency, json!([{"id": U, "type": "XX"}])), (T::Progress, json!(101)), (T::Rating, json!(6)), (T::Rating, json!(1.5)), (T::Location, json!({"lat": 99, "lng": 0})), (T::Status, json!("missing")), (T::Formula, json!(5)), (T::Text, json!({"a": 1})), (T::Checkbox, json!("maybe")), (T::People, json!([{"id": U, "kind": "robot"}]))] { assert!(validate(ty, &v, &n).is_err(), "{ty:?} {v}"); }
        assert!(validate(T::Relation, &json!([U, U2]), &json!({"multiple": false})).is_err());
    }
    #[test]
    fn settings_are_completed_and_checked() {
        let s = opts(); assert_eq!(s["options"][1]["id"], "done"); assert!(s["options"][0]["color"].is_string());
        for (t, v) in [(T::Status, json!({"options": [{"id": "x", "label": "A"}, {"id": "x", "label": "B"}]})), (T::Status, json!({"options": [{"label": " "}]})), (T::Status, json!({"options": "no"})), (T::Formula, json!({"expression": "1+"})), (T::Rollup, json!({"agg": "explode"})), (T::Relation, json!({"board_ids": ["x"]})), (T::Record, json!({"resource": "pg_user"})), (T::Rating, json!({"max": 0})), (T::Number, json!({"decimals": 99})), (T::Text, json!([]))] { assert!(normalize_settings(t, &v).is_err(), "{t:?} {v}"); }
        assert!(is_done(&s, "done") && !is_done(&s, "a")); assert!(is_done(&json!({"options": [{"id": "z", "label": "Complete"}]}), "z"));
        let w = with_labels(&s, &["done".into(), "New".into(), "New".into()]); assert_eq!(options(&w).len(), 3); assert_eq!(w["options"][2]["id"], "new");
        assert_eq!(normalize_settings(T::Status, &json!({"options": [{"id": "a", "label": "Go"}], "default": "go"})).unwrap()["default"], "a");
    }
    #[test]
    fn rules_limit_values_but_not_conversions() {
        let s = normalize_settings(T::Text, &json!({"pattern": "[A-Z]{2} \\d+", "pattern_hint": "ZH 123"})).unwrap();
        assert_eq!(validate(T::Text, &json!("ZH 12"), &s), Ok(json!("ZH 12"))); assert_eq!(validate(T::Text, &json!("xZH 12"), &s), Err("must look like ZH 123".into()));
        let n = normalize_settings(T::Number, &json!({"min": 0, "max": 10})).unwrap(); assert!(validate(T::Number, &json!(10), &n).is_ok() && validate(T::Number, &json!(10.1), &n).is_err() && validate(T::Number, &json!(-1), &n).is_err());
        assert_eq!(convert(T::Text, &json!("99"), &json!({}), T::Number, &n, &|_| None), Some(json!(99)));
        let d = normalize_settings(T::Date, &json!({"min": "2026-01-01"})).unwrap(); assert!(validate(T::Date, &json!("2025-12-31"), &d).is_err() && validate(T::Date, &json!("2026-01-01"), &d).is_ok());
        for (t, v) in [(T::Number, json!({"min": 5, "max": 1})), (T::Text, json!({"pattern": "("})), (T::Relation, json!({"on_delete": "explode"})), (T::Number, json!({"min": 5, "default": 1}))] { assert!(normalize_settings(t, &v).is_err(), "{t:?} {v}"); }
    }
    #[test]
    fn conversion_keeps_meaning() {
        let (s, n) = (opts(), json!({})); let none = |_: &str| None;
        for (f, v, fs, t, ts, want) in [(T::Text, json!("$1,250.75"), &n, T::Number, &n, Some(json!(1250.75))), (T::Number, json!(12.5), &n, T::Text, &n, Some(json!("12.5"))), (T::Status, json!("done"), &s, T::Text, &n, Some(json!("Done"))), (T::Status, json!("done"), &s, T::Checkbox, &n, Some(json!(true))), (T::Text, json!("done"), &n, T::Status, &s, Some(json!("done"))), (T::Text, json!("zzz"), &n, T::Status, &s, None), (T::Date, json!({"date": "2026-01-01"}), &n, T::Timeline, &n, Some(json!({"start": "2026-01-01", "end": "2026-01-01"}))), (T::Text, json!("2026-01-01"), &n, T::Date, &n, Some(json!({"date": "2026-01-01"}))), (T::Text, json!("soon"), &n, T::Date, &n, None), (T::Checkbox, json!(true), &n, T::Status, &s, Some(json!("done"))), (T::Text, json!("To do, Done"), &n, T::Tags, &s, Some(json!(["a", "done"]))), (T::Email, json!({"email": "a@b.co", "text": "Al"}), &n, T::Text, &n, Some(json!("a@b.co"))), (T::Number, json!(1), &n, T::Formula, &n, None)] { assert_eq!(convert(f, &v, fs, t, ts, &none), want, "{f:?} {v} → {t:?}"); }
    }
    #[test]
    fn text_and_public_types() {
        assert_eq!(to_text(T::People, &json!([{"id": U, "kind": "user"}]), &json!({}), &|_| Some("Ada".into())), "Ada");
        assert_eq!(to_text(T::Link, &json!({"url": "https://x.co", "text": "X"}), &json!({}), &|_| None), "X <https://x.co>");
        assert_eq!(to_text(T::Country, &json!("DE"), &json!({}), &|_| None), "Germany");
        assert!(!T::People.public() && !T::Formula.public() && T::Text.public() && T::File.public());
        assert_eq!(slug("Due Date (EU)!"), "due_date_eu"); assert_eq!(slug("日本"), ""); assert!(valid_key("a_1") && !valid_key("a'b") && !valid_key(""));
    }
}
