/**
 * Faults route group (UC-03).
 *
 * Owns the fault API↔UI mappers and the route-wrapper components, plus the
 * `<Route>` table fragment. Extracted from App.tsx to isolate fault work.
 */
import type {
  FaultSummary as ApiFaultSummary,
  FaultAttachment,
  FaultComment,
  FaultListQuery,
  FaultTimelineEntry,
  FaultWithDetails,
} from '@ppt/api-client';
import {
  addAttachment as addFaultAttachment,
  useAddAttachment,
  useAddComment,
  useAddWorkNote,
  useAssignFault,
  useBuildings,
  useConfirmFault,
  useCreateFault,
  useDeleteAttachment,
  useFault,
  useFaultComments,
  useFaultStatistics,
  useFaults,
  useOrgMembers,
  useReopenFault,
  useResolveFault,
  useTriageFault,
  useUpdateFault,
  useWithdrawFault,
} from '@ppt/api-client';
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Route, useNavigate, useParams, useSearchParams } from 'react-router-dom';
import { ProtectedRoute, useToast } from '../../components';
import { useAuth } from '../../contexts';
import { useUnits } from '../../features/buildings/hooks';
import type {
  FaultCommentEntry,
  FaultDetail,
  FaultReportFilters,
  FaultAttachment as UiFaultAttachment,
} from '../../features/faults';
import type {
  FaultStatus,
  FaultSummary as UiFaultSummary,
} from '../../features/faults/components/FaultCard';
import type { TimelineAction, TimelineEntry } from '../../features/faults/components/FaultTimeline';
import {
  CreateFaultPage,
  EditFaultPage,
  FaultDetailPage,
  FaultReportsPage,
  FaultsPage,
} from '../lazyRoutes';
import { isManagerRole, MANAGER_ROLES } from '../shared';

/**
 * Map API FaultStatus (snake_case values) → UI FaultStatus.
 *
 * API: 'reported' | 'triaged' | 'in_progress' | 'scheduled' | 'on_hold' | 'resolved' | 'closed' | 'reopened'
 * UI:  'new'      | 'triaged' | 'in_progress' | 'scheduled' | 'waiting_parts' | 'resolved' | 'closed' | 'reopened'
 */
function mapApiFaultStatusToUi(status: ApiFaultSummary['status']): FaultStatus {
  const mapping: Record<ApiFaultSummary['status'], FaultStatus> = {
    new: 'new',
    triaged: 'triaged',
    in_progress: 'in_progress',
    scheduled: 'scheduled',
    waiting_parts: 'waiting_parts',
    resolved: 'resolved',
    closed: 'closed',
    reopened: 'reopened',
  };
  return mapping[status] ?? 'new';
}

/**
 * Map UI fault status (used by FaultCard) to the API status enum.
 * Module-level (#486) so the route wrapper doesn't recreate it per call.
 */
const UI_FAULT_STATUS_TO_API: Record<FaultStatus, ApiFaultSummary['status'] | undefined> = {
  new: 'new',
  triaged: 'triaged',
  in_progress: 'in_progress',
  waiting_parts: 'waiting_parts',
  scheduled: 'scheduled',
  resolved: 'resolved',
  closed: 'closed',
  reopened: 'reopened',
};

/**
 * Allowed values for the `?status`/`?category`/`?priority` list filters,
 * mirrored from the API enums (`@ppt/api-client`). Used to validate the raw
 * URL query string before it is seeded into the list query.
 */
const FAULT_STATUS_VALUES = [
  'new',
  'triaged',
  'in_progress',
  'waiting_parts',
  'scheduled',
  'resolved',
  'closed',
  'reopened',
] as const satisfies readonly NonNullable<FaultListQuery['status']>[];
const FAULT_CATEGORY_VALUES = [
  'plumbing',
  'electrical',
  'heating',
  'structural',
  'exterior',
  'elevator',
  'common_area',
  'security',
  'cleaning',
  'other',
] as const satisfies readonly NonNullable<FaultListQuery['category']>[];
const FAULT_PRIORITY_VALUES = [
  'low',
  'medium',
  'high',
  'urgent',
] as const satisfies readonly NonNullable<FaultListQuery['priority']>[];

