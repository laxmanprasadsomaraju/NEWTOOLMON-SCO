//! Formulas in reports: the same answers as on boards, two levels, everywhere a field works, and nothing learnt that the reader may not see.
mod common;
#[path = "common/biz.rs"] mod biz;
mod kit;
use axum::http::Method;
use biz::{id, n};
use common::{T, boot};
use common::Leaks as _;
use keystead_core::{formula::{Env, Formula}, schedule::Calendar, value::Val};
use serde_json::{Value, json};

async fn ask(t: &T, q: Value) -> Value { t.post("/query", q).await }
async fn check(t: &T, source: &str, f: &str) -> Value { t.post("/formulas/check", json!({"source": source, "formula": f})).await }
fn f(key: &str, formula: &str) -> Value { json!({"key": key, "formula": formula}) }
/// Projects with a client each and time on them, one without anything.
async fn world(t: &T) -> Vec<Value> {
    let ann = t.member("ann", "member", &[]).await; let mut out = vec![];
    let a = t.post("/r/companies", json!({"name": "Globex", "owner_id": ann.user, "industry": "Energy"})).await; let b = t.post("/r/companies", json!({"name": "Initech", "owner_id": t.user})).await;
    for (name, c, hours, m, amount) in [("Site", &a, 10, 120, 1000), ("App", &a, 20, 60, 3000), ("Care", &b, 0, 30, 500)] {
        let p = t.post("/r/projects", json!({"name": name, "company_id": c["id"], "budget_hours": hours, "budget_amount": amount, "status": "active", "start_date": "2026-01-01", "due_date": if name == "Care" { "2026-02-01" } else { "2026-04-01" }})).await;
        for billable in [true, false] { t.post("/r/time_entries", json!({"project_id": p["id"], "company_id": c["id"], "minutes": if billable { m } else { 30 }, "date": "2026-03-05", "billable": billable})).await; } out.push(p);
    }
    out.push(t.post("/r/projects", json!({"name": "Inside"})).await); out
}

#[tokio::test]
async fn boards_and_reports_give_the_same_answers() {
    let t = boot().await; let b = t.post("/boards", json!({"name": "Work", "template": "blank"})).await; let b = id(&b).to_string();
    for (n, ty) in [("Hours", "number"), ("Rate", "number"), ("Due", "date"), ("Begin", "date"), ("Code", "text"), ("Paid", "checkbox")] { t.post(&format!("/boards/{b}/columns"), json!({"name": n, "type": ty})).await; }
    let filled = json!({"hours": 7.5, "rate": 120, "due": "2026-03-10", "begin": "2026-01-31", "code": "Ab-12 é", "paid": true});
    for (n, c) in [("one", filled.clone()), ("two", json!({"hours": -2, "rate": 0, "due": "2024-02-29", "begin": "2025-12-31", "code": "x"})), ("none", json!({}))] { let i = t.post(&format!("/boards/{b}/items"), json!({"name": n, "cells": c})).await; assert!(i["id"].is_string(), "{i}"); }
    let list = ["{Hours} * {Rate}", "{Hours} + 1", "{Hours} - {Rate} * 2", "-{Hours} ^ 2", "{Hours} / {Rate}", "{Hours} / 4", "{Rate} % 7", "MOD({Hours}, 3)", "MOD({Hours}, -3)", "ROUND({Hours})", "ROUND({Hours} * 1.115, 2)", "ROUND({Rate} * 12.34, -2)", "ROUNDUP({Hours} / 7, 2)", "ROUNDDOWN({Hours} / 7, 2)", "CEILING({Hours}, 5)", "FLOOR({Hours}, 5)", "ABS({Hours})", "INT({Hours})", "TRUNC({Hours})", "SIGN({Hours})", "SQRT({Hours})", "LN({Hours})", "ROUND(LOG({Rate}), 6)", "ROUND(EXP(1), 6)", "POWER({Hours}, 3)", "POWER({Rate}, -1)", "ROUND(POWER({Rate}, 0.5), 6)", "PRODUCT({Hours}, {Rate}, 2)", "DIVIDE({Rate}, {Hours})", "MULTIPLY({Rate}, {Hours})", "MINUS({Rate}, {Hours})",
        "SUM({Hours}, {Rate}, 1)", "AVG({Hours}, {Rate})", "MIN({Hours}, {Rate})", "MAX({Hours}, {Rate})", "MEDIAN({Hours}, {Rate}, 4)", "COUNT({Hours}, {Rate}, {Code})", "COUNT_DISTINCT({Hours}, {Rate}, 120)", "SUMIF({Hours} > 0, {Rate}, {Paid}, 5)", "COUNTIF({Hours} > 0, {Rate} > 0)", "AVGIF({Hours} > 0, {Rate}, {Paid}, 5)",
        "IF({Hours} > 5, \"much\", \"little\")", "IF({Paid}, {Rate})", "IFS({Hours} > 5, 1, {Hours} > 0, 2, 3)", "SWITCH({Rate}, 120, \"full\", 0, \"none\", \"other\")", "AND({Paid}, {Hours} > 1)", "OR({Paid}, {Hours} < 0)", "XOR({Paid}, {Hours} < 0)", "NOT({Paid})", "ISBLANK({Code})", "ISBLANK({Due})", "ISNUMBER({Hours})", "ISERROR({Hours} / {Rate})", "IFERROR({Hours} / {Rate}, -1)", "COALESCE({Hours}, 99)", "COALESCE({Code}, \"nothing\")",
        "{Hours} = 7.5", "{Hours} <> 0", "{Rate} = 0", "{Code} = \"AB-12 É\"", "{Code} = \"\"", "{Due} = \"2026-03-10\"", "{Due} > {Begin}", "{Due} <= \"2026-03-10\"", "{Paid} = TRUE", "{Hours} >= {Rate}",
        "CONCAT({Code}, \"/\", {Hours})", "{Code} & {Hours} & {Due} & {Paid}", "JOIN(\", \", {Code}, {Hours}, \"z\")", "LEFT({Code}, 2)", "LEFT({Code}, -5)", "RIGHT({Code}, 2)", "RIGHT({Code}, -1)", "MID({Code}, 2, 3)", "MID({Code}, -9, 99999999999)", "LEN({Code})", "UPPER({Code})", "LOWER({Code})", "TRIM(\"  a   b \")", "PROPER(\"ada lovelace\")", "SUBSTITUTE({Code}, \"-\", \"+\")", "SUBSTITUTE({Code}, \"\", \"+\")", "REPLACE({Code}, 1, 2, \"XY\")", "REPLACE({Code}, 99, 99, \"XY\")", "SEARCH(\"B\", {Code})", "FIND(\"B\", {Code})", "SEARCH(\"12\", {Code}, 3)", "CONTAINS({Code}, \"12\")", "CONTAINS({Code}, \"%\")", "STARTSWITH({Code}, \"ab\")", "ENDSWITH({Code}, \"É\")", "EXACT({Code}, \"x\")", "REPT({Code}, 3)", "REPT(\"ab\", 99999999)", "NUMBER(\"1,234.5\")", "NUMBER({Code})", "TEXT({Hours}, \"#,##0.00\")", "TEXT({Rate} * 12345, \"€#,##0\")", "TEXT({Hours} / 100, \"0.0%\")", "TEXT({Hours})",
        "DATE_DIFF({Begin}, {Due}, \"days\")", "DATE_DIFF({Begin}, {Due}, \"weeks\")", "DATE_DIFF({Begin}, {Due}, \"months\")", "DATE_DIFF({Begin}, {Due}, \"quarters\")", "DATE_DIFF({Due}, {Begin}, \"years\")", "DATE_DIFF({Begin}, {Due}, \"hours\")", "DATE_DIFF({Begin}, {Due}, \"minutes\")", "DAYS({Due}, {Begin})", "{Due} - {Begin}", "{Due} + 30", "{Due} - 1.9", "WORKDAYS({Due}, {Begin})", "WORKDAYS({Begin}, {Due})", "ADD_WORKDAYS({Due}, 7)", "ADD_WORKDAYS({Begin}, 1)", "ADD_WORKDAYS({Begin}, -8)", "ADD_DAYS({Due}, 9999999999)", "ADD_DAYS({Due}, 3)", "SUBTRACT_DAYS({Due}, 3)", "ADD_WEEKS({Due}, 2)", "SUBTRACT_WEEKS({Due}, 2)", "ADD_MONTHS({Begin}, 1)", "SUBTRACT_MONTHS({Begin}, 2)", "ADD_QUARTERS({Begin}, 1)", "SUBTRACT_QUARTERS({Begin}, 1)", "ADD_YEARS({Due}, 1)", "SUBTRACT_YEARS({Due}, 1)", "ADD_YEARS({Due}, 99999)",
        "START_OF_WEEK({Due})", "END_OF_WEEK({Due})", "START_OF_MONTH({Due})", "END_OF_MONTH({Due})", "START_OF_QUARTER({Due})", "END_OF_QUARTER({Due})", "START_OF_YEAR({Due})", "END_OF_YEAR({Due})", "EOMONTH({Due}, 1)", "YEAR({Due})", "QUARTER({Due})", "MONTH({Due})", "DAY({Due})", "WEEKDAY({Due})", "WEEKNUM({Due})", "WEEK_IN_MONTH({Due})", "DAY_NAME({Due})", "MONTH_NAME({Due})", "FORMAT_DATE({Due})", "FORMAT_DATE({Due}, \"dddd D MMMM YYYY 'at' HH:mm\")", "TEXT({Due}, \"YYYY-MM\")", "DATE(2024, 2, 29)", "DATE(2026, 2, 29)", "DATE({Rate}, 1, 1)", "HOUR({Due})", "IF({Due} < {Begin}, 1, 2)", "MIN({Due}, {Begin})", "MAX({Due}, \"2030-01-01\")", "1 / 0", "IF({Rate} = 0, 0, 1 / {Rate})", "ROUND({Hours} / {Rate} * 100, 1)", "{Hours} / {Rate} + 1"];
    let day = |s: &str| Val::Date(s.parse().unwrap()); let num = |s: &str| Val::Num(s.parse().unwrap());
    let rows: [(&str, Vec<(&str, Val)>); 3] = [("one", vec![("Hours", num("7.5")), ("Rate", num("120")), ("Due", day("2026-03-10")), ("Begin", day("2026-01-31")), ("Code", Val::Str("Ab-12 é".into())), ("Paid", Val::Bool(true))]), ("two", vec![("Hours", num("-2")), ("Rate", num("0")), ("Due", day("2024-02-29")), ("Begin", day("2025-12-31")), ("Code", Val::Str("x".into())), ("Paid", Val::Bool(false))]), ("none", vec![("Paid", Val::Bool(false))])];
    let env = Env { now: chrono::Utc::now().naive_utc(), calendar: Calendar::weekdays(), week_start: 1 }; let mut wrong = vec![];
    for part in list.chunks(20) {
        let q = json!({"source": format!("board:{b}"), "measures": std::iter::once(json!({"field": "name"})).chain((0..part.len()).map(|i| json!({"field": format!("formula.x{i}")}))).collect::<Vec<_>>(), "formulas": part.iter().enumerate().map(|(i, s)| json!({"key": format!("x{i}"), "formula": keyed(s), "kind": if s.contains('/') && !s.contains('"') && !s.starts_with("ISERROR") { json!("number") } else { Value::Null }})).collect::<Vec<_>>()});
        let (s, v) = t.req(Method::POST, "/query", q).await; if s != 200 { for x in part { let c = check(&t, &format!("board:{b}"), x).await; if c["ok"] != true { wrong.push(format!("{x}: {}", c["message"])); } } if wrong.is_empty() { panic!("{v}"); } continue; }
        for (name, cells) in &rows { let r = v["rows"].as_array().unwrap().iter().find(|r| r["name"] == *name).unwrap(); for (i, src) in part.iter().enumerate() {
            let want = Formula::parse(src).unwrap().eval(&|k, _| Ok(cells.iter().find(|c| c.0 == k).map_or(Val::Null, |c| c.1.clone())), &env); let got = &r[format!("formula.x{i}")];
            let same = match &want { Err(_) => got.is_null(), Ok(v) if v.is_empty() => got.is_null() || *got == "", Ok(Val::Num(d)) => { let share = src.contains(" / ") && !src.contains("/ 4") && !src.starts_with("ROUND(") ; let _ = share; got.is_number() && { let w: f64 = d.to_string().parse().unwrap(); (n(got) - w).abs() < 1e-6 * w.abs().max(1.0) } } Ok(Val::Bool(x)) => *got == *x, Ok(x) => got.as_str().is_some_and(|g| g == x.text() || g.starts_with(&x.text())) };
            if !same { wrong.push(format!("{name}: {src} is {got}, on a board {want:?}")); }
        } }
    }
    // The only differences there are, on purpose: a board counts with a date that isn't there as if it were day 0, a report leaves the answer empty. And a date may be written as text among others here.
    wrong.retain(|w| !(w.starts_with("none: ") && w.contains(" is null") && ["{Due} > {Begin}", "{Due} <= ", "{Due} - {Begin}", "{Due} + 30", "{Due} - 1.9", "IF({Due} < {Begin}"].iter().any(|x| w[6..].starts_with(x))) && !w.contains("MAX({Due}, \"2030-01-01\") is \"2030-01-01\""));
    assert!(wrong.is_empty(), "{} of {}:\n{}", wrong.len(), list.len(), wrong.join("\n"));
    // And a column on the board itself, read by a report formula like any other field.
    t.post(&format!("/boards/{b}/columns"), json!({"name": "Fee", "type": "formula", "settings": {"expression": "{Hours} * {Rate}"}})).await;
    let v = ask(&t, json!({"source": format!("board:{b}"), "measures": [{"field": "formula.x"}], "formulas": [f("x", "SUM({fee}) + MAX({due}) - MIN({due})")]})).await; assert_eq!(v["error"], Value::Null); let _ = v;
}
/// Boards read names, reports keep keys.
fn keyed(s: &str) -> String { let mut s = s.to_string(); for k in ["Hours", "Rate", "Due", "Begin", "Code", "Paid"] { s = s.replace(&format!("{{{k}}}"), &format!("{{{}}}", k.to_lowercase())); } s }

