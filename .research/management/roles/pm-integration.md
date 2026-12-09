# pm-integration — role analysis

_Last ran: 2026-12-08_

## Focus area
Voice OAuth and webhook contracts (Alexa/Google), RLS release discipline on integration paths, CI gating of client regeneration

## Summary
The voice OAuth handlers have improved security and error mapping (#890, #2769, #2794, #3925, RFC 6749 errors). But `oauth.rs` still never calls `guard.release()` on its RLS guards, which is what #4010 targets, and the utoipa annotations don't match the real responses. I could not confirm #4010's diff or #4026's contents because `gh` failed (GraphQL blocked in this session), and I did not read the TypeSpec generators, `services/oauth.rs`, or `routes/integrations/`.

## Findings
- `voice_webhooks/handlers.rs` already centralises acquire, process and `release().await` in `run_voice_command`, so release runs on every path there. The webhook ingest side looks consistent.
- `voice_webhooks/oauth.rs` has two RLS acquire sites: the `exchange` device upsert and the `refresh` token update. Both rely on guard `Drop`. `handlers.rs` documents that `Drop` cannot await and only logs a warning. This is the gap #4010 should close, and both sites need an explicit `release()` on success and on the error branch after acquire.
- The contract does not match the spec. The `exchange` and `refresh` utoipa annotations list only 400/401/403/404/429/500. Code also returns 503 `OAUTH_NOT_CONFIGURED` on both endpoints and 503 `temporarily_unavailable` from the RFC 6749 §5.2 mapping. The upstream-failure body is `{error, error_description}`, not the `ErrorResponse` envelope. The refresh annotation lists 500 for exactly the cases that now return 400 `invalid_grant`. Generated clients (`@ppt/api-client`, Kotlin) will not model these bodies.
- Rate limiting is per-process (`InProcessRateLimiter`, 10 per 15 minutes per user). With more than one api-server replica or a blue/green overlap, the effective cap is multiplied by the replica count. This is acceptable as abuse throttling but not as an upstream-quota guarantee.
- On refresh, if the provider rotates the refresh token and the later `update_voice_device_tokens` fails (500 `TOKEN_UPDATE_FAILED`), the new token pair is lost and the old refresh token may already be invalid. There is no retry and no compensating path. Exchange is idempotent via the upsert, but `device_id` is regenerated per call and ignored on conflict, so that is fine.
- Other integration risks from the 2026-11-29 run stay unverified: `API_BASE_URL` fail-closed (documented in `backend/CLAUDE.md`, so that docs gap is closed), the pre-#3900 placeholder-domain webhook URLs, and the reality-server to PM-API client timeout/retry policy.

## Risks
- **medium · high** — OAuth linking handlers hold RLS connections on `Drop` only (#4010 not merged), so a tenant context could leak or a connection could be held under pool pressure on error paths.
  _Mitigation:_ Merge #4010 with a test per exit path, and apply the `run_voice_command` release pattern to `oauth.rs`.
- **high · medium** — The OpenAPI spec for voice OAuth omits the 503 and RFC 6749 body shapes, so regenerated TS and Kotlin clients mis-handle error responses.
  _Mitigation:_ Add 400/503 and the `OAuthError` body to the utoipa annotations, then regenerate clients.
- **high · medium** — Dev CI is wedged by cargo-deny (#4026), so api-validation and client-regeneration gates cannot confirm that any contract fix, including the voice OAuth annotation change, is drift-free.
  _Mitigation:_ Unblock #4026 first (bump or ignore the serde_json advisories, replace the yanked pin-project-lite) and decouple the api-validation job from cargo-deny.
- **low · medium** — A refresh-token rotation can be lost when the DB write fails after the provider call succeeds, which silently unlinks the device.
  _Mitigation:_ Retry the DB write once, and on persistent failure return 503 and log a reconcile marker.
- **medium · low** — The per-process rate limiter is bypassed by multiple replicas or blue/green overlap, which weakens upstream-quota protection.
  _Mitigation:_ Move the limiter to the Redis sliding window if it is meant to protect upstream quota.

## Next actions
- [high] Review #4010 to confirm `guard.release().await` runs on every `oauth.rs` path (exchange upsert, refresh update) and has path-level tests. _(dep: none)_
- [high] Unblock dev CI by resolving the cargo-deny failures in #4026 (serde_json advisories, yanked pin-project-lite). _(dep: none)_
- [medium] Update the utoipa responses for `/webhooks/voice/oauth/exchange` and `/refresh` (400 `OAuthError`, 503), then regenerate the TypeSpec/OpenAPI and TS/Kotlin clients. _(dep: Unblock dev CI by resolving the cargo-deny failures in #4026)_
- [medium] Verify the reality-server to PM-API client has explicit timeouts and retries, and that the #3907 graceful-fail path returns 503. _(dep: none)_
- [medium] Audit `portal_connection` rows for webhook URLs created before #3900 on the placeholder domain and report the count. _(dep: none)_

## Decisions needed
- Should the voice OAuth per-user rate limit move from the in-process map to Redis so it holds across replicas? — owner: pm-backend
- Should refresh-token DB-write failure trigger a retry or a reconcile path? — owner: pm-tech-lead
- Should api-validation be decoupled from cargo-deny so contract checks run when dependency advisories fail? — owner: pm-devops
