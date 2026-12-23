//! Where domain modules attach rules to generic CRUD. Keep each arm a one-line call into its module.
use crate::{boards, business, ctx::Tx, error::Result, insight};
use keystead_core::registry::Resource;
use serde_json::{Map, Value};
use uuid::Uuid;

pub async fn before_write(tx: &mut Tx, r: &Resource, body: &mut Map<String, Value>, old: Option<&Value>) -> Result<()> {
    boards::guard_row(tx, r.key, body, old).await?;
    business::before_write(tx, r, body, old).await?;
    insight::before_write(tx, r, body, old).await
}
pub async fn after_write(tx: &mut Tx, r: &Resource, id: Uuid, old: Option<&Value>) -> Result<()> {
    business::after_write(tx, r, id, old).await?;
    insight::after_write(tx, r, id, old).await
}
pub async fn before_delete(tx: &mut Tx, r: &Resource, id: Uuid, old: &Value) -> Result<()> {
    boards::guard_row(tx, r.key, &Map::new(), Some(old)).await?;
    business::before_delete(tx, r, id, old).await?;
    insight::before_delete(tx, r, id, old).await
}
pub async fn after_delete(tx: &mut Tx, r: &Resource, id: Uuid, old: &Value) -> Result<()> { business::after_delete(tx, r, id, old).await }
pub async fn validate_custom(_tx: &mut Tx, _resource: &str, _v: &Value, _creating: bool) -> Result<()> { Ok(()) }
