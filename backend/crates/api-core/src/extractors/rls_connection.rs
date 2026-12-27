//! RLS-enabled database connection extractor.
//!
//! This module provides a request-scoped database connection with Row-Level Security
//! context properly set. Unlike pool-level approaches, this ensures RLS context is
//! bound to the exact connection used for queries.
//!
//! # Security
//!
//! The connection is acquired with RLS context set before being handed to handlers.
//! **IMPORTANT**: Call `release()` when done to clear RLS context before returning
//! the connection to the pool. This prevents context bleeding between requests.
//!
//! # Usage
//!
//! ```rust,ignore
//! async fn handler(
//!     mut rls: RlsConnection,
//! ) -> Result<Json<Response>, StatusCode> {
//!     // Use rls.conn() for all database operations
//!     let items = sqlx::query_as("SELECT * FROM items")
//!         .fetch_all(rls.conn())
//!         .await?;
//!
//!     // IMPORTANT: Release clears RLS context before returning connection to pool
//!     rls.release().await;
//!
//!     Ok(Json(items))
//! }
//! ```
//!
//! # Context Bleeding Prevention
//!
//! Without calling `release()`, the RLS context (including super-admin privileges)
//! could persist on the pooled connection and affect subsequent requests that don't
//! use RLS extractors. Always call `release()` at the end of handler logic.

use crate::extractors::tenant::TenantMembershipProvider;
use crate::extractors::ValidatedTenantExtractor;
use axum::{
    extract::FromRequestParts,
    http::{request::Parts, StatusCode},
};
use common::TenantRole;
use sqlx::pool::PoolConnection;
use sqlx::Postgres;
use std::ops::{Deref, DerefMut};
use uuid::Uuid;

/// A database connection with RLS context set for the current request.
///
/// This extractor:
/// 1. Validates authentication via `ValidatedTenantExtractor`
/// 2. Acquires a dedicated connection from the pool
/// 3. Sets PostgreSQL RLS context (`set_request_context`) on that connection
/// 4. Provides the connection to handlers
///
/// # Connection Lifecycle
///
/// **CRITICAL**: Call `release()` when done with the connection to clear RLS context
/// before returning to the pool. This prevents privilege escalation from context bleeding.
///
/// # Example
///
/// ```rust,ignore
/// async fn get_building(
///     mut rls: RlsConnection,
///     Path(building_id): Path<Uuid>,
/// ) -> Result<Json<Building>, StatusCode> {
///     // RLS policies automatically filter by tenant
///     let building = sqlx::query_as::<_, Building>(
///         "SELECT * FROM buildings WHERE id = $1"
///     )
///     .bind(building_id)
///     .fetch_optional(rls.conn())
///     .await
///     .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
///     .ok_or(StatusCode::NOT_FOUND)?;
///
///     // Clear RLS context before returning connection to pool
///     rls.release().await;
///
///     Ok(Json(building))
/// }
/// ```
pub struct RlsConnection {
    conn: Option<PoolConnection<Postgres>>,
    tenant_id: Uuid,
    user_id: Uuid,
    role: TenantRole,
    released: bool,
}

impl RlsConnection {
    /// Get a mutable reference to the underlying connection.
    ///
    /// Use this for all database queries to ensure RLS context is applied.
    ///
    /// # Panics
    ///
    /// Panics if called after `release()` or `into_inner()`.
    pub fn conn(&mut self) -> &mut PoolConnection<Postgres> {
        self.conn.as_mut().expect("RlsConnection already released")
    }

    /// Get the tenant ID for this request.
    pub fn tenant_id(&self) -> Uuid {
        self.tenant_id
    }

    /// Get the user ID for this request.
    pub fn user_id(&self) -> Uuid {
        self.user_id
    }

    /// Get the user's role in this tenant.
    pub fn role(&self) -> TenantRole {
        self.role
    }

    /// Check if the user has at least the specified role level.
    pub fn has_role(&self, required: TenantRole) -> bool {
        self.role.level() >= required.level()
    }

    /// Check if the user is a super admin (bypasses RLS).
    pub fn is_super_admin(&self) -> bool {
        matches!(
            self.role,
            TenantRole::SuperAdmin | TenantRole::PlatformAdmin
        )
    }

    /// Release the connection back to the pool after clearing RLS context.
    ///
    /// **IMPORTANT**: Always call this when done with database operations to prevent
    /// RLS context from bleeding into subsequent requests using this pooled connection.
    ///
    /// This method:
    /// 1. Calls `clear_request_context()` on the connection
    /// 2. Returns the connection to the pool
    ///
    /// After calling `release()`, the connection can no longer be used.
    pub async fn release(&mut self) {
        if self.released {
            return;
        }

        if let Some(conn) = self.conn.take() {
            // Clear RLS context before returning to pool — or DISCARD the
            // connection if the clear FAILS, so a possibly RLS-bypassing
            // super-admin / global-read context can never bleed onto the next
            // checkout (issue #3583). Previously a failed clear was only logged
            // and the connection was returned to the pool still carrying the
            // elevated context. `clear_or_discard` is the single hardened
            // primitive shared with `RlsGuard::release`, `acquire_public`, and
            // the `Drop` path (via `spawn_clear_context`).
            db::tenant_context::clear_or_discard(
                conn,
                &format!(
                    "RlsConnection(tenant={}, user={}, role={:?})",
                    self.tenant_id, self.user_id, self.role
                ),
            )
            .await;
        }

        self.released = true;
    }

