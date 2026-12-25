//! Questions across the whole data model: ad-hoc queries, certified metrics, the ontology and its graph.
pub mod dashboards; pub mod drill; pub mod explore; pub mod fields; pub mod findings; pub mod gallery; pub mod graph; pub mod home; pub mod late; pub mod links; pub mod look; pub mod metrics; pub mod model; pub mod ontology; pub mod props; pub mod query; pub mod saved; pub mod suggest; pub mod sync;
use crate::{business::util::Body, ctx::{App, Tx}, error::Result};
use axum::Router;
use keystead_core::registry::Resource;
use serde_json::Value;
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().merge(query::routes()).merge(drill::routes()).merge(dashboards::routes()).merge(suggest::routes()).merge(findings::routes()).merge(metrics::routes()).merge(ontology::routes()).merge(explore::routes()).merge(home::routes()).merge(model::routes()).merge(saved::routes()) }

pub async fn before_write(tx: &mut Tx, r: &Resource, b: &mut Body, old: Option<&Value>) -> Result<()> {
    match r.key {
        "saved_reports" => saved::before_write(tx, b, old).await,
        "dashboards" => dashboards::before_write(tx, b, old).await,
        "widgets" => dashboards::before_widget(tx, b, old).await,
        "metrics" => metrics::before_write(tx, b, old).await,
        "object_types" => links::object_type(tx, b, old).await,
        "link_types" => links::link_type(tx, b, old).await,
        "links" => links::link(b, old),
        "custom_fields" => model::record_field(tx, b, old).await,
        _ => Ok(()),
    }
}
pub async fn after_write(tx: &mut Tx, r: &Resource, id: Uuid, old: Option<&Value>) -> Result<()> {
    match r.key { "links" => links::check(tx, id).await, "dashboards" if old.is_none() => dashboards::need(tx, id, "edit").await, "object_types" | "link_types" | "custom_fields" => model::written(tx, r.key, id, old).await, _ => Ok(()) }
}
pub async fn before_delete(tx: &mut Tx, r: &Resource, id: Uuid, old: &Value) -> Result<()> {
    match r.key { "dashboards" => return dashboards::need(tx, id, "share").await, "widgets" => return dashboards::need(tx, old["dashboard_id"].as_str().and_then(|i| i.parse().ok()).unwrap_or_default(), "edit").await, "object_types" => links::type_unused(tx, old).await?, "link_types" => links::link_type_unused(tx, old).await?, "custom_fields" => {} _ => return Ok(()) }
    model::removed(tx, r.key, old).await
}