#[tokio::test]
async fn a_formula_works_wherever_a_field_does() {
    let t = boot().await; world(&t).await; let fs = json!([f("late", "DATE_DIFF({due_date}, \"2026-03-01\", \"days\")"), f("size", "IF({budget_amount} >= 1000, \"Large\", \"Small\")"), f("rate", "{budget_amount} / {budget_hours}"), f("who", "UPPER({company_id.owner_id})"), f("half", "{formula.late} / 2")]);
    let with = |mut q: Value| { q["source"] = json!("projects"); q["formulas"] = fs.clone(); q };
    let v = ask(&t, with(json!({"measures": ["name", "formula.late", "formula.size", "formula.rate", "formula.who", "formula.half"], "sort": ["-formula.late", "name"]}))).await; let r = v["rows"].as_array().unwrap();
    assert_eq!(r.iter().map(|r| r["name"].as_str().unwrap()).collect::<Vec<_>>(), ["Care", "App", "Site", "Inside"]); assert_eq!((n(&r[0]["formula.late"]), n(&r[0]["formula.half"]), &r[0]["formula.rate"], &r[1]["formula.who"]), (28.0, 14.0, &Value::Null, &json!("ANN"))); assert_eq!(r[3]["formula.late"], Value::Null);
    assert_eq!((v["columns"][1]["label"].as_str(), v["columns"][1]["format"].as_str(), v["columns"][3]["format"].as_str()), (Some("Late"), Some("number"), Some("money")));
    let v = ask(&t, with(json!({"measures": ["count", "sum:formula.late", "avg:formula.rate"], "group_by": ["formula.size"], "filter": {"field": "formula.late", "op": "not_empty"}, "having": {"field": "count", "op": "gt", "value": 0}, "sort": ["formula.size"], "subtotals": true}))).await;
    assert_eq!(v["rows"].as_array().unwrap().iter().map(|r| (r["formula.size"].as_str().unwrap().to_string(), n(&r["value"]), n(&r["value_2"]))).collect::<Vec<_>>(), [("Large".into(), 2.0, -62.0), ("Small".into(), 1.0, 28.0)]); assert_eq!(n(&v["subtotals"][0]["value_2"]), -34.0);
    // Opened down to the records, and by a date worked out here.
    let q = with(json!({"measures": ["sum:formula.late"], "group_by": ["formula.size"]})); let d = t.post("/query/drill", json!({"query": q, "path": [{"field": "formula.size", "value": "Large"}], "columns": ["name", "formula.rate"]})).await; assert_eq!((n(&d["value"]), d["rows"].as_array().unwrap().len(), n(&d["rows"][0]["amount"])), (-62.0, 2, -31.0)); assert_eq!(d["trail"][0]["value"], "Large");
    let mut q = with(json!({"measures": ["count"], "group_by": [{"field": "formula.end", "bucket": "month"}]})); q["formulas"] = json!([f("end", "ADD_MONTHS({due_date}, 1)")]); assert_eq!(ask(&t, q).await["rows"].as_array().unwrap().iter().map(|r| r["formula.end"].clone()).collect::<Vec<_>>(), [json!("2026-03"), json!("2026-05"), Value::Null]);
    // Kept in a report, with everything that happens to one.
    let rep = t.post("/r/saved_reports", json!({"name": "Late work", "type": "query", "settings": {"query": with(json!({"measures": [{"field": "formula.late"}], "group_by": ["formula.size"]}))}})).await; let ran = t.get(&format!("/saved_reports/{}/run", id(&rep))).await; assert!(ran.to_string().contains("Large"), "{ran}");
    let copy = t.post(&format!("/saved_reports/{}/duplicate", id(&rep)), json!({})).await; let c = t.get(&format!("/r/saved_reports/{}", id(&copy))).await; assert_eq!(c["settings"]["query"]["formulas"][0]["key"], "late");
    let c = t.post("/query/check", json!({"query": with(json!({"measures": ["formula.nope"]}))})).await; assert_eq!(c["ok"], false);
    let c = t.post("/query/check", json!({"query": {"source": "projects", "measures": ["formula.a"], "formulas": [f("a", "{name} * 2")]}})).await; assert!(c["problems"].to_string().contains("this is text"), "{c}");
}

