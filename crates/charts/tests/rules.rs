//! The rules both sides follow. The web app answers the same cases in `apps/web/src/lib/rules.test.ts`.
use keystead_charts::{arrange, figures::*, look::*, svg};
use serde_json::{Value, json};

fn near(a: &Value, b: &Value) -> bool {
    match (a, b) { (Value::Number(x), Value::Number(y)) => { let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap()); (x - y).abs() <= 1e-6 * x.abs().max(1.0) } (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(x, y)| near(x, y)), (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| near(v, w))), _ => a == b }
}
#[test]
fn answers_every_case_the_way_the_web_app_does() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("rules.json")).unwrap(); assert!(cases.len() > 60); let mut wrong = vec![];
    for c in &cases {
        let i = &c["in"]; let s = |n: usize| i[n].as_str(); let f = |n: usize| i[n].as_f64().unwrap(); let b = |n: usize| i[n] == true; let list = |v: &Value| v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect::<Vec<_>>();
        let got = match c["rule"].as_str().unwrap() {
            "palette" => json!(palette(&i[0], b(1))), "seats" => json!(seats(&i[0], b(1))), "contrast" => json!(contrast(s(0).unwrap(), s(1).unwrap())), "ink_on" => json!(ink_on(s(0).unwrap())), "visible" => json!(visible(s(0).unwrap(), b(1))), "mix" => json!(mix(s(0).unwrap(), b(1), f(2))),
            "written" => json!(written(&i[0], s(1), s(2).unwrap(), &i[3], b(4)).replace('\u{a0}', " ")), "ticks" => json!(ticks(f(0), f(1), f(2) as usize, s(3), b(4))), "around" => json!(around(f(0), f(1), f(2) as usize, s(3), b(4))),
            "places" => json!(places(&i[0].as_array().unwrap().iter().map(key_of).collect::<Vec<_>>(), &i[1], f(2) as usize)), "lines" => lines_of(&i[0], &list(&i[1])).into_iter().map(|l| { let mut v = json!({"value": l.value, "label": l.label}); if let Some(c) = l.color { v["color"] = json!(c); } v }).collect(),
            "squares" => svg::squares(&list(&i[0]), f(1), f(2)).into_iter().map(|a| json!({"x": a.x, "y": a.y, "w": a.w, "h": a.h})).collect(), "halves" => json!(svg::halves(s(0).unwrap(), f(1))), "bucket" => json!(bucket_label(s(0).unwrap(), s(1).unwrap())),
            "paint" => { let m = &i[4]; json!(Painter::new(i[0].clone(), i[1].clone(), b(2), b(3)).paint(&Mark { raw: key_of(&m["raw"]), value: m["value"].as_f64(), own: m["own"].as_str(), place: m["place"].as_u64().map(|p| p as usize), series: m["series"] == true })) }
            "chart" => { let g: Vec<String> = i[1].as_array().unwrap().iter().map(key_of).collect(); let label = |g: &str, r: &Value| match (&r[format!("{g}_label")], &r[g]) { (Value::String(l), _) => l.clone(), (_, Value::Null) => "None".into(), (_, v) => key_of(v) }; let (rows, series) = to_chart(&i[0], &g, &label, f(2) as usize);
                json!({"rows": rows.iter().map(|r| { let mut v = json!({"label": r.label, "raw": r.raw, "vals": r.vals}); if let Some(o) = r.other { v["other"] = json!(o); } v }).collect::<Vec<_>>(), "series": series.iter().map(|s| { let mut v = json!({"key": s.key, "label": s.label}); if let Some(c) = &s.color { v["color"] = json!(c); } v }).collect::<Vec<_>>()}) }
            "arrange" => { let cols: Vec<(&str, bool)> = i[0].as_array().unwrap().iter().map(|c| (c["key"].as_str().unwrap(), c["numeric"] == true)).collect(); let rows = i[1].as_array().unwrap(); arrange::arrange(&cols, rows.len(), &|k, n| rows[n][k].clone(), &|k, n| match &rows[n][k] { Value::Null => String::new(), Value::String(s) => s.clone(), v => v.to_string() }, &i[2]).into_iter().map(|p| json!([p.title, p.rows])).collect() }
            "thin" => json!(thin(i[0].as_array().unwrap()[0].as_array().unwrap().len(), &i[0].as_array().unwrap().iter().map(|l| l.as_array().unwrap().iter().map(Value::as_f64).collect()).collect::<Vec<_>>(), f(1) as usize)), "by_name" => json!(arrange::by_name(s(0).unwrap(), s(1).unwrap()) as i8), "fill" => json!(fill_time(i[0].as_array().unwrap().iter().map(|k| Row { raw: k.clone(), ..Default::default() }).collect(), s(1).unwrap(), &[]).into_iter().map(|r| r.raw).collect::<Vec<_>>()), r => panic!("no rule {r}"),
        };
        if !near(&got, &c["out"]) { wrong.push(format!("{} {} gave {got}, not {}", c["rule"], c["in"], c["out"])); }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
