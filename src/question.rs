use std::collections::HashSet;
use std::fmt;

use serde::Serialize;
use serde::ser::{SerializeMap, Serializer};
use serde_json::Value;

use crate::exception::{JevException, JevFailure};

/// TypeSafe's limits, from the `ChoiceQuestion` and `ScoreQuestion` schemas in its OpenAPI spec.
const MIN_CHOICE_OPTIONS: usize = 1;
const MAX_CHOICE_OPTIONS: usize = 255;
const MIN_SCORE_LEVELS: usize = 1;
const MAX_SCORE_LEVELS: usize = 10;

const FIELD_TYPE: &str = "type";
const FIELD_INSTRUCTIONS: &str = "instructions";
const FIELD_CRITERIA: &str = "criteria";
const FIELD_TRUE: &str = "true";
const FIELD_FALSE: &str = "false";

/// An enum whose variants are the options of a [`Choice`], so answers come back as the enum.
///
/// ```
/// use laravel_rust_jev::JevOption;
///
/// #[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// enum Team {
///     Billing,
///     Technical,
/// }
///
/// impl JevOption for Team {
///     const ALL: &'static [Self] = &[Self::Billing, Self::Technical];
///
///     fn key(self) -> &'static str {
///         match self {
///             Self::Billing => "billing",
///             Self::Technical => "technical",
///         }
///     }
/// }
/// ```
pub trait JevOption: Copy + 'static {
    /// Every option, in the order Jev sees them.
    const ALL: &'static [Self];

    /// The option's name in the request and in the answer.
    fn key(self) -> &'static str;
}

/// A question that picks one of its options.
#[derive(Debug, Clone, Default)]
pub struct Choice {
    instructions: Option<String>,
    options: Vec<(String, Option<String>)>,
}

impl Choice {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// What Jev should decide, such as "Which team should handle the ticket?".
    #[must_use]
    pub fn instructions(mut self, instructions: impl Into<String>) -> Self {
        self.instructions = Some(instructions.into());
        self
    }

    /// An option and when it applies.
    #[must_use]
    pub fn option(mut self, name: impl Into<String>, description: impl Into<String>) -> Self {
        self.options.push((name.into(), Some(description.into())));
        self
    }

    /// An option Jev reads by its name alone.
    #[must_use]
    pub fn bare_option(mut self, name: impl Into<String>) -> Self {
        self.options.push((name.into(), None));
        self
    }

    /// Every variant of `T` as an option, described by `describe`.
    #[must_use]
    pub fn options<T: JevOption>(mut self, describe: impl Fn(T) -> String) -> Self {
        for option in T::ALL {
            self.options
                .push((option.key().to_owned(), Some(describe(*option))));
        }
        self
    }

    pub(crate) fn has_option(&self, name: &str) -> bool {
        self.options.iter().any(|(option, _)| option == name)
    }
}

/// A yes/no question: the answer is the probability of yes.
#[derive(Debug, Clone, Default)]
pub struct Noul {
    instructions: Option<String>,
    when_true: Option<String>,
    when_false: Option<String>,
}

impl Noul {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The question or statement, such as "The customer needs an answer today.".
    #[must_use]
    pub fn instructions(mut self, instructions: impl Into<String>) -> Self {
        self.instructions = Some(instructions.into());
        self
    }

    /// What counts as yes.
    #[must_use]
    pub fn when_true(mut self, description: impl Into<String>) -> Self {
        self.when_true = Some(description.into());
        self
    }

    /// What counts as no.
    #[must_use]
    pub fn when_false(mut self, description: impl Into<String>) -> Self {
        self.when_false = Some(description.into());
        self
    }
}

/// A question that rates against ordered levels: the first level scores 0.
#[derive(Debug, Clone, Default)]
pub struct Score {
    instructions: Option<String>,
    levels: Vec<String>,
}

impl Score {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// What Jev should rate.
    #[must_use]
    pub fn instructions(mut self, instructions: impl Into<String>) -> Self {
        self.instructions = Some(instructions.into());
        self
    }

    /// The next level, scoring one more than the one before.
    #[must_use]
    pub fn level(mut self, description: impl Into<String>) -> Self {
        self.levels.push(description.into());
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum QuestionKind {
    Choice,
    Noul,
    Score,
}

impl QuestionKind {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Choice => "choice",
            Self::Noul => "noul",
            Self::Score => "score",
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) enum Question {
    Choice(Choice),
    Noul(Noul),
    Score(Score),
}

impl Question {
    pub(crate) fn kind(&self) -> QuestionKind {
        match self {
            Self::Choice(_) => QuestionKind::Choice,
            Self::Noul(_) => QuestionKind::Noul,
            Self::Score(_) => QuestionKind::Score,
        }
    }

    fn validate(&self, name: &str) -> Result<(), JevException> {
        match self {
            Self::Choice(choice) => {
                let count = choice.options.len();
                if !(MIN_CHOICE_OPTIONS..=MAX_CHOICE_OPTIONS).contains(&count) {
                    return Err(invalid(format!(
                        "choice `{name}` has {count} options; TypeSafe takes {MIN_CHOICE_OPTIONS} to {MAX_CHOICE_OPTIONS}"
                    )));
                }
                let mut seen = HashSet::new();
                if let Some((option, _)) = choice
                    .options
                    .iter()
                    .find(|(option, _)| !seen.insert(option.as_str()))
                {
                    return Err(invalid(format!(
                        "choice `{name}` has the option `{option}` twice"
                    )));
                }
            }
            Self::Score(score) => {
                let count = score.levels.len();
                if !(MIN_SCORE_LEVELS..=MAX_SCORE_LEVELS).contains(&count) {
                    return Err(invalid(format!(
                        "score `{name}` has {count} levels; TypeSafe takes {MIN_SCORE_LEVELS} to {MAX_SCORE_LEVELS}"
                    )));
                }
            }
            Self::Noul(_) => {}
        }

        Ok(())
    }
}

impl Serialize for Question {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry(FIELD_TYPE, self.kind().as_str())?;

        match self {
            Self::Choice(choice) => {
                if let Some(instructions) = &choice.instructions {
                    map.serialize_entry(FIELD_INSTRUCTIONS, instructions)?;
                }
                map.serialize_entry(FIELD_CRITERIA, &Ordered(&choice.options))?;
            }
            Self::Noul(noul) => {
                if let Some(instructions) = &noul.instructions {
                    map.serialize_entry(FIELD_INSTRUCTIONS, instructions)?;
                }
                if noul.when_true.is_some() || noul.when_false.is_some() {
                    map.serialize_entry(FIELD_CRITERIA, &NoulCriteria(noul))?;
                }
            }
            Self::Score(score) => {
                if let Some(instructions) = &score.instructions {
                    map.serialize_entry(FIELD_INSTRUCTIONS, instructions)?;
                }
                map.serialize_entry(FIELD_CRITERIA, &score.levels)?;
            }
        }

        map.end()
    }
}

/// Serializes pairs as a JSON object in the order they were added.
struct Ordered<'a, V>(&'a [(String, V)]);

