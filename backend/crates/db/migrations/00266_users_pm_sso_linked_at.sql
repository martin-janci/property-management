-- Persist the PM-SSO account link so reality-server can report it correctly.
--
-- Background (issue #4336, follow-up to merged PR #4328): reality-server's
-- `GET/PUT /api/v1/users/me` reports `is_linked_to_pm`. Phase 6 (migration
-- 00148) retired the persistent PM back-pointer, so PR #4328 inferred the flag
-- from the SSO-only password sentinel: an account with
-- `password_hash = '!sso-only-no-password'` has no local password, and PM SSO
-- is the portal's only SSO provider, so sentinel ⟺ linked to PM.
--
-- That proxy is incomplete. `UnifiedPortalUserRepo::sso_upsert` only overwrites
-- the local password with the sentinel when the matched account is UNVERIFIED
-- (`password_hash = CASE WHEN email_verified_at IS NULL THEN $sentinel ELSE
-- password_hash END`). A pre-existing VERIFIED local-password portal account
-- that then signs in via PM SSO keeps its local password, so the sentinel is
-- absent and `/users/me` reported `is_linked_to_pm: false` even though the
-- account now authenticates through PM SSO — the original no-op flips the wrong
-- way for the verified-local-then-PM-SSO user.
--
-- This column is an explicit, provider-aware marker: `sso_upsert` stamps it on
-- the PM-SSO path regardless of the account's verification state, and only for
-- `provider = 'pm_sso'`, so a future passwordless non-PM SSO provider is never
-- misreported as PM-linked. The reality-server projection surfaces it as
-- `provider = 'pm_sso'`, which `UserInfo::from` treats as linked.
--
-- `users` is RLS-gated, but this is an additive nullable column with no new
-- policy surface (it is read/written on the same rows the existing policies
-- already cover), so no RLS policy change is required.

ALTER TABLE users
    ADD COLUMN IF NOT EXISTS pm_sso_linked_at TIMESTAMPTZ;

COMMENT ON COLUMN users.pm_sso_linked_at IS
    'When this public (portal) account was first linked via PM SSO. Set by UnifiedPortalUserRepo::sso_upsert on the pm_sso path (any verification state). NULL = never linked via PM SSO. Authoritative signal behind reality-server /users/me is_linked_to_pm, replacing the incomplete SSO-only-password-sentinel proxy (issue #4336).';

-- Backfill: existing PM-SSO-provisioned accounts are exactly the ones carrying
-- the SSO-only sentinel today. Seed their link timestamp so they keep reporting
-- is_linked_to_pm=true after the derivation stops relying solely on the
-- sentinel. (Verified-local-then-PM-SSO accounts cannot be recovered here —
-- the link was never persisted before this column — but any future SSO sign-in
-- now stamps them correctly.)
UPDATE users
SET    pm_sso_linked_at = COALESCE(pm_sso_linked_at, updated_at, NOW())
WHERE  principal_kind = 'public'
  AND  password_hash = '!sso-only-no-password'
  AND  pm_sso_linked_at IS NULL;
