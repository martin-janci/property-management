/// <reference types="vitest/globals" />
/**
 * ReviewAssessmentDialog narrowing-guard regression test.
 *
 * History: the decision `<select>` previously fed its value into the
 * `ReviewAmlAssessmentRequest['decision']` union via an unchecked
 * `e.target.value as AmlReviewDecision` cast. The `<select>` only renders the
 * three valid options, but `HTMLSelectElement.value` is a plain `string`, so
 * the cast silently trusted whatever reached the handler — a DOM/markup change
 * could push an out-of-union value straight into the regulated AML
 * review-decision payload and the compliance audit trail.
 *
 * The handler now narrows with the runtime guard `isAmlReviewDecision` and
 * ignores values outside the union (mirroring the sibling
 * `TakeModerationActionDialog` / `DecideAppealDialog`). These tests lock the
 * guard's contract in (it rejects out-of-union strings) and the happy-path
 * submission.
 */
import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { isAmlReviewDecision, ReviewAssessmentDialog } from './ReviewAssessmentDialog';

describe('isAmlReviewDecision narrowing guard', () => {
  it('accepts every member of the decision union', () => {
    for (const valid of ['approve', 'reject', 'escalate']) {
      expect(isAmlReviewDecision(valid)).toBe(true);
    }
  });

  it('rejects values outside the union (the cast risk)', () => {
    // `Approve`/`aprove` are the canonical casing/free-text typos the old cast
    // would have let through into the review-decision payload; empty and other
    // unknown values must be rejected too.
    for (const invalid of ['Approve', 'aprove', 'deny', 'overturn', 'uphold', '']) {
      expect(isAmlReviewDecision(invalid)).toBe(false);
    }
  });
});

describe('ReviewAssessmentDialog submission', () => {
  it('submits the selected valid union value with the trimmed notes', () => {
    const onSubmit = vi.fn();
    render(<ReviewAssessmentDialog isOpen onSubmit={onSubmit} onClose={() => {}} />);

    fireEvent.change(screen.getByRole('combobox'), { target: { value: 'escalate' } });
    fireEvent.change(screen.getByRole('textbox'), { target: { value: '  needs senior review  ' } });
    fireEvent.click(screen.getByRole('button', { name: /submit decision/i }));

    expect(onSubmit).toHaveBeenCalledTimes(1);
    expect(onSubmit).toHaveBeenCalledWith('escalate', 'needs senior review');
  });

  it('does not submit when the notes are empty', () => {
    const onSubmit = vi.fn();
    render(<ReviewAssessmentDialog isOpen onSubmit={onSubmit} onClose={() => {}} />);

    fireEvent.click(screen.getByRole('button', { name: /submit decision/i }));

    expect(onSubmit).not.toHaveBeenCalled();
  });
});
