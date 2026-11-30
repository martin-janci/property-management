//! Regression: the integrations `WorkflowExecutor`'s `send_email` action must
//! NOT report a false success.
//!
//! `execute_send_email` used to log the recipients and return
//! `{"sent": true}` without ever delivering a message. This low-level executor
//! sits *below* api-server, so it cannot reach the shared `EmailService` (the
//! production workflow path delivers through
//! `api_server::services::actions::EmailActionExecutor` instead). Reporting
//! success here meant a workflow believed an email was sent when nothing was.
//!
//! The fix makes the action fail explicitly with a not-implemented error rather
//! than lie. This test pins that contract: a `send_email` action must surface an
//! error, never an `Ok` result.

use integrations::workflow_executor::WorkflowExecutor;
use serde_json::json;

#[tokio::test]
async fn send_email_does_not_report_false_success() {
    let exec = WorkflowExecutor::new(None);
    let config = json!({
        "to": ["resident@example.com"],
        "subject": "Scheduled rent reminder",
        "body": "Your rent is due.",
    });

    // retry_count = 0 → single attempt, no backoff sleeps.
    let result = exec
        .execute_action("send_email", &config, &json!({}), 0, 0)
        .await;

    let err = result.expect_err(
        "send_email has no delivery backend in this executor and must error, not claim success",
    );
    let msg = err.to_string();
    assert!(
        msg.contains("not implemented"),
        "expected a not-implemented error for send_email, got: {msg}"
    );
}

#[tokio::test]
async fn send_email_still_validates_config_shape() {
    // A malformed action config must still fail fast with the invalid-config
    // error, not the not-implemented error — i.e. the fix did not swallow the
    // existing validation path.
    let exec = WorkflowExecutor::new(None);
    let config = json!({ "subject": "missing recipients and body" });

    let result = exec
        .execute_action("send_email", &config, &json!({}), 0, 0)
        .await;

    let err = result.expect_err("malformed send_email config must error");
    let msg = err.to_string();
    assert!(
        msg.contains("Invalid email config") || msg.contains("Invalid action configuration"),
        "expected an invalid-config error for malformed send_email, got: {msg}"
    );
}
