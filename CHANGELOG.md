# Changelog

## 0.2.1

- Licensed under MIT. No code changes.

## 0.2.0

- **Answer helpers:** `ChoiceAnswer::is_confident`, `NoulAnswer::is_true`, and on `ScoreAnswer`,
  `is_confident`, `level`, `label` and `normalized`. `ScoreAnswer` now reads TypeSafe's `legend`.
- **Events:** every `Jev::ask` dispatches `JevAsked` (model, question names, usage, request id,
  duration) or `JevFailed` (model, question names, exception, duration). Neither holds the state.
- **`JevFailure::InsufficientCredits`** for a 402, which isn't retried.
- **`Jev::models`** lists the account's models from `GET /v1/models`, and the **`jev:check`**
  command uses it to check the key and the default model. `Jev::default_model` gives the default.
- **Testing:** `FakeAnswers` answers every question without a set answer, also inside sequences,
  and gives set scores the request's levels. It takes `usage` and `request_id`, and fakes the
  model list. `testing::fake` returns a `JevFake` with `assert_asked`, `assert_not_asked`,
  `assert_asked_times`, `assert_nothing_asked` and `asked`, plus `with`, `prevent_stray_requests`
  and `http`. `testing::MODELS_PATTERN` matches model list requests.
- **Breaking:** `testing::fake` returns `JevFake` instead of `HttpFake`; use `.http()` for the
  HTTP fake. `FakeAnswers::body` is gone, as the body now depends on the request.

## 0.1.1

- The documentation, examples and tests use a neutral case, routing a customer support ticket, instead of
  one app's wording. No change to the API or its behaviour.

## 0.1.0

- `JevServiceProvider` and the `JevConfig` section, read from the official SDK's `TYPESAFE_*` variables.
- `Jev::ask` sends Choice, Noul and Score questions to TypeSafe's System One API through Laravel's HTTP
  client, checks the request against TypeSafe's limits, and checks the answers match the questions.
- `JevOption` turns an enum into a Choice's options and reads the pick back as the enum.
- `JevException` with a `JevFailure` category, status, request id and `Retry-After`. Its message never
  holds the request's text or TypeSafe's response body.
- Retries for timeouts, connection failures, 408, 429 and 5xx, as the official SDK does.
- `testing::fake` and `FakeAnswers` for tests.
