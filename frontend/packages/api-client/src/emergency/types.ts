/**
 * Emergency management types for Epic 62.
 */

export interface EmergencyContact {
  id: string;
  organization_id: string;
  building_id?: string;
  name: string;
  role: string;
  phone?: string;
  phone_secondary?: string;
  email?: string;
  address?: string;
  notes?: string;
  priority_order: number;
  contact_type: string;
  is_active: boolean;
  available_hours?: string;
  created_at: string;
  updated_at: string;
}

export interface CreateEmergencyContact {
  building_id?: string;
  name: string;
  role: string;
  phone?: string;
  phone_secondary?: string;
  email?: string;
  address?: string;
  notes?: string;
  priority_order?: number;
  contact_type: string;
  available_hours?: string;
}

export interface UpdateEmergencyContact {
  building_id?: string;
  name?: string;
  role?: string;
  phone?: string;
  phone_secondary?: string;
  email?: string;
  address?: string;
  notes?: string;
  priority_order?: number;
  contact_type?: string;
  is_active?: boolean;
  available_hours?: string;
}

export interface EmergencyContactQuery {
  organization_id: string;
  building_id?: string;
  contact_type?: string;
  is_active?: boolean;
  limit?: number;
  offset?: number;
}

// Contact type constants
export const CONTACT_TYPES = {
  FIRE_DEPARTMENT: 'fire_department',
  POLICE: 'police',
  AMBULANCE: 'ambulance',
  UTILITY_COMPANY: 'utility_company',
  BUILDING_MANAGER: 'building_manager',
  SECURITY: 'security',
  MAINTENANCE: 'maintenance',
  MEDICAL: 'medical',
  OTHER: 'other',
} as const;

export type ContactType = (typeof CONTACT_TYPES)[keyof typeof CONTACT_TYPES];

// NOTE: Human-readable contact-type labels are UI presentation copy and do NOT
// live here. The api-client carries only the `CONTACT_TYPES` code values; the
// display strings are keyed in each app's i18n catalog (ppt-web:
// `emergency.contactTypes.*`) so they are reachable by react-i18next. See
// `apps/ppt-web/src/features/emergency/contactTypes.ts`.
