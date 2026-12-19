use std::collections::{BTreeMap, HashMap};

use serde::Deserialize;
use serde_json::Value;

use crate::exception::{JevException, JevFailure};
use crate::question::{JevOption, Question};

const FIELD_TYPE: &str = "type";

/// Jev's pick for a [`Choice`](crate::Choice).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ChoiceAnswer {
    choice: String,
    confidence: f64,
    probabilities: BTreeMap<String, f64>,
}

impl ChoiceAnswer {
    /// The name of the option with the highest probability.
    #[must_use]
    pub fn choice(&self) -> &str {
        &self.choice
    }

    /// Confidence in the pick, from 0 to 1.
    #[must_use]
    pub fn confidence(&self) -> f64 {
        self.confidence
    }

    /// Each option's probability, from 0 to 1, keyed by option name.
    #[must_use]
    pub fn probabilities(&self) -> &BTreeMap<String, f64> {
        &self.probabilities
    }

    #[must_use]
    pub fn probability(&self, option: &str) -> Option<f64> {
        self.probabilities.get(option).copied()
    }

    /// The pick as a variant of `T`.
    ///
    /// # Errors
    ///
    /// [`JevFailure::InvalidResponse`] when the pick isn't one of `T`'s keys, which means the
    /// question wasn't built from `T`.
    pub fn option<T: JevOption>(&self) -> Result<T, JevException> {
        T::ALL
            .iter()
            .copied()
            .find(|option| option.key() == self.choice)
            .ok_or_else(|| {
                JevException::new(
                    JevFailure::InvalidResponse,
                    "Jev's pick isn't one of the enum's options",
                )
            })
    }
}

/// Jev's answer to a [`Noul`](crate::Noul).
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct NoulAnswer {
    noul: f64,
}

impl NoulAnswer {
    /// The probability of yes, from 0 to 1. Near 0.5 means Jev is unsure.
    #[must_use]
    pub fn probability(&self) -> f64 {
        self.noul
    }
}

/// Jev's rating for a [`Score`](crate::Score).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ScoreAnswer {
    score: f64,
    confidence: f64,
    probabilities: BTreeMap<String, f64>,
}

impl ScoreAnswer {
    /// The expected score: the probability-weighted average of the levels, so it can fall between them.
    #[must_use]
    pub fn score(&self) -> f64 {
        self.score
    }

    /// Confidence in the score, from 0 to 1.
    #[must_use]
    pub fn confidence(&self) -> f64 {
        self.confidence
    }

    /// The probability of a level, counted from 0 in the order the levels were added.
    #[must_use]
    pub fn probability(&self, level: usize) -> Option<f64> {
        self.probabilities.get(&level.to_string()).copied()
    }
}

/// Tokens TypeSafe counted for a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
}

#[derive(Debug, Clone, PartialEq)]
enum Answer {
    Choice(ChoiceAnswer),
    Noul(NoulAnswer),
    Score(ScoreAnswer),
}

/// The answers to a [`JevRequest`](crate::JevRequest), by question name.
#[derive(Debug, Clone, PartialEq)]
pub struct JevAnswers {
    model: String,
    answers: HashMap<String, Answer>,
    usage: Usage,
    request_id: Option<String>,
}

impl JevAnswers {
    /// The model that answered, which can differ from the alias that was asked for.
    #[must_use]
    pub fn model(&self) -> &str {
        &self.model
    }

    #[must_use]
    pub fn usage(&self) -> Usage {
        self.usage
    }

    /// TypeSafe's `x-typesafe-request-id` for the request.
    #[must_use]
    pub fn request_id(&self) -> Option<&str> {
        self.request_id.as_deref()
    }

    /// The answer to the choice called `name`, or `None` when the request had no such choice.
    #[must_use]
    pub fn choice(&self, name: &str) -> Option<&ChoiceAnswer> {
        match self.answers.get(name)? {
            Answer::Choice(answer) => Some(answer),
            _ => None,
        }
    }

    /// The answer to the noul called `name`, or `None` when the request had no such noul.
    #[must_use]
    pub fn noul(&self, name: &str) -> Option<&NoulAnswer> {
        match self.answers.get(name)? {
            Answer::Noul(answer) => Some(answer),
            _ => None,
        }
    }

    /// The answer to the score called `name`, or `None` when the request had no such score.
    #[must_use]
    pub fn score(&self, name: &str) -> Option<&ScoreAnswer> {
        match self.answers.get(name)? {
            Answer::Score(answer) => Some(answer),
            _ => None,
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct RawResponse {
    model: String,
    answers: HashMap<String, Value>,
    usage: Usage,
}

impl RawResponse {
    /// Checks every question has an answer of its type, and every pick is one of its choice's options.
    pub(crate) fn into_answers(
        mut self,
        questions: &[(String, Question)],
        request_id: Option<String>,
    ) -> Result<JevAnswers, JevException> {
        let mut answers = HashMap::with_capacity(questions.len());

        for (name, question) in questions {
            let raw = self
                .answers
                .remove(name)
                .ok_or_else(|| invalid_response(format!("TypeSafe sent no answer to `{name}`")))?;

            if raw.get(FIELD_TYPE).and_then(Value::as_str) != Some(question.kind().as_str()) {
                return Err(invalid_response(format!(
                    "TypeSafe's answer to `{name}` isn't a {} answer",
                    question.kind().as_str()
                )));
            }

            let malformed =
                || invalid_response(format!("TypeSafe's answer to `{name}` is malformed"));
            let answer = match question {
                Question::Choice(choice) => {
                    let answer: ChoiceAnswer =
                        serde_json::from_value(raw).map_err(|_| malformed())?;
                    if !choice.has_option(&answer.choice) {
                        return Err(invalid_response(format!(
                            "TypeSafe picked an option that choice `{name}` doesn't have"
                        )));
                    }
                    Answer::Choice(answer)
                }
                Question::Noul(_) => {
                    Answer::Noul(serde_json::from_value(raw).map_err(|_| malformed())?)
                }
                Question::Score(_) => {
                    Answer::Score(serde_json::from_value(raw).map_err(|_| malformed())?)
                }
            };
            answers.insert(name.clone(), answer);
        }

        Ok(JevAnswers {
            model: self.model,
            answers,
            usage: self.usage,
            request_id,
        })
    }
}

fn invalid_response(message: String) -> JevException {
    JevException::new(JevFailure::InvalidResponse, message)
}
