/**
 * Realtor Management Page
 *
 * Manage agency realtors (Epic 45, Story 45.2).
 */

import { RealtorManagement } from '@/components/agency';
import { ProtectedRoute } from '@/components/auth';
import { Footer, Header } from '@/components/ui';

export default function RealtorsPage() {
  return (
    <div className="page">
      <Header />
      <main>
        {/* Signed-in only: anonymous visitors get the sign-in prompt instead
            of a generic "failed to load" from the 401 on /agencies/me. */}
        <ProtectedRoute>
          <RealtorManagement />
        </ProtectedRoute>
      </main>
      <Footer />
    </div>
  );
}
