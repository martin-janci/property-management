/// <reference types="vitest/globals" />
/**
 * R31.3: role targeting is back. The server accepts role keys (`target_roles`)
 * and resolves recipients from `user_memberships.role`, so the hook now offers
 * the membership role keys — which also makes the "By Role" option visible.
 */
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { renderHook } from '@testing-library/react';
import type { ReactNode } from 'react';
import {
  ANNOUNCEMENT_TARGET_ROLES,
  useAnnouncementTargetOptions,
} from './useAnnouncementTargetOptions';

vi.mock('react-i18next', () => ({
  useTranslation: () => ({ t: (key: string) => `t:${key}` }),
}));

vi.mock('@ppt/api-client', () => ({
  useBuildings: () => ({ data: { items: [] }, isError: false }),
  listBuildingUnits: vi.fn(),
}));

function wrapper({ children }: { children: ReactNode }) {
  return <QueryClientProvider client={new QueryClient()}>{children}</QueryClientProvider>;
}

it('offers every membership role key with a translated label', () => {
  const { result } = renderHook(() => useAnnouncementTargetOptions('all'), { wrapper });
  expect(result.current.roles.map((r) => r.id)).toEqual([...ANNOUNCEMENT_TARGET_ROLES]);
  expect(result.current.roles).toContainEqual({ id: 'owner', name: 't:shell.roles.owner' });
});
