use std::fmt;
use std::time::Duration;

use laravel::http::client::{Error as HttpError, Response};

/// The longest message a [`JevException`] carries, as the official SDK caps error text.
const MAX_MESSAGE_LENGTH: usize = 200;
const ELLIPSIS: char = '…';

pub(crate) const NOT_SYSTEM_ONE: &str = "TypeSafe's response doesn't match the System One schema";
pub(crate) const NOT_MODEL_LIST: &str = "TypeSafe's response doesn't match the model list schema";

pub(crate) const REQUEST_ID_HEADER: &str = "x-typesafe-request-id";
const RETRY_AFTER_HEADER: &str = "retry-after";
const RETRY_AFTER_MS_HEADER: &str = "retry-after-ms";

const STATUS_BAD_REQUEST: u16 = 400;
const STATUS_UNAUTHORIZED: u16 = 401;
const STATUS_PAYMENT_REQUIRED: u16 = 402;
const STATUS_FORBIDDEN: u16 = 403;
const STATUS_NOT_FOUND: u16 = 404;
const STATUS_REQUEST_TIMEOUT: u16 = 408;
const STATUS_UNPROCESSABLE: u16 = 422;
const STATUS_TOO_MANY_REQUESTS: u16 = 429;
const SERVER_ERRORS: std::ops::RangeInclusive<u16> = 500..=599;

/// Why a call to Jev failed. The categories follow the official SDK's error classes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum JevFailure {
    /// [`JevServiceProvider`](crate::JevServiceProvider) isn't registered, or `TYPESAFE_API_KEY` is
    /// missing or not printable ASCII without spaces.
    NotConfigured,
    /// The request couldn't be built: two questions or two options share a name, or the base URL is invalid.
    InvalidRequest,
    /// 400: the body breaks one of TypeSafe's request rules.
    BadRequest,
    /// 401: the API key is missing or invalid.
    Unauthorized,
    /// 402: the account has run out of credit. TypeSafe's spec doesn't list this status; it's
    /// mapped in case TypeSafe sends it, as Laravel's AI SDK does for every provider.
    InsufficientCredits,
    /// 403.
    Forbidden,
    /// 404.
    NotFound,
    /// 422: the request failed TypeSafe's validation.
    Unprocessable,
    /// 429: the account's rate limit was exceeded.
    RateLimited,
    /// 5xx, including 529 Overloaded.
    ServerError,
    /// Any other status outside 2xx.
    UnexpectedStatus,
    /// The request exceeded its timeout.
    Timeout,
    /// No response arrived.
    Connection,
    /// A 2xx response that doesn't match the System One schema, or that lacks an answer the caller asked for.
    InvalidResponse,
}

impl JevFailure {
    /// A stable snake_case name, for translation keys and metrics.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NotConfigured => "not_configured",
            Self::InvalidRequest => "invalid_request",
            Self::BadRequest => "bad_request",
            Self::Unauthorized => "unauthorized",
            Self::InsufficientCredits => "insufficient_credits",
            Self::Forbidden => "forbidden",
            Self::NotFound => "not_found",
            Self::Unprocessable => "unprocessable",
            Self::RateLimited => "rate_limited",
            Self::ServerError => "server_error",
            Self::UnexpectedStatus => "unexpected_status",
            Self::Timeout => "timeout",
            Self::Connection => "connection",
            Self::InvalidResponse => "invalid_response",
        }
    }

    fn for_status(status: u16) -> Self {
        match status {
            STATUS_BAD_REQUEST => Self::BadRequest,
            STATUS_UNAUTHORIZED => Self::Unauthorized,
            STATUS_PAYMENT_REQUIRED => Self::InsufficientCredits,
            STATUS_FORBIDDEN => Self::Forbidden,
            STATUS_NOT_FOUND => Self::NotFound,
            STATUS_UNPROCESSABLE => Self::Unprocessable,
            STATUS_TOO_MANY_REQUESTS => Self::RateLimited,
            status if SERVER_ERRORS.contains(&status) => Self::ServerError,
            _ => Self::UnexpectedStatus,
        }
    }
}

impl fmt::Display for JevFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// A failed call to Jev.
///
/// The message is written by this package and never holds the state, the questions, the API key or
/// a response body: TypeSafe's validation errors can quote the text that was sent.
#[derive(Debug, Clone, thiserror::Error)]
#[error("Jev {failure}: {message}")]
pub struct JevException {
    failure: JevFailure,
    message: String,
    status: Option<u16>,
    request_id: Option<String>,
    retry_after: Option<Duration>,
}

impl JevException {
    pub(crate) fn new(failure: JevFailure, message: impl Into<String>) -> Self {
        Self {
            failure,
            message: capped(message.into()),
            status: None,
            request_id: None,
            retry_after: None,
        }
    }

    pub(crate) fn from_http(error: &HttpError) -> Self {
        match error {
            HttpError::Connection(connection) if connection.is_timeout() => {
                Self::new(JevFailure::Timeout, "the request to TypeSafe timed out")
            }
            HttpError::Status(response) => Self::from_response(response),
            HttpError::Decode(_) => Self::new(JevFailure::InvalidResponse, NOT_SYSTEM_ONE),
            HttpError::Invalid(_) => Self::new(
                JevFailure::InvalidRequest,
                "the request to TypeSafe couldn't be built",
            ),
            _ => Self::new(JevFailure::Connection, "no response arrived from TypeSafe"),
        }
    }

