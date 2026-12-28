//! Questions across the whole data model: ad-hoc queries, certified metrics, the ontology and its graph.
pub mod access; pub mod addresses; pub mod build; pub mod change; pub mod dashboards; pub mod drill; pub mod edits; pub mod explore; pub mod export; pub mod fields; pub mod filters; pub mod findings; pub mod folders; pub mod formulas; pub mod gallery; pub mod graph; pub mod home; pub mod late; pub mod linked; pub mod links; pub mod locks; pub mod look; pub mod metrics; pub mod model; pub mod opens; pub mod ontology; pub mod props; pub mod query; pub mod records; pub mod saved; pub mod schedules; pub mod shelf; pub mod stand; pub mod suggest; pub mod sync; pub mod versions;
use crate::{business::util::Body, ctx::{App, Tx}, error::Result};
use axum::Router;
use keystead_core::registry::Resource;
use serde_json::Value;
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().merge(query::routes()).merge(drill::routes()).merge(dashboards::routes()).merge(suggest::routes()).merge(findings::routes()).merge(metrics::routes()).merge(ontology::routes()).merge(explore::routes()).merge(export::routes()).merge(schedules::routes()).merge(home::routes()).merge(model::routes()).merge(saved::routes()).merge(addresses::routes()).merge(versions::routes()).merge(opens::routes()).merge(edits::routes()).merge(build::routes()).merge(records::routes()).merge(filters::routes()).merge(formulas::routes()).merge(linked::routes()).merge(shelf::routes()).merge(stand::routes()).merge(change::routes()).merge(access::routes()).merge(folders::routes()) }

pub async fn before_write(tx: &mut Tx, r: &Resource, b: &mut Body, old: Option<&Value>) -> Result<()> {
    match r.key {
        "saved_reports" => { folders::before_report(tx, b, old).await?; saved::before_write(tx, b, old).await?; records::before_write(tx, b, old).await }
        "dashboards" => dashboards::before_write(tx, b, old).await,
        "widgets" => { dashboards::before_widget(tx, b, old).await?; linked::before_widget(tx, b, old).await?; records::before_write(tx, b, old).await }
        "metrics" => metrics::before_write(tx, b, old).await,
        "object_types" => links::object_type(tx, b, old).await,
        "link_types" => links::link_type(tx, b, old).await,
        "links" => links::link(b, old),
        "custom_fields" => model::record_field(tx, b, old).await,
        _ => Ok(()),
    }
}
/// The page a widget stands on.
fn page_of(w: &Value) -> Uuid { w["dashboard_id"].as_str().and_then(|i| i.parse().ok()).unwrap_or_default() }
pub async fn after_write(tx: &mut Tx, r: &Resource, id: Uuid, old: Option<&Value>) -> Result<()> {
    match r.key { "dashboards" => versions::touch(tx, "dashboard", id), "saved_reports" => versions::touch(tx, "saved_report", id), "widgets" => { let d: Uuid = sqlx::query_scalar("select dashboard_id from widgets where id = $1").bind(id).fetch_one(&mut *tx.c).await?; versions::touch(tx, "dashboard", d); if let Some(o) = old && page_of(o) != d { versions::touch(tx, "dashboard", page_of(o)); } } _ => {} }
    match r.key { "links" => links::check(tx, id).await, "dashboards" if old.is_none() => dashboards::need(tx, id, "edit").await, "saved_reports" if old.is_none() => access::need(tx, access::Of::Report, id, "edit").await, "object_types" | "link_types" | "custom_fields" => model::written(tx, r.key, id, old).await, _ => Ok(()) }
}
pub async fn before_delete(tx: &mut Tx, r: &Resource, id: Uuid, old: &Value) -> Result<()> {
    match r.key { "dashboards" => return dashboards::need(tx, id, "share").await, "saved_reports" => return access::need(tx, access::Of::Report, id, "share").await, "widgets" => { versions::touch(tx, "dashboard", page_of(old)); return dashboards::need(tx, page_of(old), "edit").await } "object_types" => links::type_unused(tx, old).await?, "link_types" => links::link_type_unused(tx, old).await?, "custom_fields" => {} _ => return Ok(()) }
    model::removed(tx, r.key, old).await
}
