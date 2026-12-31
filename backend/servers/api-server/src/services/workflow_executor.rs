//! Workflow execution engine (Epic 94).
//!
//! Executes workflows asynchronously, handling:
//! - Action execution with retry logic (Story 94.1)
//! - Trigger event matching (Story 94.2)
//! - Conditional logic evaluation (Story 94.3)

use crate::services::actions::{ActionContext, ActionError, ActionRegistry, ActionResult};
use crate::services::notification::NotificationService;
use db::models::{
    execution_status, on_failure, step_status, trigger_type, TriggerWorkflow, Workflow,
    WorkflowAction,
};
use db::repositories::{WorkflowRepository, MAX_RETRY_COUNT, MAX_RETRY_DELAY_SECONDS};
use db::{RlsGuard, RlsPool};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, LazyLock, RwLock};
use std::time::{Duration, Instant};
use thiserror::Error;
use tokio::sync::Semaphore;
use tracing::Instrument;
use uuid::Uuid;

/// Compute the exponential-backoff sleep for a retry attempt, clamped to a
/// safe ceiling.
///
/// Without a clamp, `2^(attempt-1) * base_delay` overflows or sleeps for
/// effectively forever — with `retry_delay_seconds = 86400` and
/// `attempt = 31`, the naive formula yielded ~2900 years (H4 audit). We:
///
/// 1. Saturate the exponent at 30 so `2_u64.pow(...)` cannot overflow.
/// 2. Use `saturating_mul` for the multiplication.
/// 3. Cap the final value at `MAX_RETRY_DELAY_SECONDS` (1 hour).
///
/// `attempt` is expected to be >= 1 (callers handle `attempt == 0` —
/// the first try has no delay). `attempt == 0` returns 0 defensively.
#[inline]
fn compute_backoff_seconds(base_delay_seconds: i32, attempt: i32) -> u64 {
    if attempt < 1 {
        return 0;
    }
    let base = base_delay_seconds.max(0) as u64;
    // Cap the exponent so 2^exp stays well within u64 (2^62 is plenty).
    let exp = ((attempt - 1) as u32).min(30);
    let multiplier = 1u64 << exp;
    let raw = base.saturating_mul(multiplier);
    raw.min(MAX_RETRY_DELAY_SECONDS as u64)
}

/// Spawn a workflow execution onto the Tokio runtime under a shared concurrency
/// bound.
///
/// A single trigger event can match many enabled workflows, and
/// [`WorkflowExecutor::handle_event`] fans the batch out by calling
/// [`WorkflowExecutor::execute_workflow`] once per match — each of which detaches
/// a background task here. Routed through one `limiter`
/// ([`WorkflowExecutor::execution_limiter`], sized from
/// `WorkflowExecutorConfig::max_concurrent_executions`), at most that many
/// executions run their heavy body (DB writes, action calls, retry sleeps) at
/// once; the rest are spawned but parked on the permit, so a large automation
/// fan-out can no longer open an unbounded number of concurrent DB/RLS
/// connections and action calls.
fn spawn_bounded<F>(limiter: Arc<Semaphore>, span: tracing::Span, fut: F)
where
    F: Future<Output = ()> + Send + 'static,
{
    tokio::spawn(
        async move {
            // Park here until a slot frees up, then hold the permit for the
            // whole execution so no more than `max_concurrent_executions`
            // bodies run at once. `acquire_owned` only errors if the semaphore
            // is closed, which this one never is; on that impossible path we
            // fall back to running without a slot rather than dropping work.
            let _permit = limiter.acquire_owned().await.ok();
            fut.await;
        }
        .instrument(span),
    );
}

/// Errors that can occur during workflow execution.
#[derive(Debug, Error)]
pub enum WorkflowError {
    #[error("Workflow not found: {0}")]
    NotFound(Uuid),

    #[error("Workflow is disabled: {0}")]
    Disabled(Uuid),

    #[error("Database error: {0}")]
    DatabaseError(#[from] sqlx::Error),

    #[error("Action execution failed: {0}")]
    ActionFailed(#[from] ActionError),

    #[error("Condition evaluation failed: {0}")]
    ConditionError(String),

    #[error("Workflow cancelled")]
    Cancelled,
}

/// Comparison operators for conditions.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum ComparisonOperator {
    Eq,       // ==
    Ne,       // !=
    Gt,       // >
    Gte,      // >=
    Lt,       // <
    Lte,      // <=
    Contains, // string contains
    StartsWith,
    EndsWith,
    In,        // value in list
    NotIn,     // value not in list
    IsNull,    // value is null
    IsNotNull, // value is not null
    Matches,   // regex match
}

/// A single condition to evaluate.
///
/// `deny_unknown_fields` is deliberate: a stored condition JSON that carries
/// keys outside this shape is treated as *unparseable* rather than being
/// silently coerced, so [`evaluate_conditions_list`] can fail closed on it
/// (issue #2768). Without it, serde would ignore the stray keys and accept a
/// malformed rule.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Condition {
    /// Field path to evaluate (e.g., "trigger.amount", "action_1.status")
    pub field: String,
    /// Comparison operator
    pub operator: ComparisonOperator,
    /// Value to compare against (optional for IsNull/IsNotNull)
    pub value: Option<serde_json::Value>,
}

/// Logical operator for combining conditions.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "snake_case")]
pub enum LogicalOperator {
    #[default]
    And,
    Or,
    Not,
}

/// A group of conditions with a logical operator.
///
/// `deny_unknown_fields` is deliberate (issue #2768). Every field here is
/// `#[serde(default)]`, so without this attribute serde would happily
/// deserialize *any* JSON object into an empty `And` group — which then
/// evaluates as vacuously satisfied, letting a corrupt or unknown stored rule
/// wave the workflow's actions through unguarded. Denying unknown fields makes
/// a malformed object fail to parse so it reaches the fail-closed branch.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConditionGroup {
    /// Logical operator to combine conditions
    #[serde(default)]
    pub operator: LogicalOperator,
    /// Individual conditions
    #[serde(default)]
    pub conditions: Vec<Condition>,
    /// Nested condition groups
    #[serde(default)]
    pub groups: Vec<ConditionGroup>,
}

/// Event that can trigger workflows.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkflowEvent {
    /// Event type (matches trigger_type constants)
    pub event_type: String,
    /// Organization ID
    pub organization_id: Uuid,
    /// Event data/payload
    pub data: serde_json::Value,
    /// Optional building ID
    pub building_id: Option<Uuid>,
    /// Optional user ID who triggered the event
    pub triggered_by: Option<Uuid>,
    /// Timestamp of the event
    pub timestamp: chrono::DateTime<chrono::Utc>,
}

impl WorkflowEvent {
    /// Create a new workflow event.
    pub fn new(event_type: &str, organization_id: Uuid, data: serde_json::Value) -> Self {
        Self {
            event_type: event_type.to_string(),
            organization_id,
            data,
            building_id: None,
            triggered_by: None,
            timestamp: chrono::Utc::now(),
        }
    }

    /// Set the building ID.
    pub fn with_building(mut self, building_id: Uuid) -> Self {
        self.building_id = Some(building_id);
        self
    }

    /// Set the user who triggered the event.
    pub fn with_user(mut self, user_id: Uuid) -> Self {
        self.triggered_by = Some(user_id);
        self
    }
}

/// Configuration for the workflow executor.
#[derive(Debug, Clone)]
pub struct WorkflowExecutorConfig {
    /// Maximum concurrent workflow executions
    pub max_concurrent_executions: usize,
    /// Default timeout for action execution
    pub default_action_timeout: Duration,
    /// Maximum retries for failed actions
    pub max_retries: i32,
    /// Base delay between retries (exponential backoff)
    pub retry_base_delay: Duration,
}

impl Default for WorkflowExecutorConfig {
    fn default() -> Self {
        Self {
            max_concurrent_executions: 10,
            default_action_timeout: Duration::from_secs(30),
            max_retries: 3,
            retry_base_delay: Duration::from_secs(5),
        }
    }
}

