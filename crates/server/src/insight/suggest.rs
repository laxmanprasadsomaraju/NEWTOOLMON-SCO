//! Which charts suit some data, best first, each with its reason. Plain rules over what the question answers: kinds of fields, how many values,
//! gaps, parts of a whole. Nothing is forbidden; what fits badly says why. Everything is worked out with the reader's rights.
use super::{dashboards::{self, Preview}, drill::{both, fields_of, kind_of}, fields::{Field, Source, humanise}, look::{adds, num, tidy}, saved};
use crate::{business::reports, ctx::{App, Ctx, Tx}, error::{Error, Result}};
use axum::{Json, Router, routing::{get, post, put}};
use chrono::NaiveDate;
use serde::Deserialize;
use serde_json::{Map, Value, json};

pub fn routes() -> Router<App> { Router::new().route("/charts/suggest", post(suggest_h)).route("/charts/look", get(|| async { Json(super::look::describe()) })).route("/charts/palettes", put(palettes_h)) }

#[derive(Deserialize)] struct Palettes { palettes: Value }
/// The organisation's own chart colours, all at once.
async fn palettes_h(ctx: Ctx, Json(b): Json<Palettes>) -> Result<Json<Value>> {
    ctx.who.admin()?; super::look::check_brands(&b.palettes)?; let mut tx = ctx.tx().await?; let old = super::look::brands(&mut tx).await?; let l = if b.palettes.is_null() { json!([]) } else { b.palettes };
    let (org, name): (uuid::Uuid, String) = sqlx::query_as("update orgs set settings = settings || jsonb_build_object('brand_palettes', $1::jsonb) where id = cur_org() returning id, name").bind(&l).fetch_one(&mut *tx.c).await?;
    crate::platform::audit(&mut tx, "updated", "org", org, &name, json!({"changes": {"brand_palettes": [old, &l]}})).await?; tx.commit().await?; Ok(Json(json!({"palettes": l})))
}

#[derive(Deserialize)] #[serde(default)]
pub struct Ask { /** The question to draw. */ pub query: Value, /** Or only where the data is: then questions are suggested too. */ pub source: Option<String>, pub filters: Value, pub controls: Value, pub limit: usize }
impl Default for Ask { fn default() -> Self { Ask { query: Value::Null, source: None, filters: Value::Null, controls: Value::Null, limit: 8 } } }

