//! The business side: finance documents, time, planning, retainers and reports.
//! CRUD rules for these resources are dispatched from here; each arm calls the module that owns them.
pub mod actions; pub mod approval; pub mod banking; pub mod grid; pub mod billing; pub mod booking; pub mod calendar; pub mod caps; pub mod chase; pub mod checks; pub mod client_statement; pub mod commission;
pub mod scores; pub mod convert; pub mod crm; pub mod designs; pub mod documents; pub mod expenses; pub mod feeds; pub mod free; pub mod figures; pub mod financials; pub mod fixed; pub mod holidays; pub mod jobs; pub mod kickoff; pub mod leave; pub mod lines; pub mod meetings; pub mod my_week; pub mod offers; pub mod onboarding; pub mod orders; pub mod papers; pub mod payments; pub mod people; pub mod cover;
pub mod einvoice; pub mod plan; pub mod planner; pub mod pricing; pub mod rates; pub mod ready; pub mod recur; pub mod recurring; pub mod reminders; pub mod reports; pub mod retainers; pub mod rules; pub mod suggest; pub mod tasks; pub mod tax; pub mod time; pub mod utilisation; pub mod timesheets; pub mod util;
use crate::{ctx::{App, Tx}, error::Result};
use axum::Router;
use keystead_core::registry::Resource;
use serde_json::Value;
use util::Body;
use uuid::Uuid;

pub fn routes() -> Router<App> {
    Router::new().merge(actions::routes()).merge(convert::routes()).merge(kickoff::routes()).merge(designs::routes()).merge(einvoice::routes()).merge(commission::routes()).merge(scores::routes()).merge(billing::routes()).merge(financials::routes()).merge(ready::routes()).merge(chase::routes()).merge(caps::routes()).merge(approval::routes()).merge(banking::routes()).merge(client_statement::routes()).merge(tax::routes()).merge(grid::routes()).merge(plan::routes()).merge(orders::routes()).merge(leave::routes()).merge(time::routes()).merge(timesheets::routes())
        .merge(pricing::routes()).merge(planner::routes()).merge(people::routes()).merge(retainers::routes()).merge(reports::routes()).merge(cover::routes())
        .merge(calendar::routes()).merge(checks::routes()).merge(feeds::routes()).merge(free::routes()).merge(booking::routes()).merge(figures::routes()).merge(holidays::routes()).merge(my_week::routes()).merge(offers::routes()).merge(meetings::routes()).merge(rules::routes()).merge(suggest::routes()).merge(tasks::routes()).merge(utilisation::routes()).merge(onboarding::routes())
}