#[tokio::test]
async fn shares_are_worked_out_on_totals() {
    let t = boot().await; world(&t).await; let fs = json!([f("billable", "SUMIF({billable}, {minutes}) / SUM({minutes})"), f("mean", "SUM({minutes}) / COUNT_DISTINCT({project_id})"), f("twice", "{formula.billable} * 2"), f("ratio", "{minutes} / {project_id.budget_hours}")]);
    let with = |mut q: Value| { q["source"] = json!("time_entries"); q["formulas"] = fs.clone(); q };
    let v = ask(&t, with(json!({"measures": ["sum:minutes", {"field": "formula.billable", "label": "Share"}, "formula.mean", "formula.twice"], "group_by": ["project_id.company_id"], "subtotals": true, "sort": ["-formula.billable"]}))).await; let r = v["rows"].as_array().unwrap();
    assert_eq!(v["columns"][2], json!({"key": "value_2", "label": "Share", "format": "percent", "agg": "formula", "field": "formula.billable"})); assert_eq!((n(&r[0]["value_2"]), n(&r[1]["value_2"])), (75.0, 50.0), "{v}"); assert_eq!((n(&r[0]["value_3"]), n(&r[0]["value_4"])), (120.0, 150.0));
    // 210 of 300, not the average of 75 % and 50 %.
    assert_eq!(n(&v["subtotals"][0]["value_2"]), 70.0); assert_eq!(n(&ask(&t, with(json!({"measures": ["formula.billable"]}))).await["rows"][0]["value"]), 70.0);
    let cut = ask(&t, with(json!({"measures": ["formula.billable"], "group_by": ["project_id.company_id"], "having": {"field": "formula.billable", "op": "gt", "value": 60}}))).await; assert_eq!(cut["rows"].as_array().unwrap().len(), 1);
    let none = ask(&t, with(json!({"measures": ["formula.billable", "formula.mean"], "filter": {"field": "minutes", "op": "gt", "value": 9999}}))).await; assert_eq!((&none["rows"][0]["value"], &none["rows"][0]["value_2"]), (&Value::Null, &Value::Null));
    let d = t.post("/query/drill", json!({"query": with(json!({"measures": ["formula.billable"], "group_by": ["project_id"]}))})).await; assert_eq!((n(&d["value"]), d["adds_up"].as_bool(), d["count"].as_i64()), (70.0, Some(false), Some(6)));
    for (q, said) in [(json!({"measures": ["sum:formula.billable"], "group_by": ["project_id"]}), "worked out on totals"), (json!({"measures": ["count"], "group_by": ["formula.billable"]}), "Unknown field"), (json!({"measures": ["count"], "filter": {"field": "formula.billable", "op": "gt", "value": 1}}), "Unknown")] { let e = t.fails(Method::POST, "/query", with(q), 400).await; assert!(e.to_string().contains(said), "{e}"); }
    for (src, said) in [("{minutes} / SUM({minutes})", "differs from record to record"), ("SUM(SUM({minutes}))", "already being added up"), ("SUM({minutes} / {minutes})", "Percentages can't be added up"), ("SUM({note})", "needs a number")] { let c = check(&t, "time_entries", src).await; assert!(c["ok"] == false && c["message"].as_str().unwrap().contains(said), "{src}: {c}"); }
    let c = check(&t, "time_entries", "SUM({minutes}) / COUNT_RECORDS()").await; assert_eq!((c["level"].as_str(), c["ok"].as_bool()), (Some("totals"), Some(true))); assert_eq!(n(&c["examples"]["all"]), 50.0);
}

#[tokio::test]
async fn writing_one_is_answered_at_the_right_place() {
    let t = boot().await; world(&t).await;
    for (src, from, to, said) in [("1 + ", 4, 4, "ends"), ("{Name} * 2", 0, 6, "text"), ("  UPPER({Nope})", 8, 14, "no field"), ("DATE_DIFF({Start date}, {Due date}, \"moons\")", 36, 43, "unit"), ("{Company › Owner} + 1", 18, 19, "text"), ("IF({Budget hours} > \"many\", 1, 2)", 20, 26, "isn't a number"), ("1 + DAYS({Start date}, {Budget hours})", 23, 37, "date goes here")] {
        let c = check(&t, "projects", src).await; assert_eq!(c["ok"], false, "{src}: {c}"); assert_eq!((c["at"]["from"].as_i64(), c["at"]["to"].as_i64()), (Some(from), Some(to)), "{src}: {c}"); assert!(c["message"].as_str().unwrap().contains(said), "{src}: {c}"); }
    let c = check(&t, "projects", "DATE_DIFF({Start date}, {Due date}, \"days\") & \" for \" & {Company › Owner}").await; assert_eq!(c["formula"], "DATE_DIFF({start_date}, {due_date}, \"days\") & \" for \" & {company_id.owner_id}", "{c}"); assert_eq!(c["shown"], "DATE_DIFF({Start date}, {Due date}, \"days\") & \" for \" & {Company › Owner}");
    assert_eq!((c["level"].as_str(), c["kind"].as_str(), c["examples"]["rows"].as_array().unwrap().len()), (Some("record"), Some("text"), 3));
    let c = check(&t, "projects", "{budget_amount} / {budget_hours}").await; assert_eq!((c["kind"].as_str(), c["better"].as_object()), (Some("money"), None));
    let c = t.post("/formulas/check", json!({"source": "projects", "formula": "{budget_hours} / {budget_amount}", "kind": "percent"})).await; assert_eq!(c["better"]["formula"], "SUM({budget_hours}) / SUM({budget_amount})", "{c}");
    let c = t.post("/formulas/check", json!({"source": "projects", "formula": "{name}", "kind": "date"})).await; assert!(c["message"].as_str().unwrap().contains("can't be shown as"), "{c}");
    // A status is compared by its name or its key.
    for s in ["active", "Active"] { assert_eq!(n(&check(&t, "projects", &format!("COUNTIF({{status}} = \"{s}\")")).await["examples"]["all"]), 4.0); }
    let l = t.get("/formulas/functions").await; assert!(l["functions"].as_array().unwrap().iter().any(|x| x["name"] == "DATE_DIFF" && x["slots"][0]["kind"] == "date"));
    let s = t.get("/formulas/suggestions?source=time_entries").await; assert!(s["data"].as_array().unwrap().iter().any(|x| x["name"] == "Billable share" && x["level"] == "totals"), "{s}"); let s = t.get("/formulas/suggestions?source=projects").await; assert!(s["data"].as_array().unwrap().iter().any(|x| x["name"] == "Days overdue"), "{s}");
}

