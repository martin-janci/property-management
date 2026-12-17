# Product-Usage KPI Story — Proposal (NEXT sprint)

> Scope: a **proposal** for an *optional* product-usage KPI story that would
> stand up first-party analytics for three engagement funnels —
> **announcement read & acknowledge rates**, **onboarding completion**, and
> **notification opt-outs**. For each funnel it pins down the event spec the
> story would deliver: **event name**, **trigger**, **properties**, and
> **owner**.
> Audience: pm-data / analytics, the product owner, and the Scrum Master
> doing next-sprint planning.
> Status: **PROPOSAL — not scheduled.** This is framed for the **next**
> (product) sprint. It is explicitly **out of scope for the current
> Hardening & Refactor sprint** (`current_sprint:` in
> `_bmad-output/implementation-artifacts/sprint-status.yaml` — modules-under-watch
> refactors + release-248 quarantine burn-down). Do **not** slot this work into
> the hardening sprint; it waits for the backlog-grooming session that opens the
> next product sprint.

This is a **proposal + target-contract document**, in the same shape as its
siblings in `docs/data/`. It does not claim any of these events are on the wire
today. It reuses the **proposed** analytics names already recorded in
[`story-kpi-definitions.md`](./story-kpi-definitions.md) (Epic 6-2, Epic 10b-6,
Epic 8a-1) so a later telemetry layer adopts one stable set of names rather than
inventing a divergent one. SQL is illustrative (Postgres dialect) and omits the
`organization_id` / RLS scoping that every real query must add.

## 1. Why this is a story, and why it is optional

Every PPT feature named below is **observable through its write path today** —
the API request plus the row it persists — but **none emits a dedicated
analytics event** into a telemetry table (the exceptions elsewhere in the repo
are `support_tooling_events` and `layout_change_events`; see
[`support-tooling-audit-events.md`](./support-tooling-audit-events.md) and
[`layout-publish-event-tracking.md`](./layout-publish-event-tracking.md)). So
the KPIs below are **derivable from domain rows** right now by aggregating the
backing tables, and the dashboards can ship **without** this story.

What this story buys is **first-party instrumentation**: a stable event stream
(who did what, when, with what context) that a dashboard or scheduled metrics
job reads directly, instead of every consumer re-deriving the funnel from raw
domain tables and re-implementing the dedupe / targeting logic. That is a
genuine improvement but **not** a correctness or hardening need — hence
**optional**, and hence the next-sprint framing rather than an intrusion into
the current hardening track.

## 2. House conventions this story adopts

| Convention | Rule |
|------------|------|
| Backend-originated event names | `snake_case`, `verb_noun`, matching the proposed names already in `story-kpi-definitions.md` (`announcement_read`, `onboarding_tour_completed`, `notification_channel_toggled`). Keep them **stable**. |
| Web `trackEvent` bus names | The reality-web / admin-web bus uses dot-namespaced names (`listing.viewed`) — see [`reality-mobile-native-analytics-parity.md`](./reality-mobile-native-analytics-parity.md). Where a funnel is emitted from a web client, mirror the backend `snake_case` name as the bus event name verbatim (no dot alias) so the two stores join cleanly. |
| Property names | `snake_case`. |
| PII posture | Store user identifiers as **UUID only** — never email/name — mirroring the `support_tooling_events` / `layout_change_events` posture. `occurred_at` is `timestamptz` UTC ISO-8601. |
| Emission | **Fire-and-forget**: analytics emission must never change the outcome of the underlying mutation (mirror the existing `notify_layout_change` notifier — `tokio::spawn`ed, only `warn!`s on failure). |
| Persistence sink (if instrumented) | A new append-only, immutable table per the `support_tooling_events` pattern (triggers reject `UPDATE`/`DELETE`; acting-user FK `ON DELETE SET NULL` so the trail survives account deletion, anonymised). Sink choice is an open question — see §6. |

## 3. Funnel 1 — Announcement read & acknowledge rates

**Backing (today):** `POST /api/v1/announcements/{id}/read`,
`POST /api/v1/announcements/{id}/acknowledge`, the acknowledgment-stats endpoint
(`routes/announcements/`), and `get_acknowledgment_stats` on the announcements
repository. Targeting is `announcements.target_type` / `target_ids` (JSONB,
migration `00015`). Proposed names originate in `story-kpi-definitions.md`
Epic 6-2.

