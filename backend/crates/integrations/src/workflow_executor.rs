//! Workflow Execution Engine (Epic 97, Story 97.3).
//!
//! Executes workflow actions in sequence with retry and failure handling.
//!
//! Supported action types:
//! - send_email: not implemented in this low-level executor (returns an
//!   explicit not-implemented error — delivery happens in api-server's
//!   `ActionRegistry`/`EmailService`, which sits above this crate)
//! - send_notification: Push notification to users
//! - create_fault: Create a new fault report
//! - assign_task: Assign task to a user
//! - webhook: Call external HTTP endpoint
//! - llm_response: Generate AI response using LLM

use crate::{ChatCompletionRequest, ChatMessage, LlmClient, LlmError};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::future::Future;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::LazyLock;
use std::time::Duration;
use thiserror::Error;
use tokio::time::sleep;
use uuid::Uuid;

// =============================================================================
// Error Types
// =============================================================================

/// Errors that can occur during workflow execution.
#[derive(Debug, Error)]
pub enum WorkflowExecutionError {
    #[error("Action type not supported: {0}")]
    UnsupportedActionType(String),

    #[error("Action '{0}' is not implemented in this executor")]
    ActionNotImplemented(String),

    #[error("Invalid action configuration: {0}")]
    InvalidConfig(String),

    #[error("HTTP request failed: {0}")]
    HttpError(#[from] reqwest::Error),

    #[error("LLM call failed: {0}")]
    LlmError(#[from] LlmError),

    #[error("Action execution failed: {0}")]
    ExecutionFailed(String),

    #[error("Retry limit exceeded after {0} attempts")]
    RetryLimitExceeded(i32),

    #[error("Action timed out")]
    Timeout,
}

impl WorkflowExecutionError {
    /// Whether retrying the action could plausibly change the outcome.
    ///
    /// Configuration / dispatch failures are *deterministic*: the same action
    /// type and config fail identically on every attempt, so retrying them
    /// only burns the retry budget and sleeps through the exponential backoff
    /// for no benefit — worst case a misconfigured action (e.g. a `send_email`
    /// routed at this backend-less low-level executor, which now returns
    /// [`WorkflowExecutionError::ActionNotImplemented`]) would stall for the
    /// whole backoff schedule before failing. These are terminal and must
    /// short-circuit the retry loop.
    ///
    /// Transient failures (network, LLM, timeouts, generic execution errors)
    /// may succeed on a later attempt, so they stay retryable.
    pub fn is_retryable(&self) -> bool {
        !matches!(
            self,
            WorkflowExecutionError::UnsupportedActionType(_)
                | WorkflowExecutionError::ActionNotImplemented(_)
                | WorkflowExecutionError::InvalidConfig(_)
        )
    }
}

// =============================================================================
// Action Types
// =============================================================================

/// Supported action types in workflows.
pub mod action_type {
    pub const SEND_EMAIL: &str = "send_email";
    pub const SEND_NOTIFICATION: &str = "send_notification";
    pub const SEND_SMS: &str = "send_sms";
    pub const CREATE_TASK: &str = "create_task";
    pub const UPDATE_STATUS: &str = "update_status";
    pub const ASSIGN_TO_USER: &str = "assign_to_user";
    pub const CREATE_ANNOUNCEMENT: &str = "create_announcement";
    pub const CREATE_FAULT: &str = "create_fault";
    pub const CALL_WEBHOOK: &str = "call_webhook";
    pub const DELAY: &str = "delay";
    pub const LLM_RESPONSE: &str = "llm_response";
}

// =============================================================================
// Action Configuration Types
// =============================================================================

/// Email action configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SendEmailConfig {
    pub to: Vec<String>,
    pub cc: Option<Vec<String>>,
    pub bcc: Option<Vec<String>>,
    pub subject: String,
    pub body: String,
    pub html_body: Option<String>,
    pub template_id: Option<String>,
    pub template_data: Option<Value>,
}

/// Notification action configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SendNotificationConfig {
    pub user_ids: Vec<Uuid>,
    pub title: String,
    pub body: String,
    pub data: Option<Value>,
    pub priority: Option<String>,
}

/// Webhook action configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebhookConfig {
    pub url: String,
    pub method: Option<String>,
    pub headers: Option<std::collections::HashMap<String, String>>,
    pub body: Option<Value>,
    pub timeout_seconds: Option<u64>,
}

/// Create fault action configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateFaultConfig {
    pub building_id: Uuid,
    pub unit_id: Option<Uuid>,
    pub title: String,
    pub description: String,
    pub category: String,
    pub priority: Option<String>,
    pub assigned_to: Option<Uuid>,
}

/// Assign task action configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssignTaskConfig {
    pub user_id: Uuid,
    pub task_type: String,
    pub title: String,
    pub description: Option<String>,
    pub due_date: Option<String>,
    pub priority: Option<String>,
    pub related_entity_id: Option<Uuid>,
    pub related_entity_type: Option<String>,
}

/// LLM response action configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmResponseConfig {
    pub provider: Option<String>,
    pub model: Option<String>,
    pub system_prompt: String,
    pub user_prompt: String,
    pub max_tokens: Option<i32>,
    pub temperature: Option<f32>,
    pub output_variable: Option<String>,
}

/// Delay action configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DelayConfig {
    pub seconds: u64,
}

// =============================================================================
// Action Result
// =============================================================================

/// Result of executing an action.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionResult {
    pub success: bool,
    pub output: Value,
    pub error_message: Option<String>,
    pub duration_ms: i32,
    pub retry_attempt: i32,
}

impl ActionResult {
    pub fn success(output: Value, duration_ms: i32) -> Self {
        Self {
            success: true,
            output,
            error_message: None,
            duration_ms,
            retry_attempt: 0,
        }
    }