/**
 * Return `raw` only if it is a member of `allowed`, otherwise `undefined`.
 *
 * Guards the `as`-cast of untrusted URL query params against the API enum
 * types: a typo'd or hand-edited value (`/faults?status=foo`) is dropped
 * rather than forwarded to the API as a bad request / invalid filter.
 */
function validEnumParam<T extends string>(
  raw: string | null,
  allowed: readonly T[]
): T | undefined {
  return raw != null && (allowed as readonly string[]).includes(raw) ? (raw as T) : undefined;
}

/** Transform API FaultSummary (snake_case) → UI FaultSummary (camelCase) */
function transformApiFaultToUi(fault: ApiFaultSummary): UiFaultSummary {
  return {
    id: fault.id,
    buildingId: fault.building_id,
    unitId: fault.unit_id,
    title: fault.title,
    category: fault.category,
    priority: fault.priority ?? 'medium',
    status: mapApiFaultStatusToUi(fault.status),
    createdAt: fault.created_at,
  };
}

/**
 * Map API FaultWithDetails (snake_case) → page-level FaultDetail (camelCase).
 *
 * The api-client `FaultWithDetails` mirrors the backend model: nullable columns
 * are typed `T | null`, while the page `FaultDetail` uses optional (`T | undefined`)
 * fields, so we strip `null` → `undefined` on the nullable fields.
 */
function mapApiFaultDetailToUi(fault: FaultWithDetails): FaultDetail {
  return {
    id: fault.id,
    organizationId: fault.organization_id,
    buildingId: fault.building_id,
    unitId: fault.unit_id ?? undefined,
    reporterId: fault.reporter_id,
    title: fault.title,
    description: fault.description,
    locationDescription: fault.location_description ?? undefined,
    category: fault.category,
    priority: fault.priority ?? 'medium',
    status: mapApiFaultStatusToUi(fault.status),
    aiCategory: fault.ai_category ?? undefined,
    aiPriority: fault.ai_priority ?? undefined,
    aiConfidence: fault.ai_confidence != null ? Number(fault.ai_confidence) : undefined,
    assignedTo: fault.assigned_to ?? undefined,
    assignedAt: fault.assigned_at ?? undefined,
    triagedBy: fault.triaged_by ?? undefined,
    triagedAt: fault.triaged_at ?? undefined,
    resolvedAt: fault.resolved_at ?? undefined,
    resolvedBy: fault.resolved_by ?? undefined,
    resolutionNotes: fault.resolution_notes ?? undefined,
    confirmedAt: fault.confirmed_at ?? undefined,
    confirmedBy: fault.confirmed_by ?? undefined,
    rating: fault.rating ?? undefined,
    feedback: fault.feedback ?? undefined,
    scheduledDate: fault.scheduled_date ?? undefined,
    estimatedCompletion: fault.estimated_completion ?? undefined,
    createdAt: fault.created_at,
    updatedAt: fault.updated_at,
    reporterName: fault.reporter_name,
    reporterEmail: fault.reporter_email,
    buildingName: fault.building_name,
    buildingAddress: fault.building_address,
    unitDesignation: fault.unit_designation ?? undefined,
    assignedToName: fault.assigned_to_name ?? undefined,
    attachmentCount: fault.attachment_count,
    commentCount: fault.comment_count,
  };
}

/**
 * Map an API fault `event_type` string to the page TimelineEntry `action`.
 * Unknown event types fall back to `status_changed`.
 */
function mapFaultEventTypeToAction(eventType: string): TimelineAction {
  const mapping: Record<string, TimelineAction> = {
    created: 'created',
    reported: 'created',
    triaged: 'triaged',
    assigned: 'assigned',
    status_changed: 'status_changed',
    priority_changed: 'priority_changed',
    work_note: 'work_note',
    comment: 'comment',
    comment_added: 'comment',
    attachment_added: 'attachment_added',
    scheduled: 'scheduled',
    resolved: 'resolved',
    confirmed: 'confirmed',
    reopened: 'reopened',
    rated: 'rated',
  };
  return mapping[eventType] ?? 'status_changed';
}