/// One chart on offer.
struct Offer { kind: &'static str, title: String, settings: Value, why: String, score: f64 }
/// What a question's answer looks like.
#[derive(Default, Debug)] struct Shape { groups: usize, dated: bool, bucket: String, /** Values of the first and second grouping. */ first: usize, second: usize, /** Periods between the first and the last, and how many of them hold something. */ span: usize, held: usize, negative: bool, adds: bool, /** Share of the largest group. */ largest: f64, long_names: bool, steps: bool, records: i64, measure: String, by: String, then: String }

fn lower(s: &str) -> String { if s.chars().nth(1).is_some_and(char::is_uppercase) { return s.into(); } let mut c = s.chars(); c.next().map(|f| f.to_lowercase().collect::<String>() + c.as_str()).unwrap_or_default() }
pub fn day(k: &str) -> Option<NaiveDate> { if let Some((y, q)) = k.split_once("-Q") { return NaiveDate::from_ymd_opt(y.parse().ok()?, (q.parse::<u32>().ok()? - 1) * 3 + 1, 1); } match k.len() { 4 => NaiveDate::from_ymd_opt(k.parse().ok()?, 1, 1), 7 => format!("{k}-01").parse().ok(), _ => k.get(..10)?.parse().ok() } }
pub fn next(d: NaiveDate, bucket: &str) -> NaiveDate { let months = |n| d.checked_add_months(chrono::Months::new(n)).unwrap_or(NaiveDate::MAX); match bucket { "week" => d + chrono::Duration::days(7), "month" => months(1), "quarter" => months(3), "year" => months(12), _ => d + chrono::Duration::days(1) } }

/// A price or a rate per hour is compared or averaged; its total means nothing.
fn rate(key: &str, f: Option<&Field>) -> bool { f.is_some_and(|f| f.format == Some("percent")) || ["rate", "price", "probability", "percent", "score"].iter().any(|w| key == *w || key.ends_with(&format!("_{w}"))) }
async fn shape(tx: &mut Tx, q: &Value, data: &Value, fields: &[(String, Field)]) -> Result<Shape> {
    let rows = data["rows"].as_array().cloned().unwrap_or_default(); let groups = q["group_by"].as_array().cloned().unwrap_or_default(); let key = |i: usize| groups.get(i).and_then(|g| g["field"].as_str()).unwrap_or_default().to_string(); let (a, b) = (key(0), key(1));
    let named = |k: &str| fields.iter().find(|f| f.0 == k).map_or_else(|| humanise(k), |f| if f.1.name == "User" { "Person".into() } else { f.1.name.clone() }); let last = data["columns"].as_array().and_then(|c| c.iter().find(|x| x["key"] == "value").or(c.last())).cloned().unwrap_or_default();
    let mut s = Shape { groups: groups.len(), adds: adds(q) && !q["measure"]["field"].as_str().is_some_and(|k| rate(k, None)), bucket: groups.first().and_then(|g| g["bucket"].as_str()).unwrap_or_default().into(), measure: last["label"].as_str().unwrap_or("Count").into(), by: named(&a), then: named(&b), ..Default::default() }; s.dated = !s.bucket.is_empty();
    let mut one: Vec<(Value, f64)> = vec![]; let mut two: Vec<Value> = vec![]; for r in &rows { let v = num(&r["value"]); s.negative |= v < 0.0; match one.iter_mut().find(|x| x.0 == r[&a]) { Some(x) => x.1 += v, None => one.push((r[&a].clone(), v)) } if !b.is_empty() && !two.contains(&r[&b]) { two.push(r[&b].clone()); } s.long_names |= r[format!("{a}_label")].as_str().or(r[&a].as_str()).is_some_and(|n| n.chars().count() > 14); }
    s.first = one.len(); s.second = two.len(); let sum: f64 = one.iter().map(|x| x.1.abs()).sum(); s.largest = if sum > 0.0 { one.iter().map(|x| x.1.abs()).fold(0.0, f64::max) / sum } else { 0.0 };
    if s.dated { let mut d: Vec<NaiveDate> = one.iter().filter_map(|x| day(x.0.as_str()?)).collect(); d.sort(); s.held = d.len(); if let (Some(x), Some(z)) = (d.first(), d.last()) { let mut at = *x; while at <= *z && s.span < 2000 { s.span += 1; at = next(at, &s.bucket); } } }
    s.steps = a == "stage_id"; let mut c = json!({"source": q["source"], "measure": {"agg": "count"}, "filter": q["filter"], "include_subitems": q["include_subitems"] == true}); if q["path"].is_array() { c["path"] = q["path"].clone(); } s.records = num(&saved::table(tx, &json!({"query": c}), vec![], None, &reports::Only::default()).await?["rows"][0]["value"]) as i64; Ok(s)
}
/// How well every kind of chart suits an answer: above zero with the reason for it, below with the reason against.
fn judge(s: &Shape) -> Vec<(&'static str, f64, String)> {
    let (m, by, then, n, k) = (&s.measure, lower(&s.by), lower(&s.then), s.first, s.second); let mut out: Vec<(&'static str, f64, String)> = vec![]; let mut put = |t, v: f64, w: String| out.push((t, v, w));
    if s.groups == 0 { put("number", 80.0, "It is one figure, and one figure reads best as itself.".into()); put("gauge", 30.0, "Shows how near one figure is to a target, once you give it one.".into()); return out; }
    if s.groups == 1 && s.dated {
        let every = s.span; let gaps = s.span - s.held; let bucket = &s.bucket;
        if every >= 3 { put("line", 90.0 - if gaps * 3 > every { 25.0 } else { 0.0 }, format!("It covers {every} {bucket}s in order, and a line shows the direction best.")); } else { put("line", -1.0, format!("With {every} {bucket}{} there is no line to follow.", if every == 1 { "" } else { "s" })); }
        put("bar", if every <= 14 { 84.0 } else if every <= 40 { 62.0 } else { 20.0 }, if gaps * 3 > every { format!("{gaps} of {every} {bucket}s are empty, and bars show that openly.") } else { format!("Bars make single {bucket}s easy to compare.") });
        if s.adds && !s.negative && every >= 3 { put("area", 58.0, "Every period is an amount of its own, so the filled area reads as volume.".into()); } else if s.negative { put("area", -1.0, "Some figures are below zero, and a filled area hides which side they are on.".into()); }
        if bucket == "day" && s.held >= 20 { put("calendar_heat", 60.0, "With this many days, weekdays and quiet weeks show up in a calendar.".into()); }
        if s.adds && (3..=13).contains(&every) { put("waterfall", if s.negative { 66.0 } else { 34.0 }, format!("Shows how the {bucket}s add up to the total.")); }
        put("table", 30.0, "The exact figures, one row per period.".into()); put("donut", -1.0, "Time has an order, and slices of a circle don't show one.".into()); return out;
    }
    if s.groups == 1 {
        if n <= 1 { put("number", 70.0, format!("There is only one {by}, so the figure says it all.")); put("bar", -1.0, "One bar has nothing to be compared with.".into()); put("table", 40.0, "One row with its name.".into()); return out; }
        put("hbar", if s.long_names || n > 7 { 92.0 } else { 78.0 } - if n > 30 { 15.0 } else { 0.0 }, if n > 7 { format!("{n} values of {by} are easiest to read as a ranking, names in full.") } else if s.long_names { "The names are long, and lying bars leave room for them.".to_string() } else { "Shows the order from most to least.".to_string() });
        if n <= 12 { put("bar", if s.long_names { 66.0 } else { 86.0 }, format!("{n} values of {by} side by side, from one line up: the easiest way to compare them.")); } else { put("bar", -1.0, format!("{n} bars leave no room for the names. A ranking does.")); }
        if s.adds && !s.negative { if n <= 6 { put("donut", if n <= 4 { 60.0 } else { 48.0 }, format!("{n} parts make up one whole, and the largest is {:.0}% of it.", s.largest * 100.0)); } else { put("donut", -1.0, format!("{n} slices are too many to tell apart. Up to 6 work.")); }
            if n > 8 { put("treemap", if n > 15 { 70.0 } else { 52.0 }, format!("{n} parts of one whole fit into one picture when their size is an area.")); }
            if n > 5 && s.largest < 0.9 { put("bar_top", 57.0, "The largest ones on their own, and the rest as one bar.".into()); } }
        else if s.negative { put("donut", -1.0, "Some figures are below zero, and a slice can't be.".into()); put("treemap", -1.0, "Some figures are below zero, and an area can't be.".into()); if s.adds && n <= 15 { put("waterfall", 93.0, "Some figures add and some take away, and this shows how they reach the total.".into()); } }
        else { put("donut", -1.0, format!("{m} can't be added up, so there is no whole to divide.")); put("treemap", -1.0, format!("{m} can't be added up, so there is no whole to divide.")); }
        if s.steps { put("funnel", 88.0, "These are steps that follow each other, and a funnel shows how much is left at each.".into()); }
        put("table", if n > 30 { 68.0 } else { 34.0 }, if n > 30 { format!("{n} rows are quicker to look up in a table.") } else { "The exact figures.".into() }); put("line", -1.0, format!("The values of {by} have no order in time, so a line between them would mean nothing.")); return out;
    }
    if s.dated {
        if k <= 5 { put("line", 88.0, format!("{k} lines over the same time are easy to follow and compare.")); } else { put("line", 40.0, format!("{k} lines cross each other a lot; the smaller ones go together as Other.")); }
        if s.adds && !s.negative { put("stacked_bar", if k <= 6 { 80.0 } else { 55.0 }, format!("Shows the total of each period and what it is made of, by {then}.")); put("share_bar", 56.0, format!("Shows how the share of each {then} moves, whatever the total does.")); } else { put("stacked_bar", -1.0, if s.negative { "Figures below zero don't stack.".into() } else { format!("{m} can't be added up, so a stack would show a height that means nothing.") }); }
        put("multiples", if k > 5 { 84.0 } else { 60.0 }, format!("One small chart per {then}, on the same scale, so none covers another.")); put("heatmap", if k > 6 { 66.0 } else { 38.0 }, format!("A grid of {} by {then} shows busy and quiet spots at once.", lower(&s.bucket)));
    } else {
        if s.adds && !s.negative { put("stacked_bar", if k <= 6 { 82.0 } else { 58.0 }, format!("Compares each {by} and shows what it is made of, by {then}.")); put("share_bar", 64.0, format!("Compares the mix by {then}, also where one {by} is far larger than another.")); } else { put("stacked_bar", -1.0, if s.negative { "Figures below zero don't stack.".into() } else { format!("{m} can't be added up, so a stack would show a height that means nothing.") }); }
        if k <= 4 && n <= 8 { put("grouped_bar", 78.0, format!("{k} bars next to each other per {by} compare the parts directly.")); } else { put("grouped_bar", 12.0, format!("{} bars next to each other get thin.", n * k)); }
        put("heatmap", if n * k > 24 { 86.0 } else { 50.0 }, format!("{n} by {k} is a grid, and the darkest squares stand out at once.")); if s.adds && !s.negative { put("treemap", 40.0, format!("Every {by} as an area, divided by {then}.")); if n <= 10 && k <= 10 { put("sankey", 36.0, format!("Shows what runs from {by} to {then}.")); } }
    }
    put("pivot", 46.0, "Rows by columns with totals, for exact figures.".into()); put("pie", -1.0, "A pie shows one grouping, and this has two.".into()); out
}
/// The same for several figures of one question.
fn beside(s: &Shape, many: usize, same: bool) -> Vec<(&'static str, f64, String)> {
    let mut out = vec![]; let mut put = |k, v: f64, w: &str| out.push((k, v, w.to_string())); put("table", if s.groups == 0 || s.groups > 1 { 90.0 } else { 64.0 }, "All figures of a row next to each other, exactly."); if s.groups != 1 { put("grouped_bar", -1.0, if s.groups == 0 { "Nothing is grouped, so there is nothing to compare." } else { "Several figures and more than one grouping only fit in a table." }); return out; }
    if s.dated && s.span >= 3 { put("line", if same { 92.0 } else { 78.0 }, if same { "One line per figure over the same time." } else { "One strip per figure over the same time, because their units differ." }); }
    if many == 2 { put("combo", if s.dated { 88.0 } else { 74.0 }, "Bars for the first figure and the second above the same groups."); } else { put("combo", -1.0, "Bars with a line take two figures."); }
    put("grouped_bar", if s.first <= 12 { 82.0 } else { 40.0 }, "The figures side by side for every group.");
    if (2..=3).contains(&many) && !s.dated && s.first >= 5 { put("scatter", 60.0, "One dot per group shows whether the figures go together."); }
    if (3..=10).contains(&s.first) && same { put("radar", 30.0, "Compares the shape of the figures."); }
    put("pie", -1.0, "A circle shows one figure."); out
}
fn settings(q: &Value, look: Value) -> Value { let mut s = json!({"query": q}); if look.as_object().is_some_and(|m| !m.is_empty()) { s["look"] = look; } s }
/// Charts for one question, and what fits it badly.
async fn for_question(tx: &mut Tx, q: &Value, within: &Value, fields: &[(String, Field)], source_label: &str) -> Result<(Shape, Vec<Offer>, Vec<Value>)> {
    let mut asked = q.clone(); asked["filter"] = both(&q["filter"], within); let data = saved::table(tx, &json!({"query": asked}), vec![], None, &reports::Only::default()).await?; let s = shape(tx, &asked, &data, fields).await?;
    let title = match s.groups { 0 => format!("{} of {}", s.measure, lower(source_label)), 1 if s.dated => format!("{} by {}", s.measure, s.bucket), 1 => format!("{} by {}", s.measure, lower(&s.by)), _ if s.dated => format!("{} by {} and {}", s.measure, s.bucket, lower(&s.then)), _ => format!("{} by {} and {}", s.measure, lower(&s.by), lower(&s.then)) };
    if s.records == 0 { return Ok((s, vec![], vec![])); }
    let (mut offers, mut poor) = (vec![], vec![]); let figures: Vec<&Value> = data["columns"].as_array().into_iter().flatten().filter(|c| c["agg"].is_string()).collect();
    if data["plain"] == true { let title = format!("{source_label}, record by record"); return Ok((s, vec![Offer { kind: "table", title, settings: settings(q, json!({})), why: "Nothing is grouped, so every record is a row of its own.".into(), score: 80.0 }], vec![])); }
    if figures.len() > 1 { let name = figures.iter().map(|c| c["label"].as_str().unwrap_or("Figure").to_string()).collect::<Vec<_>>(); let title = format!("{}{}", dashboards::together(&name), if s.groups > 0 { format!(" by {}", if s.dated { s.bucket.clone() } else { lower(&s.by) }) } else { String::new() }); let same = figures.iter().all(|c| c["format"] == figures[0]["format"]);
        for (kind, score, why) in beside(&s, figures.len(), same) { if score < 0.0 { poor.push(json!({"type": kind, "label": dashboards::kind(kind).map(|k| k.label), "why": why})); } else { offers.push(Offer { kind, title: title.clone(), settings: settings(q, json!({})), why, score }); } }
        offers.sort_by(|a: &Offer, b: &Offer| b.score.total_cmp(&a.score)); return Ok((s, offers, poor)); }
    for (kind, score, why) in judge(&s) { if score < 0.0 { poor.push(json!({"type": kind, "label": dashboards::kind(kind).map(|k| k.label), "why": why})); continue; }
        let (kind, look) = match kind { "bar_top" => ("hbar", json!({"top": 5})), "treemap" | "table" | "pivot" => (kind, json!({})), "hbar" if s.first > 20 => (kind, json!({"top": 15})), k => (k, json!({})) }; let mut set = settings(q, look); if kind == "number" && s.groups > 0 { set["query"]["group_by"] = json!([]); } offers.push(Offer { kind, title: title.clone(), settings: set, why, score }); }
    // The same question from another side: over time, and how the single values are spread.
    let field = q["measure"]["field"].as_str(); let date = dashboards::date_of(fields).map(String::from);
    if let (false, 1, Some(d)) = (s.dated, s.groups, &date) && s.first > 1 && q["group_by"][0]["field"] != d.as_str() { let mut t = q.clone(); t["group_by"] = json!([{"field": d, "bucket": "month"}, q["group_by"][0]]); if let Some(m) = t.as_object_mut() { m.remove("limit"); m.remove("sort"); } offers.push(Offer { kind: if s.first > 5 { "multiples" } else { "line" }, title: format!("{} by month and {}", s.measure, lower(&s.by)), settings: settings(&t, json!({})), why: format!("Adds time: how each {} developed, not only where it stands.", lower(&s.by)), score: 55.0 }); }
    if let Some(f) = field.filter(|f| s.records >= 12 && fields.iter().any(|x| x.0 == *f && kind_of(&x.1) == "number")) {
        let mut t = q.clone(); t["measure"] = json!({"agg": "median", "field": f}); let name = fields.iter().find(|x| x.0 == f).map_or(humanise(f), |x| if x.1.format == Some("minutes") { "Time".into() } else { x.1.name.clone() }); let grouped = t["group_by"].clone(); t["group_by"] = json!([]); offers.push(Offer { kind: "histogram", title: format!("Spread of {}", lower(&name)), settings: settings(&t, json!({})), why: format!("{} single values lie behind this. Totals and averages hide whether they are alike.", s.records), score: 54.0 });
        if s.groups == 1 && (2..=15).contains(&s.first) && s.records >= s.first as i64 * 5 { t["group_by"] = grouped; offers.push(Offer { kind: "box", title: format!("{name} per {}", if s.dated { s.bucket.clone() } else { lower(&s.by) }), settings: settings(&t, json!({})), why: "Compares the usual range of each group, not only its total.".into(), score: 50.0 }); }
        let other = fields.iter().find(|x| x.0 != f && kind_of(&x.1) == "number" && matches!(x.1.format, Some("money" | "minutes" | "hours"))); if let (1, false, Some(o)) = (s.groups, s.dated, other) && s.first >= 5 { let mut set = settings(q, json!({})); set["second"] = json!({"measure": {"agg": if rate(&o.0, Some(&o.1)) { "avg" } else { "sum" }, "field": o.0}, "label": o.1.name}); offers.push(Offer { kind: "scatter", title: format!("{} and {}", s.measure, lower(&o.1.name)), settings: set, why: format!("Sets it against {} for {} groups, to see whether the two go together.", lower(&o.1.name), s.first), score: 45.0 }); }
    }
    if s.dated && s.adds && s.groups == 1 && s.span >= 3 { let mut t = q.clone(); let cat = categories(tx, q["source"].as_str().unwrap_or_default(), within, fields, 1).await?; if let Some(c) = cat.first() { t["group_by"] = json!([q["group_by"][0], {"field": c.0}]); offers.push(Offer { kind: "stacked_bar", title: format!("{} by {} and {}", s.measure, s.bucket, lower(&c.1)), settings: settings(&t, json!({})), why: format!("Divides every {} by {}, which has {} values.", s.bucket, lower(&c.1), c.2), score: 56.0 }); } }
    offers.sort_by(|a, b| b.score.total_cmp(&a.score)); Ok((s, offers, poor))
}
/// The groupings that tell most: few enough values to compare, and more than one. (field, name, how many values.)
async fn categories(tx: &mut Tx, source: &str, within: &Value, fields: &[(String, Field)], most: usize) -> Result<Vec<(String, String, i64)>> {
    let rank = |f: &Field| match kind_of(f) { "option" => 3, "record" if f.name != "Id" && !matches!(f.label, super::fields::Label::None) => 2, "person" => 2, _ => 0 }; let mut list: Vec<&(String, Field)> = fields.iter().filter(|f| rank(&f.1) > 0 && !matches!(f.0.as_str(), "created_by" | "id" | "workspace_id" | "visibility" | "currency")).collect(); list.sort_by_key(|f| -rank(&f.1)); let mut out = vec![];
    for f in list.into_iter().take(9) { let v = saved::table(tx, &json!({"query": {"source": source, "measure": {"agg": "count_distinct", "field": f.0}, "filter": within}}), vec![], None, &reports::Only::default()).await; let Ok(v) = v else { continue }; let n = num(&v["rows"][0]["value"]) as i64; if n >= 2 { out.push((f.0.clone(), f.1.name.clone(), n)); } }
    out.sort_by_key(|x| if (3..=12).contains(&x.2) { 0 } else if x.2 <= 40 { 1 } else { 2 }); out.truncate(most); Ok(out)
}
async fn suggest_h(ctx: Ctx, Json(b): Json<Ask>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; Ok(Json(suggest(&mut tx, b).await?)) }
pub async fn suggest(tx: &mut Tx, b: Ask) -> Result<Value> {
    let mut s = Map::new(); s.insert("query".into(), if b.query.is_object() { b.query.clone() } else { json!({}) }); dashboards::spell_out(&mut s); let mut q = s["query"].take(); if q["source"].as_str().is_none() { q["source"] = json!(b.source.clone().ok_or_else(|| Error::Field { field: "source".into(), message: "Say where the data is: a `query` or a `source`".into() })?); }
    let source = q["source"].as_str().unwrap_or_default().to_string(); let src = Source::whole_with(tx, &source, &dashboards::names_in(&q), &super::formulas::within(&q)).await?; let fields = fields_of(tx, &src).await?; let label = match source.as_str() { "tasks" => "Tasks".to_string(), k => keystead_core::registry::get(k).map_or("Items".into(), |r| r.label.to_string()) };
    // The filters of the page reach the question the way they reach a chart on it.
    let within = if b.filters.is_object() { let a = dashboards::preview(tx, Preview { kind: "number".into(), settings: json!({"query": {"source": source, "measure": {"agg": "count"}}}), filters: b.filters.clone(), controls: b.controls.clone(), ..Default::default() }).await?; a["ask"]["query"]["filter"].clone() } else { json!({}) };
    let most = b.limit.clamp(1, 20); let mut offers: Vec<Offer> = vec![]; let mut poor = vec![]; let mut says = Value::Null;
    if b.query["group_by"].is_null() && b.query["measure"].is_null() {
        // Only a source: ask what an analyst would ask first, and offer the best chart of each question.
        let numbers: Vec<&(String, Field)> = { let mut l: Vec<_> = fields.iter().filter(|f| kind_of(&f.1) == "number" && !matches!(f.0.as_str(), "position" | "version" | "number" | "probability") ).collect(); l.sort_by_key(|f| if rate(&f.0, Some(&f.1)) { 3 } else { match f.1.format { Some("money") => 0, Some("minutes" | "hours") => 1, _ => 2 } }); l }; let main = numbers.first().map_or(json!({"agg": "count"}), |f| json!({"agg": if rate(&f.0, Some(&f.1)) { "avg" } else { "sum" }, "field": f.0}));
        let date = dashboards::date_of(&fields).map(String::from); let cats = categories(tx, &source, &within, &fields, 3).await?; let ask = |m: &Value, g: Value| json!({"source": source, "measure": m, "group_by": g, "filter": b.query["filter"]}); let mut list = vec![];
        if let Some(d) = &date { list.push(ask(&main, json!([{"field": d, "bucket": "month"}]))); } for c in &cats { list.push(ask(&main, json!([{"field": c.0}]))); } if let (Some(d), Some(c)) = (&date, cats.first()) { list.push(ask(&main, json!([{"field": d, "bucket": "month"}, {"field": c.0}]))); }
        if let [a, c, ..] = &cats[..] { list.push(ask(&main, json!([{"field": a.0}, {"field": c.0}]))); }
        if main["agg"] != "count" { list.push(ask(&json!({"agg": "count"}), cats.first().map_or(json!([]), |c| json!([{"field": c.0}])))); }
        if list.is_empty() { list.push(ask(&main, json!([]))); }
        for (i, q) in list.iter().enumerate() { let (s, mut o, _) = for_question(tx, q, &within, &fields, &label).await?; if i == 0 { says = facts(&s); if let Some(x) = o.iter().position(|x| x.kind == "histogram") { let mut h = o.remove(x); h.score = 60.0; offers.push(h); } }
        if s.first < 2 && s.groups > 0 { continue; }
        if !o.is_empty() { let mut best = o.remove(0); best.score -= i as f64 * 2.0; offers.push(best); } }
        offers.sort_by(|a, b| b.score.total_cmp(&a.score));
    } else { let (s, o, p) = for_question(tx, &q, &within, &fields, &label).await?; says = facts(&s); offers = o; poor = p; }
    let mut seen: Vec<String> = vec![]; offers.retain(|o| { let k = format!("{}{}", o.kind, o.settings); let new = !seen.contains(&k); seen.push(k); new }); offers.truncate(most);
    Ok(json!({"data": says, "charts": offers.iter().map(|o| { let k = dashboards::kind(o.kind).unwrap(); json!({"type": o.kind, "label": k.label, "title": o.title, "why": o.why, "score": o.score.round() as i64, "settings": o.settings, "w": k.w, "h": k.h}) }).collect::<Vec<_>>(), "poor": poor, "none": offers.is_empty().then_some("There is nothing to draw yet: no record fits this question.")}))
}
fn facts(s: &Shape) -> Value { json!({"records": s.records, "groups": s.first, "series": s.second, "periods": s.span, "empty_periods": s.span - s.held.min(s.span), "below_zero": s.negative, "adds_up": s.adds, "largest_share": tidy(s.largest * 100.0)}) }

#[cfg(test)]
mod tests {
    use super::*;
    fn best(s: Shape) -> (String, Vec<(&'static str, f64, String)>) { let mut l = judge(&s); l.sort_by(|a, b| b.1.total_cmp(&a.1)); (l[0].0.into(), l) }
    #[test] fn the_first_offer_is_the_one_an_analyst_would_draw() {
        let base = || Shape { groups: 1, adds: true, measure: "Total value".into(), by: "Client".into(), then: "Status".into(), records: 100, first: 5, largest: 0.4, ..Default::default() };
        assert_eq!(best(Shape { dated: true, bucket: "month".into(), first: 12, span: 12, held: 12, ..base() }).0, "line"); assert_eq!(best(Shape { dated: true, bucket: "month".into(), first: 5, span: 12, held: 5, ..base() }).0, "bar"); assert_eq!(best(base()).0, "bar"); assert_eq!(best(Shape { first: 18, ..base() }).0, "hbar"); assert_eq!(best(Shape { steps: true, ..base() }).0, "funnel"); assert_eq!(best(Shape { negative: true, long_names: true, ..base() }).0, "waterfall"); assert_eq!(best(Shape { groups: 2, first: 9, second: 9, ..base() }).0, "heatmap"); assert_eq!(best(Shape { groups: 2, first: 4, second: 3, ..base() }).0, "stacked_bar"); assert_eq!(best(Shape { first: 1, ..base() }).0, "number");
        let (_, l) = best(Shape { adds: false, ..base() }); assert!(l.iter().any(|x| x.0 == "donut" && x.1 < 0.0 && x.2.contains("can't be added up"))); let (_, l) = best(Shape { first: 9, ..base() }); assert!(l.iter().any(|x| x.0 == "donut" && x.1 < 0.0));
    }
}
