---
id: reality/account-listing-edit
name: Edit Listing (Account)
product: reality
sitemapRefs: {}
implementations:
  reality-web:
    route: "/account/listings/[id]/edit"
    component: ListingEditPage
    buildStatus: shipped
    redesignStatus: not-started
    apiStatus: partial
endpoints: []
relatedScreens:
  - id: reality/account
    rel: parent
  - id: reality/listing-edit
    rel: sibling
sharedComponents: []
diagrams: []
useCases: []
epics: []
designSources: []
owner: reality-frontend
---

# Edit Listing (Account)

Owner-facing 5-step listing-edit wizard (Type+location → Details → Photos → Price → Summary), pre-populated from the existing listing. Lives at `frontend/apps/reality-web/src/app/[locale]/account/listings/[id]/edit/page.tsx` (default export `ListingEditPage`). All copy is localized via `useTranslations('pages.listingEdit.*')` across sk/cs/de/en/pl/hu.

API is wired to reality-server through the thin hand-written `@/lib/realtor-api` helpers (`getMyListing` to load, `updateListing` to save, with `RealtorApiError` surfaced inline) — hence `apiStatus: partial`: real wiring, but the helpers are explicitly marked for replacement by the generated client, and publishing (`active`) is moderation-gated rather than a direct write.

Note: distinct from `reality/listing-edit` (the realtor variant). Disambiguation still needed when humans add useCases/epics.

## Notes

### Broader context

The backend carries a listing lifecycle enum (`active`/`paused`/`draft` plus the terminal `sold`/`rented`/`archived`) that is wider than the wizard's 3-state status control (`active`/`inactive`/`draft`). The two mapping directions are the page's historical churn hotspot (#1762, #3197, #3203): getting either wrong silently downgrades a live or terminal listing to `draft`.

### Specific (recent)
- 2026-12-18 — PR #4186 ("guard account listing-edit save-error i18n") added a regression guard for the **save** error path — the sibling of the load-error fix below. `handleSave`'s catch already routed through `describeRealtorError(err, 'errorSaveListing')` (the `useRealtorErrorMessage` / `realtor.*` catalog), replacing an earlier hardcoded Slovak literal (`"Uloženie zlyhalo, skúste znova."`), so en/de/cs visitors no longer saw Slovak save errors; the finding was already resolved on `dev`. The PR pins that behaviour: a new case in `page.i18n.test.tsx` walks the wizard to the summary step, mocks `updateListing` to reject with a `RealtorApiError`, clicks Save, and asserts the translated `errorNetwork` key renders while neither the raw English dev copy nor the old Slovak literal survives. Test-only change; no route, build-surface, or API-surface change — `apiStatus` stays `partial`.
- 2026-11-27 — PR #3793 ("route account error copy through the i18n catalog") localized this page's error copy. The load path now stores the raw thrown value in a `loadError` state and translates it **at render** via the existing `useRealtorErrorMessage` hook (`describeRealtorError(loadError, 'errorLoadListing')`) — deliberately keeping the load effect free of the unstable hook closure — instead of rendering the raw English `RealtorApiError.message`. cs/de/hu/pl/sk visitors no longer see developer-facing English on a load failure. Regression pinned in `page.i18n.test.tsx`. i18n-only change; no route, build-surface, or API-surface change — `apiStatus` stays `partial`.
- 2026-11-04 — PR #3217 extracted the last inline, triplicated, untested bit of `handleSave`: the optional-numeric-field coercion for `sizeSqm`/`rooms`/`floor`, into a unit-tested `_number.ts` helper (`resolveOptionalNumber`), completing the `_price.ts`/`_status.ts` de-churn pattern. It also fixed a latent correctness bug of the same silent-zero family as the price fix (#3197): the old inline `Number(x) || undefined` preserved a numeric `0` but silently dropped the same value when it arrived as the string `'0'` (the Decimal-serialized shape the backend can send). The helper now coerces number and string identically and omits only empty/`null`/`undefined`/non-finite values; `_number.test.ts` pins the regression. No route, build-surface, or API-surface change — pure refactor + test hardening on the shipped baseline.
- 2026-11-02 — PR #3212 extracted the backend-lifecycle ↔ form status mapping out of `page.tsx` into a unit-tested `_status.ts` helper (sibling of the already-extracted `_price.ts`), behind two functions: `mapListingStatusToForm` (backend → form; terminal/unknown values display as `draft`) and `resolveStatusUpdate` (form → backend on save; omits `status` when unchanged to preserve the real terminal state, and never sends `active` directly since publishing is moderation-gated). `_status.test.ts` pins the #1762 silent-downgrade regression in both directions. No route, build-surface, or API-surface change — pure refactor + test hardening on the shipped baseline.
- 2026-05-18 — audit: stub created from `page.tsx`.

## Agent Log

<!-- newest entries on top -->
- 2026-12-19 — agent: screen-map drift reconcile for PR #4186 ("guard account listing-edit save-error i18n"). The PR added a save-path i18n regression test to `page.i18n.test.tsx` (sibling of the #3793 load-path guard) without touching this screen-map. The save error already flows through `describeRealtorError(err, 'errorSaveListing')` on `dev`; the new test pins it (asserts translated `errorNetwork`, rejects the old hardcoded Slovak literal and the raw English copy). Documented under Notes > Specific. No frontmatter change: `component: ListingEditPage`, `buildStatus: shipped`, `apiStatus: partial` all remain accurate (test-only; no route/build/API-surface change). Docs-only.
- 2026-11-27 — agent: screen-map drift reconcile for PR #3793 ("route account error copy through the i18n catalog"). The listing-edit load error is now stored raw (`loadError`) and translated at render through `useRealtorErrorMessage`, replacing the raw English `RealtorApiError.message`. Documented under Notes > Specific. No frontmatter change: `component: ListingEditPage`, `buildStatus: shipped`, and `apiStatus: partial` all remain accurate (i18n-only change, no route/build/API-surface change). Docs-only.
- 2026-11-25 — agent: gap-audit-r15 — saving no longer overwrites the listing title with the first 80 characters of the description; the loaded title is kept (`_title.ts`).

- 2026-11-04 — agent: screen-map drift reconcile for PR #3217 ("extract listing-edit numeric coercion into tested `_number` helper"). Pure refactor of `page.tsx` `handleSave` — extracted the triplicated `sizeSqm`/`rooms`/`floor` optional-numeric coercion into unit-tested `_number.ts` (`resolveOptionalNumber`) and fixed a silent-zero bug (string `'0'` → dropped). Documented under Notes > Specific. No frontmatter change: `buildStatus: shipped` and `apiStatus: partial` both unchanged (no route/build/API-surface change). Docs-only.
- 2026-11-02 — agent: screen-map drift reconcile for PR #3212 ("extract status mapping into tested `_status` helper"). Corrected `component` (`AccountListingEditPage` → actual default export `ListingEditPage`) and `apiStatus` (`stub` → `partial`: the route wires real reality-server calls via `@/lib/realtor-api` `getMyListing`/`updateListing`). Documented the `_status.ts`/`_price.ts` extraction and the #1762 downgrade regression now pinned by `_status.test.ts`. Docs-only change; `buildStatus: shipped` unchanged.
- 2026-05-18 — agent: created stub for unmapped route.
