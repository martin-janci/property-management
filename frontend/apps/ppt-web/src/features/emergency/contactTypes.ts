/**
 * Presentation helpers for emergency-contact types.
 *
 * `@ppt/api-client` is the transport layer and carries only the
 * `CONTACT_TYPES` code values. Human-readable labels are UI copy and live here
 * so they resolve through react-i18next — `t('emergency.contactTypes.<code>')`,
 * keyed in `messages/{en,sk,cs,de,pl,hu}.json` — instead of being hard-coded
 * English strings inside the shared package.
 */
import { CONTACT_TYPES, type ContactType } from '@ppt/api-client';

/**
 * Display order for emergency-contact type selectors and groupings.
 * Iterate this instead of the old `CONTACT_TYPE_LABELS` map; resolve each
 * code's label with `t(contactTypeLabelKey(code))`.
 */
export const CONTACT_TYPE_ORDER: readonly ContactType[] = [
  CONTACT_TYPES.FIRE_DEPARTMENT,
  CONTACT_TYPES.POLICE,
  CONTACT_TYPES.AMBULANCE,
  CONTACT_TYPES.UTILITY_COMPANY,
  CONTACT_TYPES.BUILDING_MANAGER,
  CONTACT_TYPES.SECURITY,
  CONTACT_TYPES.MAINTENANCE,
  CONTACT_TYPES.MEDICAL,
  CONTACT_TYPES.OTHER,
];

const KNOWN_CONTACT_TYPES: ReadonlySet<string> = new Set(CONTACT_TYPE_ORDER);

/** Whether `code` is a recognised emergency-contact type. */
export const isKnownContactType = (code: string): code is ContactType =>
  KNOWN_CONTACT_TYPES.has(code);

/** i18n key for an emergency-contact type's display label. */
export const contactTypeLabelKey = (code: string): string => `emergency.contactTypes.${code}`;
