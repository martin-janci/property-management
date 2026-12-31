//! Regression test for the LLM retry-exhaustion structured log (data-quality
//! follow-up to #4292's `max_retries` cap).
//!
//! When the retry budget is spent and the final attempt still fails with a
//! retryable error, `send_with_retry` must emit a single structured
//! `tracing` event recording the final-attempt failure plus the retry count,
//! so a later aggregation job can surface tenant-level retry hotspots. Before
//! the fix the exhaustion path returned silently and no such record existed;
//! this test fails without the log and passes with it.
//!
//! Like `llm_retry.rs`, it drives the public `azure_openai_chat` path against a
//! raw-`tokio` HTTP/1.1 mock server (loopback bypasses the agent proxy, so the
//! test is hermetic). A thread-local capturing subscriber collects the emitted
//! events; `#[tokio::test]` runs on a single thread, so the event emitted on
//! the test task is visible to the capture.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use integrations::llm::{ChatCompletionRequest, LlmClient, LlmConfig};
use tracing::field::{Field, Visit};
use tracing::Level;
use tracing_subscriber::layer::{Context, Layer};
use tracing_subscriber::prelude::*;

const OK_BODY: &str = r#"{"id":"cmpl-1","model":"gpt-4o","choices":[],"usage":{"prompt_tokens":0,"completion_tokens":0,"total_tokens":0}}"#;

/// One captured tracing event: its level, message, and stringified fields.
#[derive(Clone, Debug)]
struct CapturedEvent {
    level: Level,
    message: String,
    fields: HashMap<String, String>,
}

#[derive(Default)]
struct Captured {
    events: Vec<CapturedEvent>,
}

struct CaptureLayer(Arc<Mutex<Captured>>);

struct FieldVisitor {
    message: String,
    fields: HashMap<String, String>,
}

impl Visit for FieldVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        let rendered = format!("{value:?}");
        if field.name() == "message" {
            self.message = rendered;
        } else {
            self.fields.insert(field.name().to_string(), rendered);
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.message = value.to_string();
        } else {
            self.fields
                .insert(field.name().to_string(), value.to_string());
        }
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.fields
            .insert(field.name().to_string(), value.to_string());
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.fields
            .insert(field.name().to_string(), value.to_string());
    }
}

impl<S: tracing::Subscriber> Layer<S> for CaptureLayer {
    fn on_event(&self, event: &tracing::Event<'_>, _ctx: Context<'_, S>) {
        let mut visitor = FieldVisitor {
            message: String::new(),
            fields: HashMap::new(),
        };
        event.record(&mut visitor);
        self.0.lock().unwrap().events.push(CapturedEvent {
            level: *event.metadata().level(),
            message: visitor.message,
            fields: visitor.fields,
        });
    }
}

/// Minimal one-connection-per-request HTTP/1.1 mock server (mirrors
/// `llm_retry.rs`). Replies with the next scripted failure status; once the
/// script is exhausted it replies 200 OK. Counts connections (= attempts).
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
    ChatCompletionRequest {
        model: "gpt-4o".to_string(),
        messages: vec![],
        temperature: None,
        max_tokens: None,
    }
}

#[tokio::test]
async fn exhausted_retries_emit_structured_log() {
    // Persistent 503 with max_retries=2 => 1 initial + 2 retries = 3 attempts,
    // then the budget is spent on a still-retryable status => the exhaustion
    // log must fire exactly once with the final status + retry count.
    let captured = Arc::new(Mutex::new(Captured::default()));
    let subscriber = tracing_subscriber::registry().with(CaptureLayer(captured.clone()));
    let _guard = tracing::subscriber::set_default(subscriber);

    let server = FlakyServer::spawn(vec![503, 503, 503, 503, 503]).await;
    let client = LlmClient::with_config(azure_config(server.endpoint(), 2));

    let result = client.azure_openai_chat(&chat_request()).await;
    assert!(result.is_err(), "persistent 503 must surface as an error");
    assert_eq!(
        server.hits(),
        3,
        "1 initial attempt + 2 retries = 3 connections"
    );

    let events = captured.lock().unwrap().events.clone();
    let exhaustion: Vec<&CapturedEvent> = events
        .iter()
        .filter(|e| e.fields.get("outcome").map(String::as_str) == Some("retries_exhausted"))
        .collect();

    assert_eq!(
        exhaustion.len(),
        1,
        "exactly one retry-exhaustion record expected, got {}: {events:?}",
        exhaustion.len()
    );

    let event = exhaustion[0];
    assert_eq!(
        event.level,
        Level::WARN,
        "exhaustion must be logged at WARN"
    );
    assert!(
        event.message.contains("exhausted its retry budget"),
        "human-readable message must name the exhaustion cause: {:?}",
        event.message
    );
    assert_eq!(
        event.fields.get("retry_count").map(String::as_str),
        Some("2"),
        "retry_count must record the retries actually burned: {:?}",
        event.fields
    );
    assert_eq!(
        event.fields.get("max_retries").map(String::as_str),
        Some("2"),
        "max_retries cap must be recorded: {:?}",
        event.fields
    );
    assert_eq!(
        event.fields.get("final_status").map(String::as_str),
        Some("503"),
        "the final-attempt failing status must be recorded: {:?}",
        event.fields
    );
    assert_eq!(
        event.fields.get("provider").map(String::as_str),
        Some("azure_openai"),
        "provider label must be recorded for per-provider aggregation: {:?}",
        event.fields
    );
}

#[tokio::test]
async fn successful_call_emits_no_exhaustion_log() {
    // Two 503s then a 200 OK: the retry budget is NOT exhausted (the call
    // ultimately succeeds), so no exhaustion record may be emitted.
    let captured = Arc::new(Mutex::new(Captured::default()));
    let subscriber = tracing_subscriber::registry().with(CaptureLayer(captured.clone()));
    let _guard = tracing::subscriber::set_default(subscriber);

    let server = FlakyServer::spawn(vec![503, 503]).await;
    let client = LlmClient::with_config(azure_config(server.endpoint(), 3));

    let result = client.azure_openai_chat(&chat_request()).await;
    assert!(
        result.is_ok(),
        "expected success after transient 5xx retries"
    );

    let events = captured.lock().unwrap().events.clone();
    let exhaustion = events
        .iter()
        .filter(|e| e.fields.get("outcome").map(String::as_str) == Some("retries_exhausted"))
        .count();
    assert_eq!(
        exhaustion, 0,
        "a call that recovers must not log retry exhaustion: {events:?}"
    );
}
