//! Fail-closed SSRF regression for the outbound webhook-subscription test
//! endpoint (#4050 — sibling of the workflow-webhook fail-open fixed in #4049).
//!
//! `test_webhook` issues an outbound POST to the stored subscription URL. It
//! guarded that URL with `common::url_validation::validate_external_url`, which
//! only inspects a *literal*-IP host — a webhook URL whose host is an ordinary
//! public-looking *domain* passes that check (it does not resolve). Before the
//! fix the request was then issued to whatever the domain resolved to —
//! including a loopback / private / link-local address (DNS rebinding, or cloud
//! metadata hidden behind a public name) — so the SSRF guard failed OPEN for
//! hostnames.
//!
//! The guard must instead resolve the host and reject it unless *every*
//! resolved address is proven non-loopback, non-private and non-link-local
//! (fail closed), pinning exactly those validated addresses into the client.
//! The resolve-and-validate step is extracted into
//! [`api_server::routes::integrations::webhook::resolve_validated_webhook_addrs`]
//! with an injectable resolver, so these tests exercise the reject path
//! deterministically without live DNS (the `test_webhook` handler itself needs
//! a live DB + RLS connection, so the extracted guard is the hermetic seam).

use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;

use api_server::routes::integrations::webhook::{
    resolve_validated_webhook_addrs, WebhookIpResolver,
};

/// A public-looking domain that "resolves" to IPv4 loopback must be rejected:
/// `validate_external_url` would pass such a URL, so only the resolve-and-
/// validate gate can catch it. Fail closed.
#[tokio::test]
async fn webhook_hostname_resolving_to_loopback_is_rejected() {
    let resolver: WebhookIpResolver =
        Arc::new(|_host: String| Box::pin(async { Ok(vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]) }));

    let result = resolve_validated_webhook_addrs("rebind.example.com", 443, &resolver).await;

    let err = result.expect_err("hostname resolving to loopback must be rejected (fail closed)");
    let msg = err.to_string();
    assert!(
        msg.contains("forbidden network range"),
        "expected a forbidden-range rejection, got: {msg}"
    );
}

/// Companion fail-closed case: a resolver error (DNS failure) must also reject,
/// never return an address to connect to. Proves the guard treats "cannot
/// prove the target is safe" as a rejection rather than letting the request
/// through.
#[tokio::test]
async fn webhook_host_resolution_failure_is_rejected() {
    let resolver: WebhookIpResolver = Arc::new(|_host: String| {
        Box::pin(async { Err(std::io::Error::other("simulated DNS failure")) })
    });

    let result = resolve_validated_webhook_addrs("unresolvable.example.com", 443, &resolver).await;

    result.expect_err("a host that cannot be resolved must be rejected (fail closed)");
}

/// Positive control: a routable public address passes and is returned with the
/// requested port, so the guard does not reject legitimate webhook targets.
#[tokio::test]
async fn webhook_hostname_resolving_to_public_is_allowed() {
    let resolver: WebhookIpResolver = Arc::new(|_host: String| {
        Box::pin(async { Ok(vec![IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))]) })
    });

    let addrs = resolve_validated_webhook_addrs("public.example.com", 8443, &resolver)
        .await
        .expect("a routable public address must be accepted");

    assert_eq!(addrs.len(), 1);
    assert_eq!(addrs[0].port(), 8443);
}