    pub fn failure(error: String, duration_ms: i32, retry_attempt: i32) -> Self {
        Self {
            success: false,
            output: Value::Null,
            error_message: Some(error),
            duration_ms,
            retry_attempt,
        }
    }
}

// =============================================================================
// Workflow Executor
// =============================================================================

/// Hostname → resolved IP addresses. The webhook SSRF guard calls this to
/// learn where a URL's host actually points *before* connecting, so a hostname
/// that resolves to a forbidden address can be rejected. Boxed + `Arc`'d so it
/// is cheap to clone with the executor and can be swapped for a deterministic
/// resolver in tests.
pub type WebhookIpResolver = Arc<
    dyn Fn(String) -> Pin<Box<dyn Future<Output = std::io::Result<Vec<IpAddr>>> + Send>>
        + Send
        + Sync,
>;

/// Production resolver: the OS resolver via Tokio's async `getaddrinfo`
/// wrapper. Port `0` is fine here — the SSRF range checks are on the IP, and
/// the real destination port is applied when the HTTP client connects.
fn real_webhook_ip_resolver() -> WebhookIpResolver {
    Arc::new(|host: String| {
        Box::pin(async move {
            let addrs = tokio::net::lookup_host((host.as_str(), 0)).await?;
            Ok(addrs.map(|sa| sa.ip()).collect::<Vec<IpAddr>>())
        })
    })
}

/// Workflow execution engine.
///
/// Executes workflow actions with:
/// - Sequential action processing
/// - Retry logic with exponential backoff
/// - Failure handling (stop, continue, retry)
/// - Context variable interpolation
#[derive(Clone)]
pub struct WorkflowExecutor {
    http_client: Client,
    llm_client: Option<LlmClient>,
    /// Webhook for action callbacks (to notify external systems)
    action_callback_url: Option<String>,
    /// Hostname → resolved IPs, used by the webhook SSRF guard before
    /// connecting. Injectable so the fail-closed loopback/private/link-local
    /// rejection is testable without live DNS; production uses
    /// [`real_webhook_ip_resolver`].
    webhook_ip_resolver: WebhookIpResolver,
}

impl WorkflowExecutor {
    /// Create a new workflow executor.
    pub fn new(llm_client: Option<LlmClient>) -> Self {
        Self {
            http_client: Client::builder()
                .timeout(Duration::from_secs(30))
                .build()
                .expect("Failed to create HTTP client"),
            llm_client,
            action_callback_url: std::env::var("WORKFLOW_ACTION_CALLBACK_URL").ok(),
            webhook_ip_resolver: real_webhook_ip_resolver(),
        }
    }

    /// Like [`WorkflowExecutor::new`] but with the webhook SSRF DNS resolver
    /// injected. Used by the SSRF regression tests to drive the fail-closed
    /// resolve-and-validate path (a hostname resolving to a loopback / private /
    /// link-local address) without relying on live DNS.
    #[doc(hidden)]
    pub fn with_webhook_ip_resolver(
        llm_client: Option<LlmClient>,
        webhook_ip_resolver: WebhookIpResolver,
    ) -> Self {
        Self {
            webhook_ip_resolver,
            ..Self::new(llm_client)
        }
    }

    /// Execute a single action with retry logic.
    pub async fn execute_action(
        &self,
        action_type: &str,
        action_config: &Value,
        context: &Value,
        retry_count: i32,
        retry_delay_seconds: i32,
    ) -> Result<ActionResult, WorkflowExecutionError> {
        let mut last_error = None;
        let mut retry_attempt = 0;

        while retry_attempt <= retry_count {
            let start = std::time::Instant::now();

            match self
                .execute_action_internal(action_type, action_config, context)
                .await
            {
                Ok(output) => {
                    let duration_ms = start.elapsed().as_millis() as i32;
                    return Ok(ActionResult {
                        success: true,
                        output,
                        error_message: None,
                        duration_ms,
                        retry_attempt,
                    });
                }
                Err(e) => {
                    let _duration_ms = start.elapsed().as_millis() as i32;
                    tracing::warn!(
                        action_type = action_type,
                        attempt = retry_attempt + 1,
                        max_attempts = retry_count + 1,
                        error = %e,
                        "Action failed"
                    );

                    // Terminal (non-retryable) errors are deterministic — a
                    // config/dispatch failure such as `ActionNotImplemented`
                    // will fail identically on every attempt. Surface it
                    // immediately instead of looping and sleeping through the
                    // exponential backoff, and preserve the error variant so
                    // callers can match on it (rather than the opaque
                    // `ExecutionFailed("Failed after N retries: …")` wrapper
                    // used for the exhausted-retries path below).
                    if !e.is_retryable() {
                        tracing::warn!(
                            action_type = action_type,
                            error = %e,
                            "Action failed with a non-retryable (terminal) error; not retrying"
                        );
                        return Err(e);
                    }

                    last_error = Some(e);

                    if retry_attempt < retry_count {
                        // Exponential backoff
                        let delay = retry_delay_seconds as u64 * (2_u64.pow(retry_attempt as u32));
                        tracing::info!("Retrying in {} seconds...", delay);
                        sleep(Duration::from_secs(delay)).await;
                    }

                    retry_attempt += 1;
                }
            }
        }

        // All retries exhausted
        let err = last_error.unwrap_or(WorkflowExecutionError::RetryLimitExceeded(retry_count));
        Err(WorkflowExecutionError::ExecutionFailed(format!(
            "Failed after {} retries: {}",
            retry_count, err
        )))
    }

