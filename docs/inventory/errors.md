# Inventory: errors
`/x/` errors carry a stable `code` (api-app-1, `crates/api/src/error_code.rs`): the
playback `reason` when there is one, else the error's kind, with 401 = `login_required`,
429 = `too_many_requests` and refused YouTube cookies = `youtube_session_expired`. The
`error` field keeps its older meanings (a kind on some routes, the message on others).
Piped and `/v1/` bodies have no `code`. The rest of this file describes Piped's errors.

Piped's error body is a single JSON field `error` (String), serialized from an `IStatusCode` impl; status codes come from the impl (`getStatusCode()`), via `ExceptionHandler.handle` (utils/ExceptionHandler.java:16-42).
- Error body field: `error` (String) — utils/resp/SimpleErrorMessage.java:5 (`record SimpleErrorMessage(String error)`); utils/resp/InvalidRequestResponse.java:6 (`public String error`, default `"Invalid request sent."` at line 11).
- 400: `InvalidRequestResponse` (utils/resp/InvalidRequestResponse.java, `getStatusCode()` 400); thrown for unknown service via utils/ExceptionHandler.java:28-33 (`"Invalid parameter provided, unknown service"`).
- 401: `AuthenticationFailureResponse` (`"An invalid Session ID was provided."`), `IncorrectCredentialsResponse` (utils/resp/, phase 4).
- 500: `SimpleErrorMessage` — utils/resp/SimpleErrorMessage.java:9 (`getStatusCode()` returns 500); any other unhandled error.
- (a) video unavailable/private/age-restricted: `ContentNotAvailableException` is returned as-is (utils/ExceptionHandler.java:25) — status code for this case UNVERIFIED (handler-dependent `ErrorResponse(code, content)`, utils/ExceptionHandler.java:53-59).
- (b) not found: UNVERIFIED (no 404 seen in utils/ or server/).
- (c) any other error: 500 via `SimpleErrorMessage` (utils/resp/SimpleErrorMessage.java:9).
- Renard mapping (3.3): invalid video ID → 400, not found → 404, unavailable → 500 (body message = the reason), upstream → 502; body `{"error": <kind>, "message": <text>}` (Piped's body is `{"error": <text>}` only).
