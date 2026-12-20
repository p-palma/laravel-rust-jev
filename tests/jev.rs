use std::time::Duration;

use laravel::foundation::ApplicationBuilder;
use laravel::http::Method;
use laravel::http::client;
use laravel::testing::prelude::*;
use laravel_rust_jev::testing::{self, FakeAnswers, SYSTEM_ONE_PATTERN};
use laravel_rust_jev::{
    Choice, JevFailure, JevOption, JevRequest, JevServiceProvider, Noul, Score, jev,
};
use serde_json::{Value, json};

const KEY: &str = "sk-test-key";
// A support ticket holding personal data, which must never reach an error message or `Debug` output.
const PRIVATE_TEXT: &str =
    "I was charged twice for my order. Please send the refund to 12 Example Street.";
const PRIVATE_ADDRESS: &str = "12 Example Street";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Team {
    Billing,
    Technical,
}

impl JevOption for Team {
    const ALL: &'static [Self] = &[Self::Billing, Self::Technical];

    fn key(self) -> &'static str {
        match self {
            Self::Billing => "billing",
            Self::Technical => "technical",
        }
    }
}

fn configure() -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([("TYPESAFE_API_KEY", KEY)])
        .with_providers(|providers| {
            providers.add(JevServiceProvider);
        })
}

fn create() -> Application {
    configure().create()
}

fn create_without_retries() -> Application {
    configure().with_env("TYPESAFE_MAX_RETRIES", "0").create()
}

fn create_without_key() -> Application {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(JevServiceProvider);
        })
        .create()
}

fn create_with_malformed_key() -> Application {
    configure()
        .with_env("TYPESAFE_API_KEY", "sk with spaces")
        .create()
}

fn create_with_base_url() -> Application {
    configure()
        .with_envs([
            ("TYPESAFE_BASE_URL", "https://jev.example/"),
            ("TYPESAFE_DEFAULT_MODEL", "jev-2"),
        ])
        .create()
}

fn create_without_provider() -> Application {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .create()
}

fn team_request() -> JevRequest {
    JevRequest::text(PRIVATE_TEXT).choice(
        "team",
        Choice::new()
            .instructions("Which team should handle the ticket?")
            .options(|team: Team| match team {
                Team::Billing => "Payments, invoices and refunds.".to_owned(),
                Team::Technical => "Bugs, outages and integrations.".to_owned(),
            }),
    )
}

fn sent_body(http: &client::HttpFake) -> Value {
    let [request] = http.sent().try_into().expect("exactly one request");
    request.json().expect("a JSON body")
}

#[laravel::test(app = create)]
async fn sends_the_questions_to_system_one(_app: Application) {
    let http = testing::fake(FakeAnswers::new().choice("team", "billing", 0.93));

    jev().await.unwrap().ask(&team_request()).await.unwrap();

    http.assert_sent(|request| {
        request.method() == Method::POST
            && request.url() == "https://api.typesafe.ai/v1/systemone"
            && request.has_header("authorization", &format!("Bearer {KEY}"))
            && request.has_header("accept", "application/json")
    });
    assert_eq!(
        sent_body(&http),
        json!({
            "model": "jev-latest",
            "state": PRIVATE_TEXT,
            "questions": {
                "team": {
                    "type": "choice",
                    "instructions": "Which team should handle the ticket?",
                    "criteria": {
                        "billing": "Payments, invoices and refunds.",
                        "technical": "Bugs, outages and integrations.",
                    },
                },
            },
        })
    );
}

#[laravel::test(app = create)]
async fn keeps_the_options_in_the_order_they_were_added(_app: Application) {
    let http = testing::fake(FakeAnswers::new().choice("team", "billing", 0.93));

    jev().await.unwrap().ask(&team_request()).await.unwrap();

    let [request] = http.sent().try_into().unwrap();
    let body = String::from_utf8(request.body().to_vec()).unwrap();
    assert!(body.find("billing").unwrap() < body.find("technical").unwrap());
}

