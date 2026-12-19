use std::fmt;

use laravel::container::Inject;
use laravel::http::client::{self, Backoff};
use laravel::time::{ExactDuration, ToSpan};

use crate::answer::{JevAnswers, RawResponse};
use crate::config::JevConfig;
use crate::exception::{self, JevException, JevFailure};
use crate::question::JevRequest;

pub(crate) const REDACTED: &str = "<redacted>";

const SYSTEM_ONE_PATH: &str = "/v1/systemone";
const REQUEST_ID_HEADER: &str = "x-typesafe-request-id";

/// The official SDK's first wait between attempts; it doubles after each one.
const BACKOFF_INITIAL_MILLISECONDS: i64 = 500;

/// The TypeSafe API key. It never appears in `Debug` output and has no `Display`.
#[derive(Clone)]
struct ApiKey(String);

impl ApiKey {
    /// The official SDK trims the key and requires printable ASCII without spaces.
    fn parse(raw: Option<&str>) -> Result<Self, KeyProblem> {
        let key = raw
            .map(str::trim)
            .filter(|key| !key.is_empty())
            .ok_or(KeyProblem::Missing)?;

        if key.bytes().all(|byte| byte.is_ascii_graphic()) {
            Ok(Self(key.to_owned()))
        } else {
            Err(KeyProblem::Malformed)
        }
    }
}

impl fmt::Debug for ApiKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(REDACTED)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KeyProblem {
    Missing,
    Malformed,
}

impl KeyProblem {
    fn exception(self) -> JevException {
        let message = match self {
            Self::Missing => "TYPESAFE_API_KEY isn't set",
            Self::Malformed => "TYPESAFE_API_KEY must be printable ASCII without spaces",
        };

        JevException::new(JevFailure::NotConfigured, message)
    }
}

/// The Jev client, registered by [`JevServiceProvider`](crate::JevServiceProvider).
///
/// Requests go through Laravel's HTTP client, so `laravel::http::client::fake()` and
/// [`testing::fake`](crate::testing::fake) intercept them in tests.
#[derive(Debug, Clone)]
pub struct Jev {
    key: Result<ApiKey, KeyProblem>,
    endpoint: String,
    model: String,
    timeout: ExactDuration,
    max_retries: u32,
    retry_timeout: ExactDuration,
}

impl Jev {
    #[must_use]
    pub fn from_config(config: &JevConfig) -> Self {
        Self {
            key: ApiKey::parse(config.api_key.as_deref()),
            endpoint: format!("{}{SYSTEM_ONE_PATH}", config.base_url.trim_end_matches('/')),
            model: config.model.clone(),
            timeout: config.timeout,
            max_retries: config.max_retries,
            retry_timeout: config.retry_timeout,
        }
    }

    /// Sends the request to TypeSafe's System One API and checks the answers match the questions.
    ///
    /// Timeouts, connection failures, 408, 429 and 5xx are retried up to `TYPESAFE_MAX_RETRIES`
    /// times, waiting 0.5 s and then twice as long after each attempt, within `TYPESAFE_RETRY_TIMEOUT`.
    ///
    /// # Errors
    ///
    /// A [`JevException`] whose [`failure`](JevException::failure) says why. Its message never holds
    /// the request's text or TypeSafe's response body.
    pub async fn ask(&self, request: &JevRequest) -> Result<JevAnswers, JevException> {
        request.validate()?;
        let key = self.key.as_ref().map_err(|problem| problem.exception())?;

        let response = client::post(&self.endpoint)
            .token(&key.0)
            .accept_json()
            .timeout(self.timeout)
            .total_timeout(self.retry_timeout)
            // Laravel counts every attempt; the SDK's max_retries counts those after the first.
            .retry(
                self.max_retries.saturating_add(1),
                Backoff::exponential(BACKOFF_INITIAL_MILLISECONDS.milliseconds()),
            )
            .retry_when(|error, _attempt| exception::is_retryable(error))
            .json(request.body(&self.model))
            .await
            .map_err(|error| JevException::from_http(&error))?;

        let request_id = response.header(REQUEST_ID_HEADER).map(str::to_owned);
        let raw: RawResponse = response.json().map_err(|_| {
            JevException::new(
                JevFailure::InvalidResponse,
                "TypeSafe's response doesn't match the System One schema",
            )
        })?;

        raw.into_answers(request.questions(), request_id)
    }
}

/// The application's [`Jev`] client.
///
/// # Errors
///
/// [`JevFailure::NotConfigured`] when [`JevServiceProvider`](crate::JevServiceProvider) isn't registered.
pub async fn jev() -> Result<Inject<Jev>, JevException> {
    laravel::resolve::<Jev>().await.map_err(|_| {
        JevException::new(
            JevFailure::NotConfigured,
            "JevServiceProvider isn't registered",
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trims_the_key() {
        let key = ApiKey::parse(Some("  sk-test  ")).unwrap();

        assert_eq!(key.0, "sk-test");
    }

    #[test]
    fn rejects_missing_blank_and_malformed_keys() {
        assert_eq!(ApiKey::parse(None).unwrap_err(), KeyProblem::Missing);
        assert_eq!(ApiKey::parse(Some("   ")).unwrap_err(), KeyProblem::Missing);
        assert_eq!(
            ApiKey::parse(Some("sk test")).unwrap_err(),
            KeyProblem::Malformed
        );
        assert_eq!(
            ApiKey::parse(Some("sk-tést")).unwrap_err(),
            KeyProblem::Malformed
        );
    }

    #[test]
    fn debug_output_never_shows_the_key() {
        let config = JevConfig {
            api_key: Some("sk-secret".to_owned()),
            ..JevConfig::default()
        };

        assert!(!format!("{config:?}").contains("sk-secret"));
        assert!(!format!("{:?}", Jev::from_config(&config)).contains("sk-secret"));
    }

    #[test]
    fn trims_the_base_urls_trailing_slash() {
        let config = JevConfig {
            base_url: "https://jev.example/".to_owned(),
            ..JevConfig::default()
        };

        assert_eq!(
            Jev::from_config(&config).endpoint,
            "https://jev.example/v1/systemone"
        );
    }
}
