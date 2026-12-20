//! Events dispatched after every [`Jev::ask`](crate::Jev::ask), for recording usage and failures.
//!
//! Neither event holds the state or the questions' text, only the questions' names. Listeners run
//! before `ask` returns, so mark slow ones as queued. A failing listener is reported through
//! Laravel's error handler and never changes what `ask` returns.

use std::time::Duration;

use crate::answer::Usage;
use crate::exception::JevException;

/// Jev answered a request.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct JevAsked {
    /// The model that answered, which can differ from the alias that was asked for.
    pub model: String,
    /// The questions' names, in the order they were asked.
    pub questions: Vec<String>,
    pub usage: Usage,
    /// TypeSafe's `x-typesafe-request-id`.
    pub request_id: Option<String>,
    /// How long the call took, retries included.
    pub duration: Duration,
}

/// A request to Jev failed, for any reason, including before anything was sent.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct JevFailed {
    /// The model that was asked for.
    pub model: String,
    /// The questions' names, in the order they were asked.
    pub questions: Vec<String>,
    /// The failure `ask` returned.
    pub exception: JevException,
    /// How long the call took, retries included.
    pub duration: Duration,
}

pub(crate) async fn dispatch<E: Send + Sync + 'static>(event: E) {
    if let Err(error) = laravel::event::dispatch(event).await {
        laravel::report(error);
    }
}