    /// Consume the RlsConnection and return the raw connection WITHOUT clearing context.
    ///
    /// **WARNING**: This bypasses the safety mechanism. Only use if you need to pass
    /// the connection to code that will handle cleanup itself.
    ///
    /// Prefer `release()` in normal usage.
    pub fn into_inner(mut self) -> Option<PoolConnection<Postgres>> {
        self.released = true; // Prevent Drop from warning
        self.conn.take()
    }
}

impl Deref for RlsConnection {
    type Target = PoolConnection<Postgres>;

    fn deref(&self) -> &Self::Target {
        self.conn.as_ref().expect("RlsConnection already released")
    }
}

impl DerefMut for RlsConnection {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.conn.as_mut().expect("RlsConnection already released")
    }
}

/// When dropped without calling release(), spawn a task to clear context.
impl Drop for RlsConnection {
    fn drop(&mut self) {
        if !self.released {
            if let Some(conn) = self.conn.take() {
                // Can't do async cleanup in Drop, so we spawn a task
                tracing::warn!(
                    tenant_id = %self.tenant_id,
                    user_id = %self.user_id,
                    role = ?self.role,
                    "RlsConnection dropped without calling release() - spawning cleanup task. \
                     Call rls.release().await before handler returns for guaranteed cleanup."
                );

                // Spawn async task to clear context before returning connection to pool
                db::tenant_context::spawn_clear_context(
                    conn,
                    format!(
                        "RlsConnection(tenant={}, user={}, role={:?})",
                        self.tenant_id, self.user_id, self.role
                    ),
                );
            }
        }
    }
}

impl<S> FromRequestParts<S> for RlsConnection
where
    S: TenantMembershipProvider,
{
    type Rejection = (StatusCode, &'static str);

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        // Step 1: Validate authentication and tenant membership
        // This extractor does all the security checks (JWT validation, membership, etc.)
        let tenant = ValidatedTenantExtractor::from_request_parts(parts, state).await?;

        let tenant_id = tenant.tenant_id;
        let user_id = tenant.user_id;
        let role = tenant.role;
        let is_super_admin = matches!(role, TenantRole::SuperAdmin | TenantRole::PlatformAdmin);

        // Step 2: Acquire a dedicated connection from the pool
        let mut conn = state.db_pool().acquire().await.map_err(|e| {
            tracing::error!(error = %e, "Failed to acquire database connection for RLS");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Database connection unavailable",
            )
        })?;

        // Step 3: Set RLS context on THIS specific connection
        // This is the critical fix: we set context on the connection we'll use,
        // not on the pool.
        db::tenant_context::set_request_context(
            &mut *conn,
            Some(tenant_id),
            Some(user_id),
            is_super_admin,
        )
        .await
        .map_err(|e| {
            tracing::error!(
                error = %e,
                tenant_id = %tenant_id,
                user_id = %user_id,
                "Failed to set RLS context"
            );
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to set security context",
            )
        })?;

        tracing::debug!(
            tenant_id = %tenant_id,
            user_id = %user_id,
            role = ?role,
            is_super_admin = is_super_admin,
            "RLS context set on connection"
        );

        Ok(RlsConnection {
            conn: Some(conn),
            tenant_id,
            user_id,
            role,
            released: false,
        })
    }
}

/// A simpler RLS connection for routes that only need tenant context (no membership validation).
///
/// Use this for less sensitive routes where you trust the JWT-based tenant ID.
/// For sensitive routes, use `RlsConnection` which validates database membership.
///
/// **IMPORTANT**: Call `release()` when done to clear RLS context.
pub struct SimpleRlsConnection {
    conn: Option<PoolConnection<Postgres>>,
    tenant_id: Uuid,
    user_id: Uuid,
    role: TenantRole,
    released: bool,
}

impl SimpleRlsConnection {
    /// Get a mutable reference to the underlying connection.
    pub fn conn(&mut self) -> &mut PoolConnection<Postgres> {
        self.conn
            .as_mut()
            .expect("SimpleRlsConnection already released")
    }

    /// Get the tenant ID for this request.
    pub fn tenant_id(&self) -> Uuid {
        self.tenant_id
    }

    /// Get the user ID for this request.
    pub fn user_id(&self) -> Uuid {
        self.user_id
    }

    /// Get the user's role.
    pub fn role(&self) -> TenantRole {
        self.role
    }

    /// Release the connection back to the pool after clearing RLS context.
    ///
    /// See `RlsConnection::release()` for details.
    pub async fn release(&mut self) {
        if self.released {
            return;
        }

        if let Some(conn) = self.conn.take() {
            // Clear-or-discard: a failed clear discards the connection instead
            // of returning a possibly-elevated one to the pool (issue #3583).
            db::tenant_context::clear_or_discard(
                conn,
                &format!(
                    "SimpleRlsConnection(tenant={}, user={})",
                    self.tenant_id, self.user_id
                ),
            )
            .await;
        }

        self.released = true;
    }
}

