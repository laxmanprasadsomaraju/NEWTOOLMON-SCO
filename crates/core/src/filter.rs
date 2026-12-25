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
pub enum Op { Eq, Ne, Gt, Gte, Lt, Lte, Contains, NotContains, StartsWith, In, NotIn, Empty, NotEmpty, Between, /** value: today|tomorrow|yesterday|this_week|next_week|last_week|this_month|next_month|last_month|overdue|{"next_days":n}|{"last_days":n} */ Within }

impl Default for Filter { fn default() -> Self { Filter::ALL } }

impl Filter {
    pub const ALL: Filter = Filter::All(Empty {});
    /// Parses user input. `null` and `{}` mean "everything"; anything malformed is an error, never "everything".
    pub fn parse(v: &Value) -> Result<Filter, String> {
        match v {
            Value::Null => Ok(Filter::ALL),
            Value::Object(m) if m.is_empty() => Ok(Filter::ALL),
            Value::Array(l) => Ok(Filter::And { and: l.iter().map(Filter::parse).collect::<Result<_, _>>()? }),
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
    pub fn and(self, other: Filter) -> Filter {
        match (self, other) { (Filter::All(_), f) | (f, Filter::All(_)) => f, (a, b) => Filter::And { and: vec![a, b] } }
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
    fn nested_typos_are_rejected() {
        assert!(Filter::parse(&json!({"and":[{"feild":"a","op":"eq"}]})).is_err());
    }
}