#[tokio::test]
async fn nothing_typed_becomes_part_of_the_question_to_the_database() {
    let t = boot().await; world(&t).await; let evil = ["'; drop table projects; --", "' or 1=1 --", "\\'); select pg_sleep(9); --", "$1", "%s", "{name}", "\u{0}x", "fx.v[1]", "''", "\\"];
    for e in evil {
        let lit = e.replace('\\', "\\\\").replace('"', "\"\""); let q = json!({"source": "projects", "measures": ["name", "formula.a", "formula.b"], "formulas": [f("a", &format!("\"{lit}\" & {{name}}")), f("b", &format!("FORMAT_DATE({{due_date}}, \"{lit}\") & TEXT({{budget_hours}}, \"{lit}0\")"))]});
        let (s, v) = t.req(Method::POST, "/query", q).await; if e.contains('\u{0}') { assert!(s.is_client_error(), "{s} {v}"); continue; } assert_eq!(s, 200, "{e}: {v}"); let r = v["rows"].as_array().unwrap(); assert_eq!(r.len(), 4); assert!(r.iter().all(|r| r["formula.a"].as_str().unwrap() == format!("{e}{}", r["name"].as_str().unwrap())), "{v}");
    }
    for bad in ["pg_sleep(9)", "CURRENT_USER", "{name}; DROP TABLE x", "{name') --}", "{t.id}", "{id::text}", "{name} || 1", "`x`", "SUM(*)", "(select 1)"] { let c = check(&t, "projects", bad).await; assert_eq!(c["ok"], false, "{bad}: {c}"); t.fails(Method::POST, "/query", json!({"source": "projects", "measures": ["formula.a"], "formulas": [f("a", bad)]}), 400).await; }
    for k in ["a b", "a'", "A", "", "x\"y", "formula.a"] { t.fails(Method::POST, "/query", json!({"source": "projects", "measures": ["count"], "formulas": [f(k, "1")]}), 400).await; }
    // Too deep, too long, too many, and ones that double with every step.
    let deep = format!("{}1{}", "(".repeat(5000), ")".repeat(5000)); let nots = format!("{}TRUE{}", "NOT(".repeat(900), ")".repeat(900)); let long = vec!["{name}"; 700].join(" & ");
    for x in [&deep, &nots, &long] { let c = check(&t, "projects", x).await; assert_eq!(c["ok"], false); t.fails(Method::POST, "/query", json!({"source": "projects", "measures": ["formula.a"], "formulas": [f("a", x)]}), 400).await; }
    let doubling: Vec<Value> = (0..19).map(|i| f(&format!("d{i}"), &if i == 0 { "{budget_hours}".to_string() } else { format!("{{formula.d{0}}} + {{formula.d{0}}} * {{formula.d{0}}}", i - 1) })).collect(); let at = std::time::Instant::now(); let (s, _) = t.req(Method::POST, "/query", json!({"source": "projects", "measures": ["formula.d18"], "formulas": doubling})).await; assert!(s == 400 && at.elapsed().as_secs() < 5, "{s} {:?}", at.elapsed());
    t.fails(Method::POST, "/query", json!({"source": "projects", "measures": ["count"], "formulas": (0..21).map(|i| f(&format!("k{i}"), "1")).collect::<Vec<_>>()}), 400).await;
    let grow = format!("{}\"abcdefghij\"{}", "REPT(".repeat(8), ", 1000)".repeat(8)); assert_eq!(ask(&t, json!({"source": "projects", "measures": ["formula.g"], "formulas": [f("g", &grow)]})).await["rows"][0]["formula.g"], Value::Null);
    assert_eq!(t.get("/r/projects").await["total"], 4);
}

#[tokio::test]
async fn kept_formulas_belong_to_a_table_and_its_editors() {
    let t = boot().await; world(&t).await; let ann = t.member("bea", "member", &[]).await; let cat = t.member("cat", "member", &[]).await;
    let late = ann.post("/formulas", json!({"source": "projects", "name": "Days late", "formula": "DATE_DIFF({Due date}, \"2026-03-01\", \"days\")", "editors": []})).await; assert_eq!((late["key"].as_str(), late["formula"].as_str(), late["level"].as_str(), late["may_edit"].as_bool()), (Some("days_late"), Some("DATE_DIFF({due_date}, \"2026-03-01\", \"days\")"), Some("record"), Some(true)), "{late}");
    let q = |s: &str, f: &str| json!({"source": s, "measures": [format!("sum:{f}")]}); assert_eq!(n(&ask(&cat, q("projects", "formula.days_late")).await["rows"][0]["value"]), -34.0);
    // Through a link, in a formula of another table, and among the fields.
    assert_eq!(n(&ask(&t, q("time_entries", "project_id.formula.days_late")).await["rows"][0]["value"]), -68.0); assert!(t.get("/query/fields?source=projects").await["fields"].as_array().unwrap().iter().any(|f| f["key"] == "formula.days_late")); assert!(t.get("/query/fields?source=time_entries&via=project_id").await["fields"].as_array().unwrap().iter().any(|f| f["key"] == "project_id.formula.days_late"));
    let p = format!("/formulas/{}", id(&late)); cat.fails(Method::PATCH, &p, json!({"name": "Mine"}), 403).await; cat.fails(Method::DELETE, &p, Value::Null, 403).await; cat.fails(Method::POST, "/formulas", json!({"source": "projects", "name": "Days late", "formula": "1"}), 409).await;
    let rep = ann.post("/r/saved_reports", json!({"name": "Late", "type": "query", "visibility": "private", "settings": {"query": q("projects", "formula.days_late")}})).await; let u = t.get(&format!("{p}/uses")).await; assert_eq!(u["total"], 1, "{u}"); let u = cat.get(&format!("{p}/uses")).await; assert_eq!((u["total"].as_i64(), u["hidden"].as_i64(), u["data"].as_array().unwrap().len()), (Some(1), Some(1), 0)); assert!(!u.to_string().contains(id(&rep)));
    let e = ann.fails(Method::PATCH, &p, json!({"formula": "1"}), 409).await; assert!(e.to_string().contains("Late"), "{e}"); ann.patch(&p, json!({"name": "Days behind"})).await; ann.fails(Method::DELETE, &p, Value::Null, 409).await;
    // Circles, one after the other and across two.
    let a = t.post("/formulas", json!({"source": "projects", "name": "A", "formula": "{formula.days_late} + 1"})).await; let b = t.post("/formulas", json!({"source": "projects", "name": "B", "formula": "{A} * 2"})).await; assert_eq!(b["formula"], "{formula.a} * 2"); assert_eq!(b["shown"], "{A} * 2");
    let e = t.fails(Method::PATCH, &format!("/formulas/{}", id(&a)), json!({"formula": "{formula.b}", "anyway": true}), 422).await; assert!(e.to_string().contains("circle"), "{e}"); t.fails(Method::PATCH, &format!("/formulas/{}", id(&a)), json!({"formula": "{formula.a}", "anyway": true}), 422).await;
    // One already closed, by whatever way, is refused quickly and leaves the rest alone.
    t.sql("update formulas set formula = '{formula.b}' where key = 'a'").await; t.fails(Method::POST, "/query", q("projects", "formula.a"), 400).await; assert_eq!(n(&ask(&t, q("projects", "formula.days_late")).await["rows"][0]["value"]), -34.0); t.get("/query/fields?source=projects").await;
    t.del(&format!("{p}?anyway=true")).await; t.fails(Method::POST, "/query", q("projects", "formula.days_late"), 400).await;
}

