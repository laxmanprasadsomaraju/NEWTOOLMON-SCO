use serde_json::Value;
use std::sync::LazyLock;

static LABELS: LazyLock<Value> = LazyLock::new(|| serde_json::from_str(include_str!("../data/labels.json")).expect("labels.json is valid"));

/// Our words in the reader's language, English when we don't have it; an unknown key comes back unchanged.
pub fn label(language: &str, key: &str) -> String {
    let Some(all) = LABELS.get(key) else { return key.to_string() };
    let base = language.split(['-', '_']).next().unwrap_or("").to_ascii_lowercase();
    all.get(&base).or_else(|| all.get("en")).and_then(Value::as_str).unwrap_or(key).to_string()
}