/** Map API FaultTimelineEntry (snake_case) → page TimelineEntry. */
function mapApiFaultTimelineToUi(entry: FaultTimelineEntry): TimelineEntry {
  return {
    id: entry.id,
    faultId: entry.fault_id,
    userId: entry.user_id,
    action: mapFaultEventTypeToAction(entry.action),
    note: entry.note ?? undefined,
    oldValue: entry.old_value ?? undefined,
    newValue: entry.new_value ?? undefined,
    isInternal: entry.is_internal,
    createdAt: entry.created_at,
    userName: entry.user_name ?? '',
    userEmail: entry.user_email ?? '',
  };
}

/** Map API FaultAttachment (snake_case) → page FaultAttachment. */
function mapApiFaultAttachmentToUi(att: FaultAttachment): UiFaultAttachment {
  return {
    id: att.id,
    faultId: att.fault_id,
    filename: att.filename,
    originalFilename: att.original_filename,
    contentType: att.content_type,
    sizeBytes: att.size_bytes,
    storageUrl: att.storage_url,
    thumbnailUrl: att.thumbnail_url,
    description: att.description,
    createdAt: att.created_at,
  };
}

/** Map API FaultComment (snake_case) → page FaultCommentEntry. */
export function mapApiFaultCommentToUi(comment: FaultComment): FaultCommentEntry {
  return {
    id: comment.id,
    authorName: comment.author_name,
    content: comment.content,
    isInternal: comment.is_internal,
    kind: comment.kind ?? 'comment',
    createdAt: comment.created_at,
  };
}

/**
 * Staff a manager can assign a fault to: organisation members holding a
 * manager-level role (`MANAGER_ROLES`, matching the api-server's
 * `is_manager_in_org`), as `{ id, name }` options sorted by name.
 */
export function faultAssigneeOptions(
  members: Array<{ user_id: string; name: string; email: string; role_type: string }>
): Array<{ id: string; name: string }> {
  return members
    .filter((m) => isManagerRole(m.role_type))
    .map((m) => ({ id: m.user_id, name: m.name || m.email }))
    .sort((a, b) => a.name.localeCompare(b.name));
}

/**
 * Route wrapper for faults list page (UC-03, gap-79-1).
 *
 * Wired to @ppt/api-client TanStack Query hooks:
 *   useFaults           — list + pagination + filters (with snake_case→camelCase mapping)
 *   useFaultStatistics  — GET /api/v1/faults/statistics (summary bar: total/open/closed)
 *
 * API FaultSummary uses snake_case and a slightly different status enum;
 * transformApiFaultToUi() bridges the gap to the UI FaultCard type.
 */
