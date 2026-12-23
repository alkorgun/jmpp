//! The one error shape of the protocol (JEP-030000).

use std::borrow::Cow;

use axum::{
    Json,
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::json;

use crate::{address::Address, stanza::Stanza};

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Clone, Debug)]
pub struct Error {
    /// An HTTP status code, also inside stanzas.
    pub code: u16,
    /// Stable, machine-readable.
    pub reason: Cow<'static, str>,
    /// For humans; never parsed.
    pub text: String,
}

macro_rules! errors {
    ($($name:ident $code:literal $reason:literal;)*) => {
        impl Error {
            $(pub fn $name(text: impl Into<String>) -> Self {
                Self { code: $code, reason: Cow::Borrowed($reason), text: text.into() }
            })*
        }
    };
}

errors! {
    bad_request 400 "bad-request";
    unauthorized 401 "unauthorized";
    forbidden 403 "forbidden";
    not_found 404 "not-found";
    conflict 409 "conflict";
    gone 410 "gone";
    too_large 413 "too-large";
    rate_limited 429 "rate-limited";
    unsupported 501 "unsupported";
    remote_unavailable 502 "remote-unavailable";
    remote_timeout 504 "remote-timeout";
}

impl Error {
    /// Logs the cause and hides it from the peer.
    pub fn internal(cause: impl std::fmt::Display) -> Self {
        tracing::error!(%cause, "internal error");
        Self { code: 500, reason: Cow::Borrowed("internal"), text: "internal server error".into() }
    }

    /// Whether retrying the same request may succeed.
    pub fn is_transient(&self) -> bool {
        self.code == 429 || (self.code >= 500 && self.code != 501)
    }

    /// The error stanza that answers the stanza with this `id`.
    pub fn into_stanza(self, id: &str, source: Option<&Address>) -> Stanza {
        let mut stanza = Stanza::error(
            id,
            json!({ "code": self.code, "reason": self.reason, "text": self.text }),
        );
        stanza.source = source.cloned();
        stanza
    }

    /// Reads an error back from an error stanza sent by another server.
    pub fn from_stanza(stanza: &Stanza) -> Self {
        let text = |key| stanza.data.get(key).and_then(|v| v.as_str());
        Self {
            code: stanza
                .data
                .get("code")
                .and_then(|v| v.as_u64())
                .and_then(|v| u16::try_from(v).ok())
                .filter(|code| (400..600).contains(code))
                .unwrap_or(502),
            reason: Cow::Owned(text("reason").unwrap_or("remote-error").chars().take(64).collect()),
            text: text("text").unwrap_or("remote error").chars().take(500).collect(),
        }
    }
}

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        Self::internal(error)
    }
}

impl From<serde_json::Error> for Error {
    fn from(error: serde_json::Error) -> Self {
        Self::internal(error)
    }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::internal(error)
    }
}

/// An HTTP response carrying a stanza; errors mirror their code in the status line.
pub fn stanza_response(stanza: Stanza) -> Response {
    let status = if stanza.is_error() {
        let code = Error::from_stanza(&stanza).code;
        StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_GATEWAY)
    } else {
        StatusCode::OK
    };
    let mut response = (status, Json(stanza)).into_response();
    if status == StatusCode::TOO_MANY_REQUESTS {
        let headers = response.headers_mut();
        headers.insert(header::RETRY_AFTER, HeaderValue::from_static("5"));
    }
    if status == StatusCode::UNAUTHORIZED {
        let headers = response.headers_mut();
        headers.insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    }
    response
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        stanza_response(self.into_stanza(&crate::stanza::new_id(), None))
    }
}
