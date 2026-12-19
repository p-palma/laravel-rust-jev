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
const STUDENT_TEXT: &str = "A minha morada é Rua das Flores 12";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fit {
    OnTopic,
    OffTopic,
}

impl JevOption for Fit {
    const ALL: &'static [Self] = &[Self::OnTopic, Self::OffTopic];

    fn key(self) -> &'static str {
        match self {
            Self::OnTopic => "on_topic",
            Self::OffTopic => "off_topic",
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

fn fit_request() -> JevRequest {
    JevRequest::text(STUDENT_TEXT).choice(
        "fit",
        Choice::new()
            .instructions("Is the question about the subject?")
            .options(|fit: Fit| match fit {
                Fit::OnTopic => "About chemistry.".to_owned(),
                Fit::OffTopic => "About something else.".to_owned(),
            }),
    )
}

fn sent_body(http: &client::HttpFake) -> Value {
    let [request] = http.sent().try_into().expect("exactly one request");
    request.json().expect("a JSON body")
}

#[laravel::test(app = create)]
async fn sends_the_questions_to_system_one(_app: Application) {
    let http = testing::fake(FakeAnswers::new().choice("fit", "on_topic", 0.93));

    jev().await.unwrap().ask(&fit_request()).await.unwrap();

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
            "state": STUDENT_TEXT,
            "questions": {
                "fit": {
                    "type": "choice",
                    "instructions": "Is the question about the subject?",
                    "criteria": { "on_topic": "About chemistry.", "off_topic": "About something else." },
                },
            },
        })
    );
}

#[laravel::test(app = create)]
async fn keeps_the_options_in_the_order_they_were_added(_app: Application) {
    let http = testing::fake(FakeAnswers::new().choice("fit", "on_topic", 0.93));

    jev().await.unwrap().ask(&fit_request()).await.unwrap();

    let [request] = http.sent().try_into().unwrap();
    let body = String::from_utf8(request.body().to_vec()).unwrap();
    assert!(body.find("on_topic").unwrap() < body.find("off_topic").unwrap());
}

#[laravel::test(app = create)]
async fn reads_a_choice_as_the_enum(_app: Application) {
    let _http = testing::fake(FakeAnswers::new().choice("fit", "off_topic", 0.81));

    let answers = jev().await.unwrap().ask(&fit_request()).await.unwrap();
    let fit = answers.choice("fit").unwrap();

    assert_eq!(fit.option::<Fit>().unwrap(), Fit::OffTopic);
    assert_eq!(fit.choice(), "off_topic");
    assert_eq!(fit.confidence(), 0.81);
    assert_eq!(fit.probability("off_topic"), Some(0.81));
    assert_eq!(answers.model(), "jev-latest");
}

#[laravel::test(app = create)]
async fn asks_nouls_and_scores(_app: Application) {
    let http = testing::fake(FakeAnswers::new().noul("question", 0.97).score(
        "difficulty",
        1.4,
        0.7,
    ));
    let request = JevRequest::json(json!({ "subject": "Química", "question": STUDENT_TEXT }))
        .unwrap()
        .model("jev-1")
        .noul(
            "question",
            Noul::new()
                .instructions("Is it a question?")
                .when_true("It asks something."),
        )
        .score(
            "difficulty",
            Score::new()
                .instructions("How hard is it?")
                .level("Easy")
                .level("Medium")
                .level("Hard"),
        );

    let answers = jev().await.unwrap().ask(&request).await.unwrap();

    assert_eq!(answers.noul("question").unwrap().probability(), 0.97);
    assert_eq!(answers.score("difficulty").unwrap().score(), 1.4);
    assert_eq!(answers.score("difficulty").unwrap().confidence(), 0.7);
    assert!(answers.choice("question").is_none());
    let body = sent_body(&http);
    assert_eq!(body["model"], "jev-1");
    assert_eq!(body["state"]["subject"], "Química");
    assert_eq!(
        body["questions"]["question"]["criteria"],
        json!({ "true": "It asks something." })
    );
    assert_eq!(
        body["questions"]["difficulty"]["criteria"],
        json!(["Easy", "Medium", "Hard"])
    );
}

#[laravel::test(app = create)]
async fn leaves_out_empty_noul_criteria(_app: Application) {
    let http = testing::fake(FakeAnswers::new().noul("question", 0.5));

    let request = JevRequest::text(STUDENT_TEXT).noul("question", Noul::new());
    jev().await.unwrap().ask(&request).await.unwrap();

    assert_eq!(
        sent_body(&http)["questions"]["question"],
        json!({ "type": "noul" })
    );
}

#[laravel::test(app = create)]
async fn reads_usage_and_the_request_id(_app: Application) {
    let body = json!({
        "model": "jev-1.2",
        "answers": { "fit": { "type": "choice", "choice": "on_topic", "confidence": 0.9, "probabilities": { "on_topic": 0.9, "off_topic": 0.1 } } },
        "usage": { "input_tokens": 120, "output_tokens": 12 },
    });
    let _http = client::fake().with(
        SYSTEM_ONE_PATTERN,
        client::response()
            .header("x-typesafe-request-id", "req_123")
            .json(body),
    );

    let answers = jev().await.unwrap().ask(&fit_request()).await.unwrap();

    assert_eq!(answers.model(), "jev-1.2");
    assert_eq!(answers.usage().input_tokens, 120);
    assert_eq!(answers.usage().output_tokens, 12);
    assert_eq!(answers.request_id(), Some("req_123"));
}

