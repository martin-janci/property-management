//! Regression: the integrations `WorkflowExecutor`'s `send_notification` action
//! must NOT report a false success.
//!
//! `execute_send_notification` used to log the recipients and return
//! `{"sent": true}` without ever delivering a push notification. This low-level
//! executor sits *below* api-server and has no notification backend of its own;
//! the optional action callback it fires is only a side-channel ping (it carries
//! the `title` but never actually pushes to a device), so it cannot deliver the
//! notification either. Reporting success here meant a workflow believed users
//! were notified when nothing was sent. This mirrors the `send_email` no-op fixed
//! earlier in the same executor.
//!
//! The fix makes the action fail explicitly with a not-implemented error rather
//! than lie. This test pins that contract: a `send_notification` action must
//! surface an error, never an `Ok` result.

use integrations::workflow_executor::WorkflowExecutor;
use serde_json::json;

#[tokio::test]
async fn send_notification_does_not_report_false_success() {
    let exec = WorkflowExecutor::new(None);
    let config = json!({
        "user_ids": ["11111111-1111-1111-1111-111111111111"],
        "title": "Scheduled rent reminder",
        "body": "Your rent is due.",
    });

    // retry_count = 0 → single attempt, no backoff sleeps.
    let result = exec
        .execute_action("send_notification", &config, &json!({}), 0, 0)
        .await;

    let err = result.expect_err(
        "send_notification has no delivery backend in this executor and must error, not claim \
         success",
    );
    let msg = err.to_string();
    assert!(
        msg.contains("not implemented"),
        "expected a not-implemented error for send_notification, got: {msg}"
    );
}

#[tokio::test]
async fn send_notification_still_validates_config_shape() {
    // A malformed action config must still fail fast with the invalid-config
    // error, not the not-implemented error — i.e. the fix did not swallow the
    // existing validation path.
    let exec = WorkflowExecutor::new(None);
    let config = json!({ "title": "missing user_ids and body" });

    let result = exec
        .execute_action("send_notification", &config, &json!({}), 0, 0)
        .await;

    let err = result.expect_err("malformed send_notification config must error");
    let msg = err.to_string();
    assert!(
        msg.contains("Invalid notification config") || msg.contains("Invalid action configuration"),
        "expected an invalid-config error for malformed send_notification, got: {msg}"
    );
}
