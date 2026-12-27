//! Regression test for the LLM client's external-call retry handling.
//!
//! `LlmConfig::max_retries` was dead config: the client built the limit into
//! every instance but no code path ever retried, so a single transient blip
//! against the provider (a dropped connection, a read timeout, or a 5xx)
//! failed the whole call. This test pins the retry behavior.
//!
//! It drives the public `azure_openai_chat` path because its endpoint is
//! configurable (the OpenAI/Anthropic paths hardcode their URLs), pointing it
//! at a raw-`tokio` HTTP/1.1 mock server (no extra test deps). Loopback traffic
//! bypasses the agent proxy (127.0.0.1 is in NO_PROXY), so the test is
//! hermetic in CI and in the sandbox alike.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use integrations::llm::{ChatCompletionRequest, LlmClient, LlmConfig};

const OK_BODY: &str = r#"{"id":"cmpl-1","model":"gpt-4o","choices":[],"usage":{"prompt_tokens":0,"completion_tokens":0,"total_tokens":0}}"#;

/// Minimal one-connection-per-request HTTP/1.1 mock server backed by a raw
/// `tokio` TCP listener. Each accepted connection is answered with the next
/// scripted failure status; once the script is exhausted it replies 200 OK
/// with a valid chat-completion body. Counts total connections (= attempts).
struct FlakyServer {
    addr: std::net::SocketAddr,
    hits: Arc<AtomicUsize>,
}

impl FlakyServer {
    async fn spawn(fail_statuses: Vec<u16>) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_task = hits.clone();
        let script = Arc::new(Mutex::new(fail_statuses.into_iter()));

        tokio::spawn(async move {
            loop {
                let (mut socket, _) = match listener.accept().await {
                    Ok(pair) => pair,
                    Err(_) => break,
                };
                hits_task.fetch_add(1, Ordering::SeqCst);
                let next = { script.lock().unwrap().next() };
                tokio::spawn(async move {
                    use tokio::io::{AsyncReadExt, AsyncWriteExt};
                    // Drain (and ignore) the request so the client's write side
                    // completes before we respond.
                    let mut buf = [0u8; 4096];
                    let _ = socket.read(&mut buf).await;
                    let response = match next {
                        Some(status) => format!(
                            "HTTP/1.1 {status} Service Unavailable\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
                        ),
                        None => format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{OK_BODY}",
                            OK_BODY.len()
                        ),
                    };
                    let _ = socket.write_all(response.as_bytes()).await;
                    let _ = socket.flush().await;
                });
            }
        });

        Self { addr, hits }
    }

    fn endpoint(&self) -> String {
        format!("http://{}", self.addr)
    }

    fn hits(&self) -> usize {
        self.hits.load(Ordering::SeqCst)
    }
}

fn azure_config(endpoint: String, max_retries: u32) -> LlmConfig {
    LlmConfig {
        openai_api_key: None,
        anthropic_api_key: None,
        anthropic_api_version: "2024-10-22".to_string(),
        azure_openai_endpoint: Some(endpoint),
        azure_openai_api_key: Some("test-key".to_string()),
        azure_openai_deployment: Some("test-deployment".to_string()),
        default_timeout_secs: 5,
        max_retries,
    }
}

fn chat_request() -> ChatCompletionRequest {
    // The request body shape is irrelevant to the retry path.
    ChatCompletionRequest {
        model: "gpt-4o".to_string(),
        messages: vec![],
        temperature: None,
        max_tokens: None,
    }
}

#[tokio::test]
async fn azure_chat_retries_transient_5xx_then_succeeds() {
    // Two 503s, then a success. Without retry the client fails on the first.
    let server = FlakyServer::spawn(vec![503, 503]).await;
    let client = LlmClient::with_config(azure_config(server.endpoint(), 3));

    let result = client.azure_openai_chat(&chat_request()).await;

    assert!(
        result.is_ok(),
        "expected success after retrying transient 5xx, got {:?}",
        result.err()
    );
    assert_eq!(
        server.hits(),
        3,
        "expected 2 failed attempts + 1 success = 3 connections"
    );
}

#[tokio::test]
async fn azure_chat_gives_up_after_max_retries() {
    // Persistent 503 with max_retries=2 => 1 initial + 2 retries = 3 attempts,
    // then the error surfaces instead of looping forever.
    let server = FlakyServer::spawn(vec![503, 503, 503, 503, 503]).await;
    let client = LlmClient::with_config(azure_config(server.endpoint(), 2));

    let result = client.azure_openai_chat(&chat_request()).await;

    assert!(
        result.is_err(),
        "expected failure once retries are exhausted"
    );
    assert_eq!(
        server.hits(),
        3,
        "expected 1 initial attempt + 2 retries = 3 connections"
    );
}

#[tokio::test]
async fn azure_chat_does_not_retry_when_max_retries_zero() {
    // max_retries=0 must disable retrying entirely: a single transient 503 is
    // surfaced after exactly one attempt. Pins the lower bound of the
    // max_retries honoring contract (a `<=` off-by-one in the retry guard would
    // sneak in one extra attempt and regress this to 2 connections).
    let server = FlakyServer::spawn(vec![503]).await;
    let client = LlmClient::with_config(azure_config(server.endpoint(), 0));

    let result = client.azure_openai_chat(&chat_request()).await;

    assert!(
        result.is_err(),
        "expected the transient 503 to surface with retries disabled"
    );
    assert_eq!(
        server.hits(),
        1,
        "max_retries=0 must make exactly one attempt (no retries)"
    );
}

#[tokio::test]
async fn azure_chat_does_not_retry_non_retryable_status() {
    // 429 (rate limited) is deliberately excluded from the retry set — callers
    // translate it into LlmError::RateLimited carrying the provider's
    // retry-after. Even with retries budgeted, a 429 must be surfaced after a
    // single attempt rather than hammering a throttling provider.
    let server = FlakyServer::spawn(vec![429]).await;
    let client = LlmClient::with_config(azure_config(server.endpoint(), 3));

    let result = client.azure_openai_chat(&chat_request()).await;

    assert!(
        result.is_err(),
        "expected the 429 to surface as an error, not be retried"
    );
    assert_eq!(
        server.hits(),
        1,
        "a non-retryable status (429) must not trigger any retry"
    );
}