#[laravel::test(app = create_with_base_url)]
async fn uses_the_configured_base_url_and_model(_app: Application) {
    let http = testing::fake(FakeAnswers::new().choice("fit", "on_topic", 0.9));

    jev().await.unwrap().ask(&fit_request()).await.unwrap();

    http.assert_sent(|request| request.url() == "https://jev.example/v1/systemone");
    assert_eq!(sent_body(&http)["model"], "jev-2");
}

#[laravel::test(app = create_without_key)]
async fn fails_without_a_key_and_sends_nothing(_app: Application) {
    let http = client::fake();

    let error = jev().await.unwrap().ask(&fit_request()).await.unwrap_err();

    assert_eq!(error.failure(), JevFailure::NotConfigured);
    assert!(error.message().contains("TYPESAFE_API_KEY"));
    http.assert_nothing_sent();
}

#[laravel::test(app = create_with_malformed_key)]
async fn fails_with_a_malformed_key_without_showing_it(_app: Application) {
    let http = client::fake();

    let error = jev().await.unwrap().ask(&fit_request()).await.unwrap_err();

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
        JevRequest::text(STUDENT_TEXT),
        JevRequest::text(STUDENT_TEXT)
            .choice("fit", two_options())
            .noul("fit", Noul::new()),
        JevRequest::text(STUDENT_TEXT).choice("fit", Choice::new()),
        JevRequest::text(STUDENT_TEXT)
            .choice("fit", Choice::new().option("a", "A").bare_option("a")),
        JevRequest::text(STUDENT_TEXT).score("level", Score::new()),
        JevRequest::text(STUDENT_TEXT).score(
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
    let debug = format!("{:?}", fit_request());

    assert!(!debug.contains(STUDENT_TEXT));
    assert!(debug.contains("fit"));
}

#[laravel::test(app = create)]
async fn does_not_retry_an_unauthorized_key(_app: Application) {
    let http = client::fake().with(SYSTEM_ONE_PATTERN, 401);

    let error = jev().await.unwrap().ask(&fit_request()).await.unwrap_err();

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
            .push(FakeAnswers::new().choice("fit", "on_topic", 0.9)),
    );

    let answers = jev().await.unwrap().ask(&fit_request()).await.unwrap();

    assert_eq!(answers.choice("fit").unwrap().choice(), "on_topic");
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

    let error = jev().await.unwrap().ask(&fit_request()).await.unwrap_err();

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

    let error = jev().await.unwrap().ask(&fit_request()).await.unwrap_err();

    assert_eq!(error.failure(), JevFailure::ServerError);
    assert_eq!(error.status(), Some(529));
    http.assert_sent_count(3);
}

#[laravel::test(app = create)]
async fn retries_a_failed_connection(_app: Application) {
    let http = client::fake().with(SYSTEM_ONE_PATTERN, client::failed_connection());

    let error = jev().await.unwrap().ask(&fit_request()).await.unwrap_err();

    assert_eq!(error.failure(), JevFailure::Connection);
    assert!(error.is_retryable());
    http.assert_sent_count(3);
}

#[laravel::test(app = create_without_retries)]
async fn sends_once_when_retries_are_off(_app: Application) {
    let http = client::fake().with(SYSTEM_ONE_PATTERN, 503);

    let error = jev().await.unwrap().ask(&fit_request()).await.unwrap_err();

    assert_eq!(error.failure(), JevFailure::ServerError);
    http.assert_sent_count(1);
}

#[laravel::test(app = create)]
async fn never_copies_a_validation_error_body(_app: Application) {
    let echo = json!({ "detail": [{ "loc": ["body", "state"], "msg": "invalid", "type": "value_error", "input": STUDENT_TEXT }] });
    let _http = client::fake().with(
        SYSTEM_ONE_PATTERN,
        client::response().status(422).json(echo),
    );

    let error = jev().await.unwrap().ask(&fit_request()).await.unwrap_err();

    assert_eq!(error.failure(), JevFailure::Unprocessable);
    assert!(!error.to_string().contains("Rua das Flores"));
    assert!(!format!("{error:?}").contains("Rua das Flores"));
    let laravel_error: laravel::Error = error.into();
    assert!(!format!("{laravel_error:?}").contains("Rua das Flores"));
}

#[laravel::test(app = create)]
async fn rejects_a_response_without_an_answer(_app: Application) {
    let _http = testing::fake(FakeAnswers::new().noul("other", 0.5));

    let error = jev().await.unwrap().ask(&fit_request()).await.unwrap_err();

    assert_eq!(error.failure(), JevFailure::InvalidResponse);
}

#[laravel::test(app = create)]
async fn rejects_an_answer_of_the_wrong_type(_app: Application) {
    let _http = testing::fake(FakeAnswers::new().noul("fit", 0.5));

    let error = jev().await.unwrap().ask(&fit_request()).await.unwrap_err();

    assert_eq!(error.failure(), JevFailure::InvalidResponse);
}

#[laravel::test(app = create)]
async fn rejects_a_pick_that_isnt_an_option(_app: Application) {
    let _http = testing::fake(FakeAnswers::new().choice("fit", "maybe", 0.5));

    let error = jev().await.unwrap().ask(&fit_request()).await.unwrap_err();

    assert_eq!(error.failure(), JevFailure::InvalidResponse);
}

#[laravel::test(app = create)]
async fn rejects_a_body_that_isnt_system_one(_app: Application) {
    let _http = client::fake().with(
        SYSTEM_ONE_PATTERN,
        client::response().json(json!({ "detail": STUDENT_TEXT })),
    );

    let error = jev().await.unwrap().ask(&fit_request()).await.unwrap_err();

    assert_eq!(error.failure(), JevFailure::InvalidResponse);
    assert!(!error.to_string().contains("Rua das Flores"));
}
