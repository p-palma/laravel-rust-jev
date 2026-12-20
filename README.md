# laravel-rust-jev

TypeSafe's **Jev** model for [Laravel for Rust](https://github.com/laravel/rust-framework) 0.4.

Jev answers questions about a piece of content with probabilities, not generated text, which suits
classifying: which team should handle a support ticket, is it urgent, how frustrated is the
customer. This
crate wraps TypeSafe's System One API (`POST /v1/systemone`) with typed questions and answers,
Laravel configuration and Laravel's HTTP client, so the framework's fakes work in tests.

It isn't an official TypeSafe SDK. It follows TypeSafe's
[OpenAPI spec](https://api.typesafe.ai/openapi.json) and its official
[Python SDK](https://github.com/typesafe-ai/typesafe-sdk-python) (`typesafe-sdk` 0.7.6) for the
request shape, error categories, retry policy and configuration names.

## Install

The repository is private for now, so depend on it by git tag:

```toml
[dependencies]
laravel-rust-jev = { git = "https://github.com/p-palma/laravel-rust-jev", tag = "v0.2.1" }
```

Register the provider in `src/app.rs`:

```rust
use laravel_rust_jev::JevServiceProvider;

Application::configure().with_providers(|providers| {
    providers.add(JevServiceProvider);
});
```

## Configuration

| Variable | Default | Use |
| --- | --- | --- |
| `TYPESAFE_API_KEY` | none | The API key. Without it, calls fail with `JevFailure::NotConfigured` and the app still starts. |
| `TYPESAFE_BASE_URL` | `https://api.typesafe.ai` | The API's address. |
| `TYPESAFE_DEFAULT_MODEL` | `jev-latest` | The model for requests that don't name one. |
| `TYPESAFE_TIMEOUT` | `10` | Seconds one attempt may take. |
| `TYPESAFE_MAX_RETRIES` | `2` | Retries after the first attempt. |
| `TYPESAFE_RETRY_TIMEOUT` | `30` | Seconds all attempts together may take. |

## Asking

```rust
use laravel_rust_jev::{Choice, JevRequest, Noul, Score, jev};

let request = JevRequest::text(ticket)
    .choice(
        "team",
        Choice::new()
            .instructions("Which team should handle the ticket?")
            .option("billing", "Payments, invoices and refunds.")
            .option("technical", "Bugs, outages and integrations."),
    )
    .noul("urgent", Noul::new().instructions("The customer needs an answer today."))
    .score("frustration", Score::new().level("Calm").level("Annoyed").level("Angry"));

let answers = jev().await?.ask(&request).await?;

answers.choice("team").map(|team| team.choice());        // "billing"
answers.noul("urgent").map(|noul| noul.probability());    // 0.97
answers.score("frustration").map(|score| score.score()); // 1.4
```

- **Choice** picks one of 1 to 255 options. Implement `JevOption` on an enum, build the question
  with `Choice::options::<T>`, and read the answer with `ChoiceAnswer::option::<T>()`.
- **Noul** gives the probability of yes. `when_true` and `when_false` say what counts as each.
- **Score** rates against 1 to 10 ordered levels; the first scores 0. The score is an expected value,
  so it can fall between levels.
- **State** is text (`JevRequest::text`) or anything that serializes to a JSON object or array
  (`JevRequest::json`).

The request is checked before anything is sent: at least one question, no repeated names, and
TypeSafe's limits on options and levels. The response is checked too: every question needs an
answer of its own type, and a choice's pick must be one of its options.

Not supported yet: box questions, which locate things in images, and instructions or criteria
given as JSON objects rather than text.

### Reading answers

TypeSafe suggests sending uncertain answers for review, or to another model. Each answer can say
whether it clears a threshold you choose:

```rust
let team = answers.choice("team").expect("asked above");

if team.is_confident(0.8) {
    route_to(team.option::<Team>()?);
} else {
    ask_a_person();
}
```

- `ChoiceAnswer`: `choice()`, `option::<T>()`, `confidence()`, `is_confident(min)`, and each
  option's `probability(name)`.
- `NoulAnswer`: `probability()` of yes, and `is_true(min)`.
- `ScoreAnswer`: `score()`, `confidence()`, `is_confident(min)`, the most probable `level()`, its
  `label()` as the request described it, `normalized()` from 0 to 1, and each level's
  `probability(level)`.

## Checking the key

`Jev::models()` lists the models the account may use, from `GET /v1/models`, without asking a
question. The `jev:check` command, registered with the provider, uses it to check the key and the
default model:

```sh
laravel jev:check
```

It prints the models, and exits with 1 when TypeSafe refuses the key or doesn't list
`TYPESAFE_DEFAULT_MODEL`.

## Events

Every `ask` dispatches one event through Laravel's events, so listeners can record usage or alert
on failures:

- `JevAsked`: the model that answered, the questions' names, the `Usage`, TypeSafe's request id and
  how long the call took.
- `JevFailed`: the model asked for, the questions' names, the `JevException` and how long the call
  took. It's dispatched for every failure, including a missing key or an invalid request.

Neither holds the state or the questions' text. Listeners run before `ask` returns, so make slow
ones queued; a failing listener is reported through Laravel's error handler and doesn't change what
`ask` returns. `models()` dispatches nothing.

## Errors and retries

Every failure is a `JevException`. Its `failure()` is a `JevFailure`: `NotConfigured`,
`InvalidRequest`, `BadRequest`, `Unauthorized`, `InsufficientCredits`, `Forbidden`, `NotFound`,
`Unprocessable`, `RateLimited`, `ServerError`, `UnexpectedStatus`, `Timeout`, `Connection` or
`InvalidResponse`. It also carries the HTTP status, TypeSafe's request id and how long TypeSafe
asked callers to wait.

`InsufficientCredits` stands for a 402. TypeSafe's spec doesn't list that status; it's mapped in
case TypeSafe sends it, as Laravel's AI SDK does for every provider, and it isn't retried.

Timeouts, connection failures, 408, 429 and 5xx (including 529 Overloaded) are retried, as the
official SDK does: up to `TYPESAFE_MAX_RETRIES` times, waiting 0.5 s and doubling after each
attempt, within `TYPESAFE_RETRY_TIMEOUT`. Unlike the SDK, the wait has no jitter, and only a 429 or
503's `Retry-After` header (in seconds or as a date) lengthens it, because Laravel's HTTP client
reads only that one. `retry-after-ms` is kept on the exception, for queuing the work for later.

## Privacy

The state is usually what a person wrote, so the crate keeps it out of everything it produces:

- Exception messages are written by the crate, capped at 200 characters, and never copy the
  request or TypeSafe's response body. TypeSafe's validation errors can quote the text that was
  sent, so their bodies are dropped.
- `Debug` output never shows the API key, and `JevRequest`'s and `testing::Asked`'s leave the
  state out.
- The events carry the questions' names, never the state or the questions' text.
- The crate logs nothing. Laravel's HTTP client logs the method, the URL without credentials, the
  status and the duration at `debug` level.

What TypeSafe does with the content is between you and TypeSafe: check its terms and sign a data
processing agreement before sending anyone's personal data.

## Testing

`testing::fake` fakes every System One and model list request. Set the answers your test cares
about with `FakeAnswers`; it answers every other question too: a choice picks its first option, a
noul says yes and a score rates the first level, each with probability and confidence 1.

```rust
use laravel_rust_jev::testing::{self, FakeAnswers};

let jev = testing::fake(
    FakeAnswers::new()
        .choice("team", "billing", 0.93)
        .usage(120, 12)
        .request_id("req_test"),
);

// ... exercise the code that asks Jev ...

jev.assert_asked(|asked| asked.asks("team") && asked.state_contains("charged twice"));
jev.assert_not_asked(|asked| asked.asks("urgent"));
jev.assert_asked_times(1);
```

`assert_nothing_asked()` and `asked()` are there too, and every attempt counts, retries included.
The fake leaves other HTTP requests alone: add fakes for them with `.with(pattern, handler)`, or
fail every unmatched request with `.prevent_stray_requests()`. `.http()` gives Laravel's HTTP fake
underneath.

For failures and sequences, use Laravel's fake with `testing::SYSTEM_ONE_PATTERN` or
`testing::MODELS_PATTERN`. `FakeAnswers` fills in answers there as well:

```rust
let http = client::fake().with(
    testing::SYSTEM_ONE_PATTERN,
    client::sequence().push(429).push(FakeAnswers::new().noul("urgent", 0.9)),
);
```

To check the events, use Laravel's `event::fake()` with `JevAsked` and `JevFailed`.

The crate's own tests never touch the network. One live test calls TypeSafe with a real key and only
runs when asked for:

```sh
TYPESAFE_API_KEY=... cargo test --test live -- --ignored
```

## Licence

MIT, see [LICENSE](LICENSE). This crate is not affiliated with or endorsed by TypeSafe.
