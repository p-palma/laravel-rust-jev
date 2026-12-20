//! Fake Jev answers for tests, built on Laravel's HTTP client fake.
//!
//! ```no_run
//! use laravel_rust_jev::testing::{self, FakeAnswers};
//!
//! let jev = testing::fake(FakeAnswers::new().choice("team", "billing", 0.93));
//!
//! // ... exercise the code that asks Jev ...
//!
//! jev.assert_asked(|asked| asked.asks("team") && asked.state_contains("charged twice"));
//! ```

use std::fmt;
use std::marker::PhantomData;

use laravel::http::client::{self, FakeHandler, FakeResponse, HttpFake, Request};
use serde::de::{Deserialize, Deserializer, MapAccess, Visitor};
use serde_json::{Map, Value, json};

use crate::client::SYSTEM_ONE_PATH;
use crate::config::JevConfig;
use crate::exception::REQUEST_ID_HEADER;

/// Matches every System One request, whatever `TYPESAFE_BASE_URL` is.
pub const SYSTEM_ONE_PATTERN: &str = "*/v1/systemone";
/// Matches every model list request, whatever `TYPESAFE_BASE_URL` is.
pub const MODELS_PATTERN: &str = "*/v1/models";

/// The probability and confidence of answers the fake fills in.
const FILLED_CERTAINTY: f64 = 1.0;
const FILLED_UNLIKELY: f64 = 0.0;
/// The score of the first level, which a filled-in score rates.
const FIRST_LEVEL_SCORE: f64 = 0.0;
const FAKE_MODEL_DESCRIPTION: &str = "A fake model for tests.";
const FAKE_MODEL_RELEASE_DATE: &str = "2026-01-01";

const TYPE_CHOICE: &str = "choice";
const TYPE_NOUL: &str = "noul";
const TYPE_SCORE: &str = "score";

/// The answers a fake gives, set answer by answer.
///
/// Every question without an answer set here is answered too: a choice picks its first option, a
/// noul says yes, and a score rates the first level, each with probability and confidence 1. A set
/// score answer gets the request's levels as its legend, so [`ScoreAnswer::label`] works.
///
/// [`ScoreAnswer::label`]: crate::ScoreAnswer::label
///
/// ```no_run
/// use laravel_rust_jev::testing::{self, FakeAnswers};
///
/// let jev = testing::fake(FakeAnswers::new().choice("team", "billing", 0.93).noul("urgent", 0.8));
/// ```
#[derive(Debug, Clone)]
pub struct FakeAnswers {
    model: String,
    answers: Map<String, Value>,
    input_tokens: u64,
    output_tokens: u64,
    request_id: Option<String>,
}

impl Default for FakeAnswers {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeAnswers {
    /// No answers set, from the default model, with no tokens counted.
    #[must_use]
    pub fn new() -> Self {
        Self {
            model: JevConfig::default().model,
            answers: Map::new(),
            input_tokens: 0,
            output_tokens: 0,
            request_id: None,
        }
    }

    /// The model the fake says answered, and lists from `GET /v1/models`.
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
            json!({ "type": TYPE_CHOICE, "choice": choice, "confidence": confidence, "probabilities": { choice: confidence } }),
        );
        self
    }

    /// The noul called `name` answers yes with `probability`.
    #[must_use]
    pub fn noul(mut self, name: &str, probability: f64) -> Self {
        self.answers.insert(
            name.to_owned(),
            json!({ "type": TYPE_NOUL, "noul": probability }),
        );
        self
    }

    /// The score called `name` rates `score` with `confidence`.
    #[must_use]
    pub fn score(mut self, name: &str, score: f64, confidence: f64) -> Self {
        self.answers.insert(
            name.to_owned(),
            json!({ "type": TYPE_SCORE, "score": score, "confidence": confidence, "legend": {}, "probabilities": {} }),
        );
        self
    }

    /// The tokens TypeSafe counted, as [`Usage`](crate::Usage) and [`JevAsked`](crate::JevAsked) report them.
    #[must_use]
    pub fn usage(mut self, input_tokens: u64, output_tokens: u64) -> Self {
        self.input_tokens = input_tokens;
        self.output_tokens = output_tokens;
        self
    }

    /// TypeSafe's `x-typesafe-request-id` on every response.
    #[must_use]
    pub fn request_id(mut self, request_id: impl Into<String>) -> Self {
        self.request_id = Some(request_id.into());
        self
    }

    fn respond(&self, request: &Request) -> FakeResponse {
        let mut answers = self.answers.clone();

        if let Ok(asked) = request.json::<AskedBody>() {
            for (name, question) in asked.questions.0 {
                match answers.get_mut(&name) {
                    Some(answer) => question.fill_legend(answer),
                    None => {
                        if let Some(answer) = question.filled_answer() {
                            answers.insert(name, answer);
                        }
                    }
                }
            }
        }

        self.response(json!({
            "model": self.model,
            "answers": answers,
            "usage": { "input_tokens": self.input_tokens, "output_tokens": self.output_tokens },
        }))
    }

    fn models(&self) -> FakeResponse {
        self.response(json!({
            "models": [{
                "name": self.model,
                "description": FAKE_MODEL_DESCRIPTION,
                "release_date": FAKE_MODEL_RELEASE_DATE,
            }],
        }))
    }

    fn response(&self, body: Value) -> FakeResponse {
        let response = client::response().json(body);
        match &self.request_id {
            Some(request_id) => response.header(REQUEST_ID_HEADER, request_id),
            None => response,
        }
    }
}

