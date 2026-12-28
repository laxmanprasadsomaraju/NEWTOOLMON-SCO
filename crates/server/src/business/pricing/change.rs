//! New prices for many people at once: worked out, shown with what it does to running projects, and only then set.
//! It can be taken back until the day it begins. What is already logged, billed or agreed for a project never moves.
use super::{people, reasons::margin, *};
use axum::extract::Path;
use chrono::{Days, NaiveDate};
use std::collections::BTreeMap;

/// A rate card: id, name, first and last day, currency and how many prices it holds.
type CardRow = (Uuid, String, Option<NaiveDate>, Option<NaiveDate>, Option<String>, i64);

/// One of the three.
#[derive(Debug, Clone, Default, Deserialize)] #[serde(deny_unknown_fields, default)] pub struct Move { pub pct: Option<Decimal>, pub add: Option<Decimal>, pub to: Option<Decimal> }
impl Move {
    fn check(&self, k: &str) -> Result<()> { if [self.pct, self.add, self.to].iter().flatten().count() != 1 { return field(k, "Say one of: pct (a percentage), add (an amount) or to (a new amount)"); } within(self.pct, k, -90, 500)?; within(self.add, k, -100_000, 100_000)?; within(self.to, k, 0, 1_000_000) }
    fn on(&self, d: Decimal, step: Decimal) -> Decimal { rounded(if let Some(p) = self.pct { d * (Decimal::ONE_HUNDRED + p) / Decimal::ONE_HUNDRED } else if let Some(a) = self.add { d + a } else { self.to.unwrap_or(d) }, step).max(Decimal::ZERO) }
    fn json(&self) -> Value { json!({"pct": self.pct.map(num), "add": self.add.map(num), "to": self.to.map(num)}) }
}
#[derive(Debug, Clone, Default, Deserialize)] #[serde(deny_unknown_fields, default)] pub struct Who { pub everybody: bool, pub user_ids: Vec<Uuid>, pub job_level_ids: Vec<Uuid>, pub job_role_ids: Vec<Uuid> }
#[derive(Debug, Clone, Deserialize)] #[serde(deny_unknown_fields)]
pub struct Ask { #[serde(default)] pub name: Option<String>, pub starts_on: NaiveDate, #[serde(default)] pub who: Who, #[serde(default)] pub price: Option<Move>, #[serde(default)] pub cost: Option<Move>, #[serde(default)] pub round: Option<Decimal>,
    /** Rate cards that get new prices too: a copy counts from the day on, the old one ends the day before. */ #[serde(default)] pub rate_card_ids: Vec<Uuid>, /** People without an amount of their own get one, worked out from their role's or level's. */ #[serde(default)] pub own_for_all: bool, #[serde(default)] pub key: Option<String> }
struct Plan { view: Value, key: String, rows: Vec<Value>, cards: Vec<(Uuid, Option<NaiveDate>)>, name: String, step: Decimal }

async fn plan(tx: &mut Tx, a: &Ask) -> Result<Plan> {
    let today = org(tx).await?.today; if a.starts_on < today { return field("starts_on", "Choose today or a later day. What people already logged doesn't change"); }
    if a.starts_on > today + Days::new(3660) { return field("starts_on", "Choose a day in the next ten years"); }
    if a.price.is_none() && a.cost.is_none() { return field("price", "Say what changes: price, cost or both"); }
    if let Some(m) = &a.price { m.check("price")?; }
    if let Some(m) = &a.cost { m.check("cost")?; } step(a.round)?; let step = a.round.unwrap_or(Decimal::new(1, 2));
    let w = &a.who; let some = !(w.user_ids.is_empty() && w.job_level_ids.is_empty() && w.job_role_ids.is_empty()); if w.everybody && some { return field("who", "Choose everybody, or some people, levels or roles"); }
    if !w.everybody && !some && a.rate_card_ids.is_empty() { return field("who", "Choose everybody, some people, levels, roles, or a rate card"); }
    let has = |l: &[Uuid], v: &Value| id(&v["id"]).is_some_and(|i| l.contains(&i)); let mut rows = vec![]; let mut left = vec![];
    for p in people::all(tx, a.starts_on, None).await? {
        let user = id(&p["user_id"]).unwrap_or_default(); if !(w.everybody || w.user_ids.contains(&user) || has(&w.job_level_ids, &p["level"]) || has(&w.job_role_ids, &p["role"])) { continue; }
        let mut line = json!({"user_id": user, "name": p["name"], "level": p["level"], "role": p["role"], "notes": []}); let mut moved = false; let mut notes = vec![]; let of = |v: &Value| dec(v).unwrap_or_default();
        for (m, own, source, shown, k, word) in [(&a.price, &p["own_price"], &p["price_source"], &p["price"], "price", "price"), (&a.cost, &p["own_cost"], &p["cost_source"], &p["cost"], "cost", "cost")] {
            let now = of(own); let Some(m) = m else { line[k] = json!({"from": num(now), "to": num(now)}); continue };
            // What a role or level gives is where somebody without an amount of their own starts from.
            let base = if !now.is_zero() || m.to.is_some() { now } else if a.own_for_all { of(shown) } else { Decimal::ZERO };
            if now.is_zero() && !a.own_for_all { notes.push(if source.is_null() { format!("no {word} yet") } else { format!("follows the {word} of the {}", from_words(source)) }); line[k] = json!({"from": Value::Null, "to": Value::Null}); continue; }
            if base.is_zero() && m.to.is_none() { notes.push(format!("no {word} yet")); line[k] = json!({"from": Value::Null, "to": Value::Null}); continue; }
            let to = m.on(base, step); if to != now { moved = true; } line[k] = json!({"from": num(base), "to": num(to)}); if k == "price" && matches!(source.as_str(), Some("card" | "client_card")) { notes.push("the default rate card is used before their own price".into()); }
        }
        if !p["next"].is_null() { notes.push(format!("already has a change from {}, which stays", p["next"]["starts_on"].as_str().and_then(|d| d.parse::<chrono::NaiveDate>().ok()).map(|d| d.format("%-d %b %Y").to_string()).unwrap_or_default())); } line["notes"] = json!(notes); if moved { rows.push(line); } else { left.push(line); }
    }
    let mut cards = vec![]; let mut shown = vec![];
    for c in &a.rate_card_ids {
        let Some(m) = &a.price else { return field("rate_card_ids", "Rate cards hold prices. Say how the price changes") }; if m.to.is_some() { return field("rate_card_ids", "Use a percentage or an amount on top for rate cards"); }
        let c: Option<CardRow> = sqlx::query_as("select id, name, valid_from, valid_to, currency, (select count(*) from rates where rate_card_id = k.id and deleted_at is null) from rate_cards k where id = $1 and deleted_at is null for no key update").bind(c).fetch_optional(&mut *tx.c).await?; let Some(c) = c else { return field("rate_card_ids", "One of the rate cards isn't there any more") };
        if c.2.is_some_and(|f| f >= a.starts_on) || c.3.is_some_and(|z| z < a.starts_on) { return field("rate_card_ids", format!("{} doesn't count on the day before {}", c.1, a.starts_on)); }
        if cards.iter().any(|x: &(Uuid, _)| x.0 == c.0) { continue; }
        cards.push((c.0, c.3)); let sample: Vec<(Decimal,)> = sqlx::query_as("select hourly from rates where rate_card_id = $1 and deleted_at is null order by created_at, id").bind(c.0).fetch_all(&mut *tx.c).await?; shown.push(json!({"id": c.0, "name": c.1, "currency": c.4, "prices": c.5, "changes": sample.iter().map(|s| json!({"from": num(s.0), "to": num(m.on(s.0, step))})).collect::<Vec<_>>()}));
    }
    let view = json!({"starts_on": a.starts_on, "people": rows, "left_alone": left, "rate_cards": shown}); let key = key(&view);
    let words = |m: &Move| if let Some(p) = m.pct { format!("{}{} %", if p.is_sign_negative() { "" } else { "+" }, p.normalize()) } else if let Some(x) = m.add { format!("{}{}", if x.is_sign_negative() { "" } else { "+" }, x.normalize()) } else { format!("to {}", m.to.unwrap_or_default().normalize()) };
    let name = a.name.as_deref().map(str::trim).filter(|n| !n.is_empty()).map(|n| n.chars().take(200).collect()).unwrap_or_else(|| [a.price.as_ref().map(|m| format!("Prices {}", words(m))), a.cost.as_ref().map(|m| format!("Costs {}", words(m)))].into_iter().flatten().collect::<Vec<_>>().join(", "));
    Ok(Plan { view, key, rows, cards, name, step })
}
fn from_words(s: &Value) -> &'static str { match s.as_str() { Some("card") => "default rate card", Some("role") => "role", Some("level") => "level", _ => "project" } }

/// Sets it, and remembers what stood there before.
async fn set(tx: &mut Tx, a: &Ask, p: &Plan) -> Result<Uuid> {
    let settings = json!({"price": a.price.as_ref().map(Move::json), "cost": a.cost.as_ref().map(Move::json), "round": num(p.step), "own_for_all": a.own_for_all, "everybody": a.who.everybody, "user_ids": a.who.user_ids, "job_level_ids": a.who.job_level_ids, "job_role_ids": a.who.job_role_ids, "rate_card_ids": a.rate_card_ids});
    let change: Uuid = sqlx::query_scalar("insert into rate_changes (name, kind, starts_on, settings) values ($1, 'raise', $2, $3) returning id").bind(&p.name).bind(a.starts_on).bind(settings).fetch_one(&mut *tx.c).await?; let mut done = vec![];
    for r in &p.rows {
        let user = id(&r["user_id"]).unwrap_or_default(); let to = |k: &str| dec(&r[k]["to"]);
        let there: Option<(Uuid, Decimal, Decimal, Option<Uuid>)> = sqlx::query_as("select id, cost_rate, bill_rate, change_id from person_rates where user_id = $1 and starts_on = $2 and deleted_at is null for update").bind(user).bind(a.starts_on).fetch_optional(&mut *tx.c).await?;
        let row: Uuid = match &there {
            Some(t) => sqlx::query_scalar("update person_rates set cost_rate = coalesce($2, cost_rate), bill_rate = coalesce($3, bill_rate), change_id = $4 where id = $1 returning id").bind(t.0).bind(to("cost")).bind(to("price")).bind(change).fetch_one(&mut *tx.c).await?,
            None => sqlx::query_scalar("insert into person_rates (user_id, starts_on, job_level_id, cost_rate, bill_rate, change_id) select $1, $2, x.job_level_id, coalesce($3, x.cost_rate, 0), coalesce($4, x.bill_rate, 0), $5 from (select 1) one left join lateral (select v.* from person_rates v where v.user_id = $1 and v.deleted_at is null and coalesce(v.starts_on, '-infinity') <= $2 order by v.starts_on desc nulls last limit 1) x on true returning id").bind(user).bind(a.starts_on).bind(to("cost")).bind(to("price")).bind(change).fetch_one(&mut *tx.c).await?,
        };
        done.push(json!({"id": row, "user_id": user, "name": r["name"], "price": r["price"], "cost": r["cost"], "was": there.map(|t| json!({"cost_rate": num(t.1), "bill_rate": num(t.2), "change_id": t.3}))}));
    }
    let mut cards = vec![];
    for (c, until) in &p.cards {
        let new: Uuid = sqlx::query_scalar("insert into rate_cards (name, currency, company_id, is_default, valid_from, valid_to, custom, change_id) select name, currency, company_id, is_default, $2, valid_to, custom, $3 from rate_cards where id = $1 returning id").bind(c).bind(a.starts_on).bind(change).fetch_one(&mut *tx.c).await?;
        let rows: Vec<(Uuid, Decimal)> = sqlx::query_as("select id, hourly from rates where rate_card_id = $1 and deleted_at is null").bind(c).fetch_all(&mut *tx.c).await?; let m = a.price.clone().unwrap_or_default(); let to: Vec<Decimal> = rows.iter().map(|r| m.on(r.1, p.step)).collect();
        sqlx::query("insert into rates (rate_card_id, job_role_id, job_level_id, user_id, work_type_id, hourly, custom, created_at) select $1, r.job_role_id, r.job_level_id, r.user_id, r.work_type_id, x.h, r.custom, r.created_at from unnest($2::uuid[], $3::numeric[]) x(id, h) join rates r on r.id = x.id").bind(new).bind(rows.iter().map(|r| r.0).collect::<Vec<_>>()).bind(to).execute(&mut *tx.c).await?;
        sqlx::query("update rate_cards set valid_to = $2 where id = $1").bind(c).bind(a.starts_on.pred_opt()).execute(&mut *tx.c).await?; cards.push(json!({"id": new, "from": c, "until": until}));
    }
    sqlx::query("update rate_changes set result = $2 where id = $1").bind(change).bind(json!({"people": done, "rate_cards": cards})).execute(&mut *tx.c).await?; tx.changes += (done.len() + cards.len()) as i32; Ok(change)
}

type Ahead = (Uuid, String, String, Decimal, Decimal, Decimal, Option<Decimal>, Decimal, Decimal);
/// What is worked and still planned on running projects, in the organisation's currency.
async fn ahead(tx: &mut Tx) -> Result<BTreeMap<Uuid, Ahead>> {
    let l: Vec<Ahead> = sqlx::query_as("with a as (select project_id, sum(hours) h, sum(value) v, sum(cost) c from project_ahead(null, null) where not tentative and kind <> 'documents' group by 1), d as (select project_id, sum(value) v, sum(cost) c from work_ledger where source = 'time' and project_id in (select project_id from a) group by 1)
        select p.id, p.name, p.billing, a.h, a.v, a.c, round(p.budget_amount * coalesce(fx_rate(p.currency, org_today()), 1), 2), coalesce(d.v, 0), coalesce(d.c, 0) from a join projects p on p.id = a.project_id left join d on d.project_id = a.project_id").fetch_all(&mut *tx.c).await?; Ok(l.into_iter().map(|x| (x.0, x)).collect())
}
/// Everything as it would be, with nothing kept: the change is made, looked at and rolled back.
pub async fn preview_h(ctx: Ctx, Json(a): Json<Ask>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; may_see(&tx)?; let p = plan(&mut tx, &a).await?; let before = ahead(&mut tx).await?; set(&mut tx, &a, &p).await?; let after = ahead(&mut tx).await?;
    let agreed: i64 = sqlx::query_scalar("select count(*) from project_members m join projects j on j.id = m.project_id and j.deleted_at is null and j.status not in ('completed','cancelled') where m.deleted_at is null and m.bill_rate is not null and m.user_id = any($1)").bind(p.rows.iter().filter_map(|r| id(&r["user_id"])).collect::<Vec<_>>()).fetch_one(&mut *tx.c).await?; let base = org(&mut tx).await?.base; drop(tx);
    let mut projects = vec![]; let (mut value, mut cost) = ((Decimal::ZERO, Decimal::ZERO), (Decimal::ZERO, Decimal::ZERO));
    for (i, b) in &before { let Some(n) = after.get(i) else { continue }; value.0 += b.4; value.1 += n.4; cost.0 += b.5; cost.1 += n.5; if b.4 == n.4 && b.5 == n.5 { continue; }
        // A fixed price stays; only what it costs to earn it moves.
        let whole = |x: &Ahead| (if x.2 == "fixed" { x.6.unwrap_or_default() } else { x.7 + x.4 }, x.8 + x.5); let (w, z) = (whole(b), whole(n)); let over = |x: Decimal| b.6.is_some_and(|m| x > m);
        projects.push(json!({"id": i, "name": b.1, "billing": b.2, "hours_ahead": num(money::round2(b.3)), "value": {"from": num(b.4), "to": num(n.4)}, "cost": {"from": num(b.5), "to": num(n.5)}, "margin_pct": {"from": margin(w.0, w.1), "to": margin(z.0, z.1)}, "budget": b.6.map(num), "over_budget": {"from": over(w.0), "to": over(z.0)}})); }
    let of = |v: &Value, k: &str| dec(&v[k]["to"]).unwrap_or_default() - dec(&v[k]["from"]).unwrap_or_default(); projects.sort_by_key(|x| std::cmp::Reverse((of(x, "value").abs() + of(x, "cost").abs()).normalize()));
    let mut v = p.view; v["name"] = p.name.into(); v["key"] = p.key.into(); v["currency"] = base.into(); v["projects"] = projects.into(); v["planned_work"] = json!({"value": {"from": num(value.0), "to": num(value.1)}, "cost": {"from": num(cost.0), "to": num(cost.1)}}); v["agreed_prices_kept"] = agreed.into(); Ok(Json(v))
}
pub async fn apply_h(ctx: Ctx, Json(a): Json<Ask>) -> Result<(axum::http::StatusCode, Json<Value>)> {
    let mut tx = ctx.tx().await?; may_set(&tx)?; sqlx::query("select pg_advisory_xact_lock(hashtextextended($1, 44))").bind(tx.who.org.to_string()).execute(&mut *tx.c).await?;
    let p = plan(&mut tx, &a).await?; same(&a.key, &p.key)?; if p.rows.is_empty() && p.cards.is_empty() { return Err(Error::Conflict("This changes nobody. People without a price of their own follow their role or level".into())); }
    let change = set(&mut tx, &a, &p).await?; events::emit(&mut tx, Ev { verb: "created", object_type: "rate_change", object_id: change, board_id: None, title: Some(&p.name), data: json!({"people": p.rows.len(), "rate_cards": p.cards.len(), "starts_on": a.starts_on}) }).await?;
    let v = crate::crud::fetch(&mut tx, crate::crud::resource("rate_changes")?, change).await?; tx.commit().await?; Ok((axum::http::StatusCode::CREATED, Json(v)))
}
/// Back to what stood there before, as long as its day hasn't come. What somebody has set by hand since stays theirs.
pub async fn undo_h(ctx: Ctx, Path(change): Path<Uuid>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; may_set(&tx)?; let row: Option<(String, String, NaiveDate, Value, bool)> = sqlx::query_as("select name, kind, starts_on, result, undone_at is not null from rate_changes where id = $1 and deleted_at is null for update").bind(change).fetch_optional(&mut *tx.c).await?;
    let Some((name, kind, on, result, undone)) = row else { return Err(crate::error::not_found("price change")) }; if undone { return Err(Error::Conflict("This was already undone".into())); }
    if kind != "raise" { return Err(Error::Conflict("New prices on logged time can't be undone. Work them out again after changing the prices back".into())); }
    if on <= org(&mut tx).await?.today { return Err(Error::Conflict("This has begun, and people may have logged time with it. Set new prices from a later day instead".into())); }
    let mut kept = vec![];
    for r in result["people"].as_array().into_iter().flatten() {
        let (Some(i), mut same) = (id(&r["id"]), true) else { continue }; let now: Option<(Decimal, Decimal, Option<Uuid>)> = sqlx::query_as("select cost_rate, bill_rate, change_id from person_rates where id = $1 and deleted_at is null").bind(i).fetch_optional(&mut *tx.c).await?; let Some(now) = now else { continue };
        for (k, v) in [("cost", now.0), ("price", now.1)] { if let Some(to) = dec(&r[k]["to"]) && to != v { same = false; } } if !same || now.2 != Some(change) { kept.push(r["name"].clone()); continue; }
        match &r["was"] { Value::Null => { sqlx::query("update person_rates set deleted_at = now() where id = $1").bind(i).execute(&mut *tx.c).await?; } w => { sqlx::query("update person_rates set cost_rate = $2, bill_rate = $3, change_id = $4 where id = $1").bind(i).bind(dec(&w["cost_rate"])).bind(dec(&w["bill_rate"])).bind(id(&w["change_id"])).execute(&mut *tx.c).await?; } }
    }
    for c in result["rate_cards"].as_array().into_iter().flatten() { sqlx::query("update rate_cards set deleted_at = now() where id = $1 and deleted_at is null").bind(id(&c["id"])).execute(&mut *tx.c).await?; sqlx::query("update rate_cards set valid_to = $2 where id = $1 and valid_to = $3").bind(id(&c["from"])).bind(date(&c["until"])).bind(on.pred_opt()).execute(&mut *tx.c).await?; }
    sqlx::query("update rate_changes set undone_at = now(), undone_by = cur_user() where id = $1").bind(change).execute(&mut *tx.c).await?; tx.changes += result["people"].as_array().map_or(0, Vec::len) as i32;
    events::emit(&mut tx, Ev { verb: "updated", object_type: "rate_change", object_id: change, board_id: None, title: Some(&name), data: json!({"undone": true}) }).await?; let mut v = crate::crud::fetch(&mut tx, crate::crud::resource("rate_changes")?, change).await?; v["kept"] = json!(kept); tx.commit().await?; Ok(Json(v))
}
