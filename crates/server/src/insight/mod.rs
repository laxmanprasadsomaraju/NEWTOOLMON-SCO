//! Questions across the whole data model: ad-hoc queries, certified metrics, the ontology and its graph.
pub mod dashboards; pub mod drill; pub mod fields; pub mod gallery; pub mod graph; pub mod home; pub mod links; pub mod metrics; pub mod ontology; pub mod query; pub mod saved;
use crate::{business::util::Body, ctx::{App, Tx}, error::Result};
use axum::Router;
use keystead_core::registry::Resource;
use serde_json::Value;
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().merge(query::routes()).merge(drill::routes()).merge(dashboards::routes()).merge(metrics::routes()).merge(ontology::routes()).merge(graph::routes()).merge(home::routes()).merge(saved::routes()) }

pub async fn before_write(tx: &mut Tx, r: &Resource, b: &mut Body, old: Option<&Value>) -> Result<()> {
    match r.key {
        "saved_reports" => saved::before_write(tx, b, old).await,
        "dashboards" => dashboards::before_write(tx, b, old).await,
        "widgets" => dashboards::before_widget(tx, b, old).await,
        "metrics" => metrics::before_write(tx, b, old).await,
        "object_types" => links::object_type(tx, b, old).await,
        "link_types" => links::link_type(tx, b, old).await,
        "links" => links::link(b, old),
        _ => Ok(()),
    }
}
pub async fn after_write(tx: &mut Tx, r: &Resource, id: Uuid, old: Option<&Value>) -> Result<()> {
    match r.key { "links" => links::check(tx, id).await, "dashboards" if old.is_none() => dashboards::need(tx, id, "edit").await, "object_types" if old.is_some() => home::spread(tx, id).await, _ => Ok(()) }
}
pub async fn before_delete(tx: &mut Tx, r: &Resource, id: Uuid, old: &Value) -> Result<()> {
    match r.key { "dashboards" => dashboards::need(tx, id, "share").await, "widgets" => dashboards::need(tx, old["dashboard_id"].as_str().and_then(|i| i.parse().ok()).unwrap_or_default(), "edit").await, "object_types" => links::type_unused(tx, old).await, "link_types" => links::link_type_unused(tx, old).await, _ => Ok(()) }
}
