//! What stands out in a chart: a direction, an unusual period, a few groups that make up most of it. Only with enough to go by, worded with care,
//! each with its numbers and the way to the records. It says that something is so, never why.
use super::{dashboards::{self, Preview}, look::{num, tidy}, saved, suggest::{day, next}};
use crate::{business::{reports, util::org}, ctx::{App, Ctx, Tx}, error::Result};
use axum::{Json, Router, routing::post};
use serde_json::{Value, json};

pub fn routes() -> Router<App> { Router::new().route("/charts/findings", post(findings_h)) }
const FEW: i64 = 10;

struct Found { kind: &'static str, /** With {a}, {b}… where a figure goes. */ say: String, values: Vec<(&'static str, f64, String)>, path: Vec<Value>, weight: f64 }
pub fn middle(v: &[f64]) -> f64 { if v.is_empty() { return 0.0; } let mut v = v.to_vec(); v.sort_by(f64::total_cmp); let n = v.len(); if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 } }
/// How far each value lies from the middle, in units of the usual distance (median absolute deviation, scaled to a standard deviation).
pub fn apart(v: &[f64]) -> Vec<f64> { let m = middle(v); let d = middle(&v.iter().map(|x| (x - m).abs()).collect::<Vec<_>>()) * 1.4826; v.iter().map(|x| if d > 0.0 { (x - m) / d } else { 0.0 }).collect() }
/// The usual step from one period to the next (Theil-Sen), and how sure the direction is (Mann-Kendall z).
pub fn direction(v: &[f64]) -> (f64, f64) {
    let n = v.len(); let mut slopes = vec![]; let mut s = 0.0_f64; for i in 0..n { for j in i + 1..n { slopes.push((v[j] - v[i]) / (j - i) as f64); s += match v[j].total_cmp(&v[i]) { std::cmp::Ordering::Less => -1.0, std::cmp::Ordering::Equal => 0.0, _ => 1.0 }; } }
    // Values that occur more than once make the count less telling.
    let mut sorted = v.to_vec(); sorted.sort_by(f64::total_cmp); let ties: f64 = sorted.chunk_by(|a, b| a == b).map(|c| { let t = c.len() as f64; t * (t - 1.0) * (2.0 * t + 5.0) }).sum(); let f = n as f64; let var = (f * (f - 1.0) * (2.0 * f + 5.0) - ties) / 18.0; let z = if var <= 0.0 || s == 0.0 { 0.0 } else { (s - s.signum()) / var.sqrt() }; (middle(&slopes), z)
}
fn over_time(points: &[(String, f64)], field: &str, bucket: &str, format: &str) -> Vec<Found> {
    let v: Vec<f64> = points.iter().map(|p| p.1).collect(); let n = v.len(); let mut out = vec![]; if n < 6 { return out; } let step = |i: usize| vec![json!({"field": field, "bucket": bucket, "value": points[i].0})]; let f = |x: &str| x.to_string();
    let (slope, z) = direction(&v); let start = middle(&v) - slope * (n as f64 - 1.0) / 2.0; let end = start + slope * (n as f64 - 1.0); let moved = (end - start).abs() / middle(&v).abs().max(1e-9);
    if z.abs() >= 1.96 && moved >= 0.1 { out.push(Found { kind: "trend", say: format!("Over these {n} full {bucket}s the figure tends to {}: from around {{a}} to around {{b}}.", if slope > 0.0 { "rise" } else { "fall" }), values: vec![("a", start.max(if v.iter().all(|x| *x >= 0.0) { 0.0 } else { f64::MIN }), f(format)), ("b", end.max(if v.iter().all(|x| *x >= 0.0) { 0.0 } else { f64::MIN }), f(format))], path: vec![], weight: (z.abs() / 4.0).min(1.0) }); }
    // Compared with the direction, so a steady rise doesn't make its last period look odd.
    let left: Vec<f64> = v.iter().enumerate().map(|(i, x)| x - if z.abs() >= 1.96 { start + slope * i as f64 } else { 0.0 }).collect(); let far = apart(&left);
    if n >= 8 { let mut odd: Vec<usize> = (0..n).filter(|i| far[*i].abs() > 3.5).collect(); odd.sort_by(|a, b| far[*b].abs().total_cmp(&far[*a].abs())); if odd.len() * 5 <= n { for i in odd.into_iter().take(2) { let usual = v[i] - left[i] + middle(&left); out.push(Found { kind: "unusual", say: format!("{{at}} is unusually {}: {{a}}, where around {{b}} is usual.", if far[i] > 0.0 { "high" } else { "low" }), values: vec![("a", v[i], f(format)), ("b", usual, f(format))], path: step(i), weight: (far[i].abs() / 10.0).clamp(0.4, 0.95) }); } } }
    let last = n - 1; let usual = middle(&v[..last]); let d = v[last] - usual; if far[last].abs() <= 3.5 && z.abs() < 1.96 && usual.abs() > 0.0 && (d / usual).abs() >= 0.25 && far[last].abs() >= 1.5 { out.push(Found { kind: "latest", say: format!("The last full {bucket}, {{at}}, is {{c}} {} the middle of the {last} before it: {{a}} against {{b}}.", if d > 0.0 { "above" } else { "below" }), values: vec![("a", v[last], f(format)), ("b", usual, f(format)), ("c", (d / usual).abs() * 100.0, f("percent"))], path: step(last), weight: 0.5 }); }
    out
}
/// A period the way people say it: April 2026 rather than 2026-04.
fn called(raw: &str, bucket: &str) -> String {
    let Some(d) = day(raw) else { return raw.into() }; match bucket { "month" => d.format("%B %Y").to_string(), "year" => d.format("%Y").to_string(), "quarter" => raw.split_once('-').map_or(raw.to_string(), |(y, q)| format!("{q} {y}")), "week" => format!("the week of {}", d.format("%-d %B %Y")), "day" => d.format("%-d %B %Y").to_string(), _ => raw.into() }
}
struct Part { raw: Value, value: f64 }
fn over_groups(parts: &[Part], field: &str, format: &str, adds: bool) -> Vec<Found> {
    let n = parts.len(); let mut out = vec![]; let v: Vec<f64> = parts.iter().map(|p| p.value).collect(); let step = |i: usize| vec![json!({"field": field, "value": parts[i].raw})]; let mut order: Vec<usize> = (0..n).collect(); order.sort_by(|a, b| v[*b].total_cmp(&v[*a])); let sum: f64 = v.iter().sum();
    if adds && n >= 4 && sum > 0.0 && v.iter().all(|x| *x >= 0.0) {
        let first = v[order[0]] / sum; let mut held = 0.0; let mut few = 0; for i in &order { held += v[*i]; few += 1; if held >= sum * 0.8 { break; } }
        if first >= 0.4 && first > 2.0 / n as f64 { out.push(Found { kind: "concentration", say: "{at} makes up {a} of the total: {b} of {c}.".into(), values: vec![("a", first * 100.0, "percent".into()), ("b", v[order[0]], format.into()), ("c", sum, format.into())], path: step(order[0]), weight: first.min(0.95) }); }
        else if n >= 6 && few * 3 <= n { out.push(Found { kind: "concentration", say: format!("{few} of {n} make up {{a}} of the total."), values: vec![("a", held / sum * 100.0, "percent".into())], path: vec![], weight: 0.6 }); }
    }
    if n >= 8 { let far = apart(&v); let odd: Vec<usize> = order.iter().copied().filter(|i| far[*i].abs() > 3.5).collect(); if !odd.is_empty() && odd.len() * 5 <= n { let i = odd[0]; if !out.iter().any(|f| f.path == step(i)) { out.push(Found { kind: "unusual", say: format!("{{at}} stands far {} the others: {{a}}, where the middle one has {{b}}.", if far[i] > 0.0 { "above" } else { "below" }), values: vec![("a", v[i], format.into()), ("b", middle(&v), format.into())], path: step(i), weight: 0.55 }); } } }
    out
}
async fn findings_h(ctx: Ctx, Json(b): Json<Preview>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; Ok(Json(findings(&mut tx, b).await?)) }
pub async fn findings(tx: &mut Tx, mut b: Preview) -> Result<Value> {
    // The look folds and hides; findings read everything the question answers.
    if let Some(s) = b.settings.as_object_mut() { s.remove("look"); s.insert("compare".into(), json!(true)); if let Some(q) = s.get_mut("query").and_then(Value::as_object_mut) { for k in ["limit", "sort", "having", "subtotals"] { q.remove(k); } } }
    let kind = b.kind.clone(); let a = dashboards::preview(tx, b).await?; let (data, ask) = (&a["data"], &a["ask"]); let rows = data["rows"].as_array().cloned().unwrap_or_default(); let o = org(tx).await?; let none = |why: String, n: i64| json!({"findings": [], "enough": false, "why": why, "records": n, "ask": ask});
    let q = &ask["query"]; let report = ask["report"].is_string(); if !q.is_object() && !report { return Ok(none("Findings need figures, and this shows none.".into(), 0)); }
    let mut records = rows.len() as i64; let (groups, value, format, adds, name) = if report { let g = ask["group_by"].as_str().unwrap_or_default(); let c = data["chart"]["series"][0]["key"].as_str().unwrap_or_default().to_string(); let col = data["columns"].as_array().into_iter().flatten().find(|x| x["key"] == c.as_str()).cloned().unwrap_or_default(); if rows.len() < 4 { return Ok(none(format!("There {} only {} row{} here, too few to say more than the table does.", if rows.len() == 1 { "is" } else { "are" }, rows.len(), if rows.len() == 1 { "" } else { "s" }), records)); }
            (vec![json!({"field": g, "bucket": if matches!(g, "day" | "week" | "month" | "quarter" | "year") { json!(g) } else { Value::Null }})], c, col["format"].as_str().unwrap_or("number").to_string(), !data["totals"][col["key"].as_str().unwrap_or_default()].is_null() && col["format"] != "percent", col["label"].as_str().unwrap_or_default().to_string()) }
        else { let mut c = q.clone(); c["measure"] = json!({"agg": "count"}); c["group_by"] = json!([]); if let Some(m) = c.as_object_mut() { for k in ["limit", "sort", "measures", "having", "subtotals"] { m.remove(k); } } records = num(&saved::table(tx, &json!({"query": c}), vec![], None, &reports::Only::default()).await?["rows"][0]["value"]) as i64; let col = data["columns"].as_array().into_iter().flatten().find(|x| x["key"] == "value").cloned().unwrap_or_default(); (q["group_by"].as_array().cloned().unwrap_or_default(), "value".to_string(), col["format"].as_str().unwrap_or("number").to_string(), super::look::adds(q), col["label"].as_str().unwrap_or("Count").to_string()) };
    if !report && records < FEW { return Ok(none(format!("{} Findings start at {FEW}, so that chance doesn't look like a pattern.", match records { 0 => "No records fit this yet.".into(), 1 => "Only one record is behind this.".to_string(), n => format!("Only {n} records are behind this.") }), records)); }
    let mut out: Vec<Found> = vec![]; let mut names: Vec<(Value, String)> = vec![];
    for (i, g) in groups.iter().enumerate().take(2) {
        let key = g["field"].as_str().unwrap_or_default(); let read = if report { if rows[0].get("id").is_some() { "id" } else { "name" } } else { key }; let bucket = g["bucket"].as_str(); if matches!(kind.as_str(), "histogram" | "box") || (i > 0 && !adds) || (i == 0 && groups.len() > 1 && !adds) { break; }
        let mut parts: Vec<Part> = vec![]; for r in &rows { if !names.iter().any(|n| n.0 == r[read]) { names.push((r[read].clone(), r[format!("{read}_label")].as_str().or(r["name"].as_str()).or(r[read].as_str()).unwrap_or("None").to_string())); } match parts.iter_mut().find(|p| p.raw == r[read]) { Some(p) => p.value += num(&r[&value]), None => parts.push(Part { raw: r[read].clone(), value: num(&r[&value]) }) } }
        if let Some(bucket) = bucket {
            let mut at: Vec<(chrono::NaiveDate, String, f64)> = parts.iter().filter_map(|p| Some((day(p.raw.as_str()?)?, p.raw.as_str()?.to_string(), p.value))).collect(); at.sort_by_key(|a| a.0); let mut all: Vec<(String, f64)> = vec![]; let Some(mut d) = at.first().map(|x| x.0) else { continue }; let end = at.last().unwrap().0;
            // Empty periods count as nothing when figures add up. The running period isn't over, so it doesn't count.
            while d <= end && all.len() < 1000 { let n = next(d, bucket); if n <= o.today { match at.iter().find(|x| x.0 == d) { Some(x) => all.push((x.1.clone(), x.2)), None if adds => { let k = match bucket { "month" => d.format("%Y-%m").to_string(), "year" => d.format("%Y").to_string(), "quarter" => format!("{}-Q{}", d.format("%Y"), (chrono::Datelike::month0(&d) / 3) + 1), _ => d.to_string() }; names.push((json!(k), k.clone())); all.push((k, 0.0)); } None => {} } } d = n; }
            out.extend(over_time(&all, key, bucket, &format));
        } else { out.extend(over_groups(&parts, key, &format, adds)); }
    }
    if kind == "histogram" { let s = &data["spread"]; let (m, mean) = (num(&s["middle"]), num(&s["average"])); let f = s["format"].as_str().unwrap_or("number"); if records >= 20 && m > 0.0 && mean >= m * 1.4 { out.push(Found { kind: "spread", say: "Half of the values are at most {a}, while the average is {b}: a few large ones pull it up.".into(), values: vec![("a", m, f.into()), ("b", mean, f.into())], path: vec![], weight: 0.6 }); } }
    if kind == "box" && let Some(r) = rows.iter().filter(|r| num(&r["count"]) >= 8.0).max_by(|a, b| num(&a["outside"]).total_cmp(&num(&b["outside"]))).filter(|r| num(&r["outside"]) > 0.0) { let g = groups.first().map(|g| g["field"].as_str().unwrap_or_default().to_string()).unwrap_or_default(); names.push((r[&g].clone(), r[format!("{g}_label")].as_str().or(r[&g].as_str()).unwrap_or("None").into())); out.push(Found { kind: "unusual", say: "{at} has {a} values far outside its usual range, which runs from {b} to {c}.".into(), values: vec![("a", num(&r["outside"]), "number".into()), ("b", num(&r["low"]), format.clone()), ("c", num(&r["high"]), format.clone())], path: vec![json!({"field": g, "bucket": groups[0]["bucket"], "value": r[&g]})], weight: 0.5 }); }
    if !a["before"].is_null() && (adds || groups.is_empty()) && !matches!(kind.as_str(), "histogram" | "box") { let sum = |v: &Value| v.as_array().into_iter().flatten().map(|r| num(&r[&value])).sum::<f64>(); let (now, was) = (sum(&data["rows"]), sum(&a["before"]["rows"])); if was.abs() > 0.0 && ((now - was) / was).abs() >= 0.15 { out.push(Found { kind: "before", say: format!("{{c}} {} than in the {} days before: {{a}} against {{b}}.", if now > was { "more" } else { "less" }, a["before"]["from"].as_str().and_then(|x| Some((a["before"]["to"].as_str()?.parse::<chrono::NaiveDate>().ok()? - x.parse::<chrono::NaiveDate>().ok()?).num_days() + 1)).unwrap_or(0)), values: vec![("a", now, format.clone()), ("b", was, format.clone()), ("c", ((now - was) / was).abs() * 100.0, "percent".into())], path: vec![], weight: 0.65 }); } }
    out.sort_by(|a, b| b.weight.total_cmp(&a.weight)); out.truncate(6);
    let list: Vec<Value> = out.into_iter().map(|f| { let at = f.path.first().map(|p| names.iter().find(|n| n.0 == p["value"]).map_or("None".to_string(), |n| match (n.0.as_str(), p["bucket"].as_str()) { (Some(raw), Some(b)) => called(raw, b), _ => n.1.clone() })); let mut text = f.say.clone(); for (k, v, fm) in &f.values { let v = if fm == "percent" { v.round() } else { *v }; text = text.replace(&format!("{{{k}}}"), &saved::cell(&tidy(v), fm, &o.base)); } if let Some(n) = &at { let mut c = n.chars(); let first = c.next().map(|x| x.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default(); text = match text.strip_prefix("{at}") { Some(rest) => format!("{first}{rest}"), None => text.replace("{at}", n) }; }
        json!({"kind": f.kind, "text": text, "say": f.say, "at": at, "values": f.values.iter().map(|(k, v, fm)| (k.to_string(), json!({"value": tidy(*v), "format": fm}))).collect::<serde_json::Map<_, _>>(), "path": f.path, "strength": tidy(f.weight)}) }).collect();
    Ok(json!({"findings": list, "enough": true, "why": if list.is_empty() { json!("Nothing stands out. The figures are close to what is usual.") } else { Value::Null }, "about": name, "records": records, "ask": ask, "column": report.then_some(value), "caution": "These are patterns in the figures. They don't say why."}))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pts(v: &[f64]) -> Vec<(String, f64)> { v.iter().enumerate().map(|(i, x)| (format!("2025-{:02}", i + 1), *x)).collect() }
    #[test] fn periods_are_said_in_words() { for (raw, b, want) in [("2026-04", "month", "April 2026"), ("2026-Q2", "quarter", "Q2 2026"), ("2026-04-06", "week", "the week of 6 April 2026"), ("2026-04-06", "day", "6 April 2026"), ("None", "month", "None")] { assert_eq!(called(raw, b), want); } }
    #[test] fn a_direction_needs_more_than_noise() {
        let k = |v: &[f64]| over_time(&pts(v), "d", "month", "number").into_iter().map(|f| f.kind).collect::<Vec<_>>();
        assert_eq!(k(&[10.0, 12.0, 13.0, 15.0, 18.0, 19.0, 22.0, 24.0]), ["trend"]); assert!(k(&[10.0, 12.0, 9.0, 11.0, 10.0, 12.0, 9.0, 11.0]).is_empty()); assert!(k(&[1.0, 2.0, 3.0]).is_empty()); assert_eq!(k(&[10.0, 12.0, 9.0, 60.0, 10.0, 12.0, 9.0, 11.0, 10.0]), ["unusual"]); assert!(k(&[5.0; 12]).is_empty());
    }
    #[test] fn a_few_groups_that_hold_most_are_named() {
        let g = |v: &[f64]| over_groups(&v.iter().enumerate().map(|(i, x)| Part { raw: json!(i), value: *x }).collect::<Vec<_>>(), "g", "money", true); let one = g(&[70.0, 10.0, 10.0, 10.0]); assert_eq!((one[0].kind, one[0].path[0]["value"].as_i64()), ("concentration", Some(0))); assert!(g(&[10.0, 11.0, 9.0, 10.0, 12.0]).is_empty()); assert!(g(&[9.0, 1.0]).is_empty()); assert!(g(&[30.0, 30.0, 30.0, 2.0, 2.0, 2.0, 2.0, 1.0, 1.0])[0].say.starts_with("3 of 9"));
    }
}