pub async fn before_write(tx: &mut Tx, r: &Resource, b: &mut Body, old: Option<&Value>) -> Result<()> {
    match r.key {
        "documents" => documents::before_write(tx, b, old).await,
        "document_lines" => lines::before_write(tx, b, old).await,
        "document_designs" => designs::before_write(tx, b).await,
        "payments" => payments::before_write(tx, b, old).await,
        "expenses" => expenses::before_write(tx, b, old).await,
        "time_entries" => time::before_write(tx, b, old).await,
        "timesheets" => timesheets::before_write(tx, b, old).await,
        "time_off" => planner::time_off_rules(tx, b, old).await,
        "time_policies" => rules::before_write(tx, b, old).await,
        "timesheet_reminders" => reminders::before_write(tx, b, old),
        "leave_policies" | "leave_allowances" => leave::before_write(tx, b, old),
        "utilisation_targets" => utilisation::before_write(tx, b, old),
        "activities" => meetings::before_write(tx, b, old).await,
        "bookable_resources" => meetings::resource_rules(tx),
        "time_blocks" => holidays::block_rules(b, old),
        "work_schedules" => holidays::schedule_rules(b),
        "bookings" => planner::booking_rules(b, old),
        "retainers" => retainers::before_write(b, old),
        "retainer_periods" => retainers::period_rules(b, old),
        "recurring_rules" => recurring::before_write(tx, b, old).await,
        "deals" => crm::deal(tx, b, old).await,
        "deal_stages" => crm::stage(tx, b, old).await,
        "projects" => { util::range(b, "rate_discount_pct", 0, 100)?; crm::project(tx, b, old).await }
        "budget_targets" => reports::targets::rules(b, old),
        "exchange_rates" => rates::exchange_rate(tx, b).await,
        "rate_cards" => rates::card(tx, b, old).await,
        "person_rates" => rates::person(tx, b, old).await,
        "job_levels" => rates::level(b),
        "project_members" => rates::member(b, old),
        "rate_changes" => Err(crate::error::Error::Conflict("Changes for many are made on the People and prices page, or with POST /rates/changes".into())),
        "work_types" => util::range(b, "surcharge_pct", 0, 1000),
        "companies" => { einvoice::check_company(b, old)?; util::range(b, "rate_discount_pct", 0, 100)?; util::currency(b, "currency") }
        "bank_accounts" => banking::account_rules(tx, b, old).await,
        "bank_rules" => banking::rule_rules(tx, b, old),
        "expense_rates" => expenses::rate_rules(tx, b, old).await,
        "approval_rules" => approval::rule_rules(tx, b, old).await,
        "client_orders" => orders::before_write(tx, b, old).await,
        "billing_parts" => plan::before_write(tx, b, old).await,
        "taxes" => util::range(b, "rate", 0, 100),
        "onboarding_plans" | "onboarding_journeys" | "onboarding_steps" => onboarding::before_write(tx, r, b, old).await,
        "project_phases" => { caps::before_write(tx, b, old)?; b.shift_remove("cap_told"); util::in_order(b, old, "start_date", "due_date") }
        _ => Ok(()),
    }
}
pub async fn after_write(tx: &mut Tx, r: &Resource, id: Uuid, old: Option<&Value>) -> Result<()> {
    // Restoring from the trash arrives here without an old row; only then does the row predate this transaction.
    let restored = old.is_none() && matches!(r.key, "document_lines" | "time_entries") && sqlx::query_scalar(&format!("select created_at < now() from {} where id = $1", r.key)).bind(id).fetch_one(&mut *tx.c).await?;
    match r.key {
        "document_lines" if restored => Err(crate::error::Error::Conflict("Deleted lines can't be restored. Add the line again.".into())),
        "documents" => documents::after_write(tx, id, old).await,
        "document_lines" => lines::after_write(tx, id).await,
        "payments" => payments::after_write(tx, id).await,
        "bank_accounts" => banking::account_saved(tx, id, old).await,
        "time_entries" if restored => time::restored(tx, id).await,
        "rate_cards" | "taxes" | "pipelines" | "document_designs" => rates::single_default(tx, r.key, id).await,
        "billing_parts" => { let p: Uuid = sqlx::query_scalar("select project_id from billing_parts where id = $1").bind(id).fetch_one(&mut *tx.c).await?; plan::sound(tx, p).await }
        "exchange_rates" => crm::revalue(tx, id).await,
        "onboarding_journeys" => match old { Some(old) => onboarding::handed(tx, id, old).await, None => Ok(()) },
        "people_profiles" => match old { Some(old) => onboarding::new_manager(tx, id, old).await, None => Ok(()) },
        "retainers" => retainers::after_write(tx, id).await,
        "bookings" => planner::booking_saved(tx, id).await,
        "time_off" if old.is_some() => cover::time_off(tx, id, false).await,
        // Taking one back out of the trash is setting it, too.
        "utilisation_targets" if old.is_none() => utilisation::manage(tx),
        "leave_policies" | "leave_allowances" if old.is_none() => leave::before_delete(tx),
        "bookable_resources" if old.is_none() => meetings::resource_rules(tx),
        "activities" => { booking::changed(tx, id, old, false).await?; meetings::changed(tx, id, old, false).await }
        _ => Ok(()),
    }
}
pub async fn before_delete(tx: &mut Tx, r: &Resource, id: Uuid, old: &Value) -> Result<()> {
    match r.key {
        "documents" => documents::before_delete(tx, id).await,
        "document_lines" => lines::before_delete(tx, old).await,
        "payments" => payments::before_delete(old).await,
        "expenses" => expenses::deletable(tx, old),
        "expense_rates" => expenses::rate_deletable(tx, id).await,
        "bank_accounts" => banking::account_deletable(tx, id).await,
        "bank_rules" if tx.who.agent.is_some() => Err(crate::error::Error::Forbidden("Only a person removes a saved text".into())),
        "time_entries" => time::unlocked(tx, old).await,
        "timesheets" => timesheets::before_delete(old),
        "time_policies" => rules::before_delete(tx, old).await,
        "timesheet_reminders" if !tx.who.manages() => Err(crate::error::Error::Forbidden("Only managers set reminders for time".into())),
        "leave_policies" | "leave_allowances" => leave::before_delete(tx),
        "utilisation_targets" => utilisation::manage(tx),
        "bookable_resources" => meetings::resource_rules(tx),
        "onboarding_plans" | "onboarding_journeys" | "onboarding_steps" => Err(crate::error::Error::Conflict("Plans are deleted under Onboarding; somebody's way is ended there, so that its history stays".into())),
        "job_levels" => rates::level_deletable(tx, id).await,
        "rate_changes" => Err(crate::error::Error::Conflict("Undo a change instead of deleting it".into())),
        "approval_rules" => approval::before_delete(tx),
        "client_orders" => orders::before_delete(tx, id).await,
        "billing_parts" => match util::id(&old["project_id"]) { Some(p) => plan::before_delete(tx, id, p).await, None => Ok(()) },
        "deal_stages" => crm::stage_in_use(tx, id).await,
        "retainer_periods" => retainers::period_deletable(old),
        _ => Ok(()),
    }
}
pub async fn after_delete(tx: &mut Tx, r: &Resource, id: Uuid, old: &Value) -> Result<()> {
    match r.key {
        "documents" => documents::after_delete(tx, id).await,
        "document_lines" => lines::after_delete(tx, id, old).await,
        "payments" => payments::after_delete(tx, old).await,
        "expenses" => banking::lines::let_go(tx, None, Some(id)).await,
        "time_off" => cover::time_off(tx, id, true).await,
        "activities" => { booking::changed(tx, id, Some(old), true).await?; meetings::changed(tx, id, Some(old), true).await }
        _ => Ok(()),
    }
}