    fn from_response(response: &Response) -> Self {
        let status = response.status();
        let code = status.as_u16();
        let request_id = response.header(REQUEST_ID_HEADER).map(str::to_owned);
        let mut message = format!("TypeSafe answered {status}");

        if let Some(id) = &request_id {
            message.push_str(&format!(" (request_id={id})"));
        }

        Self {
            failure: JevFailure::for_status(code),
            message: capped(message),
            status: Some(code),
            request_id,
            retry_after: retry_after(response),
        }
    }

    /// The failure's category.
    #[must_use]
    pub fn failure(&self) -> JevFailure {
        self.failure
    }

    /// The message, at most 200 characters long.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The HTTP status TypeSafe answered with, when it answered.
    #[must_use]
    pub fn status(&self) -> Option<u16> {
        self.status
    }

    /// TypeSafe's `x-typesafe-request-id` for the failed request, to quote to TypeSafe's support.
    #[must_use]
    pub fn request_id(&self) -> Option<&str> {
        self.request_id.as_deref()
    }

    /// How long TypeSafe asked callers to wait, from `retry-after-ms` or `retry-after` in seconds.
    #[must_use]
    pub fn retry_after(&self) -> Option<Duration> {
        self.retry_after
    }

    /// Whether the official SDK would retry this failure: a timeout, no response, 408, 429 or a 5xx.
    ///
    /// The package has already retried it `TYPESAFE_MAX_RETRIES` times; this says whether queuing the
    /// work for later is worth it.
    #[must_use]
    pub fn is_retryable(&self) -> bool {
        matches!(
            self.failure,
            JevFailure::Timeout
                | JevFailure::Connection
                | JevFailure::RateLimited
                | JevFailure::ServerError
        ) || self.status == Some(STATUS_REQUEST_TIMEOUT)
    }
}

/// Whether the official SDK retries this HTTP failure by default.
pub(crate) fn is_retryable(error: &HttpError) -> bool {
    match error {
        HttpError::Connection(_) => true,
        HttpError::Status(response) => {
            let code = response.status().as_u16();
            code == STATUS_REQUEST_TIMEOUT
                || code == STATUS_TOO_MANY_REQUESTS
                || SERVER_ERRORS.contains(&code)
        }
        _ => false,
    }
}

/// `retry-after-ms`, else `retry-after` in whole or fractional seconds, as the official SDK reads them.
/// The HTTP-date form of `retry-after` isn't read.
fn retry_after(response: &Response) -> Option<Duration> {
    let milliseconds = response
        .header(RETRY_AFTER_MS_HEADER)
        .and_then(|value| value.trim().parse::<f64>().ok())
        .map(|value| value / 1000.0);
    let seconds = || {
        response
            .header(RETRY_AFTER_HEADER)
            .and_then(|value| value.trim().parse::<f64>().ok())
    };

    milliseconds
        .or_else(seconds)
        .filter(|value| value.is_finite() && *value >= 0.0)
        .and_then(|value| Duration::try_from_secs_f64(value).ok())
}

fn capped(message: String) -> String {
    if message.chars().count() <= MAX_MESSAGE_LENGTH {
        return message;
    }

    let mut capped: String = message.chars().take(MAX_MESSAGE_LENGTH - 1).collect();
    capped.push(ELLIPSIS);
    capped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_long_messages() {
        let exception = JevException::new(
            JevFailure::InvalidRequest,
            "x".repeat(MAX_MESSAGE_LENGTH * 2),
        );

        assert_eq!(exception.message().chars().count(), MAX_MESSAGE_LENGTH);
        assert!(exception.message().ends_with(ELLIPSIS));
    }

    #[test]
    fn keeps_short_messages() {
        let exception = JevException::new(JevFailure::InvalidRequest, "short");

        assert_eq!(exception.message(), "short");
        assert_eq!(exception.to_string(), "Jev invalid_request: short");
    }

    #[test]
    fn maps_statuses_like_the_official_sdk() {
        assert_eq!(JevFailure::for_status(400), JevFailure::BadRequest);
        assert_eq!(JevFailure::for_status(401), JevFailure::Unauthorized);
        assert_eq!(JevFailure::for_status(402), JevFailure::InsufficientCredits);
        assert_eq!(JevFailure::for_status(403), JevFailure::Forbidden);
        assert_eq!(JevFailure::for_status(404), JevFailure::NotFound);
        assert_eq!(JevFailure::for_status(408), JevFailure::UnexpectedStatus);
        assert_eq!(JevFailure::for_status(413), JevFailure::UnexpectedStatus);
        assert_eq!(JevFailure::for_status(422), JevFailure::Unprocessable);
        assert_eq!(JevFailure::for_status(429), JevFailure::RateLimited);
        assert_eq!(JevFailure::for_status(500), JevFailure::ServerError);
        assert_eq!(JevFailure::for_status(529), JevFailure::ServerError);
    }
}