#[tokio::test]
async fn nobody_learns_what_they_may_not_see() {
    let t = boot().await; let p = world(&t).await; let bob = t.member("bob", "member", &[]).await; t.sql(&format!("update memberships set grants = '{{projects:write,work:write,crm:read}}' where user_id = '{}'", bob.user)).await;
    let keep = t.post("/formulas", json!({"source": "projects", "name": "Big", "formula": "IF({budget_amount} > 2000, \"yes\", \"no\")"})).await;
    let own = json!([f("x", "{budget_amount} * 2"), f("y", "{formula.x} > 100"), f("z", "SUM({budget_amount})"), f("e", "ISBLANK({budget_amount})"), f("i", "IFERROR({budget_amount}, 0)")]);
    if t.get("/query/fields?source=projects").await["fields"].as_array().unwrap().iter().any(|f| f["key"] == "budget_amount") && !bob.get("/query/fields?source=projects").await["fields"].as_array().unwrap().iter().any(|f| f["key"] == "budget_amount") {} else { panic!("bob was meant not to see money") }
    for k in ["x", "y", "z", "e", "i", "big"] { let k = format!("formula.{k}");
        for q in [json!({"measures": ["name", &k]}), json!({"measures": [&k]}), json!({"measures": ["count"], "group_by": [&k]}), json!({"measures": ["count"], "filter": {"field": &k, "op": "not_empty"}}), json!({"measures": ["name"], "sort": [&k]}), json!({"measures": ["count"], "group_by": ["name"], "having": {"field": &k, "op": "gt", "value": 1}}), json!({"measures": ["count"], "path": [{"field": &k, "value": "yes"}]})] {
            let mut q = q; q["source"] = json!("projects"); q["formulas"] = own.clone(); let (s, v) = bob.req(Method::POST, "/query", q.clone()).await; assert_eq!(s, 400, "{q}: {v}"); let e = v.to_string(); assert!(!e.contains("budget_amount") && !e.leaks("3000") && !e.leaks("2000"), "{e}"); } }
    let c = bob.post("/formulas/check", json!({"source": "projects", "formula": "{budget_amount}"})).await; let no = bob.post("/formulas/check", json!({"source": "projects", "formula": "{budget_amounx}"})).await; assert_eq!(c.to_string().replace("budget_amount", "·"), no.to_string().replace("budget_amounx", "·"));
    assert_eq!(bob.get("/formulas?source=projects").await["total"], 0); for m in [Method::GET, Method::DELETE] { bob.fails(m, &format!("/formulas/{}", id(&keep)), Value::Null, 404).await; } bob.fails(Method::GET, &format!("/formulas/{}/uses", id(&keep)), Value::Null, 404).await; assert!(!bob.get("/query/fields?source=projects").await.to_string().contains("formula.big"));
    let link = bob.post("/formulas/check", json!({"source": "time_entries", "formula": "{project_id.budget_amount}"})).await; assert_eq!(link["ok"], false); assert!(!bob.get("/formulas/suggestions?source=projects").await.to_string().contains("budget_amount"));
    // Only some clients: totals, examples and links stop there.
    let near = p[0]["company_id"].as_str().unwrap(); let eve = t.member("eve", "member", &[]).await; t.sql(&format!("update memberships set reach = 'assigned', reach_companies = array['{near}'::uuid], grants = '{{projects:read,crm:read,time:read,work:read}}' where user_id = '{}'", eve.user)).await;
    let v = eve.post("/formulas/check", json!({"source": "projects", "formula": "COUNT_RECORDS()"})).await; assert_eq!(n(&v["examples"]["all"]), 2.0, "{v}"); let v = eve.post("/formulas/check", json!({"source": "projects", "formula": "{name} & {company_id.name}"})).await; assert!(!v.to_string().contains("Care") && !v.to_string().contains("Initech"), "{v}");
    // Another organisation sees neither the formula nor that there is one.
    let mut far = t.fork(); far.signup("far@example.com", "Elsewhere").await; assert_eq!(far.get("/formulas").await["total"], 0); far.fails(Method::GET, &format!("/formulas/{}", id(&keep)), Value::Null, 404).await; far.fails(Method::PATCH, &format!("/formulas/{}", id(&keep)), json!({"name": "x"}), 404).await; far.fails(Method::POST, "/query", json!({"source": "projects", "measures": ["count"], "group_by": ["formula.big"]}), 400).await;
    // An agent has no more than its rules.
    let a = t.post("/agents", json!({"name": "Reader", "rules": {"areas": {"reports": "view", "projects": "view"}}})).await; let k = t.post(&format!("/agents/{}/key", id(&a)), json!({})).await["key"].as_str().unwrap().to_string(); let by = async |m: Method, p: &str, b: Value| { let (s, _, v) = kit::raw(&t, m, p, &[("authorization", &format!("Bearer {k}"))], b).await; (s.as_u16(), v) };
    assert_eq!(by(Method::GET, "/formulas?source=projects", Value::Null).await.0, 200); assert_eq!(by(Method::POST, "/formulas", json!({"source": "projects", "name": "Q", "formula": "1"})).await.0, 403); assert_eq!(by(Method::PATCH, &format!("/formulas/{}", id(&keep)), json!({"name": "Q"})).await.0, 403); assert_eq!(by(Method::DELETE, &format!("/formulas/{}", id(&keep)), Value::Null).await.0, 403);
    let (s, v) = by(Method::POST, "/formulas/check", json!({"source": "documents", "formula": "SUM({total})"})).await; assert!(s >= 400 || v["ok"] == false, "{s} {v}");
}

/// docs/CHARTS.md lists every option with its way on the screen, in the API, for agents and on the command line. What the engine takes and the table doesn't name, or no tool offers, fails here.
#[tokio::test]
async fn every_option_of_a_formula_has_its_way() {
    let t = boot().await; let read = |p: &str| std::fs::read_to_string(format!("{}/../../{p}", env!("CARGO_MANIFEST_DIR"))).unwrap(); let (doc, ids, cli) = (read("docs/CHARTS.md"), read("crates/server/src/ui-map.json"), read("crates/cli/src/formulas.rs") + &read("crates/cli/src/main.rs"));
    let ticked = |s: &str| s.split('`').skip(1).step_by(2).map(String::from).collect::<Vec<_>>(); let rows: Vec<Vec<String>> = doc.lines().skip_while(|l| *l != "## Formulas").skip_while(|l| !l.starts_with("| Option |")).skip(2).take_while(|l| l.starts_with('|')).map(|l| l.trim_matches('|').split('|').map(|c| c.trim().to_string()).collect()).collect(); assert!(rows.len() > 9);
    let id = kept(&t).await; let mut seen = vec![];
    for r in &rows {
        let (options, screen, api, tool, command) = (ticked(&r[0]), ticked(&r[1]), ticked(&r[2]).remove(0), ticked(&r[3]), ticked(&r[4]).remove(0)); let (method, path) = api.split_once(' ').unwrap(); seen.push(api.clone());
        for s in screen { assert!(ids.contains(&format!("\"{s}\"")), "{s} is no control"); }
        let word = command.split(' ').next_back().unwrap(); assert!(if let Some(flag) = word.strip_prefix("--") { cli.contains(&format!("#[arg(long)] {flag}:")) } else { cli.contains(&format!("    {}", word[..1].to_uppercase() + &word[1..])) }, "{command} is no command");
        let Some(tool) = tool.first() else { assert_eq!(path, "/formulas/describe"); continue }; let tool = keystead_core::tools::get(tool).unwrap_or_else(|| panic!("no tool {tool}")); assert_eq!((tool.method, tool.path), (method, path)); let schema = tool.input_schema().to_string();
        // What the engine itself says it takes, asked with a word it doesn't know.
        if matches!(method, "POST" | "PATCH") { let bad = if path == "/query" { json!({"source": "projects", "measures": ["count"], "formulas": [{"key": "a", "formula": "1", "zz": 1}]}) } else { json!({"zz": 1}) }; let (_, e) = t.req(method.parse().unwrap(), &path.replace("{id}", &id), bad).await; let e = e["error"]["message"].as_str().unwrap().to_string(); assert!(e.contains("expected"), "{e}"); let takes = ticked(e.split_once("expected").unwrap().1); assert!(!takes.is_empty());
            for o in takes { if method == "PATCH" && ["source", "key"].contains(&o.as_str()) || api == "POST /formulas" && o == "anyway" { continue; } assert!(options.contains(&o), "`{o}` of {api} is missing in docs/CHARTS.md"); } }
        for o in options { assert!(path == "/query" && schema.contains("formulas") || schema.contains(&format!("\"{o}\"")), "{} doesn't offer `{o}`", tool.name); }
    }
    let api: Value = t.get("/openapi.json").await; for (p, v) in api["paths"].as_object().unwrap().iter().filter(|p| p.0.contains("/formulas")) { let p = &p[p.find("/formulas").unwrap()..]; for m in v.as_object().unwrap().keys().filter(|m| ["get", "post", "patch", "put", "delete"].contains(&m.as_str())) { let a = format!("{} {p}", m.to_uppercase()); assert!(seen.contains(&a), "{a} is missing in docs/CHARTS.md"); } }
}
async fn kept(t: &T) -> String { id(&t.post("/formulas", json!({"source": "projects", "name": "One", "formula": "1"})).await).to_string() }

