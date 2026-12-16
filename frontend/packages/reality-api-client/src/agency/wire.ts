/**
 * Agency wire mappers.
 *
 * reality-server serialises agencies and branding as flat snake_case structs
 * (`RealityAgency`, `AgencyBranding`), most of them wrapped in an envelope
 * (`{ agency }`, `{ branding }`), while the UI types in `./types` are
 * camelCase with a nested address. These mappers are the single place that
 * bridges the two, so hooks never cast a wire payload to a UI type.
 */

import type {
  Agency,
  AgencyBranding,
  CreateAgencyRequest,
  UpdateAgencyRequest,
  UpdateBrandingRequest,
} from './types';

type Wire = Record<string, unknown>;

function isRecord(value: unknown): value is Wire {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

/** First non-empty string among `keys`, else `undefined`. */
function str(wire: Wire, ...keys: string[]): string | undefined {
  for (const key of keys) {
    const value = wire[key];
    if (typeof value === 'string' && value !== '') return value;
  }
  return undefined;
}

/** Unwrap `{ [key]: payload }` when present; a bare payload passes through. */
function unwrap(raw: unknown, key: string): Wire {
  if (!isRecord(raw)) return {};
  const inner = raw[key];
  return isRecord(inner) ? inner : raw;
}

/**
 * Map an agency payload onto the UI `Agency`.
 *
 * Accepts both the enveloped form (`{ agency }` from `GET/PUT /agencies/{id}`,
 * `POST /agencies`, `GET /agencies/by-slug/{slug}`) and the bare entity
 * (`GET /agencies/me`).
 */
export function agencyFromWire(raw: unknown): Agency {
  const w = unwrap(raw, 'agency');
  const nested = isRecord(w.address) ? w.address : undefined;
  const city = str(w, 'city') ?? (nested ? str(nested, 'city') : undefined);
  const country = str(w, 'country') ?? (nested ? str(nested, 'country') : undefined);

  return {
    id: str(w, 'id') ?? '',
    name: str(w, 'name') ?? '',
    slug: str(w, 'slug') ?? '',
    description: str(w, 'description'),
    logoUrl: str(w, 'logo_url', 'logoUrl'),
    primaryColor: str(w, 'primary_color', 'primaryColor'),
    secondaryColor: str(w, 'secondary_color', 'secondaryColor'),
    website: str(w, 'website'),
    email: str(w, 'email') ?? '',
    phone: str(w, 'phone'),
    address:
      city !== undefined
        ? {
            street: str(w, 'street') ?? (nested ? str(nested, 'street') : undefined),
            city,
            district: nested ? str(nested, 'district') : undefined,
            postalCode:
              str(w, 'postal_code', 'postalCode') ??
              (nested ? str(nested, 'postal_code', 'postalCode') : undefined),
            country: country ?? '',
          }
        : undefined,
    licenseNumber: str(w, 'license_number', 'licenseNumber'),
    verifiedAt: str(w, 'verified_at', 'verifiedAt'),
    createdAt: str(w, 'created_at', 'createdAt') ?? '',
    updatedAt: str(w, 'updated_at', 'updatedAt') ?? '',
  };
}

/**
 * Body of `POST /agencies` / `PUT /agencies/{id}` (`CreateRealityAgency` /
 * `UpdateRealityAgency`): flat snake_case address columns. The server has no
 * licence-number column, so `licenseNumber` is not sent.
 */
export function agencyRequestToWire(data: CreateAgencyRequest | UpdateAgencyRequest): Wire {
  const body: Wire = {};
  if (data.name !== undefined) body.name = data.name;
  if (data.email !== undefined) body.email = data.email;
  if (data.phone !== undefined) body.phone = data.phone;
  if (data.website !== undefined) body.website = data.website;
  if (data.description !== undefined) body.description = data.description;
  if (data.address) {
    if (data.address.street !== undefined) body.street = data.address.street;
    if (data.address.city !== undefined) body.city = data.address.city;
    if (data.address.postalCode !== undefined) body.postal_code = data.address.postalCode;
    if (data.address.country !== undefined) body.country = data.address.country;
  }
  return body;
}

/** Map `GET/PUT /agencies/{id}/branding` (`{ branding }`, snake_case) onto the UI type. */
export function brandingFromWire(raw: unknown): AgencyBranding {
  const w = unwrap(raw, 'branding');
  return {
    logoUrl: str(w, 'logo_url', 'logoUrl'),
    coverImageUrl: str(w, 'banner_url', 'bannerUrl', 'coverImageUrl'),
    // Unset colours stay empty so the UI falls back to its default palette.
    primaryColor: str(w, 'primary_color', 'primaryColor') ?? '',
    secondaryColor: str(w, 'secondary_color', 'secondaryColor') ?? '',
  };
}

/**
 * JSON body of `PUT /agencies/{id}/branding` (`UpdateBrandingRequest`). The
 * server stores the two brand colours (and image URLs); it has no accent
 * colour or font column and takes no file uploads.
 */
export function brandingRequestToWire(data: UpdateBrandingRequest): Wire {
  const body: Wire = {};
  if (data.primaryColor) body.primary_color = data.primaryColor;
  if (data.secondaryColor) body.secondary_color = data.secondaryColor;
  return body;
}
