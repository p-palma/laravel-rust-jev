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
//! let request = JevRequest::text("I was charged twice for my order.").choice(
//!     "team",
//!     Choice::new()
//!         .instructions("Which team should handle the ticket?")
//!         .option("billing", "Payments, invoices and refunds.")
//!         .option("technical", "Bugs, outages and integrations."),
//! );
//!
//! let answers = jev().await?.ask(&request).await?;
//! let for_billing = answers.choice("team").is_some_and(|team| team.choice() == "billing");
//! # Ok(()) }
//! ```
//!
//! Every [`Jev::ask`] dispatches [`JevAsked`] or [`JevFailed`]. [`Jev::models`] and the
//! `jev:check` command check the key without asking anything, and [`testing`] fakes TypeSafe in
//! tests.

mod answer;
mod client;
mod command;
mod config;
mod event;
mod exception;
mod model;
mod provider;
mod question;
pub mod testing;

pub use crate::answer::{ChoiceAnswer, JevAnswers, NoulAnswer, ScoreAnswer, Usage};
pub use crate::client::{Jev, jev};
pub use crate::config::JevConfig;
pub use crate::event::{JevAsked, JevFailed};
pub use crate::exception::{JevException, JevFailure};
pub use crate::model::JevModel;
pub use crate::provider::JevServiceProvider;
pub use crate::question::{Choice, JevOption, JevRequest, Noul, Score};
