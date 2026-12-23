//! Where domain modules attach rules to generic CRUD. Keep each arm a one-line call into its module.
use crate::{ctx::Tx, error::Result, platform::{custom, docs}};
use keystead_core::registry::Resource;
use serde_json::{Map, Value};
use uuid::Uuid;

/// Optimistic locking: runs before unchanged read-only fields are dropped.
pub fn precondition(r: &Resource, body: &Map<String, Value>, old: &Value) -> Result<()> { if r.key == "docs" { docs::check_version(body, old)?; } Ok(()) }
pub async fn before_write(tx: &mut Tx, r: &Resource, body: &mut Map<String, Value>, old: Option<&Value>) -> Result<()> {
    match r.key {
        "docs" => docs::before_write(tx, body, old).await?,
        "custom_fields" => custom::check_definition(body, old)?,
        "recurring_rules" => crate::automation::recurring::check(tx, body, old).await?,
        _ => {}
    }
    custom::before_write(tx, r.key, body, old).await
}
pub async fn after_write(_tx: &mut Tx, _r: &Resource, _id: Uuid, _old: Option<&Value>) -> Result<()> { Ok(()) }
pub async fn before_delete(_tx: &mut Tx, _r: &Resource, _id: Uuid, _old: &Value) -> Result<()> { Ok(()) }
pub async fn after_delete(_tx: &mut Tx, _r: &Resource, _id: Uuid, _old: &Value) -> Result<()> { Ok(()) }
pub async fn validate_custom(tx: &mut Tx, resource: &str, v: &Value, _creating: bool) -> Result<()> { custom::validate(tx, resource, v).await }
