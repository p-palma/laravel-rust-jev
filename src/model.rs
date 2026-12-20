use serde::Deserialize;

/// A model or alias the account may use, from TypeSafe's `GET /v1/models`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct JevModel {
    name: String,
    description: String,
    release_date: String,
}

impl JevModel {
    /// The name to pass to [`JevRequest::model`](crate::JevRequest::model) or `TYPESAFE_DEFAULT_MODEL`.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub fn description(&self) -> &str {
        &self.description
    }

    /// The release date, as `YYYY-MM-DD`.
    #[must_use]
    pub fn release_date(&self) -> &str {
        &self.release_date
    }
}

#[derive(Deserialize)]
pub(crate) struct RawModels {
    pub(crate) models: Vec<JevModel>,
}