#[laravel::test(app = create)]
async fn reads_a_choice_as_the_enum(_app: Application) {
    let _http = testing::fake(FakeAnswers::new().choice("team", "technical", 0.81));

    let answers = jev().await.unwrap().ask(&team_request()).await.unwrap();
    let team = answers.choice("team").unwrap();

    assert_eq!(team.option::<Team>().unwrap(), Team::Technical);
    assert_eq!(team.choice(), "technical");
    assert_eq!(team.confidence(), 0.81);
    assert_eq!(team.probability("technical"), Some(0.81));
    assert_eq!(answers.model(), "jev-latest");
}

#[laravel::test(app = create)]
async fn asks_nouls_and_scores(_app: Application) {
    let http = testing::fake(FakeAnswers::new().noul("urgent", 0.97).score(
        "frustration",
        1.4,
        0.7,
    ));
    let request = JevRequest::json(json!({ "channel": "email", "message": PRIVATE_TEXT }))
        .unwrap()
        .model("jev-1")
        .noul(
            "urgent",
            Noul::new()
                .instructions("Is it urgent?")
                .when_true("The customer needs an answer today."),
        )
        .score(
            "frustration",
            Score::new()
                .instructions("How frustrated is the customer?")
                .level("Calm")
                .level("Annoyed")
                .level("Angry"),
        );

    let answers = jev().await.unwrap().ask(&request).await.unwrap();

    assert_eq!(answers.noul("urgent").unwrap().probability(), 0.97);
    assert_eq!(answers.score("frustration").unwrap().score(), 1.4);
    assert_eq!(answers.score("frustration").unwrap().confidence(), 0.7);
    assert!(answers.choice("urgent").is_none());
    let body = sent_body(&http);
    assert_eq!(body["model"], "jev-1");
    assert_eq!(body["state"]["channel"], "email");
    assert_eq!(
        body["questions"]["urgent"]["criteria"],
        json!({ "true": "The customer needs an answer today." })
    );
    assert_eq!(
        body["questions"]["frustration"]["criteria"],
        json!(["Calm", "Annoyed", "Angry"])
    );
}

#[laravel::test(app = create)]
async fn leaves_out_empty_noul_criteria(_app: Application) {
    let http = testing::fake(FakeAnswers::new().noul("urgent", 0.5));

    let request = JevRequest::text(PRIVATE_TEXT).noul("urgent", Noul::new());
    jev().await.unwrap().ask(&request).await.unwrap();

    assert_eq!(
        sent_body(&http)["questions"]["urgent"],
        json!({ "type": "noul" })
    );
}

#[laravel::test(app = create)]
async fn reads_usage_and_the_request_id(_app: Application) {
    let body = json!({
        "model": "jev-1.2",
        "answers": { "team": { "type": "choice", "choice": "billing", "confidence": 0.9, "probabilities": { "billing": 0.9, "technical": 0.1 } } },
        "usage": { "input_tokens": 120, "output_tokens": 12 },
    });
    let _http = client::fake().with(
        SYSTEM_ONE_PATTERN,
        client::response()
            .header("x-typesafe-request-id", "req_123")
            .json(body),
    );

    let answers = jev().await.unwrap().ask(&team_request()).await.unwrap();

    assert_eq!(answers.model(), "jev-1.2");
    assert_eq!(answers.usage().input_tokens, 120);
    assert_eq!(answers.usage().output_tokens, 12);
    assert_eq!(answers.request_id(), Some("req_123"));
}

#[laravel::test(app = create_with_base_url)]
async fn uses_the_configured_base_url_and_model(_app: Application) {
    let http = testing::fake(FakeAnswers::new().choice("team", "billing", 0.9));

    jev().await.unwrap().ask(&team_request()).await.unwrap();

    http.assert_sent(|request| request.url() == "https://jev.example/v1/systemone");
    assert_eq!(sent_body(&http)["model"], "jev-2");
}

