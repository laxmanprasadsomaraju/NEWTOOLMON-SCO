//! Agreements: documents people read, negotiate and sign. See docs/AGREEMENTS.md.
#![allow(clippy::possible_missing_else, clippy::type_complexity)] // guards read best one per phrase, on one line
pub mod access;
mod bulk;
pub mod content;
mod context;
pub mod evidence;
mod fields;
mod finish;
mod fit;
pub mod freeze;
pub mod jobs;
mod links;
pub mod paper;
mod plain;
mod provider;
pub(crate) mod public;
pub mod rules;
mod rooms;
pub mod send;
mod settings;
pub mod templates;
mod texts;
mod verify;

use crate::ctx::App;
use axum::{Router, extract::DefaultBodyLimit, routing::{get, post, put}};

const BIG: usize = plain::MAX_FILE + (1 << 20);
pub fn routes() -> Router<App> {
    Router::new()
        .route("/agreements/summary", get(plain::summary_h))
        .route("/agreements/from-template", post(templates::from_template_h))
        .route("/agreements/from-document/{document_id}", post(templates::from_document_h))
        .route("/agreements/upload", post(plain::upload_h).layer(DefaultBodyLimit::max(BIG)))
        .route("/agreements/{id}/full", get(plain::full_h))
        .route("/agreements/{id}/recipients", put(plain::put_recipients_h))
        .route("/agreements/{id}/fields", put(plain::put_fields_h))
        .route("/agreements/{id}/check", get(plain::check_h))
        .route("/agreements/{id}/preview.pdf", get(plain::preview_h))
        .route("/agreements/{id}/signed.pdf", get(plain::signed_h))
        .route("/agreements/{id}/certificate.pdf", get(plain::certificate_h))
        .route("/agreements/{id}/events", get(plain::events_h))
        .route("/agreements/{id}/versions/{n}", get(plain::version_h))
        .route("/agreements/{id}/compare", get(plain::compare_h))
        .route("/agreements/{id}/verify", get(verify::verify_h))
        .route("/agreements/{id}/duplicate", post(templates::duplicate_h))
        .route("/agreements/{id}/save-as-template", post(templates::save_h))
        .route("/agreements/{id}/request-approval", post(send::request_approval_h))
        .route("/agreements/{id}/approve", post(send::approve_h))
        .route("/agreements/{id}/reject", post(send::reject_h))
        .route("/agreements/{id}/send", post(send::send_h))
        .route("/agreements/{id}/remind", post(send::remind_h))
        .route("/agreements/{id}/void", post(send::void_h))
        .route("/agreements/{id}/extend", post(send::extend_h))
        .route("/agreements/{id}/revise", post(send::revise_h))
        .route("/agreements/{id}/my-link", post(send::my_link_h))
        .route("/agreements/{id}/recipients/{rid}/link", post(send::link_h))
        .route("/agreements/{id}/recipients/{rid}/reassign", post(send::reassign_h))
        .route("/agreements/{id}/recipients/{rid}/in-person", post(send::in_person_h))
        .route("/agreement-templates/{id}/bulk-send", post(bulk::bulk_h))
        .route("/agreement-templates/{id}/public-link", post(bulk::publish_h).delete(bulk::unpublish_h))
        .route("/rooms/{id}/share", put(rooms::share_h).delete(rooms::unshare_h))
        .route("/rooms/{id}/activity", get(rooms::activity_h))
        .route("/rooms/{id}/comments", post(rooms::reply_h))
        .route("/context/{type}/{id}", get(context::context_h))
        .route("/public/agreement-forms/{token}", get(bulk::form_h).post(bulk::submit_h))
        .route("/public/rooms/{token}", get(rooms::get_h))
        .route("/public/rooms/{token}/unlock", post(rooms::unlock_h))
        .route("/public/rooms/{token}/view", post(rooms::view_h))
        .route("/public/rooms/{token}/comment", post(rooms::comment_h))
        .route("/public/rooms/{token}/files/{entry_id}", get(rooms::file_h))
        .route("/jurisdictions", get(fit::list_h))
        .route("/org/signing", get(settings::get_h).put(settings::put_h))
        .route("/signing-providers/{id}/secret", put(provider::secret_h))
        .route("/signing-providers/{id}/test", post(provider::test_h))
        .route("/public/signing-callback", get(provider::callback_h))
        .route("/public/verify", post(verify::public_h).layer(DefaultBodyLimit::max(BIG)))
        .route("/public/sign/{token}", get(public::get_h))
        .route("/public/sign/{token}/unlock", post(public::unlock_h))
        .route("/public/sign/{token}/send-code", post(public::send_code_h))
        .route("/public/sign/{token}/view", post(public::view_h))
        .route("/public/sign/{token}/fields", put(public::fields_h))
        .route("/public/sign/{token}/files", post(public::files_h).layer(DefaultBodyLimit::max(BIG)))
        .route("/public/sign/{token}/finish", post(finish::finish_h))
        .route("/public/sign/{token}/decline", post(public::decline_h))
        .route("/public/sign/{token}/withdraw-consent", post(public::withdraw_h))
        .route("/public/sign/{token}/another-way", post(public::another_way_h))
        .route("/public/sign/{token}/delegate", post(public::delegate_h))
        .route("/public/sign/{token}/pictures/{id}", get(public::picture_h))
        .route("/public/sign/{token}/file.pdf", get(public::file_h))
        .route("/public/sign/{token}/signed.pdf", get(public::signed_h))
        .route("/public/sign/{token}/certificate.pdf", get(public::certificate_h))
}
pub fn spawn(app: &App) {
    let a = app.clone();
    tokio::spawn(async move { if let Err(e) = templates::seed_missing(&a).await { tracing::error!(error = ?e, "adding agreement templates failed"); } jobs::run(a).await });
}
