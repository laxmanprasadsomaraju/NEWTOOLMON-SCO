use axum::{Json, http::StatusCode, response::{IntoResponse, Response}};
use serde_json::json;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")] Bad(String),
    #[error("{message}")] Field { field: String, message: String },
    #[error("Sign in to continue")] Unauthorized,
    #[error("{0}")] Forbidden(String),
    /// An agent's own limits, not its person's rights: `code` says which.
    #[error("{message}")] Agent { code: &'static str, status: u16, message: String },
    /// An agent may do this only after a person said yes to this act.
    #[error("This agent has to ask before it does that: {}", keystead_core::agents::act_label(.0))] Ask(&'static str),
    /// An owner switched this off for now: what, and what to say about it.
    #[error("{1}")] Stopped(&'static str, &'static str),
    #[error("{0} not found")] NotFound(String),
    #[error("{0}")] Conflict(String),
    /// Time that can't be submitted until these are settled.
    #[error("Settle the open conflicts first")] Unsettled(serde_json::Value),
    #[error("Too many attempts. Try again later.")] /** Seconds until the next try can work. */ TooMany(u64),
    /// `If-Match` names another version than the current one.
    #[error("Someone else changed this record. Read it again, then send your change with the new ETag.")] Stale,
    #[error("A request with this Idempotency-Key is still running, or ended without an answer. Look whether it took effect before you send it with a new key.")] Busy,
    /// Carries the short name of the organisation whose provider the person has to use.
    #[error("Your organisation asks you to sign in with single sign-on")] Sso(String),
    #[error("“{}” seems to carry a virus ({}), so it wasn't taken", .0.file, .0.found)] Virus(crate::scan::Virus),
    #[error("Files can't be checked for viruses right now, so this one wasn't taken. Try again in a few minutes.")] Unchecked,
    #[error(transparent)] Db(#[from] sqlx::Error),
    #[error(transparent)] Internal(#[from] anyhow::Error),
}
pub type Result<T, E = Error> = std::result::Result<T, E>;
pub fn bad<T>(m: impl Into<String>) -> Result<T> { Err(Error::Bad(m.into())) }
pub fn field<T>(f: &str, m: impl Into<String>) -> Result<T> { Err(Error::Field { field: f.into(), message: m.into() }) }
pub fn not_found(what: &str) -> Error { Error::NotFound(what.into()) }

impl Error {
    /// Status, machine code, safe message, offending field.
    pub fn parts(&self) -> (StatusCode, &'static str, String, Option<String>) {
        use StatusCode as S;
        match self {
            Error::Bad(m) => (S::BAD_REQUEST, "bad_request", m.clone(), None),
            Error::Field { field, message } => (S::UNPROCESSABLE_ENTITY, "invalid_field", message.clone(), Some(field.clone())),
            Error::Unauthorized => (S::UNAUTHORIZED, "unauthorized", self.to_string(), None),
            Error::Forbidden(m) => (S::FORBIDDEN, "forbidden", m.clone(), None),
            Error::Agent { code, status, message } => (S::from_u16(*status).unwrap_or(S::FORBIDDEN), code, message.clone(), None),
            Error::Ask(act) => (S::FORBIDDEN, "needs_approval", self.to_string(), Some((*act).into())),
            // Whoever comes from outside, a calendar program for one, should try again rather than give the address up.
            Error::Stopped(k, _) => (if *k == "outside" { S::SERVICE_UNAVAILABLE } else { S::FORBIDDEN }, "stopped", self.to_string(), Some((*k).into())),
            Error::NotFound(_) => (S::NOT_FOUND, "not_found", self.to_string(), None),
            Error::Conflict(m) => (S::CONFLICT, "conflict", m.clone(), None),
            Error::Unsettled(_) => (S::CONFLICT, "unsettled", self.to_string(), None),
            Error::Sso(org) => (S::FORBIDDEN, "sso_required", self.to_string(), Some(org.clone())),
            Error::Stale => (S::PRECONDITION_FAILED, "version_mismatch", self.to_string(), None),
            Error::Virus(_) => (S::UNPROCESSABLE_ENTITY, "virus_found", self.to_string(), Some("file".into())),
            Error::Unchecked => (S::SERVICE_UNAVAILABLE, "not_checked", self.to_string(), None),
            Error::Busy => (S::CONFLICT, "in_progress", self.to_string(), None),
            Error::TooMany(_) => (S::TOO_MANY_REQUESTS, "rate_limited", self.to_string(), None),
            Error::Db(sqlx::Error::RowNotFound) => (S::NOT_FOUND, "not_found", "Not found".into(), None),
            Error::Db(sqlx::Error::Database(d)) => match d.code().as_deref() {
                Some("23505") => (S::CONFLICT, "conflict", "That already exists".into(), d.constraint().map(Into::into)),
                Some("23P01") => (S::CONFLICT, "conflict", "That is already taken at that time".into(), None),
                Some("23503") => (S::CONFLICT, "in_use", "This record is linked to others, or a linked record is missing".into(), None),
                Some("23514") => (S::UNPROCESSABLE_ENTITY, "invalid_field", "A value is outside what is allowed".into(), d.constraint().map(Into::into)),
                Some("23502") => (S::UNPROCESSABLE_ENTITY, "invalid_field", "A required value is missing".into(), None),
                Some("42501") => (S::FORBIDDEN, "forbidden", "That would be outside what you have access to".into(), None),
                Some("KS001") => (S::CONFLICT, "restricted", "This person asked for their data to be left as it is, so it can't be changed. An admin can lift this under Settings → Privacy.".into(), None),
                Some("40P01" | "40001") => (S::CONFLICT, "conflict", "Someone else changed this at the same moment. Try again.".into(), None),
                Some("57014") => (S::BAD_REQUEST, "too_slow", "This took too long. Ask for less at a time, such as a shorter period.".into(), None),
                Some(c) if c.starts_with("22") => (S::BAD_REQUEST, "bad_request", d.message().to_string(), None),
                _ => (S::INTERNAL_SERVER_ERROR, "internal", "Something went wrong on our side".into(), None),
            },
            _ => (S::INTERNAL_SERVER_ERROR, "internal", "Something went wrong on our side".into(), None),
        }
    }
}
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let (status, code, message, field) = self.parts();
        if status.is_server_error() && !matches!(self, Error::Unchecked) { tracing::error!(error = ?self, "request failed"); }
        let mut body = json!({"error": {"code": code, "message": message, "field": field}});
        let wait = match &self { Error::TooMany(s) => Some((*s).max(1)), Error::Busy => Some(2), Error::Unchecked => Some(120), _ => None };
        let virus = match self { Error::Unsettled(list) => { body["error"]["issues"] = list; None } Error::Virus(v) => Some(v), _ => None };
        let mut r = (status, Json(body)).into_response();
        if let Some(v) = virus { r.extensions_mut().insert(v); }
        if let Some(s) = wait { r.headers_mut().insert(axum::http::header::RETRY_AFTER, s.into()); }
        r
    }
}