/// Each of these is allowed by itself. Together they would be megabytes of SQL.
#[tokio::test]
async fn many_long_formulas_are_refused_in_one_question() {
    let t = boot().await; world(&t).await; let long = |x: &str| format!("{}{{{x}}}{}", "START_OF_WEEK(".repeat(10), ")".repeat(10)); let says = |v: &Value| assert!(v.to_string().contains("too much at once") && v.to_string().len() < 400, "{v}");
    let own = |f: &dyn Fn(usize) -> String| (0..20).map(|i| json!({"key": format!("k{i}"), "formula": f(i)})).collect::<Vec<_>>(); let rows = own(&|i| format!("DATE_DIFF({{start_date}}, {}, \"days\") + {i}", long("due_date"))); let sums = own(&|i| format!("SUM(DAY({})) + SUM(MONTH({})) + {i}", long("due_date"), long("start_date"))); let names = |n: usize| (0..n).map(|i| format!("formula.k{i}")).collect::<Vec<_>>();
    for all in [&rows, &sums] {
        assert!(ask(&t, json!({"source": "projects", "measures": names(1), "formulas": all})).await["rows"][0].is_object());
        let e = t.fails(Method::POST, "/query", json!({"source": "projects", "measures": names(20), "formulas": all}), 400).await; says(&e);
    }
    let one = |more: Value| { let mut q = json!({"source": "projects", "measures": ["count"], "formulas": rows}); for (k, v) in more.as_object().unwrap() { q[k] = v.clone(); } q }; let cond = json!({"field": "formula.k0", "op": "gt", "value": 1});
    for q in [json!({"measures": names(20).iter().map(|n| format!("sum:{n}")).collect::<Vec<_>>()}), json!({"filter": {"or": vec![cond.clone(); 3000]}}), json!({"path": vec![json!({"field": "formula.k0", "value": 1}); 3000]}), json!({"measures": ["name"], "sort": names(20)}), json!({"measures": ["name"], "sort": vec!["formula.k0"; 3000]})] { let e = t.fails(Method::POST, "/query", one(q), 400).await; says(&e); }
    let e = t.fails(Method::POST, "/query/drill", json!({"query": one(json!({})), "columns": ["name"], "filter": {"or": vec![cond.clone(); 3000]}}), 400).await; says(&e);
    // Kept ones count too, also through a link, where each is asked for twice.
    for (i, r) in rows.iter().take(20).enumerate() { t.post("/formulas", json!({"source": "projects", "name": format!("Kept {i}"), "formula": r["formula"]})).await; } let kept = |via: &str, n: usize| (0..n).map(|i| format!("sum:{via}formula.kept_{i}")).collect::<Vec<_>>();
    assert!(ask(&t, json!({"source": "time_entries", "measures": kept("project_id.", 2)})).await["rows"][0].is_object()); for (s, via) in [("projects", ""), ("time_entries", "project_id.")] { let e = t.fails(Method::POST, "/query", json!({"source": s, "measures": kept(via, 20)}), 400).await; says(&e); }
    // Whoever only looks at the list or tries one more isn't held up by the others.
    assert_eq!(t.get("/formulas?source=projects").await["total"], 20); assert_eq!(check(&t, "projects", "{formula.kept_0} + 1").await["ok"], true);
}

#[tokio::test]
async fn a_circle_names_only_what_the_reader_may_open() {
    let t = boot().await; world(&t).await; let bob = t.member("bob", "member", &[]).await; t.sql(&format!("update memberships set grants = '{{projects:write,work:write,crm:read}}' where user_id = '{}'", bob.user)).await;
    // `a` is the reader's own; the kept ones read it, one of them with money the reader may not see.
    t.post("/formulas", json!({"source": "projects", "name": "A", "formula": "{budget_hours}"})).await; t.post("/formulas", json!({"source": "projects", "name": "Secret margin", "key": "hush", "formula": "{formula.a} + {budget_amount}"})).await; t.post("/formulas", json!({"source": "projects", "name": "Plain sight", "formula": "{formula.a} + 1"})).await;
    let q = |f: &str, more: Value| json!({"source": "projects", "key": "a", "name": "Mine", "formula": f, "formulas": more});
    for (who, f, more, says) in [(&bob, "{formula.hush}", json!([]), "a formula you can't open"), (&bob, "{formula.b}", json!([{"key": "b", "name": "Between", "formula": "{formula.hush}"}]), "a formula you can't open"), (&t, "{formula.hush}", json!([]), "Secret margin"), (&bob, "{formula.plain_sight}", json!([]), "Plain sight")] {
        let v = who.post("/formulas/check", q(f, more)).await; let m = v["message"].as_str().unwrap(); assert!(v["ok"] == false && m.contains("circle") && m.contains(says) && m.contains("Mine"), "{f}: {v}"); if says.starts_with("a formula") { assert!(!v.to_string().contains("Secret") && !m.contains("hush") && !m.contains("budget"), "{v}"); }
    }
    // The same where a report is looked over before it is kept.
    let b = json!({"name": "X", "type": "table", "settings": {"query": {"source": "projects", "measures": ["formula.a"], "formulas": [{"key": "a", "name": "Mine", "formula": "{formula.hush}"}]}}}); let (_, v) = bob.req(Method::POST, "/r/saved_reports", b).await; assert!(!v.to_string().contains("Secret"), "{v}");
}

