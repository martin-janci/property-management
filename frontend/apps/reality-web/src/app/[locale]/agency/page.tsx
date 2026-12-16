/**
 * Agency Dashboard Page
 *
 * Agency owner dashboard (Epic 45, Story 45.1).
 */

import { AgencyDashboard } from '@/components/agency';
import { ProtectedRoute } from '@/components/auth';
import { Footer, Header } from '@/components/ui';

export default function AgencyPage() {
  return (
    <div className="page">
      <Header />
      <main>
        {/* Signed-in only: anonymous visitors get the sign-in prompt instead
            of a generic "failed to load" from the 401 on /agencies/me. */}
        <ProtectedRoute>
          <AgencyDashboard />
        </ProtectedRoute>
      </main>
      <Footer />
    </div>
  );
}
