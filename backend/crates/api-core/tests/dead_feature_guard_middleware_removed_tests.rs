//! Regression guard: the dead feature-flag guard middleware must stay removed.
//!
//! `api_core::middleware::feature_guard` (the `FeatureContext` /
//! `FeatureResolutionContext` / `FeatureGuardConfig` / `FeatureDisabledError`
//! extractor + `require_feature` / `feature_guard` / `feature_guard_with_upgrade`
//! `from_fn` middleware stack, plus the `feature_guards::*` config constants)
//! was carried with **zero call sites** anywhere in the workspace. Nothing ever
//! populated the `FeatureContext` request extension that the guard reads, and no
//! route mounted any of the `feature_guard*` layers — so this parallel,
//! never-wired axum middleware was genuinely dead code and was deleted.
//!
//! This mirrors the sibling `dead_authz_middleware_removed_tests.rs` guard for
//! `authorization.rs` (deleted in #4299). This test fails on `dev` (where
//! `src/middleware/feature_guard.rs` still exists and `src/middleware/mod.rs`
//! still declares + glob-re-exports it) and passes after the deletion. It guards
//! against the module being silently reintroduced: if a future change really
//! needs HTTP-layer feature gating, it should wire it to at least one real route
//! in the same change — not land it dead again.

use std::path::Path;

#[test]
fn dead_feature_guard_middleware_file_stays_removed() {
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let feature_guard_rs = Path::new(manifest_dir).join("src/middleware/feature_guard.rs");
    assert!(
        !feature_guard_rs.exists(),
        "dead, uncalled feature-guard middleware was reintroduced at {}. \
         It had zero callers (nothing populates the FeatureContext extension and \
         no route mounts the feature_guard layers). If you need HTTP-layer \
         feature gating, wire it to a real route in the same change.",
        feature_guard_rs.display()
    );
}

#[test]
fn middleware_mod_does_not_declare_feature_guard() {
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let mod_rs_path = Path::new(manifest_dir).join("src/middleware/mod.rs");
    let mod_rs = std::fs::read_to_string(&mod_rs_path)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", mod_rs_path.display()));
    assert!(
        !mod_rs.contains("feature_guard"),
        "src/middleware/mod.rs still references the removed `feature_guard` \
         module (declaration or glob re-export). The dead feature-guard \
         middleware must stay removed."
    );
}
