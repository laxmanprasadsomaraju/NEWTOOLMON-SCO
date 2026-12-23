//! Where domain modules attach rules to generic CRUD. Keep each arm a one-line call into its module.
use crate::{ctx::Tx, error::Result};
use keystead_core::registry::Resource;
use serde_json::{Map, Value};
use uuid::Uuid;

pub async fn before_write(tx: &mut Tx, r: &Resource, body: &mut Map<String, Value>, old: Option<&Value>) -> Result<()> { crate::boards::guard_row(tx, r.key, body, old).await }
pub async fn after_write(_tx: &mut Tx, _r: &Resource, _id: Uuid, _old: Option<&Value>) -> Result<()> { Ok(()) }
pub async fn before_delete(tx: &mut Tx, r: &Resource, _id: Uuid, old: &Value) -> Result<()> { crate::boards::guard_row(tx, r.key, &Map::new(), Some(old)).await }
pub async fn after_delete(_tx: &mut Tx, _r: &Resource, _id: Uuid, _old: &Value) -> Result<()> { Ok(()) }
pub async fn validate_custom(_tx: &mut Tx, _resource: &str, _v: &Value, _creating: bool) -> Result<()> { Ok(()) }
