//! Logged time that nobody has approved or billed can be given the prices that apply now, for when a price was wrong when it was logged.
use super::*;
use chrono::NaiveDate;
use crate::business::rates::{self, Work};

/// Entries, minutes, and value and cost before and after, for each person on each project.
type Totals = std::collections::BTreeMap<(Option<Uuid>, Uuid), (i64, i64, [Decimal; 4])>;

#[derive(Deserialize)] #[serde(deny_unknown_fields)] pub struct Ask { from: NaiveDate, #[serde(default)] to: Option<NaiveDate>, #[serde(default)] user_ids: Vec<Uuid>, #[serde(default)] project_id: Option<Uuid>, #[serde(default)] company_id: Option<Uuid>, #[serde(default)] key: Option<String> }
#[derive(sqlx::FromRow)] struct Entry { id: Uuid, user_id: Uuid, project_id: Option<Uuid>, company_id: Option<Uuid>, work_type_id: Option<Uuid>, date: NaiveDate, minutes: i32, billable: bool, bill_rate: Decimal, cost_rate: Decimal }
const MOST: usize = 50_000;
const ASKED: &str = "t.deleted_at is null and not t.running and t.date >= $1 and ($2::date is null or t.date <= $2) and (cardinality($3::uuid[]) = 0 or t.user_id = any($3)) and ($4::uuid is null or t.project_id = $4) and ($5::uuid is null or t.company_id = $5)";
/// Billed, approved or in a closed period: these stay as they are, whatever is asked.
const CLOSED: &str = "(t.status in ('approved','invoiced') or t.document_line_id is not null or t.date <= (select time_locked_until from orgs where id = cur_org()) or exists (select 1 from timesheets s where s.user_id = t.user_id and s.deleted_at is null and s.status = 'approved' and t.date between s.week_start and s.period_end))";
type New = (Uuid, Decimal, Decimal);

async fn plan(tx: &mut Tx, a: &Ask, lock: bool) -> Result<(Value, Vec<New>)> {
    if a.to.is_some_and(|t| t < a.from) { return field("to", "The end can't be before the start"); }
    let l: Vec<Entry> = sqlx::query_as(&format!("select t.id, t.user_id, t.project_id, t.company_id, t.work_type_id, t.date, t.minutes, t.billable, t.bill_rate, t.cost_rate from time_entries t where {ASKED} and not coalesce({CLOSED}, false) order by t.date, t.id limit {} {}", MOST + 1, if lock { "for update of t" } else { "" })).bind(a.from).bind(a.to).bind(&a.user_ids).bind(a.project_id).bind(a.company_id).fetch_all(&mut *tx.c).await?;
    if l.len() > MOST { return field("from", format!("That is more than {MOST} entries. Choose a shorter period or fewer people")); }
    let closed: i64 = sqlx::query_scalar(&format!("select count(*) from time_entries t where {ASKED} and coalesce({CLOSED}, false)")).bind(a.from).bind(a.to).bind(&a.user_ids).bind(a.project_id).bind(a.company_id).fetch_one(&mut *tx.c).await?;
    let asks: Vec<Work> = l.iter().map(|e| Work { user: Some(e.user_id), role: None, project: e.project_id, company: e.company_id, work_type: e.work_type_id, on: e.date }).collect(); let got = rates::resolve_many(tx, &asks).await?;
    let mut by: Totals = Default::default(); let mut new = vec![]; let sixty = Decimal::from(60);
    for (e, (bill, cost)) in l.iter().zip(got) { if bill == e.bill_rate && cost == e.cost_rate { continue; } new.push((e.id, bill, cost)); let h = Decimal::from(e.minutes) / sixty; let x = by.entry((e.project_id, e.user_id)).or_default(); x.0 += 1; x.1 += i64::from(e.minutes); let v = |r: Decimal| if e.billable { money::round2(h * r) } else { Decimal::ZERO }; for (s, d) in x.2.iter_mut().zip([v(e.bill_rate), v(bill), money::round2(h * e.cost_rate), money::round2(h * cost)]) { *s += d; } }
    let (projects, people): (Vec<Uuid>, Vec<Uuid>) = (by.keys().filter_map(|k| k.0).collect(), by.keys().map(|k| k.1).collect()); let names: std::collections::HashMap<Uuid, String> = sqlx::query_as::<_, (Uuid, String)>("select id, name from projects where id = any($1) union all select id, name from users where id = any($2)").bind(projects).bind(people).fetch_all(&mut *tx.c).await?.into_iter().collect();
    let mut sum = [Decimal::ZERO; 4]; let lines: Vec<Value> = by.iter().map(|((p, u), (n, minutes, s))| { for (a, b) in sum.iter_mut().zip(s) { *a += b; } json!({"project": p.map(|p| json!({"id": p, "name": names.get(&p)})), "person": {"id": u, "name": names.get(u)}, "entries": n, "minutes": minutes, "value": {"from": num(s[0]), "to": num(s[1])}, "cost": {"from": num(s[2]), "to": num(s[3])}}) }).collect();
    let mut v = json!({"from": a.from, "to": a.to, "entries": new.len(), "looked_at": l.len(), "closed": closed, "value": {"from": num(sum[0]), "to": num(sum[1])}, "cost": {"from": num(sum[2]), "to": num(sum[3])}, "lines": lines, "currency": org(tx).await?.base});
    v["key"] = key(&json!([v, new.iter().map(|n| format!("{}{}{}", n.0, n.1.normalize(), n.2.normalize())).collect::<String>()])).into(); Ok((v, new))
}
pub async fn preview_h(ctx: Ctx, Json(a): Json<Ask>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; may_see(&tx)?; tx.who.need(Module::Time, Access::Read)?; Ok(Json(plan(&mut tx, &a, false).await?.0)) }
pub async fn apply_h(ctx: Ctx, Json(a): Json<Ask>) -> Result<Json<Value>> {
    let mut tx = ctx.tx().await?; may_set(&tx)?; tx.who.need(Module::Time, Access::Write)?; let (v, new) = plan(&mut tx, &a, true).await?; same(&a.key, v["key"].as_str().unwrap_or_default())?; if new.is_empty() { return Err(Error::Conflict("Every open entry already has the price that applies".into())); }
    sqlx::query("update time_entries t set bill_rate = x.bill, cost_rate = x.cost from unnest($1::uuid[], $2::numeric[], $3::numeric[]) x(id, bill, cost) where t.id = x.id").bind(new.iter().map(|n| n.0).collect::<Vec<_>>()).bind(new.iter().map(|n| n.1).collect::<Vec<_>>()).bind(new.iter().map(|n| n.2).collect::<Vec<_>>()).execute(&mut *tx.c).await?;
    let name = format!("New prices on time logged from {}", a.from); let change: Uuid = sqlx::query_scalar("insert into rate_changes (name, kind, starts_on, settings, result) values ($1, 'reprice', $2, $3, $4) returning id").bind(&name).bind(a.from).bind(json!({"to": a.to, "user_ids": a.user_ids, "project_id": a.project_id, "company_id": a.company_id})).bind(&v).fetch_one(&mut *tx.c).await?;
    events::emit(&mut tx, Ev { verb: "created", object_type: "rate_change", object_id: change, board_id: None, title: Some(&name), data: json!({"entries": new.len()}) }).await?; tx.changes += new.len() as i32; tx.commit().await?;
    let mut v = v; v["change_id"] = json!(change); Ok(Json(v))
}