/// Answers each System One request, filling in the questions without a set answer.
impl From<FakeAnswers> for FakeHandler {
    fn from(answers: FakeAnswers) -> Self {
        Self::from(move |request: &Request| answers.respond(request))
    }
}

/// Fakes every System One and model list request with `answers`. Keep the returned fake alive for
/// the test: dropping it restores real requests.
#[track_caller]
pub fn fake(answers: FakeAnswers) -> JevFake {
    let models = answers.clone();

    JevFake {
        http: client::fake()
            .with(SYSTEM_ONE_PATTERN, answers)
            .with(MODELS_PATTERN, move |_: &Request| models.models()),
    }
}

/// The fake [`fake`] returns, with assertions about what Jev was asked. Each attempt counts as a
/// request, retries included.
#[must_use = "bind the fake to a name, as in `let jev = testing::fake(..);`, because dropping it restores real requests"]
pub struct JevFake {
    http: HttpFake,
}

impl JevFake {
    /// Fakes other requests in the same test, as Laravel's `HttpFake::with` does.
    pub fn with(self, pattern: &str, fake: impl Into<FakeHandler>) -> Self {
        Self {
            http: self.http.with(pattern, fake),
        }
    }

    /// Fails every request no fake matches, Jev's or not.
    pub fn prevent_stray_requests(self) -> Self {
        Self {
            http: self.http.prevent_stray_requests(),
        }
    }

    /// Laravel's HTTP fake underneath, for its own assertions.
    #[must_use]
    pub fn http(&self) -> &HttpFake {
        &self.http
    }

    /// The System One requests sent, in order.
    #[must_use]
    pub fn asked(&self) -> Vec<Asked> {
        self.http
            .sent()
            .iter()
            .filter(|request| request.url().ends_with(SYSTEM_ONE_PATH))
            .filter_map(|request| request.json::<AskedBody>().ok())
            .map(Asked::from)
            .collect()
    }

    /// Fails unless a System One request matches.
    #[track_caller]
    pub fn assert_asked(&self, matches: impl Fn(&Asked) -> bool) {
        assert!(
            self.asked().iter().any(matches),
            "Jev wasn't asked a matching request"
        );
    }

    /// Fails if any System One request matches.
    #[track_caller]
    pub fn assert_not_asked(&self, matches: impl Fn(&Asked) -> bool) {
        assert!(
            !self.asked().iter().any(matches),
            "Jev was asked a request that shouldn't have been sent"
        );
    }

    /// Fails unless exactly `times` System One requests were sent.
    #[track_caller]
    pub fn assert_asked_times(&self, times: usize) {
        let asked = self.asked().len();
        assert_eq!(asked, times, "Jev was asked {asked} times, not {times}");
    }

    /// Fails if any System One request was sent.
    #[track_caller]
    pub fn assert_nothing_asked(&self) {
        self.assert_asked_times(0);
    }
}

/// A System One request the fake received. Its `Debug` output leaves the state out.
#[derive(Clone)]
pub struct Asked {
    model: String,
    state: Value,
    questions: Vec<String>,
}

impl Asked {
    /// The model the request named.
    #[must_use]
    pub fn model(&self) -> &str {
        &self.model
    }

    /// The content asked about: a JSON string for text, else the object or array.
    #[must_use]
    pub fn state(&self) -> &Value {
        &self.state
    }

