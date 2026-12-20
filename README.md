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
laravel-rust-jev = { git = "https://github.com/p-palma/laravel-rust-jev", tag = "v0.1.1" }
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

## Errors and retries

Every failure is a `JevException`. Its `failure()` is a `JevFailure`: `NotConfigured`,
`InvalidRequest`, `BadRequest`, `Unauthorized`, `Forbidden`, `NotFound`, `Unprocessable`,
`RateLimited`, `ServerError`, `UnexpectedStatus`, `Timeout`, `Connection` or `InvalidResponse`. It
also carries the HTTP status, TypeSafe's request id and how long TypeSafe asked callers to wait.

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
- `Debug` output never shows the API key, and `JevRequest`'s leaves the state out.
- The crate logs nothing. Laravel's HTTP client logs the method, the URL without credentials, the
  status and the duration at `debug` level.

What TypeSafe does with the content is between you and TypeSafe: check its terms and sign a data
processing agreement before sending anyone's personal data.

## Testing

`testing::fake` fakes every System One request; `FakeAnswers` builds the body:

```rust
use laravel_rust_jev::testing::{self, FakeAnswers};

let http = testing::fake(FakeAnswers::new().choice("team", "billing", 0.93));

// ... exercise the code that asks Jev ...

http.assert_sent_count(1);
```

For failures and sequences, use Laravel's fake with `testing::SYSTEM_ONE_PATTERN`:

```rust
let http = client::fake().with(
    testing::SYSTEM_ONE_PATTERN,
    client::sequence().push(429).push(FakeAnswers::new().noul("urgent", 0.9)),
);
```

The crate's own tests never touch the network. One live test calls TypeSafe with a real key and only
runs when asked for:

```sh
TYPESAFE_API_KEY=... cargo test --test live -- --ignored
```
