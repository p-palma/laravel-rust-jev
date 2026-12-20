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

    /// Whether the confidence reaches `min_confidence`. TypeSafe suggests sending picks below it
    /// for review, or to another model.
    #[must_use]
    pub fn is_confident(&self, min_confidence: f64) -> bool {
        self.confidence >= min_confidence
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

    /// Whether the probability of yes reaches `min_probability`.
    #[must_use]
    pub fn is_true(&self, min_probability: f64) -> bool {
        self.noul >= min_probability
    }
}

/// Jev's rating for a [`Score`](crate::Score).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ScoreAnswer {
    score: f64,
    confidence: f64,
    probabilities: BTreeMap<String, f64>,
    /// Each level's description, keyed like `probabilities`. Only [`label`](Self::label) reads it,
    /// so a response without it is still accepted.
    #[serde(default)]
    legend: BTreeMap<String, Value>,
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

    /// Whether the confidence reaches `min_confidence`. TypeSafe suggests sending ratings below it
    /// for review, or to another model.
    #[must_use]
    pub fn is_confident(&self, min_confidence: f64) -> bool {
        self.confidence >= min_confidence
    }

    /// The probability of a level, counted from 0 in the order the levels were added.
    #[must_use]
    pub fn probability(&self, level: usize) -> Option<f64> {
        self.probabilities.get(&level.to_string()).copied()
    }

    /// The most probable level, counted from 0. Without probabilities, the score rounded to the
    /// nearest level.
    #[must_use]
    pub fn level(&self) -> usize {
        self.probabilities
            .iter()
            .filter_map(|(level, probability)| Some((level.parse::<usize>().ok()?, *probability)))
            .max_by(|(_, left), (_, right)| left.total_cmp(right))
            .map_or_else(|| self.score.round().max(0.0) as usize, |(level, _)| level)
    }

    /// The description of the most probable [`level`](Self::level), as the request gave it.
    #[must_use]
    pub fn label(&self) -> Option<&str> {
        self.legend.get(&self.level().to_string())?.as_str()
    }

    /// The score on a scale from 0, the first level, to 1, the last. A score with one level is 0.
    #[must_use]
    pub fn normalized(&self) -> f64 {
        let last_level = self
            .legend
            .len()
            .max(self.probabilities.len())
            .saturating_sub(1);
        if last_level == 0 {
            return 0.0;
        }
        self.score / last_level as f64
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

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn score(value: Value) -> ScoreAnswer {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn picks_the_most_probable_level_and_its_label() {
        let answer = score(json!({
            "score": 1.6, "confidence": 0.78,
            "legend": { "0": "Calm", "1": "Annoyed", "2": "Angry" },
            "probabilities": { "0": 0.05, "1": 0.3, "2": 0.65 },
        }));

        assert_eq!(answer.level(), 2);
        assert_eq!(answer.label(), Some("Angry"));
        assert_eq!(answer.normalized(), 0.8);
        assert!(answer.is_confident(0.75));
        assert!(!answer.is_confident(0.8));
    }

    #[test]
    fn reads_levels_as_numbers_not_text() {
        let probabilities: serde_json::Map<String, Value> = (0..=10)
            .map(|level| {
                (
                    level.to_string(),
                    json!(if level == 10 { 0.5 } else { 0.05 }),
                )
            })
            .collect();
        let answer =
            score(json!({ "score": 7.25, "confidence": 0.5, "probabilities": probabilities }));

        assert_eq!(answer.level(), 10);
        assert_eq!(answer.label(), None);
    }

    #[test]
    fn rounds_the_score_without_probabilities() {
        let answer = score(json!({ "score": 1.4, "confidence": 0.7, "probabilities": {} }));

        assert_eq!(answer.level(), 1);
        assert_eq!(answer.normalized(), 0.0);
    }

    #[test]
    fn compares_against_thresholds_inclusively() {
        let noul: NoulAnswer = serde_json::from_value(json!({ "noul": 0.8 })).unwrap();
        let choice: ChoiceAnswer = serde_json::from_value(
            json!({ "choice": "billing", "confidence": 0.8, "probabilities": { "billing": 0.8 } }),
        )
        .unwrap();

        assert!(noul.is_true(0.8));
        assert!(!noul.is_true(0.81));
        assert!(choice.is_confident(0.8));
        assert!(!choice.is_confident(0.81));
    }
}