function FaultsPageRoute() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const { showToast } = useToast();
  const { user } = useAuth();
  const isManager = isManagerRole(user?.role);
  const [searchParams] = useSearchParams();
  // Seed the initial query from URL params so reports-page drill-down
  // (`/faults?status=new`) lands on a pre-filtered list. The raw query values
  // are validated against the API enums (validEnumParam) before use so a typo'd
  // or hand-edited param (`/faults?status=foo`) is dropped to `undefined`
  // instead of being forwarded as a bad request / invalid filter.
  const [faultQuery, setFaultQuery] = useState<FaultListQuery>(() => ({
    page: 1,
    limit: 10,
    status: validEnumParam(searchParams.get('status'), FAULT_STATUS_VALUES),
    category: validEnumParam(searchParams.get('category'), FAULT_CATEGORY_VALUES),
    priority: validEnumParam(searchParams.get('priority'), FAULT_PRIORITY_VALUES),
  }));

  const { data, isLoading, error, refetch } = useFaults(faultQuery);
  // Statistics are building-wide (no building filter at list level yet); fetched
  // unconditionally so the summary bar is always up-to-date alongside the list.
  const { data: statsData } = useFaultStatistics();

  useEffect(() => {
    if (error) {
      showToast({
        type: 'error',
        title: t('faults.failedToLoad', { defaultValue: 'Failed to load faults' }),
        error: error,
      });
    }
  }, [error, showToast, t]);

  const faults = (data?.faults ?? []).map(transformApiFaultToUi);
  const total = data?.count ?? 0;

  // useCallback so child FaultsPage doesn't re-render on every parent render
  // (#486). Status mapping uses the module-level UI_FAULT_STATUS_TO_API.
  const handleFaultsFilterChange = useCallback(
    (params: {
      status?: FaultStatus;
      category?: ApiFaultSummary['category'];
      priority?: ApiFaultSummary['priority'];
      search?: string;
      page?: number;
      pageSize?: number;
    }) => {
      setFaultQuery({
        status: params.status ? UI_FAULT_STATUS_TO_API[params.status] : undefined,
        category: params.category,
        priority: params.priority,
        search: params.search,
        page: params.page,
        limit: params.pageSize,
      });
    },
    []
  );

  const stats = statsData
    ? {
        total_count: statsData.total_count,
        open_count: statsData.open_count,
        // Use the API's first-class closed_count rather than re-deriving
        // total - open, so the figure can't silently break if open/closed
        // partition semantics change (#1588 F2).
        closed_count: statsData.closed_count,
      }
    : undefined;

  return (
    <FaultsPage
      faults={faults}
      total={total}
      isLoading={isLoading}
      isError={!!error}
      onRetry={() => {
        void refetch();
      }}
      // No onDelete on the list: reports are withdrawn by their reporter
      // from the detail page (POST /faults/{id}/withdraw).
      stats={stats}
      onNavigateToCreate={() => navigate('/faults/new')}
      onNavigateToView={(id) => navigate(`/faults/${id}`)}
      // Edit and triage are manager actions (PUT /faults/{id} and triage
      // return 403 for residents), so the cards only offer them to managers.
      onNavigateToEdit={isManager ? (id) => navigate(`/faults/${id}/edit`) : undefined}
      onNavigateToTriage={isManager ? (id) => navigate(`/faults/${id}`) : undefined}
      onNavigateToReports={isManager ? () => navigate('/faults/reports') : undefined}
      onFilterChange={handleFaultsFilterChange}
    />
  );
}

/**
 * Units of the building selected in the fault form, in the `{ id, designation }`
 * shape FaultForm renders (GET /api/v1/buildings/{id}/units). Empty until a
 * building is chosen.
 */
export function useFaultFormUnits(buildingId: string) {
  const { data } = useUnits(buildingId, { limit: 100 }, !!buildingId);
  return (data?.units ?? []).map((u) => ({ id: u.id, designation: u.designation }));
}

function CreateFaultPageRoute() {
  const navigate = useNavigate();
  const { t } = useTranslation();
  const { showToast } = useToast();
  const { data: buildingsData } = useBuildings();
  const createFault = useCreateFault();
  const [buildingId, setBuildingId] = useState('');
  const units = useFaultFormUnits(buildingId);

  const buildings = (buildingsData?.items ?? []).map((b) => ({ id: b.id, name: b.name }));

  return (
    <CreateFaultPage
      buildings={buildings}
      units={units}
      onBuildingChange={setBuildingId}
      // Photos are uploaded after the fault is created (presigned upload via
      // addAttachment); a failed photo is reported, the fault still stands.
      enablePhotoFirst
      isSubmitting={createFault.isPending}
      onSubmit={async (data) => {
        try {
          // Map FaultFormData (camelCase) -> CreateFaultRequest (snake_case).
          const created = await createFault.mutateAsync({
            building_id: data.buildingId,
            unit_id: data.unitId,
            title: data.title,
            description: data.description,
            location_description: data.locationDescription,
            category: data.category,
            priority: data.priority,
          });
          const photos = data.photos ?? [];
          if (created?.id && photos.length > 0) {
            const results = await Promise.allSettled(
              photos.map((file) => addFaultAttachment(created.id, file))
            );
            const failed = results.filter((r) => r.status === 'rejected').length;
            if (failed > 0) {
              showToast({
                type: 'warning',
                title: t('faults.photoUploadFailed'),
                message: t('faults.photosNotAttached', {
                  failed,
                  total: photos.length,
                }),
              });
            }
          }
          showToast({
            type: 'success',
            title: t('common.created', { defaultValue: 'Created' }),
            message: t('faults.reported', { defaultValue: 'Fault reported' }),
          });
          navigate(created?.id ? `/faults/${created.id}` : '/faults');
        } catch (err) {
          showToast({
            type: 'error',
            title: t('faults.reportFailed', { defaultValue: 'Failed to report fault' }),
            error: err,
          });
        }
      }}
      onCancel={() => navigate('/faults')}
    />
  );
}