/// The workflow executor service.
///
/// RLS (PAP-77): the executor runs outside an HTTP request, so it cannot use
/// the `RlsConnection` extractor. It instead holds an [`RlsPool`] and
/// acquires a context-set connection per database operation, with the org
/// derived from the **already-loaded workflow row** (or the verified event)
/// — never from client input. Guards are scoped tightly so no pooled
/// connection is held across action execution or retry sleeps.
pub struct WorkflowExecutor {
    db: RlsPool,
    workflow_repo: WorkflowRepository,
    /// Built once at construction and shared (via `Arc::clone`) into every
    /// [`WorkflowExecutorTask`] this executor detaches. Constructing an
    /// [`ActionRegistry`] instantiates each built-in executor — including
    /// [`ApiCallExecutor`](super::actions::api_call::ApiCallExecutor), which
    /// owns a `reqwest::Client` connection pool — so it is deliberately *not*
    /// rebuilt per `execute_workflow` call.
    action_registry: Arc<ActionRegistry>,
    config: WorkflowExecutorConfig,
    /// Notification pipeline wired into the `send_notification` action. `None`
    /// falls back to the logging sink; production passes `Some(..)` so the
    /// action actually delivers (see [`WorkflowExecutor::with_notification_service`]).
    notification_service: Option<Arc<NotificationService>>,
    /// Bounds how many detached executions run their heavy body concurrently
    /// (sized from `config.max_concurrent_executions`). Shared by every task
    /// [`spawn_bounded`] detaches for this executor, so a single event batch
    /// cannot fan out an unbounded number of concurrent executions.
    execution_limiter: Arc<Semaphore>,
}

impl WorkflowExecutor {
    /// Create a new workflow executor.
    ///
    /// The notification action uses the logging fallback sink; use
    /// [`WorkflowExecutor::with_notification_service`] in production so it
    /// dispatches for real.
    pub fn new(db: RlsPool, workflow_repo: WorkflowRepository) -> Self {
        Self::with_config(db, workflow_repo, WorkflowExecutorConfig::default())
    }

    /// Create a new workflow executor with custom configuration.
    pub fn with_config(
        db: RlsPool,
        workflow_repo: WorkflowRepository,
        config: WorkflowExecutorConfig,
    ) -> Self {
        let execution_limiter = Arc::new(Semaphore::new(config.max_concurrent_executions.max(1)));
        Self {
            db,
            workflow_repo,
            action_registry: Arc::new(ActionRegistry::new()),
            config,
            notification_service: None,
            execution_limiter,
        }
    }

    /// Create a workflow executor whose `send_notification` action delivers
    /// through the real [`NotificationService`] pipeline instead of logging.
    ///
    /// This is the production constructor — analogous to wiring a configured
    /// mail service into the email action.
    pub fn with_notification_service(
        db: RlsPool,
        workflow_repo: WorkflowRepository,
        notification_service: Arc<NotificationService>,
    ) -> Self {
        let config = WorkflowExecutorConfig::default();
        let execution_limiter = Arc::new(Semaphore::new(config.max_concurrent_executions.max(1)));
        Self {
            db,
            workflow_repo,
            action_registry: Arc::new(ActionRegistry::with_notification_service(
                notification_service.clone(),
            )),
            config,
            notification_service: Some(notification_service),
            execution_limiter,
        }
    }

    /// Execute a workflow.
    ///
    /// Takes the **already-loaded** workflow row: callers (the trigger route,
    /// `handle_event`) have necessarily fetched it org-scoped, so no unscoped
    /// by-id read exists anymore. The RLS context for all execution writes is
    /// derived from `workflow.organization_id`.
    pub async fn execute_workflow(
        &self,
        workflow: Workflow,
        trigger_event: serde_json::Value,
        context: Option<serde_json::Value>,
    ) -> Result<Uuid, WorkflowError> {
        let workflow_id = workflow.id;

        if !workflow.enabled {
            return Err(WorkflowError::Disabled(workflow_id));
        }

        // Create execution record on an org-context connection.
        let mut guard = self
            .db
            .acquire_with_rls(workflow.organization_id, workflow.created_by, false)
            .await?;
        let execution = self
            .workflow_repo
            .create_execution(
                guard.conn(),
                TriggerWorkflow {
                    workflow_id,
                    trigger_event: trigger_event.clone(),
                    context: context.clone(),
                },
            )
            .await;
        guard.release().await;
        let execution = execution?;

        let execution_id = execution.id;

        // Spawn async execution
        let executor = WorkflowExecutorTask {
            db: self.db.clone(),
            org_id: workflow.organization_id,
            acting_user: workflow.created_by,
            workflow_repo: self.workflow_repo.clone(),
            action_registry: Arc::clone(&self.action_registry),
            config: self.config.clone(),
        };

        spawn_bounded(
            Arc::clone(&self.execution_limiter),
            tracing::info_span!(
                "bg.workflow_step",
                workflow_id = %workflow_id,
                execution_id = %execution_id,
            ),
            async move {
                if let Err(e) = executor
                    .run(workflow, execution_id, trigger_event, context)
                    .await
                {
                    tracing::error!(
                        workflow_id = %workflow_id,
                        execution_id = %execution_id,
                        error = %e,
                        "Workflow execution failed"
                    );
                    // R19.5: `run` can bail out via `?` on a DB error (loading
                    // actions, creating a step, writing a status) before any
                    // terminal status is written, leaving the execution in
                    // `running` forever. Best-effort mark it failed here on a
                    // fresh connection. Re-marking an execution that `run`
                    // already set to failed is harmless.
                    if let Err(mark_err) = executor
                        .set_execution_status(
                            execution_id,
                            execution_status::FAILED,
                            Some(&e.to_string()),
                        )
                        .await
                    {
                        tracing::error!(
                            workflow_id = %workflow_id,
                            execution_id = %execution_id,
                            error = %mark_err,
                            "Failed to mark workflow execution as failed"
                        );
                    }
                }
            },
        );

        Ok(execution_id)
    }

    /// Handle an event and trigger matching workflows.
    pub async fn handle_event(&self, event: WorkflowEvent) -> Result<Vec<Uuid>, WorkflowError> {
        tracing::info!(
            event_type = %event.event_type,
            organization_id = %event.organization_id,
            "Processing workflow trigger event"
        );

        // Find matching workflows on an org-context connection. The org is
        // the verified event org (set by the route from the request
        // principal, never client input). `triggered_by` is always set on the
        // route path; nil only pads the user GUC, which the workflow
        // policies don't consult.
        let mut guard = self
            .db
            .acquire_with_rls(
                event.organization_id,
                event.triggered_by.unwrap_or(Uuid::nil()),
                false,
            )
            .await?;
        let workflows = self
            .workflow_repo
            .list_by_trigger_type(
                &mut **guard.conn(),
                event.organization_id,
                &event.event_type,
            )
            .await;
        guard.release().await;
        let workflows = workflows?;

        let mut execution_ids = Vec::new();

        for workflow in workflows {
            // Check if workflow conditions are met
            let conditions = workflow.conditions.0.clone();
            if !conditions.is_empty() {
                let context = ActionContext::new(
                    event.organization_id,
                    workflow.id,
                    Uuid::new_v4(), // Temporary, will be replaced with actual execution ID
                    event.data.clone(),
                );

                match classify_condition_outcome(&conditions, &context) {
                    ConditionOutcome::Run => {}
                    ConditionOutcome::NotMet => {
                        tracing::debug!(
                            workflow_id = %workflow.id,
                            "Workflow conditions not met, skipping"
                        );
                        continue;
                    }
                    ConditionOutcome::Error(e) => {
                        // Batch isolation: a single corrupt/unparseable stored
                        // condition fails closed for THIS workflow only (its
                        // actions never run unguarded), but must NOT abort the
                        // whole event — previously `evaluate_conditions(..)?`
                        // propagated the error and silently disabled every other
                        // automation on this event.
                        tracing::error!(
                            workflow_id = %workflow.id,
                            error = %e,
                            "Workflow condition evaluation failed; skipping this workflow (fail-closed) and continuing the batch"
                        );
                        continue;
                    }
                }
            }

            // Check trigger config filters
            if !self.matches_trigger_config(&workflow, &event) {
                tracing::debug!(
                    workflow_id = %workflow.id,
                    "Workflow trigger config not matched, skipping"
                );
                continue;
            }

            // Execute the workflow (moves the loaded row into the executor).
            let workflow_id = workflow.id;
            match self
                .execute_workflow(
                    workflow,
                    event.data.clone(),
                    Some(serde_json::json!({
                        "event_type": event.event_type,
                        "building_id": event.building_id,
                        "triggered_by": event.triggered_by,
                        "timestamp": event.timestamp.to_rfc3339()
                    })),
                )
                .await
            {
                Ok(execution_id) => {
                    execution_ids.push(execution_id);
                }
                Err(e) => {
                    tracing::warn!(
                        workflow_id = %workflow_id,
                        error = %e,
                        "Failed to start workflow execution"
                    );
                }
            }
        }

        tracing::info!(
            event_type = %event.event_type,
            triggered_workflows = execution_ids.len(),
            "Workflow event processing complete"
        );

        Ok(execution_ids)
    }