    /// Internal action execution dispatch.
    async fn execute_action_internal(
        &self,
        action_type: &str,
        config: &Value,
        context: &Value,
    ) -> Result<Value, WorkflowExecutionError> {
        // Interpolate context variables in config
        let interpolated_config = interpolate_variables(config, context);

        match action_type {
            action_type::SEND_EMAIL => self.execute_send_email(&interpolated_config).await,
            action_type::SEND_NOTIFICATION => {
                self.execute_send_notification(&interpolated_config).await
            }
            action_type::CALL_WEBHOOK => self.execute_webhook(&interpolated_config).await,
            action_type::CREATE_FAULT => self.execute_create_fault(&interpolated_config).await,
            action_type::ASSIGN_TO_USER => self.execute_assign_task(&interpolated_config).await,
            action_type::LLM_RESPONSE => self.execute_llm_response(&interpolated_config).await,
            action_type::DELAY => self.execute_delay(&interpolated_config).await,
            action_type::CREATE_TASK => self.execute_create_task(&interpolated_config).await,
            action_type::SEND_SMS => self.execute_send_sms(&interpolated_config).await,
            _ => Err(WorkflowExecutionError::UnsupportedActionType(
                action_type.to_string(),
            )),
        }
    }

    // =========================================================================
    // Action Implementations
    // =========================================================================

    /// Execute send email action.
    ///
    /// This low-level executor has **no email backend wired in**. The
    /// `integrations` crate sits below `api-server`, so it cannot reach the
    /// shared `EmailService`; real delivery for workflow `send_email` actions
    /// happens in `api_server::services::actions::EmailActionExecutor`, which
    /// the production workflow path uses instead.
    ///
    /// Previously this method logged the recipients and returned
    /// `{"sent": true}` without sending anything (the optional callback below
    /// is only a side-channel notification — it never carries the message body,
    /// so it cannot deliver mail). That meant any caller of this executor
    /// believed an email had gone out when none had. It now returns an explicit
    /// [`WorkflowExecutionError::ActionNotImplemented`] instead of a false
    /// success. The config is still parsed first so malformed actions keep
    /// failing fast with `InvalidConfig`.
    async fn execute_send_email(&self, config: &Value) -> Result<Value, WorkflowExecutionError> {
        let email_config: SendEmailConfig =
            serde_json::from_value(config.clone()).map_err(|e| {
                WorkflowExecutionError::InvalidConfig(format!("Invalid email config: {}", e))
            })?;

        tracing::warn!(
            recipients = ?email_config.to,
            subject = %email_config.subject,
            "send_email action invoked on the integrations WorkflowExecutor, which has no email \
             backend; refusing to report a false success — deliver via api-server's \
             ActionRegistry/EmailService instead"
        );

        Err(WorkflowExecutionError::ActionNotImplemented(
            action_type::SEND_EMAIL.to_string(),
        ))
    }

    /// Execute send notification action.
    ///
    /// Like [`Self::execute_send_email`], this low-level executor has no
    /// notification backend: the `integrations` crate sits below `api-server`,
    /// so it cannot reach whatever push/notification service delivers to users.
    ///
    /// Previously this method logged the recipients and returned
    /// `{"sent": true}` without pushing anything. The optional action callback
    /// below is only a side-channel ping — it carries the `title` but never
    /// delivers the notification body to a device — so it cannot stand in for
    /// real delivery. That meant any caller of this executor believed users had
    /// been notified when none had. It now returns an explicit
    /// [`WorkflowExecutionError::ActionNotImplemented`] instead of a false
    /// success. The config is still parsed first so malformed actions keep
    /// failing fast with `InvalidConfig`.
    async fn execute_send_notification(
        &self,
        config: &Value,
    ) -> Result<Value, WorkflowExecutionError> {
        let notif_config: SendNotificationConfig =
            serde_json::from_value(config.clone()).map_err(|e| {
                WorkflowExecutionError::InvalidConfig(format!("Invalid notification config: {}", e))
            })?;

        tracing::warn!(
            recipients = notif_config.user_ids.len(),
            title = %notif_config.title,
            "send_notification action invoked on the integrations WorkflowExecutor, which has no \
             notification backend; refusing to report a false success — deliver via api-server's \
             notification service instead"
        );

        Err(WorkflowExecutionError::ActionNotImplemented(
            action_type::SEND_NOTIFICATION.to_string(),
        ))
    }

