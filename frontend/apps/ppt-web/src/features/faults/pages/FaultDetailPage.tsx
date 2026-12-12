/**
 * FaultDetailPage - displays full fault details with timeline.
 * Epic 4: Fault Reporting & Resolution (UC-03.5, UC-03.6, UC-03.7, UC-03.10, UC-03.11)
 *
 * Managers additionally get (Story 4.3 / 4.4): an assignment control
 * (`POST /faults/{id}/assign`), a work-note form (`POST /faults/{id}/work-notes`)
 * and the comments / work-notes list (`GET /faults/{id}/comments`). Each is
 * rendered only when `isManager` and its handler / data prop are supplied, so
 * the resident view is unchanged.
 */

import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useConfirmDialog } from '../../../components/useConfirmDialog';
import { getActiveLocale } from '../../../lib/locale';
import type { FaultCategory, FaultPriority, FaultStatus } from '../components/FaultCard';
import { FaultTimeline, type TimelineEntry } from '../components/FaultTimeline';
import { type TriageData, TriageFaultDialog } from '../components/TriageFaultDialog';

export interface FaultDetail {
  id: string;
  organizationId: string;
  buildingId: string;
  unitId?: string;
  reporterId: string;
  title: string;
  description: string;
  locationDescription?: string;
  category: FaultCategory;
  priority: FaultPriority;
  status: FaultStatus;
  aiCategory?: string;
  aiPriority?: string;
  aiConfidence?: number;
  assignedTo?: string;
  assignedAt?: string;
  triagedBy?: string;
  triagedAt?: string;
  resolvedAt?: string;
  resolvedBy?: string;
  resolutionNotes?: string;
  confirmedAt?: string;
  confirmedBy?: string;
  rating?: number;
  feedback?: string;
  scheduledDate?: string;
  estimatedCompletion?: string;
  createdAt: string;
  updatedAt: string;
  // Joined fields
  reporterName: string;
  reporterEmail: string;
  buildingName: string;
  buildingAddress: string;
  unitDesignation?: string;
  assignedToName?: string;
  attachmentCount: number;
  commentCount: number;
}

export interface FaultAttachment {
  id: string;
  faultId: string;
  filename: string;
  originalFilename: string;
  contentType: string;
  sizeBytes: number;
  storageUrl: string;
  thumbnailUrl?: string;
  description?: string;
  createdAt: string;
}

/** A comment or staff work note shown in the manager comments list. */
export interface FaultCommentEntry {
  id: string;
  authorName?: string;
  content: string;
  isInternal: boolean;
  kind: 'comment' | 'work_note';
  createdAt: string;
}

interface FaultDetailPageProps {
  fault: FaultDetail;
  timeline: TimelineEntry[];
  attachments: FaultAttachment[];
  technicians?: Array<{ id: string; name: string }>;
  isManager?: boolean;
  isLoading?: boolean;
  onBack: () => void;
  onEdit: () => void;
  onTriage: (data: TriageData) => void;
  onResolve: (notes: string) => void;
  onConfirm: (rating?: number, feedback?: string) => void;
  onReopen: (reason: string) => void;
  onAddComment: (note: string, isInternal: boolean) => void;
  /** Omit to hide the upload control. */
  onAddAttachment?: (file: File) => void;
  /** True while an attachment upload is in flight. */
  isUploadingAttachment?: boolean;
  onDeleteAttachment: (id: string) => void;
  /**
   * Withdraw an untriaged report. Pass only when the viewer is the reporter;
   * the button shows while the fault is still `new`.
   */
  onWithdraw?: () => void;
  /** Manager: (re)assign to a staff member from `technicians`. Omit to hide. */
  onAssign?: (userId: string) => void;
  isAssigning?: boolean;
  /** Manager: add a work note. Omit to hide the form. */
  onAddWorkNote?: (note: string) => void;
  isAddingWorkNote?: boolean;
  /** Manager: comments + work notes. Omit (undefined) to hide the list. */
  comments?: FaultCommentEntry[];
  isCommentsLoading?: boolean;
  isCommentsError?: boolean;
}

const ASSIGNABLE_STATUSES: FaultStatus[] = [
  'new',
  'triaged',
  'in_progress',
  'waiting_parts',
  'scheduled',
  'reopened',
];

