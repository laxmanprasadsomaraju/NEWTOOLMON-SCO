//! What a person can do with dashboards and reports, an agent can do too. Reads the table in docs/CHARTS.md and the map of controls.
use keystead_core::tools::TOOLS;
use serde_json::Value;

const DOC: &str = include_str!("../../../docs/CHARTS.md");
const MAP: &str = include_str!("../src/ui-map.json");
/// The same call, whatever its parts are named.
fn plain(p: &str) -> String { p.split('?').next().unwrap().split('/').map(|s| if s.starts_with('{') { "{}" } else { s }).collect::<Vec<_>>().join("/") }
fn rows() -> Vec<Vec<String>> { DOC.split("## Every option, for people and agents").nth(1).unwrap().split("\n## ").next().unwrap().lines().filter(|l| l.starts_with("| ") && l.contains('`')).map(|l| l.trim_matches('|').split(" | ").map(|c| c.trim().trim_matches('`').to_string()).collect()).collect() }

#[test]
fn every_option_in_the_table_is_real() {
    let map: Vec<Value> = serde_json::from_str(MAP).unwrap(); let rows = rows(); assert!(rows.len() > 20, "{}", rows.len());
    for r in &rows {
        assert_eq!(r.len(), 5, "{r:?}"); assert!(map.iter().any(|u| u["id"] == r[1].as_str()), "no control {}", r[1]);
        let t = TOOLS.iter().find(|t| t.name == r[3]).unwrap_or_else(|| panic!("no tool {}", r[3])); let (m, p) = r[2].split_once(' ').unwrap(); assert_eq!((t.method, plain(t.path)), (m, plain(p)), "{}", r[0]);
        if let Some(c) = r[4].strip_prefix("call ") { assert_eq!(c, r[3]); }
    }
}
#[test]
fn no_button_does_what_no_tool_can() {
    // Files are added by their own upload, and opening a page is only counted. An agent writes a formula itself and tries it with check_formula; asking another model for it would only cost.
    const APART: &[&str] = &["POST /files", "POST /saved_reports/{}/opens", "POST /formulas/describe"];
    let map: Vec<Value> = serde_json::from_str(MAP).unwrap(); let can: std::collections::HashSet<String> = TOOLS.iter().map(|t| format!("{} {}", t.method, plain(t.path))).collect(); let mut miss = vec![];
    for u in map.iter().filter(|u| ["dashboards.", "reports.", "pages.", "charts."].iter().any(|p| u["id"].as_str().unwrap().starts_with(p))) {
        for c in u["calls"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            let (m, p) = c.split_once(' ').unwrap(); let p = plain(p); if m == "GET" || APART.contains(&format!("{m} {p}").as_str()) { continue; }
            // Records of any kind have tools of their own, and a path with an open first part is checked as each table it stands for.
            let forms = if let Some(rest) = p.strip_prefix("/r/") { let mut l = vec![format!("/r/{rest}")]; let mut s: Vec<&str> = rest.split('/').collect(); s[0] = "{}"; l.push(format!("/r/{}", s.join("/"))); l } else if let Some(rest) = p.strip_prefix("/{}/") { return_forms(rest) } else { vec![p.clone()] };
            if !forms.iter().any(|f| can.contains(&format!("{m} {f}"))) { miss.push(format!("{}: {c}", u["id"].as_str().unwrap())); }
        }
    }
    assert!(miss.is_empty(), "no tool can do this: {miss:#?}");
}
fn return_forms(rest: &str) -> Vec<String> { ["dashboards", "saved_reports", "report-folders"].iter().map(|t| format!("/{t}/{rest}")).collect() }
