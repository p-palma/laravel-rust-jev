//! Calls TypeSafe for real. Skipped unless asked for, as it needs a key and is billed:
//!
//! ```text
//! TYPESAFE_API_KEY=... cargo test --test live -- --ignored
//! ```

use laravel::testing::prelude::*;
use laravel_rust_jev::{Choice, JevRequest, JevServiceProvider, Noul, jev};

const API_KEY_VARIABLE: &str = "TYPESAFE_API_KEY";

fn create() -> Application {
    let key = std::env::var(API_KEY_VARIABLE).expect("set TYPESAFE_API_KEY to run the live test");

    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_env(API_KEY_VARIABLE, key)
        .with_providers(|providers| {
            providers.add(JevServiceProvider);
        })
        .create()
}

#[laravel::test(app = create)]
#[ignore = "calls TypeSafe with a real key"]
async fn answers_a_choice_and_a_noul(_app: Application) {
    let request = JevRequest::text("I was charged twice for my order and need a refund.")
        .choice(
            "team",
            Choice::new()
                .instructions("Which team should handle the ticket?")
                .option("billing", "Payments, invoices and refunds.")
                .option("technical", "Bugs, outages and integrations."),
        )
        .noul(
            "refund",
            Noul::new().instructions("The customer asks for a refund."),
        );

    let answers = jev().await.unwrap().ask(&request).await.unwrap();

    assert_eq!(answers.choice("team").unwrap().choice(), "billing");
    assert!(answers.noul("refund").unwrap().probability() > 0.5);
    assert!(answers.usage().input_tokens > 0);
}
