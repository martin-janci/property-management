//! Regression guard: the dead HTTP-layer authorization middleware must stay removed.
//!
//! `api_core::middleware::authorization` (the `Permission` / `permissions::*`
//! `require_permission` / `require_manager` / `require_owner` / `require_admin` /
//! `require_platform_admin` / `require_authenticated` stack) was carried for a
//! long time with **zero call sites** anywhere in the workspace. The servers
//! enforce authorization through the RLS-based path instead — e.g.
//! `api-server`'s `routes::rls_authz::require_admin_rls_plain` and
//! `accounting-core::authz::require_admin` — so this parallel, never-wired axum
//! `from_fn` middleware was genuinely dead code and was deleted.
//!
//! This test fails on `dev` (where `src/middleware/authorization.rs` still
//! exists and `src/middleware/mod.rs` still declares + glob-re-exports it) and
//! passes after the deletion. It guards against the module being silently
//! reintroduced: if a future change really needs HTTP-layer role middleware, it
//! should wire it to at least one real route in the same change — not land it
//! dead again.

use std::path::Path;

#[test]
fn dead_authorization_middleware_file_stays_removed() {
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let authorization_rs = Path::new(manifest_dir).join("src/middleware/authorization.rs");
    assert!(
        !authorization_rs.exists(),
        "dead, uncalled authorization middleware was reintroduced at {}. \
         It had zero callers (servers use RLS-based authz instead). If you need \
         HTTP-layer role middleware, wire it to a real route in the same change.",
        authorization_rs.display()
    );
}

#[test]
fn middleware_mod_does_not_declare_authorization() {
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let mod_rs_path = Path::new(manifest_dir).join("src/middleware/mod.rs");
    let mod_rs = std::fs::read_to_string(&mod_rs_path)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", mod_rs_path.display()));
    assert!(
        !mod_rs.contains("authorization"),
        "src/middleware/mod.rs still references the removed `authorization` \
         module (declaration or glob re-export). The dead authz middleware must \
         stay removed."
    );
}
