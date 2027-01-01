/**
 * Enhanced Due Diligence (EDD) Record Card Component (Epic 67, Story 67.2).
 *
 * Displays EDD record details including status, documents, and compliance notes.
 */

import type React from 'react';
import { useTranslation } from 'react-i18next';
import { getActiveLocale } from '../../../lib/locale';

export type EddStatus =
  | 'required'
  | 'in_progress'
  | 'pending_documents'
  | 'under_review'
  | 'completed'
  | 'expired';

export type DocumentVerificationStatus = 'pending' | 'verified' | 'rejected' | 'expired';

export interface EddDocument {
  id: string;
  document_type: string;
  original_filename: string;
  verification_status: DocumentVerificationStatus;
  verified_at?: string;
  expiry_date?: string;
  uploaded_at: string;
}

export interface ComplianceNote {
  id: string;
  content: string;
  added_by_name: string;
  added_at: string;
}

export interface EddRecord {
  id: string;
  aml_assessment_id: string;
  party_id: string;
  status: EddStatus;
  source_of_wealth?: string;
  source_of_funds?: string;
  beneficial_ownership?: unknown;
  documents_requested: string[];
  documents_received: EddDocument[];
  compliance_notes: ComplianceNote[];
  initiated_at: string;
  initiated_by: string;
  completed_at?: string;
  next_review_date?: string;
}

export interface EddRecordCardProps {
  record: EddRecord;
  onUploadDocument?: (eddId: string) => void;
  onAddNote?: (eddId: string) => void;
  onComplete?: (eddId: string) => void;
  onVerifyDocument?: (eddId: string, docId: string) => void;
  showActions?: boolean;
  isManager?: boolean;
}

const formatDate = (dateStr: string): string => {
  return new Date(dateStr).toLocaleDateString(getActiveLocale(), {
    year: 'numeric',
    month: 'short',
    day: 'numeric',
    hour: '2-digit',
    minute: '2-digit',
  });
};

const formatDocumentType = (type: string): string => {
  return type
    .split('_')
    .map((word) => word.charAt(0).toUpperCase() + word.slice(1))
    .join(' ');
};

export const EddRecordCard: React.FC<EddRecordCardProps> = ({
  record,
  onUploadDocument,
  onAddNote,
  onComplete,
  onVerifyDocument,
  showActions = true,
  isManager = false,
}) => {
  const { t } = useTranslation();
  const pendingDocs = record.documents_requested.filter(
    (docType) => !record.documents_received.some((d) => d.document_type === docType)
  );

  const canComplete =
    record.status === 'in_progress' &&
    pendingDocs.length === 0 &&
    record.documents_received.every((d) => d.verification_status === 'verified');

  return (
    <div className="edd-record-card">
      <div className="edd-record-header">
        <div className="edd-record-title">
          <h3>{t('aml.edd.card.title')}</h3>
          <span className={`edd-status-badge ${record.status}`}>
            {t(`aml.edd.card.status.${record.status}`)}
          </span>
        </div>
        <div className="edd-record-meta">
          <span>{t('aml.edd.card.initiated', { date: formatDate(record.initiated_at) })}</span>
          {record.next_review_date && (
            <span>
              {t('aml.edd.card.nextReview', { date: formatDate(record.next_review_date) })}
            </span>
          )}
        </div>
      </div>

      {/* Source of Wealth/Funds */}
      <div className="edd-sources-section">
        <h4>{t('aml.edd.card.sourceInformation')}</h4>
        <div className="edd-sources-grid">
          <div className="edd-source-item">
            <label>{t('aml.edd.card.sourceOfWealth')}</label>
            <p>{record.source_of_wealth || t('aml.edd.card.notDocumented')}</p>
          </div>
          <div className="edd-source-item">
            <label>{t('aml.edd.card.sourceOfFunds')}</label>
            <p>{record.source_of_funds || t('aml.edd.card.notDocumented')}</p>
          </div>
        </div>
      </div>

      {/* Documents Section */}
      <div className="edd-documents-section">
        <h4>{t('aml.edd.card.requiredDocuments')}</h4>

        {/* Documents Received */}
        {record.documents_received.length > 0 && (
          <div className="edd-documents-received">
            <h5>{t('aml.edd.card.documentsReceived')}</h5>
            <ul className="edd-documents-list">
              {record.documents_received.map((doc) => (
                <li key={doc.id} className={`edd-document-item ${doc.verification_status}`}>
                  <div className="edd-document-info">
                    <span className="edd-document-type">
                      {formatDocumentType(doc.document_type)}
                    </span>
                    <span className="edd-document-filename">{doc.original_filename}</span>
                    <span className={`edd-document-status ${doc.verification_status}`}>
                      {t(`aml.edd.card.docStatus.${doc.verification_status}`)}
                    </span>
                    {doc.expiry_date && (
                      <span className="edd-document-expiry">
                        {t('aml.edd.card.expires', { date: formatDate(doc.expiry_date) })}
                      </span>
                    )}
                  </div>
                  {isManager && doc.verification_status === 'pending' && onVerifyDocument && (
                    <button
                      type="button"
                      className="edd-verify-button"
                      onClick={() => onVerifyDocument(record.id, doc.id)}
                    >
                      {t('aml.edd.card.verify')}
                    </button>
                  )}
                </li>
              ))}
            </ul>
          </div>
        )}

        {/* Pending Documents */}
        {pendingDocs.length > 0 && (
          <div className="edd-documents-pending">
            <h5>{t('aml.edd.card.pendingDocuments')}</h5>
            <ul className="edd-pending-list">
              {pendingDocs.map((docType, index) => (
                <li key={index} className="edd-pending-item">
                  <span className="edd-pending-icon">!</span>
                  <span>{formatDocumentType(docType)}</span>
                </li>
              ))}
            </ul>
          </div>
        )}
      </div>

      {/* Compliance Notes */}
      <div className="edd-notes-section">
        <h4>{t('aml.edd.card.complianceNotes')}</h4>
        {record.compliance_notes.length > 0 ? (
          <ul className="edd-notes-list">
            {record.compliance_notes.map((note) => (
              <li key={note.id} className="edd-note-item">
                <div className="edd-note-content">{note.content}</div>
                <div className="edd-note-meta">
                  <span className="edd-note-author">{note.added_by_name}</span>
                  <span className="edd-note-date">{formatDate(note.added_at)}</span>
                </div>
              </li>
            ))}
          </ul>
        ) : (
          <p className="edd-no-notes">{t('aml.edd.card.noNotes')}</p>
        )}
      </div>

      {/* Actions */}
      {showActions && (
        <div className="edd-record-actions">
          {onUploadDocument && record.status !== 'completed' && (
            <button
              type="button"
              className="edd-action-button secondary"
              onClick={() => onUploadDocument(record.id)}
            >
              {t('aml.edd.card.uploadDocument')}
            </button>
          )}
          {isManager && onAddNote && (
            <button
              type="button"
              className="edd-action-button secondary"
              onClick={() => onAddNote(record.id)}
            >
              {t('aml.edd.card.addNote')}
            </button>
          )}
          {isManager && canComplete && onComplete && (
            <button
              type="button"
              className="edd-action-button primary"
              onClick={() => onComplete(record.id)}
            >
              {t('aml.edd.card.completeEdd')}
            </button>
          )}
        </div>
      )}

      {/* Completed Info */}
      {record.completed_at && (
        <div className="edd-completed-info">
          <span>{t('aml.edd.card.completedOn', { date: formatDate(record.completed_at) })}</span>
        </div>
      )}
    </div>
  );
};

EddRecordCard.displayName = 'EddRecordCard';
