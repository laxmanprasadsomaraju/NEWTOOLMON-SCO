//! Signing through an outside provider.
use super::{finish::Signed, public::Door};
use crate::{ctx::App, error::{Error, Result}};
use serde_json::Value;
pub async fn begin(_app: &App, _d: Door, _s: Signed) -> Result<Value> { Err(Error::Conflict("The signing provider isn't connected".into())) }