    /// Execute webhook action.
    async fn execute_webhook(&self, config: &Value) -> Result<Value, WorkflowExecutionError> {
        let webhook_config: WebhookConfig =
            serde_json::from_value(config.clone()).map_err(|e| {
                WorkflowExecutionError::InvalidConfig(format!("Invalid webhook config: {}", e))
            })?;

        // SSRF guard (#835): a workflow's webhook URL is attacker-influenced
        // config, so validate it before issuing the request — reject private/
        // reserved IPs, localhost, link-local (cloud metadata), .local/.internal
        // and non-http(s) schemes. Mirrors routes/integrations/webhook.rs.
        let parsed_url = common::url_validation::validate_external_url(&webhook_config.url)
            .map_err(|e| {
                WorkflowExecutionError::InvalidConfig(format!("Webhook URL rejected: {}", e))
            })?;

        // Fail-closed SSRF guard (#835 loopback DNS gap): `validate_external_url`
        // only inspects a *literal* IP host — a hostname that resolves to a
        // loopback, private or link-local address (DNS rebinding, or cloud
        // metadata hidden behind a public name) sails straight through it.
        // Resolve the host here and reject unless *every* resolved address is
        // proven routable, then pin exactly those validated addresses into the
        // client and refuse redirects, so the socket can only ever connect to an
        // address that passed validation. Any resolution error, empty result, or
        // forbidden address fails closed (the request is never issued).
        let host = parsed_url
            .host_str()
            .ok_or_else(|| {
                WorkflowExecutionError::InvalidConfig("Webhook URL has no host".to_string())
            })?
            .to_string();
        let port = parsed_url.port_or_known_default().unwrap_or(443);
        let resolved_ips = (self.webhook_ip_resolver)(host.clone())
            .await
            .map_err(|e| {
                WorkflowExecutionError::InvalidConfig(format!(
                    "Webhook URL rejected: host '{}' could not be resolved: {}",
                    host, e
                ))
            })?;
        let validated_addrs =
            common::url_validation::validate_resolved_addrs(&host, port, &resolved_ips).map_err(
                |e| WorkflowExecutionError::InvalidConfig(format!("Webhook URL rejected: {}", e)),
            )?;

        let method = webhook_config
            .method
            .unwrap_or_else(|| "POST".to_string())
            .to_uppercase();
        let timeout = webhook_config.timeout_seconds.unwrap_or(30);

        let client = Client::builder()
            .timeout(Duration::from_secs(timeout))
            // No redirects: a 3xx could otherwise bounce the request onto a new
            // host whose fresh (unvalidated) DNS lookup defeats the pinning
            // below. Fail closed — the webhook target is a single validated hop.
            .redirect(reqwest::redirect::Policy::none())
            // Connect only to the addresses that passed validation above,
            // closing the DNS-rebinding TOCTOU window (the client does not get
            // to perform its own second, unvalidated lookup at connect time).
            .resolve_to_addrs(&host, &validated_addrs)
            .build()
            .map_err(|e| WorkflowExecutionError::ExecutionFailed(e.to_string()))?;

        let mut request = match method.as_str() {
            "GET" => client.get(&webhook_config.url),
            "POST" => client.post(&webhook_config.url),
            "PUT" => client.put(&webhook_config.url),
            "DELETE" => client.delete(&webhook_config.url),
            "PATCH" => client.patch(&webhook_config.url),
            _ => {
                return Err(WorkflowExecutionError::InvalidConfig(format!(
                    "Unsupported HTTP method: {}",
                    method
                )))
            }
        };

        // Add custom headers
        if let Some(headers) = webhook_config.headers {
            for (key, value) in headers {
                request = request.header(&key, &value);
            }
        }

        // Add body for methods that support it
        if let Some(body) = webhook_config.body {
            request = request.json(&body);
        }

        let response = request.send().await?;
        let status = response.status();
        let response_body: Value = response.json().await.unwrap_or(Value::Null);

        if status.is_success() {
            Ok(serde_json::json!({
                "status_code": status.as_u16(),
                "response": response_body
            }))
        } else {
            Err(WorkflowExecutionError::ExecutionFailed(format!(
                "Webhook returned error status {}: {:?}",
                status, response_body
            )))
        }
    }

    /// Execute create fault action.
    async fn execute_create_fault(&self, config: &Value) -> Result<Value, WorkflowExecutionError> {
        let fault_config: CreateFaultConfig =
            serde_json::from_value(config.clone()).map_err(|e| {
                WorkflowExecutionError::InvalidConfig(format!("Invalid fault config: {}", e))
            })?;

        tracing::info!(
            "Creating fault: {} in building {}",
            fault_config.title,
            fault_config.building_id
        );

        // Notify callback if configured
        if let Some(ref callback_url) = self.action_callback_url {
            let _ = self
                .http_client
                .post(format!("{}/fault", callback_url))
                .json(&serde_json::json!({
                    "action": "create_fault",
                    "building_id": fault_config.building_id,
                    "title": fault_config.title,
                    "category": fault_config.category,
                    "status": "created"
                }))
                .send()
                .await;
        }

        // Return a mock fault ID (in production, this would be created via the fault repository)
        Ok(serde_json::json!({
            "created": true,
            "fault_id": Uuid::new_v4(),
            "title": fault_config.title,
            "building_id": fault_config.building_id
        }))
    }

    /// Execute assign task action.
    async fn execute_assign_task(&self, config: &Value) -> Result<Value, WorkflowExecutionError> {
        let task_config: AssignTaskConfig =
            serde_json::from_value(config.clone()).map_err(|e| {
                WorkflowExecutionError::InvalidConfig(format!("Invalid task config: {}", e))
            })?;

        tracing::info!(
            "Assigning task '{}' to user {}",
            task_config.title,
            task_config.user_id
        );

        // Notify callback if configured
        if let Some(ref callback_url) = self.action_callback_url {
            let _ = self
                .http_client
                .post(format!("{}/task", callback_url))
                .json(&serde_json::json!({
                    "action": "assign_task",
                    "user_id": task_config.user_id,
                    "title": task_config.title,
                    "status": "assigned"
                }))
                .send()
                .await;
        }

        Ok(serde_json::json!({
            "assigned": true,
            "task_id": Uuid::new_v4(),
            "user_id": task_config.user_id,
            "title": task_config.title
        }))
    }

    /// Execute create task action.
    async fn execute_create_task(&self, config: &Value) -> Result<Value, WorkflowExecutionError> {
        // Similar to assign task but without specific user assignment
        let task_config: AssignTaskConfig =
            serde_json::from_value(config.clone()).map_err(|e| {
                WorkflowExecutionError::InvalidConfig(format!("Invalid task config: {}", e))
            })?;

        tracing::info!("Creating task: {}", task_config.title);

        Ok(serde_json::json!({
            "created": true,
            "task_id": Uuid::new_v4(),
            "title": task_config.title
        }))
    }

    /// Execute LLM response action.
    async fn execute_llm_response(&self, config: &Value) -> Result<Value, WorkflowExecutionError> {
        let llm_config: LlmResponseConfig =
            serde_json::from_value(config.clone()).map_err(|e| {
                WorkflowExecutionError::InvalidConfig(format!("Invalid LLM config: {}", e))
            })?;

        let llm_client = self.llm_client.as_ref().ok_or_else(|| {
            WorkflowExecutionError::ExecutionFailed("LLM client not configured".to_string())
        })?;

        let provider = llm_config
            .provider
            .unwrap_or_else(|| "anthropic".to_string());
        let model = llm_config.model.unwrap_or_else(|| match provider.as_str() {
            "openai" => "gpt-4o-mini".to_string(),
            _ => "claude-3-5-haiku-20241022".to_string(),
        });

        let request = ChatCompletionRequest {
            model,
            messages: vec![
                ChatMessage {
                    role: "system".to_string(),
                    content: llm_config.system_prompt,
                },
                ChatMessage {
                    role: "user".to_string(),
                    content: llm_config.user_prompt,
                },
            ],
            temperature: llm_config.temperature,
            max_tokens: llm_config.max_tokens,
        };

        let response = llm_client.chat(&provider, &request).await?;
        let content = response
            .choices
            .first()
            .map(|c| c.message.content.clone())
            .unwrap_or_default();

        Ok(serde_json::json!({
            "response": content,
            "tokens_used": response.usage.total_tokens,
            "model": request.model
        }))
    }