const statusColors: Record<FaultStatus, string> = {
  new: 'bg-red-100 text-red-800',
  triaged: 'bg-blue-100 text-blue-800',
  in_progress: 'bg-yellow-100 text-yellow-800',
  waiting_parts: 'bg-orange-100 text-orange-800',
  scheduled: 'bg-purple-100 text-purple-800',
  resolved: 'bg-green-100 text-green-800',
  closed: 'bg-gray-100 text-gray-800',
  reopened: 'bg-red-100 text-red-800',
};

const priorityColors: Record<FaultPriority, string> = {
  low: 'text-gray-500',
  medium: 'text-blue-500',
  high: 'text-orange-500',
  urgent: 'text-red-600 font-bold',
};

export function FaultDetailPage({
  fault,
  timeline,
  attachments,
  technicians,
  isManager = false,
  isLoading,
  onBack,
  onEdit,
  onTriage,
  onResolve,
  onConfirm,
  onReopen,
  onAddComment,
  onAddAttachment,
  isUploadingAttachment = false,
  onDeleteAttachment,
  onWithdraw,
  onAssign,
  isAssigning = false,
  onAddWorkNote,
  isAddingWorkNote = false,
  comments,
  isCommentsLoading = false,
  isCommentsError = false,
}: FaultDetailPageProps) {
  const { t } = useTranslation();
  const { confirm, confirmDialog } = useConfirmDialog();
  const [showTriageDialog, setShowTriageDialog] = useState(false);
  const [showResolveDialog, setShowResolveDialog] = useState(false);
  const [showConfirmDialog, setShowConfirmDialog] = useState(false);
  const [showReopenDialog, setShowReopenDialog] = useState(false);
  const [comment, setComment] = useState('');
  const [isInternalComment, setIsInternalComment] = useState(false);
  const [resolutionNotes, setResolutionNotes] = useState('');
  const [confirmRating, setConfirmRating] = useState<number | undefined>();
  const [confirmFeedback, setConfirmFeedback] = useState('');
  const [reopenReason, setReopenReason] = useState('');
  const [assignee, setAssignee] = useState(fault.assignedTo ?? '');
  const [workNote, setWorkNote] = useState('');

  const statusLabels: Record<FaultStatus, string> = {
    new: t('faults.statusNew'),
    triaged: t('faults.statusTriaged'),
    in_progress: t('faults.statusInProgress'),
    waiting_parts: t('faults.statusWaitingParts'),
    scheduled: t('faults.statusScheduled'),
    resolved: t('faults.statusResolved'),
    closed: t('faults.statusClosed'),
    reopened: t('faults.statusReopened'),
  };

  const priorityLabels: Record<FaultPriority, string> = {
    low: t('faults.priorityLow'),
    medium: t('faults.priorityMedium'),
    high: t('faults.priorityHigh'),
    urgent: t('faults.priorityUrgent'),
  };

  const categoryLabels: Record<FaultCategory, string> = {
    plumbing: t('faults.categoryPlumbing'),
    electrical: t('faults.categoryElectrical'),
    heating: t('faults.categoryHeating'),
    structural: t('faults.categoryStructural'),
    exterior: t('faults.categoryExterior'),
    elevator: t('faults.categoryElevator'),
    common_area: t('faults.categoryCommonArea'),
    security: t('faults.categorySecurity'),
    cleaning: t('faults.categoryCleaning'),
    other: t('faults.categoryOther'),
  };

  const canEdit = fault.status === 'new';
  const canTriage = fault.status === 'new' && isManager;
  const canResolve =
    isManager &&
    ['triaged', 'in_progress', 'waiting_parts', 'scheduled', 'reopened'].includes(fault.status);
  const canConfirm = fault.status === 'resolved';
  const canReopen = fault.status === 'closed';
  const canWithdraw = fault.status === 'new' && !!onWithdraw;
  const canAssign = isManager && !!onAssign && ASSIGNABLE_STATUSES.includes(fault.status);
  const canAddWorkNote = isManager && !!onAddWorkNote;
  const showComments = isManager && comments !== undefined;

  const handleAssign = (e: React.FormEvent) => {
    e.preventDefault();
    if (assignee && assignee !== fault.assignedTo) {
      onAssign?.(assignee);
    }
  };

  const handleAddWorkNote = (e: React.FormEvent) => {
    e.preventDefault();
    if (workNote.trim()) {
      onAddWorkNote?.(workNote.trim());
      setWorkNote('');
    }
  };

  const handleAddComment = (e: React.FormEvent) => {
    e.preventDefault();
    if (comment.trim()) {
      onAddComment(comment, isInternalComment);
      setComment('');
      setIsInternalComment(false);
    }
  };

  const handleResolve = () => {
    onResolve(resolutionNotes);
    setShowResolveDialog(false);
    setResolutionNotes('');
  };

  const handleConfirm = () => {
    onConfirm(confirmRating, confirmFeedback || undefined);
    setShowConfirmDialog(false);
    setConfirmRating(undefined);
    setConfirmFeedback('');
  };

  const handleReopen = () => {
    onReopen(reopenReason);
    setShowReopenDialog(false);
    setReopenReason('');
  };

  const handleFileUpload = (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (file) {
      onAddAttachment?.(file);
    }
  };

  if (isLoading) {
    return (
      <div className="flex justify-center py-12">
        <div className="animate-spin rounded-full h-10 w-10 border-b-2 border-blue-600" />
      </div>
    );
  }

  return (
    <div className="max-w-4xl mx-auto px-4 py-8">
      {confirmDialog}
      {/* Header */}
      <div className="mb-6">
        <button
          type="button"
          onClick={onBack}
          className="text-sm text-blue-600 hover:text-blue-800 flex items-center gap-1 mb-4"
        >
          {t('common.backToFaults')}
        </button>
        <div className="flex items-start justify-between">
          <div>
            <h1 className="text-2xl font-bold text-gray-900">{fault.title}</h1>
            <div className="mt-2 flex items-center gap-3">
              <span
                className={`px-2 py-1 text-sm font-medium rounded ${statusColors[fault.status]}`}
              >
                {statusLabels[fault.status]}
              </span>
              <span className={`text-sm font-medium ${priorityColors[fault.priority]}`}>
                {priorityLabels[fault.priority]} {t('faults.priority')}
              </span>
              <span className="text-sm text-gray-500">{categoryLabels[fault.category]}</span>
            </div>
          </div>
          <div className="flex gap-2">
            {canEdit && (
              <button
                type="button"
                onClick={onEdit}
                className="px-3 py-1.5 text-sm border border-gray-300 rounded-lg hover:bg-gray-50"
              >
                {t('common.edit')}
              </button>
            )}
            {canTriage && (
              <button
                type="button"
                onClick={() => setShowTriageDialog(true)}
                className="px-3 py-1.5 text-sm bg-blue-600 text-white rounded-lg hover:bg-blue-700"
              >
                {t('faults.triage')}
              </button>
            )}
            {canResolve && (
              <button
                type="button"
                onClick={() => setShowResolveDialog(true)}
                className="px-3 py-1.5 text-sm bg-green-600 text-white rounded-lg hover:bg-green-700"
              >
                {t('faults.resolve')}
              </button>
            )}
            {canConfirm && (
              <button
                type="button"
                onClick={() => setShowConfirmDialog(true)}
                className="px-3 py-1.5 text-sm bg-green-600 text-white rounded-lg hover:bg-green-700"
              >
                {t('common.confirm')}
              </button>
            )}
            {canWithdraw && (
              <button
                type="button"
                onClick={async () => {
                  const ok = await confirm({
                    message: t('faults.withdrawConfirm'),
                    confirmLabel: t('faults.withdraw'),
                    variant: 'danger',
                  });
                  if (ok) onWithdraw?.();
                }}
                className="px-3 py-1.5 text-sm border border-red-300 text-red-700 rounded-lg hover:bg-red-50"
              >
                {t('faults.withdraw')}
              </button>
            )}
            {canReopen && (
              <button
                type="button"
                onClick={() => setShowReopenDialog(true)}
                className="px-3 py-1.5 text-sm bg-orange-600 text-white rounded-lg hover:bg-orange-700"
              >
                {t('faults.reopen')}
              </button>
            )}
          </div>
        </div>
      </div>

      <div className="grid grid-cols-1 lg:grid-cols-3 gap-6">
        {/* Main Content */}
        <div className="lg:col-span-2 space-y-6">
          {/* Description */}
          <div className="bg-white rounded-lg shadow p-6">
            <h2 className="text-lg font-semibold text-gray-900 mb-3">{t('faults.description')}</h2>
            <p className="text-gray-700 whitespace-pre-wrap">{fault.description}</p>
            {fault.locationDescription && (
              <p className="mt-3 text-sm text-gray-500">
                <strong>{t('faults.location')}:</strong> {fault.locationDescription}
              </p>
            )}
          </div>

          {/* Attachments */}
          <div className="bg-white rounded-lg shadow p-6">
            <div className="flex items-center justify-between mb-4">
              <h2 className="text-lg font-semibold text-gray-900">
                {t('faults.attachments')} ({attachments.length})
              </h2>
              {onAddAttachment && (
                <label className="px-3 py-1.5 text-sm border border-gray-300 rounded-lg hover:bg-gray-50 cursor-pointer">
                  {isUploadingAttachment ? t('faults.uploadingPhoto') : t('faults.addPhoto')}
                  <input
                    type="file"
                    accept="image/*"
                    className="hidden"
                    disabled={isUploadingAttachment}
                    onChange={handleFileUpload}
                  />
                </label>
              )}
            </div>
            {attachments.length === 0 ? (
              <p className="text-gray-500">{t('faults.noAttachments')}</p>
            ) : (
              <div className="grid grid-cols-2 md:grid-cols-3 gap-4">
                {attachments.map((att) => (
                  <div key={att.id} className="relative group">
                    {att.contentType.startsWith('image/') ? (
                      <img
                        src={att.thumbnailUrl || att.storageUrl}
                        alt={att.originalFilename}
                        className="w-full h-32 object-cover rounded-lg"
                      />
                    ) : (
                      <div className="w-full h-32 bg-gray-100 rounded-lg flex items-center justify-center">
                        {att.originalFilename}
                      </div>
                    )}
                    <button
                      type="button"
                      onClick={() => onDeleteAttachment(att.id)}
                      className="absolute top-1 right-1 p-1 bg-red-500 text-white rounded-full opacity-0 group-hover:opacity-100 transition-opacity"
                      title={t('common.delete')}
                    >
                      X
                    </button>
                  </div>
                ))}
              </div>
            )}
          </div>

          {/* Timeline */}
          <div className="bg-white rounded-lg shadow p-6">
            <FaultTimeline entries={timeline} />
          </div>

          {/* Comments & work notes (manager) */}
          {showComments && (
            <section
              aria-labelledby="fault-comments-heading"
              className="bg-white rounded-lg shadow p-6"
            >
              <h3 id="fault-comments-heading" className="text-lg font-semibold text-gray-900 mb-4">
                {t('faults.manage.commentsTitle')}
              </h3>
              {isCommentsLoading ? (
                <p className="text-sm text-gray-500">{t('common.loading')}</p>
              ) : isCommentsError ? (
                <p className="text-sm text-red-600" role="alert">
                  {t('faults.manage.commentsFailed')}
                </p>
              ) : comments.length === 0 ? (
                <p className="text-sm text-gray-500">{t('faults.manage.noComments')}</p>
              ) : (
                <ul className="space-y-3">
                  {comments.map((c) => (
                    <li key={c.id} className="border-l-2 border-gray-200 pl-3">
                      <div className="flex flex-wrap items-center gap-2 text-xs text-gray-500">
                        <span className="font-medium text-gray-800">
                          {c.authorName || t('faults.manage.unknownAuthor')}
                        </span>
                        <span>{new Date(c.createdAt).toLocaleString(getActiveLocale())}</span>
                        {c.kind === 'work_note' && (
                          <span className="px-1.5 py-0.5 rounded bg-blue-100 text-blue-800">
                            {t('faults.manage.workNote')}
                          </span>
                        )}
                        {c.isInternal && (
                          <span className="px-1.5 py-0.5 rounded bg-yellow-100 text-yellow-800">
                            {t('faults.manage.internal')}
                          </span>
                        )}
                      </div>
                      <p className="mt-1 text-sm text-gray-700 whitespace-pre-wrap">{c.content}</p>
                    </li>
                  ))}
                </ul>
              )}
            </section>
          )}

          {/* Add work note (manager) */}
          {canAddWorkNote && (
            <div className="bg-white rounded-lg shadow p-6">
              <h3 className="text-lg font-semibold text-gray-900 mb-4">
                {t('faults.manage.workNoteTitle')}
              </h3>
              <form onSubmit={handleAddWorkNote} aria-label={t('faults.manage.workNoteTitle')}>
                <textarea
                  value={workNote}
                  onChange={(e) => setWorkNote(e.target.value)}
                  rows={3}
                  aria-label={t('faults.manage.workNoteTitle')}
                  placeholder={t('faults.manage.workNotePlaceholder')}
                  className="w-full rounded-md border border-gray-300 px-3 py-2 focus:outline-none focus:ring-2 focus:ring-blue-500"
                />
                <button
                  type="submit"
                  disabled={!workNote.trim() || isAddingWorkNote}
                  className="mt-3 px-4 py-2 bg-blue-600 text-white rounded-lg hover:bg-blue-700 disabled:opacity-50"
                >
                  {t('faults.manage.addWorkNote')}
                </button>
              </form>
            </div>
          )}

          {/* Add Comment */}
          <div className="bg-white rounded-lg shadow p-6">
            <h3 className="text-lg font-semibold text-gray-900 mb-4">{t('faults.addComment')}</h3>
            <form onSubmit={handleAddComment}>
              <textarea
                value={comment}
                onChange={(e) => setComment(e.target.value)}
                rows={3}
                placeholder={t('faults.commentPlaceholder')}
                className="w-full rounded-md border border-gray-300 px-3 py-2 focus:outline-none focus:ring-2 focus:ring-blue-500"
              />
              {isManager && (
                <label className="flex items-center gap-2 mt-2">
                  <input
                    type="checkbox"
                    checked={isInternalComment}
                    onChange={(e) => setIsInternalComment(e.target.checked)}
                  />
                  <span className="text-sm text-gray-600">{t('faults.internalNote')}</span>
                </label>
              )}
              <button
                type="submit"
                disabled={!comment.trim()}
                className="mt-3 px-4 py-2 bg-blue-600 text-white rounded-lg hover:bg-blue-700 disabled:opacity-50"
              >
                {t('faults.addComment')}
              </button>
            </form>
          </div>
        </div>

        {/* Sidebar */}
        <div className="space-y-6">
          {/* Details */}
          <div className="bg-white rounded-lg shadow p-6">
            <h3 className="text-lg font-semibold text-gray-900 mb-4">{t('faults.details')}</h3>
            <dl className="space-y-3 text-sm">
              <div>
                <dt className="text-gray-500">{t('buildings.title')}</dt>
                <dd className="font-medium">{fault.buildingName}</dd>
                <dd className="text-gray-500">{fault.buildingAddress}</dd>
              </div>
              {fault.unitDesignation && (
                <div>
                  <dt className="text-gray-500">{t('faults.unit')}</dt>
                  <dd className="font-medium">{fault.unitDesignation}</dd>
                </div>
              )}
              <div>
                <dt className="text-gray-500">{t('faults.reportedBy')}</dt>
                <dd className="font-medium">{fault.reporterName}</dd>
                <dd className="text-gray-500">{fault.reporterEmail}</dd>
              </div>
              <div>
                <dt className="text-gray-500">{t('faults.reportedOn')}</dt>
                <dd className="font-medium">
                  {new Date(fault.createdAt).toLocaleString(getActiveLocale())}
                </dd>
              </div>
              {fault.assignedToName && (
                <div>
                  <dt className="text-gray-500">{t('faults.assignedTo')}</dt>
                  <dd className="font-medium">{fault.assignedToName}</dd>
                </div>
              )}
              {fault.scheduledDate && (
                <div>
                  <dt className="text-gray-500">{t('faults.scheduled')}</dt>
                  <dd className="font-medium">
                    {new Date(fault.scheduledDate).toLocaleDateString(getActiveLocale())}
                  </dd>
                </div>
              )}
              {fault.resolvedAt && (
                <div>
                  <dt className="text-gray-500">{t('faults.resolvedOn')}</dt>
                  <dd className="font-medium">
                    {new Date(fault.resolvedAt).toLocaleString(getActiveLocale())}
                  </dd>
                </div>
              )}
              {fault.rating && (
                <div>
                  <dt className="text-gray-500">{t('faults.rating')}</dt>
                  <dd className="font-medium">{'*'.repeat(fault.rating)}</dd>
                </div>
              )}
            </dl>
          </div>

          {/* Assignment (manager) */}
          {canAssign && (
            <div className="bg-white rounded-lg shadow p-6">
              <h3 className="text-lg font-semibold text-gray-900 mb-4">
                {t('faults.manage.assignTitle')}
              </h3>
              {technicians && technicians.length > 0 ? (
                <form onSubmit={handleAssign} className="space-y-3">
                  <label htmlFor="fault-assignee" className="block text-sm text-gray-500">
                    {t('faults.manage.assignee')}
                  </label>
                  <select
                    id="fault-assignee"
                    value={assignee}
                    onChange={(e) => setAssignee(e.target.value)}
                    className="w-full rounded-md border border-gray-300 px-3 py-2 text-sm"
                  >
                    <option value="">{t('faults.manage.selectAssignee')}</option>
                    {technicians.map((tech) => (
                      <option key={tech.id} value={tech.id}>
                        {tech.name}
                      </option>
                    ))}
                  </select>
                  <button
                    type="submit"
                    disabled={!assignee || assignee === fault.assignedTo || isAssigning}
                    className="w-full px-4 py-2 text-sm bg-blue-600 text-white rounded-lg hover:bg-blue-700 disabled:opacity-50"
                  >
                    {isAssigning ? t('faults.manage.assigning') : t('faults.manage.assign')}
                  </button>
                </form>
              ) : (
                <p className="text-sm text-gray-500">{t('faults.manage.noStaff')}</p>
              )}
            </div>
          )}

          {/* AI Suggestion (if available) */}
          {fault.aiCategory && fault.aiConfidence && (
            <div className="bg-blue-50 rounded-lg p-6 border border-blue-100">
              <h3 className="text-lg font-semibold text-blue-900 mb-2">{t('faults.aiAnalysis')}</h3>
              <p className="text-sm text-blue-800">
                {t('faults.suggestedCategory')}: <strong>{fault.aiCategory}</strong>
              </p>
              {fault.aiPriority && (
                <p className="text-sm text-blue-800">
                  {t('faults.suggestedPriority')}: <strong>{fault.aiPriority}</strong>
                </p>
              )}
              <p className="text-sm text-blue-600 mt-1">
                {Math.round(fault.aiConfidence * 100)}% {t('faults.confidence')}
              </p>
            </div>
          )}
        </div>
      </div>

      {/* Triage Dialog */}
      <TriageFaultDialog
        isOpen={showTriageDialog}
        faultTitle={fault.title}
        currentCategory={fault.category}
        aiSuggestion={
          fault.aiCategory && fault.aiConfidence
            ? {
                category: fault.aiCategory,
                priority: fault.aiPriority,
                confidence: fault.aiConfidence,
              }
            : undefined
        }
        technicians={technicians}
        onSubmit={(data) => {
          onTriage(data);
          setShowTriageDialog(false);
        }}
        onClose={() => setShowTriageDialog(false)}
      />

      {/* Resolve Dialog */}
      {showResolveDialog && (
        <div className="fixed inset-0 z-50 overflow-y-auto">
          <button
            type="button"
            className="fixed inset-0 bg-black bg-opacity-50 cursor-default"
            onClick={() => setShowResolveDialog(false)}
            onKeyDown={(e) => e.key === 'Escape' && setShowResolveDialog(false)}
            aria-label={t('common.close')}
          />
          <div className="flex min-h-full items-center justify-center p-4">
            <div className="relative w-full max-w-md bg-white rounded-lg shadow-xl p-6">
              <h2 className="text-lg font-semibold mb-4">{t('faults.resolveFault')}</h2>
              <textarea
                value={resolutionNotes}
                onChange={(e) => setResolutionNotes(e.target.value)}
                rows={4}
                placeholder={t('faults.resolutionPlaceholder')}
                className="w-full rounded-md border border-gray-300 px-3 py-2"
              />
              <div className="flex justify-end gap-3 mt-4">
                <button
                  type="button"
                  onClick={() => setShowResolveDialog(false)}
                  className="px-4 py-2 border rounded-lg"
                >
                  {t('common.cancel')}
                </button>
                <button
                  type="button"
                  onClick={handleResolve}
                  className="px-4 py-2 bg-green-600 text-white rounded-lg"
                >
                  {t('faults.resolve')}
                </button>
              </div>
            </div>
          </div>
        </div>
      )}

      {/* Confirm Dialog */}
      {showConfirmDialog && (
        <div className="fixed inset-0 z-50 overflow-y-auto">
          <button
            type="button"
            className="fixed inset-0 bg-black bg-opacity-50 cursor-default"
            onClick={() => setShowConfirmDialog(false)}
            onKeyDown={(e) => e.key === 'Escape' && setShowConfirmDialog(false)}
            aria-label={t('common.close')}
          />
          <div className="flex min-h-full items-center justify-center p-4">
            <div className="relative w-full max-w-md bg-white rounded-lg shadow-xl p-6">
              <h2 className="text-lg font-semibold mb-4">{t('faults.confirmResolution')}</h2>
              <fieldset className="mb-4">
                <legend className="block text-sm font-medium text-gray-700 mb-2">
                  {t('faults.rateResolution')}
                </legend>
                <div className="flex gap-2">
                  {[1, 2, 3, 4, 5].map((star) => (
                    <button
                      key={star}
                      type="button"
                      onClick={() => setConfirmRating(star)}
                      className={`text-2xl ${confirmRating && confirmRating >= star ? 'text-yellow-400' : 'text-gray-300'}`}
                    >
                      *
                    </button>
                  ))}
                </div>
              </fieldset>
              <textarea
                value={confirmFeedback}
                onChange={(e) => setConfirmFeedback(e.target.value)}
                rows={3}
                placeholder={t('faults.feedbackPlaceholder')}
                className="w-full rounded-md border border-gray-300 px-3 py-2"
              />
              <div className="flex justify-end gap-3 mt-4">
                <button
                  type="button"
                  onClick={() => setShowConfirmDialog(false)}
                  className="px-4 py-2 border rounded-lg"
                >
                  {t('common.cancel')}
                </button>
                <button
                  type="button"
                  onClick={handleConfirm}
                  className="px-4 py-2 bg-green-600 text-white rounded-lg"
                >
                  {t('common.confirm')}
                </button>
              </div>
            </div>
          </div>
        </div>
      )}

      {/* Reopen Dialog */}
      {showReopenDialog && (
        <div className="fixed inset-0 z-50 overflow-y-auto">
          <button
            type="button"
            className="fixed inset-0 bg-black bg-opacity-50 cursor-default"
            onClick={() => setShowReopenDialog(false)}
            onKeyDown={(e) => e.key === 'Escape' && setShowReopenDialog(false)}
            aria-label={t('common.close')}
          />
          <div className="flex min-h-full items-center justify-center p-4">
            <div className="relative w-full max-w-md bg-white rounded-lg shadow-xl p-6">
              <h2 className="text-lg font-semibold mb-4">{t('faults.reopenFault')}</h2>
              <textarea
                value={reopenReason}
                onChange={(e) => setReopenReason(e.target.value)}
                rows={3}
                placeholder={t('faults.reopenPlaceholder')}
                className="w-full rounded-md border border-gray-300 px-3 py-2"
              />
              <div className="flex justify-end gap-3 mt-4">
                <button
                  type="button"
                  onClick={() => setShowReopenDialog(false)}
                  className="px-4 py-2 border rounded-lg"
                >
                  {t('common.cancel')}
                </button>
                <button
                  type="button"
                  onClick={handleReopen}
                  disabled={!reopenReason.trim()}
                  className="px-4 py-2 bg-orange-600 text-white rounded-lg disabled:opacity-50"
                >
                  {t('faults.reopen')}
                </button>
              </div>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
