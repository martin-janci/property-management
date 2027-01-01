/// <reference types="vitest/globals" />
/**
 * Emergency contact-type label decoupling regression.
 *
 * Emergency-contact display labels used to live in the shared transport layer
 * as `CONTACT_TYPE_LABELS` (hard-coded English strings) in
 * `@ppt/api-client/src/emergency/types.ts`. That coupled presentation copy to
 * the API client and put it out of reach of react-i18next, so non-English
 * users could only see the English label (or the English `defaultValue`
 * fallback that every consumer had to thread through manually).
 *
 * The fix moves the labels out of the api-client: the package now carries only
 * the `CONTACT_TYPES` code values, and the human-readable copy lives in the
 * ppt-web i18n catalog (`emergency.contactTypes.*`), reached via the UI helper
 * in `./contactTypes`.
 *
 * These tests pin that decoupling:
 *  - the api-client must NOT re-export `CONTACT_TYPE_LABELS` (it must still
 *    export the `CONTACT_TYPES` codes) — this assertion fails on the pre-fix
 *    tree where the labels map was exported;
 *  - a contact card must render the locale-specific label from the catalog
 *    (German `Feuerwehr`), proving the copy now resolves through `t()`.
 */

import type { EmergencyContact } from '@ppt/api-client';
import * as apiClient from '@ppt/api-client';
import { render, screen } from '@testing-library/react';
import i18next from 'i18next';
import { I18nextProvider } from 'react-i18next';
import { describe, expect, it } from 'vitest';
import de from '../../../messages/de.json';
import en from '../../../messages/en.json';
import { EmergencyContactCard } from './components/EmergencyContactCard';
import { CONTACT_TYPE_ORDER, contactTypeLabelKey, isKnownContactType } from './contactTypes';

function makeI18n(lng: 'en' | 'de') {
  const instance = i18next.createInstance();
  instance.init({
    resources: { en: { translation: en }, de: { translation: de } },
    lng,
    fallbackLng: 'en',
    interpolation: { escapeValue: false },
  });
  return instance;
}

function makeContact(contactType: string): EmergencyContact {
  return {
    id: 'c-1',
    organization_id: 'org-1',
    name: 'Central Station',
    role: 'Dispatcher',
    contact_type: contactType,
    priority_order: 0,
    is_active: true,
    created_at: '2027-01-01T00:00:00Z',
    updated_at: '2027-01-01T00:00:00Z',
  };
}

describe('emergency contact-type labels are decoupled from the api-client', () => {
  it('the api-client carries only the codes, not the display labels', () => {
    // Regression guard: the shared transport package must not carry UI copy.
    expect((apiClient as Record<string, unknown>).CONTACT_TYPE_LABELS).toBeUndefined();
    // …but it must still export the enum/code values the UI builds on.
    expect(apiClient.CONTACT_TYPES.FIRE_DEPARTMENT).toBe('fire_department');
  });

  it('the UI helper enumerates every code and recognises them', () => {
    expect(CONTACT_TYPE_ORDER).toHaveLength(Object.keys(apiClient.CONTACT_TYPES).length);
    expect(isKnownContactType('fire_department')).toBe(true);
    expect(isKnownContactType('not_a_type')).toBe(false);
    expect(contactTypeLabelKey('police')).toBe('emergency.contactTypes.police');
  });

  it('renders the locale-specific label from the i18n catalog (de)', () => {
    render(
      <I18nextProvider i18n={makeI18n('de')}>
        <EmergencyContactCard contact={makeContact('fire_department')} showActions={false} />
      </I18nextProvider>
    );
    // German catalog value, proving the label resolves through react-i18next
    // rather than a hard-coded English string from the transport layer.
    expect(screen.getByText('Feuerwehr')).toBeInTheDocument();
    expect(screen.queryByText('Fire Department')).not.toBeInTheDocument();
  });

  it('falls back to the contact role for an unknown contact type', () => {
    render(
      <I18nextProvider i18n={makeI18n('en')}>
        <EmergencyContactCard contact={makeContact('unmapped_type')} showActions={false} />
      </I18nextProvider>
    );
    // The type label falls back to the role, which also appears as the role
    // field value — so the text renders twice (type span + role value).
    expect(screen.getAllByText('Dispatcher').length).toBeGreaterThanOrEqual(2);
    // The bare i18n key must never leak to the UI.
    expect(screen.queryByText(/emergency\.contactTypes/)).not.toBeInTheDocument();
  });
});
