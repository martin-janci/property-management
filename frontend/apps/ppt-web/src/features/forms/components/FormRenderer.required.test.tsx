/// <reference types="vitest/globals" />
/**
 * Required-field enforcement for FormRenderer (code-review: required-field bypass).
 *
 * The original `validateForm` only treated `undefined`, `null`, and `''` as an
 * empty required value. That caught an *untouched* field, but let several field
 * types slip past once the user had interacted with and then cleared them, since
 * their "empty" representation is none of those three:
 *   - an unchecked required checkbox is `false`
 *   - a cleared required number is `NaN` (Number.parseFloat('') === NaN)
 *   - a whitespace-only text value is a non-empty string
 *
 * In every case `onSubmit` must NOT fire and the "required" error must show.
 */
import { fireEvent, render, screen } from '@testing-library/react';
import type { FormField } from '@ppt/api-client';
import { describe, expect, it, vi } from 'vitest';
import { FormRenderer } from './FormRenderer';

function field(overrides: Partial<FormField> & Pick<FormField, 'id' | 'fieldType'>): FormField {
  return {
    label: overrides.id,
    required: true,
    ...overrides,
  } as FormField;
}

describe('FormRenderer required-field enforcement', () => {
  it('blocks submit when a required checkbox is checked then unchecked (value=false)', () => {
    const onSubmit = vi.fn();
    render(
      <FormRenderer
        fields={[field({ id: 'consent', fieldType: 'checkbox', label: 'I consent' })]}
        onSubmit={onSubmit}
        onCancel={vi.fn()}
      />,
    );

    const box = screen.getByRole('checkbox');
    fireEvent.click(box); // check -> true
    fireEvent.click(box); // uncheck -> false (the bypass value)
    fireEvent.click(screen.getByRole('button', { name: /submit form/i }));

    expect(onSubmit).not.toHaveBeenCalled();
    expect(screen.getByText('This field is required')).toBeInTheDocument();
  });

  it('allows submit once a required checkbox is checked', () => {
    const onSubmit = vi.fn();
    render(
      <FormRenderer
        fields={[field({ id: 'consent', fieldType: 'checkbox', label: 'I consent' })]}
        onSubmit={onSubmit}
        onCancel={vi.fn()}
      />,
    );

    fireEvent.click(screen.getByRole('checkbox'));
    fireEvent.click(screen.getByRole('button', { name: /submit form/i }));

    expect(onSubmit).toHaveBeenCalledTimes(1);
  });

  it('blocks submit when a required number is entered then cleared (value=NaN)', () => {
    const onSubmit = vi.fn();
    render(
      <FormRenderer
        fields={[field({ id: 'count', fieldType: 'number', label: 'Count' })]}
        onSubmit={onSubmit}
        onCancel={vi.fn()}
      />,
    );

    const input = screen.getByRole('spinbutton');
    fireEvent.change(input, { target: { value: '5' } });
    fireEvent.change(input, { target: { value: '' } }); // Number.parseFloat('') -> NaN
    fireEvent.click(screen.getByRole('button', { name: /submit form/i }));

    expect(onSubmit).not.toHaveBeenCalled();
    expect(screen.getByText('This field is required')).toBeInTheDocument();
  });

  it('blocks submit when a required text field contains only whitespace', () => {
    const onSubmit = vi.fn();
    render(
      <FormRenderer
        fields={[field({ id: 'name', fieldType: 'text', label: 'Name' })]}
        onSubmit={onSubmit}
        onCancel={vi.fn()}
      />,
    );

    fireEvent.change(screen.getByRole('textbox'), { target: { value: '   ' } });
    fireEvent.click(screen.getByRole('button', { name: /submit form/i }));

    expect(onSubmit).not.toHaveBeenCalled();
    expect(screen.getByText('This field is required')).toBeInTheDocument();
  });

  it('still blocks submit for an untouched required text field', () => {
    const onSubmit = vi.fn();
    render(
      <FormRenderer
        fields={[field({ id: 'name', fieldType: 'text', label: 'Name' })]}
        onSubmit={onSubmit}
        onCancel={vi.fn()}
      />,
    );

    fireEvent.click(screen.getByRole('button', { name: /submit form/i }));

    expect(onSubmit).not.toHaveBeenCalled();
    expect(screen.getByText('This field is required')).toBeInTheDocument();
  });
});
