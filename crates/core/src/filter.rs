//! One filter AST for boards, resources, dashboards, automations and saved views.
//! `{"and":[{"field":"status","op":"eq","value":"done"},{"or":[...]}]}`
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum Filter {
    And { and: Vec<Filter> },
    Or { or: Vec<Filter> },
    Not { not: Box<Filter> },
    Cond { field: String, op: Op, #[serde(default)] value: Value },
    /// `{}` matches everything. `Empty` rejects unknown keys, so a typo is an error rather than a match-all.
    All(Empty),
}
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Empty {}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Op { Eq, Ne, Gt, Gte, Lt, Lte, Contains, NotContains, StartsWith, In, NotIn, Empty, NotEmpty, Between, /** value: today|tomorrow|yesterday|this_week|next_week|last_week|this_month|next_month|last_month|this_quarter|next_quarter|last_quarter|this_year|next_year|last_year|overdue|{"next_days":n}|{"last_days":n} */ Within }

impl Default for Filter { fn default() -> Self { Filter::ALL } }

impl Filter {
    pub const ALL: Filter = Filter::All(Empty {});
    /// Parses user input. `null` and `{}` mean "everything"; anything malformed is an error, never "everything".
    pub fn parse(v: &Value) -> Result<Filter, String> {
        match v {
            Value::Null => Ok(Filter::ALL),
            Value::Object(m) if m.is_empty() => Ok(Filter::ALL),
            Value::Array(l) => Ok(Filter::And { and: l.iter().map(Filter::parse).collect::<Result<_, _>>()? }),
            _ if lettered(v) => Filter::parse(&spelled(v)?),
            _ => serde_json::from_value(v.clone()).map_err(|_| Self::why(v)),
        }
    }
    /// The part that can't be read, and what would be.
    fn why(v: &Value) -> String {
        let bad = |v: &Value| serde_json::from_value::<Filter>(v.clone()).is_err();
        for k in ["and", "or"] { if let Some(l) = v.get(k).and_then(Value::as_array) && let Some(x) = l.iter().find(|x| bad(x)) { return Self::why(x); } }
        if let Some(x) = v.get("not").filter(|x| bad(x)) { return Self::why(x); }
        let shown: String = v.to_string().chars().take(200).collect();
        if v.get("field").is_some_and(Value::is_string) && let Some(o) = v.get("op") && serde_json::from_value::<Op>(o.clone()).is_err() {
            return format!("`op` is eq, ne, gt, gte, lt, lte, contains, not_contains, starts_with, in, not_in, empty, not_empty, between or within, not {o}");
        }
        format!(r#"A filter is written {{"field":"status","op":"eq","value":"active"}}, several as {{"and":[…]}} or {{"or":[…]}}. This part can't be read: {shown}"#)
    }
    /// The same filter seen from the other end of a link: `owner_id` becomes `company_id.owner_id`.
    pub fn under(self, via: &str) -> Filter {
        let all = |l: Vec<Filter>| l.into_iter().map(|f| f.under(via)).collect();
        match self {
            Filter::And { and } => Filter::And { and: all(and) }, Filter::Or { or } => Filter::Or { or: all(or) }, Filter::Not { not } => Filter::Not { not: Box::new(not.under(via)) },
            Filter::Cond { field, op, value } => Filter::Cond { field: format!("{via}.{field}"), op, value }, f => f,
        }
    }
    pub fn and(self, other: Filter) -> Filter {
        match (self, other) { (Filter::All(_), f) | (f, Filter::All(_)) => f, (a, b) => Filter::And { and: vec![a, b] } }
    }
}

/// The other field a condition compares with: `{"field": "due_date"}` where a value could stand.
pub fn other(v: &Value) -> Option<&str> { v.as_object().filter(|m| m.len() == 1)?.get("field")?.as_str() }

fn lettered(v: &Value) -> bool { match v { Value::Object(m) => m.contains_key("where") || ["and", "or", "not"].iter().any(|k| m.get(*k).is_some_and(lettered)), Value::Array(l) => l.iter().any(lettered), _ => false } }
/// `{"where": [conditions], "logic": "(A and B) or C"}` as the filter it stands for. The first condition is A. Everything else stays as it is.
pub fn spelled(v: &Value) -> Result<Value, String> {
    let Value::Object(m) = v else { return Ok(match v { Value::Array(l) => l.iter().map(spelled).collect::<Result<_, _>>()?, v => v.clone() }) };
    let Some(list) = m.get("where") else { return Ok(Value::Object(m.iter().map(|(k, v)| Ok((k.clone(), if matches!(k.as_str(), "and" | "or" | "not") { spelled(v)? } else { v.clone() }))).collect::<Result<_, String>>()?)) };
    if let Some(k) = m.keys().find(|k| !matches!(k.as_str(), "where" | "logic")) { return Err(format!("Beside `where` stands only `logic`, not `{k}`")); }
    let list = list.as_array().ok_or("Send `where` as a list of conditions")?.iter().map(spelled).collect::<Result<Vec<_>, _>>()?; if list.len() > 100 { return Err("Use at most 100 conditions".into()); }
    let logic = match m.get("logic") { None | Some(Value::Null) => "", Some(l) => l.as_str().ok_or("Send `logic` as text, such as (A and B) or C")? };
    if logic.trim().is_empty() { return Ok(match list.len() { 0 => serde_json::json!({}), 1 => list.into_iter().next().unwrap(), _ => serde_json::json!({"and": list}) }); }
    if logic.len() > 1000 { return Err("That is too long. Use fewer conditions".into()); }
    let mut words = vec![]; let mut word = String::new();
    for c in logic.chars().chain([' ']) { if c.is_ascii_alphabetic() { word.push(c); continue; }
    if !word.is_empty() { words.push(std::mem::take(&mut word).to_uppercase()); } match c { '(' | ')' => words.push(c.into()), c if c.is_whitespace() => {} c => return Err(format!("`{c}` can't be read here. Write letters, and, or, not and brackets, such as (A and B) or C")) } }
    let mut at = 0; let mut used = vec![false; list.len()]; let out = any(&words, &mut at, &list, &mut used, 0)?;
    if let Some(w) = words.get(at) { return Err(if w == ")" { "There is one closing bracket too many".into() } else { format!("Write `and` or `or` before `{w}`") }); }
    if let Some(i) = used.iter().position(|u| !u) { return Err(format!("Condition {} isn't used in `{logic}`", letter(i))); } Ok(out)
}
pub fn letter(mut i: usize) -> String { let mut s = String::new(); loop { s.insert(0, (b'A' + (i % 26) as u8) as char); if i < 26 { return s; } i = i / 26 - 1; } }
fn joined(k: &str, mut l: Vec<Value>) -> Value { if l.len() == 1 { l.remove(0) } else { Value::Object([(k.to_string(), Value::Array(l))].into_iter().collect()) } }
fn any(w: &[String], at: &mut usize, list: &[Value], used: &mut [bool], deep: usize) -> Result<Value, String> { let mut l = vec![every(w, at, list, used, deep)?]; while w.get(*at).is_some_and(|x| x == "OR") { *at += 1; l.push(every(w, at, list, used, deep)?); } Ok(joined("or", l)) }
fn every(w: &[String], at: &mut usize, list: &[Value], used: &mut [bool], deep: usize) -> Result<Value, String> { let mut l = vec![one(w, at, list, used, deep)?]; while w.get(*at).is_some_and(|x| x == "AND") { *at += 1; l.push(one(w, at, list, used, deep)?); } Ok(joined("and", l)) }
fn one(w: &[String], at: &mut usize, list: &[Value], used: &mut [bool], deep: usize) -> Result<Value, String> {
    if deep > 12 { return Err("Those are too many brackets inside each other".into()); }
    let Some(x) = w.get(*at) else { return Err("Something is missing at the end".into()) }; *at += 1;
    match x.as_str() {
        "NOT" => { let v = one(w, at, list, used, deep + 1)?; Ok(serde_json::json!({"not": v})) }
        "(" => { let v = any(w, at, list, used, deep + 1)?; if w.get(*at).is_none_or(|x| x != ")") { return Err("A closing bracket is missing".into()); } *at += 1; Ok(v) }
        ")" | "AND" | "OR" => Err(format!("A letter is missing before `{}`", x.to_lowercase())),
        _ => match (0..list.len()).find(|i| letter(*i) == *x) { Some(i) => { used[i] = true; Ok(list[i].clone()) } None => Err(if list.is_empty() { "Add a condition first".into() } else { format!("There is no condition {x}. The last one is {}", letter(list.len() - 1)) }) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn malformed_filters_do_not_widen() {
        assert_eq!(Filter::parse(&json!({})).unwrap(), Filter::ALL);
        assert!(Filter::parse(&json!({"field":"a","op":"nope","value":1})).is_err());
        assert!(Filter::parse(&json!({"adn":[]})).is_err());
        assert!(Filter::parse(&json!([{"feild":"a","op":"eq"}])).is_err());
        assert_eq!(Filter::parse(&json!([{"field":"a","op":"eq","value":1}])), Filter::parse(&json!({"and":[{"field":"a","op":"eq","value":1}]})));
        let why = |v| Filter::parse(&v).unwrap_err();
        assert!(why(json!({"or":[{"field":"a","op":"is"}]})).starts_with("`op` is eq, ne") && why(json!({"status":"done"})).contains("This part can't be read: {\"status\":\"done\"}"));
        assert!(Filter::parse(&json!({"and":[{"field":"a","op":"eq","value":1}]})).is_ok());
    }
    #[test]
    fn letters_and_clicks_give_the_same_filter() {
        let c = |f: &str| json!({"field": f, "op": "eq", "value": 1}); let by = |logic: &str| spelled(&json!({"where": [c("a"), c("b"), c("c")], "logic": logic}));
        assert_eq!(by("(A and B) or C").unwrap(), json!({"or": [{"and": [c("a"), c("b")]}, c("c")]})); assert_eq!(by("a AND b or c").unwrap(), by("(A and B) or C").unwrap());
        assert_eq!(by("A and (B or not C)").unwrap(), json!({"and": [c("a"), {"or": [c("b"), {"not": c("c")}]}]})); assert_eq!(by("").unwrap(), json!({"and": [c("a"), c("b"), c("c")]}));
        assert_eq!(Filter::parse(&json!({"and": [c("z"), {"where": [c("a"), c("b")], "logic": "A or B"}]})), Filter::parse(&json!({"and": [c("z"), {"or": [c("a"), c("b")]}]})));
        for (l, says) in [("(A and B or C", "closing bracket is missing"), ("A and B) or C", "one closing"), ("A and or B", "letter is missing"), ("A B C", "`and` or `or`"), ("A and B", "Condition C"), ("A and B and D", "no condition D"), ("A and", "missing at the end"), ("A & B", "`&`")] { let e = by(l).unwrap_err(); assert!(e.contains(says), "{l}: {e}"); }
        assert_eq!((letter(0), letter(25), letter(26), letter(27)), ("A".into(), "Z".into(), "AA".into(), "AB".into()));
        assert_eq!(other(&json!({"field": "due"})), Some("due")); assert_eq!(other(&json!({"next_days": 3})), None);
    }
    #[test]
    fn nested_typos_are_rejected() {
        assert!(Filter::parse(&json!({"and":[{"feild":"a","op":"eq"}]})).is_err());
    }
}