/// Numbers no form lets in, but an import or an older version could have left: a report over them still answers for everything else.
#[tokio::test]
async fn one_odd_record_never_fails_a_report() {
    let t = boot().await; let b = id(&t.post("/boards", json!({"name": "Work", "template": "blank"})).await).to_string(); for n in ["Big", "Small", "Low"] { t.post(&format!("/boards/{b}/columns"), json!({"name": n, "type": "number"})).await; }
    for (n, c) in [("fine", json!({"big": 2, "small": 4, "low": -3})), ("huge", json!({"big": 9, "small": 1, "low": 1})), ("none", json!({}))] { t.post(&format!("/boards/{b}/items"), json!({"name": n, "cells": c})).await; }
    t.sql("update items set cells = cells || '{\"big\": 9e299, \"small\": 1e-299, \"low\": -9e299}' where name = 'huge'").await;
    let times = |x: &str, n: usize, with: &str| vec![x; n].join(with); let mut list: Vec<String> = vec![
        times("{cells.big}", 190, " * "), format!("PRODUCT({})", times("{cells.big}", 190, ", ")), format!("({}) * ({})", times("{cells.big}", 95, " * "), times("{cells.low}", 95, " * ")), format!("{{cells.big}} / {}", times("{cells.small}", 190, " / ")), times("(1 / {cells.small})", 95, " * "), times("{cells.small}", 190, " * "), format!("1 / ({})", times("{cells.small}", 190, " * ")),
        times("EXP({cells.big} + 58)", 150, " * "), times("POWER({cells.big}, 90)", 150, " * "), times("7000000000000000000000000000", 120, " * "), times("0.0000000000000000000000000007", 100, " * "), format!("({})", times("{cells.big}", 190, " * ")) + " + 1", format!("IF({{cells.big}} > 0, {}, 0) * {{cells.big}}", times("{cells.big}", 190, " * "))].into_iter().collect();
    // One in the other, as deep as brackets go.
    let mut deep = "{cells.big}".to_string(); for _ in 0..20 { deep = format!("POWER({deep}, 3)"); } list.push(deep); let mut deep = "{cells.big}".to_string(); for _ in 0..20 { deep = format!("EXP({deep})"); } list.push(deep); let mut deep = "{cells.big}".to_string(); for _ in 0..7 { deep = format!("({deep} * {deep})"); } list.push(deep);
    for f in ["SQRT({cells.big} * {cells.big})", "LN({cells.big} * {cells.big})", "LOG({cells.small})", "ROUND({cells.big} * {cells.big}, 9)", "ROUNDUP({cells.big} * {cells.big}, 2)", "CEILING({cells.big} * {cells.big}, {cells.small})", "MOD({cells.big} * {cells.big}, {cells.small})", "MEDIAN({cells.big} * {cells.big}, {cells.low} * {cells.big})", "MEDIAN({cells.small} * {cells.small}, 1)", "AVG({cells.big}, {cells.low})", "TEXT({cells.big} * {cells.big}, \"#,##0.00\")", "TEXT({cells.big})", "REPT(\"ab\", {cells.big})", "LEFT(\"ab\", {cells.big})", "DATE({cells.big}, 1, 1)", "TODAY() + {cells.big}", "ADD_MONTHS(TODAY(), {cells.low})", "ADD_WORKDAYS(TODAY(), {cells.big})", "SUMIF({cells.big} > 0, {cells.big} * {cells.big}, TRUE, 1)", "FIND(\"a\", \"ba\", {cells.big})"] { list.push(f.into()); }
    let s = format!("board:{b}"); let mut wrong = vec![];
    for f in &list {
        let c = check(&t, &s, f).await; if c["ok"] != true { wrong.push(format!("{} … {c}", &f[..f.len().min(60)])); continue; } let own = json!([{"key": "x", "formula": f}, {"key": "m", "formula": format!("MAX({{formula.x}})")}, {"key": "y", "formula": "{formula.x}"}]);
        let mut qs = vec![json!({"measures": ["name", "formula.y"], "sort": ["formula.x"]}), json!({"measures": ["count"], "group_by": ["formula.x"]}), json!({"measures": ["count"], "filter": {"field": "formula.x", "op": "not_empty"}})]; if c["kind"] == "number" { for a in ["sum", "avg", "median", "max"] { qs.push(json!({"measures": [format!("{a}:formula.x")]})); } qs.push(json!({"measures": ["formula.m"]})); }
        for q in &mut qs { q["source"] = json!(s); q["formulas"] = own.clone(); let (st, v) = t.req(Method::POST, "/query", q.clone()).await; if st != 200 { wrong.push(format!("{} … {} {v}", &f[..f.len().min(60)], q["measures"])); } }
        // Added up before it is rounded, and multiplied again after that.
        if c["kind"] == "number" && f.len() < 1900 { for g in [format!("SUM({f})"), format!("MEDIAN({f})"), format!("AVG({f})"), format!("({})", vec!["MAX({cells.big})"; 150].join(" * ")), format!("SUM({f}) * SUM({f}) / MIN({{cells.small}})")] { let (st, v) = t.req(Method::POST, "/query", json!({"source": s, "measures": ["formula.t"], "formulas": [{"key": "t", "formula": g}]})).await; if st != 200 { wrong.push(format!("total {} … {v}", &g[..g.len().min(60)])); } } }
    } assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    // The odd one is empty, the others are right.
    let v = ask(&t, json!({"source": s, "measures": ["name", "formula.x"], "formulas": [{"key": "x", "formula": times("{cells.big}", 20, " * ")}]})).await; let of = |n: &str| v["rows"].as_array().unwrap().iter().find(|r| r["name"] == n).unwrap()["formula.x"].clone(); assert_eq!((n(&of("fine")), of("huge"), n(&of("none"))), (1048576.0, Value::Null, 0.0), "{v}");
}

fn unzip(b: &[u8]) -> String { use std::io::Read; let mut z = zip::ZipArchive::new(std::io::Cursor::new(b)).unwrap(); (0..z.len()).map(|i| { let mut f = z.by_index(i).unwrap(); let mut s = String::new(); let _ = f.read_to_string(&mut s); format!("{}:{s}\n", f.name().unwrap()) }).collect() }
async fn file(t: &T, b: Value) -> Vec<u8> { use tower::ServiceExt; let r = axum::http::Request::post("/api/v1/exports").header("cookie", &t.cookie).header("x-keystead", "1").header("content-type", "application/json").body(axum::body::Body::from(b.to_string())).unwrap(); let r = t.router.clone().oneshot(r).await.unwrap(); let s = r.status(); let v = axum::body::to_bytes(r.into_body(), usize::MAX).await.unwrap().to_vec(); assert_eq!(s, 200, "{b}: {}", String::from_utf8_lossy(&v)); v }

