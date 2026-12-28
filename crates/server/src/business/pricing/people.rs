//! Everybody with what they cost and are sold for on a day, what is missing, and one person over time.
use super::{reasons::{margin, told}, *};
use crate::{business::{rates, reports::csv_response}, crud};
use axum::{extract::{Path, Query}, response::{IntoResponse, Response}};
use chrono::NaiveDate;

#[derive(Deserialize)] pub struct Q { on: Option<NaiveDate>, format: Option<String> }
type Line = (Uuid, String, Value, Value, Decimal, Decimal, Decimal, Option<Decimal>, Option<Value>, Value, Option<Value>, Option<String>);
/// Members, and people from outside who have a price or work as freelancers.
const FROM: &str = "memberships m join users u on u.id = m.user_id left join people_profiles p on p.user_id = u.id and p.deleted_at is null";
const WHERE: &str = "m.org_id = cur_org() and m.active and (m.role <> 'guest' or p.employment = 'freelancer' or exists (select 1 from person_rates x where x.user_id = u.id and x.deleted_at is null))";
pub(super) async fn all(tx: &mut Tx, on: NaiveDate, only: Option<Uuid>) -> Result<Vec<Value>> {
    let rows: Vec<Line> = sqlx::query_as(&format!("select u.id, u.name, jsonb_build_object('color', u.color, 'avatar_url', u.avatar_url, 'department', p.department, 'employment', coalesce(p.employment, 'employee'), 'start_date', p.start_date, 'has_profile', p.id is not null), rate_reasons(u.id, null, null, null, null, $1), z.bill, z.cost,
            coalesce((select sum(h::numeric) from (select s.hours from work_schedules s where s.user_id = u.id and s.starts_on <= $1 and s.deleted_at is null order by s.starts_on desc limit 1) s, jsonb_array_elements_text(s.hours) h), p.weekly_hours, 40), t.pct,
            (select jsonb_build_object('id', x.id, 'starts_on', x.starts_on, 'cost_rate', x.cost_rate, 'bill_rate', x.bill_rate, 'level', (select name from job_levels where id = x.job_level_id)) from person_rates x where x.user_id = u.id and x.deleted_at is null and x.starts_on > $1 order by x.starts_on limit 1),
            coalesce((select jsonb_agg(jsonb_build_object('id', j.id, 'name', j.name, 'member_id', n.id, 'price', round(w.bill, 2), 'cost', w.cost, 'starts_on', n.starts_on, 'ends_on', n.ends_on, 'role', (select name from job_roles where id = n.job_role_id), 'level', (select name from job_levels where id = n.job_level_id)) order by j.name, n.id)
                from project_members n join projects j on j.id = n.project_id and j.deleted_at is null and j.status not in ('completed','cancelled') cross join lateral work_rates(u.id, null, j.id, j.company_id, null, $1) w
                where n.user_id = u.id and n.deleted_at is null and $1 between coalesce(n.starts_on, '-infinity') and coalesce(n.ends_on, 'infinity') and (round(w.bill, 2) <> round(z.bill, 2) or w.cost <> z.cost)), '[]'),
            (select to_jsonb(r) - 'org_id' from job_roles r where r.id = role_on(u.id, $1)), m.role
        from {FROM} cross join lateral work_rates(u.id, null, null, null, null, $1) z cross join lateral target_on(u.id, $1) t where {WHERE} and ($2::uuid is null or u.id = $2) order by u.name, u.id")).bind(on).bind(only).fetch_all(&mut *tx.c).await?;
    Ok(rows.into_iter().map(|(user, name, about, why, price, cost, hours, target, next, projects, role, org_role)| {
        let t = told(&why, &name); let q = &why["person"]; let mut gaps = vec![]; if cost.is_zero() { gaps.push("no_cost"); }
        if price.is_zero() { gaps.push("no_price"); }
        if !cost.is_zero() && !price.is_zero() && price < cost { gaps.push("below_cost"); }
        let level = &why["level"]; let role = role.unwrap_or(Value::Null); let brief = |x: &Value| if x.is_null() { Value::Null } else { json!({"id": x["id"], "name": x["name"]}) };
        let own = |k: &str| dec(&q[k]).filter(|d| !d.is_zero()).map(num); let next = next.map(|mut n| { for k in ["cost_rate", "bill_rate"] { n[k] = num(dec(&n[k]).unwrap_or_default()); } n });
        json!({"user_id": user, "name": name, "color": about["color"], "avatar_url": about["avatar_url"], "department": about["department"], "employment": about["employment"], "outside": org_role.as_deref() == Some("guest"), "level": brief(level), "role": brief(&role), "weekly_hours": num(hours), "billable_target": target.map(num),
            "cost": num(cost), "cost_source": t.cost_source, "own_cost": own("cost_rate"), "price": num(money::round2(price)), "price_source": t.source, "own_price": own("bill_rate"), "margin_pct": margin(price, cost), "since": q["starts_on"], "rate_id": q["id"], "next": next, "projects": projects, "gaps": gaps})
    }).collect())
}
pub async fn list_h(ctx: Ctx, Query(q): Query<Q>) -> Result<Response> {
    let mut tx = ctx.tx().await?; let own = !tx.who.money(); if own && (tx.who.agent.is_some() || !settings(&mut tx).await?.own_price) { may_see(&tx)?; }
    let o = org(&mut tx).await?; let on = q.on.unwrap_or(o.today); let only = if own { Some(tx.who.uid()?) } else { None }; let mut people = all(&mut tx, on, only).await?;
    if own { let p: Vec<Value> = people.iter().map(|p| json!({"user_id": p["user_id"], "name": p["name"], "level": p["level"], "role": p["role"], "price": p["price"]})).collect(); return Ok(Json(json!({"on": on, "currency": o.base, "people": p, "own": true})).into_response()); }
    match q.format.as_deref() {
        None | Some("json") => {}
        Some("csv") => { ctx.may("exports")?;
            for p in &mut people { for (k, from) in [("level_name", "level"), ("role_name", "role")] { p[k] = p[from]["name"].clone(); } p["other"] = p["projects"].as_array().into_iter().flatten().map(|x| format!("{}: {}", x["name"].as_str().unwrap_or_default(), x["price"])).collect::<Vec<_>>().join("; ").into(); p["missing"] = p["gaps"].as_array().into_iter().flatten().filter_map(|g| g.as_str().map(gap)).collect::<Vec<_>>().join("; ").into(); }
            let cols = [("name", "Person"), ("level_name", "Level"), ("role_name", "Role"), ("employment", "Employment"), ("weekly_hours", "Hours a week"), ("cost", "Cost per hour"), ("price", "Price per hour"), ("margin_pct", "Margin %"), ("billable_target", "Billable target %"), ("since", "Since"), ("other", "Different on projects"), ("missing", "Missing")];
            return Ok(csv_response("people-and-prices", &json!({"columns": cols.map(|(k, l)| json!({"key": k, "label": l, "type": "text"})), "rows": people, "totals": {}}))); }
        _ => return field("format", "Use json or csv"),
    }
    let n = |k: &str| people.iter().filter(|p| p["gaps"].as_array().is_some_and(|g| g.iter().any(|x| x == k))).count();
    // Weighted by the hours each works, among those where both sides are known.
    let (mut cost, mut price) = (Decimal::ZERO, Decimal::ZERO); for p in people.iter().filter(|p| !p["margin_pct"].is_null()) { let h = dec(&p["weekly_hours"]).unwrap_or_default(); cost += h * dec(&p["cost"]).unwrap_or_default(); price += h * dec(&p["price"]).unwrap_or_default(); }
    Ok(Json(json!({"on": on, "currency": o.base, "summary": {"people": people.len(), "margin_pct": margin(price, cost), "no_cost": n("no_cost"), "no_price": n("no_price"), "below_cost": n("below_cost"), "coming": people.iter().filter(|p| !p["next"].is_null()).count()}, "people": people})).into_response())
}
fn gap(k: &str) -> &'static str { match k { "no_cost" => "No cost, so the margin can't be worked out", "no_price" => "No price", _ => "Sold for less than it costs" } }

/// One person: what counts, everything set for them over time, and every project where something else was agreed.
pub async fn one_h(ctx: Ctx, Path(user): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; may_see(&tx)?; Ok(Json(one(&mut tx, user).await?)) }
async fn one(tx: &mut Tx, user: Uuid) -> Result<Value> {
    let who = name(tx, user).await?; let o = org(tx).await?; let now = all(tx, o.today, Some(user)).await?.pop();
    let mut over: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', x.id, 'starts_on', x.starts_on, 'until', lead(x.starts_on) over (order by x.starts_on nulls first) - 1, 'cost_rate', x.cost_rate, 'bill_rate', x.bill_rate, 'level', (select jsonb_build_object('id', l.id, 'name', l.name) from job_levels l where l.id = x.job_level_id), 'note', x.note, 'change_id', x.change_id, 'change', (select name from rate_changes c where c.id = x.change_id), 'created_at', x.created_at, 'by', (select name from users where id = x.created_by))
        from person_rates x where x.user_id = $1 and x.deleted_at is null order by x.starts_on desc nulls last").bind(user).fetch_all(&mut *tx.c).await?;
    for x in &mut over { for k in ["cost_rate", "bill_rate"] { x[k] = num(dec(&x[k]).unwrap_or_default()); } let from = date(&x["starts_on"]); let until = date(&x["until"]); x["state"] = json!(if from.is_some_and(|f| f > o.today) { "coming" } else if until.is_some_and(|u| u < o.today) { "past" } else { "now" }); }
    let salary: bool = super::cost::opens(&tx.who) && sqlx::query_scalar("select exists (select 1 from person_salaries where user_id = $1 and deleted_at is null)").bind(user).fetch_one(&mut *tx.c).await?;
    Ok(json!({"user_id": user, "name": who, "currency": o.base, "today": o.today, "now": now, "over_time": over, "salary_kept": salary}))
}
/// What somebody costs and is sold for from a day on. The same day again corrects it.
pub async fn set_h(ctx: Ctx, Path(user): Path<Uuid>, Json(mut b): Json<Body>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; may_set(&tx)?; name(&mut tx, user).await?; let r = crud::resource("person_rates")?; let today = org(&mut tx).await?.today;
    if let Some(k) = b.keys().find(|k| !["starts_on", "cost_rate", "bill_rate", "job_level_id", "note"].contains(&k.as_str())) { return field(k, format!("Unknown field `{k}`. Send starts_on, cost_rate, bill_rate, job_level_id or note")); }
    if !["cost_rate", "bill_rate", "job_level_id"].iter().any(|k| b.contains_key(*k)) { return field("cost_rate", "Say what changes: cost_rate, bill_rate or job_level_id"); }
    let on = match b.get("starts_on") { None => Some(today), Some(Value::Null) => None, Some(v) => match date(v) { Some(d) => Some(d), None => return field("starts_on", "Use a date like 2027-03-01") } };
    let there: Option<Uuid> = sqlx::query_scalar("select id from person_rates where user_id = $1 and starts_on is not distinct from $2 and deleted_at is null").bind(user).bind(on).fetch_optional(&mut *tx.c).await?;
    // Nobody had a price before the first one, so without a day it counts for all time.
    let first = there.is_none() && !b.contains_key("starts_on") && rates::person_on(&mut tx, user, today).await?.is_none(); let on = if first { None } else { on };
    b.insert("starts_on".into(), json!(on)); let no_level = b.get("job_level_id").is_some_and(Value::is_null);
    match there { Some(x) => { crud::update(&mut tx, r, x, Value::Object(b)).await?; }, None => { b.insert("user_id".into(), json!(user)); let v = crud::insert(&mut tx, r, Value::Object(b)).await?;
        // A level taken away is said by null, which an insert reads as "not said".
        if no_level && !v["job_level_id"].is_null() && let Some(x) = id(&v["id"]) { crud::update(&mut tx, r, x, json!({"job_level_id": null})).await?; } } }
    let v = one(&mut tx, user).await?; tx.commit().await?; Ok(Json(v))
}