### 3.1 KPIs

| KPI | Formula |
|-----|---------|
| **Read rate** | distinct recipients with a `read` event ÷ targeted recipients |
| **Acknowledgment rate** | distinct recipients with an `acknowledged` event ÷ targeted recipients |
| **Read → ack conversion** | distinct `acknowledged` ÷ distinct `read` |
| **Time-to-acknowledge** | p50 / p95 of `occurred_at(acknowledged) − published_at` |

The **targeted-recipient denominator** is the piece a dashboard cannot cheaply
re-derive per view (it must expand `target_type`/`target_ids` against membership
at publish time); capturing it at emit time is the main reason to instrument.

### 3.2 Event spec

| Event name | Trigger | Properties | Owner |
|------------|---------|------------|-------|
| `announcement_read` | The `POST /{id}/read` handler succeeds (first read per recipient; dedupe on `(announcement_id, recipient_id)`). | `announcement_id` uuid, `recipient_id` uuid, `target_type` enum (`all`/narrowed), `published_at` timestamptz, `read_latency_ms` int?, `channel` enum? (`web`/`mobile`), `occurred_at` timestamptz | pm-backend — announcements (`routes/announcements/`) |
| `announcement_acknowledged` | The `POST /{id}/acknowledge` handler succeeds. | `announcement_id` uuid, `recipient_id` uuid, `target_type` enum, `published_at` timestamptz, `ack_latency_ms` int?, `occurred_at` timestamptz | pm-backend — announcements (`routes/announcements/`) |

> Instrumentation status: **derivable from domain rows** today (the `read` /
> `acknowledge` tables + `get_acknowledgment_stats`). The names above are the
> **proposed** analytics names to adopt when first-party instrumentation lands.

## 4. Funnel 2 — Onboarding completion

**Backing (today):** `/api/v1/onboarding`
(`start_tour` / `complete_step` / `complete_tour` / `skip_tour`) backed by
`OnboardingRepository` (Epic 10b-6). The web client additionally has
signup/onboarding events on the `admin-web` `trackEvent` bus
(`frontend/apps/admin-web/src/lib/analytics.ts`) — those should emit the **same**
`snake_case` names so client- and server-side rows join.

### 4.1 KPIs

| KPI | Formula |
|-----|---------|
| **Tour completion rate** | distinct users with `onboarding_tour_completed` ÷ distinct users with `onboarding_tour_started` |
| **Skip rate** | distinct `onboarding_tour_skipped` ÷ distinct `onboarding_tour_started` |
| **Per-step drop-off** | for each step *n*: 1 − (users reaching step *n+1* ÷ users reaching step *n*) |
| **Time-to-complete** | p50 / p95 of `occurred_at(completed) − occurred_at(started)` |

### 4.2 Event spec

| Event name | Trigger | Properties | Owner |
|------------|---------|------------|-------|
| `onboarding_tour_started` | `start_tour` succeeds for a user. | `user_id` uuid, `tour_id` string, `total_steps` int, `entry_point` enum? (`first_login`/`manual`), `occurred_at` timestamptz | pm-backend — onboarding (`OnboardingRepository`) |
| `onboarding_step_completed` | `complete_step` succeeds. | `user_id` uuid, `tour_id` string, `step_index` int, `step_id` string, `occurred_at` timestamptz | pm-backend — onboarding (`OnboardingRepository`) |
| `onboarding_tour_completed` | `complete_tour` succeeds (all steps done). | `user_id` uuid, `tour_id` string, `steps_completed` int, `duration_ms` int?, `occurred_at` timestamptz | pm-backend — onboarding (`OnboardingRepository`) |
| `onboarding_tour_skipped` | `skip_tour` succeeds. | `user_id` uuid, `tour_id` string, `skipped_at_step` int?, `occurred_at` timestamptz | pm-backend — onboarding (`OnboardingRepository`) |

> Instrumentation status: **derivable from domain rows** today via
> `OnboardingRepository`. Names are the **proposed** analytics names (stable
> with `story-kpi-definitions.md` Epic 10b-6). The web client's existing
> onboarding bus events should be reconciled onto these names as part of the
> story.

## 5. Funnel 3 — Notification opt-outs

