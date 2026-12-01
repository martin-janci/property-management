/// <reference types="vitest/globals" />
/**
 * Regression (stored XSS): a resident-supplied `photo_url` was passed straight
 * to `window.open`, so a `javascript:` URL ran in the manager's session on
 * click. The card now renders the photo (as an `<a target="_blank"
 * rel="noopener noreferrer">`) only for http(s)/same-origin URLs.
 */
import { render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import type { MeterReading } from '../types';
import { ReadingValidationCard } from './ReadingValidationCard';

function reading(photoUrl?: string): MeterReading {
  return {
    id: 'r1',
    meterId: 'm1',
    organizationId: 'org-1',
    value: 100,
    readingDate: '2026-12-01',
    photoUrl,
    status: 'pending',
    submittedById: 'u1',
    submittedAt: '2026-12-01T10:00:00Z',
    createdAt: '2026-12-01T10:00:00Z',
    updatedAt: '2026-12-01T10:00:00Z',
  };
}

describe('ReadingValidationCard photo', () => {
  it('does not render a javascript: photo URL', () => {
    const { container } = render(
      <ReadingValidationCard reading={reading('javascript:alert(1)')} onValidate={vi.fn()} />
    );
    expect(container.querySelector('img')).toBeNull();
    expect(container.querySelector('a[href^="javascript"]')).toBeNull();
  });

  it('links a safe https photo in a new tab with noopener', () => {
    render(
      <ReadingValidationCard
        reading={reading('https://cdn.example.test/p.jpg')}
        onValidate={vi.fn()}
      />
    );
    const link = screen.getByRole('link');
    expect(link.getAttribute('href')).toBe('https://cdn.example.test/p.jpg');
    expect(link.getAttribute('target')).toBe('_blank');
    expect(link.getAttribute('rel')).toBe('noopener noreferrer');
  });
});
