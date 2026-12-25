//! Every kind of chart is drawn, with what its data says, and nothing in it can load or run anything. `PICTURES=<folder>` keeps them to look at.
use keystead_charts::*;
use serde_json::{Value, json};

fn widget(kind: &str, settings: Value, data: Value) -> Widget { Widget { kind: kind.into(), title: "Title".into(), settings, data, currency: "EUR".into(), week_start: 1, ..Default::default() } }
fn see(name: &str, w: &Widget) -> String { let d = draw(w, 560.0, 300.0).unwrap_or_else(|| panic!("{name} has no picture")); if let Ok(dir) = std::env::var("PICTURES") { std::fs::write(format!("{dir}/{name}.svg"), &d.svg).unwrap(); } assert!(!d.svg.contains("NaN") && !d.svg.contains("inf"), "{name}"); d.svg }
const NAMES: [&str; 6] = ["Harbour & Sons", "Globex", "Initech <b>", "Umbrella Consulting Group", "Wayne", "Stark Industries"];
fn one(n: usize) -> Value { json!({"columns": [{"key": "c", "label": "Client"}, {"key": "value", "label": "Total", "format": "money"}], "rows": (0..n).map(|i| json!({"c": format!("id{i}"), "c_label": NAMES[i % 6], "value": 48000 - i as i64 * 5200})).collect::<Vec<_>>()}) }
fn two() -> Value { let mut r = vec![]; for m in 1..7 { for (i, s) in ["Design", "Build", "Advice"].iter().enumerate() { if (m + i) % 5 != 0 { r.push(json!({"m": format!("2026-0{m}"), "s": s, "s_label": s, "value": (m * 700 + i * 900) % 3100 + 400})); } } } json!({"columns": [{"key": "m", "label": "Month"}, {"key": "s", "label": "Service"}, {"key": "value", "label": "Hours", "format": "minutes"}], "rows": r}) }
fn months() -> Value { json!({"columns": [{"key": "m", "label": "Month"}, {"key": "value", "label": "Revenue", "format": "money"}], "rows": (1..10).filter(|m| *m != 4).map(|m| json!({"m": format!("2026-0{m}"), "value": m * 3000 % 17000 + 2000})).collect::<Vec<_>>()}) }
fn q1(look: Value) -> Value { json!({"query": {"source": "invoices", "measure": {"agg": "sum", "field": "total"}, "group_by": [{"field": "c"}]}, "look": look}) }
fn q2(look: Value) -> Value { json!({"query": {"source": "time_entries", "measure": {"agg": "sum", "field": "minutes"}, "group_by": [{"field": "m", "bucket": "month"}, {"field": "s"}]}, "look": look}) }
fn qm(look: Value) -> Value { json!({"query": {"source": "invoices", "measure": {"agg": "sum", "field": "total"}, "group_by": [{"field": "m", "bucket": "month"}]}, "look": look, "date_field": "date"}) }