impl Deref for SimpleRlsConnection {
    type Target = PoolConnection<Postgres>;

    fn deref(&self) -> &Self::Target {
        self.conn
            .as_ref()
            .expect("SimpleRlsConnection already released")
    }
}

impl DerefMut for SimpleRlsConnection {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.conn
            .as_mut()
            .expect("SimpleRlsConnection already released")
    }
}

impl Drop for SimpleRlsConnection {
    fn drop(&mut self) {
        if !self.released {
            if let Some(conn) = self.conn.take() {
                tracing::warn!(
                    tenant_id = %self.tenant_id,
                    "SimpleRlsConnection dropped without calling release() - spawning cleanup task"
                );

                db::tenant_context::spawn_clear_context(
                    conn,
                    format!("SimpleRlsConnection(tenant={})", self.tenant_id),
                );
            }
        }
    }
}

impl<S> FromRequestParts<S> for SimpleRlsConnection
where
    S: TenantMembershipProvider,
{
    type Rejection = (StatusCode, &'static str);

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        use crate::extractors::TenantExtractor;

        // Use simple tenant extractor (no DB membership check)
        let tenant = TenantExtractor::from_request_parts(parts, state).await?;

        let tenant_id = tenant.tenant_id;
        let user_id = tenant.user_id;
        let role = tenant.role;
        let is_super_admin = matches!(role, TenantRole::SuperAdmin | TenantRole::PlatformAdmin);

        // Acquire connection and set RLS context
        let mut conn = state.db_pool().acquire().await.map_err(|e| {
            tracing::error!(error = %e, "Failed to acquire database connection");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Database connection unavailable",
            )
        })?;

        db::tenant_context::set_request_context(
            &mut *conn,
            Some(tenant_id),
            Some(user_id),
            is_super_admin,
        )
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "Failed to set RLS context");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to set security context",
            )
        })?;

        Ok(SimpleRlsConnection {
            conn: Some(conn),
            tenant_id,
            user_id,
            role,
            released: false,
        })
    }
}

/// An RLS connection whose tenant context comes from host resolution, NOT from
/// a JWT.
///
/// Unlike [`RlsConnection`] / [`SimpleRlsConnection`] (which derive the tenant
/// from an authenticated token), this extractor reads the `ResolvedTenant` that
/// `host_tenant_middleware` injected into the request extensions. It is the
/// bridge between Phase 1 host resolution and RLS-scoped queries: use it on
/// routes that are tenant-scoped by *host* rather than by *login* (e.g. public
/// per-agency listing pages on the reality portal).
///
/// It carries the SAME `release()` + `Drop`/`spawn_clear_context` discipline as
/// [`SimpleRlsConnection`] — always call `release().await` before the handler
/// returns to clear RLS context before the connection returns to the pool.
///
/// # Phase 4: PlatformHost (4th RLS context)
///
/// When the resolved tenant's `source` is
/// [`crate::middleware::host_tenant::TenantSource::PlatformHost`] this
/// extractor opens the connection in the **global-read** context instead of
/// in a tenant-scoped one:
/// * `app.current_org_id` is UNSET (empty) — `get_current_org_id()` returns
///   NULL, so the second branch of the listings policy collapses.
/// * `app.global_read = on` — the third branch of the listings policy
///   (`is_published AND is_global_read_context()`) opens up.
/// * Writes still fail (the policy's WITH CHECK omits the global branch).
///
/// `clear_request_context()` resets BOTH the tenant trio and `app.global_read`,
/// so the same `release()` call works for either path. Defense for leak #2
/// (context bleeding between requests).
///
/// # Rejection
///
/// Rejects with `500` if no `ResolvedTenant` extension is present — that means
/// `host_tenant_middleware` did not run (or the host was unresolved, in which
/// case the middleware itself already returned `404`).
pub struct HostRlsConnection {
    conn: Option<PoolConnection<Postgres>>,
    organization_id: Uuid,
    is_platform_host: bool,
    released: bool,
}

impl HostRlsConnection {
    /// Get a mutable reference to the underlying connection.
    pub fn conn(&mut self) -> &mut PoolConnection<Postgres> {
        self.conn
            .as_mut()
            .expect("HostRlsConnection already released")
    }

    /// Get the resolved organization (tenant) ID for this request.
    ///
    /// For PlatformHost requests this is `Uuid::nil()` — the sentinel meaning
    /// "no specific tenant." Branch on [`Self::is_platform_host`] before
    /// treating this as a real org id.
    pub fn organization_id(&self) -> Uuid {
        self.organization_id
    }

    /// True if this connection was opened in the PlatformHost (global-read)
    /// context — the 4th RLS context introduced in Phase 4.
    pub fn is_platform_host(&self) -> bool {
        self.is_platform_host
    }