**Backing (today):** notification-preferences channel toggles (Epic 8a-1),
critical-notification overrides (Epic 8a-2), and WebSocket preference sync
(Epic 8a-3). Channels are email / push / in-app.

### 5.1 KPIs

| KPI | Formula |
|-----|---------|
| **Opt-out rate per channel** | distinct users who disabled channel *c* ÷ distinct active users, for `c ∈ {email, push, in_app}` |
| **Any-opt-out rate** | distinct users who disabled ≥1 channel ÷ distinct active users |
| **Critical-override rate** | distinct users who set a critical-notification override ÷ distinct users with ≥1 channel disabled |
| **Churn-risk signal** | opt-out rate trend week-over-week (a rising opt-out rate is an early disengagement signal) |

### 5.2 Event spec

| Event name | Trigger | Properties | Owner |
|------------|---------|------------|-------|
| `notification_channel_toggled` | A channel preference is persisted (enable or disable) via the notification-preferences handler. | `user_id` uuid, `channel` enum (`email`/`push`/`in_app`), `enabled` bool, `category` string? (notification category, if per-category), `source` enum? (`settings_ui`/`unsubscribe_link`), `occurred_at` timestamptz | pm-backend — notification-preferences |
| `critical_notification_override_set` | A critical-notification override is persisted. | `user_id` uuid, `channel` enum, `override_enabled` bool, `occurred_at` timestamptz | pm-backend — notification-preferences |

> Note on polarity: emit on **every** toggle (not only disables) with an
> explicit `enabled` boolean, so opt-**in** recovery is observable too; the
> opt-out KPIs filter `enabled = false`. Instrumentation status: **derivable
> from preference rows** today — compute the opt-out rate from the current
> preference table. Names stable with `story-kpi-definitions.md` Epic 8a-1 /
> 8a-2.

## 6. Open questions (resolve during next-sprint grooming)

1. **Sink choice.** Should these land in one shared `product_usage_events`
   append-only table (the `support_tooling_events` / `layout_change_events`
   pattern), be folded into an existing sink, or go only to an external
   analytics pipe? This proposal assumes a new immutable table; confirm before
   building. Until then, every KPI is computed by aggregating the domain rows
   named in the **Backing** notes.
2. **Client vs server emit for onboarding.** The onboarding funnel has both a
   server path (`OnboardingRepository`) and existing web-bus events. Decide the
   single source of truth (prefer server-side for the acknowledgment/completion
   business events; keep client-bus events for UI-only steps) so a user is not
   double-counted.
3. **Active-user denominator.** The opt-out and read/ack rates need a shared,
   agreed "active user" definition (e.g. ≥1 session in the trailing 30 days)
   so the three funnels' denominators are comparable.
4. **Retention window.** If persisted, adopt the house 730-day (24-month)
   window used by `support_tooling_events` / `layout_change_events` (GDPR
   storage-limitation, Art. 5(1)(e)), with prune gated by a `app.retention_prune`
   GUC so the append-only trigger still blocks every other delete.
5. **Scope / sizing.** Confirm whether all three funnels are one story or three,
   and whether the shared sink + active-user definition is a prerequisite
   sub-task. None of this is a hardening-sprint item — it enters planning only
   when the next product sprint opens.

## 7. Summary table (one row per event)

| Funnel | Event | Trigger (success of) | Owner |
|--------|-------|----------------------|-------|
| Announcements | `announcement_read` | `POST /announcements/{id}/read` | pm-backend — announcements |
| Announcements | `announcement_acknowledged` | `POST /announcements/{id}/acknowledge` | pm-backend — announcements |
| Onboarding | `onboarding_tour_started` | `start_tour` | pm-backend — onboarding |
| Onboarding | `onboarding_step_completed` | `complete_step` | pm-backend — onboarding |
| Onboarding | `onboarding_tour_completed` | `complete_tour` | pm-backend — onboarding |
| Onboarding | `onboarding_tour_skipped` | `skip_tour` | pm-backend — onboarding |
| Notifications | `notification_channel_toggled` | channel-preference persist | pm-backend — notification-preferences |
| Notifications | `critical_notification_override_set` | critical-override persist | pm-backend — notification-preferences |

Recording this proposal here keeps the event names stable and prevents a future
implementer from inventing a divergent set when this story is eventually
scheduled.