    /// Whether the state, as text or as serialized JSON, contains `text`.
    #[must_use]
    pub fn state_contains(&self, text: &str) -> bool {
        match &self.state {
            Value::String(state) => state.contains(text),
            state => state.to_string().contains(text),
        }
    }

    /// Whether the request had a question called `name`.
    #[must_use]
    pub fn asks(&self, name: &str) -> bool {
        self.questions.iter().any(|question| question == name)
    }

    /// The questions' names, in the order they were asked.
    #[must_use]
    pub fn questions(&self) -> &[String] {
        &self.questions
    }
}

impl fmt::Debug for Asked {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Asked")
            .field("model", &self.model)
            .field("questions", &self.questions)
            .finish_non_exhaustive()
    }
}

impl From<AskedBody> for Asked {
    fn from(body: AskedBody) -> Self {
        Self {
            model: body.model,
            state: body.state,
            questions: body.questions.0.into_iter().map(|(name, _)| name).collect(),
        }
    }
}

/// A System One request body, read back in the order it was written.
#[derive(serde::Deserialize)]
struct AskedBody {
    model: String,
    state: Value,
    questions: Ordered<AskedQuestion>,
}

#[derive(serde::Deserialize)]
struct AskedQuestion {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    criteria: Option<Criteria>,
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum Criteria {
    Named(Ordered<Value>),
    Levels(Vec<Value>),
}

impl AskedQuestion {
    fn options(&self) -> Vec<&str> {
        match &self.criteria {
            Some(Criteria::Named(options)) => {
                options.0.iter().map(|(name, _)| name.as_str()).collect()
            }
            _ => Vec::new(),
        }
    }

    fn legend(&self) -> Map<String, Value> {
        match &self.criteria {
            Some(Criteria::Levels(levels)) => levels
                .iter()
                .enumerate()
                .map(|(level, description)| (level.to_string(), description.clone()))
                .collect(),
            _ => Map::new(),
        }
    }

    /// The answer a question without a set one gets: the first option, yes, or the first level.
    fn filled_answer(&self) -> Option<Value> {
        match self.kind.as_str() {
            TYPE_CHOICE => {
                let options = self.options();
                let first = options.first()?;
                Some(json!({
                    "type": TYPE_CHOICE,
                    "choice": first,
                    "confidence": FILLED_CERTAINTY,
                    "probabilities": first_certain(options.iter().map(ToString::to_string)),
                }))
            }
            TYPE_NOUL => Some(json!({ "type": TYPE_NOUL, "noul": FILLED_CERTAINTY })),
            TYPE_SCORE => {
                let legend = self.legend();
                Some(json!({
                    "type": TYPE_SCORE,
                    "score": FIRST_LEVEL_SCORE,
                    "confidence": FILLED_CERTAINTY,
                    "probabilities": first_certain(legend.keys().cloned()),
                    "legend": legend,
                }))
            }
            _ => None,
        }
    }

    /// Gives a set score answer without a legend the request's levels.
    fn fill_legend(&self, answer: &mut Value) {
        if self.kind != TYPE_SCORE {
            return;
        }
        if let Some(legend) = answer.get_mut("legend")
            && legend.as_object().is_some_and(Map::is_empty)
        {
            *legend = Value::Object(self.legend());
        }
    }
}

/// Probability 1 for the first key and 0 for the rest.
fn first_certain(keys: impl Iterator<Item = String>) -> Map<String, Value> {
    keys.enumerate()
        .map(|(index, key)| {
            let probability = if index == 0 {
                FILLED_CERTAINTY
            } else {
                FILLED_UNLIKELY
            };
            (key, json!(probability))
        })
        .collect()
}

/// A JSON object's entries in the order they were written; `serde_json::Map` sorts them.
struct Ordered<V>(Vec<(String, V)>);

impl<'de, V: Deserialize<'de>> Deserialize<'de> for Ordered<V> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct OrderedVisitor<V>(PhantomData<V>);

        impl<'de, V: Deserialize<'de>> Visitor<'de> for OrderedVisitor<V> {
            type Value = Ordered<V>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a JSON object")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut entries = Vec::with_capacity(map.size_hint().unwrap_or_default());
                while let Some(entry) = map.next_entry()? {
                    entries.push(entry);
                }
                Ok(Ordered(entries))
            }
        }

        deserializer.deserialize_map(OrderedVisitor(PhantomData))
    }
}
