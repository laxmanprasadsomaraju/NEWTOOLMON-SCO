//! Why this price? Everything that had a say about an hour, nearest first, which one won, and what came off or on top.
//! The amounts that count are always those of `work_rates`; this only tells how they came about.
use super::*;
use crate::crud;
use axum::extract::Query;
use chrono::NaiveDate;

fn d(v: &Value) -> Decimal { dec(v).unwrap_or_default() }
fn said(v: Decimal) -> String { let v = money::round2(v); if v.is_integer() { v.normalize().to_string() } else { format!("{v:.2}") } }
fn day(v: &Value) -> Option<String> { date(v).map(|d| d.to_string()) }
/// One thing that had a say. `price` is per hour in the organisation's currency.
fn rule(source: &'static str, label: String, amount: Decimal, (kind, id): (&str, &Value), url: String, more: Value) -> Value {
    let mut v = json!({"source": source, "label": label, "amount": num(amount.round_dp(4)), "wins": false, "object": {"type": kind, "id": id}, "url": url});
    if let (Value::Object(v), Value::Object(m)) = (&mut v, more) { v.extend(m); } v
}
/// What `rate_reasons` found, in words. `who` is the person's name.
pub struct Told { pub price: Decimal, pub cost: Decimal, pub rules: Vec<Value>, pub cost_rules: Vec<Value>, pub steps: Vec<Value>, pub source: Option<String>, pub cost_source: Option<String> }
pub fn told(v: &Value, who: &str) -> Told {
    let id = |x: &Value| x["id"].as_str().unwrap_or_default().to_string(); let (m, q, p) = (&v["member"], &v["person"], &v["project"]); let named = |x: &Value| x["name"].as_str().unwrap_or("?").to_string();
    let period = |a: &Value, z: &Value| json!({"from": day(a), "until": day(z)}); let project = named(p); let mut rules = vec![]; let team = format!("/projects/{}?tab=people", id(p));
    if !v["agreed"].is_null() {
        let per = if m["bill_per"] == "day" { format!(", {} a day of {} hours", said(d(&m["bill_rate"])), d(&v["day_hours"]).normalize()) } else { String::new() }; let mut x = period(&m["starts_on"], &m["ends_on"]); x["currency"] = p["currency"].clone();
        rules.push(rule("project", format!("Agreed for {who} on {project}{per}"), d(&v["agreed"]), ("project_member", &m["id"]), team.clone(), x));
    }
    for k in v["cards"].as_array().into_iter().flatten() {
        let mut on = vec![]; if !k["user_id"].is_null() { on.push(who.to_string()); } if !k["job_role_id"].is_null() { on.push(named(&v["role"])); } if !k["job_level_id"].is_null() { on.push(named(&v["level"])); } if !k["work_type_id"].is_null() { on.push(named(&v["work_type"])); }
        let on = if on.is_empty() { "everybody".into() } else { on.join(", ") };
        rules.push(rule(if k["company_id"].is_null() { "card" } else { "client_card" }, format!("Rate card {} for {on}", k["card"].as_str().unwrap_or_default()), d(&k["rate"]), ("rate_card", &k["card_id"]), format!("/products?tab=rates&card={}", k["card_id"].as_str().unwrap_or_default()), json!({"rate_id": k["id"], "currency": k["currency"], "for_work_type": !k["work_type_id"].is_null()})));
    }
    let person = format!("/people-prices?person={}", q["user_id"].as_str().unwrap_or_default()); let since = |x: &Value| day(&x["starts_on"]).map(|s| format!(" from {s}")).unwrap_or_default();
    if d(&q["bill_rate"]) > Decimal::ZERO { rules.push(rule("person", format!("{who}: own price{}", since(q)), d(&q["bill_rate"]), ("person_rate", &q["id"]), person.clone(), period(&q["starts_on"], &Value::Null))); }
    if d(&v["role"]["bill_rate"]) > Decimal::ZERO { rules.push(rule("role", format!("Usual price of the role {}", named(&v["role"])), d(&v["role"]["bill_rate"]), ("job_role", &v["role"]["id"]), "/products?tab=roles".into(), json!({}))); }
    if d(&v["level"]["bill_rate"]) > Decimal::ZERO { rules.push(rule("level", format!("Usual price of the level {}", named(&v["level"])), d(&v["level"]["bill_rate"]), ("job_level", &v["level"]["id"]), "/people-prices?tab=levels".into(), json!({}))); }
    let mut steps = vec![]; let mut price = Decimal::ZERO; let source = rules.first().and_then(|r| r["source"].as_str()).map(str::to_string);
    if let Some(r) = rules.first_mut() {
        r["wins"] = true.into(); price = match r["source"].as_str() { Some("project") => d(&v["agreed"]), Some("card" | "client_card") => d(&v["cards"][0]["rate"]), _ => dec(&r["amount"]).unwrap_or_default() };
        steps.push(json!({"label": r["label"], "sum": said(price), "amount": num(money::round2(price))})); let (src, typed) = (r["source"].clone(), r["for_work_type"] == true);
        if src != "project" {
            let off = [(&m["discount_pct"], format!("off for {who} on {project}"), team.clone()), (&p["off"], format!("off for the project {project}"), format!("/projects/{}?tab=people", id(p))), (if src == "client_card" { &Value::Null } else { &v["company"]["off"] }, format!("off for the client {}", named(&v["company"])), format!("/companies/{}", id(&v["company"])))];
            if let Some((pct, why, url)) = off.into_iter().find(|o| !o.0.is_null()) && !d(pct).is_zero() { let was = price; price = price * (Decimal::ONE_HUNDRED - d(pct)) / Decimal::ONE_HUNDRED; steps.push(json!({"label": format!("{} % {why}", d(pct).normalize()), "sum": format!("{} − {} %", said(was), d(pct).normalize()), "amount": num(money::round2(price)), "url": url})); }
        }
        let on_top = d(&v["work_type"]["surcharge"]);
        if !on_top.is_zero() && !typed { let was = price; price = price * (Decimal::ONE_HUNDRED + on_top) / Decimal::ONE_HUNDRED; steps.push(json!({"label": format!("{} % on top for {}", on_top.normalize(), named(&v["work_type"])), "sum": format!("{} + {} %", said(was), on_top.normalize()), "amount": num(money::round2(price)), "url": "/products?tab=work"})); }
    }
    let mut cost_rules = vec![];
    if !m["cost_rate"].is_null() { cost_rules.push(rule("project", format!("Cost of {who} on {project}"), d(&m["cost_rate"]), ("project_member", &m["id"]), team, period(&m["starts_on"], &m["ends_on"]))); }
    if d(&q["cost_rate"]) > Decimal::ZERO { cost_rules.push(rule("person", format!("{who}: own cost{}", since(q)), d(&q["cost_rate"]), ("person_rate", &q["id"]), person, period(&q["starts_on"], &Value::Null))); }
    if d(&v["cost_role"]["cost_rate"]) > Decimal::ZERO { cost_rules.push(rule("role", format!("Usual cost of the role {}", named(&v["cost_role"])), d(&v["cost_role"]["cost_rate"]), ("job_role", &v["cost_role"]["id"]), "/products?tab=roles".into(), json!({}))); }
    if d(&v["cost_level"]["cost_rate"]) > Decimal::ZERO { cost_rules.push(rule("level", format!("Usual cost of the level {}", named(&v["cost_level"])), d(&v["cost_level"]["cost_rate"]), ("job_level", &v["cost_level"]["id"]), "/people-prices?tab=levels".into(), json!({}))); }
    let mut cost = Decimal::ZERO; let cost_source = cost_rules.first().and_then(|r| r["source"].as_str()).map(str::to_string); if let Some(r) = cost_rules.first_mut() { r["wins"] = true.into(); cost = dec(&r["amount"]).unwrap_or_default(); }
    Told { price: price.round_dp_with_strategy(8, rust_decimal::RoundingStrategy::MidpointAwayFromZero), cost: money::round2(cost), rules, cost_rules, steps, source, cost_source }
}
pub fn margin(price: Decimal, cost: Decimal) -> Value { if price.is_zero() || cost.is_zero() { Value::Null } else { num(((price - cost) / price * Decimal::ONE_HUNDRED).round_dp(1)) } }