    /// Execute delay action.
    async fn execute_delay(&self, config: &Value) -> Result<Value, WorkflowExecutionError> {
        let delay_config: DelayConfig = serde_json::from_value(config.clone()).map_err(|e| {
            WorkflowExecutionError::InvalidConfig(format!("Invalid delay config: {}", e))
        })?;

        tracing::info!("Delaying for {} seconds", delay_config.seconds);
        sleep(Duration::from_secs(delay_config.seconds)).await;

        Ok(serde_json::json!({
            "delayed": true,
            "seconds": delay_config.seconds
        }))
    }

    /// Execute send SMS action.
    ///
    /// Like [`Self::execute_send_email`] and [`Self::execute_send_notification`],
    /// this low-level executor has no SMS backend: the `integrations` crate sits
    /// below `api-server`, and `api-server`'s own notification layer has no SMS
    /// channel either (`NotificationChannel::Sms` maps to an empty channel set,
    /// so nothing is delivered and zero recipients are reported).
    ///
    /// Previously this method logged the recipients and returned
    /// `{"sent": true}` without sending anything. The optional action callback
    /// below is only a discarded side-channel ping (`let _ = …send()`), and when
    /// `WORKFLOW_ACTION_CALLBACK_URL` is unset — the default — nothing is sent at
    /// all, so it cannot stand in for real delivery. That meant any caller of
    /// this executor believed an SMS had gone out when none had. It now returns
    /// an explicit [`WorkflowExecutionError::ActionNotImplemented`] instead of a
    /// false success. The config is still parsed first so malformed actions keep
    /// failing fast with `InvalidConfig`.
    async fn execute_send_sms(&self, config: &Value) -> Result<Value, WorkflowExecutionError> {
        #[derive(Debug, Clone, Serialize, Deserialize)]
        struct SmsConfig {
            phone_numbers: Vec<String>,
            message: String,
        }

        let sms_config: SmsConfig = serde_json::from_value(config.clone()).map_err(|e| {
            WorkflowExecutionError::InvalidConfig(format!("Invalid SMS config: {}", e))
        })?;

        tracing::warn!(
            recipients = sms_config.phone_numbers.len(),
            "send_sms action invoked on the integrations WorkflowExecutor, which has no SMS \
             backend; refusing to report a false success — deliver via api-server's notification \
             service instead"
        );

        Err(WorkflowExecutionError::ActionNotImplemented(
            action_type::SEND_SMS.to_string(),
        ))
    }
}

// =============================================================================
// Helper Functions
// =============================================================================

/// Pattern matching `{{ variable }}` interpolation tokens.
///
/// Compiled once on first use instead of on every `interpolate_variables`
/// call — this helper recurses over every string node of every workflow
/// action config, so recompiling the (constant) regex per call was pure
/// overhead on a workflow-execution hot path.
static INTERPOLATION_RE: LazyLock<regex_lite::Regex> =
    LazyLock::new(|| regex_lite::Regex::new(r"\{\{([^}]+)\}\}").unwrap());

/// Maximum length (in bytes) of a single string node the interpolation regex
/// is allowed to scan.
///
/// Workflow action config and context values are user-influenced, so a string
/// node of unbounded size would let a caller force the regex engine (and the
/// subsequent `String::replace` passes) to do arbitrarily large work on a
/// workflow-execution hot path. Anything over this cap is passed through
/// verbatim instead of being interpolated. 64 KiB comfortably exceeds any
/// legitimate templated field (subjects, bodies, URLs) while bounding the
/// worst case.
const MAX_INTERPOLATION_INPUT: usize = 64 * 1024;

/// Interpolate context variables in a JSON value.
/// Replaces {{variable}} patterns with values from context.
fn interpolate_variables(value: &Value, context: &Value) -> Value {
    match value {
        Value::String(s) => {
            // User-influenced string nodes are capped before the regex runs:
            // an oversized value is passed through verbatim rather than
            // letting an unbounded input drive the interpolation scan/replace.
            if s.len() > MAX_INTERPOLATION_INPUT {
                return value.clone();
            }

            let mut result = s.clone();

            // Find all {{variable}} patterns
            for cap in INTERPOLATION_RE.captures_iter(s) {
                let full_match = cap.get(0).unwrap().as_str();
                let var_name = cap.get(1).unwrap().as_str().trim();

                // Look up the variable in context (supports dot notation)
                if let Some(replacement) = get_nested_value(context, var_name) {
                    let replacement_str = match replacement {
                        Value::String(s) => s.clone(),
                        Value::Number(n) => n.to_string(),
                        Value::Bool(b) => b.to_string(),
                        _ => replacement.to_string(),
                    };
                    result = result.replace(full_match, &replacement_str);
                }
            }

            Value::String(result)
        }
        Value::Array(arr) => Value::Array(
            arr.iter()
                .map(|v| interpolate_variables(v, context))
                .collect(),
        ),
        Value::Object(obj) => {
            let mut new_obj = serde_json::Map::new();
            for (k, v) in obj {
                new_obj.insert(k.clone(), interpolate_variables(v, context));
            }
            Value::Object(new_obj)
        }
        _ => value.clone(),
    }
}