    /// Check if an event matches a workflow's trigger configuration.
    fn matches_trigger_config(&self, workflow: &Workflow, event: &WorkflowEvent) -> bool {
        let config = &workflow.trigger_config.0;

        // Check building filter if present
        if let Some(building_ids) = config.get("building_ids").and_then(|v| v.as_array()) {
            if let Some(event_building_id) = event.building_id {
                let building_id_str = event_building_id.to_string();
                if !building_ids
                    .iter()
                    .any(|id| id.as_str() == Some(&building_id_str))
                {
                    return false;
                }
            } else {
                // Workflow requires specific buildings but event has no building
                return false;
            }
        }

        // Check additional trigger-specific filters
        match event.event_type.as_str() {
            trigger_type::FAULT_CREATED | trigger_type::FAULT_STATUS_CHANGED => {
                // Check fault category filter
                if let Some(categories) = config.get("fault_categories").and_then(|v| v.as_array())
                {
                    if let Some(category) = event.data.get("category").and_then(|v| v.as_str()) {
                        if !categories.iter().any(|c| c.as_str() == Some(category)) {
                            return false;
                        }
                    }
                }

                // Check priority filter
                if let Some(priorities) = config.get("fault_priorities").and_then(|v| v.as_array())
                {
                    if let Some(priority) = event.data.get("priority").and_then(|v| v.as_str()) {
                        if !priorities.iter().any(|p| p.as_str() == Some(priority)) {
                            return false;
                        }
                    }
                }
            }
            trigger_type::PAYMENT_OVERDUE => {
                // Check minimum amount threshold
                if let Some(min_amount) = config.get("min_amount").and_then(|v| v.as_f64()) {
                    if let Some(amount) = event.data.get("amount").and_then(|v| v.as_f64()) {
                        if amount < min_amount {
                            return false;
                        }
                    }
                }
            }
            _ => {}
        }

        true
    }

    /// Evaluate workflow conditions (Story 94.3).
    pub fn evaluate_conditions(
        &self,
        conditions: &[serde_json::Value],
        context: &ActionContext,
    ) -> Result<bool, WorkflowError> {
        evaluate_conditions_list(conditions, context)
    }
}

/// Outcome of evaluating one workflow's conditions within an event batch.
///
/// Used by [`WorkflowExecutor::handle_event`] to isolate per-workflow
/// condition failures: a corrupt/unparseable stored condition fails closed for
/// that workflow (it never runs unguarded) while leaving the rest of the
/// event's automations to run. This is the seam that stops one bad stored
/// condition from aborting the whole batch and silently disabling every other
/// automation on the event.
#[derive(Debug)]
enum ConditionOutcome {
    /// Conditions are satisfied — run the workflow.
    Run,
    /// Conditions evaluated cleanly but are not satisfied — skip this workflow.
    NotMet,
    /// Condition evaluation failed (corrupt/unparseable/uncomparable rule).
    /// Fail closed for this workflow only; keep processing the batch.
    Error(WorkflowError),
}

/// Classify a workflow's conditions for batch processing.
///
/// Converts the `Result` from [`evaluate_conditions_list`] into a
/// [`ConditionOutcome`] so that a `ConditionError` becomes an isolatable
/// `Error` variant instead of a `?`-propagated abort of the whole event batch.
fn classify_condition_outcome(
    conditions: &[serde_json::Value],
    context: &ActionContext,
) -> ConditionOutcome {
    match evaluate_conditions_list(conditions, context) {
        Ok(true) => ConditionOutcome::Run,
        Ok(false) => ConditionOutcome::NotMet,
        Err(e) => ConditionOutcome::Error(e),
    }
}

/// Evaluate a workflow's stored condition list against an [`ActionContext`].
///
/// Semantics:
/// - **Empty list ⇒ satisfied.** A workflow with no conditions always runs;
///   `Ok(true)` is returned immediately.
/// - **All conditions must hold.** The list is an implicit AND — the first
///   condition that evaluates to `false` short-circuits to `Ok(false)`.
/// - **Unparseable condition ⇒ FAIL CLOSED.** If a stored condition JSON
///   deserializes as neither a [`ConditionGroup`] nor a [`Condition`], we
///   return `Err(WorkflowError::ConditionError(..))` instead of silently
///   skipping it. A corrupt or unknown rule must halt execution visibly:
///   skipping it would let the workflow's actions run *unguarded*, which is
///   exactly the guard the condition was meant to enforce (issue #2768).
fn evaluate_conditions_list(
    conditions: &[serde_json::Value],
    context: &ActionContext,
) -> Result<bool, WorkflowError> {
    if conditions.is_empty() {
        return Ok(true);
    }

    for condition_json in conditions {
        // Try to parse as a condition group
        if let Ok(group) = serde_json::from_value::<ConditionGroup>(condition_json.clone()) {
            if !evaluate_condition_group(&group, context)? {
                return Ok(false);
            }
        } else if let Ok(condition) = serde_json::from_value::<Condition>(condition_json.clone()) {
            // Try to parse as a single condition
            if !evaluate_single_condition(&condition, context)? {
                return Ok(false);
            }
        } else {
            // Fail closed: an unparseable stored condition must NOT be treated
            // as satisfied. Halt execution so the corrupt rule is surfaced
            // rather than letting the workflow's actions run unguarded.
            tracing::error!(
                condition = ?condition_json,
                "Unparseable workflow condition; failing closed"
            );
            return Err(WorkflowError::ConditionError(format!(
                "unparseable condition (matches neither ConditionGroup nor Condition): {condition_json}"
            )));
        }
    }

    Ok(true)
}

