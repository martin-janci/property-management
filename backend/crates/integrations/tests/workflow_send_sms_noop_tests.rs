//! Regression: the integrations `WorkflowExecutor`'s `send_sms` action must NOT
//! report a false success.
//!
//! `execute_send_sms` used to log the recipients and return `{"sent": true}`
//! without ever delivering a message. This low-level executor sits *below*
//! api-server and has no SMS backend of its own — and api-server's own
//! notification layer has no SMS channel either
//! (`NotificationChannel::Sms` maps to an empty channel set: nothing is
//! delivered, zero recipients reported). The optional action callback this
//! executor fires is only a discarded side-channel ping (`let _ = …send()`), so
//! it cannot stand in for real delivery, and when `WORKFLOW_ACTION_CALLBACK_URL`
//! is unset (the default) nothing is sent at all. Reporting success here meant a
//! workflow believed an SMS was sent when nothing was. This mirrors the
//! `send_email` and `send_notification` no-ops fixed earlier in the same
//! executor.
//!
//! The fix makes the action fail explicitly with a not-implemented error rather
//! than lie. This test pins that contract: a `send_sms` action must surface an
//! error, never an `Ok` result.

use integrations::workflow_executor::WorkflowExecutor;
use serde_json::json;

#[tokio::test]
async fn send_sms_does_not_report_false_success() {
    let exec = WorkflowExecutor::new(None);
    let config = json!({
        "phone_numbers": ["+421900000000"],
        "message": "Your rent is due.",
    });

    // retry_count = 0 → single attempt, no backoff sleeps.
    let result = exec
        .execute_action("send_sms", &config, &json!({}), 0, 0)
        .await;

    let err = result.expect_err(
        "send_sms has no delivery backend in this executor and must error, not claim success",
    );
    let msg = err.to_string();
    assert!(
        msg.contains("not implemented"),
        "expected a not-implemented error for send_sms, got: {msg}"
    );
}

#[tokio::test]
async fn send_sms_still_validates_config_shape() {
    // A malformed action config must still fail fast with the invalid-config
    // error, not the not-implemented error — i.e. the fix did not swallow the
    // existing validation path.
    let exec = WorkflowExecutor::new(None);
    let config = json!({ "message": "missing phone_numbers" });

    let result = exec
        .execute_action("send_sms", &config, &json!({}), 0, 0)
        .await;

    let err = result.expect_err("malformed send_sms config must error");
    let msg = err.to_string();
    assert!(
        msg.contains("Invalid SMS config") || msg.contains("Invalid action configuration"),
        "expected an invalid-config error for malformed send_sms, got: {msg}"
    );
}
