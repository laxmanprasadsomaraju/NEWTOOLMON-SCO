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
            _ => match serde_json::from_value(v.clone()) {
                Err(_) => Err(format!("invalid filter: {v}")),
                Ok(f) => Ok(f),
            },
        }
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
        assert!(Filter::parse(&json!({"and":[{"field":"a","op":"eq","value":1}]})).is_ok());
    }
    #[test]
    fn nested_typos_are_rejected() {
        assert!(Filter::parse(&json!({"and":[{"feild":"a","op":"eq"}]})).is_err());
    }
}