#[laravel::test(app = create_without_key)]
async fn fails_without_a_key_and_sends_nothing(_app: Application) {
    let http = client::fake();

    let error = jev().await.unwrap().ask(&team_request()).await.unwrap_err();

    assert_eq!(error.failure(), JevFailure::NotConfigured);
    assert!(error.message().contains("TYPESAFE_API_KEY"));
    http.assert_nothing_sent();
}

#[laravel::test(app = create_with_malformed_key)]
async fn fails_with_a_malformed_key_without_showing_it(_app: Application) {
    let http = client::fake();

    let error = jev().await.unwrap().ask(&team_request()).await.unwrap_err();

    assert_eq!(error.failure(), JevFailure::NotConfigured);
    assert!(!error.to_string().contains("with spaces"));
    assert!(!format!("{error:?}").contains("with spaces"));
    http.assert_nothing_sent();
}

#[laravel::test(app = create_without_provider)]
async fn fails_when_the_provider_isnt_registered(_app: Application) {
    let error = jev().await.unwrap_err();

    assert_eq!(error.failure(), JevFailure::NotConfigured);
}

#[laravel::test(app = create)]
async fn rejects_invalid_requests_before_sending(_app: Application) {
    let http = client::fake();
    let jev = jev().await.unwrap();
    let two_options = || Choice::new().option("a", "A").option("b", "B");
    let invalid = [
        JevRequest::text(PRIVATE_TEXT),
        JevRequest::text(PRIVATE_TEXT)
            .choice("team", two_options())
            .noul("team", Noul::new()),
        JevRequest::text(PRIVATE_TEXT).choice("team", Choice::new()),
        JevRequest::text(PRIVATE_TEXT)
            .choice("team", Choice::new().option("a", "A").bare_option("a")),
        JevRequest::text(PRIVATE_TEXT).score("level", Score::new()),
        JevRequest::text(PRIVATE_TEXT).score(
            "level",
            (0..11).fold(Score::new(), |score, level| score.level(level.to_string())),
        ),
    ];

    for request in &invalid {
        let error = jev.ask(request).await.unwrap_err();
        assert_eq!(error.failure(), JevFailure::InvalidRequest, "{error}");
    }
    http.assert_nothing_sent();
}

#[laravel::test]
async fn rejects_state_that_isnt_an_object_or_array() {
    for state in [json!(42), json!(null), json!("text"), json!(true)] {
        let error = JevRequest::json(state).unwrap_err();
        assert_eq!(error.failure(), JevFailure::InvalidRequest);
    }
    assert!(JevRequest::json(json!(["a", "b"])).is_ok());
}

#[laravel::test]
async fn debug_output_leaves_the_state_out() {
    let debug = format!("{:?}", team_request());

    assert!(!debug.contains(PRIVATE_ADDRESS));
    assert!(debug.contains("team"));
}

#[laravel::test(app = create)]
async fn does_not_retry_an_unauthorized_key(_app: Application) {
    let http = client::fake().with(SYSTEM_ONE_PATTERN, 401);

    let error = jev().await.unwrap().ask(&team_request()).await.unwrap_err();

    assert_eq!(error.failure(), JevFailure::Unauthorized);
    assert_eq!(error.status(), Some(401));
    assert!(!error.is_retryable());
    http.assert_sent_count(1);
}

#[laravel::test(app = create)]
async fn retries_a_rate_limit_then_succeeds(_app: Application) {
    let http = client::fake().with(
        SYSTEM_ONE_PATTERN,
        client::sequence()
            .push(429)
            .push(FakeAnswers::new().choice("team", "billing", 0.9)),
    );

    let answers = jev().await.unwrap().ask(&team_request()).await.unwrap();

    assert_eq!(answers.choice("team").unwrap().choice(), "billing");
    http.assert_sent_count(2);
}