    /// Release the connection back to the pool after clearing RLS context.
    ///
    /// See [`RlsConnection::release()`] for details. The Phase 4 extension to
    /// `clear_request_context()` (migration 00136) also resets `app.global_read`
    /// so the same call cleans up PlatformHost connections.
    pub async fn release(&mut self) {
        if self.released {
            return;
        }

        if let Some(conn) = self.conn.take() {
            // Clear-or-discard: a failed clear discards the connection instead
            // of returning a possibly-elevated (super-admin / global-read)
            // connection to the pool (issue #3583). `clear_request_context`
            // also resets `app.global_read`, so this cleans up PlatformHost
            // connections too.
            db::tenant_context::clear_or_discard(
                conn,
                &format!(
                    "HostRlsConnection(org={}, platform_host={})",
                    self.organization_id, self.is_platform_host
                ),
            )
            .await;
        }

        self.released = true;
    }
}

impl Deref for HostRlsConnection {
    type Target = PoolConnection<Postgres>;

    fn deref(&self) -> &Self::Target {
        self.conn
            .as_ref()
            .expect("HostRlsConnection already released")
    }
}

impl DerefMut for HostRlsConnection {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.conn
            .as_mut()
            .expect("HostRlsConnection already released")
    }
}

impl Drop for HostRlsConnection {
    fn drop(&mut self) {
        if !self.released {
            if let Some(conn) = self.conn.take() {
                tracing::warn!(
                    organization_id = %self.organization_id,
                    is_platform_host = self.is_platform_host,
                    "HostRlsConnection dropped without calling release() - spawning cleanup task"
                );

                db::tenant_context::spawn_clear_context(
                    conn,
                    format!(
                        "HostRlsConnection(org={}, platform_host={})",
                        self.organization_id, self.is_platform_host
                    ),
                );
            }
        }
    }
}

impl<S> FromRequestParts<S> for HostRlsConnection
where
    S: TenantMembershipProvider,
{
    type Rejection = (StatusCode, &'static str);

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        // Step 1: Read the tenant resolved by host_tenant_middleware.
        let resolved = parts
            .extensions
            .get::<crate::middleware::host_tenant::ResolvedTenant>()
            .copied()
            .ok_or((
                StatusCode::INTERNAL_SERVER_ERROR,
                "Tenant not resolved (host_tenant_middleware did not run)",
            ))?;

        let organization_id = resolved.organization_id;
        let is_platform_host = resolved.is_platform_host();

        // Step 2: Acquire a dedicated connection from the pool.
        let mut conn = state.db_pool().acquire().await.map_err(|e| {
            tracing::error!(error = %e, "Failed to acquire database connection for host RLS");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Database connection unavailable",
            )
        })?;

        // Step 3: Set RLS context on THIS specific connection. The two paths:
        //
        // * PlatformHost (Phase 4, 4th RLS context) — `app.current_org_id`
        //   stays UNSET (we still call set_request_context to clear any stale
        //   value from a pooled connection), and `app.global_read = on` opens
        //   the global-read OR-clause on `listings`. WITH CHECK still denies
        //   writes (no global branch), so this is read-only by construction.
        //
        // * Tenant-scoped (Subdomain / CustomDomain / DevPath) — set the org
        //   id, leave `app.global_read = off`. Same one-org behaviour as
        //   Phase 1. Defense-in-depth: explicitly setting global_read = off
        //   prevents a stale `on` from a previous PlatformHost request leaking
        //   into a tenant-scoped one (leak #2). The Drop / release path
        //   resets both via clear_request_context().
        if is_platform_host {
            db::tenant_context::set_request_context(&mut *conn, None, None, false)
                .await
                .map_err(|e| {
                    tracing::error!(
                        error = %e,
                        "Failed to clear RLS context for PlatformHost"
                    );
                    (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to set security context",
                    )
                })?;
            db::tenant_context::set_global_read_context(&mut *conn, true)
                .await
                .map_err(|e| {
                    tracing::error!(
                        error = %e,
                        "Failed to enable global-read context for PlatformHost"
                    );
                    (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to set security context",
                    )
                })?;
        } else {
            db::tenant_context::set_request_context(&mut *conn, Some(organization_id), None, false)
                .await
                .map_err(|e| {
                    tracing::error!(
                        error = %e,
                        organization_id = %organization_id,
                        "Failed to set RLS context for host-resolved tenant"
                    );
                    (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to set security context",
                    )
                })?;
            // Defense for leak #2: ensure global_read is OFF on every
            // tenant-scoped request, even if the connection arrived with a
            // stale ON from an earlier PlatformHost handler that crashed
            // before release().
            db::tenant_context::set_global_read_context(&mut *conn, false)
                .await
                .map_err(|e| {
                    tracing::error!(
                        error = %e,
                        organization_id = %organization_id,
                        "Failed to disable global-read context for tenant-scoped host"
                    );
                    (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to set security context",
                    )
                })?;
        }

        Ok(HostRlsConnection {
            conn: Some(conn),
            organization_id,
            is_platform_host,
            released: false,
        })
    }
}

