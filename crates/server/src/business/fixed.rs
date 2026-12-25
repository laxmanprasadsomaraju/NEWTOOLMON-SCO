//! What of a project's agreed price can be invoiced: its finished phases, and the rest once the project is completed.
//! Everything already on an invoice counts, drafts included, and the parts never add up to more than was agreed.
use super::{convert::lock_family, plan::{self, Step}};
use crate::{ctx::Tx, error::{Error, Result}};
use keystead_core::money;
use rust_decimal::Decimal;
use uuid::Uuid;

#[derive(Debug, Clone)] pub struct Part { pub phase_id: Option<Uuid>, /** The part of the billing plan it is. */ pub part_id: Option<Uuid>, /** What has to happen first. */ pub when: Option<String>, pub name: String, pub amount: Decimal }
/// Amounts are in the project's own currency.
#[derive(Debug, Default)]
pub struct Fixed { pub ready: Vec<Part>, /** Agreed, but not finished. */ pub later: Vec<Part>, /** What was agreed: the project's budget, else its accepted quotes. */ pub agreed: Option<Decimal>, pub invoiced: Decimal, /** The billing plan, when there is one: then parts are invoiced instead of phases. */ pub plan: Vec<Step> }

/// What was invoiced towards the price. Expenses are billed on top of it, so they don't count.
const LINES: &str = "select * from project_billed($1) where not expense";

/// Waits for anyone turning one of these projects' quotes into an invoice at this moment. Taken before the projects themselves are locked, as converting does.
pub async fn lock(tx: &mut Tx, projects: &[Uuid]) -> Result<()> {
    let quotes: Vec<Uuid> = sqlx::query_scalar("select id from documents where project_id = any($1) and kind in ('quote','order','contract') and deleted_at is null order by id").bind(projects).fetch_all(&mut *tx.c).await?;
    for q in quotes { lock_family(tx, q).await?; } Ok(())
}
async fn agreed(tx: &mut Tx, project: Uuid) -> Result<Option<Decimal>> {
    Ok(sqlx::query_scalar("select coalesce(p.budget_amount, (select sum(round(case when d.currency = coalesce(p.currency, o.base_currency) then d.subtotal else d.subtotal_base / coalesce(fx_rate(p.currency, org_today()), 1) end, 2)) from documents d where d.project_id = p.id and d.deleted_at is null and d.kind in ('quote','order','contract') and d.status in ('accepted','closed')
        and not exists (select 1 from documents s where s.id = d.source_id and s.kind in ('quote','order') and s.status in ('accepted','closed') and s.deleted_at is null))) from projects p join orgs o on o.id = p.org_id where p.id = $1").bind(project).fetch_one(&mut *tx.c).await?)
}
pub async fn of(tx: &mut Tx, project: Uuid) -> Result<Fixed> {
    let done: bool = sqlx::query_scalar("select status = 'completed' from projects where id = $1").bind(project).fetch_one(&mut *tx.c).await?;
    let agreed = match agreed(tx, project).await? { Some(a) => Some(a), None => plan::sum(tx, project).await? }; let invoiced: Decimal = sqlx::query_scalar(&format!("select coalesce(sum(net), 0) from ({LINES}) x")).bind(project).fetch_one(&mut *tx.c).await?;
    let steps = plan::steps(tx, project, agreed, invoiced, done).await?;
    let phases: Vec<(Uuid, String, Decimal, bool)> = sqlx::query_as(&format!("select h.id, h.name, h.budget_amount - coalesce((select sum(net) from ({LINES}) x where x.phase_id = h.id), 0), h.status = 'completed' from project_phases h where h.project_id = $1 and h.deleted_at is null and h.budget_amount > 0 order by h.position, h.created_at, h.id")).bind(project).fetch_all(&mut *tx.c).await?;
    let mut f = Fixed { agreed, invoiced, ..Default::default() }; let mut room = agreed.map(|a| (a - invoiced).max(Decimal::ZERO));
    let mut take = |want: Decimal| { let got = room.map_or(want, |r| want.min(r)); room = room.map(|r| r - got); got };
    for s in steps.iter().filter(|s| s.reached) { let amount = take(s.left); if amount > Decimal::ZERO { f.ready.push(s.part(amount)); } }
    for s in steps.iter().filter(|s| !s.reached) { let amount = take(s.left); if amount > Decimal::ZERO { f.later.push(s.part(amount)); } }
    let phases = if steps.is_empty() { phases } else { vec![] };
    for (id, name, left, _) in phases.iter().filter(|p| p.3 || done) { let amount = take(*left); if *left > Decimal::ZERO && amount > Decimal::ZERO { f.ready.push(Part { phase_id: Some(*id), part_id: None, when: None, name: name.clone(), amount }); } }
    for (id, name, left, _) in phases.iter().filter(|p| !p.3 && !done) { let amount = take((*left).max(Decimal::ZERO)); if amount > Decimal::ZERO { f.later.push(Part { phase_id: Some(*id), part_id: None, when: None, name: name.clone(), amount }); } }
    if let Some(r) = room.filter(|r| *r > Decimal::ZERO) { let rest = Part { phase_id: None, part_id: None, when: None, name: if phases.is_empty() && steps.is_empty() && invoiced.is_zero() { "The agreed price" } else { "The rest of the agreed price" }.into(), amount: r }; if done { f.ready.push(rest); } else { f.later.push(rest); } }
    f.plan = steps; Ok(f)
}
/// Refuses to invoice more from a quote than the project's price leaves, when part of it was invoiced from the project.
pub async fn room_for(tx: &mut Tx, project: Uuid, net: Decimal, currency: &str) -> Result<()> {
    let row: Option<(String, Option<String>)> = sqlx::query_as("select billing, coalesce(currency, (select base_currency from orgs where id = org_id)) from projects where id = $1 and deleted_at is null for no key update").bind(project).fetch_optional(&mut *tx.c).await?;
    if !row.is_some_and(|(b, c)| b == "fixed" && c.as_deref() == Some(currency)) { return Ok(()); }
    let apart: Decimal = sqlx::query_scalar(&format!("select coalesce(sum(net), 0) from ({LINES}) x where x.source_line_id is null and x.source_id is null and (x.phase_id is not null or x.part_id is not null or (select status from projects where id = $1) = 'completed')")).bind(project).fetch_one(&mut *tx.c).await?;
    if apart <= Decimal::ZERO { return Ok(()); }
    let f = of(tx, project).await?; let left = f.agreed.map(|a| money::round2(a - f.invoiced)).unwrap_or(net);
    if net > left { return Err(Error::Conflict(format!("{apart} {currency} of this price was invoiced from the project already, so {} {currency} is left. Invoice what is ready from the project instead.", left.max(Decimal::ZERO)))); }
    Ok(())
}
