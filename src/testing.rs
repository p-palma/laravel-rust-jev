//! Fake Jev answers for tests, built on Laravel's HTTP client fake.

use laravel::http::client::{self, FakeHandler, HttpFake};
use serde_json::{Map, Value, json};

use crate::config::JevConfig;

/// Matches every System One request, whatever `TYPESAFE_BASE_URL` is.
pub const SYSTEM_ONE_PATTERN: &str = "*/v1/systemone";

/// A System One response body to fake, built answer by answer.
///
/// ```no_run
/// use laravel_rust_jev::testing::{self, FakeAnswers};
///
/// let http = testing::fake(FakeAnswers::new().choice("fit", "on_topic", 0.93).noul("question", 0.8));
/// ```
#[derive(Debug, Clone)]
pub struct FakeAnswers {
    model: String,
    answers: Map<String, Value>,
}

impl Default for FakeAnswers {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeAnswers {
    /// No answers yet, from the default model.
    #[must_use]
    pub fn new() -> Self {
        Self {
            model: JevConfig::default().model,
            answers: Map::new(),
        }
    }

    /// The model the fake says answered.
    #[must_use]
    pub fn model(mut self, model: impl Into<String>) -> Self {
        self.model = model.into();
        self
    }

    /// The choice called `name` picks `choice` with `confidence`, which is also its probability.
    #[must_use]
    pub fn choice(mut self, name: &str, choice: &str, confidence: f64) -> Self {
        self.answers.insert(
            name.to_owned(),
            json!({ "type": "choice", "choice": choice, "confidence": confidence, "probabilities": { choice: confidence } }),
        );
        self
    }

    /// The noul called `name` answers yes with `probability`.
    #[must_use]
    pub fn noul(mut self, name: &str, probability: f64) -> Self {
        self.answers.insert(
            name.to_owned(),
            json!({ "type": "noul", "noul": probability }),
        );
        self
    }

    /// The score called `name` rates `score` with `confidence`.
    #[must_use]
    pub fn score(mut self, name: &str, score: f64, confidence: f64) -> Self {
        self.answers.insert(
            name.to_owned(),
            json!({ "type": "score", "score": score, "confidence": confidence, "legend": {}, "probabilities": {} }),
        );
        self
    }

    /// The response body.
    #[must_use]
    pub fn body(&self) -> Value {
        json!({
            "model": self.model,
            "answers": self.answers,
            "usage": { "input_tokens": 0, "output_tokens": 0 },
        })
    }
}

impl From<FakeAnswers> for FakeHandler {
    fn from(answers: FakeAnswers) -> Self {
        client::response().json(answers.body()).into()
    }
}

/// Fakes every System One request with `answers`. Keep the returned fake alive for the test.
#[track_caller]
pub fn fake(answers: FakeAnswers) -> HttpFake {
    client::fake().with(SYSTEM_ONE_PATTERN, answers)
}
