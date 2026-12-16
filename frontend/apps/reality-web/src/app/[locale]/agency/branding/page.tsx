/**
 * Agency Branding Page
 *
 * Customize agency branding (Epic 45, Story 45.4).
 */

import { AgencyBranding } from '@/components/agency';
import { ProtectedRoute } from '@/components/auth';
import { Footer, Header } from '@/components/ui';

export default function BrandingPage() {
  return (
    <div className="page">
      <Header />
      <main>
        {/* Signed-in only: anonymous visitors get the sign-in prompt instead
            of a generic "failed to load" from the 401 on /agencies/me. */}
        <ProtectedRoute>
          <AgencyBranding />
        </ProtectedRoute>
      </main>
      <Footer />
    </div>
  );
}
