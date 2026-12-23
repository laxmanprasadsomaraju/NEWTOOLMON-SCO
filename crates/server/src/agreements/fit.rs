//! Compares the kind of document and the places involved with what we know about each place's law. It can only warn: a
//! place we know nothing about is reported as not checked, and no answer ever says that something is fine.
use super::access::{Agreement, Recipient};
use axum::Json;
use serde::Serialize;
use serde_json::Value;
use std::{collections::BTreeSet, sync::LazyLock};

static DATA: LazyLock<Value> = LazyLock::new(|| serde_json::from_str(include_str!("../../data/jurisdictions.json")).unwrap_or_default());
pub async fn list_h(_: crate::ctx::Ctx) -> Json<&'static Value> { Json(&DATA) }

#[derive(Debug, Clone, Serialize)]
pub struct Finding { pub place: String, pub severity: String, pub text: String, pub reference: Option<String>, pub url: Option<String>, pub basis: String, pub checked: Option<String> }
fn unknown(place: &str, text: String) -> Finding { Finding { place: place.into(), severity: "caution".into(), text, reference: None, url: None, basis: "?".into(), checked: None } }

pub fn check(a: &Agreement, rs: &[Recipient]) -> Vec<Finding> {
    let places: BTreeSet<&str> = a.governing_law.as_deref().into_iter().chain(rs.iter().filter(|r| r.must_finish()).filter_map(|r| r.country.as_deref())).filter(|p| !p.is_empty()).collect();
    let mut out: Vec<Finding> = places.into_iter().flat_map(|p| place(p, &a.document_type)).collect();
    if a.governing_law.as_deref().is_none_or(str::is_empty) { out.push(unknown("", "Not checked: no governing law is set.".into())); }
    let nowhere = rs.iter().filter(|r| r.must_finish() && r.country.as_deref().is_none_or(str::is_empty)).count();
    if nowhere > 0 { out.push(unknown("", format!("Not checked: {nowhere} {} no country.", if nowhere == 1 { "signer has" } else { "signers have" }))); }
    out.sort_by_key(|f| match f.severity.as_str() { "stop" => 0, "caution" => 1, _ => 2 }); out
}
fn place(code: &str, document_type: &str) -> Vec<Finding> {
    let land = code.split('-').next().unwrap_or(code);
    let group = DATA["members"].as_object().into_iter().flatten().find(|(_, m)| m.as_array().is_some_and(|m| m.iter().any(|c| c == land))).map(|(g, _)| g.as_str());
    let mut keys = vec![land]; keys.extend(group); if code != land { keys.push(code); }
    let known: Vec<(&str, &Value)> = keys.into_iter().filter_map(|k| DATA["places"].get(k).map(|v| (k, v))).collect();
    if known.is_empty() { return vec![unknown(code, format!("Not checked: there are no rules on file for {code}."))]; }
    let s = |v: &Value| v.as_str().map(str::to_string);
    let mut out: Vec<Finding> = known.iter().flat_map(|(_, p)| p["rules"].as_array().into_iter().flatten()).filter(|r| r["types"].as_array().is_none_or(|t| t.iter().any(|t| t == document_type)))
        .map(|r| Finding { place: code.into(), severity: s(&r["severity"]).unwrap_or_default(), text: s(&r["text"]).unwrap_or_default(), reference: s(&r["reference"]), url: s(&r["url"]), basis: s(&r["basis"]).unwrap_or_else(|| "?".into()), checked: s(&DATA["checked"]) }).collect();
    if code != land && !known.iter().any(|k| k.0 == code) { out.push(unknown(code, format!("Not checked: there are no separate rules on file for {code}, only for {land}."))); }
    // The list is short, so silence about a document type means nothing was looked up, not that nothing applies.
    if !known.iter().flat_map(|k| k.1["rules"].as_array().into_iter().flatten()).any(|r| r["types"].as_array().is_some_and(|t| t.iter().any(|t| t == document_type))) {
        out.push(unknown(code, format!("Not checked: whether {code} has special rules for this type of document ({}).", document_type.replace('_', " "))));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn data_is_complete() {
        assert!(DATA["places"].as_object().unwrap().len() > 15);
        for (k, p) in DATA["places"].as_object().unwrap() { for r in p["rules"].as_array().unwrap() { assert!(["info", "caution", "stop"].contains(&r["severity"].as_str().unwrap()) && ["T", "O", "S", "?"].contains(&r["basis"].as_str().unwrap()) && !r["text"].as_str().unwrap().is_empty() && r["reference"].is_string(), "{k}"); } }
    }
    #[test]
    fn silence_is_never_approval() {
        let f = place("BR", "nda"); assert!(f.len() == 1 && f[0].text.starts_with("Not checked") && f[0].checked.is_none());
        assert!(place("IN", "will").iter().any(|f| f.severity == "stop")); assert!(place("DE", "will").iter().any(|f| f.severity == "caution" && f.place == "DE"));
        for p in ["DE", "US", "US-NY", "US-CA", "JP", "XX"] { let f = place(p, "nda"); assert!(f.iter().any(|f| f.text.starts_with("Not checked")), "{p}"); assert!(f.iter().all(|f| !["fine", "valid", "compliant", "allowed"].iter().any(|w| f.text.to_lowercase().contains(w)))); }
    }
}
