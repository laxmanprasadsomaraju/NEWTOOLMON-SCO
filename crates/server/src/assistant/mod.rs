//! The assistant inside the product. It works with the organisation's own key at a model provider, sees and does only what the
//! person's assistant agent may ([`crate::agents::run_tool`]), and shows where everything it says comes from.
mod ask;
mod chats;
pub(crate) mod describe;
mod evidence;
pub(crate) mod provider;
pub(crate) mod settings;
mod start;
mod tools;

use crate::{ctx::App, error::Result};
use axum::Router;

pub fn routes() -> Router<App> { settings::routes().merge(ask::routes()).merge(describe::routes()).merge(start::routes()).merge(chats::routes()) }
pub async fn run_due(app: &App) -> Result<()> { ask::sweep(app).await?; settings::forget(app).await }
pub fn spawn(app: &App) {
    let app = app.clone();
    tokio::spawn(async move { loop { if let Err(e) = run_due(&app).await { tracing::error!(error = ?e, "assistant"); } tokio::time::sleep(std::time::Duration::from_secs(60)).await; } });
}