/// Out of the house and back: files, mails, links, the records behind a figure and filters over a page.
#[tokio::test]
async fn a_formula_leaves_the_house_like_a_field_and_a_hidden_one_never_does() {
    let t = boot().await; world(&t).await; let bob = t.member("bob", "member", &[]).await; t.sql(&format!("update memberships set grants = '{{projects:write,work:write,crm:read}}' where user_id = '{}'", bob.user)).await;
    // 7,654 + 7,777 stand for the money; hours are for everybody.
    t.sql("update projects set budget_amount = case name when 'Site' then 7654 when 'App' then 7777 end").await; t.post("/formulas", json!({"source": "projects", "name": "Double money", "key": "money2", "formula": "{budget_amount} * 2"})).await; t.post("/formulas", json!({"source": "projects", "name": "Client worth", "key": "worth", "formula": "IF({budget_amount} > 7700, \"golden\", \"plain\")"})).await;
    let q = |m: Value, g: Value| json!({"query": {"source": "projects", "measures": m, "group_by": g, "formulas": [{"key": "per_hour", "name": "Money per hour", "formula": "SUM({budget_amount}) / SUM({budget_hours})", "kind": "money"}, {"key": "twice", "name": "Hours twice", "formula": "{budget_hours} * 2"}]}});
    let d = t.post("/dashboards/build", json!({"name": "Out", "visibility": "main", "filters": [{"key": "worth", "kind": "choice", "source": "projects", "field": "formula.worth", "label": "Kind"}], "widgets": [
        {"type": "table", "title": "Money", "settings": q(json!(["sum:formula.money2", "formula.per_hour"]), json!(["name"])), "w": 12, "h": 4}, {"type": "table", "title": "Hours", "settings": q(json!(["sum:formula.twice"]), json!(["name"])), "w": 12, "h": 4}, {"type": "bar", "title": "Bars", "settings": q(json!(["formula.per_hour"]), json!(["name"])), "w": 12, "h": 4}]})).await; let me = id(&d).to_string();
    let ask_for = |f: &str| json!({"what": "dashboard", "id": me, "format": f}); let secret = ["7654", "7,654", "15308", "15,308", "15554", "15,554", "765.4", "388.85", "golden", "budget_amount"];
    for f in ["csv", "xlsx"] { let v = unzip(&file(&t, ask_for(f)).await); for w in ["15308", "15554", "765.4", "388.85", "Money per hour"] { assert!(v.contains(w), "{f} without {w}: {v}"); } assert!(!v.contains("SUM({") && !v.contains("<f>"), "{f} tells how it was worked out"); let v = unzip(&file(&bob, ask_for(f)).await); for w in secret { assert!(!v.contains(w), "{f} tells {w}: {v}"); } assert!(v.contains("Site") && v.contains("40"), "hours are for everybody: {v}"); }
    let svg = String::from_utf8(file(&t, ask_for("svg")).await).unwrap(); assert!(svg.contains("Money per hour") && svg.contains("15,308"), "{svg}"); let svg = String::from_utf8(file(&bob, ask_for("svg")).await).unwrap(); for w in secret { assert!(!svg.contains(w), "the picture tells {w}"); } assert!(file(&t, ask_for("pdf")).await.starts_with(b"%PDF")); assert!(file(&bob, ask_for("pdf")).await.starts_with(b"%PDF"));
    let r = t.post("/r/saved_reports", json!({"name": "Alone", "type": "table", "attach": "xlsx", "settings": q(json!(["formula.per_hour"]), json!(["name"]))})).await; assert!(String::from_utf8(file(&t, json!({"what": "report", "id": id(&r), "format": "csv"})).await).unwrap().contains("765.4"));
    // Filters over the page: by a formula it narrows, and nobody learns from it what they may not see.
    let at = format!("/dashboards/{me}/figures"); let v = t.post(&at, json!({"filters": {"worth": ["golden"]}})).await; let text = v.to_string(); assert!(text.contains("App") && !text.contains("Site"), "{text}"); let same = async |w: &str| bob.post(&at, json!({"filters": {"worth": [w]}})).await.to_string().replace(w, "·"); let (a, b) = (same("golden").await, same("nonsense").await); assert_eq!(a, b, "a filter answers what may not be asked"); for w in secret { assert!(!a.contains(w), "{w}: {a}"); }
    let v = bob.get(&format!("/dashboards/{me}/definition")).await.to_string(); assert!(!v.contains("golden"), "{v}");
    // The records behind a figure.
    let own = |f: &str| json!([{"key": "x", "formula": f}]); let drill = async |who: &T, b: Value| who.req(Method::POST, "/query/drill", b).await; let base = |m: &str| json!({"source": "projects", "measures": [m], "formulas": own("{budget_amount} + 1")});
    let (s, v) = drill(&t, json!({"query": base("sum:formula.x"), "columns": ["name", "formula.x"], "sort": "-formula.x"})).await; assert!(s == 200 && v["rows"][0]["formula.x"] != Value::Null && v.to_string().contains("7778"), "{s} {v}");
    for b in [json!({"query": base("sum:formula.x")}), json!({"query": base("count"), "columns": ["name", "formula.x"]}), json!({"query": base("count"), "columns": ["name"], "sort": "-formula.x"}), json!({"query": base("count"), "columns": ["name"], "filter": {"field": "formula.x", "op": "gt", "value": 7000}}), json!({"query": base("count"), "columns": ["name", "formula.money2"]}), json!({"query": base("count"), "columns": ["name"], "filter": {"field": "formula.worth", "op": "eq", "value": "golden"}}), json!({"query": {"source": "time_entries", "measures": ["count"]}, "columns": ["project_id.formula.money2"]})] { let (s, v) = drill(&bob, b.clone()).await; assert!(s.is_client_error(), "{b}: {s} {v}"); for w in secret { assert!(!v.to_string().contains(w), "{w}: {v}"); } }
    // Mails: each person inside with their own rights, people outside with those of whoever set it up.
    t.post(&format!("/dashboards/{me}/schedules"), json!({"every": "week", "weekday": 1, "hour": 6, "format": "xlsx", "recipients": [t.user, bob.user], "outside": ["client@else.example"]})).await; t.sql("update dashboard_schedules set next_at = now() - interval '1 minute'").await; assert_eq!(keystead_server::insight::schedules::run_due(&t.app).await.unwrap(), 3);
    let l: Vec<(String, String, Option<Vec<u8>>)> = sqlx::query_as("select o.to_email, o.body_text || coalesce(o.body_html, ''), e.body from email_outbox o left join export_files e on e.id = o.file_ids[1]").fetch_all(&mut *t.system().await.c).await.unwrap(); assert_eq!(l.len(), 3);
    for (to, words, body) in &l { let v = unzip(body.as_ref().unwrap()); if to.starts_with("bob") { for w in secret { assert!(!v.contains(w) && !words.contains(w), "{to} reads {w}"); } assert!(v.contains("40")); } else { assert!(v.contains("15308") && v.contains("765.4"), "{to}: {v}"); } }
    t.sql("delete from email_outbox").await; t.post(&format!("/saved_reports/{}/send", id(&r)), json!({})).await; let (words, body): (String, Option<Vec<u8>>) = sqlx::query_as("select o.body_text, e.body from email_outbox o left join export_files e on e.id = o.file_ids[1]").fetch_one(&mut *t.system().await.c).await.unwrap(); assert!(words.contains("Alone") && unzip(&body.unwrap()).contains("765.4"), "{words}");
    // A link shows the figures, not how they are worked out or which formulas there are.
    for (ty, oid, has) in [("dashboard", me.as_str(), "15308"), ("saved_report", id(&r), "765.4")] { let l = t.post("/share-links", json!({"object_type": ty, "object_id": oid})).await; let v = t.post(&format!("/public/share/{}", l["token"].as_str().unwrap()), json!({})).await.to_string(); assert!(v.contains(has), "{v}"); for no in ["SUM({", "{budget_amount}", "golden", "Client worth", "budget_hours}"] { assert!(!v.contains(no), "{ty} tells {no}: {v}"); } }
}

/// What links and mails to people outside have to know: which kept formulas a page stands on, and who changed each last.
#[tokio::test]
async fn every_change_of_a_kept_formula_has_a_number_and_an_author() {
    use keystead_server::insight::formulas::kept::behind; let t = boot().await; world(&t).await; let ann = t.member("bea", "member", &[]).await; let new = async |s: &str, n: &str, f: &str| id(&t.post("/formulas", json!({"source": s, "name": n, "formula": f})).await).to_string();
    let base = new("projects", "Base", "{budget_hours} * 2").await; let far = new("companies", "Far", "LEN({name})").await; let top = new("projects", "Top", "{formula.base} + {company_id.formula.far}").await; let other = new("projects", "Other", "1").await;
    let on = async |s: &str, said: Value| -> Vec<(String, i32)> { let mut tx = kit::tx(&t).await; let mut l: Vec<(String, i32)> = behind(&mut tx, s, &said).await.unwrap().into_iter().map(|x| (x.0.to_string(), x.1)).collect(); l.sort(); l }; let sorted = |l: &[(&String, i32)]| { let mut l: Vec<(String, i32)> = l.iter().map(|x| (x.0.clone(), x.1)).collect(); l.sort(); l };
    let asks = [("projects", json!({"query": {"source": "projects", "measures": ["sum:formula.top"]}})), ("projects", json!({"query": {"source": "projects", "measures": ["count"], "filter": {"field": "formula.top", "op": "gt", "value": 1}}})), ("time_entries", json!({"query": {"source": "time_entries", "measures": ["count"], "group_by": ["project_id.formula.top"]}})), ("projects", json!({"query": {"source": "projects", "measures": ["formula.mine"], "formulas": [{"key": "mine", "formula": "SUM({formula.top})"}]}})), ("projects", json!({"source": "projects", "columns": ["name"], "sort": ["-formula.top"]}))];
    for (s, q) in &asks { assert_eq!(on(s, q.clone()).await, sorted(&[(&base, 1), (&far, 1), (&top, 1)]), "{q}"); }
    // A key the question brings itself isn't the kept one.
    assert_eq!(on("projects", json!({"query": {"source": "projects", "measures": ["sum:formula.top"], "formulas": [{"key": "top", "formula": "{formula.other}"}]}})).await, sorted(&[(&other, 1)]));
    let authors = async |f: &str| -> Vec<(String, i32)> { sqlx::query_as("select coalesce(user_id::text, ''), n from formula_authors where formula_id = $1::uuid order by n").bind(f).fetch_all(&mut *t.system().await.c).await.unwrap() };
    let at = |f: &str| format!("/formulas/{f}"); ann.patch(&at(&base), json!({"formula": "{budget_hours} * 3", "anyway": true})).await; t.patch(&at(&base), json!({"description": "Only words about it", "editors": null})).await; assert_eq!(authors(&base).await, [(t.user.clone(), 1), (ann.user.clone(), 2)]); t.patch(&at(&base), json!({"name": "Basis"})).await; assert_eq!(authors(&base).await, [(ann.user.clone(), 2), (t.user.clone(), 3)]);
    ann.fails(Method::PATCH, &at(&base), json!({"formula": "{nope}", "anyway": true}), 422).await; assert_eq!(on("projects", asks[0].1.clone()).await, sorted(&[(&base, 3), (&far, 1), (&top, 1)]));
    // Deleted it still counts, and the next one of that key is another one.
    ann.del(&format!("{}?anyway=true", at(&base))).await; assert_eq!(authors(&base).await, [(t.user.clone(), 3), (ann.user.clone(), 4)]); assert_eq!(on("projects", asks[0].1.clone()).await, sorted(&[(&base, 4), (&far, 1), (&top, 1)])); let again = new("projects", "Base", "1").await; assert_eq!(on("projects", asks[0].1.clone()).await, sorted(&[(&again, 1), (&far, 1), (&top, 1)]));
}
