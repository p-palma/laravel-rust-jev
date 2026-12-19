//! TypeSafe's Jev model for Laravel for Rust.
//!
//! Jev answers questions about a piece of content with probabilities rather than generated text:
//! a [`Choice`] picks one of its options, a [`Noul`] gives the probability of yes, and a [`Score`]
//! rates against ordered levels. Requests go to TypeSafe's System One API
//! (`POST /v1/systemone`) through Laravel's HTTP client.
//!
//! ```no_run
//! use laravel_rust_jev::{Choice, JevRequest, jev};
//!
//! # async fn example() -> Result<(), laravel_rust_jev::JevException> {
//! let request = JevRequest::text("Como se calcula a massa molar?").choice(
//!     "fit",
//!     Choice::new()
//!         .instructions("Is the question about the subject?")
//!         .option("on_topic", "The question is about chemistry.")
//!         .option("off_topic", "The question is about something else."),
//! );
//!
//! let answers = jev().await?.ask(&request).await?;
//! let on_topic = answers.choice("fit").is_some_and(|fit| fit.choice() == "on_topic");
//! # Ok(()) }
//! ```

mod answer;
mod client;
mod config;
mod exception;
mod provider;
mod question;
pub mod testing;

pub use crate::answer::{ChoiceAnswer, JevAnswers, NoulAnswer, ScoreAnswer, Usage};
pub use crate::client::{Jev, jev};
pub use crate::config::JevConfig;
pub use crate::exception::{JevException, JevFailure};
pub use crate::provider::JevServiceProvider;
pub use crate::question::{Choice, JevOption, JevRequest, Noul, Score};