/// Helper macro to ensure RLS connection is released even on early returns.
///
/// Usage:
/// ```rust,ignore
/// async fn handler(mut rls: RlsConnection) -> Result<Json<Data>, AppError> {
///     let result = with_rls_release!(rls, {
///         // Your handler logic here
///         let data = sqlx::query_as("SELECT * FROM items")
///             .fetch_all(rls.conn())
///             .await?;
///         Ok(Json(data))
///     });
///     result
/// }
/// ```
#[macro_export]
macro_rules! with_rls_release {
    ($rls:expr, $body:expr) => {{
        let result = $body;
        $rls.release().await;
        result
    }};
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_role_level_check() {
        // This test verifies the role hierarchy is correctly applied
        assert!(TenantRole::Manager.level() > TenantRole::Owner.level());
        assert!(TenantRole::SuperAdmin.level() > TenantRole::Manager.level());
        assert!(TenantRole::Guest.level() < TenantRole::Resident.level());
    }

    /// Regression for the RLS context pool-leak on the explicit `release()` path
    /// (follow-up to #3583, which hardened `RlsGuard`/`RlsPool` in the `db`
    /// crate but left the `api-core` extractors' `release()` unhardened).
    ///
    /// When `clear_request_context` FAILS while releasing an [`RlsConnection`]
    /// — e.g. the session is stuck in an aborted transaction — the connection
    /// may still carry the RLS-bypassing super-admin context it was placed into.
    /// Returning it to the pool would let the next checkout run with tenant
    /// isolation disabled. `release()` must instead route through
    /// `clear_or_discard`, which detaches + hard-closes the poisoned connection
    /// so the pool opens a fresh, context-free one on next demand.
    ///
    /// Before the fix (`release()` only logged the failed clear and dropped the
    /// connection back into the pool) this asserts `size() == 0` and FAILS with
    /// the tainted connection recycled (`size() == 1`).
    #[sqlx::test(migrator = "db::MIGRATOR")]
    async fn release_discards_connection_on_failed_clear(pool: sqlx::PgPool) {
        use sqlx::postgres::PgPoolOptions;
        use sqlx::Executor;

        // Single-connection pool against the same (isolated) test DB so we can
        // observe whether the specific physical connection is recycled.
        let opts = (*pool.connect_options()).clone();
        let single = PgPoolOptions::new()
            .max_connections(1)
            .test_before_acquire(false)
            .connect_with(opts)
            .await
            .expect("open single-connection pool");

        let tenant_id = Uuid::new_v4();
        let user_id = Uuid::new_v4();

        // Acquire the one connection, place it into super-admin SYSTEM context,
        // then poison it with an aborted transaction so the context clear that
        // `release()` performs will fail ("current transaction is aborted").
        let mut conn = single.acquire().await.expect("acquire conn");
        db::tenant_context::set_request_context(&mut *conn, Some(tenant_id), Some(user_id), true)
            .await
            .expect("set super-admin context");
        (&mut *conn).execute("BEGIN").await.expect("begin txn");
        assert!(
            (&mut *conn).execute("SELECT 1 / 0").await.is_err(),
            "division by zero must error and abort the transaction"
        );

        // Wrap the poisoned connection in an RlsConnection and release it.
        let mut rls = RlsConnection {
            conn: Some(conn),
            tenant_id,
            user_id,
            role: TenantRole::SuperAdmin,
            released: false,
        };
        rls.release().await;

        // The tainted connection must have been discarded, not recycled.
        assert_eq!(
            single.size(),
            0,
            "connection whose RLS-context clear failed must be discarded on \
             release(), not returned to the pool"
        );

        // Next acquire opens a FRESH connection: no super-admin context, usable.
        let admin_after: Option<String> =
            sqlx::query_scalar("SELECT current_setting('app.is_super_admin', true)")
                .fetch_one(&single)
                .await
                .ok()
                .filter(|s: &String| !s.is_empty());
        let admin_not_truthy = admin_after
            .as_deref()
            .map(|v| v.is_empty() || v == "false" || v == "off" || v == "0")
            .unwrap_or(true);
        assert!(
            admin_not_truthy,
            "fresh connection after discard must not carry super-admin context, got: {admin_after:?}"
        );

        let ok: i32 = sqlx::query_scalar("SELECT 1")
            .fetch_one(&single)
            .await
            .expect("fresh connection must be usable");
        assert_eq!(ok, 1);
    }

    // -----------------------------------------------------------------------
    // Drop-fallback (`spawn_clear_context`) coverage
    // -----------------------------------------------------------------------
    //
    // PR #4285 hardened the explicit `release()` path (covered by
    // `release_discards_connection_on_failed_clear` above) so a failed clear
    // discards the connection instead of recycling an elevated one. The Drop
    // impl is the *fallback* for the case where a handler never reaches
    // `release().await` — a request that panics, is cancelled, or is aborted
    // mid-flight. In that case `Drop` cannot await, so it hands the connection
    // to `db::tenant_context::spawn_clear_context`, a detached Tokio task that
    // runs the same `clear_or_discard` primitive off the (now-gone) request's
    // future.
    //
    // These tests exercise that fallback end-to-end on the real `RlsConnection`
    // extractor, which is why they live in the module's `#[cfg(test)]` block
    // (the struct's fields are private, so an external integration test cannot
    // construct one in an elevated context). They assert the security
    // invariant the task calls for: on panic / cancel / abort, no RLS context
    // (super-admin, org, or user) bleeds onto the pooled connection the next
    // request checks out.

    /// Read a session GUC; `None` when unset or empty (both mean "not set").
    async fn read_guc(pool: &sqlx::PgPool, name: &str) -> Option<String> {
        let raw: Option<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT current_setting('{name}', true)"
        )))
        .fetch_one(pool)
        .await
        .expect("read_guc query");
        raw.filter(|s| !s.is_empty())
    }

    fn super_admin_falsy(v: Option<&str>) -> bool {
        v.map(|s| s.is_empty() || s == "false" || s == "off" || s == "0")
            .unwrap_or(true)
    }

    /// Open a `max_connections = 1` pool against the same isolated test DB so we
    /// can observe whether one specific physical connection is recycled or
    /// discarded.
    async fn single_conn_pool(pool: &sqlx::PgPool) -> sqlx::PgPool {
        use sqlx::postgres::PgPoolOptions;
        let opts = (*pool.connect_options()).clone();
        PgPoolOptions::new()
            .max_connections(1)
            .test_before_acquire(false)
            .connect_with(opts)
            .await
            .expect("open single-connection pool")
    }

    /// Happy-path Drop fallback: an `RlsConnection` placed into super-admin
    /// context that is dropped **without** `release()` (the panic/cancel path)
    /// must still have its context scrubbed by the `spawn_clear_context`
    /// cleanup task before the connection is reused.
    ///
    /// On a single-connection pool we drop the guard, yield so the detached
    /// cleanup task runs, then assert the recycled connection carries no
    /// super-admin / org / user context.
    #[sqlx::test(migrator = "db::MIGRATOR")]
    async fn drop_without_release_clears_context_via_spawn(pool: sqlx::PgPool) {
        let single = single_conn_pool(&pool).await;

        let tenant_id = Uuid::new_v4();
        let user_id = Uuid::new_v4();

        // Acquire the one connection and place it into super-admin context.
        let mut conn = single.acquire().await.expect("acquire conn");
        db::tenant_context::set_request_context(&mut *conn, Some(tenant_id), Some(user_id), true)
            .await
            .expect("set super-admin context");

        // Wrap it and drop WITHOUT release() — the Drop impl must spawn the
        // clear task. (`released: false` so Drop takes the fallback branch.)
        let rls = RlsConnection {
            conn: Some(conn),
            tenant_id,
            user_id,
            role: TenantRole::SuperAdmin,
            released: false,
        };
        drop(rls);

        // Let the detached cleanup task run before we re-acquire.
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;

        // The connection must be back in the pool, scrubbed clean.
        assert_eq!(
            single.size(),
            1,
            "a cleanly-scrubbed connection must be recycled by the Drop fallback"
        );
        assert!(
            super_admin_falsy(read_guc(&single, "app.is_super_admin").await.as_deref()),
            "super-admin context must be cleared after Drop fallback"
        );
        assert!(
            read_guc(&single, "app.current_org_id").await.is_none(),
            "org context must be cleared after Drop fallback"
        );
        assert!(
            read_guc(&single, "app.current_user_id").await.is_none(),
            "user context must be cleared after Drop fallback"
        );

        // And the recycled connection is usable.
        let ok: i32 = sqlx::query_scalar("SELECT 1")
            .fetch_one(&single)
            .await
            .expect("recycled connection must be usable");
        assert_eq!(ok, 1);
    }

    /// Drop fallback on a poisoned connection — the panic/abort-mid-query race.
    ///
    /// If a request is aborted while its transaction is in a broken state, the
    /// `spawn_clear_context` task's `clear_request_context` will itself fail
    /// ("current transaction is aborted"). The connection may still carry the
    /// RLS-bypassing super-admin context, so the Drop fallback must **discard**
    /// it (via `clear_or_discard`), never recycle it.
    ///
    /// This mirrors `release_discards_connection_on_failed_clear` but routes
    /// through `Drop` → `spawn_clear_context` instead of the explicit
    /// `release()` call.
    #[sqlx::test(migrator = "db::MIGRATOR")]
    async fn drop_fallback_discards_connection_on_failed_clear(pool: sqlx::PgPool) {
        use sqlx::Executor;

        let single = single_conn_pool(&pool).await;

        let tenant_id = Uuid::new_v4();
        let user_id = Uuid::new_v4();

        // Acquire, enter super-admin context, then poison the session with an
        // aborted transaction so the clear the cleanup task runs will fail.
        let mut conn = single.acquire().await.expect("acquire conn");
        db::tenant_context::set_request_context(&mut *conn, Some(tenant_id), Some(user_id), true)
            .await
            .expect("set super-admin context");
        (&mut *conn).execute("BEGIN").await.expect("begin txn");
        assert!(
            (&mut *conn).execute("SELECT 1 / 0").await.is_err(),
            "division by zero must error and abort the transaction"
        );

        // Drop WITHOUT release() — simulates a cancelled/panicked request whose
        // connection is left in a broken state. The spawned clear fails, so the
        // tainted connection must be detached + closed, NOT recycled.
        let rls = RlsConnection {
            conn: Some(conn),
            tenant_id,
            user_id,
            role: TenantRole::SuperAdmin,
            released: false,
        };
        drop(rls);

        // Let the detached cleanup task run.
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;

        assert_eq!(
            single.size(),
            0,
            "connection whose RLS-context clear failed must be discarded by the \
             Drop fallback, not returned to the pool"
        );

        // Next acquire opens a FRESH connection: no super-admin context, usable.
        assert!(
            super_admin_falsy(read_guc(&single, "app.is_super_admin").await.as_deref()),
            "fresh connection after discard must not carry super-admin context"
        );
        let ok: i32 = sqlx::query_scalar("SELECT 1")
            .fetch_one(&single)
            .await
            .expect("fresh connection must be usable");
        assert_eq!(ok, 1);
    }

    /// The literal "race between request cancel and `tenant_context::clear`":
    /// an in-flight request holds an `RlsConnection` in super-admin context and
    /// is **cancelled** (its task aborted) before it can call `release()`.
    ///
    /// Aborting the task drops its future — and with it the `RlsConnection` —
    /// which fires the Drop fallback. The cleanup task that `spawn_clear_context`
    /// detaches must survive the cancellation of the request task and scrub the
    /// connection before it is reused, so no context bleeds to the pool.
    #[sqlx::test(migrator = "db::MIGRATOR")]
    async fn request_cancel_race_drop_clears_context(pool: sqlx::PgPool) {
        let single = single_conn_pool(&pool).await;

        let tenant_id = Uuid::new_v4();
        let user_id = Uuid::new_v4();

        let pool_in_task = single.clone();
        // Signals the guard is live and the task is parked, so the abort below
        // genuinely races a mid-flight request rather than setup code.
        let (ready_tx, ready_rx) = tokio::sync::oneshot::channel::<()>();

        let handle = tokio::spawn(async move {
            let mut conn = pool_in_task.acquire().await.expect("acquire conn");
            db::tenant_context::set_request_context(
                &mut *conn,
                Some(tenant_id),
                Some(user_id),
                true,
            )
            .await
            .expect("set super-admin context");

            let _rls = RlsConnection {
                conn: Some(conn),
                tenant_id,
                user_id,
                role: TenantRole::SuperAdmin,
                released: false,
            };

            // Request is now "in flight" holding the guard. Park forever; the
            // test aborts us, dropping `_rls` and firing the Drop fallback.
            let _ = ready_tx.send(());
            std::future::pending::<()>().await;
        });

        ready_rx.await.expect("task should signal readiness");

        // Cancel the in-flight request.
        handle.abort();
        assert!(handle.await.is_err(), "aborted task must not complete");

        // Let the detached spawn_clear_context cleanup task run.
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;

        // No context may have leaked onto the pooled connection.
        assert!(
            super_admin_falsy(read_guc(&single, "app.is_super_admin").await.as_deref()),
            "super-admin context must not leak after a cancelled request"
        );
        assert!(
            read_guc(&single, "app.current_org_id").await.is_none(),
            "org context must not leak after a cancelled request"
        );
        assert!(
            read_guc(&single, "app.current_user_id").await.is_none(),
            "user context must not leak after a cancelled request"
        );

        let ok: i32 = sqlx::query_scalar("SELECT 1")
            .fetch_one(&single)
            .await
            .expect("pool must still serve a usable connection after cancel");
        assert_eq!(ok, 1);
    }

    // -----------------------------------------------------------------------
    // Happy-path explicit `release()` (clear SUCCEEDS -> recycle, not discard)
    // -----------------------------------------------------------------------
    //
    // PR #4285 routed every extractor's `release()` through the shared
    // `clear_or_discard` primitive. `release_discards_connection_on_failed_clear`
    // above pins the FAILING branch (discard). The tests below pin the
    // complementary — and far more common — SUCCESS branch for all three
    // extractors: a healthy connection whose RLS-context clear succeeds must be
    // scrubbed of context (super-admin / org / user / global-read) and RETURNED
    // to the pool for reuse, never discarded. `SimpleRlsConnection` and
    // `HostRlsConnection` had no `release()` coverage at all before this.

    /// Happy-path `release()` on [`RlsConnection`]: the explicit-release mirror
    /// of `release_discards_connection_on_failed_clear`. On a healthy connection
    /// the clear SUCCEEDS, so `clear_or_discard` must reset the RLS context and
    /// return the connection to the pool (`size() == 1`) rather than discard it.
    /// Also pins `release()` idempotency — a second call is a harmless no-op.
    #[sqlx::test(migrator = "db::MIGRATOR")]
    async fn release_success_clears_context_and_recycles(pool: sqlx::PgPool) {
        let single = single_conn_pool(&pool).await;

        let tenant_id = Uuid::new_v4();
        let user_id = Uuid::new_v4();

        // Acquire the one connection and place it into super-admin context.
        let mut conn = single.acquire().await.expect("acquire conn");
        db::tenant_context::set_request_context(&mut *conn, Some(tenant_id), Some(user_id), true)
            .await
            .expect("set super-admin context");

        // Wrap and release(): the clear succeeds, so the connection must be
        // scrubbed and recycled. A second release() must be a no-op.
        let mut rls = RlsConnection {
            conn: Some(conn),
            tenant_id,
            user_id,
            role: TenantRole::SuperAdmin,
            released: false,
        };
        rls.release().await;
        rls.release().await; // idempotent: must not panic or re-touch the pool

        // The healthy connection was recycled, not discarded.
        assert_eq!(
            single.size(),
            1,
            "a connection whose RLS-context clear succeeded on release() must be \
             recycled, not discarded"
        );

        // ...and it carries no residual RLS context.
        assert!(
            super_admin_falsy(read_guc(&single, "app.is_super_admin").await.as_deref()),
            "super-admin context must be cleared after successful release()"
        );
        assert!(
            read_guc(&single, "app.current_org_id").await.is_none(),
            "org context must be cleared after successful release()"
        );
        assert!(
            read_guc(&single, "app.current_user_id").await.is_none(),
            "user context must be cleared after successful release()"
        );

        // The recycled connection is usable.
        let ok: i32 = sqlx::query_scalar("SELECT 1")
            .fetch_one(&single)
            .await
            .expect("recycled connection must be usable");
        assert_eq!(ok, 1);
    }

    /// [`SimpleRlsConnection::release()`] carries the SAME clear-or-discard
    /// discipline as [`RlsConnection::release()`] (PR #4285) but had no test.
    /// Pin the happy path: a successful clear resets the RLS context and recycles
    /// the connection.
    #[sqlx::test(migrator = "db::MIGRATOR")]
    async fn simple_rls_release_success_clears_context_and_recycles(pool: sqlx::PgPool) {
        let single = single_conn_pool(&pool).await;

        let tenant_id = Uuid::new_v4();
        let user_id = Uuid::new_v4();

        let mut conn = single.acquire().await.expect("acquire conn");
        db::tenant_context::set_request_context(&mut *conn, Some(tenant_id), Some(user_id), true)
            .await
            .expect("set super-admin context");

        let mut rls = SimpleRlsConnection {
            conn: Some(conn),
            tenant_id,
            user_id,
            role: TenantRole::SuperAdmin,
            released: false,
        };
        rls.release().await;

        assert_eq!(
            single.size(),
            1,
            "SimpleRlsConnection must recycle a successfully-cleared connection"
        );
        assert!(
            super_admin_falsy(read_guc(&single, "app.is_super_admin").await.as_deref()),
            "super-admin context must be cleared after SimpleRlsConnection::release()"
        );
        assert!(
            read_guc(&single, "app.current_org_id").await.is_none(),
            "org context must be cleared after SimpleRlsConnection::release()"
        );
        assert!(
            read_guc(&single, "app.current_user_id").await.is_none(),
            "user context must be cleared after SimpleRlsConnection::release()"
        );
    }

    /// [`HostRlsConnection::release()`] on a PlatformHost (Phase 4) connection.
    /// `clear_request_context` (migration 00136) also resets `app.global_read`,
    /// so the single `release()` call must scrub BOTH the tenant trio and the
    /// global-read flag, then recycle the connection. This pins the global-read
    /// branch that #4285's `clear_or_discard` relies on; `HostRlsConnection` had
    /// no `release()` coverage.
    #[sqlx::test(migrator = "db::MIGRATOR")]
    async fn host_rls_platform_host_release_clears_global_read(pool: sqlx::PgPool) {
        let single = single_conn_pool(&pool).await;

        // Place the one connection into the PlatformHost global-read context:
        // no org / user / super-admin, app.global_read = on.
        let mut conn = single.acquire().await.expect("acquire conn");
        db::tenant_context::set_request_context(&mut *conn, None, None, false)
            .await
            .expect("set empty context");
        db::tenant_context::set_global_read_context(&mut *conn, true)
            .await
            .expect("enable global-read");

        // Precondition (read on the held connection to avoid deadlocking the
        // single-connection pool): the connection really is in global-read.
        let gr_before: Option<String> =
            sqlx::query_scalar("SELECT current_setting('app.global_read', true)")
                .fetch_one(&mut *conn)
                .await
                .expect("read global_read before release");
        assert!(
            matches!(
                gr_before.as_deref(),
                Some("true") | Some("on") | Some("t") | Some("1")
            ),
            "precondition: connection must be in global-read context, got: {gr_before:?}"
        );

        let mut host = HostRlsConnection {
            conn: Some(conn),
            organization_id: Uuid::nil(),
            is_platform_host: true,
            released: false,
        };
        host.release().await;

        assert_eq!(
            single.size(),
            1,
            "HostRlsConnection must recycle a successfully-cleared connection"
        );

        // global-read reset to off, and the tenant trio clean.
        let gr_after = read_guc(&single, "app.global_read").await;
        assert!(
            gr_after
                .as_deref()
                .map(|v| v.is_empty() || v == "false" || v == "off" || v == "f" || v == "0")
                .unwrap_or(true),
            "global-read must be reset after HostRlsConnection::release(), got: {gr_after:?}"
        );
        assert!(
            read_guc(&single, "app.current_org_id").await.is_none(),
            "org context must be cleared after HostRlsConnection::release()"
        );
        assert!(
            super_admin_falsy(read_guc(&single, "app.is_super_admin").await.as_deref()),
            "super-admin context must be cleared after HostRlsConnection::release()"
        );

        // The recycled connection is usable.
        let ok: i32 = sqlx::query_scalar("SELECT 1")
            .fetch_one(&single)
            .await
            .expect("recycled connection must be usable");
        assert_eq!(ok, 1);
    }
}