#[derive(Deserialize, Default)] pub struct Q { user_id: Option<Uuid>, job_role_id: Option<Uuid>, job_level_id: Option<Uuid>, project_id: Option<Uuid>, company_id: Option<Uuid>, work_type_id: Option<Uuid>, on: Option<NaiveDate>, time_entry_id: Option<Uuid> }
/// A price as it applies, or with `time_entry_id` what an entry was kept with beside what would apply now.
pub async fn explain_h(ctx: Ctx, Query(mut q): Query<Q>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; let mut entry = Value::Null;
    if let Some(e) = q.time_entry_id { entry = crud::fetch(&mut tx, crud::resource("time_entries")?, e).await?; q = Q { user_id: id(&entry["user_id"]), project_id: id(&entry["project_id"]), company_id: id(&entry["company_id"]), work_type_id: id(&entry["work_type_id"]), on: date(&entry["date"]), time_entry_id: q.time_entry_id, ..Default::default() }; }
    let mine = q.user_id.is_some() && q.user_id == tx.who.user; let money_too = tx.who.money();
    if !money_too && !(mine && tx.who.agent.is_none() && settings(&mut tx).await?.own_price) { may_see(&tx)?; }
    if q.user_id.is_none() && q.job_role_id.is_none() && q.job_level_id.is_none() { return field("user_id", "Choose a person, a role or a level"); }
    let who = match q.user_id { Some(u) => name(&mut tx, u).await?, None => "Anybody".into() };
    for (r, i) in [("projects", q.project_id.filter(|_| entry.is_null())), ("companies", q.company_id.filter(|_| entry.is_null())), ("work_types", q.work_type_id.filter(|_| entry.is_null())), ("job_roles", q.job_role_id), ("job_levels", q.job_level_id)] {
        if let Some(i) = i && !crud::check_ref(&mut tx, r, i).await? { return Err(crate::error::not_found(crud::resource(r)?.singular)); }
    }
    if let (Some(p), true) = (q.project_id, entry.is_null()) { q.company_id = sqlx::query_scalar("select company_id from projects where id = $1").bind(p).fetch_one(&mut *tx.c).await?; }
    let o = org(&mut tx).await?; let on = q.on.unwrap_or(o.today);
    let (v, price, cost): (Value, Decimal, Decimal) = sqlx::query_as("select rate_reasons($1,$2,$3,$4,$5,$6,$7), z.bill, z.cost from work_rates($1,$2,$3,$4,$5,$6,$7) z").bind(q.user_id).bind(q.job_role_id).bind(q.project_id).bind(q.company_id).bind(q.work_type_id).bind(on).bind(q.job_level_id).fetch_one(&mut *tx.c).await?;
    let t = told(&v, &who); let brief = |x: &Value| if x.is_null() { Value::Null } else { json!({"id": x["id"], "name": x["name"]}) };
    let mut out = json!({"on": on, "currency": o.base, "person": q.user_id.map(|u| json!({"id": u, "name": who})), "role": brief(&v["role"]), "level": brief(&v["level"]), "project": brief(&v["project"]), "company": brief(&v["company"]), "work_type": brief(&v["work_type"]),
        "price": num(money::round2(price)), "price_source": t.source, "rules": t.rules, "steps": t.steps,
        "summary": match t.steps.first() { None => "No price is set anywhere, so this hour is worth nothing.".into(), Some(s) => format!("{} {} an hour: {}{}", said(price), o.base, s["label"].as_str().unwrap_or_default(), t.steps[1..].iter().map(|s| format!(", {}", s["label"].as_str().unwrap_or_default())).collect::<String>()) }});
    // The amount in the project's own money, as the client reads it.
    if let (Some(c), Some(fx)) = (v["project"]["currency"].as_str().filter(|c| *c != o.base), dec(&v["project"]["fx"]).filter(|f| !f.is_zero())) { out["project_price"] = json!({"amount": num(money::round2(price / fx)), "currency": c}); }
    if money_too { out["cost"] = num(cost); out["cost_source"] = json!(t.cost_source); out["cost_rules"] = json!(t.cost_rules); out["margin_pct"] = margin(price, cost); if cost.is_zero() { out["gaps"] = json!(["no_cost"]); } }
    else { for r in out["rules"].as_array_mut().into_iter().flatten() { if let Some(r) = r.as_object_mut() { r.shift_remove("url"); } } out["rules"].as_array_mut().map(|r| r.retain(|x| x["wins"] == true)); }
    if !entry.is_null() && money_too { let kept = dec(&entry["bill_rate"]).unwrap_or_default(); let kept_cost = dec(&entry["cost_rate"]).unwrap_or_default(); out["kept"] = json!({"time_entry_id": entry["id"], "price": num(money::round2(kept)), "cost": num(kept_cost), "status": entry["status"], "same": money::round2(kept) == money::round2(price) && kept_cost == cost}); }
    Ok(Json(out))
}
