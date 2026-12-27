//! Regression: the integrations `WorkflowExecutor::execute_action` retry
//! wrapper must treat a deterministically-terminal error as *terminal* — it
//! must surface immediately rather than loop through the whole retry budget and
//! sleep through the exponential backoff.
//!
//! `send_email` / `send_notification` / `send_sms` have no delivery backend in
//! this low-level executor (real delivery is api-server's
//! `ActionRegistry`/`EmailService`), so they return
//! [`WorkflowExecutionError::ActionNotImplemented`]. That error is deterministic
//! — it fails identically on every attempt. Before the fix, `execute_action`
//! retried it `retry_count` times with exponential backoff and then wrapped it
//! in `ExecutionFailed("Failed after N retries: …")`, so a misconfigured action
//! would stall for the entire backoff schedule before failing and callers lost
//! the ability to match on the original variant.
//!
//! These tests pin the contract: a terminal error is returned (a) promptly
//! (no backoff sleeps), (b) preserving its original variant (not the
//! exhausted-retries wrapper, not `RetryLimitExceeded`), and (c) as an error,
//! never a false success — i.e. terminal-and-recorded, never looping or
//! dropped.

use integrations::workflow_executor::{WorkflowExecutionError, WorkflowExecutor};
use serde_json::json;
use std::time::{Duration, Instant};

/// A non-trivial retry budget whose backoff would be clearly observable if the
/// wrapper looped: with `retry_delay_seconds = 1` the pre-fix code slept
/// 1s + 2s = 3s across its two retries before failing.
const RETRY_COUNT: i32 = 2;
const RETRY_DELAY_SECONDS: i32 = 1;

#[tokio::test]
async fn send_email_action_not_implemented_is_terminal_and_not_retried() {
    let exec = WorkflowExecutor::new(None);
    let config = json!({
        "to": ["resident@example.com"],
        "subject": "Scheduled rent reminder",
        "body": "Your rent is due.",
    });

    let start = Instant::now();
    let result = exec
        .execute_action(
            "send_email",
            &config,
            &json!({}),
            RETRY_COUNT,
            RETRY_DELAY_SECONDS,
        )
        .await;
    let elapsed = start.elapsed();

    let err = result.expect_err("send_email has no backend here and must error, not claim success");

    // (a) Terminal: it must NOT have slept through the exponential backoff.
    // Pre-fix this took RETRY_DELAY_SECONDS * (2^0 + 2^1) = 3s; post-fix it
    // returns effectively instantly.
    assert!(
        elapsed < Duration::from_secs(1),
        "terminal error must short-circuit the retry loop without backoff sleeps, took {elapsed:?}"
    );

    // (b) The original variant is preserved — not the opaque exhausted-retries
    // wrapper and not RetryLimitExceeded.
    assert!(
        matches!(err, WorkflowExecutionError::ActionNotImplemented(_)),
        "expected the terminal ActionNotImplemented variant to be surfaced directly, got: {err:?}"
    );

    // (c) It is an error (not a dropped / false success) and reads as such.
    assert!(
        err.to_string().contains("not implemented"),
        "expected a not-implemented error, got: {err}"
    );
}

#[tokio::test]
async fn send_notification_action_not_implemented_is_terminal_and_not_retried() {
    let exec = WorkflowExecutor::new(None);
    let config = json!({
        "user_ids": ["00000000-0000-0000-0000-000000000001"],
        "title": "Rent reminder",
        "body": "Your rent is due.",
    });

    let start = Instant::now();
    let result = exec
        .execute_action(
            "send_notification",
            &config,
            &json!({}),
            RETRY_COUNT,
            RETRY_DELAY_SECONDS,
        )
        .await;
    let elapsed = start.elapsed();

    let err = result
        .expect_err("send_notification has no backend here and must error, not claim success");

    assert!(
        elapsed < Duration::from_secs(1),
        "terminal error must short-circuit the retry loop without backoff sleeps, took {elapsed:?}"
    );
    assert!(
        matches!(err, WorkflowExecutionError::ActionNotImplemented(_)),
        "expected the terminal ActionNotImplemented variant to be surfaced directly, got: {err:?}"
    );
    assert!(
        err.to_string().contains("not implemented"),
        "expected a not-implemented error, got: {err}"
    );
}

/// The terminal short-circuit must not swallow the pre-existing config
/// validation: a malformed action config still fails fast (and terminally)
/// with the invalid-config error.
#[tokio::test]
async fn malformed_terminal_action_still_fails_fast_with_invalid_config() {
    let exec = WorkflowExecutor::new(None);
    let config = json!({ "subject": "missing recipients and body" });

    let start = Instant::now();
    let result = exec
        .execute_action(
            "send_email",
            &config,
            &json!({}),
            RETRY_COUNT,
            RETRY_DELAY_SECONDS,
        )
        .await;
    let elapsed = start.elapsed();

    let err = result.expect_err("malformed send_email config must error");

    assert!(
        elapsed < Duration::from_secs(1),
        "invalid-config is terminal and must not be retried through the backoff, took {elapsed:?}"
    );
    assert!(
        matches!(err, WorkflowExecutionError::InvalidConfig(_)),
        "expected the terminal InvalidConfig variant, got: {err:?}"
    );
}