/// Get a nested value from JSON using dot notation (e.g., "event.fault.id").
fn get_nested_value<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
    let parts: Vec<&str> = path.split('.').collect();
    let mut current = value;

    for part in parts {
        match current {
            Value::Object(obj) => {
                current = obj.get(part)?;
            }
            Value::Array(arr) => {
                let index: usize = part.parse().ok()?;
                current = arr.get(index)?;
            }
            _ => return None,
        }
    }

    Some(current)
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_retryable_classifies_terminal_vs_transient() {
        // Config / dispatch failures are deterministic → terminal.
        assert!(!WorkflowExecutionError::ActionNotImplemented("send_email".into()).is_retryable());
        assert!(!WorkflowExecutionError::UnsupportedActionType("bogus".into()).is_retryable());
        assert!(!WorkflowExecutionError::InvalidConfig("bad".into()).is_retryable());

        // Transient failures may succeed on a later attempt → retryable.
        assert!(WorkflowExecutionError::ExecutionFailed("boom".into()).is_retryable());
        assert!(WorkflowExecutionError::Timeout.is_retryable());
        assert!(WorkflowExecutionError::RetryLimitExceeded(3).is_retryable());
    }

    #[test]
    fn test_interpolate_variables_simple() {
        let config = serde_json::json!({
            "subject": "New fault: {{fault.title}}",
            "body": "A fault has been reported by {{user.name}}"
        });

        let context = serde_json::json!({
            "fault": {
                "title": "Broken elevator",
                "id": "123"
            },
            "user": {
                "name": "John Doe"
            }
        });

        let result = interpolate_variables(&config, &context);

        assert_eq!(result["subject"], "New fault: Broken elevator");
        assert_eq!(result["body"], "A fault has been reported by John Doe");
    }

    #[test]
    fn test_interpolate_variables_oversized_input_is_capped() {
        // A single string node larger than MAX_INTERPOLATION_INPUT is
        // user-influenced (it comes straight from a workflow action config),
        // so running the interpolation regex over it is unbounded work. Such
        // oversized input must be passed through verbatim instead of being
        // scanned/interpolated.
        let filler = "x".repeat(MAX_INTERPOLATION_INPUT + 1);
        let oversized = format!("{filler}{{{{name}}}}");
        let config = serde_json::json!({ "body": oversized });
        let context = serde_json::json!({ "name": "Alice" });

        let result = interpolate_variables(&config, &context);
        let body = result["body"].as_str().unwrap();

        // Over the cap: the {{name}} token is NOT interpolated — the input is
        // returned unchanged (length preserved, token still present).
        assert_eq!(body.len(), filler.len() + "{{name}}".len());
        assert!(body.ends_with("{{name}}"));
    }

    #[test]
    fn test_interpolate_variables_at_cap_still_interpolates() {
        // Input at or below the cap must still interpolate normally.
        let token = "{{name}}";
        let filler = "y".repeat(MAX_INTERPOLATION_INPUT - token.len());
        let within = format!("{filler}{token}");
        assert!(within.len() <= MAX_INTERPOLATION_INPUT);
        let config = serde_json::json!({ "body": within });
        let context = serde_json::json!({ "name": "Alice" });

        let result = interpolate_variables(&config, &context);
        let body = result["body"].as_str().unwrap();

        assert!(body.ends_with("Alice"));
        assert!(!body.contains("{{name}}"));
    }

    #[test]
    fn test_interpolate_variables_missing() {
        let config = serde_json::json!({
            "message": "Hello {{name}}, your ID is {{missing}}"
        });

        let context = serde_json::json!({
            "name": "Alice"
        });

        let result = interpolate_variables(&config, &context);

        // Missing variables should not be replaced
        assert_eq!(result["message"], "Hello Alice, your ID is {{missing}}");
    }

    #[test]
    fn test_get_nested_value() {
        let data = serde_json::json!({
            "level1": {
                "level2": {
                    "value": "found"
                },
                "array": [1, 2, 3]
            }
        });

        assert_eq!(
            get_nested_value(&data, "level1.level2.value"),
            Some(&Value::String("found".to_string()))
        );
        assert_eq!(
            get_nested_value(&data, "level1.array.0"),
            Some(&Value::Number(1.into()))
        );
        assert_eq!(get_nested_value(&data, "missing.path"), None);
    }

    #[test]
    fn test_action_result_success() {
        let result = ActionResult::success(serde_json::json!({"sent": true}), 150);

        assert!(result.success);
        assert_eq!(result.duration_ms, 150);
        assert!(result.error_message.is_none());
    }

    #[test]
    fn test_action_result_failure() {
        let result = ActionResult::failure("Connection timeout".to_string(), 5000, 2);

        assert!(!result.success);
        assert_eq!(result.duration_ms, 5000);
        assert_eq!(result.error_message, Some("Connection timeout".to_string()));
        assert_eq!(result.retry_attempt, 2);
    }

    #[test]
    fn test_email_config_parsing() {
        let config = serde_json::json!({
            "to": ["user@example.com"],
            "subject": "Test Email",
            "body": "Hello World"
        });

        let email_config: SendEmailConfig = serde_json::from_value(config).unwrap();
        assert_eq!(email_config.to, vec!["user@example.com"]);
        assert_eq!(email_config.subject, "Test Email");
    }

    #[test]
    fn test_webhook_config_parsing() {
        let config = serde_json::json!({
            "url": "https://api.example.com/webhook",
            "method": "POST",
            "body": {"event": "test"},
            "timeout_seconds": 10
        });

        let webhook_config: WebhookConfig = serde_json::from_value(config).unwrap();
        assert_eq!(webhook_config.url, "https://api.example.com/webhook");
        assert_eq!(webhook_config.method, Some("POST".to_string()));
        assert_eq!(webhook_config.timeout_seconds, Some(10));
    }

    // =========================================================================
    // Characterization tests (churn hotspot guard).
    //
    // These pin the *current* observable behavior of the executor so future
    // refactors are guarded: the retry loop's terminal-vs-retryable handling,
    // the dispatch table, the interpolate-before-dispatch ordering, and the
    // webhook SSRF error-propagation path. They are behavior-preserving — no
    // production logic is changed.
    // =========================================================================

    /// Build an injectable webhook DNS resolver that always returns a fixed
    /// address set, so the fail-closed SSRF resolve-and-validate path can be
    /// driven without live DNS.
    fn fixed_resolver(ips: Vec<IpAddr>) -> WebhookIpResolver {
        Arc::new(move |_host: String| {
            let ips = ips.clone();
            Box::pin(async move { Ok(ips) })
        })
    }

    // ---- Retry loop: execute_action -----------------------------------------

    #[tokio::test]
    async fn execute_action_success_reports_retry_attempt_zero() {
        let executor = WorkflowExecutor::new(None);
        let config =
            serde_json::json!({ "user_id": Uuid::new_v4(), "task_type": "x", "title": "T" });
        let context = serde_json::json!({});

        let result = executor
            .execute_action(action_type::CREATE_TASK, &config, &context, 3, 0)
            .await
            .expect("create_task should succeed");

        assert!(result.success);
        assert_eq!(result.retry_attempt, 0);
        assert!(result.error_message.is_none());
        assert_eq!(result.output["created"], true);
    }

    #[tokio::test]
    async fn execute_action_terminal_error_short_circuits_unwrapped() {
        // ActionNotImplemented (send_email) is non-retryable → returned as the
        // original variant, NOT wrapped in ExecutionFailed("Failed after ..").
        let executor = WorkflowExecutor::new(None);
        let config = serde_json::json!({ "to": ["a@b.com"], "subject": "s", "body": "b" });
        let context = serde_json::json!({});

        let err = executor
            .execute_action(action_type::SEND_EMAIL, &config, &context, 3, 0)
            .await
            .expect_err("send_email has no backend here");

        assert!(
            matches!(err, WorkflowExecutionError::ActionNotImplemented(ref a) if a == "send_email"),
            "expected unwrapped ActionNotImplemented, got: {err:?}"
        );
    }

    #[tokio::test]
    async fn execute_action_unsupported_type_short_circuits_unwrapped() {
        let executor = WorkflowExecutor::new(None);
        let err = executor
            .execute_action(
                "does_not_exist",
                &serde_json::json!({}),
                &serde_json::json!({}),
                2,
                0,
            )
            .await
            .expect_err("unknown action type");

        assert!(
            matches!(err, WorkflowExecutionError::UnsupportedActionType(ref a) if a == "does_not_exist"),
            "expected unwrapped UnsupportedActionType, got: {err:?}"
        );
    }

    #[tokio::test]
    async fn execute_action_invalid_config_short_circuits_unwrapped() {
        // Malformed config → InvalidConfig, which is terminal: returned
        // directly without the retry wrapper.
        let executor = WorkflowExecutor::new(None);
        let err = executor
            .execute_action(
                action_type::CREATE_FAULT,
                &serde_json::json!({}),
                &serde_json::json!({}),
                2,
                0,
            )
            .await
            .expect_err("missing required fault fields");

        assert!(
            matches!(err, WorkflowExecutionError::InvalidConfig(_)),
            "expected unwrapped InvalidConfig, got: {err:?}"
        );
    }

    #[tokio::test]
    async fn execute_action_retryable_error_exhausts_and_wraps() {
        // llm_response with no client → ExecutionFailed, which IS retryable.
        // After retries are exhausted the final error is wrapped as
        // ExecutionFailed("Failed after <retry_count> retries: <inner>").
        // retry_delay_seconds=0 keeps the exponential backoff sleeps at zero.
        let executor = WorkflowExecutor::new(None);
        let config = serde_json::json!({ "system_prompt": "s", "user_prompt": "u" });

        let err = executor
            .execute_action(
                action_type::LLM_RESPONSE,
                &config,
                &serde_json::json!({}),
                2,
                0,
            )
            .await
            .expect_err("no llm client configured");

        match err {
            WorkflowExecutionError::ExecutionFailed(msg) => {
                assert!(msg.contains("Failed after 2 retries"), "msg: {msg}");
                assert!(msg.contains("LLM client not configured"), "msg: {msg}");
            }
            other => panic!("expected wrapped ExecutionFailed, got: {other:?}"),
        }
    }

    #[tokio::test]
    async fn execute_action_retry_count_zero_still_wraps_retryable() {
        let executor = WorkflowExecutor::new(None);
        let config = serde_json::json!({ "system_prompt": "s", "user_prompt": "u" });

        let err = executor
            .execute_action(
                action_type::LLM_RESPONSE,
                &config,
                &serde_json::json!({}),
                0,
                0,
            )
            .await
            .expect_err("no llm client configured");

        match err {
            WorkflowExecutionError::ExecutionFailed(msg) => {
                assert!(msg.contains("Failed after 0 retries"), "msg: {msg}");
            }
            other => panic!("expected wrapped ExecutionFailed, got: {other:?}"),
        }
    }

    // ---- Dispatch table: execute_action_internal ----------------------------

    #[tokio::test]
    async fn dispatch_send_notification_is_not_implemented() {
        let executor = WorkflowExecutor::new(None);
        let config = serde_json::json!({ "user_ids": [Uuid::new_v4()], "title": "T", "body": "B" });
        let err = executor
            .execute_action_internal(
                action_type::SEND_NOTIFICATION,
                &config,
                &serde_json::json!({}),
            )
            .await
            .expect_err("no notification backend");
        assert!(
            matches!(err, WorkflowExecutionError::ActionNotImplemented(ref a) if a == "send_notification")
        );
    }

    #[tokio::test]
    async fn dispatch_send_sms_is_not_implemented() {
        let executor = WorkflowExecutor::new(None);
        let config = serde_json::json!({ "phone_numbers": ["+421900000000"], "message": "hi" });
        let err = executor
            .execute_action_internal(action_type::SEND_SMS, &config, &serde_json::json!({}))
            .await
            .expect_err("no sms backend");
        assert!(
            matches!(err, WorkflowExecutionError::ActionNotImplemented(ref a) if a == "send_sms")
        );
    }

    #[tokio::test]
    async fn dispatch_create_fault_returns_mock_success() {
        let executor = WorkflowExecutor::new(None);
        let building = Uuid::new_v4();
        let config = serde_json::json!({
            "building_id": building,
            "title": "Leak",
            "description": "d",
            "category": "plumbing"
        });
        let out = executor
            .execute_action_internal(action_type::CREATE_FAULT, &config, &serde_json::json!({}))
            .await
            .expect("create_fault mock");
        assert_eq!(out["created"], true);
        assert_eq!(out["title"], "Leak");
        assert_eq!(out["building_id"], serde_json::json!(building));
        assert!(out["fault_id"].as_str().is_some());
    }

    #[tokio::test]
    async fn dispatch_assign_to_user_returns_mock_success() {
        let executor = WorkflowExecutor::new(None);
        let user = Uuid::new_v4();
        let config =
            serde_json::json!({ "user_id": user, "task_type": "review", "title": "Do it" });
        let out = executor
            .execute_action_internal(action_type::ASSIGN_TO_USER, &config, &serde_json::json!({}))
            .await
            .expect("assign_task mock");
        assert_eq!(out["assigned"], true);
        assert_eq!(out["user_id"], serde_json::json!(user));
        assert_eq!(out["title"], "Do it");
        assert!(out["task_id"].as_str().is_some());
    }

    #[tokio::test]
    async fn dispatch_delay_zero_seconds_succeeds() {
        let executor = WorkflowExecutor::new(None);
        let out = executor
            .execute_action_internal(
                action_type::DELAY,
                &serde_json::json!({ "seconds": 0 }),
                &serde_json::json!({}),
            )
            .await
            .expect("delay 0");
        assert_eq!(out["delayed"], true);
        assert_eq!(out["seconds"], 0);
    }

    #[tokio::test]
    async fn dispatch_llm_response_without_client_is_execution_failed() {
        let executor = WorkflowExecutor::new(None);
        let config = serde_json::json!({ "system_prompt": "s", "user_prompt": "u" });
        let err = executor
            .execute_action_internal(action_type::LLM_RESPONSE, &config, &serde_json::json!({}))
            .await
            .expect_err("no llm client");
        assert!(
            matches!(err, WorkflowExecutionError::ExecutionFailed(ref m) if m == "LLM client not configured"),
            "got: {err:?}"
        );
    }

    #[tokio::test]
    async fn dispatch_interpolates_config_before_execution() {
        // Pins the ordering: execute_action_internal interpolates context
        // variables into the config *before* dispatching to the action impl.
        let executor = WorkflowExecutor::new(None);
        let config = serde_json::json!({
            "building_id": Uuid::new_v4(),
            "title": "Fault: {{event.summary}}",
            "description": "d",
            "category": "general"
        });
        let context = serde_json::json!({ "event": { "summary": "Broken elevator" } });
        let out = executor
            .execute_action_internal(action_type::CREATE_FAULT, &config, &context)
            .await
            .expect("create_fault mock");
        assert_eq!(out["title"], "Fault: Broken elevator");
    }

    // ---- Webhook SSRF error propagation -------------------------------------

    #[tokio::test]
    async fn webhook_literal_loopback_is_rejected() {
        let executor = WorkflowExecutor::new(None);
        let config = serde_json::json!({ "url": "https://127.0.0.1/hook", "method": "POST" });
        let err = executor
            .execute_webhook(&config)
            .await
            .expect_err("loopback literal must be rejected");
        assert!(
            matches!(err, WorkflowExecutionError::InvalidConfig(ref m) if m.contains("Webhook URL rejected")),
            "got: {err:?}"
        );
    }

    #[tokio::test]
    async fn webhook_hostname_resolving_to_loopback_fails_closed() {
        // Public hostname passes the literal check, but the injected resolver
        // points it at loopback — the fail-closed resolve-and-validate path
        // must reject before any request is issued.
        let resolver = fixed_resolver(vec!["127.0.0.1".parse::<IpAddr>().unwrap()]);
        let executor = WorkflowExecutor::with_webhook_ip_resolver(None, resolver);
        let config =
            serde_json::json!({ "url": "https://metadata.example.com/hook", "method": "POST" });
        let err = executor
            .execute_webhook(&config)
            .await
            .expect_err("hostname resolving to loopback must be rejected");
        assert!(
            matches!(err, WorkflowExecutionError::InvalidConfig(ref m) if m.contains("Webhook URL rejected")),
            "got: {err:?}"
        );
    }

    #[tokio::test]
    async fn webhook_unsupported_method_is_rejected_after_ssrf_checks() {
        // Resolver returns a routable public IP so the SSRF guard passes; the
        // unsupported HTTP method is then rejected before any request is sent.
        let resolver = fixed_resolver(vec!["8.8.8.8".parse::<IpAddr>().unwrap()]);
        let executor = WorkflowExecutor::with_webhook_ip_resolver(None, resolver);
        let config =
            serde_json::json!({ "url": "https://api.example.com/hook", "method": "TRACE" });
        let err = executor
            .execute_webhook(&config)
            .await
            .expect_err("TRACE is not a supported method");
        assert!(
            matches!(err, WorkflowExecutionError::InvalidConfig(ref m) if m.contains("Unsupported HTTP method")),
            "got: {err:?}"
        );
    }
}