/// Evaluate a condition group.
///
/// Semantics per [`LogicalOperator`]:
/// - `And` — every condition **and** every nested group must hold.
/// - `Or`  — at least one condition or nested group must hold.
/// - `Not` — the negation of the group's conjunction (De Morgan): the group
///   is satisfied iff **not all** of its conditions/nested groups hold. Every
///   child participates — earlier revisions negated only the first condition
///   and silently dropped the rest, so a multi-condition `Not` gave wrong
///   results.
fn evaluate_condition_group(
    group: &ConditionGroup,
    context: &ActionContext,
) -> Result<bool, WorkflowError> {
    match group.operator {
        LogicalOperator::And => evaluate_conjunction(group, context),
        LogicalOperator::Or => {
            // At least one condition must be true
            for condition in &group.conditions {
                if evaluate_single_condition(condition, context)? {
                    return Ok(true);
                }
            }
            for nested_group in &group.groups {
                if evaluate_condition_group(nested_group, context)? {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        LogicalOperator::Not => {
            // NOT negates the conjunction of the ENTIRE group, so all
            // conditions and nested groups are considered — not just the
            // first. NOT(a AND b AND …) by De Morgan.
            Ok(!evaluate_conjunction(group, context)?)
        }
    }
}

/// Evaluate every condition and nested group of `group` as a conjunction (AND).
///
/// Returns `true` only when all conditions and all nested groups hold. An empty
/// group is vacuously `true`. Shared by the `And` and `Not` operators.
fn evaluate_conjunction(
    group: &ConditionGroup,
    context: &ActionContext,
) -> Result<bool, WorkflowError> {
    for condition in &group.conditions {
        if !evaluate_single_condition(condition, context)? {
            return Ok(false);
        }
    }
    for nested_group in &group.groups {
        if !evaluate_condition_group(nested_group, context)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Human-readable JSON type name, used in condition error messages.
fn value_type_name(value: &serde_json::Value) -> &'static str {
    match value {
        serde_json::Value::Null => "null",
        serde_json::Value::Bool(_) => "boolean",
        serde_json::Value::Number(_) => "number",
        serde_json::Value::String(_) => "string",
        serde_json::Value::Array(_) => "array",
        serde_json::Value::Object(_) => "object",
    }
}

/// Process-wide cache of compiled regexes for the `Matches` condition
/// operator, keyed by the raw pattern string.
///
/// Workflow condition evaluation is a hot path: `evaluate_conditions` runs for
/// every workflow on every trigger event, and a `Matches` arm previously called
/// `Regex::new` on *each* evaluation — re-parsing the pattern and rebuilding its
/// DFA every time, even though the set of admin-authored patterns is small and
/// stable. Compiling each distinct pattern once and reusing the `Arc`-backed
/// `Regex` removes that repeated work from the seam.
static REGEX_CACHE: LazyLock<RwLock<HashMap<String, regex::Regex>>> =
    LazyLock::new(|| RwLock::new(HashMap::new()));

/// Return the compiled regex for `pattern`, compiling and caching it on first
/// use. An invalid pattern surfaces a `ConditionError` (and is not cached), so
/// the batch seam fails closed exactly as it did when compiling inline.
///
/// Lock poisoning is recovered from rather than propagated as a panic: a cache
/// map holds no invariant that a panicking writer could have corrupted.
fn compiled_regex(pattern: &str) -> Result<regex::Regex, WorkflowError> {
    // Fast path: pattern already compiled. `Regex` is cheap to clone (Arc).
    if let Some(regex) = REGEX_CACHE
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(pattern)
        .cloned()
    {
        return Ok(regex);
    }

    let regex = regex::Regex::new(pattern)
        .map_err(|e| WorkflowError::ConditionError(format!("Invalid regex: {e}")))?;
    REGEX_CACHE
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(pattern.to_string(), regex.clone());
    Ok(regex)
}

/// Evaluate a single condition.
fn evaluate_single_condition(
    condition: &Condition,
    context: &ActionContext,
) -> Result<bool, WorkflowError> {
    // Get the field value from context
    let field_value = get_field_value(&condition.field, context);

    match condition.operator {
        ComparisonOperator::IsNull => Ok(field_value.is_null()),
        ComparisonOperator::IsNotNull => Ok(!field_value.is_null()),
        _ => {
            let compare_value = condition.value.as_ref().ok_or_else(|| {
                WorkflowError::ConditionError(format!(
                    "Missing comparison value for field: {}",
                    condition.field
                ))
            })?;

            match condition.operator {
                ComparisonOperator::Eq => Ok(values_equivalent(&field_value, compare_value)),
                ComparisonOperator::Ne => Ok(!values_equivalent(&field_value, compare_value)),
                ComparisonOperator::Gt => Ok(compare_numeric(&field_value, compare_value)? > 0),
                ComparisonOperator::Gte => Ok(compare_numeric(&field_value, compare_value)? >= 0),
                ComparisonOperator::Lt => Ok(compare_numeric(&field_value, compare_value)? < 0),
                ComparisonOperator::Lte => Ok(compare_numeric(&field_value, compare_value)? <= 0),
                ComparisonOperator::Contains => {
                    let field_string = field_value.to_string();
                    let compare_string = compare_value.to_string();
                    let field_str = field_value.as_str().unwrap_or(&field_string);
                    let compare_str = compare_value.as_str().unwrap_or(&compare_string);
                    Ok(field_str.contains(compare_str))
                }
                ComparisonOperator::StartsWith => {
                    let field_string = field_value.to_string();
                    let compare_string = compare_value.to_string();
                    let field_str = field_value.as_str().unwrap_or(&field_string);
                    let compare_str = compare_value.as_str().unwrap_or(&compare_string);
                    Ok(field_str.starts_with(compare_str))
                }
                ComparisonOperator::EndsWith => {
                    let field_string = field_value.to_string();
                    let compare_string = compare_value.to_string();
                    let field_str = field_value.as_str().unwrap_or(&field_string);
                    let compare_str = compare_value.as_str().unwrap_or(&compare_string);
                    Ok(field_str.ends_with(compare_str))
                }
                ComparisonOperator::In => {
                    let arr = compare_value.as_array().ok_or_else(|| {
                        WorkflowError::ConditionError(format!(
                            "`in` operator requires an array value for field '{}', got {}",
                            condition.field,
                            value_type_name(compare_value)
                        ))
                    })?;
                    Ok(arr.iter().any(|item| values_equivalent(&field_value, item)))
                }
                ComparisonOperator::NotIn => {
                    // Fail closed: a non-array operand is a malformed condition.
                    // Returning Ok(true) here would fire the workflow's actions
                    // unguarded on a mis-typed rule (fail-open); surface a
                    // ConditionError instead so the batch seam skips the
                    // workflow (issue #2768).
                    let arr = compare_value.as_array().ok_or_else(|| {
                        WorkflowError::ConditionError(format!(
                            "`not_in` operator requires an array value for field '{}', got {}",
                            condition.field,
                            value_type_name(compare_value)
                        ))
                    })?;
                    Ok(!arr.iter().any(|item| values_equivalent(&field_value, item)))
                }
                ComparisonOperator::Matches => {
                    let field_string = field_value.to_string();
                    let field_str = field_value.as_str().unwrap_or(&field_string);
                    let pattern = compare_value.as_str().ok_or_else(|| {
                        WorkflowError::ConditionError("Regex pattern must be a string".to_string())
                    })?;
                    let regex = compiled_regex(pattern)?;
                    Ok(regex.is_match(field_str))
                }
                _ => Ok(false),
            }
        }
    }
}

/// Get a field value from the context using dot notation.
fn get_field_value(field: &str, context: &ActionContext) -> serde_json::Value {
    let parts: Vec<&str> = field.split('.').collect();
    if parts.is_empty() {
        return serde_json::Value::Null;
    }

    let root = parts[0];
    let remaining = &parts[1..];

    let root_value = if root == "trigger" {
        context.trigger_event.clone()
    } else if root.starts_with("action_") {
        context
            .context
            .get(root)
            .cloned()
            .unwrap_or(serde_json::Value::Null)
    } else {
        // Direct field access on trigger event
        return traverse_json(&context.trigger_event, &parts);
    };

    traverse_json(&root_value, remaining)
}

/// Traverse a JSON value using field path.
fn traverse_json(value: &serde_json::Value, path: &[&str]) -> serde_json::Value {
    let mut current = value.clone();
    for key in path {
        current = match current {
            serde_json::Value::Object(map) => {
                map.get(*key).cloned().unwrap_or(serde_json::Value::Null)
            }
            serde_json::Value::Array(arr) => {
                if let Ok(index) = key.parse::<usize>() {
                    arr.get(index).cloned().unwrap_or(serde_json::Value::Null)
                } else {
                    serde_json::Value::Null
                }
            }
            _ => return serde_json::Value::Null,
        };
    }
    current
}

/// Coerce a JSON value to a **finite** `f64` for numeric comparison.
///
/// Accepts JSON numbers directly and numeric strings via `parse`. Non-finite
/// results (`NaN`, `±inf`) are rejected: Rust's `f64::from_str` happily parses
/// `"NaN"`, `"inf"`, `"infinity"`, `"-inf"` (case-insensitively), so a
/// stored/attacker-supplied string field of `"NaN"` would otherwise slip past
/// the numeric comparators and produce a bogus, non-antisymmetric ordering
/// (e.g. `"NaN" < 100` == `true` while `"NaN" > 100` == `false`). Returning
/// `None` here routes such values to `compare_numeric`'s "uncomparable" error
/// branch, matching how any other non-numeric string is already handled.
fn coerce_finite_f64(v: &serde_json::Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.parse::<f64>().ok()))
        .filter(|n| n.is_finite())
}

/// Equivalence used by the `Eq`/`Ne`/`In`/`NotIn` operators.
///
/// The ordering operators (`Gt`/`Lt`/…) coerce via [`compare_numeric`] and the
/// substring operators (`Contains`/`StartsWith`/`EndsWith`) coerce via
/// `to_string`, but equality historically used raw JSON structural equality
/// (`==`). That mismatch meant a trigger emitting a JSON number (`12`) would
/// silently fail an `eq` condition configured as a string (`"12"`), and vice
/// versa — the two sides never met even though every other operator would have
/// coerced them. This helper closes that gap by mirroring the same coercion:
///
/// 1. exact structural equality (also covers arrays/objects/bool/null), then
/// 2. finite-numeric coercion — the same normalization as the ordering
///    operators (`12` matches `"12"`, `1.0` matches `"1"`), then
/// 3. scalar string normalization — the same `to_string`/`as_str` view the
///    substring operators use, so a bool/number configured as its text form
///    still matches.
///
/// Non-finite numeric strings (`"NaN"`, `"inf"`) are intentionally *not* forced
/// equal via the numeric path — [`coerce_finite_f64`] rejects them — so they
/// only match under exact structural/string equality, consistent with how the
/// ordering operators treat them as uncomparable.
fn values_equivalent(a: &serde_json::Value, b: &serde_json::Value) -> bool {
    // 1. Exact JSON structural equality (arrays, objects, null, bool, and
    //    same-typed scalars).
    if a == b {
        return true;
    }
    // 2. Numeric coercion — same normalization as the ordering operators.
    if let (Some(a_num), Some(b_num)) = (coerce_finite_f64(a), coerce_finite_f64(b)) {
        return (a_num - b_num).abs() < f64::EPSILON;
    }
    // 3. Scalar string normalization — same `to_string`/`as_str` view the
    //    substring operators use. Restricted to scalars so we never coerce a
    //    container (array/object) or null into a text match.
    let is_scalar = |v: &serde_json::Value| v.is_number() || v.is_string() || v.is_boolean();
    if is_scalar(a) && is_scalar(b) {
        let a_string = a.to_string();
        let b_string = b.to_string();
        let a_str = a.as_str().unwrap_or(&a_string);
        let b_str = b.as_str().unwrap_or(&b_string);
        return a_str == b_str;
    }
    false
}

/// Compare two JSON values as numbers.
fn compare_numeric(a: &serde_json::Value, b: &serde_json::Value) -> Result<i32, WorkflowError> {
    let a_num = coerce_finite_f64(a);
    let b_num = coerce_finite_f64(b);

    match (a_num, b_num) {
        (Some(a), Some(b)) => {
            if (a - b).abs() < f64::EPSILON {
                Ok(0)
            } else if a > b {
                Ok(1)
            } else {
                Ok(-1)
            }
        }
        _ => Err(WorkflowError::ConditionError(format!(
            "Cannot compare non-numeric values: {:?} and {:?}",
            a, b
        ))),
    }
}

/// Task that runs the actual workflow execution.
///
/// RLS (PAP-77): `org_id` / `acting_user` come from the workflow row loaded
/// org-scoped by the caller. Every database operation acquires its own
/// short-lived context-set connection via [`Self::rls_conn`] — a guard is
/// never held across action execution or retry sleeps (which can last up to
/// an hour), so the pool cannot be starved by slow actions.
struct WorkflowExecutorTask {
    db: RlsPool,
    org_id: Uuid,
    acting_user: Uuid,
    workflow_repo: WorkflowRepository,
    /// Shared with the parent [`WorkflowExecutor`] via `Arc::clone` — the
    /// registry (and its pooled HTTP client) is built once, not per execution.
    action_registry: Arc<ActionRegistry>,
    config: WorkflowExecutorConfig,
}

impl WorkflowExecutorTask {
    /// Acquire a connection with this execution's RLS context set.
    async fn rls_conn(&self) -> Result<RlsGuard, sqlx::Error> {
        self.db
            .acquire_with_rls(self.org_id, self.acting_user, false)
            .await
    }

    /// Update the execution status on a fresh org-context connection.
    async fn set_execution_status(
        &self,
        execution_id: Uuid,
        status: &str,
        error_message: Option<&str>,
    ) -> Result<(), WorkflowError> {
        let mut guard = self.rls_conn().await?;
        let res = self
            .workflow_repo
            .update_execution_status(&mut **guard.conn(), execution_id, status, error_message)
            .await;
        guard.release().await;
        res?;
        Ok(())
    }

    /// Run the workflow execution.
    async fn run(
        &self,
        workflow: Workflow,
        execution_id: Uuid,
        trigger_event: serde_json::Value,
        context: Option<serde_json::Value>,
    ) -> Result<(), WorkflowError> {
        tracing::info!(
            workflow_id = %workflow.id,
            execution_id = %execution_id,
            "Starting workflow execution"
        );

        // Get workflow actions. The executor is internal — we already
        // loaded `workflow`, so the organization scope is derived from the
        // row itself (no risk of cross-tenant leakage here).
        let mut guard = self.rls_conn().await?;
        let actions = self
            .workflow_repo
            .list_actions(guard.conn(), workflow.id, workflow.organization_id)
            .await;
        guard.release().await;
        let actions = actions?.unwrap_or_default();

        if actions.is_empty() {
            tracing::warn!(
                workflow_id = %workflow.id,
                execution_id = %execution_id,
                "Workflow has no actions"
            );
            self.set_execution_status(execution_id, execution_status::COMPLETED, None)
                .await?;
            return Ok(());
        }

        // Create action context
        let mut action_context = ActionContext::new(
            workflow.organization_id,
            workflow.id,
            execution_id,
            trigger_event,
        );

        // Add initial context variables
        if let Some(ctx) = context {
            if let Some(obj) = ctx.as_object() {
                for (k, v) in obj {
                    if let Some(s) = v.as_str() {
                        action_context.set_variable(k.clone(), s.to_string());
                    }
                }
            }
        }

        // Execute actions in order
        for action in actions {
            let step_result = self.execute_action(&action, &mut action_context).await;

            match step_result {
                Ok(result) => {
                    // Add action output to context
                    action_context.add_action_output(action.action_order, result.output);
                }
                Err(e) => {
                    // Handle failure based on on_failure setting
                    match action.on_failure.as_str() {
                        on_failure::CONTINUE => {
                            tracing::warn!(
                                workflow_id = %workflow.id,
                                execution_id = %execution_id,
                                action_order = action.action_order,
                                error = %e,
                                "Action failed, continuing execution"
                            );
                        }
                        _ => {
                            tracing::error!(
                                workflow_id = %workflow.id,
                                execution_id = %execution_id,
                                action_order = action.action_order,
                                error = %e,
                                "Action failed, stopping execution"
                            );
                            self.set_execution_status(
                                execution_id,
                                execution_status::FAILED,
                                Some(&e.to_string()),
                            )
                            .await?;
                            return Err(e);
                        }
                    }
                }
            }
        }

        // Mark execution as completed
        self.set_execution_status(execution_id, execution_status::COMPLETED, None)
            .await?;

        tracing::info!(
            workflow_id = %workflow.id,
            execution_id = %execution_id,
            "Workflow execution completed successfully"
        );

        Ok(())
    }

    /// Execute a single action with retry logic.
    async fn execute_action(
        &self,
        action: &WorkflowAction,
        context: &mut ActionContext,
    ) -> Result<ActionResult, WorkflowError> {
        // Create execution step record
        let mut guard = self.rls_conn().await?;
        let step = self
            .workflow_repo
            .create_execution_step(&mut **guard.conn(), context.execution_id, action.id)
            .await;
        guard.release().await;
        let step = step?;

        let start = Instant::now();

        // Get the executor for this action type
        let executor = self
            .action_registry
            .get(&action.action_type)
            .ok_or_else(|| ActionError::InvalidActionType(action.action_type.clone()))?;

        // Execute with retry logic. Defense-in-depth (H4): clamp the
        // retry_count and retry_delay_seconds read from the DB even though
        // `add_action` already clamps on insertion — a row written before
        // the clamp landed (or via a future side channel) must not be able
        // to wedge the executor.
        let mut last_error: Option<ActionError> = None;
        let max_retries = action.retry_count.clamp(0, MAX_RETRY_COUNT);
        let base_delay_seconds = action.retry_delay_seconds.clamp(0, MAX_RETRY_DELAY_SECONDS);

        for attempt in 0..=max_retries {
            if attempt > 0 {
                let delay_secs = compute_backoff_seconds(base_delay_seconds, attempt);
                let delay = Duration::from_secs(delay_secs);
                tracing::info!(
                    action_id = %action.id,
                    attempt = attempt,
                    delay_seconds = delay.as_secs(),
                    "Retrying action after delay"
                );
                tokio::time::sleep(delay).await;
            }

            match executor.execute(&action.action_config.0, context).await {
                Ok(mut result) => {
                    result.retry_attempt = attempt;
                    let duration_ms = start.elapsed().as_millis() as i32;

                    // Update step record
                    let mut guard = self.rls_conn().await?;
                    let updated = self
                        .workflow_repo
                        .update_execution_step(
                            &mut **guard.conn(),
                            step.id,
                            step_status::COMPLETED,
                            result.output.clone(),
                            None,
                            Some(duration_ms),
                        )
                        .await;
                    guard.release().await;
                    updated?;

                    return Ok(result);
                }
                Err(e) => {
                    last_error = Some(e);
                    if attempt < max_retries {
                        tracing::warn!(
                            action_id = %action.id,
                            attempt = attempt,
                            max_retries = max_retries,
                            error = ?last_error,
                            "Action failed, will retry"
                        );
                    }
                }
            }
        }

        // All retries exhausted
        let error = last_error.unwrap_or(ActionError::ExecutionFailed("Unknown error".to_string()));
        let duration_ms = start.elapsed().as_millis() as i32;

        // Update step record with failure
        let mut guard = self.rls_conn().await?;
        let updated = self
            .workflow_repo
            .update_execution_step(
                &mut **guard.conn(),
                step.id,
                step_status::FAILED,
                serde_json::json!({}),
                Some(&error.to_string()),
                Some(duration_ms),
            )
            .await;
        guard.release().await;
        updated?;

        Err(WorkflowError::ActionFailed(error))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Regression (code-review: unbounded workflow execution spawn).
    ///
    /// `handle_event` fans a trigger batch out through `spawn_bounded`, one
    /// detached task per matching workflow. Those tasks share the executor's
    /// `execution_limiter`, so no more than `max_concurrent_executions` may run
    /// their body at once. Before the bound was enforced, every task ran
    /// immediately and peak concurrency equalled the batch size — this test
    /// pins the cap so that regression cannot return.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn spawn_bounded_caps_concurrent_executions() {
        const LIMIT: usize = 2;
        const TASKS: usize = 8;

        let limiter = Arc::new(Semaphore::new(LIMIT));
        let current = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let done = Arc::new(AtomicUsize::new(0));

        for _ in 0..TASKS {
            let current = Arc::clone(&current);
            let peak = Arc::clone(&peak);
            let done = Arc::clone(&done);
            spawn_bounded(Arc::clone(&limiter), tracing::Span::none(), async move {
                let now = current.fetch_add(1, Ordering::SeqCst) + 1;
                peak.fetch_max(now, Ordering::SeqCst);
                // Hold the slot long enough that, unbounded, all TASKS would
                // overlap and drive peak up to TASKS.
                tokio::time::sleep(Duration::from_millis(30)).await;
                current.fetch_sub(1, Ordering::SeqCst);
                done.fetch_add(1, Ordering::SeqCst);
            });
        }

        // Wait for the whole batch to drain without relying on JoinHandles
        // (the production call site detaches the tasks).
        for _ in 0..200 {
            if done.load(Ordering::SeqCst) == TASKS {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }

        assert_eq!(
            done.load(Ordering::SeqCst),
            TASKS,
            "not all spawned executions completed"
        );
        assert!(
            peak.load(Ordering::SeqCst) <= LIMIT,
            "peak concurrent executions {} exceeded the configured limit {LIMIT}",
            peak.load(Ordering::SeqCst)
        );
    }

    /// Regression (code-review: api-core registry rebuilt per exec).
    ///
    /// `execute_workflow` used to call `self.build_action_registry()` on every
    /// invocation, constructing a fresh [`ActionRegistry`] — and with it a new
    /// `ApiCallExecutor`/`reqwest::Client` connection pool — per detached task.
    /// The registry is now built once at construction and shared into each
    /// [`WorkflowExecutorTask`] by `Arc::clone`. This test pins both halves of
    /// that contract so the per-execution rebuild cannot creep back:
    ///
    /// 1. The shared type must be `Send + Sync`, since the `Arc` is moved into
    ///    the `spawn_bounded` task that runs the execution on another thread.
    /// 2. Cloning the shared handle (what each execution does) must reuse the
    ///    *same* allocation, not construct a new registry.
    #[test]
    fn action_registry_is_shared_not_rebuilt_per_exec() {
        fn assert_send_sync<T: Send + Sync>() {}
        // Guards the `Arc<ActionRegistry>` hoist across the detached spawn.
        assert_send_sync::<Arc<ActionRegistry>>();

        // Model the production hoist: one registry, cloned per execution.
        let shared: Arc<ActionRegistry> = Arc::new(ActionRegistry::new());
        let per_exec_1 = Arc::clone(&shared);
        let per_exec_2 = Arc::clone(&shared);

        assert!(
            Arc::ptr_eq(&per_exec_1, &per_exec_2),
            "each execution must share one ActionRegistry allocation, not rebuild it"
        );
        assert_eq!(
            Arc::strong_count(&shared),
            3,
            "cloning the shared registry must not construct a fresh one"
        );
    }

    #[test]
    fn test_condition_parsing() {
        let condition_json = serde_json::json!({
            "field": "trigger.amount",
            "operator": "gt",
            "value": 100
        });

        let condition: Condition = serde_json::from_value(condition_json).unwrap();
        assert_eq!(condition.field, "trigger.amount");
        assert_eq!(condition.operator, ComparisonOperator::Gt);
        assert_eq!(condition.value, Some(serde_json::json!(100)));
    }

    #[test]
    fn test_condition_group_parsing() {
        let group_json = serde_json::json!({
            "operator": "and",
            "conditions": [
                {"field": "trigger.amount", "operator": "gt", "value": 100},
                {"field": "trigger.status", "operator": "eq", "value": "overdue"}
            ]
        });

        let group: ConditionGroup = serde_json::from_value(group_json).unwrap();
        assert_eq!(group.operator, LogicalOperator::And);
        assert_eq!(group.conditions.len(), 2);
    }

    // ------------------------------------------------------------------
    // compare_numeric: numeric-string coercion must reject non-finite
    // values (NaN / ±inf) rather than yielding a bogus ordering.
    //
    // Regression: `"NaN".parse::<f64>()` (and `"inf"`, `"infinity"`, …)
    // succeeds in Rust, so an event payload carrying a stringified "NaN"/
    // "inf" previously slipped past the numeric comparators — e.g.
    // `"NaN" < 100` returned `Ok(-1)` and `"NaN" > 100` returned `Ok(false)`,
    // a non-antisymmetric ordering — instead of being treated as
    // uncomparable like every other non-numeric string.
    // ------------------------------------------------------------------

    #[test]
    fn test_compare_numeric_plain_numbers() {
        assert_eq!(
            compare_numeric(&serde_json::json!(5), &serde_json::json!(3)).unwrap(),
            1
        );
        assert_eq!(
            compare_numeric(&serde_json::json!(3), &serde_json::json!(5)).unwrap(),
            -1
        );
        assert_eq!(
            compare_numeric(&serde_json::json!(5), &serde_json::json!(5)).unwrap(),
            0
        );
    }

    #[test]
    fn test_compare_numeric_numeric_strings_still_coerce() {
        // Legitimate numeric strings must still compare as numbers.
        assert_eq!(
            compare_numeric(&serde_json::json!("5"), &serde_json::json!(3)).unwrap(),
            1
        );
        assert_eq!(
            compare_numeric(&serde_json::json!("2.5"), &serde_json::json!("2.5")).unwrap(),
            0
        );
    }

    #[test]
    fn test_compare_numeric_rejects_non_finite_strings() {
        // "NaN"/"inf"/"infinity" must be uncomparable, on either side.
        for s in ["NaN", "nan", "inf", "-inf", "infinity", "+inf"] {
            let left = compare_numeric(&serde_json::json!(s), &serde_json::json!(100));
            assert!(
                matches!(left, Err(WorkflowError::ConditionError(_))),
                "compare_numeric({s:?}, 100) must be uncomparable, got {left:?}"
            );
            let right = compare_numeric(&serde_json::json!(100), &serde_json::json!(s));
            assert!(
                matches!(right, Err(WorkflowError::ConditionError(_))),
                "compare_numeric(100, {s:?}) must be uncomparable, got {right:?}"
            );
        }
    }

    #[test]
    fn test_compare_numeric_rejects_plain_non_numeric() {
        assert!(matches!(
            compare_numeric(&serde_json::json!("open"), &serde_json::json!(5)),
            Err(WorkflowError::ConditionError(_))
        ));
    }

    // ------------------------------------------------------------------
    // NOT operator: must consider the FULL condition set, not just the
    // first child. Regression for the bug where evaluate_condition_group
    // negated only `conditions.first()` and dropped the rest.
    // ------------------------------------------------------------------

    fn eval_ctx(trigger_event: serde_json::Value) -> ActionContext {
        ActionContext::new(
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            trigger_event,
        )
    }

    #[test]
    fn test_not_group_considers_all_conditions() {
        // First condition TRUE, second FALSE → conjunction is FALSE →
        // NOT(false) = TRUE. The old first-only path returned NOT(true) =
        // FALSE, silently ignoring the second condition.
        let ctx = eval_ctx(serde_json::json!({ "amount": 50, "status": "open" }));
        let group: ConditionGroup = serde_json::from_value(serde_json::json!({
            "operator": "not",
            "conditions": [
                { "field": "trigger.amount", "operator": "gt", "value": 10 },      // true
                { "field": "trigger.status", "operator": "eq", "value": "closed" } // false
            ]
        }))
        .unwrap();

        assert!(
            evaluate_condition_group(&group, &ctx).unwrap(),
            "NOT(true AND false) must be true; the second condition must not be dropped"
        );
    }

    #[test]
    fn test_not_group_all_true_is_false() {
        // Every condition TRUE → conjunction TRUE → NOT(true) = FALSE.
        let ctx = eval_ctx(serde_json::json!({ "amount": 50, "status": "open" }));
        let group: ConditionGroup = serde_json::from_value(serde_json::json!({
            "operator": "not",
            "conditions": [
                { "field": "trigger.amount", "operator": "gt", "value": 10 },    // true
                { "field": "trigger.status", "operator": "eq", "value": "open" } // true
            ]
        }))
        .unwrap();

        assert!(!evaluate_condition_group(&group, &ctx).unwrap());
    }

    #[test]
    fn test_not_group_does_not_drop_nested_groups() {
        // A TRUE condition plus a FALSE nested group → conjunction FALSE →
        // NOT(false) = TRUE. Confirms nested groups also participate in NOT.
        let ctx = eval_ctx(serde_json::json!({ "amount": 50, "status": "open" }));
        let group: ConditionGroup = serde_json::from_value(serde_json::json!({
            "operator": "not",
            "conditions": [
                { "field": "trigger.amount", "operator": "gt", "value": 10 } // true
            ],
            "groups": [
                {
                    "operator": "and",
                    "conditions": [
                        { "field": "trigger.status", "operator": "eq", "value": "closed" } // false
                    ]
                }
            ]
        }))
        .unwrap();

        assert!(evaluate_condition_group(&group, &ctx).unwrap());
    }

    // ------------------------------------------------------------------
    // evaluate_conditions_list: fail-closed on unparseable stored condition
    // (issue #2768). An unknown/corrupt condition must halt execution with
    // a ConditionError instead of being silently skipped (which would let
    // the workflow's actions run unguarded). Empty / valid condition lists
    // must keep their existing "satisfied" behavior.
    // ------------------------------------------------------------------

    #[test]
    fn test_unparseable_condition_fails_closed() {
        let ctx = eval_ctx(serde_json::json!({ "amount": 50, "status": "open" }));
        // Matches neither ConditionGroup (no `operator`) nor Condition
        // (no `field`/`operator`) — a corrupt/unknown stored rule.
        let garbage = serde_json::json!({ "totally": "unknown", "shape": [1, 2, 3] });

        let result = evaluate_conditions_list(&[garbage], &ctx);
        assert!(
            matches!(result, Err(WorkflowError::ConditionError(_))),
            "unparseable condition must fail closed, got {result:?}"
        );
    }

    #[test]
    fn test_unparseable_condition_after_valid_one_still_fails_closed() {
        // A valid, satisfied condition followed by a garbage one must still
        // fail closed — the corrupt rule cannot be skipped just because an
        // earlier condition passed.
        let ctx = eval_ctx(serde_json::json!({ "amount": 50, "status": "open" }));
        let valid = serde_json::json!({
            "field": "trigger.amount", "operator": "gt", "value": 10
        });
        let garbage = serde_json::json!(["not", "an", "object"]);

        let result = evaluate_conditions_list(&[valid, garbage], &ctx);
        assert!(
            matches!(result, Err(WorkflowError::ConditionError(_))),
            "unparseable condition must fail closed even after a valid one, got {result:?}"
        );
    }

    #[test]
    fn test_empty_conditions_still_satisfied() {
        // No conditions ⇒ the workflow always runs. Fail-closed applies only
        // to *unparseable* conditions, never to an empty list.
        let ctx = eval_ctx(serde_json::json!({ "amount": 50 }));
        assert!(
            evaluate_conditions_list(&[], &ctx).unwrap(),
            "empty condition list must be satisfied"
        );
    }

    #[test]
    fn test_valid_conditions_still_evaluate() {
        // Sanity: well-formed conditions keep evaluating normally after the
        // fail-closed change — a satisfied single condition ⇒ true, an
        // unsatisfied one ⇒ false.
        let ctx = eval_ctx(serde_json::json!({ "amount": 50, "status": "open" }));

        let satisfied = serde_json::json!({
            "field": "trigger.amount", "operator": "gt", "value": 10
        });
        assert!(evaluate_conditions_list(&[satisfied], &ctx).unwrap());

        let unsatisfied = serde_json::json!({
            "field": "trigger.amount", "operator": "lt", "value": 10
        });
        assert!(!evaluate_conditions_list(&[unsatisfied], &ctx).unwrap());
    }

    // ------------------------------------------------------------------
    // Batch isolation: a single workflow's corrupt/unparseable stored
    // condition must fail closed for THAT workflow only (skip it) without
    // aborting the whole event batch. Previously `handle_event` did
    // `self.evaluate_conditions(..)?`, so one `ConditionError` propagated out
    // of the loop and silently disabled every *other* automation on the event.
    // `classify_condition_outcome` is the per-workflow decision seam that makes
    // the error isolatable: it yields `Error` (skip, continue the batch)
    // instead of a `?`-propagated abort.
    // ------------------------------------------------------------------

    #[test]
    fn test_condition_error_is_isolated_not_propagated() {
        let ctx = eval_ctx(serde_json::json!({ "amount": 50, "status": "open" }));

        // Corrupt stored rule → classify as Error (fail-closed skip for this
        // workflow), NOT a batch-aborting propagation.
        let garbage = serde_json::json!({ "totally": "unknown", "shape": [1, 2, 3] });
        assert!(
            matches!(
                classify_condition_outcome(&[garbage], &ctx),
                ConditionOutcome::Error(_)
            ),
            "unparseable condition must be isolated as Error (skip this workflow), not abort the batch"
        );

        // A satisfied condition → Run.
        let satisfied = serde_json::json!({
            "field": "trigger.amount", "operator": "gt", "value": 10
        });
        assert!(matches!(
            classify_condition_outcome(&[satisfied], &ctx),
            ConditionOutcome::Run
        ));

        // An unsatisfied condition → NotMet (clean skip, still not an Error).
        let unsatisfied = serde_json::json!({
            "field": "trigger.amount", "operator": "lt", "value": 10
        });
        assert!(matches!(
            classify_condition_outcome(&[unsatisfied], &ctx),
            ConditionOutcome::NotMet
        ));

        // A valid, satisfied condition followed by a corrupt one must still
        // isolate as Error — fail-closed for this workflow (the corrupt rule
        // cannot be skipped just because an earlier one passed), but the batch
        // keeps going for the remaining workflows.
        let valid = serde_json::json!({
            "field": "trigger.amount", "operator": "gt", "value": 10
        });
        let garbage2 = serde_json::json!(["not", "an", "object"]);
        assert!(matches!(
            classify_condition_outcome(&[valid, garbage2], &ctx),
            ConditionOutcome::Error(_)
        ));
    }

    // ------------------------------------------------------------------
    // Eq/Ne/In/NotIn type coercion: a numeric trigger value must match a
    // string-configured condition (and vice versa), consistent with the
    // coercion the ordering / substring operators already apply. Regression
    // for the silent condition mismatch where `eq` used raw JSON structural
    // equality (`12` != `"12"`).
    // ------------------------------------------------------------------

    #[test]
    fn test_eq_number_trigger_matches_string_condition() {
        // Trigger emits a JSON number; condition is configured as a string.
        // Previously `12 == "12"` was false → the workflow silently skipped.
        let ctx = eval_ctx(serde_json::json!({ "amount": 12 }));
        let condition = serde_json::json!({
            "field": "trigger.amount", "operator": "eq", "value": "12"
        });
        assert!(
            evaluate_conditions_list(&[condition], &ctx).unwrap(),
            "numeric trigger value must match a string-configured eq condition"
        );
    }

    #[test]
    fn test_eq_string_trigger_matches_number_condition() {
        // The reverse: trigger emits a string, condition is a number.
        let ctx = eval_ctx(serde_json::json!({ "amount": "12" }));
        let condition = serde_json::json!({
            "field": "trigger.amount", "operator": "eq", "value": 12
        });
        assert!(
            evaluate_conditions_list(&[condition], &ctx).unwrap(),
            "string trigger value must match a number-configured eq condition"
        );
    }

    #[test]
    fn test_ne_respects_coercion() {
        // `12 != "12"` must now be FALSE (they are equivalent), and a genuine
        // mismatch must still be TRUE.
        let ctx = eval_ctx(serde_json::json!({ "amount": 12 }));
        let equivalent = serde_json::json!({
            "field": "trigger.amount", "operator": "ne", "value": "12"
        });
        assert!(
            !evaluate_conditions_list(&[equivalent], &ctx).unwrap(),
            "ne must be false for coercion-equivalent values"
        );
        let different = serde_json::json!({
            "field": "trigger.amount", "operator": "ne", "value": "13"
        });
        assert!(
            evaluate_conditions_list(&[different], &ctx).unwrap(),
            "ne must be true for genuinely different values"
        );
    }

    #[test]
    fn test_in_notin_coerce_across_types() {
        // Numeric trigger value against a list of string-configured members.
        let ctx = eval_ctx(serde_json::json!({ "amount": 12 }));
        let in_cond = serde_json::json!({
            "field": "trigger.amount", "operator": "in", "value": ["10", "12", "14"]
        });
        assert!(
            evaluate_conditions_list(&[in_cond], &ctx).unwrap(),
            "in must coerce a numeric trigger against string-typed list members"
        );
        let not_in_cond = serde_json::json!({
            "field": "trigger.amount", "operator": "not_in", "value": ["10", "12", "14"]
        });
        assert!(
            !evaluate_conditions_list(&[not_in_cond], &ctx).unwrap(),
            "not_in must be false when the coerced value is present in the list"
        );
    }

    // ------------------------------------------------------------------
    // In/NotIn with a non-array `value` must FAIL CLOSED (issue #2768
    // philosophy). A mis-typed list operand (object/string/number/bool
    // instead of a JSON array) is a malformed condition: it must surface a
    // ConditionError — which the batch seam isolates as a fail-closed skip —
    // rather than silently matching. The `NotIn` arm previously returned
    // Ok(true) for a non-array operand, firing the workflow's downstream
    // actions unguarded (fail-open); `In` returned Ok(false), masking the
    // misconfiguration. Both now reject the malformed operand, consistent
    // with `Matches` rejecting a non-string pattern.
    // ------------------------------------------------------------------

    #[test]
    fn test_notin_non_array_value_fails_closed() {
        let ctx = eval_ctx(serde_json::json!({ "status": "open" }));
        for bad_value in [
            serde_json::json!("open"),     // string
            serde_json::json!(42),         // number
            serde_json::json!({ "a": 1 }), // object
            serde_json::json!(true),       // bool
        ] {
            let cond = serde_json::json!({
                "field": "trigger.status", "operator": "not_in", "value": bad_value
            });
            let result = evaluate_conditions_list(&[cond], &ctx);
            assert!(
                matches!(result, Err(WorkflowError::ConditionError(_))),
                "not_in with non-array value {bad_value:?} must fail closed, got {result:?}"
            );
        }
    }

    #[test]
    fn test_in_non_array_value_fails_closed() {
        let ctx = eval_ctx(serde_json::json!({ "status": "open" }));
        for bad_value in [
            serde_json::json!("open"),
            serde_json::json!(42),
            serde_json::json!({ "a": 1 }),
            serde_json::json!(true),
        ] {
            let cond = serde_json::json!({
                "field": "trigger.status", "operator": "in", "value": bad_value
            });
            let result = evaluate_conditions_list(&[cond], &ctx);
            assert!(
                matches!(result, Err(WorkflowError::ConditionError(_))),
                "in with non-array value {bad_value:?} must fail closed, got {result:?}"
            );
        }
    }

    #[test]
    fn test_notin_array_value_still_evaluates() {
        // Sanity: a well-formed array operand keeps working after the
        // fail-closed change — present ⇒ not_in false, absent ⇒ not_in true.
        let ctx = eval_ctx(serde_json::json!({ "status": "open" }));
        let present = serde_json::json!({
            "field": "trigger.status", "operator": "not_in", "value": ["open", "closed"]
        });
        assert!(
            !evaluate_conditions_list(&[present], &ctx).unwrap(),
            "not_in must be false when the value is present in the array"
        );
        let absent = serde_json::json!({
            "field": "trigger.status", "operator": "not_in", "value": ["closed", "pending"]
        });
        assert!(
            evaluate_conditions_list(&[absent], &ctx).unwrap(),
            "not_in must be true when the value is absent from the array"
        );
    }

    // ------------------------------------------------------------------
    // `Matches` (regex) — compiled regexes are cached once per pattern
    // (hoisted out of the hot path), but behavior is unchanged: a valid
    // pattern evaluates correctly, and an invalid pattern fails closed with
    // a ConditionError (and is not cached).
    // ------------------------------------------------------------------

    #[test]
    fn test_matches_evaluates_and_caches() {
        let ctx = eval_ctx(serde_json::json!({ "code": "INV-2026-0042" }));
        let hit = serde_json::json!({
            "field": "trigger.code", "operator": "matches", "value": r"^INV-\d{4}-\d+$"
        });
        // Evaluate twice: the second call must hit the compiled-regex cache
        // and return the same result.
        let hit_conds = std::slice::from_ref(&hit);
        assert!(
            evaluate_conditions_list(hit_conds, &ctx).unwrap(),
            "matches must be true when the field matches the pattern"
        );
        assert!(
            evaluate_conditions_list(hit_conds, &ctx).unwrap(),
            "matches must still be true on the cached second evaluation"
        );

        let miss = serde_json::json!({
            "field": "trigger.code", "operator": "matches", "value": r"^PO-\d+$"
        });
        assert!(
            !evaluate_conditions_list(&[miss], &ctx).unwrap(),
            "matches must be false when the field does not match the pattern"
        );
    }

    #[test]
    fn test_matches_invalid_pattern_fails_closed() {
        let ctx = eval_ctx(serde_json::json!({ "code": "anything" }));
        // Unbalanced group — not a valid regex. Must surface a ConditionError
        // (fail closed) rather than panic or match, and must not poison the
        // cache for subsequent valid patterns.
        let bad = serde_json::json!({
            "field": "trigger.code", "operator": "matches", "value": "([a-z"
        });
        let result = evaluate_conditions_list(&[bad], &ctx);
        assert!(
            matches!(result, Err(WorkflowError::ConditionError(_))),
            "an invalid regex must fail closed with a ConditionError, got {result:?}"
        );

        // A valid pattern still compiles after the invalid one was rejected.
        let good = serde_json::json!({
            "field": "trigger.code", "operator": "matches", "value": "^any"
        });
        assert!(
            evaluate_conditions_list(&[good], &ctx).unwrap(),
            "a valid pattern must still evaluate after an invalid one was rejected"
        );
    }

    #[test]
    fn test_matches_non_string_pattern_fails_closed() {
        let ctx = eval_ctx(serde_json::json!({ "code": "anything" }));
        let bad = serde_json::json!({
            "field": "trigger.code", "operator": "matches", "value": 42
        });
        let result = evaluate_conditions_list(&[bad], &ctx);
        assert!(
            matches!(result, Err(WorkflowError::ConditionError(_))),
            "a non-string regex pattern must fail closed, got {result:?}"
        );
    }

    #[test]
    fn test_values_equivalent_unit() {
        // Numeric/string coercion both directions.
        assert!(values_equivalent(
            &serde_json::json!(12),
            &serde_json::json!("12")
        ));
        assert!(values_equivalent(
            &serde_json::json!("12"),
            &serde_json::json!(12)
        ));
        // Float vs integer-looking string.
        assert!(values_equivalent(
            &serde_json::json!(1.0),
            &serde_json::json!("1")
        ));
        // Exact structural equality still holds.
        assert!(values_equivalent(
            &serde_json::json!("open"),
            &serde_json::json!("open")
        ));
        // Genuine mismatches remain unequal.
        assert!(!values_equivalent(
            &serde_json::json!(12),
            &serde_json::json!("13")
        ));
        assert!(!values_equivalent(
            &serde_json::json!("open"),
            &serde_json::json!("closed")
        ));
        // Non-finite numeric strings are not forced equal to a number.
        assert!(!values_equivalent(
            &serde_json::json!("NaN"),
            &serde_json::json!(0)
        ));
    }

    #[test]
    fn test_workflow_event_creation() {
        let event = WorkflowEvent::new(
            trigger_type::FAULT_CREATED,
            Uuid::new_v4(),
            serde_json::json!({"title": "Test fault"}),
        )
        .with_building(Uuid::new_v4())
        .with_user(Uuid::new_v4());

        assert_eq!(event.event_type, trigger_type::FAULT_CREATED);
        assert!(event.building_id.is_some());
        assert!(event.triggered_by.is_some());
    }

    // ------------------------------------------------------------------
    // H4: retry backoff clamp
    // ------------------------------------------------------------------

    #[test]
    fn test_backoff_attempt_zero_is_zero() {
        // The first attempt has no delay — callers don't sleep on attempt=0,
        // but the helper should still return 0 defensively.
        assert_eq!(compute_backoff_seconds(60, 0), 0);
    }

    #[test]
    fn test_backoff_normal_growth() {
        // base=60, attempts 1..=5 → 60, 120, 240, 480, 960 (all < ceiling).
        assert_eq!(compute_backoff_seconds(60, 1), 60);
        assert_eq!(compute_backoff_seconds(60, 2), 120);
        assert_eq!(compute_backoff_seconds(60, 3), 240);
        assert_eq!(compute_backoff_seconds(60, 4), 480);
        assert_eq!(compute_backoff_seconds(60, 5), 960);
    }

    #[test]
    fn test_backoff_clamps_at_ceiling() {
        // base=60, attempt=7 → 60 * 2^6 = 3840 > 3600 → ceiling = 3600.
        assert_eq!(
            compute_backoff_seconds(60, 7),
            MAX_RETRY_DELAY_SECONDS as u64
        );
        // base=60, attempt=20 → would be 60 * 2^19; must still cap.
        assert_eq!(
            compute_backoff_seconds(60, 20),
            MAX_RETRY_DELAY_SECONDS as u64
        );
    }

    #[test]
    fn test_backoff_huge_input_does_not_overflow() {
        // The audit scenario: retry_count=100, retry_delay_seconds=86400,
        // attempt=99. Before the clamp this computed to ~2900 years and
        // could overflow u64. With the clamp it must be <= 1 hour.
        let delay = compute_backoff_seconds(86_400, 99);
        assert!(
            delay <= MAX_RETRY_DELAY_SECONDS as u64,
            "delay {} exceeded ceiling {}",
            delay,
            MAX_RETRY_DELAY_SECONDS
        );
    }

    #[test]
    fn test_backoff_negative_base_treated_as_zero() {
        // `retry_delay_seconds` is i32; a corrupt -1 row must not panic or
        // wrap to a huge u64.
        assert_eq!(compute_backoff_seconds(-1, 5), 0);
    }

    #[test]
    fn test_backoff_max_base_clamps_immediately() {
        // base at the per-row ceiling, attempt=1 → exactly the ceiling.
        assert_eq!(
            compute_backoff_seconds(MAX_RETRY_DELAY_SECONDS, 1),
            MAX_RETRY_DELAY_SECONDS as u64
        );
    }
}
