# Changelog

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
