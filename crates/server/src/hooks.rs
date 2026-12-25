//! Where domain modules attach rules to generic CRUD. Keep each arm a one-line call into its module.
use crate::{agreements::rules as agreements, automation, boards, business, ctx::Tx, duplicates, error::Result, insight, platform::{custom, docs}, privacy};
use keystead_core::registry::Resource;
use serde_json::{Map, Value};
use uuid::Uuid;

pub async fn before_write(tx: &mut Tx, r: &Resource, body: &mut Map<String, Value>, old: Option<&Value>) -> Result<()> {
    match r.key {
        "metrics" | "object_types" if body.get("certified") == Some(&Value::Bool(true)) && old.is_none_or(|o| o["certified"] != true) => crate::context::notes::by_a_person(tx)?,
        "docs" => docs::before_write(tx, body, old).await?,
        "custom_fields" => custom::check_definition(body, old)?,
        "recurring_rules" => automation::recurring::check(tx, body, old).await?,
        _ => {}
    }
    boards::guard_row(tx, r.key, body, old).await?;
    agreements::before_write(tx, r, body, old).await?;
    business::before_write(tx, r, body, old).await?;
    insight::before_write(tx, r, body, old).await?;
    privacy::before_write(tx, r, body, old).await?;
    custom::before_write(tx, r.key, body, old).await?;
    duplicates::before_write(tx, r, body, old).await
}
pub async fn after_write(tx: &mut Tx, r: &Resource, id: Uuid, old: Option<&Value>) -> Result<()> {
    agreements::after_write(tx, r, id).await?;
    business::after_write(tx, r, id, old).await?;
    insight::after_write(tx, r, id, old).await?;
    duplicates::after_write(tx, r, id).await
}
pub async fn before_delete(tx: &mut Tx, r: &Resource, id: Uuid, old: &Value) -> Result<()> {
    boards::guard_row(tx, r.key, &Map::new(), Some(old)).await?;
    agreements::before_delete(tx, r, id, old).await?;
    business::before_delete(tx, r, id, old).await?;
    insight::before_delete(tx, r, id, old).await
}
pub async fn after_delete(tx: &mut Tx, r: &Resource, id: Uuid, old: &Value) -> Result<()> { business::after_delete(tx, r, id, old).await }
pub async fn validate_custom(tx: &mut Tx, resource: &str, v: &mut Value, _creating: bool) -> Result<()> { custom::validate(tx, resource, v).await }
