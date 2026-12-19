use std::fmt;

use laravel::config::Section;
use laravel::time::ExactDuration;

/// The `jev` configuration section, read from the environment.
///
/// The variable names and defaults are the official Python SDK's (`typesafe-sdk` 0.7.6), so one
/// `.env` serves both.
#[derive(Clone, Section)]
pub struct JevConfig {
    /// The TypeSafe API key. Without it, every call fails with
    /// [`JevFailure::NotConfigured`](crate::JevFailure::NotConfigured) rather than the application
    /// refusing to start, so environments that never call Jev can leave it out.
    #[env("TYPESAFE_API_KEY")]
    pub api_key: Option<String>,

    #[env("TYPESAFE_BASE_URL", default = "https://api.typesafe.ai")]
    pub base_url: String,

    /// The model for requests that don't name one. TypeSafe lists the names at `GET /v1/models`.
    #[env("TYPESAFE_DEFAULT_MODEL", default = "jev-latest")]
    pub model: String,

    /// How long one attempt may take.
    #[env("TYPESAFE_TIMEOUT", seconds, default = 10)]
    pub timeout: ExactDuration,

    /// Retries after the first attempt, for the failures the official SDK retries.
    #[env("TYPESAFE_MAX_RETRIES", default = 2)]
    pub max_retries: u32,

    /// How long all attempts together may take before retrying stops.
    #[env("TYPESAFE_RETRY_TIMEOUT", seconds, default = 30)]
    pub retry_timeout: ExactDuration,
}

impl fmt::Debug for JevConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("JevConfig")
            .field(
                "api_key",
                &self.api_key.as_ref().map(|_| crate::client::REDACTED),
            )
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .field("timeout", &self.timeout)
            .field("max_retries", &self.max_retries)
            .field("retry_timeout", &self.retry_timeout)
            .finish()
    }
}
