//! Regression: workflow `call_webhook` actions must not be usable for SSRF
//! (closes the P0 part of #835).
//!
//! `execute_webhook` took the webhook URL straight from (attacker-influenced)
//! workflow config and issued the request without validation, so a workflow
//! could be pointed at `http://169.254.169.254/…` (cloud metadata),
//! `localhost`, or any private/reserved address. The fix runs
//! `common::url_validation::validate_external_url` first and rejects with
//! `InvalidConfig`.
//!
//! These URLs are rejected by the validator *before* any network call, so the
//! test is fast and deterministic.

use integrations::workflow_executor::{WebhookIpResolver, WorkflowExecutor};
use serde_json::json;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;

async fn webhook_is_rejected(url: &str) {
    let exec = WorkflowExecutor::new(None);
    let config = json!({ "url": url, "method": "GET" });
    // retry_count = 0 → single attempt, no backoff sleeps.
    let result = exec
        .execute_action("call_webhook", &config, &json!({}), 0, 0)
        .await;

    let err = result.expect_err(&format!("SSRF URL {url} must be rejected"));
    let msg = err.to_string();
    assert!(
        msg.contains("rejected"),
        "expected a URL-rejection error for {url}, got: {msg}"
    );
}

#[tokio::test]
async fn webhook_to_cloud_metadata_is_rejected() {
    // AWS/GCP link-local metadata endpoint — the canonical SSRF target.
    webhook_is_rejected("http://169.254.169.254/latest/meta-data/").await;
}

#[tokio::test]
async fn webhook_to_loopback_is_rejected() {
    webhook_is_rejected("http://127.0.0.1:8080/internal").await;
}

#[tokio::test]
async fn webhook_to_localhost_is_rejected() {
    webhook_is_rejected("http://localhost/admin").await;
}

#[tokio::test]
async fn webhook_to_private_range_is_rejected() {
    webhook_is_rejected("http://10.0.0.5/").await;
}

#[tokio::test]
async fn webhook_non_http_scheme_is_rejected() {
    webhook_is_rejected("file:///etc/passwd").await;
}

/// Fail-closed regression: the literal-IP cases above are caught by
/// `validate_external_url`, but a webhook URL whose host is an ordinary
/// public-looking *domain* passes that check (it only inspects literal IPs and
/// does not resolve). Before the fix, `execute_webhook` then issued the request
/// to whatever the domain resolved to — including a loopback/private/link-local
/// address (DNS rebinding, or cloud metadata hidden behind a public name) — so
/// the SSRF guard failed OPEN for hostnames. The guard must instead resolve the
/// host and reject it unless *every* resolved address is proven non-loopback,
/// non-private and non-link-local (fail closed).
///
/// The resolver is injected so this exercises the reject path deterministically
/// without live DNS: the attacker domain "resolves" to IPv4 loopback.
#[tokio::test]
async fn webhook_hostname_resolving_to_loopback_is_rejected() {
    let resolver: WebhookIpResolver =
        Arc::new(|_host: String| Box::pin(async { Ok(vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]) }));
    let exec = WorkflowExecutor::with_webhook_ip_resolver(None, resolver);

    // https + a public-looking domain → validate_external_url passes; only the
    // resolve-and-validate gate can reject this.
    let config = json!({ "url": "https://rebind.example.com/internal", "method": "GET" });
    let result = exec
        .execute_action("call_webhook", &config, &json!({}), 0, 0)
        .await;

    let err = result.expect_err("hostname resolving to loopback must be rejected (fail closed)");
    let msg = err.to_string();
    assert!(
        msg.contains("rejected"),
        "expected a URL-rejection error, got: {msg}"
    );
}

/// Companion fail-closed case: a resolver error (DNS failure) must also reject,
/// never issue the request. Proves the guard treats "cannot prove the target is
/// safe" as a rejection rather than letting the request through.
#[tokio::test]
async fn webhook_host_resolution_failure_is_rejected() {
    let resolver: WebhookIpResolver = Arc::new(|_host: String| {
        Box::pin(async {
            Err(std::io::Error::new(
                std::io::ErrorKind::Other,
                "simulated DNS failure",
            ))
        })
    });
    let exec = WorkflowExecutor::with_webhook_ip_resolver(None, resolver);

    let config = json!({ "url": "https://unresolvable.example.com/x", "method": "GET" });
    let result = exec
        .execute_action("call_webhook", &config, &json!({}), 0, 0)
        .await;

    result.expect_err("a host that cannot be resolved must be rejected (fail closed)");
}