#[test]
fn every_kind_is_drawn() {
    for k in ["bar", "hbar", "pie", "donut", "funnel", "treemap", "waterfall", "battery", "bullet"] { let mut s = q1(json!({})); s["target"] = json!(30000); let v = see(k, &widget(k, s, one(6))); assert!(v.contains("Harbour &amp; Sons") || matches!(k, "bar" | "waterfall"), "{k}"); assert!(!v.contains("<b>"), "{k}"); }
    for k in ["stacked_bar", "grouped_bar", "share_bar", "line", "area", "multiples", "heatmap", "sankey"] { let v = see(k, &widget(k, q2(json!({"totals": true, "labels": {"show": "all"}})), two())); assert!(v.contains("Design") && v.contains(" 26<"), "{k}"); }
    let mut w = widget("line", qm(json!({"curve": "smooth", "labels": {"show": "ends"}})), months()); w.before = json!({"columns": w.data["columns"], "rows": [{"m": "2025-02", "value": 4000}, {"m": "2025-08", "value": 9000}]}); w.settings["target"] = json!(12000); w.settings["notes"] = json!([{"at": "2026-05", "text": "New office"}]); let v = see("line_one", &w); assert!(v.contains("Period before") && v.contains("Target") && v.contains("€12K"), "{v}");
    let mut d = months(); d["second"] = json!([{"m": "2026-01", "value": 40}, {"m": "2026-08", "value": 90}]); d["second_format"] = json!("hours"); let mut s = qm(json!({})); s["second"] = json!({"measure": {"agg": "sum", "field": "hours"}}); see("combo", &widget("combo", s.clone(), d.clone()));
    let mut d = one(6); d["second"] = json!((0..6).map(|i| json!({"c": format!("id{i}"), "value": 10 + i * 7 % 20})).collect::<Vec<_>>()); d["third"] = json!((0..6).map(|i| json!({"c": format!("id{i}"), "value": i})).collect::<Vec<_>>()); let mut s = q1(json!({})); s["second"] = json!({"measure": {"agg": "count"}, "label": "Invoices"}); s["third"] = json!({"measure": {"agg": "sum", "field": "hours"}}); see("scatter", &widget("scatter", s, d));
    let bins = json!({"columns": [], "of": "Total", "spread": {"count": 40, "lowest": 0, "highest": 5000, "average": 2100, "q1": 900, "middle": 1700, "q3": 3000, "format": "money"}, "rows": (0..10).map(|i| json!({"from": i * 500, "to": (i + 1) * 500, "value": ([4, 9, 12, 6, 3, 2, 2, 1, 0, 1][i])})).collect::<Vec<_>>()}); see("histogram", &widget("histogram", json!({"query": {"measure": {"agg": "sum", "field": "total"}}}), bins));
    let b = json!({"columns": [{"key": "c", "label": "Client"}, {"key": "value", "label": "Total", "format": "money"}], "rows": (0..5).map(|i| json!({"c": i, "c_label": NAMES[i], "count": 12, "low": 100 * i, "q1": 300 + 100 * i, "value": 700 + 60 * i, "average": 800 + 60 * i, "q3": 1200 + 100 * i, "high": 2400, "lowest": 50, "highest": 5000, "outside": i})).collect::<Vec<_>>()}); see("box", &widget("box", q1(json!({})), b));
    let mut w = widget("change", q1(json!({})), one(5)); w.data["from"] = json!("2026-04-01"); w.data["to"] = json!("2026-06-30"); w.before = json!({"from": "2026-01-01", "to": "2026-03-31", "columns": w.data["columns"], "rows": [{"c": "id0", "value": 60000}, {"c": "id1", "value": 20000}, {"c": "id9", "c_label": "Gone", "value": 9000}]}); assert!(see("change", &w).contains("Gone"));
    let days = json!({"columns": [{"key": "m", "label": "Day"}, {"key": "value", "label": "Hours", "format": "minutes"}], "rows": (0..150).step_by(2).map(|i| json!({"m": (chrono::NaiveDate::from_ymd_opt(2026, 1, 5).unwrap() + chrono::Days::new(i)).to_string(), "value": i * 37 % 480})).collect::<Vec<_>>()}); let mut s = qm(json!({})); s["query"]["group_by"][0]["bucket"] = json!("day"); see("calendar_heat", &widget("calendar_heat", s, days));
    for k in ["number", "progress", "gauge"] { let mut w = widget(k, json!({"query": {"measure": {"agg": "sum", "field": "total"}}, "target": 200000, "look": {"rules": [{"op": "lt", "value": 200000, "color": "#c4342d", "label": "Behind"}]}}), json!({"columns": [{"key": "value", "label": "Total", "format": "money"}], "rows": [{"value": 148250.5}]})); w.before = json!({"columns": w.data["columns"], "rows": [{"value": 120000}]}); if k == "number" { w.trend = json!({"bucket": "month", "points": [{"at": "a", "value": 3}, {"at": "b", "value": 9}, {"at": "c", "value": 5}]}); } assert!(see(k, &w).contains("€148"), "{k}"); }
    let r = json!({"columns": [{"key": "month", "label": "Month"}, {"key": "in", "label": "Coming in", "format": "money"}, {"key": "out", "label": "Going out", "format": "money"}], "chart": {"type": "bar", "x": "month", "series": [{"key": "in", "label": "In"}, {"key": "out", "label": "Out"}]}, "rows": (1..7).map(|m| json!({"month": format!("2026-0{m}"), "in": m * 1000, "out": 4200 - m * 300})).collect::<Vec<_>>()}); see("report", &widget("report", json!({"report": {"name": "cash-flow", "view": "chart"}}), r));
}
#[test]
fn a_look_is_followed_on_dark_too() {
    let mut w = widget("bar", q1(json!({"values": {"id1": "#112233"}, "labels": {"show": "all", "share": true}, "corners": "square", "group_axis": {"title": "Who"}, "value_axis": {"title": "How much"}})), one(4)); w.dark = true; let v = see("bar_dark", &w); assert!(v.contains("Who") && v.contains("How much") && v.contains("#0a0a0a") && !v.contains("#112233"), "a colour too dark for a dark page is lifted: {v}");
}
#[test]
fn tables_carry_names_order_and_totals() {
    let t = table(&widget("bar", q1(json!({"columns": [{"key": "value", "label": "Net", "decimals": 0}, {"key": "c"}]})), one(3))).unwrap(); assert_eq!(t.cols.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(), ["Net", "Client"]); assert_eq!(t.text(0, &t.rows[0][0]), "€48,000"); assert_eq!(t.foot.as_ref().unwrap()[0], json!(48000.0 + 42800.0 + 37600.0));
    let p = table(&widget("pivot", json!({"query": {"measure": {"agg": "sum", "field": "x"}, "group_by": [{"field": "m", "bucket": "month"}, {"field": "s"}]}}), two())).unwrap(); assert_eq!(p.cols.last().unwrap().label, "Total"); assert_eq!(p.rows.len(), 6); assert!(p.foot.is_some());
    assert!(table(&widget("text", json!({}), Value::Null)).is_none());
}
#[test]
fn a_radar_has_a_spoke_per_group() {
    let v = see("radar", &widget("radar", q1(json!({"labels": {"show": "all"}})), one(6))); assert!(v.contains("Globex") && v.contains("€42.8K"), "{v}"); let mut d = two(); for r in d["rows"].as_array_mut().unwrap() { if let Some(m) = r.as_object_mut() { m.remove("m_label"); } } assert!(see("radar_two", &widget("radar", q2(json!({})), d)).contains("Design"));
    let few = draw(&widget("radar", q1(json!({})), one(2)), 560.0, 300.0).unwrap(); assert!(few.said[0].contains("three groups")); assert!(draw(&widget("radar", q1(json!({"top": null})), one(40)), 560.0, 300.0).unwrap().said.iter().any(|s| s.contains("The first 16 of 40")));
}
#[test]
fn thousands_of_points_keep_their_peaks() {
    let day = |i: u64| (chrono::NaiveDate::from_ymd_opt(2021, 1, 1).unwrap() + chrono::Days::new(i)).to_string(); let rows: Vec<Value> = (0..2000).map(|i| json!({"m": day(i), "value": if i == 777 { 90000 } else { 4000 + (i * 7919) % 3000 + i }})).collect(); let mut d = months(); d["rows"] = json!(rows); let mut s = qm(json!({})); s["query"]["group_by"][0]["bucket"] = json!("day");
    let v = see("long", &widget("line", s, d)); assert!(v.len() < 30_000, "{}", v.len()); let line = v.split("<path d=\"").nth(1).unwrap(); let top = line.split(['M', 'L', '"']).filter_map(|p| p.split(' ').nth(1)?.parse::<f64>().ok()).fold(f64::MAX, f64::min); assert!(top < 60.0, "the peak is gone: {top}");
}
#[test]
fn a_table_follows_its_view_and_visitors_get_no_more() {
    let mut w = widget("table", q1(json!({"table": {"filters": {"value": {"from": 40000}}, "sort": ["value"], "hide": []}})), one(5)); let t = table(&w).unwrap(); assert_eq!(t.rows.iter().map(|r| r[0].as_str().unwrap()).collect::<Vec<_>>(), ["Globex", "Harbour & Sons"]); assert_eq!(t.foot.unwrap()[1], json!(90800.0)); assert!(t.note.unwrap().contains("Total: from 40000"));
    w.view = json!({"q": "initech"}); assert_eq!(table(&w).unwrap().rows.len(), 1, "what the reader has now wins"); w.view = Value::Null; figures::only_shown(&mut w); let said = format!("{} {}", w.data, w.settings); assert!(!said.contains("Initech") && !said.contains("40000") && said.contains("Globex"), "{said}"); assert_eq!(table(&w).unwrap().rows.len(), 2);
    let mut w = widget("table", q1(json!({"columns": [{"key": "value", "hide": true}]})), one(3)); figures::only_shown(&mut w); assert!(!w.data.to_string().contains("48000"), "{}", w.data);
    let mut w = widget("table", q2(json!({"table": {"group": "s", "sort": ["-value"]}})), two()); w.currency = "EUR".into(); let t = table(&w).unwrap(); assert_eq!(t.kinds.iter().filter(|k| **k == figures::LEVEL).count(), 3); assert_eq!(t.rows.len(), w.data["rows"].as_array().unwrap().len() + 3);
}