#[laravel::test(app = create)]
async fn gives_up_after_the_retries_and_keeps_retry_after(_app: Application) {
    let http = client::fake().with(
        SYSTEM_ONE_PATTERN,
        client::response()
            .status(429)
            .header("retry-after-ms", "1500")
            .header("x-typesafe-request-id", "req_429"),
    );

    let error = jev().await.unwrap().ask(&team_request()).await.unwrap_err();

    assert_eq!(error.failure(), JevFailure::RateLimited);
    assert_eq!(error.retry_after(), Some(Duration::from_millis(1500)));
    assert_eq!(error.request_id(), Some("req_429"));
    assert!(error.message().contains("req_429"));
    assert!(error.is_retryable());
    http.assert_sent_count(3);
}

#[laravel::test(app = create)]
async fn retries_an_overloaded_server(_app: Application) {
    let http = client::fake().with(SYSTEM_ONE_PATTERN, 529);

    let error = jev().await.unwrap().ask(&team_request()).await.unwrap_err();

    assert_eq!(error.failure(), JevFailure::ServerError);
    assert_eq!(error.status(), Some(529));
    http.assert_sent_count(3);
}

#[laravel::test(app = create)]
async fn retries_a_failed_connection(_app: Application) {
    let http = client::fake().with(SYSTEM_ONE_PATTERN, client::failed_connection());

    let error = jev().await.unwrap().ask(&team_request()).await.unwrap_err();

    assert_eq!(error.failure(), JevFailure::Connection);
    assert!(error.is_retryable());
    http.assert_sent_count(3);
}

#[laravel::test(app = create_without_retries)]
async fn sends_once_when_retries_are_off(_app: Application) {
    let http = client::fake().with(SYSTEM_ONE_PATTERN, 503);

    let error = jev().await.unwrap().ask(&team_request()).await.unwrap_err();

    assert_eq!(error.failure(), JevFailure::ServerError);
    http.assert_sent_count(1);
}

#[laravel::test(app = create)]
async fn never_copies_a_validation_error_body(_app: Application) {
    let echo = json!({ "detail": [{ "loc": ["body", "state"], "msg": "invalid", "type": "value_error", "input": PRIVATE_TEXT }] });
    let _http = client::fake().with(
        SYSTEM_ONE_PATTERN,
        client::response().status(422).json(echo),
    );

    let error = jev().await.unwrap().ask(&team_request()).await.unwrap_err();

    assert_eq!(error.failure(), JevFailure::Unprocessable);
    assert!(!error.to_string().contains(PRIVATE_ADDRESS));
    assert!(!format!("{error:?}").contains(PRIVATE_ADDRESS));
    let laravel_error: laravel::Error = error.into();
    assert!(!format!("{laravel_error:?}").contains(PRIVATE_ADDRESS));
}

#[laravel::test(app = create)]
async fn rejects_a_response_without_an_answer(_app: Application) {
    let _http = testing::fake(FakeAnswers::new().noul("other", 0.5));

    let error = jev().await.unwrap().ask(&team_request()).await.unwrap_err();

    assert_eq!(error.failure(), JevFailure::InvalidResponse);
}

#[laravel::test(app = create)]
async fn rejects_an_answer_of_the_wrong_type(_app: Application) {
    let _http = testing::fake(FakeAnswers::new().noul("team", 0.5));

    let error = jev().await.unwrap().ask(&team_request()).await.unwrap_err();

    assert_eq!(error.failure(), JevFailure::InvalidResponse);
}

#[laravel::test(app = create)]
async fn rejects_a_pick_that_isnt_an_option(_app: Application) {
    let _http = testing::fake(FakeAnswers::new().choice("team", "maybe", 0.5));

    let error = jev().await.unwrap().ask(&team_request()).await.unwrap_err();

    assert_eq!(error.failure(), JevFailure::InvalidResponse);
}

#[laravel::test(app = create)]
async fn rejects_a_body_that_isnt_system_one(_app: Application) {
    let _http = client::fake().with(
        SYSTEM_ONE_PATTERN,
        client::response().json(json!({ "detail": PRIVATE_TEXT })),
    );

    let error = jev().await.unwrap().ask(&team_request()).await.unwrap_err();

    assert_eq!(error.failure(), JevFailure::InvalidResponse);
    assert!(!error.to_string().contains(PRIVATE_ADDRESS));
}