impl<V: Serialize> Serialize for Ordered<'_, V> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (key, value) in self.0 {
            map.serialize_entry(key, value)?;
        }
        map.end()
    }
}

struct NoulCriteria<'a>(&'a Noul);

impl Serialize for NoulCriteria<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        if let Some(description) = &self.0.when_true {
            map.serialize_entry(FIELD_TRUE, description)?;
        }
        if let Some(description) = &self.0.when_false {
            map.serialize_entry(FIELD_FALSE, description)?;
        }
        map.end()
    }
}

/// The content to ask about and the questions, sent with [`Jev::ask`](crate::Jev::ask).
///
/// Its `Debug` output leaves the state out, as it usually holds what a person wrote.
#[derive(Clone)]
pub struct JevRequest {
    state: Value,
    model: Option<String>,
    questions: Vec<(String, Question)>,
}

impl JevRequest {
    /// Ask about a piece of text.
    #[must_use]
    pub fn text(state: impl Into<String>) -> Self {
        Self::with_state(Value::String(state.into()))
    }

    /// Ask about structured content: anything that serializes to a JSON object or array.
    ///
    /// # Errors
    ///
    /// [`JevFailure::InvalidRequest`] when `state` doesn't serialize, or serializes to something
    /// other than an object or an array.
    pub fn json(state: impl Serialize) -> Result<Self, JevException> {
        let state = serde_json::to_value(state)
            .map_err(|_| invalid("the state doesn't serialize to JSON".to_owned()))?;

        if !(state.is_object() || state.is_array()) {
            return Err(invalid(
                "the state must be text, a JSON object or a JSON array".to_owned(),
            ));
        }

        Ok(Self::with_state(state))
    }

    fn with_state(state: Value) -> Self {
        Self {
            state,
            model: None,
            questions: Vec::new(),
        }
    }

    /// Use this model rather than `TYPESAFE_DEFAULT_MODEL`.
    #[must_use]
    pub fn model(mut self, model: impl Into<String>) -> Self {
        self.model = Some(model.into());
        self
    }

    #[must_use]
    pub fn choice(mut self, name: impl Into<String>, choice: Choice) -> Self {
        self.questions.push((name.into(), Question::Choice(choice)));
        self
    }

    #[must_use]
    pub fn noul(mut self, name: impl Into<String>, noul: Noul) -> Self {
        self.questions.push((name.into(), Question::Noul(noul)));
        self
    }

    #[must_use]
    pub fn score(mut self, name: impl Into<String>, score: Score) -> Self {
        self.questions.push((name.into(), Question::Score(score)));
        self
    }

    pub(crate) fn questions(&self) -> &[(String, Question)] {
        &self.questions
    }

    pub(crate) fn question_names(&self) -> Vec<String> {
        self.questions
            .iter()
            .map(|(name, _)| name.clone())
            .collect()
    }

    /// The model this request names, else `default_model`.
    pub(crate) fn model_or<'a>(&'a self, default_model: &'a str) -> &'a str {
        self.model.as_deref().unwrap_or(default_model)
    }

    pub(crate) fn validate(&self) -> Result<(), JevException> {
        if self.questions.is_empty() {
            return Err(invalid("the request has no questions".to_owned()));
        }

        let mut seen = HashSet::new();
        for (name, question) in &self.questions {
            if !seen.insert(name.as_str()) {
                return Err(invalid(format!(
                    "the request has the question `{name}` twice"
                )));
            }
            question.validate(name)?;
        }

        Ok(())
    }

    pub(crate) fn body<'a>(&'a self, default_model: &'a str) -> impl Serialize + 'a {
        Body {
            model: self.model_or(default_model),
            state: &self.state,
            questions: Ordered(&self.questions),
        }
    }
}

impl fmt::Debug for JevRequest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let questions: Vec<(&str, &str)> = self
            .questions
            .iter()
            .map(|(name, question)| (name.as_str(), question.kind().as_str()))
            .collect();

        formatter
            .debug_struct("JevRequest")
            .field("model", &self.model)
            .field("questions", &questions)
            .finish_non_exhaustive()
    }
}

#[derive(Serialize)]
struct Body<'a> {
    model: &'a str,
    state: &'a Value,
    questions: Ordered<'a, Question>,
}

fn invalid(message: String) -> JevException {
    JevException::new(JevFailure::InvalidRequest, message)
}
