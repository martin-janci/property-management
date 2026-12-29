/// <reference types="vitest/globals" />
/**
 * DecideAppealDialog narrowing-guard regression test.
 *
 * History: the decision `<select>` previously fed its value into the
 * `DecideAppealRequest['decision']` union via an unchecked
 * `e.target.value as AppealDecision` cast. The `<select>` only renders the two
 * valid options, but `HTMLSelectElement.value` is a plain `string`, so the cast
 * silently trusted whatever reached the handler — a DOM/markup change could push
 * an out-of-union value straight into the regulated appeal-decision payload and
 * the compliance audit trail.
 *
 * The handler now narrows with the runtime guard `isAppealDecision` and ignores
 * values outside the union (mirroring the sibling `TakeModerationActionDialog`).
 * These tests lock the guard's contract in (it rejects out-of-union strings) and
 * the happy-path submission.
 */
import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { DecideAppealDialog, isAppealDecision } from './DecideAppealDialog';

describe('isAppealDecision narrowing guard', () => {
  it('accepts every member of the decision union', () => {
    for (const valid of ['uphold', 'overturn']) {
      expect(isAppealDecision(valid)).toBe(true);
    }
  });

  it('rejects values outside the union (the cast risk)', () => {
    // `Uphold`/`revert` are the canonical free-text/casing typos the old cast
    // would have let through into the appeal-decision payload; empty and other
    // unknown values must be rejected too.
    for (const invalid of ['Uphold', 'revert', 'reject', 'deny', 'approve', '']) {
      expect(isAppealDecision(invalid)).toBe(false);
    }
  });
});

describe('DecideAppealDialog submission', () => {
  it('submits the selected valid union value with the trimmed rationale', () => {
    const onSubmit = vi.fn();
    render(<DecideAppealDialog isOpen onSubmit={onSubmit} onClose={() => {}} />);

    fireEvent.change(screen.getByRole('combobox'), { target: { value: 'overturn' } });
    fireEvent.change(screen.getByRole('textbox'), { target: { value: '  appeal is valid  ' } });
    fireEvent.click(screen.getByRole('button', { name: /submit decision/i }));

    expect(onSubmit).toHaveBeenCalledTimes(1);
    expect(onSubmit).toHaveBeenCalledWith('overturn', 'appeal is valid');
  });

  it('does not submit when the rationale is empty', () => {
    const onSubmit = vi.fn();
    render(<DecideAppealDialog isOpen onSubmit={onSubmit} onClose={() => {}} />);

    fireEvent.click(screen.getByRole('button', { name: /submit decision/i }));

    expect(onSubmit).not.toHaveBeenCalled();
  });
});
