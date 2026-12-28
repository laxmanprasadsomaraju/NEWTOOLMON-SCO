//! Boards: the flexible tables where work happens.
//!
//! `model` loads a board with the caller's rights; `items` is the only writer of cells; `compute`
//! fills calculated cells; `query` finds items. Other modules use the functions re-exported here.
#![allow(clippy::possible_missing_else, clippy::type_complexity)] // guards read best one per phrase, on one line
mod agile; pub(crate) mod board; pub(crate) mod column; pub mod compute; pub(crate) mod export; pub mod files; mod forms; mod groups; pub mod items; pub mod links; pub mod lookup; pub mod model; pub mod query; pub mod outside; mod quick; pub mod schedule; pub mod search; pub use search::roles; mod templates; pub mod transfer; mod views;

use crate::ctx::App;
use axum::{Router, extract::DefaultBodyLimit, routing::{get, patch, post, put}};
pub use {board::{create as create_board, guard_row}, column::create as create_column, groups::create as create_group, links::leaving};

pub fn routes() -> Router<App> {
    outside::routes()
        .route("/boards", get(board::list_h).post(board::create_h))
        .route("/board-templates", get(board::templates_h))
        .route("/boards/{id}", get(board::get_h).patch(board::update_h).delete(board::delete_h))
        .route("/boards/{id}/duplicate", post(board::duplicate_h))
        .route("/boards/{id}/archive", post(board::archive_h))
        .route("/boards/{id}/unarchive", post(board::unarchive_h))
        .route("/boards/{id}/restore", post(board::restore_h))
        .route("/boards/{id}/members", put(board::members_h))
        .route("/boards/{id}/save-as-template", post(board::save_template_h))
        .route("/boards/{id}/groups", post(groups::create_h))
        .route("/groups/{id}", patch(groups::update_h).delete(groups::delete_h))
        .route("/groups/{id}/duplicate", post(groups::duplicate_h))
        .route("/groups/{id}/restore", post(groups::restore_h))
        .route("/column-types", get(column::types_h))
        .route("/boards/{id}/columns", post(column::create_h))
        .route("/columns/{id}", patch(column::update_h).delete(column::delete_h))
        .route("/columns/{id}/preview", post(column::preview_h))
        .route("/columns/{id}/duplicate", post(column::duplicate_h))
        .route("/columns/{id}/restore", post(column::restore_h))
        .route("/boards/{id}/views", post(views::create_h))
        .route("/views/{id}", patch(views::update_h).delete(views::delete_h))
        .route("/boards/{id}/items", get(query::list_h).post(items::create_h))
        .route("/boards/{id}/items/bulk", post(crate::wire::batch::items_h))
        .route("/boards/{id}/items/external/{source}/{external_id}", get(crate::wire::batch::get_item_h).put(crate::wire::batch::put_item_h).delete(crate::wire::batch::delete_item_h))
        .route("/boards/{id}/items/query", post(query::query_h))
        .route("/boards/{id}/summary", get(query::summary_h))
        .route("/boards/{id}/reorder", post(transfer::reorder_h))
        .route("/items/batch", post(transfer::batch_h))
        .route("/items/{id}", get(items::get_h).patch(items::update_h).delete(items::delete_h))
        .route("/items/{id}/description", put(items::describe_h))
        .route("/items/{id}/links", get(items::links_h))
        .route("/items/{id}/duplicate", post(transfer::duplicate_h))
        .route("/items/{id}/archive", post(transfer::archive_h))
        .route("/items/{id}/restore", post(transfer::restore_h))
        .route("/items/{id}/move", post(transfer::move_h))
        .route("/boards/{id}/schedule", get(schedule::schedule_h))
        .route("/boards/{id}/baselines", get(schedule::baselines_h).post(schedule::baseline_h))
        .route("/sprints/{id}/start", post(agile::start_h))
        .route("/sprints/{id}/complete", post(agile::complete_h))
        .route("/sprints/{id}/items", put(agile::items_h))
        .route("/sprints/{id}/report", get(agile::report_h))
        .route("/boards/{id}/reports/time-in-status", get(agile::time_in_status_h))
        .route("/boards/{id}/reports/cumulative-flow", get(agile::flow_h))
        .route("/boards/{id}/reports/cycle-time", get(agile::cycle_h))
        .route("/boards/{id}/export", get(export::export_h))
        .route("/files", get(files::list_h).post(files::upload_h).layer(DefaultBodyLimit::max(files::MAX_BYTES + 1024 * 1024)))
        .route("/files/{id}", patch(files::update_h).delete(files::delete_h))
        .route("/files/{id}/content", get(files::content_h))
        .route("/boards/{id}/forms", get(forms::list_h).post(forms::create_h))
        .route("/forms/{id}", patch(forms::update_h).delete(forms::delete_h))
        .route("/public/forms/{token}", get(forms::public_h).post(forms::submit_h).layer(DefaultBodyLimit::max(forms::MAX_BYTES)))
        .route("/search", get(search::search_h))
        .route("/my-work", get(search::my_work_h))
        .route("/tasks", post(quick::create_h))
        .route("/tasks/places", get(quick::places_h))
        .route("/trash", get(search::trash_h))
}
/// Whoever changes what a board holds has to be allowed to change its structure.
pub async fn structure(tx: &mut crate::ctx::Tx, board: uuid::Uuid) -> crate::error::Result<()> { model::Board::load(tx, board).await?.need_structure() }
/// A board of its own again: it keeps its columns and items and is no longer a type's.
pub async fn unbind(tx: &mut crate::ctx::Tx, board: uuid::Uuid) -> crate::error::Result<()> { model::Board::load(tx, board).await?.need_owner()?; sqlx::query("update boards set object_type_id = null where id = $1").bind(board).execute(&mut *tx.c).await?; Ok(()) }
