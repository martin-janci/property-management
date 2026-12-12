# code-review-api-handlers-signatures-ssrf-signed-doc

**Vector:** security
**Score:** 3
**Source:** code-review-api-handlers-2026-12-12
**Confidence:** medium

## Hypothesis
`store_signed_document` in `backend/servers/api-server/src/routes/signatures.rs` fetches an attacker-controllable `signed_document_url` from an e-signature-provider webhook callback and persists the body as a signed PDF, but its SSRF guard is only the literal-host check in `common::url_validation::validate_external_url`. A public hostname that resolves to a loopback / private / link-local address (e.g. `169.254.169.254`) passes the literal check, and the subsequent bare `reqwest::Client::new().get(signed_url).send()` performs its own DNS lookup, follows redirects, and has no pinning — a classic DNS-rebinding TOCTOU SSRF primitive authenticated as our e-signature provider. The fix is to port the exact fail-closed pattern that landed for the webhook sender in `routes/integrations/webhook/subscriptions.rs:486-570` (PRs #4049/#4050): resolve the host, reject if any resolved address is non-routable, then build the client with `redirect::Policy::none()` and `.resolve_to_addrs(&host, &validated_addrs)`.

## Evidence
- `backend/servers/api-server/src/routes/signatures.rs:1026-1052` — comment `// P1-05 (follow-up): validate the URL before fetching (SSRF)` is followed by only `validate_external_url(signed_url)` and `reqwest::Client::new().get(signed_url).send()`; no resolve-and-pin step, no `redirect::Policy::none()`.
- Sibling webhook sender in `backend/servers/api-server/src/routes/integrations/webhook/subscriptions.rs:486-570` has the full pattern: literal check, `resolve_validated_webhook_addrs`, `redirect::Policy::none()`, `.resolve_to_addrs(&host, &validated_addrs)` — landed in PR #4060 as the fix for PR #4049's fail-open regression.
- `common::url_validation::validate_external_url` short-circuits only on literal-IP hosts; a public DNS name that *resolves* to a forbidden address passes it (see the `resolve_validated_webhook_addrs` comment chain in `subscriptions.rs:508-515`).
- Webhook callback reachability: the `completed` branch of `POST /api/v1/signatures/webhook/{provider}` passes a provider-supplied `signed_document_url` straight into `store_signed_document`; the provider identity is trusted but the URL content is not.

## Files
- `backend/servers/api-server/src/routes/signatures.rs:1038`
- `backend/servers/api-server/src/routes/integrations/webhook/subscriptions.rs:486`

## Dependencies

## Required capabilities
- [x] C1 — Systematic debugging (always tick for bug / revert / risky-churn)
- [ ] C2 — Seed data
- [ ] C3 — Dev instance running (`stack up pm-local …` or `ppt_dev_up` via bridge)
- [ ] C4 — Browser (Chrome MCP / Preview / playwright)  · **local-only**
- [ ] C5 — ADB device (only for mobile-touching plans)  · **local-only**
- [x] C6 — Verification before completion (always tick)
- [ ] C7 — Code-review reception (tick if you expect controversy)

Mode: cloud-ok

## Repro steps
1. Stand up `api-server` locally with a stub DNS resolver that maps `attacker.example.com` → `127.0.0.1:9999`, and run a tiny HTTP server on `127.0.0.1:9999` returning a crafted PDF body.
2. Enroll a signature-request with any provider (e.g. `docusign`) that produces a `signed_url` held in `signature_request.external_reference`.
3. POST the provider webhook to `/api/v1/signatures/webhook/docusign` with body `{ "event": "completed", "signed_document_url": "https://attacker.example.com/pwn.pdf" }` (payload shape per `handle_docusign_webhook`).
4. **Expected:** 400 `SSRF validation rejected signed_url: resolved address is not routable`.
5. **Actual (current `dev`):** request proceeds — `reqwest::Client::new().get(...)` resolves to `127.0.0.1:9999` and fetches the body, which is then written to object storage as the "signed PDF".

## Suggested approach
1. Factor the reusable half of `subscriptions.rs`'s SSRF path into a crate helper. The `resolve_validated_webhook_addrs` fn + `real_webhook_ip_resolver` live in that same file today; move them to `backend/crates/common/src/url_validation/dns_pin.rs` (or similar) so both `subscriptions.rs` and `signatures.rs` call one implementation. Keep the single-caller `MAX_SIGNED_DOC_BYTES`/MIME/magic-byte constants in `signatures.rs`.
2. In `signatures.rs::store_signed_document`, after the existing `validate_external_url(signed_url)?` call and before building the client: parse the URL, extract `host` + `port_or_known_default`, call the shared `resolve_validated_webhook_addrs`, and fail the function with the same `format!("SSRF validation rejected signed_url: {}", e)` shape on error (tracing::warn with provider id + signature_request id).
3. Replace `let client = reqwest::Client::new();` with `reqwest::Client::builder().timeout(60s).redirect(reqwest::redirect::Policy::none()).resolve_to_addrs(&host, &validated_addrs).user_agent("PropertyManagement-ESignatureFetch/1.0").pool_max_idle_per_host(0).build()?`.
4. Keep the existing MIME-allowlist / magic-byte / size-cap checks unchanged — they are defense-in-depth, not a substitute.
5. Add `#[cfg(test)]` unit tests under `routes/integrations/webhook/subscriptions.rs`'s pattern: inject a fake resolver, assert that loopback / link-local / private-range / mixed-result lookups all fail; assert that an all-public set succeeds and the pinned client is built.
6. Add one integration test under `backend/servers/api-server/tests/` that POSTs the `completed` webhook with a `signed_document_url` pointing at a test-controlled host that resolves to `127.0.0.1` via the injected resolver, and asserts 400 + `SSRF validation rejected` in the response body.

## Alternatives considered
- **Block at the egress proxy** — rejected because the server does not yet terminate outbound HTTP through a shared egress proxy, and shipping one is an order of magnitude more work than the sibling pattern; also leaves per-call controls scattered.
- **Allow-list known provider hostnames** — rejected because the `signed_document_url` is per-request and intentionally opaque (presigned S3 / provider CDN); a static allowlist either blocks legitimate rotations or is permissive enough to still allow the SSRF.

## Root-cause trace
1. Symptom: provider-authenticated webhook can trigger an authenticated GET against an attacker-chosen IP (including loopback / 169.254.169.254) whose body is stored as our "signed PDF".
2. ← Immediate cause at `backend/servers/api-server/src/routes/signatures.rs:1046` — `reqwest::Client::new()` performs its own DNS lookup and follows redirects by default; no `resolve_to_addrs` pinning.
3. ← Upstream cause at `signatures.rs:1038` — SSRF gate stops at `validate_external_url` (literal-host only); no resolve-and-validate step.
4. Origin: the P1-05 follow-up comment at `signatures.rs:1034-1037` shipped the literal-only check as "SSRF gate" and was never widened; the DNS-rebinding class remained latent. PR #4049 shipped the same pattern for the webhook sender and was fail-open until PR #4060 — this sibling never got either round.

## Test plan
- [ ] `cargo test -p api-server --test signatures_ssrf -- --nocapture` — unit test with injected resolver asserting loopback / link-local / private resolutions return `SSRF validation rejected`.
- [ ] `cargo test -p api-server --test signatures_webhook_ssrf -- --nocapture` — integration test POSTing `completed` webhook with attacker-mapped host; assert 400 + `SSRF validation rejected`.
- [ ] `cargo test -p api-server` — full crate suite, to make sure refactoring `resolve_validated_webhook_addrs` into `common` keeps the webhook sender green.

## Out of scope
- Introducing an egress proxy or changing the backend's outbound networking stack.
- Rewriting the MIME / magic-byte / size validation; the existing checks are correct defense-in-depth and should remain exactly as they are.
- Changing `validate_external_url` itself — this plan builds on top of it, matching the sibling pattern.

## After-merge
- Move this file to `plans/_archive/code-review-api-handlers-signatures-ssrf-signed-doc.md`
- Mark the matching `backlog.json` row as `status: "done"`
