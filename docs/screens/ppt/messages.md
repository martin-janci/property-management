---
id: ppt/messages
name: Messages
product: ppt
sitemapRefs: {}
implementations:
  ppt-web:
    route: "/messages"
    component: MessagesPage
    buildStatus: shipped
    redesignStatus: not-started
    apiStatus: complete
endpoints: []
relatedScreens: []
sharedComponents: []
diagrams: []
useCases:
  - UC-07
epics:
  - Epic-6
designSources: []
owner: pm-frontend
---

# Messages

Wired to real API in 2026-05-24 (Epic 6, Story 6.5). MessagesPageRoute uses
`useThreads` and `useUnreadCount` from `@ppt/api-client` via the local
`features/messaging/hooks/useMessaging.ts` adapter. Pagination is mapped from
the UI's page/pageSize params to the API's limit/offset params.

## Notes

### Specific (recent)
- 2026-11-29 — PR #3899 added a dedicated auth-guard regression test for the messaging route group (`routes/groups/messaging-community-auth-guard.route.test.tsx`): mounts the real `messagingRoutes()` fragment and asserts an anonymous visitor at `/messages` is redirected to `/login` (content does not render) while an authenticated resident of any role reaches the inbox. Previously the `<ProtectedRoute>` wrapper here was only covered generically via `mgmt-routes-auth-guard.route.test.tsx`; this is now a direct test that fails if the wrapper is dropped from `messaging.tsx`. Test-only change — no route/component/`buildStatus`/`apiStatus` change.
- 2026-11-16 — PR #3486 wrapped this route in `<ProtectedRoute>` (auth-only, not role-gated) in `frontend/apps/ppt-web/src/routes/groups/messaging.tsx` — matching the guarded peer groups and the `/settings/privacy` precedent. An anonymous visitor is now redirected to `/login` (return-URL captured) instead of rendering page chrome; manager-only in-page actions remain gated via `isManagerRole`. `buildStatus`/`apiStatus` unchanged. Guard regression-covered by `routes/groups/mgmt-routes-auth-guard.route.test.tsx` and (since PR #3899) by the dedicated `messaging-community-auth-guard.route.test.tsx`.
- 2026-05-18 — audit: stub created from `frontend/apps/ppt-web/src/App.tsx:490`.
- 2026-05-24 — api-integration: wired to GET /api/v1/messages/threads + unread-count; onDeleteThreads shows a not-supported toast (API does not expose thread deletion).
- 2026-06-25 — group conversations (BIT-244): thread list renders the full participant set, not one arbitrary "other". `ThreadWithPreview.otherParticipant` → `participants: ParticipantInfo[]` (backend PR #1848); list preview attributed to the actual last-message sender.
- 2026-08-31 — realtime sync (PR #2889): the `messages` query root now auto-refetches on a `message.created` frame (and on `notification.created` with `category: messages`). Previously `WebSocketContext.eventToQueryKeys` keyed on dead `entity:*` names the api-server never emits, and `App.tsx` never passed `onEntityEvent`, so this list never refreshed in realtime (100% dead sync). REST wiring unchanged.

## Agent Log
- 2026-11-29 — agent: screen-map-drift-pr-3899 — reconciled with merged PR #3899. The PR is test-only: it added `routes/groups/messaging-community-auth-guard.route.test.tsx`, a dedicated auth-guard regression test for the `/messages` entry route (anon → `/login`, authed resident → inbox). No production route/component change, so no screen-map drift — `/messages`, `/messages/new`, `/messages/:threadId` all already map to shipped docs. Frontmatter unchanged; recorded the new coverage in Notes. `screen-map validate --strict` clean (174 maps, 0 errors); `update` shows no route-level drift (only pre-existing repo-wide unknown-component/unknown-epic noise).
- 2026-11-24 — agent: gap-audit-r14 — mobile gained NewMessage (`screens/messages/NewMessageScreen.tsx`): pick a directory neighbour, POST /messages/threads with `recipientId` + `initialMessage`, then open the thread. The "+ New message" button used to land on the Dashboard. No ppt-web change.
- 2026-11-16 — agent: screen-map-drift-pr-3486 — reconciled with merged PR #3486: route now gated behind `<ProtectedRoute>` (auth-only, not role-gated) in `routes/groups/messaging.tsx`; anonymous visitors redirect to `/login`. No route/component/buildStatus/apiStatus change.
- 2026-08-31 — agent: screen-map-drift-pr-2889-ppt — reconcile drift from PR #2889 (realtime ws→query-invalidation fix). ppt-web `WebSocketContext` re-keyed cache invalidation from dead `entity:*` names to the api-server's canonical `domain.action` events, and `App.tsx` now wires `onEntityEvent → queryClient.invalidateQueries`, so the `messages` root is invalidated on `message.created` / `notification.created(category=messages)`. No route/component/endpoint/status change — frontmatter unchanged; docs-only.
- 2026-07-13 — agent: gap-screens-normalize-frontmatter — normalized story-id-style epic ref(s) Epic-6-5 → Epic-6 (strip story suffix); /screens validate clean.
- 2026-06-25 — agent: group conversations (BIT-244 / PM #972.5b) — `mapApiThreadToUi` maps every other participant from `participants[]`; preview sender resolved from the participant list. No route/status change.
- 2026-05-18 — agent: created stub for unmapped route.
- 2026-05-24 — agent: promoted apiStatus stub→integrated; wired MessagesPageRoute to useThreads/useUnreadCount hooks.
- 2026-06-25 — agent: reconciliation pass — sprint-status 6-5 flipped ready-for-dev→done. Backend (20+ endpoints, RLS repo, migrations 00017/00018/00019/00189/00190/00191, cross-tenant tests) and ppt-web (MessagesPage/ThreadDetailPage/NewMessagePage + hooks) confirmed shipped. Gate #486 satisfied: getToken() in useMessaging.ts routes through centralised token-provider.ts (globalTokenProvider via AuthContext), not a raw bypass. Mobile messaging UI deferred and not overstated.