/**
 * Route wrapper for fault detail page (UC-03, #970.1).
 *
 * Wired to @ppt/api-client fault hooks (TanStack Query). `useFault` returns the
 * `FaultDetailResponse` ({ fault, timeline, attachments }); the snake_case API
 * shapes are mapped to the page's camelCase `FaultDetail` / `TimelineEntry` /
 * `FaultAttachment` via the module-level mappers near `transformApiFaultToUi`.
 */
function FaultDetailPageRoute() {
  const { faultId } = useParams<{ faultId: string }>();
  const navigate = useNavigate();
  const { showToast } = useToast();
  const { t } = useTranslation();
  const { user } = useAuth();
  const isManager = isManagerRole(user?.role);

  const { data, isLoading, error } = useFault(faultId ?? '');
  // Manager-only data: the comments / work-notes list and the staff picker.
  const commentsQuery = useFaultComments(isManager ? (faultId ?? '') : '');
  const { data: membersData } = useOrgMembers(
    isManager ? (user?.organizationId ?? undefined) : undefined
  );
  const assign = useAssignFault(faultId ?? '');
  const addWorkNote = useAddWorkNote(faultId ?? '');
  const triage = useTriageFault(faultId ?? '');
  const resolve = useResolveFault(faultId ?? '');
  const confirm = useConfirmFault(faultId ?? '');
  const reopen = useReopenFault(faultId ?? '');
  const addComment = useAddComment(faultId ?? '');
  const deleteAttachment = useDeleteAttachment(faultId ?? '');
  const addAttachment = useAddAttachment(faultId ?? '');
  const withdraw = useWithdrawFault();

  useEffect(() => {
    if (error) {
      showToast({
        type: 'error',
        title: t('faults.failedToLoad', { defaultValue: 'Failed to load fault' }),
        error: error,
      });
    }
  }, [error, showToast, t]);

  if (!faultId) {
    return <div>{t('errors.faultNotFound', 'Fault not found')}</div>;
  }

  const technicians = faultAssigneeOptions(membersData?.members ?? []);

  const fault = data?.fault ? mapApiFaultDetailToUi(data.fault) : undefined;
  const timeline = (data?.timeline ?? []).map(mapApiFaultTimelineToUi);
  const attachments = (data?.attachments ?? []).map(mapApiFaultAttachmentToUi);

  if (isLoading || !fault) {
    return (
      <div className="flex items-center justify-center py-12">
        <div className="animate-spin rounded-full h-8 w-8 border-b-2 border-blue-600" />
      </div>
    );
  }

  return (
    <FaultDetailPage
      fault={fault}
      timeline={timeline}
      attachments={attachments}
      technicians={technicians}
      isManager={isManager}
      isLoading={isLoading}
      onBack={() => navigate('/faults')}
      onEdit={() => navigate(`/faults/${faultId}/edit`)}
      onTriage={(triageData) =>
        triage.mutate(
          {
            priority: triageData.priority,
            category: triageData.category,
            assigned_to: triageData.assignedTo,
          },
          {
            onError: (err) =>
              showToast({ type: 'error', title: t('faults.triageFailed'), error: err }),
          }
        )
      }
      onResolve={(notes) =>
        resolve.mutate(
          { resolution_notes: notes },
          {
            onError: (err) =>
              showToast({ type: 'error', title: t('faults.resolveFailed'), error: err }),
          }
        )
      }
      onConfirm={(rating) =>
        confirm.mutate(rating, {
          onError: (err) =>
            showToast({ type: 'error', title: t('faults.confirmFailed'), error: err }),
        })
      }
      onReopen={(reason) =>
        reopen.mutate(reason, {
          onError: (err) =>
            showToast({ type: 'error', title: t('faults.reopenFailed'), error: err }),
        })
      }
      onAddComment={(content, isInternal) =>
        addComment.mutate(
          { content, is_internal: isInternal },
          {
            onError: (err) =>
              showToast({ type: 'error', title: t('faults.commentFailed'), error: err }),
          }
        )
      }
      // Presigned upload: documents/upload-url → PUT → POST attachments.
      onAddAttachment={(file) =>
        addAttachment.mutate(file, {
          onError: (err) =>
            showToast({
              type: 'error',
              title: t('faults.photoUploadFailed'),
              error: err,
            }),
        })
      }
      isUploadingAttachment={addAttachment.isPending}
      onDeleteAttachment={(id) =>
        deleteAttachment.mutate(id, {
          onError: (err) =>
            showToast({ type: 'error', title: t('faults.attachmentDeleteFailed'), error: err }),
        })
      }
      onAssign={(userId) =>
        assign.mutate(userId, {
          onSuccess: () => showToast({ type: 'success', title: t('faults.manage.assigned') }),
          onError: (err) =>
            showToast({ type: 'error', title: t('faults.manage.assignFailed'), error: err }),
        })
      }
      isAssigning={assign.isPending}
      onAddWorkNote={(note) =>
        addWorkNote.mutate(
          { content: note },
          {
            onSuccess: () => {
              // Work notes show up in the comments list too — refresh it.
              commentsQuery.refetch();
              showToast({ type: 'success', title: t('faults.manage.workNoteAdded') });
            },
            onError: (err) =>
              showToast({ type: 'error', title: t('faults.manage.workNoteFailed'), error: err }),
          }
        )
      }
      isAddingWorkNote={addWorkNote.isPending}
      comments={isManager ? (commentsQuery.data ?? []).map(mapApiFaultCommentToUi) : undefined}
      isCommentsLoading={commentsQuery.isLoading}
      isCommentsError={commentsQuery.isError}
      onWithdraw={
        fault.reporterId === user?.id
          ? () =>
              withdraw.mutate(faultId, {
                onSuccess: () => {
                  showToast({ type: 'success', title: t('faults.withdrawn') });
                  navigate('/faults');
                },
                onError: (err) =>
                  showToast({ type: 'error', title: t('faults.withdrawFailed'), error: err }),
              })
          : undefined
      }
    />
  );
}

