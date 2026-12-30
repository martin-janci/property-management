//! Regression test for the LLM document-generation paths treating an empty
//! provider response as success.
//!
//! `LlmClient::generate_lease` and `generate_listing_description` extracted the
//! completion text with `response.choices.first().map(...).unwrap_or_default()`.
//! A provider can legitimately answer HTTP 200 with an empty `choices` array
//! (content-filter block, truncated/streamed-away response) or a choice whose
//! content is blank. The `unwrap_or_default()` laundered that into an empty
//! `String`, which the docgen paths then returned as a *successful* but blank
//! lease document / listing description — a silent data-integrity hole (a blank
//! lease agreement persisted as if it were real). The fix surfaces an empty
//! completion as `LlmError::InvalidResponse`.
//!
//! Like `llm_retry.rs`, the test drives the public `azure_openai_chat`-backed
//! paths because the Azure endpoint is configurable (OpenAI/Anthropic hardcode
//! their URLs), pointing it at a raw-`tokio` HTTP/1.1 mock server (no extra test
//! deps). Loopback traffic bypasses the agent proxy (127.0.0.1 is in NO_PROXY),
//! so the test is hermetic in CI and in the sandbox alike.

use integrations::llm::{
    LeaseGenerationInput, ListingDescriptionInput, LlmClient, LlmConfig, LlmError,
};
use uuid::Uuid;

/// A 200 OK chat-completion body with an empty `choices` array — exactly the
/// "empty response" a provider can return.
const EMPTY_CHOICES_BODY: &str = r#"{"id":"cmpl-1","model":"gpt-4o","choices":[],"usage":{"prompt_tokens":5,"completion_tokens":0,"total_tokens":5}}"#;

/// Minimal one-shot HTTP/1.1 mock server backed by a raw `tokio` TCP listener.
/// Every accepted connection is answered 200 OK with [`EMPTY_CHOICES_BODY`].
struct EmptyServer {
    addr: std::net::SocketAddr,
}

impl EmptyServer {
    async fn spawn() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        tokio::spawn(async move {
            loop {
                let (mut socket, _) = match listener.accept().await {
                    Ok(pair) => pair,
                    Err(_) => break,
                };
                tokio::spawn(async move {
                    use tokio::io::{AsyncReadExt, AsyncWriteExt};
                    let mut buf = [0u8; 4096];
                    let _ = socket.read(&mut buf).await;
                    let response = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{EMPTY_CHOICES_BODY}",
                        EMPTY_CHOICES_BODY.len()
                    );
                    let _ = socket.write_all(response.as_bytes()).await;
                    let _ = socket.flush().await;
                });
            }
        });

        Self { addr }
    }

    fn endpoint(&self) -> String {
        format!("http://{}", self.addr)
    }
}

fn azure_config(endpoint: String) -> LlmConfig {
    LlmConfig {
        openai_api_key: None,
        anthropic_api_key: None,
        anthropic_api_version: "2024-10-22".to_string(),
        azure_openai_endpoint: Some(endpoint),
        azure_openai_api_key: Some("test-key".to_string()),
        azure_openai_deployment: Some("test-deployment".to_string()),
        default_timeout_secs: 5,
        max_retries: 0,
    }
}

fn lease_input() -> LeaseGenerationInput {
    LeaseGenerationInput {
        unit_id: Uuid::nil(),
        landlord_name: "Landlord".to_string(),
        landlord_address: None,
        tenant_name: "Tenant".to_string(),
        tenant_email: "tenant@example.com".to_string(),
        tenant_phone: None,
        start_date: "2026-01-01".to_string(),
        end_date: "2027-01-01".to_string(),
        monthly_rent: 1000.0,
        security_deposit: 2000.0,
        currency: "EUR".to_string(),
        additional_terms: None,
        include_pet_clause: false,
        include_parking: false,
        jurisdiction: Some("SK".to_string()),
    }
}

fn listing_input() -> ListingDescriptionInput {
    ListingDescriptionInput {
        property_type: "apartment".to_string(),
        transaction_type: "rent".to_string(),
        size_sqm: Some(65.0),
        rooms: Some(3),
        bathrooms: Some(1),
        floor: Some(2),
        total_floors: Some(5),
        features: vec!["balcony".to_string()],
        city: "Bratislava".to_string(),
        district: None,
        nearby_amenities: None,
        price: 950.0,
        currency: "EUR".to_string(),
        language: "en".to_string(),
        style: None,
        max_length: Some(200),
    }
}

#[tokio::test]
async fn generate_lease_rejects_empty_completion() {
    let server = EmptyServer::spawn().await;
    let client = LlmClient::with_config(azure_config(server.endpoint()));

    let result = client
        .generate_lease(
            "azure_openai",
            "gpt-4o",
            "system prompt",
            &lease_input(),
            "en",
        )
        .await;

    assert!(
        matches!(result, Err(LlmError::InvalidResponse(_))),
        "an empty LLM completion must fail lease generation, got {:?}",
        result.map(|r| r.document_html)
    );
}

#[tokio::test]
async fn generate_listing_description_rejects_empty_completion() {
    let server = EmptyServer::spawn().await;
    let client = LlmClient::with_config(azure_config(server.endpoint()));

    let result = client
        .generate_listing_description("azure_openai", "gpt-4o", "system prompt", &listing_input())
        .await;

    assert!(
        matches!(result, Err(LlmError::InvalidResponse(_))),
        "an empty LLM completion must fail listing generation, got {:?}",
        result.map(|r| r.description)
    );
}
