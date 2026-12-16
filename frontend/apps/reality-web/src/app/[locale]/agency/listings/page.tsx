/**
 * Agency Listings Page
 *
 * Manage agency listings (Epic 45, Story 45.3).
 */

import { AgencyListings } from '@/components/agency';
import { ProtectedRoute } from '@/components/auth';
import { Footer, Header } from '@/components/ui';

export default function AgencyListingsPage() {
  return (
    <div className="page">
      <Header />
      <main>
        {/* Signed-in only: anonymous visitors get the sign-in prompt instead
            of a generic "failed to load" from the 401 on /agencies/me. */}
        <ProtectedRoute>
          <AgencyListings />
        </ProtectedRoute>
      </main>
      <Footer />
    </div>
  );
}