function EditFaultPageRoute() {
  const { faultId } = useParams<{ faultId: string }>();
  const navigate = useNavigate();
  const { showToast } = useToast();
  const { t } = useTranslation();
  const { data, isLoading } = useFault(faultId ?? '');
  const { data: buildingsData } = useBuildings();
  const updateFault = useUpdateFault(faultId ?? '');
  const [selectedBuildingId, setSelectedBuildingId] = useState<string | undefined>();
  const units = useFaultFormUnits(selectedBuildingId ?? data?.fault.building_id ?? '');

  if (!faultId) {
    return <div>{t('errors.faultNotFound', 'Fault not found')}</div>;
  }
  if (isLoading || !data) {
    return <div className="p-6">Loading…</div>;
  }

  const fault = data.fault;
  const buildings = (buildingsData?.items ?? []).map((b) => ({ id: b.id, name: b.name }));

  return (
    <EditFaultPage
      faultId={faultId}
      initialData={{
        buildingId: fault.building_id,
        unitId: fault.unit_id ?? undefined,
        title: fault.title,
        description: fault.description,
        locationDescription: fault.location_description ?? undefined,
        category: fault.category,
        priority: fault.priority,
      }}
      buildings={buildings}
      units={units}
      onBuildingChange={setSelectedBuildingId}
      isSubmitting={updateFault.isPending}
      onSubmit={async (formData) => {
        try {
          await updateFault.mutateAsync({
            title: formData.title,
            description: formData.description,
            location_description: formData.locationDescription,
            category: formData.category,
          });
          showToast({
            type: 'success',
            title: t('common.updated', { defaultValue: 'Updated' }),
            message: t('faults.updated', { defaultValue: 'Fault updated' }),
          });
          navigate(`/faults/${faultId}`);
        } catch (err) {
          showToast({
            type: 'error',
            title: t('faults.updateFailed', { defaultValue: 'Failed to update fault' }),
            error: err,
          });
        }
      }}
      onCancel={() => navigate(`/faults/${faultId}`)}
    />
  );
}

