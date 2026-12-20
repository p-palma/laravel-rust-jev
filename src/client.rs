use std::fmt;
use std::time::Instant;

use laravel::container::Inject;
use laravel::http::client::{self, Backoff, PendingRequest};
use laravel::time::{ExactDuration, ToSpan};

use crate::answer::{JevAnswers, RawResponse};
use crate::config::JevConfig;
use crate::event::{self, JevAsked, JevFailed};
use crate::exception::{self, JevException, JevFailure, REQUEST_ID_HEADER};
use crate::model::{JevModel, RawModels};
use crate::question::JevRequest;

pub(crate) const REDACTED: &str = "<redacted>";

pub(crate) const SYSTEM_ONE_PATH: &str = "/v1/systemone";
pub(crate) const MODELS_PATH: &str = "/v1/models";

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
    system_one_url: String,
    models_url: String,
    model: String,
    timeout: ExactDuration,
    max_retries: u32,
    retry_timeout: ExactDuration,
}

impl Jev {
    #[must_use]
    pub fn from_config(config: &JevConfig) -> Self {
        let base_url = config.base_url.trim_end_matches('/');

        Self {
            key: ApiKey::parse(config.api_key.as_deref()),
            system_one_url: format!("{base_url}{SYSTEM_ONE_PATH}"),
            models_url: format!("{base_url}{MODELS_PATH}"),
            model: config.model.clone(),
            timeout: config.timeout,
            max_retries: config.max_retries,
            retry_timeout: config.retry_timeout,
        }
    }

    /// The model for requests that don't name one: `TYPESAFE_DEFAULT_MODEL`.
    #[must_use]
    pub fn default_model(&self) -> &str {
        &self.model
    }

    /// Sends the request to TypeSafe's System One API and checks the answers match the questions.
    ///
    /// Timeouts, connection failures, 408, 429 and 5xx are retried up to `TYPESAFE_MAX_RETRIES`
    /// times, waiting 0.5 s and then twice as long after each attempt, within `TYPESAFE_RETRY_TIMEOUT`.
    ///
    /// Dispatches [`JevAsked`] when it succeeds and [`JevFailed`] when it fails.
    ///
    /// # Errors
    ///
    /// A [`JevException`] whose [`failure`](JevException::failure) says why. Its message never holds
    /// the request's text or TypeSafe's response body.
    pub async fn ask(&self, request: &JevRequest) -> Result<JevAnswers, JevException> {
        let started = Instant::now();
        let result = self.send(request).await;
        let questions = request.question_names();

        match &result {
            Ok(answers) => {
                event::dispatch(JevAsked {
                    model: answers.model().to_owned(),
                    questions,
                    usage: answers.usage(),
                    request_id: answers.request_id().map(str::to_owned),
                    duration: started.elapsed(),
                })
                .await;
            }
            Err(exception) => {
                event::dispatch(JevFailed {
                    model: request.model_or(&self.model).to_owned(),
                    questions,
                    exception: exception.clone(),
                    duration: started.elapsed(),
                })
                .await;
            }
        }

        result
    }

    async fn send(&self, request: &JevRequest) -> Result<JevAnswers, JevException> {
        request.validate()?;
        let key = self.key()?;

        let response = self
            .prepare(client::post(&self.system_one_url), key)
            .json(request.body(&self.model))
            .await
            .map_err(|error| JevException::from_http(&error))?;

        let request_id = response.header(REQUEST_ID_HEADER).map(str::to_owned);
        let raw: RawResponse = response.json().map_err(|_| {
            JevException::new(JevFailure::InvalidResponse, exception::NOT_SYSTEM_ONE)
        })?;

        raw.into_answers(request.questions(), request_id)
    }

    /// The models and aliases the account may use, from TypeSafe's `GET /v1/models`. It asks no
    /// question, which makes it a cheap way to check the key. Retried like [`ask`](Self::ask), and
    /// dispatches no event.
    ///
    /// # Errors
    ///
    /// A [`JevException`], as for [`ask`](Self::ask).
    pub async fn models(&self) -> Result<Vec<JevModel>, JevException> {
        let key = self.key()?;

        let response = self
            .prepare(client::get(&self.models_url), key)
            .await
            .map_err(|error| JevException::from_http(&error))?;

        let raw: RawModels = response.json().map_err(|_| {
            JevException::new(JevFailure::InvalidResponse, exception::NOT_MODEL_LIST)
        })?;

        Ok(raw.models)
    }

    fn key(&self) -> Result<&ApiKey, JevException> {
        self.key.as_ref().map_err(|problem| problem.exception())
    }

    /// Authentication, timeouts and the official SDK's retry policy.
    fn prepare(&self, request: PendingRequest, key: &ApiKey) -> PendingRequest {
        request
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

        let jev = Jev::from_config(&config);

        assert_eq!(jev.system_one_url, "https://jev.example/v1/systemone");
        assert_eq!(jev.models_url, "https://jev.example/v1/models");
    }
}
