'use client';

import { ContactForm } from '../ContactForm';
import type { ListingSectionProps } from './registry';

export function AgentContact({ listing }: ListingSectionProps) {
  // `agent` is absent on reality-server's detail DTO; the inquiry form works
  // by listing id alone, so render it either way (agent card is optional).
  return <ContactForm listingId={listing.id} agent={listing.agent} />;
}