/**
 * Fault reports / analytics page (Story 4.7, BIT-186).
 *
 * Manager-only — gating mirrors isManagerRole (the page renders an access
 * notice for non-managers). Owns the building + date-range filter state that
 * drives useFaultStatistics, and drills down into the faults list.
 */
function FaultReportsPageRoute() {
  const navigate = useNavigate();
  const { user } = useAuth();
  const isManager = isManagerRole(user?.role);

  const [filters, setFilters] = useState<FaultReportFilters>({});
  const { data: buildingsData } = useBuildings();
  const buildings = (buildingsData?.items ?? []).map((b) => ({ id: b.id, name: b.name }));

  const { data, isLoading, error, refetch } = useFaultStatistics(filters);

  const handleDrillDown = (params: { status?: string; category?: string; priority?: string }) => {
    const search = new URLSearchParams();
    if (params.status) search.set('status', params.status);
    if (params.category) search.set('category', params.category);
    if (params.priority) search.set('priority', params.priority);
    navigate(`/faults?${search.toString()}`);
  };

  return (
    <FaultReportsPage
      isManager={isManager}
      stats={isManager ? data : undefined}
      isLoading={isManager && isLoading}
      isError={!!error}
      onRetry={() => {
        void refetch();
      }}
      buildings={buildings}
      filters={filters}
      onFiltersChange={setFilters}
      onDrillDown={handleDrillDown}
    />
  );
}

/** Faults routes (UC-03). */
export function faultRoutes() {
  return (
    <>
      {/* Auth-only (not role-gated): residents see their own reported faults and
          can file new ones; managers see the full list. Both require a signed-in
          user, so wrapped in <ProtectedRoute> like every peer management group —
          an anonymous visitor is redirected to /login with the return URL
          captured instead of rendering the page chrome
          (code-review `…core-route-groups-no-protectedroute`). */}
      <Route
        path="/faults"
        element={
          <ProtectedRoute>
            <FaultsPageRoute />
          </ProtectedRoute>
        }
      />
      <Route
        path="/faults/new"
        element={
          <ProtectedRoute>
            <CreateFaultPageRoute />
          </ProtectedRoute>
        }
      />
      <Route
        path="/faults/reports"
        element={
          <ProtectedRoute requiredRoles={[...MANAGER_ROLES]}>
            <FaultReportsPageRoute />
          </ProtectedRoute>
        }
      />
      {/* Auth-only: fault detail is readable by the reporter/resident and the
          manager; wrapped in <ProtectedRoute> so an anonymous deep-link
          redirects to /login (return URL captured) rather than rendering. */}
      <Route
        path="/faults/:faultId"
        element={
          <ProtectedRoute>
            <FaultDetailPageRoute />
          </ProtectedRoute>
        }
      />
      <Route
        path="/faults/:faultId/edit"
        element={
          <ProtectedRoute requiredRoles={[...MANAGER_ROLES]}>
            <EditFaultPageRoute />
          </ProtectedRoute>
        }
      />
    </>
  );
}
